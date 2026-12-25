//! Learned routines at the level of the memory: what is kept of a run, what of an old store,
//! which request finds a routine, and how one goes. The same rules end to end, on a phone:
//! `jarvis-agent/tests/routines.rs`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::*;
use jarvis_proto::{Action, CompactScreen, Role, SkillContext};

const TASK: &str = "text mom running late";

fn taught() -> Flow {
    record_text_flow(TASK, "running late").unwrap()
}

/// `thread()` after Send: the message stands there, and what else `extra` says.
fn sent(message: &str, extra: &[&str]) -> CompactScreen {
    let mut s = thread();
    for (n, text) in std::iter::once(&message).chain(extra).enumerate() {
        let index = 5 + n as u32;
        let mut e = el(index, Role::StaticText, text, 300 + u64::from(index));
        e.frame.y = 400.0 + 30.0 * n as f64;
        s.elements.push(e);
    }
    s
}

/// The flow of a run in Mom's thread that typed `message`, sent it and ended on `end`.
fn sent_flow(message: &str, end: &CompactScreen) -> Flow {
    let t = thread();
    let mut rec = Recorder::new(format!("text mom {message}"));
    rec.record(RecordedStep {
        action: Action::Type {
            element: Some(2),
            text: message.into(),
            submit: false,
        },
        element: t.get(2),
        screen: &t,
    });
    rec.record(RecordedStep {
        action: Action::Tap { element: 3 },
        element: t.get(3),
        screen: &t,
    });
    rec.ended_on(&Look::plain(end), "Sent");
    rec.finish(true, 1).unwrap()
}

/// What a replay of `flow` with `message` says on `end`, its steps done.
fn at_the_end(flow: &Flow, message: &str, end: &CompactScreen) -> Next {
    let mut r = Replayer::new(flow.clone(), Bindings::from([(1, message.to_owned())]));
    r.done_on(&Look::plain(&thread()));
    r.done_on(&Look::plain(&thread()));
    r.next(end)
}

const LOOKS_DIFFERENT: Next = Next::Diverged {
    reason: Divergence::EndChanged,
};

// ---- the end ------------------------------------------------------------------------------------

/// "Done" at the end of the first run and at another end of the same kind, with this
/// message in place of that one; not when the page says something it did not say then.
#[test]
fn an_end_follows_the_message_and_nothing_else() {
    let flow = sent_flow("running late", &sent("running late", &["Today 9:41"]));
    assert_eq!(
        at_the_end(&flow, "on my way", &sent("on my way", &["Today 18:05"])),
        Next::Complete
    );
    for (message, extra) in [
        ("on my way", &["Not delivered"][..]),
        ("on my way", &["Today 18:05", "No connection"]),
        ("running late", &[]),
    ] {
        assert_eq!(
            at_the_end(&flow, "on my way", &sent(message, extra)),
            LOOKS_DIFFERENT,
            "{message}, {extra:?}"
        );
    }
    // A button that was not there: a question, another page.
    let mut asks = sent("on my way", &[]);
    asks.elements.push(el(9, Role::Button, "Try again", 900));
    assert_eq!(at_the_end(&flow, "on my way", &asks), LOOKS_DIFFERENT);
}

/// The same message stood in the chat already when the routine was learned ("running late"
/// from yesterday): another one is typed and sent all the same, and its own text in the chat
/// is what was wanted, not news.
#[test]
fn a_message_sent_before_does_not_bind_the_next_one() {
    let before = sent("running late", &[]);
    let mut end = sent("running late", &["running late"]);
    end.elements.last_mut().unwrap().frame.y = 430.0;
    let mut filled = before.clone();
    filled.elements[1].value = Some("running late".into());
    let mut rec = Recorder::new("text mom running late");
    for (action, target, on) in [
        (
            Action::Type {
                element: Some(2),
                text: "running late".into(),
                submit: false,
            },
            2,
            &before,
        ),
        (Action::Tap { element: 3 }, 3, &filled),
    ] {
        rec.record(RecordedStep {
            action,
            element: on.get(target),
            screen: on,
        });
    }
    rec.ended_on(&Look::plain(&end), "Sent");
    let flow = rec.finish(true, 1).unwrap();
    let mut r = Replayer::new(flow, Bindings::from([(1, "on my way".to_owned())]));
    let empty = thread();
    assert!(matches!(r.next(&empty), Next::Action(Action::Type { .. })));
    r.done_on(&Look::plain(&empty));
    // Typed, but it cannot be seen: not sent.
    assert!(matches!(r.next(&empty), Next::Diverged { .. }));
    let mut typed = empty.clone();
    typed.elements[1].value = Some("on my way".into());
    assert!(matches!(r.next(&typed), Next::Action(Action::Tap { .. })));
    // Something else in the field is not what is to be sent.
    let mut other = typed.clone();
    other.elements[1].value = Some("half a thought on my way".into());
    assert_eq!(
        r.next(&other),
        Next::Diverged {
            reason: Divergence::StateChanged
        }
    );
    r.done_on(&Look::plain(&typed));
    assert_eq!(r.next(&sent("on my way", &[])), Next::Complete);
}

