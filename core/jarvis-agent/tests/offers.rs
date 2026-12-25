//! What a request offers: an action is held to the elements it can work on, in the grammar and in
//! the schema alike, and a model that is held to them cannot waste a step on a button that takes
//! no text or on a greyed-out Send. The session refuses all of that as before.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Effect, Event, ModelOutput, ModelRequest, Observation, Role, Screen, SessionConfig, TaskSpec,
    TimedEvent, UiNode,
};
use jarvis_testkit::gbnf::Grammar;
use serde_json::Value;

/// The usual settings, with a model that can be held to a grammar.
fn held() -> SessionConfig {
    let mut c = config();
    c.model.supports_grammar = true;
    c
}

/// A page of an app with these controls.
fn page(children: Vec<UiNode>) -> Screen {
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![window]);
    screen("com.example.mail", "Mail", root, false)
}

fn observed(screen: &Screen) -> Event {
    Event::Observed(Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

/// A session in front of `screen` and its first request, in a conversation as the app has it or
/// with whole prompts.
fn asked_on(config: SessionConfig, screen: &Screen, conversing: bool) -> (Session, ModelRequest) {
    let session = Session::new(
        config,
        TaskSpec::new("t", "Answer Nadia"),
        MemoryStore::new(),
    );
    let mut session = if conversing {
        session.conversing()
    } else {
        session
    };
    session.step(TimedEvent::new(0, Event::Start));
    match session.step(TimedEvent::new(100, observed(screen))) {
        Effect::Infer(request) => (session, request),
        other => panic!("{other:?}"),
    }
}

/// Whether `request` allows `reply` (without its thought). Grammar and schema must agree.
fn offers(request: &ModelRequest, reply: &str) -> bool {
    let reply = reply.replacen('{', "{\"thought\":\"\",", 1);
    let grammar = Grammar::read(request.grammar.as_deref().expect("a grammar"));
    let schema: Value = serde_json::from_str(request.json_schema.as_deref().unwrap()).unwrap();
    let allowed = grammar.allows(&reply);
    let value = serde_json::from_str(&reply).unwrap();
    assert_eq!(schema_allows(&schema, &value), allowed, "{reply}");
    allowed
}

/// SMA-1. Seen: `type` into the button "Reply", into a wheel and into a text; "Send" tapped six
/// times while it was greyed out.
#[test]
fn each_action_is_offered_only_where_it_can_work() {
    let mut greyed = node(Role::Button, "Send", rect(300.0, 60.0, 80.0, 40.0));
    greyed.enabled = false;
    let to = UiNode::new(Role::TextField, rect(16.0, 200.0, 361.0, 40.0))
        .with_label("To")
        .with_placeholder("Name")
        .with_value("Name");
    let written = UiNode::new(Role::TextView, rect(16.0, 300.0, 361.0, 200.0))
        .with_label("Message")
        .with_value("Hello");
    // The last row lies under a banner that takes its touches.
    let under = node(Role::Button, "Attach", rect(16.0, 600.0, 361.0, 40.0));
    let over = node(Role::Button, "Rate us", rect(0.0, 590.0, 393.0, 60.0));
    let screen = page(vec![
        greyed,
        node(Role::Button, "Reply", rect(16.0, 120.0, 200.0, 44.0)),
        to,
        written,
        node(Role::Picker, "Hour", rect(16.0, 520.0, 361.0, 60.0)),
        under,
        over,
        text("Signature", rect(16.0, 700.0, 361.0, 30.0)),
    ]);
    let at = |label: &str| index_of(&screen, label);
    for conversing in [false, true] {
        let (_, request) = asked_on(held(), &screen, conversing);
        let offered = |action: &str, label: &str, rest: &str| {
            let reply = format!(
                "{{\"action\":\"{action}\",\"element\":{}{rest}}}",
                at(label)
            );
            offers(&request, &reply)
        };
        for (label, tap, takes_text, holds_text) in [
            ("Send", false, false, false),
            ("Reply", true, false, false),
            ("To", true, true, false),
            ("Message", true, true, true),
            ("Hour", true, false, false),
            ("Attach", false, false, false),
            ("Rate us", true, false, false),
            ("Signature", true, false, false),
        ] {
            assert_eq!(offered("tap", label, ""), tap, "tap {label}");
            assert_eq!(offered("long_press", label, ""), tap, "hold {label}");
            let typed = offered("type", label, ",\"text\":\"Hi\"");
            assert_eq!(typed, takes_text, "type {label}");
            assert_eq!(offered("clear", label, ""), holds_text, "clear {label}");
        }
        // Every way out stays.
        for reply in [
            r#"{"action":"done"}"#,
            r#"{"action":"fail","reason":"no"}"#,
            r#"{"action":"press_home"}"#,
            r#"{"action":"open_app","app":"Mail"}"#,
            r#"{"action":"ask_user","question":"Who?"}"#,
            r#"{"action":"scroll","direction":"down"}"#,
            r#"{"action":"scroll","direction":"up"}"#,
            r#"{"action":"swipe","direction":"left"}"#,
            r#"{"action":"wait"}"#,
        ] {
            assert!(offers(&request, reply), "{reply}");
        }
    }
}

/// Without a field there is nothing to type into or to clear, so neither is an action.
#[test]
fn a_page_without_a_field_offers_no_typing() {
    let screen = page(vec![node(
        Role::Button,
        "Reply",
        rect(16.0, 120.0, 200.0, 44.0),
    )]);
    let (_, request) = asked_on(held(), &screen, true);
    let grammar = request.grammar.unwrap();
    let actions = grammar
        .lines()
        .find(|l| l.starts_with("action ::= "))
        .unwrap();
    for missing in ["act-type", "act-clear"] {
        assert!(!actions.contains(missing), "{actions}");
    }
    assert!(actions.contains("act-tap"), "{actions}");
}

/// The offer is a help and not the check: whoever is not held to it is refused as before.
#[test]
fn what_is_not_offered_is_still_refused() {
    let mut greyed = node(Role::Button, "Send", rect(300.0, 60.0, 80.0, 40.0));
    greyed.enabled = false;
    let screen = page(vec![
        greyed,
        node(Role::Button, "Reply", rect(16.0, 120.0, 200.0, 44.0)),
    ]);
    for (reply, why) in [
        (
            format!(
                r#"{{"action":"tap","element":{}}}"#,
                index_of(&screen, "Send")
            ),
            "is disabled",
        ),
        (
            format!(
                r#"{{"action":"type","element":{},"text":"Hi"}}"#,
                index_of(&screen, "Reply")
            ),
            "is a button, not a text input",
        ),
    ] {
        let (mut session, request) = asked_on(held(), &screen, false);
        assert!(!offers(&request, &reply), "{reply}");
        let next = session.step(TimedEvent::new(
            200,
            Event::ModelOutput(ModelOutput { text: reply }),
        ));
        let Effect::Infer(request) = next else {
            panic!("{next:?}")
        };
        assert!(request.user.contains(why), "{}", request.user);
    }
}
