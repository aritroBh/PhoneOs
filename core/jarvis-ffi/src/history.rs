//! What the shell keeps of past tasks, and what the owner takes back: a deleted task goes from
//! the core's own log too, and an app, a site or a tool allowed once is asked about again. The
//! logic is in `jarvis-memory`; the shell keeps the files, so these functions read the memory's
//! text and give back the text to save.

use std::collections::BTreeSet;

use crate::error::JarvisError;
use crate::guard::guarded;
use crate::routines::{read, write};

/// What the list of past tasks keeps of a task.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct KeptTask {
    /// The owner's words with a mask where something private stood ("[redacted card]"), or
    /// "[redacted secret]" in place of them all.
    pub words: String,
    /// Whether anything in `words` is masked: such words are no task to start again.
    pub hides: bool,
    /// The answers in their order, each masked the same way.
    pub answers: Vec<String>,
}

/// What may be kept of a task where the owner reads it again: its `words`, and `answers`, what
/// Jarvis said (the result, a question, a step). No password, code, card or account number, and
/// nothing at all of words that announce one only the owner can tell from the others ("with the
/// password swordfish"). An answer does not repeat what the words hide.
#[uniffi::export]
pub fn kept_task(words: String, answers: Vec<String>) -> Result<KeptTask, JarvisError> {
    guarded("kept_task", || {
        let kept = jarvis_memory::kept_task(&words, &answers);
        Ok(KeptTask {
            words: kept.words,
            hides: kept.hides,
            answers: kept.answers,
        })
    })
}

/// `memory_json` without what the core's own log says of `tasks` (their words as
/// [`kept_task`] gives them), or of any task (`None`), to be saved in its place. What was
/// learned and allowed stays.
#[uniffi::export]
pub fn memory_without_tasks(
    memory_json: String,
    tasks: Option<Vec<String>>,
) -> Result<String, JarvisError> {
    guarded("memory_without_tasks", || {
        let mut memory = read(&memory_json)?;
        memory.log.forget(tasks.as_deref());
        write(&memory)
    })
}

/// What the owner allowed once and Jarvis does not ask about again.
#[derive(Debug, Clone, Default, PartialEq, Eq, uniffi::Record)]
pub struct StandingApprovals {
    /// Bundle ids of the apps it may act in.
    pub apps: Vec<String>,
    /// Hosts of the sites it may open links to.
    pub sites: Vec<String>,
    /// Names of the tools it may use.
    pub tools: Vec<String>,
}

/// What the owner allowed for good, each list sorted.
#[uniffi::export]
pub fn standing_approvals(memory_json: String) -> Result<StandingApprovals, JarvisError> {
    guarded("standing_approvals", || {
        let memory = read(&memory_json)?;
        let list = |set: &BTreeSet<String>| set.iter().cloned().collect();
        Ok(StandingApprovals {
            apps: list(&memory.approved_apps),
            sites: list(&memory.approved_sites),
            tools: list(&memory.approved_tools),
        })
    })
}

/// `memory_json` without these approvals, to be saved in its place: Jarvis asks again before
/// the next use. One that is not there is no matter.
#[uniffi::export]
pub fn memory_without_approvals(
    memory_json: String,
    approvals: StandingApprovals,
) -> Result<String, JarvisError> {
    guarded("memory_without_approvals", || {
        let mut memory = read(&memory_json)?;
        let StandingApprovals { apps, sites, tools } = approvals;
        memory.approved_apps.retain(|a| !apps.contains(a));
        memory.approved_sites.retain(|s| !sites.contains(s));
        memory.approved_tools.retain(|t| !tools.contains(t));
        write(&memory)
    })
}
