//! Session IO: the events the shell feeds the core and the effects the core asks for.

use serde::{Deserialize, Serialize};

use crate::action::Action;
use crate::geometry::{Point, Rect};
use crate::model::{ModelOutput, ModelRequest};
use crate::owner::OwnerNeed;
use crate::policy::RiskCategory;
use crate::runner::{RunnerCommand, RunnerResult};
use crate::tool::{ToolCall, ToolResult};
use crate::ui::Observation;

/// One input to the session. JSON is internally tagged with `"type"`; newtype variants
/// flatten their payload's fields next to the tag (`{"type":"observed","screen":...}`).
///
/// Lock awareness: the shell may learn that the phone locked from an observation
/// (`Observation::device_locked`), from a refused command (`RunnerResult::device_locked`),
/// or between effects (`DeviceLocked`). The core never tries to unlock the phone and never
/// handles a passcode: it waits (`Effect::AwaitUnlock`) and, once unlocked, observes again
/// before doing anything.
///
/// `Observed` is not boxed: one event moves per step, and a plain payload keeps the type
/// simple to mirror across FFI.
///
/// `Debug` never shows the owner's answer text (`UserAnswer`), only its length.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// Begin the task.
    Start,
    /// Result of `Effect::Observe`: a typed tree (Jarvis's own runner).
    Observed(Observation),
    /// Result of `Effect::Observe` whose tree was parsed from the third-party runner's text
    /// format. That format is ambiguous and forgeable by on-screen text, so the session
    /// treats such a screen as unverified: every state-changing runner action on it asks,
    /// with a warning (see `jarvis_safety::ScreenSource`). Answers `Observe` exactly like
    /// `Observed` otherwise.
    ObservedRunnerText(Observation),
    /// Result of `Effect::Infer`.
    ModelOutput(ModelOutput),
    /// `Effect::Infer` failed in the runtime.
    ModelFailed {
        /// Error text.
        error: String,
    },
    /// Result of `Effect::Act`.
    ActResult(RunnerResult),
    /// Result of `Effect::CallTool`.
    ToolResult(ToolResult),
    /// The user's answer to `Effect::Confirm`.
    UserDecision {
        /// True to proceed.
        approved: bool,
        /// Review pass 35 (F4): where the answer was given. Missing in JSON (an older shell,
        /// a relay that does not say) reads [`Answerer::Remote`]: an answer is the phone's
        /// only when the shell knows the owner gave it on the phone.
        #[serde(default)]
        by: Answerer,
    },
    /// The user's answer to `Effect::AskUser`.
    UserAnswer {
        /// Answer text.
        text: String,
    },
    /// The user stopped the task (kill switch).
    Cancel,
    /// The shell learned that the phone locked (lock notification, runner `screen_locked`).
    /// Valid in every running state: whatever was outstanding is set aside and the session
    /// waits for the owner to unlock (`Effect::AwaitUnlock`).
    DeviceLocked,
    /// The owner unlocked the phone. Answers `Effect::AwaitUnlock`; the session observes
    /// again before acting. Sent while the session was not waiting, it is treated as a lock
    /// the session missed, immediately followed by the unlock.
    DeviceUnlocked,
    /// Answers `Effect::AwaitUnlock` when the phone is still locked: the shell's timer
    /// fired. The session re-emits `AwaitUnlock` with the updated wait, or finishes
    /// `Interrupted` once `Policy::max_locked_wait_ms` has passed. Answers
    /// `Effect::AwaitOwner` when the shell's timer fired: the session looks at the screen.
    Tick,
    /// `Effect::Observe` could not produce a snapshot even after the shell's own retries
    /// (not because the phone is locked: send `DeviceLocked` or a locked observation for
    /// that). Counts towards `Policy::max_consecutive_failures`; the session asks to observe
    /// again until that budget is used up, then finishes `Failed`.
    ObserveFailed {
        /// What went wrong, for the log.
        reason: String,
    },
}

