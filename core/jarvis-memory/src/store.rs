//! The flow store and the top-level, versioned `MemoryStore`.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use std::cmp::Reverse;
use std::collections::BTreeSet;

use crate::flow::{
    flow_id_under, place_hash, Bindings, Flow, FlowAction, FlowStep, FlowText, MAX_STEPS,
};
use crate::intent::{
    intent_key, is_slotted, match_slotted, renormalize_key, says_more, words_of_key,
};
use crate::log::{LogEntry, TaskLog};
use crate::look::{said_of, Own};
use crate::private::{holds_value, is_private};
use crate::profile::{Profile, ProfileField};
use crate::recorder::is_only_a_site;
use crate::request::{runs_on_from_a_name, Request};
use crate::words::{holds, mentions, tokens};

/// Current schema version written by [`MemoryStore::to_json`].
pub const SCHEMA_VERSION: u32 = 1;
/// Default cap on stored flows.
pub const MAX_FLOWS: usize = 200;
/// Most values (texts, numbers, lists...) of all flows together. The shell takes a memory file
/// with far more values than Jarvis can have written for a damaged one
/// (`FileMemoryStore.maxValues`), so there is a most. 200 ordinary flows hold about 40,000.
pub const MAX_STORED_VALUES: usize = 200_000;
/// Most approved apps kept and read from one input.
pub const MAX_APPROVED_APPS: usize = 500;
/// Longest bundle id accepted into `approved_apps`, in bytes. The same bound for a site (a
/// host name is at most 253 bytes, RFC 1035) and a tool's name.
pub const MAX_BUNDLE_ID_LEN: usize = 256;
/// Most flows, profile fields or log entries read from one input; the rest are ignored.
pub const MAX_PARSED_ITEMS: usize = 1000;

/// Errors from loading or saving memory.
#[derive(Debug, thiserror::Error)]
pub enum MemoryError {
    /// The bytes are not valid JSON (or serialization failed).
    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The data was written by a newer, incompatible version.
    #[error("memory schema version {found} is newer than supported version {supported}")]
    NewerSchema {
        /// Version in the data.
        found: u64,
        /// Highest version this build reads.
        supported: u32,
    },
    /// The JSON is valid but not shaped like a memory store.
    #[error("invalid memory data: {0}")]
    Invalid(String),
}

/// What [`FlowStore::upsert`] did with a flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpsertOutcome {
    /// No flow with this key and app existed; the flow was added.
    Inserted,
    /// An existing flow was replaced.
    Replaced,
    /// The existing flow was better (shorter or equal, still live); the new one was dropped.
    Kept,
}

/// Learned flows, sorted by id, bounded in number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlowStore {
    #[serde(default)]
    flows: Vec<Flow>,
    #[serde(skip, default = "default_cap")]
    max_flows: usize,
}

fn default_cap() -> usize {
    MAX_FLOWS
}

impl Default for FlowStore {
    fn default() -> Self {
        Self {
            flows: Vec::new(),
            max_flows: MAX_FLOWS,
        }
    }
}

impl FlowStore {
    /// An empty store with the default cap.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty store keeping at most `max_flows` (at least 1) flows.
    pub fn with_capacity(max_flows: usize) -> Self {
        Self {
            flows: Vec::new(),
            max_flows: max_flows.max(1),
        }
    }

    /// Number of stored flows, retired ones included.
    pub fn len(&self) -> usize {
        self.flows.len()
    }

    /// True when no flows are stored.
    pub fn is_empty(&self) -> bool {
        self.flows.is_empty()
    }

    /// Stored flows ordered by id.
    pub fn flows(&self) -> &[Flow] {
        &self.flows
    }

    /// The flow with this id.
    pub fn get(&self, id: &str) -> Option<&Flow> {
        self.flows.iter().find(|f| f.id == id)
    }

    /// Finds the live flow for a task (see [`FlowStore::find_for`]).
    pub fn find(&self, task_text: &str) -> Option<(Flow, Bindings)> {
        self.find_for(&Request::new(task_text))
    }

