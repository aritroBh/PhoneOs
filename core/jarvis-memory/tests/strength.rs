//! Lines of the memory that no test noticed when they were broken (docs/TEST-STRENGTH.md):
//! what is never stored, which learned flow runs again, and where a slot begins and ends.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::flow::{screen_signature, MAX_STEPS};
use jarvis_memory::intent::{find_span, is_slotted, slotted_key, MAX_SLOTS};
use jarvis_memory::*;
use jarvis_proto::{Action, CompactScreen, Direction, OutcomeStatus, Role};

/// Taps "Mom" and types each text into the message field.
fn typed_in_order(rec: &mut Recorder, texts: &[&str]) {
    let (i, t) = (inbox(), thread());
    rec.record(RecordedStep {
        action: Action::Tap { element: 2 },
        element: i.get(2),
        screen: &i,
    });
    for text in texts {
        rec.record(RecordedStep {
            action: Action::Type {
                element: Some(2),
                text: (*text).to_owned(),
                submit: false,
            },
            element: t.get(2),
            screen: &t,
        });
    }
}

fn learned(task: &str, texts: &[&str]) -> Flow {
    let mut rec = Recorder::new(task);
    typed_in_order(&mut rec, texts);
    rec.finish(true, 1).unwrap()
}

/// What each typing step of a flow types.
fn typings(flow: &Flow) -> Vec<String> {
    flow.steps
        .iter()
        .filter_map(|s| match &s.action {
            FlowAction::Type { text, .. } => Some(match text {
                FlowText::Literal { text } => format!("\"{text}\""),
                FlowText::Slot { slot } => format!("{{{slot}}}"),
                FlowText::Profile { key } => format!("profile {key}"),
            }),
            FlowAction::HandBack { reason } => Some(format!("handed back: {reason}")),
            _ => None,
        })
        .collect()
}

// ---- what is never stored ---------------------------------------------------------------------

/// The owner marked two values as sensitive: a door code and a passport number. Typing the
/// code, or a long part of the passport number, is never stored. When the request holds the
/// value, nothing at all is learned (its words would be the flow's key); when the model had
/// it from elsewhere, the flow ends there. Other text of the request is stored as usual, a
/// longer number that only contains the short code too.
///
/// Before: the harmless texts were typed without being in the request, and stored as they
/// were; such a text is written anew now, so the request holds them here.
#[test]
fn a_sensitive_value_is_never_stored_whether_it_is_short_or_typed_in_part() {
    let flow = |task: &str, typed: &str| {
        let mut rec = Recorder::new(task);
        rec.set_sensitive_values(vec!["4821".into(), "X1234567".into()]);
        typed_in_order(&mut rec, &[typed]);
        rec.finish(true, 1)
    };
    for (typed, sensitive) in [
        ("4821", true),
        ("48-21", true),
        ("X1234567", true),
        ("my passport is x1234567.", true),
        ("123456", true),
        ("12345", false),
        ("48219", false),
        ("on my way", false),
    ] {
        let held = flow(&format!("answer mom {typed}"), typed);
        assert_eq!(
            held.map(|f| typings(&f)),
            (!sensitive).then(|| vec!["{1}".to_owned()]),
            "{typed:?}"
        );
        let foreign = flow("answer mom", typed).unwrap();
        let why = if sensitive {
            "handed back: sensitive value"
        } else {
            "handed back: this text is written anew each time"
        };
        assert_eq!(typings(&foreign), [why], "{typed:?}");
    }
}

/// What makes a session impossible to learn is told, and nothing is while it can be.
#[test]
fn a_session_says_why_it_cannot_be_learned() {
    let i = inbox();
    let mut rec = Recorder::new("text mom hi");
    typed_in_order(&mut rec, &["hi"]);
    assert_eq!(rec.non_recordable_reason(), None);
    rec.record(RecordedStep {
        action: Action::TapPoint { x: 0.5, y: 0.5 },
        element: None,
        screen: &i,
    });
    assert_eq!(rec.non_recordable_reason(), Some("coordinate tap"));
}

