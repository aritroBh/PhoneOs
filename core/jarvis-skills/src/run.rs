//! The sans-IO workflow runner: one run of one workflow, driven by the shell one event at
//! a time, like the agent's `Session`.
//!
//! ```text
//! run.step(now, Start, &skills)                   -> StartSession { task, skill, .. }
//! (shell runs an ordinary agent session under the owner's Policy)
//! run.step(now, SessionFinished { .. }, &skills)  -> AskOwner { question }
//! run.step(now, OwnerAnswered { yes, .. }, &skills) -> Notify { text }
//! run.step(now, Notified, &skills)                -> Wait { until_ms }
//! run.step(now, WaitElapsed, &skills)             -> Finished { outcome }
//! ```
//!
//! # Policy
//!
//! A workflow never widens policy (see [`crate::workflow`]). Each `StartSession` is an
//! ordinary session the shell creates with the owner's `Policy`; its confirmations go to the
//! owner. The runner only sequences steps; it never sees or answers a confirmation.
//!
//! # Protocol
//!
//! Exactly one effect is outstanding at a time and each has one answer: `StartSession` ->
//! `SessionFinished`, `AskOwner` -> `OwnerAnswered` (or `NotAnswered`), `Notify` ->
//! `Notified`, `Wait` -> `WaitElapsed`. `Cancel` is accepted in every state. Any other event is a
//! [`RunError::UnexpectedEvent`]: the run is left exactly as it was (still waiting for the
//! right answer), never panics. `WaitElapsed` before `until_ms` repeats the `Wait`. Once
//! finished, every event returns the same `Finished` effect.
//!
//! # Sessions and failures
//!
//! `SessionFinished` carries the session's `OutcomeStatus`. `Success` moves on; `Failed`
//! is an ordinary failure that `on_failure` decides about; `Blocked` (safety refused or the
//! owner declined), `Cancelled` and `Interrupted` (the phone stayed locked) end the run
//! with the status of the same name whatever `on_failure` says.
//!
//! # Skills
//!
//! Each `RunSkill` step resolves its skill in the store passed to `step` when that step
//! starts, so a skill the owner disabled, removed or tightened mid-run takes effect. A
//! missing or disabled skill, an argument it does not declare or a required one left empty
//! fails that step with a reason (an ordinary failure).
//!
//! # Time and limits
//!
//! The run keeps the highest clock it has been given and measures with it, so a clock that
//! jumps backwards cannot extend a wait's deadline or the total budget. [`RunLimits`] caps
//! the steps a run may have, the total time from `Start` (checked on every answering event)
//! and any single wait. A session that ends after the deadline counts as what it was: the run
//! ends with it if it was the last step, and says that it ran out of time only when another
//! step would have to start. The shell leaves out of the clock what a task's own time leaves
//! out: waiting for an unlock, and the time iOS kept Jarvis suspended.

use std::collections::BTreeMap;

use jarvis_proto::{OutcomeStatus, SkillContext};
use serde::{Deserialize, Serialize};

use crate::store::SkillStore;
use crate::text::{clean_arg, longer_than, truncate_chars};
use crate::workflow::{
    Condition, OnFailure, Step, Workflow, WorkflowOutcome, WorkflowStatus, MAX_WAIT_STEP_MS,
    MAX_WORKFLOW_STEPS,
};

/// Longest summary kept from a session or put in an outcome, in characters: as long as a
/// session's own (`jarvis_agent`). A condition ("unless the summary contains …") reads it, so
/// nothing of it may be missing.
const MAX_SUMMARY_CHARS: usize = 2_000;
/// Longest answer a notification passes on, in characters: iOS shows about half of that until
/// it is opened. The whole answer stands in Jarvis.
const MAX_NOTIFIED_CHARS: usize = 300;

/// Limits for one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RunLimits {
    /// Most steps a workflow may have to run (at most [`MAX_WORKFLOW_STEPS`] in any case).
    pub max_steps: u32,
    /// Longest run from `Start`, in the shell's milliseconds.
    pub max_total_ms: u64,
    /// Longest single wait, in milliseconds.
    pub max_wait_ms: u64,
}

impl Default for RunLimits {
    /// 24 steps, one hour in total, [`MAX_WAIT_STEP_MS`] (30 minutes) per wait.
    fn default() -> Self {
        Self {
            max_steps: 24,
            max_total_ms: 3_600_000,
            max_wait_ms: MAX_WAIT_STEP_MS,
        }
    }
}