/// The model said that another end was right too: from then on both are, until something
/// third appears.
#[test]
fn both_ends_that_were_right_are_known() {
    let plain = sent_flow("running late", &sent("running late", &[]));
    let delivered = sent_flow("on my way", &sent("on my way", &["Delivered"]));
    let end = |extra| at_the_end(&plain, "hi", &sent("hi", extra));
    assert_eq!(end(&[]), Next::Complete);
    assert_eq!(end(&["Delivered"]), LOOKS_DIFFERENT);
    let mut store = FlowStore::new();
    store.upsert(plain.clone());
    let id = store.flows()[0].id.clone();
    store.replace(&id, delivered);
    assert_eq!(store.len(), 1);
    let both = store.flows()[0].clone();
    let end = |extra| at_the_end(&both, "hi", &sent("hi", extra));
    assert_eq!(end(&[]), Next::Complete);
    assert_eq!(end(&["Delivered"]), Next::Complete);
    assert_eq!(end(&["Not delivered"]), LOOKS_DIFFERENT);
}

/// A recording whose end nobody saw goes its way and leaves the end to the model.
#[test]
fn an_unknown_end_is_looked_at() {
    let mut flow = sent_flow("running late", &sent("running late", &[]));
    flow.end = None;
    assert_eq!(
        at_the_end(&flow, "hi", &sent("hi", &[])),
        Next::Diverged {
            reason: Divergence::EndUnknown
        }
    );
    assert!(Divergence::EndUnknown.is_planned() && !Divergence::EndChanged.is_planned());
}

// ---- which request finds a routine ----------------------------------------------------------------

/// A value with a day, a number, a second request or a place in it is the model's until it
/// has once been typed as it stands; then the routine takes such values too.
#[test]
fn a_routine_learns_which_values_it_takes() {
    let mut store = FlowStore::new();
    store.upsert(taught());
    for (message, found) in [
        ("on my way", true),
        ("I am stuck in traffic!", true),
        ("bring 2 eggs", false),
        ("be there at 7:30", false),
        ("hugs and kisses", false),
        ("see you in Berlin", false),
        // A day is a time, and one of those was typed above.
        ("see you tomorrow", true),
    ] {
        let task = format!("text mom {message}");
        assert_eq!(store.find(&task).is_some(), found, "{task}");
        // The model typed the whole message: the same steps, the same routine.
        store.upsert(record_text_flow(&task, message).unwrap());
        assert_eq!(store.len(), 1, "{task}");
        assert!(store.find(&task).is_some(), "{task}");
    }
    assert!(store
        .find("text mom be home by 8, with bread and butter")
        .is_some());

    // A second request behind the message is never taken for a part of it, however often the
    // model typed one like it.
    for message in ["hi and call dad", "home by 8. Turn on the light"] {
        let task = format!("text mom {message}");
        store.upsert(record_text_flow(&task, message).unwrap());
        assert!(store.find(&task).is_none(), "{task}");
    }
}

