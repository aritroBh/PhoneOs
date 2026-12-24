//! The parts of a backup: what each is called, its version and how large it may be.

use jarvis_memory::store::MAX_FLOWS;
use jarvis_skills::{MAX_SKILLS, MAX_WORKFLOWS};

use crate::scan::Limits;

/// One kind of thing a backup holds. There is no kind for keys, paired devices, pictures, the
/// model or the apps the owner allowed: a file has no place to put them, so no file can bring
/// them (docs/ARCHITECTURE.md, "Backup").
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PartKind {
    /// The owner's rules and switches. The shell defines and reads the content.
    Settings,
    /// Skills, as `jarvis_skills::SkillStore` writes them.
    Skills,
    /// Workflows, as `jarvis_skills::WorkflowStore` writes them.
    Workflows,
    /// Learned routines, as `jarvis_memory::MemoryStore` writes its flows.
    Routines,
    /// Past tasks, only when the owner asked for them. The shell defines and reads the content.
    History,
}

const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

impl PartKind {
    /// Every kind, in the order a file holds them.
    pub const ALL: [PartKind; 5] = [
        PartKind::Settings,
        PartKind::Skills,
        PartKind::Workflows,
        PartKind::Routines,
        PartKind::History,
    ];

    /// Its name in the file. Never changes: older files are read by it.
    pub fn name(self) -> &'static str {
        match self {
            PartKind::Settings => "settings",
            PartKind::Skills => "skills",
            PartKind::Workflows => "workflows",
            PartKind::Routines => "routines",
            PartKind::History => "history",
        }
    }

    /// The kind with this name in a file.
    pub fn from_name(name: &str) -> Option<PartKind> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }

    /// The version this build writes, and the newest it reads. Every version from 1 on stays
    /// readable: a new one comes with the code that reads the ones before it, and with a file
    /// of the old one in the tests (`tests/files`).
    pub fn version(self) -> u32 {
        match self {
            PartKind::Settings
            | PartKind::Skills
            | PartKind::Workflows
            | PartKind::Routines
            | PartKind::History => 1,
        }
    }

    /// How large it may be, checked before it is parsed and before a file is made.
    ///
    /// The values are counted from the largest thing the stores accept, and rounded up: a
    /// skill has at most about 110 (every list full), a workflow about 340 (24 steps with 8
    /// arguments each), a routine 970 (64 steps of 15), a past task 70. The bytes are far
    /// above what an owner writes: 500 skills with 2,000 characters of instructions each are
    /// 1 to 3 MB.
    pub(crate) fn limits(self) -> Limits {
        let (bytes, values) = match self {
            PartKind::Settings => (256 * KIB, 5_000),
            PartKind::Skills => (8 * MIB, MAX_SKILLS * 120),
            PartKind::Workflows => (8 * MIB, MAX_WORKFLOWS * 400),
            PartKind::Routines => (8 * MIB, MAX_FLOWS * 1_000),
            // The history keeps 200 tasks (`TaskHistoryStore`).
            PartKind::History => (4 * MIB, 200 * 100),
        };
        Limits { bytes, values }
    }
}

/// One part, as it is in the file.
#[derive(Clone, PartialEq, Eq)]
pub struct Part {
    /// What it holds.
    pub kind: PartKind,
    /// Which version of that kind.
    pub version: u32,
    /// Its content.
    pub json: String,
}

impl Part {
    /// A part of the version this build writes.
    pub fn new(kind: PartKind, json: String) -> Self {
        Part {
            kind,
            version: kind.version(),
            json,
        }
    }
}

/// The owner's data stays out of logs and panic messages.
impl std::fmt::Debug for Part {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Part")
            .field("kind", &self.kind)
            .field("version", &self.version)
            .field("bytes", &self.json.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_fixed_and_lead_back_to_their_kind() {
        let names: Vec<&str> = PartKind::ALL.iter().map(|k| k.name()).collect();
        // Files on people's disks hold these words.
        assert_eq!(
            names,
            ["settings", "skills", "workflows", "routines", "history"]
        );
        for kind in PartKind::ALL {
            assert_eq!(PartKind::from_name(kind.name()), Some(kind));
            assert!(kind.version() >= 1);
        }
        assert_eq!(PartKind::from_name("approvals"), None);
        assert_eq!(PartKind::from_name("Skills"), None);
    }

    #[test]
    fn debug_shows_no_content() {
        let part = Part::new(PartKind::Skills, "the owner's words".to_owned());
        assert_eq!(
            format!("{part:?}"),
            "Part { kind: Skills, version: 1, bytes: 17 }"
        );
    }
}