/// An input to the run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkflowEvent {
    /// Begin.
    Start,
    /// The session from `StartSession` ended.
    SessionFinished {
        /// The session's outcome status.
        status: OutcomeStatus,
        /// Its summary.
        summary: String,
    },
    /// The owner answered `AskOwner`.
    OwnerAnswered {
        /// Yes or no.
        yes: bool,
        /// What they said, if anything.
        #[serde(default)]
        text: String,
    },
    /// The notification from `Notify` was posted.
    Notified,
    /// The wait from `Wait` is over.
    WaitElapsed,
    /// The owner stopped the run.
    Cancel,
    /// Nobody answered `AskOwner`: the question timed out or was withdrawn. The run stops at
    /// the question, whatever `on_failure` says: going on would invent an answer.
    NotAnswered,
}

impl WorkflowEvent {
    /// The snake_case name, identical to the JSON `"type"` tag.
    pub fn name(&self) -> &'static str {
        match self {
            WorkflowEvent::Start => "start",
            WorkflowEvent::SessionFinished { .. } => "session_finished",
            WorkflowEvent::OwnerAnswered { .. } => "owner_answered",
            WorkflowEvent::Notified => "notified",
            WorkflowEvent::WaitElapsed => "wait_elapsed",
            WorkflowEvent::Cancel => "cancel",
            WorkflowEvent::NotAnswered => "not_answered",
        }
    }
}

/// The one thing the shell must do next.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkflowEffect {
    /// Run an ordinary agent session for `task`, with `skill` as `SessionConfig::skill`,
    /// under the owner's policy; answer with `SessionFinished`.
    StartSession {
        /// The task text.
        task: String,
        /// The skill context, for `RunSkill` steps.
        skill: Option<SkillContext>,
        /// The step means what is on the screen (`Step::RunTask::on_screen`). Otherwise the shell
        /// brings its own app to the front before the session's first look.
        on_screen: bool,
        /// The workflow came from a file the owner has not looked at (`Workflow::from_file`):
        /// `task` and the skill's values are not their words (`TaskOrigin::File`).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        from_file: bool,
    },
    /// Ask the owner a yes/no question; answer with `OwnerAnswered`, or with `NotAnswered`
    /// when no answer came in time.
    AskOwner {
        /// The question.
        question: String,
    },
    /// Post a notification; answer with `Notified`.
    Notify {
        /// The text.
        text: String,
        /// The same without what a task answered, for a place where others may read it (a locked
        /// phone). `None` when nothing in `text` comes from a screen.
        locked_text: Option<String>,
    },
    /// Answer with `WaitElapsed` once the shell's clock reaches `until_ms`.
    Wait {
        /// Deadline in the shell's milliseconds.
        until_ms: u64,
    },
    /// The run is over.
    Finished {
        /// How it went.
        outcome: WorkflowOutcome,
    },
}

/// What the runner is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Awaiting {
    /// `Start`.
    Start,
    /// `SessionFinished`.
    Session,
    /// `OwnerAnswered`.
    Answer,
    /// `Notified`.
    Notified,
    /// `WaitElapsed`.
    WaitElapsed,
    /// Nothing: the run is over.
    Nothing,
}

impl Awaiting {
    fn event_name(self) -> &'static str {
        match self {
            Awaiting::Start => "start",
            Awaiting::Session => "session_finished",
            Awaiting::Answer => "owner_answered",
            Awaiting::Notified => "notified",
            Awaiting::WaitElapsed => "wait_elapsed",
            Awaiting::Nothing => "nothing",
        }
    }
}

/// A protocol error: the event did not answer the outstanding effect. The run is unchanged.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RunError {
    /// The event does not answer what the run is waiting for.
    #[error("protocol error: unexpected {got} while waiting for {expected}")]
    UnexpectedEvent {
        /// The event's name.
        got: &'static str,
        /// The event the run is waiting for.
        expected: &'static str,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum State {
    Idle,
    Session { step: usize },
    Answer { step: usize },
    Notified { step: usize },
    Waiting { step: usize, until_ms: u64 },
    Finished(WorkflowOutcome),
}

/// What a notification says about a task that did not work. Not the reason: it can quote a
/// screen, and in the words of the shell it was never cleaned.
const DID_NOT_WORK: &str = "That did not work.";
/// What it says where the answer must not be read.
const READ_IT_IN_JARVIS: &str = "Open Jarvis to read it.";
/// What it says when the task worked and answered nothing.
const WORKED: &str = "Done.";