/// A message typed whole teaches what a message may hold, also when the way to where it was
/// typed was another one; one that was taken apart teaches these very words only.
#[test]
fn a_kept_routine_takes_every_value_that_was_typed_whole() {
    let mut store = FlowStore::new();
    store.upsert(taught());
    let mut other = record_text_flow("text mom see you at 9", "see you at 9").unwrap();
    other.steps.insert(1, other.steps[1].clone());
    assert_eq!(store.upsert(other), UpsertOutcome::Kept);
    assert_eq!(store.flows()[0].steps.len(), taught().steps.len());
    assert!(store.find("text mom see you at 9").is_some());
    assert!(store.find("text mom hi and call dad").is_none());

    // "dinner" as the title, "at 9" as the time: not one text for one field.
    let t = thread();
    let mut rec = Recorder::new("text mom dinner at 9");
    for text in ["dinner", "at 9"] {
        rec.record(RecordedStep {
            action: Action::Type {
                element: Some(2),
                text: text.into(),
                submit: true,
            },
            element: t.get(2),
            screen: &t,
        });
    }
    assert_eq!(
        rec.finish(true, 1).unwrap().intent_key,
        "text mom dinner at 9"
    );
}

/// Under a skill the instructions and the values decide too.
#[test]
fn a_routine_belongs_to_the_skill_it_was_learned_under() {
    let skill = |instructions: &str, drink: &str| SkillContext {
        id: "coffee".into(),
        name: "Coffee".into(),
        instructions: instructions.into(),
        apps: vec![],
        confine_to_apps: false,
        tools: vec![],
        args: [("drink".to_owned(), drink.to_owned())].into(),
        from_file: false,
        not_owners_words: false,
    };
    let request = |i: &str, d: &str| Request::new("open mom's chat").under_skill(&skill(i, d));
    let i = inbox();
    let mut rec = Recorder::new(request("Be quick.", "tea"));
    rec.record(RecordedStep {
        action: Action::Tap { element: 2 },
        element: i.get(2),
        screen: &i,
    });
    let mut store = FlowStore::new();
    store.upsert(rec.finish(true, 1).unwrap());
    assert!(store.find_for(&request("Be quick.", "tea")).is_some());
    for other in [
        request("Be slow.", "tea"),
        request("Be quick.", "coffee"),
        Request::new("open mom's chat"),
    ] {
        assert_eq!(store.find_for(&other), None, "{other:?}");
    }
}

/// A request that holds something private neither teaches a routine nor finds one.
#[test]
fn a_private_request_stays_out() {
    let mut store = FlowStore::new();
    store.upsert(taught());
    for message in [
        "the password is swordfish",
        "my pin is 4711",
        "use card 4111 1111 1111 1111",
    ] {
        let task = format!("text mom {message}");
        assert_eq!(store.find(&task), None, "{task}");
        assert_eq!(record_text_flow(&task, message), None, "{task}");
    }
}

// ---- how a routine goes ----------------------------------------------------------------------------

#[test]
fn the_owner_removes_one_routine_or_all() {
    let mut store = FlowStore::new();
    for t in ["task one", "task two", "task three"] {
        store.upsert(record_tap_flow(t).unwrap());
    }
    let id = store.find("task two").unwrap().0.id;
    assert!(store.remove(&id));
    assert!(!store.remove(&id), "it is gone already");
    assert_eq!(store.find("task two"), None);
    assert!(store.find("task one").is_some() && store.find("task three").is_some());
    assert_eq!(store.clear(), 2);
    assert!(store.is_empty());
    assert_eq!(store.clear(), 0);
}

/// However often a routine worked before: three times in a row it did not fit, and it is not
/// tried again. One success in between, and the count starts anew.
#[test]
fn a_routine_that_stopped_fitting_is_retired() {
    let mut store = FlowStore::new();
    store.upsert(taught());
    let id = store.flows()[0].id.clone();
    for _ in 0..20 {
        store.record_result(&id, true, 1);
    }
    for ok in [false, false, true, false, false] {
        assert_eq!(store.record_result(&id, ok, 1), Some(false));
    }
    assert_eq!(store.record_result(&id, false, 1), Some(true));
    assert_eq!(store.find(TASK), None);
    // The next run that works teaches it again.
    store.upsert(taught());
    assert!(store.find(TASK).is_some());
}

/// Stamps order the uses of all runs, whatever each run's own clock says.
#[test]
fn a_stamp_is_later_than_all_before() {
    let mut store = FlowStore::new();
    assert_eq!(store.next_stamp(), 1);
    let mut old = taught();
    old.last_used_ms = 40_000;
    store.upsert(old);
    assert_eq!(store.next_stamp(), 40_001);
}

