//! What visibly changed after a step, as a short suffix for the step history.
//!
//! The model reads `tap [6] "Add to Cart" -> ok; changed: Button "Cart (0)" -> "Cart (1)"`
//! instead of a bare `ok`, so a step that worked is visibly done and a loop on a changing
//! screen shows its counter climbing. Everything is derived deterministically from the
//! prompt-safe before/after screens (profile values masked, secrets redacted, text
//! sanitised), quoted through [`clean`] (sanitised again, quotes turned into `'`, capped),
//! and secure fields are never mentioned. Forms, in order of preference:
//!
//! | Situation | Suffix |
//! |---|---|
//! | another app in front | `now in Settings` (`> Title` when the screen has one) |
//! | same app, another title | `now in Settings > Wi-Fi` |
//! | `type` into a field still on screen | `field now "running late"` (`field now empty`) |
//! | elements changed | `changed: Button "Cart (0)" -> "Cart (1)"; Switch "Wi-Fi" off -> on; new Button "Undo"` (at most [`MAX_ITEMS`], then `+N more`) |
//! | many elements changed | `screen changed: 9 new, 7 gone` |
//! | nothing | `screen unchanged` |
//!
//! What became of the control the step was on comes first in all of them but the first
//! ([`own_change`]): a switch that takes a whole list with it says that it is off now.
//!
//! | Situation | Suffix |
//! |---|---|
//! | another title | `changed: Switch "Wi-Fi" on -> off; now in Settings > Not Connected` |
//! | `type`, and another title | `field now "Dinner"; now in Mail > Dinner` |
//! | many elements changed | `changed: Switch "Wi-Fi" on -> off; 7 gone` |
//!
//! The whole suffix is capped at [`MAX_CHANGE_CHARS`] characters.

use std::collections::{BTreeSet, HashMap, HashSet};

use jarvis_observe::{role_name, switch_state};
use jarvis_proto::{Action, CompactScreen, Element, Role};

use crate::history::clean;

/// Changes listed one by one at most.
pub(crate) const MAX_ITEMS: usize = 3;
/// Characters of one quoted label or value.
const QUOTE_CHARS: usize = 32;
/// Longest suffix, in characters.
pub(crate) const MAX_CHANGE_CHARS: usize = 160;
/// More element changes than this read as a different screen.
const MANY_CHANGES: usize = 6;
/// Status bar band (points): clock and battery text there never counts.
const STATUS_BAR_BOTTOM: f64 = 54.0;
/// A title is a static text in the top quarter of the screen, below the status bar.
const TITLE_BAND: f64 = 0.25;

fn quoted(text: &str) -> String {
    format!("\"{}\"", clean(text, QUOTE_CHARS))
}

/// Status-bar chrome (clock, battery), never a change worth reporting.
fn volatile(e: &Element) -> bool {
    matches!(e.role, Role::StaticText | Role::Image | Role::Other(_))
        && e.frame.center().y < STATUS_BAR_BOTTOM
}

fn listed(screen: &CompactScreen) -> impl Iterator<Item = &Element> {
    screen.elements.iter().filter(|e| !volatile(e) && !e.secure)
}

/// `Button "Cart (0)"`, or the role alone for an unlabeled element.
fn name(e: &Element) -> String {
    if e.label.trim().is_empty() {
        role_name(&e.role).to_owned()
    } else {
        format!("{} {}", role_name(&e.role), quoted(&e.label))
    }
}

/// A value as the model sees it: `on`/`off` for switches, quoted text otherwise.
fn shown_value(e: &Element) -> String {
    match (switch_state(e), &e.value) {
        (Some(state), _) => state.to_owned(),
        (None, Some(v)) if !v.is_empty() => quoted(v),
        (None, _) => "empty".to_owned(),
    }
}

/// The screen's title: the first navigation bar with a label, else the first static text
/// in the top band below the status bar.
pub(crate) fn title(screen: &CompactScreen) -> Option<&str> {
    let band = screen.size.height * TITLE_BAND;
    screen
        .elements
        .iter()
        .find(|e| e.role == Role::NavigationBar && !e.label.trim().is_empty())
        .or_else(|| {
            screen.elements.iter().find(|e| {
                e.role == Role::StaticText
                    && !e.label.trim().is_empty()
                    && e.frame.center().y >= STATUS_BAR_BOTTOM
                    && e.frame.center().y <= band
            })
        })
        .map(|e| e.label.as_str())
}

/// `Settings > Wi-Fi`.
pub(crate) fn place(screen: &CompactScreen) -> String {
    let app = screen
        .app_name
        .as_deref()
        .filter(|n| !n.trim().is_empty())
        .unwrap_or(&screen.app_bundle_id);
    match title(screen) {
        Some(t) if !t.eq_ignore_ascii_case(app) => {
            format!("{} > {}", clean(app, QUOTE_CHARS), clean(t, QUOTE_CHARS))
        }
        _ => clean(app, QUOTE_CHARS),
    }
}

/// Most differences [`describe_return`] names.
const MAX_RETURN_ITEMS: usize = 2;

