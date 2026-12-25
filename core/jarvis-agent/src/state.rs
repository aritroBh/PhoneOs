//! The session's explicit states and the data each one waits with.

use std::collections::VecDeque;
use std::sync::Arc;

use jarvis_proto::{
    Action, CompactScreen, ConfirmRequest, OfferKind, Outcome, OwnerNeed, Phase, RequestKind,
    RunnerCommand, Screen, ToolCall,
};
use jarvis_safety::FirstUse;

/// Who chose an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    /// The model.
    Model,
    /// A learned flow being replayed.
    Replay,
}

/// How a decided action will be carried out.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Exec {
    /// Runner commands, sent one per `Effect::Act`.
    Runner(VecDeque<RunnerCommand>),
    /// A tool call.
    Tool(ToolCall),
}

/// Which part of a model step a [`Pending`] carries out. A `type … submit` is two parts
/// (sixth review): the typing, gated as a plain `type`, and, once the typed text checks out,
/// pressing Return in that field, gated on the screen as it is then as its own action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    /// The whole action (everything but a `type … submit`).
    Whole,
    /// The typing of a `type … submit`, without Return.
    Typing,
    /// Return after the typing of a `type … submit`, gated on the post-typing screen.
    Return,
}

/// An action that passed parsing, validation and safety, on its way to being executed.
/// `Debug` leaves out the runner commands (they carry substituted profile values) and the
/// screens.
#[derive(Clone, PartialEq)]
pub(crate) struct Pending {
    /// The action as decided: placeholders kept, `open_app` resolved to a bundle id. This is
    /// what history, flows and the log see (for both parts of a `type … submit`).
    pub action: Action,
    /// What was gated and what an approval is bound to (placeholders kept): `action`, but
    /// for the typing part of a `type … submit` the same `type` without `submit`, and for
    /// its Return part a `type` with `submit` naming the field on the post-typing screen
    /// (`bound`), whose text is already typed.
    pub gate: Action,
    /// Which part of the model step this is.
    pub stage: Stage,
    /// Who chose it.
    pub source: Source,
    /// The screen the model step was chosen on (original, unsanitised; for verification and
    /// recording).
    pub before: Arc<CompactScreen>,
    /// What learned routines read beside the element list of `before`.
    pub around: Arc<jarvis_memory::Around>,
    /// The prompt-safe copy of `before` (for describing what changed in the history).
    pub before_safe: Arc<CompactScreen>,
    /// The screen `gate` was gated on, which an approval is bound to: `before`, but the
    /// post-typing screen for the Return part of a `type … submit`.
    pub bound: Arc<CompactScreen>,
    /// The prompt-safe copy of `bound` (for the note when an approval no longer holds).
    pub bound_safe: Arc<CompactScreen>,
    /// The exact digest of the raw tree `bound` was compacted from: an approval holds only
    /// on a fresh look with the same digest.
    pub before_digest: jarvis_observe::ScreenDigest,
    /// That raw tree, for the few differences that are none (`Session::recheck_approved`,
    /// `Session::found_again`).
    pub bound_raw: Option<Arc<Screen>>,
    /// Where the content of what scrolls stood then (`jarvis_observe::CompactView::position`).
    pub position: u64,
    /// The raw node (index in the digest's node order) the target was listed from, if the
    /// action has a target: an approval holds only on the same node at the same position.
    pub before_target_source: Option<u32>,
    /// Prompt-safe description for the history.
    pub described: String,
    /// Verification must see a change for the step to count as a success.
    pub expect_change: bool,
    /// How to carry it out.
    pub exec: Exec,
    /// For `type`: the check that the text arrived, run on the next observation.
    pub check: Option<TypeCheck>,
    /// For `clear`: the check that nothing is left, run on the next observation.
    pub clear: Option<ClearCheck>,
    /// Of a `type … submit` only the Return is left: the text is empty, or it is in the field
    /// already. The step is a focusing tap (when the field is not focused) and Return.
    pub only_return: bool,
    /// What the history says behind a result that went well.
    pub note: Option<&'static str>,
    /// The text was typed into a field that does not show it, and nothing else says that it
    /// is there.
    pub unseen: bool,
    /// For the Return part: its field, and what that held when Return was decided.
    pub sends: Option<(u64, String)>,
    /// Fifteenth review (R1): the typing part of a `type … submit` was asked as one question
    /// that also said what its Return does — that question's category and whether it was
    /// phone only. Its approval covers the Return of the same plan, unless the Return asks
    /// for more on the screen after the typing (a riskier category, or phone only when the
    /// typing was not).
    pub covers_return: Option<(jarvis_proto::RiskCategory, bool, String)>,
    /// Sixteenth review (Rule T): the flow this action's question asks about — contexts read
    /// in this task that the owner has not allowed into the one the input goes to. Its note
    /// is part of the question (and of the summary an approval is checked against).
    pub flow: Option<FlowAsk>,
    /// Seventeenth review: the places this action's input goes to (empty for an action that
    /// is no input: `wait`, `look`, the text of `done`/`fail`/`ask_user`). A recorded step
    /// stores them (`FlowStep::place`).
    pub places: Vec<jarvis_safety::FlowContext>,
    /// Run 146: the verification already took its one settle look (a look that showed no
    /// change after [`crate::session::VERIFY_SETTLE_MS`]); the next reading concludes.
    pub settle_looked: bool,
    /// The risk category this part of the step was asked under (`None`: it was not asked):
    /// how a step of unknown result is recognised when it is tried again
    /// (`crate::evidence`).
    pub asked: Option<jarvis_proto::RiskCategory>,
    /// REAL-7: it presses the button of a system alert that only refuses
    /// (`jarvis_safety::refuses_system_alert`).
    pub refuses: bool,
    /// A command of this step was sent and what became of it is not known
    /// (`RunnerFailure::Unanswered`): the next screen is all there is to go by.
    pub unanswered: bool,
    /// This step is part of a sign-in: what its verifying look goes on with.
    pub secret: Option<SecretStep>,
    /// A sheet that was the owner's came up after this action and is gone (what it was, in
    /// fixed words): the verifying look says whether they went through with it.
    pub sheet: Option<&'static str>,
}

