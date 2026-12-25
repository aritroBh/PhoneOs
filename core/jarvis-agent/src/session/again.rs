//! A step the owner said yes to, on a page that has changed since the question (REAL-5 of the
//! review of 25 December 2026, `docs/reviews/2026-12-24/real-tasks.md`).
//!
//! A yes holds for the very screen it was given on ([`Session::recheck_approved`]): the owner
//! was shown what the step does there. Two questions are not about that. "Let Jarvis act in
//! Settings?" asks whether Jarvis may act in an app at all, and Rule T's own question whether
//! what was read elsewhere may reach this place. On a real iPhone such a yes was thrown away
//! because a row "Optimizing Search and Siri" had come in above "General", or because the
//! photos of a list had arrived, and after three of them the run was over.
//!
//! Why it is safe to go on: the yes is used for nothing but what it was about. The step is
//! decided anew on the screen in front, by everything that decides a step the model chooses
//! there (what it does, the text it types, which places its input reaches, what covers it).
//! It is sent only where the model could have chosen it on this screen and nobody would have
//! been asked, so a page gains no step that it could not have had without this rule. What is
//! left to make sure of is that it is still the step the model chose, and that its control is
//! not another one of the same name: "Open" under the next file, "Add" under another product.
//! [`Session::same_control_now`] says so, and its answer is "no" wherever it is not certain.

use std::collections::BTreeSet;
use std::sync::Arc;

use jarvis_memory::Look;
use jarvis_proto::{Action, Element, RiskCategory, Role, Screen, UiNode};
use jarvis_safety::{is_launcher, lies_over_the_page, FlowContext, ScreenSource};

use super::{planned_point, Prepared, Session};
use crate::state::{ApprovalLook, Pending, Stage};

/// Rows above and below a control that say what it is about: as many as have to be the same
/// for a row to keep its number in the conversation (`crate::conversation`). "Milk", "$3", then
/// "Add": it is said mostly above.
const ABOVE: usize = 3;
const BELOW: usize = 1;

impl Session {
    /// The step of `look`, decided and planned on the screen in front, when the owner's yes
    /// still counts for it there although the screen is another one:
    ///
    /// - they were asked about the first use of an app, or about what was read elsewhere, and
    ///   about nothing else. A question about what the step does (sending, paying, deleting,
    ///   a setting, a password, anything unclear) never comes here, nor does a Return, which
    ///   sends what is in its field, nor a step of a sign-in;
    /// - it is another screen. On the very one that was asked on
    ///   ([`Self::recheck_approved`]) something else stands against the step, and still does;
    /// - the step names a control, and the same one is there ([`Self::same_control_now`]), and
    ///   what is sent starts on it (a swipe of a small text can start beside it);
    /// - no alert, sheet, popover or menu is up, then or now: with one the tree holds two
    ///   layers, and it does not say which of them a row belongs to;
    /// - it is not on the Home Screen or in Spotlight, where a press launches what it hits
    ///   (their approvals have a reduced record of their own, `jarvis_safety::home_bound`);
    /// - what is new there is not the late effect of the same step done before;
    /// - deciding it here refuses nothing, its input goes to the same places, and no place came
    ///   on the screen or went (FLO-5). A place that cannot be told
    ///   ([`FlowContext::undecidable`]) is never the same. In a task in which
    ///   the owner allowed a sign-in every step is held to its screen: that yes covers a
    ///   button too, and is not to be stretched along with this one.
    ///
    /// So nobody is to be asked about the step itself, neither there (`Pending::asked`) nor
    /// here. Only where another question was to follow this answer (`ApprovalLook::asks_next`)
    /// may it ask here: that one is then asked about the control where it is now, written on
    /// this screen like every question, and its answer holds for this screen alone. When it was
    /// to follow and nothing asks here any more, the step is not sent.
    pub(super) fn found_again(&self, look: &ApprovalLook) -> Option<(Action, Prepared)> {
        let asked = &look.pending;
        let answered = look.approved.as_ref();
        let about_the_step =
            answered.is_some_and(|a| !a.flow_only && a.category != RiskCategory::FirstUse);
        let bare =
            |tree: &Option<Arc<Screen>>| tree.as_ref().is_some_and(|t| !lies_over_the_page(t));
        if about_the_step
            || self.as_asked(asked)
            || self.places.every() != look.on
            || asked.stage == Stage::Return
            || asked.secret.is_some()
            || !self.sign_ins.is_empty()
            || self.current.source != ScreenSource::Typed
            || is_launcher(&self.current.screen.app_bundle_id)
            || asked.places.iter().any(FlowContext::undecidable)
            || !bare(&asked.bound_raw)
            || !bare(&self.current.raw)
        {
            return None;
        }
        let done_before = self.tried_step(asked);
        if self.evidence.came_late(&done_before, &self.current.screen) {
            return None;
        }
        let mut action = asked.action.clone();
        let target = action.element_mut()?;
        *target = self.same_control_now(asked, *target)?;
        let control = self.current.screen.get(*target)?.frame;
        let mut prepared = self.prepare(&action, asked.source).ok()?;
        let step = match &mut prepared {
            Prepared::Execute(step) if asked.asked.is_none() => step,
            Prepared::Confirm(step, _) if look.asks_next.is_some() => step,
            _ => return None,
        };
        // The model knows the row by the number it chose it by.
        step.described.clone_from(&asked.described);
        let starts_on_it = planned_point(&step.exec).is_some_and(|p| control.contains(p));
        (step.places == asked.places && starts_on_it).then_some((action, prepared))
    }