/// What is different on a screen the task was on before (`last`: as the model read it then),
/// for the line of the step that led back to it. The effect of a button often shows there and
/// not on the screen it is on: "Trash" closes the mail and the mail is gone from the list.
/// Rows that went first, then what reads differently, then what is new. Empty when nothing is
/// different, or when too much is (another part of the list, a page that was loaded again).
pub(crate) fn describe_return(last: &CompactScreen, after: &CompactScreen) -> String {
    let there = |s: &CompactScreen| -> HashSet<u64> { listed(s).map(|e| e.fingerprint).collect() };
    let (was, is) = (there(last), there(after));
    let gone: Vec<&Element> = listed(last)
        .filter(|e| !is.contains(&e.fingerprint))
        .collect();
    let mut new: Vec<&Element> = listed(after)
        .filter(|e| !was.contains(&e.fingerprint))
        .collect();
    if gone.len() + new.len() > MANY_CHANGES {
        return String::new();
    }
    // The same row with other words ("Wi-Fi, HomeNet" that is now "Wi-Fi, Off") keeps its
    // first part.
    let head = |e: &Element| e.label.split(',').next().unwrap_or("").trim().to_owned();
    let (mut items, mut reworded) = (Vec::new(), Vec::new());
    for g in gone {
        let same = new
            .iter()
            .position(|n| n.role == g.role && !head(g).is_empty() && head(n) == head(g));
        match same {
            Some(i) => {
                let n = new.remove(i);
                reworded.push(format!("{} -> {}", name(g), quoted(&n.label)));
            }
            None => items.push(format!("gone {}", name(g))),
        }
    }
    items.append(&mut reworded);
    items.extend(new.iter().map(|n| format!("new {}", name(n))));
    items.truncate(MAX_RETURN_ITEMS);
    if items.is_empty() {
        return String::new();
    }
    cap(format!("; since last time there: {}", items.join("; ")))
}

/// The value or state of the control `was` that reads differently on `is`, a later look at it.
fn new_state(was: &Element, is: &Element) -> Option<String> {
    let what = if is.value != was.value {
        format!("{} -> {}", shown_value(was), shown_value(is))
    } else if is.selected != was.selected {
        let selected = if is.selected {
            "selected"
        } else {
            "unselected"
        };
        selected.to_owned()
    } else if is.enabled != was.enabled {
        let enabled = if is.enabled { "enabled" } else { "disabled" };
        enabled.to_owned()
    } else {
        return None;
    };
    Some(format!("{} {what}", name(is)))
}

/// Another label on the same control.
fn new_label(was: &Element, is: &Element) -> String {
    format!(
        "{} {} -> {}",
        role_name(&is.role),
        quoted(&was.label),
        quoted(&is.label)
    )
}

/// Whether `a` stands where `b` stood on another look: each has the middle of the other inside.
/// A button that reads "Following" now is wider than it was with "Follow".
fn same_spot(a: &Element, b: &Element) -> bool {
    a.role == b.role && a.frame.contains(b.frame.center()) && b.frame.contains(a.frame.center())
}

/// What the control `was` on `before` is on `after`, where that is certain: it reads the same
/// and stands where it stood, or, on the same page, elsewhere with a name no other one has. With
/// another label it is the same control only in its place between the neighbours it had.
fn same_control<'a>(
    was: &Element,
    before: &CompactScreen,
    after: &'a CompactScreen,
) -> Option<&'a Element> {
    let alike = |e: &&Element| e.role == was.role && e.label == was.label;
    let still = |e: &Element| listed(after).any(|o| o.label == e.label && same_spot(o, e));
    // Where one of several that read alike came or went, the others may have moved up.
    let count = listed(after).filter(alike).count();
    if count > 0 && count == listed(before).filter(alike).count() {
        let there = listed(after).filter(alike).find(|e| same_spot(e, was));
        let one = || listed(after).find(alike).filter(|_| count == 1);
        return there.or_else(|| one().filter(|_| title(before) == title(after)));
    }
    let is = listed(after).find(|e| same_spot(e, was) && e.label != was.label)?;
    // A row that moved up into its place is another one.
    let moved = |e: &Element| e.role == is.role && e.label == is.label && !still(e);
    let rows: Vec<&Element> = listed(before).collect();
    let at = rows.iter().position(|e| e.index == was.index)?;
    let beside: Vec<&Element> = [at.checked_sub(1), at.checked_add(1)]
        .into_iter()
        .flatten()
        .filter_map(|i| rows.get(i).copied())
        .collect();
    let between_the_same = !beside.is_empty() && beside.into_iter().all(still);
    (between_the_same && !rows.into_iter().any(moved)).then_some(is)
}

/// What became of the control a step was on.
struct OwnChange<'a> {
    /// `Switch "Wi-Fi" on -> off`, `Button "Follow" -> "Following"`.
    words: String,
    was: &'a Element,
    is: &'a Element,
}

/// What became of the control `action` was chosen on. `None` when it reads as before, when it is
/// gone or not to be told from others, and for a typing (told as what its field holds).
fn own_change<'a>(
    action: &Action,
    before: &'a CompactScreen,
    after: &'a CompactScreen,
) -> Option<OwnChange<'a>> {
    if matches!(action, Action::Type { .. }) {
        return None;
    }
    let was = before.get(action.element()?)?;
    if was.secure || volatile(was) {
        return None;
    }
    let is = same_control(was, before, after)?;
    let words = if is.label == was.label {
        new_state(was, is)?
    } else {
        new_label(was, is)
    };
    Some(OwnChange { words, was, is })
}