/// A step of a sign-in (`Session`'s `signin` module).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SecretStep {
    /// The tap that puts the cursor into a field Jarvis does not type into. The look after it
    /// uses the suggestion iOS then shows, or leaves the field to the owner.
    Focus {
        /// The field's fingerprint.
        field: u64,
    },
    /// The tap on iOS's own suggestion. The look after it finds the form filled in, or a
    /// sheet, or nothing yet.
    Fill(Box<SignIn>),
}

/// One sign-in as the owner's approval covers it: this place, this kind of entry, this
/// account. Nothing else is covered by it, and it is kept for the running task only.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct SignInKey {
    /// The places the entry goes into (`place_key`).
    pub place: String,
    /// What iOS fills in.
    pub kind: OfferKind,
    /// The account as iOS names it, lower-cased; `None` when it names none (a code).
    pub account: Option<String>,
}

/// A sign-in under way: what was tapped and how the form looked before.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SignIn {
    /// What the approval covers.
    pub key: SignInKey,
    /// The suggestion in Jarvis's words (`the saved password for alex@example.com`).
    pub what: String,
    /// The place's name as the question gave it.
    pub place: String,
    /// The field the cursor was in, by fingerprint.
    pub field: Option<u64>,
    /// The form's fields before the tap.
    pub before: Vec<FormField>,
    /// A sheet of the system's came up since the tap (Face ID, the passcode).
    pub sheet: bool,
    /// The wait for the owner after the tap is over: the next look without a filled form means
    /// that nothing came of it ...
    pub waited: bool,
    /// ... after this one more look.
    pub last_look: bool,
}

/// One field of a sign-in form, as told apart on a later look: by its identifier, else its
/// name, else its place. Holds no content: only whether it was empty, and a mark that changes
/// with it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FormField {
    /// The accessibility identifier.
    pub identifier: Option<String>,
    /// Its label, else its placeholder.
    pub name: Option<String>,
    /// Its frame.
    pub frame: jarvis_proto::Rect,
    /// It was a secure field, or one for a one-time code.
    pub secure: bool,
    /// The mark of its content (`None`: empty). For a secure field the runner's own
    /// (`UiNode::filled`), else a hash.
    pub mark: Option<u64>,
}

