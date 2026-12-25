//! The owner's list of learned routines: what each one starts at and does, and taking some of
//! them out of the memory. The logic is in `jarvis-memory`; the shell keeps the file, so these
//! functions read its text and give back the text to save.

use std::collections::HashMap;

use jarvis_memory::{describe, Flow, MemoryStore};
use serde_json::Value;

use crate::error::JarvisError;
use crate::guard::guarded;

/// A learned routine as the owner's list shows it.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RoutineInfo {
    /// Its id.
    pub id: String,
    /// The words that start it, `…` where the owner's own values go.
    pub words: String,
    /// Bundle id of the app it works in.
    pub app: String,
    /// What it does, a line per step.
    pub steps: Vec<String>,
    /// How often it did the task (the run it was learned from counts).
    pub uses: u32,
    /// It stopped fitting and is not used; the next run that works takes its place.
    pub retired: bool,
}

impl RoutineInfo {
    fn of(flow: &Flow, app_names: &HashMap<String, String>) -> Self {
        RoutineInfo {
            id: flow.id.clone(),
            words: describe::words_of(flow),
            app: flow.app_bundle_id.clone(),
            steps: describe::steps_of(flow, &|app| app_names.get(app).cloned()),
            uses: flow.successes,
            retired: flow.retired,
        }
    }
}

/// An empty text is an empty memory, as for `JarvisSession`.
pub(crate) fn read(memory_json: &str) -> Result<MemoryStore, JarvisError> {
    if memory_json.trim().is_empty() {
        return Ok(MemoryStore::new());
    }
    MemoryStore::from_json(memory_json).map_err(|e| JarvisError::InvalidMemory {
        message: e.to_string(),
    })
}

pub(crate) fn write(memory: &MemoryStore) -> Result<String, JarvisError> {
    memory.to_json().map_err(|e| JarvisError::Internal {
        message: e.to_string(),
    })
}

fn parsed(json: &str) -> Result<Value, JarvisError> {
    serde_json::from_str(json).map_err(|e| JarvisError::InvalidMemory {
        message: e.to_string(),
    })
}

/// The entries of the list `list` in `section`; none when there is no such list.
fn items<'a>(memory: &'a Value, section: &str, list: &str) -> &'a [Value] {
    memory
        .get(section)
        .and_then(|s| s.get(list))
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The learned routines of `memory_json`, the one used last first. `app_names`: what the owner
/// calls an app, by its bundle id, for the lines that say what a routine does.
#[uniffi::export]
pub fn learned_routines(
    memory_json: String,
    app_names: HashMap<String, String>,
) -> Result<Vec<RoutineInfo>, JarvisError> {
    guarded("learned_routines", || {
        let memory = read(&memory_json)?;
        let mut flows: Vec<&Flow> = memory.flows.flows().iter().collect();
        flows.sort_by(|a, b| b.last_used_ms.cmp(&a.last_used_ms).then(a.id.cmp(&b.id)));
        let info = |flow| RoutineInfo::of(flow, &app_names);
        Ok(flows.into_iter().map(info).collect())
    })
}

/// `memory_json` without the routines `ids`, to be saved in its place. Everything else in it
/// stays; an id that is not there is no matter.
#[uniffi::export]
pub fn memory_without_routines(
    memory_json: String,
    ids: Vec<String>,
) -> Result<String, JarvisError> {
    guarded("memory_without_routines", || {
        let mut memory = read(&memory_json)?;
        for id in &ids {
            memory.flows.remove(id);
        }
        write(&memory)
    })
}

/// The routines that go with a skill, in whatever app: those learned under it and those for the
/// words it was made from (`SkillDef::flow_keys`). When the owner deletes the skill or switches
/// it off they go too ([`memory_without_routines`]): the same words would still do what the
/// skill did.
#[uniffi::export]
pub fn routines_of_skill(
    memory_json: String,
    skill_id: String,
    flow_keys: Vec<String>,
) -> Result<Vec<String>, JarvisError> {
    guarded("routines_of_skill", || {
        Ok(read(&memory_json)?.flows.of_skill(&skill_id, &flow_keys))
    })
}

/// The text to save in place of `memory_json` when its routines or its task log hold
/// something this version does not keep: an older one stored typed codes, answers the model
/// had written and words from screens. `None`: they hold nothing like that.
///
/// A session leaves it out as soon as it reads a memory. This is for the file, which has it
/// until the next task ends.
#[uniffi::export]
pub fn cleaned_memory(memory_json: String) -> Result<Option<String>, JarvisError> {
    guarded("cleaned_memory", || {
        if memory_json.trim().is_empty() {
            return Ok(None);
        }
        let cleaned = write(&read(&memory_json)?)?;
        // Compared as values: how the text was laid out does not matter.
        let (was, is) = (parsed(&memory_json)?, parsed(&cleaned)?);
        let same = [("flows", "flows"), ("log", "entries")]
            .iter()
            .all(|(section, list)| items(&was, section, list) == items(&is, section, list));
        Ok((!same).then_some(cleaned))
    })
}
