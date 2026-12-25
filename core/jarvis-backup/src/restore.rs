//! What a backup changes on the phone, first as a plan the owner reads, then for real.
//!
//! The file is taken for one somebody else made, whoever sent it. So:
//!
//! - **A restore only adds.** What is on the phone stays: an item whose id (or, for a learned
//!   routine, whose words) the phone knows already is left as it is there, whether the file's
//!   version is the same or another one. Nothing on the phone is replaced or deleted, but for
//!   an entry the phone cannot read any more: a readable one with its id takes its place, as
//!   the stores do it for one the owner makes anew, and the plan says so. The same file twice
//!   changes nothing the second time.
//! - **Skills and workflows pass the checks a typed one passes** (`Skill::validate`,
//!   `Workflow::validate`) and **arrive switched off**, all of them. Most start by a phrase, a
//!   time or an automation. One that does not can still be named by a workflow or an
//!   automation that is on the phone already, which would then run it by itself. All of them
//!   are marked (`from_file`): until the owner has looked at their words, nobody takes those
//!   for the owner's. (Not a skill Jarvis comes with, when it is that one word for word.)
//! - **Learned routines** are checked and stripped as `routine` describes.
//! - **Nothing else of the core's memory** is read from a file: not the apps the owner
//!   allowed, not the profile, not the log.
//!
//! [`Backup::plan`] and [`Backup::merge`] run the same code, so what the owner read is what
//! happens.

use jarvis_memory::store::MAX_FLOWS;
use jarvis_memory::{describe, Flow, FlowStore, MemoryStore, UpsertOutcome};
use jarvis_skills::{Skill, SkillKind, SkillStore, Workflow, WorkflowStore};
use serde::Deserialize;

use crate::collect::{definition_of_skill, definition_of_workflow, Phone};
use crate::error::BackupError;
use crate::format::{self, Made};
use crate::part::PartKind;
use crate::routine;

/// What happens to one item of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fate {
    /// The phone does not have it: it is added.
    Added,
    /// The phone has the same one: nothing changes.
    Here,
    /// The phone has another one under this id or these words: the phone's stays.
    PhoneKept,
    /// The phone's store is full.
    NoRoom,
}

/// A skill in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillLine {
    /// The skill as it arrives: switched off.
    pub skill: Skill,
    /// Whether the file has it switched on.
    pub was_on: bool,
    /// What happens to it.
    pub fate: Fate,
    /// It is added in the place of an entry with this id that the phone cannot read.
    pub replaces_unreadable: bool,
}

/// A workflow in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowLine {
    /// The workflow as it arrives: switched off.
    pub workflow: Workflow,
    /// Whether the file has it switched on.
    pub was_on: bool,
    /// What happens to it.
    pub fate: Fate,
    /// It is added in the place of an entry with this id that the phone cannot read.
    pub replaces_unreadable: bool,
}

/// A learned routine in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutineLine {
    /// Its id.
    pub id: String,
    /// The words that start it, `…` for the owner's own values.
    pub words: String,
    /// The app it works in.
    pub app: String,
    /// What it does, a line per step.
    pub steps: Vec<String>,
    /// What happens to it.
    pub fate: Fate,
}

/// Everything a restore would do with skills, workflows and learned routines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Plan {
    /// Every skill in the file that passed the checks.
    pub skills: Vec<SkillLine>,
    /// Every workflow in the file that passed the checks.
    pub workflows: Vec<WorkflowLine>,
    /// Every learned routine in the file that passed the checks.
    pub routines: Vec<RoutineLine>,
}

/// Which of them the owner takes over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Take {
    /// The skills.
    pub skills: bool,
    /// The workflows.
    pub workflows: bool,
    /// The learned routines.
    pub routines: bool,
}

/// The stores after a restore, as JSON; `None` for one that stays as it is.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Merged {
    /// The skill store.
    pub skills: Option<String>,
    /// The workflow store.
    pub workflows: Option<String>,
    /// The memory.
    pub memory: Option<String>,
}

/// The owner's data stays out of logs and panic messages.
impl std::fmt::Debug for Merged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let bytes = |store: &Option<String>| store.as_ref().map(String::len);
        f.debug_struct("Merged")
            .field("skills_bytes", &bytes(&self.skills))
            .field("workflows_bytes", &bytes(&self.workflows))
            .field("memory_bytes", &bytes(&self.memory))
            .finish()
    }
}

/// An opened backup file: everything in it was read and checked.
pub struct Backup {
    /// What the file says about its making.
    pub made: Made,
    /// The settings part, for the shell to read.
    pub settings: Option<String>,
    /// The past tasks, for the shell to read.
    pub history: Option<String>,
    /// Kinds of parts the file has in a later version than this build reads.
    pub newer: Vec<PartKind>,
    /// How many parts are of a kind this version does not know.
    pub unknown: usize,
    /// How many items did not pass the checks, for each kind that has any.
    pub refused: Vec<(PartKind, usize)>,
    skills: Vec<Skill>,
    workflows: Vec<Workflow>,
    routines: Vec<Flow>,
}