/// The notification `text` with what the last task answered (`last`: whether it worked, and its
/// summary).
fn with_the_result(text: &str, last: &(bool, String)) -> WorkflowEffect {
    let (worked, mut answer) = (last.0, clean_arg(&last.1));
    if longer_than(&answer, MAX_NOTIFIED_CHARS) {
        let begins = truncate_chars(&answer, MAX_NOTIFIED_CHARS - 1).trim_end();
        answer = format!("{begins}\u{2026}");
    }
    let (what, is_answer) = if !worked {
        (DID_NOT_WORK, false)
    } else if says_nothing(&answer) {
        (WORKED, false)
    } else {
        (answer.as_str(), true)
    };
    WorkflowEffect::Notify {
        text: followed_by(text, what),
        locked_text: is_answer.then(|| followed_by(text, READ_IT_IN_JARVIS)),
    }
}

/// Whether a summary says no more than that the task worked: the session's own words when the
/// model gave none, and those of a learned routine.
fn says_nothing(summary: &str) -> bool {
    ["", "done", "done.", "done (saved routine)."].contains(&summary.to_lowercase().as_str())
}

/// "Weather" and "12 degrees" make "Weather: 12 degrees"; after a text that ends in
/// punctuation it simply goes on.
fn followed_by(text: &str, what: &str) -> String {
    let text = text.trim_end();
    let ends = |c: char| {
        c.is_ascii_punctuation() && !")]}\"'%*".contains(c)
            || matches!(
                c,
                '\u{2026}' | '\u{2013}' | '\u{2014}' | '\u{3002}' | '\u{ff1a}'
            )
    };
    let between = if text.ends_with(ends) { " " } else { ": " };
    format!("{text}{between}{what}")
}

/// One run of a workflow. See the module docs.
#[derive(Debug, Clone)]
pub struct WorkflowRun {
    workflow: Workflow,
    limits: RunLimits,
    state: State,
    started_ms: u64,
    /// The highest clock seen.
    clock_ms: u64,
    steps_run: u32,
    failed_step: Option<u32>,
    failures: u32,
    /// The last result (see `Condition`): success and summary.
    last_result: Option<(bool, String)>,
    last_answer: Option<bool>,
    last_effect: Option<WorkflowEffect>,
}

impl WorkflowRun {
    /// A run of `workflow`. Nothing happens until `step(Start)`. An invalid or disabled
    /// workflow finishes `Failed` at `Start`.
    pub fn new(workflow: Workflow, limits: RunLimits) -> WorkflowRun {
        WorkflowRun {
            workflow,
            limits,
            state: State::Idle,
            started_ms: 0,
            clock_ms: 0,
            steps_run: 0,
            failed_step: None,
            failures: 0,
            last_result: None,
            last_answer: None,
            last_effect: None,
        }
    }

    /// The workflow being run.
    pub fn workflow(&self) -> &Workflow {
        &self.workflow
    }

    /// What the run is waiting for.
    pub fn awaiting(&self) -> Awaiting {
        match self.state {
            State::Idle => Awaiting::Start,
            State::Session { .. } => Awaiting::Session,
            State::Answer { .. } => Awaiting::Answer,
            State::Notified { .. } => Awaiting::Notified,
            State::Waiting { .. } => Awaiting::WaitElapsed,
            State::Finished(_) => Awaiting::Nothing,
        }
    }

    /// The outstanding effect (the last one returned), if any.
    pub fn pending(&self) -> Option<&WorkflowEffect> {
        self.last_effect.as_ref()
    }

    /// The outcome once finished.
    pub fn outcome(&self) -> Option<&WorkflowOutcome> {
        match &self.state {
            State::Finished(o) => Some(o),
            _ => None,
        }
    }

    /// 0-based index of the step in progress, if any.
    pub fn current_step(&self) -> Option<usize> {
        match self.state {
            State::Session { step }
            | State::Answer { step }
            | State::Notified { step }
            | State::Waiting { step, .. } => Some(step),
            State::Idle | State::Finished(_) => None,
        }
    }

