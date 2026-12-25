//! Replaying a learned flow with no model calls, one verified step at a time.
//!
//! A step runs only on a screen that says it still means the same ([`Replayer::next_on`]):
//! the app it was learned in is in front, on the same page and with the same alert or none;
//! its control is there, the only one that could be meant, enabled and in the state it was
//! in; and the page shows of the request what it showed then. After the last step the flow
//! is complete only on a screen that looks like the end of the run that taught it. Whatever
//! else is found hands control back to the model, which goes on from there.
//!
//! Emitted actions use the element numbers of the look they are given, and pass through the
//! same gate as the model's.

use std::collections::BTreeSet;
use std::fmt;

use jarvis_proto::{Action, CompactScreen, Element, Role};

use crate::flow::{place_hash, Bindings, Flow, FlowAction, FlowStep, FlowText};
use crate::look::{is_called, End, Last, Look, Own, Seen, Unfound};
use crate::profile::profile_placeholder;

/// Why a replay stopped and handed control back to the model. Never an error. No variant
/// carries text from a screen: the reason goes into the model's prompt, and what a screen of
/// another day said is nobody's business there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Divergence {
    /// The foreground app is not the one the step was recorded in.
    AppMismatch {
        /// App the step expects.
        expected: String,
        /// App actually in front.
        found: String,
    },
    /// Another page of the app, or an alert that was not (or is no longer) there.
    PageChanged,
    /// No matching control on screen.
    ControlMissing,
    /// More than one control matches, so the right one cannot be told.
    Ambiguous {
        /// How many controls matched.
        matches: usize,
    },
    /// The control is there, but another one could be meant as well, or it has another place
    /// in its list and nothing says what it was chosen for.
    OtherChoice,
    /// The control exists but is disabled.
    ControlDisabled,
    /// The control, or something else on the page the request is about, is in another state
    /// than when the step was learned: a switch that is already on, a field that already
    /// holds text.
    StateChanged,
    /// The step would type into a secure field.
    SecureField,
    /// The step types into the focused field, but nothing is focused.
    NoFocusedField,
    /// The step needs a slot value the task did not provide.
    UnboundSlot {
        /// The slot number.
        slot: u32,
    },
    /// The recording stopped here; the model takes over.
    HandBack {
        /// Reason recorded.
        reason: String,
    },
    /// Every step is done, and the screen does not look like the end of the first run.
    EndChanged,
    /// Every step is done, and what the end looked like is not known.
    EndUnknown,
    /// Every step is done; the request wants an answer, which is on the screen.
    Answer,
    /// The step was recorded before Jarvis kept what tells whether it still fits.
    NotKept,
    /// The stored step is inconsistent (for example a tap without a target).
    Malformed,
}

impl Divergence {
    /// Whether the flow went as far as it was meant to: the rest was always the model's.
    pub fn is_planned(&self) -> bool {
        matches!(
            self,
            Divergence::HandBack { .. } | Divergence::Answer | Divergence::EndUnknown
        )
    }

    /// Whether another look a moment later may show something else (a page still opening).
    pub fn may_settle(&self) -> bool {
        matches!(
            self,
            Divergence::AppMismatch { .. }
                | Divergence::PageChanged
                | Divergence::ControlMissing
                | Divergence::Ambiguous { .. }
                | Divergence::OtherChoice
                | Divergence::ControlDisabled
                | Divergence::StateChanged
                | Divergence::NoFocusedField
                | Divergence::EndChanged
        )
    }

    /// Whether every step of the flow was done.
    pub fn is_at_the_end(&self) -> bool {
        matches!(
            self,
            Divergence::EndChanged | Divergence::EndUnknown | Divergence::Answer
        )
    }
}

