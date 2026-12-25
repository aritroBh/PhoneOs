//! The control of a step: finding it again, and whether it is in the state it was in.

use jarvis_proto::{Element, Role};
use serde::{Deserialize, Serialize};

use super::page::Sight;
use super::{
    hash_words, head_of, is_empty_field, is_false, is_state, messages, name_of, short_hash, texts,
    Look, Own, Part,
};
use crate::flow::fnv1a64;
use crate::request::is_small_word;
use crate::words::{has_number, holds, tokens, words};

/// Difference (points) up to which two frames count as aligned.
const ALIGNED: f64 = 2.0;
/// Gap (points) up to which a text above or below a control belongs to it: about a line.
const CLOSE: f64 = 24.0;
/// Texts beside a control kept as its state.
const MAX_BESIDE: usize = 4;

/// What a step's control looked like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Hash of its name.
    name: u64,
    /// Hash of the row or container around it, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<u64>,
    /// Whether the app drew it or a web page.
    #[serde(default, skip_serializing_if = "Part::is_app")]
    part: Part,
    /// Hash of the first part of a name with several ("Anna" of "Anna, On my way, 9:41"),
    /// where that part is what the request names and the step opened something: the rest of
    /// such a row changes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    head: Option<u64>,
    /// Hash of its state: selected or not, and its value where the value is a state (see
    /// [`state`]). `None` for a text field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state: Option<u64>,
    /// For a text field: whether it was empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    empty: Option<bool>,
    /// Texts beside it that the step made go away, as short hashes: a state that is not
    /// shown on the control ("Off", "2 guests"). They have to be there again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    beside: Vec<u32>,
    /// The step opened another page, so a value that is no state ("HomeNet" beside Wi-Fi) is
    /// only news about what is behind it.
    #[serde(default, skip_serializing_if = "is_false")]
    opens: bool,
    /// Its place among the controls like it, when the request does not name it: then the
    /// place may be what it was chosen by ("the one at the top" in any language), or that
    /// there was no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Place>,
    /// How many other controls held as much of the request as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rivals: Option<u16>,
}

/// The page and the control a step was learned on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The page.
    #[serde(default)]
    pub(crate) page: Sight,
    /// The control, for a step that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mark: Option<Mark>,
}

impl Seen {
    /// At least as many values as this holds when it is stored (`Flow::values`).
    pub(crate) fn values(&self) -> usize {
        let mark = self.mark.as_ref().map_or(0, |m| 14 + m.beside.len());
        2 + self.page.values() + mark
    }

    /// What tells the step's control from others: its name and its row.
    pub(crate) fn control(&self) -> Option<(u64, Option<u64>)> {
        self.mark.as_ref().map(|m| (m.name, m.row))
    }
}

/// The state of a control as it is kept. When the step `opens` another page only a value
/// that is a state counts; of a tab only whether it is selected (its value is a badge).
pub(super) fn state(e: &Element, opens: bool, own: &Own) -> Option<u64> {
    if e.role.is_text_input() {
        return None;
    }
    let value = e
        .value
        .as_deref()
        .filter(|_| e.role != Role::Tab)
        .filter(|v| !opens || is_state(v))
        .map(|v| {
            if is_state(v) {
                v.trim().to_lowercase()
            } else {
                own.kept(v).join(" ")
            }
        });
    Some(fnv1a64(
        format!("{}\u{1}{}", e.selected, value.unwrap_or_default()).as_bytes(),
    ))
}

/// Whether `a` and `b` are drawn as two of a kind: the rows of a list (same column), the
/// tiles of a grid (same size).
fn alike(a: &Element, b: &Element) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= ALIGNED;
    a.role == b.role
        && near(a.frame.width, b.frame.width)
        && (near(a.frame.x, b.frame.x) || near(a.frame.height, b.frame.height))
}

/// Where a control stands among the controls like it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    /// There is none like it.
    Alone,
    /// So many of them stand before it.
    Among(u16),
}

