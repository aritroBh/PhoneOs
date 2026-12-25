//! Typing against inputs that behave like those of real apps: they write numbers their own
//! way, take only so many characters, empty themselves, show dots or nothing; and against a
//! keyboard that stops after four characters, corrects words, or answers too late.
//!
//! What holds in every case: the input ends with exactly the wanted text behind what the owner
//! had written, or the model is told what is true now. The phone's own state is the judge.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{Key, OutcomeStatus, RunnerCommand};
use jarvis_sim::app::AppDef;
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::{
    AutoCorrect, CutTyping, Faults, Human, NoAnswer, ObserveMode, RunReport, RunSetup,
    ScriptedModel, SimPhone,
};
use serde_json::{json, Value};

const FORMS: &str = "com.example.forms";

/// An app with one input, a "Send" button that sends its text, and the texts sent so far.
/// `input` is laid over a plain text field named "Entry", `held` is what it holds.
fn forms(input: Value, held: &str) -> AppDef {
    let mut field = json!({
        "id": "entry", "role": "text_field", "label": "Entry", "bind": "text", "h": 44
    });
    for (k, v) in input.as_object().unwrap() {
        field[k] = v.clone();
    }
    let send = json!([
        {"do": "append", "to": "sent", "value": "{text}"},
        {"do": "set", "var": "text", "value": ""}
    ]);
    serde_json::from_value(json!({
        "id": "forms", "bundle_id": FORMS, "name": "Forms", "look": "ios26", "start": "main",
        "state": {"text": held, "sent": [], "taken": false},
        "screens": {"main": {"title": "Forms", "inline_title": true, "elements": [
            field,
            {"id": "send", "role": "button", "label": "Send", "h": 44, "on_tap": send},
            {"role": "static_text", "label": "Accepted", "h": 30, "when": "taken"},
            {"role": "static_text", "for_each": "sent", "item": "s", "label": "Sent: {s}", "h": 30}
        ]}}
    }))
    .unwrap()
}

/// Effects of an input that hands its text over.
fn takes_it() -> Value {
    json!([{"do": "set", "var": "text", "value": ""}, {"do": "set", "var": "taken", "value": true}])
}

fn run_in(
    mode: ObserveMode,
    app: AppDef,
    faults: Faults,
    task: &str,
    script: &[String],
) -> RunReport {
    let mut setup = RunSetup {
        faults: faults.clone(),
        ..setup(mode)
    };
    setup.approved_apps.push(FORMS.to_owned());
    let mut apps = builtin_apps().unwrap();
    apps.push(app);
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.set_mode(mode);
    phone.set_faults(faults);
    phone.launch("forms").unwrap();
    run_phone(
        &setup,
        &mut phone,
        task,
        &mut ScriptedModel::new(script.iter().cloned()),
        &mut Human::approve_all(),
        MemoryStore::new(),
    )
}

fn run(app: AppDef, faults: Faults, task: &str, script: &[String]) -> RunReport {
    run_in(ObserveMode::Structured, app, faults, task, script)
}

fn entry(text: &str) -> String {
    type_into("Entry", text)
}