impl fmt::Display for Divergence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Divergence::AppMismatch { expected, found } => {
                write!(f, "expected app {expected}, found {found}")
            }
            Divergence::PageChanged => write!(f, "this is another page than the one it knows"),
            Divergence::ControlMissing => write!(f, "the next control is not on this screen"),
            Divergence::Ambiguous { matches } => write!(f, "{matches} controls match"),
            Divergence::OtherChoice => write!(f, "more than one control could be meant here"),
            Divergence::ControlDisabled => write!(f, "the next control is disabled"),
            Divergence::StateChanged => {
                write!(f, "something here is in another state than usual")
            }
            Divergence::SecureField => write!(f, "step would type into a secure field"),
            Divergence::NoFocusedField => write!(f, "no focused field to type into"),
            Divergence::UnboundSlot { slot } => write!(f, "no value for slot {{{slot}}}"),
            Divergence::HandBack { reason } => write!(f, "hand back: {reason}"),
            Divergence::EndChanged => {
                write!(
                    f,
                    "all its steps are done, but the screen looks different than usual"
                )
            }
            Divergence::EndUnknown => write!(f, "all its steps are done"),
            Divergence::Answer => {
                write!(f, "all its steps are done, the answer is on the screen")
            }
            Divergence::NotKept => write!(f, "it was saved by an older version"),
            Divergence::Malformed => write!(f, "stored step is malformed"),
        }
    }
}

/// What to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Execute this action (indices refer to the screen given to `next`).
    Action(Action),
    /// Stop replaying; the model continues from the current screen.
    Diverged {
        /// Why.
        reason: Divergence,
    },
    /// Every step has been replayed, and the screen looks as it did at the end of the run
    /// that taught them.
    Complete,
}

/// Walks a flow's steps. `next_on` is pure; call [`Replayer::done_on`] once the step is
/// confirmed.
#[derive(Clone)]
pub struct Replayer {
    flow: Flow,
    bindings: Bindings,
    own: Own,
    pos: usize,
    /// The look the last step that did something was made on.
    before: Option<Look>,
}

/// Never shows the owner's words.
impl fmt::Debug for Replayer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Replayer")
            .field("flow", &self.flow.id)
            .field("pos", &self.pos)
            .field("steps", &self.flow.steps.len())
            .finish_non_exhaustive()
    }
}

impl Replayer {
    /// Starts at the first step.
    pub fn new(flow: Flow, bindings: Bindings) -> Self {
        Self {
            own: Own::new(&flow.intent_key, &bindings),
            flow,
            bindings,
            pos: 0,
            before: None,
        }
    }

    /// The current step, if any.
    pub fn current_step(&self) -> Option<&FlowStep> {
        self.flow.steps.get(self.pos)
    }

    /// Whether the current step was recorded in the place with this key (see
    /// `FlowStep::place`).
    pub fn was_recorded_in(&self, place: &str) -> bool {
        self.current_step()
            .and_then(|s| s.place.as_deref())
            .is_some_and(|then| then == place_hash(place))
    }

    /// Index of the current step.
    pub fn position(&self) -> usize {
        self.pos
    }

    /// Moves to the next step without a word on where the current one was made.
    pub fn advance(&mut self) {
        self.pos = self.pos.saturating_add(1).min(self.flow.steps.len());
    }

    /// The current step's action, chosen on `look`, was carried out and confirmed: moves to
    /// the next step.
    pub fn done_on(&mut self, look: &Look) {
        let waited = self
            .current_step()
            .is_none_or(|s| matches!(s.action, FlowAction::Wait { .. }));
        if !waited {
            self.before = Some(look.clone());
        }
        self.advance();
    }