    /// Finds the live flow for a request: an exact intent-key match, else a slotted match
    /// with bindings, learned under the same skill with the same values, or under none.
    ///
    /// Nothing is found, and the model decides, when:
    /// * the flow is retired, or several match and none of them says more of the request's
    ///   words than the others (the same task learned in two apps);
    /// * a value holds more than the values the flow was taught with (a day, a number, a
    ///   second request: "remind me to {1}" does not swallow "take my pills tomorrow at 9"),
    ///   or goes on with a name in front of it ("text Anna {1}" and "Text Anna Smith ...");
    /// * the request holds something private.
    pub fn find_for(&self, request: &Request) -> Option<(Flow, Bindings)> {
        let key = intent_key(request.text());
        if key.is_empty() || request.owner_texts().any(is_private) {
            return None;
        }
        let live = || {
            self.flows
                .iter()
                .filter(|f| !f.retired && f.context == request.context())
        };
        let exact: Vec<&Flow> = live().filter(|f| f.intent_key == key).collect();
        match exact.as_slice() {
            [one] => return Some(((*one).clone(), Bindings::new())),
            [] => {}
            _ => return None,
        }
        let mut found: Vec<(&Flow, Bindings)> = Vec::new();
        for f in live().filter(|f| is_slotted(&f.intent_key)) {
            if let Some(values) = match_slotted(&f.intent_key, request.text()) {
                found.push((f, values));
            }
        }
        // Of several the one that says more of the request's words than every other.
        let says_most = |f: &Flow| {
            let others = found.iter().filter(|(o, _)| o.id != f.id);
            others
                .map(|(o, _)| o)
                .all(|o| says_more(&f.intent_key, &o.intent_key))
        };
        let at = found.iter().position(|(f, _)| says_most(f))?;
        let (flow, values) = found.swap_remove(at);
        let fits = values.iter().all(|(slot, value)| {
            request.value_fits(value, flow.takes.get(slot).copied().unwrap_or(0))
        });
        (fits && !runs_on_from_a_name(request.text(), &values)).then(|| (flow.clone(), values))
    }

    /// The stamp for a flow that is used or learned now (`Flow::last_used_ms`): later than
    /// every stamp in the store.
    pub fn next_stamp(&self) -> u64 {
        self.flows
            .iter()
            .map(|f| f.last_used_ms)
            .max()
            .unwrap_or(0)
            .saturating_add(1)
    }

    /// Adds a flow learned while no other was replayed. With the same intent key, app and
    /// skill it replaces the old one only if it is better: the old one is retired or was
    /// recorded before Jarvis kept what tells whether a step still fits, the new one goes
    /// further without the model, or as far in no more steps. One that began where the app had
    /// been left does not take the place of one that begins at the front. Either way the flow
    /// that stays may take every value that was typed whole for this request. The id is
    /// recomputed. Over the cap, the least recently used flow (never the one just stored) is
    /// evicted.
    ///
    /// Flows for the same words in two apps are not replayed, as nothing says which is meant
    /// ([`FlowStore::find_for`]). When the words were meant for the same app twice in a row,
    /// they are not meant for the other one any more.
    ///
    /// A flow for one text only is not kept beside one for any text that does the same request:
    /// the run did not have to type, because the text stood there, and the next time it will not.
    pub fn upsert(&mut self, mut flow: Flow) -> UpsertOutcome {
        flow.id = flow_id_under(&flow.intent_key, &flow.app_bundle_id, flow.context);
        let does_it_for_any_text = |f: &&Flow| {
            !f.retired
                && f.context == flow.context
                && is_slotted(&f.intent_key)
                && (f.reach().0 || !flow.reach().0)
                && match_slotted(&f.intent_key, &flow.intent_key).is_some()
        };
        if !is_slotted(&flow.intent_key) && self.flows.iter().any(|f| does_it_for_any_text(&f)) {
            return UpsertOutcome::Kept;
        }
        let Some(old) = self.flows.iter_mut().find(|f| f.id == flow.id) else {
            return self.insert(flow, UpsertOutcome::Inserted);
        };
        let last = std::mem::replace(&mut old.last_used_ms, flow.last_used_ms);
        flow.open_the_app_like(old);
        let outcome = if is_better(&flow, old) {
            flow.also_takes(old);
            *old = flow.clone();
            UpsertOutcome::Replaced
        } else {
            old.also_takes(&flow);
            UpsertOutcome::Kept
        };
        self.flows.retain(|f| {
            f.id == flow.id
                || f.last_used_ms > last
                || f.intent_key != flow.intent_key
                || f.context != flow.context
        });
        self.evict(Some(&flow.id));
        outcome
    }