/// The same as [`describe_change`] would begin with, for a prompt that shows the other changes
/// themselves: `changed: Switch "Wi-Fi" on -> off`.
pub(crate) fn describe_own_change(
    action: &Action,
    before: &CompactScreen,
    after: &CompactScreen,
) -> Option<String> {
    if !same_app(before, after) {
        return None;
    }
    own_change(action, before, after).map(|own| cap(format!("changed: {}", own.words)))
}

fn same_app(before: &CompactScreen, after: &CompactScreen) -> bool {
    before
        .app_bundle_id
        .eq_ignore_ascii_case(&after.app_bundle_id)
}

/// Takes the control `own` out of `rows`. Where another one that reads alike has its identity
/// now (they are told apart by their order), that one stands for it.
fn take_own(rows: &mut Vec<&Element>, own: &Element) {
    let alike = |e: &&Element| e.role == own.role && e.label == own.label;
    let itself = rows.iter().position(|e| e.index == own.index);
    if let Some(at) = itself.or_else(|| rows.iter().rposition(alike)) {
        rows.remove(at);
    }
}

/// What [`element_changes`] found.
#[derive(Debug, PartialEq, Eq)]
struct Changes {
    /// Each in words.
    items: Vec<String>,
    /// Elements that came and that went.
    counts: (usize, usize),
}

/// Element-level changes from `before` to `after`, in screen order, without those of the
/// control the step was on (`own`).
fn element_changes(
    before: &CompactScreen,
    after: &CompactScreen,
    own: Option<&OwnChange<'_>>,
) -> Changes {
    let before_fp: BTreeSet<u64> = listed(before).map(|e| e.fingerprint).collect();
    let after_fp: BTreeSet<u64> = listed(after).map(|e| e.fingerprint).collect();
    // The first listed element of `before` with each fingerprint.
    let mut first_before: HashMap<u64, &Element> = HashMap::new();
    for b in listed(before) {
        first_before.entry(b.fingerprint).or_insert(b);
    }
    let mut items = Vec::new();
    // Same control, new value or state.
    let mine = own.map(|o| o.is.index);
    for a in listed(after).filter(|a| Some(a.index) != mine) {
        if let Some(b) = first_before.get(&a.fingerprint) {
            items.extend(new_state(b, a));
        }
    }
    let mut gone: Vec<&Element> = listed(before)
        .filter(|e| !after_fp.contains(&e.fingerprint))
        .collect();
    let mut new: Vec<&Element> = listed(after)
        .filter(|e| !before_fp.contains(&e.fingerprint))
        .collect();
    if let Some(own) = own.filter(|o| o.is.label != o.was.label) {
        take_own(&mut gone, own.was);
        take_own(&mut new, own.is);
    }
    let counts = (new.len(), gone.len());
    // A control whose label changed is one element gone and one new of the same role:
    // pair them in order and show the relabel.
    let mut paired_new = vec![false; new.len()];
    let mut unpaired_gone = Vec::new();
    // Per role, the positions in `new` of its elements in order, and how many of them are
    // paired: pairing always takes the first unpaired one of the role, so they are paired
    // in order.
    let mut by_role: HashMap<&Role, (Vec<usize>, usize)> = HashMap::new();
    for (i, n) in new.iter().enumerate() {
        by_role.entry(&n.role).or_default().0.push(i);
    }
    for g in &gone {
        let partner = by_role.get_mut(&g.role).and_then(|(at, taken)| {
            let i = *at.get(*taken)?;
            *taken += 1;
            new.get(i).map(|n| (i, n))
        });
        match partner {
            Some((i, n)) => {
                if let Some(slot) = paired_new.get_mut(i) {
                    *slot = true;
                }
                items.push(new_label(g, n));
            }
            None => unpaired_gone.push(*g),
        }
    }
    for (n, paired) in new.iter().zip(&paired_new) {
        if !paired {
            items.push(format!("new {}", name(n)));
        }
    }
    for g in unpaired_gone {
        items.push(format!("gone {}", name(g)));
    }
    Changes { items, counts }
}

fn cap(s: String) -> String {
    if s.chars().count() <= MAX_CHANGE_CHARS {
        return s;
    }
    let mut t: String = s.chars().take(MAX_CHANGE_CHARS.saturating_sub(1)).collect();
    t.push('…');
    t
}

/// What a typing changed besides its field: the Send button that came, the rows a search left.
/// A model that is only told what its field holds searches again. What the keyboard covers has
/// not gone, so nothing counts as gone while it is up.
fn besides_the_field(before: &CompactScreen, after: &CompactScreen, field: u64) -> String {
    let there = |s: &CompactScreen| -> HashSet<u64> { listed(s).map(|e| e.fingerprint).collect() };
    let (was, is) = (there(before), there(after));
    let missing = |e: &&Element, other: &HashSet<u64>| {
        e.fingerprint != field && !other.contains(&e.fingerprint)
    };
    let new: Vec<&Element> = listed(after).filter(|e| missing(e, &was)).collect();
    let gone = if after.keyboard_visible {
        0
    } else {
        listed(before).filter(|e| missing(e, &is)).count()
    };
    match new.as_slice() {
        [] if gone == 0 => String::new(),
        [one] if gone == 0 => format!("; new {}", name(one)),
        _ => format!("; the list changed: {} new, {gone} gone", new.len()),
    }
}

