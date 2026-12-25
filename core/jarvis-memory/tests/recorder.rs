#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;
use common::*;
use jarvis_memory::*;
use jarvis_proto::{Action, Role};
use serde_json::json;

fn rec_step(rec: &mut Recorder, action: Action, idx: Option<u32>, s: &jarvis_proto::CompactScreen) {
    rec.record(RecordedStep {
        action,
        element: idx.and_then(|i| s.get(i)),
        screen: s,
    });
}

#[test]
fn secure_field_typing_becomes_hand_back_and_text_is_never_stored() {
    let mut login = screen(
        "com.example.acme",
        vec![
            el(1, Role::TextField, "Email", 11),
            el(2, Role::SecureTextField, "Password", 12),
            el(3, Role::Button, "Sign in", 13),
            el(4, Role::StaticText, "Acme", 14),
        ],
    );
    login.elements[1].secure = true;
    let mut rec = Recorder::new("log in to acme as alex@example.com");
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(1),
            text: "alex@example.com".into(),
            submit: false,
        },
        Some(1),
        &login,
    );
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(2),
            text: "hunter2hunter2".into(),
            submit: false,
        },
        Some(2),
        &login,
    );
    rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &login); // ignored: flow ended at hand back
    let flow = rec.finish(true, 1).unwrap();
    assert_eq!(flow.steps.len(), 2);
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
    assert!(!serde_json::to_string(&flow).unwrap().contains("hunter2"));

    let mut rp = Replayer::new(flow, Bindings::from([(1, "alex@example.com".to_owned())]));
    assert!(matches!(rp.next(&login), Next::Action(Action::Type { .. })));
    rp.advance();
    assert!(matches!(
        rp.next(&login),
        Next::Diverged {
            reason: Divergence::HandBack { .. }
        }
    ));
}

#[test]
fn typing_into_focused_secure_field_without_element_is_also_hand_back() {
    let mut login = screen(
        "com.example.acme",
        vec![
            el(1, Role::SecureTextField, "Password", 12),
            el(2, Role::StaticText, "Acme", 14),
        ],
    );
    login.elements[0].secure = true;
    login.elements[0].focused = true;
    let mut rec = Recorder::new("log in");
    rec_step(&mut rec, Action::Tap { element: 1 }, Some(1), &login);
    rec_step(
        &mut rec,
        Action::Type {
            element: None,
            text: "pw".into(),
            submit: true,
        },
        None,
        &login,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
}

#[test]
fn flow_starting_with_hand_back_is_dropped() {
    let mut s = screen("a", vec![el(1, Role::SecureTextField, "Password", 1)]);
    s.elements[0].secure = true;
    let mut rec = Recorder::new("enter password");
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(1),
            text: "x".into(),
            submit: false,
        },
        Some(1),
        &s,
    );
    assert!(rec.finish(true, 1).is_none());
}

#[test]
fn sensitive_profile_values_are_handed_back() {
    let t = thread();
    let mut rec = Recorder::new("send my phone number to mom");
    rec.set_sensitive_values(vec!["555-0100".into()]);
    rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &t);
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(2),
            text: " 555-0100 ".into(),
            submit: false,
        },
        Some(2),
        &t,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
    assert!(!serde_json::to_string(&flow).unwrap().contains("555-0100"));
}

#[test]
fn non_recordable_sessions() {
    let i = inbox();
    let cases: Vec<Action> = vec![
        Action::AskUser {
            question: "which Mom?".into(),
        },
        Action::CallTool {
            name: "send_sms".into(),
            args: json!({}),
        },
        Action::TapPoint { x: 0.5, y: 0.5 },
    ];
    for bad in cases {
        let mut rec = Recorder::new("text mom hi");
        rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &i);
        rec_step(&mut rec, bad.clone(), None, &i);
        rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &i);
        assert!(rec.non_recordable_reason().is_some(), "{bad:?}");
        assert!(rec.finish(true, 1).is_none(), "{bad:?}");
    }
}

#[test]
fn unresolvable_or_mismatched_element_is_non_recordable() {
    let i = inbox();
    let mut rec = Recorder::new("x y");
    rec_step(&mut rec, Action::Tap { element: 9 }, None, &i);
    assert!(rec.finish(true, 1).is_none());
    let mut rec = Recorder::new("x y");
    rec.record(RecordedStep {
        action: Action::Tap { element: 2 },
        element: i.get(3),
        screen: &i,
    });
    assert!(rec.finish(true, 1).is_none());
}

