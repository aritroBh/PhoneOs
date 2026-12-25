//! Swift-facing mirrors of the `jarvis-proto` types in the `Event`/`Effect` graph.
//!
//! Each type here is a UniFFI record or enum so Swift gets real structs and enums with
//! associated values. Field names follow the proto types (UniFFI camel-cases them for Swift:
//! `app_bundle_id` becomes `appBundleId`). Deliberate differences from the proto types:
//!
//! - `serde_json::Value` (tool arguments) crosses as a JSON string (`args_json`).
//! - Proto tuple variants become named fields so Swift call sites read well:
//!   `Event::Observed(o)` is `.observed(observation:)`, `Effect::Infer(r)` is
//!   `.infer(request:)`, and so on.
//! - Two proto names collide with Apple frameworks in Swift and are renamed:
//!   `Observation` (the Swift `Observation` module) is [`ScreenObservation`] and `Progress`
//!   (`Foundation.Progress`) is [`SessionProgress`].
//! - [`Event::ObservedRunnerText`] carries the runner's raw text tree, which Rust parses
//!   (see `crate::runner`) into the proto `Event::ObservedRunnerText`: the session treats
//!   that screen as unverified (every state-changing action on it asks, with a warning).
//!
//! Conversions live in `crate::convert`.

/// A point in screen points.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f64,
    /// Vertical coordinate.
    pub y: f64,
}

/// A size in screen points.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Size {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// A rectangle in screen points (origin top-left).
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Rect {
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

/// The XCUIElement type of a node. Unknown runner types are `Other { name }`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Role {
    Button,
    Link,
    TextField,
    SecureTextField,
    TextView,
    SearchField,
    StaticText,
    Image,
    Cell,
    Switch,
    Slider,
    Picker,
    Tab,
    NavigationBar,
    TabBar,
    Toolbar,
    Alert,
    Sheet,
    Keyboard,
    Key,
    ScrollView,
    Table,
    CollectionView,
    WebView,
    Window,
    Application,
    /// Any other element type, by its runner name.
    Other {
        name: String,
    },
}

/// One node of the accessibility tree the runner returns. Recursive: UniFFI 0.32 lowers a
/// record holding `Vec<Self>` fine, and Swift gets `children: [UiNode]`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct UiNode {
    pub role: Role,
    pub label: Option<String>,
    pub value: Option<String>,
    pub identifier: Option<String>,
    pub placeholder: Option<String>,
    pub frame: Rect,
    pub enabled: bool,
    pub visible: bool,
    pub hittable: bool,
    pub focused: bool,
    pub selected: bool,
    pub secure: bool,
    pub children: Vec<UiNode>,
    /// For a secure field that holds something: a number that changes when the length of its
    /// content does, made with a key the runner keeps to itself (never the text, never its
    /// length). `None`: empty, or not told.
    #[uniffi(default = None)]
    pub filled: Option<u32>,
}

/// Interface orientation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Orientation {
    Portrait,
    PortraitUpsideDown,
    LandscapeLeft,
    LandscapeRight,
}

/// The foreground app's UI as the runner reports it.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct Screen {
    pub app_bundle_id: String,
    pub app_name: Option<String>,
    pub size: Size,
    pub root: UiNode,
    pub keyboard_visible: bool,
    pub orientation: Orientation,
    /// Review pass 31 (L1): the shell cut the tree at `jarvis_proto::MAX_TREE_DEPTH` levels
    /// (`UiTreeBuilder`'s `treeCut`): the core reads the screen as incomplete. The FFI
    /// conversion cuts a deeper tree there too and sets it. Defaults to `false`.
    #[uniffi(default = false)]
    pub tree_cut: bool,
}

/// A handle to a screenshot the shell keeps (pixels never cross into the core).
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct ImageRef {
    pub id: String,
    pub width: u32,
    pub height: u32,
}

/// Proto `Observation`: one screen, optionally with a screenshot handle.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ScreenObservation {
    pub screen: Screen,
    pub screenshot: Option<ImageRef>,
    /// The runner reports `screen_locked`: the session ignores `screen` and waits for the
    /// owner to unlock. Defaults to `false`, so existing Swift initializers keep compiling.
    #[uniffi(default = false)]
    pub device_locked: bool,
}

/// What the device path sends: the runner's raw `page_source` text plus what the runner
/// reports beside it. Parsed in Rust with `jarvis_observe::parse_runner_text`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct RunnerSnapshot {
    /// The `source` string of the runner's `page_source` result (format `text`).
    pub source: String,
    pub app_bundle_id: String,
    pub app_name: Option<String>,
    pub size: Size,
    pub keyboard_visible: bool,
    pub orientation: Orientation,
    pub screenshot: Option<ImageRef>,
    /// The runner reports `screen_locked` (see `ScreenObservation::device_locked`).
    #[uniffi(default = false)]
    pub device_locked: bool,
}

/// Scroll / swipe direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// A model-facing action (what the model emits). Read-only for the shell: it appears in
/// [`SessionProgress::last_action`].
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Action {
    Tap {
        element: u32,
    },
    LongPress {
        element: u32,
        duration_ms: u64,
    },
    Type {
        element: Option<u32>,
        text: String,
        submit: bool,
    },
    Clear {
        element: u32,
    },
    Scroll {
        direction: Direction,
        element: Option<u32>,
    },
    Swipe {
        direction: Direction,
        element: Option<u32>,
    },
    TapPoint {
        x: f64,
        y: f64,
    },
    PressHome,
    OpenApp {
        app: String,
    },
    OpenUrl {
        url: String,
    },
    Wait {
        ms: u64,
    },
    CallTool {
        name: String,
        /// Tool arguments as a JSON document.
        args_json: String,
    },
    AskUser {
        question: String,
    },
    Look,
    Done {
        summary: String,
    },
    Fail {
        reason: String,
    },
}

/// A hardware or keyboard key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Key {
    Return,
    Delete,
    Tab,
    Space,
    Escape,
    Home,
}

/// A command for the XCUITest runner, in absolute screen points. Its Rust `Debug` output
/// never shows the text of `typeText`, only its length, and not which key `touchKey` touches.
#[derive(Clone, PartialEq, uniffi::Enum)]
pub enum RunnerCommand {
    Tap {
        x: f64,
        y: f64,
    },
    LongPress {
        x: f64,
        y: f64,
        duration_ms: u64,
    },
    Swipe {
        from: Point,
        to: Point,
        duration_ms: u64,
    },
    TypeText {
        text: String,
    },
    PressKey {
        key: Key,
    },
    LaunchApp {
        bundle_id: String,
    },
    OpenUrl {
        url: String,
    },
    Wait {
        ms: u64,
    },
    /// Touch the key `key` of the software keyboard (its label, or iOS's identifier for one
    /// that types no letter), which the last look showed at this point. Only while it lies
    /// there, else `RunnerFailure.stale`: once an app has put the keyboard away, the same
    /// point is one of its own controls. A runner that cannot look for the key refuses.
    // Last: UniFFI encodes variants by position.
    TouchKey {
        key: String,
        x: f64,
        y: f64,
    },
}

/// Proto `Expect`: what a gesture or typing command expects of the phone (stale-screen
/// guard, layer 2). Carried beside the command on `Effect.act`; the shell refuses the
/// command with `RunnerFailure.stale` when the runner reads another app in front.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Record)]
pub struct CommandExpect {
    /// Bundle id of the app that must be in front.
    pub bundle_id: String,
}