// ---- what is kept, and what of an old store ---------------------------------------------------------

/// Nothing a screen said is in a stored routine: no label, no title, no message. What may
/// stand there of a button's name is the owner's own words and those of every app ("Send").
#[test]
fn a_stored_routine_holds_no_text_of_a_screen() {
    let flow = sent_flow(
        "running late",
        &sent("running late", &["Test result: positive"]),
    );
    let json = serde_json::to_string(&flow).unwrap();
    for text in ["running late", "iMessage", "Mom", "Test result", "positive"] {
        assert!(!json.contains(text), "{text}: {json}");
    }
    assert!(json.contains("text mom {1}"), "only the owner's own words");
    assert_eq!(describe::words_of(&flow), "text mom \u{2026}");
    assert_eq!(
        describe::steps_of(&flow, &|_| None),
        [
            "Type what you said at \u{201C}\u{2026}\u{201D} (in com.apple.MobileSMS)",
            "Tap \u{201C}Send\u{201D}"
        ]
    );
}

/// What the owner reads of a step's control are words its name holds, and a replay presses
/// only a control whose name holds them.
#[test]
fn a_step_says_the_owners_words_of_its_control() {
    let called = |task: &str, label: &str| {
        let row = screen(MSG, vec![el(1, Role::Cell, label, 7)]);
        let chat = thread();
        let mut rec = Recorder::new(task);
        rec.record(RecordedStep {
            action: Action::Tap { element: 1 },
            element: row.get(1),
            screen: &row,
        });
        rec.ended_on(&Look::plain(&chat), "Open");
        rec.finish(true, 1).unwrap().steps[0].called.clone()
    };
    for (task, label, want) in [
        (
            "open Sam's chat",
            "Sam Carter, Dinner?, 9:41",
            "Sam \u{2026}",
        ),
        ("open the chat with Mom", "Mom", "Mom"),
        ("open my Wi-Fi settings", "Wi-Fi", "Wi-Fi"),
        ("open the shop", "Add to basket", "Add to basket"),
        (
            "open the note called Tax 2025",
            "Tax 2025, 3 March",
            "Tax 2025 \u{2026}",
        ),
        ("open the message about tests", "Dr. Weber: positive", ""),
    ] {
        assert_eq!(called(task, label), want, "{task} / {label}");
    }

    // A file may claim another name than the control has: that one is not pressed.
    let mut flow = sent_flow("running late", &sent("running late", &[]));
    flow.steps[1].called = "Cancel".into();
    let mut r = Replayer::new(flow, Bindings::from([(1, "running late".to_owned())]));
    r.done_on(&Look::plain(&thread()));
    assert_eq!(
        r.next(&thread()),
        Next::Diverged {
            reason: Divergence::ControlMissing
        }
    );
}