#[test]
fn failed_empty_or_wait_only_sessions_yield_nothing() {
    let i = inbox();
    let mut rec = Recorder::new("text mom hi");
    rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &i);
    assert!(rec.finish(false, 1).is_none());
    assert!(Recorder::new("text mom hi").finish(true, 1).is_none());
    let mut rec = Recorder::new("wait");
    rec_step(&mut rec, Action::Wait { ms: 100 }, None, &i);
    rec_step(
        &mut rec,
        Action::Done {
            summary: "ok".into(),
        },
        None,
        &i,
    );
    assert!(rec.finish(true, 1).is_none());
    // Filler-only task text has no intent.
    let mut rec = Recorder::new("please");
    rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &i);
    assert!(rec.finish(true, 1).is_none());
}

#[test]
fn look_and_terminal_actions_are_ignored() {
    let i = inbox();
    let mut rec = Recorder::new("open mom");
    rec_step(&mut rec, Action::Look, None, &i);
    rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &i);
    rec_step(
        &mut rec,
        Action::Done {
            summary: "done".into(),
        },
        None,
        &i,
    );
    assert_eq!(rec.finish(true, 7).unwrap().steps.len(), 1);
}

#[test]
fn type_without_element_is_pinned_to_the_focused_field() {
    let t = thread();
    let mut rec = Recorder::new("say hello");
    rec_step(
        &mut rec,
        Action::Type {
            element: None,
            text: "hello".into(),
            submit: true,
        },
        None,
        &t,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert_eq!(flow.steps[0].fingerprint, Some(201));
    assert_eq!(flow.intent_key, "say {1}");
    let rp = Replayer::new(flow, Bindings::from([(1, "hello".to_owned())]));
    // Even if indices differ, the focused field's current index is used. (What is new says
    // nothing: "say hello" names no chat, so the page has to say what it said.)
    let mut shifted = thread();
    shifted.elements.insert(0, el(9, Role::Image, "", 1));
    for (n, e) in shifted.elements.iter_mut().enumerate() {
        e.index = n as u32 + 1;
    }
    assert_eq!(
        rp.next(&shifted),
        Next::Action(Action::Type {
            element: Some(3),
            text: "hello".into(),
            submit: true
        })
    );
}

#[test]
fn replay_of_type_without_focus_diverges() {
    let mut rec = Recorder::new("say hello");
    let s = screen("a", vec![el(1, Role::StaticText, "Hello", 1)]);
    rec_step(
        &mut rec,
        Action::Type {
            element: None,
            text: "hello".into(),
            submit: false,
        },
        None,
        &s,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(flow.steps[0].fingerprint.is_none());
    let rp = Replayer::new(flow, Bindings::from([(1, "hello".to_owned())]));
    assert!(matches!(
        rp.next(&s),
        Next::Diverged {
            reason: Divergence::NoFocusedField
        }
    ));
}

#[test]
fn unbound_slot_diverges() {
    let flow = record_text_flow("text mom running late", "running late").unwrap();
    assert_eq!(flow.intent_key, "text mom {1}");
    let mut rp = Replayer::new(flow, Bindings::new());
    rp.advance();
    rp.advance();
    assert!(matches!(
        rp.next(&thread()),
        Next::Diverged {
            reason: Divergence::UnboundSlot { slot: 1 }
        }
    ));
}

#[test]
fn flow_json_roundtrip_and_ids_are_stable() {
    let flow = record_text_flow("text mom running late", "running late").unwrap();
    let back: Flow = serde_json::from_str(&serde_json::to_string(&flow).unwrap()).unwrap();
    assert_eq!(back, flow);
    assert_eq!(flow_id("a", "b"), flow_id("a", "b"));
    assert_ne!(flow_id("a", "b"), flow_id("b", "a"));
    assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
    assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    assert_eq!(flow_id("x", "y").len(), 16);
}

#[test]
fn typing_after_tapping_a_secure_field_without_focus_is_never_stored() {
    let mut login = screen(
        "com.example.acme",
        vec![
            el(1, Role::TextField, "Email", 11),
            el(2, Role::SecureTextField, "Password", 12),
            el(3, Role::StaticText, "Acme", 14),
        ],
    );
    login.elements[1].secure = true;
    let mut rec = Recorder::new("log in");
    rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &login);
    rec_step(
        &mut rec,
        Action::Type {
            element: None,
            text: "hunter2".into(),
            submit: true,
        },
        None,
        &login,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
    let mut m = MemoryStore::new();
    m.flows.upsert(flow);
    assert!(!m.to_json().unwrap().contains("hunter2"));

    // Even without a preceding tap: secure field on screen and nothing focused.
    let mut rec = Recorder::new("log in");
    rec_step(&mut rec, Action::Tap { element: 1 }, Some(1), &login);
    rec_step(
        &mut rec,
        Action::Type {
            element: None,
            text: "hunter3".into(),
            submit: true,
        },
        None,
        &login,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(!serde_json::to_string(&flow).unwrap().contains("hunter3"));
}

#[test]
fn sensitive_values_match_by_normalised_containment() {
    let t = thread();
    let mut rec = Recorder::new("pay");
    rec.set_sensitive_values(vec!["4111111111111111".into()]);
    rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &t);
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(2),
            text: "4111 1111-1111 1111".into(),
            submit: false,
        },
        Some(2),
        &t,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
    assert!(!serde_json::to_string(&flow).unwrap().contains("4111"));
}

#[test]
fn profile_placeholders_are_stored_as_profile_slots() {
    for (typed, key) in [
        ("{{profile.phone}}", "phone"),
        (" {{ Profile.E-mail }} ", "E-mail"),
    ] {
        let t = thread();
        let mut rec = Recorder::new("send my phone number to mom");
        // The value is registered as sensitive; the placeholder never needs to be.
        rec.set_sensitive_values(vec!["555-0100".into()]);
        rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &t);
        rec_step(
            &mut rec,
            Action::Type {
                element: Some(2),
                text: typed.into(),
                submit: true,
            },
            Some(2),
            &t,
        );
        let flow = rec.finish(true, 1).unwrap();
        assert_eq!(
            flow.steps[1].action,
            FlowAction::Type {
                text: FlowText::Profile { key: key.into() },
                submit: true
            },
            "{typed}"
        );
        let json = serde_json::to_string(&flow).unwrap();
        assert!(!json.contains("555-0100"));
        // Replay hands the placeholder (never a value) to the agent.
        let mut rp = Replayer::new(flow, Bindings::new());
        rp.advance();
        match rp.next(&t) {
            Next::Action(Action::Type { text, submit, .. }) => {
                assert_eq!(text, profile_placeholder(key));
                assert!(submit);
            }
            other => panic!("{other:?}"),
        }
    }
    // Text around a placeholder is not a profile slot; it is kept literally (placeholder
    // included, value excluded).
    assert_eq!(placeholder_key("Call me at {{profile.phone}}"), None);
    assert_eq!(placeholder_key("{{profile.}}"), None);
    assert_eq!(placeholder_key("{{profile.a}}{{profile.b}}"), None);
    assert_eq!(placeholder_key("{{other.phone}}"), None);
    // Typing the raw sensitive value is still handed back.
    let t = thread();
    let mut rec = Recorder::new("send my phone number to mom");
    rec.set_sensitive_values(vec!["555-0100".into()]);
    rec_step(&mut rec, Action::Tap { element: 3 }, Some(3), &t);
    rec_step(
        &mut rec,
        Action::Type {
            element: Some(2),
            text: "my number is 555-0100".into(),
            submit: false,
        },
        Some(2),
        &t,
    );
    let flow = rec.finish(true, 1).unwrap();
    assert!(matches!(flow.steps[1].action, FlowAction::HandBack { .. }));
}

