//! A task that finds a denied app in front ends at its first look, before the model is asked.
//! That look must not reach a paired device as screen text (review of 2026-12-24, VIEW-8):
//! the progress says that its screen is withheld, as it does for Jarvis's own app.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::{
    AppRule, Effect, Event, ModelOutput, Observation, Orientation, OutcomeStatus, Rect, Role,
    Screen, SessionConfig, Size, TaskSpec, TimedEvent, TrustLevel, UiNode,
};

fn look(app: &str) -> Event {
    let frame = Rect::new(0.0, 0.0, 393.0, 852.0);
    let mut root = UiNode::new(Role::Application, frame);
    let mut row = UiNode::new(Role::Cell, Rect::new(20.0, 100.0, 350.0, 50.0));
    row.label = Some("mybank.example, anna.mueller".into());
    root.children.push(row);
    Event::Observed(Observation {
        screen: Screen {
            app_bundle_id: app.into(),
            app_name: None,
            size: Size::new(393.0, 852.0),
            root,
            keyboard_visible: false,
            orientation: Orientation::Portrait,
            tree_cut: false,
        },
        screenshot: None,
        device_locked: false,
    })
}

#[test]
fn the_look_at_a_denied_app_is_withheld() {
    let mut config = SessionConfig::default();
    config.policy.app_rules = vec![AppRule {
        bundle_id_prefix: "com.example.bank".into(),
        level: TrustLevel::Denied,
        name: None,
    }];
    for (app, denied) in [
        ("com.apple.Passwords", true),
        ("com.example.bank", true),
        ("com.example.shop", false),
    ] {
        let task = TaskSpec::new("t", "Turn off Wi-Fi");
        let mut s = Session::new(config.clone(), task, MemoryStore::new());
        let _ = s.step(TimedEvent::new(1, Event::Start));
        assert!(!s.progress().screen_hidden, "nothing was seen yet");
        let effect = s.step(TimedEvent::new(2, look(app)));
        let ended = matches!(&effect, Effect::Finished(o) if o.status == OutcomeStatus::Blocked);
        assert_eq!(ended, denied, "{app}: {effect:?}");
        assert_eq!(s.progress().screen_hidden, denied, "{app}");
    }
}

/// A task that wants a denied app opened ends when it does not leave it. No screen of that app
/// was seen, but the last sentence names it, so this end is withheld like a look at it.
/// Failed before: nothing was said to be hidden.
#[test]
fn an_end_that_names_a_denied_app_is_withheld() {
    let task = TaskSpec::new("t", "Open Passwords");
    let mut s = Session::new(SessionConfig::default(), task, MemoryStore::new());
    let _ = s.step(TimedEvent::new(1, Event::Start));
    let mut effect = s.step(TimedEvent::new(2, look("com.example.shop")));
    for now in 3..20 {
        if let Effect::Finished(o) = &effect {
            assert_eq!(o.status, OutcomeStatus::Blocked, "{o:?}");
            assert!(o.summary.contains("com.apple.Passwords"), "{o:?}");
            assert!(s.progress().screen_hidden);
            return;
        }
        assert!(!s.progress().screen_hidden, "{effect:?}");
        let event = match effect {
            Effect::Infer(_) => Event::ModelOutput(ModelOutput {
                text: r#"{"action":"open_app","app":"com.apple.Passwords"}"#.into(),
            }),
            Effect::Observe { .. } => look("com.example.shop"),
            other => panic!("{other:?}"),
        };
        effect = s.step(TimedEvent::new(now, event));
    }
    panic!("did not end: {effect:?}");
}