    /// Learns `flow` from a run in which a replay of the flow `old_id` did not fit. The way
    /// that worked takes the place of the old one, unless
    ///
    /// * it leaves more to the model, or
    /// * it only began further on, on a page the old one leads to: the app was left there
    ///   today, and will not be the next time.
    ///
    /// Once the old one is retired, the new one replaces it in any case. A flow with another
    /// key is stored beside it, or in its place when the old one was for one text only and the
    /// new one is for any.
    pub fn learn_after_a_miss(&mut self, old_id: &str, flow: Flow) {
        let Some(old) = self.get(old_id) else {
            return;
        };
        if flow.intent_key != old.intent_key {
            // One for any text does what the one for this text alone did, and it worked.
            let does_as_much = flow.reach().0 && (flow.opens_its_app() || !old.opens_its_app());
            if does_as_much && match_slotted(&flow.intent_key, &old.intent_key).is_some() {
                self.remove(old_id);
            }
            self.upsert(flow);
            return;
        }
        let further_on = old.leads_to_where(&flow) && old.begins_in(&flow).is_none();
        let knows_less = !flow.reach().0 && old.reach().0;
        if old.retired || !(further_on || knows_less) {
            self.replace(old_id, flow);
        }
    }

    /// Puts `flow`, which did the same request, in the place of the flow `old_id`: whatever
    /// its length, and whatever app it ends in. When only the end looked different, both
    /// looks are right ones from now on. When the app had been left on a page of the old way,
    /// the way there is kept.
    pub fn replace(&mut self, old_id: &str, mut flow: Flow) {
        flow.id = flow_id_under(&flow.intent_key, &flow.app_bundle_id, flow.context);
        let old = self.get(old_id);
        if let Some((old, at)) = old.and_then(|o| Some((o, o.begins_in(&flow)?))) {
            let own = flow.steps.iter().filter(|s| s.action.acts_on_screen());
            let mut own: Vec<FlowStep> = own.cloned().collect();
            if let Some(first) = own.first_mut() {
                first.starts_here = true;
            }
            flow.steps = old.steps.iter().take(at).cloned().chain(own).collect();
        }
        if let Some(old) = self.get(old_id) {
            flow.open_the_app_like(old);
            flow.also_takes(old);
            if old.same_way(&flow) {
                flow.end = match (old.end.clone(), flow.end.take()) {
                    (Some(a), Some(b)) => Some(a.joined_with(b)),
                    (_, new) => new,
                };
            }
        }
        self.flows.retain(|f| {
            f.id != old_id && (f.intent_key != flow.intent_key || f.context != flow.context)
        });
        self.insert(flow, UpsertOutcome::Inserted);
    }

    fn insert(&mut self, flow: Flow, outcome: UpsertOutcome) -> UpsertOutcome {
        self.flows.retain(|f| f.id != flow.id);
        let id = flow.id.clone();
        self.flows.push(flow);
        self.flows.sort_by(|a, b| a.id.cmp(&b.id));
        self.evict(Some(&id));
        outcome
    }

    /// Removes a flow: the owner does not want it any more. Whether it was there.
    pub fn remove(&mut self, flow_id: &str) -> bool {
        let before = self.flows.len();
        self.flows.retain(|f| f.id != flow_id);
        self.flows.len() < before
    }

