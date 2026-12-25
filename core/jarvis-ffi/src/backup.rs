//! The owner's backup file for Swift; the logic is the `jarvis-backup` crate.
//!
//! - `backupSummary(stores:)`: what a file made now would hold of the core's stores, and what
//!   stays out of it.
//! - `makeBackup(…)`: the file.
//! - `JarvisBackup.open(file:passphrase:)`: a file somebody hands over. `info()` says what it
//!   holds, `plan(stores:nowMs:)` what taking it over would do, `merge(stores:take:nowMs:)`
//!   the stores after it. None of them changes anything: the shell writes.
//! - `backupAppLevels(policy:apps:)`: what counts for an app now, so the shell can tell which
//!   levels of a file let Jarvis do more.
//!
//! **What the shell does.** It limits a file's length before it reads it
//! (`backupMaxFileBytes()`), calls `makeBackup` and `open` off the main thread (an encrypted
//! file costs a quarter of a second and 64 MiB on purpose), passes 32 fresh bytes from the
//! system's random generator to `makeBackup`, and overwrites or drops the passphrase as soon
//! as it was used. The settings and the past tasks are its own types: they travel as JSON
//! whose size, number of values and depth are checked here.
//!
//! Every call runs inside a panic guard. Errors are [`BackupFileError`]; none repeats
//! anything a file says.

use std::sync::Arc;

use jarvis_backup as b;
use zeroize::Zeroizing;

use crate::guard;
use crate::types::{Policy, Skill, TrustLevel, Workflow};

/// Why a backup file was not opened or not made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum BackupFileError {
    /// Not a backup at all.
    #[error("not a Jarvis backup")]
    NotABackup,
    /// Longer than any backup, or too much for one.
    #[error("larger than a backup can be")]
    TooLarge,
    /// Not all of the file is there.
    #[error("the file is cut short")]
    CutShort,
    /// Its checksum does not match.
    #[error("the file is damaged")]
    Damaged,
    /// Written by a later version of Jarvis.
    #[error("made by a newer version of Jarvis")]
    Newer,
    /// Encrypted, and no passphrase was given.
    #[error("the file needs its passphrase")]
    PassphraseNeeded,
    /// The passphrase does not open it (or somebody changed the file on purpose).
    #[error("the passphrase does not open this file")]
    WrongPassphrase,
    /// Whole, and still not something Jarvis writes.
    #[error("not made by Jarvis")]
    Malformed,
    /// Making a file: the passphrase is too easy to guess.
    #[error("the passphrase is too weak")]
    WeakPassphrase {
        /// What is wrong with it.
        problem: BackupPassphraseProblem,
    },
    /// Making a file: this part is larger than a file may hold.
    #[error("a part is too large for a backup")]
    PartTooLarge {
        /// Which part.
        kind: BackupPartKind,
    },
    /// Making a file: the random bytes were too few or not random.
    #[error("the random bytes were refused")]
    Entropy,
    /// One of the phone's own stores could not be read.
    #[error("one of the phone's stores could not be read")]
    Phone {
        /// Which one.
        kind: BackupPartKind,
    },
    /// A panic was caught.
    #[error("internal error")]
    Internal,
}

/// What is wrong with a passphrase the owner chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BackupPassphraseProblem {
    /// Fewer characters than `backupMinPassphraseChars()`.
    TooShort,
    /// Only digits.
    OnlyDigits,
    /// The same few characters over and over.
    Repetitive,
}

/// A kind of thing a backup holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BackupPartKind {
    /// The owner's rules and switches.
    Settings,
    /// Skills.
    Skills,
    /// Workflows.
    Workflows,
    /// Learned routines.
    Routines,
    /// Past tasks.
    History,
}

/// The core's stores as JSON, as their files hold them (empty: a new store).
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupStores {
    /// `JarvisSkills.toJson()`.
    pub skills_json: String,
    /// `JarvisWorkflows.toJson()`.
    pub workflows_json: String,
    /// What `JarvisSession.finish()` returned last.
    pub memory_json: String,
}

/// Something of the owner's that is not in the file.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupLeftOut {
    /// What it is.
    pub kind: BackupPartKind,
    /// Its name (an id, or empty, for one Jarvis cannot read).
    pub name: String,
    /// It holds what looks like a password, a code, a card number or a key; otherwise Jarvis
    /// cannot read it on this phone either.
    pub holds_secret: bool,
}

/// What a file made now would hold of the core's stores.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupSummary {
    /// Skills in it.
    pub skills: u32,
    /// Workflows in it.
    pub workflows: u32,
    /// Learned routines in it.
    pub routines: u32,
    /// What is not in it.
    pub left_out: Vec<BackupLeftOut>,
}

