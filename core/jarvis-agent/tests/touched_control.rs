#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The control a tap reaches is the one it was judged for: review pass 42 B
//! (`docs/reviews/2026-12-25/pass42-controls.md`). The trees are read the way a session reads
//! them: the listing, the gate, the tap point.

mod common;

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact_view, CompactView};
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{CompactScreen, Element, Point, Role, RunnerCommand, Screen, UiNode};
use jarvis_safety::{point_is_clear, tap_spot, Covered, ScreenTree};

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

fn tree(v: &CompactView) -> ScreenTree<'_> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    }
}

fn element(v: &CompactView, label: &str) -> Element {
    let e = v.screen.elements.iter().find(|e| e.label == label);
    e.unwrap_or_else(|| panic!("no element {label:?}: {:#?}", v.screen.elements))
        .clone()
}

/// Where the tap for the element labelled `label` goes.
fn spot(s: &Screen, label: &str) -> Result<Point, Covered> {
    let v = compact_view(s);
    tap_spot(&element(&v, label), &v.screen, Some(&tree(&v)), None)
}

/// Whether a drag may start at `p` on the element labelled `label`.
fn drag_from(s: &Screen, label: &str, p: Point) -> Result<(), Covered> {
    let v = compact_view(s);
    point_is_clear(p, &element(&v, label), &v.screen, Some(&tree(&v)))
}

fn app(children: Vec<UiNode>) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        app_root("Shop", children),
        false,
    )
}

/// A whole session whose model does `action` ("tap", "long_press") on `label` and then ends:
/// what it asked, and where the runner touched the screen.
fn session(s: &Screen, action: &str, label: &str) -> (Vec<String>, Vec<(f64, f64)>) {
    let reply = format!(
        "{{\"action\":\"{action}\",\"element\":{},\"duration_ms\":800}}",
        element(&compact_view(s), label).index
    );
    let r = run(
        config(),
        "help me with this screen",
        MemoryStore::new(),
        Phone::still(s.clone()),
        Script::model(&[&reply, "{\"action\":\"done\",\"summary\":\"ok\"}"]),
    );
    let taps = r.acts.iter().filter_map(|c| match c {
        RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => Some((*x, *y)),
        _ => None,
    });
    (
        r.confirms.iter().map(|c| c.summary.clone()).collect(),
        taps.collect(),
    )
}

/// A kind of view the core has no word for, as most groups of a real tree are.
fn group(frame: jarvis_proto::Rect, children: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Other("Other".to_owned()), frame).with_children(children)
}

/// A list row as UIKit and SwiftUI report it: a cell without a label around its texts.
fn row(y: f64, words: &[&str]) -> UiNode {
    let texts = words.iter().enumerate().map(|(i, w)| {
        let width = 8.0 * w.chars().count() as f64;
        text(w, rect(32.0, y + 6.0 + 20.0 * i as f64, width, 18.0))
    });
    UiNode::new(Role::Cell, rect(16.0, y, 361.0, 50.0))
        .hittable(true)
        .with_children(texts.collect())
}

/// Such a row with an information button at its end: only its texts are listed.
fn row_with_button(y: f64, words: &[&str]) -> UiNode {
    let mut row = row(y, words);
    let more = node(Role::Button, "More Info", rect(330.0, y + 10.0, 30.0, 30.0));
    row.children.push(more);
    row
}

fn list(role: Role, frame: jarvis_proto::Rect, rows: Vec<UiNode>) -> UiNode {
    UiNode::new(role, frame).with_children(rows)
}

const PAGE: jarvis_proto::Rect = rect(0.0, 100.0, 393.0, 700.0);

// ------------------------------------------------------------------ rows over a control (P42B-1)

/// Another list lies over the button: the recipients a mail app suggests, over "Subject".
fn suggestions(under: UiNode) -> Screen {
    let rows = vec![
        row(560.0, &["Archive"]),
        row(610.0, &["Delete all"]),
        row(660.0, &["Send"]),
    ];
    app(vec![
        under,
        list(Role::Table, rect(16.0, 560.0, 361.0, 200.0), rows),
    ])
}