/// How many controls like `target` stand before it, and how many there are.
fn others_like(look: &Look, target: &Element) -> (u16, u16) {
    let count = |before: bool| {
        let n = look
            .screen
            .elements
            .iter()
            .filter(|e| e.index != target.index && alike(e, target))
            .filter(|e| !before || e.index < target.index)
            .count();
        u16::try_from(n).unwrap_or(u16::MAX)
    };
    (count(true), count(false))
}

/// Whether a control belongs to the page itself and is not one of its contents.
fn is_fixed(look: &Look, e: &Element) -> bool {
    e.role == Role::Tab || look.is_in_a_bar(e)
}

/// Whether nothing on the page is like `e`: then it was not chosen among several.
pub(crate) fn is_no_choice(look: &Look, e: &Element) -> bool {
    is_fixed(look, e) || others_like(look, e).1 == 0
}

/// The place of `target` among the controls like it, where that may say something. Which of
/// several switches or fields is meant is said by their names, not by their order.
fn place_of(look: &Look, target: &Element) -> Option<Place> {
    if is_fixed(look, target) || target.role.is_text_input() {
        return None;
    }
    let by_name = matches!(target.role, Role::Switch | Role::Slider | Role::Picker);
    match others_like(look, target) {
        (_, 0) => Some(Place::Alone),
        _ if by_name => None,
        (before, _) => Some(Place::Among(before)),
    }
}

/// Whether the first part of the name of `e` holds something of the request ("Sam Carter, See
/// you!, 9:41" for "tell Sam ...") and no other control's does.
pub(crate) fn is_only_one_called_so(look: &Look, e: &Element, own: &Own) -> bool {
    head_of(name_of(e)).is_some_and(|h| !own.said_by(h).is_empty())
        && rivals(look, e, own, true) == Some(0)
}

/// How many controls of the kind of `target` hold everything of the request that it holds;
/// `None` when it holds nothing of it. With `by_head`, and where the first part of its name
/// holds all of that (the sender of a mail), only the first parts are compared: a mail that
/// mentions Anna is not from her, and that Sam's last message repeats the request does not
/// make him another Sam.
fn rivals(look: &Look, target: &Element, own: &Own, by_head: bool) -> Option<u16> {
    let whole = |e: &Element| own.said_by(&format!("{} {}", name_of(e), look.row(e)));
    let first = |e: &Element| own.said_by(head_of(name_of(e)).unwrap_or(name_of(e)));
    let by_head = by_head || (head_of(name_of(target)).is_some() && first(target) == whole(target));
    let said = |e: &Element| if by_head { first(e) } else { whole(e) };
    let its = said(target);
    if its.is_empty() {
        return None;
    }
    let n = look
        .screen
        .elements
        .iter()
        .filter(|e| e.index != target.index && e.role == target.role)
        .filter(|e| its.is_subset(&said(e)))
        .count();
    Some(u16::try_from(n).unwrap_or(u16::MAX))
}

/// Whether `e` stands beside `target`: in the same row, or right above or below it.
fn is_beside(e: &Element, target: &Element) -> bool {
    let overlap = |a: f64, a_len: f64, b: f64, b_len: f64| a < b + b_len && b < a + a_len;
    let (a, b) = (&e.frame, &target.frame);
    let same_row = overlap(a.y, a.height, b.y, b.height);
    let same_column = overlap(a.x, a.width, b.x, b.width);
    let gap = (a.y - b.max_y()).max(b.y - a.max_y());
    same_row || (same_column && gap <= CLOSE)
}

/// What stood beside `target` and is gone after the step ("Off", "2 guests"): the state the
/// step changed, where the control does not show it itself. Bars are left out: what counts
/// there is not what the step is about.
fn changed_beside(before: &Look, after: &Look, target: &Element, own: &Own) -> Vec<u32> {
    let left = messages(after, own);
    let mut out: Vec<u32> = before
        .screen
        .elements
        .iter()
        .filter(|e| before.around.bars.binary_search(&e.index).is_err())
        .filter(|e| is_beside(e, target))
        .flat_map(texts)
        .map(|t| short_hash("", &own.message(t)))
        .filter(|h| !left.contains(h))
        .collect();
    out.sort_unstable();
    out.dedup();
    out.truncate(MAX_BESIDE);
    out
}

