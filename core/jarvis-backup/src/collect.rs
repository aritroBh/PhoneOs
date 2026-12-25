//! What goes into a backup from the phone's own stores, and what of them stays out.

use jarvis_memory::{describe, MemoryStore};
use jarvis_safety::contains_secret;
use jarvis_skills::{Condition, Skill, SkillStore, Step, Trigger, Workflow, WorkflowStore};

use crate::error::BackupError;
use crate::part::{Part, PartKind};
use crate::routine;

/// The stores of the core as they are on the phone.
#[derive(Debug, Clone)]
pub struct Phone {
    /// The owner's skills.
    pub skills: SkillStore,
    /// The owner's workflows.
    pub workflows: WorkflowStore,
    /// The memory; a backup uses its learned routines and nothing else of it.
    pub memory: MemoryStore,
}

impl Phone {
    /// Reads the three stores from their JSON (empty: a new store).
    pub fn read(skills: &str, workflows: &str, memory: &str) -> Result<Phone, BackupError> {
        let unreadable = |kind| BackupError::Phone { kind };
        Ok(Phone {
            skills: if skills.trim().is_empty() {
                SkillStore::new()
            } else {
                SkillStore::from_json(skills).map_err(|_| unreadable(PartKind::Skills))?
            },
            workflows: if workflows.trim().is_empty() {
                WorkflowStore::new()
            } else {
                WorkflowStore::from_json(workflows).map_err(|_| unreadable(PartKind::Workflows))?
            },
            memory: if memory.trim().is_empty() {
                MemoryStore::new()
            } else {
                MemoryStore::from_json(memory).map_err(|_| unreadable(PartKind::Routines))?
            },
        })
    }
}

/// Why something of the owner's is not in the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It holds what looks like a password, a code, a card or account number or a key. Such
    /// things are never in a backup, and without them the item would do something else.
    HoldsSecret,
    /// Jarvis cannot read it on this phone either.
    Unreadable,
}

/// Something of the owner's that is not in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// What it is.
    pub kind: PartKind,
    /// What the owner calls it: a name, or an id when the name cannot be read.
    pub name: String,
    /// Why.
    pub why: Why,
}

/// The parts a backup makes from the core's stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collected {
    /// Skills, workflows and routines; one without items is left away.
    pub parts: Vec<Part>,
    /// How many skills are in it.
    pub skills: usize,
    /// How many workflows are in it.
    pub workflows: usize,
    /// How many learned routines are in it.
    pub routines: usize,
    /// What is not in it.
    pub left_out: Vec<LeftOut>,
}

/// Puts the parts together. Statistics (how often something ran, when, how it ended) stay on
/// the phone: a restored skill has not run there yet, and how a workflow ended is a sentence
/// about what was on a screen.
pub fn collect(phone: &Phone) -> Result<Collected, BackupError> {
    let mut parts = Vec::new();
    let mut left_out = Vec::new();

    let mut skills = SkillStore::new();
    for skill in phone.skills.list() {
        if skill_texts(skill).any(contains_secret) {
            left_out.push(secret(PartKind::Skills, &skill.name));
        } else if skills.add(definition_of_skill(skill)).is_err() {
            // Cannot happen: it is in a store with the same rules.
            left_out.push(unreadable(PartKind::Skills, Some(&skill.id)));
        }
    }
    for id in phone.skills.damaged_ids() {
        left_out.push(unreadable(PartKind::Skills, id.as_deref()));
    }
    if !skills.is_empty() {
        let json = skills.to_json().map_err(|_| BackupError::Phone {
            kind: PartKind::Skills,
        })?;
        parts.push(Part::new(PartKind::Skills, json));
    }

    let mut workflows = WorkflowStore::new();
    for workflow in phone.workflows.list() {
        if workflow_texts(workflow).any(contains_secret) {
            left_out.push(secret(PartKind::Workflows, &workflow.name));
        } else if workflows.add(definition_of_workflow(workflow)).is_err() {
            left_out.push(unreadable(PartKind::Workflows, Some(&workflow.id)));
        }
    }
    for id in phone.workflows.damaged_ids() {
        left_out.push(unreadable(PartKind::Workflows, id.as_deref()));
    }
    if !workflows.is_empty() {
        let json = workflows.to_json().map_err(|_| BackupError::Phone {
            kind: PartKind::Workflows,
        })?;
        parts.push(Part::new(PartKind::Workflows, json));
    }

    // A memory with nothing but the routines: the profile, the core's log and the apps the
    // owner allowed are in the same store and are not taken.
    let mut memory = MemoryStore::new();
    for flow in phone.memory.flows.flows().iter().filter(|f| !f.retired) {
        if routine::holds_secret(flow) {
            left_out.push(secret(PartKind::Routines, &describe::words_of(flow)));
        } else if !routine::is_sound(flow) {
            // Jarvis records none like it (a damaged store may hold one), and a restore would
            // refuse it: it must not count as one that is in the file.
            left_out.push(LeftOut {
                kind: PartKind::Routines,
                name: describe::words_of(flow),
                why: Why::Unreadable,
            });
        } else {
            memory.flows.upsert(routine::stripped(flow));
        }
    }
    if !memory.flows.is_empty() {
        let json = memory.to_json().map_err(|_| BackupError::Phone {
            kind: PartKind::Routines,
        })?;
        parts.push(Part::new(PartKind::Routines, json));
    }

    Ok(Collected {
        parts,
        skills: skills.len(),
        workflows: workflows.len(),
        routines: memory.flows.len(),
        left_out,
    })
}