    /// Whether a later step reads what the session in progress says in the end: a "stop
    /// unless the summary contains", or a notification that passes it on, before another
    /// session starts. Its last words then have
    /// to come from the screen of this run (`TaskSpec::wants_answer`): a learned routine that
    /// only says "done" would stop the workflow, or worse, let it go on.
    pub fn answer_needed(&self) -> bool {
        let State::Session { step } = self.state else {
            return false;
        };
        self.workflow
            .steps
            .iter()
            .skip(step.saturating_add(1))
            .take_while(|s| !matches!(s, Step::RunSkill { .. } | Step::RunTask { .. }))
            .any(|s| {
                matches!(
                    s,
                    Step::StopUnless {
                        condition: Condition::LastSummaryContains { .. }
                    } | Step::Notify {
                        with_result: true,
                        ..
                    }
                )
            })
    }

    /// Feeds one event; returns the next effect, or a protocol error that leaves the run
    /// unchanged. `skills` is the store as it is now: a `RunSkill` step that starts during
    /// this call resolves its skill there.
    pub fn step(
        &mut self,
        now_ms: u64,
        event: WorkflowEvent,
        skills: &SkillStore,
    ) -> Result<WorkflowEffect, RunError> {
        let effect = self.dispatch(now_ms, event, skills)?;
        self.last_effect = Some(effect.clone());
        Ok(effect)
    }

    fn unexpected(&self, event: &WorkflowEvent) -> RunError {
        RunError::UnexpectedEvent {
            got: event.name(),
            expected: self.awaiting().event_name(),
        }
    }

    fn dispatch(
        &mut self,
        now: u64,
        event: WorkflowEvent,
        skills: &SkillStore,
    ) -> Result<WorkflowEffect, RunError> {
        if let State::Finished(o) = &self.state {
            return Ok(WorkflowEffect::Finished { outcome: o.clone() });
        }
        if event == WorkflowEvent::Cancel {
            return Ok(self.finish(WorkflowStatus::Cancelled, "Cancelled by the owner."));
        }
        let answers = matches!(
            (&self.state, &event),
            (State::Idle, WorkflowEvent::Start)
                | (State::Session { .. }, WorkflowEvent::SessionFinished { .. })
                | (
                    State::Answer { .. },
                    WorkflowEvent::OwnerAnswered { .. } | WorkflowEvent::NotAnswered
                )
                | (State::Notified { .. }, WorkflowEvent::Notified)
                | (State::Waiting { .. }, WorkflowEvent::WaitElapsed)
        );
        if !answers {
            return Err(self.unexpected(&event));
        }
        // From here on the event is accepted: the clock only moves forwards.
        self.clock_ms = self.clock_ms.max(now);
        let now = self.clock_ms;
        let ended = matches!(event, WorkflowEvent::SessionFinished { .. });
        if self.state != State::Idle && self.over_time(now) && !ended {
            return Ok(self.out_of_time());
        }
        match (self.state.clone(), event) {
            (State::Idle, WorkflowEvent::Start) => Ok(self.start(now, skills)),
            (State::Session { step }, WorkflowEvent::SessionFinished { status, summary }) => {
                let summary = truncate_chars(summary.trim(), MAX_SUMMARY_CHARS).to_owned();
                Ok(self.session_finished(now, step, status, summary, skills))
            }
            (State::Answer { step }, WorkflowEvent::OwnerAnswered { yes, .. }) => {
                self.last_answer = Some(yes);
                Ok(self.advance(now, step + 1, skills))
            }
            (State::Answer { step }, WorkflowEvent::NotAnswered) => {
                let summary = format!(
                    "Stopped at step {}: the question was not answered.",
                    step + 1
                );
                Ok(self.finish(WorkflowStatus::Stopped, &summary))
            }
            (State::Notified { step }, WorkflowEvent::Notified) => {
                Ok(self.advance(now, step + 1, skills))
            }
            (State::Waiting { step, until_ms }, WorkflowEvent::WaitElapsed) => {
                if now < until_ms {
                    Ok(WorkflowEffect::Wait { until_ms })
                } else {
                    Ok(self.advance(now, step + 1, skills))
                }
            }
            (_, other) => Err(self.unexpected(&other)),
        }
    }