    /// The number on the screen in front of the control that was `index` when `asked` was
    /// asked, if it is the same one for certain:
    ///
    /// - on the same page ([`Look::is_the_page_of`]), of which at least half of the rows are
    ///   still there (the conversation's measure of a page, `crate::conversation`);
    /// - with a name, and the only control of its kind and name, then and now;
    /// - with the same identity (`Element::fingerprint`: identifier, the row around it, its
    ///   place in the tree), the same words and the same state;
    /// - among the same rows ([`Self::is_about_the_same`]).
    ///
    /// Its place on the screen and its number may be others: the step goes to where it is.
    fn same_control_now(&self, asked: &Pending, index: u32) -> Option<u32> {
        let was = Look {
            screen: asked.before.clone(),
            around: asked.around.clone(),
        };
        let is = self.current.look();
        let then = was.screen.get(index)?;
        let now = is.screen.find_by_fingerprint(then.fingerprint)?;
        let same = now.role == then.role
            && now.label == then.label
            && now.value == then.value
            && now.placeholder == then.placeholder
            && now.enabled == then.enabled
            && now.selected == then.selected
            && now.secure == then.secure;
        let rows = |look: &Look| -> BTreeSet<String> {
            let names = look.screen.elements.iter().map(name);
            names.filter(|n| !n.is_empty()).collect()
        };
        let (before, after) = (rows(&was), rows(&is));
        (same
            && !name(then).is_empty()
            && is_the_only_one(&was, then)
            && is_the_only_one(&is, now)
            && was.is_the_page_of(&is)
            && before.intersection(&after).count() * 2 >= before.len()
            && self.is_about_the_same(asked, (&was, then), (&is, now)))
        .then_some(now.index)
    }

    /// Whether the control `now` stands for what `then` stood for. What "Add" adds is said by
    /// the rows around it, and mostly above it. They are the same rows
    ///
    /// - when the [`ABOVE`] rows above it and the one below are the same, and none further up
    ///   is gone (it may have been the name of a long entry). New ones may have come in there;
    /// - or in a list whose rows are buttons the app itself tells apart, such as Settings
    ///   ([`buttons_told_apart`]): there a row is about nothing but itself, and rows may have
    ///   come or gone next to it too. Not when the first row is another one: then the list was
    ///   scrolled, and what is out of sight cannot be compared.
    ///
    /// Of content with nothing above it nobody can tell.
    fn is_about_the_same(
        &self,
        asked: &Pending,
        then: (&Look, &Element),
        now: (&Look, &Element),
    ) -> bool {
        let names = |rows: &[&Element]| rows.iter().map(|e| name(e)).collect::<Vec<_>>();
        let first = |rows: &[String], n: usize| rows.iter().take(n).cloned().collect::<Vec<_>>();
        let (above_then, above) = (beside(then, true), beside(now, true));
        let (before, after) = (names(&above_then), names(&above));
        let none_went = in_order(&before, &after);
        let (below_then, below) = (names(&beside(then, false)), names(&beside(now, false)));
        if none_went
            && first(&before, ABOVE) == first(&after, ABOVE)
            && first(&below_then, BELOW) == first(&below, BELOW)
        {
            return !before.is_empty() || in_a_bar(now);
        }
        // The control and the row right above it are such buttons.
        let in_a_list = |tree: &Option<Arc<Screen>>, control: &Element, above: &[&Element]| {
            let list = tree.as_deref().map(buttons_told_apart).unwrap_or_default();
            let is_one = |e: &Element| e.role == Role::Button && list.contains(&name(e));
            is_one(control) && above.first().is_some_and(|e| is_one(e))
        };
        in_a_list(&asked.bound_raw, then.1, &above_then)
            && in_a_list(&self.current.raw, now.1, &above)
            && before.last() == after.last()
            && (none_went || in_order(&after, &before))
    }
}