/// Review pass 35 (F4): who answered a confirmation. A remote device's answer covers at
/// most the action (and, for a first use, the task) the question was about: it never
/// becomes a kept approval (memory). Unknown is remote.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answerer {
    /// The owner, on the phone itself (Jarvis's own approval sheet).
    Phone,
    /// A paired remote device, or a source the shell cannot vouch for.
    #[default]
    Remote,
}

impl Event {
    /// The owner's answer given on the phone.
    pub fn phone_decision(approved: bool) -> Self {
        Event::UserDecision {
            approved,
            by: Answerer::Phone,
        }
    }

    /// An answer from a paired remote device (or a source not known to be the phone).
    pub fn remote_decision(approved: bool) -> Self {
        Event::UserDecision {
            approved,
            by: Answerer::Remote,
        }
    }
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Start => f.write_str("Start"),
            Event::Observed(o) => f.debug_tuple("Observed").field(o).finish(),
            Event::ObservedRunnerText(o) => f.debug_tuple("ObservedRunnerText").field(o).finish(),
            Event::ModelOutput(o) => f.debug_tuple("ModelOutput").field(o).finish(),
            Event::ModelFailed { error } => {
                f.debug_struct("ModelFailed").field("error", error).finish()
            }
            Event::ActResult(r) => f.debug_tuple("ActResult").field(r).finish(),
            Event::ToolResult(r) => f.debug_tuple("ToolResult").field(r).finish(),
            Event::UserDecision { approved, by } => f
                .debug_struct("UserDecision")
                .field("approved", approved)
                .field("by", by)
                .finish(),
            Event::UserAnswer { text } => f
                .debug_struct("UserAnswer")
                .field("text_chars", &text.chars().count())
                .finish_non_exhaustive(),
            Event::Cancel => f.write_str("Cancel"),
            Event::DeviceLocked => f.write_str("DeviceLocked"),
            Event::DeviceUnlocked => f.write_str("DeviceUnlocked"),
            Event::Tick => f.write_str("Tick"),
            Event::ObserveFailed { reason } => f
                .debug_struct("ObserveFailed")
                .field("reason", reason)
                .finish(),
        }
    }
}

impl Event {
    /// The snake_case event name, identical to the JSON `"type"` tag.
    pub fn name(&self) -> &'static str {
        match self {
            Event::Start => "start",
            Event::Observed(_) => "observed",
            Event::ObservedRunnerText(_) => "observed_runner_text",
            Event::ModelOutput(_) => "model_output",
            Event::ModelFailed { .. } => "model_failed",
            Event::ActResult(_) => "act_result",
            Event::ToolResult(_) => "tool_result",
            Event::UserDecision { .. } => "user_decision",
            Event::UserAnswer { .. } => "user_answer",
            Event::Cancel => "cancel",
            Event::DeviceLocked => "device_locked",
            Event::DeviceUnlocked => "device_unlocked",
            Event::Tick => "tick",
            Event::ObserveFailed { .. } => "observe_failed",
        }
    }
}

/// An [`Event`] stamped with the shell's monotonic clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimedEvent {
    /// Monotonic milliseconds from the shell; the core never reads a clock.
    pub now_ms: u64,
    /// The event.
    pub event: Event,
}

impl TimedEvent {
    /// Stamps an event.
    pub fn new(now_ms: u64, event: Event) -> Self {
        Self { now_ms, event }
    }
}

