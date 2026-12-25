//! Learned routines in a running session: replaying a stored one, handing over to the model,
//! and learning from the run afterwards. What is learned and when a step still fits is
//! decided in `jarvis-memory` (`Recorder::finish`, `Replayer::next_on`); here it is tied to
//! the session's looks, notes and counts.
//!
//! A replayed step takes exactly the way of a model's action ([`Session::propose`]): budget,
//! gate, questions, verification. When it does not fit, the model goes on from the screen in
//! front; its history holds the steps already done, marked `(saved)`.

use std::sync::Arc;

use jarvis_memory::{
    placeholder_key, Around, Divergence, Flow, Look, Next, Recorder, Replayer, Request, Site,
};
use jarvis_observe::CompactView;
use jarvis_proto::{Action, BarNode, Event, OutcomeStatus, Role, RunnerCommand};
use jarvis_safety::{FlowContext, ScreenPlaces};

use super::{Current, LockSignal, Out, Session, VERIFY_SETTLE_MS};
use crate::prompt;
use crate::state::{Chosen, ObservePurpose, Pending, Source, State};

/// What a replay says about its routine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Fit {
    /// It is still running, or went to its end.
    #[default]
    Good,
    /// It went as far as it was meant to, and the rest is always the model's.
    Planned,
    /// It did not fit here.
    Missed,
    /// Something else came in between (the phone locked, a screen that could not be read):
    /// nothing is known.
    Unknown,
}

/// A raw node and the end of its subtree.
type Span = (u32, u32);

/// Those of `spans` that lie in no other of them, and those that lie in one of these, but in no
/// third.
fn outer_and_inner(mut spans: Vec<Span>) -> (Vec<Span>, Vec<Span>) {
    spans.sort_unstable();
    let (mut outer, mut inner): (Vec<Span>, Vec<Span>) = (Vec::new(), Vec::new());
    for span in spans {
        let is_past = |last: Option<&Span>| last.is_none_or(|(_, end)| span.0 >= *end);
        if is_past(outer.last()) {
            outer.push(span);
        } else if is_past(inner.last()) {
            inner.push(span);
        }
    }
    (outer, inner)
}

/// What only the raw tree tells about the listed elements, for the routines. `places` are those
/// of the same observation.
pub(super) fn around(view: &mut CompactView, places: &ScreenPlaces) -> Around {
    let span = |node: u32| {
        let end = usize::try_from(node).ok().and_then(|n| view.ends.get(n));
        (node, end.copied().unwrap_or(0))
    };
    // The elements whose raw node lies in one of `spans`, of which none holds another; the
    // node a span starts with counts when `itself`.
    let within = |spans: &[Span], itself: bool| -> Vec<u32> {
        let is_in = |node: u32| {
            let next = spans.partition_point(|(from, _)| *from <= node);
            let span = next.checked_sub(1).and_then(|i| spans.get(i));
            span.is_some_and(|(from, end)| node < *end && (itself || node != *from))
        };
        let listed = view.screen.elements.iter().zip(&view.sources);
        listed
            .filter(|(_, source)| is_in(**source))
            .map(|(e, _)| e.index)
            .collect()
    };
    let bars = |only_navigation: bool| -> Vec<u32> {
        let wanted = |b: &&BarNode| !only_navigation || b.role == Role::NavigationBar;
        let spans = view.bars.iter().filter(wanted).map(|b| span(b.node));
        within(&outer_and_inner(spans.collect()).0, false)
    };
    let (pages, frames) = outer_and_inner(view.webviews.iter().map(|n| span(*n)).collect());
    let site = match places.embedded().unwrap_or(places.base()) {
        site @ FlowContext::Site { .. } => Site::Of(site.key().into()),
        FlowContext::SiteUnreadable(_) => Site::Unread,
        _ => Site::None,
    };
    Around {
        title_bar: bars(true),
        bars: bars(false),
        web: within(&pages, true),
        frames: within(&frames, true),
        site,
        front: view.front.is_some(),
        twins: std::mem::take(&mut view.twins),
        rows: std::mem::take(&mut view.rows),
    }
}

impl Current {
    /// This observation as a routine reads it.
    pub(super) fn look(&self) -> Look {
        Look {
            screen: self.screen.clone(),
            around: self.around.clone(),
        }
    }
}