/// What an opened file says and holds. Whoever makes a file can write anything into it.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupInfo {
    /// When it says it was made, in milliseconds since 1970.
    pub made_ms: u64,
    /// The version of Jarvis it names: at most 24 letters, digits, `.`, `-` and `+`.
    pub app_version: String,
    /// The settings part.
    pub settings_json: Option<String>,
    /// The past tasks.
    pub history_json: Option<String>,
    /// Parts in a later version than this one reads.
    pub newer: Vec<BackupPartKind>,
    /// How many parts are of a kind this version does not know.
    pub unknown_parts: u32,
    /// Items that did not pass the checks.
    pub refused: Vec<BackupRefused>,
}

/// How many items of one kind did not pass the checks.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupRefused {
    /// The kind.
    pub kind: BackupPartKind,
    /// How many.
    pub count: u32,
}

/// What happens to one item of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum BackupFate {
    /// It is added.
    Added,
    /// The phone has the same one: nothing changes.
    Here,
    /// The phone has another one under this id or these words: the phone's stays.
    PhoneKept,
    /// The phone's store is full.
    NoRoom,
}

/// A skill in a file.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackupSkillLine {
    /// The skill as it arrives: switched off.
    pub skill: Skill,
    /// Whether the file has it switched on.
    pub was_on: bool,
    /// What happens to it.
    pub fate: BackupFate,
    /// It is added in the place of an entry with this id that the phone cannot read.
    pub replaces_unreadable: bool,
}

/// A workflow in a file.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackupWorkflowLine {
    /// The workflow as it arrives: switched off.
    pub workflow: Workflow,
    /// Whether the file has it switched on.
    pub was_on: bool,
    /// What happens to it.
    pub fate: BackupFate,
    /// It is added in the place of an entry with this id that the phone cannot read.
    pub replaces_unreadable: bool,
}

/// A learned routine in a file.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupRoutineLine {
    /// Its id.
    pub id: String,
    /// The words that start it, `…` where the owner's own values go.
    pub words: String,
    /// The app it works in (bundle id).
    pub app: String,
    /// What it does, a line per step.
    pub steps: Vec<String>,
    /// What happens to it.
    pub fate: BackupFate,
}

/// Everything taking a file over would do to skills, workflows and learned routines.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct BackupPlan {
    /// The skills in it.
    pub skills: Vec<BackupSkillLine>,
    /// The workflows in it.
    pub workflows: Vec<BackupWorkflowLine>,
    /// The learned routines in it.
    pub routines: Vec<BackupRoutineLine>,
}

/// Which of them the owner takes over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct BackupTake {
    /// The skills.
    pub skills: bool,
    /// The workflows.
    pub workflows: bool,
    /// The learned routines.
    pub routines: bool,
}

/// The stores after a restore; `nil` for one that does not change.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct BackupMerged {
    /// The skill store.
    pub skills_json: Option<String>,
    /// The workflow store.
    pub workflows_json: Option<String>,
    /// The memory.
    pub memory_json: Option<String>,
}

/// What counts for acting in an app under a policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct BackupAppLevel {
    /// How much Jarvis may do there.
    pub level: TrustLevel,
    /// A rule for this app, or for more apps than this one, says so; else the policy's mode.
    pub by_rule: bool,
}

// ---- conversions ----------------------------------------------------------------------------

impl From<b::PartKind> for BackupPartKind {
    fn from(kind: b::PartKind) -> Self {
        match kind {
            b::PartKind::Settings => BackupPartKind::Settings,
            b::PartKind::Skills => BackupPartKind::Skills,
            b::PartKind::Workflows => BackupPartKind::Workflows,
            b::PartKind::Routines => BackupPartKind::Routines,
            b::PartKind::History => BackupPartKind::History,
        }
    }
}

impl From<b::PassphraseProblem> for BackupPassphraseProblem {
    fn from(problem: b::PassphraseProblem) -> Self {
        match problem {
            b::PassphraseProblem::TooShort => BackupPassphraseProblem::TooShort,
            b::PassphraseProblem::OnlyDigits => BackupPassphraseProblem::OnlyDigits,
            b::PassphraseProblem::Repetitive => BackupPassphraseProblem::Repetitive,
        }
    }
}