/// What the core asks the user to approve.
///
/// The question is stated once, as data: `rows` are the question's parts in reading order,
/// written by the code that writes the question (`jarvis_safety`), and `summary` is exactly
/// those rows rendered ([`render_rows`]), so the two cannot disagree. `stage`, `verb` and
/// `target` say what is asked and where, as the core resolved it when it decided to ask;
/// nothing downstream needs to read them out of the text. A request decoded without the
/// structured fields (older JSON) has no rows, `Whole`, `Other` and no target: a display
/// then shows `summary` and marks nothing.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConfirmRequest {
    /// Why confirmation is needed.
    pub category: RiskCategory,
    /// Human-readable description of the pending action: [`render_rows`] of `rows` when
    /// there are rows. The canonical text (approval re-checks and remote control use it).
    pub summary: String,
    /// Bundle id (or tool app) the action affects.
    pub app: String,
    /// Thirteenth review: only the owner on the phone may approve it, whatever its
    /// category: the gate could not read what the control does and presumed it submits a
    /// form (a neutral "Continue" after text entered a field), or the action opens a link
    /// the owner did not give. A paired remote device is never allowed to approve it
    /// (`jarvis_remote`), and the shell does not offer it remotely. Omitted on the wire when
    /// `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phone_only: bool,
    /// The question's parts in reading order; empty for a request built from text alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<QuestionRow>,
    /// Which part of the action is asked (a `type … submit` is asked in two parts).
    #[serde(default)]
    pub stage: ConfirmStage,
    /// What kind of action is asked.
    #[serde(default)]
    pub verb: ConfirmVerb,
    /// The element (or point) on the evaluated screen the action acts on, as the core
    /// resolved it when it asked; `None` for an action without a screen target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Box<ConfirmTarget>>,
    /// Sixteenth review (Rule T): the question is asked for the flow alone — the action
    /// would have run unasked, but what Jarvis read elsewhere in this task could reach where
    /// it goes. Its category is `SendMessage` (what was read could be sent on), which is
    /// not what the owner is asked: a sheet words it by this flag, not by the category.
    /// `false` for a question that has a risk question of its own (with or without a
    /// `Flow` row). A paired remote device never sees it (category and summary only).
    /// Omitted on the wire when `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flow_only: bool,
}

impl ConfirmRequest {
    /// A request whose question is `rows` (its summary is [`render_rows`] of them).
    pub fn from_rows(category: RiskCategory, rows: Vec<QuestionRow>, app: String) -> Self {
        Self {
            category,
            summary: render_rows(&rows),
            app,
            rows,
            ..Self::default()
        }
    }

    /// A request whose question is one line of kind `kind`.
    pub fn one_line(
        category: RiskCategory,
        kind: QuestionRowKind,
        text: String,
        app: String,
    ) -> Self {
        Self::from_rows(category, vec![QuestionRow { kind, text }], app)
    }
}

/// Which family a part of a question belongs to (eleventh review's headings, markers and
/// keywords: `jarvis_safety::QUESTION_HEADINGS`, `QUESTION_MARKERS`, `QUESTION_KEYWORDS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionRowKind {
    /// What Jarvis will do: the action line (verb, target, `next to`/`under`, app, screen
    /// title), or a whole one-line question (first use, tools, …).
    #[default]
    Action,
    /// A warning Jarvis writes (the unverified-screen warning on runner text).
    Warning,
    /// What the action sends: `Sends:`, `The form holds:`, `, which sends the field's whole
    /// content`, `, which submits the form. Sends:`.
    Sends,
    /// `Typed:` what Jarvis typed (the Return part of a `type … submit`).
    Typed,
    /// `Amounts on screen:` the amounts and totals the screen shows.
    Amount,
    /// `To/Account:` the form's recipient-named fields with their values (what is sent).
    Recipient,
    /// `Recipient not verified`: a sending action whose form names no recipient.
    NotVerified,
    /// `Screen says:` recipient lines read from the page's text (page provenance: shown, not
    /// verified by the gate).
    ScreenSays,
    /// `Selected:` the selected options.
    Selected,
    /// `Fields:` the screen's other fields.
    Fields,
    /// A note on how the facts were read (`Facts from the 250 nearest elements`).
    Note,
    /// Sixteenth review (Rule T): `Jarvis has read X in this task; what it read there could
    /// be passed on here`: what was read elsewhere and could be passed on by this input.
    Flow,
    /// Sixteenth review (Rule P): `This enters content Jarvis cannot show (the clipboard or
    /// AutoFill) into X`: the note of a paste or AutoFill control.
    Insert,
    /// Anything else.
    Other,
}