/// Proto `RunnerFailure`: a typed reason a command was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RunnerFailure {
    /// The device is locked; the command was refused and nothing happened.
    DeviceLocked,
    /// The command expected another app in front (`Effect.act`'s `expect`); it was refused
    /// and nothing happened. The core observes again and decides again.
    Stale,
    /// No answer came (a deadline passed, the connection broke): the command may or may not
    /// have been carried out. Not a failed step: the core looks and decides again, and learns
    /// no routine from this session.
    Unanswered,
    /// Any other typed reason.
    Other,
    /// A notification lies over the app and did not go away while the runner waited for it; it
    /// was refused and nothing happened. A failed step: only the owner can swipe it away.
    BannerStays,
    /// The app to launch is not installed on this phone.
    // Last: UniFFI encodes variants by position.
    NotInstalled,
}

/// The runner's answer to one command.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RunnerResult {
    pub ok: bool,
    pub error: Option<String>,
    /// Set to `.deviceLocked` when the runner refused because the phone is locked. Defaults
    /// to `nil`, so existing Swift initializers keep compiling.
    #[uniffi(default = None)]
    pub failure: Option<RunnerFailure>,
}

/// JSON type of a tool parameter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ParamKind {
    String,
    Integer,
    Number,
    Boolean,
    /// A local day, `YYYY-MM-DD`: the core refuses any other shape and a day that does not
    /// exist before the tool is called.
    Date,
    /// A local wall-clock time, `YYYY-MM-DDTHH:MM`, no zone: checked by the core as above.
    /// Whether the phone's zone skips that time (daylight saving) is the tool's to refuse.
    DateTime,
    /// A length of time, `HH:MM:SS`, from one second to under a day: checked by the core.
    Duration,
    /// One of `values`, compared ignoring case; the core refuses anything else.
    Choice {
        values: Vec<String>,
    },
}

/// How a tool is carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Tier {
    Native,
    Shortcut,
    Ui,
}

/// One tool parameter.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolParam {
    pub name: String,
    pub description: String,
    pub kind: ParamKind,
    pub required: bool,
}

/// A tool the shell offers to the agent.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub params: Vec<ToolParam>,
    pub tier: Tier,
    pub risk: RiskCategory,
    pub app: Option<String>,
    /// Seventeenth review (Rule T): the tool reaches no place beyond its own arguments and
    /// its results come from nowhere else (a clock, an echo). Off by default (fail closed):
    /// a tool's earlier results are then a source for its later calls. With an `app`: the
    /// tool reaches nothing but that app's own data, and counts as that app for Rule T.
    #[uniffi(default = false)]
    pub self_contained: bool,
    /// What the tool returns is a public fact (the time): for a self-contained tool with no
    /// app and no parameter, Rule T counts it neither as something read nor as a place
    /// something could be passed on to. Off by default (fail closed).
    #[uniffi(default = false)]
    pub public_fact: bool,
    /// The owner is asked before every call, on the phone, whatever they relaxed.
    #[uniffi(default = false)]
    pub always_ask: bool,
    /// Words of a request this tool serves: only for choosing which tools a prompt lists.
    #[uniffi(default = [])]
    pub keywords: Vec<String>,
}

/// A tool call for the shell to perform.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolCall {
    pub name: String,
    /// Arguments as a JSON document (an object for every call the session emits).
    pub args_json: String,
}

/// The result of a tool call.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ToolResult {
    pub ok: bool,
    pub output: String,
    pub error: Option<String>,
    /// The call was made and whether the tool ran is not known (no answer in time); `ok` is
    /// false then. Defaults to `false`, so existing Swift initializers keep compiling.
    #[uniffi(default = false)]
    pub unanswered: bool,
}

/// Text-only or screenshot request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RequestKind {
    Text,
    Vision,
}

/// Where to draw a set-of-marks label on the screenshot.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct Mark {
    pub index: u32,
    pub frame: Rect,
}

/// One exchange of the conversation a request goes on from.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChatTurn {
    /// The user part, exactly as it was sent.
    pub user: String,
    /// The model's reply, exactly as it came.
    pub reply: String,
}

/// One model call for the shell to run.
///
/// The prompt is `system`, then every exchange of `turns` in order, then `user`. Nothing before
/// `user` is new to a runtime that answered the request before: it goes on from there and
/// evaluates `user` only. A request without turns starts a conversation.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ModelRequest {
    pub system: String,
    pub user: String,
    pub image: Option<ImageRef>,
    pub marks: Vec<Mark>,
    pub max_tokens: u32,
    pub grammar: Option<String>,
    pub json_schema: Option<String>,
    pub kind: RequestKind,
    /// What was said before in this conversation, oldest first. Last, with a default, so that
    /// a request built by hand may leave it out.
    #[uniffi(default = [])]
    pub turns: Vec<ChatTurn>,
}

/// The model's raw reply text.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ModelOutput {
    pub text: String,
}

/// What the on-device model can do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct ModelProfile {
    pub context_tokens: u32,
    pub supports_vision: bool,
    pub supports_grammar: bool,
}

/// Risk of an action. Note for Swift: the `.none` case shadows `Optional.none` in optional
/// contexts; compare with `RiskCategory.none` explicitly there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RiskCategory {
    None,
    SendMessage,
    Payment,
    Purchase,
    Delete,
    PublicPost,
    AccountChange,
    SystemSetting,
    Credential,
    /// The target could not be classified (unreadable, foreign, unlabeled, unknown tool).
    Unverified,
    /// Placing a phone or FaceTime call.
    Call,
    /// The first time Jarvis acts inside an app.
    FirstUse,
}

/// Supervision for apps without an [`AppRule`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PolicyMode {
    /// Confirm risky categories only.
    Guarded,
    /// Confirm every action that can change state.
    StepByStep,
}

/// Per-app trust level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum TrustLevel {
    /// No first-use approval; settings and unverified controls run without asking.
    Trusted,
    /// Like `PolicyMode.guarded`.
    Guarded,
    /// Like `PolicyMode.stepByStep`.
    StepByStep,
    /// Never operated.
    Denied,
}

/// A per-app trust level; the longest matching prefix wins, of two equally long ones the
/// stricter.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppRule {
    /// Bundle id or bundle id prefix (matched at `.` boundaries). One of three or more parts is
    /// one app's: for the apps whose ids go on after it the rule counts only where it is the
    /// stricter one, unless it ends with `.` or `*`.
    pub bundle_id_prefix: String,
    /// Trust level for matching apps.
    pub level: TrustLevel,
    /// The app's display name as the owner sees it (home-screen icon, app switcher). A
    /// `denied` rule with a name also refuses an icon, card or `openApp` with that name.
    #[uniffi(default = None)]
    pub name: Option<String>,
}

/// Safety policy and budgets. Start from `defaultPolicy()` in Swift.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Policy {
    pub denied_apps: Vec<String>,
    pub confirm: Vec<RiskCategory>,
    /// Categories that are never executed.
    pub deny_categories: Vec<RiskCategory>,
    /// Supervision for apps without a rule.
    pub mode: PolicyMode,
    /// Per-app trust levels.
    pub app_rules: Vec<AppRule>,
    /// Ask before the first state-changing action in an unapproved app.
    pub first_use_approval: bool,
    pub max_steps: u32,
    pub max_duration_ms: u64,
    pub max_consecutive_failures: u32,
    pub max_parse_retries: u32,
    /// Longest wait for the owner to unlock before the session finishes `.interrupted`
    /// (milliseconds; locked time does not count against `maxDurationMs`).
    #[uniffi(default = 1800000)]
    pub max_locked_wait_ms: u64,
    /// Longest wait for something only the owner can do (Face ID, a purchase, a password)
    /// before the session finishes `.interrupted` (milliseconds; like locked time it does not
    /// count against `maxDurationMs`).
    #[uniffi(default = 600000)]
    pub max_owner_wait_ms: u64,
    /// Stale-screen guard: the oldest a plan may be (milliseconds since the observation it
    /// was made on) before a screen-touching action looks at the screen again first.
    #[uniffi(default = 1000)]
    pub max_plan_age_ms: u64,
}

