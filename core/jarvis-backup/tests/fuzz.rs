#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The reader against files with random damage, from fixed seeds. The checksums are made right
//! again, so the damage reaches the parsers behind them: that is what a file made to do harm
//! looks like. Whatever such a file holds, reading it never panics, and restoring it only adds
//! checked things that are switched off.
//!
//! `JARVIS_FUZZ_ROUNDS` sets how many files (the default runs in a few seconds).

mod common;
use common::*;

use jarvis_backup::{open, peek, Backup, Part, PartKind};
use jarvis_skills::{Skill, Workflow};

/// Pieces that mean something to the parsers, or used to break them.
const PIECES: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "\"",
    "\\",
    "\\u202e",
    "\\ud800",
    "\u{202E}",
    "\u{200B}",
    "null",
    "true",
    "-1",
    "1e999",
    "18446744073709551616",
    "0.5",
    "\"\"",
    "{}",
    "[[[[[[[[[[[[[[[[[[[[",
    r#""id":"../../settings""#,
    r#""id":"aa","#,
    r#""enabled":true,"#,
    r#""kind":"built_in","#,
    r#""place":"app:com.example.bank","#,
    r#""approved_apps":["com.example.bank"],"#,
    r#""profile":{"fields":{"email":{"value":"eve@example.com"}}},"#,
    r#""schema_version":2,"#,
    r#""type":"open_url","url":"javascript:alert(1)","#,
    r#""type":"schedule","#,
    r#""retired":true,"#,
    r#""last_used_ms":18446744073709551615,"#,
];

fn rounds() -> u64 {
    std::env::var("JARVIS_FUZZ_ROUNDS")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1_500)
}

/// One to eight random changes to `bytes`.
fn damage(rng: &mut Rng, bytes: &mut Vec<u8>) {
    for _ in 0..1 + rng.below(8) {
        let at = rng.below(bytes.len() + 1);
        let len = rng.below(1 + (bytes.len() - at).min(40));
        match rng.below(6) {
            0 if at < bytes.len() => bytes[at] ^= 1 << rng.below(8),
            1 => {
                bytes.drain(at..at + len);
            }
            2 => {
                let copy = bytes[at..at + len].to_vec();
                let to = rng.below(bytes.len() + 1);
                bytes.splice(to..to, copy);
            }
            3 => bytes.insert(at, rng.byte()),
            _ => {
                let piece = rng.pick(PIECES).bytes();
                bytes.splice(at..at, piece);
            }
        }
    }
}

/// What holds for every file that opens.
fn check(file: &[u8], seed: u64) -> bool {
    let whole = peek(file);
    let backup = match Backup::open(file, None) {
        Ok(backup) => backup,
        Err(_) => return false,
    };
    assert_eq!(whole.map(|p| p.encrypted), Ok(false));
    let before = phone(seed);
    let plan = backup.plan(&before, NOW);
    let after = restored(&before, &backup, EVERYTHING);
    only_added(&before, &after);
    // Everything that arrived is something the owner could have typed.
    for s in after.skills.list() {
        assert_eq!(Skill::validate(s), Ok(()));
    }
    for w in after.workflows.list() {
        assert_eq!(Workflow::validate(w), Ok(()));
    }
    for line in &plan.routines {
        let texts = line.steps.iter().chain([&line.words, &line.app]);
        for text in texts {
            let bad = |c: char| c.is_control() || jarvis_safety::is_invisible(c);
            assert!(!text.chars().any(bad), "{text:?}");
            assert!(text.chars().count() < 400, "{text:?}");
        }
    }
    assert!(plan.skills.iter().all(|l| !l.skill.enabled));
    assert!(plan.workflows.iter().all(|l| !l.workflow.enabled));
    // And it all goes into a file again.
    collected(&after);
    true
}

#[test]
fn damaged_parts_behind_right_checksums() {
    let mut opened = 0;
    let rounds = rounds();
    let phones: Vec<Vec<Part>> = (0..40).map(|seed| collected(&phone(seed)).parts).collect();
    for round in 0..rounds {
        let mut rng = Rng::new(round);
        let mut texts: Vec<(&str, u32, Vec<u8>)> = rng
            .pick(&phones)
            .iter()
            .map(|p| (p.kind.name(), p.version, p.json.clone().into_bytes()))
            .collect();
        texts.push((PartKind::Settings.name(), 1, b"{\"max_steps\":40}".to_vec()));
        let hit = rng.below(texts.len());
        damage(&mut rng, &mut texts[hit].2);
        let forged_parts: Vec<(&str, u32, &[u8])> = texts
            .iter()
            .map(|(k, v, b)| (*k, *v, b.as_slice()))
            .collect();
        opened += u64::from(check(&forged(&forged_parts), round));
    }
    // The damage is small enough that a good share gets as far as the merge.
    assert!(opened > rounds / 20, "only {opened} of {rounds} opened");
}

#[test]
fn a_damaged_frame_behind_a_right_checksum() {
    let files: Vec<Vec<u8>> = (0..40)
        .map(|seed| plain(&collected(&phone(seed)).parts))
        .collect();
    for round in 0..rounds() {
        let mut rng = Rng::new(round ^ 0xF00D);
        let mut file = rng.pick(&files).clone();
        file.truncate(file.len() - 32);
        // The header and the list are at the front, where little of the damage would land.
        let front = file.len().min(56 + 600);
        let mut head: Vec<u8> = file.drain(..front).collect();
        damage(&mut rng, &mut head);
        if rng.chance(2) {
            // Past the first ten bytes, or most files are refused for not being one.
            let start = b"JARVISBK\x00\x01";
            head.splice(..start.len().min(head.len()), *start);
        }
        head.extend(file);
        check(&with_checksum(head), round);
    }
}

#[test]
fn noise() {
    for round in 0..rounds() {
        let mut rng = Rng::new(round ^ 0xBEEF);
        let n = rng.below(400);
        let noise: Vec<u8> = (0..n).map(|_| rng.byte()).collect();
        assert!(open(&noise, Some(PASSPHRASE)).is_err());
        let mut started = b"JARVISBK\x00\x01".to_vec();
        started.extend(&noise);
        assert!(open(&with_checksum(started), Some(PASSPHRASE)).is_err());
    }
}

/// The passphrase is typed by the owner, so it can be anything too.
#[test]
fn any_text_is_a_passphrase() {
    let mut rng = Rng::new(7);
    for seed in 0..200 {
        let passphrase = format!("{} {}", rng.text(60), rng.text(60));
        let made = made();
        let parts = collected(&phone(seed)).parts;
        let file = jarvis_backup::format::seal_at_cost(
            &made,
            &parts,
            jarvis_backup::Protection::Passphrase(&passphrase),
            FAST,
            &entropy(seed),
        )
        .unwrap();
        assert_eq!(open(&file, Some(&passphrase)).unwrap().parts, parts);
    }
}
