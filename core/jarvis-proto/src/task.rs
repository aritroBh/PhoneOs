//! Task and session configuration.

use serde::{Deserialize, Serialize};

use crate::model::ModelProfile;
use crate::policy::Policy;
use crate::skill::SkillContext;
use crate::tool::ToolSpec;

/// Where a task's request came from (fifteenth review, R2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskOrigin {
    /// Typed on the phone itself, or a spoken transcript the owner confirmed by touch
    /// before it started: the owner's own words.
    #[default]
    Phone,
    /// Sent by a paired remote device: not the owner's words for the typing gate (text the
    /// model types for it asks on the phone).
    Remote,
    /// Heard by the microphone and started without a touch (the hands-free wake phrase, or
    /// push to talk without the confirm step). The microphone cannot tell the owner's voice
    /// from a video, a call on speaker or another person in the room, and the recogniser
    /// may mishear: for every gate this is treated at least as strictly as [`Self::Remote`]
    /// (its text is not the owner's words).
    Voice,
    /// A step of a workflow that came from a file and that the owner has not looked at since
    /// (`Workflow::from_file`): its text is whoever's made the file.
    File,
}

impl TaskOrigin {
    /// Whether the task's text (and the skill arguments it supplied) are the owner's own
    /// words: only for a request typed, or confirmed by touch, on the phone. Every other
    /// origin takes the non-owner branch of each gate. A full match, so that a new origin
    /// has to choose.
    pub fn is_owner_words(self) -> bool {
        match self {
            TaskOrigin::Phone => true,
            TaskOrigin::Remote | TaskOrigin::Voice | TaskOrigin::File => false,
        }
    }
}

/// What the user asked for.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TaskSpec {
    /// Shell-assigned task id.
    pub id: String,
    /// The request in the user's words.
    pub text: String,
    /// Where the request came from (absent from JSON written before the fifteenth review:
    /// the phone).
    #[serde(default)]
    pub origin: TaskOrigin,
    /// Whoever started the task reads its outcome's summary for something (a workflow whose
    /// next step depends on it): the last words have to come from the screen of this run,
    /// also when a learned routine did every step.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub wants_answer: bool,
    /// When the owner asked for this, by the phone's calendar clock (milliseconds since 1970);
    /// 0: not told, or nobody asked for it just now (a step of a workflow).
    ///
    /// The clock of the events starts anew with every run, so it cannot say how long ago the run
    /// before ended. This one is only compared with the task log
    /// (`jarvis_memory::TaskLog::just_before`): it can be set by hand, so nothing is timed by it.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub asked_ms: u64,
    /// The words are the owner's own ([`TaskSpec::origin`]), and a voice set the task off that may
    /// be anybody's: a step of their workflow, whose phrase the microphone heard. See
    /// [`TaskSpec::is_owners_request`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub started_by_voice: bool,
}

/// For serde: a time that was not told is left out of the JSON.
fn is_zero(ms: &u64) -> bool {
    *ms == 0
}

impl TaskSpec {
    /// Creates a task started on the phone.
    pub fn new(id: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            origin: TaskOrigin::Phone,
            wants_answer: false,
            asked_ms: 0,
            started_by_voice: false,
        }
    }

    /// Whether what the owner allowed in advance (a tool approved in an earlier task) speaks for
    /// this task: the words are theirs, and no voice set it off. The words say what may be typed;
    /// they do not say who wants it now.
    pub fn is_owners_request(&self) -> bool {
        self.origin.is_owner_words() && !self.started_by_voice
    }

    /// This task, set off by a voice (see [`TaskSpec::started_by_voice`]).
    #[must_use]
    pub fn started_by_voice(mut self) -> Self {
        self.started_by_voice = true;
        self
    }

    /// This task, started from `origin`.
    #[must_use]
    pub fn from_origin(mut self, origin: TaskOrigin) -> Self {
        self.origin = origin;
        self
    }

    /// This task, whose summary is read for something (see [`TaskSpec::wants_answer`]).
    #[must_use]
    pub fn wanting_answer(mut self, wanted: bool) -> Self {
        self.wants_answer = wanted;
        self
    }

    /// This task, asked for at `ms` (see [`TaskSpec::asked_ms`]).
    #[must_use]
    pub fn asked_at(mut self, ms: u64) -> Self {
        self.asked_ms = ms;
        self
    }
}

/// An installed app the agent may open by name.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppInfo {
    /// Bundle id.
    pub bundle_id: String,
    /// Display name.
    pub name: String,
}

impl AppInfo {
    /// Creates an app entry.
    pub fn new(bundle_id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            bundle_id: bundle_id.into(),
            name: name.into(),
        }
    }
}

/// An app the session can resolve by name without listing it anywhere: the shell's catalog
/// of popular apps, most of which this phone may not have.
///
/// A catalog app only helps `open_app` find a bundle id and name it in questions. It is
/// not in [`SessionConfig::known_apps`], so an icon on the home screen with its name stays
/// an unknown one (which asks).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogApp {
    /// Bundle id.
    pub bundle_id: String,
    /// The name under the Home Screen icon.
    pub name: String,
    /// Other names people say for it.
    pub aliases: Vec<String>,
}

/// Everything a session needs besides the task and memory.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionConfig {
    /// Safety policy.
    pub policy: Policy,
    /// Tools on offer.
    pub tools: Vec<ToolSpec>,
    /// Model capabilities.
    pub model: ModelProfile,
    /// Installed apps for name to bundle id resolution.
    pub known_apps: Vec<AppInfo>,
    /// Bundle ids of Jarvis's own bundles (the app itself first, then its own test runner
    /// apps), which never need first-use approval. Twenty-fifth review: an exact list,
    /// matched exactly and case-sensitively — no prefix, suffix or wildcard rule, so an
    /// app whose id merely extends Jarvis's (`dev.jarvis.app.evil`) is just another app.
    /// Empty (the default): no app is Jarvis's own. The shell builds it from its own
    /// bundle id as the OS reports it (`JarvisOwnBundles.ids(main:)`).
    pub agent_bundle_ids: Vec<String>,
    /// Sixteenth review: whether this run drives Jarvis's own app (`agent_bundle_ids`). Off
    /// (the default, also when absent from JSON): while Jarvis's own app is in front the
    /// model gets a fixed one-line stub instead of its screen (no labels, values or
    /// screenshot), nothing there can be acted on, and that screen is not something Jarvis
    /// read (confinement, Rule T). The simulator UI tests turn it on to drive the
    /// Playground screens; then the own app is a context like any other.
    pub drive_own_app: bool,
    /// The app in front when the task begins need not be what the task means: it was spoken
    /// behind whatever the owner had open. Unless its words are about what is on the screen, an
    /// app on the deny list is then left for the Home Screen unread. Off (the default, also when
    /// absent from JSON): it ends the task.
    pub front_app_by_chance: bool,
    /// The skill this session runs under, if any: adds the owner's guidance to the prompt
    /// and, with `confine_to_apps`, keeps the session inside the skill's apps. Absent from
    /// JSON written before skills existed (and omitted when `None`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<SkillContext>,
    /// Apps `open_app` can name besides `known_apps` (see [`CatalogApp`]). Never listed in
    /// a prompt. Absent from JSON written before it existed (and omitted when empty).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub catalog: Vec<CatalogApp>,
}