    /// The ids of the flows that go with the skill of this id, in whatever app: those learned
    /// under it, and those for the words it was made from (`keys`, `Skill::flow_keys`).
    pub fn of_skill(&self, skill: &str, keys: &[String]) -> Vec<String> {
        let keys: BTreeSet<String> = keys.iter().map(|k| renormalize_key(k)).collect();
        self.flows
            .iter()
            .filter(|f| {
                f.skill.as_deref() == Some(skill)
                    || (f.context.is_none() && keys.contains(&f.intent_key))
            })
            .map(|f| f.id.clone())
            .collect()
    }

    /// Removes every flow; how many there were.
    pub fn clear(&mut self) -> usize {
        std::mem::take(&mut self.flows).len()
    }

    /// Keeps the flow `protect` and as many others, the one used last first, as there is room
    /// for: `max_flows` of them, with [`MAX_STORED_VALUES`] values.
    fn evict(&mut self, protect: Option<&str>) {
        let mut order: Vec<&Flow> = self.flows.iter().collect();
        order.sort_by_key(|f| {
            let id = f.id.as_str();
            (Some(id) != protect, Reverse((f.last_used_ms, id)))
        });
        let mut values = 0usize;
        let kept: BTreeSet<String> = order
            .into_iter()
            .take(self.max_flows)
            .take_while(|f| {
                values = values.saturating_add(f.values());
                values <= MAX_STORED_VALUES
            })
            .map(|f| f.id.clone())
            .collect();
        self.flows.retain(|f| kept.contains(&f.id));
    }

    /// Records the result of a replay. Updates counters and `last_used_ms`, and retires the
    /// flow when [`Flow::should_retire`] says so. Returns whether the flow is now retired, or
    /// `None` for an unknown id.
    pub fn record_result(&mut self, flow_id: &str, success: bool, stamp: u64) -> Option<bool> {
        let flow = self.flows.iter_mut().find(|f| f.id == flow_id)?;
        if success {
            flow.successes = flow.successes.saturating_add(1);
            flow.misses = 0;
        } else {
            flow.failures = flow.failures.saturating_add(1);
            flow.misses = flow.misses.saturating_add(1);
        }
        flow.last_used_ms = stamp;
        if flow.should_retire() {
            flow.retired = true;
        }
        Some(flow.retired)
    }

    /// Validates loaded flows: keys re-normalised (spelling variants added since they were
    /// stored), private values removed ([`cleaned`]), ids recomputed, retirement re-applied,
    /// invalid flows (no key, no steps, too many steps, more text or values than one may hold)
    /// dropped, duplicates merged, the cap enforced.
    fn from_flows(flows: Vec<Flow>, sensitive: &[String]) -> Self {
        let mut flows: Vec<Flow> = flows
            .into_iter()
            // The hand-back at the end is no step of its own.
            .filter(|f| {
                !f.steps.is_empty() && f.reach().1 <= MAX_STEPS && f.steps.len() <= f.reach().1 + 1
            })
            // First of all: what comes after reads their texts.
            .filter(Flow::is_small)
            .map(|mut f| {
                f.intent_key = renormalize_key(&f.intent_key);
                f
            })
            // Only now: a key of spaces is empty once it is normalised.
            .filter(|f| !f.intent_key.is_empty())
            .filter_map(|f| cleaned(f, sensitive))
            .map(|mut f| {
                f.id = flow_id_under(&f.intent_key, &f.app_bundle_id, f.context);
                if f.should_retire() {
                    f.retired = true;
                }
                f
            })
            .collect();
        flows.sort_by(|a, b| a.id.cmp(&b.id).then(b.last_used_ms.cmp(&a.last_used_ms)));
        flows.dedup_by(|b, a| a.id == b.id);
        let mut store = Self {
            flows,
            ..Self::default()
        };
        store.evict(None);
        store
    }
}