/// One part of a question: its family and its exact text, separators included (a part
/// after the first usually starts with `. ` or `, `). The question is the parts' texts
/// joined with nothing between them ([`render_rows`]); [`QuestionRow::display_text`] is the
/// part without its separators, for a display that lays the parts out as rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionRow {
    /// The part's family.
    pub kind: QuestionRowKind,
    /// The part's exact text in the summary.
    pub text: String,
}

impl QuestionRow {
    /// The text without the separator that joins it to the part before (`. `, `, `) and
    /// without surrounding spaces.
    pub fn display_text(&self) -> &str {
        let t = self.text.trim();
        let t = t
            .strip_prefix(". ")
            .or_else(|| t.strip_prefix(", "))
            .unwrap_or(t);
        t.trim()
    }
}

/// The question's text: the rows' texts joined with nothing between them.
pub fn render_rows(rows: &[QuestionRow]) -> String {
    rows.iter().map(|r| r.text.as_str()).collect()
}

/// Which part of an action a confirmation asks about. A `type … submit` is gated in two
/// parts: the typing, then (once the text checks out on the screen) Return.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmStage {
    /// The action as a whole (everything but the parts of a `type … submit`).
    #[default]
    Whole,
    /// The typing part of a `type … submit`.
    Typing,
    /// The Return part of a `type … submit` (the text is already typed).
    Return,
}

/// What kind of action a confirmation asks about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmVerb {
    /// Not stated (a request built from text alone) or an action without a kind below.
    #[default]
    Other,
    /// `tap`.
    Tap,
    /// `long_press`.
    LongPress,
    /// `type` (its Return part is [`ConfirmStage::Return`]).
    Type,
    /// `clear`.
    Clear,
    /// `scroll`.
    Scroll,
    /// `swipe`.
    Swipe,
    /// `tap_point`.
    TapPoint,
    /// `press_home`.
    PressHome,
    /// `open_app`.
    OpenApp,
    /// `open_url`.
    OpenUrl,
    /// `call_tool`.
    CallTool,
}

/// The element (or point) an asked action acts on, as the core resolved it on the screen it
/// evaluated. A display marks it only on exactly that screen (`digest`) and only when the
/// element there still has this frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConfirmTarget {
    /// The element's index on the compact screen, when the action names or resolves to one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<u32>,
    /// The number the model's prompts give that element. In a conversation it is not the
    /// index; none for a saved step, whose element no prompt has named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<u32>,
    /// The element's raw node (its index in the screen digest's order), when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<u32>,
    /// The element's frame, in screen points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<Rect>,
    /// The point the action will touch, in screen points, when the core computed one (a
    /// tap's or long press's planned point, a `tap_point`'s point).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub point: Option<Point>,
    /// The evaluated screen's digest (lower-case hex of `jarvis_observe::screen_digest`).
    #[serde(default)]
    pub digest: String,
}

/// Final status of a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    /// The task was completed.
    Success,
    /// The agent gave up or hit an error or budget.
    Failed,
    /// The user cancelled.
    Cancelled,
    /// Safety policy (deny list or declined confirmation) stopped the task.
    Blocked,
    /// The phone became unusable for the agent (it stayed locked longer than
    /// `Policy::max_locked_wait_ms`), or something only the owner can do was not done within
    /// `Policy::max_owner_wait_ms`. Nothing is known to be wrong with the task or a learned
    /// flow; running it again with the owner at hand is reasonable.
    Interrupted,
}

/// How a session ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    /// Final status.
    pub status: OutcomeStatus,
    /// Human-readable summary.
    pub summary: String,
    /// Steps taken.
    pub steps: u32,
    /// Active time from `Start`, in milliseconds: time spent waiting for the owner to
    /// unlock the phone (see `Progress::locked_total_ms`), or for something only the owner can
    /// do, is not included.
    pub duration_ms: u64,
}