/// The routines part as far as it is counted.
#[derive(Deserialize)]
struct RawRoutines {
    flows: RawFlows,
}

#[derive(Deserialize)]
struct RawFlows {
    flows: Vec<serde::de::IgnoredAny>,
}

impl Backup {
    /// Reads and checks a file. An encrypted one takes a moment: see `crypt::Cost`.
    pub fn open(file: &[u8], passphrase: Option<&str>) -> Result<Backup, BackupError> {
        let contents = format::open(file, passphrase)?;
        let mut backup = Backup {
            made: contents.made,
            settings: None,
            history: None,
            newer: contents.newer,
            unknown: contents.unknown,
            refused: Vec::new(),
            skills: Vec::new(),
            workflows: Vec::new(),
            routines: Vec::new(),
        };
        for part in contents.parts {
            let refused = match part.kind {
                PartKind::Settings => {
                    backup.settings = Some(part.json);
                    0
                }
                PartKind::History => {
                    backup.history = Some(part.json);
                    0
                }
                PartKind::Skills => backup.read_skills(&part.json)?,
                PartKind::Workflows => backup.read_workflows(&part.json)?,
                PartKind::Routines => backup.read_routines(&part.json)?,
            };
            if refused > 0 {
                backup.refused.push((part.kind, refused));
            }
        }
        Ok(backup)
    }

    fn read_skills(&mut self, json: &str) -> Result<usize, BackupError> {
        // The store's own reader, so every version it reads is read here too. It keeps what
        // does not pass its checks aside; from a file that is only counted.
        let store = SkillStore::from_json(json).map_err(|_| BackupError::Malformed {
            what: "skills that are none",
        })?;
        let own = jarvis_skills::built_in_skills();
        self.skills = store
            .list()
            .iter()
            .map(|skill| {
                // Only the app ships skills: what else says so is the file's own claim.
                let jarvis = skill.kind == SkillKind::BuiltIn;
                let jarvis = jarvis && own.iter().any(|o| same_skill(o, skill));
                Skill {
                    kind: match skill.kind {
                        SkillKind::BuiltIn if !jarvis => SkillKind::Written,
                        kind => kind,
                    },
                    // Jarvis's own words are known, and never count as the owner's.
                    from_file: !jarvis,
                    ..definition_of_skill(skill)
                }
            })
            .collect();
        Ok(store.damaged_ids().len())
    }

    fn read_workflows(&mut self, json: &str) -> Result<usize, BackupError> {
        let store = WorkflowStore::from_json(json).map_err(|_| BackupError::Malformed {
            what: "workflows that are none",
        })?;
        self.workflows = store
            .list()
            .iter()
            .map(|workflow| Workflow {
                from_file: true,
                ..definition_of_workflow(workflow)
            })
            .collect();
        Ok(store.damaged_ids().len())
    }

    fn read_routines(&mut self, json: &str) -> Result<usize, BackupError> {
        let malformed = || BackupError::Malformed {
            what: "routines that are none",
        };
        let all = serde_json::from_str::<RawRoutines>(json)
            .map_err(|_| malformed())?
            .flows
            .flows
            .len();
        let memory = MemoryStore::from_json(json).map_err(|_| malformed())?;
        self.routines = memory
            .flows
            .flows()
            .iter()
            .filter(|flow| !flow.retired && routine::is_sound(flow))
            .map(routine::stripped)
            .collect();
        Ok(all.saturating_sub(self.routines.len()))
    }

    /// What taking over everything would do to `phone`, which stays as it is.
    pub fn plan(&self, phone: &Phone, now_ms: u64) -> Plan {
        let everything = Take {
            skills: true,
            workflows: true,
            routines: true,
        };
        self.add_to(&mut phone.clone(), everything, now_ms)
    }

    /// The phone's stores with what the owner takes over added.
    pub fn merge(&self, phone: &Phone, take: Take, now_ms: u64) -> Result<Merged, BackupError> {
        let mut after = phone.clone();
        let plan = self.add_to(&mut after, take, now_ms);
        let failed = |kind| BackupError::Phone { kind };
        let mut merged = Merged::default();
        if plan.skills.iter().any(|l| l.fate == Fate::Added) {
            let json = after.skills.to_json();
            merged.skills = Some(json.map_err(|_| failed(PartKind::Skills))?);
        }
        if plan.workflows.iter().any(|l| l.fate == Fate::Added) {
            let json = after.workflows.to_json();
            merged.workflows = Some(json.map_err(|_| failed(PartKind::Workflows))?);
        }
        if plan.routines.iter().any(|l| l.fate == Fate::Added) {
            let json = after.memory.to_json();
            merged.memory = Some(json.map_err(|_| failed(PartKind::Routines))?);
        }
        Ok(merged)
    }