fn entry_and_return(text: &str) -> String {
    format!(r#"{{"thought":"t","action":"type","element":"@Entry","text":"{text}","submit":true}}"#)
}

fn clear() -> String {
    r#"{"thought":"t","action":"clear","element":"@Entry"}"#.to_owned()
}

fn cut(after: usize, times: usize) -> Faults {
    Faults {
        cut_typing: Some(CutTyping { after, times }),
        ..Faults::default()
    }
}

/// The n-th command gets no answer; the phone carries it out after so long.
fn no_answer(act: usize, done_after_ms: Option<u64>) -> Faults {
    Faults {
        no_answer: vec![NoAnswer { act, done_after_ms }],
        ..Faults::default()
    }
}

/// Every text typed, in order.
fn typed(r: &RunReport) -> Vec<&str> {
    r.commands
        .iter()
        .filter_map(|c| match c {
            RunnerCommand::TypeText { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect()
}

fn presses(r: &RunReport, wanted: Key) -> usize {
    r.commands
        .iter()
        .filter(|c| matches!(c, RunnerCommand::PressKey { key, .. } if *key == wanted))
        .count()
}

fn text(r: &RunReport) -> &str {
    state(r, "forms")["text"].as_str().unwrap()
}

fn sent(r: &RunReport) -> Vec<&str> {
    let all = state(r, "forms")["sent"].as_array().unwrap();
    all.iter().map(|v| v.as_str().unwrap()).collect()
}

/// What the model was told about its steps when it was asked for the last time.
fn told(r: &RunReport) -> &str {
    &r.requests.last().unwrap().user
}

#[track_caller]
fn succeeded(r: &RunReport) {
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}\n{}",
        r.outcome.summary,
        r.transcript()
    );
}

// ---- A field's own formatting (RUN-6) --------------------------------------------------------

/// What the field adds or leaves out is no error: the text is typed once and nothing of it is
/// deleted.
#[test]
fn a_field_may_write_a_number_its_own_way() {
    for (format, typing, shows) in [
        ("phone", "5551234567", "(555) 123-4567"),
        ("phone", "555 123 4567", "(555) 123-4567"),
        ("phone", "+1 555-123-4567", "1 (555) 123-4567"),
        ("card", "6304000000000000", "6304 0000 0000 0000"),
        ("date", "12/27/2026", "12/27/2026"),
        ("date", "12272026", "12/27/2026"),
        ("amount", "1200", "$1,200"),
        ("amount", "1200.50", "$1,200.50"),
        ("cents", "12.50", "$12.50"),
        (
            "iban",
            "de89370400440532013000",
            "DE89 3704 0044 0532 0130 00",
        ),
    ] {
        for mode in MODES {
            let r = run_in(
                mode,
                forms(json!({"input": {"format": format}}), ""),
                Faults::default(),
                &format!("Enter {typing}"),
                &[entry(typing), done("Entered")],
            );
            let what = format!("{format} {typing} {mode:?}");
            assert_eq!(text(&r), shows, "{what}");
            assert_eq!(typed(&r), [typing], "{what}");
            assert_eq!(presses(&r, Key::Delete), 0, "{what}");
            succeeded(&r);
        }
    }
}

/// Another number is no formatting: the model is told, and what stands there stays.
#[test]
fn another_number_than_the_one_typed_is_reported_and_left_alone() {
    let r = run(
        forms(json!({"input": {"format": "cents"}}), ""),
        Faults::default(),
        "Enter 25",
        &[entry("25"), done("Entered 25 dollars")],
    );
    assert_eq!(text(&r), "$0.25");
    assert_eq!(typed(&r), ["25"]);
    assert_eq!(presses(&r, Key::Delete), 0);
    assert!(
        told(&r).contains("expected \"25\", the field shows \"$0.25\""),
        "{}",
        told(&r)
    );
    assert_ne!(r.outcome.status, OutcomeStatus::Success);
}

/// A field that takes only so many characters: no second try, the model is told what fits.
#[test]
fn a_field_with_a_length_limit_is_reported() {
    let r = run(
        forms(json!({"input": {"max": 5}}), ""),
        Faults::default(),
        "Enter Birmingham",
        &[entry("Birmingham"), fail("it does not fit")],
    );
    assert_eq!(text(&r), "Birmi");
    assert_eq!(presses(&r, Key::Delete), 0);
    assert!(typed(&r).len() <= 2, "{:?}", typed(&r));
    assert!(
        told(&r).contains("the end is missing (or the field limits its length)"),
        "{}",
        told(&r)
    );
}

// ---- Text entry that stops half-way (RUN-14) -------------------------------------------------

/// The text is typed on from where it stopped, as often as it takes.
#[test]
fn typing_that_stops_after_four_characters_is_typed_on() {
    let message = "Running twelve minutes";
    for mode in MODES {
        let r = run_in(
            mode,
            forms(json!({}), ""),
            cut(4, 4),
            &format!("Enter {message}"),
            &[entry(message), done("Entered")],
        );
        assert_eq!(text(&r), message, "{}", r.transcript());
        assert_eq!(
            typed(&r),
            [
                message,
                "ing twelve minutes",
                "twelve minutes",
                "ve minutes",
                "inutes"
            ]
        );
        assert_eq!(presses(&r, Key::Delete), 0);
        succeeded(&r);
        assert_eq!(r.counts.model_calls, 2, "{mode:?}");
    }
}

/// When nothing at all arrived the model decides, and the text is there once in the end.
#[test]
fn typing_that_never_started_is_reported() {
    let r = run(
        forms(json!({"placeholder": "Your name"}), ""),
        cut(0, 1),
        "Enter Ada",
        &[entry("Ada"), entry("Ada"), done("Entered")],
    );
    let after_first = &r.requests[1].user;
    assert!(after_first.contains("nothing arrived"), "{after_first}");
    assert_eq!(text(&r), "Ada");
    succeeded(&r);
}

/// A word the keyboard changed is put right: only the changed end goes, the owner's own text
/// in front of it stays (RUN-7: its last space went with it).
#[test]
fn a_wrong_correction_is_undone_and_the_owners_text_stays() {
    let held = "Dear all \u{1F44D}\u{1F3FD} \u{2014} ";
    let faults = Faults {
        autocorrect: vec![AutoCorrect {
            from: "Ines".to_owned(),
            to: "Lines".to_owned(),
        }],
        ..Faults::default()
    };
    let r = run(
        forms(json!({"role": "text_view", "h": 100}), held),
        faults,
        "Enter from Ines today",
        &[entry("from Ines today"), done("Entered")],
    );
    assert_eq!(text(&r), format!("{held}from Ines today"));
    assert_eq!(typed(&r), ["from Ines today", "Ines today"]);
    assert_eq!(presses(&r, Key::Delete), "Lines today".chars().count());
    succeeded(&r);
}

/// The app takes the text away while Jarvis mends it (a message that was sent, a form that was
/// closed): what the owner had written there is gone with it and is not typed again.
#[test]
fn text_the_app_took_away_during_a_repair_is_not_brought_back() {
    let faults = Faults {
        autocorrect: vec![AutoCorrect {
            from: "Ines".to_owned(),
            to: "Lines".to_owned(),
        }],
        ..Faults::default()
    };
    let gone =
        json!([{"do": "after", "ms": 5000, "then": [{"do": "set", "var": "text", "value": ""}]}]);
    let r = run(
        forms(json!({"on_tap": gone}), "Dear all, "),
        faults,
        "Enter from Ines today",
        &[entry("from Ines today"), done("Entered")],
    );
    assert!(presses(&r, Key::Delete) > 0, "{}", r.transcript());
    assert_eq!(typed(&r), ["from Ines today"], "{}", r.transcript());
    assert_eq!(text(&r), "");
    assert_ne!(r.outcome.status, OutcomeStatus::Success);
}

/// Two spaces in a row are typed as they are; the tree tells values with single spaces
/// (RUN-28).
#[test]
fn two_spaces_in_a_row_are_no_difference() {
    let message = "I am late.  Start without me.";
    let r = run(
        forms(json!({}), ""),
        Faults::default(),
        &format!("Enter {message}"),
        &[entry(message), done("Entered")],
    );
    assert_eq!(text(&r), message);
    assert_eq!(typed(&r), [message]);
    succeeded(&r);
}

// ---- Fields that do not show the text (RUN-14) -----------------------------------------------

/// Nothing says whether the text arrived, so nobody claims it did not, and it is not typed
/// again just like that.
#[test]
fn a_field_that_shows_nothing_is_not_typed_into_twice() {
    let r = run(
        forms(json!({"input": {"shows": "nothing"}}), ""),
        Faults::default(),
        "Enter Ada",
        &[entry("Ada"), tap("Button:Send"), done("Entered")],
    );
    assert_eq!(sent(&r), ["Ada"]);
    assert!(
        r.requests[1]
            .user
            .contains("typed, but this field does not show its text"),
        "{}",
        r.requests[1].user
    );
    succeeded(&r);
}

/// One dot for every character is all such a field says, and it is enough.
#[test]
fn a_field_that_shows_dots_is_counted() {
    let r = run(
        forms(json!({"input": {"shows": "dots"}}), ""),
        Faults::default(),
        "Enter 482913",
        &[entry("482913"), done("Entered")],
    );
    assert_eq!(text(&r), "482913");
    assert_eq!(typed(&r), ["482913"]);
    assert_eq!(presses(&r, Key::Delete), 0);
    assert!(!told(&r).contains("could not be checked"), "{}", told(&r));
    succeeded(&r);
}

/// A code field that takes the code and empties itself: the text is not typed again, and
/// Return is not pressed into whatever is there now.
#[test]
fn a_field_that_hands_its_text_over_is_not_filled_again() {
    let field = json!({"placeholder": "Code", "input": {"max": 6, "on_full": takes_it()}});
    for (step, says) in [
        (entry("482913"), "the app seems to have taken the text"),
        (entry_and_return("482913"), "so Return was not pressed"),
    ] {
        let r = run(
            forms(field.clone(), ""),
            Faults::default(),
            "Enter 482913",
            &[step, done("Entered")],
        );
        assert_eq!(state(&r, "forms")["taken"], json!(true));
        assert_eq!(typed(&r), ["482913"]);
        assert_eq!(presses(&r, Key::Return), 0);
        assert!(told(&r).contains(says), "{}", told(&r));
        succeeded(&r);
    }
}

/// One box for every character of a code, the keyboard moving on by itself (RUN-29).
#[test]
fn a_row_of_boxes_holds_the_code_together() {
    let boxes: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "id": format!("box{i}"), "role": "text_field", "label": format!("Digit {}", i + 1),
                "bind": format!("b{i}"), "frame": [20.0 + 60.0 * f64::from(i), 0.0, 50.0, 50.0],
                "input": {"max": 1, "on_full": [{"do": "focus", "id": format!("box{}", i + 1)}]}
            })
        })
        .collect();
    let app = serde_json::from_value(json!({
        "id": "forms", "bundle_id": FORMS, "name": "Forms", "look": "ios26", "start": "main",
        "state": {"b0": "", "b1": "", "b2": "", "b3": "", "b4": "", "b5": ""},
        "screens": {"main": {"title": "Forms", "inline_title": true, "elements": [
            {"role": "other", "h": 60, "children": boxes}
        ]}}
    }))
    .unwrap();
    let r = run(
        app,
        Faults::default(),
        "Enter 482913",
        &[type_into("Digit 1", "482913"), done("Entered")],
    );
    let all: String = (0..6)
        .map(|i| state(&r, "forms")[format!("b{i}")].as_str().unwrap())
        .collect();
    assert_eq!(all, "482913", "{}", r.transcript());
    assert_eq!(typed(&r), ["482913"]);
    succeeded(&r);
}

