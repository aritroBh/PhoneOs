//! "And tell Alex too": a request that means nothing without the one before it, on the phone as
//! that one left it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{OutcomeStatus, RiskCategory};
use jarvis_sim::{Human, ObserveMode, RunReport, ScriptedModel, SimPhone};

/// 25 December 2026, 9:00 UTC, in milliseconds.
const NINE: u64 = 1_798_189_200_000;

/// Says "running late" to `name`; `back`: the way there from the chat that is open.
fn tell(name: &str, back: Option<&str>) -> Vec<String> {
    let mut steps: Vec<String> = back.map(tap).into_iter().collect();
    steps.extend([
        tap(&format!("Cell:{name}")),
        type_into("TextView:Message", "running late"),
        tap("Button:Send"),
        done("Sent"),
    ]);
    steps
}

/// One task on `phone`, asked for `after` minutes past nine.
fn ask(
    phone: &mut SimPhone,
    after: u64,
    task: &str,
    replies: Vec<String>,
    human: &mut Human,
    memory: MemoryStore,
) -> RunReport {
    let mut setup = setup(ObserveMode::Structured);
    setup.asked_ms = NINE + after * 60_000;
    let mut model = ScriptedModel::new(replies);
    run_phone(&setup, phone, task, &mut model, human, memory)
}

#[test]
fn and_tell_alex_too_is_understood_and_asked_about() {
    for (yes, last) in [(true, "running late"), (false, "Lunch tomorrow?")] {
        let mut phone = setup(ObserveMode::Structured)
            .new_phone("messages")
            .unwrap();
        let first = ask(
            &mut phone,
            0,
            "Text Mom that I'm running late",
            tell("Mom", None),
            &mut Human::approve_all(),
            MemoryStore::new(),
        );
        assert_eq!(first.outcome.status, OutcomeStatus::Success);
        assert_eq!(categories(&first), [RiskCategory::SendMessage]);
        let flows = first.memory.flows.clone();

        let mut human = if yes {
            Human::approve_all()
        } else {
            Human::decline_all()
        };
        let replies = tell("Alex", Some("Button:Messages"));
        let task = "And tell Alex too";
        let r = ask(&mut phone, 2, task, replies, &mut human, first.memory);
        let user = &r.requests[0].user;
        let line = "Asked just before: \"Text Mom that I'm running late\" (done)\n";
        assert!(user.starts_with(&format!("Task: {task}\n{line}")), "{user}");
        // What the owner said to Mom is not what they said now: typing it asks, then sending.
        assert!(r.confirmations[0]
            .request
            .summary
            .contains("not from your request"));
        if yes {
            assert_eq!(
                r.outcome.status,
                OutcomeStatus::Success,
                "{}",
                r.transcript()
            );
            assert_eq!(categories(&r).last(), Some(&RiskCategory::SendMessage));
            assert_eq!(r.confirmations.len(), 2);
        }
        let said = format!(r#"messages.thread["Alex"].last == "{last}""#);
        assert!(r.final_state.check(&said).unwrap(), "{}", r.transcript());
        assert_eq!(r.memory.flows, flows, "nothing is learned from it");
    }
}