/// One input to the session. Its Rust `Debug` output never shows the owner's answer text
/// (`userAnswer`), only its length.
#[derive(Clone, PartialEq, uniffi::Enum)]
pub enum Event {
    Start,
    /// A typed screen (tests, simulators, or a shell that builds the tree itself).
    Observed {
        observation: ScreenObservation,
    },
    /// The third-party runner's raw text tree, parsed in Rust. A tree that cannot be
    /// parsed becomes an observation of an empty screen of that app (see `crate::runner`).
    /// The format is ambiguous and forgeable by on-screen text, so the session treats the
    /// screen as unverified: every state-changing action on it asks, and the question starts
    /// with a warning. The typed tree (`observed`) is the supported path for acting.
    ObservedRunnerText {
        snapshot: RunnerSnapshot,
    },
    ModelOutput {
        output: ModelOutput,
    },
    ModelFailed {
        error: String,
    },
    ActResult {
        result: RunnerResult,
    },
    ToolResult {
        result: ToolResult,
    },
    UserDecision {
        approved: bool,
        /// Review pass 35 (F4): the owner gave this answer on the phone itself (Jarvis's own
        /// approval sheet). `false` — the default, and what every answer relayed from a paired
        /// device or from a source the shell cannot vouch for must say — makes it a remote
        /// answer: it covers the action (a first use: the task) and is never kept in memory.
        #[uniffi(default = false)]
        by_phone: bool,
    },
    UserAnswer {
        text: String,
    },
    Cancel,
    /// The shell learned the phone locked (between or instead of effect results).
    DeviceLocked,
    /// The owner unlocked the phone (answers `.awaitUnlock`).
    DeviceUnlocked,
    /// Still locked: the shell's timer fired (answers `.awaitUnlock`).
    Tick,
    /// `.observe` failed after the shell's own retries (not because the phone is locked).
    ObserveFailed {
        reason: String,
    },
}

/// A confirmation the owner must give before a risky action.
///
/// `summary` is the canonical text; `rows` are its parts in reading order (the summary is
/// exactly their `text`s joined), written by the core's question composer, so a sheet can
/// lay them out without reading the text. `stage`, `verb` and `target` say what is asked and
/// where, as the core resolved it when it asked. `rows` and `target` default to empty, so
/// a request built from text alone (no rows: show `summary`) still compiles.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ConfirmRequest {
    pub category: RiskCategory,
    pub summary: String,
    pub app: String,
    /// Only the owner on the phone may approve it, whatever its category (thirteenth
    /// review: a presumed submit, or a link the owner did not give).
    pub phone_only: bool,
    #[uniffi(default = [])]
    pub rows: Vec<QuestionRow>,
    pub stage: ConfirmStage,
    pub verb: ConfirmVerb,
    #[uniffi(default = None)]
    pub target: Option<ConfirmTarget>,
    /// Asked for the flow alone (Rule T): what Jarvis read elsewhere in this task could be
    /// passed on here, and nothing else in the action asks. Its category is `SendMessage`;
    /// a sheet words it by this flag.
    #[uniffi(default = false)]
    pub flow_only: bool,
}

/// One part of a confirmation's question.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct QuestionRow {
    /// The part's family (how a sheet styles it).
    pub kind: QuestionRowKind,
    /// The part's exact text in the summary, separators included.
    pub text: String,
    /// The text without the separator that joins it to the part before (`. `, `, `): what a
    /// sheet shows as a row. Computed by the core; ignored on the way back in.
    pub display: String,
}

/// Which family a part of a question belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum QuestionRowKind {
    /// What Jarvis will do (or a whole one-line question).
    Action,
    /// A warning Jarvis writes (the unverified-screen warning).
    Warning,
    /// What the action sends (`Sends:`, `The form holds:`, `which sends …`).
    Sends,
    /// `Typed:` what Jarvis typed.
    Typed,
    /// `Amounts on screen:`.
    Amount,
    /// `To/Account:` the form's recipient fields with the values sent.
    Recipient,
    /// `Recipient not verified`.
    NotVerified,
    /// `Screen says:` recipient lines from the page's own text (not verified by the gate).
    ScreenSays,
    /// `Selected:`.
    Selected,
    /// `Fields:`.
    Fields,
    /// How the facts were read.
    Note,
    /// What Jarvis read elsewhere in this task that this input could pass on.
    Flow,
    /// A paste or AutoFill control: content Jarvis cannot show will be entered.
    Insert,
    /// Anything else.
    Other,
}

/// Which part of an action a confirmation asks about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ConfirmStage {
    /// The action as a whole.
    Whole,
    /// The typing part of a `type … submit`.
    Typing,
    /// The Return part of a `type … submit` (the text is typed).
    Return,
}

/// What kind of action a confirmation asks about (`other` when not stated).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum ConfirmVerb {
    Other,
    Tap,
    LongPress,
    Type,
    Clear,
    Scroll,
    Swipe,
    TapPoint,
    PressHome,
    OpenApp,
    OpenUrl,
    CallTool,
}

/// The element (or point) an asked action acts on, as the core resolved it on the screen it
/// evaluated (`digest`, lower-case hex of that screen's digest).
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct ConfirmTarget {
    /// The element's index on the compact screen.
    pub element: Option<u32>,
    /// The element's raw node (index in the digest's order).
    pub node: Option<u32>,
    /// The element's frame in screen points.
    pub frame: Option<Rect>,
    /// The point the action touches, in screen points, when computed.
    pub point: Option<Point>,
    /// The evaluated screen's digest.
    pub digest: String,
    /// The number the model's prompts give the element, when one of them has.
    #[uniffi(default = None)]
    pub row: Option<u32>,
}

/// How a session ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum OutcomeStatus {
    Success,
    Failed,
    Cancelled,
    Blocked,
    /// The phone stayed locked longer than `maxLockedWaitMs`; nothing wrong with the task.
    Interrupted,
}

/// The end of a session.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Outcome {
    pub status: OutcomeStatus,
    pub summary: String,
    pub steps: u32,
    pub duration_ms: u64,
}

/// The one thing the shell must do next.
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum Effect {
    Observe {
        screenshot: bool,
    },
    Infer {
        request: ModelRequest,
    },
    /// Send `command` to the runner. `expect` (gestures and typing): the app that must be
    /// in front; refuse with `RunnerFailure.stale` when the runner reads another one.
    Act {
        command: RunnerCommand,
        #[uniffi(default = None)]
        expect: Option<CommandExpect>,
    },
    CallTool {
        call: ToolCall,
    },
    Confirm {
        request: ConfirmRequest,
    },
    AskUser {
        question: String,
    },
    Finished {
        outcome: Outcome,
    },
    /// The phone is locked: show "Unlock to continue". Answer with `.deviceUnlocked`,
    /// `.tick` (timer, still locked) or a fresh observation.
    AwaitUnlock {
        reason: String,
        waited_ms: u64,
    },
    /// Something only the owner can do is on the phone: show `reason` in the app, and a
    /// notification in fixed words when Jarvis is not in front (never `place` on the lock
    /// screen). Answer with `.tick` after a short pause: the session looks, goes on by itself
    /// when it is done, and emits this again while it is not.
    AwaitOwner {
        need: OwnerNeed,
        /// The bundle id of the app it is needed in; empty when not known. The Live view keeps
        /// nothing of any other app until the wait is over.
        app: String,
        /// The app or site, as the phone names it; empty when not known.
        place: String,
        reason: String,
        waited_ms: u64,
    },
}

