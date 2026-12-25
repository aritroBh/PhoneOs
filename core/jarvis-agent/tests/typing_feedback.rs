#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What stopped small models while typing, seen in their transcripts on the simulated
//! everyday phone, each shown here on its own:
//!
//! 1. iOS 26 puts search fields and message composers at the bottom. The tap that focuses one
//!    brings up the keyboard, the rows under it leave the list, and the field gets another
//!    number: the core took it for another field and typed nothing.
//! 2. A model that was only told "field now "Nadia"" did not see that its search had listed
//!    results, and searched again.
//! 3. Typing adds to what a field holds, so the second search was for "NadiaNadia" (what Jarvis
//!    itself typed is looked after in `typing.rs`; here: whatever the field holds).

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{keyboard, node, screen, text, IPHONE_SIZE};
use jarvis_proto::{Key, Rect, Role, RunnerCommand, Screen, UiNode};

const ROWS: [&str; 9] = [
    "Nadia Rahman",
    "Power company",
    "Trail weekly",
    "Calendar",
    "Ride receipts",
    "Outdoor shop",
    "Hannah",
    "Dinner app",
    "Bank",
];

/// A field's state: focused, and what it holds.
type Field<'a> = (bool, &'a str);

fn field(label: &str, (focused, value): Field, frame: Rect) -> UiNode {
    let mut f = UiNode::new(Role::SearchField, frame)
        .with_label(label)
        .with_placeholder(label)
        .hittable(true)
        .focused(focused);
    if !value.is_empty() {
        f = f.with_value(value);
    }
    f
}

/// The keyboard of a search field, whose Return key says so by its identifier.
fn search_keyboard() -> UiNode {
    let mut k = keyboard("search");
    k.children.last_mut().unwrap().identifier = Some("Search".into());
    k
}

/// A mail list whose search field stands at the bottom, and over the keyboard while it has
/// the focus. A search leaves the rows that match.
fn mail(search: Field) -> Screen {
    let (focused, query) = search;
    let mut kids = vec![text("Inbox", Rect::new(16.0, 60.0, 200.0, 30.0))];
    let rows = ROWS.iter().filter(|r| r.contains(query));
    for (row, y) in rows.zip((0..).map(|i| 100.0 + 70.0 * f64::from(i))) {
        kids.push(node(Role::Cell, row, Rect::new(0.0, y, 393.0, 70.0)));
    }
    let y = if focused { 450.0 } else { 770.0 };
    kids.push(field("Search", search, Rect::new(16.0, y, 361.0, 44.0)));
    if focused {
        kids.push(search_keyboard());
    }
    app("com.apple.mobilemail", "Mail", kids, focused)
}

fn app(bundle: &str, name: &str, kids: Vec<UiNode>, keyboard: bool) -> Screen {
    let all = IPHONE_SIZE.to_rect();
    let window = UiNode::new(Role::Window, all).with_children(kids);
    let root = UiNode::new(Role::Application, all)
        .with_label(name)
        .with_children(vec![window]);
    screen(bundle, name, root, keyboard)
}