/// What ends a wait for the owner, besides its limit.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Until {
    /// The sheet is gone and the app is in front again.
    SheetGone,
    /// iOS filled the form in after a tap on its suggestion, or the form is gone; or nothing
    /// came of it (no sheet, nothing filled in) for [`crate::session::FILL_WAIT_MS`].
    Filled,
    /// The owner filled a field in: its mark changed and has rested for
    /// [`crate::session::TYPING_REST_MS`], or the field is gone.
    Typed {
        /// The field, as the form had it before.
        field: Box<FormField>,
        /// The mark seen last, and since when.
        seen: Option<(u64, u64)>,
    },
    /// The control the owner is to use changed, or is gone.
    Changed {
        /// The control's fingerprint.
        fingerprint: u64,
        /// Its state before: value, selected, enabled.
        was: (Option<String>, bool, bool),
    },
}

/// A wait for something only the owner can do (`Effect::AwaitOwner`). `Debug` holds names and
/// kinds only, as its parts do.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OwnerWait {
    /// What is needed now (a sheet that comes up meanwhile changes it).
    pub need: OwnerNeed,
    /// What was needed at first, once the sheet is gone.
    pub base: OwnerNeed,
    /// The app it is in (bundle id): the wait goes on while another app is in front, whose
    /// screen is not read.
    pub app: String,
    /// The place as the owner is told it; empty when not known.
    pub place: String,
    /// Nothing the owner was asked about led to it: they are told so.
    pub unexpected: bool,
    /// iOS offers no saved entry for this place: the owner is told so.
    pub no_offer: bool,
    /// What else the owner has to know before they type something secret there (whose page it
    /// is, whether they asked for this at all); empty when nothing.
    pub warnings: String,
    /// What ends it.
    pub until: Until,
    /// A sheet is up, or was during this wait.
    pub sheet: bool,
    /// What the look that ends it is for.
    pub then: Box<ObservePurpose>,
}

/// Sixteenth review (Rule T): a flow an action's question asks the owner to allow.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FlowAsk {
    /// Where the input goes (seventeenth review: every place it may reach — usually one).
    pub targets: Vec<jarvis_safety::FlowContext>,
    /// Twentieth review (R20-A): the destinations the question names (with more than one
    /// destination it names them instead of "here"; as many as fit): an approval allows the
    /// named sources into these only.
    pub dests: Vec<jarvis_safety::FlowContext>,
    /// Twenty-third review (R23): what an approval keeps, per named (destination, source)
    /// pair — an observe-kind pair and a pair of the action's own input are kept apart, so
    /// the two cannot be confused (twentieth review: one `Keep` per question).
    pub grants: Vec<FlowGrant>,
    /// The contexts read in this task (or held on the clipboard, for a paste) not yet
    /// allowed into `targets` that the question names: exactly what its approval allows.
    pub sources: Vec<jarvis_safety::FlowContext>,
    /// Seventeenth review: more sources were unallowed than the question could name; after
    /// its approval the action is decided again (the next question names the rest).
    pub partial: bool,
    /// The question's note naming them.
    pub note: jarvis_proto::QuestionRow,
    /// The question is asked for the flow alone (the action would otherwise run unasked):
    /// its decline blocks this flow only, never a risk category.
    pub only: bool,
}

/// Twentieth review (R20-A): what approving a flow question keeps. A kept approval never
/// covers a stronger kind of input than the one the owner was shown, and only the places the
/// question named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keep {
    /// Twenty-third review (R23): shown for a destination that only sees the step (a wait, a
    /// look, `press_home`, or a place on the screen besides the action's own destinations):
    /// an observe-only grant for the pair, for the task. It never covers a scroll or a tap.
    Observe,
    /// Shown for a scroll: a scroll-only grant for each named pair, for the task.
    Scroll,
    /// Shown for a full input with exactly one decidable destination: a full grant, for the
    /// task.
    Full,
    /// A swipe, an undecidable destination, or any other input with more than one own
    /// destination: the named pairs for this action only (a typing and its Return are one
    /// action).
    Action,
}