    fn session_finished(
        &mut self,
        now: u64,
        step: usize,
        status: OutcomeStatus,
        summary: String,
        skills: &SkillStore,
    ) -> WorkflowEffect {
        let ok = status == OutcomeStatus::Success;
        self.last_result = Some((ok, summary.clone()));
        let reason = if summary.is_empty() {
            "the task did not succeed".to_owned()
        } else {
            summary
        };
        let n = step + 1;
        let stop = |run: &mut Self, status: WorkflowStatus, what: &str| {
            run.record_failure(step);
            let s = format!("Step {n} {what}: {reason}");
            run.finish(status, &s)
        };
        match status {
            OutcomeStatus::Success => self.advance(now, n, skills),
            OutcomeStatus::Failed => self.step_failed(now, step, &reason, skills),
            OutcomeStatus::Blocked => stop(self, WorkflowStatus::Blocked, "was blocked"),
            OutcomeStatus::Cancelled => stop(self, WorkflowStatus::Cancelled, "was cancelled"),
            OutcomeStatus::Interrupted => {
                stop(self, WorkflowStatus::Interrupted, "was interrupted")
            }
        }
    }

    fn out_of_time(&mut self) -> WorkflowEffect {
        self.finish(WorkflowStatus::Failed, "The workflow ran out of time.")
    }

    fn over_time(&self, now: u64) -> bool {
        now.saturating_sub(self.started_ms) > self.limits.max_total_ms
    }

    fn start(&mut self, now: u64, skills: &SkillStore) -> WorkflowEffect {
        self.started_ms = now;
        if !self.workflow.enabled {
            return self.finish(WorkflowStatus::Failed, "The workflow is disabled.");
        }
        if let Err(e) = self.workflow.validate() {
            return self.finish(
                WorkflowStatus::Failed,
                &format!("The workflow is not valid: {e}."),
            );
        }
        let cap = usize::try_from(self.limits.max_steps)
            .unwrap_or(MAX_WORKFLOW_STEPS)
            .min(MAX_WORKFLOW_STEPS);
        if self.workflow.steps.len() > cap {
            return self.finish(
                WorkflowStatus::Failed,
                &format!("The workflow has more than {cap} steps."),
            );
        }
        self.advance(now, 0, skills)
    }

    /// Runs steps from `index` until one needs the shell (or the run ends).
    fn advance(&mut self, now: u64, mut index: usize, skills: &SkillStore) -> WorkflowEffect {
        loop {
            let Some(step) = self.workflow.steps.get(index).cloned() else {
                return self.complete();
            };
            if self.over_time(now) {
                return self.out_of_time();
            }
            self.steps_run = self.steps_run.saturating_add(1);
            let failure = match step {
                Step::RunSkill {
                    skill_id,
                    args,
                    on_screen,
                } => match skill_session(skills, &skill_id, args) {
                    Ok((task, context)) => {
                        self.state = State::Session { step: index };
                        return WorkflowEffect::StartSession {
                            task,
                            skill: Some(context),
                            on_screen,
                            from_file: self.workflow.from_file,
                        };
                    }
                    Err(reason) => reason,
                },
                Step::RunTask { text, on_screen } => {
                    self.state = State::Session { step: index };
                    return WorkflowEffect::StartSession {
                        task: text,
                        skill: None,
                        on_screen,
                        from_file: self.workflow.from_file,
                    };
                }
                Step::AskOwner { question } => {
                    self.state = State::Answer { step: index };
                    return WorkflowEffect::AskOwner { question };
                }
                Step::Notify { text, with_result } => {
                    self.state = State::Notified { step: index };
                    return match &self.last_result {
                        Some(last) if with_result => with_the_result(&text, last),
                        _ => WorkflowEffect::Notify {
                            text,
                            locked_text: None,
                        },
                    };
                }
                Step::Wait { ms } => {
                    let until_ms = now.saturating_add(ms);
                    let deadline = self.started_ms.saturating_add(self.limits.max_total_ms);
                    if ms > self.limits.max_wait_ms {
                        format!(
                            "a wait of {ms} ms is longer than the {} ms allowed",
                            self.limits.max_wait_ms
                        )
                    } else if until_ms > deadline {
                        "the wait would run past the workflow's time budget".to_owned()
                    } else {
                        self.state = State::Waiting {
                            step: index,
                            until_ms,
                        };
                        return WorkflowEffect::Wait { until_ms };
                    }
                }
                Step::StopUnless { condition } => {
                    if self.holds(&condition) {
                        index += 1;
                        continue;
                    }
                    let (step, what) = (index + 1, describe_condition(&condition));
                    // To go on would be to call it true, so the run ends here even where the
                    // others go on after a step that failed.
                    if self.may_stand_further_on(&condition) {
                        self.record_failure(index);
                        let summary = format!(
                            "Step {step} failed: {what} could not be checked, the answer was cut off."
                        );
                        return self.finish(WorkflowStatus::Failed, &summary);
                    }
                    let summary = format!("Stopped at step {step}: {what} did not hold.");
                    return self.finish(WorkflowStatus::Stopped, &summary);
                }
            };
            // A step that failed without a session is the last result too.
            self.last_result = Some((false, failure.clone()));
            match self.fail_step(index, &failure) {
                Some(done) => return done,
                None => index += 1,
            }
        }
    }