/// What the session waits for the owner to do (proto `OwnerNeed`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum OwnerNeed {
    Identity,
    Passkey,
    Account,
    Password,
    Code,
    NewPassword,
    SavePassword,
    AppleAccount,
    Purchase,
    ApplePay,
    Captcha,
    SystemSheet,
}

/// Session phase for the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Phase {
    Idle,
    Observing,
    Thinking,
    Acting,
    Verifying,
    CallingTool,
    WaitingForUser,
    Finished,
    WaitingForUnlock,
    /// Waiting for something only the owner can do (`SessionProgress.ownerNeed`).
    WaitingForOwner,
}

/// Proto `Progress`: what the UI shows while a session runs.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SessionProgress {
    pub step: u32,
    pub phase: Phase,
    /// The most recent action. Its element has the number the model's prompts give that row
    /// (0: no prompt has named it).
    pub last_action: Option<Action>,
    pub app: Option<String>,
    /// Model requests sent so far (retries included).
    pub model_calls: u32,
    /// Re-inferences after unparsable model output so far.
    pub parse_retries: u32,
    /// Whether the session waits for the owner to unlock the phone.
    #[uniffi(default = false)]
    pub waiting_for_unlock: bool,
    /// How long the current wait for an unlock has lasted (0 when not waiting).
    #[uniffi(default = 0)]
    pub locked_wait_ms: u64,
    /// Total time spent waiting for unlocks in this session.
    #[uniffi(default = 0)]
    pub locked_total_ms: u64,
    /// Stale-screen guard: observations taken before acting because a plan was too old.
    #[uniffi(default = 0)]
    pub fresh_looks: u32,
    /// Stale-screen guard: plans not carried out because the screen changed first.
    #[uniffi(default = 0)]
    pub stale_plans: u32,
    /// Sixteenth review (F9): the latest observation was of the lock screen (no unlocked one
    /// since). Remote control never sends a screen with it set (the hub drops it).
    #[uniffi(default = false)]
    pub screen_locked: bool,
    /// Seventeenth review: the latest observation was Jarvis's own app while the run does
    /// not drive it (a stub for the model), or a screen with a field for a password or a
    /// code. Or it is the owner's turn: a wait for them has begun, and the session has not
    /// looked for itself since. Remote control never sends its screen, app or action.
    #[uniffi(default = false)]
    pub screen_hidden: bool,
    /// The session has ended, and its summary says what is the owner's alone. Remote control
    /// tells this end in words of its own.
    #[uniffi(default = false)]
    pub private_end: bool,
    /// What only the owner can do and the session waits for (its looks in between included).
    #[uniffi(default = None)]
    pub owner_need: Option<OwnerNeed>,
    /// How long the current wait for the owner has lasted (0 when not waiting).
    #[uniffi(default = 0)]
    pub owner_wait_ms: u64,
}

/// The task the owner asked for.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TaskSpec {
    pub id: String,
    pub text: String,
    /// Fifteenth review (R2): the task was started by a paired remote device, not on the
    /// phone; its text is then not the owner's words for the typing gate.
    #[uniffi(default = false)]
    pub remote: bool,
    /// Voice: the microphone started the task without a touch (`TaskOrigin::Voice`); its
    /// text is then not the owner's words for any gate, as for `remote`. With both set the
    /// task is a remote one (equally strict).
    #[uniffi(default = false)]
    pub voice: bool,
    /// The outcome's summary is read for something (a workflow step decides by it): it has
    /// to come from the screen of this run, also when a learned routine did every step.
    #[uniffi(default = false)]
    pub wants_answer: bool,
    /// A step of a workflow from a file that the owner has not looked at
    /// (`WorkflowEffect.startSession`'s `fromFile`): its text is not the owner's words for any
    /// gate, as for `remote` and `voice`, which go first.
    #[uniffi(default = false)]
    pub from_file: bool,
    /// When the owner asked for this, by the phone's calendar clock (milliseconds since 1970);
    /// 0: not told, or nobody asked for it just now (a step of a workflow). With it a request
    /// like "No, the other Anna" is understood when the one before ended at most ten minutes
    /// ago; `nowMs` of `step` starts anew with every run and cannot say that.
    #[uniffi(default = 0)]
    pub asked_ms: u64,
    /// The words are the owner's own, and a voice set the task off that may be anybody's: a step
    /// of a workflow whose phrase the microphone heard. What the owner allowed in advance does
    /// not count in it.
    #[uniffi(default = false)]
    pub started_by_voice: bool,
}

/// An installed app the agent may open by name.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppInfo {
    pub bundle_id: String,
    pub name: String,
}

/// Proto `CatalogApp`: an app `open_app` can name without it being listed anywhere.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogApp {
    pub bundle_id: String,
    pub name: String,
    #[uniffi(default = [])]
    pub aliases: Vec<String>,
}

/// Everything a session is configured with. Start from `defaultSessionConfig()` in Swift.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct SessionConfig {
    pub policy: Policy,
    pub tools: Vec<ToolSpec>,
    pub model: ModelProfile,
    pub known_apps: Vec<AppInfo>,
    /// Bundle ids of Jarvis's own bundles (never need first-use approval), matched
    /// exactly and case-sensitively (twenty-fifth review: no prefix or suffix rule). Empty
    /// (the default): no app is Jarvis's own. Swift builds it with `JarvisOwnBundles.ids(main:)`.
    #[uniffi(default = [])]
    pub agent_bundle_ids: Vec<String>,
    /// Sixteenth review: drive Jarvis's own app (`agentBundleIds`). Off by default: the
    /// model then gets a one-line stub for Jarvis's own screens and cannot act there. The
    /// simulator UI tests turn it on for the Playground.
    #[uniffi(default = false)]
    pub drive_own_app: bool,
    /// The app in front when the task begins need not be what the task means (it was spoken
    /// behind some app): unless its words are about what is on the screen, one on the deny list
    /// is left for the Home Screen instead of ending the task. Off by default.
    #[uniffi(default = false)]
    pub front_app_by_chance: bool,
    /// The skill this session runs under (owner's guidance in the prompt; with
    /// `confineToApps`, actions outside the skill's apps are refused). Defaults to `nil`,
    /// so existing Swift initializers keep compiling.
    #[uniffi(default = None)]
    pub skill: Option<SkillContext>,
    /// Apps `open_app` can name besides `known_apps`; never listed in a prompt.
    #[uniffi(default = [])]
    pub catalog: Vec<CatalogApp>,
}

// ---------------------------------------------------------------------------------------
// Skills.
// ---------------------------------------------------------------------------------------

/// Proto `SkillContext`: the skill a session runs under. Build it with
/// `JarvisSkills.context(skillId:args:)` or `contextForMatch(match:)`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SkillContext {
    pub id: String,
    pub name: String,
    /// The owner's guidance (sanitised by the core before it enters a prompt).
    pub instructions: String,
    /// Bundle ids the skill works in.
    pub apps: Vec<String>,
    /// Act only inside `apps` (from the home screen only go home, wait or open one of
    /// `apps`; tools must act in `apps` or be listed in `tools`). Only narrows policy.
    pub confine_to_apps: bool,
    /// Parameter values (`contact` -> `Mom`).
    pub args: std::collections::HashMap<String, String>,
    /// App-less tools a confined skill may still call, by exact name. Defaults to empty.
    #[uniffi(default)]
    pub tools: Vec<String>,
    /// `Skill.fromFile`: the instructions are not the owner's words.
    #[uniffi(default = false)]
    pub from_file: bool,
    /// The owner has not written the instructions (a built-in skill): no text, link or sign-in
    /// counts as the owner's wish because it stands in them. Defaults to false.
    #[uniffi(default)]
    pub not_owners_words: bool,
}

/// Where a skill came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SkillKind {
    Learned,
    Written,
    BuiltIn,
}

