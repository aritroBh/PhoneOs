//! The learned-flow data model: a recorded sequence of UI steps keyed by intent and app.
//!
//! A flow holds the owner's own words (the request, and typed text that is part of it), app
//! ids, and what the screens looked like as hashes and flags ([`crate::look`]). It never
//! holds text from a screen or text the model wrote.

use std::collections::BTreeMap;

use jarvis_proto::{CompactScreen, Direction, Role};
use serde::{Deserialize, Serialize};

use crate::look::{End, Seen};

/// Maximum number of steps in a recordable flow.
pub const MAX_STEPS: usize = 64;

/// Slot number to the text bound for it from the task (see [`crate::intent::match_slotted`]).
pub type Bindings = BTreeMap<u32, String>;

/// FNV-1a 64-bit hash, hand-written so it is stable across Rust versions.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Deterministic flow id: FNV-1a 64 of intent key and app, as 16 hex digits.
pub fn flow_id(intent_key: &str, app_bundle_id: &str) -> String {
    flow_id_under(intent_key, app_bundle_id, None)
}

/// [`flow_id`] of a flow learned under a skill ([`Flow::context`]).
pub(crate) fn flow_id_under(intent_key: &str, app_bundle_id: &str, context: Option<u64>) -> String {
    let mut bytes = Vec::with_capacity(intent_key.len() + app_bundle_id.len() + 10);
    bytes.extend_from_slice(intent_key.as_bytes());
    bytes.push(0);
    bytes.extend_from_slice(app_bundle_id.as_bytes());
    if let Some(c) = context {
        bytes.push(0);
        bytes.extend_from_slice(&c.to_le_bytes());
    }
    format!("{:016x}", fnv1a64(&bytes))
}

/// Diagnostic signature of a screen: hash of the app and the element fingerprints in order.
/// Informational only; replay never gates on it because screens carry volatile content.
pub fn screen_signature(screen: &CompactScreen) -> u64 {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(screen.app_bundle_id.as_bytes());
    for e in &screen.elements {
        bytes.push(0);
        bytes.extend_from_slice(&e.fingerprint.to_le_bytes());
    }
    fnv1a64(&bytes)
}

/// Text to type: a literal, or a slot filled from the task at replay time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FlowText {
    /// Fixed text.
    Literal {
        /// The text.
        text: String,
    },
    /// Text bound from the task, by slot number.
    Slot {
        /// Slot number (`{n}` in the intent key).
        slot: u32,
    },
    /// A profile field, by key: replayed as the `{{profile.KEY}}` placeholder, which the
    /// agent substitutes at execution time. The value is never stored.
    Profile {
        /// Profile key as the model wrote it (aliases resolve at substitution).
        key: String,
    },
}

/// What a recorded step does. Mirrors the UI subset of `Action`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FlowAction {
    /// Tap the step's target.
    Tap,
    /// Press and hold the step's target.
    LongPress {
        /// Hold duration in milliseconds.
        duration_ms: u64,
    },
    /// Type into the step's target, or the focused field when it has none.
    Type {
        /// What to type.
        text: FlowText,
        /// Press Return afterwards.
        #[serde(default)]
        submit: bool,
    },
    /// Clear the step's target.
    Clear,
    /// Scroll the step's target, or the screen when it has none.
    Scroll {
        /// Scroll direction.
        direction: Direction,
    },
    /// Swipe on the step's target, or across the screen when it has none.
    Swipe {
        /// Finger direction.
        direction: Direction,
    },
    /// Go to the home screen.
    PressHome,
    /// Launch an app by bundle id or display name.
    OpenApp {
        /// Bundle id or display name.
        app: String,
    },
    /// Open a URL.
    OpenUrl {
        /// The URL.
        url: String,
    },
    /// Wait for the UI to settle.
    Wait {
        /// Milliseconds.
        ms: u64,
    },
    /// Stop replaying here and give control back to the model (secure or sensitive input).
    HandBack {
        /// Why control is handed back.
        reason: String,
    },
}

impl FlowAction {
    /// True when the step cannot run without a resolved target control.
    pub fn needs_target(&self) -> bool {
        matches!(
            self,
            FlowAction::Tap | FlowAction::LongPress { .. } | FlowAction::Clear
        )
    }

    /// True when the step acts on the contents of the foreground app, so the expected app must
    /// be in front. App-switching and waiting steps are exempt.
    pub fn acts_on_screen(&self) -> bool {
        !matches!(
            self,
            FlowAction::PressHome
                | FlowAction::OpenApp { .. }
                | FlowAction::OpenUrl { .. }
                | FlowAction::Wait { .. }
                | FlowAction::HandBack { .. }
        )
    }
}