/// Names too common to find a control by when its fingerprint is not there.
const GENERIC_NAMES: &[&str] = &[
    "ok", "done", "continue", "yes", "no", "allow", "delete", "send", "pay", "buy", "confirm",
    "cancel", "next", "back", "close", "save", "submit", "remove", "accept", "agree",
];

/// Words apps write on their buttons, next to [`GENERIC_NAMES`]. They say nothing about the
/// owner or their data, so a stored step may hold them.
const BUTTON_WORDS: &[&str] = &[
    "add", "basket", "call", "cart", "checkout", "choose", "clear", "copy", "create", "edit",
    "filter", "forward", "hide", "home", "join", "leave", "menu", "message", "more", "mute", "new",
    "open", "order", "pause", "photo", "place", "play", "post", "print", "profile", "record",
    "refresh", "reply", "request", "reset", "search", "select", "settings", "share", "show",
    "skip", "sort", "start", "stop", "tap", "trash", "undo", "update", "view",
];
/// Longest text kept of a control's name, in characters.
const MAX_CALLED_CHARS: usize = 60;

/// What the owner may read of the name of `e` (see `FlowStep::called`). `only_head`: the step
/// finds its control by the first part of the name, so only that is said.
pub(crate) fn called(
    e: &Element,
    only_head: bool,
    own: &Own,
    is_owners: impl Fn(&str) -> bool,
) -> String {
    said_of(name_of(e), only_head, own, is_owners)
}

/// [`called`] for a control of this name.
pub(crate) fn said_of(
    name: &str,
    only_head: bool,
    own: &Own,
    is_owners: impl Fn(&str) -> bool,
) -> String {
    let part = head_of(name).filter(|_| only_head).unwrap_or(name);
    let ws = words(part);
    let norms: Vec<String> = ws.iter().map(|w| w.norm.clone()).collect();
    // The words, and whether each may be said; the small ones only in a name said whole.
    let mut out: Vec<(String, bool, bool)> = Vec::new();
    let mut i = 0usize;
    while let Some(w) = ws.get(i) {
        if let Some((slot, n)) = own.value_at(norms.get(i..).unwrap_or_default()) {
            out.push((format!("{{{slot}}}"), true, false));
            i += n;
            continue;
        }
        let small = is_small_word(&w.norm);
        let common =
            GENERIC_NAMES.contains(&w.norm.as_str()) || BUTTON_WORDS.contains(&w.norm.as_str());
        let may = if has_number(&w.norm) {
            own.holds_number(&w.norm)
        } else {
            small || common || is_owners(&w.norm)
        };
        let text = part.get(w.start..w.end).unwrap_or_default().to_owned();
        out.push((text, may, small));
        i += 1;
    }
    let whole = part.len() == name.len() && out.iter().all(|(_, may, _)| *may);
    let mut said = String::new();
    let mut gap = false;
    for (text, may, small) in out {
        if !may || (small && !whole) {
            gap = true;
            continue;
        }
        if said.chars().count() + text.chars().count() > MAX_CALLED_CHARS {
            gap = true;
            break;
        }
        if gap {
            said.push_str("\u{2026} ");
        }
        gap = false;
        said.push_str(&text);
        said.push(' ');
    }
    if said.is_empty() {
        return said;
    }
    if gap || part.len() < name.len() {
        said.push('\u{2026}');
    }
    said.trim_end().to_owned()
}

/// Whether the name of `e` holds the words that `called` tells the owner.
pub(crate) fn is_called(e: &Element, called: &str, own: &Own) -> bool {
    let name = tokens(name_of(e));
    called.split_whitespace().all(|part| {
        let slot = part.strip_prefix('{').and_then(|p| p.strip_suffix('}'));
        match slot.and_then(|n| n.parse().ok()) {
            Some(slot) => {
                let value = own.value(slot);
                !value.is_empty() && holds(&name, value)
            }
            None => tokens(part).iter().all(|w| name.contains(w)),
        }
    })
}

/// Why a control was not found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unfound {
    Missing,
    Several(usize),
}