    /// Leaves out what `look` does not need:
    ///
    /// * a wait, when the step behind it fits already;
    /// * the answer to an alert that did not come this time (a permission is asked once);
    /// * the app's tab it begins with, when that one is open;
    /// * the way to a page that is open already, because the app was left there
    ///   (`FlowStep::starts_here`).
    ///
    /// Nothing else: what is left out never did what the task is about, and the step it goes
    /// on with has to fit like any other.
    pub fn go_on_from(&mut self, look: &Look) {
        let was = self.pos;
        let steps = &self.flow.steps;
        let behind_waits = |from: usize| {
            let is_wait = |s: &&FlowStep| matches!(s.action, FlowAction::Wait { .. });
            from + steps.iter().skip(from).take_while(is_wait).count()
        };
        let on_alert = |at: usize| {
            let seen = steps.get(at).and_then(|s| s.seen.as_ref());
            seen.is_some_and(|s| s.page.is_in_front())
        };
        // The tab the routine begins with is open already.
        let is_open_tab = |at: usize| {
            let first = steps.iter().take(at).all(|s| !s.action.acts_on_screen());
            let tab = steps.get(at).filter(|s| first && s.role == Some(Role::Tab));
            let mark = tab.and_then(|s| Some((s, s.seen.as_ref()?.mark.as_ref()?)));
            mark.and_then(|(s, m)| m.find(s.fingerprint, s.role.as_ref(), look, &self.own).ok())
                .is_some_and(|e| e.selected && look.is_in_a_bar(e))
        };
        let mut next = behind_waits(was);
        let mut places = vec![next];
        while !look.around.front && (on_alert(next) || is_open_tab(next)) {
            next = behind_waits(next + 1);
            places.push(next);
        }
        let further = steps.iter().enumerate().skip(next + 1);
        places.extend(further.filter(|(_, s)| s.starts_here).map(|(i, _)| i));
        if self.flow.end.as_ref().is_some_and(End::is_told) {
            places.push(steps.len());
        }
        let found = places.into_iter().find(|at| {
            self.pos = *at;
            match self.next_on(look) {
                Next::Action(_) | Next::Complete => true,
                Next::Diverged { reason } => {
                    matches!(reason, Divergence::Answer | Divergence::HandBack { .. })
                }
            }
        });
        self.pos = found.unwrap_or(was);
    }

    /// [`Replayer::next_on`] a screen of which nothing but the element list is known.
    pub fn next(&self, screen: &CompactScreen) -> Next {
        self.next_on(&Look::plain(screen))
    }

    /// The action for the current step on `look`, or why the replay must stop.
    pub fn next_on(&self, look: &Look) -> Next {
        let found = match self.current_step() {
            Some(step) => self.resolve_step(step, look).map(Next::Action),
            None => self.at_the_end(look).map(|()| Next::Complete),
        };
        found.unwrap_or_else(|reason| Next::Diverged { reason })
    }

    /// Whether nothing was done yet that needs the screen: opening an app may start from
    /// anywhere.
    fn is_start(&self) -> bool {
        self.flow
            .steps
            .iter()
            .take(self.pos)
            .all(|s| !s.action.acts_on_screen())
    }

    /// The slots whose value the steps so far have typed.
    fn typed(&self) -> BTreeSet<u32> {
        let steps = self.flow.steps.iter().take(self.pos);
        steps
            .filter_map(|s| match &s.action {
                FlowAction::Type {
                    text: FlowText::Slot { slot },
                    ..
                } => Some(*slot),
                _ => None,
            })
            .collect()
    }

    fn at_the_end(&self, look: &Look) -> Result<(), Divergence> {
        let end = self.flow.end.as_ref().ok_or(Divergence::EndUnknown)?;
        let last = self
            .flow
            .steps
            .iter()
            .rev()
            .find(|s| !matches!(s.action, FlowAction::Wait { .. }))
            .ok_or(Divergence::Malformed)?;
        let as_then = if self.flow.asks {
            end.is_the_page(look, &self.own)
        } else if end.is_just_there(look) {
            true
        } else {
            // Nothing was done when the app was left on the page of the end.
            let before = self.before.as_ref().unwrap_or(look);
            end.is(
                look,
                Last {
                    before,
                    mark: last.seen.as_ref().and_then(|s| s.mark.as_ref()),
                    fingerprint: last.fingerprint,
                    role: last.role.as_ref(),
                    risky: false,
                },
                &self.own,
            )
        };
        if !as_then {
            return Err(Divergence::EndChanged);
        }
        if self.flow.asks {
            return Err(Divergence::Answer);
        }
        Ok(())
    }