fn secret(kind: PartKind, name: &str) -> LeftOut {
    LeftOut {
        kind,
        name: name.to_owned(),
        why: Why::HoldsSecret,
    }
}

fn unreadable(kind: PartKind, id: Option<&str>) -> LeftOut {
    LeftOut {
        kind,
        // An id that is one; anything else of a damaged entry is not shown.
        name: id
            .filter(|id| jarvis_skills::is_valid_id(id))
            .unwrap_or_default()
            .to_owned(),
        why: Why::Unreadable,
    }
}

/// `skill` without its statistics, switched on or off as it is. Whether its words came from a
/// file is this phone's to know: a restore takes that from no file.
pub(crate) fn definition_of_skill(skill: &Skill) -> Skill {
    Skill {
        created_ms: 0,
        updated_ms: 0,
        runs: 0,
        last_run_ms: None,
        from_file: false,
        ..skill.clone()
    }
}

/// `workflow` without its statistics, switched on or off as it is.
pub(crate) fn definition_of_workflow(workflow: &Workflow) -> Workflow {
    Workflow {
        created_ms: 0,
        updated_ms: 0,
        runs: 0,
        last_run_ms: None,
        last_outcome: None,
        from_file: false,
        ..workflow.clone()
    }
}

/// Every text of a skill the owner (or a learned task) wrote.
fn skill_texts(skill: &Skill) -> impl Iterator<Item = &str> {
    [&skill.name, &skill.summary, &skill.instructions]
        .into_iter()
        .chain(&skill.triggers)
        .chain(&skill.flow_keys)
        .chain(skill.params.iter().map(|p| &p.description))
        .map(String::as_str)
}

/// Every text of a workflow the owner wrote.
fn workflow_texts(workflow: &Workflow) -> impl Iterator<Item = &str> {
    let trigger = match &workflow.trigger {
        Trigger::Phrase { text } | Trigger::External { key: text } => Some(text),
        Trigger::Manual | Trigger::Schedule(_) => None,
    };
    let steps = workflow.steps.iter().flat_map(|step| -> Vec<&String> {
        match step {
            Step::RunSkill { args, .. } => args.values().collect(),
            Step::RunTask { text, .. } | Step::Notify { text, .. } => vec![text],
            Step::AskOwner { question } => vec![question],
            Step::StopUnless {
                condition: Condition::LastSummaryContains { text },
            } => vec![text],
            Step::Wait { .. } | Step::StopUnless { .. } => Vec::new(),
        }
    });
    std::iter::once(&workflow.name)
        .chain(trigger)
        .chain(steps)
        .map(String::as_str)
}