    /// Records a failed session step, then stops or continues.
    fn step_failed(
        &mut self,
        now: u64,
        index: usize,
        reason: &str,
        skills: &SkillStore,
    ) -> WorkflowEffect {
        match self.fail_step(index, reason) {
            Some(done) => done,
            None => self.advance(now, index + 1, skills),
        }
    }

    fn record_failure(&mut self, index: usize) {
        self.failures = self.failures.saturating_add(1);
        if self.failed_step.is_none() {
            self.failed_step = Some(u32::try_from(index).unwrap_or(u32::MAX));
        }
    }

    /// Records an ordinary failure; returns the `Finished` effect when the run stops.
    fn fail_step(&mut self, index: usize, reason: &str) -> Option<WorkflowEffect> {
        self.record_failure(index);
        match self.workflow.on_failure {
            OnFailure::Stop => {
                let summary = format!("Step {} failed: {reason}.", index + 1);
                Some(self.finish(WorkflowStatus::Failed, &summary))
            }
            OnFailure::Continue => None,
        }
    }

    fn holds(&self, condition: &Condition) -> bool {
        match condition {
            Condition::LastSucceeded => self.last_result.as_ref().is_some_and(|(ok, _)| *ok),
            Condition::LastSummaryContains { text } => {
                let needle = text.trim().to_lowercase();
                !needle.is_empty()
                    && self
                        .last_result
                        .as_ref()
                        .is_some_and(|(_, s)| s.to_lowercase().contains(&needle))
            }
            Condition::OwnerSaidYes => self.last_answer == Some(true),
        }
    }

    /// Whether `condition` looks for something in an answer that says itself that it went on: a
    /// session ends an answer that was cut off with "…" (`jarvis_agent`, `cut_off_answer`).
    fn may_stand_further_on(&self, condition: &Condition) -> bool {
        let ends_early = |(_, summary): &(bool, String)| summary.ends_with('\u{2026}');
        matches!(condition, Condition::LastSummaryContains { .. })
            && self.last_result.as_ref().is_some_and(ends_early)
    }

    fn complete(&mut self) -> WorkflowEffect {
        if self.failures > 0 {
            let summary = format!(
                "Finished with {} failed step{}.",
                self.failures,
                if self.failures == 1 { "" } else { "s" }
            );
            self.finish(WorkflowStatus::CompletedWithFailures, &summary)
        } else {
            let summary = match &self.last_result {
                Some((_, s)) if !s.is_empty() => format!("Done. {s}"),
                _ => "Done.".to_owned(),
            };
            self.finish(WorkflowStatus::Succeeded, &summary)
        }
    }

    fn finish(&mut self, status: WorkflowStatus, summary: &str) -> WorkflowEffect {
        let outcome = WorkflowOutcome {
            status,
            steps_run: self.steps_run,
            summary: truncate_chars(summary, MAX_SUMMARY_CHARS).to_owned(),
            failed_step: self.failed_step,
        };
        self.state = State::Finished(outcome.clone());
        WorkflowEffect::Finished { outcome }
    }
}

/// The task text and the context of a skill step's session, resolved against the store as it
/// is now, or why it cannot run.
fn skill_session(
    skills: &SkillStore,
    skill_id: &str,
    args: BTreeMap<String, String>,
) -> Result<(String, SkillContext), String> {
    let skill = skills
        .get(skill_id)
        .ok_or_else(|| format!("the skill \"{skill_id}\" does not exist"))?;
    let context = skill.context(args).map_err(|e| e.to_string())?;
    let task = skill.task_text(&context.args);
    Ok((task, context))
}

fn describe_condition(c: &Condition) -> String {
    match c {
        Condition::LastSucceeded => "\"the last step succeeded\"".to_owned(),
        Condition::LastSummaryContains { text } => {
            format!("\"the last result mentions {}\"", truncate_chars(text, 60))
        }
        Condition::OwnerSaidYes => "\"the owner said yes\"".to_owned(),
    }
}
