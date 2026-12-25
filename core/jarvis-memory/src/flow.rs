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
/// Most text a flow may hold, in bytes: its key and the request, what it types, the links it
/// opens, its places, and in files of older versions the names of its controls. Links and names
/// come from pages and apps, which can make them as long as they like, and the whole memory is
/// read before every task. Real flows hold a few hundred bytes; 200 flows at the limit are 3 MB.
pub const MAX_FLOW_TEXT: usize = 16 * 1024;
/// Most values (texts, numbers, lists...) a flow may hold as it is stored. A step holds about
/// 20, and as many more as words of the request stand on its page. (For all flows together see
/// `store::MAX_STORED_VALUES`.)
pub const MAX_FLOW_VALUES: usize = 3_000;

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
    /// The bytes of text the action holds.
    fn text_len(&self) -> usize {
        match self {
            FlowAction::Type { text, .. } => match text {
                FlowText::Literal { text } => text.len(),
                FlowText::Slot { .. } => 0,
                FlowText::Profile { key } => key.len(),
            },
            FlowAction::OpenApp { app } => app.len(),
            FlowAction::OpenUrl { url } => url.len(),
            FlowAction::HandBack { reason } => reason.len(),
            FlowAction::Tap
            | FlowAction::LongPress { .. }
            | FlowAction::Clear
            | FlowAction::Scroll { .. }
            | FlowAction::Swipe { .. }
            | FlowAction::PressHome
            | FlowAction::Wait { .. } => 0,
        }
    }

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
    /// with `|`), as [`place_hash`]: which sites the owner uses is not kept. `None` for
    /// steps recorded before it was stored: such a step is replayed as an input into a
    /// place it may not have been recorded in (Rule T applies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<String>,
}

/// [`FlowStep::place`] of the place with this key; of what is such a hash already, itself.
pub(crate) fn place_hash(key: &str) -> String {
    if key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit()) {
        return key.to_owned();
    }
    format!("{:016x}", fnv1a64(key.as_bytes()))
}

impl FlowStep {
    /// The bytes of text the step holds (see [`MAX_FLOW_TEXT`]).
    fn text_len(&self) -> usize {
        self.label.len()
            + self.called.len()
            + self.role.as_ref().map_or(0, |r| r.as_str().len())
            + self.app_bundle_id.len()
            + self.place.as_ref().map_or(0, String::len)
            + self.action.text_len()
    }

    /// At least as many values as the step holds when it is stored: its own fields and those
    /// of its action, and what is kept of the screen.
    fn values(&self) -> usize {
        12 + self.seen.as_ref().map_or(0, Seen::values)
    }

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
    /// The id of the skill it was learned under, whether or not that decided more than the
    /// words did. When the owner deletes the skill or switches it off, the flow is forgotten
    /// ([`crate::FlowStore::of_skill`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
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
            skill: None,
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

    /// Whether the flow is no larger than one may be ([`MAX_FLOW_TEXT`] and
    /// [`MAX_FLOW_VALUES`]).
    pub(crate) fn is_small(&self) -> bool {
        let text = self.intent_key.len()
            + self.request.len()
            + self.skill.as_ref().map_or(0, String::len)
            + self.app_bundle_id.len()
            + self.steps.iter().map(FlowStep::text_len).sum::<usize>();
        text <= MAX_FLOW_TEXT && self.values() <= MAX_FLOW_VALUES
    }

    /// At least as many values as the flow holds when it is stored.
    pub(crate) fn values(&self) -> usize {
        17 + self.takes.len()
            + self.steps.iter().map(FlowStep::values).sum::<usize>()
            + self.end.as_ref().map_or(0, End::values)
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
        // An alert is no page: it comes once, in front of one.
        let pages = |f: &Flow| -> Vec<(String, Option<u64>)> {
            let on_screen = f.steps.iter().filter(|s| s.action.acts_on_screen());
            on_screen
                .filter_map(|s| Some((s, &s.seen.as_ref()?.page)))
                .filter(|(_, page)| !page.is_in_front())
                .map(|(s, page)| (s.app_bundle_id.clone(), page.name()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// The values in `v` as the shell counts them: every one but the outermost, and one more
    /// for an empty list.
    fn count(v: &Value) -> usize {
        match v {
            Value::Array(items) => items.iter().map(|i| 1 + count(i)).sum::<usize>().max(1),
            Value::Object(items) => items.values().map(|i| 1 + count(i)).sum::<usize>().max(1),
            _ => 0,
        }
    }

    /// `Flow::values` is counted from the lengths of the lists, not by writing the flow. With
    /// every field there is, it must not say less than what is written.
    #[test]
    fn no_flow_holds_more_values_than_it_says() {
        let page = json!({
            "title": 1, "heading": 2, "front": true, "words": [0, 1, 2, 3], "numbers": [4, 5],
            "values": [1, 2], "states": {"all": 3}, "fields": [1, 2, 3], "texts": 4
        });
        let step = json!({
            "fingerprint": 1, "role": "button", "called": "Send", "starts_here": true,
            "seen": {"page": page, "mark": {
                "name": 1, "row": 2, "head": 3, "state": 4, "empty": true, "beside": [1, 2, 3, 4],
                "opens": true, "place": {"among": 2}, "rivals": 1
            }},
            "app_bundle_id": "com.example.a",
            "action": {"type": "type", "text": {"type": "slot", "slot": 1}, "submit": true},
            "screen_hash_before": 5, "place": "com.example.a"
        });
        let written = json!({
            "id": "x", "app_bundle_id": "com.example.a", "intent_key": "text {1}",
            "request": "Text \u{2026}", "context": 7, "takes": {"1": 3}, "asks": true,
            "steps": [step, step],
            "end": {
                "app": "com.example.a", "page": page, "target": 1, "controls": [1, 2, 3],
                "least": 3, "appeared": {"texts": [1, 2]}, "anywhere": true, "told": true
            },
            "successes": 1, "failures": 1, "misses": 1, "last_used_ms": 9, "retired": true
        });
        let flow: Flow = serde_json::from_value(written.clone()).unwrap();
        // Nothing here was misspelt, or it would be missing.
        assert_eq!(serde_json::to_value(&flow).unwrap(), written);
        let counted = count(&written);
        assert!(flow.values() >= counted, "{} < {counted}", flow.values());
        assert!(flow.values() <= counted + counted / 4, "far more than that");
    }
}
