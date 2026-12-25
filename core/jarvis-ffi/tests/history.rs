//! What the shell keeps of past tasks, and what the owner takes back.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_core_ffi::*;
use serde_json::{json, Value};

fn value(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

/// Neither the words nor the answer of a past task has the password.
#[test]
fn what_is_kept_of_a_task_has_no_password_and_no_card() {
    for (words, kept, answer) in [
        (
            "Connect to CafeNet, the password is hunter22",
            "Connect to CafeNet, the password is [redacted secret]",
            "Connected with [redacted secret].",
        ),
        (
            "Connect to CafeNet with the password hunter22",
            "Connect to CafeNet with the password [redacted secret]",
            "Connected with [redacted secret].",
        ),
        (
            "Connect to CafeNet, the key: hunter22 swordfish",
            "[redacted secret]",
            "Connected with [redacted secret].",
        ),
    ] {
        let task = kept_task(
            words.to_owned(),
            vec!["Connected with hunter22.".to_owned()],
        );
        let task = task.unwrap();
        assert_eq!((task.words.as_str(), task.hides), (kept, true));
        assert_eq!(task.answers, [answer]);
    }
    let task = kept_task("Turn off Wi-Fi".to_owned(), Vec::new()).unwrap();
    assert_eq!((task.words.as_str(), task.hides), ("Turn off Wi-Fi", false));
}

/// Deleting a task takes it out of the core's log, and nothing else: what was learned from it
/// and what the owner allowed stays, and the next run reads the file.
#[test]
fn a_deleted_task_leaves_the_log_and_nothing_else() {
    let memory = drive("").memory_json;
    let entries = |json: &str| value(json)["log"]["entries"].as_array().unwrap().len();
    assert_eq!(entries(&memory), 1);

    let other = memory_without_tasks(memory.clone(), Some(vec!["Call Anna".into()])).unwrap();
    assert_eq!(entries(&other), 1);
    for tasks in [Some(vec!["Turn off Wi-Fi".to_owned()]), None] {
        let less = memory_without_tasks(memory.clone(), tasks).unwrap();
        assert_eq!(entries(&less), 0);
        for section in ["flows", "approved_apps", "profile"] {
            assert_eq!(value(&less)[section], value(&memory)[section], "{section}");
        }
        assert_eq!(drive(&less).outcome.unwrap().status, OutcomeStatus::Success);
    }
    assert!(!memory_without_tasks(String::new(), None)
        .unwrap()
        .is_empty());
    assert!(memory_without_tasks("{".into(), None).is_err());
}

/// "Let Jarvis act in X?" is asked once. What was answered can be taken back, one by one.
#[test]
fn what_was_allowed_once_can_be_taken_back() {
    let mut memory = value(&drive("").memory_json);
    memory["approved_apps"] = json!(["com.example.shop", SETTINGS]);
    memory["approved_sites"] = json!(["example.com"]);
    memory["approved_tools"] = json!(["add_event"]);
    let without = |approvals| {
        let json = memory_without_approvals(memory.to_string(), approvals).unwrap();
        let less = value(&json);
        assert_eq!(less["flows"], memory["flows"]);
        ["approved_apps", "approved_sites", "approved_tools"].map(|k| less[k].clone())
    };
    assert_eq!(
        without(StandingApprovals {
            apps: vec!["com.example.shop".into(), "com.example.other".into()],
            ..StandingApprovals::default()
        }),
        [
            json!([SETTINGS]),
            json!(["example.com"]),
            json!(["add_event"])
        ]
    );
    assert_eq!(
        without(StandingApprovals {
            apps: Vec::new(),
            sites: vec!["example.com".into()],
            tools: vec!["add_event".into()],
        }),
        // An empty list is left out of the file.
        [
            json!([SETTINGS, "com.example.shop"]),
            json!(null),
            json!(null)
        ]
    );
}