// ---- Where the text goes (RUN-27) ------------------------------------------------------------

/// iOS sets the caret where the finger lands: typing goes on behind the last line of a note.
#[test]
fn text_goes_behind_what_a_note_holds() {
    // Ten lines: the middle of the field is the middle of the text.
    let note = "Milk\nBread\nButter\nCoffee\nJam\nRice\nOil\nSalt\nTea\nSoap";
    for mode in MODES {
        let r = run_in(
            mode,
            forms(json!({"role": "text_view", "h": 300}), note),
            Faults::default(),
            "Add and eggs to the note",
            &[entry(" and eggs"), done("Added")],
        );
        assert_eq!(text(&r), format!("{note} and eggs"), "{mode:?}");
        succeeded(&r);
    }
}

/// Where the caret is somewhere else already, the text goes there; the model is told.
#[test]
fn text_that_went_into_the_middle_is_told() {
    let field = json!({"role": "text_view", "h": 300});
    // A tap on the first line first, so the field has the keyboard and the caret is there.
    let mut apps = builtin_apps().unwrap();
    apps.push(forms(field, "Milk\nBread\nButter"));
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.launch("forms").unwrap();
    let frame = {
        fn note(n: &jarvis_proto::UiNode) -> Option<jarvis_proto::Rect> {
            (n.role == jarvis_proto::Role::TextView)
                .then_some(n.frame)
                .or_else(|| n.children.iter().find_map(note))
        }
        note(&phone.structured_root().unwrap()).unwrap()
    };
    phone.act(&RunnerCommand::Tap {
        x: frame.x + 200.0,
        y: frame.y + 15.0,
        expect: None,
    });
    let mut setup = setup(ObserveMode::Structured);
    setup.approved_apps.push(FORMS.to_owned());
    let r = run_phone(
        &setup,
        &mut phone,
        "Add and eggs to the note",
        &mut ScriptedModel::new([entry(" and eggs"), done("Added")]),
        &mut Human::approve_all(),
        MemoryStore::new(),
    );
    assert_eq!(text(&r), "Milk and eggs\nBread\nButter");
    assert!(
        told(&r).contains("the text went into the middle of what the field held"),
        "{}",
        told(&r)
    );
}

