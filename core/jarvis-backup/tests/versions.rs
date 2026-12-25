#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Files of every format and part version there ever was still open. They were written by the
//! shell (`BackupVersionTests` in Shell/Tests reads the same ones, settings and past tasks
//! included), with the cost a phone uses, and are never written again: people have such files.
//! A new version of the format or of a part adds a file here.

mod common;
use common::*;

use jarvis_backup::{open, peek, seal, Backup, Fate, PartKind, Peek, Protection};
use jarvis_skills::{Schedule, Step, Trigger, Weekday};

const V1: &[u8] = include_bytes!("files/v1.jarvisbackup");
const V1_OPEN: &[u8] = include_bytes!("files/v1-open.jarvisbackup");

#[test]
fn version_1() {
    assert_eq!(peek(V1), Ok(Peek { encrypted: true }));
    assert_eq!(peek(V1_OPEN), Ok(Peek { encrypted: false }));
    for file in [V1, V1_OPEN] {
        let backup = Backup::open(file, Some(PASSPHRASE)).unwrap();
        assert_eq!(backup.made.at_ms, 1_800_000_000_000);
        assert_eq!(backup.made.app, "0.1.0");
        assert!(backup.newer.is_empty() && backup.refused.is_empty() && backup.unknown == 0);
        assert!(backup.settings.as_deref().unwrap().contains("step_by_step"));
        assert!(backup
            .history
            .as_deref()
            .unwrap()
            .contains("water the roses"));

        let plan = backup.plan(&empty_phone(), NOW);
        let skill = &plan.skills[0];
        assert_eq!(skill.skill.name, "Water the garden 🌻");
        assert_eq!(skill.skill.triggers, ["water the {bed}"]);
        assert_eq!((skill.was_on, skill.fate), (true, Fate::Added));
        let workflow = &plan.workflows[0].workflow;
        assert_eq!(
            workflow.trigger,
            Trigger::Schedule(Schedule {
                days: [Weekday::Mon, Weekday::Fri].into(),
                hour: 7,
                minute: 30
            })
        );
        assert!(
            matches!(&workflow.steps[0], Step::RunSkill { skill_id, .. } if skill_id == "water-the-garden")
        );
        assert_eq!(plan.routines[0].words, "open page 1 0");
        // The step, and since the list says what is left to the model, that: the file is from
        // before the look of the end was kept.
        assert_eq!(plan.routines[0].steps.len(), 2);
    }
}

/// The same parts still make the same bytes: a change of the format without a new version would
/// make files that nobody else can read.
#[test]
fn the_format_is_written_as_it_was() {
    let contents = open(V1_OPEN, None).unwrap();
    let again = seal(&contents.made, &contents.parts, Protection::None, &[]).unwrap();
    assert!(again == V1_OPEN, "the open format changed");
    // An encrypted one depends on the random bytes; with fixed ones it is fixed too.
    assert_eq!(
        hex(&encrypted(&contents.parts, 1)),
        "45e16d9d14c04decd822692f779562f32ab32adc40c9435679211d31d328033e",
        "the encrypted format changed"
    );
}

/// Raising a version without keeping a file of the old one would leave its reader untested.
#[test]
fn every_version_has_its_files() {
    assert_eq!(jarvis_backup::FORMAT_VERSION, 1);
    assert!(PartKind::ALL.iter().all(|k| k.version() == 1));
}