/// A skill parameter, filled by a `{name}` slot in a trigger.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SkillParam {
    pub name: String,
    pub description: String,
    pub required: bool,
}

/// Why a skill does not take the values filled in (`skillValuesProblem(params:values:)`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum SkillValuesProblem {
    /// The skill needs these parameters (names, in its order), and they have no value.
    Missing { names: Vec<String> },
    /// The value of the parameter `name` is longer than `limit` characters.
    TooLong { name: String, limit: u32 },
}

/// A named, reusable capability (`jarvis_skills::Skill`). Limits are enforced by
/// `JarvisSkills.upsert` (throws `JarvisError.invalidSkill`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Skill {
    /// `[a-z0-9-]{1,48}`, unique.
    pub id: String,
    pub name: String,
    pub summary: String,
    pub kind: SkillKind,
    /// Phrases with optional `{param}` slots: `"text {contact} {message}"`.
    pub triggers: Vec<String>,
    pub instructions: String,
    pub apps: Vec<String>,
    pub confine_to_apps: bool,
    pub params: Vec<SkillParam>,
    /// Intent keys of learned flows that replay the skill.
    pub flow_keys: Vec<String>,
    pub enabled: bool,
    pub created_ms: u64,
    pub updated_ms: u64,
    pub runs: u32,
    pub last_run_ms: Option<u64>,
    /// App-less tools a confined skill may still call, by exact name. Defaults to empty.
    #[uniffi(default)]
    pub tools: Vec<String>,
    /// It came from a backup file and the owner has not looked at its words since: they are not
    /// the owner's. Saving a skill without the mark takes it away.
    #[uniffi(default = false)]
    pub from_file: bool,
}

/// One skill matching a request.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SkillMatch {
    pub skill_id: String,
    /// Per mille, 0 to 1000 (1000 = exact).
    pub score: u32,
    /// Values captured by slots.
    pub args: std::collections::HashMap<String, String>,
    pub matched_trigger: String,
    /// Required parameters not filled (ask the owner).
    pub missing: Vec<String>,
    /// An exact literal or fully matched slotted trigger. Only exact matches may run
    /// without asking the owner; a loose match is a suggestion.
    #[uniffi(default = false)]
    pub exact: bool,
}

/// The matches for a request, best first.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SkillMatchResult {
    pub matches: Vec<SkillMatch>,
    /// The best two are too close to pick one: ask the owner which.
    pub ambiguous: bool,
    /// Ask the owner before running anything: `ambiguous`, or the best match is not exact.
    #[uniffi(default = false)]
    pub needs_owner_choice: bool,
}

// ---------------------------------------------------------------------------------------
// Workflows (`jarvis_skills::workflow`, `run`, `schedule`, `utterance`).
// ---------------------------------------------------------------------------------------

/// A day of the week, Monday first. Swift's `Calendar` numbers weekdays 1 (Sunday) to 7;
/// convert with `weekdayFromIndex(index:)` (0 = Monday … 6 = Sunday).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

/// A weekly time in the phone's local time: on `days` at `hour:minute`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Schedule {
    /// Days it runs on; must not be empty. Order and duplicates do not matter (the core
    /// keeps a set, returned Monday first).
    pub days: Vec<Weekday>,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
}

/// What starts a workflow.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Trigger {
    /// Only when the owner starts it.
    Manual,
    /// When the owner says this phrase (normalised like the memory's intent keys, with its
    /// signs: "volume +" is not "volume -").
    Phrase { text: String },
    /// On a weekly schedule (the shell asks `due`/`nextScheduled` with local time).
    Schedule { schedule: Schedule },
    /// When the shell reports this key (`forExternal(key:)`), e.g. from an iOS Shortcuts
    /// automation. `[a-z0-9._-]`, 1 to 64 characters.
    External { key: String },
}

/// A test on what happened so far, for `Step.stopUnless`. `lastSummaryContains` reads a
/// model-written summary: a convenience, never a safety gate.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Condition {
    LastSucceeded,
    LastSummaryContains { text: String },
    OwnerSaidYes,
}

/// One step of a workflow.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Step {
    /// Run a skill as an ordinary session (resolved when the step starts).
    RunSkill {
        skill_id: String,
        args: std::collections::HashMap<String, String>,
        /// See `runTask`.
        #[uniffi(default = false)]
        on_screen: bool,
    },
    /// Run a free-text task as an ordinary session. `onScreen`: it means what is on the screen
    /// when it starts; otherwise it begins on Jarvis's own page.
    RunTask {
        text: String,
        #[uniffi(default = false)]
        on_screen: bool,
    },
    /// Ask the owner a yes/no question.
    AskOwner { question: String },
    /// Post a notification. `withResult`: after the text it says what the last task answered, or
    /// that it did not work.
    Notify {
        text: String,
        #[uniffi(default = false)]
        with_result: bool,
    },
    /// Wait this many milliseconds (1 to 1 800 000).
    Wait { ms: u64 },
    /// End the run (`stopped`) unless the condition holds.
    StopUnless { condition: Condition },
}

/// What an ordinary step failure does. Blocked, cancelled and interrupted sessions always
/// end the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum OnFailure {
    Stop,
    Continue,
}

/// How a workflow run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum WorkflowStatus {
    Succeeded,
    /// Every step ran, at least one failed (with `OnFailure.continue`).
    CompletedWithFailures,
    Failed,
    /// A `stopUnless` condition did not hold.
    Stopped,
    Cancelled,
    /// A session was stopped by safety; always ends the run.
    Blocked,
    /// A session was interrupted (the phone stayed locked); always ends the run.
    Interrupted,
}

/// The result of a run.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct WorkflowOutcome {
    pub status: WorkflowStatus,
    /// Steps that ran (started), conditions included.
    pub steps_run: u32,
    /// One line for the owner.
    pub summary: String,
    /// 0-based index of the first step that failed.
    pub failed_step: Option<u32>,
}

/// An automation (`jarvis_skills::Workflow`). It never widens policy: every step that
/// touches the phone is an ordinary session under the owner's `Policy`. Limits are
/// enforced by `JarvisWorkflows.upsert` (throws `JarvisError.invalidWorkflow`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Workflow {
    /// `[a-z0-9-]{1,48}`, unique.
    pub id: String,
    pub name: String,
    /// Disabled workflows never trigger and refuse to run.
    pub enabled: bool,
    pub trigger: Trigger,
    /// 1 to 24 steps, in order.
    pub steps: Vec<Step>,
    pub on_failure: OnFailure,
    pub created_ms: u64,
    pub updated_ms: u64,
    pub runs: u32,
    pub last_run_ms: Option<u64>,
    pub last_outcome: Option<WorkflowOutcome>,
    /// As `Skill.fromFile`, for the texts of its steps.
    #[uniffi(default = false)]
    pub from_file: bool,
}

/// Limits for one run. Start from `defaultRunLimits()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RunLimits {
    /// Most steps a workflow may have to run (24 at most in any case).
    pub max_steps: u32,
    /// Longest run from `start`, in the shell's milliseconds.
    pub max_total_ms: u64,
    /// Longest single wait, in milliseconds.
    pub max_wait_ms: u64,
}

/// An input to a `JarvisWorkflowRun`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum WorkflowEvent {
    Start,
    /// The session from `startSession` ended (its `Outcome.status` and `summary`).
    SessionFinished {
        status: OutcomeStatus,
        summary: String,
    },
    /// The owner answered `askOwner`.
    OwnerAnswered {
        yes: bool,
        text: String,
    },
    /// The notification from `notify` was posted.
    Notified,
    /// The wait from `wait` is over.
    WaitElapsed,
    /// The owner stopped the run (accepted in every state).
    Cancel,
    /// Nobody answered `askOwner` (it timed out or was withdrawn): the run stops there.
    NotAnswered,
}