/// The longest flow that is kept has 64 steps. (Scrolls: a text that is not in the request,
/// as this test typed before, ends a flow.)
#[test]
fn a_flow_of_the_most_steps_is_learned_and_a_longer_one_is_not() {
    let i = inbox();
    for (steps, kept) in [(MAX_STEPS, true), (MAX_STEPS + 1, false)] {
        let mut rec = Recorder::new("scroll down to the end");
        for _ in 0..steps {
            rec.record(RecordedStep {
                action: Action::Scroll {
                    direction: Direction::Down,
                    element: None,
                },
                element: None,
                screen: &i,
            });
        }
        assert_eq!(rec.finish(true, 1).is_some(), kept, "{steps}");
    }
}

/// A step remembers the look of the screen it was made on.
#[test]
fn screens_with_other_controls_have_other_signatures() {
    let flow = learned("text mom hi", &["hi"]);
    assert_eq!(flow.steps[0].screen_hash_before, screen_signature(&inbox()));
    assert_eq!(
        flow.steps[1].screen_hash_before,
        screen_signature(&thread())
    );
    assert_ne!(screen_signature(&inbox()), screen_signature(&thread()));
}

// ---- which flow runs again ------------------------------------------------------------------------

/// A flow that failed too often is not run again, also when it is found by its slot ("text
/// mom …") and not by the exact words.
#[test]
fn a_retired_flow_is_not_found_by_its_slot_either() {
    let mut store = FlowStore::new();
    store.upsert(record_text_flow("text mom running late", "running late").unwrap());
    let id = store.flows()[0].id.clone();
    assert!(store.find("text mom on my way").is_some());
    for at in 0..4 {
        store.record_result(&id, false, at);
    }
    assert!(store.get(&id).unwrap().retired);
    assert_eq!(store.find("text mom on my way"), None);
}

/// A key counts as one with a slot only when it has one.
#[test]
fn only_a_key_with_a_placeholder_is_slotted() {
    assert!(is_slotted("text mom {1}"));
    assert!(!is_slotted("text mom"));
    assert!(!is_slotted("text mom {late}"));
}

/// A placeholder for a value of the profile holds a name, not half of another placeholder.
#[test]
fn a_broken_placeholder_names_no_value() {
    let key = |text: &str| jarvis_memory::placeholder_key(text);
    assert_eq!(key("{{ Profile.door code }}").as_deref(), Some("door code"));
    for broken in [
        "{{profile.}}",
        "{{profile.door{code}}",
        "{{profile.door}code}}",
        "{{profile.door code}",
        "{{door code}}",
    ] {
        assert_eq!(key(broken), None, "{broken}");
    }
}