/// Twenty-third review (R23): one (destination, source) pair a flow question named, and
/// what its approval keeps for it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FlowGrant {
    /// Where the input goes (or who sees it).
    pub dest: jarvis_safety::FlowContext,
    /// What was read.
    pub source: jarvis_safety::FlowContext,
    /// What approving keeps for this pair.
    pub keep: Keep,
}

/// What a `type` action must leave in its field, checked after the text was typed.
/// `Debug` never shows the typed text or the field's contents.
#[derive(Clone, PartialEq)]
pub(crate) struct TypeCheck {
    /// What was typed (profile placeholders substituted).
    pub typed: String,
    /// Fingerprint of the target field on the screen the action was chosen on.
    pub field: Option<u64>,
    /// The field's text before typing, character for character.
    pub prior: Option<String>,
    /// The field's placeholder.
    pub placeholder: Option<String>,
    /// The field is known to show what it holds, so one without a value is empty.
    pub shows: bool,
    /// The screen the text was typed on (after the focusing tap).
    pub on: Arc<CompactScreen>,
    /// Repairs made so far (at most `crate::session::MAX_REPAIRS`).
    pub repairs: u32,
    /// How many of them typed (the others only deleted).
    pub retyped: u32,
    /// The text goes on key by key: sending it as a whole lost characters again.
    pub by_keys: bool,
    /// How many times in a row other keys were brought up for the next character.
    pub turned: u8,
    /// What the commands under way do to the text when they touch keys.
    pub touching: Touching,
    /// A key was refused since the text last came further. It is looked for once more.
    pub refused: bool,
    /// How far the text had come at the last repair: the next one needs it to be further, so
    /// a field that takes no more, or changes the text each time, ends it.
    pub came: Option<Came>,
    /// The last repair only deleted: what the whole field is to show now, before the rest
    /// is typed.
    pub keeps: Option<String>,
    /// The field's value at the previous mismatching reading of this verification (`None`
    /// before the first): a correction is sent only when two readings in a row are equal.
    pub last: Option<String>,
    /// Extra looks taken so far for this verification (at most
    /// [`crate::session::MAX_TYPING_LOOKS`]); they are not steps.
    pub looks: u32,
}

/// The keys the commands under way touch ([`TypeCheck::touching`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Touching {
    /// None: the text, or Deletes, went out as commands of their own.
    Nothing,
    /// They type some of what is missing, or bring up other keys.
    Some,
    /// They type all of it.
    Rest,
    /// One was not where it was, and none was touched after it.
    Refused,
}

/// How far typed text has come: how many characters of it are right from the start, then how
/// few wrong ones stand behind them.
pub(crate) type Came = (usize, std::cmp::Reverse<usize>);

/// What a `clear` action must do to its field, checked after the Deletes.
#[derive(Clone, PartialEq)]
pub(crate) struct ClearCheck {
    /// Fingerprint of the field.
    pub field: u64,
    /// The field is known to show what it holds.
    pub shows: bool,
    /// What it held before the Deletes just sent, character for character.
    pub held: String,
    /// How many Deletes were just sent.
    pub sent: usize,
    /// Rounds of Deletes so far (at most `crate::session::MAX_CLEAR_ROUNDS`).
    pub rounds: u32,
    /// As [`TypeCheck::last`].
    pub last: Option<String>,
    /// As [`TypeCheck::looks`].
    pub looks: u32,
}

/// Text Jarvis typed and read back, while it is the last thing it typed: when the same step
/// comes again, the text is not typed a second time.
#[derive(Clone, PartialEq)]
pub(crate) struct InField {
    /// The app in front.
    pub app: String,
    /// The field's fingerprint.
    pub field: u64,
    /// The text of the action (placeholders kept).
    pub text: String,
    /// All the field held then, character for character.
    pub value: String,
    /// Its Return was asked for and not carried out.
    pub unsent: bool,
}

