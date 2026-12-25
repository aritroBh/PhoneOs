//! Backup files that somebody else made: frame, list and parts, whole and damaged, behind
//! checksums that are right, so that the damage reaches the parsers. Whatever a file holds,
//! restoring it only adds checked things that are switched off.

use jarvis_backup::format::seal_at_cost;
use jarvis_backup::{
    collect, open, seal, Backup, BackupError, Cost, Fate, Made, Merged, Phone, Plan, Protection,
    RoutineLine, Take,
};
use jarvis_safety::is_invisible;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::bytes::Src;
use crate::checks::stored;
use crate::tally::count;
use crate::text::text;

const EVERYTHING: Take = Take {
    skills: true,
    workflows: true,
    routines: true,
};

/// The least the key derivation takes: a real key takes a quarter of a second.
const FAST: Cost = Cost {
    memory_kib: 8,
    passes: 1,
    lanes: 1,
};

/// `file` with the checksum of what is in it at its end.
fn summed(mut file: Vec<u8>) -> Vec<u8> {
    let sum = Sha256::digest(&file);
    file.extend(sum);
    file
}

fn length(bytes: &[u8]) -> [u8; 4] {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX).to_be_bytes()
}

/// A file without a passphrase that holds `body`.
fn framed(body: &[u8]) -> Vec<u8> {
    let mut file = b"JARVISBK\x00\x01".to_vec();
    file.extend([0; 42]);
    file.extend(length(body));
    file.extend(body);
    summed(file)
}

/// A file with this list, and `parts` behind it.
fn listed(list: &[u8], parts: &[u8]) -> Vec<u8> {
    framed(&[&length(list), list, parts].concat())
}

/// One part as a stranger writes it: any JSON, for a store or for the shell.
fn part(s: &mut Src<'_>) -> (String, u32, String) {
    let (kind, value) = match s.below(6) {
        0 => (
            "settings",
            json!({"max_steps": s.u32(), "app_trust": [{"bundle_id_prefix": text(s), "level": "trusted"}]}),
        ),
        1 => ("history", json!({"records": [{"task": text(s)}]})),
        2 => ("skills", stored::skills(s)),
        3 => ("workflows", stored::workflows(s)),
        _ => ("routines", stored::memory(s)),
    };
    let json = if s.chance(30) {
        stored::damage(s, value).0
    } else {
        value.to_string()
    };
    let kind = if s.chance(3) {
        text(s)
    } else {
        kind.to_owned()
    };
    let version = if s.chance(5) { s.u32() } else { 1 };
    (kind, version, json)
}

/// A file with a few parts and a list that says the truth about them, or nearly.
fn forged(s: &mut Src<'_>) -> Vec<u8> {
    let parts: Vec<_> = (0..1 + s.below(4)).map(|_| part(s)).collect();
    let entries: Vec<Value> = parts
        .iter()
        .map(|(kind, version, json)| {
            let sum: String = Sha256::digest(json)
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            json!({"kind": kind, "version": version, "bytes": json.len(), "sha256": sum})
        })
        .collect();
    let mut list = json!({"made_ms": s.u64(), "app": text(s), "parts": entries});
    if s.chance(8) {
        let (field, lie) = match s.below(4) {
            0 => ("bytes", json!(s.u32() >> s.below(32))),
            1 => ("sha256", json!(text(s))),
            2 => ("version", json!(0)),
            _ => ("kind", json!("skills")),
        };
        let at = format!("/parts/{}/{field}", s.below(parts.len()));
        if let Some(there) = list.pointer_mut(&at) {
            *there = lie;
        }
    }
    let content: String = parts.into_iter().map(|(_, _, json)| json).collect();
    listed(list.to_string().as_bytes(), content.as_bytes())
}

/// A phone in use: random stores, as far as Jarvis reads them.
fn phone(s: &mut Src<'_>) -> Phone {
    let (skills, workflows) = (stored::skills(s), stored::workflows(s));
    let memory = stored::memory(s);
    Phone::read(
        &skills.to_string(),
        &workflows.to_string(),
        &memory.to_string(),
    )
    .or_else(|_| {
        count("backup: a phone whose stores cannot be read");
        Phone::read("", "", "")
    })
    .expect("empty stores are read")
}