/// Loaded on their own, the log and the flows keep their limits (100 entries, 200 flows),
/// not a limit of nothing.
#[test]
fn a_loaded_log_and_store_go_on_keeping_entries() {
    let entry = |n: u64| LogEntry {
        task: format!("task {n}"),
        steps: vec![],
        outcome: OutcomeStatus::Success,
        summary: String::new(),
        started_ms: n,
        finished_ms: n,
        lock_waits: 0,
        locked_ms: 0,
        origin: None,
        plain: false,
    };
    let mut log: TaskLog = serde_json::from_str(r#"{"entries":[]}"#).unwrap();
    assert!(log.is_empty());
    log.push(entry(1));
    log.push(entry(2));
    assert_eq!(log.len(), 2);
    assert!(!log.is_empty());

    let mut store: FlowStore = serde_json::from_str(r#"{"flows":[]}"#).unwrap();
    store.upsert(record_tap_flow("text mom hi").unwrap());
    store.upsert(record_tap_flow("text mom bye").unwrap());
    assert_eq!(store.len(), 2);
}

/// An app's id may be exactly the longest that is kept.
#[test]
fn an_app_id_of_the_longest_length_is_approved_and_a_longer_one_is_not() {
    let mut m = MemoryStore::new();
    assert!(m.approve_app(&"a".repeat(MAX_BUNDLE_ID_LEN)));
    assert!(!m.approve_app(&"b".repeat(MAX_BUNDLE_ID_LEN + 1)));
    assert!(!m.is_app_approved(&"b".repeat(MAX_BUNDLE_ID_LEN + 1)));
}

// ---- replay ---------------------------------------------------------------------------------------------

fn one_step(step: FlowStep) -> Replayer {
    let mut flow = learned("text mom hi", &[]);
    flow.steps = vec![step];
    Replayer::new(flow, Bindings::new())
}

/// The session asks the replay for the step it is at, to compare the place it was learned
/// in with the place it would run in.
#[test]
fn the_replay_tells_the_step_it_is_at() {
    let flow = learned("text mom hi", &["hi"]);
    let mut replay = Replayer::new(flow.clone(), Bindings::new());
    assert_eq!(replay.current_step(), flow.steps.first());
    replay.advance();
    assert_eq!(replay.current_step(), flow.steps.get(1));
    replay.advance();
    assert_eq!(replay.current_step(), None);
}

/// A step stored without a fingerprint still finds its control by kind and label. A
/// two-letter label is enough, one letter is not. (The label is kept as a hash, so the step
/// is recorded on the screen that shows it.)
#[test]
fn a_step_without_a_fingerprint_finds_its_control_by_kind_and_label() {
    for (label, found) in [("Compose", true), ("TV", true), ("+", false)] {
        let mut s = inbox();
        s.elements[3].label = label.to_owned();
        let mut rec = Recorder::new("text mom hi");
        rec.record(RecordedStep {
            action: Action::Tap { element: 4 },
            element: s.get(4),
            screen: &s,
        });
        let step = FlowStep {
            fingerprint: None,
            ..rec.finish(true, 1).unwrap().steps[0].clone()
        };
        let next = one_step(step).next(&s);
        assert_eq!(
            next == Next::Action(Action::Tap { element: 4 }),
            found,
            "{label}: {next:?}"
        );
    }
}

/// A typing step that names no field types into the one that has the focus: never into a
/// password field, and a password field elsewhere on the screen does not matter.
#[test]
fn typing_without_a_field_is_refused_only_when_the_focus_is_on_a_password() {
    let sign_in = |focused: usize| -> CompactScreen {
        let mut s = screen(
            MSG,
            vec![
                el(1, Role::TextField, "Email", 301),
                el(2, Role::SecureTextField, "Password", 302),
                el(3, Role::StaticText, "Garden", 303),
            ],
        );
        s.elements[1].secure = true;
        s.elements[focused].focused = true;
        // Its heading: the page is the one the request is about, whatever else it says.
        s.elements[2].frame.y = 60.0;
        s
    };
    // Learned on this page before it had a password field, with no field shown as focused.
    let mut before = sign_in(0);
    before.elements.remove(1);
    before.elements[0].focused = false;
    before.elements[1].index = 2;
    let mut rec = Recorder::new("sign in to garden as sam");
    rec.record(RecordedStep {
        action: Action::Type {
            element: None,
            text: "sam".into(),
            submit: false,
        },
        element: None,
        screen: &before,
    });
    let flow = rec.finish(true, 1).unwrap();
    assert_eq!(flow.steps[0].fingerprint, None);
    let replay = Replayer::new(flow, Bindings::from([(1, "sam".to_owned())]));
    assert!(matches!(
        replay.next(&sign_in(0)),
        Next::Action(Action::Type { element: None, .. })
    ));
    assert_eq!(
        replay.next(&sign_in(1)),
        Next::Diverged {
            reason: Divergence::SecureField
        }
    );
}

/// A tap, a long press and clearing a field need the control they were learned on.
#[test]
fn a_tap_without_its_control_is_not_replayed() {
    assert!(FlowAction::Tap.needs_target() && FlowAction::Clear.needs_target());
    assert!(!FlowAction::PressHome.needs_target());
    let mut step = serde_json::to_value(&learned("text mom hi", &[]).steps[0]).unwrap();
    step["seen"].as_object_mut().unwrap().remove("mark");
    let step = FlowStep {
        fingerprint: None,
        role: None,
        ..serde_json::from_value(step).unwrap()
    };
    assert_eq!(
        one_step(step).next(&inbox()),
        Next::Diverged {
            reason: Divergence::Malformed
        }
    );
}

// ---- slots ------------------------------------------------------------------------------------------------

/// The message is the owner's words to the last one, also when they end in words Jarvis
/// reads as one ("log in" is "login").
#[test]
fn a_slot_holds_the_whole_message() {
    for message in ["I cannot log in", "please turn off", "check your e-mails"] {
        let task = format!("text mom {message}");
        let got = match_slotted("text mom {1}", &task).unwrap();
        assert_eq!(got.get(&1).map(String::as_str), Some(message));
    }
}

/// A slot ends at the next fixed word, also when the same word stood right before it.
#[test]
fn a_slot_between_two_equal_words_is_read() {
    let got = match_slotted("to {1} to {2}", "to mom to dad").unwrap();
    assert_eq!(got.get(&1).map(String::as_str), Some("mom"));
    assert_eq!(got.get(&2).map(String::as_str), Some("dad"));
    let got = match_slotted("to {1} and {2}", "to and and dad").unwrap();
    assert_eq!(got.get(&1).map(String::as_str), Some("and"));
}

/// Typed text becomes a slot when the task holds it, with its closing mark; the same text
/// typed twice is one slot.
#[test]
fn typed_text_from_the_task_becomes_one_slot() {
    let flow = learned(
        "text mom running late!",
        &["running late!", "running late!"],
    );
    assert_eq!(flow.intent_key, "text mom {1}");
    assert_eq!(typings(&flow), ["{1}", "{1}"]);
}

/// Two texts that share words of the task cannot both be slots: the second stays as it was
/// typed. Two separate ones can, in any order.
#[test]
fn slots_never_overlap() {
    // (Before: "dad all good"; "all" is a word whose meaning moves, so a run for such a
    // request is not repeated from a list of chats.)
    let task = "tell mom running late and dad good night";
    for (typed, key, stored) in [
        (
            ["running late", "late"],
            "tell mom {1} and dad good night",
            ["{1}", "\"late\""],
        ),
        (
            ["late", "running late"],
            "tell mom running {1} and dad good night",
            ["{1}", "\"running late\""],
        ),
        (
            ["running late", "good night"],
            "tell mom {1} and dad {2}",
            ["{1}", "{2}"],
        ),
        (
            ["good night", "running late"],
            "tell mom {2} and dad {1}",
            ["{1}", "{2}"],
        ),
    ] {
        let flow = learned(task, &typed);
        assert_eq!(flow.intent_key, key, "{typed:?}");
        assert_eq!(typings(&flow), stored, "{typed:?}");
    }
}

/// A flow has at most eight slots; a ninth text stays as it was typed.
#[test]
fn a_flow_has_at_most_eight_slots() {
    let names = [
        "milk", "eggs", "bread", "butter", "tea", "rice", "salt", "plums", "pears",
    ];
    // Other words between them each time: a slot ends at the next fixed word.
    // (The last words are new: a list of short words alone looks like a wallet's recovery
    // phrase, and nothing is learned from a request that holds one.)
    let task = "buy milk then eggs plus bread with butter also tea and rice besides salt \
                after plums before pears for the party";
    let flow = learned(task, &names);
    let slots = typings(&flow).iter().filter(|t| t.starts_with('{')).count();
    assert_eq!(slots, MAX_SLOTS);
    assert_eq!(typings(&flow)[8], "\"pears\"");
}

/// A text is found in the task only as whole words, of two letters or more.
#[test]
fn a_text_is_found_only_as_whole_words() {
    assert_eq!(find_span("call ann", "ann"), Some((5, 8)));
    assert_eq!(find_span("call annabel", "ann"), None);
    assert_eq!(find_span("call joann", "ann"), None);
    assert_eq!(find_span("text ok to mom", "ok"), Some((5, 7)));
    assert_eq!(find_span("text k to mom", "k"), None);
    assert_eq!(find_span("text ok to mom", " ok"), None);
}

/// Slots may touch but not overlap, and none is empty.
#[test]
fn a_key_is_made_only_from_spans_that_do_not_overlap() {
    let key = |spans: &[(usize, usize, u32)]| slotted_key("call mom", spans);
    assert_eq!(key(&[(5, 8, 1)]).as_deref(), Some("call {1}"));
    assert_eq!(key(&[(0, 5, 1), (5, 8, 2)]).as_deref(), Some("{1} {2}"));
    assert_eq!(key(&[(0, 6, 1), (5, 8, 2)]), None);
    assert_eq!(key(&[(5, 5, 1)]), None);
}
