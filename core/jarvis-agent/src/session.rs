//! The session: one task, driven by the shell one event at a time.
//!
//! `step` takes the current [`State`] out, dispatches to one handler per state, and every
//! handler leaves a new state behind with exactly one effect outstanding. An event that does
//! not belong to the current state finishes the session `Failed` with a `protocol error`
//! summary; `Cancel` is honoured in every unfinished state; once finished, every step returns
//! the same `Finished` effect.
//!
//! Budget accounting (what guarantees termination): every action taken from the model or a
//! learned flow counts one step before anything else happens to it, every model request is
//! preceded by a budget check, parse retries are capped per step, model failures are retried
//! at most [`MAX_MODEL_RETRIES`] times in a row (each counting as a failed action), and every
//! wait for the shell is bounded by the time budget, checked on each event.
//!
//! First-use approval: before the first state-changing action inside an app that is neither
//! approved in memory, approved earlier in this session, `Trusted`, SpringBoard nor the
//! agent's own app, the session asks `FirstUse` ("Let Jarvis act in Shop
//! (com.example.shop)?"). When the same action also needs a risk confirmation, that is asked
//! second, as its own prompt (a first Pay tap in a new app asks twice). A declined app is off
//! limits for the rest of the session: any later action inside it, `open_app` into it, a link
//! that opens it, or a tool acting on it finishes the session `Blocked`. Learned-flow steps
//! take exactly the same path as model actions.
//!
//! The same question comes before the first link to a web site ("Let Jarvis open links to
//! news.example?"; `sms:`, `mailto:` and the like ask for the app they open) and before the
//! first call of a tool that declares no app, unless it reaches nothing (a clock). When the
//! link or the call asks for another reason anyway, that one question names the site or the
//! tool and serves for both; it is then no lasting approval. A first use is kept for later
//! tasks only when the owner approved it by touch on the phone; for a site or a tool, only in
//! a task they started there themselves (one that a paired device or the microphone started
//! keeps it for that task).
//!
//! Approvals are not acted on blind: the owner may answer long after the question, so once
//! the last confirmation of a runner action is approved the session observes again and runs
//! the action only if the four records of the approval hold on the fresh screen: the raw
//! tree's exact digest with every node's frame and shown bit (A1,
//! `jarvis_observe::screen_digest`: no
//! tolerance; a screen with live-updating text cannot be confirmed, fail closed), the
//! compact screen's content (A2), the target's raw node (A3) and the identical summary in
//! the same category (A4); the action is re-planned on the fresh screen, see
//! `recheck_approved`; otherwise the model is told it was not done and the action goes
//! through the full gate again.
//!
//! Plans are not acted on blind either (the stale-screen guard, `ARCHITECTURE.md`): an
//! action that touches the page, chosen on an observation older than
//! `Policy::max_plan_age_ms`, is preceded by a fresh look and runs (gated on that look) only
//! when the same app is in front and its target is the same control (`plan_holds`);
//! otherwise the model decides again. Every gesture and typing command carries the app it
//! was planned on, and a runner refusal because another app is in front
//! (`RunnerFailure::Stale`) is handled like a locked one. After a typing's focusing tap the
//! session looks at where the focus went before typing (`after_focus_tap`).
//!
//! Screen source: an observation parsed from the third-party runner's text format
//! (`Event::ObservedRunnerText`) is unverified: every state-changing runner action on it
//! asks (at least `Unverified`, the summary starting with a fixed warning), learned flows
//! included (`jarvis_safety::ScreenSource`). Within one approval, and never as a step,
//! the look may bring the asked app back once (when the agent's own app or the home screen
//! is in front) and wait [`APPROVAL_SETTLE_MS`] once for a settling screen before a last
//! look: `Observe`, (`LaunchApp`, `Observe`), (`Wait`, `Observe`) (see `act_approved`).
//!
//! Skills: with `SessionConfig::skill` the prompt carries the owner's guidance, and a skill
//! with `confine_to_apps` refuses actions outside its apps (`jarvis_safety::check_confinement`;
//! refused like a deny-list hit, so a second attempt finishes `Blocked`). A skill only
//! narrows: deny list, trust levels, first-use approval and confirmations apply unchanged.
//!
//! Locked phone: a passcode-locked iPhone cannot be driven (black screenshots, dead taps, no
//! app brought forward) and no runner can enter the passcode. **The core never tries to
//! unlock the phone and never handles a passcode.** It learns of a lock from a locked
//! observation, a command refused with `RunnerFailure::DeviceLocked`, or
//! `Event::DeviceLocked`; it then emits `Effect::AwaitUnlock` (re-emitted on `Tick`) and
//! takes no model call, action, step or failure while waiting. The resume rule is
//! **re-observe before acting**: nothing decided before the lock is executed after it
//! without a fresh observation. Per state when the lock arrives:
//!
//! | Waiting for | What happens to it |
//! |---|---|
//! | an observation (decide / vision) | dropped; after the unlock the fresh screen is decided on |
//! | an observation to verify an action | the action ran but its result is unknown: the model is told, the step is not learned |
//! | the model | the request is dropped (a late reply is ignored) and made again on the fresh screen |
//! | the runner, nothing of the action done yet | the action is dropped unexecuted (its step refunded) and decided again |
//! | the runner, part of the action done | as for verification: result unknown, told, not learned |
//! | a tool | a result that still arrives while locked is recorded; otherwise its result is unknown |
//! | a confirmation (or the look after an approval, its activation or settle wait) | kept: asked again after the unlock when the screen is unchanged, else dropped; a decline sent while locked is honoured, an approval is not (the owner approves a screen they can see) |
//! | an answer | an answer sent while locked is recorded; otherwise the question is dropped and decided again |
//! | what only the owner can do (Face ID, a password, a purchase), its looks included | kept: after the unlock the session looks again and goes on waiting; the locked time is not the owner's |
//!
//! A learned-flow step is never carried across a lock: it is derived again from the fresh
//! screen, and a step whose result the lock made unknown ends the replay (the model takes
//! over). A session in which a lock left any action's result unknown never saves a learned
//! flow. Locked time does not count against `max_duration_ms`; waiting longer than
//! `max_locked_wait_ms` finishes `Interrupted`.
//!
//! Signing in, and everything only the owner can do ([`signin`], `ARCHITECTURE.md`, "Signing
//! in"): Jarvis never types a password or a code. It taps iOS's own suggestion after one
//! question, and waits for the owner (`Effect::AwaitOwner`, re-emitted after every look the
//! shell's `Tick` asks for) while a sheet is up that is theirs, or a field is theirs to fill in:
//! no model call, no action, no step, and no time off the task's budget; `max_owner_wait_ms`
//! ends it `Interrupted`.
//!
//! Typed text is checked: after a `type`, the next observation must show the text in the
//! field (`crate::typing::check_typed`). On a mismatch the session deletes what arrived and
//! types once more; a second mismatch is reported to the model as a failed step.
//!
//! A `type … submit` is one model step carried out in two gated parts (sixth review): the
//! typing, gated as a plain `type`; then, once the text checks out, pressing Return in that
//! field on the screen as it is *then*, through the full gate as its own action (classified,
//! asked with a summary of that screen, bound to it and looked at again after an approval;
//! pressed at once when nothing asks), see `Session::gate_return`. A decline leaves the
//! text typed ("typed, not submitted"). Fifteenth review (R1): text that is not the owner's
//! is asked before it is typed, in one question that also says what Return does; that
//! approval covers the Return unless the screen after the typing asks for more
//! (`Pending::covers_return`). `type` without an element needs a listed focused
//! field. Every tap lands on the control it names (`jarvis_safety::tap_spot`: geometry
//! decides, any drawn node may cover a point; full-width navigation and tab bars of a typed
//! tree are drawn over the content under them); a covered control is refused ("not done: …
//! is covered by …"), and so is a `tap_point` on the keyboard.
//!
//! Small models need more than "ok": every step that worked says what visibly changed
//! (`crate::changes`), a step or a round of steps that comes again and again without bringing
//! anything new is warned about and finally stopped (`crate::rounds`), and `done` is not taken
//! as a success right after the owner declined something or a step failed, with nothing
//! working since.
//! A tap on the home screen launches what it hits, so the icon gets `open_app`'s checks
//! before the tap is sent (`crate::commands::home_launch`); a tap Jarvis cannot name (no
//! listed element, or the keyboard) is always asked, and no launch-by-Return happens while
//! a denied app is among Spotlight's results (looked at twice, see `on_settle`).

mod front;
mod signin;

use std::borrow::Cow;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use jarvis_memory::{Around, LogEntry, LogStep, MemoryStore, RecordedStep, Recorder, Replayer};
use jarvis_observe::{
    compact_view, diff, estimate_tokens, marks, screen_digest, screen_digest_any_case, screen_hash,
    InputText, ScreenDigest, TypingKey,
};
use std::collections::VecDeque;

use jarvis_proto::{
    render_rows, Action, Answerer, AppInfo, BarNode, CatalogApp, CompactScreen, ConfirmRequest,
    ConfirmStage, ConfirmTarget, Effect, Element, Event, ImageRef, Key, ModelRequest, Observation,
    Outcome, OutcomeStatus, Point, Progress, QuestionRow, QuestionRowKind, RawInput, RawNode,
    RequestKind, RiskCategory, Role, RunnerCommand, Screen, SessionConfig, Size, TaskSpec,
    TimedEvent, ToolCall, ToolResult, ToolSpec,
};
use jarvis_safety::gestures::denormalize;
use jarvis_safety::{address_in, is_address_input, typed_address, SYSTEM_BROWSER};
use jarvis_safety::{
    approval_context, check_app, check_app_name, check_confinement, classify_from, control_at,
    copy_control, evaluate_sheeted, first_use, first_use_question, first_use_request, flow_checked,
    flow_note_in, fold_char, handoff_control, handoff_note, home_view, in_alert, insert_control,
    is_invisible, is_launcher, is_spotlight, is_springboard, is_unidentified_app,
    label_names_denied_app, leaves_out, link_app, names_the_flow, observed_places, paste_note,
    plain_app_name, point_is_clear, question_beside, quoted_text, redact, redact_screen,
    refuses_system_alert, return_question_beside, sanitize_screen_text,
    sanitize_screen_text_with_limit, search_names_denied_app, sensitive_note, tool_place,
    touches_screen, unreadable_cause, url_destination, verb_of, wait_level,
    widget_names_denied_app, Beside, Budget, BudgetVerdict, Confinement, Covered, CoveredBy,
    Decision, FirstUse, FlowContext, FlowRoom, Foreign, InputKind, PointError, ScreenPlaces,
    ScreenSource, ScreenTree, TypedText, Verdict, COVERS_ALL, COVERS_ALL_PREFIX, HOME_SCREEN_READ,
    MAX_LONG_PRESS_MS, MAX_SCREEN_TEXT_CHARS, MAX_WAIT_MS, SCREEN_PICTURE, SPOTLIGHT, SYSTEM_ALERT,
    UNIDENTIFIED_APP, UNREADABLE_SCREEN_PREFIX,
};

use crate::act::{Out, TypedState};
use crate::changes::{
    describe_change, describe_change_since, describe_own_change, describe_return, place,
};
use crate::commands::{
    by_keys, home_launch, is_widget, launcher_launch, launches, plan, resolve_app, should_change,
    spotlight_launch, type_commands, AppTarget, HomeLaunch, PlanError, MAX_BY_KEYS,
    MAX_CLEAR_DELETES,
};
use crate::conversation::Conversation;
use crate::evidence::{changed_beside, weight, Before, Doubt, Evidence, Silence, Tried, Weight};
use crate::greyed::Form;
use crate::history::{clean, describe, Entry, History, ASK_USER, MAX_SHOWN, OPEN_URL};
use crate::owner::OwnerWords;
use crate::parser::{
    cut_off_answer, open_text, parse_model_output, ParseError, DEFAULT_LONG_PRESS_MS,
};
use crate::profile::{
    mask, owner_values, sanitize_keys, sensitive_keys_in, sensitive_texts, substitute,
};
use crate::prompt::{self, PromptParts};
use crate::rounds::{asked_times, step_key, Rounds, Step, Tries};
use crate::schema::{action_gbnf_for, action_json_schema_for, Numbers, Offer, MIN_LONG_PRESS_MS};
use crate::state::{
    ApprovalLook, Came, Chosen, ClearCheck, Exec, FlowAsk, FlowGrant, FocusCheck, FormField,
    InField, Keep, Late, ObservePurpose, Owed, Pending, PlanBasis, Resume, SecretStep, Settle,
    SignInKey, Source, Stage, State, Touching, TypeCheck, Why,
};
use crate::tools::{check_call, date_note, relevant, signature, MAX_TOOLS, MAX_TOOL_LINE_CHARS};
use crate::typing::{
    arrived_inside, begins_like, check_typed, may_go_on, repair, MismatchKind, Repair, TypedVerdict,
};

mod again;
mod left_out;
mod offers;
mod routine;
mod told_once;

use front::{OpenBefore, Withheld};
use offers::DeadEnds;
use routine::Fit;
pub use signin::{FILL_WAIT_MS, TYPING_REST_MS};
use told_once::ToldOnce;

/// How a task ends that met nothing but a notification nobody swiped away.
pub const BANNER_IN_THE_WAY: &str =
    "Gave up: a notification stayed on the screen and was in the way.";

/// Stale-screen guard: fresh looks in a row, for one step, that may send the model back to
/// decide again because the screen changed before its action; the next change is a failed
/// step (so the failure budget and the stuck guard apply).
pub const MAX_REPLANS: u32 = 2;
/// Twenty-fourth review (R24, backstop): the stale-screen guard's fresh looks in one stretch
/// without a sent runner command (a sent command is progress and starts a new stretch).
/// Past it an old plan that would be sent unasked is a failed step without a look; an
/// owner's answer does not start a new stretch.
pub const MAX_STALE_LOOKS: u32 = MAX_REPLANS + 1;
/// Stale-screen guard: how far (points, per edge) a target's or a node's frame may move
/// between the planned-on and the fresh look and still be the same.
const PLAN_FRAME_TOLERANCE: f64 = 2.0;
/// Identical (screen, action) pairs that count as stuck.
const STUCK_REPEATS: u32 = 3;
/// The same for `wait`. Waiting is the one action whose point is that the screen has not
/// changed yet (a page still loading, a sheet still animating), so it gets more room; the
/// step and time budgets still bound it.
const STUCK_WAIT_REPEATS: u32 = 8;
/// A step, or a round of steps, that works and brings nothing new, this many times in a row,
/// draws the first warning (`crate::rounds`).
const REPEAT_WARN: usize = 3;
/// ... and this many the second, last warning; one more proposal finishes `Failed`.
const REPEAT_FINAL: usize = 5;
/// App deny-list hits after which the session is blocked.
const MAX_APP_DENIALS: u32 = 2;
/// Commands in a row that may be refused by a lock and count as "nothing happened" (decided
/// again after the unlock, at no cost). One: the phone locks by itself when nobody touches it.
const MAX_LOCK_REFUSALS: u32 = 1;
/// Times in a row a question is asked again because its answer was too long. Not without end:
/// the request, the skill and earlier answers can fill the model's window so that no answer
/// fits beside them, not even "Yes".
const MAX_REFUSED_ANSWERS: u32 = 2;
/// The way out when none of them fitted, after the reason.
const ANSWERS_DO_NOT_FIT: &str =
    "Start again with a shorter request, or choose a model with a larger window.";
/// Approved actions in a row not carried out because the screen changed after the approval, after
/// which the session ends `Failed`: a screen that keeps changing must not keep the owner
/// answering prompts until the step budget runs out (a harmless step between prompts
/// resets the failure count, so the failure budget alone does not bound it).
pub const MAX_STALE_APPROVALS: u32 = 3;
/// The settle wait before the last look after an approval, when a look showed a screen
/// other than the approved one (a sheet still animating away, a keyboard dismissing, an app
/// switch finishing).
pub const APPROVAL_SETTLE_MS: u64 = 500;
/// Most looks at the home screen's search results before a held-back Return: it is pressed
/// once two looks in a row show the same results, and not at all if they keep changing.
pub const MAX_SETTLE_LOOKS: u32 = 3;
/// Longest summary of a task, in characters. The final answer is one, so it is as long as what
/// the owner may write; the longest reply has room for about 500 words. Whoever shows it in less
/// room cuts it there: the history, a paired device and the voice do.
const MAX_SUMMARY_CHARS: usize = 2_000;
/// Most extra looks at a typed field that does not match yet (each after
/// [`TYPING_LOOK_MS`]): a correction needs two equal mismatching readings in a row, and a
/// field still changing after these looks is reported, not corrected.
pub const MAX_TYPING_LOOKS: u32 = 3;
/// Most repairs of one typing: typing on where the text stopped, or deleting a wrong end.
/// Text entry is known to stop after three or four characters and report success; each repair
/// needs the text to have come further than before the last one, so a field that takes no
/// more, or changes what is typed, ends them early.
pub const MAX_REPAIRS: u32 = 8;
/// Most rounds of [`MAX_CLEAR_DELETES`] Deletes one `clear` sends, while the text gets
/// shorter: every Delete is a command of its own, so 256 characters take the phone a while,
/// and the model may go on with another `clear`.
pub const MAX_CLEAR_ROUNDS: u32 = 4;
/// The settle wait before each extra look at a typed field.
pub const TYPING_LOOK_MS: u64 = 400;
/// Run 146: the settle wait before the one more look at the screen after an action that was
/// expected to change it and showed no change on the first look (`Session::verify`). The
/// time between an action and its verifying look used to be only the runner's overhead:
/// on the Mac a SwiftUI switch tapped by a replayed step still read `value="0"` 1.42 s
/// after the tap (a faster runner), and `1` at 2.58 s in the run that learned the step.
/// The second look comes at least this long after the first one finished, plus one look's
/// overhead (about 1.2 s on that run): past 3 s after the tap, beyond what any run showed,
/// while a screen that really did not change costs under a second more, and only then.
pub const VERIFY_SETTLE_MS: u64 = 800;
/// Characters of a tool's output kept in the history: the shell's lists hold at most ten
/// entries of about 70 characters and say what they left out, so they arrive whole.
const MAX_TOOL_RESULT_CHARS: usize = 900;
/// App names listed when `open_app` names an unknown app: the ones that may matter.
const MAX_APPS_LISTED: usize = 12;
/// Apps named in the question asked when the model's `open_app` name fits several.
const MAX_APPS_ASKED: usize = 4;
/// Times a failed model request is re-sent before the session fails.
pub const MAX_MODEL_RETRIES: u32 = 2;
/// Characters of the keyboard's Return-key label shown to the model.
const MAX_RETURN_KEY_CHARS: usize = 24;
/// Characters of typed text or field content quoted when typing did not arrive intact.
const MAX_TYPED_QUOTE: usize = 60;
/// `AwaitUnlock` reason while nothing needs the owner's attention after the unlock.
const UNLOCK_REASON: &str = "The phone is locked. Unlock it to let Jarvis continue.";
/// `AwaitUnlock` reason while a confirmation is held.
const UNLOCK_REASON_CONFIRM: &str =
    "The phone is locked. Unlock it to continue; Jarvis will ask for your approval again.";

/// The latest observation in three forms.
#[derive(Debug, Clone)]
pub(crate) struct Current {
    /// As compacted from the runner's tree (fingerprints, values; never shown to the model).
    ///
    /// Shared (`Arc`): a gated step keeps this screen and its prompt-safe copy as its
    /// `before` and `bound` records, and a copy of a big screen on every step is a cost that
    /// grows with the node count (and a page-fault spike when the allocator hands the pages
    /// back each time).
    screen: Arc<CompactScreen>,
    /// Prompt-safe copy: profile values masked, secrets redacted, text sanitised.
    safe: Arc<CompactScreen>,
    /// `screen` with the owner's profile values masked (nothing else changed): what
    /// confirmation summaries are built from.
    masked: CompactScreen,
    /// Per element of `screen` (by position), the raw node it was listed from, and the raw
    /// tree's shape (see `jarvis_observe::CompactView`): an approval pins its target's raw
    /// node; summaries prefer the target's own container.
    sources: Vec<u32>,
    parents: Vec<u32>,
    ends: Vec<u32>,
    /// The raw navigation and tab bars (`jarvis_observe::CompactView::bars`), for the tap
    /// point's bar precedence; passed on only for a typed tree ([`Self::tree`]).
    bars: Vec<BarNode>,
    /// Every drawn raw node with its on-screen frame (`jarvis_observe::CompactView::nodes`):
    /// what could take a touch at a point.
    nodes: Vec<RawNode>,
    /// Every text input whose text the digest hashes, listed or not
    /// (`jarvis_observe::CompactView::inputs`), with the owner's profile values masked like
    /// `masked`: a submit's summary names its form's unlisted fields.
    inputs: Vec<RawInput>,
    /// What learned routines read beside the element list (rows, twins, the title's place).
    around: Arc<Around>,
    /// What those inputs hold, character for character (unmasked, like `screen`): for reading
    /// back what was typed.
    texts: Vec<InputText>,
    /// Where the content of what scrolls stands (`jarvis_observe::CompactView::position`).
    position: u64,
    /// The keys on screen that a text can be typed with (`jarvis_observe::CompactView::keys`).
    keys: Vec<TypingKey>,
    /// Where the tree came from: a typed tree, or runner text (unverified, see
    /// `jarvis_safety::ScreenSource`).
    source: ScreenSource,
    /// `screen_hash` of `screen`.
    hash: u64,
    /// The exact digest of the raw tree `screen` was compacted from (see
    /// [`jarvis_observe::screen_digest`]): what an approval is checked against. Kept here,
    /// beside the screen, so no FFI-visible type carries it.
    digest: ScreenDigest,
    /// That raw tree, for the question whether two looks differ in more than letter case or a
    /// row that came ([`Session::recheck_approved`], [`Session::found_again`]). Nothing of it is
    /// shown to anyone: on the Home Screen it holds the widgets.
    raw: Option<Arc<Screen>>,
    /// The digest of the tree as the runner sent it: the same, but where a password or code
    /// field's content was taken out. It names the screen to the shell (`ConfirmTarget`),
    /// nothing is decided by it.
    shown_digest: ScreenDigest,
    /// The screen has a field whose content is a secret, or one iOS or the owner filled in
    /// during a sign-in: no text of it goes to a paired device.
    secret_field: bool,
    /// Screenshot handle, when this observation has one.
    screenshot: Option<ImageRef>,
    /// Whether anything has been observed yet.
    seen: bool,
    /// The session clock when it was taken (`TimedEvent::now_ms` of the observation): how
    /// old a plan made on it is (the stale-screen guard).
    at_ms: u64,
    /// iOS's own suggestions for a sign-in on it, by element index
    /// (`jarvis_observe::CompactView::suggestions`); none on runner text, whose structure
    /// on-screen text can forge.
    suggestions: Vec<(u32, jarvis_safety::Suggestion)>,
}

impl Current {
    /// For an element (by its index), the raw node of the largest group of the tree that holds
    /// it and at most `most` listed elements (a cell, a card); the element's own node when even
    /// its closest group holds more.
    fn groups(&self, most: usize) -> impl Fn(u32) -> u32 + '_ {
        let of = |list: &[u32], node: u32| {
            usize::try_from(node)
                .ok()
                .and_then(|n| list.get(n).copied())
        };
        let mut listed = self.sources.clone();
        listed.sort_unstable();
        move |index| {
            let Some(mut group) = index.checked_sub(1).and_then(|i| of(&self.sources, i)) else {
                return u32::MAX;
            };
            while let Some(parent) = of(&self.parents, group).filter(|p| *p < group) {
                let end = of(&self.ends, parent).unwrap_or(parent);
                let before = listed.partition_point(|s| *s < parent);
                let held = listed.partition_point(|s| *s < end).saturating_sub(before);
                if held > most {
                    break;
                }
                group = parent;
            }
            group
        }
    }

    /// Whether `self` and `other` are the same observation (by its records, not its text).
    pub(crate) fn same_observation(&self, other: &Current) -> bool {
        self.at_ms == other.at_ms && self.hash == other.hash && self.digest == other.digest
    }
}

impl Default for Current {
    fn default() -> Self {
        let empty = CompactScreen {
            app_bundle_id: String::new(),
            app_name: None,
            size: Size::new(0.0, 0.0),
            keyboard_visible: false,
            elements: Vec::new(),
            cues: Default::default(),
        };
        Self {
            screen: Arc::new(empty.clone()),
            masked: empty.clone(),
            safe: Arc::new(empty),
            sources: Vec::new(),
            parents: Vec::new(),
            ends: Vec::new(),
            bars: Vec::new(),
            nodes: Vec::new(),
            inputs: Vec::new(),
            around: routine::nothing_around(),
            texts: Vec::new(),
            position: 0,
            keys: Vec::new(),
            source: ScreenSource::Typed,
            hash: 0,
            digest: ScreenDigest::default(),
            raw: None,
            shown_digest: ScreenDigest::default(),
            secret_field: false,
            screenshot: None,
            seen: false,
            at_ms: 0,
            suggestions: Vec::new(),
        }
    }
}

/// Run 146: whether an action that showed no change on its verifying look gets one more look
/// after [`VERIFY_SETTLE_MS`] (see `Session::verify`): every action expected to change the
/// screen but a scroll or swipe (the end of a list is information, and the content moves
/// with the drag) and typing (its own check). Return is not typing, and a command that was
/// not answered always gets it: its effect may come late, whatever it was.
fn settles(pending: &Pending) -> bool {
    pending.unanswered
        || pending.stage == Stage::Return
        || !matches!(
            pending.action,
            Action::Scroll { .. } | Action::Swipe { .. } | Action::Type { .. }
        )
}

/// Whether `summary` only says the question `task` asks once more.
fn is_echo(task: &str, summary: &str) -> bool {
    let words = |t: &str| -> Vec<String> {
        t.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase)
            .collect()
    };
    task.trim_end().ends_with('?') && words(task) == words(summary)
}

/// Whether `event` is the model saying that the task is over, done or given up. That asks for
/// nothing more on the phone, so it counts after the task's time is up too: with a model on the
/// phone up to a minute lies between the look at the finished task and these words, and a task
/// reported as out of time is done a second time by hand. Any other reply, and one that cannot be
/// read, comes too late.
fn is_last_word(state: &State, event: &Event) -> bool {
    let (State::AwaitingModel { .. }, Event::ModelOutput(reply)) = (state, event) else {
        return false;
    };
    parse_model_output(&reply.text)
        .is_ok_and(|reply| matches!(reply.action, Action::Done { .. } | Action::Fail { .. }))
}

/// The number of the field a `type` or `clear` names.
fn typed_into(action: &Action) -> Option<u32> {
    match action {
        Action::Type { element, .. } => *element,
        Action::Clear { element } => Some(*element),
        _ => None,
    }
}

/// Whether the field a `type` goes into already holds its text and nothing else.
fn holds_exactly(screen: &CompactScreen, action: &Action) -> bool {
    let Action::Type { element, text, .. } = action else {
        return false;
    };
    let field = match element {
        Some(i) => screen.get(*i),
        None => screen.elements.iter().find(|e| e.focused),
    };
    !text.trim().is_empty()
        && field
            .filter(|e| e.role.is_text_input() && !e.secure)
            .and_then(|e| e.value.as_deref())
            .is_some_and(|v| v.trim() == text.trim())
}

/// Twenty-third review (R23): one destination of a model-chosen step under Rule T — the
/// place, the kind of input it receives (the step's own kind for its own destinations, the
/// observe kind for a place that only sees it) and the sources not yet allowed into it at
/// that kind.
struct Dest {
    place: FlowContext,
    kind: InputKind,
    own: bool,
    sources: Vec<FlowContext>,
}

/// What `prepare` made of a proposed action.
enum Prepared {
    /// Allowed: execute now.
    Execute(Pending),
    /// Needs the owner's approval first.
    Confirm(Pending, ConfirmRequest),
    /// Needs the owner to approve acting in `app` first, then (if `then`) the risk
    /// confirmation.
    FirstUse {
        /// The action.
        pending: Pending,
        /// What to approve (remembered for the session when approved); `None` for a
        /// one-off approval that names no app (a home-screen tap on an unknown icon).
        first: Option<FirstUse>,
        /// The `FirstUse` request.
        request: ConfirmRequest,
        /// The risk confirmation that follows an approval.
        then: Option<ConfirmRequest>,
    },
    /// Ask the owner a question.
    Ask {
        /// Cleaned question for the shell.
        question: String,
        /// History description.
        described: String,
    },
    /// Take a screenshot step.
    Look,
    /// Text for a field Jarvis does not type into (a password's, a code's, one iOS filled in):
    /// a sign-in starts there.
    Secret {
        /// The field.
        element: u32,
    },
    /// A step only the owner can do.
    Owner(signin::Handover),
}

/// Why `prepare` refused a proposed action.
enum Reject {
    /// Not executed; the model is told and it counts as a failure.
    Failed(String),
    /// Not executed; the model is told this result line as it is (it starts with "not
    /// done:") and it counts as a failure.
    NotDone(String),
    /// The action targets a deny-listed app.
    AppDenied(String),
    /// The action goes where this session may not go: out of the apps the skill keeps to, or
    /// into an app, a site or a tool the owner has not approved and will not be asked about.
    OutOfReach(String),
    /// The action targets an app the owner declined in this session: finish `Blocked`.
    Blocked(String),
}

/// One task's agent loop. See the module docs and `ARCHITECTURE.md`.
///
/// `Debug` is safe for logs: it shows the task id, the state, counters and the memory store
/// (whose profile hides sensitive values), never screens, history, typed text or the task
/// text.
#[derive(Clone)]
pub struct Session {
    config: SessionConfig,
    task: TaskSpec,
    /// The prompt's line about the request before, when this one points back at it ("No, the
    /// other Anna"). Only the model reads it: the gate, the questions and the log know the new
    /// request alone. What such a request means changes with the one before it, so no routine is
    /// used, learned or counted (`crate::follow_up`).
    before: Option<String>,
    memory: MemoryStore,
    state: State,
    budget: Budget,
    started: bool,
    started_ms: u64,
    history: History,
    /// The model is asked for a short thought before its action ([`Self::thinking`]).
    thought: bool,
    /// The conversation later prompts go on with ([`Self::conversing`]); `None`: every prompt
    /// is a whole one.
    conversation: Option<Conversation>,
    notes: Vec<String>,
    correction: Option<String>,
    current: Current,
    recorder: Recorder,
    replay: Option<Replayer>,
    replayed_flow: Option<String>,
    /// What the replay says about the replayed routine.
    fit: Fit,
    /// The routine's step (by place) that already got its one more look after a settle wait.
    routine_settled: Option<usize>,
    declined: BTreeSet<RiskCategory>,
    app_denials: u32,
    /// How often each action was chosen on each exact screen.
    tries: BTreeMap<(u64, String), Tries>,
    /// What came to nothing on the screen in front, and is not offered there again.
    dead_ends: DeadEnds,
    /// What the model was told in place of a step it chose, and will not be told again.
    told_once: ToldOnce,
    /// What the model did on each screen it has left since (by [`screen_hash`]), told when it
    /// is back on one ([`prompt::back_note`]).
    left: BTreeMap<u64, Vec<String>>,
    /// The screens the model has read, the last one of each place (`Settings > Wi-Fi`): a step
    /// that leads back to one says what is different there ([`describe_return`]).
    read: BTreeMap<String, Arc<CompactScreen>>,
    /// The model was told that the question it gave back as its summary is no answer.
    echo_told: bool,
    stuck_hinted: bool,
    /// The alert the task began with, if any, is still the one that is open: every step that
    /// touches the phone was chosen with an alert in front. It is not Jarvis's to finish.
    alert_before: bool,
    /// A `done` was refused because of an open alert ([`Session::unfinished_alert`]).
    alert_told: bool,
    vision_hash: Option<u64>,
    last_request_vision: bool,
    parse_retries: u32,
    total_parse_retries: u32,
    /// How many failures in a row there were when a notification last was in the way.
    banner_failures: u32,
    model_calls: u32,
    model_failures: u32,
    last_request: Option<ModelRequest>,
    /// First uses (apps, sites, tools) approved in this task and kept for later ones.
    approved_uses: BTreeSet<FirstUse>,
    /// Review pass 35 (F4): first uses a remote device approved, and sites and tools approved
    /// in a task a device or the microphone started: covered for this task only, never
    /// written to memory (`approved_uses` are).
    task_uses: BTreeSet<FirstUse>,
    declined_uses: BTreeSet<FirstUse>,
    last_action: Option<Action>,
    /// The number the model named the row of `last_action` by, when it chose that action.
    named: Option<u32>,
    /// The model's last reply typed a web address into Safari's address field, and is carried
    /// out as `open_url` ([`Self::typed_as_link`]): its result says so.
    typed_link: bool,
    log_steps: Vec<LogStep>,
    /// The owner's guidance block when the session runs a skill (built once).
    guidance: Option<String>,
    /// The owner's answers to the model's questions, oldest first.
    answers: Vec<prompt::Answer>,
    /// Answers in a row that were too long to be used.
    refused_answers: u32,
    /// The last field whose text is longer than iOS gives back, by its fingerprint, and what
    /// it holds as far as the session knows: what it held before and what was typed.
    long_field: Option<(u64, String)>,
    /// `known_apps` plus the named app rules whose prefix is a whole bundle id: the apps
    /// whose display names the session can resolve (icons, `open_app`, deny checks).
    apps: Vec<AppInfo>,
    /// Stuck-detection key of the most recently proposed action (to undo on a refund).
    last_try: Option<(u64, String)>,
    /// Observations in a row that failed (`Event::ObserveFailed`).
    observe_failures: u32,
    /// The steps that worked and what the task has been shown: whether it goes on or round in
    /// circles.
    rounds: Rounds,
    /// How often the request may ask for the same thing.
    asked_times: usize,
    /// What speaks against taking a `done` as a success now, and the steps of this task
    /// whose result was never known.
    evidence: Evidence,
    /// What Jarvis typed last, as long as nothing else was typed.
    in_field: Option<InField>,
    /// On this phone a text that is sent as a whole loses characters, also when it is sent
    /// again: what is missing is typed key by key (`next_repair_by_keys`).
    loses_text: bool,
    /// The app in front when the owner was asked last, until something is sent to the phone or
    /// a look shows any app but Jarvis and the Home Screen ([`Self::bring_back`]).
    left_app: Option<String>,
    /// The one "reply was cut off" retry of this decision was used.
    truncation_retried: bool,
    /// The current wait for an unlock so far (forward time only).
    lock_wait_ms: u64,
    /// Clock reading the lock wait was last advanced to.
    lock_last_ms: u64,
    /// Every wait for an unlock in this session, summed.
    locked_total_ms: u64,
    /// Waits for an unlock in this session.
    lock_waits: u32,
    /// Commands in a row that the runner refused because the phone was locked, with none
    /// carried out between them (see [`MAX_LOCK_REFUSALS`]).
    lock_refusals: u32,
    /// A lock, or a runner that never answered, left some action's result unknown: the
    /// recording is not trustworthy, so no learned flow is saved from this session.
    result_unknown: bool,
    /// Approved actions not carried out because the screen changed after the approval, since the
    /// last one that was (see [`MAX_STALE_APPROVALS`]).
    stale_approvals: u32,
    /// Where the observation being handled came from (`Observed` or `ObservedRunnerText`).
    incoming_source: ScreenSource,
    /// The "Jarvis typed here" state, per app, and the one function that sends runner
    /// commands (`crate::act`). Tenth review: an app's state set means a tap on a control
    /// (or Return in a field) whose form holds any filled text input is presumed to submit
    /// it (`jarvis_safety::presumed_submit`). Eleventh review: never cleared during the
    /// task. Twelfth review: set when a `TypeText` is sent. Thirteenth review: also set when
    /// an observation after Jarvis acted shows text that entered a field of the app without
    /// `TypeText` (paste, AutoFill, dictation…), see [`TypedState::observed`].
    act: TypedState,
    /// Stale-screen guard: fresh looks that sent the model back for the current step (see
    /// [`MAX_REPLANS`]).
    replans: u32,
    /// Stale-screen guard: observations taken because a plan was too old (`Progress`).
    fresh_looks: u32,
    /// Stale-screen guard: plans not carried out because the screen changed (`Progress`).
    stale_plans: u32,
    /// Twenty-fourth review (R24): the stale-screen guard's fresh looks since the last sent
    /// runner command (see [`MAX_STALE_LOOKS`]); reset only by [`Self::emit`].
    stale_looks: u32,
    /// Review pass 40: an answer to a question (`UserDecision`: yes or no, on the phone or
    /// from a paired device, a device's "yes" counted as a "no" included) came since the
    /// current look was taken: whatever its age, the next step that would be sent unasked
    /// is not sent on it, but on the stale-screen guard's fresh look (re-checked there, as
    /// for an old plan). Cleared by the next observation ([`Self::ingest`]).
    answered_since_look: bool,
    /// Twenty-fourth review (R24): old plans failed because the screen changed (or a fresh
    /// look was not allowed) since the last sent runner command; at
    /// `Policy::max_consecutive_failures` the task ends. Reset only by [`Self::emit`] (an
    /// owner's answer, which resets the failure budget, does not reset it).
    stale_failures: u32,
    /// Twenty-fourth review (R24): why the outstanding (or latest) observation was asked for
    /// (a retry after `ObserveFailed` repeats it).
    last_look: Why,
    /// Sixteenth review (Rule T): what this task read, what the clipboard may hold, the
    /// flows the owner allowed or declined.
    confine: Confinement,
    /// Contexts whose content (or text derived from it: history lines, notes, a tool's
    /// result) may enter the next model prompt; they are read when it is built.
    exposed: BTreeSet<FlowContext>,
    /// The context of the current observation's own content (outside embedded web views).
    here: FlowContext,
    /// Seventeenth review: every place of the current observation, and the place of an
    /// action on it ([`ScreenPlaces::destinations`]).
    places: ScreenPlaces,
    /// Why nothing of the last look is shown to the model or a paired device, and nothing can be
    /// done there: Jarvis's own app, or an app on the deny list that happened to be open.
    withheld: Option<Withheld>,
    /// The app that was open when the task began, when the task need not mean it
    /// ([`front`]).
    open_before: OpenBefore,
    /// Sixteenth review (F9): the latest observation was of the lock screen.
    screen_locked: bool,
    /// The owner's turn: from the start of a wait for them until the next look the session takes
    /// for itself, so also when the wait runs out or the task is stopped in it. What the phone
    /// shows then is for no paired device. The owner may be in any app, which is not read
    /// (`jarvis_safety::signin::elsewhere`): `current` is then still the screen from before,
    /// while the shell holds the one they opened.
    owners_turn: bool,
    /// Something in this task was between the owner and the phone: a wait for them, a sign-in
    /// they declined, a step into an app they deny. A sentence in which the session itself says
    /// why nothing was done may name it from here on.
    guarded: bool,
    /// The task ended with such a sentence (`Progress::private_end`).
    private_end: bool,
    /// Sixteenth review: the approved flow question when a first-use question follows it
    /// (the look after the last approval checks the flow question's record).
    prior_approval: Option<ConfirmRequest>,
    /// Eighteenth review: the sources the owner allowed into an undecidable destination
    /// ([`FlowContext::Unknown`], for which no approval is kept for the task) by a question
    /// about the action being carried out: they count as allowed for that one action — while
    /// it is decided again after a partial approval (so the next question names the rest,
    /// and does not repeat the first), and for the Return of the `type … submit` whose
    /// typing was approved. Cleared when the next action is proposed.
    /// Twentieth review (R20-A): (destination, source) pairs, for every approval that keeps
    /// nothing for the task ([`Keep::Action`]: a swipe, an input with more than one own
    /// destination, an undecidable one; twenty-third review: `press_home` keeps an
    /// observe-only grant).
    action_allowed: Vec<(FlowContext, FlowContext)>,
    /// Twentieth review (R20-B): the app (lower-cased bundle id) whose look last showed a
    /// share sheet in the raw tree; cleared by a look that shows no `Sheet` at all.
    share_sticky: Option<String>,
    /// Probe round 3 (F2): the app (lower-cased bundle id) whose look last showed a system
    /// picker by its identifiers, and which picker; while later looks in that app still hold
    /// a sheet presentation's backdrop, they are that picker too (a picker screen whose own
    /// identifiers are not in the tree — another tab, a scrolled list — is still not the
    /// app's own screen). Cleared by a look in another app or one with no backdrop.
    picker_sticky: Option<(String, jarvis_safety::PickerKind)>,
    /// Twentieth review (R20-B): the current look is a share sheet — its raw tree holds one,
    /// or it still shows a `Sheet` in the app of [`Self::share_sticky`].
    share_here: bool,
    /// Probe run 135: the app (lower-cased bundle id) whose look last showed the edit menu's
    /// first page (raw `MenuItem`s); kept while later looks in that app still show a
    /// `CollectionView` of `Cell > Button` rows (the menu expanded to its list), cleared by a
    /// look that shows neither.
    edit_menu_sticky: Option<String>,
    /// What the screen in front asks of the owner alone, when it is a sheet of the system's
    /// own (`signin::owner_sheet`).
    sheet: Option<jarvis_proto::OwnerNeed>,
    /// The app in front at the last look that was not a sheet, and its name: what a sheet is
    /// over.
    front: (String, String),
    /// Sign-ins the owner allowed in this task, those iOS then filled in, and those they
    /// declined or did not confirm. Never written to memory.
    sign_ins: BTreeSet<SignInKey>,
    signed_in: BTreeSet<SignInKey>,
    sign_ins_refused: BTreeSet<SignInKey>,
    /// Sign-ins whose suggestion was gone after the owner's yes and for which the cursor was
    /// put back into the field (once each).
    refocused: BTreeSet<SignInKey>,
    /// Per app (lower-cased bundle id): the fields of the sign-in forms iOS or the owner filled
    /// in during this task; what was put into them is never read ([`Session::hide_secrets`]).
    forms: BTreeMap<String, Vec<FormField>>,
    /// Filled fields the model was told are filled (by fingerprint).
    told_filled: BTreeSet<u64>,
    /// Steps whose sheet the owner closed (app, the control's fingerprint, whether the step
    /// typed there): not done again.
    closed_sheets: BTreeSet<(String, u64, bool)>,
    /// The owner said yes to the last step, and nobody knows what came of it (a lock, a runner
    /// that never answered): a sheet that shows next is what they were asked about.
    sheet_expected: bool,
    /// REAL-7: something a system alert said may have gone on in this task
    /// ([`Session::passes_an_alert_on`]): from now on it is a source for a launch too.
    alert_used: bool,
    /// The current wait for the owner so far (forward time only), and the clock reading it was
    /// last advanced to.
    owner_wait_ms: u64,
    owner_last_ms: u64,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("task_id", &self.task.id)
            .field("state", &self.state.name())
            .field("steps", &self.budget.steps())
            .field("model_calls", &self.model_calls)
            .field("app", &self.current.screen.app_bundle_id)
            .field("declined", &self.declined)
            .field("approved_uses", &self.approved_uses)
            .field("task_uses", &self.task_uses)
            .field("stale_approvals", &self.stale_approvals)
            .field("declined_uses", &self.declined_uses)
            .field("replaying", &self.replay.is_some())
            .field("memory", &self.memory)
            .finish_non_exhaustive()
    }
}

/// What Return left in the field it was pressed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Left {
    /// The text, exactly as it was.
    AsItWas,
    /// The text with one line more: Return writes a line there and sends nothing.
    OneLineMore,
}

/// How the session learned of a lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LockSignal {
    /// `Event::DeviceLocked` (or `DeviceUnlocked` out of turn): the outstanding effect's
    /// reply may still arrive.
    Event,
    /// The reply itself said so: a locked observation or a refused command.
    Reply,
}

/// The display form of a duration: whole minutes from one minute on, else seconds.
fn minutes(ms: u64) -> String {
    if ms >= 60_000 {
        format!("{} min", ms / 60_000)
    } else {
        format!("{} s", ms / 1_000)
    }
}

/// The raw text inputs with the owner's profile values masked, as [`profile_masked`] masks
/// the compact screen (summaries quote them).
fn masked_inputs(inputs: Vec<RawInput>, memory: &MemoryStore) -> Vec<RawInput> {
    let profile = &memory.profile;
    let m = |s: Option<String>| s.map(|t| mask(&t, profile));
    inputs
        .into_iter()
        .map(|r| RawInput {
            label: m(r.label),
            identifier: m(r.identifier),
            placeholder: m(r.placeholder),
            value: if r.secure { None } else { m(r.value) },
            ..r
        })
        .collect()
}

/// `screen` with the owner's profile values masked back to placeholders (and secure fields'
/// values dropped); nothing else changed, so element numbers, frames and states match.
fn profile_masked(screen: &CompactScreen, memory: &MemoryStore) -> CompactScreen {
    let profile = &memory.profile;
    let mut masked = screen.clone();
    for e in &mut masked.elements {
        e.label = mask(&e.label, profile);
        e.value = if e.secure {
            None
        } else {
            e.value.as_deref().map(|v| mask(v, profile))
        };
        e.placeholder = e.placeholder.as_deref().map(|p| mask(p, profile));
    }
    masked.cues.return_key = masked.cues.return_key.as_deref().map(|k| mask(k, profile));
    masked
}

/// What a text field holds, for the prompt: a long text with its end, where a text that is
/// typed in parts goes on. Any other text is cut at its end.
fn field_text(value: &str) -> String {
    let text = sanitize_screen_text_with_limit(value, usize::MAX);
    let n = text.chars().count();
    if n <= MAX_SCREEN_TEXT_CHARS {
        return text;
    }
    let (head, tail) = (
        MAX_SCREEN_TEXT_CHARS * 2 / 5,
        MAX_SCREEN_TEXT_CHARS * 3 / 5 - 3,
    );
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(n - tail).collect();
    format!("{start} … {end}")
}

/// The prompt-safe copy of a screen: profile values masked back to placeholders, secrets
/// redacted (secure fields lose their value), every text sanitised. Fingerprints, frames
/// and indices are kept, so element numbers match the original.
fn prompt_safe(screen: &CompactScreen, memory: &MemoryStore) -> CompactScreen {
    let profile = &memory.profile;
    let masked = profile_masked(screen, memory);
    let mut safe = redact_screen(&masked);
    for e in &mut safe.elements {
        e.label = sanitize_screen_text(&e.label);
        let field = e.role.is_text_input();
        e.value = e.value.as_deref().map(|v| match field {
            true => field_text(v),
            false => sanitize_screen_text(v),
        });
        e.placeholder = e.placeholder.as_deref().map(sanitize_screen_text);
    }
    safe.app_name = safe.app_name.as_deref().map(|n| clean(n, 60));
    safe.app_bundle_id = clean(&safe.app_bundle_id, 100);
    // The keyboard's Return-key label is screen text too.
    safe.cues.return_key = safe
        .cues
        .return_key
        .as_deref()
        .map(|k| clean(&mask(k, profile), MAX_RETURN_KEY_CHARS))
        .filter(|k| !k.is_empty());
    safe
}

impl Session {
    /// Creates a session for `task`. Nothing happens until `step(Start)`.
    pub fn new(config: SessionConfig, task: TaskSpec, memory: MemoryStore) -> Session {
        let mut recorder = Recorder::new(Self::request(&task, &config));
        recorder.set_sensitive_values(sensitive_texts(&memory.profile));
        let budget = Budget::new(&config.policy, 0);
        let apps = named_apps(&config);
        let asked_times = asked_times(&task.text);
        let before = crate::follow_up::before(&task, &config, &memory.log);
        let guidance = config
            .skill
            .as_ref()
            .and_then(|s| prompt::guidance(s, &config.known_apps));
        Session {
            config,
            task,
            before,
            memory,
            state: State::Idle,
            budget,
            started: false,
            started_ms: 0,
            history: History::default(),
            thought: prompt::THINKS,
            conversation: None,
            notes: Vec::new(),
            correction: None,
            current: Current::default(),
            recorder,
            replay: None,
            replayed_flow: None,
            fit: Fit::default(),
            routine_settled: None,
            declined: BTreeSet::new(),
            app_denials: 0,
            tries: BTreeMap::new(),
            dead_ends: DeadEnds::default(),
            told_once: ToldOnce::default(),
            left: BTreeMap::new(),
            read: BTreeMap::new(),
            echo_told: false,
            stuck_hinted: false,
            alert_before: true,
            alert_told: false,
            vision_hash: None,
            last_request_vision: false,
            parse_retries: 0,
            total_parse_retries: 0,
            banner_failures: 0,
            model_calls: 0,
            model_failures: 0,
            last_request: None,
            approved_uses: BTreeSet::new(),
            task_uses: BTreeSet::new(),
            declined_uses: BTreeSet::new(),
            last_action: None,
            named: None,
            typed_link: false,
            log_steps: Vec::new(),
            guidance,
            answers: Vec::new(),
            refused_answers: 0,
            long_field: None,
            apps,
            last_try: None,
            observe_failures: 0,
            rounds: Rounds::default(),
            asked_times,
            evidence: Evidence::default(),
            in_field: None,
            loses_text: false,
            left_app: None,
            truncation_retried: false,
            lock_wait_ms: 0,
            lock_last_ms: 0,
            locked_total_ms: 0,
            lock_waits: 0,
            result_unknown: false,
            lock_refusals: 0,
            stale_approvals: 0,
            incoming_source: ScreenSource::Typed,
            act: TypedState::default(),
            replans: 0,
            fresh_looks: 0,
            stale_plans: 0,
            stale_looks: 0,
            answered_since_look: false,
            stale_failures: 0,
            last_look: Why::Owed(Owed::FirstLook),
            confine: Confinement::new(),
            exposed: BTreeSet::new(),
            here: FlowContext::App(String::new()),
            places: ScreenPlaces::default(),
            withheld: None,
            open_before: OpenBefore::default(),
            owners_turn: false,
            guarded: false,
            private_end: false,
            screen_locked: false,
            prior_approval: None,
            action_allowed: Vec::new(),
            share_sticky: None,
            picker_sticky: None,
            edit_menu_sticky: None,
            share_here: false,
            sheet: None,
            front: (String::new(), String::new()),
            sign_ins: BTreeSet::new(),
            signed_in: BTreeSet::new(),
            sign_ins_refused: BTreeSet::new(),
            refocused: BTreeSet::new(),
            forms: BTreeMap::new(),
            told_filled: BTreeSet::new(),
            closed_sheets: BTreeSet::new(),
            sheet_expected: false,
            alert_used: false,
            owner_wait_ms: 0,
            owner_last_ms: 0,
        }
    }

    /// What the owner wrote for this task (thirteenth review, M3): the task's text and the
    /// running skill's own definition (its instructions and the values captured from the
    /// request). A link `open_url` opens is the owner's only when it appears there
    /// (`jarvis_safety::owner_gave_url`).
    ///
    /// Fifteenth review: the text every egress of model text is held to (R1,
    /// `jarvis_safety::egress_owned`). A task started by a paired remote device (R2) adds
    /// neither its text nor the skill arguments it supplied: only the skill's instructions
    /// stored on the phone count, unless the owner has not written them either
    /// (`SkillContext::not_owners_words`). The profile values the owner did not mark sensitive count
    /// (the owner stored them to be typed; an exemption resting on the owner's own flag).
    /// Voice: a task the microphone started without a touch (`TaskOrigin::Voice`) takes the
    /// remote branch (`TaskOrigin::is_owner_words`).
    ///
    /// SEC-5: so does a step of a workflow from a file that the owner has not looked at
    /// (`TaskOrigin::File`). Of a skill from such a file nothing counts but the values the
    /// owner gave it: the text of its task may be its own phrase.
    fn owner_texts(&self) -> Vec<&str> {
        let phone = self.task.origin.is_owner_words();
        let skill = self.config.skill.as_ref();
        let foreign = skill.is_some_and(|s| s.from_file);
        let mut out = Vec::new();
        if phone && !foreign {
            out.push(self.task.text.as_str());
        }
        if let Some(skill) = skill {
            if !foreign && !skill.not_owners_words {
                out.push(skill.instructions.as_str());
            }
            if phone {
                out.extend(skill.args.values().map(String::as_str));
            }
        }
        out.extend(owner_values(&self.memory.profile));
        out
    }

    /// The sensitive profile keys the text of `decided` (placeholders kept) types (F2).
    fn sensitive_keys(&self, decided: &Action) -> Vec<String> {
        match decided {
            Action::Type { text, .. } => sensitive_keys_in(text, &self.memory.profile),
            _ => Vec::new(),
        }
    }

    /// What of `decided` (placeholders kept) is not from the request (R1, P42A-27), as it is
    /// carried out: its text with the profile's values in it.
    fn foreign(&self, decided: &Action) -> Foreign {
        let executed = match decided {
            Action::Type {
                element,
                text,
                submit,
            } => match substitute(text, &self.memory.profile) {
                Ok(text) => Action::Type {
                    element: *element,
                    text,
                    submit: *submit,
                },
                Err(_) => {
                    return Foreign {
                        text: true,
                        ..Foreign::default()
                    }
                }
            },
            other => other.clone(),
        };
        let tool = match &executed {
            Action::CallTool { name, .. } => self.config.tools.iter().find(|t| t.name == *name),
            _ => None,
        };
        Foreign::of(
            &executed,
            &self.current.screen,
            &self.owner_texts(),
            tool,
            self.read_for(&executed, tool),
        )
    }

    /// Whether the model text of `decided` (placeholders kept) is the owner's (R1): no
    /// sensitive profile value, and the text as typed is the owner's words.
    fn egress_is_owners(&self, decided: &Action) -> bool {
        self.sensitive_keys(decided).is_empty() && !self.foreign(decided).sends()
    }

    /// Whether anything was read in this task that `action` could take somewhere else: for a
    /// call of a tool that is a place ([`tool_place`]), what was read in another one ("next
    /// week too" after a look at the calendar goes back to the calendar).
    fn read_for(&self, action: &Action, tool: Option<&ToolSpec>) -> bool {
        let own = match action {
            Action::CallTool { .. } => tool.and_then(tool_place),
            _ => None,
        };
        self.confine.read_set().any(|c| Some(c) != own.as_ref())
    }

    /// The notes a question about `decided` carries (R1): which sensitive profile values it
    /// types (by key), else which part of it is not from the request (`foreign`).
    fn egress_notes(&self, decided: &Action, foreign: &Foreign) -> Vec<QuestionRow> {
        let keys = self.sensitive_keys(decided);
        if !keys.is_empty() {
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            return vec![sensitive_note(&keys)];
        }
        foreign.note().into_iter().collect()
    }

    /// The gate's decision on `executed` (profile values substituted) for `decided`
    /// (placeholders kept) on the current screen: `evaluate_egress` with the owner's texts
    /// and whether `decided` types a sensitive profile value.
    fn gate_decision(
        &self,
        executed: &Action,
        decided: &Action,
        tool: Option<&ToolSpec>,
    ) -> Decision {
        let mut decision = evaluate_sheeted(
            &self.config.policy,
            executed,
            &self.current.screen,
            tool,
            self.current.source,
            Some(&self.tree()),
            &self.typed_here(),
            &self.owner_texts(),
            !self.sensitive_keys(decided).is_empty(),
            self.read_for(executed, tool),
            Some(self.share_here),
        );
        // A sign-in is asked as one, whatever else the screen makes of a press there (an amount
        // beside the form): its question, what a paired device sees of it and what the yes
        // covers go by the category.
        if let Decision::Confirm(request) = &mut decision {
            if self.suggestion_at(decided).is_some() {
                request.category = RiskCategory::Credential;
            }
        }
        match self.asked_as_tried(decided, tool) {
            Some(category) if decision == Decision::Allow => {
                Decision::Confirm(ConfirmRequest::from_rows(
                    category,
                    Vec::new(),
                    self.current.screen.app_bundle_id.clone(),
                ))
            }
            _ => decision,
        }
    }

    /// The category under which `decided` is asked although nothing else asks: it was sent
    /// before in this task, nobody knows what became of it, and doing it twice matters — a
    /// step of a risk category, a tool call, a switch (the second press undoes the first), text
    /// typed into a field that does not show it. A harmless press is not asked: the screens
    /// since show that nothing came of it.
    fn asked_as_tried(&self, decided: &Action, tool: Option<&ToolSpec>) -> Option<RiskCategory> {
        if !self.evidence.any_tried() {
            return None;
        }
        let screen = &self.current.screen;
        let risk = classify_from(decided, screen, tool, self.current.source);
        let before = tried(decided, Stage::Whole, risk, screen);
        let why = self.evidence.tried_before(&before)?;
        // Text is asked about only while the field does not show whether it is there.
        let target = action_target(decided, screen);
        match decided {
            _ if risk != RiskCategory::None => Some(risk),
            Action::CallTool { .. } => Some(RiskCategory::Unverified),
            Action::Type { .. } if target.is_some_and(|e| e.value.is_none()) => {
                Some(RiskCategory::Unverified)
            }
            // One that was carried out and still shows the old state on the look taken for this
            // did nothing.
            Action::Tap { .. } | Action::LongPress { .. }
                if why != Silence::Unseen && target.is_some_and(toggles) =>
            {
                Some(RiskCategory::Unverified)
            }
            _ => None,
        }
    }

    /// `read` on the page in front as a form (`crate::greyed`).
    fn with_form<T>(&self, read: impl Fn(&Form<'_>) -> T) -> T {
        read(&Form {
            screen: &self.current.screen,
            shown: &self.current.safe,
            tree: &self.tree(),
            source: self.current.source,
            typed: &self.typed_here(),
        })
    }

    /// What the session typed in the app in front (see [`TypedState`]); non-empty is the
    /// "Jarvis typed here" state the gate reads.
    fn typed_here(&self) -> Cow<'_, [TypedText]> {
        self.act.here(&self.current.screen.app_bundle_id)
    }

    /// Feeds one event and returns the one thing the shell must do next.
    pub fn step(&mut self, ev: TimedEvent) -> Effect {
        // Thirteenth review: the only place an `Out` becomes an `Effect` (`crate::act`).
        self.step_out(ev).into_effect()
    }

    /// [`Self::step`], as the handlers' [`Out`].
    fn step_out(&mut self, ev: TimedEvent) -> Out {
        let TimedEvent { now_ms: now, event } = ev;
        // An observation parsed from runner text is handled like any other, but the screen
        // it carries is marked unverified (see `ingest`).
        let event = match event {
            Event::ObservedRunnerText(obs) => {
                self.incoming_source = ScreenSource::RunnerText;
                Event::Observed(obs)
            }
            Event::Observed(obs) => {
                self.incoming_source = ScreenSource::Typed;
                Event::Observed(obs)
            }
            other => other,
        };
        let state = std::mem::replace(&mut self.state, State::Idle);
        let state = match state {
            State::Finished(outcome) => {
                self.state = State::Finished(outcome.clone());
                return Out::finished(outcome);
            }
            other => other,
        };
        let locked = matches!(state, State::AwaitingUnlock { .. });
        if self.started && locked {
            // Waiting for an unlock is not active time: the budget skips it, the lock
            // clock counts it (forward steps only, like the budget).
            self.budget.skip(now);
            let delta = now.saturating_sub(self.lock_last_ms);
            self.lock_wait_ms = self.lock_wait_ms.saturating_add(delta);
            self.locked_total_ms = self.locked_total_ms.saturating_add(delta);
            self.lock_last_ms = now;
        }
        // Nor is waiting for something only the owner can do, its looks included.
        let owner = state.owner_wait().is_some();
        if self.started && owner {
            self.budget.skip(now);
            let delta = now.saturating_sub(self.owner_last_ms);
            self.owner_wait_ms = self.owner_wait_ms.saturating_add(delta);
            self.owner_last_ms = now;
        }
        if matches!(event, Event::Cancel) {
            return self.finish(now, OutcomeStatus::Cancelled, "Cancelled by the owner.");
        }
        // The owner's time is not the task's: how long a question was up does not count
        // (a "yes" that comes late still goes through the look after an approval).
        if self.started
            && matches!(
                state,
                State::AwaitingConfirm { .. } | State::AwaitingAnswer { .. }
            )
        {
            self.budget.skip(now);
        }
        if self.started && !locked {
            self.budget.observe(now);
            if self.budget.elapsed_ms(now) >= self.config.policy.max_duration_ms
                && !is_last_word(&state, &event)
            {
                return self.finish(now, OutcomeStatus::Failed, "Time budget used up.");
            }
        }
        let state_name = state.name();
        if self.started && !locked {
            match event {
                Event::DeviceLocked => return self.interrupt(now, state, LockSignal::Event, false),
                Event::DeviceUnlocked => {
                    return self.interrupt(now, state, LockSignal::Event, true)
                }
                _ => {}
            }
        }
        match state {
            State::Idle => self.on_idle(now, event, state_name),
            State::AwaitingObservation { purpose } => {
                self.on_observation(now, purpose, event, state_name)
            }
            State::AwaitingModel { kind } => self.on_model(now, kind, event, state_name),
            State::AwaitingAct {
                queue,
                pending,
                fresh,
            } => self.on_act(now, queue, pending, fresh, event, state_name),
            State::AwaitingRelook { look } => self.on_relook(now, look, event, state_name),
            State::AwaitingReturn => self.on_return(now, event, state_name),
            State::AwaitingTypeWait { pending } => {
                self.on_type_wait(now, pending, event, state_name)
            }
            State::AwaitingVerifyWait { pending } => {
                self.on_verify_wait(now, pending, event, state_name)
            }
            State::AwaitingRoutineWait => self.on_routine_wait(now, event, state_name),
            State::AwaitingHome => self.on_home(now, event, state_name),
            State::AwaitingFocusRetry { check } => {
                self.on_focus_retry(now, check, event, state_name)
            }
            State::AwaitingTool { pending } => self.on_tool(now, pending, event, state_name),
            State::AwaitingConfirm {
                pending,
                request,
                approves,
                then,
                then_approves,
            } => self.on_confirm(
                now,
                pending,
                request,
                approves,
                (then, then_approves),
                event,
                state_name,
            ),
            State::AwaitingAnswer {
                question,
                described,
                place,
            } => self.on_answer(now, (question, described, place), event, state_name),
            State::AwaitingUnlock { resume, late } => {
                self.on_locked(now, resume, late, event, state_name)
            }
            State::AwaitingOwner { wait } => self.on_owner(now, wait, event, state_name),
            State::Finished(outcome) => {
                self.state = State::Finished(outcome.clone());
                Out::finished(outcome)
            }
        }
    }

    /// Progress for the UI.
    pub fn progress(&self) -> Progress {
        Progress {
            step: self.budget.steps(),
            phase: self.state.phase(),
            last_action: self.action_shown(),
            app: self
                .current
                .seen
                .then(|| self.current.screen.app_bundle_id.clone()),
            model_calls: self.model_calls,
            parse_retries: self.total_parse_retries,
            waiting_for_unlock: matches!(self.state, State::AwaitingUnlock { .. }),
            locked_wait_ms: if matches!(self.state, State::AwaitingUnlock { .. }) {
                self.lock_wait_ms
            } else {
                0
            },
            locked_total_ms: self.locked_total_ms,
            fresh_looks: self.fresh_looks,
            stale_plans: self.stale_plans,
            screen_locked: self.screen_locked || matches!(self.state, State::AwaitingUnlock { .. }),
            // The session has ended at a denied app (`on_observation`), but it was looked at.
            screen_hidden: self.withheld.is_some()
                || self.owners_turn
                || self.current.secret_field
                || check_app(&self.config.policy, &self.current.screen.app_bundle_id).is_denied(),
            private_end: self.private_end,
            owner_need: self.state.owner_wait().map(|w| w.need),
            owner_wait_ms: if self.state.owner_wait().is_some() {
                self.owner_wait_ms
            } else {
                0
            },
        }
    }

    /// The memory store, updated with the recorded flow, flow statistics, the task log entry
    /// and the apps approved in this session once the session has finished (an unfinished
    /// session adds nothing).
    pub fn into_memory(self) -> MemoryStore {
        self.memory
    }

    // ---------------------------------------------------------------------------------
    // Per-state handlers.
    // ---------------------------------------------------------------------------------

    fn protocol_error(&mut self, now: u64, event: &Event, state: &str) -> Out {
        let summary = format!("protocol error: unexpected {} while {state}", event.name());
        self.finish(now, OutcomeStatus::Failed, &summary)
    }

    fn on_idle(&mut self, now: u64, event: Event, state: &str) -> Out {
        match event {
            Event::Start => {
                self.started = true;
                self.started_ms = now;
                self.budget = Budget::new(&self.config.policy, now);
                // Before the first look, and before a learned routine too: when that stops,
                // the model goes on with the whole request or not at all.
                let (skill, model) = (self.config.skill.as_ref(), &self.config.model);
                if let Some(problem) = prompt::request_problem(&self.task.text, skill, model) {
                    return self.finish(now, OutcomeStatus::Failed, &problem);
                }
                self.start_routine();
                self.observe(Owed::FirstLook, ObservePurpose::Decide)
            }
            other => self.protocol_error(now, &other, state),
        }
    }

    fn on_observation(
        &mut self,
        now: u64,
        mut purpose: ObservePurpose,
        event: Event,
        state: &str,
    ) -> Out {
        let obs = match (event, purpose) {
            // A look that fails while the session waits for the owner is a tick that saw
            // nothing.
            (Event::ObserveFailed { .. }, ObservePurpose::Owner(wait)) => {
                return self.await_owner(now, wait)
            }
            (Event::Observed(obs), p) => {
                purpose = p;
                obs
            }
            (Event::ObserveFailed { reason }, p) => return self.observe_failed(now, p, &reason),
            (other, _) => return self.protocol_error(now, &other, state),
        };
        if obs.device_locked {
            self.screen_locked = true;
            let state = State::AwaitingObservation { purpose };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        self.observe_failures = 0;
        self.owners_turn = matches!(purpose, ObservePurpose::Owner(_));
        if let ObservePurpose::Owner(wait) = purpose {
            // The owner is in another app meanwhile: what is there is not read, and a denied app
            // there ends nothing.
            if jarvis_safety::signin::elsewhere(&wait.app, &obs.screen) {
                return self.await_owner(now, wait);
            }
            purpose = ObservePurpose::Owner(wait);
        }
        if let Some(out) = self.leave_unread(&purpose, &obs.screen) {
            return out;
        }
        self.ingest(obs);
        self.current.at_ms = now;
        let app = self.current.screen.app_bundle_id.clone();
        if check_app(&self.config.policy, &app).is_denied() {
            let summary = format!(
                "Stopped: {} is on the deny list, so Jarvis will not operate it.",
                clean(&app, 100)
            );
            self.private_end = true;
            return self.finish(now, OutcomeStatus::Blocked, &summary);
        }
        // The app a question was asked in comes back from Jarvis and the Home Screen alone
        // (`bring_back`). Any other app here means that the owner went there since, or that it
        // is back already; from then on it is not brought back for that question.
        if !is_springboard(&app) && !self.is_agent_app(&app) {
            self.left_app = None;
        }
        if let Some(need) = self.sheet {
            return self.on_sheet(now, need, purpose);
        }
        if matches!(purpose, ObservePurpose::Decide) {
            if let Some(out) = self.bring_back() {
                return out;
            }
        }
        match purpose {
            ObservePurpose::Owner(wait) => self.owner_look(now, wait),
            ObservePurpose::Decide => self.decide(now),
            // A look was a step too, and took its time.
            ObservePurpose::Vision => match self.budget_stop(now) {
                Some(stop) => stop,
                None => self.infer(now, RequestKind::Vision),
            },
            ObservePurpose::Verify(pending) => self.verify(now, *pending),
            ObservePurpose::Reconsider(pending) => self.reconsider(now, *pending),
            ObservePurpose::Approved(look) => self.act_approved(now, *look),
            ObservePurpose::Settle(settle) => self.on_settle(now, *settle),
            ObservePurpose::Replan(basis) => self.on_fresh_look(now, *basis),
            ObservePurpose::Focus(check) => self.after_focus_tap(now, *check),
        }
    }

    /// `ObserveFailed`: observe again until the failure budget is used up.
    fn observe_failed(&mut self, now: u64, purpose: ObservePurpose, reason: &str) -> Out {
        self.observe_failures = self.observe_failures.saturating_add(1);
        if self.observe_failures >= self.config.policy.max_consecutive_failures.max(1) {
            let summary = format!(
                "Could not read the screen ({} attempts in a row): {}",
                self.observe_failures,
                clean(reason, 160)
            );
            return self.finish(now, OutcomeStatus::Failed, &summary);
        }
        // Twenty-fourth review (R24): the same look again, for the same reason (the runner's
        // reply, not a moment the model chose; nothing was read in between).
        let screenshot = matches!(purpose, ObservePurpose::Vision);
        let why = self.last_look;
        self.start_look(why, purpose, screenshot)
    }

    fn on_model(&mut self, now: u64, kind: RequestKind, event: Event, state: &str) -> Out {
        match event {
            Event::ModelOutput(out) => match parse_model_output(&out.text) {
                Ok(parsed) => {
                    self.model_failures = 0;
                    self.parse_retries = 0;
                    self.truncation_retried = false;
                    self.correction = None;
                    self.notes.clear();
                    // The model names rows by the numbers it was shown.
                    self.named = parsed.action.element();
                    let action = match &mut self.conversation {
                        Some(talk) => {
                            talk.replied(&out.text);
                            match talk.resolve(parsed.action.clone()) {
                                Ok(action) => action,
                                Err(number) => {
                                    return self.no_such_row(now, &parsed.action, number)
                                }
                            }
                        }
                        None => parsed.action,
                    };
                    let action = self.in_owners_words(action);
                    let action = self.typed_as_link(action);
                    self.act_on_reply(now, action, Source::Model)
                }
                Err(e) => self.unusable_reply(now, kind, &out.text, &e),
            },
            Event::ModelFailed { error } => {
                // The runtime may fail transiently (model still loading, memory pressure):
                // re-send the same request a bounded number of times.
                self.model_failures = self.model_failures.saturating_add(1);
                self.budget.record_failure();
                let retry = self
                    .last_request
                    .clone()
                    .filter(|_| self.model_failures <= MAX_MODEL_RETRIES)
                    .filter(|_| self.budget_check(now) == BudgetVerdict::Ok);
                match retry {
                    // The last try of one that goes on from a conversation is a whole prompt:
                    // the conversation may be too long for the model (the core only
                    // estimates its tokens).
                    Some(request)
                        if !request.turns.is_empty()
                            && self.model_failures == MAX_MODEL_RETRIES =>
                    {
                        self.start_afresh();
                        self.infer(now, kind)
                    }
                    Some(request) => {
                        self.model_calls = self.model_calls.saturating_add(1);
                        self.state = State::AwaitingModel { kind };
                        Out::infer(request)
                    }
                    None => {
                        let summary = format!("Model error: {}", clean(&error, 200));
                        self.finish(now, OutcomeStatus::Failed, &summary)
                    }
                }
            }
            other => self.protocol_error(now, &other, state),
        }
    }

    /// The next prompt is a whole one: what was said before is not gone on with.
    fn start_afresh(&mut self) {
        if let Some(talk) = &mut self.conversation {
            talk.start_afresh();
        }
    }

    /// The model named a row that is not on the screen in front (it never was, or it is gone):
    /// a failed step, nothing sent.
    fn no_such_row(&mut self, now: u64, action: &Action, number: u32) -> Out {
        self.action_allowed.clear();
        self.budget.record_step(now);
        self.last_action = Some(action.clone());
        // Named by its number alone: the row it is on this screen is not the one meant.
        let nowhere = CompactScreen {
            elements: Vec::new(),
            ..(*self.current.safe).clone()
        };
        let described = describe(action, &nowhere);
        self.rejected(
            now,
            action,
            described,
            Source::Model,
            &prompt::no_such_row(number),
            "",
        )
    }

    /// `action` as the reply asks for it, its rows on the screen in front. A text that copies
    /// the owner's words holds their own characters from here on (`crate::owner`): the gate, the
    /// question, the typing and its check see the real text.
    fn in_owners_words(&self, mut action: Action) -> Action {
        let words = || OwnerWords::new(self.texts_of_owner());
        match &mut action {
            Action::Type { element, text, .. } => {
                let screen = self.with_long_field(&self.current.screen);
                let field = match element {
                    Some(n) => screen.get(*n),
                    None => focused_input(&screen),
                };
                *text = words().as_written(text, field.and_then(|f| f.value.as_deref()));
            }
            Action::OpenUrl { url } => *url = words().as_written(url, None),
            Action::CallTool {
                args: serde_json::Value::Object(args),
                ..
            } => {
                for v in args.values_mut() {
                    if let serde_json::Value::String(text) = v {
                        *text = words().as_written(text, None);
                    }
                }
            }
            _ => {}
        }
        action
    }

    /// `action`, or `open_url` when it types a web address into Safari's own address field
    /// (REAL-4). A real model did every task with an address in it by typing, and got lost on
    /// the way: the field's old text, its edit menu, the "go" key that is no row of the list.
    /// Opening the address needs none of them, and it has checks and a question of its own:
    /// from here on the step is that action, and its result says so
    /// ([`prompt::TYPED_LINK_OPENED`]).
    ///
    /// Words stay typed, and so does an address with a password in it or of another scheme
    /// (`jarvis_safety::typed_address`). So does everything typed into a page, into another
    /// browser (a link is opened in Safari, so it would leave the browser the owner may have
    /// asked for), on a screen that could not be read for certain, and under a skill that keeps
    /// to its apps, which may not open links.
    fn typed_as_link(&mut self, action: Action) -> Action {
        self.typed_link = false;
        let Action::Type { element, text, .. } = &action else {
            return action;
        };
        let skill = self.config.skill.as_ref();
        if skill.is_some_and(|s| s.confine_to_apps) || !self.is_safaris_address(*element) {
            return action;
        }
        let owner: Vec<&str> = self.texts_of_owner().collect();
        let Some(url) = typed_address(text, &owner) else {
            return action;
        };
        self.typed_link = true;
        Action::OpenUrl { url }
    }

    /// Whether the input `element` (without one: the one with the focus) is the address field of
    /// Safari itself, outside every page it shows.
    fn is_safaris_address(&self, element: Option<u32>) -> bool {
        let cur = &self.current;
        let front = cur.screen.app_bundle_id.trim();
        if cur.source != ScreenSource::Typed || !front.eq_ignore_ascii_case(SYSTEM_BROWSER) {
            return false;
        }
        let field = match element {
            Some(i) => cur.screen.get(i),
            None => focused_input(&cur.screen),
        };
        let Some(field) = field.filter(|e| e.role.is_text_input()) else {
            return false;
        };
        let raw = (cur.inputs.iter()).find(|i| i.fingerprint == Some(field.fingerprint));
        let there = Action::Clear {
            element: field.index,
        };
        raw.is_some_and(|i| is_address_input(i.identifier.as_deref()))
            && self
                .places
                .destinations(&there, &cur.screen, Some(&self.tree()))
                == [FlowContext::app(SYSTEM_BROWSER)]
    }

    /// The web address in the request, for the line that says how it is opened
    /// ([`prompt::PromptParts::address`]): only from the owner's request, never from a screen or
    /// a tool, and only until a link was opened in this task. Not where a skill keeps to its
    /// apps (no link is opened there), and not when an app is called like it: "Open Booking.com"
    /// means that app.
    fn address_to_open(&self) -> Option<String> {
        let skill = self.config.skill.as_ref();
        let opened = |e: &Entry| e.action.starts_with(OPEN_URL);
        if skill.is_some_and(|s| s.confine_to_apps) || self.history.all().iter().any(opened) {
            return None;
        }
        let url = address_in(&self.task.text)?;
        let name = url.split_once("://").map_or("", |(_, rest)| rest);
        let is_app = self.apps.iter().any(|a| a.name.eq_ignore_ascii_case(name));
        (!is_app).then_some(url)
    }

    /// Every text of the owner that the prompt shows, whole: the request, the skill's
    /// instructions and values, answers.
    fn texts_of_owner(&self) -> impl Iterator<Item = &str> {
        let skill = self
            .config
            .skill
            .iter()
            .flat_map(|s| std::iter::once(&s.instructions).chain(s.args.values()));
        let answers = self.answers.iter().map(|a| &a.text);
        std::iter::once(&self.task.text)
            .chain(skill)
            .chain(answers)
            .map(String::as_str)
    }

    /// A reply that is no action: the model is asked again, with what was wrong, a bounded
    /// number of times. The next prompt is a whole one: a reply that could not be used is no
    /// example to go on from.
    ///
    /// The first cut-off of a decision has a retry of its own, with more room for the reply
    /// ([`prompt::reply_tokens`]): a long text is not a mistake in the format.
    fn unusable_reply(&mut self, now: u64, kind: RequestKind, reply: &str, e: &ParseError) -> Out {
        let cut_off = *e == ParseError::Truncated;
        // The answer did not fit the longer reply either, though the model was told what was too
        // long: the owner gets it as far as it came, which is better than none.
        if let Some(answer) = cut_off_answer(reply).filter(|_| cut_off && self.truncation_retried) {
            self.model_failures = 0;
            self.notes.clear();
            return self.act_on_reply(now, Action::Done { summary: answer }, Source::Model);
        }
        if cut_off && !self.truncation_retried {
            self.truncation_retried = true;
        } else if self.parse_retries < self.config.policy.max_parse_retries {
            self.parse_retries = self.parse_retries.saturating_add(1);
        } else {
            let summary = format!("The model's reply could not be understood: {e}.");
            return self.finish(now, OutcomeStatus::Failed, &summary);
        }
        self.model_failures = 0;
        self.total_parse_retries = self.total_parse_retries.saturating_add(1);
        // The numbers the elements have in the prompt this goes into.
        let rows = match &mut self.conversation {
            Some(talk) => {
                talk.start_afresh();
                talk.next_numbers()
            }
            None => {
                let user = self.last_request.as_ref().map(|r| r.user.as_str());
                Numbers::up_to(user.map_or(0, prompt::last_element)).ends()
            }
        };
        self.correction = Some(if cut_off {
            prompt::truncated_note(open_text(reply), rows, self.thought)
        } else {
            prompt::correction(e, rows, self.thought)
        });
        self.infer(now, kind)
    }

    fn on_act(
        &mut self,
        now: u64,
        mut queue: VecDeque<RunnerCommand>,
        pending: Box<Pending>,
        fresh: bool,
        event: Event,
        state: &str,
    ) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            let state = State::AwaitingAct {
                queue,
                pending,
                fresh,
            };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        if result.ok && !matches!(pending.action, Action::Wait { .. }) {
            self.lock_refusals = 0;
        }
        // A key that is not where it was, or could not be touched, types nothing, and none is
        // touched after it. How far the text came is what the field shows now.
        let answers = result.ok || result.is_unanswered() || result.is_banner_in_the_way();
        let mut pending = pending;
        if let Some(check) = pending.check.as_mut().filter(|_| !answers) {
            if check.touching != Touching::Nothing {
                check.touching = Touching::Refused;
                return self.observe(Owed::AfterCommand, ObservePurpose::Verify(pending));
            }
        }
        if result.is_stale() {
            return self.runner_stale(&pending, fresh);
        }
        if result.is_banner_in_the_way() {
            return self.banner_stays(&pending, fresh);
        }
        // What became of the command is not known. After a focusing tap the look at where
        // the focus went tells it, as after one that was answered; anything else ends the
        // step here, and the look after it is all there is to go by (`crate::evidence`).
        // (A wait without an answer, or one that failed, is over all the same: it does nothing to
        // the phone, and says nothing about the task.)
        let waited = matches!(pending.action, Action::Wait { .. });
        let unanswered = result.is_unanswered() && !waited;
        let answered = result.ok || result.is_unanswered() || waited;
        let focusing = fresh
            && ((pending.only_return && pending.stage == Stage::Typing)
                || queue
                    .front()
                    .is_some_and(|next| types_after_focus_tap(&pending.action, next)));
        if answered && !focusing {
            self.sent_again(&pending);
        }
        if unanswered && !focusing {
            pending.unanswered = true;
            return self.observe(Owed::AfterCommand, ObservePurpose::Verify(pending));
        }
        if answered && focusing {
            // Fifteenth review (F5): the typing (or a clear's deletes, or a Return alone) after
            // a focusing tap waits for a look at where focus went (`Self::after_focus_tap`).
            let check = FocusCheck {
                queue,
                pending,
                settled: false,
                retapped: false,
            };
            return self.observe(Owed::AfterCommand, ObservePurpose::Focus(Box::new(check)));
        }
        if answered {
            return match queue.pop_front() {
                Some(next) => {
                    let effect = self.emit(next, Some(&pending));
                    self.state = State::AwaitingAct {
                        queue,
                        pending,
                        fresh: false,
                    };
                    effect
                }
                None => self.observe(Owed::AfterCommand, ObservePurpose::Verify(pending)),
            };
        }
        // An app that is not there: one plain sentence, and the model decides what next.
        if result.is_not_installed() {
            if let Action::OpenApp { app } = &pending.action {
                let name = self.app_name_ci(app).unwrap_or_else(|| app.clone());
                let msg = format!("failed: {} is not on this phone", clean(&name, 60));
                self.record_failure(&pending, &msg);
                return self.observe(Owed::AfterCommand, ObservePurpose::Decide);
            }
        }
        // A failed command aborts the rest of this action's commands.
        let error = clean(
            result
                .error
                .as_deref()
                .unwrap_or("the runner could not do it"),
            120,
        );
        let mut msg = if pending.stage == Stage::Return {
            prompt::return_refused(&error)
        } else {
            format!("failed: {error}")
        };
        if typed_in_part(&pending, &queue) {
            msg.push_str(prompt::RESULT_TYPED_PART);
        }
        self.record_failure(&pending, &msg);
        self.observe(Owed::AfterCommand, ObservePurpose::Decide)
    }

    fn on_tool(&mut self, now: u64, pending: Box<Pending>, event: Event, state: &str) -> Out {
        let Event::ToolResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        self.record_tool(&pending, &result);
        self.observe(Owed::AfterTool, ObservePurpose::Decide)
    }

    /// Records a tool's result in the history, budget, log and recording.
    fn record_tool(&mut self, pending: &Pending, result: &ToolResult) {
        // Sixteenth review (Rule T): the tool's result enters the history, so the next
        // prompt reads it — from the tool's place (Calendar, for a calendar tool; nowhere,
        // for the clock).
        let Exec::Tool(call) = &pending.exec else {
            return;
        };
        let name = call.name.clone();
        let place = match self.config.tools.iter().find(|t| t.name == name) {
            Some(spec) => tool_place(spec),
            None => Some(FlowContext::Tool(name.clone())),
        };
        self.exposed.extend(place);
        if result.ok || result.unanswered {
            self.sent_again(pending);
        }
        if result.unanswered && !result.ok {
            self.unknown_result(pending, prompt::RESULT_TOOL_UNANSWERED, Silence::Tool);
            self.budget.record_failure();
            return;
        }
        // Whatever the tool says is data from it, an error's text included (it may quote the
        // owner's events): in quotes it cannot close, after the words the system prompt names.
        let said = |text: &str| {
            let text = self.safe_text(text, MAX_TOOL_RESULT_CHARS);
            (!text.is_empty()).then(|| prompt::tool_data(&clean(&name, 60), &text))
        };
        if result.ok {
            let line = match said(&result.output) {
                Some(data) => format!("{}; {data}", prompt::RESULT_OK),
                None => prompt::RESULT_OK.to_owned(),
            };
            let went = self.went_round(pending);
            self.record_success(pending, &line, None, went);
        } else {
            let error = result
                .error
                .as_deref()
                .filter(|e| !e.trim().is_empty())
                .unwrap_or(&result.output);
            let line = match said(error) {
                Some(data) => format!("failed; {data}"),
                None => "failed".to_owned(),
            };
            self.record_failure(pending, &line);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn on_confirm(
        &mut self,
        now: u64,
        pending: Box<Pending>,
        request: ConfirmRequest,
        approves: Option<FirstUse>,
        (then, then_approves): (Option<ConfirmRequest>, Option<FirstUse>),
        event: Event,
        state: &str,
    ) -> Out {
        // Review pass 35 (F4): a remote device may not approve what only the phone may (a
        // phone-only request, a category of `NEVER_REMOTE_APPROVE`): the hub refuses such a
        // "yes"; one that reaches the session anyway counts as a "no".
        let event = match event {
            Event::UserDecision {
                approved: true,
                by: Answerer::Remote,
            } if !remotely_approvable(&request) => Event::UserDecision {
                approved: false,
                by: Answerer::Remote,
            },
            other => other,
        };
        // Review pass 40: after any answer, the look the plan was made on is not reused for
        // a step that would be sent unasked (`act_on_reply`).
        if matches!(event, Event::UserDecision { .. }) {
            self.answered_since_look = true;
        }
        match event {
            Event::UserDecision { approved: true, by } => {
                match approves {
                    Some(first) => {
                        // Front app: the first use of an app the runner cannot identify
                        // covers this action only (the next unidentified app may be any
                        // other); never kept for the task or in memory. The same for a link
                        // whose site cannot be read.
                        // Review pass 35 (F4): a remote device's answer is never kept: a
                        // first use it approved covers this task only, and the next task
                        // asks again (on the phone or remotely). A site or a tool approved
                        // in a task that a device or the microphone started covers that
                        // task only too; an app approved by touch is kept, as before.
                        if first.can_be_kept() {
                            let kept = by == Answerer::Phone
                                && (matches!(first, FirstUse::App(_))
                                    || self.task.is_owners_request());
                            if kept {
                                self.approved_uses.insert(first);
                            } else {
                                self.task_uses.insert(first);
                            }
                        }
                    }
                    // Sixteenth review (Rule T): the flow this question named is allowed
                    // for the rest of the task.
                    None => {
                        if request.category != RiskCategory::FirstUse && !request.flow_only {
                            self.risk_approved(&pending);
                        }
                        if let Some(f) = &pending.flow {
                            // Twentieth review (R20-A): a kept approval never covers a
                            // stronger kind of input than the one shown, and only the places
                            // the question named. Eighteenth review: into an undecidable
                            // destination nothing is kept for the task; the approval covers
                            // this action only (a typing and its Return are one action) —
                            // since the twentieth, so does one for a swipe or any other input
                            // with more than one own destination. Twenty-third review (R23):
                            // per named pair — an observe-kind pair keeps an observe-only
                            // grant, the action's own pairs what their kind keeps.
                            for g in &f.grants {
                                let (dest, source) = (
                                    std::slice::from_ref(&g.dest),
                                    std::slice::from_ref(&g.source),
                                );
                                match g.keep {
                                    Keep::Observe => self.confine.allow_kind_into(
                                        dest,
                                        source,
                                        InputKind::Observe,
                                    ),
                                    Keep::Scroll => self.confine.allow_scroll_into(dest, source),
                                    Keep::Full => self.confine.allow_into(dest, source),
                                    Keep::Action => {
                                        self.action_allowed.push((g.dest.clone(), g.source.clone()))
                                    }
                                }
                            }
                            // Seventeenth review: the approval allowed only the places it
                            // named; the action is decided again, and the next question
                            // names the rest.
                            if f.partial {
                                self.prior_approval = None;
                                // Eighteenth review (E7): the Return of a `type … submit`
                                // is decided again alone; its text is already typed.
                                // Twenty-first review (F2b): an action that needs no further
                                // question is the consequence of this approval: it is sent
                                // only on a fresh look, never on the one before it. Review
                                // pass 41 (e): the next question is composed on that look too.
                                return self.look_then_ask(now, *pending, None);
                            }
                        }
                    }
                }
                match then {
                    Some(next) => {
                        // The flow question asked before a first use (Rule T asks it first):
                        // its approval is what the look after the last approval checks.
                        // Eighteenth review: for the first use of a home-screen launch Jarvis
                        // cannot name too (no app to approve; was: the look found no approved
                        // flow question and voided the approval).
                        // A first use asks about what is used alone, nothing on the screen:
                        // it is asked at once, and the look after it checks both answers.
                        if then_approves.is_some() || next.category == RiskCategory::FirstUse {
                            self.prior_approval = Some(request);
                            return self.ask_confirm(now, *pending, next, then_approves, None);
                        }
                        // Review pass 41 (e): what the action would do is asked on a look
                        // taken after the answer about the app (it was the question written
                        // before that answer, whatever the screen had become).
                        self.look_then_ask(now, *pending, Some(request))
                    }
                    None => {
                        let request = match self.prior_approval.take() {
                            Some(prior) if request.category == RiskCategory::FirstUse => prior,
                            _ => request,
                        };
                        self.after_approval(now, *pending, request)
                    }
                }
            }
            Event::UserDecision {
                approved: false, ..
            } => {
                self.prior_approval = None;
                if approves.is_none() {
                    self.sign_in_declined(pending.secret.as_ref());
                }
                let flow = pending
                    .flow
                    .clone()
                    .filter(|_| approves.is_none())
                    .map(Box::new);
                self.apply_decline(
                    &request,
                    approves,
                    pending.described.clone(),
                    &pending.action,
                    pending.source,
                    pending.stage,
                    flow.as_deref(),
                );
                // Twenty-fourth review (F3): decided on the screen in hand, no screenshot.
                self.decide_with(now, false)
            }
            other => self.protocol_error(now, &other, state),
        }
    }

    /// Records the owner's "no": a declined app is off limits, a declined risk category
    /// finishes the session if asked again.
    #[allow(clippy::too_many_arguments)]
    fn apply_decline(
        &mut self,
        request: &ConfirmRequest,
        approves: Option<FirstUse>,
        described: String,
        action: &Action,
        source: Source,
        stage: Stage,
        flow: Option<&FlowAsk>,
    ) {
        self.recorder.spoil("the owner declined a step");
        self.dead_ends.acted(action);
        self.left_app = None;
        // Doing it a second time was declined: that denies nothing that the first time did.
        let again = approves.is_none()
            && !flow.is_some_and(|f| f.only)
            && self
                .evidence
                .tried_before(&tried(
                    action,
                    stage,
                    request.category,
                    &self.current.screen,
                ))
                .is_some();
        if again {
            self.evidence
                .declined_again(&clean(&described, 120), self.current.screen.clone());
        } else {
            let weight = match action {
                _ if approves.is_some() => Weight::Reached,
                Action::CallTool { .. } => Weight::Did,
                _ => weight(action, &self.current.screen, true, RiskCategory::None),
            };
            self.evidence
                .declined(format!("\"{}\"", clean(&request.summary, 120)), weight);
        }
        let result = match approves {
            Some(first) => {
                let result = match &first {
                    FirstUse::App(_) => prompt::RESULT_APP_DECLINED,
                    FirstUse::Site(_) | FirstUse::UnreadableSite => prompt::RESULT_SITE_DECLINED,
                    FirstUse::Tool(_) => prompt::RESULT_TOOL_DECLINED,
                };
                self.declined_uses.insert(first);
                result
            }
            // Sixteenth review (Rule T): a question asked for the flow alone blocks that
            // flow for the task, never a risk category.
            None if flow.is_some_and(|f| f.only) => {
                if let Some(f) = flow {
                    self.confine.decline_into(&f.targets, &f.sources);
                }
                prompt::RESULT_FLOW_DECLINED
            }
            None => {
                if let Some(f) = flow {
                    self.confine.decline_into(&f.targets, &f.sources);
                }
                // A step-by-step confirmation of a harmless-looking action says nothing
                // about the next one; risky categories are remembered.
                if request.category != RiskCategory::None {
                    self.declined.insert(request.category);
                }
                // A declined Return leaves the text typed: "typed, not submitted".
                if again {
                    prompt::RESULT_DECLINED_AGAIN
                } else if stage == Stage::Return {
                    prompt::RESULT_RETURN_DECLINED
                } else if matches!(
                    request.category,
                    RiskCategory::None | RiskCategory::FirstUse
                ) {
                    prompt::RESULT_STEP_DECLINED
                } else {
                    prompt::RESULT_DECLINED
                }
            }
        };
        // REAL-7: after a no to a button of a system alert the one that refuses is left.
        let press = matches!(
            action,
            Action::Tap { .. } | Action::LongPress { .. } | Action::TapPoint { .. }
        ) && !self.refuses_alert(action);
        let result = match self.refusing_button().filter(|_| press) {
            Some(refuse) => Cow::Owned(prompt::alert_declined(&refuse)),
            None => Cow::Borrowed(result),
        };
        self.history
            .push(described, result, source == Source::Replay);
        self.log_step(action, false);
        if source == Source::Replay {
            self.diverge("the owner declined a step");
        }
    }

    fn on_answer(
        &mut self,
        now: u64,
        (question, described, place): (String, String, Option<String>),
        event: Event,
        state: &str,
    ) -> Out {
        let Event::UserAnswer { text } = event else {
            return self.protocol_error(now, &event, state);
        };
        if let Some(problem) = self.answer_problem(&text) {
            self.refused_answers = self.refused_answers.saturating_add(1);
            if self.refused_answers > MAX_REFUSED_ANSWERS {
                let summary = format!("{problem} {ANSWERS_DO_NOT_FIT}");
                return self.finish(now, OutcomeStatus::Failed, &summary);
            }
            let again = asked_in(place.as_deref(), &format!("{problem} {question}"));
            self.state = State::AwaitingAnswer {
                question,
                described,
                place,
            };
            return Out::ask_user(again);
        }
        self.record_answer(question, described, text);
        self.observe(Owed::AfterAnswer, ObservePurpose::Decide)
    }

    /// Why an answer cannot be used as a whole. It is never cut: its end can be what matters.
    fn answer_problem(&self, text: &str) -> Option<String> {
        let before = [self.task.text.as_str()]
            .into_iter()
            .chain(self.guidance.as_deref())
            .chain(self.answers.iter().map(|a| a.text.as_str()));
        prompt::answer_problem(text, before, &self.config.model)
    }

    /// Records the owner's answer to a question.
    fn record_answer(&mut self, question: String, described: String, text: String) {
        self.refused_answers = 0;
        if described.starts_with(ASK_USER) {
            self.dead_ends.answered(&text);
        }
        self.answers.push(prompt::Answer { question, text });
        self.history.push(described, prompt::RESULT_ANSWERED, false);
        self.budget.record_success();
        self.evidence.row_ended();
        self.evidence.answered(self.current.screen.clone());
        let question = Action::AskUser {
            question: String::new(),
        };
        self.recorder.record(RecordedStep {
            action: question.clone(),
            element: None,
            screen: &self.current.screen,
        });
        self.log_step(&question, true);
    }

    // ---------------------------------------------------------------------------------
    // Locked phone (see the module docs for the per-state table).
    // ---------------------------------------------------------------------------------

    /// The phone locked while `state` was outstanding: set it aside and wait for the
    /// owner. With `unlocked` the unlock is already known (an out-of-turn
    /// `DeviceUnlocked`), so the session observes at once.
    fn interrupt(&mut self, now: u64, state: State, signal: LockSignal, unlocked: bool) -> Out {
        self.take_back_yes();
        let by_event = signal == LockSignal::Event;
        let (resume, late) = match state {
            State::AwaitingOwner { wait } => (Resume::Owner(wait), None),
            State::AwaitingObservation { purpose } => match purpose {
                ObservePurpose::Owner(wait) => (Resume::Owner(wait), None),
                ObservePurpose::Decide | ObservePurpose::Vision => (Resume::Decide, None),
                ObservePurpose::Reconsider(pending) => (Resume::Reconsider(pending), None),
                ObservePurpose::Approved(look) => (self.approval_interrupted(look.pending), None),
                ObservePurpose::Verify(pending) => {
                    self.locked_unseen(&pending);
                    (Resume::Decide, None)
                }
                // The text was typed; its Return was not pressed and is not pressed after
                // the unlock.
                ObservePurpose::Settle(settle) => {
                    self.record_failure(&settle.pending, prompt::RESULT_RETURN_HELD);
                    (Resume::Decide, None)
                }
                // The look before acting on an old plan: nothing was done and no step was
                // counted; the plan is dropped and decided again after the unlock.
                ObservePurpose::Replan(_) => (Resume::Decide, None),
                // The focusing tap was sent, the typing was not.
                ObservePurpose::Focus(check) => {
                    self.put_off(&check.pending, prompt::RESULT_LOCK_NOT_TYPED);
                    (Resume::Decide, None)
                }
            },
            State::AwaitingModel { .. } => (Resume::Decide, by_event.then_some(Late::Model)),
            State::AwaitingAct {
                queue,
                pending,
                fresh,
            } => {
                // The text of a typing is its last command, after the focusing tap (a
                // correction's Deletes are another matter: they took part of it away).
                let text_refused = !fresh
                    && !by_event
                    && matches!(pending.action, Action::Type { .. })
                    && pending.check.as_ref().is_some_and(|c| c.repairs == 0);
                if text_refused && typed_in_part(&pending, &queue) {
                    self.record_failure(&pending, prompt::RESULT_LOCK_TYPED_PART);
                    (Resume::Decide, None)
                } else if text_refused {
                    self.put_off(&pending, prompt::RESULT_LOCK_NOT_TYPED);
                    (Resume::Decide, None)
                } else if fresh && !by_event && pending.stage == Stage::Return {
                    // Return was refused: the text is typed, Return was not pressed.
                    self.record_failure(&pending, prompt::RESULT_RETURN_LOCKED);
                    (Resume::Decide, None)
                } else if fresh && !by_event {
                    self.lock_refusals = self.lock_refusals.saturating_add(1);
                    if self.lock_refusals > MAX_LOCK_REFUSALS {
                        // Every unlock is followed by a lock. It may be what the action does
                        // (a "Lock Screen" tile), and then it happened each time.
                        self.locked_result(&pending, prompt::RESULT_LOCK_UNKNOWN);
                    } else {
                        // The runner refused the action's first command: nothing happened.
                        self.set_aside(&pending, prompt::RESULT_LOCK_NOT_DONE);
                    }
                    (Resume::Decide, None)
                } else {
                    self.locked_result(&pending, prompt::RESULT_LOCK_UNKNOWN);
                    (Resume::Decide, by_event.then_some(Late::Act))
                }
            }
            // The activation or settle wait before a look after an approval: as a lock
            // during that look (neither is part of the action; its late result is dropped).
            State::AwaitingRelook { look } => (
                self.approval_interrupted(look.pending),
                by_event.then_some(Late::Act),
            ),
            // The wait before another look at the typed field: as a lock during that look
            // (the text was typed; what the field holds is unknown).
            State::AwaitingTypeWait { pending } => {
                self.locked_unseen(&pending);
                (Resume::Decide, by_event.then_some(Late::Act))
            }
            // Run 147: the settle wait or repeated tap of a typing's focus check: as a lock
            // during the focus look (the focusing tap was sent, the typing was not).
            State::AwaitingFocusRetry { check } => {
                self.put_off(&check.pending, prompt::RESULT_LOCK_NOT_TYPED);
                (Resume::Decide, by_event.then_some(Late::Act))
            }
            // Run 146: the settle wait before the one more verify look: as a lock during the
            // verify look (the action was sent; what it did is unknown).
            State::AwaitingVerifyWait { pending } => {
                self.locked_unseen(&pending);
                (Resume::Decide, by_event.then_some(Late::Act))
            }
            // The settle wait before one more look for a learned routine's next step: as a
            // lock during that look (nothing was done).
            State::AwaitingRoutineWait => (Resume::Decide, by_event.then_some(Late::Act)),
            // Home, to leave an app that happened to be open: nothing was read or done.
            State::AwaitingHome => {
                self.home_interrupted();
                (Resume::Decide, by_event.then_some(Late::Act))
            }
            // Bringing back the app the owner was asked in: as a lock during the look after it.
            State::AwaitingReturn => (Resume::Decide, by_event.then_some(Late::Act)),
            State::AwaitingTool { pending } => (Resume::Decide, Some(Late::Tool(pending))),
            State::AwaitingConfirm {
                pending,
                request,
                approves,
                ..
            } => {
                let flow = pending
                    .flow
                    .clone()
                    .filter(|_| approves.is_none())
                    .map(Box::new);
                let late = Late::Decision {
                    request,
                    approves,
                    described: pending.described.clone(),
                    source: pending.source,
                    action: pending.action.clone(),
                    stage: pending.stage,
                    flow,
                };
                if pending.source == Source::Replay && pending.stage != Stage::Return {
                    // A flow step is derived again from the fresh screen.
                    self.set_aside(&pending, prompt::RESULT_LOCK_NOT_DONE);
                    (Resume::Decide, Some(late))
                } else {
                    (Resume::Reconsider(pending), Some(late))
                }
            }
            State::AwaitingAnswer {
                question,
                described,
                ..
            } => (
                Resume::Decide,
                Some(Late::Answer {
                    question,
                    described,
                }),
            ),
            // Not reached: `step` routes these elsewhere. Keep the session consistent.
            State::Idle | State::AwaitingUnlock { .. } | State::Finished(_) => {
                (Resume::Decide, None)
            }
        };
        self.lock_waits = self.lock_waits.saturating_add(1);
        self.lock_wait_ms = 0;
        self.lock_last_ms = now;
        if unlocked {
            self.end_wait(late);
            self.resume_observe(now, resume)
        } else {
            self.await_unlock(now, resume, late)
        }
    }

    /// A lock takes back every yes whose step was not carried out (SEC-17). The owner said it
    /// about a screen they saw, a moment ago; after the unlock, perhaps for something else, the
    /// same screen would have been enough to act on it. Taken back is what the yes allowed for
    /// one action only (`action_allowed`) and a sign-in that iOS has not filled in. What the
    /// owner allowed for the rest of the task (a flow, the first use of an app) stays.
    fn take_back_yes(&mut self) {
        self.action_allowed.clear();
        self.sign_ins.retain(|key| self.signed_in.contains(key));
    }

    /// Emits `AwaitUnlock`, or finishes `Interrupted` once the wait is too long.
    fn await_unlock(&mut self, now: u64, resume: Resume, late: Option<Late>) -> Out {
        let max = self.config.policy.max_locked_wait_ms;
        if self.lock_wait_ms >= max {
            let summary = format!(
                "Stopped: the phone stayed locked for {} (the limit is {}). Nothing went wrong with the task; unlock the phone and run it again.",
                minutes(self.lock_wait_ms),
                minutes(max)
            );
            return self.finish(now, OutcomeStatus::Interrupted, &summary);
        }
        let reason = match resume {
            Resume::Reconsider(_) => UNLOCK_REASON_CONFIRM,
            Resume::Decide | Resume::Owner(_) => UNLOCK_REASON,
        };
        self.state = State::AwaitingUnlock { resume, late };
        Out::await_unlock(reason.to_owned(), self.lock_wait_ms)
    }

    fn on_locked(
        &mut self,
        now: u64,
        mut resume: Resume,
        late: Option<Late>,
        event: Event,
        state: &str,
    ) -> Out {
        match event {
            Event::Tick | Event::DeviceLocked | Event::ObserveFailed { .. } => {
                self.await_unlock(now, resume, late)
            }
            Event::Observed(obs) if obs.device_locked => {
                self.screen_locked = true;
                self.await_unlock(now, resume, late)
            }
            Event::DeviceUnlocked => {
                self.end_wait(late);
                self.resume_observe(now, resume)
            }
            Event::Observed(obs) => {
                // A fresh, unlocked observation: exactly what the resume waits for.
                self.end_wait(late);
                let purpose = match resume {
                    Resume::Decide => ObservePurpose::Decide,
                    Resume::Reconsider(pending) => ObservePurpose::Reconsider(pending),
                    Resume::Owner(wait) => {
                        self.owner_last_ms = now;
                        ObservePurpose::Owner(wait)
                    }
                };
                self.on_observation(now, purpose, Event::Observed(obs), state)
            }
            Event::ModelOutput(_) | Event::ModelFailed { .. }
                if matches!(late, Some(Late::Model)) =>
            {
                self.await_unlock(now, resume, None)
            }
            Event::ActResult(_) if matches!(late, Some(Late::Act)) => {
                self.await_unlock(now, resume, None)
            }
            Event::ToolResult(result) => match late {
                Some(Late::Tool(pending)) => {
                    // Tools do not need the screen: the result stands.
                    self.record_tool(&pending, &result);
                    self.await_unlock(now, resume, None)
                }
                _ => self.protocol_error(now, &Event::ToolResult(result), state),
            },
            Event::UserDecision { approved, by } => match late {
                Some(Late::Decision {
                    request,
                    approves,
                    described,
                    source,
                    action,
                    stage,
                    flow,
                }) => {
                    // A "no" is always safe to honour. A "yes" is not carried across the
                    // lock: the owner approves a screen they can see, so it is asked again.
                    // Review pass 40: the look before the answer is not reused.
                    self.answered_since_look = true;
                    if !approved {
                        self.apply_decline(
                            &request,
                            approves,
                            described,
                            &action,
                            source,
                            stage,
                            flow.as_deref(),
                        );
                        resume = Resume::Decide;
                    }
                    self.await_unlock(now, resume, None)
                }
                _ => self.protocol_error(now, &Event::UserDecision { approved, by }, state),
            },
            Event::UserAnswer { text } => match late {
                Some(Late::Answer {
                    question,
                    described,
                }) => {
                    match self.answer_problem(&text) {
                        // Nobody can be asked on a locked phone; the model can ask again.
                        Some(problem) => self.history.push(described, problem, false),
                        None => self.record_answer(question, described, text),
                    }
                    self.await_unlock(now, resume, None)
                }
                _ => self.protocol_error(now, &Event::UserAnswer { text }, state),
            },
            other => self.protocol_error(now, &other, state),
        }
    }

    /// The wait is over: what the interrupted effect never answered is told to the model.
    fn end_wait(&mut self, late: Option<Late>) {
        self.lock_wait_ms = 0;
        match late {
            Some(Late::Tool(pending)) => {
                self.locked_result(&pending, prompt::RESULT_LOCK_TOOL_UNKNOWN);
            }
            Some(Late::Answer { described, .. }) => {
                self.history
                    .push(described, prompt::RESULT_LOCK_UNANSWERED, false);
            }
            Some(Late::Model | Late::Act | Late::Decision { .. }) | None => {}
        }
    }

    /// After an unlock: observe before anything else.
    fn resume_observe(&mut self, now: u64, resume: Resume) -> Out {
        match resume {
            // Locked time is not part of the wait for the owner.
            Resume::Owner(wait) => {
                self.owner_last_ms = now;
                self.observe(Owed::AfterUnlock, ObservePurpose::Owner(wait))
            }
            Resume::Decide => self.observe(Owed::AfterUnlock, ObservePurpose::Decide),
            Resume::Reconsider(pending) => {
                self.observe(Owed::AfterUnlock, ObservePurpose::Reconsider(pending))
            }
        }
    }

    /// A confirmation that was pending when the phone locked, on the first screen after the
    /// unlock: asked again (through the full gate) when the screen is unchanged, else
    /// dropped and decided again.
    fn reconsider(&mut self, now: u64, pending: Pending) -> Out {
        let same = screen_hash(&pending.bound) == self.current.hash;
        if pending.stage == Stage::Return {
            // The text is typed: its Return is gated again on the same screen, else not
            // pressed (and the step is not refunded: the typing happened).
            if same {
                let field = match &pending.gate {
                    Action::Type {
                        element: Some(i), ..
                    } => pending.bound.get(*i).map(|e| e.fingerprint),
                    _ => None,
                };
                return self.gate_return(now, pending, field);
            }
            self.record_failure(&pending, prompt::RESULT_RETURN_LOCKED);
            return self.decide(now);
        }
        if same {
            let prepared = self.prepare(&pending.action, pending.source);
            return self.dispatch(now, &pending.action, pending.source, prepared);
        }
        self.set_aside(&pending, prompt::RESULT_LOCK_SCREEN_CHANGED);
        self.decide(now)
    }

    /// A lock during the look after an approval (or the activation or wait before it), or a
    /// sheet of the system's at that look. An approval is never carried across either: asked
    /// again on the same screen, else decided again (a flow step is derived again).
    fn approval_interrupted(&mut self, pending: Box<Pending>) -> Resume {
        self.take_back_yes();
        if pending.source == Source::Replay && pending.stage != Stage::Return {
            self.set_aside(&pending, prompt::RESULT_LOCK_NOT_DONE);
            Resume::Decide
        } else {
            Resume::Reconsider(pending)
        }
    }

    /// The owner approved `pending` (the last of its confirmations). The answer may come
    /// long after the question, so nothing planned on the screen it was asked about is sent
    /// blind: tools (which do not use the screen) run now, runner actions look at the screen
    /// once more first ([`Self::act_approved`]).
    fn after_approval(&mut self, now: u64, pending: Pending, request: ConfirmRequest) -> Out {
        let approved = (request.category != RiskCategory::FirstUse).then_some(request);
        self.look_then_act(now, pending, approved)
    }

    /// The look after an approval ([`Self::after_approval`]) for `pending`, whose fresh
    /// gate must ask nothing (`approved: None`) or ask exactly `approved`. Twenty-first
    /// review (F2b): also the path of an action decided again after a partial approval
    /// that needs no further question (the last approval was the partial one): it is sent
    /// only if a fresh look equals the screen it was asked on and the gate there allows it.
    fn look_then_act(
        &mut self,
        now: u64,
        pending: Pending,
        approved: Option<ConfirmRequest>,
    ) -> Out {
        if matches!(pending.exec, Exec::Tool(_)) {
            return self.execute(now, pending);
        }
        let look = ApprovalLook {
            pending: Box::new(pending),
            approved,
            on: self.places.every(),
            asks_next: None,
            activated: false,
            settled: false,
        };
        self.observe(
            Owed::AfterApproval,
            ObservePurpose::Approved(Box::new(look)),
        )
    }

    /// Review pass 41 (e): the look after an approval that another question about the same
    /// action may follow (`answered`: the one just answered, when it approved a first use).
    /// While the owner read the first question the screen may have changed: the next one is
    /// written on what the screen shows then ([`Self::ask_next`]), never on the look from
    /// before the answer. A tool uses no screen and is decided again at once.
    fn look_then_ask(
        &mut self,
        now: u64,
        pending: Pending,
        answered: Option<ConfirmRequest>,
    ) -> Out {
        let basis = PlanBasis {
            action: pending.gate.clone(),
            source: pending.source,
            seen: self.current.clone(),
            // (Its approval goes stale, not this plan.)
            deed: true,
        };
        let look = ApprovalLook {
            pending: Box::new(pending),
            approved: answered,
            on: self.places.every(),
            asks_next: Some(Box::new(basis)),
            activated: false,
            settled: false,
        };
        if matches!(look.pending.exec, Exec::Tool(_)) {
            return self.ask_next(now, look);
        }
        self.observe(
            Owed::AfterApproval,
            ObservePurpose::Approved(Box::new(look)),
        )
    }

    /// Review pass 41 (e): the action of `look` decided again on the current (fresh) look,
    /// with the approvals given so far. Asked when it still asks. When nothing more asks, it
    /// is the consequence of the answered question (twenty-first review, F2b) and is sent
    /// only on the very screen that question was about ([`Self::as_asked`]), like any
    /// approved action; else [`Self::look_again`].
    ///
    /// A launch Jarvis cannot name an app for, and the first use of an app it cannot identify,
    /// are approved for this action only and kept nowhere (`look.approved`): when the fresh
    /// look asks the very same question again, the answer stands and what comes after it
    /// follows.
    fn ask_next(&mut self, now: u64, look: ApprovalLook) -> Out {
        if look.pending.stage == Stage::Return {
            // The text is typed: only its Return is decided again.
            let field = match &look.pending.gate {
                Action::Type {
                    element: Some(i), ..
                } => self.current.screen.get(*i).map(|e| e.fingerprint),
                _ => None,
            };
            let typing = (*look.pending).clone();
            return self.gate_return_after(now, typing, field, Some(look));
        }
        let (action, source) = (look.pending.action.clone(), look.pending.source);
        let mut prepared = match self.prepare(&action, source) {
            Ok(Prepared::FirstUse {
                pending,
                first: _,
                request,
                then,
            }) if answers(look.approved.as_ref(), &request) => Ok(match then {
                Some(risk) => Prepared::Confirm(pending, risk),
                None => Prepared::Execute(pending),
            }),
            other => other,
        };
        // What the step is for is no part of its action: a tap that puts the cursor into a
        // password's field stays one, and the owner is waited for after it.
        if let Ok(
            Prepared::Execute(p) | Prepared::Confirm(p, _) | Prepared::FirstUse { pending: p, .. },
        ) = &mut prepared
        {
            p.secret = p.secret.take().or_else(|| look.pending.secret.clone());
        }
        if matches!(prepared, Ok(Prepared::Execute(_))) && !self.as_asked(&look.pending) {
            return self.look_again(now, look);
        }
        self.dispatch(now, &action, source, prepared)
    }

    /// Whether the current look shows the very screen `pending` was asked about: (A1) the
    /// exact digest of the raw tree, (A2) the compact content with the target at the same
    /// position, the app and the Return key, (A3) the target the same raw node. A wait or a
    /// look targets nothing: what its approval was about is who sees it, which the gate and
    /// Rule T decide again on this look.
    ///
    /// REAL-5: in A1 and A2 the letter case of a text that is not the target's is no
    /// difference, whatever was asked. The same words name the same things, so what the owner
    /// said yes to is what is there; and every place, number, state and name is still compared,
    /// the target's own words and what a field holds letter for letter.
    fn as_asked(&self, pending: &Pending) -> bool {
        let gate = &pending.gate;
        if matches!(gate, Action::Wait { .. } | Action::Look) {
            return true;
        }
        let screen = &self.current.screen;
        let asked_on = approval_context(gate, &pending.bound);
        let own = self.target_source(gate);
        let exact = self.current.digest == pending.before_digest && asked_on.holds_on(gate, screen);
        own == pending.before_target_source
            && (exact
                || (asked_on.holds_in_any_case(gate, screen)
                    && self.same_tree_in_any_case(pending, own)))
    }

    /// Whether the raw tree in front is the one `pending` was asked on, but for the letter case
    /// of texts outside its target (the raw node `own`) and outside text fields.
    fn same_tree_in_any_case(&self, pending: &Pending, own: Option<u32>) -> bool {
        let (Some(asked), Some(now)) = (&pending.bound_raw, &self.current.raw) else {
            return false;
        };
        screen_digest_any_case(asked, own) == screen_digest_any_case(now, own)
    }

    /// A fresh look after an approval: run the approved action when the screen's record
    /// equals the approved one, re-planned on this screen ([`Self::recheck_approved`]).
    /// Otherwise, within one approval and never as a step of the task:
    ///
    /// - the agent's own app or the home screen in front while the question was asked in
    ///   another app (the owner answered in Jarvis, or came back via the home screen):
    ///   bring the asked app back once (`LaunchApp`, as `open_app` sends it for an approved
    ///   app; no gate, no first use) and look again;
    /// - the asked app (or, before the activation, the agent's own app or the home screen)
    ///   in front: wait [`APPROVAL_SETTLE_MS`] once (the screen may still be settling) and
    ///   look again;
    /// - else (another app in front, or both retries used): stale, unless the question was
    ///   about neither the screen nor the step and its control is still there
    ///   ([`Self::found_again`]; only on the look after the wait, when what moved has come to
    ///   rest).
    ///
    /// So at most: look, [activate, look], wait, look. Nothing else is acted on unless a look
    /// equals the record.
    ///
    /// Review pass 41 (e): with another question to come ([`Self::look_then_ask`]) nothing is
    /// sent yet, so the plan need only still hold ([`Self::plan_holds`]: the same control in
    /// the same place, whatever else changed): that question is asked on this look.
    fn act_approved(&mut self, now: u64, look: ApprovalLook) -> Out {
        if let Some(basis) = &look.asks_next {
            if self.plan_holds(basis).is_none() {
                return self.ask_next(now, look);
            }
        } else if let Some(fresh) = self.recheck_approved(&look) {
            // Twenty-third review (R23): an approved look is taken on the screen it was asked
            // about (the look after the approval found it unchanged).
            if matches!(fresh.action, Action::Look) {
                return self.look_now(now, &fresh.action);
            }
            // An answer that comes in time shows that this screen can be asked about.
            self.stale_approvals = 0;
            return self.execute(now, fresh);
        }
        self.look_again(now, look)
    }

    /// [`Self::act_approved`] on a look that is not the screen the approval was about: the
    /// asked app is brought back once, the screen given [`APPROVAL_SETTLE_MS`] once, each
    /// with another look; then the approval is stale.
    fn look_again(&mut self, now: u64, mut look: ApprovalLook) -> Out {
        let asked = look.pending.bound.app_bundle_id.trim().to_owned();
        let front = self.current.screen.app_bundle_id.trim().to_owned();
        let same_app = front.eq_ignore_ascii_case(&asked);
        // Top layer: a system alert (SpringBoard's) that came up since is not the Home Screen
        // passed through: the approval is stale (the step is decided again on the alert).
        let between = (is_springboard(&front) && self.here != FlowContext::SystemAlert)
            || self.is_agent_app(&front);
        if !same_app && !between {
            return self.approval_stale(now, &look.pending);
        }
        if !same_app && !look.activated && !is_springboard(&asked) && !self.is_agent_app(&asked) {
            // The asked app passed the deny list when the question was asked (a denied app
            // in front ends the session); checked again before it is brought forward.
            if asked.is_empty()
                || check_app(&self.config.policy, &asked).is_denied()
                || self.app_declined(&asked)
            {
                return self.approval_stale(now, &look.pending);
            }
            look.activated = true;
            self.state = State::AwaitingRelook {
                look: Box::new(look),
            };
            return self.emit(RunnerCommand::LaunchApp { bundle_id: asked }, None);
        }
        if !look.settled {
            look.settled = true;
            self.state = State::AwaitingRelook {
                look: Box::new(look),
            };
            return self.emit(
                RunnerCommand::Wait {
                    ms: APPROVAL_SETTLE_MS,
                },
                None,
            );
        }
        if let Some((action, step)) = self.found_again(&look) {
            if matches!(step, Prepared::Execute(_)) {
                // (It is sent, as after an answer that comes in time.)
                self.stale_approvals = 0;
            }
            return self.dispatch(now, &action, look.pending.source, Ok(step));
        }
        self.approval_stale(now, &look.pending)
    }

    /// The app in front, when a task can be in the middle of something there: not Jarvis
    /// itself, the Home Screen, Spotlight or an app that cannot be named.
    fn app_in_use(&self) -> Option<String> {
        let app = self.current.screen.app_bundle_id.trim();
        let none = app.is_empty()
            || is_unidentified_app(app)
            || is_springboard(app)
            || is_spotlight(app)
            || self.is_agent_app(app);
        (!none).then(|| app.to_owned())
    }

    /// Brings back the app the owner was asked in, when the look after their answer (or after a
    /// tool they approved) shows Jarvis itself or the Home Screen instead: they answered in
    /// Jarvis. Once, as [`Self::act_approved`] does for an approved touch; it is no step, and
    /// neither the model nor the answer decides about it, so it carries nothing of either. Not
    /// when the owner is or was somewhere else since, not after a "no", and not to an app that
    /// is outside those the skill is confined to.
    fn bring_back(&mut self) -> Option<Out> {
        let asked = self.left_app.take()?;
        let front = self.current.screen.app_bundle_id.trim();
        let left = (is_springboard(front) && self.here != FlowContext::SystemAlert)
            || self.is_agent_app(front);
        let open = Action::OpenApp { app: asked.clone() };
        let refused = check_app(&self.config.policy, &asked).is_denied()
            || check_confinement(
                self.config.skill.as_ref(),
                &open,
                &self.current.screen,
                None,
            )
            .is_denied()
            || self.app_declined(&asked);
        if !left || refused {
            return None;
        }
        self.state = State::AwaitingReturn;
        Some(self.emit(RunnerCommand::LaunchApp { bundle_id: asked }, None))
    }

    /// The runner's reply to that: look, whatever it says.
    fn on_return(&mut self, now: u64, event: Event, state: &str) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            return self.interrupt(now, State::AwaitingReturn, LockSignal::Reply, false);
        }
        self.observe(Owed::AfterCommand, ObservePurpose::Decide)
    }

    /// The runner's reply to the activation or settle wait before a look after an approval:
    /// look (a failed command changes nothing: the look decides). A refusal because the
    /// phone is locked is a lock during that look.
    fn on_relook(&mut self, now: u64, look: Box<ApprovalLook>, event: Event, state: &str) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            let state = State::AwaitingRelook { look };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        self.observe(Owed::AfterCommand, ObservePurpose::Approved(look))
    }

    /// An approved action not carried out because the screen changed after the approval:
    /// the model is told and it counts as a failed step (not refunded), so a screen that
    /// keeps changing cannot keep the session asking forever; after
    /// [`MAX_STALE_APPROVALS`] the session ends `Failed`. Otherwise decide again (through
    /// the full gate, which asks again if the action is proposed again).
    fn approval_stale(&mut self, now: u64, pending: &Pending) -> Out {
        if let Some(out) = self.refocus(now, pending) {
            return out;
        }
        // What changed, in words (from the prompt-safe screens; cleaned and bounded).
        let change = approval_context(&pending.gate, &pending.bound_safe)
            .change_note(&pending.gate, &self.current.safe)
            .unwrap_or_else(|| prompt::CHANGE_UNSEEN.to_owned());
        let result = prompt::approval_stale(&change, pending.stage == Stage::Return);
        self.not_tried();
        let step = self.tried_step(pending);
        if self.came_late(&step) {
            // Nothing was sent, and nothing was missed: what changed is most likely what the
            // first time did. No failure, but one of the stale approvals that are allowed.
            self.did_not_work(pending, &result);
        } else {
            self.record_left_out(pending, &result);
        }
        self.stale_approvals = self.stale_approvals.saturating_add(1);
        if self.stale_approvals >= MAX_STALE_APPROVALS {
            let summary = prompt::stale_approvals_summary(self.stale_approvals, &change);
            return self.finish(now, OutcomeStatus::Failed, &summary);
        }
        self.decide(now)
    }

    /// `pending` re-planned on the current screen, when it is still the action the owner
    /// approved: (A1) the exact digest of the fresh raw tree **equals** the one taken when
    /// the question was asked (`pending.before_digest`; see [`jarvis_observe::screen_digest`]:
    /// every node's role, texts, identifier, placeholder, states and shown bit; no
    /// tolerance but for letter case, see [`Self::as_asked`], so live-updating text voids
    /// the approval); (A2) the compact screen's
    /// content is equal, frames only ignored, with the target at the same position
    /// (`jarvis_safety::ApprovalContext::holds_on`); (A3) that element comes from the same
    /// raw node (`pending.before_target_source`), so a twin cannot take its place, and the
    /// places on the screen are the same (`look.on`); (A4) the
    /// gate on the fresh screen asks for nothing new: no denial, and the same category with
    /// the identical summary recomputed for this target ([`Self::risk_summary`]); the
    /// target's fresh frame contains the re-planned point; and on the home screen a launch
    /// that cannot be named still finds no denied app among the results. The digest hashes
    /// every node's frame (seventh review), so anything that moved voids the approval; the
    /// settle retry covers an animation still finishing. `None` otherwise.
    fn recheck_approved(&self, look: &ApprovalLook) -> Option<Pending> {
        let (pending, approved) = (&*look.pending, look.approved.as_ref());
        let screen = &self.current.screen;
        // What was gated and bound (for a `type … submit`, its typing or its Return part).
        let gate = pending.gate.clone();
        // Twenty-third review (R23): a wait or a look targets nothing on the screen; what its
        // approval was about is who sees it. It runs when the gate on the fresh screen allows
        // it and Rule T asks nothing more there (the approval's grants are kept: the same
        // places need no new question; a place that came on screen since does, and then the
        // approval is stale and the step is decided again). A live screen (a page still
        // loading, the usual reason to wait) does not void it.
        if matches!(gate, Action::Wait { .. } | Action::Look) {
            if matches!(self.gate_decision(&gate, &gate, None), Decision::Deny(_))
                || (matches!(gate, Action::Look) && self.app_declined(&screen.app_bundle_id))
                || !matches!(
                    self.flow_for(&gate, None, true, None, pending.source, FlowRoom::WIDEST),
                    Ok(None)
                )
            {
                return None;
            }
            let mut fresh = pending.clone();
            fresh.exec = Exec::Runner(plan(&gate, screen, None).unwrap_or_default());
            fresh.expect_change = should_change(&pending.action, screen);
            fresh.described = describe(&pending.action, &self.current.safe);
            fresh.before = screen.clone();
            fresh.around = self.current.around.clone();
            fresh.before_safe = self.current.safe.clone();
            fresh.bound = screen.clone();
            fresh.bound_safe = self.current.safe.clone();
            fresh.before_digest = self.current.digest;
            fresh.bound_raw = self.current.raw.clone();
            fresh.position = self.current.position;
            fresh.before_target_source = None;
            return Some(fresh);
        }
        // A1: the raw digest; A2: the compact content (and the target's position, the app,
        // and the Return key); A3: the target is the same raw node. FLO-5: and the places on
        // the screen are those the question named; so are the ones under a drag, which is
        // planned again here and begins elsewhere when the keyboard has gone.
        let drag = matches!(gate, Action::Scroll { .. } | Action::Swipe { .. });
        if !self.as_asked(pending)
            || self.places.every() != look.on
            || (drag && !self.same_places(pending))
        {
            return None;
        }
        // The question quotes the screen, so it may differ where that may, in letter case.
        let exact = self.current.digest == pending.before_digest;
        let same_question = |asked: &str, now: &str| {
            asked == now || (!exact && asked.to_lowercase() == now.to_lowercase())
        };
        if is_launcher(&screen.app_bundle_id)
            && matches!(
                launcher_launch(&gate, screen, Some(&self.tree()), &self.apps),
                Some(HomeLaunch::Unresolved { .. } | HomeLaunch::Search { .. })
            )
            && self.denied_search_result().is_some()
        {
            return None;
        }
        let executed = match &gate {
            Action::Type {
                element,
                text,
                submit,
            } => Action::Type {
                element: *element,
                text: substitute(text, &self.memory.profile).ok()?,
                submit: *submit,
            },
            other => other.clone(),
        };
        // A4 and the gate: nothing new is asked, and an approved risk is the same category
        // with the identical summary, recomputed for this target on this screen.
        // Sixteenth review: a question asked for the flow alone (Rule T) was approved when
        // nothing else asks now and its summary is the same.
        let flow = pending.flow.as_ref();
        let flow_only = flow.is_some_and(|f| f.only);
        let mut decision = self.gate_decision(&executed, &gate, None);
        // Asked for the flow alone because the owner's yes to a sign-in covers the rest.
        if matches!(&decision, Decision::Confirm(r)
            if flow_only && self.covered_by_sign_in(&gate, r.category))
        {
            decision = Decision::Allow;
        }
        match decision {
            Decision::Allow if flow_only => {
                let same = approved.is_some_and(|a| {
                    let now = self.risk_summary(&gate, pending.stage, a.category, flow);
                    a.category == self.flow_category(&gate) && same_question(&a.summary, &now)
                });
                if !same {
                    return None;
                }
            }
            Decision::Allow => {
                if approved.is_some() {
                    return None;
                }
            }
            Decision::Deny(_) => return None,
            Decision::Confirm(_) if flow_only => return None,
            Decision::Confirm(request) => {
                let same = approved.is_some_and(|a| {
                    let now = self.risk_summary(&gate, pending.stage, request.category, flow);
                    a.category == request.category && same_question(&a.summary, &now)
                });
                if !same {
                    return None;
                }
            }
        }
        let (queue, check, clear) = if pending.stage == Stage::Return {
            // The text is typed: only Return is pressed.
            (
                VecDeque::from([RunnerCommand::PressKey {
                    key: Key::Return,
                    expect: None,
                }]),
                None,
                None,
            )
        } else {
            // The tap point is derived again on this screen by the same procedure, and must
            // lie in the target's fresh frame.
            let tree = self.tree();
            let queue = plan(&typing_part(&executed, pending.stage), screen, Some(&tree)).ok()?;
            let exec = Exec::Runner(queue);
            if let (Some(target), Some(p)) = (action_target(&gate, screen), planned_point(&exec)) {
                if !target.frame.contains(p) {
                    return None;
                }
            }
            let Exec::Runner(queue) = exec else {
                return None;
            };
            self.read_back(&executed, queue)
        };
        let mut fresh = pending.clone();
        if pending.stage != Stage::Return {
            fresh.expect_change = should_change(&pending.action, screen);
            fresh.described = describe(&pending.action, &self.current.safe);
            fresh.before = screen.clone();
            fresh.around = self.current.around.clone();
            fresh.before_safe = self.current.safe.clone();
        }
        fresh.bound = screen.clone();
        fresh.bound_safe = self.current.safe.clone();
        fresh.before_digest = self.current.digest;
        fresh.bound_raw = self.current.raw.clone();
        fresh.position = self.current.position;
        fresh.before_target_source = self.target_source(&gate);
        fresh.exec = Exec::Runner(queue);
        fresh.check = check;
        fresh.clear = clear;
        Some(fresh)
    }

    /// An action dropped before any of it ran: its step is refunded (it will be decided
    /// again) and the model, if it chose it, is told why.
    fn set_aside(&mut self, pending: &Pending, msg: &str) {
        self.budget.refund_step();
        self.put_off(pending, msg);
    }

    /// As [`Self::set_aside`] for a typing that got no further than its focusing tap: the
    /// step is spent, but nothing of the text is in the field, so it may be chosen (or
    /// replayed) again like a new one.
    fn put_off(&mut self, pending: &Pending, msg: &str) {
        self.give_back(pending, msg, true);
    }

    /// What a step that is given back has in common: it may be chosen again like a new one.
    /// `counts`: it speaks against a `done` if it was a deed.
    fn give_back(&mut self, pending: &Pending, msg: &str, counts: bool) {
        self.not_tried();
        // A model said "Wi-Fi is off" after the tap that was to switch it off had been refused.
        if counts && self.shows(pending, true) == Weight::Did {
            let what = clean(&pending.described, 120);
            self.evidence.not_done(&what, msg, before_it_ran(pending));
        }
        if pending.source == Source::Model {
            // Whether it is missing from what this run teaches is not known.
            self.recorder.step_refused();
            self.tell(pending, msg);
        }
    }

    /// The step chosen last was given back before it was done: chosen again it is no repetition,
    /// and it stays on offer. (What gives it back has a limit of its own.)
    fn not_tried(&mut self) {
        if let Some(tries) = self.last_try.take().and_then(|k| self.tries.get_mut(&k)) {
            tries.times = tries.times.saturating_sub(1);
        }
        self.dead_ends.given_back();
    }

    /// Writes what became of `pending` into the history the model reads.
    fn tell(&mut self, pending: &Pending, result: &str) {
        self.history.push(
            pending.described.clone(),
            in_words_for(pending, result),
            pending.source == Source::Replay,
        );
    }

    /// An action whose result the lock made unknown ([`Self::unknown_result`]).
    fn locked_result(&mut self, pending: &Pending, msg: &str) {
        self.unknown_result(pending, msg, Silence::Lock);
    }

    /// The phone locked before a look showed what came of `pending`. That it was done is only
    /// known when the runner said so.
    fn locked_unseen(&mut self, pending: &Pending) {
        let msg = if pending.unanswered {
            prompt::RESULT_LOCK_UNKNOWN
        } else {
            prompt::RESULT_LOCK_UNVERIFIED
        };
        self.locked_result(pending, msg);
    }

    /// An action whose result is not known (the phone locked while it ran, or it was not
    /// answered and no screen shows what became of it): told, not learned, not sent again
    /// blindly, and a `done` right after it is not a success; a flow step ends the replay
    /// (`why`).
    fn unknown_result(&mut self, pending: &Pending, msg: &str, why: Silence) {
        self.not_submitted(pending);
        let shows = self.shows(pending, pending.expect_change);
        if shows != Weight::Nothing {
            let step = self.tried_step(pending);
            let what = clean(&pending.described, 120);
            self.evidence.unknown(&what, why, before(pending), step);
        }
        self.tell(pending, msg);
        self.log_step(&pending.action, false);
        self.result_unknown = true;
        self.sheet_expected = pending.owner_knows();
        if pending.source == Source::Replay {
            self.hand_over(why.ends_replay(), Fit::Unknown);
        }
    }

    /// How much `pending` shows once it went well (`crate::evidence`).
    fn shows(&self, pending: &Pending, expect_change: bool) -> Weight {
        let tool_risk = match &pending.action {
            Action::CallTool { name, .. } => {
                let tool = self.config.tools.iter().find(|t| t.name == *name);
                tool.map_or(RiskCategory::None, |t| t.risk)
            }
            _ => RiskCategory::None,
        };
        if pending.refuses {
            // It leaves everything as it was, so it makes up for no decline.
            return Weight::Moved;
        }
        weight(&pending.action, &pending.before, expect_change, tool_risk)
    }

    /// Whether the Home Screen is in front, and not an alert over an app, which is SpringBoard's
    /// as well.
    fn at_home(&self) -> bool {
        is_springboard(&self.current.screen.app_bundle_id) && self.here != FlowContext::SystemAlert
    }

    /// Whether the screen in front shows what an earlier step like `step` did.
    fn came_late(&self, step: &Tried) -> bool {
        self.evidence
            .came_late(step, &self.current.screen, self.at_home())
    }

    /// How `pending` is recognised when it is tried again (`crate::evidence`).
    fn tried_step(&self, pending: &Pending) -> Tried {
        let risk = pending.asked.unwrap_or_else(|| {
            let tool = match &pending.gate {
                Action::CallTool { name, .. } => self.config.tools.iter().find(|t| t.name == *name),
                _ => None,
            };
            classify_from(&pending.gate, &pending.bound, tool, self.current.source)
        });
        tried(&pending.gate, pending.stage, risk, &pending.bound)
    }

    /// The look after a command that got no usable answer: `changed` says whether the
    /// screen shows anything. A change is evidence (the step probably happened) but no proof
    /// (something else may have moved), so it is told as such and nothing is learned; no
    /// change leaves the result unknown.
    fn record_unanswered(&mut self, pending: &Pending, changed: bool) {
        // Either way it counts towards the failures in a row: a runner that answers every
        // look and no command must end the task.
        self.budget.record_failure();
        let left = self.at_home() && before(pending).app_was_left();
        if left || !changed {
            let msg = if left {
                prompt::RESULT_UNANSWERED_LEFT
            } else if pending.stage == Stage::Return {
                prompt::RESULT_RETURN_UNANSWERED
            } else {
                prompt::RESULT_UNANSWERED
            };
            self.unknown_result(pending, msg, Silence::Runner);
            return;
        }
        let base = if pending.stage == Stage::Return {
            &pending.bound_safe
        } else {
            &pending.before_safe
        };
        let change = describe_change(&pending.action, base, &self.current.safe);
        self.replans = 0;
        self.evidence.worked(self.shows(pending, true));
        self.history.push(
            pending.described.clone(),
            prompt::unanswered_but_changed(&change),
            pending.source == Source::Replay,
        );
        self.log_step(&pending.action, true);
        self.result_unknown = true;
        if pending.source == Source::Replay {
            self.hand_over(Silence::Runner.ends_replay(), Fit::Unknown);
        }
    }

    // ---------------------------------------------------------------------------------
    // Stale-screen guard (see the module docs and `ARCHITECTURE.md`).
    // ---------------------------------------------------------------------------------

    /// Layer 1: an action that touches the page (`jarvis_safety::touches_screen`), chosen on
    /// an observation older than `Policy::max_plan_age_ms` (the model took that long), is
    /// not sent at once. Twenty-fourth review (R24): it is first decided (Rule T and the
    /// gate, [`Self::prepare`]) on the screen the model planned on; when that would ask, be
    /// refused or end the task, that outcome is dispatched there, with no fresh look (the look
    /// after an approval re-checks digest, target and gate). Only a step that would be sent
    /// unasked gets the guard's fresh look ([`Self::on_fresh_look`]), at most
    /// [`MAX_STALE_LOOKS`] per stretch without a sent command and never while the screen is
    /// [`Self::restricted`]; past that it is a failed step, nothing sent
    /// ([`Self::plan_too_old`]). Anything else, and every plan younger than the limit, is
    /// proposed as before: on that path the guard costs one comparison of the session clock.
    ///
    /// Review pass 40: a plan made on a look taken before an answer to a question
    /// (`answered_since_look`) is treated as old whatever its age: while the question was up
    /// the screen may have changed, however fast the answer came. Review pass 41 (e): such a
    /// plan that would ask is asked on a fresh look too (the question would describe the
    /// screen from before the last answer); without one to be had it is asked on the screen in
    /// hand (nothing is sent before the look after its approval).
    ///
    /// A step like one that was done on this very screen without any effect that anybody saw
    /// (`crate::evidence`) gets the look also when it would be asked: the app may only have been
    /// slow, and the owner is not to be asked about buying twice on a page that is older than the
    /// shop's answer. Not before a question of Rule T: nothing is sent and nothing looked at
    /// between such a step and its question. Where no look may be taken it is asked at once.
    fn act_on_reply(&mut self, now: u64, action: Action, source: Source) -> Out {
        let action = self.without_secret(action);
        let young = now.saturating_sub(self.current.at_ms) <= self.config.policy.max_plan_age_ms
            && !self.answered_since_look;
        if young || !touches_screen(&action) {
            return self.propose(now, action, source);
        }
        // The pairs an approval allowed for the previous action only are not this one's
        // (`propose` clears them too).
        self.action_allowed.clear();
        // A category the owner declined ends the task (`dispatch`): nothing to look for.
        let ends = |pending: &Pending, next: &ConfirmRequest| {
            pending.flow.is_none() && self.declined.contains(&next.category)
        };
        // Whether anything is asked first, and whether that is about the step itself.
        let (asks, deed) = match self.prepare(&action, source) {
            Ok(Prepared::Execute(_)) => (false, false),
            Ok(Prepared::Confirm(pending, request))
                if (self.answered_since_look && !ends(&pending, &request))
                    || (pending.flow.is_none()
                        && self.evidence.may_show_late(&self.tried_step(&pending))) =>
            {
                (true, !request.flow_only)
            }
            Ok(Prepared::FirstUse { pending, then, .. })
                if self.answered_since_look
                    && !then.as_ref().is_some_and(|next| ends(&pending, next)) =>
            {
                (true, then.is_some_and(|next| !next.flow_only))
            }
            _ => return self.propose(now, action, source),
        };
        if self.stale_looks >= MAX_STALE_LOOKS {
            if asks {
                return self.propose(now, action, source);
            }
            return self.plan_too_old(now, action, source);
        }
        let basis = PlanBasis {
            action: action.clone(),
            source,
            seen: self.current.clone(),
            deed,
        };
        match self.look_chosen(
            Chosen::StaleGuard,
            ObservePurpose::Replan(Box::new(basis)),
            false,
        ) {
            Some(out) => {
                self.fresh_looks = self.fresh_looks.saturating_add(1);
                self.stale_looks = self.stale_looks.saturating_add(1);
                out
            }
            None if asks => self.propose(now, action, source),
            None => self.plan_too_old(now, action, source),
        }
    }

    /// Twenty-fourth review (R24): an old plan that would be sent unasked, with no fresh
    /// look for it: a failed step, nothing sent; after `Policy::max_consecutive_failures` of
    /// these (and of [`Self::screen_changed`]'s) since the last sent command, the task ends.
    fn plan_too_old(&mut self, now: u64, action: Action, source: Source) -> Out {
        self.stale_plans = self.stale_plans.saturating_add(1);
        let described = describe(&action, &self.current.safe);
        let leads = self.current.only_leads(&action);
        let result = prompt::RESULT_PLAN_TOO_OLD.to_owned();
        self.stale_failed(now, action, source, described, result, leads)
    }

    /// An old plan recorded as a failed step (counted, not sent): the stale failures of
    /// this stretch end the task at the failure budget, whatever answers came between.
    /// `leads`: it only leads somewhere and speaks against no `done` ([`left_out`]).
    fn stale_failed(
        &mut self,
        now: u64,
        action: Action,
        source: Source,
        described: String,
        result: String,
        leads: bool,
    ) -> Out {
        self.budget.record_step(now);
        self.last_action = Some(action.clone());
        self.recorder.step_refused();
        if !leads {
            self.no_use(&action, format!("{described} -> {}", clean(&result, 120)));
        }
        self.history
            .push(described, result, source == Source::Replay);
        self.budget.record_failure();
        self.log_step(&action, false);
        if source == Source::Replay {
            self.diverge("the screen kept changing before a saved step");
        }
        self.stale_failures = self.stale_failures.saturating_add(1);
        if self.stale_failures >= self.config.policy.max_consecutive_failures.max(1) {
            let summary = format!(
                "Gave up: the screen kept changing before {} actions, and nothing was sent in between.",
                self.stale_failures
            );
            return self.finish(now, OutcomeStatus::Failed, &summary);
        }
        self.decide(now)
    }

    /// The fresh look before acting on an old plan: when the plan still holds on it
    /// ([`Self::plan_holds`]) the action is proposed **on the fresh screen**: counted,
    /// gated (allow, ask or deny, the typed-here rules included) and planned there, exactly
    /// as if the model had chosen it on this observation. Otherwise it is not done.
    ///
    /// Nor is it done when it was done before and its effect shows only now: what changed the
    /// screen is most likely the first time.
    fn on_fresh_look(&mut self, now: u64, basis: PlanBasis) -> Out {
        // (Recognised on the screen it was chosen on, where the first one was done.)
        let (was, action) = (&basis.seen, &basis.action);
        let risk = classify_from(action, &was.screen, None, was.source);
        let step = tried(action, Stage::Whole, risk, &was.screen);
        if self.came_late(&step) {
            // Said once: the note about the late effect would say the same again.
            self.evidence.seen(&self.current.screen, false);
            return self.screen_changed(now, basis, prompt::CAME_LATE);
        }
        match self.plan_holds(&basis) {
            None => self.propose(now, basis.action, basis.source),
            Some(why) => self.screen_changed(now, basis, why),
        }
    }

    /// Whether the plan in `basis` still holds on the current (fresh) look; `None` when it
    /// does, else a fixed phrase saying what changed (never screen text). Not the whole
    /// screen: a clock, an animation or a carousel elsewhere would void every slow step
    /// (the exact digest stays the approval path's record). It holds when
    /// - the same app is in front (bundle id, ignoring ASCII case);
    /// - the action's target (its element; for `type` without one, the focused field; for
    ///   `tap_point`, the control under the point) is the same control on both looks
    ///   ([`same_control`]: number, raw node, identity, role, texts, states, frame within a
    ///   small tolerance), or neither look has one;
    /// - the point the plan touches first (a tap, a press, a clear's caret tap, a drag's
    ///   start; planned on the old look by the same `tap_spot` / hit procedure) has the
    ///   same drawn nodes under it on both looks ([`same_under`]: nothing appeared over
    ///   it, nothing moved under it), and where the target was uncontested there on the old
    ///   look it still is on the fresh one (`jarvis_safety::point_is_clear`).
    fn plan_holds(&self, basis: &PlanBasis) -> Option<&'static str> {
        let (old, new) = (&basis.seen, &self.current);
        if !old
            .screen
            .app_bundle_id
            .trim()
            .eq_ignore_ascii_case(new.screen.app_bundle_id.trim())
        {
            return Some("another app is in front");
        }
        let action = &basis.action;
        let target = match (
            action_target(action, &old.screen),
            action_target(action, &new.screen),
        ) {
            (Some(a), Some(b)) if same_control(old, a, new, b) => Some((a, b)),
            (None, None) => None,
            _ => return Some("the control it acts on changed or moved"),
        };
        let old_tree = tree_of(old);
        let point = plan(action, &old.screen, Some(&old_tree))
            .ok()
            .and_then(|q| planned_point(&Exec::Runner(q)));
        let p = point?;
        if !same_under(old, new, p) {
            return Some("something else is now at the point it touches");
        }
        if let Some((a, b)) = target {
            let clear_before = point_is_clear(p, a, &old.screen, Some(&old_tree)).is_ok();
            let new_tree = self.tree();
            if clear_before
                && (!b.frame.contains(p)
                    || point_is_clear(p, b, &new.screen, Some(&new_tree)).is_err())
            {
                return Some("its control is now covered at the point it touches");
            }
        }
        None
    }

    /// The fresh look showed the screen changed before an old plan's action: it is not
    /// done and not counted as a step; the model gets the fresh screen with a one-line note
    /// and decides again (a flow step is derived again from the fresh screen). After
    /// [`MAX_REPLANS`] such looks in a row it is a normal failed step instead, so the
    /// failure budget and the stuck guard apply.
    fn screen_changed(&mut self, now: u64, basis: PlanBasis, why: &str) -> Out {
        self.stale_plans = self.stale_plans.saturating_add(1);
        if self.replans < MAX_REPLANS {
            self.replans = self.replans.saturating_add(1);
            self.notes.push(prompt::screen_changed_note(why));
            return self.decide(now);
        }
        // Twenty-fourth review (R24): `replans` is not reset here (only a step that worked
        // or failed after being sent resets it), so the cycle does not restart without
        // progress; the looks themselves are bounded by `MAX_STALE_LOOKS`.
        let PlanBasis {
            action,
            source,
            seen,
            deed,
        } = basis;
        let described = describe(&action, &seen.safe);
        let leads = !deed && seen.only_leads(&action);
        let result = prompt::screen_changed_failed(why);
        self.stale_failed(now, action, source, described, result, leads)
    }

    /// Layer 2: the runner refused a command because another app was in front
    /// (`RunnerFailure::Stale`). Like a locked refusal: when it was the action's first
    /// command nothing happened, so the step is refunded and decided again on a fresh
    /// observation (bounded by [`MAX_REPLANS`], then a failed step); Return after typing
    /// leaves the text typed, unsent; a later command of the action (the typing after its
    /// focus tap, a clear's deletes) leaves part of it done: a failed step.
    fn runner_stale(&mut self, pending: &Pending, fresh: bool) -> Out {
        self.stale_plans = self.stale_plans.saturating_add(1);
        if !fresh {
            self.record_failure(pending, prompt::RESULT_STALE_PART);
        } else if pending.stage == Stage::Return {
            self.record_failure(pending, prompt::RESULT_RETURN_STALE);
        } else if self.replans < MAX_REPLANS {
            self.replans = self.replans.saturating_add(1);
            // (REAL-6: the screen had moved on, so a step that only leads somewhere is no deed
            // that is missing. After a lock nothing says so: [`Self::put_off`].)
            self.budget.refund_step();
            let deed = !self.only_led(pending);
            self.give_back(pending, prompt::RESULT_STALE_NOT_DONE, deed);
        } else {
            self.record_left_out(
                pending,
                &prompt::screen_changed_failed("another app came to the front"),
            );
        }
        self.observe(Owed::AfterCommand, ObservePurpose::Decide)
    }

    /// The runner refused the command of `pending` because a notification lies over the app and
    /// has outlived the runner's wait. Unlike another app in front, no look and no other plan
    /// gets past it: a failed step at once, with the reason, so that a task whose owner is away
    /// ends soon and says why ([`Self::budget_stop`]).
    fn banner_stays(&mut self, pending: &Pending, fresh: bool) -> Out {
        let result = if fresh {
            prompt::RESULT_BANNER_STAYS
        } else {
            prompt::RESULT_BANNER_PART
        };
        // Chosen again it is no circle: the screen is the same because of the notification, and
        // the task must not end with "Stuck", which says nothing of it.
        self.not_tried();
        self.record_failure(pending, result);
        self.banner_failures = self.failures_in_a_row();
        self.observe(Owed::AfterCommand, ObservePurpose::Decide)
    }

    /// Fifteenth review (F5): the look after a typing's (or a clear's) focusing tap, before
    /// its `TypeText` (or Deletes). They are sent only while the field the plan names (on
    /// an approved action, the field the approval's record names: `before_target_source`
    /// is re-bound on the look after the approval) is still that control and no other text
    /// input has focus ([`Self::focus_holds`]). Otherwise nothing is typed: the step is
    /// refunded and the model decides again on this screen with a one-line note (bounded
    /// like the other stale-screen refusals by [`MAX_REPLANS`], then a failed step).
    ///
    /// Run 147 (Safari, a page still settling): the look after the focusing tap showed no
    /// input focused at all, and the text was sent anyway (the runner refused it: "no
    /// software keyboard and no focused element"). Now the text goes only to a field the
    /// look shows focused (focus alone suffices: a hardware keyboard shows no `Keyboard`
    /// node). With no input focused: one settle wait and one more look (the chosen-look gate,
    /// as the verify retry, [`VERIFY_SETTLE_MS`]); still none: the focusing tap once more,
    /// part of the same step (no new question), only while the field is the same control in
    /// the same app with nothing over its tap point; then one more look; still none: the step
    /// fails ([`prompt::RESULT_FOCUS_NOT_TAKEN`]) and nothing is typed.
    fn after_focus_tap(&mut self, now: u64, check: FocusCheck) -> Out {
        let FocusCheck {
            queue,
            mut pending,
            settled,
            retapped,
        } = check;
        self.follow_field(&mut pending);
        // Review pass 30 (M3): the text (or Deletes, or Return) of a step goes only to the
        // place it was decided and approved on: the field's places on this look must be among
        // the step's (`Pending::places`: app, host, frame or page place, picker, top layer).
        // Otherwise nothing more of the step is sent, as for focus that moved: the model is
        // told and decides again, through the full gate on this screen (whose question names
        // the new place).
        if !self.same_places(&pending) {
            self.stale_plans = self.stale_plans.saturating_add(1);
            if self.replans < MAX_REPLANS {
                self.replans = self.replans.saturating_add(1);
                self.set_aside(&pending, prompt::RESULT_PLACE_CHANGED);
            } else {
                self.record_failure(&pending, prompt::RESULT_PLACE_CHANGED);
            }
            return self.decide(now);
        }
        if self.focus_holds(&pending) {
            if self.focus_shown(&pending) {
                let mut pending = *pending;
                if pending.only_return {
                    let field = focus_target(&pending)
                        .and_then(|i| self.current.screen.get(i))
                        .map(|e| e.fingerprint);
                    return self.gate_return(now, pending, field);
                }
                if let Some(out) = self.turned_secret(now, &pending) {
                    return out;
                }
                // What changes from here on is the typing's doing, not the tap's.
                if let Some(check) = &mut pending.check {
                    check.on = self.current.screen.clone();
                }
                return self.continue_act(now, queue, pending);
            }
            let check = FocusCheck {
                queue,
                pending,
                settled: true,
                retapped,
            };
            if !settled {
                if self.restricted() {
                    return self.focus_not_taken(now, &check.pending);
                }
                self.state = State::AwaitingFocusRetry {
                    check: Box::new(check),
                };
                return self.emit(
                    RunnerCommand::Wait {
                        ms: VERIFY_SETTLE_MS,
                    },
                    None,
                );
            }
            if !retapped {
                if let Some(tap) = self.focus_retap(&check.pending) {
                    let effect = self.emit(tap, Some(&check.pending));
                    self.state = State::AwaitingFocusRetry {
                        check: Box::new(FocusCheck {
                            retapped: true,
                            ..check
                        }),
                    };
                    return effect;
                }
            }
            return self.focus_not_taken(now, &check.pending);
        }
        self.stale_plans = self.stale_plans.saturating_add(1);
        if self.replans < MAX_REPLANS {
            self.replans = self.replans.saturating_add(1);
            self.set_aside(&pending, prompt::RESULT_FOCUS_MOVED);
        } else {
            self.record_failure(&pending, prompt::RESULT_FOCUS_MOVED);
        }
        self.decide(now)
    }

    /// The focusing tap brings up the keyboard: the rows under it leave the list, and a field
    /// below them (a search field or a message composer at the bottom of the screen, where
    /// iOS 26 has them) is listed under another number. The number is only the line it stands
    /// on: when exactly one input is the planned one ([`Self::is_planned_field`]), `gate` names
    /// it by its number on this screen. Anything else stays as it is, for
    /// [`Self::focus_holds`] to refuse.
    fn follow_field(&self, pending: &mut Pending) {
        let Some(planned) = typed_into(&pending.action).and_then(|i| pending.before.get(i)) else {
            return;
        };
        let mut same = self
            .current
            .screen
            .elements
            .iter()
            .filter(|e| e.role.is_text_input() && e.fingerprint == planned.fingerprint);
        let (Some(field), None) = (same.next(), same.next()) else {
            return;
        };
        let mut gate = pending.gate.clone();
        match &mut gate {
            Action::Type {
                element: Some(number),
                ..
            }
            | Action::Clear { element: number } => *number = field.index,
            Action::Tap { element: number } if pending.only_return => *number = field.index,
            _ => return,
        }
        if self.is_planned_field(pending, &gate, field) {
            pending.gate = gate;
        }
    }

    /// Whether `field`, which `gate` names on the current screen, is the field the step of
    /// `pending` was planned for: the same name, row and roles around it (the fingerprint), and
    /// the same raw node.
    ///
    /// A raw node is known by how many nodes stand before it, and iOS puts nodes there by
    /// itself: the tap into Safari's address field opens or closes the edit menu ("Cut, Copy"),
    /// whose two nodes come before the field (REAL-3: `clear` never worked there). So from
    /// another raw node it is still the planned field when no other can be meant: on both
    /// screens it is the only control of its fingerprint, listed or not (`Around::twins`), the
    /// app is the same and the focus is in it. Of two with the same name only the raw node
    /// tells which is which, and a tree that was cut may hide the second one.
    fn is_planned_field(&self, pending: &Pending, gate: &Action, field: &Element) -> bool {
        let planned = typed_into(&pending.action).and_then(|i| pending.before.get(i));
        let Some(planned) = planned.filter(|e| e.fingerprint == field.fingerprint) else {
            return false;
        };
        if self.target_source(gate) == pending.before_target_source {
            return true;
        }
        let (then, now) = (&pending.before, &self.current.screen);
        let app = |s: &CompactScreen| s.app_bundle_id.trim().to_ascii_lowercase();
        let alone = |around: &jarvis_memory::Around, e: &Element| {
            around.twins.binary_search(&e.index).is_err()
        };
        field.focused
            && app(then) == app(now)
            && !then.cues.truncated
            && !now.cues.truncated
            && alone(&pending.around, planned)
            && alone(&self.current.around, field)
    }

    /// Run 147: the typing's field did not take focus: a failed step, nothing typed.
    fn focus_not_taken(&mut self, now: u64, pending: &Pending) -> Out {
        self.dead_ends.no_focus();
        self.record_failure(pending, prompt::RESULT_FOCUS_NOT_TAKEN);
        self.decide(now)
    }

    /// Run 147: whether the current screen shows the typing's field focused (every typing
    /// held after a focusing tap names its field; any other gate passes).
    fn focus_shown(&self, pending: &Pending) -> bool {
        // Runner text carries no focus (`jarvis_observe::runner_text`): there the runner's own
        // check before typing and the typed-text check after it stay the guard.
        if self.current.source == ScreenSource::RunnerText {
            return true;
        }
        let Some(i) = focus_target(pending) else {
            return true;
        };
        self.current
            .screen
            .get(i)
            .is_some_and(|e| e.focused && e.role.is_text_input())
    }

    /// Run 147: the focusing tap once more, planned on the current screen — `None` unless the
    /// field is the same control ([`Self::focus_holds`] held) in the same app, no system
    /// alert is up, and its tap point is clear (nothing came over it).
    fn focus_retap(&self, pending: &Pending) -> Option<RunnerCommand> {
        let i = focus_target(pending)?;
        let screen = &self.current.screen;
        if !screen
            .app_bundle_id
            .trim()
            .eq_ignore_ascii_case(pending.bound.app_bundle_id.trim())
            || self.here == FlowContext::SystemAlert
        {
            return None;
        }
        screen.get(i)?;
        // Review pass 30 (M2): the plan's own focusing tap on this screen (a clear's lands at
        // the trailing edge, where its question's point is), never a hand-built point.
        let tree = self.tree();
        match plan(&pending.gate, screen, Some(&tree)).ok()?.pop_front()? {
            tap @ RunnerCommand::Tap { .. } => Some(tap),
            _ => None,
        }
    }

    /// Review pass 30 (M3): whether the step's input goes only to places it was decided on:
    /// every place of the gate on the current screen is one of `pending.places` (a step that is
    /// no input, or names none, passes). A place that is gone since the decision is no reason to
    /// stop, nothing reaches it any more; a new one is, the owner has not allowed it.
    fn same_places(&self, pending: &Pending) -> bool {
        if pending.places.is_empty() {
            return true;
        }
        let now = self.flow_targets(&pending.gate, None, None).0;
        let a: BTreeSet<String> = now.iter().map(|p| format!("{p:?}")).collect();
        let b: BTreeSet<String> = pending.places.iter().map(|p| format!("{p:?}")).collect();
        a.is_subset(&b)
    }

    /// Run 147: the reply to the settle wait or the repeated focusing tap of a typing whose
    /// field showed no focus: look (the wait's look through the chosen-look gate; refused, the
    /// step fails unsent). A lock is a lock during the focus look; a failed tap fails the step.
    fn on_focus_retry(
        &mut self,
        now: u64,
        check: Box<FocusCheck>,
        event: Event,
        state: &str,
    ) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            let state = State::AwaitingFocusRetry { check };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        if result.is_stale() {
            return self.runner_stale(&check.pending, false);
        }
        if result.is_banner_in_the_way() {
            return self.banner_stays(&check.pending, false);
        }
        if check.retapped {
            // An unanswered tap is judged by the look, like an answered one.
            if !result.ok && !result.is_unanswered() {
                let error = result
                    .error
                    .as_deref()
                    .unwrap_or("the runner could not do it");
                let msg = format!("failed: {}", clean(error, 120));
                self.record_failure(&check.pending, &msg);
                return self.observe(Owed::AfterCommand, ObservePurpose::Decide);
            }
            return self.observe(Owed::AfterCommand, ObservePurpose::Focus(check));
        }
        let pending = check.pending.clone();
        match self.look_chosen(Chosen::VerifySettle, ObservePurpose::Focus(check), false) {
            Some(out) => out,
            None => self.focus_not_taken(now, &pending),
        }
    }

    /// Whether the typing of `pending` may go to the focused field of the current screen:
    /// its target (a `type`'s or `clear`'s element) is the same control as planned
    /// ([`Self::is_planned_field`], see [`Self::follow_field`]), and no other text input has
    /// focus.
    /// A screen that shows no focused input at all (focus not readable) does not refuse: the
    /// runner's own typing check and the typed-text check after typing stay.
    fn focus_holds(&self, pending: &Pending) -> bool {
        let Some(i) = focus_target(pending) else {
            return true;
        };
        let screen = &self.current.screen;
        let Some(field) = screen.get(i) else {
            return false;
        };
        // `action` numbers the field as it was planned, `gate` as this screen lists it.
        self.is_planned_field(pending, &pending.gate, field) && focus_is(screen, field.fingerprint)
    }

    // ---------------------------------------------------------------------------------
    // The loop: decide → propose → gate → execute → verify.
    // ---------------------------------------------------------------------------------

    /// Twenty-fourth review (R24), the choke point: the one place an `Effect::Observe` is
    /// built. Every look names why it is taken ([`Why`]); a look the session chooses gets
    /// here only through [`Self::look_chosen`], which refuses it in the restricted state.
    fn start_look(&mut self, why: Why, purpose: ObservePurpose, screenshot: bool) -> Out {
        self.last_look = why;
        self.state = State::AwaitingObservation { purpose };
        Out::observe(screenshot)
    }

    /// A look the session owes (R24 (a) and (b), and the first look of a task): never
    /// refused, never a screenshot.
    fn observe(&mut self, why: Owed, purpose: ObservePurpose) -> Out {
        self.start_look(Why::Owed(why), purpose, false)
    }

    /// A look the session chooses (R24): `None` — the caller takes its no-look path (it
    /// asks, fails the step or ends; it never acts on the screen in hand as if it were
    /// fresh) — while the current screen is [`Self::restricted`].
    fn look_chosen(
        &mut self,
        why: Chosen,
        purpose: ObservePurpose,
        screenshot: bool,
    ) -> Option<Out> {
        if self.restricted() {
            return None;
        }
        Some(self.start_look(Why::Chosen(why), purpose, screenshot))
    }

    /// Twenty-fourth review (R24): a place on the current screen still has a source not
    /// allowed into it at the observe kind. A look is something the place looked at can see,
    /// so while this holds the session looks again only after a command it sent, an owner's
    /// answer or approval, or an unlock ([`Owed`]). The places are those Rule T treats as
    /// observe-kind destinations ([`Self::observes`]).
    fn restricted(&self) -> bool {
        self.places.every().iter().any(|p| {
            // Probe run 134: a pair the owner allowed for the action being taken (an approved
            // `look` into a screen Jarvis cannot read, for which nothing is kept) does not
            // restrict that action's own look.
            self.observes(p)
                && self
                    .confine
                    .unallowed_kind(std::slice::from_ref(p), false, false, InputKind::Observe)
                    .iter()
                    .any(|c| !self.action_allowed.iter().any(|(d, a)| d == p && a == c))
        })
    }

    /// Whether `place` is a party that can see a step decided on its screen (an observe-kind
    /// destination): every place but Jarvis's own app (the agent's bundle id, an OS fact the
    /// shell passes) and, twenty-fourth review (F4), the Home Screen itself (SpringBoard is
    /// the OS: it learns nothing from a step it does not already see). The Home Screen stays
    /// a source, and a full or scroll input into it keeps its rules.
    fn observes(&self, place: &FlowContext) -> bool {
        match place {
            FlowContext::App(a) if is_springboard(a) => false,
            // Top layer: a SpringBoard alert is the OS too. Spotlight is an Apple process
            // that draws its results itself (no web view, no other party's code runs there):
            // a look or a wait there tells no third party anything; what is typed there is a
            // full input into it (gated) and its rows are undecidable destinations.
            FlowContext::SystemAlert => false,
            FlowContext::App(a) if is_spotlight(a) => false,
            p => !p.bundle().is_some_and(|b| self.is_agent_app(b)),
        }
    }

    fn ingest(&mut self, mut obs: Observation) {
        // Review pass 40: a new look; an answer before it no longer makes it stale.
        self.answered_since_look = false;
        // Run 146 (P15): SpringBoard in its edit mode, the App Library or an open folder is
        // not the Home Screen (the shell reports these as the unidentified layer, named; a
        // runner that does not is caught here, fail closed): the screen is read as one Jarvis
        // cannot read — the application node alone, no screenshot.
        if is_springboard(&obs.screen.app_bundle_id)
            && jarvis_safety::home_screen_mode(&obs.screen.root).is_some()
        {
            let frame = obs.screen.root.frame;
            obs.screen.app_bundle_id = jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID.to_owned();
            obs.screen.root = jarvis_proto::UiNode::new(jarvis_proto::Role::Application, frame);
            obs.screen.keyboard_visible = false;
            obs.screenshot = None;
        }
        self.sheet = Self::sheet_on(&obs.screen);
        // Front app: an app the runner cannot identify is named so wherever its name is
        // shown (the action line, the prompt), whatever name the observation carries.
        if is_unidentified_app(&obs.screen.app_bundle_id) {
            obs.screen.app_name = Some(UNIDENTIFIED_APP.to_owned());
        }
        // The digest is taken from the raw tree before compaction cuts or drops anything (on
        // the Home Screen from `jarvis_safety::home_bound`: without what changes there by
        // itself).
        // What a password or code field holds, or iOS filled in, is out of the tree before
        // anything reads it, the session's digest included; the digest of the tree as it came
        // only names the screen to the shell, which holds that tree (`ConfirmTarget::digest`).
        let shown_digest = screen_digest(&obs.screen);
        let hidden = self.hide_secrets(&mut obs.screen);
        let digest = if hidden.changed {
            screen_digest(&obs.screen)
        } else {
            shown_digest
        };
        // A picture would show what the tree does not say: what such a field holds, and the
        // code iOS offers for it above the keyboard.
        if hidden.any {
            obs.screenshot = None;
        }
        // Sixteenth review (home screen rule): what a widget shows never reaches the model,
        // a prompt, a history line, a note or the Live view. On a SpringBoard screen
        // everything below works on the tree without widget content (`home_view`), and no
        // screenshot is kept (a screenshot shows the widgets).
        // Probe run 135: the edit menu's expanded list has no `MenuItem` (plain buttons in
        // cells, the shape of any list). It is the edit menu while the menu's first page was
        // seen in this app and every look since shows such a list (sticky, like the share
        // sheet), or when its rows carry the OS's own edit-menu words
        // (`jarvis_safety::EDIT_MENU_OS_LABELS`); then its rows are read as menu items. On
        // SpringBoard such a list is the icon menu (`home_menu_row`).
        let front_app = obs.screen.app_bundle_id.trim().to_lowercase();
        let shape = jarvis_safety::edit_menu_shape(&obs.screen.root);
        if shape.menu_items {
            self.edit_menu_sticky = Some(front_app.clone());
        } else if !(shape.list && self.edit_menu_sticky.as_deref() == Some(front_app.as_str())) {
            self.edit_menu_sticky = None;
        }
        let list_is_menu = !is_springboard(&front_app)
            && shape.list
            && (self.edit_menu_sticky.as_deref() == Some(front_app.as_str()) || shape.os_words);
        let menu = list_is_menu.then(|| jarvis_safety::edit_menu_view(&obs.screen));
        let seen = menu.as_ref().unwrap_or(&obs.screen);
        let home = home_view(seen);
        let raw = home.as_ref().unwrap_or(seen);
        let at_home = home.is_some();
        let mut view = match self.incoming_source {
            ScreenSource::Typed | ScreenSource::Incomplete => compact_view(raw),
            // Runner text can be forged by what is on the screen: no suggestion there is iOS's.
            ScreenSource::RunnerText => jarvis_observe::compact_view_unverified(raw),
        };
        // Thirteenth review (H1): text that entered a field without `TypeText` sets the
        // app's "typed here" state (`TypedState::observed`).
        self.act.observed(
            &view.screen.app_bundle_id,
            std::mem::take(&mut view.input_marks),
        );
        // Sixteenth review (Rule T): where this observation is, and whether it is something
        // Jarvis read (its content may enter the next prompt). Jarvis's own app, when the
        // run does not drive it, is neither read nor shown: the model gets a stub, and none
        // of its labels can reach a history line.
        self.screen_locked = false;
        // Seventeenth review: every place on the screen (embedded web content is a place of
        // its own) is read; an action's input goes to the place of what it targets.
        self.places = observed_places(
            raw,
            &view.screen,
            self.incoming_source,
            Some((&view.webviews, &view.ends, &view.sources)),
        );
        // Probe round 3 (F2): a system picker is decided by its identifiers, and stays one
        // while later looks in the same app still hold a sheet's backdrop.
        let picker_front = obs.screen.app_bundle_id.trim().to_lowercase();
        if let Some(kind) = self.places.picker() {
            self.picker_sticky = Some((picker_front, kind));
        } else {
            match self.picker_sticky.take() {
                Some((app, kind))
                    if app == picker_front
                        && self.places.shows_presentation()
                        && self.incoming_source == ScreenSource::Typed =>
                {
                    self.places.keep_picker(kind);
                    self.picker_sticky = Some((app, kind));
                }
                _ => {}
            }
        }
        self.here = self.places.base().clone();
        self.withheld = self.withhold(&obs.screen);
        // Probe run 134 (fix 3): Jarvis's own app while it is not driven is shown to the
        // model as a stub and nothing is acted on there (the stub is "thin" by
        // construction); it stays no party (twenty-sixth review, L2).
        if self.withheld == Some(Withheld::OwnPage) {
            self.places.clear_unreadable();
        }
        // Twentieth review (R20-B): a share sheet is decided from the raw tree, and stays one
        // while a `Sheet` is up in the same app (cell reuse can drop its AirDrop row from the
        // tree), until a look shows no `Sheet` at all.
        let front = obs.screen.app_bundle_id.trim().to_lowercase();
        if self.places.share_sheet() {
            self.share_sticky = Some(front.clone());
        } else if !self.places.shows_sheet() {
            self.share_sticky = None;
        }
        self.share_here = self.places.share_sheet()
            || (self.places.shows_sheet() && self.share_sticky.as_deref() == Some(&front));
        // A sheet that is the owner's is not read: nothing of it reaches a prompt.
        if self.withheld.is_none() && self.sheet.is_none() {
            self.exposed.extend(self.places.read_places());
            // Eighteenth review (E5b): an embedded class that holds more than one document
            // here cannot be told apart into its parts for the rest of the task.
            for c in self.places.ambiguous() {
                self.confine.mark_ambiguous(c.clone());
            }
        }
        if self.withheld.is_some() {
            view.screen.elements.clear();
            view.screen.cues = Default::default();
            view.sources.clear();
            view.nodes.clear();
            view.inputs.clear();
            view.texts.clear();
            view.position = 0;
            view.bars.clear();
            view.front = None;
            view.suggestions.clear();
        }
        if self.withheld != Some(Withheld::OwnPage)
            && self.sheet.is_none()
            && !is_unidentified_app(&obs.screen.app_bundle_id)
        {
            let app = obs.screen.app_bundle_id.trim().to_owned();
            let name = obs.screen.app_name.as_deref().map(signin::place_text);
            self.front = (app, name.unwrap_or_default());
        }
        let around = Arc::new(routine::around(&mut view, &self.places));
        let screen = view.screen;
        // Review pass 30 (M1): a typed tree deeper than the core reads is incomplete: every
        // action on it asks with a warning (none runs while a category is denied), and the
        // model is told.
        let source = if screen.cues.truncated && self.incoming_source == ScreenSource::Typed {
            if !self
                .notes
                .iter()
                .any(|n| n == prompt::INCOMPLETE_SCREEN_NOTE)
            {
                self.notes.push(prompt::INCOMPLETE_SCREEN_NOTE.to_owned());
            }
            ScreenSource::Incomplete
        } else {
            self.incoming_source
        };
        if source == ScreenSource::RunnerText {
            // Anyone can write its roles: there every node covers what it overlaps.
            for n in &mut view.nodes {
                n.yields_to = None;
                n.page_end = None;
            }
        }
        let hash = screen_hash(&screen);
        self.rounds.saw(&screen, hash ^ view.position);
        self.current = Current {
            hash,
            digest,
            shown_digest,
            secret_field: hidden.any,
            safe: Arc::new(prompt_safe(&self.with_long_field(&screen), &self.memory)),
            masked: profile_masked(&screen, &self.memory),
            sources: view.sources,
            parents: view.parents,
            ends: view.ends,
            bars: view.bars,
            nodes: view.nodes,
            inputs: masked_inputs(view.inputs, &self.memory),
            around,
            texts: view.texts,
            position: view.position,
            keys: view.keys,
            source,
            screen: Arc::new(screen),
            raw: Some(Arc::new(obs.screen)),
            screenshot: obs.screenshot.filter(|_| !at_home),
            seen: true,
            at_ms: 0,
            suggestions: view.suggestions,
        };
        self.remember_code_field();
    }

    /// The raw node (index in the digest's order) of `action`'s target on the current
    /// screen, if it has one.
    fn target_source(&self, action: &Action) -> Option<u32> {
        let target = action_target(action, &self.current.screen)?;
        let pos = usize::try_from(target.index).ok()?.checked_sub(1)?;
        self.current.sources.get(pos).copied()
    }

    /// The raw tree's shape of the current screen (see `jarvis_observe::CompactView`). Its
    /// bars only on a typed tree: runner text's roles are forgeable, so no bar takes
    /// precedence there (`jarvis_safety::tap_spot`).
    fn tree(&self) -> ScreenTree<'_> {
        tree_of(&self.current)
    }

    /// The confirmation summary of `gate` (as decided: placeholders kept; for the Return part
    /// of a `type … submit`, pressing Return after the typing) in `category` on the current
    /// screen: built from the profile-masked screen, with the raw tree for `under "…"`, the
    /// fields the session typed (the only field values it may quote besides amounts) and
    /// the unverified-screen warning on runner text. The same function builds it when asked
    /// and when an approval is checked (A4: it must be identical).
    fn risk_summary(
        &self,
        gate: &Action,
        stage: Stage,
        category: RiskCategory,
        flow: Option<&FlowAsk>,
    ) -> String {
        render_rows(&self.risk_question(gate, stage, category, flow))
    }

    /// The question [`Self::risk_summary`] renders, as its rows.
    fn risk_question(
        &self,
        gate: &Action,
        stage: Stage,
        category: RiskCategory,
        flow: Option<&FlowAsk>,
    ) -> Vec<QuestionRow> {
        // A sign-in with what iOS offers is asked in its own words.
        if let Some((_, s)) = self.suggestion_at(gate) {
            return self.sign_in_question(s, flow);
        }
        let tree = self.tree();
        let screen = &self.current.masked;
        let source = self.current.source;
        // Seventeenth review: `open_app` is named by the app's display name (from the known
        // apps: the owner's and the OS's), not its bundle id.
        let named;
        let gate = match gate {
            Action::OpenApp { app } => {
                // Review pass 41 (F4): a name that is not plain could read as Jarvis's words:
                // the bundle id (an OS fact) stands for it.
                named = Action::OpenApp {
                    app: self
                        .app_name_ci(app)
                        .filter(|n| plain_app_name(n))
                        .unwrap_or_else(|| app.clone()),
                };
                &named
            }
            other => other,
        };
        let foreign = self.foreign(gate);
        let mut notes = self.egress_notes(gate, &foreign);
        // Sixteenth review: Rule P's note (what the clipboard may hold), then Rule T's.
        if insert_control(gate, &self.current.screen, Some(&tree)).is_some() {
            let place = self.target_place_name(gate);
            let copied: Vec<FlowContext> = self.confine.clipboard().cloned().collect();
            notes.push(paste_note(&place, &self.flow_names(&copied)));
        } else if handoff_control(gate, &self.current.screen, Some(&tree)) {
            // Seventeenth review: an edit-menu item that may hand the selection on.
            notes.push(handoff_note(&self.target_place_name(gate)));
        }
        // Probe round 3 (F1, F3): a sideways drag across a list row may trigger its swipe
        // action; Return on the emergency-call key may place a call.
        notes.extend(jarvis_safety::round3_question_notes(
            gate,
            &self.current.screen,
            Some(&tree),
        ));
        // A question asked for the flow alone states the action as one of no risk.
        let category = match flow {
            Some(f) if f.only => RiskCategory::None,
            _ => category,
        };
        // A step like this one was already sent and nobody knows what came of it: the owner
        // decides knowing that.
        let before = tried(gate, stage, category, &self.current.screen);
        if let Some(why) = self.evidence.tried_before(&before) {
            let typing = matches!(gate, Action::Type { .. }) && stage != Stage::Return;
            notes.push(prompt::tried_note(typing, why));
        }
        if let Some(f) = flow {
            notes.push(f.note.clone());
        }
        // Review pass 40 (F2): the gate's own "cannot be read" reason, on the screen it
        // decided on (the question is composed on the profile-masked copy): the question
        // then starts with a warning that says so.
        match (stage, gate) {
            (
                Stage::Return,
                Action::Type {
                    element: Some(field),
                    text,
                    ..
                },
            ) => {
                let returned = Action::Type {
                    element: Some(*field),
                    text: text.clone(),
                    submit: true,
                };
                return_question_beside(
                    *field,
                    text,
                    screen,
                    category,
                    source,
                    Some(&tree),
                    &self.typed_here(),
                    &Beside {
                        notes: &notes,
                        unreadable: unreadable_cause(&returned, &self.current.screen),
                        foreign: &foreign,
                    },
                )
            }
            _ => question_beside(
                gate,
                screen,
                category,
                source,
                Some(&tree),
                &self.typed_here(),
                &Beside {
                    notes: &notes,
                    unreadable: unreadable_cause(gate, &self.current.screen),
                    foreign: &foreign,
                },
            ),
        }
    }

    /// `request` with its question recomputed for `gate` (see [`Self::risk_summary`]).
    fn with_risk_question(
        &self,
        mut request: ConfirmRequest,
        gate: &Action,
        stage: Stage,
        flow: Option<&FlowAsk>,
    ) -> ConfirmRequest {
        request.rows = self.risk_question(gate, stage, request.category, flow);
        request.summary = render_rows(&request.rows);
        request
    }

    /// `request` stating what it asks about, as decided here: the part of the action
    /// (`stage`), its kind, and the target resolved on the current screen — the element the
    /// gate judged (`action_target`, its raw node, its frame) and the point the planned
    /// commands touch (`exec`, see `planned_point`), with the screen's digest. A `tap_point`
    /// states its point only (the core resolves a point to an element in more than one
    /// way). No target for an action without one on this screen.
    fn stamped(
        &self,
        mut request: ConfirmRequest,
        gate: &Action,
        stage: Stage,
        exec: &Exec,
    ) -> ConfirmRequest {
        request.stage = match stage {
            Stage::Whole => ConfirmStage::Whole,
            Stage::Typing => ConfirmStage::Typing,
            Stage::Return => ConfirmStage::Return,
        };
        request.verb = verb_of(gate);
        let screen = &self.current.screen;
        let digest = self.current.shown_digest.to_hex();
        request.target = match gate {
            Action::TapPoint { .. } => planned_point(exec).map(|p| ConfirmTarget {
                point: Some(p),
                digest,
                ..ConfirmTarget::default()
            }),
            Action::Tap { .. }
            | Action::LongPress { .. }
            | Action::Type { .. }
            | Action::Clear { .. }
            | Action::Scroll { .. }
            | Action::Swipe { .. } => action_target(gate, screen).map(|e| ConfirmTarget {
                element: Some(e.index),
                row: self.named,
                node: self.target_source(gate),
                frame: Some(e.frame),
                point: if stage == Stage::Return {
                    None
                } else {
                    planned_point(exec)
                },
                digest,
            }),
            _ => None,
        }
        .map(Box::new);
        request
    }

    /// Finishes when a budget is exhausted.
    fn budget_stop(&mut self, now: u64) -> Option<Out> {
        let failures = self.failures_in_a_row();
        let summary = match self.budget_check(now) {
            BudgetVerdict::Ok => return None,
            BudgetVerdict::StepsExceeded => {
                format!("Step budget used up ({} steps).", self.budget.steps())
            }
            BudgetVerdict::TimeExceeded => "Time budget used up.".to_owned(),
            // The last of them met the notification: that is what the owner has to know.
            BudgetVerdict::TooManyFailures if self.banner_failures == failures => {
                BANNER_IN_THE_WAY.to_owned()
            }
            BudgetVerdict::TooManyFailures => {
                format!("Gave up after {failures} failed actions in a row.")
            }
        };
        Some(self.finish(now, OutcomeStatus::Failed, &summary))
    }

    /// Failures in a row: those that are certain, and the steps that changed nothing so far.
    fn failures_in_a_row(&self) -> u32 {
        self.budget
            .consecutive_failures()
            .saturating_add(self.evidence.failures())
    }

    /// The budget's verdict, with the steps that changed nothing so far among the failures.
    fn budget_check(&self, now: u64) -> BudgetVerdict {
        let (failures, limit) = (
            self.failures_in_a_row(),
            self.config.policy.max_consecutive_failures,
        );
        match self.budget.check(now) {
            BudgetVerdict::Ok if failures > 0 && failures >= limit => {
                BudgetVerdict::TooManyFailures
            }
            verdict => verdict,
        }
    }

    /// Chooses the next action on the current screen: learned flow, vision, or the model.
    fn decide(&mut self, now: u64) -> Out {
        self.decide_with(now, true)
    }

    /// [`Self::decide`]; with `vision` false the thin-tree fallback's screenshot is not
    /// taken (twenty-fourth review, F3: after a decline — the owner's answer is no reason to
    /// look).
    fn decide_with(&mut self, now: u64, vision: bool) -> Out {
        let home = self.at_home();
        if let Some(step) = self.evidence.seen(&self.current.screen, home) {
            self.notes.push(prompt::came_late_note(&step));
        }
        if let Some(stop) = self.budget_stop(now) {
            return stop;
        }
        if let Some(out) = self.routine_step(now) {
            return out;
        }
        // Twenty-fourth review (F3): the fallback's screenshot is a look the session chooses
        // (refused while the screen is restricted: the model is asked on the element list).
        if vision && self.wants_vision() {
            if let Some(out) =
                self.look_chosen(Chosen::VisionFallback, ObservePurpose::Vision, true)
            {
                self.vision_hash = Some(self.current.hash);
                return out;
            }
        }
        self.infer(now, RequestKind::Text)
    }

    /// The tree is too thin to act on, the model can see, and this screen has not had a
    /// screenshot yet.
    /// (`jarvis_safety::few_actionable`; probe run 134: such a tree that also lists no
    /// content is `jarvis_safety::thin_tree`, whose inputs go to a screen Jarvis cannot read.)
    fn wants_vision(&self) -> bool {
        self.config.model.supports_vision
            && self.withheld.is_none()
            && jarvis_safety::few_actionable(&self.current.screen)
            && self.vision_hash != Some(self.current.hash)
    }

    /// Asks the model for the next action; ends the task when the question does not fit it.
    fn infer(&mut self, now: u64, kind: RequestKind) -> Out {
        let dead_end = self.note_dead_end();
        // Only a model that is held to the grammar has it taken away.
        if let Some(note) = dead_end.filter(|_| self.config.model.supports_grammar) {
            self.notes.push(note.to_owned());
        }
        // Sixteenth review (Rule T): everything this prompt carries — the screen, history
        // lines and notes derived from earlier screens, tool results — is now read.
        // Seventeenth review: the places of the screen in front are read last (a question
        // names the most recently read place first).
        // Eighteenth review: within the screen in front, its own place is read last (named
        // first), after the embedded content it shows.
        let front = self.places.read_places();
        let exposed = std::mem::take(&mut self.exposed);
        let (in_front, earlier): (Vec<FlowContext>, Vec<FlowContext>) =
            exposed.into_iter().partition(|c| front.contains(c));
        for context in earlier {
            self.confine.read(context);
        }
        let screenshot = match kind {
            RequestKind::Vision if self.withheld.is_none() => self.current.screenshot.clone(),
            RequestKind::Vision | RequestKind::Text => None,
        };
        let vision = screenshot.is_some();
        // Review pass 33: a look that came back without a screenshot (the runner took none,
        // or one too large to send was left out) is decided on the element list, as a
        // text request; the model is told no picture came.
        if matches!(kind, RequestKind::Vision)
            && !vision
            && self.withheld.is_none()
            && !self.notes.iter().any(|n| n == prompt::NO_SCREENSHOT_NOTE)
        {
            self.notes.push(prompt::NO_SCREENSHOT_NOTE.to_owned());
        }
        // Eighteenth review (E1): a screenshot given to the model is a read of the whole
        // display — banners, the Dynamic Island, Live Activities drawn over the app — a place
        // of its own, whatever path attached it (a `look`, the thin-tree vision fallback).
        if vision {
            self.confine.read(FlowContext::ScreenPicture);
        }
        for context in front.iter().rev().filter(|c| in_front.contains(c)) {
            self.confine.read(context.clone());
        }
        let longest = prompt::reply_tokens(
            &self.config.model,
            self.truncation_retried,
            self.texts_of_owner(),
        );
        let before = (longest > prompt::ACTION_MAX_TOKENS).then(|| self.conversation.clone());
        let mut request = self.build_request(screenshot.clone(), longest);
        if let Some(before) = before.filter(|_| self.does_not_fit(&request).is_some()) {
            // No room for the longer reply: the usual one then.
            self.conversation = before;
            request = self.build_request(screenshot, prompt::ACTION_MAX_TOKENS);
        }
        if let Some(why) = self.does_not_fit(&request) {
            return self.finish(now, OutcomeStatus::Failed, &why);
        }
        self.read
            .insert(place(&self.current.safe), self.current.safe.clone());
        self.last_request_vision = vision;
        self.model_calls = self.model_calls.saturating_add(1);
        self.last_request = Some(request.clone());
        self.state = State::AwaitingModel { kind: request.kind };
        Out::infer(request)
    }

    /// Why the request just built cannot be sent ([`prompt::does_not_fit`]).
    fn does_not_fit(&self, request: &ModelRequest) -> Option<String> {
        let shows_a_row = match &self.conversation {
            Some(talk) => talk.rows().next().is_some(),
            None => prompt::last_element(&request.user) > 0,
        };
        let blind =
            request.image.is_none() && !self.current.safe.elements.is_empty() && !shows_a_row;
        prompt::does_not_fit(request, blind, self.config.model.context_tokens)
    }

    /// The tools this step's prompt lists: those that fit the request and the instructions of
    /// the skill that runs, without the ones the next step would refuse.
    fn offered_tools(&self) -> Vec<&ToolSpec> {
        let skill = self.config.skill.as_ref();
        relevant(
            self.config.tools.iter().filter(|t| !self.refuses_tool(t)),
            &self.current.screen.app_bundle_id,
            &self.task.text,
            skill.map_or("", |s| s.instructions.as_str()),
            MAX_TOOLS,
        )
    }

    /// Whether every call of `tool` would be refused, whatever it says: its app is on the
    /// owner's deny list, or the skill that runs stays out of it.
    fn refuses_tool(&self, tool: &ToolSpec) -> bool {
        let denied = |app: &String| check_app(&self.config.policy, app).is_denied();
        let call = Action::CallTool {
            name: tool.name.clone(),
            args: serde_json::Value::Null,
        };
        let skill = self.config.skill.as_ref();
        tool.app.as_ref().is_some_and(denied)
            || check_confinement(skill, &call, &self.current.screen, Some(tool)).is_denied()
    }

    /// Talks to the model in one conversation: a later prompt goes on from the one before and
    /// says only what is new on the screen (`crate::conversation`), which is what a step then
    /// costs. The app's sessions always do. Without it every prompt is a whole one, as before;
    /// the evaluation keeps that to compare with.
    pub fn conversing(mut self) -> Session {
        self.conversation = Some(Conversation::default());
        self
    }

    /// Whether the model is asked for a short thought before its action. The app's sessions
    /// leave that as it is; the evaluation compares the two.
    pub fn thinking(mut self, thought: bool) -> Session {
        self.thought = thought;
        self
    }

    /// The last action as a reader of the prompts knows it. In a conversation its row has the
    /// number the model named it by; a saved step names no row of a prompt, and gets the
    /// number 0, which no row has.
    fn action_shown(&self) -> Option<Action> {
        let mut action = self.last_action.clone();
        if self.conversation.is_some() {
            if let Some(row) = action.as_mut().and_then(Action::element_mut) {
                *row = self.named.unwrap_or(0);
            }
        }
        action
    }

    /// The number the model knows row `index` of the current screen by: the index itself when
    /// every prompt is a whole one, `None` for a row the model was not shown.
    #[doc(hidden)]
    pub fn number_shown(&self, index: u32) -> Option<u32> {
        match &self.conversation {
            Some(c) => c.number_of(index),
            None => self.current.screen.get(index).map(|e| e.index),
        }
    }

    /// The request for the current screen, with room for a reply of `max_tokens`.
    fn build_request(&mut self, screenshot: Option<ImageRef>, max_tokens: u32) -> ModelRequest {
        let mut conversation = self.conversation.take();
        let request = self.request_in(screenshot, max_tokens, conversation.as_mut());
        self.conversation = conversation;
        request
    }

    fn request_in(
        &self,
        screenshot: Option<ImageRef>,
        max_tokens: u32,
        conversation: Option<&mut Conversation>,
    ) -> ModelRequest {
        let cur = &self.current;
        let offered = self.offered_tools();
        let tools: Vec<String> = offered
            .iter()
            .map(|t| clean(&signature(t), MAX_TOOL_LINE_CHARS))
            .collect();
        let mut notes = self.notes.clone();
        if let Some(c) = &self.correction {
            notes.push(c.clone());
        }
        if self.withheld.is_some() {
            notes.push(prompt::OWN_APP_STUB.to_owned());
        } else if jarvis_safety::is_unidentified_app(&cur.safe.app_bundle_id) {
            notes.push(prompt::UNREADABLE_APP_NOTE.to_owned());
        } else if let Some(did) = self.left.get(&cur.hash) {
            notes.push(prompt::back_note(did));
        }
        let vision = screenshot.is_some();
        let address = self.address_to_open();
        let parts = PromptParts {
            task: &self.task.text,
            before: self.before.as_deref(),
            address: address.as_deref(),
            answers: &self.answers,
            tools,
            tools_note: date_note(&offered).map(|n| clean(&n, prompt::MAX_NOTE_CHARS)),
            profile_keys: sanitize_keys(&self.memory.profile),
            history: self.history.recent(MAX_SHOWN),
            notes,
            screen: &cur.safe,
            vision,
            guidance: self.guidance.as_deref(),
        };
        let mut marks = if vision {
            marks(&cur.screen)
        } else {
            Vec::new()
        };
        // What this prompt shows: the elements in front of the model, each with the number it
        // knows it by, and a tool when there was room for one.
        let (system, turns, user, rows): (_, _, _, Vec<(u32, u32)>) = match conversation {
            None => {
                let model = &self.config.model;
                let (system, user) = prompt::build(&parts, model, max_tokens, self.thought);
                let marked = marks.iter().map(|m| m.index).max().unwrap_or(0);
                let last = prompt::last_element(&user).max(marked);
                let rows = (1..=last).map(|index| (index, index)).collect();
                (system, Vec::new(), user, rows)
            }
            Some(talk) => {
                let system = prompt::conversation_system_prompt(
                    self.config.model.supports_vision,
                    self.thought,
                );
                let available = self
                    .config
                    .model
                    .context_tokens
                    .saturating_sub(max_tokens)
                    .saturating_sub(prompt::beyond_estimate(&parts))
                    .saturating_sub(estimate_tokens(&system));
                let group_of = cur.groups(crate::conversation::GROUP);
                let (turns, user) = talk.next(&parts, self.history.all(), group_of, available);
                // The labels on the picture are the numbers of the rows beside it.
                marks.retain_mut(|m| {
                    let number = talk.number_of(m.index);
                    m.index = number.unwrap_or(m.index);
                    number.is_some()
                });
                (system, turns, user, talk.rows().collect())
            }
        };
        let offer = self.config.model.supports_grammar.then(|| Offer {
            tools: turns
                .iter()
                .map(|t| &t.user)
                .chain([&user])
                .any(|u| prompt::lists_tools(u)),
            vision: self.config.model.supports_vision
                && self.withheld.is_none()
                && !self.is_repeated(&Action::Look),
            picture: vision,
            thought: self.thought,
            ..self.offer_on(&rows)
        });
        ModelRequest {
            system,
            turns,
            user,
            marks,
            image: screenshot,
            max_tokens,
            grammar: offer.as_ref().map(action_gbnf_for),
            json_schema: offer.as_ref().map(action_json_schema_for),
            kind: if vision {
                RequestKind::Vision
            } else {
                RequestKind::Text
            },
        }
    }

    /// Takes one decided action (model or flow) through budget, stuck detection, safety and
    /// into execution. Every action counts one step first.
    fn propose(&mut self, now: u64, action: Action, source: Source) -> Out {
        if source == Source::Replay {
            self.named = None;
        }
        let action = self.without_secret(action);
        // Twenty-second review (R22-A): a wait the model (or a learned flow, whose recorded
        // waits were the model's) asks for is carried at its level from here on — the
        // history, notes, log, recorded flow and runner command all show the duration sent.
        // The stuck count still keys on the action as asked (unchanged by this rule: waits
        // of different asked durations count apart, as before).
        let asked = serde_json::to_string(&action).unwrap_or_default();
        // One over the longest is the longest: the model can wait again. A press too short to
        // be a long one would act as a tap; routines recorded before keep such presses.
        let action = match action {
            Action::Wait { ms } => Action::Wait {
                ms: wait_level(ms.min(MAX_WAIT_MS)),
            },
            Action::LongPress {
                element,
                duration_ms,
            } => Action::LongPress {
                element,
                duration_ms: match duration_ms {
                    ms if ms < MIN_LONG_PRESS_MS => DEFAULT_LONG_PRESS_MS,
                    ms => ms.min(MAX_LONG_PRESS_MS),
                },
            },
            other => other,
        };
        self.action_allowed.clear();
        self.budget.record_step(now);
        self.last_action = Some(action.clone());
        self.chose(&action);
        match &action {
            // The question again is no answer: said once, then taken as it is.
            Action::Done { summary } if !self.echo_told && is_echo(&self.task.text, summary) => {
                self.echo_told = true;
                let described = describe(&action, &self.current.safe);
                self.history.push(
                    described,
                    prompt::RESULT_NO_ANSWER,
                    source == Source::Replay,
                );
                self.budget.record_failure();
                self.log_step(&action, false);
                return self.decide(now);
            }
            Action::Done { summary } => {
                let s = if summary.trim().is_empty() {
                    "Done."
                } else {
                    summary
                };
                // The session does not judge whether a summary is true. It only refuses to
                // call it a success while something speaks against it (`crate::evidence`).
                let said = clean(s, 120);
                let doubt = self.evidence.doubt();
                // Only while there is a step left to say it again.
                if doubt.is_none() && self.budget.check(now) == BudgetVerdict::Ok {
                    if let Some(result) = self.unfinished_alert() {
                        let described = describe(&action, &self.current.safe);
                        self.history.push(described, result, false);
                        self.log_step(&action, false);
                        return self.decide(now);
                    }
                    if let Some(told) = self.leaves_unsent() {
                        return self.tell_once(now, &action, told);
                    }
                }
                self.private_end = self.guarded && doubt.is_some();
                return match doubt {
                    None => self.finish(now, OutcomeStatus::Success, s),
                    Some(Doubt::Declined(what)) => self.finish(
                        now,
                        OutcomeStatus::Blocked,
                        &format!("Not done: the owner declined {what}, and nothing was done after that. (The agent said: {said})"),
                    ),
                    Some(Doubt::Failed(what)) => self.finish(
                        now,
                        OutcomeStatus::Failed,
                        &format!("Not confirmed: the last step failed ({what}), and nothing worked after it. (The agent said: {said})"),
                    ),
                    Some(Doubt::Unknown(what)) => self.finish(
                        now,
                        OutcomeStatus::Failed,
                        &format!("Not confirmed: {what}. (The agent said: {said})"),
                    ),
                };
            }
            Action::Fail { reason } => {
                let s = if reason.trim().is_empty() {
                    "The agent gave up."
                } else {
                    reason
                };
                return self.finish(now, OutcomeStatus::Failed, s);
            }
            _ => {}
        }
        if action.is_ui() && !matches!(action, Action::Wait { .. }) {
            self.alert_before &= self.alert_open();
        }
        if let Some(stop) = self.round_check(now, &action, source) {
            return stop;
        }
        // Sixteenth review (Rule T): a replayed typing's recorded text enters this task's
        // history: what the model reads next includes it. The words of this very request
        // bring nothing from an earlier task (a routine types no others; a stored one that
        // was tampered with might).
        if source == Source::Replay && self.types_foreign_text(&action) {
            self.exposed.insert(FlowContext::Memory);
        }
        self.last_try = None;
        // The owner's question counts too: a model that keeps asking the same thing on the same
        // screen had the owner answer it once per step, 40 times, until the budget ended it.
        if action.is_ui() || matches!(action, Action::Look | Action::AskUser { .. }) {
            let key = (self.place_for(&action), asked);
            self.last_try = Some(key.clone());
            let tries = self.tries.entry(key).or_default();
            tries.times = tries.times.saturating_add(1);
            let tries = *tries;
            // What works and leads back here is a circle; what does nothing is a dead end.
            let circle = tries.worked;
            let waiting = matches!(action, Action::Wait { .. });
            if tries.times >= self.stuck_after(&action, tries) {
                if self.stuck_hinted {
                    let summary = if circle && !waiting {
                        "Stuck: the same steps kept leading back to the same screen."
                    } else {
                        "Stuck: the same action kept being chosen on an unchanged screen."
                    };
                    return self.finish(now, OutcomeStatus::Failed, summary);
                }
                self.stuck_hinted = true;
                let described = describe(&action, &self.current.safe);
                self.no_use(&action, format!("{described} -> {}", prompt::RESULT_STUCK));
                self.history
                    .push(described, prompt::RESULT_STUCK, source == Source::Replay);
                self.notes.push(
                    if waiting {
                        prompt::STUCK_WAIT_HINT
                    } else if circle {
                        prompt::STUCK_CIRCLE_HINT
                    } else {
                        prompt::STUCK_HINT
                    }
                    .to_owned(),
                );
                self.budget.record_failure();
                self.recorder.step_refused();
                self.log_step(&action, false);
                if source == Source::Replay {
                    self.diverge("a saved step repeated");
                }
                return self.decide(now);
            }
        }
        // The same text once more, without Return, after a Return that was not carried out, or
        // while the field holds exactly this text: typing it would double it. (A small model
        // that did not notice that a text arrived typed "NadiaNadia", then a third time.)
        if source == Source::Model
            && !matches!(action, Action::Type { submit: true, .. })
            && (self.typed_already(&action).is_some_and(|f| f.unsent)
                || holds_exactly(&self.current.screen, &action))
        {
            let described = describe(&action, &self.current.safe);
            self.history
                .push(described, prompt::RESULT_ALREADY_TYPED, false);
            self.log_step(&action, true);
            return self.decide(now);
        }
        let prepared = self.prepare(&action, source);
        self.dispatch(now, &action, source, prepared)
    }

    /// The time `action` is chosen on one screen, tried there as `tries` says, that counts as
    /// stuck.
    fn stuck_after(&self, action: &Action, tries: Tries) -> u32 {
        if matches!(action, Action::Wait { .. }) {
            STUCK_WAIT_REPEATS
        } else if tries.worked {
            // "Blink the light five times" comes back here five times.
            let asked = u32::try_from(self.asked_times).unwrap_or(0);
            STUCK_REPEATS.max(asked.saturating_add(1))
        } else {
            STUCK_REPEATS
        }
    }

    /// Whether `action` would be refused as one that was chosen too often on this screen.
    fn is_repeated(&self, action: &Action) -> bool {
        let place = self.place_for(action);
        let mut here = self.tries.range((place, String::new())..);
        if here.next().is_none_or(|((at, _), _)| *at != place) {
            return false;
        }
        let asked = serde_json::to_string(action).unwrap_or_default();
        let tries = self.tries.get(&(place, asked));
        tries.is_some_and(|t| t.times.saturating_add(1) >= self.stuck_after(action, *t))
    }

    /// Carries out what `prepare` decided for `action`.
    fn dispatch(
        &mut self,
        now: u64,
        action: &Action,
        source: Source,
        prepared: Result<Prepared, Reject>,
    ) -> Out {
        match prepared {
            Ok(Prepared::Execute(pending)) => self.execute(now, pending),
            Ok(Prepared::Confirm(pending, request)) => {
                if source == Source::Model {
                    if let Some(told) = self.undoes_own_work(action) {
                        return self.tell_once(now, action, &told);
                    }
                }
                self.ask_confirm(now, pending, request, None, None)
            }
            Ok(Prepared::FirstUse {
                pending,
                first,
                request,
                then,
            }) => {
                let flow_only = pending.flow.as_ref().is_some_and(|f| f.only);
                // Sixteenth review (Rule T): the flow question (with the risk it merges) is
                // asked before the first use.
                if let (Some(risk), true) = (then.clone(), pending.flow.is_some()) {
                    return self.ask_confirm_then(now, pending, risk, None, Some(request), first);
                }
                if let Some(next) = then
                    .as_ref()
                    .filter(|n| !flow_only && self.declined.contains(&n.category))
                {
                    let summary = format!(
                        "Blocked: the owner already declined a {} action.",
                        category_name(next.category)
                    );
                    return self.finish(now, OutcomeStatus::Blocked, &summary);
                }
                self.ask_confirm(now, pending, request, first, then)
            }
            Ok(Prepared::Ask {
                question,
                described,
            }) => {
                if source == Source::Model {
                    if let Some(told) = self.is_no_question(action) {
                        return self.tell_once(now, action, told);
                    }
                }
                self.left_app = self.app_in_use();
                if let Some(step) = self.chosen_step(action).filter(|_| source == Source::Model) {
                    let before = self.current.safe.clone();
                    self.next_round(step, &described, before, action);
                }
                let place = match action {
                    Action::AskUser { .. } => self.question_place(),
                    // Jarvis's own ("Which app do you mean?").
                    _ => None,
                };
                let shown = asked_in(place.as_deref(), &question);
                self.state = State::AwaitingAnswer {
                    question,
                    described,
                    place,
                };
                Out::ask_user(shown)
            }
            Ok(Prepared::Look) => self.look_now(now, action),
            Ok(Prepared::Secret { element }) => self.enter_secret(now, element, action, source),
            Ok(Prepared::Owner(step)) => self.leave_to_owner(now, &step),
            Err(Reject::AppDenied(msg)) => {
                self.guarded = true;
                self.refuse_app(now, action, source, &msg, prompt::DENIED_APP)
            }
            // Other apps are still open: nothing to give up for.
            Err(Reject::OutOfReach(msg)) => self.refuse_app(now, action, source, &msg, ""),
            Err(Reject::Failed(msg)) => {
                let result = format!("failed: {}", clean(&msg, 200));
                self.reject(now, action, source, &result)
            }
            Err(Reject::NotDone(msg)) => self.reject(now, action, source, &clean(&msg, 240)),
            Err(Reject::Blocked(msg)) => {
                self.log_step(action, false);
                if source == Source::Replay {
                    self.diverge("a saved step needs an app the owner declined");
                }
                self.private_end = self.guarded;
                let summary = format!("Blocked: {msg}.");
                self.finish(now, OutcomeStatus::Blocked, &summary)
            }
        }
    }

    /// An action in an app it may not act in (`msg`: why, for the owner too; `advice`: what
    /// only the model is told). The second one ends the task.
    fn refuse_app(
        &mut self,
        now: u64,
        action: &Action,
        source: Source,
        msg: &str,
        advice: &str,
    ) -> Out {
        self.app_denials = self.app_denials.saturating_add(1);
        if self.app_denials >= MAX_APP_DENIALS {
            self.private_end = self.guarded;
            return self.finish(now, OutcomeStatus::Blocked, &format!("Blocked: {msg}."));
        }
        let result = format!("failed: {}", clean(&format!("not allowed: {msg}"), 200));
        let described = describe(action, &self.current.safe);
        self.rejected(now, action, described, source, &result, advice)
    }

    /// Whether an alert or the sheet of a question is open (the list then shows nothing else).
    /// iOS asks "Delete Contact?" in a sheet with a name; share sheets, pickers and pages that
    /// come up as a sheet have none.
    fn alert_open(&self) -> bool {
        self.current
            .nodes
            .iter()
            .any(|n| n.role == Role::Alert || (n.role == Role::Sheet && n.label.is_some()))
    }

    /// What to say to a `done` while an alert is open that a step of this task brought up: the
    /// step is probably not finished ("Delete Note?"). Once in a task; the next `done` counts.
    fn unfinished_alert(&mut self) -> Option<String> {
        // A notice with nothing but OK asks nothing, and a question of iOS itself ("Allow
        // notifications?") is the owner's to answer.
        let buttons = |e: &&Element| e.role == Role::Button && e.enabled;
        let asks = self.here != FlowContext::SystemAlert
            && self.current.safe.elements.iter().filter(buttons).count() > 1;
        if self.alert_told || self.alert_before || !asks || !self.alert_open() {
            return None;
        }
        self.alert_told = true;
        let title = self
            .current
            .safe
            .elements
            .iter()
            .find(|e| e.role == Role::StaticText && !e.label.trim().is_empty())
            .map(|e| clean(&e.label, 60));
        Some(prompt::alert_open(title.as_deref()))
    }

    /// A model-chosen `look` that may be taken (no flow question, or its question approved):
    /// a screenshot when the model can see, else the model is told it cannot.
    fn look_now(&mut self, now: u64, action: &Action) -> Out {
        let described = describe(action, &self.current.safe);
        if self.config.model.supports_vision {
            // Twenty-fourth review (R24): through the choke point (Rule T let it through, so
            // it is not refused; if it were, the model is told it was not taken).
            match self.look_chosen(Chosen::ModelLook, ObservePurpose::Vision, true) {
                Some(out) => {
                    self.history.push(described, prompt::RESULT_LOOKED, false);
                    self.vision_hash = Some(self.current.hash);
                    out
                }
                None => {
                    self.history
                        .push(described, prompt::RESULT_NOT_LOOKED, false);
                    self.decide_with(now, false)
                }
            }
        } else {
            self.history
                .push(described, prompt::RESULT_NO_VISION, false);
            self.decide(now)
        }
    }

    /// Emits `Effect::Confirm(request)`, or finishes `Blocked` when the owner already
    /// declined this risk category in this session.
    fn ask_confirm(
        &mut self,
        now: u64,
        pending: Pending,
        request: ConfirmRequest,
        approves: Option<FirstUse>,
        then: Option<ConfirmRequest>,
    ) -> Out {
        self.ask_confirm_then(now, pending, request, approves, then, None)
    }

    /// [`Self::ask_confirm`] with what `then` approves (a first use asked after the flow
    /// question, Rule T).
    fn ask_confirm_then(
        &mut self,
        now: u64,
        pending: Pending,
        request: ConfirmRequest,
        approves: Option<FirstUse>,
        then: Option<ConfirmRequest>,
        then_approves: Option<FirstUse>,
    ) -> Out {
        // A question asked for the flow alone is not a risk category the owner declined.
        let flow_only = approves.is_none() && pending.flow.as_ref().is_some_and(|f| f.only);
        if approves.is_none() && !flow_only && self.declined.contains(&request.category) {
            let summary = format!(
                "Blocked: the owner already declined a {} action.",
                category_name(request.category)
            );
            return self.finish(now, OutcomeStatus::Blocked, &summary);
        }
        self.left_app = self.app_in_use();
        self.state = State::AwaitingConfirm {
            pending: Box::new(pending),
            request: request.clone(),
            approves,
            then,
            then_approves,
        };
        Out::confirm(request)
    }

    /// Whether the owner approved `first` (in memory or in this session), or it is acting in
    /// the agent's own app.
    ///
    /// SEC-15: a tool the owner approved in an earlier task is approved for their own tasks
    /// only. A call of it need not hold a word that would show whose request it is (a Shortcut
    /// without text), so in a task the microphone heard or a device sent, and in a step of a
    /// workflow whose phrase it heard, nothing else would ask. The yes given in such a task covers
    /// it (`task_uses`).
    fn use_approved(&self, first: &FirstUse) -> bool {
        // Front app: no approval ever covers an app the runner cannot identify, nor a site
        // Jarvis cannot read.
        if !first.can_be_kept() {
            return false;
        }
        let remembered = match first {
            FirstUse::App(app) => self.memory.is_app_approved(app) || self.is_agent_app(app),
            FirstUse::Site(host) => self.memory.is_site_approved(host),
            FirstUse::Tool(name) => {
                self.task.is_owners_request() && self.memory.is_tool_approved(name)
            }
            FirstUse::UnreadableSite => false,
        };
        remembered || self.approved_uses.contains(first) || self.task_uses.contains(first)
    }

    /// Whether `app` is one of the agent's own bundles (`SessionConfig::agent_bundle_ids`,
    /// built by the shell from its own bundle id as the OS reports it). Twenty-fifth review:
    /// an exact, case-sensitive match with one listed id — no prefix, suffix or wildcard
    /// rule, so `dev.jarvis.app.evil` is not Jarvis's even when `dev.jarvis.app` is (the
    /// App Store makes ids unique, not their prefixes). An empty list (or an empty entry)
    /// makes no app Jarvis's own.
    fn is_agent_app(&self, app: &str) -> bool {
        self.config
            .agent_bundle_ids
            .iter()
            .any(|own| !own.is_empty() && own == app && !is_unidentified_app(app))
    }

    /// Whether the owner declined first-use approval for `app` in this session (bundle ids
    /// compared ignoring ASCII case and surrounding whitespace).
    fn app_declined(&self, app: &str) -> bool {
        let app = app.trim();
        self.declined_uses
            .iter()
            .any(|d| matches!(d, FirstUse::App(d) if d.trim().eq_ignore_ascii_case(app)))
    }

    /// Why `action` is off limits because the owner declined the first use of what it opens
    /// or calls in this session (a site, a tool, the app a link opens); `None` when it is not.
    /// An app the action acts in is checked where that app is known.
    fn use_declined(&self, action: &Action, tool: Option<&ToolSpec>) -> Option<String> {
        if let Action::OpenUrl { url } = action {
            if let Some(app) = link_app(url).filter(|a| self.app_declined(a)) {
                return Some(self.declined_message(app));
            }
        }
        let first = first_use(&self.config.policy, action, &self.current.screen, tool)?;
        if !self.declined_uses.contains(&first) {
            return None;
        }
        match first {
            FirstUse::Site(host) => Some(format!(
                "the owner did not let Jarvis open links to {}",
                clean(&host, 60)
            )),
            FirstUse::UnreadableSite => Some(
                "the owner did not let Jarvis open a link whose site it cannot read".to_owned(),
            ),
            FirstUse::Tool(name) => Some(format!(
                "the owner did not let Jarvis use the tool {}",
                clean(&name, 60)
            )),
            FirstUse::App(_) => None,
        }
    }

    /// The display name of `bundle_id`: the screen's, when it is in front, else from
    /// `known_apps`.
    fn app_name(&self, bundle_id: &str) -> Option<String> {
        if self.current.screen.app_bundle_id == bundle_id {
            if let Some(n) = &self.current.screen.app_name {
                return Some(n.clone());
            }
        }
        self.apps
            .iter()
            .find(|a| a.bundle_id == bundle_id)
            .map(|a| a.name.clone())
            .or_else(|| self.catalog_name(bundle_id))
    }

    /// The "declined" message for `app`.
    fn declined_message(&self, app: &str) -> String {
        let name = self.app_name(app).unwrap_or_else(|| app.to_owned());
        format!("the owner did not let Jarvis act in {}", clean(&name, 60))
    }

    /// A refused action: tell the model (`result`, the cleaned result line), count a
    /// failure, decide again on the same screen.
    fn reject(&mut self, now: u64, action: &Action, source: Source, result: &str) -> Out {
        let described = describe(action, &self.current.safe);
        self.rejected(now, action, described, source, result, "")
    }

    /// [`Self::reject`] with the action already put into words. `advice`: what only the model
    /// is told; the result alone can end up in the closing words the owner reads.
    fn rejected(
        &mut self,
        now: u64,
        action: &Action,
        described: String,
        source: Source,
        result: &str,
        advice: &str,
    ) -> Out {
        self.dead_ends.refused();
        self.no_use(action, format!("{described} -> {}", clean(result, 120)));
        self.history.push(
            described,
            format!("{result}{advice}"),
            source == Source::Replay,
        );
        self.budget.record_failure();
        self.recorder.step_refused();
        self.log_step(action, false);
        if source == Source::Replay {
            self.diverge("a saved step is not possible here");
        }
        self.decide(now)
    }

    /// Normalises, validates and gates an action. Nothing reaches the shell without passing
    /// `jarvis_safety::evaluate` here.
    fn prepare(&self, action: &Action, source: Source) -> Result<Prepared, Reject> {
        let screen = &self.current.screen;
        let policy = &self.config.policy;
        // 0. Nothing happens inside an app the owner declined in this session, not even
        //    reading it closer.
        if uses_foreground_app(action) && self.app_declined(&screen.app_bundle_id) {
            return Err(Reject::Blocked(
                self.declined_message(&screen.app_bundle_id),
            ));
        }
        // Sixteenth review: Jarvis's own app, when this run does not drive it, is shown to
        // the model as a stub; nothing there is acted on (or looked at).
        if uses_foreground_app(action) && self.withheld.is_some() {
            return Err(Reject::NotDone(prompt::RESULT_OWN_APP.to_owned()));
        }
        // Probe run 134 (fix 2): an element whose position on screen is not known (inside
        // another process's remote container: the share sheet's rows report frames local to
        // it) is never touched by coordinates computed from its frame. The same cue puts the
        // marker on its line (`jarvis_observe::UNPLACED_MARKER`).
        if let Some(i) = jarvis_safety::unplaced_target(action, screen) {
            return Err(Reject::NotDone(format!(
                "not done: Jarvis does not know where element {i} is on the screen (it is \
                 drawn by another process, such as the share sheet, whose positions the \
                 tree does not give), so it cannot be tapped, pressed, typed into or dragged"
            )));
        }
        // 1. Normalise: resolve app names, check tool calls, gate tap_point on vision.
        let mut tool: Option<&ToolSpec> = None;
        let normalized = match action {
            Action::OpenApp { app } => match resolve_app(app, &self.apps, &self.config.catalog) {
                // Front app: the runner's name for an app it cannot identify is no app.
                AppTarget::Bundle(bundle_id) if is_unidentified_app(&bundle_id) => {
                    return Err(Reject::NotDone(format!(
                        "not done: {} is not an app (it is how Jarvis marks {UNIDENTIFIED_APP} \
                         in front), so it cannot be opened",
                        clean(&bundle_id, 80)
                    )));
                }
                AppTarget::Bundle(bundle_id) => {
                    if check_app(policy, &bundle_id).is_denied()
                        || check_app_name(policy, &self.apps, app).is_denied()
                    {
                        return Err(Reject::AppDenied(format!(
                            "{} is on the deny list",
                            clean(&bundle_id, 80)
                        )));
                    }
                    if self.app_declined(&bundle_id) {
                        return Err(Reject::Blocked(self.declined_message(&bundle_id)));
                    }
                    Action::OpenApp { app: bundle_id }
                }
                // Several apps fit: never a guess. The owner is asked, and the answer is in
                // the history for the next decision.
                AppTarget::Ambiguous(found) => {
                    if check_app_name(policy, &self.apps, app).is_denied() {
                        return Err(Reject::AppDenied(format!(
                            "{} is on the deny list",
                            clean(app, 80)
                        )));
                    }
                    let allowed: Vec<String> = found
                        .iter()
                        .filter(|(id, _)| !check_app(policy, id).is_denied())
                        .take(MAX_APPS_ASKED)
                        .map(|(_, name)| clean(name, 30))
                        .collect();
                    let Some((last, rest)) = allowed.split_last() else {
                        return Err(Reject::AppDenied(format!(
                            "{} is on the deny list",
                            clean(app, 80)
                        )));
                    };
                    let choice = if rest.is_empty() {
                        last.clone()
                    } else {
                        format!("{} or {last}", rest.join(", "))
                    };
                    return Ok(Prepared::Ask {
                        question: format!("Which app do you mean: {choice}?"),
                        described: describe(action, &self.current.safe),
                    });
                }
                AppTarget::Unknown => {
                    if check_app_name(policy, &self.apps, app).is_denied() {
                        return Err(Reject::AppDenied(format!(
                            "{} is on the deny list",
                            clean(app, 80)
                        )));
                    }
                    return Err(Reject::Failed(self.unknown_app_message(app)));
                }
            },
            Action::CallTool { name, args } => match check_call(&self.config.tools, name, args) {
                Ok((spec, args)) => {
                    if let Some(app) = &spec.app {
                        if self.app_declined(app) {
                            return Err(Reject::Blocked(self.declined_message(app)));
                        }
                        if check_app(policy, app).is_denied() {
                            return Err(Reject::AppDenied(format!(
                                "tool {} acts on {}, which is on the deny list",
                                clean(&spec.name, 40),
                                clean(app, 80)
                            )));
                        }
                    }
                    tool = Some(spec);
                    Action::CallTool {
                        name: spec.name.clone(),
                        args,
                    }
                }
                Err(e) => {
                    let names: Vec<String> = self
                        .offered_tools()
                        .into_iter()
                        .map(|t| clean(&t.name, 40))
                        .collect();
                    return Err(Reject::Failed(format!(
                        "{e}; tools: {}",
                        if names.is_empty() {
                            "none".to_owned()
                        } else {
                            names.join(", ")
                        }
                    )));
                }
            },
            Action::TapPoint { .. } if !(self.last_request_vision && source == Source::Model) => {
                return Err(Reject::Failed(
                    "tap_point needs a screenshot; use the element numbers or look first"
                        .to_owned(),
                ));
            }
            // `type` without an element goes into the focused field: only a listed one
            // (sixth review), never whatever happens to have focus.
            Action::Type { element: None, .. }
                if !screen
                    .elements
                    .iter()
                    .any(|e| e.focused && e.role.is_text_input()) =>
            {
                return Err(Reject::Failed(prompt::RESULT_NO_FOCUSED_FIELD.to_owned()));
            }
            other => other.clone(),
        };
        // A `type … submit` is two gated parts (sixth review): the typing, gated here as a
        // plain `type`, and Return, gated after the typed text checks out on the screen as
        // it is then (`gate_return`). Fifteenth review (R1): text that is not the owner's
        // asks before it is typed, in one question that also says what Return does (the
        // gate keeps `submit`; only the typing is planned), and its approval covers that
        // Return.
        let alone = self.return_alone(&normalized);
        let (gate, stage) = match &normalized {
            // Only its Return is left: the text is empty, or is in the field already.
            Action::Type {
                text, submit: true, ..
            } if alone.is_some() => {
                if is_launcher(&screen.app_bundle_id) {
                    return Err(Reject::NotDone(prompt::RESULT_NO_BLIND_LAUNCH.to_owned()));
                }
                match alone {
                    Some(field) if field.focused => (
                        Action::Type {
                            element: Some(field.index),
                            text: text.clone(),
                            submit: true,
                        },
                        Stage::Return,
                    ),
                    // The focusing tap first; Return is gated on the screen after it.
                    field => (
                        Action::Tap {
                            element: field.map_or(0, |f| f.index),
                        },
                        Stage::Typing,
                    ),
                }
            }
            Action::Type {
                element,
                text,
                submit: true,
            } => (
                Action::Type {
                    element: *element,
                    text: text.clone(),
                    submit: !self.egress_is_owners(&normalized),
                },
                Stage::Typing,
            ),
            other => (other.clone(), Stage::Whole),
        };
        // 1a. A tap on the home screen launches what it hits: the icon gets the checks
        //     `open_app` gets, before the tap is sent (see `home_launch`).
        // Fifteenth review (R4b): a control inside an alert, a SpringBoard sheet or a
        // notification banner is never a home-screen launch: the gate asks it as what it is.
        // Twenty-sixth review (L1): an item of a menu on the Home Screen (an icon's quick
        // actions) launches the app whose icon was long-pressed, with an action the model
        // chose, whatever the item's label says and whatever holds the menu (a sheet
        // included): it is never resolved as a launch of the app its label names, nor as
        // an input into the Home Screen only — an undecidable destination. (On the Home
        // Screen as the model sees it, `home_view`, a menu outside an alert or sheet is
        // stubbed: its items are unlabelled and disabled, so only a `tap_point` reaches
        // one, which is undecidable too.)
        let home = if is_springboard(&screen.app_bundle_id) {
            let tree = self.tree();
            // Probe run 134: the real icon menu's items are plain buttons in the cells of
            // a collection view (no `MenuItem`): `home_menu_row`.
            if handoff_control(&gate, screen, Some(&tree))
                || jarvis_safety::home_menu_row(&gate, screen, Some(&tree))
            {
                Some(match home_launch(&gate, screen, &self.apps) {
                    Some(HomeLaunch::App { label, widget, .. }) => {
                        HomeLaunch::Unknown { label, widget }
                    }
                    Some(h) => h,
                    // An item labelled like SpringBoard's own UI ("Search") still launches.
                    None => HomeLaunch::Unknown {
                        label: action_target(&gate, screen)
                            .map(|e| e.label.clone())
                            .unwrap_or_default(),
                        widget: false,
                    },
                })
            } else if in_alert(&gate, screen, Some(&tree)) {
                None
            } else {
                home_launch(&gate, screen, &self.apps)
            }
        } else if is_spotlight(&screen.app_bundle_id) {
            // Top layer (probe runs 134 and 135): Spotlight is its own process; its rows are
            // decided by the OS's identifiers (`spotlight_launch`), never by their labels.
            let tree = self.tree();
            if in_alert(&gate, screen, Some(&tree)) {
                None
            } else {
                spotlight_launch(&gate, screen, Some(&tree), &self.apps)
            }
        } else {
            None
        };
        match &home {
            Some(HomeLaunch::App {
                bundle_id,
                label,
                widget,
            }) => {
                // The known app's bundle id, or the label as an app result, icon or widget
                // of a denied app (not merely a label that mentions one).
                if check_app(policy, bundle_id).is_denied() || self.names_denied_app(label, *widget)
                {
                    return Err(Reject::AppDenied(denied_launch_message(label)));
                }
                if self.app_declined(bundle_id) {
                    return Err(Reject::Blocked(self.declined_message(bundle_id)));
                }
            }
            Some(HomeLaunch::Unknown { label, widget })
                if self.names_denied_app(label, *widget) =>
            {
                return Err(Reject::AppDenied(denied_launch_message(label)));
            }
            Some(HomeLaunch::Unresolved { keyboard, .. }) => {
                // Launch-by-Return (or by a tap Jarvis cannot name): not while a denied app
                // is among the results. A result on the list is not a deny strike.
                if let Some(name) = self.denied_search_result() {
                    let how = if *keyboard {
                        "a tap on the keyboard (its Return key opens the top search result)"
                    } else {
                        "a tap on no listed element"
                    };
                    return Err(Reject::Failed(format!(
                        "not done: {how} could open {name}, which is on the deny list and among the results"
                    )));
                }
            }
            Some(HomeLaunch::Unknown { .. } | HomeLaunch::Search { .. }) | None => {}
        }
        // Twenty-sixth review (L1): a long press on a known app's icon opens SpringBoard's
        // icon menu and puts nothing into the app, so it is resolved above only for the deny
        // and decline checks (its menu offers the app's quick actions). It is no launch: no
        // launch exemption, and its input goes to the Home Screen like any other long press
        // there. A tap on a quick action is the launch (see above). A long press on
        // something Jarvis cannot name keeps its undecidable destination (and its question).
        let home = home.filter(|h| launches(&gate) || !matches!(h, HomeLaunch::App { .. }));
        // 1a'. A site, a tool or a link's app the owner declined in this session.
        if let Some(why) = self.use_declined(&normalized, tool) {
            return Err(Reject::Blocked(why));
        }
        // 1b. Skill confinement: a skill with `confine_to_apps` keeps the session in its
        //     apps. It only narrows; every check below still applies.
        if let Verdict::Deny(reason) =
            check_confinement(self.config.skill.as_ref(), &normalized, screen, tool)
        {
            return Err(Reject::OutOfReach(reason));
        }
        // 1c. Signing in (the `signin` module): text for a field Jarvis does not type into, a
        //     choice that is the owner's, a control whose sheet they closed.
        if let Some(step) = self.sign_in_step(&normalized)? {
            return Ok(step);
        }
        // 2. Substitute profile placeholders into what will actually be typed.
        let executed = match &gate {
            Action::Type {
                element,
                text,
                submit,
            } => match substitute(text, &self.memory.profile) {
                Ok(t) => Action::Type {
                    element: *element,
                    text: t,
                    submit: *submit,
                },
                Err(e) => return Err(Reject::Failed(e.to_string())),
            },
            other => other.clone(),
        };
        // 2a. Typing on the home screen searches (Spotlight), and Spotlight opens its top
        //     hit on Return: text that *is* a denied app's name (or the name and "app") is
        //     refused before it is typed (see `search_names_denied_app`); anything else is
        //     typed, and its Return waits for the results check (`on_settle`).
        if let Action::Type { text, .. } = &executed {
            if is_launcher(&screen.app_bundle_id)
                && search_names_denied_app(policy, &self.apps, text).is_some()
            {
                return Err(Reject::AppDenied(format!(
                    "searching {} for \"{}\" would open {}, which is on the deny list",
                    launcher_name(&screen.app_bundle_id),
                    clean(text, 60),
                    clean(text.trim(), 60)
                )));
            }
        }
        // 3. Safety: validation, deny list, risk classification, confirmation gate. A screen
        //    read from runner text is unverified: every state-changing runner action on it
        //    is at least `Unverified` (asks), with a warning in its summary.
        let mut decision = self.gate_decision(&executed, &gate, tool);
        if let Decision::Deny(reason) = &decision {
            let field = |e: &Element| e.role.is_text_input() && e.enabled;
            let advice = match &executed {
                Action::Type { .. } if reason.contains(NOT_TEXT_INPUT) => {
                    if screen.elements.iter().any(field) {
                        prompt::FIELD_IS_LISTED
                    } else {
                        prompt::TAP_FOR_A_FIELD
                    }
                }
                _ => "",
            };
            // A greyed-out button: what it waits for, if the page shows it.
            let missing = executed
                .element()
                .and_then(|i| self.with_form(|form| form.button_waits_for(i)))
                .map_or_else(String::new, |m| format!("; {m}"));
            return Err(Reject::Failed(format!(
                "not allowed: {reason}{advice}{missing}"
            )));
        }
        // The owner's yes to a sign-in covers the same suggestion in the same place for this
        // task, and the button that sends the form iOS then filled in; nothing else, and
        // nothing riskier.
        if matches!(&decision, Decision::Confirm(r) if self.covered_by_sign_in(&gate, r.category)) {
            decision = Decision::Allow;
        }
        let described = describe(&normalized, &self.current.safe);
        // 4. How to carry it out.
        let exec = match &executed {
            Action::AskUser { question } => {
                return Ok(Prepared::Ask {
                    question: clean(question, 300),
                    described,
                })
            }
            // Twenty-third review (R23): a look is gated under Rule T like any input (below);
            // it sends nothing to act, so its plan is empty.
            Action::Look => Exec::Runner(VecDeque::new()),
            Action::CallTool { name, args } => Exec::Tool(ToolCall {
                name: name.clone(),
                args: args.clone(),
            }),
            _ if stage == Stage::Return => {
                Exec::Runner(VecDeque::from([RunnerCommand::PressKey {
                    key: Key::Return,
                    expect: None,
                }]))
            }
            ui => {
                let tree = self.tree();
                let ui = typing_part(ui, stage);
                Exec::Runner(plan(&ui, screen, Some(&tree)).map_err(|e| match e {
                    PlanError::Covered(c) => Reject::NotDone(self.covered_message(c)),
                    PlanError::Point(e) => Reject::NotDone(self.point_message(action, e)),
                    // Mac run 161: a row whose swipe actions show is not swiped further; the
                    // model is told how to go on (tap the action, or the row to close it).
                    PlanError::Gesture(
                        g @ jarvis_safety::gestures::GestureError::RowActionsShowing,
                    ) => Reject::NotDone(format!("not done: {g}")),
                    other => Reject::Failed(other.to_string()),
                })?)
            }
        };
        let (exec, check, clear) = match exec {
            Exec::Runner(queue) => {
                let (queue, check, clear) = self.read_back(&executed, queue);
                (Exec::Runner(queue), check, clear)
            }
            tool => (tool, None, None),
        };
        let already_typed = matches!(&normalized, Action::Type { text, .. } if !text.is_empty());
        let mut pending = Pending {
            expect_change: should_change(&normalized, screen),
            action: normalized.clone(),
            before_target_source: self.target_source(&gate),
            gate: gate.clone(),
            stage,
            source,
            before: screen.clone(),
            around: self.current.around.clone(),
            before_safe: self.current.safe.clone(),
            bound: screen.clone(),
            bound_safe: self.current.safe.clone(),
            before_digest: self.current.digest,
            bound_raw: self.current.raw.clone(),
            position: self.current.position,
            described,
            exec,
            check,
            clear,
            only_return: alone.is_some(),
            note: match &normalized {
                _ if alone.is_some() && already_typed => Some(prompt::ALREADY_TYPED),
                Action::OpenUrl { .. } if self.typed_link && source == Source::Model => {
                    Some(prompt::TYPED_LINK_OPENED)
                }
                _ => None,
            },
            unseen: false,
            sends: alone
                .filter(|_| stage == Stage::Return)
                .map(|f| (f.fingerprint, self.exact_value(f).unwrap_or_default())),
            covers_return: None,
            flow: None,
            places: Vec::new(),
            settle_looked: false,
            asked: match &decision {
                Decision::Confirm(request) => Some(request.category),
                Decision::Allow | Decision::Deny(_) => None,
            },
            refuses: self.refuses_alert(&gate),
            unanswered: false,
            secret: self
                .sign_in_of(&gate)
                .map(|s| SecretStep::Fill(Box::new(s))),
            sheet: None,
        };
        // Sixteenth review (Rule T): an input into this context while something read
        // elsewhere in this task is not allowed into it asks (merged into the action's own
        // question when it has one). A home-screen tap that launches a known app is an app
        // choice, like `open_app` (not gated). A replayed step's input was fixed before this
        // task read anything (its slots are filled from the task's own words).
        // Seventeenth review: every model-chosen input goes through it — `open_app` and a
        // home-screen launch (into the app), `open_url` (into the link's site), `press_home`
        // (into every place it leaves) and every tool call included. A replayed step is
        // exempt only where it runs in the place it was recorded in.
        pending.places = self.flow_targets(&gate, tool, home.as_ref()).0;
        pending.flow = self.asked_flow(&gate, stage, tool, &decision, home.as_ref(), source)?;
        // Twenty-third review (R23): a look that needs no flow question is taken now; one
        // that does is asked first, and nothing is observed before the answer.
        if matches!(gate, Action::Look) && pending.flow.is_none() {
            return Ok(Prepared::Look);
        }
        let risk = match decision {
            Decision::Confirm(_) if pending.flow.as_ref().is_some_and(|f| f.only) => {
                pending.flow.as_ref().map(|f| {
                    let request = self.flow_request(&gate, stage, tool, f);
                    self.stamped(request, &gate, stage, &pending.exec)
                })
            }
            Decision::Confirm(request) => {
                // Describe the placeholder, never the substituted personal value, from the
                // profile-masked screen (see `risk_summary`).
                let mut request =
                    self.with_risk_question(request, &gate, stage, pending.flow.as_ref());
                request.phone_only |= pending.flow.is_some();
                Some(self.stamped(request, &gate, stage, &pending.exec))
            }
            Decision::Allow => pending.flow.as_ref().map(|f| {
                let request = self.flow_request(&gate, stage, tool, f);
                self.stamped(request, &gate, stage, &pending.exec)
            }),
            Decision::Deny(_) => None,
        };
        // Fifteenth review (R1): the one question about a typing and its Return (review pass
        // 41: a flow asked alone before it is not that question).
        let flow_first = pending.flow.as_ref().is_some_and(|f| f.only && f.partial);
        if let (Some(r), Action::Type { submit: true, .. }, Stage::Typing, false) =
            (&risk, &gate, stage, flow_first)
        {
            pending.covers_return = Some((r.category, r.phone_only, r.summary.clone()));
        }
        // 5. First-use approval of the app the action acts in (asked before the risk). A
        //    home-screen tap that may launch an app Jarvis cannot name asks a one-off
        //    approval naming what was tapped, never silently.
        let unknown_launch = match &home {
            Some(HomeLaunch::Unknown { label, .. }) => Some((quoted_text(label, 60), false)),
            Some(HomeLaunch::Search { text }) => Some((
                format!("the top search result for {}", quoted_text(text, 60)),
                false,
            )),
            // Never sent unasked, whatever the first-use setting.
            Some(HomeLaunch::Unresolved { x, y, keyboard }) => Some((
                if *keyboard {
                    format!(
                        "the top search result (a tap on the keyboard at {:.0}%, {:.0}%)",
                        x * 100.0,
                        y * 100.0
                    )
                } else {
                    format!(
                        "whatever is at {:.0}%, {:.0}% of the screen",
                        x * 100.0,
                        y * 100.0
                    )
                },
                true,
            )),
            Some(HomeLaunch::App { .. }) | None => None,
        };
        if let Some((what, _)) =
            unknown_launch.filter(|(_, always)| *always || policy.first_use_approval)
        {
            if policy.denies_category(RiskCategory::FirstUse) {
                return Err(Reject::OutOfReach(format!(
                    "{what} on {} is not a known app, and new apps are not allowed",
                    launcher_name(&screen.app_bundle_id)
                )));
            }
            let request = launch_request(&what, &screen.app_bundle_id);
            let request = self.stamped(request, &gate, stage, &pending.exec);
            return Ok(Prepared::FirstUse {
                pending,
                first: None,
                request,
                then: risk,
            });
        }
        if let Some(first) =
            first_use(policy, &executed, screen, tool).filter(|f| !self.use_approved(f))
        {
            if policy.denies_category(RiskCategory::FirstUse) {
                return Err(Reject::OutOfReach(match &first {
                    FirstUse::App(app) => {
                        format!("{} has not been approved for Jarvis", clean(app, 80))
                    }
                    FirstUse::Site(host) => format!(
                        "links to {} have not been approved for Jarvis",
                        clean(host, 80)
                    ),
                    FirstUse::UnreadableSite => {
                        "a link whose site Jarvis cannot read is not approved".to_owned()
                    }
                    FirstUse::Tool(name) => format!(
                        "the tool {} has not been approved for Jarvis",
                        clean(name, 60)
                    ),
                }));
            }
            // A link or a tool with no app that is asked about anyway (it was not in the
            // request, something was read, the owner wants every step asked): that question
            // names the site or the tool, so it is the first-use question too. Its approval
            // covers this action, as any such question's does, and nothing is kept.
            let covered = risk.is_some()
                && (first.asked_with_the_risk() || matches!(gate, Action::OpenUrl { .. }));
            if !covered {
                let request = match &first {
                    // Front app: an app the runner cannot identify is named so (its first use
                    // is never kept: `use_approved`, and the approval below).
                    FirstUse::App(app) => {
                        let name = if is_unidentified_app(app) {
                            Some(UNIDENTIFIED_APP.to_owned())
                        } else {
                            self.app_name(app)
                        };
                        first_use_request(app, name.as_deref())
                    }
                    other => first_use_question(&executed, other, tool, &self.foreign(&gate)),
                };
                let request = self.stamped(request, &gate, stage, &pending.exec);
                return Ok(Prepared::FirstUse {
                    pending,
                    first: Some(first),
                    request,
                    then: risk,
                });
            }
        }
        Ok(match risk {
            Some(request) => Prepared::Confirm(pending, request),
            None => Prepared::Execute(pending),
        })
    }

    /// Review pass 41: [`Self::flow_for`] as the question about `gate` (which the gate decided
    /// as `decision`) has room for it. The places a flow question names are what its approval
    /// allows, so they are never cut and never left out: when the question's other parts
    /// leave them no room, fewer are named (the next question names the rest), and when they
    /// do not fit beside the action's own question, the flow is asked alone first and the
    /// action after it. An input whose flow no question can name is not sent (the model is
    /// told; the task goes on).
    fn asked_flow(
        &self,
        gate: &Action,
        stage: Stage,
        tool: Option<&ToolSpec>,
        decision: &Decision,
        home: Option<&HomeLaunch>,
        source: Source,
    ) -> Result<Option<FlowAsk>, Reject> {
        let category = match decision {
            Decision::Confirm(r) => Some(r.category),
            _ => None,
        };
        for alone in [category.is_none(), true] {
            let mut tried = String::new();
            for room in FlowRoom::ALL {
                let Some(mut flow) = self.flow_for(gate, tool, alone, home, source, room)? else {
                    return Ok(None);
                };
                // Less room does not always make another note.
                if flow.note.text == tried {
                    continue;
                }
                tried.clone_from(&flow.note.text);
                // Asked before the action's own question: that one follows its approval.
                flow.partial |= alone && category.is_some();
                let rows = self.risk_question(
                    gate,
                    stage,
                    category.unwrap_or(RiskCategory::SendMessage),
                    Some(&flow),
                );
                let note = self.flow_row(gate, &flow.note);
                if names_the_flow(&rows, &note) && (alone || !leaves_out(&rows)) {
                    return Ok(Some(flow));
                }
            }
        }
        Err(Reject::NotDone(prompt::RESULT_FLOW_UNNAMED.to_owned()))
    }

    /// Sixteenth review (Rule T): the flow `gate` would make — the contexts read in this
    /// task (and, for a paste, what the clipboard may hold) that the owner has not allowed
    /// into the one its input goes to (the context in front; a tool's own context) — or
    /// `None`. `only`: nothing else asks about the action. A flow the owner already declined
    /// in this task is refused (`Blocked`): it blocks this flow only, never a category.
    /// `room`: how much of its question the note may take.
    fn flow_for(
        &self,
        gate: &Action,
        tool: Option<&ToolSpec>,
        only: bool,
        home: Option<&HomeLaunch>,
        source: Source,
        room: FlowRoom,
    ) -> Result<Option<FlowAsk>, Reject> {
        if !flow_checked(gate) {
            return Ok(None);
        }
        // REAL-7: the button of a system alert that only refuses passes nothing on. What was
        // read could reach whoever asked only through what they get, and they get nothing: it
        // is as if nobody had answered. So it is not asked about, nor refused after the owner
        // said no to this flow or to the alert's other button. Every other input into the
        // alert keeps the rules below.
        if self.refuses_alert(gate) {
            return Ok(None);
        }
        let (mut own, self_source) = self.flow_targets(gate, tool, home);
        if self.replay_exempt(source, &own) {
            return Ok(None);
        }
        // Twenty-fourth review (F4): the Home Screen is the OS; a step it only sees (a wait,
        // a look or `press_home` there) is no input into it. A scroll or a full input into
        // it keeps its rules. Twenty-sixth review (L2): the same holds for Jarvis's own app
        // (no party, [`Self::observes`]): a wait in it, or `press_home` leaving it, names it
        // as no destination.
        if InputKind::of(gate, &self.current.screen) == InputKind::Observe {
            own.retain(|p| self.observes(p));
        }
        let pasting = insert_control(gate, &self.current.screen, Some(&self.tree())).is_some();
        // Twentieth review (R20-A): a scroll is allowed by a scroll grant too; any other
        // input only by a full one. Twenty-first review (R21-A): the kind is decided on the
        // screen the action will act on (the one `prepare` and `gate_return` gate on) by
        // the one function that also decides what an approval keeps (below): a scroll that
        // names a control, starts on one or crosses one that reacts is a full input.
        // Review of round 3 (M3): a sideways scroll across a list row is a full input.
        let kind = InputKind::of_in(gate, &self.current.screen, Some(&self.tree()));
        // A launch from the home screen of a known installed app (an icon or an app result
        // the core resolves to a known app): the home screen's own content is not counted as
        // a source for the app it opens; a banner or an alert read there is, at the first
        // input into that app (asked there). Eighteenth review (E6): only then — a row that
        // is a website or a search, a search's top hit, an icon Jarvis cannot name or a tap
        // it cannot resolve keeps every place read, the home screen included.
        let launch = matches!(home, Some(HomeLaunch::App { .. }));
        // Twenty-third review (R23): every model-chosen step is seen by every place on the
        // screen when it is decided, so it is an observe-kind input into each place there
        // that is not one of its own destinations (a wait, a look and `press_home` have every
        // place on the screen as their own destinations, of the observe kind). Jarvis's own
        // app (the agent's bundle id, an OS fact the shell passes) is no party.
        let observers: Vec<FlowContext> = if kind == InputKind::Observe {
            Vec::new()
        } else {
            self.places
                .observers(&own)
                .into_iter()
                .filter(|p| self.observes(p))
                .collect()
        };
        // Per destination, its kind and the sources not yet allowed into it at that kind —
        // less the pairs the owner allowed for this action only (no approval is kept for
        // them beyond it).
        let unallowed = |t: &FlowContext, k: InputKind, own_dest: bool| {
            let mut s = if own_dest {
                self.confine
                    .unallowed_kind(std::slice::from_ref(t), pasting, self_source, k)
            } else {
                self.confine
                    .unallowed_kind(std::slice::from_ref(t), false, false, k)
            };
            if launch && own_dest {
                s.retain(|c| *c != self.here);
            }
            s.retain(|c| !self.action_allowed.iter().any(|(d, a)| d == t && a == c));
            s
        };
        let per: Vec<Dest> = own
            .iter()
            .map(|t| Dest {
                place: t.clone(),
                kind,
                own: true,
                sources: unallowed(t, kind, true),
            })
            .chain(observers.iter().map(|t| Dest {
                place: t.clone(),
                kind: InputKind::Observe,
                own: false,
                sources: unallowed(t, InputKind::Observe, false),
            }))
            .collect();
        // REAL-7: an app that is opened, from the home screen or by name, is not asked about
        // because of a system alert alone. The alert is the launcher's too, and was covered by
        // the rule above until it became a place of its own (so that a question names it). The
        // app learns that it was opened, and nothing of what the alert said, as long as nothing
        // of it can have gone on before ([`Self::passes_an_alert_on`]: another button of it was
        // pressed, or something was typed since). It stays a source for every input into the
        // app, the first tap there included: an alert can show a code. With another source the
        // question comes in any case, and names the alert as well.
        let opens = launch || matches!(gate, Action::OpenApp { .. });
        let alert_alone = |d: &Dest| d.sources.iter().all(|c| *c == FlowContext::SystemAlert);
        if opens && !self.alert_used && per.iter().all(alert_alone) {
            return Ok(None);
        }
        let recent = |v: &mut Vec<FlowContext>| {
            v.sort_by(|a, b| {
                self.confine
                    .recency(b)
                    .cmp(&self.confine.recency(a))
                    .then(a.cmp(b))
            });
        };
        let union = |per: &[&Dest]| {
            let mut out: Vec<FlowContext> = Vec::new();
            for d in per {
                for c in &d.sources {
                    if !out.contains(c) {
                        out.push(c.clone());
                    }
                }
            }
            out
        };
        // The destinations that receive an unallowed source first (named first when not all
        // fit) — the action's own, then those that only see it — then, when the action has
        // several own destinations, those of them that receive none (named as before); a
        // place that needs no approval is otherwise not named.
        let mut order: Vec<&Dest> = per.iter().filter(|d| !d.sources.is_empty()).collect();
        order.extend(
            per.iter()
                .filter(|d| d.sources.is_empty() && d.own && own.len() > 1),
        );
        let mut sources = union(&order);
        if sources.is_empty() {
            return Ok(None);
        }
        recent(&mut sources);
        let targets: Vec<FlowContext> = per.iter().map(|d| d.place.clone()).collect();
        if self.confine.is_declined_into(&targets, &sources) {
            let target = targets
                .first()
                .map_or_else(|| "here".to_owned(), |t| self.flow_name(t));
            return Err(Reject::Blocked(format!(
                "the owner did not allow what Jarvis read in {} to reach {target}",
                self.flow_names_read(&sources).join(", "),
            )));
        }
        // Seventeenth review: the question names every place its approval allows, most
        // recently read first; what does not fit is asked next. Twentieth review (R20-A,
        // rule 5): with more than one destination it names them too, instead of "here", as
        // many as fit; the sources it names are those not allowed into a named destination
        // (so every approval allows a pair that was not allowed: no question repeats).
        // Twenty-first review (F2a): the question is partial by its destinations only when a
        // destination it does not name still receives an unallowed source (`order` puts
        // those first, so the unnamed ones with nothing unallowed need no second question).
        // Twenty-third review (R23): a destination that only sees the step is named apart
        // (`flow_note_kinds`); with one own destination and none of those, "here" as before.
        let dest_names: Vec<String> = order.iter().map(|d| self.flow_name(&d.place)).collect();
        let watched: Vec<bool> = order.iter().map(|d| d.kind == InputKind::Observe).collect();
        let (_, _, fit) = flow_note_in(&[], &dest_names, &watched, room);
        let named_dests: Vec<&Dest> = order.iter().take(fit.max(1)).copied().collect();
        let rest_unallowed = order
            .iter()
            .skip(named_dests.len())
            .any(|d| !d.sources.is_empty());
        sources = union(&named_dests);
        recent(&mut sources);
        // Probe run 134 (fix 3): a screen Jarvis cannot read is named, never "here".
        let unreadable = order
            .iter()
            .any(|d| matches!(d.place, FlowContext::UnreadableScreen(_)));
        let (note, named, _) =
            if order.len() > 1 || watched.first().copied().unwrap_or(false) || unreadable {
                flow_note_in(&self.flow_names_read(&sources), &dest_names, &watched, room)
            } else {
                flow_note_in(&self.flow_names_read(&sources), &[], &[], room)
            };
        let partial = named < sources.len() || rest_unallowed;
        sources.truncate(named);
        // Twentieth review (R20-A), twenty-third (R23): what an approval keeps, per named
        // pair, from the kind each destination was checked with (`InputKind::of` and the
        // observe kind: the same values the grants above were read with). An observe-kind
        // pair keeps an observe-only grant; the action's own destinations keep a scroll-only
        // grant for the scroll kind, a full grant for a full input with exactly one own
        // decidable destination, else nothing beyond this action (a swipe, an undecidable
        // destination, several own destinations).
        let own_count = own.len();
        let keep_for = |d: &Dest| match d.kind {
            // Probe run 134: an undecidable place (a screen Jarvis cannot read is one even as
            // an observe-kind destination of a wait or a look) keeps nothing beyond this
            // action, of any kind.
            _ if d.place.undecidable() => Keep::Action,
            InputKind::Observe => Keep::Observe,
            _ if own.iter().any(FlowContext::undecidable) => Keep::Action,
            InputKind::Scroll => Keep::Scroll,
            InputKind::Full if matches!(gate, Action::Swipe { .. }) || own_count > 1 => {
                Keep::Action
            }
            InputKind::Full => Keep::Full,
        };
        let grants: Vec<FlowGrant> = named_dests
            .iter()
            .flat_map(|d| {
                let keep = keep_for(d);
                d.sources
                    .iter()
                    .filter(|s| sources.contains(s))
                    .map(move |s| FlowGrant {
                        dest: d.place.clone(),
                        source: s.clone(),
                        keep,
                    })
            })
            .collect();
        let dests: Vec<FlowContext> = named_dests.iter().map(|d| d.place.clone()).collect();
        Ok(Some(FlowAsk {
            targets,
            dests,
            grants,
            sources,
            partial,
            note,
            only,
        }))
    }

    /// REAL-7: whether `gate` presses the button of a system alert that only refuses. Only by
    /// the typed tree: runner text can be forged.
    fn refuses_alert(&self, gate: &Action) -> bool {
        self.here == FlowContext::SystemAlert
            && self.current.source == ScreenSource::Typed
            && refuses_system_alert(gate, &self.current.screen, Some(&self.tree()))
    }

    /// The button of the system alert in front that only refuses, as it is called.
    fn refusing_button(&self) -> Option<String> {
        let mut listed = self.current.safe.elements.iter();
        let button = listed.find(|e| self.refuses_alert(&Action::Tap { element: e.index }))?;
        Some(clean(&button.label, 40))
    }

    /// REAL-7: whether something a system alert said in this task may go on with the step
    /// `pending`: it presses another button of one than the one that refuses, or it holds
    /// words of the model's (typed, in a link, for a tool) after one was read.
    fn passes_an_alert_on(&self, pending: &Pending) -> bool {
        let words = matches!(
            pending.gate,
            Action::Type { .. } | Action::OpenUrl { .. } | Action::CallTool { .. }
        );
        let on_it = self.here == FlowContext::SystemAlert
            && !pending.refuses
            && InputKind::of(&pending.gate, &self.current.screen) != InputKind::Observe;
        let was_read = || {
            self.confine
                .read_set()
                .any(|c| *c == FlowContext::SystemAlert)
        };
        on_it || (words && was_read())
    }

    /// Seventeenth review: where `gate`'s input goes, and whether the destination's own
    /// earlier content is a source too (a tool that is not self-contained). A tool call goes
    /// to the tool's place ([`tool_place`]); `open_app` and a home-screen launch of a known app to that app (an app
    /// the home screen cannot name, or a search, to [`FlowContext::Unknown`]); `open_url` to
    /// the site of the link's host ([`url_destination`]); `press_home` to every place on
    /// the screen it leaves (nineteenth review; the Home Screen is the OS's); every input
    /// on the screen to the place of what it targets ([`ScreenPlaces::destinations`]).
    fn flow_targets(
        &self,
        gate: &Action,
        tool: Option<&ToolSpec>,
        home: Option<&HomeLaunch>,
    ) -> (Vec<FlowContext>, bool) {
        if !flow_checked(gate) {
            return (Vec::new(), false);
        }
        match gate {
            // A calendar tool goes to Calendar, the clock nowhere (`tool_place`); a call
            // without its spec cannot happen (`check_call`) and stays a place of its own.
            Action::CallTool { name, .. } => match tool {
                Some(t) => (tool_place(t).into_iter().collect(), !t.self_contained),
                None => (vec![FlowContext::Tool(name.clone())], true),
            },
            Action::OpenApp { app } => (vec![FlowContext::app(app)], false),
            Action::OpenUrl { url } => (vec![url_destination(url)], false),
            // Nineteenth review: every place on the screen it leaves observes being left (a
            // page sees its visibility change; in a browser the chrome is the app's place).
            // Twenty-third review (R23): a wait and a look are seen by every place on the
            // screen (each observation is a snapshot served by the app in front and its web
            // content), of the observe kind, like leaving.
            Action::PressHome | Action::Wait { .. } | Action::Look => (self.places.every(), false),
            // iOS's suggestion lies in the keyboard; what it fills in goes to the field with the
            // cursor.
            _ if self.suggestion_places(gate).is_some() => {
                (self.suggestion_places(gate).unwrap_or_default(), false)
            }
            _ => match home {
                Some(HomeLaunch::App { bundle_id, .. }) => {
                    (vec![FlowContext::app(bundle_id)], false)
                }
                Some(
                    HomeLaunch::Unknown { .. }
                    | HomeLaunch::Search { .. }
                    | HomeLaunch::Unresolved { .. },
                ) => (vec![FlowContext::Unknown], false),
                None => (
                    self.places
                        .destinations(gate, &self.current.screen, Some(&self.tree())),
                    false,
                ),
            },
        }
    }

    /// Seventeenth review: a replayed learned-flow step is exempt from Rule T only when the
    /// place it runs in equals the place it was recorded in (app and site); a step recorded
    /// without its place (before it was stored) is not.
    fn replay_exempt(&self, source: Source, targets: &[FlowContext]) -> bool {
        source == Source::Replay
            && self
                .replay
                .as_ref()
                .is_some_and(|r| r.was_recorded_in(&place_key(targets)))
    }

    /// The display name of the place `gate`'s input goes to (the screen's own place when it
    /// has none of its own).
    fn target_place_name(&self, gate: &Action) -> String {
        let places = self
            .places
            .destinations(gate, &self.current.screen, Some(&self.tree()));
        self.flow_name(places.first().unwrap_or(&self.here))
    }

    /// Where Jarvis is while the model asks the owner something, for the line above the question
    /// (SEC-2): what is on the screen can have put the question there, and the answer can go
    /// back to it by taps, about which nothing asks. The page in front, else the app; `None` on
    /// the Home Screen and in Jarvis itself.
    fn question_place(&self) -> Option<String> {
        if self.withheld.is_some() || self.is_agent_app(&self.current.screen.app_bundle_id) {
            return None;
        }
        match self.places.embedded().unwrap_or(&self.here) {
            FlowContext::App(b) if is_springboard(b) => None,
            place => Some(signin::place_text(&self.flow_name(place))),
        }
    }

    /// How a question names `context` (an app by its display name; eighteenth review: an
    /// ambiguous embedded class by a name that covers all of it).
    fn flow_name(&self, context: &FlowContext) -> String {
        if self.confine.is_ambiguous(context) {
            context.display_covering(|b| self.place_app_name(b))
        } else {
            context.display(|b| self.place_app_name(b))
        }
    }

    /// Twentieth review (R20-C): an app's display name as a flow question shows it — its
    /// bundle id (an OS fact) instead when the name could read as a list of places or as
    /// Jarvis's own words: it holds `, `, ` and `, `;`, starts with the covering prefix, or
    /// holds the covering suffix's or the screen picture's words.
    ///
    /// Review pass 41 (F4): and unless the name is plain (`jarvis_safety::plain_app_name`: a
    /// few words of letters and digits, none of them a question's own). The bundle id is
    /// given as the OS reports it (a place keeps it in small letters).
    fn place_app_name(&self, bundle_id: &str) -> Option<String> {
        self.app_name_ci(bundle_id)
            .filter(|n| plain_app_name(n) && !name_reads_as_list(n))
            .or_else(|| {
                std::iter::once(&self.current.screen.app_bundle_id)
                    .chain(self.apps.iter().map(|a| &a.bundle_id))
                    .find(|b| b.eq_ignore_ascii_case(bundle_id))
                    .cloned()
            })
    }

    /// [`Self::flow_name`] of each of `contexts`.
    fn flow_names(&self, contexts: &[FlowContext]) -> Vec<String> {
        contexts.iter().map(|c| self.flow_name(c)).collect()
    }

    /// Twenty-third review (F2): how a question names `contexts` as places Jarvis read —
    /// [`Self::flow_name`], except that the Home Screen (a read only when it showed more than
    /// icons) says what it covers ([`jarvis_safety::HOME_SCREEN_READ`]).
    fn flow_names_read(&self, contexts: &[FlowContext]) -> Vec<String> {
        contexts
            .iter()
            .map(|c| {
                if self.confine.is_ambiguous(c) {
                    self.flow_name(c)
                } else {
                    c.display_read(|b| self.place_app_name(b))
                }
            })
            .collect()
    }

    /// The display name of `bundle_id` (compared ignoring ASCII case).
    fn app_name_ci(&self, bundle_id: &str) -> Option<String> {
        if self
            .current
            .screen
            .app_bundle_id
            .eq_ignore_ascii_case(bundle_id)
        {
            if let Some(n) = &self.current.screen.app_name {
                return Some(n.clone());
            }
        }
        self.apps
            .iter()
            .find(|a| a.bundle_id.eq_ignore_ascii_case(bundle_id))
            .map(|a| a.name.clone())
            .or_else(|| self.catalog_name(bundle_id))
    }

    /// The catalog's name for `bundle_id` (compared ignoring ASCII case).
    fn catalog_name(&self, bundle_id: &str) -> Option<String> {
        self.config
            .catalog
            .iter()
            .find(|a| a.bundle_id.eq_ignore_ascii_case(bundle_id))
            .map(|a| a.name.clone())
    }

    /// The category of a question asked for the flow alone: what was read could be sent on. A
    /// sign-in's stays one of a password: its words name the account.
    fn flow_category(&self, gate: &Action) -> RiskCategory {
        match self.suggestion_at(gate) {
            Some(_) => RiskCategory::Credential,
            None => RiskCategory::SendMessage,
        }
    }

    /// Sixteenth review (Rule T): the question asked for the flow alone (the action would
    /// run unasked): `SendMessage` (what was read could be sent on), phone only, the action
    /// line composed as an action of no risk, then the flow's note.
    fn flow_request(
        &self,
        gate: &Action,
        stage: Stage,
        tool: Option<&ToolSpec>,
        flow: &FlowAsk,
    ) -> ConfirmRequest {
        let app = match (gate, tool.and_then(|t| t.app.clone())) {
            (Action::CallTool { .. }, Some(app)) => app,
            _ => self.current.screen.app_bundle_id.clone(),
        };
        let category = self.flow_category(gate);
        let rows = self.risk_question(gate, stage, category, Some(flow));
        let mut request = ConfirmRequest::from_rows(category, rows, app);
        request.verb = verb_of(gate);
        request.phone_only = true;
        request.flow_only = true;
        request
    }

    /// The error for an `open_app` name that fits no app. It lists the few that may matter:
    /// apps the owner's words name, the app in front, then the first known ones.
    fn unknown_app_message(&self, app: &str) -> String {
        let task = format!(" {} ", words(&self.task.text));
        let mentioned = |name: &str| {
            let name = words(name);
            !name.is_empty() && task.contains(&format!(" {name} "))
        };
        let known = &self.config.known_apps;
        let in_task = known
            .iter()
            .filter(|a| mentioned(&a.name))
            .map(|a| a.name.as_str())
            .chain(
                self.config
                    .catalog
                    .iter()
                    .filter(|a| mentioned(&a.name) || a.aliases.iter().any(|x| mentioned(x)))
                    .map(|a| a.name.as_str()),
            );
        let front = known
            .iter()
            .filter(|a| a.bundle_id == self.current.screen.app_bundle_id)
            .map(|a| a.name.as_str());
        let mut names: Vec<String> = Vec::new();
        for name in in_task
            .chain(front)
            .chain(known.iter().map(|a| a.name.as_str()))
        {
            let name = clean(name, 30);
            if names.len() < MAX_APPS_LISTED && !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() {
            format!("unknown app \"{}\"", clean(app, 40))
        } else {
            format!(
                "unknown app \"{}\"; known apps: {}",
                clean(app, 40),
                names.join(", ")
            )
        }
    }

    /// `pending` was done, or may have been, after a try nobody knows the result of: the owner
    /// said yes to that, or the screens since show that nothing came of the first one. A try that
    /// was refused leaves what is known as it was.
    fn sent_again(&mut self, pending: &Pending) {
        if self.evidence.any_tried() {
            let step = self.tried_step(pending);
            self.evidence.sent_again(&step);
        }
    }

    /// Sends the first command (or the tool call) of an approved action.
    fn execute(&mut self, now: u64, mut pending: Pending) -> Out {
        self.dead_ends.acted(&pending.action);
        self.told_once.carried_out(&pending.action);
        if pending.check.is_some() || pending.clear.is_some() {
            self.in_field = None;
        }
        self.alert_used |= self.passes_an_alert_on(&pending);
        // Sixteenth review (Rule P): Copy or Cut here puts this context on the clipboard; a
        // later Paste names it (and Rule T counts it as a source of the paste).
        // Nineteenth review: the selection may be in any place on the screen (a page's text
        // is selected, the menu is the app's), so every one of them may be on the clipboard.
        if copy_control(&pending.gate, &self.current.screen) {
            for c in self.places.every() {
                self.confine.copied(c);
            }
        }
        // What iOS is about to fill in is not read again in this task, by a suggestion of its
        // own or by anything else that enters a saved password (AutoFill, a button that may be
        // a suggestion): what that enters is not known.
        if matches!(pending.secret, Some(SecretStep::Fill(_))) {
            self.remember_form();
        } else if insert_control(&pending.gate, &self.current.screen, Some(&self.tree()))
            == Some(RiskCategory::Credential)
        {
            self.remember_form();
            self.hand_back();
        }
        match &mut pending.exec {
            Exec::Tool(call) => {
                let call = call.clone();
                self.state = State::AwaitingTool {
                    pending: Box::new(pending),
                };
                Out::call_tool(call)
            }
            Exec::Runner(queue) => {
                let mut queue = std::mem::take(queue);
                match queue.pop_front() {
                    Some(first) => {
                        let effect = self.emit(first, Some(&pending));
                        self.state = State::AwaitingAct {
                            queue,
                            pending: Box::new(pending),
                            fresh: true,
                        };
                        effect
                    }
                    // Nothing to send (cannot happen for validated actions): verify anyway.
                    None => self.verify_nothing_sent(now, pending),
                }
            }
        }
    }

    /// Sends the follow-up commands of an action already under way.
    fn continue_act(
        &mut self,
        now: u64,
        mut queue: VecDeque<RunnerCommand>,
        pending: Pending,
    ) -> Out {
        match queue.pop_front() {
            Some(first) => {
                let effect = self.emit(first, Some(&pending));
                self.state = State::AwaitingAct {
                    queue,
                    pending: Box::new(pending),
                    fresh: false,
                };
                effect
            }
            None => self.verify_nothing_sent(now, pending),
        }
    }

    /// The verify look of an action none of whose commands is left to send (cannot happen
    /// for validated actions): a look the session chooses (R24); refused, a failed step.
    fn verify_nothing_sent(&mut self, now: u64, pending: Pending) -> Out {
        let purpose = ObservePurpose::Verify(Box::new(pending.clone()));
        match self.look_chosen(Chosen::NothingSent, purpose, false) {
            Some(out) => out,
            None => {
                self.record_failure(&pending, prompt::RESULT_NOT_LOOKED);
                self.decide(now)
            }
        }
    }

    /// Keeps what a field holds after typing when it cannot be read to its end.
    fn note_long_field(&mut self, field: Option<u64>, check: &TypeCheck, after: Option<&str>) {
        let known = self.long_field.take();
        let (Some(field), true) = (field, after.is_some_and(may_go_on)) else {
            return;
        };
        let prior = check.prior.as_deref().unwrap_or_default();
        let mut text = match known {
            Some((f, text)) if f == field && begins_like(&text, prior) => text,
            _ => prior.to_owned(),
        };
        text.push_str(&check.typed);
        self.long_field = Some((field, text));
    }

    /// `screen` with the whole text of that field, for as long as the part that can be read is
    /// still its beginning.
    fn with_long_field<'a>(&self, screen: &'a CompactScreen) -> Cow<'a, CompactScreen> {
        let known = self.long_field.as_ref().and_then(|(field, text)| {
            let e = screen.find_by_fingerprint(*field)?;
            let read = e.value.as_deref()?;
            (may_go_on(read) && begins_like(text, read)).then_some((e.index, text))
        });
        let Some((index, text)) = known else {
            return Cow::Borrowed(screen);
        };
        let mut whole = screen.clone();
        for e in whole.elements.iter_mut().filter(|e| e.index == index) {
            e.value = Some(text.clone());
        }
        Cow::Owned(whole)
    }

    /// Checks that typed text arrived, by reading the field back, and mends what did not:
    /// text that stopped half-way is typed on from there, a wrong end is deleted and typed
    /// again (`crate::typing::repair`), a few times while more of it is right each time. What
    /// the field held before is never touched. When that does not help, the model is told
    /// what the field shows.
    fn verify_typing(&mut self, now: u64, mut pending: Pending, mut check: TypeCheck) -> Out {
        let screen = self.current.screen.clone();
        let field = check
            .field
            .and_then(|fp| screen.find_by_fingerprint(fp))
            .or_else(|| {
                screen
                    .elements
                    .iter()
                    .find(|e| e.focused && e.role.is_text_input())
            })
            .filter(|e| !e.secure);
        let after = field.and_then(|e| self.exact_value(e));
        let placeholder = check
            .placeholder
            .clone()
            .or_else(|| field.and_then(|e| e.placeholder.clone()));
        let verdict = match field {
            // A field that shows its text and shows none is empty.
            Some(_) if after.is_none() && check.shows => TypedVerdict::Mismatch {
                kind: MismatchKind::Missing,
                found: String::new(),
            },
            Some(e) => {
                let verdict = check_typed(
                    &check.typed,
                    check.prior.as_deref(),
                    after.as_deref(),
                    placeholder.as_deref(),
                );
                match verdict {
                    TypedVerdict::Mismatch { .. } if self.boxes_hold(&check.typed, e) => {
                        TypedVerdict::Match
                    }
                    other => other,
                }
            }
            None => TypedVerdict::Unverifiable,
        };
        // The field the text went into is still on screen: found by its fingerprint (or,
        // when the check had none, the focused input), in the same app.
        let same_field = screen
            .app_bundle_id
            .eq_ignore_ascii_case(&pending.before.app_bundle_id)
            && match check.field {
                Some(fp) => screen.find_by_fingerprint(fp).is_some(),
                None => field.is_some(),
            };
        let field_fp = field.map(|e| e.fingerprint).or(check.field);
        // The field went while keys were left to touch: nothing shows how far the text came,
        // only that it is not whole.
        if matches!(check.touching, Touching::Some | Touching::Refused) && !same_field {
            self.record_failure(&pending, prompt::RESULT_KEYS_LEFT);
            return self.decide(now);
        }
        let (kind, found) = match verdict {
            // No answer came and the field does not say what it holds: nothing more is sent.
            // (That the field has the keyboard is the doing of the tap before the text.)
            TypedVerdict::Unverifiable if pending.unanswered => {
                let changed = changed_beside(&check.on, &screen, field_fp);
                self.record_unanswered(&pending, changed);
                return self.decide(now);
            }
            TypedVerdict::Unverifiable if pending.stage == Stage::Typing && !same_field => {
                // The screen changed after typing: Return is not pressed on a screen that
                // no longer shows the field the text went into.
                self.record_failure(&pending, prompt::RESULT_RETURN_HELD);
                return self.decide(now);
            }
            TypedVerdict::Match | TypedVerdict::Unverifiable => {
                let unseen = field.is_some() && verdict == TypedVerdict::Unverifiable;
                // Tenth review: a typing that could not be checked was carried out too, so
                // it sets the app's "typed here" state as well (the text is quoted only
                // while a field holds exactly it).
                self.act
                    .remember(&pending, field_fp, &self.current.screen.app_bundle_id);
                // A text whose end lies behind what can be read is not "unseen": the prompt
                // shows it (`with_long_field`).
                let out_of_sight = after.as_deref().is_some_and(may_go_on);
                self.note_long_field(field_fp, &check, after.as_deref());
                if unseen && !out_of_sight {
                    // The text may be there although nothing shows it: typing it again is
                    // asked first.
                    let step = self.tried_step(&pending);
                    self.evidence.tried_unseen(step);
                    pending.note = Some(prompt::TYPED_UNSEEN);
                    pending.unseen = !changed_beside(&check.on, &screen, field_fp);
                } else if arrived_inside(
                    &check.typed,
                    check.prior.as_deref(),
                    after.as_deref(),
                    placeholder.as_deref(),
                ) {
                    pending.note = Some(prompt::TYPED_INSIDE);
                }
                self.in_field = match (&pending.action, field_fp, &after) {
                    (Action::Type { text, .. }, Some(field), Some(value)) => Some(InField {
                        app: screen.app_bundle_id.clone(),
                        field,
                        text: text.clone(),
                        value: value.clone(),
                        unsent: false,
                    }),
                    _ => None,
                };
                if pending.stage != Stage::Typing {
                    return self.conclude(now, pending, field.is_some());
                }
                return self.return_after_typing(now, pending, field_fp);
            }
            TypedVerdict::Mismatch { kind, found } => (kind, found),
        };
        // Never correct (or report) from a single reading: the accessibility value can lag
        // the keystrokes (a simulator run showed "A" for "Ada", which a correction turned
        // into "AdAda"). Look again after a settle wait until two readings in a row are
        // equal; a value still changing after MAX_TYPING_LOOKS looks is reported as it
        // stands, never corrected. The extra looks are not steps and cost one `Wait` and
        // one observation each, only on a mismatch. A field that shows exactly what a
        // repair's Deletes were to leave has no more to say.
        let reading = after.clone().unwrap_or_default();
        let as_left = check.keeps.as_deref().is_some_and(|k| k == reading);
        let stable = as_left || check.last.as_deref() == Some(reading.as_str());
        if !stable && check.looks < MAX_TYPING_LOOKS {
            check.last = Some(reading);
            check.looks = check.looks.saturating_add(1);
            pending.check = Some(check);
            return self.type_look(pending);
        }
        // Quoted only when the typed text was the model's own (no profile value substituted),
        // so a mangled personal value is never echoed into a prompt.
        let shown = match &pending.action {
            Action::Type { text, .. } => text.clone(),
            _ => String::new(),
        };
        let own = shown == check.typed;
        // The runner may still be typing what it never answered: nothing is corrected.
        if pending.unanswered {
            self.budget.record_failure();
            let found = own.then(|| self.safe_text(&found, MAX_TYPED_QUOTE));
            let msg = prompt::typing_unanswered(found.as_deref());
            self.unknown_result(&pending, &msg, Silence::Runner);
            return self.decide(now);
        }
        // Nothing of the text is there, and the rest of the screen moved on: the app took it
        // (a code that was accepted, a name that became a token, a message that was sent).
        if stable
            && field.is_some()
            && kind == MismatchKind::Missing
            && check.repairs == 0
            && changed_beside(&check.on, &screen, field_fp)
        {
            let step = self.tried_step(&pending);
            self.evidence.tried_unseen(step);
            pending.note = Some(if pending.stage == Stage::Typing {
                prompt::TYPED_TAKEN_NO_RETURN
            } else {
                prompt::TYPED_TAKEN
            });
            return self.conclude(now, pending, true);
        }
        // Fifteenth review (F5): a repair's keys go to the focused field, so only while no
        // other text input has focus.
        let focused_here = check
            .field
            .is_none_or(|fp| focus_is(&self.current.screen, fp));
        // An empty field says that nothing arrived, not why: typing the whole text once more is
        // the model's to choose. (Empty after a repair's own Deletes is another matter.)
        let told = after.is_some() || check.keeps.is_some();
        // Nor is anything mended where the field's end cannot be read: Delete works there.
        let end_known = !may_go_on(&reading);
        if stable && told && end_known && focused_here {
            // Sent as a whole it came up short again: on this phone that loses characters.
            self.loses_text |= check.retyped > 0;
            let keys: &[TypingKey] = if self.loses_text {
                &self.current.keys
            } else {
                &[]
            };
            let fix = next_repair_by_keys(&mut check, &reading, placeholder.as_deref(), keys)
                .or_else(|| {
                    let may = !check.by_keys && check.repairs < MAX_REPAIRS;
                    let fix = may
                        .then(|| next_repair(&check, &reading, placeholder.as_deref()))
                        .flatten()?;
                    check.retyped = check.retyped.saturating_add(u32::from(fix.2.is_none()));
                    check.touching = Touching::Nothing;
                    Some(fix)
                });
            if let Some((queue, came, keeps)) = fix {
                check.repairs = check.repairs.saturating_add(1);
                check.came = Some(came);
                check.keeps = keeps;
                // The verification after the repair starts its readings afresh.
                check.last = None;
                check.looks = 0;
                pending.check = Some(check);
                return self.continue_act(now, queue, pending);
            }
        }
        let there = own.then(|| self.safe_text(&found, MAX_TYPED_QUOTE));
        let msg = prompt::typing_failed(
            kind,
            &self.safe_text(&shown, MAX_TYPED_QUOTE),
            there.as_deref(),
            check.retyped,
        );
        self.record_failure(&pending, &msg);
        self.decide(now)
    }

    /// The Return of a `type … submit` whose text is in its field. Return on the home screen
    /// opens Spotlight's top hit: look once more so results that load late are seen; Return
    /// is then gated while no denied app is among them.
    fn return_after_typing(&mut self, now: u64, pending: Pending, field: Option<u64>) -> Out {
        if !is_launcher(&self.current.screen.app_bundle_id) {
            return self.gate_return(now, pending, field);
        }
        let labels = self.result_labels();
        let purpose = ObservePurpose::Settle(Box::new(Settle {
            pending: Box::new(pending.clone()),
            field,
            labels,
            looks: 1,
        }));
        // Twenty-fourth review (R24): a look after a look, chosen by the session; refused,
        // Return is not pressed.
        match self.look_chosen(Chosen::SearchSettle, purpose, false) {
            Some(out) => out,
            None => {
                self.record_failure(&pending, prompt::RESULT_RETURN_HELD);
                self.decide(now)
            }
        }
    }

    /// What the input `e` holds, character for character where the tree says so
    /// (`Element::value` has its whitespace collapsed).
    fn exact_value(&self, e: &Element) -> Option<String> {
        let shown = e.value.as_deref()?;
        let same = |text: &str| text.split_whitespace().eq(shown.split_whitespace());
        let exact = source_of(&self.current, e).and_then(|at| {
            let end = usize::try_from(at)
                .ok()
                .and_then(|i| self.current.ends.get(i))
                .copied()
                .unwrap_or(at);
            // The value may be that of the field inside a wrapper of the same field.
            self.current
                .texts
                .iter()
                .find(|t| (t.node == at || (at < t.node && t.node < end)) && same(&t.text))
        });
        Some(exact.map_or_else(|| shown.to_owned(), |t| t.text.clone()))
    }

    /// Whether `typed` is spread over a row of one-character boxes that starts with `first`
    /// (a code: the focus moves on with every character).
    fn boxes_hold(&self, typed: &str, first: &Element) -> bool {
        /// Points two boxes of one row differ at most, in place and width.
        const ROW: f64 = 8.0;
        let want: Vec<String> = typed
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| c.to_lowercase().collect())
            .collect();
        let mut row: Vec<&Element> = self
            .current
            .screen
            .elements
            .iter()
            .filter(|e| {
                e.role.is_text_input()
                    && (e.frame.center().y - first.frame.center().y).abs() <= ROW
                    && (e.frame.width - first.frame.width).abs() <= ROW
                    && e.frame.x >= first.frame.x
            })
            .collect();
        row.sort_by(|a, b| a.frame.x.total_cmp(&b.frame.x));
        want.len() > 1
            && row.len() >= want.len()
            && row
                .iter()
                .zip(&want)
                .all(|(e, c)| e.value.as_ref().is_some_and(|v| v.to_lowercase() == *c))
    }

    /// Reads a cleared field back: empty is done. Text that got shorter is deleted on, 64
    /// characters a round, up to [`MAX_CLEAR_ROUNDS`]; what is left then, or did not get
    /// shorter, the model is told.
    fn verify_clear(&mut self, now: u64, mut pending: Pending, mut check: ClearCheck) -> Out {
        let screen = self.current.screen.clone();
        let Some(field) = screen.find_by_fingerprint(check.field) else {
            // Another screen: what the Deletes did there is not told by this field.
            return self.conclude(now, pending, false);
        };
        let Some(left) = self.exact_value(field) else {
            if !check.shows {
                pending.note = Some(prompt::CLEARED_UNSEEN);
            }
            return self.conclude(now, pending, true);
        };
        let count = left.chars().count();
        let held = check.held.chars().count();
        // As after typing: a value can lag the keys, so what is left is believed when it is
        // what these Deletes had to leave, or at the second equal reading.
        let expected = count + check.sent == held && check.held.starts_with(&left);
        let stable = expected || check.last.as_deref() == Some(left.as_str());
        if !stable && check.looks < MAX_TYPING_LOOKS {
            check.last = Some(left);
            check.looks = check.looks.saturating_add(1);
            pending.clear = Some(check);
            return self.type_look(pending);
        }
        if pending.unanswered {
            self.budget.record_failure();
            self.unknown_result(&pending, &prompt::clear_unanswered(count), Silence::Runner);
            return self.decide(now);
        }
        let shorter = count < held;
        // The cursor is at the end of what is left: more Deletes take more of it.
        let at_end = check.held.starts_with(&left);
        if shorter && at_end && check.rounds < MAX_CLEAR_ROUNDS && focus_is(&screen, check.field) {
            let sent = count.min(MAX_CLEAR_DELETES);
            pending.clear = Some(ClearCheck {
                held: left,
                sent,
                rounds: check.rounds.saturating_add(1),
                last: None,
                looks: 0,
                ..check
            });
            return self.continue_act(now, deletes(sent), pending);
        }
        if shorter {
            self.record_partial(&pending, &prompt::clear_partial(count));
        } else {
            self.record_failure(&pending, &prompt::clear_failed(count));
        }
        self.decide(now)
    }

    /// The runner queue of `executed` on the current screen, and how its result is read back:
    /// text typed into a field that is not secure (a submit's Return is never in the queue:
    /// it is gated on its own once the text checks out, see [`Self::gate_return`]), and a
    /// `clear`, whose Deletes are as many as the field has characters.
    fn read_back(
        &self,
        executed: &Action,
        mut queue: VecDeque<RunnerCommand>,
    ) -> (
        VecDeque<RunnerCommand>,
        Option<TypeCheck>,
        Option<ClearCheck>,
    ) {
        let screen = &self.current.screen;
        match executed {
            Action::Type { element, text, .. } => {
                let target = match element {
                    Some(i) => screen.get(*i),
                    None => screen
                        .elements
                        .iter()
                        .find(|e| e.focused && e.role.is_text_input()),
                };
                let typing = queue
                    .iter()
                    .any(|c| matches!(c, RunnerCommand::TypeText { .. }));
                if !typing || text.is_empty() || target.is_some_and(|e| e.secure) {
                    return (queue, None, None);
                }
                let check = TypeCheck {
                    typed: text.clone(),
                    field: target.map(|e| e.fingerprint),
                    prior: target.and_then(|e| self.exact_value(e)),
                    placeholder: target.and_then(|e| e.placeholder.clone()),
                    shows: target.is_some_and(shows_its_text),
                    on: screen.clone(),
                    repairs: 0,
                    retyped: 0,
                    by_keys: false,
                    turned: 0,
                    touching: Touching::Nothing,
                    refused: false,
                    came: None,
                    keeps: None,
                    last: None,
                    looks: 0,
                };
                (queue, Some(check), None)
            }
            Action::Clear { element } => {
                let Some(field) = screen.get(*element).filter(|e| !e.secure) else {
                    return (queue, None, None);
                };
                let held = self.exact_value(field).unwrap_or_default();
                let sent = held.chars().count().clamp(1, MAX_CLEAR_DELETES);
                queue.retain(|c| !matches!(c, RunnerCommand::PressKey { .. }));
                queue.extend(deletes(sent));
                let check = ClearCheck {
                    field: field.fingerprint,
                    shows: shows_its_text(field),
                    held,
                    sent,
                    rounds: 1,
                    last: None,
                    looks: 0,
                };
                (queue, None, Some(check))
            }
            _ => (queue, None, None),
        }
    }

    /// The field of a `type … submit` of which only the Return is left: its text is empty, or
    /// Jarvis typed it into this field before and all of it is still there, or the field holds
    /// this text and nothing else.
    fn return_alone(&self, action: &Action) -> Option<&Element> {
        let Action::Type {
            element,
            text,
            submit: true,
        } = action
        else {
            return None;
        };
        let screen = &self.current.screen;
        let field = match element {
            Some(i) => screen.get(*i),
            None => screen.elements.iter().find(|e| e.focused),
        };
        field
            .filter(|e| e.role.is_text_input() && !e.secure)
            .filter(|_| {
                text.is_empty()
                    || self.typed_already(action).is_some()
                    || holds_exactly(screen, action)
            })
    }

    /// The text of `action` (a `type`) when it is what Jarvis typed last and its field still
    /// holds exactly what it held then.
    fn typed_already(&self, action: &Action) -> Option<&InField> {
        let Action::Type { element, text, .. } = action else {
            return None;
        };
        let screen = &self.current.screen;
        let field = match element {
            Some(i) => screen.get(*i),
            None => screen.elements.iter().find(|e| e.focused),
        }?;
        self.in_field.as_ref().filter(|f| {
            f.app.eq_ignore_ascii_case(&screen.app_bundle_id)
                && f.field == field.fingerprint
                && f.text == *text
                && self.exact_value(field).as_deref() == Some(f.value.as_str())
        })
    }

    /// The settle wait before another look at a typed field (see `verify_typing`).
    fn type_look(&mut self, pending: Pending) -> Out {
        self.state = State::AwaitingTypeWait {
            pending: Box::new(pending),
        };
        self.emit(RunnerCommand::Wait { ms: TYPING_LOOK_MS }, None)
    }

    /// The runner's reply to the wait before another look at a typed field: look (a failed
    /// wait changes nothing). A refusal because the phone is locked is a lock during that
    /// look.
    fn on_type_wait(&mut self, now: u64, pending: Box<Pending>, event: Event, state: &str) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            let state = State::AwaitingTypeWait { pending };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        self.observe(Owed::AfterCommand, ObservePurpose::Verify(pending))
    }

    /// Whether the home-screen label `label` is a denied app's app result or icon (see
    /// `label_names_denied_app`), or, for a widget, belongs to one
    /// (`widget_names_denied_app`).
    fn names_denied_app(&self, label: &str, widget: bool) -> bool {
        let policy = &self.config.policy;
        label_names_denied_app(policy, &self.apps, label).is_some()
            || (widget && widget_names_denied_app(policy, &self.apps, label).is_some())
    }

    /// On the home screen (Spotlight, App Library, widgets): the display name of a denied
    /// app among the app results, icons and widgets on the screen, which Return (opening
    /// the top hit) or a tap Jarvis cannot name could open; `None` elsewhere or when there
    /// is none. Web suggestions and other apps' content that merely mention the name do
    /// not count.
    fn denied_search_result(&self) -> Option<String> {
        let screen = &self.current.screen;
        if !is_launcher(&screen.app_bundle_id) {
            return None;
        }
        screen
            .elements
            .iter()
            .filter(|e| !e.role.is_text_input())
            .find(|e| self.names_denied_app(&e.label, is_widget(e)))
            .map(|e| app_display_name(&e.label))
    }

    /// The labels of the search results on the home screen (everything but the text
    /// inputs), to tell whether the results have settled.
    fn result_labels(&self) -> Vec<String> {
        self.current
            .screen
            .elements
            .iter()
            .filter(|e| !e.role.is_text_input())
            .map(|e| format!("{}|{}", e.role.as_str(), e.label))
            .collect()
    }

    /// A held-back Return on the home screen, once the results have settled: pressed
    /// unless a denied app is among them. That is not a deny strike (the result list is
    /// not an attempt to open it): the step fails and the model is told which app.
    fn press_held_return(&mut self, now: u64, pending: Pending, field: Option<u64>) -> Out {
        if let Some(name) = self.denied_search_result() {
            let msg = format!(
                "not done: Return was not pressed: it could open {name}, which is on the deny list and among the results"
            );
            self.record_failure(&pending, &msg);
            return self.decide(now);
        }
        self.gate_return(now, pending, field)
    }

    /// The second part of a `type … submit` (sixth review): its text is typed and checked;
    /// pressing Return in that field on the screen as it is **now** goes through the full
    /// gate as its own action. It is classified on this screen (the Return key's label, the
    /// field, the screen around it), asked if the policy asks (the summary says what was
    /// typed in which field, with this screen's facts), bound to this screen by the normal
    /// binding, looked at again after an approval and only then pressed; if the policy does
    /// not ask, it is pressed at once. A refusal or a decline leaves the text typed and the
    /// model is told ("typed, not submitted"). Neither part adds a step or a history line of
    /// its own: the pair is one model step.
    fn gate_return(&mut self, now: u64, typing: Pending, field: Option<u64>) -> Out {
        self.gate_return_after(now, typing, field, None)
    }

    /// [`Self::gate_return`]; `after`: the look after an approved question about this Return
    /// that another may follow (review pass 41, e: [`Self::ask_next`]). The answered question
    /// is not asked again when it reads the same, and with nothing more to ask Return is
    /// pressed only on the screen that question was about.
    fn gate_return_after(
        &mut self,
        now: u64,
        typing: Pending,
        field: Option<u64>,
        after: Option<ApprovalLook>,
    ) -> Out {
        let screen = &self.current.screen;
        let target = field
            .and_then(|fp| screen.find_by_fingerprint(fp))
            .or_else(|| {
                screen
                    .elements
                    .iter()
                    .find(|e| e.focused && e.role.is_text_input())
            })
            .filter(|e| e.role.is_text_input() && e.enabled);
        let (Some(target), Action::Type { text, .. }) = (target, &typing.action) else {
            self.record_failure(&typing, prompt::RESULT_RETURN_HELD);
            return self.decide(now);
        };
        let gate = Action::Type {
            element: Some(target.index),
            text: text.clone(),
            submit: true,
        };
        if is_launcher(&screen.app_bundle_id) {
            if let Some(name) = self.denied_search_result() {
                let msg = format!(
                    "not done: Return was not pressed: it could open {name}, which is on the deny list and among the results"
                );
                self.record_failure(&typing, &msg);
                return self.decide(now);
            }
        }
        let executed = match substitute(text, &self.memory.profile) {
            Ok(t) => Action::Type {
                element: Some(target.index),
                text: t,
                submit: true,
            },
            Err(e) => {
                let msg = format!("not done: the text was typed; Return was not pressed: {e}");
                self.record_failure(&typing, &msg);
                return self.decide(now);
            }
        };
        let policy = &self.config.policy;
        let decision = self.gate_decision(&executed, &gate, None);
        // Fifteenth review (R1): the approved one question about the typing and its Return
        // covers this Return, unless the screen after the typing asks for more: a riskier
        // category, phone only where the approval was not, or a question that reads
        // differently on this screen (another recipient, another amount).
        // Review pass 39: a Return whose field or key cannot be read is never covered by an
        // earlier approval (it is asked again, on the phone).
        let unreadable = jarvis_safety::cannot_be_read(&executed, &self.current.screen);
        let covered = !unreadable
            && typing
                .covers_return
                .as_ref()
                .is_some_and(|(category, phone_only, summary)| {
                    matches!(&decision, Decision::Confirm(r)
                if jarvis_safety::max_risk(r.category, *category) == *category
                    && (*phone_only || !r.phone_only))
                        && self.risk_summary(
                            &typing.gate,
                            Stage::Typing,
                            *category,
                            typing.flow.as_ref(),
                        ) == *summary
                });
        let asked = match &decision {
            Decision::Confirm(request) => Some(request.category),
            Decision::Allow | Decision::Deny(_) => None,
        };
        let decision = if covered { Decision::Allow } else { decision };
        let home = launcher_launch(&gate, screen, Some(&self.tree()), &self.apps);
        let mut pending = typing;
        pending.before_target_source = self.target_source(&gate);
        pending.gate = gate.clone();
        pending.stage = Stage::Return;
        pending.bound = self.current.screen.clone();
        pending.bound_safe = self.current.safe.clone();
        pending.before_digest = self.current.digest;
        pending.bound_raw = self.current.raw.clone();
        pending.exec = Exec::Runner(VecDeque::from([RunnerCommand::PressKey {
            key: Key::Return,
            expect: None,
        }]));
        pending.check = None;
        pending.clear = None;
        pending.sends = Some((
            target.fingerprint,
            self.exact_value(target).unwrap_or_default(),
        ));
        pending.covers_return = None;
        pending.asked = asked;
        pending.unanswered = false;
        pending.settle_looked = false;
        // Sixteenth review (Rule T): Return is an input here too. The typing passed the same
        // rule on the same read set (no prompt in between), so this asks only when the
        // typing did not (a replayed typing whose Return the model chose cannot happen: the
        // pair is one step of one source).
        pending.flow = None;
        if !matches!(decision, Decision::Deny(_)) {
            match self.asked_flow(
                &gate,
                Stage::Return,
                None,
                &decision,
                home.as_ref(),
                pending.source,
            ) {
                Ok(flow) => pending.flow = flow,
                Err(refused) => {
                    let msg = match refused {
                        Reject::NotDone(_) => prompt::RESULT_RETURN_UNNAMED,
                        _ => prompt::RESULT_FLOW_DECLINED,
                    };
                    self.record_failure(&pending, msg);
                    return self.decide(now);
                }
            }
        }
        let risk = match decision {
            Decision::Deny(reason) => {
                let msg = format!(
                    "not done: the text was typed; Return was not pressed: not allowed: {}",
                    clean(&reason, 160)
                );
                self.record_failure(&pending, &msg);
                return self.decide(now);
            }
            Decision::Confirm(_) if pending.flow.as_ref().is_some_and(|f| f.only) => {
                pending.flow.as_ref().map(|f| {
                    let request = self.flow_request(&gate, Stage::Return, None, f);
                    self.stamped(request, &gate, Stage::Return, &pending.exec)
                })
            }
            Decision::Allow => pending.flow.as_ref().map(|f| {
                let request = self.flow_request(&gate, Stage::Return, None, f);
                self.stamped(request, &gate, Stage::Return, &pending.exec)
            }),
            Decision::Confirm(request) => {
                let mut request =
                    self.with_risk_question(request, &gate, Stage::Return, pending.flow.as_ref());
                request.phone_only |= pending.flow.is_some();
                Some(self.stamped(request, &gate, Stage::Return, &pending.exec))
            }
        };
        // Return in the home screen's search field opens the top result: asked like an
        // unknown icon (when first-use approval is on), naming the search.
        if let Some(HomeLaunch::Search { text }) = home.filter(|_| policy.first_use_approval) {
            if policy.denies_category(RiskCategory::FirstUse) {
                let msg = format!(
                    "not done: the text was typed; Return was not pressed: the top search result for \"{}\" is not a known app, and new apps are not allowed",
                    clean(&text, 60)
                );
                self.record_failure(&pending, &msg);
                return self.decide(now);
            }
            let request = launch_request(
                &format!("the top search result for {}", quoted_text(&text, 60)),
                &self.current.screen.app_bundle_id,
            );
            let answered = after.as_ref().and_then(|l| l.approved.as_ref());
            if !answers(answered, &request) {
                let request = self.stamped(request, &gate, Stage::Return, &pending.exec);
                let action = pending.action.clone();
                let source = pending.source;
                let prepared = Ok(Prepared::FirstUse {
                    pending,
                    first: None,
                    request,
                    then: risk,
                });
                return self.dispatch(now, &action, source, prepared);
            }
        }
        match (risk, after) {
            (Some(request), _) => self.ask_confirm(now, pending, request, None, None),
            (None, Some(look)) if !self.as_asked(&look.pending) => self.look_again(now, look),
            (None, _) => self.execute(now, pending),
        }
    }

    /// Sends a runner command through [`TypedState::emit`], the one place one leaves the
    /// session (twelfth review; thirteenth review: enforced by [`Out`], see `crate::act`).
    fn emit(&mut self, cmd: RunnerCommand, pending: Option<&Pending>) -> Out {
        // Twenty-fourth review (R24): a sent command is progress — a new stretch for the
        // stale-screen guard's looks and failures.
        self.stale_looks = 0;
        self.stale_failures = 0;
        self.left_app = None;
        self.act
            .emit(cmd, pending, &self.current.screen.app_bundle_id)
    }

    /// The refusal of an action whose every tap point is covered (sixth and seventh
    /// reviews), naming the target and what covers it from the prompt-safe screen: another
    /// listed element, a bar, the keyboard, or an unlisted node by its label.
    fn covered_message(&self, c: Covered) -> String {
        if c.by == CoveredBy::OutOfView {
            return format!(
                "not done: {} is covered by the edge of its list: a tap there would land beside the list, so nothing was sent; scroll first",
                self.element_name(c.target)
            );
        }
        format!(
            "not done: {} is covered by {}: a tap there could land on it instead, so nothing was sent; choose another control or scroll first",
            self.element_name(c.target),
            self.cover_name(c.by)
        )
    }

    /// `element 3 (Pay)` from the prompt-safe screen.
    fn element_name(&self, i: u32) -> String {
        self.current.safe.get(i).map_or_else(
            || format!("element {i}"),
            |e| {
                let label = clean(&e.label, 60);
                if label.is_empty() {
                    format!("element {i} ({})", e.role.as_str())
                } else {
                    format!("element {i} ({label})")
                }
            },
        )
    }

    /// What covers a point, in words.
    fn cover_name(&self, by: CoveredBy) -> String {
        match by {
            CoveredBy::Control(i) => self.element_name(i),
            CoveredBy::Bar(bar) => bar.name().to_owned(),
            CoveredBy::OutOfView => "the edge of its list".to_owned(),
            CoveredBy::Keyboard => "the keyboard".to_owned(),
            CoveredBy::Inner(n) => match self.node_label(n) {
                Some(l) => format!("a control inside it labelled \"{l}\""),
                None => "an unlabelled control inside it".to_owned(),
            },
            CoveredBy::Node(n) => match self.node_label(n) {
                Some(l) => format!("an element labelled \"{l}\""),
                None => "an unlabelled element".to_owned(),
            },
        }
    }

    /// The prompt-safe label of raw node `n`, if it has one.
    fn node_label(&self, n: u32) -> Option<String> {
        self.current
            .nodes
            .iter()
            .find(|r| r.node == n)
            .and_then(|r| r.label.as_deref())
            .map(|l| self.safe_text(l, 60))
            .filter(|l| !l.trim().is_empty())
    }

    /// The refusal of a `tap_point` that does not resolve to one listed control.
    fn point_message(&self, action: &Action, e: PointError) -> String {
        let at = match action {
            Action::TapPoint { x, y } => format!("({:.0}%, {:.0}%)", x * 100.0, y * 100.0),
            _ => "the point".to_owned(),
        };
        match e {
            PointError::Keyboard => format!(
                "not done: {at} is not a listed control: it is on the keyboard; use `type` to enter text; Jarvis does not tap keys"
            ),
            PointError::Covered(c) => self.covered_message(c),
        }
    }

    /// The look after typing a search on the home screen, before its held-back Return:
    /// results can load after the first look, so the Return waits until two looks in a row
    /// show the same result labels (at most [`MAX_SETTLE_LOOKS`] more looks).
    fn on_settle(&mut self, now: u64, settle: Settle) -> Out {
        let Settle {
            pending,
            field,
            labels,
            looks,
        } = settle;
        let fresh = self.result_labels();
        // Top layer: still the launcher the text was typed in (SpringBoard or Spotlight).
        let still_home = is_launcher(&self.current.screen.app_bundle_id)
            && self
                .current
                .screen
                .app_bundle_id
                .trim()
                .eq_ignore_ascii_case(pending.bound.app_bundle_id.trim());
        if still_home && fresh == labels {
            return self.press_held_return(now, *pending, field);
        }
        if !still_home || looks >= MAX_SETTLE_LOOKS {
            let msg = if still_home {
                "not done: Return was not pressed: the search results kept changing"
            } else {
                prompt::RESULT_RETURN_HELD
            };
            self.record_failure(&pending, msg);
            return self.decide(now);
        }
        let purpose = ObservePurpose::Settle(Box::new(Settle {
            pending: pending.clone(),
            field,
            labels: fresh,
            looks: looks.saturating_add(1),
        }));
        match self.look_chosen(Chosen::SearchSettle, purpose, false) {
            Some(out) => out,
            None => {
                self.record_failure(&pending, prompt::RESULT_RETURN_HELD);
                self.decide(now)
            }
        }
    }

    /// Compares the screen after an action with the one before it.
    ///
    /// Run 146: a screen that shows no change yet is not concluded on from one reading (the
    /// time between the action and this look was only the runner's overhead): once per
    /// action, the session waits [`VERIFY_SETTLE_MS`] and looks again ([`Self::verify_settle`];
    /// not a step, not a model call; the history shows the final result only). Not for a
    /// scroll or swipe (the content moves with the drag itself, so a later look cannot show a
    /// scroll the first did not, and the end of a list — common — would cost the wait every
    /// time) nor for typing (its own check, [`Self::verify_typing`]).
    fn verify(&mut self, now: u64, mut pending: Pending) -> Out {
        if let Some(check) = pending.check.take() {
            return self.verify_typing(now, pending, check);
        }
        if let Some(check) = pending.clear.take() {
            return self.verify_clear(now, pending, check);
        }
        match pending.secret.take() {
            Some(SecretStep::Focus { field }) => {
                return self.after_secret_focus(now, pending, field)
            }
            Some(SecretStep::Fill(sign_in)) => return self.after_fill(now, pending, sign_in),
            None => {}
        }
        if let Some(what) = pending.sheet {
            return self.after_sheet(now, pending, what);
        }
        self.conclude(now, pending, false)
    }

    /// What became of a step, now that its look is in. `known`: its field was read back and
    /// shows that it was done (or that it cannot be told there): no other change is needed.
    fn conclude(&mut self, now: u64, mut pending: Pending, known: bool) -> Out {
        // Return is judged by what it changed since the typing (the screen it was gated on),
        // not since the step was chosen: the typed text alone is no sign that it did anything.
        let is_return = pending.stage == Stage::Return;
        let base = if is_return {
            &pending.bound
        } else {
            &pending.before
        };
        let mut changed = diff(base, &self.current.screen).changed;
        // A search sends nothing that could be missing. Where the list follows the typing, its
        // Return only puts the keyboard away.
        let field = pending.gate.element().and_then(|i| pending.bound.get(i));
        let searches = field.is_some_and(|e| e.role == jarvis_proto::Role::SearchField)
            && pending.bound.cues.return_key_type.as_deref() == Some("search");
        let risky = is_return && !searches && self.tried_step(&pending).risk != RiskCategory::None;
        let left = self.left_by_return(&pending);
        if risky && left == Some(Left::AsItWas) {
            // The whole text is still in its field: only something else on the screen (more
            // than the keyboard going away) says that it was sent.
            let field = pending.sends.as_ref().map(|(field, _)| *field);
            changed = changed_beside(base, &self.current.screen, field);
        }
        // A page that moved under a scroll, and a field that has the keyboard after a tap on
        // it, may show nothing else that is different.
        match &pending.action {
            Action::Scroll { .. } | Action::Swipe { .. } => {
                changed |= self.current.position != pending.position;
            }
            Action::Tap { element } if !changed && self.has_keyboard(&pending, *element) => {
                changed = true;
                pending.note = Some(prompt::FIELD_FOCUSED);
            }
            Action::OpenApp { .. } if !changed && !pending.expect_change => {
                pending.note = Some(prompt::OPEN_ALREADY);
            }
            _ => {}
        }
        let must_show = !known && (pending.expect_change || pending.unanswered);
        let new_line = left == Some(Left::OneLineMore);
        if must_show && !changed && !new_line && !pending.settle_looked && settles(&pending) {
            pending.settle_looked = true;
            if let Some(out) = self.verify_settle(&pending) {
                return out;
            }
        }
        // A Return that nothing risky hangs on (no send, no purchase): that it changed
        // nothing is told, but the text is in its field, and that is what can be seen.
        if is_return && !risky && !pending.unanswered && (new_line || !changed) {
            pending.note = Some(if new_line {
                prompt::RETURN_NEW_LINE
            } else {
                prompt::RETURN_IDLE
            });
        } else if new_line {
            self.record_failure(&pending, prompt::RESULT_RETURN_NEW_LINE);
            return self.decide(now);
        } else if pending.unanswered && !known {
            self.record_unanswered(&pending, changed);
            return self.decide(now);
        } else if must_show && !changed {
            let msg = match pending.action {
                Action::Scroll { .. } | Action::Swipe { .. } => prompt::RESULT_SCROLL_END,
                _ if is_return => prompt::RESULT_RETURN_NO_EFFECT,
                _ => prompt::RESULT_NO_CHANGE,
            };
            self.record_unseen(&pending, msg);
            return self.decide(now);
        }
        let is = &self.current.safe;
        let change = describe_change(&pending.action, &pending.before_safe, is);
        let own_change = describe_own_change(&pending.action, &pending.before_safe, is);
        let mut remark = String::new();
        let unsent = pending.note.is_none() && left_unsent(&pending.action, &change);
        let here = place(is);
        if here != place(&pending.before_safe) && !is_launcher(&is.app_bundle_id) {
            if let Some(last) = self.read.get(&here) {
                remark.push_str(&describe_return(last, is));
            }
        }
        if let Some(note) = pending.note {
            remark.push_str("; ");
            remark.push_str(note);
        }
        remark.push_str(&self.went_round(&pending));
        self.record_success(&pending, prompt::RESULT_OK, Some(change), remark);
        self.history.mark_own_change(own_change);
        let typed = matches!(&pending.action, Action::Type { text, .. } if !text.trim().is_empty());
        let form_waits = typed.then(|| self.with_form(|form| form.waits_for()));
        self.history.mark_unsent(unsent, form_waits.flatten());
        self.note_set_switch(&pending);
        if pending.unseen && !(is_return && changed) {
            let what = clean(&pending.described, 120);
            self.evidence.unchecked(&what, self.current.screen.clone());
        }
        self.decide(now)
    }

    /// Whether the text input a step chose as element `i` has the keyboard now.
    fn has_keyboard(&self, pending: &Pending, i: u32) -> bool {
        let field = pending.before.get(i).filter(|e| e.role.is_text_input());
        field
            .and_then(|e| self.current.screen.find_by_fingerprint(e.fingerprint))
            .is_some_and(|e| e.focused)
    }

    /// What Return left in the field it was pressed in (`None`: something else, or the step
    /// was no Return, or the field is gone).
    fn left_by_return(&self, pending: &Pending) -> Option<Left> {
        let (field, before) = pending.sends.as_ref()?;
        let screen = &self.current.screen;
        if pending.stage != Stage::Return
            || before.trim().is_empty()
            || !screen
                .app_bundle_id
                .eq_ignore_ascii_case(&pending.bound.app_bundle_id)
        {
            return None;
        }
        let now = self.exact_value(screen.find_by_fingerprint(*field)?)?;
        let lines = |s: &str| s.chars().filter(|c| *c == '\n').count();
        if now == *before {
            Some(Left::AsItWas)
        } else if now.split_whitespace().eq(before.split_whitespace())
            && lines(&now) > lines(before)
        {
            Some(Left::OneLineMore)
        } else {
            None
        }
    }

    /// Run 146: the settle wait before the one more verify look, when a look is allowed now
    /// (R24: a look the session chooses, refused while a place on the screen has a source
    /// not allowed into it at the observe kind; the wait is such an input too, so the check
    /// is made before it is sent). `None`: no wait, no look, no question — the caller
    /// concludes on the reading in hand.
    fn verify_settle(&mut self, pending: &Pending) -> Option<Out> {
        if self.restricted() {
            return None;
        }
        self.state = State::AwaitingVerifyWait {
            pending: Box::new(pending.clone()),
        };
        Some(self.emit(
            RunnerCommand::Wait {
                ms: VERIFY_SETTLE_MS,
            },
            None,
        ))
    }

    /// The runner's reply to the settle wait before the one more verify look: look, through
    /// the chosen-look gate ([`Self::look_chosen`]; refused, the first reading concludes). A
    /// failed wait changes nothing; a refusal because the phone is locked is a lock during
    /// the verify look.
    fn on_verify_wait(
        &mut self,
        now: u64,
        pending: Box<Pending>,
        event: Event,
        state: &str,
    ) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            let state = State::AwaitingVerifyWait { pending };
            return self.interrupt(now, state, LockSignal::Reply, false);
        }
        let purpose = ObservePurpose::Verify(pending.clone());
        match self.look_chosen(Chosen::VerifySettle, purpose, false) {
            Some(out) => out,
            None => self.verify(now, *pending),
        }
    }

    /// The exact screen an action is tried on. For a scroll that includes how far the page is
    /// scrolled: in a text taller than the screen nothing else tells one place from another.
    fn place_for(&self, action: &Action) -> u64 {
        match action {
            Action::Scroll { .. } | Action::Swipe { .. } => {
                self.current.hash ^ self.current.position
            }
            _ => self.current.hash,
        }
    }

    /// `action` on the current screen as the circle rule knows it.
    fn chosen_step(&self, action: &Action) -> Option<Step> {
        Step::of(action, &self.current.screen, &self.config.tools)
    }

    /// Ends the session when the model, warned twice that it goes round in circles
    /// (`crate::rounds`), begins another round; `None` otherwise.
    fn round_check(&mut self, now: u64, action: &Action, source: Source) -> Option<Out> {
        if source != Source::Model || self.rounds.warnings() < 2 {
            return None;
        }
        if !self.rounds.again(&self.chosen_step(action)?) {
            return None;
        }
        let circle = self.rounds.circle()?;
        let summary = match circle.steps.as_slice() {
            [_] => format!(
                "Stuck: {} was chosen again after {} repetitions and two warnings.",
                describe(action, &self.current.safe),
                circle.times
            ),
            steps => format!(
                "Stuck: the same {} steps were chosen again after {} rounds and two warnings: {}.",
                steps.len(),
                circle.times,
                prompt::steps_list(steps)
            ),
        };
        self.log_step(action, false);
        Some(self.finish(now, OutcomeStatus::Failed, &summary))
    }

    /// Notes a step that worked in the rounds of the task (`crate::rounds`): the words behind
    /// its result when the task goes round in circles with it, else none.
    fn went_round(&mut self, pending: &Pending) -> String {
        let here = self.place_for(&pending.action);
        if let Some(key) = self.last_try.as_ref().filter(|k| k.0 != here) {
            if let Some(tries) = self.tries.get_mut(key) {
                tries.worked = true;
            }
        }
        let step = Step::of(&pending.action, &pending.before, &self.config.tools);
        let Some(mut step) = step.filter(|_| pending.source == Source::Model) else {
            return String::new();
        };
        // A control whose own value changed is a stepper on its way to a value, or a switch.
        // One that is only switched to and fro comes back to an equal screen: the tries there
        // are counted.
        let changed = |e: &Element| {
            let now = self.current.screen.find_by_fingerprint(e.fingerprint);
            !e.role.is_text_input() && now.is_some_and(|now| now.value != e.value)
        };
        let target = pending.action.element().and_then(|i| pending.before.get(i));
        if target.is_some_and(changed) && self.rounds.knows(&step) {
            return String::new();
        }
        // What deletes takes something away each time.
        step.again |= self.tried_step(pending).risk == RiskCategory::Delete;
        let before = pending.before_safe.clone();
        self.next_round(step, &pending.described, before, &pending.action)
            .unwrap_or_default()
    }

    /// One more `step` was carried out, chosen on the screen `before`. A task that went on with
    /// it starts counting anew; one that goes round in circles is warned at [`REPEAT_WARN`]
    /// and, for the last time, at [`REPEAT_FINAL`] rounds (then the words for the result).
    fn next_round(
        &mut self,
        step: Step,
        described: &str,
        before: Arc<CompactScreen>,
        action: &Action,
    ) -> Option<String> {
        let what = described.to_owned();
        let chosen_on = Arc::clone(&before);
        if self.rounds.took(step, what, before, &self.current.screen) {
            // What works on this screen may come again in the next round of a task that goes
            // on. What did nothing here stays counted: it will do nothing again.
            for tries in self.tries.values_mut().filter(|t| t.worked) {
                tries.times = tries.times.min(1);
            }
            self.stuck_hinted = false;
            return None;
        }
        let circle = self.rounds.circle()?;
        let times = circle.times;
        let last = match self.rounds.warnings() {
            0 if times >= REPEAT_WARN => false,
            1 if times >= REPEAT_FINAL.max(self.asked_times) => true,
            _ => return None,
        };
        let (note, words) = match circle.steps.as_slice() {
            [one] => {
                let now = &self.current.safe;
                let since = describe_change_since(action, &chosen_on, circle.since, now);
                let note = prompt::repeat_note(one, times, &since, last);
                (note, format!(" (done {times} times in a row)"))
            }
            steps => {
                let since = describe_change(&Action::Look, circle.since, &self.current.safe);
                let note = prompt::round_note(steps, times, &since, last);
                let n = steps.len();
                (note, format!(" (round {times} of the same {n} steps)"))
            }
        };
        self.notes.push(note);
        self.rounds.warned();
        Some(words)
    }

    fn record_success(
        &mut self,
        pending: &Pending,
        result: &str,
        change: Option<String>,
        remark: String,
    ) {
        self.replans = 0;
        // A step that had nothing to change shows nothing: it neither takes back a decline
        // or a failure nor ends a row of failures (`crate::evidence`).
        let weight = self.shows(pending, pending.expect_change);
        self.evidence.worked(weight);
        self.sheet_expected = false;
        self.history.add(Entry {
            action: pending.described.clone(),
            result: result.to_owned(),
            change,
            own_change: None,
            remark,
            unsent: false,
            form_waits: None,
            replayed: pending.source == Source::Replay,
        });
        if weight != Weight::Nothing {
            self.budget.record_success();
        }
        self.log_step(&pending.action, true);
        let from = screen_hash(&pending.before);
        if pending.source == Source::Model && from != self.current.hash {
            let did = self.left.entry(from).or_default();
            did.retain(|d| *d != pending.described);
            did.push(pending.described.clone());
        }
        let place = (!pending.places.is_empty()).then(|| place_key(&pending.places));
        self.step_learned(pending, place);
    }

    fn record_failure(&mut self, pending: &Pending, result: &str) {
        let told = clean(&in_words_for(pending, result), 120);
        let step = self.tried_step(pending);
        self.evidence
            .failed(format!("{} -> {told}", pending.described), &step);
        self.budget.record_failure();
        self.recorder.step_failed();
        self.did_not_work(pending, result);
    }

    /// A step that never got as far as being carried out speaks against a `done` too (`what`: the
    /// step and how it went).
    fn no_use(&mut self, action: &Action, what: String) {
        let screen = &self.current.screen;
        let tool = match action {
            Action::CallTool { name, .. } => self.config.tools.iter().find(|t| t.name == *name),
            _ => None,
        };
        let risk = classify_from(action, screen, tool, self.current.source);
        let step = tried(action, Stage::Whole, risk, screen);
        self.evidence.failed(what, &step);
    }

    /// A step that was carried out and changed nothing on the looks after it: a failure as long
    /// as no later look shows a change (`crate::evidence`, a step whose effect shows late).
    fn record_unseen(&mut self, pending: &Pending, result: &str) {
        if matches!(pending.action, Action::Scroll { .. } | Action::Swipe { .. }) {
            // Reaching the end of a list is information, not a failed attempt.
            self.evidence.at_its_end(before(pending));
        } else {
            let what = clean(&pending.described, 120);
            let step = self.tried_step(pending);
            let told = clean(&in_words_for(pending, result), 120);
            self.evidence.unseen(&what, &told, before(pending), step);
            self.recorder.step_failed();
        }
        self.did_not_work(pending, result);
    }

    /// What a step that did not work, or not visibly, has in common: told as such.
    fn did_not_work(&mut self, pending: &Pending, result: &str) {
        self.replans = 0;
        self.not_submitted(pending);
        self.sheet_expected = false;
        self.tell(pending, result);
        self.log_step(&pending.action, false);
        if pending.source == Source::Replay {
            self.diverge("a saved step did not work");
        }
    }

    /// The Return of a `type … submit` was not carried out, or nobody knows: the text that is
    /// in the field is not typed again by the same step.
    fn not_submitted(&mut self, pending: &Pending) {
        if pending.stage != Stage::Whole {
            if let Some(typed) = &mut self.in_field {
                typed.unsent = true;
            }
        }
    }

    /// A step that did part of what it was to do (`result` says how far it came): the task goes
    /// on, but a `done` right after it is not a success.
    fn record_partial(&mut self, pending: &Pending, result: &str) {
        self.replans = 0;
        let step = self.tried_step(pending);
        let how = clean(result, 120);
        self.evidence
            .failed(format!("{} -> {how}", pending.described), &step);
        self.tell(pending, result);
        self.budget.record_success();
        self.evidence.row_ended();
        self.log_step(&pending.action, true);
        self.result_unknown = true;
        if pending.source == Source::Replay {
            self.diverge("a saved step was done only in part");
        }
    }

    fn log_step(&mut self, action: &Action, ok: bool) {
        self.log_steps.push(LogStep {
            action: action.name().to_owned(),
            app: self.current.screen.app_bundle_id.clone(),
            ok,
        });
    }

    /// Text safe for a prompt from a source the screen sanitiser did not see (tool output,
    /// flow labels): profile values masked, secrets redacted, sanitised.
    fn safe_text(&self, text: &str, max_chars: usize) -> String {
        clean(&mask(text, &self.memory.profile), max_chars)
    }

    /// Text safe for the persistent log: profile values masked, secrets redacted.
    fn log_text(&self, text: &str) -> String {
        redact(&mask(text, &self.memory.profile))
    }

    fn finish(&mut self, now: u64, status: OutcomeStatus, summary: &str) -> Out {
        let outcome = Outcome {
            status,
            summary: clean(summary, MAX_SUMMARY_CHARS),
            steps: self.budget.steps(),
            duration_ms: if self.started {
                self.budget.elapsed_ms(now)
            } else {
                0
            },
        };
        if self.started {
            self.update_memory(now, &outcome);
        }
        self.state = State::Finished(outcome.clone());
        Out::finished(outcome)
    }

    /// Stores the learned flow, flow statistics and the log entry.
    fn update_memory(&mut self, now: u64, outcome: &Outcome) {
        for first in &self.approved_uses {
            match first {
                FirstUse::App(app) => self.memory.approve_app(app),
                FirstUse::Site(host) => self.memory.approve_site(host),
                FirstUse::Tool(name) => self.memory.approve_tool(name),
                FirstUse::UnreadableSite => false,
            };
        }
        // Read before the recording is used up below.
        let private = self.recorder.is_private();
        self.learn_from_run(outcome.status, &outcome.summary);
        // The clock of the events measures this run and says nothing about another one.
        let started_ms = match self.task.asked_ms {
            0 => self.started_ms,
            asked => asked,
        };
        let entry = LogEntry {
            task: self.log_text(&self.task.text),
            steps: std::mem::take(&mut self.log_steps),
            outcome: outcome.status,
            summary: self.log_text(&outcome.summary),
            started_ms,
            finished_ms: started_ms.saturating_add(now.saturating_sub(self.started_ms)),
            lock_waits: self.lock_waits,
            locked_ms: self.locked_total_ms,
            origin: Some(self.task.origin),
            plain: self.task.asked_ms > 0 && self.config.skill.is_none() && !private,
        };
        self.memory.log.push(entry);
    }
}

/// A question as the owner sees it: `place` ([`Session::question_place`]) on a line of its own
/// before the model's text, so that no length of that text moves it out of sight.
fn asked_in(place: Option<&str>, question: &str) -> String {
    match place {
        Some(p) => {
            format!("Jarvis is in {p}; what you answer may be entered there.\n{question}")
        }
        None => question.to_owned(),
    }
}

/// Review pass 35 (F4): whether a paired device may approve `request` (the hub's rule,
/// `jarvis_remote::remotely_approvable` and `phone_only`): not a phone-only request, and no
/// category of `NEVER_REMOTE_APPROVE`.
fn remotely_approvable(request: &ConfirmRequest) -> bool {
    !request.phone_only && !jarvis_safety::NEVER_REMOTE_APPROVE.contains(&request.category)
}

fn category_name(c: RiskCategory) -> &'static str {
    match c {
        RiskCategory::None => "harmless",
        RiskCategory::SendMessage => "send-message",
        RiskCategory::Payment => "payment",
        RiskCategory::Purchase => "purchase",
        RiskCategory::Delete => "delete",
        RiskCategory::PublicPost => "public-post",
        RiskCategory::AccountChange => "account-change",
        RiskCategory::SystemSetting => "system-setting",
        RiskCategory::Credential => "credential",
        RiskCategory::Unverified => "unverified",
        RiskCategory::Call => "call",
        RiskCategory::FirstUse => "first-use",
    }
}

/// `text`'s words, lower-cased and joined by single spaces.
fn words(text: &str) -> String {
    text.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether two display names read the same: capitals, look-alike letters and invisible
/// characters aside.
fn same_name(a: &str, b: &str) -> bool {
    fn read(s: &str) -> impl Iterator<Item = char> + '_ {
        let shown = s.trim().chars().filter(|c| !is_invisible(*c));
        shown.map(fold_char)
    }
    read(a).eq(read(b))
}

/// `config.known_apps`, then each app rule that carries a display name and whose prefix is a
/// whole bundle id (at least two dot-separated parts, no wildcard) and is not known yet.
///
/// What an app is called here is what `open_app` finds it by, what makes an icon a known one
/// and what the questions say, and the name of a rule can come from a file that somebody else
/// made. So an app of the catalog has the catalog's name, and a name that is another app's (of
/// this list, or of the catalog, aliases included) is left out: "WhatsApp" never opens
/// Telegram. A denied app keeps the name of its rule: every app called so is refused
/// ([`check_app_name`]).
fn named_apps(config: &SessionConfig) -> Vec<AppInfo> {
    // Front app: the runner's synthetic id for an app it cannot identify is never a known
    // app (no name, nothing to launch), whatever the shell passes.
    let mut apps: Vec<AppInfo> = config
        .known_apps
        .iter()
        .filter(|a| !is_unidentified_app(&a.bundle_id))
        .cloned()
        .collect();
    for rule in &config.policy.app_rules {
        let Some(name) = rule
            .name
            .as_deref()
            .map(str::trim)
            .filter(|n| !n.is_empty())
        else {
            continue;
        };
        let id = rule.bundle_id_prefix.trim();
        let whole =
            id.split('.').count() >= 2 && id.split('.').all(|p| !p.is_empty()) && !id.contains('*');
        let is_it = |other: &str| other.trim().eq_ignore_ascii_case(id);
        if !whole || apps.iter().any(|a| is_it(&a.bundle_id)) {
            continue;
        }
        if check_app(&config.policy, id).is_denied() {
            apps.push(AppInfo::new(id, name));
            continue;
        }
        let listed = config.catalog.iter().find(|a| is_it(&a.bundle_id));
        let app = listed.map_or_else(
            || AppInfo::new(id, name),
            |a| AppInfo::new(a.bundle_id.trim(), a.name.trim()),
        );
        let is_called = |a: &CatalogApp| {
            let mut names = std::iter::once(&a.name).chain(&a.aliases);
            names.any(|n| same_name(n, &app.name))
        };
        let taken = apps.iter().any(|a| same_name(&a.name, &app.name))
            || config
                .catalog
                .iter()
                .any(|a| !is_it(&a.bundle_id) && is_called(a));
        if !taken {
            apps.push(app);
        }
    }
    apps
}

/// Fifteenth review (F5): whether `next`, the command after a plan's first one, types into
/// the field that first command (a focusing tap) was meant to focus: a `type`'s text or a
/// `clear`'s Deletes on an element.
fn types_after_focus_tap(action: &Action, next: &RunnerCommand) -> bool {
    matches!(
        action,
        Action::Type {
            element: Some(_),
            ..
        } | Action::Clear { .. }
    ) && matches!(
        next,
        RunnerCommand::TypeText { .. }
            | RunnerCommand::PressKey {
                key: Key::Delete,
                ..
            }
    )
}

/// How the step `gate` (the part `stage` of it, of risk `risk`, on `screen`) is recognised
/// when it is tried again (`crate::evidence`). Return is recognised by its risk alone (the
/// Send button does the same); typing by its field and text.
fn tried(gate: &Action, stage: Stage, risk: RiskCategory, screen: &CompactScreen) -> Tried {
    let key = match gate {
        Action::Type { text, .. } if stage == Stage::Return || text.is_empty() => None,
        Action::Type { element, text, .. } => step_key(
            &Action::Type {
                element: *element,
                text: text.clone(),
                submit: false,
            },
            screen,
        ),
        other => step_key(other, screen),
    };
    Tried {
        key,
        risk,
        app: match gate {
            Action::CallTool { name, .. } => Tried::tool(name),
            _ => screen.app_bundle_id.clone(),
        },
    }
}

/// The text input that has the focus.
fn focused_input(screen: &CompactScreen) -> Option<&jarvis_proto::Element> {
    let mut inputs = screen.elements.iter().filter(|e| e.role.is_text_input());
    inputs.find(|e| e.focused)
}

/// `result` as it is told of `pending`: a Return that had nothing to type says nothing about a
/// text.
fn in_words_for<'a>(pending: &Pending, result: &'a str) -> Cow<'a, str> {
    match &pending.action {
        Action::Type { text, .. } if text.is_empty() => Cow::Owned(prompt::of_return_alone(result)),
        _ => Cow::Borrowed(result),
    }
}

/// Whether pressing `e` a second time puts it back where it was: a switch, or another control
/// that shows on or off as its value (a checkbox).
fn toggles(e: &Element) -> bool {
    let on_or_off = |v: &str| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "0" | "1" | "on" | "off" | "true" | "false" | "checked" | "unchecked"
        )
    };
    e.role == jarvis_proto::Role::Switch
        || (!e.role.is_text_input() && e.value.as_deref().is_some_and(on_or_off))
}

/// The screen `pending` was done on, to see later whether it changed anything.
fn before(pending: &Pending) -> Before {
    if pending.stage != Stage::Return {
        return before_it_ran(pending);
    }
    Before {
        screen: pending.bound.clone(),
        holds: pending.sends.as_ref().map(|(field, _)| *field),
        becomes: None,
        goes_home: false,
    }
}

/// The same for a step that is no Return, also when it was given back. Of a typing or a deletion
/// the focusing tap may have run: that the field has the keyboard now does not say that its text
/// is another one.
fn before_it_ran(pending: &Pending) -> Before {
    let field = focus_target(pending).and_then(|i| pending.before.get(i));
    Before {
        screen: pending.before.clone(),
        holds: field.map(|e| e.fingerprint),
        becomes: match &pending.gate {
            Action::Type { text, .. } if !text.is_empty() => Some(text.clone()),
            Action::Clear { .. } => Some(String::new()),
            _ => None,
        },
        goes_home: matches!(pending.action, Action::PressHome),
    }
}

/// The field a step taps before it types, deletes or presses Return in it.
fn focus_target(pending: &Pending) -> Option<u32> {
    match &pending.gate {
        Action::Type { element, .. } => *element,
        Action::Clear { element } => Some(*element),
        Action::Tap { element } if pending.only_return => Some(*element),
        _ => None,
    }
}

/// Whether no text input of `screen` but the one with fingerprint `fp` has focus (none
/// focused: focus not readable, not refused).
fn focus_is(screen: &CompactScreen, fp: u64) -> bool {
    screen
        .elements
        .iter()
        .filter(|e| e.focused && e.role.is_text_input())
        .all(|e| e.fingerprint == fp)
}

/// The raw tree's shape of `cur` (see [`Session::tree`]).
fn tree_of(cur: &Current) -> ScreenTree<'_> {
    ScreenTree {
        sources: &cur.sources,
        parents: &cur.parents,
        ends: &cur.ends,
        bars: match cur.source {
            ScreenSource::Typed | ScreenSource::Incomplete => &cur.bars,
            ScreenSource::RunnerText => &[],
        },
        // Occluders only ever refuse more, so runner text keeps them (without what gives
        // way, see [`Session::ingest`]).
        nodes: &cur.nodes,
        inputs: &cur.inputs,
    }
}

/// The raw node (index in the digest's order) `e`, an element of `cur.screen`, was listed
/// from.
fn source_of(cur: &Current, e: &Element) -> Option<u32> {
    let pos = usize::try_from(e.index).ok()?.checked_sub(1)?;
    cur.sources.get(pos).copied()
}

/// Whether two frames are the same within [`PLAN_FRAME_TOLERANCE`].
fn near_frame(a: jarvis_proto::Rect, b: jarvis_proto::Rect) -> bool {
    let t = PLAN_FRAME_TOLERANCE;
    (a.x - b.x).abs() <= t
        && (a.y - b.y).abs() <= t
        && (a.width - b.width).abs() <= t
        && (a.height - b.height).abs() <= t
}

/// Stale-screen guard: whether `a` on the planned-on look `old` and `b` on the fresh look
/// `new` are the same control: listed at the same number, from the same raw node (the
/// approval path's binding A3), with the same identity, role, texts and states (focus
/// aside: the plan is made again on the fresh look, which taps an unfocused field), and a
/// frame within [`PLAN_FRAME_TOLERANCE`].
fn same_control(old: &Current, a: &Element, new: &Current, b: &Element) -> bool {
    a.index == b.index
        && source_of(old, a) == source_of(new, b)
        && a.fingerprint == b.fingerprint
        && a.role == b.role
        && a.label == b.label
        && a.value == b.value
        && a.placeholder == b.placeholder
        && a.enabled == b.enabled
        && a.selected == b.selected
        && a.secure == b.secure
        && near_frame(a.frame, b.frame)
}

/// Stale-screen guard: whether what lies under `p` is the same on both looks: every drawn
/// raw node containing `p` (the keyboard's included), in node order, with the same node
/// number, role, label, text bit and keyboard bit, and a frame within
/// [`PLAN_FRAME_TOLERANCE`]. An alert, sheet, banner or overlay that appears over the point
/// adds nodes there; content that scrolled or moved under it changes them.
fn same_under(old: &Current, new: &Current, p: Point) -> bool {
    let under = |c: &Current| {
        c.nodes
            .iter()
            .filter(|n| n.frame.contains(p))
            .cloned()
            .collect::<Vec<RawNode>>()
    };
    let (a, b) = (under(old), under(new));
    a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| {
            x.node == y.node
                && x.role == y.role
                && x.label == y.label
                && x.text == y.text
                && x.keyboard == y.keyboard
                && near_frame(x.frame, y.frame)
        })
}

/// Whether `action` touches or reads the foreground app (leaving it does not).
fn uses_foreground_app(action: &Action) -> bool {
    matches!(
        action,
        Action::Tap { .. }
            | Action::LongPress { .. }
            | Action::Type { .. }
            | Action::Clear { .. }
            | Action::Scroll { .. }
            | Action::Swipe { .. }
            | Action::TapPoint { .. }
            | Action::Look
    )
}

/// The control `action` acts on, on `screen`: its element; for `type` without one, the
/// focused text input; for `tap_point`, the smallest element under the point.
fn action_target<'a>(action: &Action, screen: &'a CompactScreen) -> Option<&'a Element> {
    match action {
        Action::Type { element: None, .. } => screen
            .elements
            .iter()
            .find(|e| e.focused && e.role.is_text_input()),
        Action::TapPoint { x, y } => {
            // The smallest control containing the point (sixth review), else the smallest
            // element there.
            let p = denormalize(*x, *y, screen.size);
            control_at(p, screen, None).ok().flatten().or_else(|| {
                screen
                    .elements
                    .iter()
                    .filter(|e| e.frame.contains(p))
                    .min_by(|a, b| a.frame.area().total_cmp(&b.frame.area()))
            })
        }
        other => other.element().and_then(|i| screen.get(i)),
    }
}

/// The first screen point the planned commands touch (a tap, long press or drag start).
fn planned_point(exec: &Exec) -> Option<Point> {
    let Exec::Runner(queue) = exec else {
        return None;
    };
    queue.iter().find_map(|c| match c {
        RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => {
            Some(Point::new(*x, *y))
        }
        RunnerCommand::Swipe { from, .. } => Some(*from),
        _ => None,
    })
}

/// Whether an empty value of `e` means that it is empty: it shows a text now, or it is of a
/// kind that shows its placeholder when empty. Any other input without a value may just not
/// say what it holds.
fn shows_its_text(e: &Element) -> bool {
    e.value.is_some() || e.placeholder.is_some() || e.role == jarvis_proto::Role::SearchField
}

/// Whether the runner refused a later piece of the text `pending` types, with `queue` still to
/// come: the pieces before it are in the field.
fn typed_in_part(pending: &Pending, queue: &VecDeque<RunnerCommand>) -> bool {
    let pieces = queue
        .iter()
        .filter(|c| matches!(c, RunnerCommand::TypeText { .. }))
        .count();
    let partly = |c: &TypeCheck| c.repairs == 0 && type_commands(&c.typed).len() > pieces + 1;
    pending.check.as_ref().is_some_and(partly)
}

/// `n` presses of Delete.
fn deletes(n: usize) -> VecDeque<RunnerCommand> {
    let press = RunnerCommand::PressKey {
        key: Key::Delete,
        expect: None,
    };
    std::iter::repeat_n(press, n).collect()
}

/// [`next_repair`] with the `keys` on screen instead of a text sent as a whole: a wrong end is
/// deleted as usual, what is missing is typed key by key. `None` when the keys cannot do it, the
/// last ones brought nothing, or more is missing than is typed this way.
///
/// The first key goes alone, to see that it does what it should before others follow. They go in
/// short rows with a look in between ([`by_keys`]), and the runner touches each only while it
/// lies where it was seen.
fn next_repair_by_keys(
    check: &mut TypeCheck,
    reading: &str,
    placeholder: Option<&str>,
    keys: &[TypingKey],
) -> Option<(VecDeque<RunnerCommand>, Came, Option<String>)> {
    if keys.is_empty() {
        return None;
    }
    let max = MAX_CLEAR_DELETES;
    let Repair::TypeRest(rest) = repair(
        &check.typed,
        check.prior.as_deref(),
        reading,
        placeholder,
        max,
    )?
    else {
        // (Deleting works as it is; only then the rest is typed.)
        let fix = next_repair(check, reading, placeholder).filter(|fix| fix.2.is_some())?;
        check.touching = Touching::Nothing;
        return Some(fix);
    };
    let missing = rest.chars().count();
    let came = (
        check.typed.chars().count().saturating_sub(missing),
        Reverse(0),
    );
    let first = !check.by_keys;
    let further = first || check.came.is_none_or(|last| came > last);
    check.refused &= !further;
    // iOS may have changed the keys just before one was refused.
    let again = check.touching == Touching::Refused && !check.refused;
    check.refused |= again;
    if !(further || check.turned > 0 || again) || (first && missing > MAX_BY_KEYS) {
        return None;
    }
    let next: String = rest.chars().take(if first { 1 } else { missing }).collect();
    let (taps, typed) = by_keys(&next, keys, check.turned)?;
    if first && check.turned == 0 {
        check.retyped = check.retyped.saturating_add(1);
    }
    if typed == 0 {
        // Other keys are brought up: the text stands where it stood.
        check.turned = check.turned.saturating_add(1);
        check.touching = Touching::Some;
        return Some((taps, came, Some(reading.to_owned())));
    }
    check.turned = 0;
    check.by_keys = true;
    check.touching = if typed == missing {
        Touching::Rest
    } else {
        Touching::Some
    };
    let shows = next
        .chars()
        .take(typed)
        .fold(reading.to_owned(), |mut s, c| {
            s.push(c);
            s
        });
    Some((taps, came, Some(shows)))
}

/// The next repair of a typing whose field shows `reading`: its commands, how far the text had
/// come before them ([`TypeCheck::came`]), and what the whole field is to show after them
/// when they only delete. `None` when there is no sure one, or the last one brought nothing.
fn next_repair(
    check: &TypeCheck,
    reading: &str,
    placeholder: Option<&str>,
) -> Option<(VecDeque<RunnerCommand>, Came, Option<String>)> {
    let prior = check.prior.as_deref();
    let typed = check.typed.chars().count();
    let type_text = |text: String| VecDeque::from(type_commands(&text));
    // Jarvis's own Deletes took more than they were to take: what was there comes back first.
    // Not when nothing at all is left, or more is gone than they can have taken: then the app
    // took the text away, and the old words are not to be typed into whatever comes next.
    if let (Some(_), Some((_, Reverse(sent)))) = (&check.keeps, check.came) {
        if let Some(lost) = prior
            .and_then(|p| p.strip_prefix(reading))
            .filter(|l| !l.is_empty() && !reading.is_empty() && l.chars().count() <= sent)
        {
            return Some((
                type_text(format!("{lost}{}", check.typed)),
                (0, Reverse(0)),
                None,
            ));
        }
    }
    let fix = repair(&check.typed, prior, reading, placeholder, MAX_CLEAR_DELETES)?;
    let (rest, wrong, keeps, queue) = match fix {
        Repair::TypeRest(rest) => (rest.chars().count(), 0, None, type_text(rest)),
        Repair::Redo {
            deletes: n,
            keeps,
            rest,
        } => (rest.chars().count(), n, Some(keeps), deletes(n)),
    };
    let came = (typed.saturating_sub(rest), Reverse(wrong));
    check
        .came
        .is_none_or(|last| came > last)
        .then_some((queue, came, keeps))
}

/// The name a home-screen label shows for its app: the label, or its part before the
/// first comma ("Wallet, 2 notifications"), cleaned for a message.
fn app_display_name(label: &str) -> String {
    let head = label.split(',').next().unwrap_or(label).trim();
    clean(if head.is_empty() { label } else { head }, 40)
}

/// Words of `jarvis_safety::ActionError::NotTextInput`.
const NOT_TEXT_INPUT: &str = "not a text input";

/// Whether a step typed a text that waits to be sent or submitted: without Return, and with
/// the text a button came up (Send). `change`: what the step changed (`crate::changes`). A
/// note keeps what is typed, and a search shows its results while one types: nothing waits
/// there.
fn left_unsent(action: &Action, change: &str) -> bool {
    matches!(action, Action::Type { text, submit: false, .. } if !text.trim().is_empty())
        && change.starts_with("field now \"")
        && change.contains("; new Button ")
}

/// The refusal for a home-screen tap on a denied app's icon, result or widget, naming the
/// app so the model does not try variants.
fn denied_launch_message(label: &str) -> String {
    let name = app_display_name(label);
    let shown = clean(label, 60);
    if shown == name {
        format!("{name} is on the deny list")
    } else {
        format!("\"{shown}\" would open {name}, which is on the deny list")
    }
}

/// The part of `action` that is planned and typed now: for the typing part of a `type …
/// submit` (`Stage::Typing`), the `type` without its Return, which is pressed after the
/// typed text checks out (`Session::gate_return`).
fn typing_part(action: &Action, stage: Stage) -> Action {
    match action {
        Action::Type {
            element,
            text,
            submit: true,
        } if stage == Stage::Typing => Action::Type {
            element: *element,
            text: text.clone(),
            submit: false,
        },
        other => other.clone(),
    }
}

/// Seventeenth review: the key of the places an input goes to (`FlowContext::key`, sorted,
/// joined with `|`): what a recorded step stores and a replay compares.
/// Twentieth review (R20-C): whether an app's display name could read, in a flow question,
/// as a list of places or as Jarvis's own words (compared ignoring case): it holds `, `,
/// ` and ` or `;`, starts with [`COVERS_ALL_PREFIX`], or holds the words of [`COVERS_ALL`]
/// or of [`SCREEN_PICTURE`]. Hosts cannot hold any of these (`host_of` takes no space).
fn name_reads_as_list(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    let words = |s: &str| {
        s.trim()
            .trim_matches(|c| c == '(' || c == ')')
            .trim()
            .to_lowercase()
    };
    n.contains(", ")
        || n.contains(" and ")
        || n.contains(';')
        || n.starts_with(COVERS_ALL_PREFIX)
        || n.contains(&words(COVERS_ALL))
        || n.contains(&words(SCREEN_PICTURE.split('(').next().unwrap_or_default()))
        // Twenty-third review (F2): the Home Screen's names are Jarvis's words (SpringBoard
        // by bundle id); an app's name never reads as them.
        || n.contains("home screen")
        || n.contains(&words(
            HOME_SCREEN_READ.split_once('(').map_or("", |(_, rest)| rest),
        ))
        // Top layer: nor as a system alert or as Spotlight (Jarvis's words for the OS's
        // alert and search).
        || n.contains(&words(SYSTEM_ALERT.trim_start_matches("a ")))
        || n.contains(&words(SPOTLIGHT))
        // Probe run 134 (fix 3): nor as the name of a screen Jarvis cannot read.
        || n.starts_with(UNREADABLE_SCREEN_PREFIX.trim())
        || n.contains("cannot read")
        || n.contains("another party")
        // Front app: nor as Jarvis's name for an app in front it cannot identify.
        || n.contains(&words(UNIDENTIFIED_APP))
        || n.contains("cannot identify")
}

/// The one-off approval of a launch Jarvis cannot name an app for: `what` (its outside text
/// quoted, review pass 41 F4: the whole line was cleaned after it was written, which turned
/// the quotes into `'`, and a label with one of its own ended them) from the launcher
/// `bundle_id`.
fn launch_request(what: &str, bundle_id: &str) -> ConfirmRequest {
    ConfirmRequest::one_line(
        RiskCategory::FirstUse,
        QuestionRowKind::Action,
        format!(
            "Let Jarvis open {what} from {}? It is not one of the known apps.",
            launcher_name(bundle_id)
        ),
        bundle_id.to_owned(),
    )
}

/// Whether `answered` is the approval of the question `request` asks (the same category and
/// the same words).
fn answers(answered: Option<&ConfirmRequest>, request: &ConfirmRequest) -> bool {
    answered.is_some_and(|a| a.category == request.category && a.summary == request.summary)
}

/// Top layer: how a launch question names the launcher it is asked on: Spotlight, else the
/// home screen (as before).
fn launcher_name(bundle_id: &str) -> &'static str {
    if is_spotlight(bundle_id) {
        SPOTLIGHT
    } else {
        "the home screen"
    }
}

fn place_key(places: &[FlowContext]) -> String {
    let mut keys: Vec<String> = places.iter().map(FlowContext::key).collect();
    keys.sort();
    keys.join("|")
}

#[cfg(test)]
mod strength;
