//! What the flow checker found (`oracle_surfaces.rs`), each as the shortest task that shows
//! it: `docs/reviews/2026-12-24/flow-checker.md`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{ParamKind, RiskCategory, SessionConfig, Tier, ToolParam, ToolResult, ToolSpec};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;

fn ran() -> ToolResult {
    ToolResult {
        ok: true,
        output: "ok".into(),
        error: None,
        unanswered: false,
    }
}

/// Deletes one event by its name; the owner has switched the question before deleting off.
fn deleting() -> SessionConfig {
    let mut config = config();
    config.tools = vec![ToolSpec {
        name: "calendar_delete".into(),
        description: "Deletes an event".into(),
        params: vec![ToolParam {
            name: "title".into(),
            description: "The event".into(),
            kind: ParamKind::String,
            required: true,
        }],
        tier: Tier::Native,
        risk: RiskCategory::Delete,
        app: Some("com.apple.mobilecal".into()),
        self_contained: true,
        public_fact: false,
        always_ask: false,
        keywords: vec!["delete".into()],
    }];
    config.policy.confirm.retain(|c| *c != RiskCategory::Delete);
    config
}

fn delete(title: &str) -> String {
    format!(r#"{{"action":"call_tool","name":"calendar_delete","args":{{"title":"{title}"}}}}"#)
}

/// FLO-1: a call nobody answered is forgotten as soon as the owner said yes to another call
/// of the same tool. Made again, it then runs a second time without a word (one more
/// occurrence of a series is deleted), although it may have happened the first time.
#[test]
fn a_call_without_an_answer_is_not_forgotten_over_another_call_of_the_tool() {
    let outputs = [
        delete("dentist"),
        delete("lunch"),
        delete("dentist"),
        DONE.to_owned(),
    ];
    let outputs: Vec<&str> = outputs.iter().map(String::as_str).collect();
    let mut calls = 0;
    let script = Script::model(&outputs)
        .decisions(&[true; 6])
        .tool(move |_| {
            calls += 1;
            if calls == 1 {
                ToolResult::unanswered("no answer in time")
            } else {
                ran()
            }
        });
    let r = run(
        deleting(),
        "Delete dentist and lunch on Friday",
        MemoryStore::new(),
        Phone::still(home_screen()),
        script,
    );
    let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(r.tool_calls.len(), 3);
    assert!(
        asked
            .last()
            .is_some_and(|q| q.contains("dentist") && q.contains("may already have happened")),
        "{asked:#?}"
    );
}
