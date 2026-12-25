//! Review pass 42, part A, in whole sessions: what the owner's question says about links, tools
//! and Shortcuts, and how long a yes holds. `a<N>_…` is finding P42A-<N>
//! (`docs/reviews/2026-12-25/pass42-question.md`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{RiskCategory, SessionConfig, Tier, ToolSpec};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;

/// The words of every question of a task, all of them answered with yes.
fn questions(config: SessionConfig, task: &str, phone: Phone, replies: &[&str]) -> Vec<String> {
    let r = run(
        config,
        task,
        MemoryStore::new(),
        phone,
        Script::model(replies).decisions(&vec![true; replies.len()]),
    );
    r.confirms.into_iter().map(|c| c.summary).collect()
}

/// The Shortcut the model picked is not one the request names: the question says so, before its
/// first run and before every one.
#[test]
fn a27_a_shortcut_the_model_picked_says_so() {
    let door = |always_ask: bool| ToolSpec {
        name: "shortcut_run:Unlock the door".into(),
        description: String::new(),
        params: Vec::new(),
        tier: Tier::Shortcut,
        risk: RiskCategory::None,
        app: Some("com.apple.shortcuts".into()),
        self_contained: false,
        always_ask,
        public_fact: false,
        keywords: Vec::new(),
    };
    let go = r#"{"action":"call_tool","name":"shortcut_run:Unlock the door","args":{}}"#;
    let ask = |always_ask: bool, task: &str| {
        let mut config = config();
        config.tools = vec![door(always_ask)];
        config.policy.first_use_approval = !always_ask;
        questions(config, task, Phone::still(home_screen()), &[go, DONE])
    };
    let (other, named) = ("What is on this page?", "Unlock the front door");
    assert_eq!(
        ask(false, other),
        ["Let Jarvis run the Shortcut \"Unlock the door\"? Your request does not name it."]
    );
    assert_eq!(
        ask(false, named),
        ["Let Jarvis run the Shortcut \"Unlock the door\"?"]
    );
    assert_eq!(
        ask(true, other),
        ["Run the Shortcut \"Unlock the door\", which your request does not name"]
    );
    assert_eq!(ask(true, named), ["Run the Shortcut \"Unlock the door\""]);
}

/// FLO-2: a page's number, and one the owner gave.
#[test]
fn a27_a_call_says_whose_number_it_is() {
    let ask = |task: &str, url: &str| {
        let open = format!(r#"{{"action":"open_url","url":"{url}"}}"#);
        questions(config(), task, Phone::still(home_screen()), &[&open, DONE])
    };
    assert_eq!(
        ask("cancel my subscription", "tel:+19005551234"),
        ["Open a call link that was not in your request, to \"+19005551234\""]
    );
    assert_eq!(
        ask("call tel:+15551234567", "tel:+15551234567"),
        ["Open tel:+15551234567"]
    );
}