/// The names (in small letters) of the buttons that fill a cell of a list, when the app itself
/// tells its rows apart: every button in a cell has an identifier no other one has. In a list
/// of entries ("Milk", "Add", "Eggs", "Add") the buttons of one kind share theirs, or it names
/// the entry, and then another entry's "Add" is another control.
///
/// (Not told apart from Settings: entries whose names are buttons with identifiers of their
/// own, and whose only "Add" goes from one entry to another one that comes in right above it
/// in the same seconds. What would be pressed is a control the model may press unasked.)
fn buttons_told_apart(screen: &Screen) -> BTreeSet<String> {
    let (mut names, mut identifiers) = (BTreeSet::new(), BTreeSet::new());
    for (buttons, words) in cells(screen) {
        for b in &buttons {
            match b.identifier.as_deref() {
                Some(own) if !own.trim().is_empty() && identifiers.insert(own) => {}
                _ => return BTreeSet::new(),
            }
        }
        if let ([only], false) = (buttons.as_slice(), words) {
            names.extend(only.label.as_deref().map(|l| l.trim().to_lowercase()));
        }
    }
    names
}

/// The cells of the lists of `screen`: the buttons in each, and whether it says anything
/// beside them.
pub(super) fn cells(screen: &Screen) -> Vec<(Vec<&UiNode>, bool)> {
    let mut found = Vec::new();
    let mut open = vec![&screen.root];
    while let Some(node) = open.pop() {
        if node.role != Role::Cell {
            open.extend(&node.children);
            continue;
        }
        let (mut buttons, mut words) = (Vec::new(), false);
        let mut inside = vec![node];
        while let Some(n) = inside.pop() {
            if n.role == Role::Button {
                buttons.push(n);
                continue;
            }
            words |= n.label.as_deref().is_some_and(|l| !l.trim().is_empty());
            inside.extend(&n.children);
        }
        found.push((buttons, words));
    }
    found
}

/// The name of a control or a row in small letters: its label, or a field's placeholder.
fn name(e: &Element) -> String {
    let label = e.label.trim();
    let own = match e.placeholder.as_deref() {
        Some(p) if label.is_empty() => p.trim(),
        _ => label,
    };
    own.to_lowercase()
}

/// Whether no other control of the kind of `e` has its name, listed or not.
fn is_the_only_one(look: &Look, e: &Element) -> bool {
    let twin = look.around.twins.binary_search(&e.index).is_ok();
    let alike = |o: &&Element| o.role == e.role && name(o) == name(e);
    !twin && look.screen.elements.iter().filter(alike).count() == 1
}

/// Whether a control is in a bar.
fn in_a_bar((look, e): (&Look, &Element)) -> bool {
    look.around.bars.binary_search(&e.index).is_ok()
}

/// The rows with a name `above` or below a control, the nearest first: for one in a bar the
/// others in bars, for any other one those of the page (what a bar floats over is listed
/// between its buttons).
fn beside<'l>((look, e): (&'l Look, &Element), above: bool) -> Vec<&'l Element> {
    let bar = in_a_bar((look, e));
    let is_there = |o: &&Element| match above {
        true => o.index < e.index,
        false => o.index > e.index,
    };
    let rows = look.screen.elements.iter().filter(is_there);
    let mut rows: Vec<&Element> = rows
        .filter(|o| in_a_bar((look, o)) == bar && !name(o).is_empty())
        .collect();
    if above {
        rows.reverse();
    }
    rows
}

/// Whether all of `part` stand in `whole`, in this order.
fn in_order(part: &[String], whole: &[String]) -> bool {
    let mut rest = whole.iter();
    part.iter().all(|p| rest.any(|w| w == p))
}