impl Mark {
    /// The mark of `target`, chosen on `look`, where the step led to `after`. `named`: whether
    /// the request (or the skill) names it.
    pub(crate) fn of(
        look: &Look,
        after: Option<&Look>,
        target: &Element,
        own: &Own,
        named: Named,
    ) -> Self {
        let row = look.row(target);
        let opens = after.is_some_and(|a| look.left_for(a));
        let head = head_of(name_of(target))
            .filter(|_| opens && named != Named::No)
            .filter(|h| named == Named::Head || !own.said_by(h).is_empty())
            .map(|h| hash_words(&own.kept(h)));
        Self {
            name: hash_words(&own.kept(name_of(target))),
            row: (!row.trim().is_empty()).then(|| hash_words(&own.kept(row))),
            part: look.part_of(target),
            state: state(target, opens, own),
            empty: target.role.is_text_input().then(|| is_empty_field(target)),
            beside: after
                .filter(|_| !opens && !target.role.is_text_input())
                .map(|a| changed_beside(look, a, target, own))
                .unwrap_or_default(),
            opens,
            place: place_of(look, target).filter(|_| named == Named::No),
            rivals: rivals(look, target, own, head.is_some()),
            head,
        }
    }

    /// Finds the control on `look`: by its fingerprint, which has to be the only one and
    /// carry the same name; else by kind, name and row, where a value of this run may stand
    /// in the place of the one it was learned with; else, for a row the request names, by
    /// the first part of its name. A web page's control is never the app's, nor the other way
    /// round.
    pub(crate) fn find<'l>(
        &self,
        fingerprint: Option<u64>,
        role: Option<&Role>,
        look: &'l Look,
        own: &Own,
    ) -> Result<&'l Element, Unfound> {
        self.find_anywhere(fingerprint, role, look, own)
            .and_then(|e| {
                let same_part = look.part_of(e) == self.part;
                same_part.then_some(e).ok_or(Unfound::Missing)
            })
    }

    fn find_anywhere<'l>(
        &self,
        fingerprint: Option<u64>,
        role: Option<&Role>,
        look: &'l Look,
        own: &Own,
    ) -> Result<&'l Element, Unfound> {
        let all = &look.screen.elements;
        let same_role = |e: &&Element| role.is_none_or(|r| *r == e.role);
        if let Some(fp) = fingerprint {
            let hits: Vec<&Element> = all.iter().filter(|e| e.fingerprint == fp).collect();
            match hits.as_slice() {
                [] => {}
                [one] if same_role(one) && own.same(self.name, name_of(one)) => return Ok(one),
                [_] => return Err(Unfound::Missing),
                many => return Err(Unfound::Several(many.len())),
            }
        }
        if role.is_none() {
            return Err(Unfound::Missing);
        }
        let hits: Vec<&Element> = all
            .iter()
            .filter(same_role)
            .filter(|e| own.same(self.name, name_of(e)) && self.same_row(look.row(e), own))
            .collect();
        match hits.as_slice() {
            [] => {}
            // Only a name of its own: two letters or more, or a field that is the only one.
            [one] if self.is_specific(one, all) => return Ok(one),
            [_] => return Err(Unfound::Missing),
            many => return Err(Unfound::Several(many.len())),
        }
        let Some(head) = self.head else {
            return Err(Unfound::Missing);
        };
        let hits: Vec<&Element> = all
            .iter()
            .filter(same_role)
            .filter(|e| own.same(head, head_of(name_of(e)).unwrap_or(name_of(e))))
            .collect();
        match hits.as_slice() {
            [] => Err(Unfound::Missing),
            [one] => Ok(one),
            many => Err(Unfound::Several(many.len())),
        }
    }

    fn same_row(&self, row: &str, own: &Own) -> bool {
        match self.row {
            Some(h) => own.same(h, row),
            None => row.trim().is_empty(),
        }
    }

    fn is_specific(&self, e: &Element, all: &[Element]) -> bool {
        let name = name_of(e)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if e.role.is_text_input() && name.is_empty() {
            return all.iter().filter(|o| o.role.is_text_input()).count() == 1;
        }
        name.chars().count() >= 2 && !GENERIC_NAMES.contains(&name.as_str())
    }

    /// Whether the step opened another page.
    pub(crate) fn opens(&self) -> bool {
        self.opens
    }

    /// Whether the control is found by the first part of its name when the rest changed.
    pub(crate) fn goes_by_head(&self) -> bool {
        self.head.is_some()
    }

    /// Whether the step changed something beside the control that has to be there again
    /// before it is taken again.
    pub(crate) fn starts_from_what_is_shown(&self) -> bool {
        !self.beside.is_empty()
    }

    /// Whether `e` on `look` is in the state it was learned in.
    pub(crate) fn same_state(&self, look: &Look, e: &Element, own: &Own) -> bool {
        let empty = e.role.is_text_input().then(|| is_empty_field(e));
        if self.state != state(e, self.opens, own) || self.empty != empty {
            return false;
        }
        if self.beside.is_empty() {
            return true;
        }
        let shown = messages(look, own);
        self.beside.iter().all(|t| shown.contains(t))
    }

    /// Whether nothing else on `look` could be meant as well as `e`: it is no twin, it has
    /// its old place where the place may have been the reason, and no more controls than
    /// then answer to the request's words.
    pub(crate) fn still_the_one(&self, look: &Look, e: &Element, own: &Own) -> bool {
        let rivals = rivals(look, e, own, self.head.is_some());
        !look.is_twin(e)
            && self.place.is_none_or(|p| place_of(look, e) == Some(p))
            && rivals.unwrap_or(0) <= self.rivals.unwrap_or(0)
    }
}

