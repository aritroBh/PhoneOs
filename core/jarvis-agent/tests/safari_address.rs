#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! REAL-3, a real model on iOS 27.2 (run `51685546007`): `clear` never worked in Safari's
//! address field. The tap that puts the caret at the end of the text also opens or closes iOS's
//! edit menu ("Cut, Copy …" for marked text, "Select, Select All …" for a caret). The menu adds
//! nodes to the tree before the field, so the field stood at another place of the tree than when
//! the step was planned: Jarvis took it for another field, refused, and tried again, until the
//! run gave up after four refusals.
//!
//! Now a field that is the only one of its name before and after the tap, in the same app and
//! with the focus in it, is the same field. What must still be refused is here too: a page that
//! swaps the field for another one of the same name between the question and the tap, two fields
//! of one name, another site, a focus that went elsewhere.

mod common;

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact, compact_view};
use jarvis_proto::{
    AppInfo, CompactScreen, Effect, Element, Event, Key, ModelOutput, Observation, OutcomeStatus,
    Role, RunnerCommand, RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, UiNode,
};

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

const SAFARI: &str = "com.apple.mobilesafari";
/// What the address field held in the run.
const HELD: &str = "127.0.0.1:60182/kettles";
const DONE: &str = r#"{"action":"done"}"#;
const STOP: &str = r#"{"action":"fail","reason":"stop"}"#;

/// Applies `f` to every node of the tree.
fn edit(n: &mut UiNode, f: &mut impl FnMut(&mut UiNode)) {
    f(n);
    for c in &mut n.children {
        edit(c, f);
    }
}

/// What iOS shows over the focused address field; a tap in the field goes on to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Menu {
    /// No menu.
    Closed,
    /// The text is marked: "Cut, Copy, AutoFill, Translate".
    Marked,
    /// The caret is in the text: "Select, Select All, AutoFill".
    Caret,
}

impl Menu {
    /// The recorded screen, with `held` in the address field.
    fn screen(self, held: &str) -> Screen {
        let mut s = ios::capture(match self {
            Menu::Closed => "ios27_tasks/safari-address-focused-later",
            Menu::Marked => "ios27_tasks/safari-address-edit-menu",
            Menu::Caret => "ios27_tasks/safari-address-caret-menu",
        });
        edit(&mut s.root, &mut |n| {
            if n.identifier.as_deref() == Some("URL") {
                n.value = (!held.is_empty()).then(|| held.to_owned());
            }
        });
        s
    }

    fn after_a_tap(self) -> Self {
        match self {
            Menu::Closed => Menu::Marked,
            Menu::Marked => Menu::Caret,
            Menu::Caret => Menu::Closed,
        }
    }
}

/// The recorded Safari: a tap in its address field changes the menu, a Delete takes the marked
/// text or one character and closes the menu, typing does the same.
fn safari(start: Menu) -> Phone {
    let (mut menu, mut held) = (start, HELD.to_owned());
    Phone::new(start.screen(HELD), move |cmd, _| {
        match cmd {
            RunnerCommand::Tap { .. } => menu = menu.after_a_tap(),
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } => {
                if menu == Menu::Marked {
                    held.clear();
                } else {
                    held.pop();
                }
                menu = Menu::Closed;
            }
            RunnerCommand::TypeText { text, .. } => {
                if menu == Menu::Marked {
                    held.clear();
                }
                held.push_str(text);
                menu = Menu::Closed;
            }
            _ => return Transition::Stay,
        }
        Transition::Go(menu.screen(&held))
    })
}

fn cfg() -> SessionConfig {
    let mut c = config();
    c.known_apps.push(AppInfo::new(SAFARI, "Safari"));
    c
}

fn address(s: &Screen) -> Element {
    let c = compact(s);
    let field = c.elements.iter().find(|e| e.label == "Address");
    field.expect("an address field").clone()
}

fn count(r: &Run, f: impl Fn(&RunnerCommand) -> bool) -> usize {
    r.acts.iter().filter(|a| f(a)).count()
}