    fn add_to(&self, phone: &mut Phone, take: Take, now_ms: u64) -> Plan {
        let mut plan = Plan::default();
        for skill in self.skills.iter().filter(|_| take.skills) {
            let arriving = Skill {
                enabled: false,
                ..skill.clone()
            };
            let unreadable = holds(&phone.skills.damaged_ids(), &arriving.id);
            let fate = add_skill(&mut phone.skills, &arriving, now_ms);
            plan.skills.push(SkillLine {
                fate,
                skill: arriving,
                was_on: skill.enabled,
                replaces_unreadable: unreadable && fate == Fate::Added,
            });
        }
        for workflow in self.workflows.iter().filter(|_| take.workflows) {
            let arriving = Workflow {
                enabled: false,
                ..workflow.clone()
            };
            let unreadable = holds(&phone.workflows.damaged_ids(), &arriving.id);
            let fate = add_workflow(&mut phone.workflows, &arriving, now_ms);
            plan.workflows.push(WorkflowLine {
                fate,
                workflow: arriving,
                was_on: workflow.enabled,
                replaces_unreadable: unreadable && fate == Fate::Added,
            });
        }
        for flow in self.routines.iter().filter(|_| take.routines) {
            plan.routines.push(RoutineLine {
                id: flow.id.clone(),
                words: describe::words_of(flow),
                app: flow.app_bundle_id.clone(),
                // By its id: a name from here would make a foreign file look familiar.
                steps: describe::steps_of(flow, &|_| None),
                fate: add_routine(&mut phone.memory.flows, flow, now_ms),
            });
        }
        plan
    }
}

/// Whether `id` is one of the entries a store cannot read.
fn holds(unreadable: &[Option<String>], id: &str) -> bool {
    unreadable.iter().any(|u| u.as_deref() == Some(id))
}

/// Whether two skills are the same but for being switched on, where they came from (a file
/// too) and their statistics.
fn same_skill(a: &Skill, b: &Skill) -> bool {
    let bare = |s: &Skill| Skill {
        kind: SkillKind::Written,
        enabled: false,
        ..definition_of_skill(s)
    };
    bare(a) == bare(b)
}

fn same_workflow(a: &Workflow, b: &Workflow) -> bool {
    let bare = |w: &Workflow| Workflow {
        enabled: false,
        ..definition_of_workflow(w)
    };
    bare(a) == bare(b)
}

fn add_skill(store: &mut SkillStore, skill: &Skill, now_ms: u64) -> Fate {
    match store.get(&skill.id) {
        Some(own) if same_skill(own, skill) => Fate::Here,
        Some(_) => Fate::PhoneKept,
        // It passed the checks when the file was read: only a full store refuses it now.
        None => match store.upsert(skill.clone(), now_ms) {
            Ok(_) => Fate::Added,
            Err(_) => Fate::NoRoom,
        },
    }
}

fn add_workflow(store: &mut WorkflowStore, workflow: &Workflow, now_ms: u64) -> Fate {
    match store.get(&workflow.id) {
        Some(own) if same_workflow(own, workflow) => Fate::Here,
        Some(_) => Fate::PhoneKept,
        None => match store.upsert(workflow.clone(), now_ms) {
            Ok(_) => Fate::Added,
            Err(_) => Fate::NoRoom,
        },
    }
}

/// A routine is found by its words, so two with the same words are the same one to the owner,
/// also when they work in different apps (the core then uses neither). The phone's stays, also
/// one that was retired there because it kept failing.
fn add_routine(store: &mut FlowStore, flow: &Flow, now_ms: u64) -> Fate {
    let own = store
        .flows()
        .iter()
        .find(|own| own.intent_key == flow.intent_key);
    if let Some(own) = own {
        let same = own.id == flow.id && routine::stripped(own).steps == flow.steps;
        return if same { Fate::Here } else { Fate::PhoneKept };
    }
    // Over its limit the store drops the routine used longest ago, which could be the owner's.
    if store.len() >= MAX_FLOWS {
        return Fate::NoRoom;
    }
    let outcome = store.upsert(Flow {
        last_used_ms: now_ms,
        ..flow.clone()
    });
    match outcome {
        UpsertOutcome::Inserted | UpsertOutcome::Replaced => Fate::Added,
        // The phone does the same for any text: it keeps none for this text alone beside that.
        UpsertOutcome::Kept => Fate::PhoneKept,
    }
}