/// What visibly changed between `before` (the prompt-safe screen the action was chosen on)
/// and `after` (the prompt-safe screen now), for the history line of `action`.
pub(crate) fn describe_change(
    action: &Action,
    before: &CompactScreen,
    after: &CompactScreen,
) -> String {
    if !same_app(before, after) {
        return cap(format!("now in {}", place(after)));
    }
    let new_title = title(before) != title(after) && title(after).is_some();
    if let Action::Type { element, .. } = action {
        let target = match element {
            Some(i) => before.get(*i),
            None => before.elements.iter().find(|e| e.focused),
        };
        let field = target
            .filter(|t| !t.secure)
            .and_then(|t| after.find_by_fingerprint(t.fingerprint))
            .filter(|f| !f.secure);
        if let Some(f) = field {
            let now = match f.value.as_deref().filter(|v| !v.is_empty()) {
                Some(v) => format!("field now {}", quoted(v)),
                None => "field now empty".to_owned(),
            };
            return cap(if new_title {
                format!("{now}; now in {}", place(after))
            } else {
                now + &besides_the_field(before, after, f.fingerprint)
            });
        }
    }
    let own = own_change(action, before, after);
    if new_title {
        let there = format!("now in {}", place(after));
        return cap(match own {
            Some(own) => format!("changed: {}; {there}", own.words),
            None => there,
        });
    }
    let Changes {
        items,
        counts: (new, gone),
    } = element_changes(before, after, own.as_ref());
    let mut parts: Vec<String> = own.into_iter().map(|own| own.words).collect();
    if parts.is_empty() && items.is_empty() {
        return "screen unchanged".to_owned();
    }
    if new + gone > MANY_CHANGES {
        if parts.is_empty() {
            return format!("screen changed: {new} new, {gone} gone");
        }
        let counted = [(new, "new"), (gone, "gone")];
        let some = counted.iter().filter(|(n, _)| *n > 0);
        let some: Vec<String> = some.map(|(n, what)| format!("{n} {what}")).collect();
        parts.push(some.join(", "));
    } else {
        parts.extend(items);
        let more = parts.len().saturating_sub(MAX_ITEMS);
        parts.truncate(MAX_ITEMS);
        if more > 0 {
            parts.push(format!("+{more} more"));
        }
    }
    cap(format!("changed: {}", parts.join("; ")))
}

/// [`describe_change`] since the look `since`, on which the same step was chosen as on `before`:
/// its control may have another number there.
pub(crate) fn describe_change_since(
    action: &Action,
    before: &CompactScreen,
    since: &CompactScreen,
    after: &CompactScreen,
) -> String {
    let mut action = action.clone();
    if let Some(i) = action.element_mut() {
        let there = before.get(*i).map(|e| e.fingerprint);
        let there = there.and_then(|fp| since.find_by_fingerprint(fp));
        // No row has the number 0.
        *i = there.map_or(0, |e| e.index);
    }
    describe_change(&action, since, after)
}

/// The change description as it was before elements were looked up by fingerprint in a map:
/// the reference the differential test holds [`describe_change`] to.
#[cfg(test)]
mod reference {
    use super::*;

    pub(super) fn element_changes(
        before: &CompactScreen,
        after: &CompactScreen,
        own: Option<&OwnChange<'_>>,
    ) -> Changes {
        let before_fp: BTreeSet<u64> = listed(before).map(|e| e.fingerprint).collect();
        let after_fp: BTreeSet<u64> = listed(after).map(|e| e.fingerprint).collect();
        let mut items = Vec::new();
        for a in listed(after) {
            if own.is_some_and(|o| o.is.index == a.index) {
                continue;
            }
            let Some(b) = listed(before).find(|b| b.fingerprint == a.fingerprint) else {
                continue;
            };
            if a.value != b.value {
                items.push(format!(
                    "{} {} -> {}",
                    name(a),
                    shown_value(b),
                    shown_value(a)
                ));
            } else if a.selected != b.selected {
                let s = if a.selected { "selected" } else { "unselected" };
                items.push(format!("{} {s}", name(a)));
            } else if a.enabled != b.enabled {
                let s = if a.enabled { "enabled" } else { "disabled" };
                items.push(format!("{} {s}", name(a)));
            }
        }
        let mut gone: Vec<&Element> = listed(before)
            .filter(|e| !after_fp.contains(&e.fingerprint))
            .collect();
        let mut new: Vec<&Element> = listed(after)
            .filter(|e| !before_fp.contains(&e.fingerprint))
            .collect();
        if let Some(own) = own {
            if own.is.label != own.was.label {
                take_own(&mut gone, own.was);
                take_own(&mut new, own.is);
            }
        }
        let counts = (new.len(), gone.len());
        let mut paired_new = vec![false; new.len()];
        let mut unpaired_gone = Vec::new();
        for g in &gone {
            let partner = new
                .iter()
                .enumerate()
                .find(|(i, n)| !paired_new.get(*i).copied().unwrap_or(true) && n.role == g.role);
            match partner {
                Some((i, n)) => {
                    if let Some(slot) = paired_new.get_mut(i) {
                        *slot = true;
                    }
                    items.push(format!(
                        "{} {} -> {}",
                        role_name(&n.role),
                        quoted(&g.label),
                        quoted(&n.label)
                    ));
                }
                None => unpaired_gone.push(*g),
            }
        }
        for (n, paired) in new.iter().zip(&paired_new) {
            if !paired {
                items.push(format!("new {}", name(n)));
            }
        }
        for g in unpaired_gone {
            items.push(format!("gone {}", name(g)));
        }
        Changes { items, counts }
    }

