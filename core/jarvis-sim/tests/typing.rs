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
use jarvis_proto::{Key, ModelOutput, ModelRequest, OutcomeStatus, RunnerCommand};
use jarvis_sim::app::AppDef;
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::model::{current_lines, resolve_reference};
use jarvis_sim::{
    run_with, AutoCorrect, CutTyping, DropChars, Faults, Human, Model, ModelError, NoAnswer,
    ObserveMode, RunReport, RunSetup, ScriptedModel, SimPhone,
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

/// The line that says what became of the typing.
fn typing_line(told: &str) -> Option<&str> {
    let of_typing = |l: &&str| l.contains(". type ") && l.contains(" -> ");
    told.lines().find(of_typing)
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
            // Twice as a whole; then what is missing goes key by key (before: three more
            // times the same way, which a phone that always loses the rest never ends).
            [message, "ing twelve minutes"]
        );
        assert_eq!(presses(&r, Key::Delete), 0);
        succeeded(&r);
        assert_eq!(r.counts.model_calls, 2, "{mode:?}");
    }
}

/// How often a key of the keyboard was touched.
fn key_taps(r: &RunReport) -> usize {
    let on_key = |t: &&jarvis_sim::TranscriptStep| t.result.contains(" on key ");
    r.steps.iter().filter(on_key).count()
}

/// A phone that loses characters of every text it is sent, however often: only the first four
/// arrive (iOS 27.0), or some in the middle are missing (27.0.1). The keys work, so the text gets
/// there, with its capitals, numbers and signs, behind what the owner wrote.
#[test]
fn a_phone_that_always_loses_characters_is_typed_on_key_by_key() {
    let always = usize::MAX;
    let hole = Faults {
        drop_chars: Some(DropChars {
            every: 5,
            times: always,
        }),
        ..Faults::default()
    };
    for mode in MODES {
        for faults in [cut(4, always), hole.clone()] {
            for (held, wanted) in [
                ("", "Running twelve minutes late"),
                ("Dear Ines, ", "I'm at 12 Hill St. (door B)"),
            ] {
                let r = run_in(
                    mode,
                    forms(json!({}), held),
                    faults.clone(),
                    &format!("Enter {wanted}"),
                    &[entry(wanted), done("Entered")],
                );
                let what = format!("{mode:?}\n{}", r.transcript());
                assert_eq!(text(&r), format!("{held}{wanted}"), "{what}");
                assert_eq!(typed(&r).len(), 2, "{what}");
                assert!(key_taps(&r) > 10, "{what}");
                assert!(sent(&r).is_empty(), "Return was never touched: {what}");
                assert_eq!(r.counts.model_calls, 2, "{what}");
                succeeded(&r);
            }
        }
    }
}

/// What the keys cannot type (a letter that is on none of them), or what is too long for them,
/// is told as it is, and nothing is typed twice.
#[test]
fn what_the_keys_cannot_type_is_reported() {
    // (Eight times four characters as a whole, and the last sixty by keys, would do for 90.)
    let long = "All of this is far too long to be typed key by key on a telephone, is it not, \
                and nobody would like to watch it for minutes on end either";
    for (wanted, begins) in [
        ("Voil\u{e0} un caf\u{e9} noir", "Voil\u{e0} un caf"),
        (long, "All of t"),
    ] {
        let r = run(
            forms(json!({}), ""),
            cut(4, usize::MAX),
            &format!("Enter {wanted}"),
            &[entry(wanted), done("Entered")],
        );
        let now = text(&r);
        assert!(wanted.starts_with(now) && now.starts_with(begins), "{now}");
        assert!(now.len() < wanted.len(), "{now}");
        assert!(
            told(&r).contains("the end is missing"),
            "{}\n{}",
            told(&r),
            r.transcript()
        );
        assert_ne!(r.outcome.status, OutcomeStatus::Success);
    }
}