impl std::fmt::Debug for Pending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let exec = match &self.exec {
            Exec::Runner(q) => format!("{} runner command(s)", q.len()),
            Exec::Tool(call) => format!("tool {}", call.name),
        };
        f.debug_struct("Pending")
            .field("action", &self.action.name())
            .field("stage", &self.stage)
            .field("source", &self.source)
            .field("described", &self.described)
            .field("expect_change", &self.expect_change)
            .field("exec", &exec)
            .field("check", &self.check)
            .field("settle_looked", &self.settle_looked)
            .field("unanswered", &self.unanswered)
            .field("secret", &self.secret)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for TypeCheck {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TypeCheck")
            .field("typed_chars", &self.typed.chars().count())
            .field("field", &self.field)
            .field("repairs", &self.repairs)
            .field("looks", &self.looks)
            .finish_non_exhaustive()
    }
}

/// What the session does once a fresh observation is in after an unlock.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Resume {
    /// Decide on the fresh screen (model or learned flow), as after any observation.
    Decide,
    /// A confirmation was pending when the phone locked: ask it again when the fresh screen
    /// is the one it was asked about, otherwise drop it and decide.
    Reconsider(Box<Pending>),
    /// The session was waiting for the owner when the phone locked: look, and go on waiting or
    /// end the wait.
    Owner(Box<OwnerWait>),
}

/// The effect a lock interrupted, whose late reply is absorbed (once) while waiting.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Late {
    /// `Infer`: the output is discarded (the screen will be read again).
    Model,
    /// `Act`: the result is discarded (the action's outcome is unknown either way).
    Act,
    /// `CallTool`: tools do not need the screen, so a result that still arrives is recorded.
    Tool(Box<Pending>),
    /// `Confirm`: a decline is honoured, an approval is not carried across the lock.
    Decision {
        /// What was asked.
        request: ConfirmRequest,
        /// For a first-use approval: what it approves.
        approves: Option<FirstUse>,
        /// History description of the action.
        described: String,
        /// Who chose the action.
        source: Source,
        /// The action (for the log).
        action: Action,
        /// Which part of the model step was asked about (a declined Return leaves the text
        /// typed).
        stage: Stage,
        /// The flow the question asked about (Rule T), when it did.
        flow: Option<Box<FlowAsk>>,
    },
    /// `AskUser`: an answer that arrives is recorded.
    Answer {
        /// The question as the owner saw it.
        question: String,
        /// History description of the question.
        described: String,
    },
}

/// Twenty-fourth review (R24): why the session looks at the screen. Every observation the
/// session asks for names its reason (`Session::start_look`, the one place an
/// `Effect::Observe` is built).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Why {
    /// A look the session owes: never refused.
    Owed(Owed),
    /// A look the session chooses: refused while a place on the current screen has a
    /// source not allowed into it at the observe kind (`Session::restricted`).
    Chosen(Chosen),
}

/// R24 (a) and (b): the looks that are never refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owed {
    /// The first look of a task (nothing has been read: no source exists).
    FirstLook,
    /// (a) The one look after a runner command the session sent: what the command did (the
    /// look after an action's last command, after a focusing tap, after a failed or refused
    /// command, after the activation or settle wait of the look after an approval, after a
    /// typing check's settle wait).
    AfterCommand,
    /// The look after a tool's result (the tool call, like a command, was sent).
    AfterTool,
    /// (b) The look after the owner answered an `ask_user` question.
    AfterAnswer,
    /// (b) The look after an unlock.
    AfterUnlock,
    /// (b) The look after an owner's approval (it re-checks digest, target and gate).
    AfterApproval,
    /// The looks of a wait for the owner: one per tick of the shell's timer, whatever the
    /// model read or chose, so their number and moments tell a place on the screen nothing
    /// about it.
    OwnerWait,
}

