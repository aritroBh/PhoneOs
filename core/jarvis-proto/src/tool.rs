//! Tools the agent can call instead of driving the UI.

use serde::{Deserialize, Serialize};

use crate::policy::RiskCategory;

/// How the shell names the tool of a Shortcut the owner listed: this, then the Shortcut's own
/// name (`shortcut_run:Log water`). One tool per Shortcut, so each has its own first use, its
/// own "ask every time" and its own place in the flow rule.
pub const SHORTCUT_TOOL_PREFIX: &str = "shortcut_run:";

/// How a tool is reached, cheapest and most reliable first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    /// Apple frameworks inside Jarvis (EventKit, Contacts...).
    Native,
    /// A Shortcuts shortcut run via URL scheme.
    Shortcut,
    /// UI control through the runner.
    Ui,
}

/// JSON type of a tool parameter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParamKind {
    /// A string.
    #[default]
    String,
    /// An integer.
    Integer,
    /// Any number.
    Number,
    /// A boolean.
    Boolean,
    /// A day in the phone's local calendar, written `YYYY-MM-DD` (ISO 8601). The agent refuses
    /// any other shape and a day that does not exist, with the reason, before the tool runs.
    Date,
    /// A local wall-clock time on a day, written `YYYY-MM-DDTHH:MM` (ISO 8601, no time zone).
    /// The agent refuses any other shape, a time that does not exist on any day and a value
    /// with a zone. Whether the phone's own zone skips that time (daylight saving) is the
    /// tool's to refuse: the core has no time zone.
    DateTime,
    /// A length of time, written `HH:MM:SS` (`00:10:00` is ten minutes), from one second to
    /// under a day. The agent refuses any other shape, with the reason.
    Duration,
    /// One of these words, exactly (compared ignoring case); anything else is refused naming
    /// them. A closed set the shell declares, so a value of it is not text the model wrote.
    Choice(Vec<String>),
}

/// One parameter of a tool.
///
/// The spec names `ToolParam` without fields; this is the minimal shape needed to describe a
/// parameter to the model and to build a JSON schema for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolParam {
    /// Parameter name (JSON key in `args`).
    pub name: String,
    /// What the parameter means, shown to the model.
    #[serde(default)]
    pub description: String,
    /// JSON type.
    #[serde(default)]
    pub kind: ParamKind,
    /// Whether the parameter must be present.
    #[serde(default)]
    pub required: bool,
}

/// A tool the shell offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSpec {
    /// Unique name the model uses in `call_tool`.
    pub name: String,
    /// What the tool does, shown to the model.
    pub description: String,
    /// Parameters.
    #[serde(default)]
    pub params: Vec<ToolParam>,
    /// How the tool is reached.
    pub tier: Tier,
    /// Declared risk; drives confirmation.
    #[serde(default)]
    pub risk: RiskCategory,
    /// Bundle id of the app the tool acts on, if any.
    #[serde(default)]
    pub app: Option<String>,
    /// Seventeenth review (Rule T): the tool reaches no place beyond what its own
    /// arguments name and its results come from nowhere else (a clock, an echo). A tool
    /// that is not self-contained (the default: fail closed) reaches many places — a
    /// generic fetch, a shortcut — so its own earlier results are a source for its later
    /// calls (`jarvis_safety::Confinement::unallowed`).
    ///
    /// With an [`Self::app`]: the tool reaches nothing but that app's own data (the owner's
    /// calendar through EventKit, for the Calendar app), so for Rule T it is that app
    /// (`jarvis_safety::tool_place`).
    #[serde(default)]
    pub self_contained: bool,
    /// What the tool returns is a public fact: no one's secret and no other party's words
    /// (the time of day). Counts only for a self-contained tool with no app and no parameter,
    /// see [`Self::is_public_fact`]. Off by default (fail closed): the battery level or the
    /// free storage is the owner's, not public.
    #[serde(default)]
    pub public_fact: bool,
    /// The owner is asked before every call, on the phone, whatever categories the owner
    /// relaxed and whatever the app's trust level (a Shortcut marked "Ask every time").
    #[serde(default)]
    pub always_ask: bool,
    /// Words of a request this tool serves ("meeting", "tomorrow"), used only to choose which
    /// tools a prompt lists. Never shown to the model or the owner.
    #[serde(default)]
    pub keywords: Vec<String>,
}

impl ToolSpec {
    /// Whether the tool is no place for Rule T: it says it returns a public fact
    /// ([`Self::public_fact`]), reaches nothing (`self_contained`, no `app`) and takes no
    /// parameter. Nothing can be handed to it, and what it returns was read from nowhere.
    pub fn is_public_fact(&self) -> bool {
        self.public_fact && self.self_contained && self.app.is_none() && self.params.is_empty()
    }
}

/// A request for the shell to run a tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    /// Tool name.
    pub name: String,
    /// Arguments as a JSON object.
    #[serde(default)]
    pub args: serde_json::Value,
}

/// The shell's reply to a tool call.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ToolResult {
    /// Whether the tool succeeded.
    pub ok: bool,
    /// Text output shown to the model.
    #[serde(default)]
    pub output: String,
    /// Error text when `ok` is false.
    #[serde(default)]
    pub error: Option<String>,
    /// The call was made and nobody can say whether the tool ran (no answer in time):
    /// `ok` is false, and the session does not make the same call again by itself. Absent in
    /// JSON when false, so older JSON and shells keep working.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unanswered: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature serde asks for
fn is_false(v: &bool) -> bool {
    !*v
}

impl ToolResult {
    /// The call was made, no answer came (`error`: why), and whether the tool ran is unknown.
    pub fn unanswered(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            output: String::new(),
            error: Some(error.into()),
            unanswered: true,
        }
    }
}