impl From<b::Fate> for BackupFate {
    fn from(fate: b::Fate) -> Self {
        match fate {
            b::Fate::Added => BackupFate::Added,
            b::Fate::Here => BackupFate::Here,
            b::Fate::PhoneKept => BackupFate::PhoneKept,
            b::Fate::NoRoom => BackupFate::NoRoom,
        }
    }
}

impl From<b::BackupError> for BackupFileError {
    fn from(e: b::BackupError) -> Self {
        match e {
            b::BackupError::NotABackup => BackupFileError::NotABackup,
            b::BackupError::TooLarge => BackupFileError::TooLarge,
            b::BackupError::CutShort => BackupFileError::CutShort,
            b::BackupError::Damaged => BackupFileError::Damaged,
            b::BackupError::NewerFormat { .. } => BackupFileError::Newer,
            b::BackupError::PassphraseNeeded => BackupFileError::PassphraseNeeded,
            b::BackupError::WrongPassphrase => BackupFileError::WrongPassphrase,
            // Only a file made to do harm asks for more than any version of Jarvis writes.
            b::BackupError::TooCostly | b::BackupError::Malformed { .. } => {
                BackupFileError::Malformed
            }
            b::BackupError::WeakPassphrase(problem) => BackupFileError::WeakPassphrase {
                problem: problem.into(),
            },
            b::BackupError::PartTooLarge { kind } => {
                BackupFileError::PartTooLarge { kind: kind.into() }
            }
            b::BackupError::Entropy => BackupFileError::Entropy,
            b::BackupError::Phone { kind } => BackupFileError::Phone { kind: kind.into() },
        }
    }
}