/// Whether `new` replaces `old` under the same key (see [`FlowStore::upsert`]).
fn is_better(new: &Flow, old: &Flow) -> bool {
    let cannot_run = old
        .steps
        .iter()
        .any(|s| s.seen.is_none() && s.action.acts_on_screen());
    if old.retired || cannot_run || new.leads_to_where(old) {
        return true;
    }
    if old.leads_to_where(new) {
        return false;
    }
    if new.opens_its_app() != old.opens_its_app() {
        return new.opens_its_app();
    }
    match (new.reach(), old.reach()) {
        ((true, new), (true, old)) => new <= old,
        ((false, new), (false, old)) => new >= old,
        ((whole, _), _) => whole,
    }
}

/// Whether anything is left of `flow` when it is read from the file it is stored in.
pub(crate) fn is_kept(flow: &Flow, sensitive: &[String]) -> bool {
    cleaned(flow.clone(), sensitive).is_some()
}

/// A stored flow without what a flow must not hold. Older versions kept typed codes and
/// passwords, replies the model had written and labels from screens. A flow whose request is
/// private is dropped. One that types a text or opens an address that is not in its request
/// ends before that step. Of a label only the owner's own words stay, of a website's address
/// a hash.
fn cleaned(mut flow: Flow, sensitive: &[String]) -> Option<Flow> {
    let private = |text: &str| is_private(text) || holds_value(text, sensitive);
    // Judged by the request, as when it was learned. The key is all in small letters, and
    // there twelve ordinary words read like the recovery phrase of a wallet: it is asked only
    // where there is no request (a flow from before it was kept).
    // (The marks of its slots are no numbers: "text mom {1}" does not hold the value "1".)
    let key_words = words_of_key(&flow.intent_key);
    let request = if flow.request.is_empty() {
        &key_words
    } else {
        &flow.request
    };
    // (Of a long request the start is kept; the ellipsis at its cut is no part of a word.)
    if private(request.trim_end_matches('\u{2026}')) || holds_value(&key_words, sensitive) {
        return None;
    }
    // The key leaves out small words ("please"), the request has them.
    let (key, written) = (tokens(&flow.intent_key), tokens(&flow.request));
    let in_request =
        |text: &str| holds(&key, &tokens(&intent_key(text))) || holds(&written, &tokens(text));
    let foreign = |s: &FlowStep| match &s.action {
        FlowAction::Type {
            text: FlowText::Literal { text },
            ..
        } => !text.trim().is_empty() && (private(text) || !in_request(text)),
        FlowAction::OpenUrl { url } => {
            // The owner may have written it without `https://` (`jarvis_safety::owner_gave_url`).
            let bare = url.strip_prefix("https://");
            let asked_for = is_only_a_site(url) || in_request(url) || bare.is_some_and(in_request);
            !url.is_empty() && (private(url) || !asked_for)
        }
        _ => false,
    };
    // A flow learned under a skill typed the skill's words, which are not in the key.
    let foreign = |s: &FlowStep| {
        foreign(s)
            && !(flow.context.is_some()
                && matches!(&s.action, FlowAction::Type { text: FlowText::Literal { text }, .. } if !private(text)))
    };
    if let Some(at) = flow.steps.iter().position(foreign) {
        flow.steps.truncate(at);
        flow.end = None;
        let reason = "this text is not kept".to_owned();
        flow.steps
            .push(FlowStep::new("", FlowAction::HandBack { reason }));
    }
    let own = Own::new(&flow.intent_key, &Bindings::new());
    let words: BTreeSet<String> = key.iter().cloned().collect();
    for step in &mut flow.steps {
        step.place = step.place.as_deref().map(place_hash);
        let label = std::mem::take(&mut step.label);
        if step.called.is_empty() && !label.is_empty() {
            step.called = said_of(&label, false, &own, |w| mentions(&words, w));
        }
    }
    let useful = flow.steps.iter().any(|s| {
        !matches!(
            s.action,
            FlowAction::HandBack { .. } | FlowAction::Wait { .. }
        )
    });
    useful.then_some(flow)
}