/// 576 of the 798 rows listed from the recorded screens have no label of their own.
#[test]
fn a_row_over_a_control_takes_its_tap() {
    let s = suggestions(node(Role::Button, "Back", rect(16.0, 612.0, 361.0, 46.0)));
    let v = compact_view(&s);
    let delete = element(&v, "Delete all");
    assert_eq!(delete.role, Role::Cell);
    // The refusal names the row by its words.
    let by = jarvis_safety::CoveredBy::Control(delete.index);
    assert_eq!(spot(&s, "Back").map_err(|c| c.by), Err(by));
    // The model is told, by the same rule.
    let back = element(&v, "Back");
    assert!(v.screen.cues.cover_of(back.index).is_some());
}

#[test]
fn a_row_over_a_control_takes_its_tap_in_a_session() {
    let s = suggestions(node(Role::Button, "Back", rect(16.0, 612.0, 361.0, 46.0)));
    for action in ["tap", "long_press"] {
        let (questions, at) = session(&s, action, "Back");
        assert!(at.is_empty(), "{action} at {at:?}, asked {questions:?}");
    }
}

/// The same with two lists over each other: the one listed last lies on top, whether its rows
/// are listed or, for a button in them, only their texts.
#[test]
fn a_list_over_a_list() {
    for upper in [row, row_with_button] {
        let s = app(vec![
            list(
                Role::Table,
                PAGE,
                vec![
                    row(100.0, &["General"]),
                    row(160.0, &["Notes"]),
                    row_with_button(220.0, &["Sounds"]),
                ],
            ),
            list(
                Role::Table,
                PAGE,
                vec![
                    upper(100.0, &["Cancel"]),
                    upper(160.0, &["Delete all"]),
                    upper(220.0, &["Send"]),
                ],
            ),
        ]);
        for under in ["General", "Notes", "Sounds"] {
            let at = spot(&s, under);
            assert!(at.is_err(), "the tap for {under} goes to {at:?}");
        }
        for over in ["Cancel", "Delete all", "Send"] {
            let at = spot(&s, over);
            assert!(at.is_ok(), "{over} lies on top: {at:?}");
        }
    }
}

/// The contact card of iOS 27: a tap on the monogram's group lay on the row "Rolf Brandt".
#[test]
fn a_tap_on_a_group_lands_on_no_row() {
    let s = ios::capture("ios27_tasks/contact-card-at-first");
    let card = element(&compact_view(&s), "Rolf Brandt");
    let at = spot(&s, "RB");
    assert!(
        !at.is_ok_and(|p| card.frame.contains(p)),
        "the tap for \"RB\" goes to {at:?}, on the row {:?}",
        card.label
    );
    // Nor on a row in it that is not listed, for the button it holds. (A drag may start there:
    // it moves the group.)
    let rows = (0..14).map(|i| row_with_button(100.0 + 50.0 * f64::from(i), &["Old mails"]));
    let table = list(Role::Table, PAGE, rows.collect());
    let s = app(vec![group(PAGE, vec![table]).with_label("Photos")]);
    let at = spot(&s, "Photos");
    let beside = |p: Point| !(16.0..377.0).contains(&p.x);
    assert!(at.is_err() || at.is_ok_and(beside), "{at:?}");
    assert_eq!(drag_from(&s, "Photos", Point::new(250.0, 425.0)), Ok(()));
}

/// The buttons a swiped row shows are listed after the rows and lie over them: a row listed
/// before a control covers it as little as it did.
#[test]
fn the_buttons_of_a_swiped_row_stay_free() {
    let list = list(Role::Table, PAGE, vec![row(300.0, &["Old mails"])]);
    let delete = node(Role::Button, "Delete", rect(270.0, 300.0, 107.0, 50.0));
    let s = app(vec![list, delete.clone()]);
    assert_eq!(spot(&s, "Delete"), Ok(delete.frame.center()));
}