// ---- Clear (RUN-11, RUN-27) ------------------------------------------------------------------

/// Cleared means empty, whatever its length and its lines.
#[test]
fn clear_empties_the_field() {
    for (what, field, held) in [
        ("one word", json!({}), "lamps".to_owned()),
        (
            "a long text",
            json!({"role": "text_view", "h": 300}),
            "seven char".repeat(15),
        ),
        (
            "a note",
            json!({"role": "text_view", "h": 300}),
            "Meeting moved\n\nCall Ben\nPay rent".to_owned(),
        ),
        (
            "an emoji with a skin tone",
            json!({}),
            "Thanks \u{1F44D}\u{1F3FD}".to_owned(),
        ),
        (
            "a phone number",
            json!({"input": {"format": "phone"}}),
            "(555) 123-4567".to_owned(),
        ),
    ] {
        for mode in MODES {
            let r = run_in(
                mode,
                forms(field.clone(), &held),
                Faults::default(),
                "Empty the entry",
                &[clear(), done("Empty")],
            );
            assert_eq!(text(&r), "", "{what} {mode:?}\n{}", r.transcript());
            succeeded(&r);
        }
    }
}

/// A line longer than its field: the tap at its end sets the caret inside the text, so what
/// stood behind it is left. The model is told, and `clear` again goes on.
#[test]
fn clear_of_a_line_longer_than_its_field_takes_several() {
    let r = run(
        forms(json!({}), &"seven char".repeat(12)),
        Faults::default(),
        "Empty the entry",
        &[clear(), clear(), clear(), done("Empty")],
    );
    assert_eq!(text(&r), "", "{}", r.transcript());
    for (n, request) in r.requests.iter().enumerate().take(3).skip(1) {
        assert!(
            request.user.contains("partly done: the text is shorter"),
            "{n}: {}",
            request.user
        );
    }
    succeeded(&r);
}