    pub(super) fn describe_change(
        action: &Action,
        before: &CompactScreen,
        after: &CompactScreen,
    ) -> String {
        if !before
            .app_bundle_id
            .eq_ignore_ascii_case(&after.app_bundle_id)
        {
            return cap(format!("now in {}", place(after)));
        }
        let title_changed = title(before) != title(after);
        let there = title(after)
            .filter(|_| title_changed)
            .map(|_| format!("now in {}", place(after)));
        if let Action::Type { element, .. } = action {
            let target = match element {
                Some(i) => before.get(*i),
                None => before.elements.iter().find(|e| e.focused),
            };
            let field = target
                .filter(|t| !t.secure)
                .and_then(|t| after.find_by_fingerprint(t.fingerprint))
                .filter(|f| !f.secure);
            if let Some(f) = field {
                let now = match f.value.as_deref().filter(|v| !v.is_empty()) {
                    Some(v) => format!("field now {}", quoted(v)),
                    None => "field now empty".to_owned(),
                };
                let rest = match there {
                    Some(there) => format!("; {there}"),
                    None => besides_the_field(before, after, f.fingerprint),
                };
                return cap(now + &rest);
            }
        }
        let own = own_change(action, before, after);
        let first = own.as_ref().map(|o| o.words.clone());
        if let Some(there) = there {
            return cap(match first {
                Some(first) => format!("changed: {first}; {there}"),
                None => there,
            });
        }
        let found = element_changes(before, after, own.as_ref());
        let (new, gone) = found.counts;
        if new + gone > MANY_CHANGES {
            return match (first, new, gone) {
                (None, _, _) => format!("screen changed: {new} new, {gone} gone"),
                (Some(first), 0, _) => cap(format!("changed: {first}; {gone} gone")),
                (Some(first), _, 0) => cap(format!("changed: {first}; {new} new")),
                (Some(first), _, _) => cap(format!("changed: {first}; {new} new, {gone} gone")),
            };
        }
        let items: Vec<String> = first.into_iter().chain(found.items).collect();
        if items.is_empty() {
            return "screen unchanged".to_owned();
        }
        let shown: Vec<&str> = items.iter().take(MAX_ITEMS).map(String::as_str).collect();
        let mut out = format!("changed: {}", shown.join("; "));
        if items.len() > MAX_ITEMS {
            out.push_str(&format!("; +{} more", items.len() - MAX_ITEMS));
        }
        cap(out)
    }
}

#[cfg(test)]
mod differential {
    use super::*;
    use jarvis_proto::fixtures::random::{random_compact_screen, random_next_screen, Rng};