/// Everything the agent remembers, persisted by the shell as JSON bytes.
///
/// `Debug` shows the profile with sensitive values redacted and only counts of flows and
/// log entries (flow steps can hold typed text): it is safe for logs and panics.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct MemoryStore {
    /// Schema version of the data.
    pub schema_version: u32,
    /// Learned flows.
    pub flows: FlowStore,
    /// User profile.
    pub profile: Profile,
    /// Task log.
    pub log: TaskLog,
    /// Bundle ids the owner has let the agent act in (first-use approval), sorted.
    pub approved_apps: BTreeSet<String>,
    /// Sites (lower-cased hosts) the owner has let the agent open links to, sorted. Left out
    /// of the JSON while empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub approved_sites: BTreeSet<String>,
    /// Tools with no app of their own the owner has let the agent use (by name), sorted. Left
    /// out of the JSON while empty.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub approved_tools: BTreeSet<String>,
}

/// Adds `id` to a set of approvals: blank or oversized ids are ignored, as are new ones once
/// [`MAX_APPROVED_APPS`] are stored. Whether `id` is now in it.
fn approve(set: &mut BTreeSet<String>, id: &str) -> bool {
    let id = id.trim();
    if id.is_empty() || id.len() > MAX_BUNDLE_ID_LEN {
        return false;
    }
    if set.contains(id) {
        return true;
    }
    if set.len() >= MAX_APPROVED_APPS {
        return false;
    }
    set.insert(id.to_owned())
}

impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryStore")
            .field("schema_version", &self.schema_version)
            .field("flows", &self.flows.len())
            .field("profile", &self.profile)
            .field("log_entries", &self.log.len())
            .field("approved_apps", &self.approved_apps)
            .field("approved_sites", &self.approved_sites)
            .field("approved_tools", &self.approved_tools)
            .finish()
    }
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            flows: FlowStore::default(),
            profile: Profile::default(),
            log: TaskLog::default(),
            approved_apps: BTreeSet::new(),
            approved_sites: BTreeSet::new(),
            approved_tools: BTreeSet::new(),
        }
    }
}