fn is_tap(c: &RunnerCommand) -> bool {
    matches!(c, RunnerCommand::Tap { .. })
}

fn is_text(c: &RunnerCommand) -> bool {
    matches!(c, RunnerCommand::TypeText { .. })
}

// ---- the recorded screens -------------------------------------------------------------------

/// What the recorded screens have in common and what not: one address field with the focus, the
/// same by name, place among its kind and content, at three places of the tree and under three
/// numbers.
#[test]
fn the_edit_menu_moves_the_address_field_in_the_tree() {
    let seen: Vec<(u32, u32, u64)> = [Menu::Closed, Menu::Marked, Menu::Caret]
        .iter()
        .map(|m| {
            let v = compact_view(&m.screen(HELD));
            let e = v.screen.elements.iter().find(|e| e.label == "Address");
            let e = e.unwrap();
            assert!(e.focused && !v.twins.contains(&e.index), "{m:?}");
            assert_eq!(e.value.as_deref(), Some(HELD), "{m:?}");
            (e.index, v.sources[e.index as usize - 1], e.fingerprint)
        })
        .collect();
    let [(n1, at1, f1), (n2, at2, f2), (n3, at3, f3)] = seen[..] else {
        panic!("{seen:?}")
    };
    assert!(f1 == f2 && f2 == f3, "{seen:?}");
    assert!(at1 != at2 && at2 != at3 && at1 != at3, "{seen:?}");
    assert!(n1 != n2 && n2 != n3 && n1 != n3, "{seen:?}");
}