/// One output of the session: the single thing the shell must do next.
///
/// JSON is internally tagged with `"type"`. Because [`RunnerCommand`] is itself tagged
/// with `"type"`, `Act` nests its command under a `"command"` key
/// (`{"type":"act","command":{"type":"tap","x":1.0,"y":2.0}}`); every other newtype
/// variant flattens its payload next to the tag.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// Snapshot the UI tree, plus a screenshot when `screenshot` is true.
    Observe {
        /// Whether to capture a screenshot.
        screenshot: bool,
    },
    /// Run the model.
    Infer(ModelRequest),
    /// Send a command to the runner.
    Act(#[serde(with = "act_command")] RunnerCommand),
    /// Run a tool.
    CallTool(ToolCall),
    /// Ask the user to approve a risky action.
    Confirm(ConfirmRequest),
    /// Ask the user a question.
    AskUser {
        /// The question.
        question: String,
    },
    /// The session is over.
    Finished(Outcome),
    /// The phone is locked: show "Unlock to continue" (notification, Live Activity). The
    /// core never unlocks the phone or handles a passcode. Answer with `DeviceUnlocked` once
    /// the owner unlocks, `Tick` when a timer fires and it is still locked, or a fresh
    /// observation (`Observed`, locked or not). While waiting no model call, action or step
    /// is taken and no failure is counted.
    AwaitUnlock {
        /// Why the session is waiting, for the owner.
        reason: String,
        /// How long the session has waited so far, in milliseconds.
        waited_ms: u64,
    },
    /// Something only the owner can do is on the phone ([`OwnerNeed`]): Face ID, a passcode, a
    /// purchase, a password Jarvis may not type. Show it (in the app, as a notification when
    /// Jarvis is not in front) and answer with `Tick` when a short timer fires: the session
    /// then looks at the screen, goes on by itself as soon as it is done, and emits this again
    /// while it is not. Nothing is pressed, no step is taken and no model is called meanwhile.
    /// A phone that locks (`DeviceLocked`) or an owner who stops the task (`Cancel`) are
    /// handled as in every other state.
    AwaitOwner {
        /// What is needed.
        need: OwnerNeed,
        /// The bundle id of the app it is needed in (with a sheet up the app under it, never
        /// the sheet's process); empty when not known. While another app is in front the
        /// session does not read the screen, and the Live view keeps nothing of it.
        #[serde(default)]
        app: String,
        /// The app or site it is needed in, as the phone names it; empty when not known. Not
        /// for the lock screen: a notification uses fixed words only.
        place: String,
        /// The sentence for the owner (`need` and `place` in fixed words, and what Jarvis
        /// cannot vouch for).
        reason: String,
        /// How long the session has waited so far, in milliseconds.
        waited_ms: u64,
    },
}

impl Effect {
    /// The snake_case effect name, identical to the JSON `"type"` tag.
    pub fn name(&self) -> &'static str {
        match self {
            Effect::Observe { .. } => "observe",
            Effect::Infer(_) => "infer",
            Effect::Act(_) => "act",
            Effect::CallTool(_) => "call_tool",
            Effect::Confirm(_) => "confirm",
            Effect::AskUser { .. } => "ask_user",
            Effect::Finished(_) => "finished",
            Effect::AwaitUnlock { .. } => "await_unlock",
            Effect::AwaitOwner { .. } => "await_owner",
        }
    }

    /// True for `Finished`.
    pub fn is_finished(&self) -> bool {
        matches!(self, Effect::Finished(_))
    }
}

/// Serializes `Effect::Act`'s command as `{"command": ...}` to avoid a duplicate `"type"` key.
mod act_command {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use crate::runner::RunnerCommand;

    #[derive(Serialize)]
    struct Ref<'a> {
        command: &'a RunnerCommand,
    }

    #[derive(Deserialize)]
    struct Owned {
        command: RunnerCommand,
    }

    pub(super) fn serialize<S: Serializer>(c: &RunnerCommand, s: S) -> Result<S::Ok, S::Error> {
        Ref { command: c }.serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<RunnerCommand, D::Error> {
        Owned::deserialize(d).map(|o| o.command)
    }
}