/// A store as an older version wrote it: labels of screens, the website a step was done on, a
/// typed code, a password in the request, a reply the model wrote, a value the owner marked as
/// sensitive.
#[test]
fn an_old_store_is_cleaned_when_it_is_loaded() {
    let step = |action: serde_json::Value| {
        serde_json::json!({
            "fingerprint": 7, "role": "text_field", "label": "Dr. Weber, Your test result",
            "app_bundle_id": "com.example.a", "action": action, "screen_hash_before": 1,
            "place": "site:com.example.a clinic.example"
        })
    };
    let open = step(serde_json::json!({"type": "open_app", "app": "com.example.a"}));
    let typed = |text: &str| {
        step(
            serde_json::json!({"type": "type", "text": {"type": "literal", "text": text},
            "submit": false}),
        )
    };
    let tap = step(serde_json::json!({"type": "tap"}));
    let flow = |key: &str, steps: Vec<serde_json::Value>| {
        serde_json::json!({"id": "x", "app_bundle_id": "com.example.a", "intent_key": key,
            "steps": steps, "successes": 3, "failures": 0, "last_used_ms": 9, "retired": false})
    };
    let store = serde_json::json!({
        "schema_version": 1,
        "profile": {"fields": {"door": {"value": "88-17-23-A", "sensitive": true}}},
        "flows": {"flows": [
            flow("finish signing in to shop", vec![open.clone(), typed("482913"), tap.clone()]),
            flow("connect to cafenet password is hunter22", vec![open.clone(), typed("hunter22")]),
            flow("connect to cafenet password is swordfish", vec![open.clone(), tap.clone()]),
            flow("add card 4111 1111 1111 1111 to shop", vec![open.clone(), tap.clone()]),
            flow("reply to anna", vec![open.clone(), typed("Yes, see you then"), tap.clone()]),
            flow("tell bob 88 17 23 a", vec![open.clone(), tap.clone()]),
            flow("write 88172 on the list", vec![open.clone(), typed("88172"), tap.clone()]),
            flow("search shop", vec![typed("4711"), tap.clone()]),
            flow("add oat milk", vec![open, typed("oat milk"), tap]),
        ]}
    });
    let loaded = MemoryStore::from_json(&store.to_string()).unwrap();
    let mut keys: Vec<&str> = loaded
        .flows
        .flows()
        .iter()
        .map(|f| f.intent_key.as_str())
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "add oat milk",
            "finish signing in to shop",
            "reply to anna",
            "write 88172 on the list"
        ]
    );
    let json = serde_json::to_string(&loaded.flows).unwrap();
    for gone in [
        "482913",
        "hunter22",
        "swordfish",
        "4111",
        "see you then",
        "88 17 23",
        "4711",
        "Weber",
        "label",
        "clinic.example",
    ] {
        assert!(!json.contains(gone), "{gone}: {json}");
    }
    // The way to where the text was typed is still known.
    let (reply, _) = loaded.flows.find("reply to Anna").unwrap();
    assert!(matches!(
        reply.steps.as_slice(),
        [
            FlowStep {
                action: FlowAction::OpenApp { .. },
                ..
            },
            FlowStep {
                action: FlowAction::HandBack { .. },
                ..
            }
        ]
    ));
    // Cleaned once is clean.
    let again = MemoryStore::from_json(&loaded.to_json().unwrap()).unwrap();
    assert_eq!(again, loaded);
}

/// Of an old label the owner's own words stay, so that their list of routines still says
/// what an old one presses.
#[test]
fn an_old_label_leaves_the_owners_words() {
    let store = serde_json::json!({"flows": {"flows": [{
        "id": "x", "app_bundle_id": "com.apple.MobileSMS", "intent_key": "tell sam {1}",
        "steps": [
            {"label": "Sam Carter, See you!", "app_bundle_id": "com.apple.MobileSMS",
             "action": {"type": "tap"}, "role": "cell"},
            {"label": "Your card ends in 88", "app_bundle_id": "com.apple.MobileSMS",
             "action": {"type": "tap"}, "role": "button"},
            {"label": "Send", "app_bundle_id": "com.apple.MobileSMS",
             "action": {"type": "tap"}, "role": "button"}
        ]
    }]}});
    let loaded = MemoryStore::from_json(&store.to_string()).unwrap();
    assert_eq!(
        describe::steps_of(&loaded.flows.flows()[0], &|_| None),
        [
            "Tap \u{201C}Sam \u{2026}\u{201D} (in com.apple.MobileSMS)",
            "Tap a button whose name is not kept",
            "Tap \u{201C}Send\u{201D}",
            "Let the model look whether it is done",
        ]
    );
}

/// A step from before Jarvis kept what tells whether it still fits opens its app and hands
/// over; the next run that works takes its place.
#[test]
fn an_old_routine_is_not_replayed_on_a_screen_but_replaced() {
    let mut old = taught();
    for step in &mut old.steps {
        step.seen = None;
    }
    old.end = None;
    let mut r = Replayer::new(old.clone(), Bindings::from([(1, "hi".to_owned())]));
    assert!(matches!(
        r.next(&home()),
        Next::Action(Action::OpenApp { .. })
    ));
    r.done_on(&Look::plain(&home()));
    assert_eq!(
        r.next(&inbox()),
        Next::Diverged {
            reason: Divergence::NotKept
        }
    );
    let mut store = FlowStore::new();
    store.upsert(old);
    let mut longer = taught();
    longer.steps.insert(1, longer.steps[1].clone());
    assert_eq!(store.upsert(longer), UpsertOutcome::Replaced);
    assert_eq!(store.flows()[0].steps.len(), 5);
}