/// The run's failure: `clear` in the address field with the menu closed, with "Cut, Copy" open
/// and with "Select, Select All" open. One step empties the field in each case.
#[test]
fn clear_empties_the_address_field_whatever_its_tap_does_to_the_menu() {
    for start in [Menu::Closed, Menu::Marked, Menu::Caret] {
        let r = run(
            cfg(),
            "Empty the address field",
            MemoryStore::new(),
            safari(start),
            Script::model(&[r#"{"action":"clear","element":"@Address"}"#, DONE])
                .decisions(&[true; 9]),
        );
        let u = r.last_user();
        assert_eq!(address(&r.screen).value, None, "{start:?}: {u}");
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{start:?}: {u}");
        assert_eq!(count(&r, is_tap), 1, "{start:?}: {:?}", r.acts);
        assert_eq!(r.infers(), 2, "{start:?}: one reply to clear, one to end");
        assert!(!u.contains("not done"), "{start:?}: {u}");
    }
}

// ---- what stays refused ---------------------------------------------------------------------

/// The recorded web form (iOS 26.5): "Full name", "Email address", "Send form".
fn form() -> Screen {
    ios::capture("ios26_probes3/run147-safari-form-05-tree")
}

fn is_full_name(n: &UiNode) -> bool {
    n.role == Role::TextField && n.label.as_deref() == Some("Full name")
}

/// Puts `before` in front of the first field "Full name", among the same children.
fn put_before_the_field(s: &mut Screen, before: Vec<UiNode>) {
    edit(&mut s.root, &mut |n| {
        if let Some(at) = n.children.iter().position(is_full_name) {
            n.children.splice(at..at, before.iter().cloned());
        }
    });
}

/// The form after its script took "Full name" away and put another field of that name there:
/// one nameless node more stands before it, just as an edit menu's do.
fn swapped() -> Screen {
    let mut s = form();
    let nameless = UiNode::new(Role::Other("Other".into()), Default::default());
    put_before_the_field(&mut s, vec![nameless]);
    s
}

/// `s` with the focus in the first field named `name`.
fn focus(mut s: Screen, name: &str) -> Screen {
    let mut left = 1;
    edit(&mut s.root, &mut |n| {
        let it = n.role == Role::TextField && n.label.as_deref() == Some(name) && left == 1;
        n.focused = it;
        left -= i32::from(it);
    });
    s
}

/// (The caption over the field has the same words, so the field is the second of them.)
const TYPE_NAME: &str = r#"{"action":"type","element":"@Full name#2","text":"Ada Lovelace"}"#;

/// Types into "Full name" of the recorded form; its focusing tap leads to `after`.
fn type_name(before: Screen, after: Screen) -> Run {
    let mut phone = Phone::new(before, move |cmd, s: &Screen| match cmd {
        RunnerCommand::Tap { .. } => Transition::Go(after.clone()),
        _ => {
            let mut s = s.clone();
            edit_focused(&mut s, cmd);
            Transition::Go(s)
        }
    });
    phone.auto_focus = false;
    let script = Script::model(&[TYPE_NAME, STOP]).decisions(&[true; 9]);
    run(cfg(), "Fill in my name", MemoryStore::new(), phone, script)
}

/// What the two forms have in common: the swapped field cannot be told from the first one by
/// its name, only by its place in the tree.
#[test]
fn a_swapped_field_differs_only_by_its_place_in_the_tree() {
    let at = |s: &Screen| {
        let v = compact_view(s);
        let e = v
            .screen
            .elements
            .iter()
            .find(|e| e.role == Role::TextField && e.label == "Full name");
        let e = e.unwrap().clone();
        assert!(!v.twins.contains(&e.index));
        (e.fingerprint, v.sources[e.index as usize - 1])
    };
    let (a, b) = (at(&form()), at(&swapped()));
    assert_eq!(a.0, b.0);
    assert_ne!(a.1, b.1);
}

/// A page that swaps the field for another one of the same name between the question and the
/// tap: the owner's yes was for the field they saw. Nothing is tapped and nothing is typed on
/// it; the model is asked again.
#[test]
fn a_field_swapped_between_the_question_and_the_tap_gets_nothing() {
    let step = |after_the_yes: Screen| {
        let mut session = Session::new(
            cfg(),
            TaskSpec::new("t", "Fill in my name"),
            MemoryStore::new(),
        );
        let (mut shown, mut event) = (form(), Event::Start);
        let (mut acts, mut questions, mut replies) = (Vec::new(), Vec::new(), 0);
        for now in 0..40 {
            event = match session.step(TimedEvent::new(1_000 + 50 * now, event)) {
                Effect::Observe { .. } => Event::Observed(Observation::new(shown.clone())),
                Effect::Infer(request) if replies > 0 => return (acts, questions, request.user),
                Effect::Infer(_) => {
                    replies += 1;
                    let text = by_name(TYPE_NAME, &shown);
                    Event::ModelOutput(ModelOutput { text })
                }
                Effect::Confirm(q) => {
                    questions.push(q.summary);
                    shown = after_the_yes.clone();
                    Event::phone_decision(true)
                }
                Effect::Act(cmd) => {
                    if matches!(cmd, RunnerCommand::Tap { .. }) {
                        shown = focus(shown, "Full name");
                    }
                    edit_focused(&mut shown, &cmd);
                    acts.push(cmd);
                    Event::ActResult(RunnerResult::ok())
                }
                other => panic!("{other:?}"),
            };
        }
        panic!("no second reply was asked for: {acts:?}");
    };
    // The same page: one question, the tap, the text.
    let (acts, questions, _) = step(form());
    assert_eq!(questions.len(), 1, "{questions:?}");
    assert_eq!(acts.iter().filter(|a| is_text(a)).count(), 1, "{acts:?}");
    let (acts, questions, told) = step(swapped());
    assert_eq!(questions.len(), 1, "{questions:?}");
    assert!(!acts.iter().any(|a| is_tap(a) || is_text(a)), "{acts:?}");
    assert!(told.contains("not done"), "{told}");
}

/// With two fields of one name only the place in the tree says which one is meant, so there the
/// old rule stays: a page that answers the tap with a second "Full name", the focus in it, gets
/// nothing. Nor does one that had two and shows one of them elsewhere.
#[test]
fn of_two_fields_with_one_name_the_place_in_the_tree_decides() {
    let hint = UiNode::new(Role::Other("Other".into()), Default::default());
    let mut found = None;
    edit(&mut form().root, &mut |n| {
        if is_full_name(n) {
            found = Some(n.clone());
        }
    });
    let twin = found.unwrap();
    let mut two = form();
    put_before_the_field(&mut two, vec![hint.clone(), twin.clone()]);
    let r = type_name(form(), focus(two, "Full name"));
    assert_eq!(count(&r, is_text), 0, "{:?}", r.acts);
    let u = r.last_user();
    assert!(u.contains("the focus was not in that field"), "{u}");

    let mut two = form();
    put_before_the_field(&mut two, vec![twin]);
    let r = type_name(two, focus(swapped(), "Full name"));
    assert_eq!(count(&r, is_text), 0, "{:?}", r.acts);
    let u = r.last_user();
    assert!(u.contains("the focus was not in that field"), "{u}");
}

/// The only field of its name at another place of the tree counts as the planned one only with
/// the focus in it, in a tree that is whole, in the app and on the site the step was decided for.
#[test]
fn a_field_of_the_same_name_elsewhere_gets_nothing() {
    // The page put something before its field and gave the focus to it: typed at once.
    let here = type_name(form(), focus(swapped(), "Full name"));
    assert_eq!(count(&here, is_text), 1, "{:?}", here.acts);
    assert_eq!(here.infers(), 2, "one reply to type, one to end");

    let mut other_site = focus(swapped(), "Full name");
    edit(&mut other_site.root, &mut |n| {
        if n.identifier.as_deref() == Some("TabBarItemTitle") {
            n.value = Some("evil.example".into());
        }
    });
    let mut other_app = focus(swapped(), "Full name");
    other_app.app_bundle_id = "com.example.shop".into();
    // A tree that was cut may hold a second field of that name in the part that is missing.
    let mut cut = focus(swapped(), "Full name");
    cut.tree_cut = true;
    for (what, after, why) in [
        ("no focus", swapped(), "the focus was not in that field"),
        (
            "the focus in another field",
            focus(swapped(), "Email address"),
            "the focus was not in that field",
        ),
        ("a cut tree", cut, "the focus was not in that field"),
        ("another site", other_site, "the page changed"),
        ("another app", other_app, "the page changed"),
    ] {
        let r = type_name(form(), after);
        assert_eq!(count(&r, is_text), 0, "{what}: {:?}", r.acts);
        assert_eq!(count(&r, is_tap), 1, "{what}: {:?}", r.acts);
        let u = r.last_user();
        assert!(u.contains(why), "{what}: {u}");
    }
}

/// The places a step was decided on: one that is gone after the focusing tap is no reason to
/// stop. In the contact picker what is typed goes to the picker and to the app under it; when
/// the picker's own list has left the tree, the field is the app's alone, which the owner
/// allowed too. (That a new place stops the step is above, and in `pass30_fixes.rs`.)
#[test]
fn a_place_that_is_gone_after_the_tap_does_not_stop_the_step() {
    let picker = |list: bool| {
        let mut s = ios::capture("ios26_probes3/p2-pickers-05-contact-picker-tree");
        s.app_bundle_id = "com.example.shop".into();
        edit(&mut s.root, &mut |n| {
            if !list && n.identifier.as_deref() == Some("ContactsListView") {
                n.identifier = None;
            }
            // The backdrop of a presented sheet, three screens wide: with it on the screen the
            // picker still counts as there.
            if !list && n.frame.width > 1_000.0 {
                n.frame = Default::default();
            }
            n.focused = !list && n.role == Role::SearchField;
        });
        s
    };
    let after = picker(false);
    let mut phone = Phone::new(picker(true), move |cmd, s: &Screen| match cmd {
        RunnerCommand::Tap { .. } => Transition::Go(after.clone()),
        _ => {
            let mut s = s.clone();
            edit_focused(&mut s, cmd);
            Transition::Go(s)
        }
    });
    phone.auto_focus = false;
    let reply = r#"{"action":"type","element":"@Search","text":"Kate"}"#;
    let r = run(
        cfg(),
        "Find Kate",
        MemoryStore::new(),
        phone,
        Script::model(&[reply, STOP]).decisions(&[true; 9]),
    );
    assert_eq!(count(&r, is_text), 1, "{:?}\n{}", r.acts, r.last_user());
}