/// Recovery: names and links come from pages, which can make them as long as they like. The
/// whole memory is read before every task and written after it, so one page could have made
/// every later start slow, for good.
#[test]
fn a_session_with_more_text_than_a_flow_may_hold_is_not_learned() {
    let long = |n: usize| "Buy now ".repeat(n / 8);
    // Every step leads to another page: 64 times the same one would be a counter, which is not
    // learned any more. (Before, this test pressed "Buy now" 64 times on one page.)
    let page = |i: usize, name: &str| {
        let row = format!("The usual, {name}");
        let elements = vec![
            el(1, Role::Cell, &row, 11),
            el(2, Role::Link, &format!("Part {i}"), 1_000 + i as u64),
            el(3, Role::StaticText, &format!("Page {i}"), 2_000 + i as u64),
        ];
        screen("com.example.shop", elements)
    };
    let record = |steps: &[(Action, Option<u32>, &str)]| {
        let mut rec = Recorder::new("open the usual");
        for (i, (action, element, name)) in steps.iter().enumerate() {
            rec_step(&mut rec, action.clone(), *element, &page(i, name));
        }
        rec
    };
    let tap = Action::Tap { element: 1 };
    let open = |n: usize| Action::OpenUrl {
        url: format!("https://example.com/?q={}", "a".repeat(n)),
    };

    // The names real apps give their rows are learned as before, also in a long flow.
    let row = long(200);
    let steps = vec![(tap.clone(), Some(1), row.as_str()); 40];
    let flow = record(&steps).finish(true, 1).unwrap();
    assert_eq!(flow.steps.len(), 40);
    let huge = long(5_000_000);
    for steps in [
        vec![(tap.clone(), Some(1), huge.as_str())],
        vec![
            (open(5_000_000), None, "Buy"),
            (tap.clone(), Some(1), "Buy"),
        ],
        // Each is fine by itself.
        vec![(open(1_000), None, "Buy"); 20],
    ] {
        let rec = record(&steps);
        assert!(rec.non_recordable_reason().is_some());
        assert_eq!(rec.finish(true, 1), None);
    }
    // The task's own words count too.
    let mut rec = Recorder::new(long(MAX_FLOW_TEXT + 100));
    rec_step(&mut rec, tap, Some(1), &page(0, "Buy"));
    assert_eq!(rec.finish(true, 1), None);
}