/// More than one `clear` deletes: the model is told what is left, and the next one goes on.
#[test]
fn clear_of_a_very_long_text_says_what_is_left() {
    let held = "seven char".repeat(30);
    let r = run(
        forms(json!({"role": "text_view", "h": 300}), &held),
        Faults::default(),
        "Empty the entry",
        &[clear(), clear(), done("Empty")],
    );
    let after_first = &r.requests[1].user;
    assert!(
        after_first.contains("partly done: the text is shorter, but 44 characters are left"),
        "{after_first}"
    );
    assert_eq!(text(&r), "");
    succeeded(&r);
}

/// The same when the model stops there: nothing was emptied, so it is no success.
#[test]
fn a_half_cleared_field_is_no_success() {
    let r = run(
        forms(
            json!({"role": "text_view", "h": 300}),
            &"seven char".repeat(30),
        ),
        Faults::default(),
        "Empty the entry",
        &[clear(), done("Empty")],
    );
    assert_ne!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
}

// ---- Return (RUN-8, RUN-9) -------------------------------------------------------------------

fn sends_on_return() -> Value {
    json!({"on_submit": [
        {"do": "append", "to": "sent", "value": "{text}"},
        {"do": "set", "var": "text", "value": ""}
    ]})
}

#[test]
fn return_sends_the_text_once() {
    for mode in MODES {
        let r = run_in(
            mode,
            forms(sends_on_return(), ""),
            Faults::default(),
            "Send hello",
            &[entry_and_return("hello"), done("Sent")],
        );
        assert_eq!(sent(&r), ["hello"], "{}", r.transcript());
        assert_eq!(presses(&r, Key::Return), 1);
        succeeded(&r);
    }
}