/// The one thing the shell must do next for a workflow run.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum WorkflowEffect {
    /// Run an ordinary `JarvisSession` with `TaskSpec.text = task` and
    /// `SessionConfig.skill = skill`, under the owner's policy; answer `sessionFinished`.
    StartSession {
        task: String,
        skill: Option<SkillContext>,
        /// The step means what is on the screen. Otherwise bring Jarvis's own app to the front
        /// before the session's first look.
        #[uniffi(default = false)]
        on_screen: bool,
        /// The workflow came from a file the owner has not looked at: pass it on as
        /// `TaskSpec.fromFile`.
        #[uniffi(default = false)]
        from_file: bool,
    },
    /// Ask a yes/no question; answer `ownerAnswered`.
    AskOwner { question: String },
    /// Post a notification; answer `notified`. `lockedText`: the same without what a task
    /// answered, for a place where others may read it; `nil` when `text` holds the owner's words
    /// only.
    Notify {
        text: String,
        #[uniffi(default = None)]
        locked_text: Option<String>,
    },
    /// Answer `waitElapsed` once the shell's clock reaches `untilMs`.
    Wait { until_ms: u64 },
    /// The run is over; record it with `JarvisWorkflows.recordRun`.
    Finished { outcome: WorkflowOutcome },
}

/// What a workflow run is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Awaiting {
    Start,
    Session,
    Answer,
    Notified,
    WaitElapsed,
    /// The run is over.
    Nothing,
}

/// The scheduled workflow that fires next.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ScheduledWorkflow {
    pub workflow: Workflow,
    /// Minutes from now until it fires (0: now), below one week.
    pub minutes_until: u32,
}

/// What to do with an utterance (`resolveUtterance`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum Resolution {
    /// Run this workflow (its phrase matched exactly and no exact skill competes).
    RunWorkflow { workflow_id: String },
    /// Run this skill match (exact and unambiguous; check `missing` before starting).
    RunSkill { skill_match: SkillMatch },
    /// Ask the owner which one they meant (or confirm a loose suggestion).
    OwnerChoice,
    /// Neither: run the text as an ordinary task.
    NoMatch,
}

/// Every match for an utterance and the decision taken from them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct UtteranceMatch {
    /// Enabled workflows whose phrase matches exactly, ordered by id.
    pub workflows: Vec<String>,
    /// Skill matches, best first.
    pub skills: Vec<SkillMatch>,
    pub resolution: Resolution,
    /// `resolution == .ownerChoice`: show the candidates and let the owner pick.
    pub needs_owner_choice: bool,
}

// ---------------------------------------------------------------------------------------
// Remote control (`jarvis_remote`).
//
// Device ids cross as 32 lowercase hex characters (they are not secret: they travel in
// clear on the wire). Connection ids are the shell's own `UInt64`s. Every timestamp the
// hub reports is on the hub's monotonic clock (`JarvisRemoteHub.clockMs()`).
// ---------------------------------------------------------------------------------------

/// What one paired device may do. Every field defaults to `false`, so `RemotePermissions()`
/// is everything off (like the persisted form: a missing field never grants anything). A
/// newly paired device gets `newDeviceRemotePermissions()` (start tasks, see progress).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Record)]
pub struct RemotePermissions {
    /// Start tasks, skills and workflows, and list them.
    #[uniffi(default = false)]
    pub start_tasks: bool,
    /// Receive progress, confirmation and finish events.
    #[uniffi(default = false)]
    pub see_progress: bool,
    /// Receive (redacted) free text: screen text, confirmation and finish summaries.
    #[uniffi(default = false)]
    pub see_screen_text: bool,
    /// Approve confirmations outside `neverRemoteApprove()`.
    #[uniffi(default = false)]
    pub approve: bool,
}

/// A paired device, without its key.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DeviceInfo {
    /// 32 hex characters.
    pub id: String,
    pub name: String,
    pub permissions: RemotePermissions,
    /// Hub clock at pairing.
    pub paired_at_ms: u64,
    /// May watch the screen layout (the Live view: wireframes, where Jarvis taps, step
    /// captions; never pixels). Kept beside `permissions`, off by default and for devices
    /// stored before it existed; change it with `JarvisRemoteHub.setWatchScreen`.
    #[uniffi(default = false)]
    pub watch_screen: bool,
}

/// A device paired but not yet confirmed by the owner on the phone. It holds no
/// permission. Show its name and `check` with "Confirm" and "Remove": the owner confirms
/// only when the device they paired shows the same check string.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PendingDevice {
    /// The device (its permissions are all off).
    pub device: DeviceInfo,
    /// Six digits in two groups ("123 456"), derived on each side from the pairing.
    pub check: String,
    /// Hub clock when it is removed unless confirmed (`nil` right after a restore, until
    /// the hub's next call).
    pub expires_at_ms: Option<u64>,
}

/// A skill or workflow remotes may list and run (`LocalEvent.catalogChanged`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub summary: String,
    /// The values a skill asks for (`args` of `ClientMessage.runSkill`), in its order.
    /// Defaults to empty.
    #[uniffi(default)]
    pub params: Vec<SkillParam>,
}

/// The pairing offer to show on the phone. SECRET: `code` and `qrPayload` are the pairing
/// secret. Show them on screen only; never log them, never put them in `UserDefaults`, a
/// file, the pasteboard or analytics, and drop every copy (the QR image too) once the offer
/// is used, cancelled or expired. Its `Debug` output in Rust redacts both.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct PairingOffer {
    /// Grouped code to type (`ABCD-EFGH-…`, 39 characters).
    pub code: String,
    /// QR code content (`jarvis-remote:2:` + the ungrouped code).
    pub qr_payload: String,
    /// When the offer stops being accepted (hub clock).
    pub expires_at_ms: u64,
}

impl std::fmt::Debug for PairingOffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairingOffer")
            .field("code", &"<redacted>")
            .field("qr_payload", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .finish()
    }
}

/// Why the hub closed (or refused) a connection. For logs only; the remote is told nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CloseReason {
    AuthFailed,
    Replayed,
    LockedOut,
    HandshakeTimeout,
    IdleTimeout,
    TooManyConnections,
    DuplicateConnection,
    TooLarge,
    Revoked,
    TooManyDevices,
    BadEntropy,
    PeerClosed,
    Internal,
}

/// Why a remote request was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum DenyReason {
    NotPermitted,
    Busy,
    NotRunning,
    StaleRequest,
    /// The category can only be decided on the phone (`neverRemoteApprove()`).
    NotRemotelyApprovable,
    UnknownSkill,
}

/// Why an authenticated remote message could not be served (Rust `ErrorCode`, renamed:
/// too generic a name for the Swift module namespace).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RemoteErrorCode {
    Malformed,
    UnknownMessage,
    RateLimited,
    InvalidRequest,
    TooLarge,
}

/// What an `AuditEntry` records. Contains no secret material (codes and keys never reach
/// the audit log; task texts and decisions are redacted).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum AuditEvent {
    PairingExpired,
    Paired {
        name: String,
    },
    PairingAbandoned,
    Connected,
    Closed {
        reason: CloseReason,
    },
    ConnectionRefused {
        reason: CloseReason,
    },
    HandshakeFailed {
        failures: u32,
    },
    PreAuthSuppressed {
        count: u32,
        since_ms: u64,
    },
    LockedOut {
        until_ms: u64,
    },
    Accepted {
        request: String,
        detail: Option<String>,
    },
    Denied {
        request: String,
        reason: DenyReason,
    },
    Rejected {
        request: Option<String>,
        code: RemoteErrorCode,
    },
    Revoked,
    PermissionsChanged {
        permissions: RemotePermissions,
    },
    /// The owner confirmed a paired device on the phone (it now has the new-device
    /// permissions).
    DeviceConfirmed,
    /// A paired device was not confirmed within 10 minutes and was removed.
    PendingExpired,
}

