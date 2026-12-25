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
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    ParamKind, RiskCategory, Role, Screen, SessionConfig, Tier, ToolParam, ToolResult, ToolSpec,
    UiNode,
};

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

/// An app's page, and a sheet the app shows over its lower part.
fn page_with_a_sheet() -> Screen {
    let sheet = UiNode::new(Role::Sheet, rect(0.0, 500.0, 393.0, 352.0)).with_children(vec![
        text("Rate this app", rect(16.0, 520.0, 300.0, 30.0)),
        node(Role::Button, "Not now", rect(16.0, 570.0, 120.0, 44.0)),
    ]);
    let page = UiNode::new(Role::WebView, rect(0.0, 60.0, 393.0, 700.0)).with_children(vec![
        text("Enter the code", rect(16.0, 120.0, 361.0, 30.0)),
        node(Role::Button, "Seven", rect(16.0, 300.0, 200.0, 44.0)),
    ]);
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(vec![page, sheet]);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Shop")
        .with_children(vec![window]);
    screen("com.example.shop", "Shop", root, false)
}

/// FLO-3: a touch on a point beside a sheet, where the page behind it is, was asked as one
/// into the app alone; the page under the point was not named.
#[test]
fn a_point_beside_a_sheet_names_the_page_behind_it() {
    for step in [
        r#"{"action":"tap_point","x":0.3,"y":0.38}"#,
        r#"{"action":"swipe","direction":"down"}"#,
    ] {
        let r = run(
            vision_config(),
            "Have a look at the Shop",
            MemoryStore::new(),
            Phone::still(page_with_a_sheet()),
            Script::model(&[r#"{"action":"look"}"#, step, DONE]).decisions(&[true; 6]),
        );
        let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
        let about = asked
            .iter()
            .find(|q| q.starts_with("Tap at") || q.starts_with("Swipe Down"))
            .unwrap_or_else(|| panic!("not asked: {asked:#?}"));
        let into = about.split("could be passed on here").nth(1).unwrap();
        assert!(
            into.starts_with(", into Shop and all web content in Shop"),
            "{about}"
        );
    }
}