/// R24: the looks the session chooses, each with its no-look path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Chosen {
    /// The stale-screen guard's fresh look before an old plan that would be sent unasked.
    /// Refused: the step is not sent (a failed step).
    StaleGuard,
    /// The thin-tree vision fallback's screenshot. Refused: the model is asked without one.
    VisionFallback,
    /// A model-chosen `look` that Rule T lets through. Refused: not looked (told).
    ModelLook,
    /// One more look at the home screen's search results before a held-back Return.
    /// Refused: Return is not pressed.
    SearchSettle,
    /// The verify look of an action whose plan sent nothing (cannot happen for validated
    /// actions). Refused: a failed step.
    NothingSent,
    /// Run 146: the one more look, after a settle wait, at the screen after an action that
    /// was expected to change it and did not yet (`Session::verify`). Refused (checked
    /// before the wait is sent, and again before the look): the first reading concludes.
    VerifySettle,
    /// The one more look, after a settle wait, at a screen a learned routine's next step (or
    /// its end) does not fit. Refused: the model takes over at once.
    RoutineSettle,
}

/// Why the session is waiting for an observation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ObservePurpose {
    /// A fresh screen to decide the next action on.
    Decide,
    /// A screenshot for a vision request.
    Vision,
    /// The screen after executing `Pending`, to verify it.
    Verify(Box<Pending>),
    /// The first screen after an unlock, with a confirmation that was pending when the
    /// phone locked (see [`Resume::Reconsider`]).
    Reconsider(Box<Pending>),
    /// A fresh look after the owner approved an action: it runs only if the approval's
    /// four records hold (raw digest, compact content, the target's raw node, the identical
    /// summary; see [`ApprovalLook`] and `Session::recheck_approved`).
    Approved(Box<ApprovalLook>),
    /// One more look at the home screen's search results after typing, before the held-back
    /// Return (which opens the top hit) is pressed.
    Settle(Box<Settle>),
    /// Stale-screen guard: a fresh look before acting on a plan older than
    /// `Policy::max_plan_age_ms`; the action runs (through the full gate, on the fresh
    /// screen) only if the same app is in front and its target is the same control (see
    /// `Session::plan_holds`).
    Replan(Box<PlanBasis>),
    /// Fifteenth review (F5): the look after a typing's (or a clear's) focusing tap, before
    /// its `TypeText` (or Deletes): sent only if the planned field holds the focus (see
    /// `Session::after_focus_tap`).
    Focus(Box<FocusCheck>),
    /// A look during a wait for the owner: is it done?
    Owner(Box<OwnerWait>),
}

/// The rest of a typing's (or a clear's) commands, held after its focusing tap until a look
/// shows where the focus went.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FocusCheck {
    /// The commands still to send (the `TypeText`, or the Deletes, first).
    pub queue: VecDeque<RunnerCommand>,
    /// The action.
    pub pending: Box<Pending>,
    /// Run 147: the one settle wait and look taken because no input showed focus yet.
    pub settled: bool,
    /// Run 147: the one repeated focusing tap sent (the field had still not taken focus).
    pub retapped: bool,
}

/// A screen-touching action the model (or a flow) chose, held while the session looks
/// again because the observation it was planned on is older than `Policy::max_plan_age_ms`.
/// `Debug` shows the action's name only.
#[derive(Clone)]
pub(crate) struct PlanBasis {
    /// The action as chosen (element numbers of `seen`).
    pub action: Action,
    /// Who chose it.
    pub source: Source,
    /// The observation it was chosen on.
    pub seen: crate::session::Current,
    /// The owner would have been asked about the step itself there, not only about the app or
    /// about what was read elsewhere.
    pub deed: bool,
}

impl PartialEq for PlanBasis {
    fn eq(&self, other: &Self) -> bool {
        self.action == other.action
            && self.source == other.source
            && self.seen.same_observation(&other.seen)
    }
}

impl std::fmt::Debug for PlanBasis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanBasis")
            .field("action", &self.action.name())
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