/// A phone with the mail list in front: a tap focuses the search field, typing adds to what it
/// holds, Return searches.
fn phone() -> Phone {
    Phone::new(mail((false, "")), |cmd, s: &Screen| {
        let holds = jarvis_observe::compact(s)
            .elements
            .iter()
            .find(|e| e.role == Role::SearchField)
            .and_then(|e| e.value.clone())
            .unwrap_or_default();
        match cmd {
            RunnerCommand::Tap { .. } => Transition::Go(mail((true, &holds))),
            RunnerCommand::TypeText { text, .. } => {
                Transition::Go(mail((true, &format!("{holds}{text}"))))
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => Transition::Go(mail((false, &holds))),
            _ => Transition::Stay,
        }
    })
}

fn search(number: u32) -> String {
    format!(
        r#"{{"thought":"search","action":"type","element":{number},"text":"Nadia","submit":true}}"#
    )
}

fn typed(r: &Run) -> usize {
    let types = |c: &&RunnerCommand| matches!(c, RunnerCommand::TypeText { .. });
    r.acts.iter().filter(types).count()
}

fn go(phone: Phone, replies: &[&str]) -> Run {
    run(
        config(),
        "Find the mail from Nadia",
        MemoryStore::new(),
        phone,
        Script::model(replies).decisions(&[true; 9]),
    )
}

/// The keyboard hides the rows under it, so the field is number 8 where it was number 11. It
/// is the same field with the focus: the text goes into it, in the same step.
#[test]
fn a_field_that_only_changed_its_number_is_typed_into() {
    let before = index_of(&mail((false, "")), "Search");
    let after = index_of(&mail((true, "")), "Search");
    assert_eq!((before, after), (11, 8), "the keyboard renumbers the field");
    let r = go(phone(), &[&search(before), r#"{"action":"done"}"#]);
    assert_eq!(typed(&r), 1, "{:?}\n{}", r.acts, r.last_user());
    assert_eq!(
        r.infers(),
        2,
        "one decision for the search, one for the end"
    );
    let u = r.last_user();
    assert!(!u.contains("not done"), "{u}");
    // The model reads that the search did something.
    assert!(
        u.contains("-> ok; field now \"Nadia\"; the list changed: 0 new, 8 gone"),
        "{u}"
    );
}

/// The number alone never decides: when the keyboard comes up with the focus in another field
/// that looks the same (the planned one is gone, its twin moved into its line), nothing is
/// typed.
#[test]
fn a_twin_under_the_new_number_gets_nothing() {
    let twins = |focused: bool| {
        let mut kids = vec![text("Inbox", Rect::new(16.0, 60.0, 200.0, 30.0))];
        let rows = if focused { 1 } else { 2 };
        for i in 0..rows {
            let y = 100.0 + 50.0 * f64::from(i);
            let has_focus = focused && i == 0;
            kids.push(field(
                "Search",
                (has_focus, ""),
                Rect::new(16.0, y, 361.0, 44.0),
            ));
        }
        if focused {
            // Something else stands before the twin now, so its raw node is another one.
            kids.insert(
                1,
                node(Role::Button, "Cancel", Rect::new(300.0, 60.0, 80.0, 30.0)),
            );
            kids.push(keyboard("search"));
        }
        app("com.apple.mobilemail", "Mail", kids, focused)
    };
    let first = index_of(&twins(false), "Search");
    let moved = move |cmd: &RunnerCommand, _: &Screen| match cmd {
        RunnerCommand::Tap { .. } => Transition::Go(twins(true)),
        _ => Transition::Stay,
    };
    let r = go(
        Phone::new(twins(false), moved),
        &[&search(first), r#"{"action":"fail","reason":"stop"}"#],
    );
    assert_eq!(typed(&r), 0, "{:?}", r.acts);
    let u = r.last_user();
    assert!(u.contains("the focus was not in that field"), "{u}");
}

fn returns(r: &Run) -> usize {
    let press = |c: &&RunnerCommand| {
        matches!(
            c,
            RunnerCommand::PressKey {
                key: Key::Return,
                ..
            }
        )
    };
    r.acts.iter().filter(press).count()
}

/// The same text again: the field keeps what it holds, whether Return was asked for or not, and
/// the model is told. Another text is typed as before.
#[test]
fn a_text_the_field_already_holds_is_not_typed_again() {
    let again = index_of(&mail((false, "Nadia")), "Search");
    let r = go(
        phone(),
        &[&search(11), &search(again), r#"{"action":"done"}"#],
    );
    assert_eq!((typed(&r), returns(&r)), (1, 2), "{:?}", r.acts);
    let u = r.last_user();
    assert!(
        u.contains("the text was in the field already, so it was not typed again"),
        "{u}"
    );

    let only_typed = |number: u32| search(number).replace("true", "false");
    let up = index_of(&mail((true, "Nadia")), "Search");
    let twice = [&*only_typed(11), &*only_typed(up), r#"{"action":"done"}"#];
    let r = go(phone(), &twice);
    assert_eq!((typed(&r), returns(&r)), (1, 0), "{:?}", r.acts);
    let u = r.last_user();
    assert!(u.contains("-> ok; the text is in the field already"), "{u}");

    let more = search(again).replace("Nadia", "Rahman");
    let r = go(phone(), &[&search(11), &more, r#"{"action":"done"}"#]);
    assert_eq!(typed(&r), 2, "{:?}", r.acts);
}

/// The field holds the text before Jarvis typed anything (the last search is still there): it
/// is entered, not doubled.
#[test]
fn a_text_that_was_there_before_is_entered_as_it_is() {
    let mut p = phone();
    p.screen = mail((false, "Nadia"));
    let number = index_of(&p.screen, "Search");
    let r = go(p, &[&search(number), r#"{"action":"done"}"#]);
    assert_eq!((typed(&r), returns(&r)), (0, 1), "{:?}", r.acts);
}

/// The list follows the typing, so Return only puts the keyboard away. A search for a word the
/// owner did not say is asked first, and was then told as a message that was not sent ("tap
/// the send button").
#[test]
fn a_search_is_not_told_as_an_unsent_message() {
    let other = search(11).replace("Nadia", "Rahman");
    let r = go(phone(), &[&other, r#"{"action":"done"}"#]);
    assert_eq!((typed(&r), returns(&r)), (1, 1), "{:?}", r.acts);
    assert!(!r.confirms.is_empty(), "the word is not the owner's");
    let u = r.last_user();
    assert!(!u.contains("sent"), "{u}");
    assert!(
        u.contains("-> ok; field now \"Rahman\"; the list changed: 0 new, 8 gone"),
        "{u}"
    );
}