impl Session {
    /// The request of this task, for finding a routine and for learning one.
    pub(super) fn request(
        task: &jarvis_proto::TaskSpec,
        config: &jarvis_proto::SessionConfig,
    ) -> Request {
        let request = Request::new(task.text.clone())
            .with_apps(config.known_apps.iter().map(|a| a.name.as_str()))
            .wanting_answer(task.wants_answer);
        match &config.skill {
            Some(skill) => request.under_skill(skill),
            None => request,
        }
    }

    /// Looks for a routine learned for this request; not for one that points back at the request
    /// before it, whose words meant something else the last time.
    pub(super) fn start_routine(&mut self) {
        if self.before.is_some() {
            return;
        }
        let request = Self::request(&self.task, &self.config);
        if let Some((flow, values)) = self.memory.flows.find_for(&request) {
            self.replayed_flow = Some(flow.id.clone());
            self.replay = Some(Replayer::new(flow, values));
        }
    }

    /// The routine's next step on the current screen, while one is replayed. `None`: the
    /// model decides.
    pub(super) fn routine_step(&mut self, now: u64) -> Option<Out> {
        // A learned flow is not replayed on a screen Jarvis could not read completely (what
        // it matches the step against is only part of the screen): the replay stops there
        // and the model decides, through the incomplete-screen rules.
        if self.replay.is_some()
            && jarvis_safety::incomplete(&self.current.screen, self.current.source)
        {
            self.hand_over("the screen could not be read completely", Fit::Unknown);
        }
        let look = self.current.look();
        let replayer = self.replay.as_mut()?;
        replayer.go_on_from(&look);
        match replayer.next_on(&look) {
            Next::Action(action) => Some(self.propose(now, action, Source::Replay)),
            Next::Complete if self.task.wants_answer => {
                self.hand_over_for(&Divergence::Answer);
                None
            }
            Next::Complete => {
                Some(self.finish(now, OutcomeStatus::Success, "Done (saved routine)."))
            }
            Next::Diverged { reason } => {
                // The last step may still be taking effect: a page that opens, a spinner.
                let at = replayer.position();
                if at > 0 && reason.may_settle() && self.routine_settled != Some(at) {
                    self.routine_settled = Some(at);
                    if let Some(out) = self.routine_settle() {
                        return Some(out);
                    }
                }
                self.hand_over_for(&reason);
                None
            }
        }
    }

    /// A settle wait before one more look at a screen the routine's next step does not fit
    /// (or that is not its end). `None` when no look is allowed now (`look_chosen`).
    fn routine_settle(&mut self) -> Option<Out> {
        if self.restricted() {
            return None;
        }
        self.state = State::AwaitingRoutineWait;
        Some(self.emit(
            RunnerCommand::Wait {
                ms: VERIFY_SETTLE_MS,
            },
            None,
        ))
    }

    /// Whether `action` types something that is neither in the request nor a profile value.
    pub(super) fn types_foreign_text(&self, action: &Action) -> bool {
        match action {
            Action::Type { text, .. } => {
                !text.trim().is_empty()
                    && placeholder_key(text).is_none()
                    && !Self::request(&self.task, &self.config).wrote(text)
            }
            _ => false,
        }
    }