impl MemoryStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records that the owner approved acting in `bundle_id`. Blank or oversized ids are
    /// ignored, as are new ids once [`MAX_APPROVED_APPS`] are stored. Returns whether the id
    /// is now approved.
    pub fn approve_app(&mut self, bundle_id: &str) -> bool {
        approve(&mut self.approved_apps, bundle_id)
    }

    /// Whether `bundle_id` was approved (exact match, surrounding whitespace ignored).
    pub fn is_app_approved(&self, bundle_id: &str) -> bool {
        self.approved_apps.contains(bundle_id.trim())
    }

    /// Records that the owner approved opening links to `host` (compared lower-cased); the
    /// same bounds as [`Self::approve_app`].
    pub fn approve_site(&mut self, host: &str) -> bool {
        approve(&mut self.approved_sites, &host.to_lowercase())
    }

    /// Whether links to `host` were approved.
    pub fn is_site_approved(&self, host: &str) -> bool {
        self.approved_sites.contains(&host.trim().to_lowercase())
    }

    /// Records that the owner approved using the tool `name`; the same bounds as
    /// [`Self::approve_app`].
    pub fn approve_tool(&mut self, name: &str) -> bool {
        approve(&mut self.approved_tools, name)
    }

    /// Whether the tool `name` was approved (exact match).
    pub fn is_tool_approved(&self, name: &str) -> bool {
        self.approved_tools.contains(name.trim())
    }

    /// Serializes to JSON (always at [`SCHEMA_VERSION`]).
    pub fn to_json(&self) -> Result<String, MemoryError> {
        let mut view = self.clone();
        view.schema_version = SCHEMA_VERSION;
        Ok(serde_json::to_string(&view)?)
    }

    /// Parses JSON written by this or an older/minor-newer version.
    ///
    /// Unknown fields are ignored; missing sections become empty (`approved_apps` too, so
    /// data from before first-use approval loads with nothing approved). Individual flows, profile
    /// fields or log entries that cannot be understood (for example a step type from a newer
    /// minor version) are skipped rather than failing the load. A `schema_version` above
    /// [`SCHEMA_VERSION`] is rejected with [`MemoryError::NewerSchema`].
    pub fn from_json(json: &str) -> Result<MemoryStore, MemoryError> {
        let value: Value = serde_json::from_str(json)?;
        let obj = value
            .as_object()
            .ok_or_else(|| MemoryError::Invalid("top level is not an object".to_owned()))?;
        match obj.get("schema_version") {
            None | Some(Value::Null) => {}
            Some(v) => {
                let found = v.as_u64().ok_or_else(|| {
                    MemoryError::Invalid("schema_version is not an unsigned integer".to_owned())
                })?;
                if found > u64::from(SCHEMA_VERSION) {
                    return Err(MemoryError::NewerSchema {
                        found,
                        supported: SCHEMA_VERSION,
                    });
                }
            }
        }
        let mut store = MemoryStore::default();
        if let Some(section) = section(obj, "profile")? {
            if let Some(fields) = section.get("fields") {
                let map = fields.as_object().ok_or_else(|| {
                    MemoryError::Invalid("profile.fields is not an object".to_owned())
                })?;
                for (k, v) in map.iter().take(MAX_PARSED_ITEMS) {
                    if let Ok(field) = serde_json::from_value::<ProfileField>(v.clone()) {
                        store.profile.fields.insert(k.clone(), field);
                    }
                }
            }
        }
        // After the profile: what the owner marked sensitive there is in no flow.
        if let Some(section) = section(obj, "flows")? {
            let flows = lenient_list::<Flow>(section.get("flows"), "flows.flows", false)?;
            let sensitive: Vec<String> = store
                .profile
                .fields
                .values()
                .filter(|f| f.sensitive)
                .map(|f| f.value.clone())
                .collect();
            store.flows = FlowStore::from_flows(flows, &sensitive);
        }
        if let Some(section) = section(obj, "log")? {
            let entries = lenient_list::<LogEntry>(section.get("entries"), "log.entries", true)?;
            store.log = TaskLog::from_entries(entries);
        }
        // Absent in data written before first-use approval (or, for sites and tools, before
        // links and tools had one): nothing approved. A malformed list is ignored rather than
        // failing the whole load.
        let ids = |key: &str| match obj.get(key) {
            Some(Value::Array(ids)) => ids
                .iter()
                .take(MAX_PARSED_ITEMS)
                .filter_map(Value::as_str)
                .collect::<Vec<&str>>(),
            _ => Vec::new(),
        };
        for id in ids("approved_apps") {
            store.approve_app(id);
        }
        for host in ids("approved_sites") {
            store.approve_site(host);
        }
        for name in ids("approved_tools") {
            store.approve_tool(name);
        }
        Ok(store)
    }
}

/// The object under `name`, `None` when absent or null.
fn section<'a>(
    obj: &'a serde_json::Map<String, Value>,
    name: &str,
) -> Result<Option<&'a serde_json::Map<String, Value>>, MemoryError> {
    match obj.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Object(m)) => Ok(Some(m)),
        Some(_) => Err(MemoryError::Invalid(format!("{name} is not an object"))),
    }
}

/// Deserializes each element of an optional array, skipping elements that do not fit.
fn lenient_list<T: serde::de::DeserializeOwned>(
    value: Option<&Value>,
    what: &str,
    keep_last: bool,
) -> Result<Vec<T>, MemoryError> {
    match value {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items
            .iter()
            .skip(if keep_last {
                items.len().saturating_sub(MAX_PARSED_ITEMS)
            } else {
                0
            })
            .take(MAX_PARSED_ITEMS)
            .filter_map(|v| serde_json::from_value::<T>(v.clone()).ok())
            .collect()),
        Some(_) => Err(MemoryError::Invalid(format!("{what} is not an array"))),
    }
}