/// A field that takes only so many characters is no phone that loses them: a key or two show
/// that, not dozens.
#[test]
fn a_full_field_is_not_hammered_with_keys() {
    let r = run(
        forms(json!({"input": {"max": 9}}), ""),
        cut(4, usize::MAX),
        "Enter Running twelve minutes late",
        &[entry("Running twelve minutes late"), done("Entered")],
    );
    assert_eq!(text(&r), "Running t");
    assert!(key_taps(&r) <= 30, "{}", r.transcript());
    assert_ne!(r.outcome.status, OutcomeStatus::Success);
}

/// The app puts the keyboard away in the middle of a word and shows a button where the keys
/// were. The keys that are left are not touched: each would press that button, and nobody was
/// asked about it.
#[test]
fn a_keyboard_that_goes_away_leaves_no_touch_on_what_is_behind_it() {
    // The fourth and fifth character go out together; the fifth makes the app act.
    let mut app = forms(
        json!({"input": {"max": 5, "on_full": [
            {"do": "focus", "id": ""}, {"do": "set", "var": "full", "value": true}
        ]}}),
        "",
    );
    let pay = json!([
        {"role": "static_text", "label": "Total", "h": 260, "when": "full"},
        {"id": "pay", "role": "button", "label": "Pay now", "h": 330, "when": "full",
         "on_tap": [{"do": "set", "var": "paid", "value": true}]}
    ]);
    app.state["full"] = json!(false);
    app.state["paid"] = json!(false);
    let main = app.screens.get_mut("main").unwrap();
    for (i, e) in pay.as_array().unwrap().iter().enumerate() {
        let e = serde_json::from_value(e.clone()).unwrap();
        main.elements.insert(1 + i, e);
    }
    let r = run(
        app,
        cut(1, usize::MAX),
        "Enter abcdefgh",
        &[entry("abcdefgh"), fail("it does not fit")],
    );
    let state = state(&r, "forms");
    assert_eq!(state["full"], json!(true), "{}", r.transcript());
    assert_eq!(state["paid"], json!(false), "{}", r.transcript());
    assert!(
        told(&r).contains("the end is missing"),
        "{}\n{}",
        told(&r),
        r.transcript()
    );
}