    /// The runner's reply to the settle wait: look once more. A failed wait changes nothing;
    /// a refusal because the phone is locked is a lock during that look.
    pub(super) fn on_routine_wait(&mut self, now: u64, event: Event, state: &str) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            return self.interrupt(now, State::AwaitingRoutineWait, LockSignal::Reply, false);
        }
        match self.look_chosen(Chosen::RoutineSettle, ObservePurpose::Decide, false) {
            Some(out) => out,
            None => self.decide(now),
        }
    }

    /// Hands control from a learned flow to the model because a step did not work or fit.
    pub(super) fn diverge(&mut self, reason: &str) {
        self.hand_over(reason, Fit::Missed);
    }

    fn hand_over_for(&mut self, reason: &Divergence) {
        let fit = if reason.is_planned() {
            Fit::Planned
        } else {
            Fit::Missed
        };
        if self.replay.take().is_some() {
            self.fit = fit;
            let text = reason.to_string();
            let note = if reason.is_at_the_end() {
                prompt::routine_end_note(&text)
            } else {
                prompt::divergence_note(&text)
            };
            let note = self.safe_text(&note, prompt::MAX_NOTE_CHARS);
            self.notes.push(note);
        }
    }

    /// Hands control from a learned flow to the model; `fit` is what that says of the flow.
    pub(super) fn hand_over(&mut self, reason: &str, fit: Fit) {
        if self.replay.take().is_some() {
            self.fit = fit;
            let note = self.safe_text(&prompt::divergence_note(reason), prompt::MAX_NOTE_CHARS);
            self.notes.push(note);
        }
    }

    /// A step that worked: into the recording, and the replay moves on.
    pub(super) fn step_learned(&mut self, pending: &Pending, place: Option<String>) {
        let look = Look {
            screen: pending.before.clone(),
            around: pending.around.clone(),
        };
        if pending.source == Source::Model && self.last_request_vision {
            self.recorder.chosen_from_picture();
        }
        self.recorder
            .record_on(pending.action.clone(), &look, place);
        if pending.source == Source::Replay {
            if let Some(r) = &mut self.replay {
                r.done_on(&look);
            }
        }
    }

    /// What the finished run teaches, and what it says about the routine it replayed.
    ///
    /// A task that is not the owner's words (heard by the microphone, asked by a paired
    /// device) teaches nothing: no learned flow (what it did would be replayed for the
    /// owner's own later task with the same words) and no result counted on a flow it
    /// replayed (failures retire the owner's flow, successes keep one alive and refresh its
    /// last use, which decides eviction). Nor does one that points back at the request before it.
    pub(super) fn learn_from_run(&mut self, status: OutcomeStatus, summary: &str) {
        let empty = Recorder::new(String::new());
        let mut recorder = std::mem::replace(&mut self.recorder, empty);
        if !self.task.origin.is_owner_words() || self.before.is_some() {
            return;
        }
        let flows = &mut self.memory.flows;
        let stamp = flows.next_stamp();
        // A lock, or a runner that never answered, that left a step's result unknown makes the
        // recording unreliable (it may lack a step that did happen): nothing is learned from
        // this session.
        let learned = if status == OutcomeStatus::Success && !self.result_unknown {
            recorder.ended_on(&self.current.look(), summary);
            recorder.finish(true, stamp)
        } else {
            None
        };
        let Some(id) = &self.replayed_flow else {
            if let Some(flow) = learned {
                flows.upsert(flow);
            }
            return;
        };
        let Some(old) = flows.get(id).cloned() else {
            return;
        };
        match (status, self.fit) {
            (OutcomeStatus::Success, Fit::Good | Fit::Planned) => {
                flows.record_result(id, true, stamp);
                // The model went on from where the routine stops, and this time all of it
                // can be repeated.
                if let Some(mut flow) = learned.filter(|new| goes_further(new, &old)) {
                    flow.successes = old.successes.saturating_add(1);
                    flow.failures = old.failures;
                    flows.replace(id, flow);
                }
            }
            (OutcomeStatus::Success, Fit::Missed) => {
                flows.record_result(id, false, stamp);
                if let Some(flow) = learned {
                    flows.learn_after_a_miss(id, flow);
                }
            }
            (OutcomeStatus::Success, Fit::Unknown) => {
                if let Some(flow) = learned {
                    flows.upsert(flow);
                }
            }
            (OutcomeStatus::Failed | OutcomeStatus::Blocked, fit) if fit != Fit::Unknown => {
                flows.record_result(id, false, stamp);
            }
            // Stopped by the owner while the routine was running: it did not do what they
            // wanted.
            (OutcomeStatus::Cancelled, _) if self.replay.is_some() => {
                flows.record_result(id, false, stamp);
            }
            _ => {}
        }
    }
}

/// Whether `new` does without the model what `old` leaves to it.
fn goes_further(new: &Flow, old: &Flow) -> bool {
    let ((new_whole, new_steps), (old_whole, old_steps)) = (new.reach(), old.reach());
    (!old_whole && (new_whole || new_steps > old_steps))
        || (old.end.is_none() && old_whole && new_whole && new.end.is_some())
}

/// The empty surroundings of a look at nothing.
pub(super) fn nothing_around() -> Arc<Around> {
    Arc::new(Around::default())
}