/// The phone after a restore, read back from what the shell saves.
fn saved(before: &Phone, merged: Merged) -> Phone {
    let own = "a store of the phone's is written";
    let skills = merged
        .skills
        .unwrap_or_else(|| before.skills.to_json().expect(own));
    let workflows = merged
        .workflows
        .unwrap_or_else(|| before.workflows.to_json().expect(own));
    let memory = merged
        .memory
        .unwrap_or_else(|| before.memory.to_json().expect(own));
    Phone::read(&skills, &workflows, &memory).expect("what was written is read")
}

/// The entries that cannot be read and whose place nothing took.
fn staying(unreadable: Vec<Option<String>>, taken: &[&str]) -> Vec<Option<String>> {
    let gone = |id: &Option<String>| id.as_deref().is_some_and(|id| taken.contains(&id));
    if unreadable.iter().any(gone) {
        count("backup: took the place of an unreadable entry");
    }
    unreadable.into_iter().filter(|id| !gone(id)).collect()
}

/// Everything the phone had is there unchanged, and what came with the file is switched off.
/// Only an entry the phone could not read may go, when the plan says what takes its place.
fn only_added(before: &Phone, after: &Phone, plan: &Plan) {
    for own in before.skills.list() {
        assert_eq!(after.skills.get(&own.id), Some(own), "a skill was changed");
    }
    for skill in after.skills.list() {
        if before.skills.get(&skill.id).is_none() {
            assert!(!skill.enabled, "a skill arrived switched on");
            skill.validate().expect("only valid skills arrive");
        }
    }
    for own in before.workflows.list() {
        assert_eq!(
            after.workflows.get(&own.id),
            Some(own),
            "a workflow was changed"
        );
    }
    for workflow in after.workflows.list() {
        if before.workflows.get(&workflow.id).is_none() {
            assert!(!workflow.enabled, "a workflow arrived switched on");
            workflow.validate().expect("only valid workflows arrive");
        }
    }
    for own in before.memory.flows.flows() {
        assert_eq!(
            after.memory.flows.get(&own.id),
            Some(own),
            "a routine was changed"
        );
    }
    for flow in after.memory.flows.flows() {
        if before.memory.flows.get(&flow.id).is_none() {
            assert!(
                flow.steps.iter().all(|step| step.place.is_none()),
                "a routine brought the places it may write to"
            );
        }
    }
    let taken: Vec<&str> = plan
        .skills
        .iter()
        .filter(|l| l.replaces_unreadable)
        .map(|l| l.skill.id.as_str())
        .collect();
    let kept = staying(before.skills.damaged_ids(), &taken);
    assert_eq!(after.skills.damaged_ids(), kept);
    let taken: Vec<&str> = plan
        .workflows
        .iter()
        .filter(|l| l.replaces_unreadable)
        .map(|l| l.workflow.id.as_str())
        .collect();
    let kept = staying(before.workflows.damaged_ids(), &taken);
    assert_eq!(after.workflows.damaged_ids(), kept);
    // Nothing else of the memory is touched.
    assert_eq!(before.memory.approved_apps, after.memory.approved_apps);
    assert_eq!(before.memory.profile, after.memory.profile);
    assert_eq!(before.memory.log, after.memory.log);
}