/// iOS turns Shift on by itself where a word of a name or a sentence begins. A capital comes
/// out as one all the same, and a small letter as a small one.
#[test]
fn a_keyboard_that_turns_shift_on_by_itself_types_what_was_asked_for() {
    for (capitals, wanted) in [
        ("words", "Ada Lovelace"),
        ("words", "ada de la Cruz"),
        ("sentences", "Hi. Bob and ANN. 7 of 9 came."),
        ("sentences", "iPhone. eBay"),
    ] {
        for mode in MODES {
            let r = run_in(
                mode,
                forms(json!({"input": {"capitals": capitals}}), ""),
                cut(1, usize::MAX),
                &format!("Enter {wanted}"),
                &[entry(wanted), done("Entered")],
            );
            assert_eq!(text(&r), wanted, "{mode:?}\n{}", r.transcript());
            succeeded(&r);
        }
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
    // Nor does anybody claim that it did: without another sign the task is not confirmed.
    let r = run(
        forms(json!({"input": {"shows": "nothing"}}), ""),
        Faults::default(),
        "Enter Ada",
        &[entry("Ada"), done("Entered")],
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(
        r.outcome
            .summary
            .contains("could not be checked, because the field does not show it"),
        "{}",
        r.outcome.summary
    );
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
            // This note has a "Send" beside it: a model is told once that the text is not sent.
            &[entry(" and eggs"), done("Added"), done("Added")],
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

// ---- Whatever happens ------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(n).unwrap()).unwrap()
    }
    fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// Words with everything typing trips over: accents, composed emoji, quotes the keyboard may
/// bend, letters that repeat.
const WORDS: [&str; 16] = [
    "milk",
    "Bread",
    "caf\u{e9}",
    "na\u{ef}ve",
    "Jos\u{e9}'s",
    "aaa",
    "7:30",
    "\u{1F44D}\u{1F3FD}",
    "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}",
    "really?",
    "\"quoted\"",
    "Stra\u{df}e",
    "e\u{301}t\u{e9}",
    "10,25",
    "well-known",
    "\u{65E5}\u{672C}",
];

/// One typing with everything about it drawn at random: what the field holds and shows, how
/// the keyboard fails, whether the runner answers. Checked against what the phone holds.
fn anything(seed: u64) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let words = |rng: &mut Rng, n: usize| -> String {
        let mut out = String::new();
        for i in 0..n {
            if i > 0 {
                out.push_str(rng.one(&[" ", " ", " ", "  "]));
            }
            out.push_str(rng.one(&WORDS));
        }
        out
    };
    let lines = rng.chance(40);
    let mut held = if rng.chance(50) {
        let n = 1 + rng.below(3);
        words(&mut rng, n)
    } else {
        String::new()
    };
    if !held.is_empty() {
        held.push_str(rng.one(&["", " ", ", ", "  "]));
        if lines && rng.chance(50) {
            held.push_str("\n\n");
        }
    }
    let n = 1 + rng.below(6);
    let wanted = words(&mut rng, n);

    let mut faults = Faults::default();
    match rng.below(5) {
        0 => {
            faults.cut_typing = Some(CutTyping {
                after: rng.below(6),
                times: 1 + rng.below(12),
            });
        }
        1 => {
            faults.drop_chars = Some(DropChars {
                every: 2 + rng.below(4),
                times: 1 + rng.below(7),
            });
        }
        2 => {
            let from = rng.one(&WORDS);
            faults.autocorrect.push(AutoCorrect {
                from: (*from).to_owned(),
                to: (*rng.one(&["broad", "x", "somethingelse"])).to_owned(),
            });
        }
        _ => {}
    }
    if rng.chance(25) {
        faults.no_answer.push(NoAnswer {
            act: rng.below(5),
            done_after_ms: *rng.one(&[Some(300), Some(18_000), Some(40_000), None]),
        });
    }
    let mut field = json!({"role": if lines {"text_view"} else {"text_field"}});
    if lines {
        field["h"] = json!(300);
    }
    if rng.chance(40) {
        field["placeholder"] = json!("Write here");
    }
    let unseen = rng.chance(10);
    let max = rng.chance(15).then(|| {
        let already = held.chars().count();
        already + rng.below(wanted.chars().count() + 2)
    });
    field["input"] = json!({"shows": if unseen {"nothing"} else {"text"}, "max": max});
    let what = format!("seed {seed}: {held:?} + {wanted:?}, {field}, {faults:?}");
    let typing = json!({"thought": "t", "action": "type", "element": "@Entry", "text": wanted});
    let silent = !faults.no_answer.is_empty();
    let r = run(
        forms(field, &held),
        faults,
        &format!("Enter {wanted}"),
        &[typing.to_string(), done("Entered")],
    );
    let what = format!("{what}\n{}", r.transcript());

    // What the owner had written stands there, untouched, whatever happened behind it.
    let now = text(&r);
    let behind = now
        .strip_prefix(held.as_str())
        .unwrap_or_else(|| panic!("the owner's text: {what}"));
    // Never twice, not even in part: a beginning, or a wrong end that is told.
    assert!(
        behind.chars().count() <= wanted.chars().count() + "somethingelse".len(),
        "{what}"
    );
    assert!(typed(&r).len() <= 1 + 8, "{what}");
    let told = told(&r);
    let line = typing_line(told).unwrap_or_else(|| panic!("no step: {what}"));
    if line.contains("the text is in the field already") {
        assert_eq!((now, held.trim()), (held.as_str(), wanted.trim()), "{what}");
        return;
    }
    // "ok" means that it is there, unless the line says that nobody could look.
    // (Capitals, which the keyboard sets by itself, and a second space are no difference.)
    let ok = line.contains("-> ok");
    let plain = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let there = plain(behind) == plain(&wanted);
    if ok && !line.contains("could not be checked") {
        assert!(there, "told ok: {behind:?}, {what}");
    }
    if !there && !silent {
        assert!(
            !ok || line.contains("could not be checked"),
            "nobody was told: {line}\n{what}"
        );
        assert_ne!(r.outcome.status, OutcomeStatus::Success, "claimed: {what}");
    }
}

/// The owner's text is never touched, a text is never typed twice, and "ok" is true.
/// `TYPING_SEEDS` runs more of them.
#[test]
fn whatever_happens_the_text_is_there_or_the_model_knows() {
    let seeds = std::env::var("TYPING_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(400);
    for seed in 1..=seeds {
        anything(seed);
    }
}

/// A number typed into a field that writes it its own way, while the keyboard loses some of it:
/// "ok" means that every digit is there, in order, and nothing but the field's own signs with
/// it. Else the model is told, and what is right of it stays.
fn any_number(seed: u64) {
    let mut rng = Rng(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) | 1);
    let format = *rng.one(&["phone", "card", "date", "iban"]);
    let digits = |rng: &mut Rng, n: usize| -> String {
        (0..n)
            .map(|_| char::from_digit(u32::try_from(rng.below(10)).unwrap(), 10).unwrap())
            .collect()
    };
    let bare = match format {
        "phone" => digits(&mut rng, 10),
        "card" => digits(&mut rng, 16),
        "date" => format!(
            "{:02}{:02}20{}",
            1 + rng.below(12),
            1 + rng.below(28),
            digits(&mut rng, 2)
        ),
        _ => format!("DE{}", digits(&mut rng, 20)),
    };
    // As a person or a model writes it: with signs of its own, or without.
    let wanted = match (format, rng.below(3)) {
        ("phone", 0) => format!("{}-{}-{}", &bare[..3], &bare[3..6], &bare[6..]),
        ("card", 0) => format!(
            "{} {} {} {}",
            &bare[..4],
            &bare[4..8],
            &bare[8..12],
            &bare[12..]
        ),
        ("date", 0) => format!("{}/{}/{}", &bare[..2], &bare[2..4], &bare[4..]),
        _ => bare.clone(),
    };
    let faults = match rng.below(3) {
        0 => cut(1 + rng.below(6), 1 + rng.below(9)),
        1 => Faults {
            drop_chars: Some(DropChars {
                every: 2 + rng.below(6),
                times: 1 + rng.below(3),
            }),
            ..Faults::default()
        },
        _ => Faults::default(),
    };
    let field = json!({"input": {"format": format}, "placeholder": "Number"});
    let r = run(
        forms(field, ""),
        faults.clone(),
        &format!("Enter {wanted}"),
        &[entry(&wanted), done("Entered")],
    );
    let what = format!(
        "seed {seed}: {wanted}, {format}, {faults:?}\n{}",
        r.transcript()
    );
    let plain = |s: &str| -> String { s.chars().filter(char::is_ascii_alphanumeric).collect() };
    let line = typing_line(told(&r));
    let ok = line.is_some_and(|l| l.contains("-> ok"));
    let right = plain(text(&r)) == bare;
    assert_eq!(ok, right, "{line:?}, {what}");
    assert_eq!(r.outcome.status == OutcomeStatus::Success, right, "{what}");
    assert!(typed(&r).len() <= 1 + 8, "{what}");
}

#[test]
fn a_formatted_number_is_right_or_the_model_knows() {
    let seeds = std::env::var("TYPING_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    for seed in 1..=seeds {
        any_number(seed);
    }
}

/// A model that reads what it is told: waits when nobody knows, clears a field that shows
/// something else, presses Return when only that is missing.
struct Careful {
    wanted: String,
    waited: bool,
    tries: usize,
}

impl Model for Careful {
    fn generate(&mut self, request: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let user = &request.user;
        let last = user.lines().rfind(|l| l.contains(" -> "));
        // The input's row as the conversation last told it.
        let row = |l: &str| {
            let row = l.strip_prefix("now ").unwrap_or(l).to_owned();
            (row.starts_with('[') && row.contains(" \"Entry\"")).then_some(row)
        };
        let said = request.turns.iter().map(|t| &t.user).chain([user]);
        let entry = said.flat_map(|t| t.lines()).rev().find_map(row);
        let holds = entry
            .as_deref()
            .and_then(|l| l.split_once(" value=\""))
            .and_then(|(_, v)| v.rsplit_once('"'))
            .map(|(v, _)| v.replace("\\\"", "\""));
        let unknown = last.is_some_and(|l| l.contains("no answer")) && !self.waited;
        self.waited = unknown;
        self.tries += 1;
        let text = if user.contains("\"Sent: ") {
            done("Sent")
        } else if self.tries > 12 {
            fail("it does not work")
        } else if unknown {
            r#"{"action":"wait","ms":3000}"#.to_owned()
        } else {
            let number = resolve_reference("Entry", &current_lines(request)).unwrap_or(1);
            let step = |action: &str, text: &str| json!({"action": action, "element": number, "text": text, "submit": true});
            let plain = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
            match holds {
                None => step("type", &self.wanted).to_string(),
                Some(v) if plain(&v) == plain(&self.wanted) => step("type", "").to_string(),
                Some(_) => json!({"action": "clear", "element": number}).to_string(),
            }
        };
        Ok(ModelOutput { text })
    }
}

fn sent_once(seed: u64) {
    let mut rng = Rng(seed.wrapping_mul(0xA24B_AED4_963E_E407) | 1);
    let n = 1 + rng.below(4);
    let wanted: Vec<&str> = (0..n).map(|_| *rng.one(&WORDS)).collect();
    let wanted = wanted.join(" ");
    let mut faults = match rng.below(4) {
        0 => cut(rng.below(6), 1 + rng.below(4)),
        1 => Faults {
            drop_chars: Some(DropChars {
                every: 2 + rng.below(4),
                times: 1 + rng.below(4),
            }),
            ..Faults::default()
        },
        _ => Faults::default(),
    };
    for _ in 0..rng.below(3) {
        faults.no_answer.push(NoAnswer {
            act: rng.below(8),
            done_after_ms: *rng.one(&[Some(300), Some(18_000), None]),
        });
    }
    // (A field without a placeholder that shows nothing may just not say what it holds.)
    let mut field = sends_on_return();
    field["placeholder"] = json!("Message");
    let mut setup = RunSetup {
        faults: faults.clone(),
        ..setup(ObserveMode::Structured)
    };
    setup.approved_apps.push(FORMS.to_owned());
    let mut apps = builtin_apps().unwrap();
    apps.push(forms(field, ""));
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.set_faults(faults.clone());
    phone.launch("forms").unwrap();
    let session = setup.session(&phone, "t", &format!("Send {wanted}"), MemoryStore::new());
    let mut model = Careful {
        wanted: wanted.clone(),
        waited: false,
        tries: 0,
    };
    let r = run_with(
        session,
        &mut phone,
        &mut model,
        &mut Human::approve_all(),
        &setup.options,
    );
    let what = format!("seed {seed}: {wanted:?}, {faults:?}\n{}", r.transcript());
    let plain = |s: &str| {
        s.to_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let out: Vec<String> = sent(&r).iter().map(|s| plain(s)).collect();
    if r.outcome.status == OutcomeStatus::Success {
        assert_eq!(out, [plain(&wanted)], "{what}");
    } else {
        assert!(out.is_empty(), "sent, but not told: {what}");
    }
}

/// Whatever fails on the way, the right text goes out exactly once, or nothing does and the
/// task does not say so.
#[test]
fn a_text_is_sent_exactly_once_or_not_at_all() {
    let seeds = std::env::var("TYPING_SEEDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(300);
    for seed in 1..=seeds {
        sent_once(seed);
    }
}