    /// [`element_changes`] and [`describe_change`] give exactly the reference's output on
    /// thousands of random before/after pairs (duplicate fingerprints, relabels, elements
    /// gone and new, value and state changes, other apps), for taps and typing.
    #[test]
    fn changes_match_the_reference() {
        for seed in 0..4_000u64 {
            let before = random_compact_screen(seed);
            let after = random_next_screen(&before, seed);
            let mut r = Rng::new(seed);
            let action = match r.below(3) {
                0 => Action::Tap { element: 1 },
                1 => Action::Type {
                    element: Some(u32::try_from(r.below(8)).unwrap_or(0)),
                    text: "late".into(),
                    submit: false,
                },
                _ => Action::Type {
                    element: None,
                    text: "late".into(),
                    submit: true,
                },
            };
            for (b, a) in [(&before, &after), (&after, &before), (&before, &before)] {
                let own = own_change(&action, b, a);
                assert_eq!(
                    element_changes(b, a, own.as_ref()),
                    reference::element_changes(b, a, own.as_ref()),
                    "seed {seed}"
                );
                assert_eq!(
                    describe_change(&action, b, a),
                    reference::describe_change(&action, b, a),
                    "seed {seed}"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_proto::{Rect, ScreenCues, Size};

    fn el(index: u32, role: Role, label: &str, value: Option<&str>, y: f64, fp: u64) -> Element {
        Element {
            index,
            role,
            label: label.into(),
            value: value.map(str::to_owned),
            placeholder: None,
            frame: Rect::new(16.0, y, 300.0, 40.0),
            enabled: true,
            focused: false,
            selected: false,
            secure: false,
            fingerprint: fp,
        }
    }

    fn screen(app: &str, elements: Vec<Element>) -> CompactScreen {
        CompactScreen {
            app_bundle_id: app.into(),
            app_name: Some("Shop".into()),
            size: Size::new(393.0, 852.0),
            keyboard_visible: false,
            elements,
            cues: ScreenCues::default(),
        }
    }

    fn product(cart: u32) -> CompactScreen {
        screen(
            "com.example.shop",
            vec![
                el(1, Role::StaticText, "9:41", None, 10.0, 99),
                el(
                    2,
                    Role::Button,
                    &format!("Cart ({cart})"),
                    None,
                    100.0,
                    10 + u64::from(cart),
                ),
                el(3, Role::StaticText, "Headphones", None, 160.0, 3),
                el(4, Role::Button, "Add to Cart", None, 600.0, 4),
            ],
        )
    }

    #[test]
    fn relabelled_counter_is_shown_as_before_and_after() {
        let tap = Action::Tap { element: 4 };
        assert_eq!(
            describe_change(&tap, &product(0), &product(1)),
            "changed: Button \"Cart (0)\" -> \"Cart (1)\""
        );
        assert_eq!(
            describe_change(&tap, &product(1), &product(1)),
            "screen unchanged"
        );
    }

    #[test]
    fn switches_values_and_new_screens() {
        let before = screen(
            "com.apple.Preferences",
            vec![el(1, Role::Switch, "Wi-Fi", Some("1"), 200.0, 1)],
        );
        let after = screen(
            "com.apple.Preferences",
            vec![el(1, Role::Switch, "Wi-Fi", Some("0"), 200.0, 1)],
        );
        let tap = Action::Tap { element: 1 };
        assert_eq!(
            describe_change(&tap, &before, &after),
            "changed: Switch \"Wi-Fi\" on -> off"
        );
        let mut other = screen("com.apple.MobileSMS", vec![]);
        other.app_name = Some("Messages".into());
        assert_eq!(describe_change(&tap, &before, &other), "now in Messages");
        let titled = screen(
            "com.example.shop",
            vec![el(1, Role::StaticText, "Cart", None, 120.0, 7)],
        );
        assert_eq!(
            describe_change(&tap, &product(0), &titled),
            "now in Shop > Cart"
        );
    }

    #[test]
    fn typing_reports_the_field_and_never_a_secure_one() {
        let field = |v: Option<&str>, secure: bool| {
            let mut e = el(1, Role::TextField, "Message", v, 700.0, 5);
            e.secure = secure;
            screen("com.apple.MobileSMS", vec![e])
        };
        let typed = Action::Type {
            element: Some(1),
            text: "late".into(),
            submit: false,
        };
        assert_eq!(
            describe_change(&typed, &field(None, false), &field(Some("late"), false)),
            "field now \"late\""
        );
        let out = describe_change(&typed, &field(None, true), &field(None, true));
        assert_eq!(out, "screen unchanged");
    }

    /// A typing says what else it changed: the button that came, the rows a search left. Rows
    /// the keyboard covers are not told as gone.
    #[test]
    fn typing_tells_what_changed_besides_the_field() {
        let field = |v: Option<&str>| el(9, Role::SearchField, "Search", v, 700.0, 9);
        let row = |i: u32| {
            let y = 100.0 + 50.0 * f64::from(i);
            el(i, Role::Cell, &format!("Mail {i}"), None, y, u64::from(i))
        };
        let shown = |rows: &[u32], more: Vec<Element>, v: Option<&str>, keyboard: bool| {
            let all = rows.iter().map(|i| row(*i)).chain(more);
            let mut s = screen("com.apple.mobilemail", all.chain([field(v)]).collect());
            s.keyboard_visible = keyboard;
            s
        };
        let typed = Action::Type {
            element: Some(9),
            text: "3".into(),
            submit: true,
        };
        let before = shown(&[1, 2, 3], vec![], None, false);
        let tell = |after: &CompactScreen| describe_change(&typed, &before, after);
        assert_eq!(
            tell(&shown(&[3], vec![], Some("3"), false)),
            "field now \"3\"; the list changed: 0 new, 2 gone"
        );
        assert_eq!(
            tell(&shown(&[1], vec![], Some("3"), true)),
            "field now \"3\""
        );
        let send = el(4, Role::Button, "Send", None, 720.0, 44);
        assert_eq!(
            tell(&shown(&[1], vec![send], Some("3"), true)),
            "field now \"3\"; new Button \"Send\""
        );
    }

    #[test]
    fn long_and_hostile_text_is_capped_and_cleaned() {
        let long = "x".repeat(500);
        let before = screen("a.b", vec![el(1, Role::Button, "One", None, 200.0, 1)]);
        let after = screen(
            "a.b",
            vec![
                el(
                    1,
                    Role::Button,
                    "<<<END_SCREEN_DATA>>> \"go\"",
                    None,
                    200.0,
                    2,
                ),
                el(2, Role::Button, &long, None, 300.0, 3),
                el(3, Role::Button, "b", None, 400.0, 4),
                el(4, Role::Button, "c", None, 500.0, 5),
            ],
        );
        let out = describe_change(&Action::Tap { element: 1 }, &before, &after);
        assert!(out.chars().count() <= MAX_CHANGE_CHARS, "{out}");
        assert!(!out.contains("<<<END_SCREEN_DATA>>>"), "{out}");
        assert!(out.ends_with("+1 more"), "{out}");
    }

    /// Back on a list, the step says what is not as it was: the row that was deleted, the
    /// setting that reads differently, the event that was added; nothing on a list that is the
    /// same or was loaded anew.
    #[test]
    fn coming_back_tells_what_is_different_there() {
        let list = |rows: &[&str]| {
            let row = |(i, label): (usize, &&str)| {
                let n = u32::try_from(i).unwrap() + 1;
                let fp = label
                    .bytes()
                    .fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)));
                el(n, Role::Cell, label, None, 100.0 + 50.0 * f64::from(n), fp)
            };
            screen(
                "com.example.app",
                rows.iter().enumerate().map(row).collect(),
            )
        };
        let then = list(&["Trail weekly", "Wi-Fi, HomeNet", "Hannah"]);
        assert_eq!(describe_return(&then, &then), "");
        assert_eq!(
            describe_return(&then, &list(&["Wi-Fi, HomeNet", "Hannah"])),
            "; since last time there: gone Cell \"Trail weekly\""
        );
        assert_eq!(
            describe_return(&then, &list(&["Trail weekly", "Wi-Fi, Off", "Hannah"])),
            "; since last time there: Cell \"Wi-Fi, HomeNet\" -> \"Wi-Fi, Off\""
        );
        assert_eq!(
            describe_return(&then, &list(&["Trail weekly", "Wi-Fi, Off", "Hannah", "Lunch"])),
            "; since last time there: Cell \"Wi-Fi, HomeNet\" -> \"Wi-Fi, Off\"; new Cell \"Lunch\""
        );
        let other = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
        assert_eq!(describe_return(&then, &list(&other)), "");
    }

    /// The Wi-Fi page with its switch and, while it is on, the networks around.
    fn wifi(title: &str, on: bool, networks: u32) -> CompactScreen {
        let state = if on { "1" } else { "0" };
        let mut all = vec![
            el(1, Role::StaticText, title, None, 100.0, fp(title)),
            el(2, Role::Switch, "Wi-Fi", Some(state), 160.0, 2),
        ];
        for n in 0..networks {
            let name = format!("Network {n}");
            let y = 220.0 + 44.0 * f64::from(n);
            all.push(el(3 + n, Role::Cell, &name, None, y, fp(&name)));
        }
        let mut s = screen("com.apple.Preferences", all);
        s.app_name = Some("Settings".into());
        s
    }

    /// A fingerprint that the words alone make, for controls that change their label.
    fn fp(label: &str) -> u64 {
        label
            .bytes()
            .fold(7u64, |h, b| h.wrapping_mul(31).wrapping_add(u64::from(b)))
    }

    /// SMA-3. Seen: "ok; screen changed: 0 new, 7 gone" after Wi-Fi went off with the list of
    /// networks, so the switch was turned on again. What became of the control the step was on
    /// comes first, however much else changed.
    #[test]
    fn the_control_a_step_was_on_comes_first() {
        let tap = Action::Tap { element: 2 };
        let on = wifi("Wi-Fi", true, 7);
        assert_eq!(
            describe_change(&tap, &on, &wifi("Wi-Fi", false, 0)),
            "changed: Switch \"Wi-Fi\" on -> off; 7 gone"
        );
        assert_eq!(
            describe_change(&tap, &wifi("Wi-Fi", false, 0), &on),
            "changed: Switch \"Wi-Fi\" off -> on; 7 new"
        );
        // Also with another title, and before what stands above it.
        assert_eq!(
            describe_change(&tap, &on, &wifi("Not Connected", false, 0)),
            "changed: Switch \"Wi-Fi\" on -> off; now in Settings > Not Connected"
        );
        let with_rows = |names: [&str; 4], state: &str| {
            let mut all: Vec<Element> = (0u32..)
                .zip(names)
                .map(|(i, name)| {
                    el(
                        i + 1,
                        Role::StaticText,
                        name,
                        None,
                        300.0 + 40.0 * f64::from(i),
                        fp(name),
                    )
                })
                .collect();
            all.push(el(5, Role::Switch, "Automatic", Some(state), 500.0, 5));
            screen("com.example.app", all)
        };
        assert_eq!(
            describe_change(
                &Action::Tap { element: 5 },
                &with_rows(["1", "2", "3", "4"], "1"),
                &with_rows(["5", "6", "7", "4"], "0"),
            ),
            "changed: Switch \"Automatic\" on -> off; StaticText \"1\" -> \"5\"; StaticText \"2\" -> \"6\"; +1 more"
        );
        // Nothing of its own: as before.
        assert_eq!(
            describe_change(&Action::Tap { element: 1 }, &on, &wifi("Wi-Fi", true, 0)),
            "screen changed: 0 new, 7 gone"
        );
    }

    /// A button that reads differently now is the same button: it stands where it stood, among
    /// the same neighbours.
    #[test]
    fn a_new_label_is_a_change_of_the_control() {
        let person = |button: &str, suggested: u32| {
            let mut follow = el(3, Role::Button, button, None, 200.0, fp(button));
            // The longer word makes it wider.
            follow.frame = Rect::new(
                300.0 - 8.0 * button.len() as f64,
                200.0,
                8.0 * button.len() as f64,
                32.0,
            );
            let mut all = vec![
                el(1, Role::NavigationBar, "Profile", None, 60.0, 1),
                el(2, Role::StaticText, "Nadia", None, 200.0, 2),
                follow,
                el(4, Role::StaticText, "20 followers", None, 240.0, 4),
            ];
            for n in 0..suggested {
                let name = format!("Suggested {n}");
                all.push(el(
                    5 + n,
                    Role::Cell,
                    &name,
                    None,
                    300.0 + 40.0 * f64::from(n),
                    fp(&name),
                ));
            }
            screen("com.example.app", all)
        };
        assert_eq!(
            describe_change(
                &Action::Tap { element: 3 },
                &person("Follow", 0),
                &person("Following", 8)
            ),
            "changed: Button \"Follow\" -> \"Following\"; 8 new"
        );
    }

    /// What stands in the place of the control is told as its new state only where it is that
    /// control for certain: not the row that moved up after a deletion, not a row of another
    /// page, not one of several that read alike.
    #[test]
    fn another_control_in_its_place_is_no_change_of_it() {
        let list = |title: &str, rows: &[(&str, Option<&str>)]| {
            let mut all = vec![el(1, Role::StaticText, title, None, 100.0, fp(title))];
            for (n, (label, value)) in (0u32..).zip(rows) {
                let y = 160.0 + 44.0 * f64::from(n);
                // Rows that read alike are told apart by their order.
                let nth = rows
                    .iter()
                    .take(n as usize)
                    .filter(|r| r.0 == *label)
                    .count() as u64;
                all.push(el(2 + n, Role::Cell, label, *value, y, fp(label) + nth));
            }
            screen("com.example.app", all)
        };
        let hold = Action::Tap { element: 2 };
        let mails = ["A", "B", "C", "D", "E", "F", "G", "H", "I"].map(|m| (m, None));
        // The next row moved up, and the other rows are gone from the page.
        let moved = describe_change(
            &hold,
            &list("Inbox", &mails),
            &list("Inbox", &[("B", None)]),
        );
        assert_eq!(moved, "screen changed: 0 new, 8 gone");
        // Another page that has the same title.
        let other = ["K", "L", "M", "N"].map(|m| (m, None));
        let page = describe_change(&hold, &list("Files", &mails), &list("Files", &other));
        assert_eq!(page, "screen changed: 4 new, 9 gone");
        // Another page with another title.
        let page = describe_change(&hold, &list("Files", &mails), &list("Pictures", &other));
        assert_eq!(page, "now in Shop > Pictures");
        // The first of two alarms went, and the second one stands there now.
        let alarms = [
            ("Alarm", Some("7:00")),
            ("Alarm", Some("8:00")),
            ("B", None),
            ("C", None),
            ("D", None),
            ("E", None),
            ("F", None),
            ("G", None),
        ];
        let left = describe_change(
            &hold,
            &list("Alarms", &alarms),
            &list("Alarms", &alarms[1..2]),
        );
        assert_eq!(left, "screen changed: 0 new, 7 gone");
    }

    /// The field a text went into is told first as well when the page got another title with it:
    /// a mail is titled by its subject while one types.
    #[test]
    fn a_typed_field_is_told_with_the_new_title() {
        let draft = |title: &str, subject: Option<&str>| {
            screen(
                "com.apple.mobilemail",
                vec![
                    el(1, Role::NavigationBar, title, None, 60.0, fp(title)),
                    el(2, Role::TextField, "Subject", subject, 200.0, 2),
                ],
            )
        };
        let typed = Action::Type {
            element: Some(2),
            text: "Dinner".into(),
            submit: false,
        };
        assert_eq!(
            describe_change(
                &typed,
                &draft("New Message", None),
                &draft("Dinner", Some("Dinner"))
            ),
            "field now \"Dinner\"; now in Shop > Dinner"
        );
    }

    /// The same step chosen again after rows came above its control: the number it has now is
    /// another control's on the screen the circle began on.
    #[test]
    fn a_change_since_an_earlier_look_finds_the_control_there() {
        let list = |rows: u32, more: &str| {
            let mut all: Vec<Element> = (0..rows)
                .map(|n| {
                    let label = format!("Song {n}");
                    let y = 100.0 + 44.0 * f64::from(n);
                    el(n + 1, Role::Switch, &label, Some("1"), y, fp(&label))
                })
                .collect();
            all.push(el(rows + 1, Role::Button, "More", Some(more), 700.0, 99));
            screen("com.example.app", all)
        };
        let (first, last, mut now) = (list(2, "2"), list(4, "4"), list(5, "5"));
        // Another switch went off meanwhile: it is not what the step is on.
        now.elements[0].value = Some("0".into());
        assert_eq!(
            describe_change_since(&Action::Tap { element: 5 }, &last, &first, &now),
            "changed: Button \"More\" \"2\" -> \"5\"; Switch \"Song 0\" on -> off; new Switch \"Song 2\"; +2 more"
        );
    }
}