/// The part of the log an entry belongs to; each has room the others never use up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum AuditShare {
    /// What a device decided, and what was decided about one: paired, confirmed, its
    /// permissions, removed.
    Decided,
    /// What a device started.
    Started,
    /// Who connected, what was refused, who looked on.
    Rest,
}

/// One entry of the phone's remote-control audit log (append it on `HubEffect.audit`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AuditEntry {
    /// Hub clock.
    pub at_ms: u64,
    pub conn_id: Option<u64>,
    /// 32 hex characters, when a device is involved.
    pub device_id: Option<String>,
    pub event: AuditEvent,
    /// 0: this happened once. Otherwise the device did the same so many more times in the
    /// minute after an entry of its own, and this one stands for all of them.
    pub more: u32,
    /// The part of the log it belongs to.
    pub share: AuditShare,
}

/// What the shell must do for the hub. Carry them out IN ORDER: on `storeChanged`, write
/// `JarvisRemoteHub.toJson()` to the Keychain before performing any effect after it (a
/// new device's first message and the phone-nonce lease depend on it being durable).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum HubEffect {
    /// Write `bytes` to the connection.
    Send { conn_id: u64, bytes: Vec<u8> },
    /// Close the connection (the hub has already forgotten it; send nothing).
    Close { conn_id: u64, reason: CloseReason },
    /// Persist `JarvisRemoteHub.toJson()` to the Keychain NOW, before carrying out the
    /// effects that follow.
    StoreChanged,
    /// Start a free-text session for `deviceId`; report `sessionStarted(taskId:)` and
    /// `sessionFinished(taskId:outcome:)` (only the latter if it cannot start).
    StartTask {
        task_id: u64,
        device_id: String,
        text: String,
    },
    /// Run a catalog skill; check the arguments with `JarvisSkills.context(skillId:args:)`
    /// first. Report back as for `startTask`.
    RunSkill {
        task_id: u64,
        device_id: String,
        id: String,
        args: std::collections::HashMap<String, String>,
    },
    /// Run a catalog workflow. Report back as for `startTask`.
    RunWorkflow {
        task_id: u64,
        device_id: String,
        id: String,
    },
    /// Cancel the task only if `taskId` names what is running (`nil`: the owner's own
    /// task, which only an explicit remote `cancel` names).
    CancelTask {
        device_id: String,
        task_id: Option<u64>,
    },
    /// Answer the pending confirmation with `Event.userDecision(approved:)` only if
    /// `requestId` is still the prompt on screen and `category` matches it; then send
    /// `confirmResolved(requestId:approved:)`.
    Decide {
        request_id: u64,
        approved: bool,
        category: RiskCategory,
        device_id: String,
    },
    /// A device was paired (a `storeChanged` follows). It is pending: it holds no
    /// permission until the owner confirms it on the phone (`JarvisRemoteHub.
    /// pendingDevices()` lists it with its check string; `confirmDevice` or
    /// `revokeDevice`).
    DevicePaired { device: DeviceInfo },
    /// The owner confirmed a pending device (a `storeChanged` follows).
    DeviceConfirmed { device: DeviceInfo },
    /// Append to the audit log.
    Audit { entry: AuditEntry },
}

/// What happened on the phone, for `JarvisRemoteHub.localEvent(nowMs:event:)`.
// UniFFI enums cannot box a variant; the event is moved once per call, so its size is moot.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, uniffi::Enum)]
pub enum LocalEvent {
    /// A session started: `taskId` from the `startTask`/`runSkill`/`runWorkflow` effect it
    /// carries out, `nil` for a task the owner started on the phone. `deviceId`: the device
    /// that asked for it (`nil` for a task of the owner), so that a hub made while the task
    /// runs knows whose it is.
    SessionStarted {
        task_id: Option<u64>,
        device_id: Option<String>,
    },
    /// The session made progress. Pass the session's own `progress()` and, if remotes may
    /// see it, the current typed `Screen` (e.g. from `parseRunnerTextToScreen`): Rust
    /// builds the screen text from the redacted screen (secure fields emptied, secrets
    /// masked) and the hub redacts and caps it again. There is deliberately no way to pass
    /// free text here.
    Progress {
        progress: SessionProgress,
        screen: Option<Screen>,
    },
    /// The session shows a confirmation. Read `pendingRequestId()` right after.
    ConfirmRequested { request: ConfirmRequest },
    /// The confirmation `requestId` was answered (on the phone or after `decide`).
    ConfirmResolved { request_id: u64, approved: bool },
    /// A session ended, or a requested start failed.
    SessionFinished {
        task_id: Option<u64>,
        outcome: Outcome,
    },
    /// The owner revoked a device (`revokeDevice` does the same, with an unknown-id check).
    DeviceRevoked { device_id: String },
    /// The owner changed a device's permissions (`setPermissions` does the same, checked).
    PermissionsChanged {
        device_id: String,
        permissions: RemotePermissions,
    },
    /// The skills and workflows remotes may list and run.
    CatalogChanged {
        skills: Vec<CatalogEntry>,
        workflows: Vec<CatalogEntry>,
    },
}

/// Why the phone would refuse a typed task (`remoteTaskProblem(text:)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteTaskProblem {
    /// Nothing is left of it once invisible characters and spaces are removed.
    Empty,
    /// It has `characters` characters; the phone takes at most `limit`.
    TooLong { characters: u32, limit: u32 },
}

/// What the text of a scanned QR code is (`remoteScannedCode(text:)`). SECRET: `Code` is a
/// pairing code, to be kept no longer than a typed one.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteScannedCode {
    /// A pairing code, in the form it is typed in (`ABCD-EFGH-…`).
    Code { code: String },
    /// The pairing code of another version of Jarvis.
    OtherVersion,
    /// Anything else.
    NotJarvis,
}

impl std::fmt::Debug for RemoteScannedCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Code { .. } => "Code(<redacted>)",
            Self::OtherVersion => "OtherVersion",
            Self::NotJarvis => "NotJarvis",
        })
    }
}

/// How a device and the phone notice that the other side is gone (`remoteHeartbeat()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct RemoteHeartbeat {
    /// A connected device sends a ping this often.
    pub ping_interval_ms: u64,
    /// Pings it sends without hearing anything back; when the next is due, the connection
    /// counts as lost.
    pub max_unanswered_pings: u32,
    /// How long it waits for the answer to a command while it hears nothing at all.
    pub answer_timeout_ms: u64,
    /// The phone closes a connection that sent nothing for this long.
    pub phone_idle_timeout_ms: u64,
}

/// Remote → phone commands (`JarvisRemoteClient.send(message:)`).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ClientMessage {
    Hello,
    StartTask {
        text: String,
    },
    RunSkill {
        id: String,
        args: std::collections::HashMap<String, String>,
    },
    RunWorkflow {
        id: String,
    },
    Cancel,
    Decision {
        request_id: u64,
        approved: bool,
    },
    Subscribe,
    Unsubscribe,
    ListSkills,
    Ping,
}