/// A row covers what it lies over by what it holds. One that holds nothing to see or to press is
/// a container like any other (the top of a contact's card on iOS 27).
#[test]
fn a_row_that_holds_nothing_covers_nothing() {
    let at = rect(16.0, 612.0, 361.0, 46.0);
    let over = |inside: Vec<UiNode>| {
        let row = UiNode::new(Role::Cell, at).with_children(vec![group(at, inside)]);
        app(vec![node(Role::Button, "Back", at), row])
    };
    assert_eq!(spot(&over(vec![]), "Back"), Ok(at.center()));
    let picture = UiNode::new(Role::Image, rect(20.0, 616.0, 30.0, 30.0));
    let words = text("Notes", rect(60.0, 616.0, 60.0, 30.0));
    for inside in [picture, words] {
        assert!(
            spot(&over(vec![inside.clone()]), "Back").is_err(),
            "{inside:?}"
        );
    }
}

/// A control over the other one, whatever its role, takes the point, in either order.
#[test]
fn a_control_over_a_control() {
    for role in [
        Role::Button,
        Role::Link,
        Role::Switch,
        Role::Tab,
        Role::TextField,
        Role::Cell,
    ] {
        for (first, second) in [("Back", "Delete all"), ("Delete all", "Back")] {
            let at = rect(16.0, 600.0, 361.0, 50.0);
            let s = app(vec![
                node(role.clone(), first, at),
                node(role.clone(), second, at),
            ]);
            for label in [first, second] {
                let at = spot(&s, label);
                assert!(at.is_err(), "{role:?} {label:?}: {at:?}");
            }
        }
    }
}

// ------------------------------------------------------------------ what floats (P42B-16)

/// A page that fills the screen with one button in it, and something the app draws over it.
fn floating(over: UiNode) -> Screen {
    let delete = node(Role::Button, "Delete all", rect(0.0, 600.0, 393.0, 60.0));
    app(vec![list(Role::Table, PAGE, vec![delete]), over])
}

/// iOS gives a text, a picture and a group no touches: they go through to the page. (So does a
/// drag, which moves the page.)
#[test]
fn what_takes_no_taps_floats_over_nothing() {
    let at = rect(100.0, 615.0, 200.0, 30.0);
    let mut open = Vec::new();
    for over in [
        text("Updated just now", at),
        UiNode::new(Role::Image, at).with_label("Sun"),
        group(at, Vec::new()).with_label("Weather, 21 degrees"),
    ] {
        let label = over.label.clone().unwrap();
        let s = floating(over);
        if let Ok(p) = spot(&s, &label) {
            open.push(format!("{label:?} at {p:?}, on the button \"Delete all\""));
        }
        assert_eq!(drag_from(&s, &label, at.center()), Ok(()));
    }
    assert!(open.is_empty(), "{open:#?}");
}

/// iOS gives a control no touches where it sticks out of the view that holds it. "Back" stands
/// above its bar here, over the page.
#[test]
fn a_control_outside_its_container_floats_over_nothing() {
    let back = node(Role::Button, "Back", rect(100.0, 615.0, 200.0, 30.0));
    let bar = group(rect(0.0, 670.0, 393.0, 60.0), vec![back.clone()]);
    let at = spot(&floating(bar), "Back");
    assert!(at.is_err(), "the tap for Back goes to {at:?}");
    // The model is told, by the same rule.
    let bar = group(rect(0.0, 670.0, 393.0, 60.0), vec![back]);
    let v = compact_view(&floating(bar));
    let index = element(&v, "Back").index;
    assert!(v.screen.cues.cover_of(index).is_some());
}

#[test]
fn what_takes_no_taps_floats_over_nothing_in_a_session() {
    let s = floating(text("Updated just now", rect(100.0, 615.0, 200.0, 30.0)));
    for action in ["tap", "long_press"] {
        let (questions, at) = session(&s, action, "Updated just now");
        assert!(at.is_empty(), "{action} at {at:?}, asked {questions:?}");
    }
}

/// What takes the tap itself still floats over the page (OBS-6): a button, and the text of a
/// row, whose tap is the row's.
#[test]
fn what_takes_taps_floats_over_a_page() {
    let at = rect(100.0, 615.0, 200.0, 30.0);
    let compose = node(Role::Button, "Compose", at);
    assert_eq!(spot(&floating(compose), "Compose"), Ok(at.center()));
    let suggested = list(
        Role::Table,
        rect(16.0, 600.0, 361.0, 100.0),
        vec![row_with_button(605.0, &["Anna Miller"])],
    );
    let at = spot(&floating(suggested), "Anna Miller");
    assert!(at.is_ok(), "{at:?}");
}