/// Whether the owner's words name a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    /// Its whole name.
    Whole,
    /// The first part of its name.
    Head,
    No,
}

/// See [`Named`]; `is_owners` tells whether a piece of text is made of the owner's words.
pub(crate) fn named(e: &Element, is_owners: impl Fn(&str) -> bool) -> Named {
    if is_owners(name_of(e)) {
        Named::Whole
    } else if head_of(name_of(e)).is_some_and(is_owners) {
        Named::Head
    } else {
        Named::No
    }
}

/// Whether pressing `e` only leads on, to the page `after`: a row, a link or a tab, or a
/// button called like the page it opens. A switch, an entry of a menu and every other button
/// may have done something.
pub(crate) fn leads_on(e: &Element, after: &Look) -> bool {
    let name = name_of(e);
    match e.role {
        Role::Button => after.title().is_some_and(|title| {
            let title = tokens(&title);
            title == tokens(name) || head_of(name).is_some_and(|h| title == tokens(h))
        }),
        _ => e.role != Role::Switch && !e.role.is_menu_item(),
    }
}

/// Whether the name or the row of `e` holds a word of the request that is more than what
/// stands on every app's buttons: the control itself says what is meant ("Mom", "Wi-Fi"),
/// wherever it stands.
pub(crate) fn says_what_is_meant(look: &Look, e: &Element, own: &Own) -> bool {
    let common =
        |w: &str| GENERIC_NAMES.contains(&w) || BUTTON_WORDS.contains(&w) || is_small_word(w);
    texts_of(look, e).iter().any(|text| {
        let rest: Vec<String> = tokens(text).into_iter().filter(|w| !common(w)).collect();
        own.is_mentioned_in(&rest.join(" "))
    })
}

/// Whether pressing `e` on `look` only goes back: a button called Back (a browser has it in a
/// bar of its own, a website on its page), or the one in the navigation bar that is called like
/// the page it leads to.
pub(crate) fn goes_back(look: &Look, e: &Element, after: &Look) -> bool {
    let in_title_bar = look.around.title_bar.binary_search(&e.index).is_ok();
    e.role == Role::Button
        && (tokens(name_of(e)) == ["back"] || (in_title_bar && leads_on(e, after)))
}

/// Every text that belongs to a control: its name and its row.
pub(crate) fn texts_of(look: &Look, e: &Element) -> [String; 2] {
    [name_of(e).to_owned(), look.row(e).to_owned()]
}