/// Coarse phase of the session loop, for the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Created, `Start` not yet received.
    #[default]
    Idle,
    /// Waiting for an observation.
    Observing,
    /// Waiting for the model.
    Thinking,
    /// Waiting for the runner.
    Acting,
    /// Waiting for the post-action observation.
    Verifying,
    /// Waiting for a tool result.
    CallingTool,
    /// Waiting for the user to confirm or answer.
    WaitingForUser,
    /// Finished.
    Finished,
    /// Waiting for the owner to unlock the phone.
    WaitingForUnlock,
    /// Waiting for something only the owner can do ([`Progress::owner_need`]).
    WaitingForOwner,
}

/// Progress snapshot read from the session (`Session::progress`) for the UI.
///
/// Not named as a proto type in the spec; placed here so `jarvis-agent`, `jarvis-ffi` and
/// `jarvis-sim` share one definition.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Progress {
    /// Steps taken so far.
    pub step: u32,
    /// Current phase.
    pub phase: Phase,
    /// Most recent action chosen. Its element has the number the model's prompts give that
    /// row; 0 for a saved step in a conversation, whose row no prompt has named.
    #[serde(default)]
    pub last_action: Option<Action>,
    /// Bundle id of the foreground app at the last observation.
    #[serde(default)]
    pub app: Option<String>,
    /// Model requests sent so far (retries included).
    #[serde(default)]
    pub model_calls: u32,
    /// Re-inferences after unparsable model output so far.
    #[serde(default)]
    pub parse_retries: u32,
    /// Whether the session is waiting for the owner to unlock the phone.
    #[serde(default)]
    pub waiting_for_unlock: bool,
    /// How long the current wait for an unlock has lasted, in milliseconds (0 when not
    /// waiting), as of the last event.
    #[serde(default)]
    pub locked_wait_ms: u64,
    /// Total time this session has spent waiting for unlocks, in milliseconds.
    #[serde(default)]
    pub locked_total_ms: u64,
    /// What only the owner can do and the session waits for (the looks in between included);
    /// `None` when it is not waiting for that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner_need: Option<OwnerNeed>,
    /// How long the current wait for the owner has lasted, in milliseconds (0 when not
    /// waiting), as of the last event.
    #[serde(default)]
    pub owner_wait_ms: u64,
    /// Stale-screen guard: observations taken before acting because the plan was older than
    /// `Policy::max_plan_age_ms` (the guard's extra cost).
    #[serde(default)]
    pub fresh_looks: u32,
    /// Stale-screen guard: plans not carried out because the screen changed before the
    /// action (a fresh look showed another app or another target, or the runner refused a
    /// command as `RunnerFailure::Stale`); each was decided again.
    #[serde(default)]
    pub stale_plans: u32,
    /// Sixteenth review (F9): the latest observation the session received was taken while
    /// the phone was locked (the lock screen), and no unlocked observation has come since.
    /// No screen text of such an observation may go to a remote device: the hub drops it
    /// whatever the shell passes (`jarvis_remote`).
    #[serde(default)]
    pub screen_locked: bool,
    /// Seventeenth review: the latest observation was of Jarvis's own app while the run
    /// does not drive it (the model got a stub for it), of an app the owner's rules deny (the
    /// session ends at it), or of a screen with a field for a password or a code, or one filled
    /// in during a sign-in. Or it is the owner's turn: a wait for them has begun (whatever app
    /// they have open meanwhile), and the session has not looked for itself since, also when
    /// the wait has ended the task. No screen text of such an observation may go to a remote
    /// device, nor the app and the action, which say as much: the hub drops them whatever the
    /// shell passes.
    #[serde(default)]
    pub screen_hidden: bool,
    /// The session has ended, and its summary says what is the owner's alone: what it needed
    /// them for and where, with which account, or which app they deny. Remote devices are told
    /// this end in the hub's own words.
    #[serde(default)]
    pub private_end: bool,
}