/// The look after an approval, with what it has used of its two retries: one activation
/// of the app the question was asked in (when the agent's own app or the home screen is in
/// front) and one settle wait before a last look. Neither is a step of the task.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ApprovalLook {
    /// The approved action, as planned on the screen it was asked about.
    pub pending: Box<Pending>,
    /// The risk confirmation that was approved (`None` when only a first-use approval was
    /// asked).
    pub approved: Option<ConfirmRequest>,
    /// The places on that screen (FLO-5: the exact digest leaves out where the cursor is, and
    /// an address field with the cursor in it no longer says whose page is shown).
    pub on: Vec<jarvis_safety::FlowContext>,
    /// Review pass 41 (e): another question follows this approval (`approved` is the one just
    /// answered): the action with the screen it was planned on. When that plan still holds on
    /// the fresh look, the question is composed there; `None`: the approved action itself
    /// follows.
    pub asks_next: Option<Box<PlanBasis>>,
    /// The asked app was brought back to the front once.
    pub activated: bool,
    /// The one settle wait was taken.
    pub settled: bool,
}

/// A typed home-screen search whose Return (gated on its own) waits for the results to
/// settle.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Settle {
    /// The typing part (its text already typed and checked).
    pub pending: Box<Pending>,
    /// Fingerprint of the field the text went into (where Return is pressed).
    pub field: Option<u64>,
    /// The result labels of the previous look.
    pub labels: Vec<String>,
    /// Looks taken so far for this Return.
    pub looks: u32,
}

/// The session state machine. Exactly one effect is outstanding in every non-final state.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum State {
    /// Created; waiting for `Start`.
    Idle,
    /// `Effect::Observe` is outstanding.
    AwaitingObservation {
        /// What the observation is for.
        purpose: ObservePurpose,
    },
    /// `Effect::Infer` is outstanding.
    AwaitingModel {
        /// Kind of the request that was sent (retries reuse it).
        kind: RequestKind,
    },
    /// `Effect::Act` is outstanding; `queue` holds the commands still to send.
    AwaitingAct {
        /// Remaining commands of this action.
        queue: VecDeque<RunnerCommand>,
        /// The action being executed.
        pending: Box<Pending>,
        /// The outstanding command is the action's first: if the runner refuses it, nothing
        /// of the action has happened.
        fresh: bool,
    },
    /// `Effect::Act` is outstanding for the look after an approval: the activation of the
    /// app the question was asked in, or the settle wait. An observation follows either way.
    AwaitingRelook {
        /// The look it prepares.
        look: Box<ApprovalLook>,
    },
    /// `Effect::Act` is outstanding that brings back the app the owner was asked in (see
    /// `Session::bring_back`). A look to decide on follows either way.
    AwaitingReturn,
    /// `Effect::Act` is outstanding for the settle wait before another look at a typed field
    /// that did not match yet (see `Session::verify_typing`). A `Verify` observation follows.
    AwaitingTypeWait {
        /// The typing under verification (its check holds the readings so far).
        pending: Box<Pending>,
    },
    /// Run 146: `Effect::Act` is outstanding for the settle wait before the one more look at
    /// the screen after an action that showed no change yet (see `Session::verify`). A
    /// `Verify` observation follows unless the look is refused.
    AwaitingVerifyWait {
        /// The action under verification (`settle_looked` set).
        pending: Box<Pending>,
    },
    /// `Effect::Act` is outstanding for the settle wait before one more look at a screen a
    /// learned routine's next step does not fit yet (see `Session::routine_step`). A `Decide`
    /// observation follows unless the look is refused.
    AwaitingRoutineWait,
    /// `Effect::Act` is outstanding for the Home press that leaves an app on the deny list
    /// which happened to be open when the task began (see `Session::leave_unread`). A `Decide`
    /// observation follows unless the phone locked.
    AwaitingHome,
    /// Run 147: `Effect::Act` is outstanding for the settle wait, or the one repeated
    /// focusing tap, of a typing whose field showed no focus after its focusing tap (see
    /// `Session::after_focus_tap`). A `Focus` observation follows.
    AwaitingFocusRetry {
        /// The typing held before its text.
        check: Box<FocusCheck>,
    },
    /// `Effect::CallTool` is outstanding.
    AwaitingTool {
        /// The call being executed.
        pending: Box<Pending>,
    },
    /// `Effect::Confirm` is outstanding.
    AwaitingConfirm {
        /// The action waiting for approval.
        pending: Box<Pending>,
        /// What the user was asked.
        request: ConfirmRequest,
        /// For a first-use approval: the app, site or tool it approves (declining denies it
        /// for the session).
        approves: Option<FirstUse>,
        /// The risk confirmation still to ask once this one is approved.
        then: Option<ConfirmRequest>,
        /// Sixteenth review: when `then` is a first-use approval asked after the flow
        /// question (Rule T asks the flow first), what it approves.
        then_approves: Option<FirstUse>,
    },
    /// `Effect::AskUser` is outstanding.
    AwaitingAnswer {
        /// The question alone, as the history and the prompt keep it.
        question: String,
        /// History description of the question.
        described: String,
        /// The place said before it (`Session::question_place`).
        place: Option<String>,
    },
    /// `Effect::AwaitUnlock` is outstanding: the phone is locked.
    AwaitingUnlock {
        /// What to do after the fresh observation.
        resume: Resume,
        /// The interrupted effect, while its reply may still arrive.
        late: Option<Late>,
    },
    /// `Effect::AwaitOwner` is outstanding: something only the owner can do is on the phone.
    AwaitingOwner {
        /// What for, and how it ends.
        wait: Box<OwnerWait>,
    },
    /// Over; every further step returns this outcome.
    Finished(Outcome),
}