/// Runs `f`, turning a panic into [`BackupFileError::Internal`] (see `guard.rs`). The panic's
/// message is dropped: it could quote the file.
fn guarded<T>(f: impl FnOnce() -> Result<T, b::BackupError>) -> Result<T, BackupFileError> {
    match guard::guarded("backup", || Ok(f())) {
        Ok(result) => result.map_err(Into::into),
        Err(_) => Err(BackupFileError::Internal),
    }
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn phone(stores: &BackupStores) -> Result<b::Phone, b::BackupError> {
    b::Phone::read(
        &stores.skills_json,
        &stores.workflows_json,
        &stores.memory_json,
    )
}

// ---- making a file --------------------------------------------------------------------------

/// Most bytes a backup file has. A longer file is refused unread.
#[uniffi::export]
pub fn backup_max_file_bytes() -> u64 {
    u64::try_from(b::MAX_FILE_BYTES).unwrap_or(u64::MAX)
}

/// Fewest characters of a passphrase.
#[uniffi::export]
pub fn backup_min_passphrase_chars() -> u32 {
    count(b::MIN_PASSPHRASE_CHARS)
}

/// What is wrong with `passphrase` for a new file; `nil` when it may be used.
#[uniffi::export]
pub fn backup_passphrase_problem(passphrase: String) -> Option<BackupPassphraseProblem> {
    let passphrase = Zeroizing::new(passphrase);
    b::passphrase_problem(&passphrase).map(Into::into)
}

/// What a file made now would hold of the core's stores, and what stays out of it.
#[uniffi::export]
pub fn backup_summary(stores: BackupStores) -> Result<BackupSummary, BackupFileError> {
    guarded(|| {
        let collected = b::collect(&phone(&stores)?)?;
        Ok(BackupSummary {
            skills: count(collected.skills),
            workflows: count(collected.workflows),
            routines: count(collected.routines),
            left_out: collected
                .left_out
                .into_iter()
                .map(|l| BackupLeftOut {
                    kind: l.kind.into(),
                    name: l.name,
                    holds_secret: l.why == b::Why::HoldsSecret,
                })
                .collect(),
        })
    })
}

/// Makes a backup file. `passphrase`: `nil` leaves it readable for anyone (only after the
/// owner was told so). `entropy`: 32 fresh bytes from the system's random generator.
#[uniffi::export]
pub fn make_backup(
    stores: BackupStores,
    settings_json: Option<String>,
    history_json: Option<String>,
    app_version: String,
    now_ms: u64,
    passphrase: Option<String>,
    entropy: Vec<u8>,
) -> Result<Vec<u8>, BackupFileError> {
    let passphrase = passphrase.map(Zeroizing::new);
    let entropy = Zeroizing::new(entropy);
    guarded(|| {
        let shell = |kind, json: Option<String>| json.map(|json| b::Part::new(kind, json));
        let mut parts: Vec<b::Part> = shell(b::PartKind::Settings, settings_json)
            .into_iter()
            .collect();
        parts.extend(b::collect(&phone(&stores)?)?.parts);
        parts.extend(shell(b::PartKind::History, history_json));
        b::seal(
            &b::Made {
                at_ms: now_ms,
                app: app_version,
            },
            &parts,
            match &passphrase {
                Some(p) => b::Protection::Passphrase(p),
                None => b::Protection::None,
            },
            &entropy,
        )
    })
}

// ---- reading one ----------------------------------------------------------------------------

/// What counts under `policy` for each of `apps` (bundle ids, or what several begin with), as
/// the safety gate finds it.
#[uniffi::export]
pub fn backup_app_levels(
    policy: Policy,
    apps: Vec<String>,
) -> Result<Vec<BackupAppLevel>, BackupFileError> {
    guarded(|| {
        let policy = jarvis_proto::Policy::from(policy);
        let level = |app: &String| BackupAppLevel {
            level: jarvis_safety::app_level(&policy, app).into(),
            by_rule: jarvis_safety::check_app(&policy, app).is_denied()
                || jarvis_safety::matching_rule(&policy, app).is_some(),
        };
        Ok(apps.iter().map(level).collect())
    })
}

/// Whether `file` needs a passphrase. Throws what is wrong with it when it is no whole backup
/// file, so the owner is not asked for a passphrase first.
#[uniffi::export]
pub fn backup_needs_passphrase(file: Vec<u8>) -> Result<bool, BackupFileError> {
    guarded(|| b::peek(&file).map(|p| p.encrypted))
}

/// An opened backup file. Swift: `JarvisBackup`.
#[derive(uniffi::Object)]
pub struct JarvisBackup {
    backup: b::Backup,
}

#[uniffi::export]
impl JarvisBackup {
    /// Reads and checks everything in `file`. `passphrase` is used only when it is encrypted.
    #[uniffi::constructor]
    pub fn open(file: Vec<u8>, passphrase: Option<String>) -> Result<Arc<Self>, BackupFileError> {
        let passphrase = passphrase.map(Zeroizing::new);
        guarded(|| {
            let passphrase = passphrase.as_deref().map(String::as_str);
            b::Backup::open(&file, passphrase).map(|backup| Arc::new(JarvisBackup { backup }))
        })
    }

    /// What it says and holds.
    pub fn info(&self) -> BackupInfo {
        let backup = &self.backup;
        BackupInfo {
            made_ms: backup.made.at_ms,
            app_version: backup.made.app.clone(),
            settings_json: backup.settings.clone(),
            history_json: backup.history.clone(),
            newer: backup.newer.iter().map(|k| (*k).into()).collect(),
            unknown_parts: count(backup.unknown),
            refused: backup
                .refused
                .iter()
                .map(|(kind, n)| BackupRefused {
                    kind: (*kind).into(),
                    count: count(*n),
                })
                .collect(),
        }
    }

    /// What taking over all skills, workflows and learned routines would do to `stores`.
    pub fn plan(&self, stores: BackupStores, now_ms: u64) -> Result<BackupPlan, BackupFileError> {
        guarded(|| {
            let plan = self.backup.plan(&phone(&stores)?, now_ms);
            Ok(BackupPlan {
                skills: plan
                    .skills
                    .into_iter()
                    .map(|l| BackupSkillLine {
                        skill: l.skill.into(),
                        was_on: l.was_on,
                        fate: l.fate.into(),
                        replaces_unreadable: l.replaces_unreadable,
                    })
                    .collect(),
                workflows: plan
                    .workflows
                    .into_iter()
                    .map(|l| BackupWorkflowLine {
                        workflow: l.workflow.into(),
                        was_on: l.was_on,
                        fate: l.fate.into(),
                        replaces_unreadable: l.replaces_unreadable,
                    })
                    .collect(),
                routines: plan
                    .routines
                    .into_iter()
                    .map(|l| BackupRoutineLine {
                        id: l.id,
                        words: l.words,
                        app: l.app,
                        steps: l.steps,
                        fate: l.fate.into(),
                    })
                    .collect(),
            })
        })
    }

    /// `stores` with what the owner takes over added. Changes nothing itself.
    pub fn merge(
        &self,
        stores: BackupStores,
        take: BackupTake,
        now_ms: u64,
    ) -> Result<BackupMerged, BackupFileError> {
        guarded(|| {
            let take = b::Take {
                skills: take.skills,
                workflows: take.workflows,
                routines: take.routines,
            };
            let merged = self.backup.merge(&phone(&stores)?, take, now_ms)?;
            Ok(BackupMerged {
                skills_json: merged.skills,
                workflows_json: merged.workflows,
                memory_json: merged.memory,
            })
        })
    }
}
