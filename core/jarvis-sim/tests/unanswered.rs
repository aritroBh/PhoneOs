//! What becomes of a command nobody answered, on the simulated phone: sending, buying,
//! deleting and switching. The phone did it and the answer came too late; or it does it later,
//! when the runner that hung goes on; or it never does. In every case it happens exactly once,
//! and the model is told what is known (`docs/ARCHITECTURE.md`, *What became of a command*).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::OutcomeStatus;
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::{
    Faults, Human, NoAnswer, ObserveMode, RunReport, RunSetup, ScriptedModel, SimPhone,
};
use serde_json::{json, Value};

const APP: &str = "com.example.app";
const WAIT: &str = r#"{"thought":"t","action":"wait","ms":3000}"#;
/// The line of a question about a step that may already have happened.
const MAY_HAVE_HAPPENED: &str = "This may already have happened";

/// The four things a second time would matter for: the control, and what it does.
const DEEDS: [&str; 4] = [
    "Button:Send",
    "Button:Buy now",
    "Button:Delete",
    "Switch:Lamp",
];

/// A page with all four; `count` is how often anything on it was done, and the page shows it in
/// words.
fn page() -> Value {
    let did = |what: &str| {
        json!([
            {"do": "add", "var": "count", "by": 1},
            {"do": "append", "to": "log", "value": what}
        ])
    };
    let at = |y: f64| json!([16.0, y, 361.0, 40.0]);
    let button = |label: &str, y: f64, what: &str| json!({"role": "button", "label": label, "frame": at(y), "on_tap": did(what)});
    let mut lamp = json!({"role": "switch", "label": "Lamp", "frame": at(320.0),
        "value": "{lamp ? '1' : '0'}", "on_tap": did("switched")});
    let on_tap = lamp["on_tap"].as_array_mut().unwrap();
    on_tap.push(json!({"do": "toggle", "var": "lamp"}));
    json!({"main": {"title": "Page", "elements": [
        button("Send", 170.0, "sent"),
        button("Buy now", 220.0, "bought"),
        button("Delete", 270.0, "deleted"),
        lamp,
        {"role": "static_text", "for_each": "log", "item": "l", "label": "{l}",
            "frame": at(400.0)},
    ]}})
}

/// Runs the script with the first command unanswered; the phone does it after so long.
fn run(done_after_ms: Option<u64>, script: &[String]) -> RunReport {
    let app = serde_json::from_value(json!({
        "id": "app", "bundle_id": APP, "name": "Example", "start": "main",
        "state": {"count": 0, "log": [], "lamp": false}, "screens": page()
    }))
    .unwrap();
    let faults = Faults {
        no_answer: vec![NoAnswer {
            act: 0,
            done_after_ms,
        }],
        ..Faults::default()
    };
    let mut setup = RunSetup {
        faults: faults.clone(),
        ..setup(ObserveMode::Structured)
    };
    setup.approved_apps.push(APP.to_owned());
    let mut apps = builtin_apps().unwrap();
    apps.push(app);
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.set_faults(faults);
    phone.launch("app").unwrap();
    run_phone(
        &setup,
        &mut phone,
        "Do it",
        &mut ScriptedModel::new(script.iter().cloned()),
        &mut Human::approve_all(),
        MemoryStore::new(),
    )
}

#[track_caller]
fn happened_once(r: &RunReport, what: &str) {
    assert_eq!(
        state(r, "app")["count"],
        json!(1),
        "{what}\n{}",
        r.transcript()
    );
}

fn asked_again(r: &RunReport) -> usize {
    r.confirmations
        .iter()
        .filter(|c| c.request.summary.contains(MAY_HAVE_HAPPENED))
        .count()
}

/// The answer was late, the deed was done: the screen says so, and it is a success.
#[test]
fn done_but_answered_too_late() {
    for deed in DEEDS {
        let r = run(Some(300), &[tap(deed), done("Done")]);
        happened_once(&r, deed);
        assert!(
            r.requests[1].user.contains("seems done: no answer"),
            "{deed}: {}",
            r.requests[1].user
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Success,
            "{deed}: {}",
            r.outcome.summary
        );
        assert!(r.memory.flows.is_empty(), "nothing is learned from it");
    }
}

/// The runner hung and does it seconds after everybody stopped waiting. A model that waits
/// sees it; one that tries again at once is stopped by the question: while the owner reads that
/// it may already have happened, it does, and the yes is for a screen that is gone.
#[test]
fn done_long_after_the_time_out() {
    for deed in DEEDS {
        let r = run(Some(20_000), &[tap(deed), WAIT.to_owned(), done("Done")]);
        happened_once(&r, deed);
        assert!(
            r.requests[1].user.contains("may or may not have happened"),
            "{deed}: {}",
            r.requests[1].user
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{deed}");

        let r = run(Some(20_000), &[tap(deed), tap(deed), done("Done")]);
        happened_once(&r, deed);
        assert_eq!(asked_again(&r), 1, "{deed}\n{}", r.transcript());
    }
}

/// It never happened: the model is told that nobody knows, and the second try is the owner's to
/// allow.
#[test]
fn never_done() {
    for deed in DEEDS {
        let r = run(None, &[tap(deed), tap(deed), done("Done")]);
        happened_once(&r, deed);
        assert_eq!(asked_again(&r), 1, "{deed}\n{}", r.transcript());
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Success,
            "{deed}: {}",
            r.outcome.summary
        );

        // Without a second try nothing was done, and nothing is claimed.
        let r = run(None, &[tap(deed), done("Done")]);
        assert_eq!(state(&r, "app")["count"], json!(0), "{deed}");
        assert_eq!(r.outcome.status, OutcomeStatus::Failed, "{deed}");
        assert!(
            r.outcome
                .summary
                .contains("the phone did not answer the last step"),
            "{deed}: {}",
            r.outcome.summary
        );
    }
}