/// A Return the runner could not press: the text is in the field, so the same step again
/// presses only Return.
#[test]
fn after_a_failed_return_the_text_is_not_typed_twice() {
    // Commands: the focusing tap, the typing, Return.
    let mut apps = builtin_apps().unwrap();
    apps.push(forms(sends_on_return(), ""));
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.launch("forms").unwrap();
    phone.fail_act_at(2);
    let mut setup = setup(ObserveMode::Structured);
    setup.approved_apps.push(FORMS.to_owned());
    let r = run_phone(
        &setup,
        &mut phone,
        "Send hello",
        &mut ScriptedModel::new([
            entry_and_return("hello"),
            entry_and_return("hello"),
            done("Sent"),
        ]),
        &mut Human::approve_all(),
        MemoryStore::new(),
    );
    assert_eq!(sent(&r), ["hello"], "{}", r.transcript());
    assert_eq!(typed(&r), ["hello"]);
    assert_eq!(presses(&r, Key::Return), 2);
    succeeded(&r);
}

/// The same when the answer to Return came too late: the message went out, once.
#[test]
fn a_return_without_an_answer_is_looked_at_before_anything_else() {
    for done_after_ms in [300, 17_000] {
        let r = run(
            forms(sends_on_return(), ""),
            no_answer(2, Some(done_after_ms)),
            "Send hello",
            &[
                entry_and_return("hello"),
                r#"{"thought":"t","action":"wait","ms":3000}"#.to_owned(),
                done("Sent"),
            ],
        );
        assert_eq!(sent(&r), ["hello"], "{done_after_ms}\n{}", r.transcript());
        assert_eq!(presses(&r, Key::Return), 1);
    }
}

/// In a field of several lines Return writes a line: nothing was sent, and the model is told
/// so instead of "ok".
#[test]
fn return_that_adds_a_line_is_told() {
    let r = run(
        forms(json!({"role": "text_view", "h": 200}), ""),
        Faults::default(),
        "Send hello",
        &[
            entry_and_return("hello"),
            tap("Button:Send"),
            done("Sent hello"),
        ],
    );
    let after = &r.requests[1].user;
    assert!(after.contains("Return only added a line"), "{after}");
    assert_eq!(typed(&r), ["hello"]);
    assert_eq!(sent(&r).len(), 1);
}

/// Return alone: the text the owner (or Jarvis) wrote is there, only the key is missing.
#[test]
fn return_can_be_pressed_alone() {
    for held in ["hello", ""] {
        let r = run(
            forms(sends_on_return(), held),
            Faults::default(),
            "Send the entry",
            &[entry_and_return(""), done("Sent")],
        );
        assert_eq!(sent(&r), [held], "{}", r.transcript());
        assert_eq!(typed(&r), Vec::<&str>::new());
        assert_eq!(presses(&r, Key::Return), 1);
    }
}

// ---- Typing without an answer (RUN-2) --------------------------------------------------------

/// The text went in, the answer did not come: what the field shows decides, not the time-out.
#[test]
fn typing_whose_answer_came_too_late_is_read_back() {
    let r = run(
        forms(json!({}), ""),
        no_answer(1, Some(500)),
        "Enter Ada",
        &[entry("Ada"), done("Entered")],
    );
    assert_eq!(text(&r), "Ada", "{}", r.transcript());
    assert_eq!(typed(&r), ["Ada"]);
    succeeded(&r);
}

/// A runner that hangs types it later: nobody had typed it a second time meanwhile, whether
/// Jarvis saw it come or told the model that nobody knows.
#[test]
fn typing_that_happens_after_the_time_out_is_there_once() {
    for (done_after_ms, unknown) in [(17_000, false), (20_000, true)] {
        let r = run(
            forms(json!({"placeholder": "Your name"}), ""),
            no_answer(1, Some(done_after_ms)),
            "Enter Ada",
            &[
                entry("Ada"),
                r#"{"thought":"t","action":"wait","ms":3000}"#.to_owned(),
                done("Entered"),
            ],
        );
        assert_eq!(text(&r), "Ada", "{done_after_ms}\n{}", r.transcript());
        assert_eq!(typed(&r), ["Ada"]);
        let after = &r.requests[1].user;
        assert_eq!(after.contains("no answer"), unknown, "{after}");
    }
}
