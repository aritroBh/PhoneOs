//! A step that was left out because the screen had moved on before it, and the `done` after it
//! (REAL-6 of the review of 25 December 2026, `docs/reviews/2026-12-24/real-tasks.md`).
//!
//! "The blue kettle costs 34.90 euros." was right, and the run was called failed. A tap on the
//! address field had been left out because the page had just arrived, and the model then read
//! the answer on that page. After a failed step `crate::evidence` takes no `done` for a
//! success, and that is right for a deed: a message that was not sent, a contact that was not
//! saved. A step that only leads somewhere is none. All it could have brought is another
//! screen to read, and what the model says is about the screen it was shown instead.
//!
//! Why it is safe: such a step takes nothing back, it only adds no doubt of its own. What spoke
//! against a `done` before it still does (an earlier failure, a no of the owner's, a step whose
//! result nobody knows). It is told as not done, counts among the failures that end a task and
//! teaches no routine, as before. And a step is taken for one of these only where that can be
//! told ([`only_leads`]); every other one counts as it did.

use jarvis_memory::{asks_for_a_deed, Look};
use jarvis_proto::{Action, CompactScreen, Direction, Element, RiskCategory, Role, Screen, UiNode};
use jarvis_safety::{says_it_confirms, says_it_navigates, InputKind};

use super::again::cells;
use super::{toggles, Current, Session};
use crate::state::{Pending, Stage};

impl Session {
    /// A step that was not sent, because the screen had moved on before it: a failed step like
    /// any other ([`Session::record_failure`]), but where it only leads somewhere it does not
    /// speak against a `done`.
    pub(super) fn record_left_out(&mut self, pending: &Pending, result: &str) {
        if !self.only_led(pending) {
            return self.record_failure(pending, result);
        }
        self.budget.record_failure();
        self.recorder.step_failed();
        self.did_not_work(pending, result);
    }

    /// Whether `pending`, of which nothing was sent, would only have led somewhere.
    pub(super) fn only_led(&self, pending: &Pending) -> bool {
        let risk = self.tried_step(pending).risk;
        let look = Look {
            screen: pending.before.clone(),
            around: pending.around.clone(),
        };
        pending.stage == Stage::Whole
            && only_leads(&pending.gate, risk, &look, pending.bound_raw.as_deref())
    }
}

impl Current {
    /// [`only_leads`] for an action chosen on this look.
    pub(super) fn only_leads(&self, action: &Action) -> bool {
        let risk = jarvis_safety::classify_from(action, &self.screen, None, self.source);
        only_leads(action, risk, &self.look(), self.raw.as_deref())
    }
}

/// Whether `action`, chosen on `look` (with the raw tree `raw`), only leads somewhere. `risk`:
/// its category there.
///
/// - A wait, and a scroll up or down that works no control. (A swipe counts where such a
///   scroll would. Over a row, a slider or a picker it may change what it touches, and a
///   sideways one works any row that lies in its way.)
/// - A tap that nobody would be asked about ([`leads`]).
///
/// Nothing else: a long press opens a menu or does something; `type` and `clear` are about
/// their text; whoever wanted an app or a web page opened has not got it.
fn only_leads(action: &Action, risk: RiskCategory, look: &Look, raw: Option<&Screen>) -> bool {
    let screen: &CompactScreen = &look.screen;
    risk == RiskCategory::None
        && match action {
            Action::Wait { .. } => true,
            Action::Scroll { direction, element } | Action::Swipe { direction, element } => {
                let scroll = Action::Scroll {
                    direction: *direction,
                    element: *element,
                };
                let sideways = matches!(direction, Direction::Left | Direction::Right);
                !sideways && InputKind::of(&scroll, screen) == InputKind::Scroll
            }
            Action::Tap { element } => screen.get(*element).is_some_and(|e| leads(e, look, raw)),
            _ => false,
        }
}

/// Whether a tap on `e` only leads somewhere: into a text field, to a tab of the tab bar, back
/// or away ("Back", "Close", "Edit", "Search"), along a link, or into a row of a list (a cell,
/// or the button that fills one). Not a row or a link whose words ask for a deed ("Add to
/// Favourites", "Mark as read") or confirm one ("Done"), nor a row of a list in which one is
/// chosen ("5 minutes" with a tick).
///
/// Of any other button nobody can tell ("Follow"), a switch or an entry of a menu changes
/// something, and a password's field is the owner's.
fn leads(e: &Element, look: &Look, raw: Option<&Screen>) -> bool {
    let name = e.label.trim();
    let asks_nothing = || {
        let mut others = look.screen.elements.iter();
        let choice = others.any(|o| o.selected && matches!(o.role, Role::Button | Role::Cell));
        !name.is_empty() && !says_it_confirms(name) && !asks_for_a_deed(name) && !choice
    };
    match e.role {
        _ if e.secure || toggles(e) => false,
        Role::TextField | Role::TextView | Role::SearchField => true,
        Role::Cell | Role::Link => asks_nothing(),
        Role::Button | Role::Tab => {
            says_it_navigates(name)
                || look.screen.cues.back == Some(e.index)
                || raw.is_some_and(|s| is_a_tab(s, e) || (asks_nothing() && fills_a_cell(s, e)))
        }
        _ => false,
    }
}

/// Whether the node `n` is the button `e`.
fn is_it(n: &UiNode, e: &Element) -> bool {
    let same_name = n
        .label
        .as_deref()
        .is_some_and(|l| l.trim() == e.label.trim());
    same_name && n.frame.contains(e.frame.center())
}

/// Whether `e` is a button that is all its cell of a list shows: a row of Settings.
fn fills_a_cell(screen: &Screen, e: &Element) -> bool {
    let row = |(buttons, words): &(Vec<&UiNode>, bool)| matches!(buttons.as_slice(), [only] if !words && is_it(only, e));
    cells(screen).iter().any(row)
}

/// Whether `e` is a button of the tab bar.
fn is_a_tab(screen: &Screen, e: &Element) -> bool {
    let mut open = vec![(&screen.root, false)];
    while let Some((n, inside)) = open.pop() {
        if inside && is_it(n, e) {
            return true;
        }
        let inside = inside || n.role == Role::TabBar;
        open.extend(n.children.iter().map(|c| (c, inside)));
    }
    false
}