/// One recorded step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStep {
    /// Fingerprint of the target control, if the step has one.
    #[serde(default)]
    pub fingerprint: Option<u64>,
    /// Role of the target control.
    #[serde(default)]
    pub role: Option<Role>,
    /// What the owner may read of the target's name: the words of it that are their own (a
    /// value of the request as its slot) or stand on every app's buttons, `…` for the rest.
    /// Empty when there are none, and for steps recorded before it was kept. A replay uses
    /// only a control whose name holds these words, so what the owner reads is what happens.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub called: String,
    /// The whole name of the target, which older versions stored. Only read: loading a memory
    /// takes from it what may be kept ([`FlowStep::called`]) and drops it.
    #[serde(default, skip_serializing)]
    pub label: String,
    /// The steps before this one only led to its page, and the page says by itself all that
    /// they were chosen by (Sam's chat, Wi-Fi's settings). When the app was left there, a
    /// replay goes on from here.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub starts_here: bool,
    /// What the page and the target looked like. `None` for steps recorded before it was
    /// kept: such a step is not replayed (nothing tells whether it still means the same),
    /// unless it opens the app the flow starts in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen: Option<Seen>,
    /// Foreground app the step was recorded in.
    #[serde(default)]
    pub app_bundle_id: String,
    /// The action.
    pub action: FlowAction,
    /// Diagnostic [`screen_signature`] of the screen before the step.
    #[serde(default)]
    pub screen_hash_before: u64,
    /// Seventeenth review: the place the step's input went to when it was recorded (the
    /// app and the site, as `jarvis_safety::FlowContext::key` writes it; several joined
    /// with `|`). `None` for steps recorded before it was stored: such a step is replayed
    /// as an input into a place it may not have been recorded in (Rule T applies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

impl FlowStep {
    /// A step of which only the app and the action are known.
    pub fn new(app_bundle_id: impl Into<String>, action: FlowAction) -> Self {
        Self {
            fingerprint: None,
            role: None,
            called: String::new(),
            label: String::new(),
            starts_here: false,
            seen: None,
            app_bundle_id: app_bundle_id.into(),
            action,
            screen_hash_before: 0,
            place: None,
        }
    }
}

/// Runs in a row in which a flow did not fit, after which it is not replayed any more. It
/// may have worked a hundred times before: an app that was redesigned does not go back.
pub const MAX_MISSES: u32 = 3;

/// A learned flow: the UI steps that completed a task once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flow {
    /// Deterministic id, see [`flow_id`].
    pub id: String,
    /// App the work happens in (see `Recorder::finish`).
    #[serde(default)]
    pub app_bundle_id: String,
    /// Normalised task text, possibly with `{n}` slot placeholders.
    pub intent_key: String,
    /// The request as the owner wrote it, the values that change shown as an ellipsis: for
    /// the owner's list of routines. Empty for flows recorded before it was kept.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub request: String,
    /// The skill (its instructions and values, as a hash) the flow was learned under; it is
    /// found for a run under exactly the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<u64>,
    /// Per slot, what its values held beyond a plain phrase (a time, a number, a second
    /// request...): another value holding more goes to the model.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub takes: BTreeMap<u32, u8>,
    /// The request wants to be told something: the flow goes the way there and the model
    /// reads the answer from the screen of the moment.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub asks: bool,
    /// Recorded steps.
    #[serde(default)]
    pub steps: Vec<FlowStep>,
    /// What the last screen looked like. `None`: not known, so the model looks at the end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<End>,
    /// Runs that completed the task (the recording run counts as one).
    #[serde(default)]
    pub successes: u32,
    /// Runs that failed or in which the flow did not fit.
    #[serde(default)]
    pub failures: u32,
    /// Failures since the last success (see [`MAX_MISSES`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub misses: u32,
    /// When the flow was last recorded or used, as an order (higher is later): stamps come
    /// from `FlowStore::next_stamp`. A run's own clock starts near zero, so its time would
    /// say nothing beside another run's. (The name is older than that.)
    #[serde(default)]
    pub last_used_ms: u64,
    /// Set once the flow has been retired; retired flows are never replayed.
    #[serde(default)]
    pub retired: bool,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // the signature serde asks for
fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Flow {
    /// A flow of these steps that worked once, of which nothing else is known: the model
    /// looks at its end.
    pub fn new(intent_key: String, app_bundle_id: String, steps: Vec<FlowStep>) -> Self {
        Self {
            id: flow_id(&intent_key, &app_bundle_id),
            app_bundle_id,
            intent_key,
            request: String::new(),
            context: None,
            takes: BTreeMap::new(),
            asks: false,
            steps,
            end: None,
            successes: 1,
            failures: 0,
            misses: 0,
            last_used_ms: 1,
            retired: false,
        }
    }

    /// Total recorded runs of this flow.
    pub fn uses(&self) -> u32 {
        self.successes.saturating_add(self.failures)
    }

    /// True when the retirement rule applies: at least 3 uses and more failures than
    /// successes, or [`MAX_MISSES`] failures in a row.
    pub fn should_retire(&self) -> bool {
        (self.uses() >= 3 && self.failures > self.successes) || self.misses >= MAX_MISSES
    }

    /// How far the flow goes on its own: its steps before control is handed back, and
    /// whether that is all of them. A longer way without the model compares as greater.
    pub fn reach(&self) -> (bool, usize) {
        let own = self
            .steps
            .iter()
            .position(|s| matches!(s.action, FlowAction::HandBack { .. }))
            .unwrap_or(self.steps.len());
        (own == self.steps.len(), own)
    }

    /// Whether the flow opens its app itself, so that it can begin on the home screen.
    pub(crate) fn opens_its_app(&self) -> bool {
        self.steps
            .first()
            .is_some_and(|s| matches!(s.action, FlowAction::OpenApp { .. }))
    }

    /// Opens its app the way `other` does, when it was learned with the app in front already.
    pub(crate) fn open_the_app_like(&mut self, other: &Flow) {
        let begins_in = self.steps.first().map(|s| s.app_bundle_id.clone());
        let opens = other.steps.first().filter(
            |s| matches!(&s.action, FlowAction::OpenApp { app } if Some(app) == begins_in.as_ref()),
        );
        if let Some(step) = opens.filter(|_| !self.opens_its_app()) {
            self.steps.insert(0, step.clone());
        }
    }

    /// Takes over which values `other`, learned for the same request in the same app, has seen
    /// typed whole ([`Flow::takes`]).
    pub(crate) fn also_takes(&mut self, other: &Flow) {
        if self.intent_key == other.intent_key && self.app_bundle_id == other.app_bundle_id {
            for (slot, held) in &other.takes {
                *self.takes.entry(*slot).or_insert(0) |= held;
            }
        }
    }

    /// Whether `other` takes the same steps on the same controls (what the screens looked
    /// like beside them may differ, and so may the waits between them).
    pub(crate) fn same_way(&self, other: &Flow) -> bool {
        let steps = |f: &Flow| -> Vec<FlowStep> {
            let is_wait = |s: &FlowStep| matches!(s.action, FlowAction::Wait { .. });
            f.steps.iter().filter(|s| !is_wait(s)).cloned().collect()
        };
        same_steps(&steps(self), &steps(other))
    }

    /// Whether this flow goes to the page `other` begins on: `other` was learned with the app
    /// left there, and knows less of the way.
    pub(crate) fn leads_to_where(&self, other: &Flow) -> bool {
        let pages = |f: &Flow| -> Vec<(String, Option<u64>)> {
            let on_screen = f.steps.iter().filter(|s| s.action.acts_on_screen());
            on_screen
                .filter_map(|s| Some((s.app_bundle_id.clone(), s.seen.as_ref()?.page.title)))
                .chain(f.end.iter().map(End::place))
                .collect()
        };
        let (mine, others) = (pages(self), pages(other));
        match (mine.split_first(), others.first()) {
            (Some((first, behind)), Some(start @ (_, Some(_)))) => {
                first != start && behind.contains(start)
            }
            _ => false,
        }
    }

    /// Where in this flow `other` begins, when `other` was learned with the app left on a
    /// page this one leads to and can start at ([`FlowStep::starts_here`]): from there on both
    /// do the same, and this one knows the way there as well.
    pub(crate) fn begins_in(&self, other: &Flow) -> Option<usize> {
        let there = other
            .steps
            .iter()
            .position(|s| s.action.acts_on_screen())
            .unwrap_or(other.steps.len());
        let rest = other.steps.get(there..)?;
        let at = self.steps.len().checked_sub(rest.len())?;
        let told = match self.steps.get(at) {
            Some(step) => step.starts_here,
            None => self.end.as_ref().is_some_and(End::is_told),
        };
        let longer = self
            .steps
            .get(..at)?
            .iter()
            .any(|s| s.action.acts_on_screen());
        (told && longer && same_steps(self.steps.get(at..)?, rest)).then_some(at)
    }
}

/// Whether two rows of steps do the same with the same controls.
fn same_steps(a: &[FlowStep], b: &[FlowStep]) -> bool {
    let control = |s: &FlowStep| s.seen.as_ref().and_then(Seen::control);
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.action == b.action
                && a.role == b.role
                && a.app_bundle_id == b.app_bundle_id
                && control(a) == control(b)
        })
}