impl State {
    /// Short name for protocol-error messages.
    pub(crate) fn name(&self) -> &'static str {
        match self {
            State::Idle => "not started",
            State::AwaitingObservation { .. } => "waiting for an observation",
            State::AwaitingModel { .. } => "waiting for the model",
            State::AwaitingAct { .. }
            | State::AwaitingRelook { .. }
            | State::AwaitingReturn
            | State::AwaitingTypeWait { .. }
            | State::AwaitingVerifyWait { .. }
            | State::AwaitingRoutineWait
            | State::AwaitingHome
            | State::AwaitingFocusRetry { .. } => "waiting for the runner",
            State::AwaitingTool { .. } => "waiting for a tool result",
            State::AwaitingConfirm { .. } => "waiting for a confirmation",
            State::AwaitingAnswer { .. } => "waiting for an answer",
            State::AwaitingUnlock { .. } => "waiting for the phone to be unlocked",
            State::AwaitingOwner { .. } => "waiting for the owner",
            State::Finished(_) => "finished",
        }
    }

    /// The wait for the owner this state belongs to: the wait itself, or one of its looks.
    pub(crate) fn owner_wait(&self) -> Option<&OwnerWait> {
        match self {
            State::AwaitingOwner { wait }
            | State::AwaitingObservation {
                purpose: ObservePurpose::Owner(wait),
            } => Some(wait),
            _ => None,
        }
    }

    /// The UI phase.
    pub(crate) fn phase(&self) -> Phase {
        match self {
            _ if self.owner_wait().is_some() => Phase::WaitingForOwner,
            State::AwaitingOwner { .. } => Phase::WaitingForOwner,
            State::Idle => Phase::Idle,
            State::AwaitingObservation {
                purpose: ObservePurpose::Verify(_),
            } => Phase::Verifying,
            State::AwaitingTypeWait { .. } | State::AwaitingVerifyWait { .. } => Phase::Verifying,
            State::AwaitingFocusRetry { .. } => Phase::Acting,
            State::AwaitingObservation { .. }
            | State::AwaitingRelook { .. }
            | State::AwaitingReturn
            | State::AwaitingRoutineWait
            | State::AwaitingHome => Phase::Observing,
            State::AwaitingModel { .. } => Phase::Thinking,
            State::AwaitingAct { .. } => Phase::Acting,
            State::AwaitingTool { .. } => Phase::CallingTool,
            State::AwaitingConfirm { .. } | State::AwaitingAnswer { .. } => Phase::WaitingForUser,
            State::AwaitingUnlock { .. } => Phase::WaitingForUnlock,
            State::Finished(_) => Phase::Finished,
        }
    }
}