    /// The control of `step` on `look`, in the state and the place it was learned in.
    fn target<'l>(
        &self,
        step: &FlowStep,
        seen: &Seen,
        look: &'l Look,
    ) -> Result<Option<&'l Element>, Divergence> {
        let Some(mark) = &seen.mark else {
            let known = step.fingerprint.is_some() || step.action.needs_target();
            return if known {
                Err(Divergence::Malformed)
            } else {
                Ok(None)
            };
        };
        let e = mark
            .find(step.fingerprint, step.role.as_ref(), look, &self.own)
            .map_err(|why| match why {
                Unfound::Missing => Divergence::ControlMissing,
                Unfound::Several(matches) => Divergence::Ambiguous { matches },
            })?;
        if !is_called(e, &step.called, &self.own) {
            return Err(Divergence::ControlMissing);
        }
        if e.secure && matches!(step.action, FlowAction::Type { .. }) {
            return Err(Divergence::SecureField);
        }
        let drag = matches!(
            step.action,
            FlowAction::Scroll { .. } | FlowAction::Swipe { .. }
        );
        if !drag && !e.enabled {
            return Err(Divergence::ControlDisabled);
        }
        if !drag && !mark.same_state(look, e, &self.own) {
            return Err(Divergence::StateChanged);
        }
        if !mark.still_the_one(look, e, &self.own) {
            return Err(Divergence::OtherChoice);
        }
        Ok(Some(e))
    }

    fn resolve_step(&self, step: &FlowStep, look: &Look) -> Result<Action, Divergence> {
        if let FlowAction::HandBack { reason } = &step.action {
            return Err(Divergence::HandBack {
                reason: reason.clone(),
            });
        }
        let screen = &look.screen;
        let free = matches!(step.action, FlowAction::Wait { .. })
            || (!step.action.acts_on_screen() && self.is_start());
        let mut target = None;
        if !free {
            if screen.app_bundle_id != step.app_bundle_id {
                return Err(Divergence::AppMismatch {
                    expected: step.app_bundle_id.clone(),
                    found: screen.app_bundle_id.clone(),
                });
            }
            let seen = step.seen.as_ref().ok_or(Divergence::NotKept)?;
            // The app's own tabs lead to their pages from wherever it was left.
            if self.is_start() && step.role == Some(Role::Tab) && !look.around.front {
                let tab = self.target(step, seen, look)?;
                if let Some(e) = tab.filter(|e| look.is_in_a_bar(e)) {
                    return Ok(Action::Tap { element: e.index });
                }
            }
            let read = seen.page.as_read(look);
            if !seen.page.is_page(&read, &self.own) {
                return Err(Divergence::PageChanged);
            }
            target = self.target(step, seen, look)?;
            if !seen.page.shows_the_same(&read, &self.own, &self.typed())
                || !seen.page.says_the_same(&read, &self.own)
            {
                return Err(Divergence::PageChanged);
            }
            if !seen.page.is_in_the_same_state(&read, &self.own, false)
                || !seen.page.is_filled_the_same(&read, &self.own)
            {
                return Err(Divergence::StateChanged);
            }
        }
        let element = target.map(|e| e.index);
        let on = element.ok_or(Divergence::Malformed);
        Ok(match &step.action {
            FlowAction::Tap => Action::Tap { element: on? },
            FlowAction::LongPress { duration_ms } => Action::LongPress {
                element: on?,
                duration_ms: *duration_ms,
            },
            FlowAction::Clear => Action::Clear { element: on? },
            FlowAction::Type { text, submit } => {
                if target.is_none() {
                    if screen.elements.iter().any(|e| e.focused && e.secure) {
                        return Err(Divergence::SecureField);
                    }
                    if !screen.keyboard_visible && !screen.elements.iter().any(|e| e.focused) {
                        return Err(Divergence::NoFocusedField);
                    }
                }
                let text = match text {
                    FlowText::Literal { text } => text.clone(),
                    FlowText::Slot { slot } => self
                        .bindings
                        .get(slot)
                        .cloned()
                        .ok_or(Divergence::UnboundSlot { slot: *slot })?,
                    FlowText::Profile { key } => profile_placeholder(key),
                };
                Action::Type {
                    element,
                    text,
                    submit: *submit,
                }
            }
            FlowAction::Scroll { direction } => Action::Scroll {
                direction: *direction,
                element,
            },
            FlowAction::Swipe { direction } => Action::Swipe {
                direction: *direction,
                element,
            },
            FlowAction::PressHome => Action::PressHome,
            FlowAction::OpenApp { app } => Action::OpenApp { app: app.clone() },
            FlowAction::OpenUrl { url } => Action::OpenUrl { url: url.clone() },
            FlowAction::Wait { ms } => Action::Wait { ms: *ms },
            FlowAction::HandBack { reason } => {
                return Err(Divergence::HandBack {
                    reason: reason.clone(),
                })
            }
        })
    }
}