/// What holds for every file that opens, on every phone.
fn restore(file: &[u8], s: &mut Src<'_>) {
    let Ok(backup) = Backup::open(file, None) else {
        count("backup: refused");
        return;
    };
    let before = phone(s);
    let plan = backup.plan(&before, s.u64());
    let merge = |phone: &Phone, now| {
        let merged = backup.merge(phone, EVERYTHING, now);
        merged.expect("stores that were read are written")
    };
    let after = saved(&before, merge(&before, s.u64()));
    only_added(&before, &after, &plan);

    // What the owner read is what happened.
    let added = |fates: Vec<Fate>| fates.iter().filter(|f| **f == Fate::Added).count();
    let skills = added(plan.skills.iter().map(|l| l.fate).collect());
    let workflows = added(plan.workflows.iter().map(|l| l.fate).collect());
    let routines = added(plan.routines.iter().map(|l| l.fate).collect());
    assert_eq!(after.skills.len(), before.skills.len() + skills);
    assert_eq!(after.workflows.len(), before.workflows.len() + workflows);
    // The memory keeps no routine whose words hold a value the owner of this phone marked as
    // sensitive; the preview does not know that (one random phone in 60,000).
    let private = |line: &RoutineLine| {
        let bare = |t: &str| -> String {
            let letters = t.chars().filter(|c| c.is_alphanumeric());
            letters.flat_map(char::to_lowercase).collect()
        };
        let sensitive = before
            .memory
            .profile
            .fields
            .values()
            .filter(|f| f.sensitive);
        let mut values = sensitive.map(|f| bare(&f.value)).filter(|v| !v.is_empty());
        let words = bare(&line.words);
        line.fate == Fate::Added && values.any(|v| words.contains(&v) || v.contains(&words))
    };
    let lost = plan.routines.iter().any(private);
    if lost {
        count("backup: a routine with a private word of this phone");
    } else {
        assert_eq!(
            after.memory.flows.len(),
            before.memory.flows.len() + routines
        );
    }
    for (name, n) in [
        ("backup: restored a skill", skills),
        ("backup: restored a workflow", workflows),
        ("backup: restored a routine", routines),
    ] {
        if n > 0 {
            count(name);
        }
    }
    for line in &plan.routines {
        for shown in line.steps.iter().chain([&line.words, &line.app]) {
            let hidden = |c: char| c.is_control() || is_invisible(c);
            let own = std::ptr::eq(shown, &line.app);
            assert!(!shown.chars().any(hidden), "{shown:?}");
            assert!(own || shown.chars().count() < 400, "{shown:?}");
        }
    }

    // The same file again changes nothing.
    let again = merge(&after, s.u64());
    assert!(
        lost || again == Merged::default(),
        "a second time: {again:?}"
    );

    // And the phone makes a file that has all it says it has.
    let made = Made {
        at_ms: 1,
        app: text(s),
    };
    let collected = collect(&after).expect("a phone that was read makes a backup");
    let file = seal(&made, &collected.parts, Protection::None, &[]).expect("a file is made");
    let again = Backup::open(&file, None).expect("what was written is read");
    assert_eq!(again.refused, [], "something it wrote is refused");
    let empty = Phone::read("", "", "").expect("empty stores are read");
    let plan = again.plan(&empty, 1);
    assert_eq!(
        (plan.skills.len(), plan.workflows.len(), plan.routines.len()),
        (collected.skills, collected.workflows, collected.routines),
        "something it counted is not in the file"
    );
}

/// With a passphrase: it opens with that one only, and not after any change.
fn locked(s: &mut Src<'_>) {
    let parts = collect(&phone(s)).expect("a backup is made").parts;
    let made = Made {
        at_ms: s.u64(),
        app: text(s),
    };
    let (passphrase, other) = (text(s), text(s));
    let start = s.u8();
    let entropy: Vec<u8> = (0..32).map(|i: u8| i.wrapping_add(start)).collect();
    let protection = Protection::Passphrase(&passphrase);
    let file = seal_at_cost(&made, &parts, protection, FAST, &entropy).expect("a file is made");
    let read = open(&file, Some(&passphrase)).expect("its passphrase opens it");
    assert_eq!(read.parts, parts);
    if other != passphrase {
        let wrong = open(&file, Some(&other)).map(|_| ());
        assert_eq!(wrong, Err(BackupError::WrongPassphrase));
    }
    // Behind the numbers that say how slow the key is: those are for `jarvis-backup`'s tests.
    let mut changed = file[..file.len() - 32].to_vec();
    let at = 24 + usize::from(s.u16()) % (changed.len() - 24);
    changed[at] ^= s.u8() | 1;
    let result = open(&summed(changed), Some(&passphrase));
    assert!(result.is_err(), "byte {at} was changed and it opened");
}

/// A file of raw bytes, of a raw list, of random parts, or one with a passphrase.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    match s.below(8) {
        0 => {
            let _ = open(data, Some("whatever"));
            let _ = open(&summed(data.to_vec()), Some("whatever"));
            let file = framed(s.rest());
            restore(&file, &mut Src::new(data));
        }
        1 => {
            let file = listed(s.rest(), b"");
            restore(&file, &mut Src::new(data));
        }
        2 => locked(&mut s),
        _ => {
            let file = forged(&mut s);
            restore(&file, &mut s);
        }
    }
}