/// Phone → remote messages, as a `JarvisRemoteClient` decodes them.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ServerMessage {
    Welcome {
        protocol_version: u8,
        permissions: RemotePermissions,
        phone_name: Option<String>,
        busy: Option<bool>,
    },
    TaskStarted,
    Progress {
        step: u32,
        phase: Phase,
        app: Option<String>,
        /// Kind of the last action (`"tap"`, `"type"`), never its arguments.
        last_action: Option<String>,
        screen_text: Option<String>,
        waiting_for_unlock: bool,
    },
    ConfirmPending {
        request_id: u64,
        category: RiskCategory,
        summary: String,
        can_approve: bool,
    },
    ConfirmResolved {
        request_id: u64,
    },
    Finished {
        status: OutcomeStatus,
        summary: String,
    },
    Skills {
        skills: Vec<CatalogEntry>,
        workflows: Vec<CatalogEntry>,
    },
    PermissionsChanged {
        permissions: RemotePermissions,
    },
    Denied {
        reason: DenyReason,
    },
    Error {
        code: RemoteErrorCode,
    },
    Pong,
    /// Answer to `hello` from a device paired but not yet confirmed on the phone: it may
    /// do nothing until the owner confirms it there. Show this device's own check string
    /// (`JarvisRemoteClient.pairingCheck()`, kept with the pairing) and ask the owner to
    /// confirm on the phone that it shows the same.
    AwaitingConfirmation,
    /// The phone's owner removed this device (or it was not confirmed in time); the
    /// connection closes next. Authenticated, unlike a refused connection: forget the
    /// phone and pair again.
    Removed,
}

/// What a `JarvisRemoteClient` reports.
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum ClientEvent {
    /// Write these bytes to the phone.
    Send { bytes: Vec<u8> },
    /// Pairing succeeded. SECRET: `credentialsJson` holds the device key; store it in the
    /// Keychain (`kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`), never log it. Pass
    /// it to `JarvisRemoteClient.connect(credentialsJson:entropy:)` later.
    Paired {
        device_id: String,
        credentials_json: String,
    },
    /// Authenticated both ways; commands can be sent.
    Connected,
    /// A message from the phone.
    Message { message: ServerMessage },
    /// An authenticated message this client could not decode (e.g. a newer phone).
    Undecodable { reason: String },
}

impl std::fmt::Debug for ClientEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ClientEvent::Send { bytes } => f
                .debug_struct("Send")
                .field("bytes", &format_args!("{} bytes", bytes.len()))
                .finish(),
            ClientEvent::Paired { device_id, .. } => f
                .debug_struct("Paired")
                .field("device_id", device_id)
                .field("credentials_json", &"<redacted>")
                .finish(),
            ClientEvent::Connected => f.write_str("Connected"),
            ClientEvent::Message { message } => {
                f.debug_struct("Message").field("message", message).finish()
            }
            ClientEvent::Undecodable { reason } => f
                .debug_struct("Undecodable")
                .field("reason", reason)
                .finish(),
        }
    }
}

/// Why the phone ended a Live view stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum RemoteViewerEndReason {
    /// The controller asked to stop.
    Stopped,
    /// The owner turned "Watch the screen layout" off for this device.
    PermissionRevoked,
    /// A reason from a newer phone.
    Other,
}

/// The Live view stream as a `JarvisRemoteClient` follows it (`receiveAll`). Contains
/// wireframes, cursor targets and captions only (never pixels, never the approval
/// picture).
#[derive(Clone, PartialEq, Eq, uniffi::Enum)]
pub enum RemoteViewerEvent {
    /// One delta, in order: `JarvisViewer.applyDelta(bytes:)`.
    Delta { bytes: Vec<u8> },
    /// One part of a snapshot, in order: apply it like a delta (part 0 resets the view).
    Snapshot {
        bytes: Vec<u8>,
        part: u32,
        parts: u32,
    },
    /// The stream broke; the client asked the phone for a snapshot itself (the request is a
    /// `ClientEvent.send` beside it). Reported once per gap.
    ResyncRequested,
    /// The phone ended the stream.
    Ended { reason: RemoteViewerEndReason },
    /// The phone refused to stream ("Watch the screen layout" is off for this device).
    Denied { reason: DenyReason },
    /// The phone streams a newer, incompatible format (its version); watching stopped.
    Incompatible { version: u32 },
}

impl std::fmt::Debug for RemoteViewerEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RemoteViewerEvent::Delta { bytes } => f
                .debug_struct("Delta")
                .field("bytes", &format_args!("{} bytes", bytes.len()))
                .finish(),
            RemoteViewerEvent::Snapshot { bytes, part, parts } => f
                .debug_struct("Snapshot")
                .field("bytes", &format_args!("{} bytes", bytes.len()))
                .field("part", part)
                .field("parts", parts)
                .finish(),
            RemoteViewerEvent::ResyncRequested => f.write_str("ResyncRequested"),
            RemoteViewerEvent::Ended { reason } => {
                f.debug_struct("Ended").field("reason", reason).finish()
            }
            RemoteViewerEvent::Denied { reason } => {
                f.debug_struct("Denied").field("reason", reason).finish()
            }
            RemoteViewerEvent::Incompatible { version } => f
                .debug_struct("Incompatible")
                .field("version", version)
                .finish(),
        }
    }
}

/// Everything one `JarvisRemoteClient.receiveAll(bytes:)` produced.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ClientReceived {
    /// As `receive` returns them (write every `send`).
    pub events: Vec<ClientEvent>,
    /// The Live view stream, in order.
    pub viewer: Vec<RemoteViewerEvent>,
}

/// Why entropy from the shell was refused (`JarvisError.remoteEntropy`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum EntropyProblem {
    /// Fewer than `remoteMinEntropyLen()` (32) bytes.
    TooShort,
    /// Obviously not random (all zero, constant, a short repeated pattern).
    NotRandom,
}

impl std::fmt::Debug for RunnerCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RunnerCommand::Tap { x, y } => {
                f.debug_struct("Tap").field("x", x).field("y", y).finish()
            }
            RunnerCommand::LongPress { x, y, duration_ms } => f
                .debug_struct("LongPress")
                .field("x", x)
                .field("y", y)
                .field("duration_ms", duration_ms)
                .finish(),
            RunnerCommand::Swipe {
                from,
                to,
                duration_ms,
            } => f
                .debug_struct("Swipe")
                .field("from", from)
                .field("to", to)
                .field("duration_ms", duration_ms)
                .finish(),
            RunnerCommand::TypeText { text } => f
                .debug_struct("TypeText")
                .field("text_chars", &text.chars().count())
                .finish_non_exhaustive(),
            RunnerCommand::PressKey { key } => {
                f.debug_struct("PressKey").field("key", key).finish()
            }
            RunnerCommand::LaunchApp { bundle_id } => f
                .debug_struct("LaunchApp")
                .field("bundle_id", bundle_id)
                .finish(),
            RunnerCommand::OpenUrl { url } => f.debug_struct("OpenUrl").field("url", url).finish(),
            RunnerCommand::Wait { ms } => f.debug_struct("Wait").field("ms", ms).finish(),
            RunnerCommand::TouchKey { .. } => f.debug_struct("TouchKey").finish_non_exhaustive(),
        }
    }
}

impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Event::Start => f.write_str("Start"),
            Event::Observed { observation } => f
                .debug_struct("Observed")
                .field("observation", observation)
                .finish(),
            Event::ObservedRunnerText { snapshot } => f
                .debug_struct("ObservedRunnerText")
                .field("snapshot", snapshot)
                .finish(),
            Event::ModelOutput { output } => f
                .debug_struct("ModelOutput")
                .field("output", output)
                .finish(),
            Event::ModelFailed { error } => {
                f.debug_struct("ModelFailed").field("error", error).finish()
            }
            Event::ActResult { result } => {
                f.debug_struct("ActResult").field("result", result).finish()
            }
            Event::ToolResult { result } => f
                .debug_struct("ToolResult")
                .field("result", result)
                .finish(),
            Event::UserDecision { approved, by_phone } => f
                .debug_struct("UserDecision")
                .field("approved", approved)
                .field("by_phone", by_phone)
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
