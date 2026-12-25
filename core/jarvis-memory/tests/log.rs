#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use jarvis_memory::log::*;
use jarvis_memory::*;
use jarvis_proto::OutcomeStatus;

fn entry(task: &str) -> LogEntry {
    LogEntry {
        task: task.into(),
        steps: vec![LogStep {
            action: "tap".into(),
            app: "com.a".into(),
            ok: true,
        }],
        outcome: OutcomeStatus::Success,
        summary: "done".into(),
        started_ms: 1,
        finished_ms: 2,
        lock_waits: 0,
        locked_ms: 0,
    }
}

#[test]
fn ring_drops_oldest() {
    let mut log = TaskLog::with_capacity(3);
    for i in 0..5 {
        log.push(entry(&format!("task {i}")));
    }
    let tasks: Vec<_> = log.entries().iter().map(|e| e.task.as_str()).collect();
    assert_eq!(tasks, ["task 2", "task 3", "task 4"]);
}

#[test]
fn strings_and_steps_are_capped() {
    let mut log = TaskLog::new();
    let mut e = entry(&"é".repeat(MAX_TEXT_CHARS * 3));
    e.summary = "s".repeat(10_000);
    e.steps = (0..MAX_STEPS_PER_ENTRY + 50)
        .map(|i| LogStep {
            action: format!("{i}{}", "a".repeat(500)),
            app: "p".repeat(500),
            ok: i % 2 == 0,
        })
        .collect();
    log.push(e);
    let e = &log.entries()[0];
    assert_eq!(e.task.chars().count(), MAX_TEXT_CHARS);
    assert_eq!(e.summary.chars().count(), MAX_TEXT_CHARS);
    assert_eq!(e.steps.len(), MAX_STEPS_PER_ENTRY);
    assert!(
        e.steps[0].action.starts_with("50"),
        "most recent steps kept"
    );
    assert!(e
        .steps
        .iter()
        .all(|s| s.action.chars().count() <= MAX_NAME_CHARS
            && s.app.chars().count() <= MAX_NAME_CHARS));
}

#[test]
fn default_capacity_and_zero_capacity() {
    let mut log = TaskLog::new();
    for i in 0..MAX_ENTRIES + 10 {
        log.push(entry(&i.to_string()));
    }
    assert_eq!(log.len(), MAX_ENTRIES);
    let mut one = TaskLog::with_capacity(0);
    one.push(entry("a"));
    one.push(entry("b"));
    assert_eq!(one.len(), 1);
}

#[test]
fn loading_applies_caps_to_oversized_files() {
    let entries: Vec<String> = (0..MAX_ENTRIES + 20)
        .map(|i| format!(r#"{{"task":"t{i}","outcome":"failed"}}"#))
        .collect();
    let json = format!(r#"{{"log":{{"entries":[{}]}}}}"#, entries.join(","));
    let store = MemoryStore::from_json(&json).unwrap();
    assert_eq!(store.log.len(), MAX_ENTRIES);
    assert_eq!(store.log.entries()[0].task, "t20");
}

/// Only the word before it says that "swordfish" is a password: such a text goes as a whole,
/// when it is written and when an older version's file is read.
#[test]
fn a_private_request_is_not_in_the_log() {
    let private = "Connect to CafeNet, the password is swordfish";
    let mut log = TaskLog::new();
    log.push(entry(private));
    let mut told = entry("Connect to CafeNet");
    told.summary = "Connected with the password swordfish".into();
    log.push(told);
    log.push(entry("Turn off Wi-Fi"));
    let tasks: Vec<_> = log.entries().iter().map(|e| e.task.as_str()).collect();
    assert_eq!(
        tasks,
        ["[redacted secret]", "Connect to CafeNet", "Turn off Wi-Fi"]
    );
    assert_eq!(log.entries()[1].summary, "[redacted secret]");

    let old = format!(r#"{{"log":{{"entries":[{{"task":"{private}","outcome":"success"}}]}}}}"#);
    let loaded = MemoryStore::from_json(&old).unwrap();
    assert_eq!(loaded.log.len(), 1);
    assert!(!loaded.to_json().unwrap().contains("swordfish"));
}

/// A deleted task leaves nothing in the log, whatever form its words have there: clipped,
/// hidden as a whole, or masked by the caller.
#[test]
fn the_owner_can_have_tasks_taken_out() {
    let long = "a".repeat(MAX_TEXT_CHARS + 20);
    let card = "Add the card 4111 1111 1111 1111 to the shop";
    let secret = "Connect to CafeNet with the password swordfish";
    let logged = |text: &str| entry(&jarvis_safety::redact(text));
    let full = || {
        let mut log = TaskLog::new();
        for text in ["Turn off Wi-Fi", &long, card, secret, "Turn off Wi-Fi"] {
            log.push(logged(text));
        }
        log
    };
    let left = |deleted: &[&str]| {
        let mut log = full();
        let words: Vec<String> = deleted.iter().map(|t| kept_task(t, &[]).words).collect();
        let gone = log.forget(Some(&words));
        assert_eq!(gone + log.len(), full().len());
        log.len()
    };
    assert_eq!(left(&[]), 5);
    assert_eq!(left(&["Turn on Wi-Fi"]), 5, "another task");
    assert_eq!(left(&["Turn off Wi-Fi"]), 3, "both runs of it");
    assert_eq!(left(&[&long]), 4);
    assert_eq!(left(&[card]), 3, "with the one that is hidden as a whole");
    assert_eq!(left(&[secret]), 4);

    let mut log = full();
    assert_eq!(log.forget(None), 5);
    assert!(log.is_empty());
}