/// Of a page with thousands of switches a step keeps no more than of one with three, and it
/// still knows when one of them is another way.
#[test]
fn what_is_kept_of_a_page_does_not_grow_with_the_page() {
    let page = |switches: u32, last: &str| {
        let mut elements = vec![el(1, Role::Button, "Good night", 1)];
        elements.extend((2..switches + 2).map(|i| {
            let mut e = el(i, Role::Switch, &format!("Lamp {i}"), u64::from(i) + 100);
            e.value = Some("0".to_owned());
            e
        }));
        if let Some(e) = elements.last_mut() {
            e.value = Some(last.to_owned());
        }
        screen("com.example.home", elements)
    };
    let learned = |switches: u32| {
        let mut rec = Recorder::new("make it dark");
        let rows = vec![el(1, Role::Tab, "Scenes", 7), el(2, Role::Tab, "Rooms", 8)];
        let home = screen("com.example.home", rows);
        rec_step(&mut rec, Action::Tap { element: 1 }, Some(1), &home);
        let scenes = page(switches, "0");
        rec_step(&mut rec, Action::Tap { element: 1 }, Some(1), &scenes);
        rec.finish(true, 1).unwrap()
    };
    let (small, large) = (learned(3), learned(5_000));
    let len = |f: &Flow| serde_json::to_string(f).unwrap().len();
    assert_eq!(small.steps.len(), 2);
    assert_eq!(large.steps.len(), 2);
    assert!(
        len(&large) < len(&small) + 50,
        "{} and {} bytes",
        len(&small),
        len(&large)
    );

    let mut replay = Replayer::new(large, Bindings::new());
    replay.advance();
    let next = |last: &str| replay.next(&page(5_000, last));
    assert!(matches!(next("0"), Next::Action(_)));
    assert_eq!(
        next("1"),
        Next::Diverged {
            reason: Divergence::StateChanged
        }
    );
}

/// Jarvis types nothing into a password or code field. When what was meant for one stands in
/// the request, the request holds a secret, whatever its words are: no routine keeps it.
#[test]
fn a_request_whose_words_were_meant_for_a_secret_field_is_private() {
    let go = |meant: &str| {
        let mut rec = Recorder::new("text mom with swordfish");
        rec_step(&mut rec, Action::Tap { element: 2 }, Some(2), &inbox());
        rec.meant_for_a_secret_field(meant);
        rec.meant_for_a_secret_field("something else");
        (rec.is_private(), rec.finish(true, 1).is_some())
    };
    assert_eq!(go("swordfish"), (true, false));
    // Made up by the model, or nothing at all.
    for meant in ["hunter2", ""] {
        assert_eq!(go(meant), (false, true), "{meant:?}");
    }
}
