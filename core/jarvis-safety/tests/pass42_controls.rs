#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Whether a risky control is recognised, by its words and by its place in the tree
//! (`docs/reviews/2026-12-25/pass42-controls.md`), and one that is none.

mod strength;

use jarvis_proto::{Policy, RiskCategory, Role, UiNode};
use jarvis_safety::{evaluate_with, Decision, ScreenSource};
use strength::{node, other, window, Page, FULL};

/// The default gate's category for a tap on `label`, in the tree it stands in.
fn asked(p: &Page, label: &str) -> Option<RiskCategory> {
    let d = evaluate_with(
        &Policy::default(),
        &p.tap(label),
        &p.screen,
        None,
        ScreenSource::Typed,
        Some(&p.tree()),
        &[],
    );
    match d {
        Decision::Allow => None,
        Decision::Confirm(r) => Some(r.category),
        Decision::Deny(d) => panic!("{label:?} refused: {d:?}"),
    }
}

/// Safari's sheet for a date field: "Done" keeps the date. It asked as a deletion, for the
/// "Reset" beside it. (The recorded sheets of iOS 26 and 27 are pinned with all other screens in
/// `jarvis-agent/tests/questions_on_real_screens.rs`.) Only that sheet is meant: anything else
/// with a name in it, or a page that draws one, and "Done" means what stands beside it.
#[test]
fn done_beside_a_date_picker_keeps_the_date() {
    let at = |x: f64, y: f64| [x, y, 80.0, 40.0];
    let button = |l: &str, x: f64| node(Role::Button, l, at(x, 630.0), vec![]);
    let text = |l: &str| node(Role::StaticText, l, at(60.0, 280.0), vec![]);
    let picker = || {
        let day = node(Role::Button, "Sunday, November 1", at(60.0, 360.0), vec![]);
        let other_name = other("DatePicker");
        node(other_name, "", [44.0, 271.0, 300.0, 350.0], vec![day])
    };
    let bar = |kids: Vec<UiNode>| node(Role::Toolbar, "Toolbar", [54.0, 625.0, 280.0, 48.0], kids);
    let both = || vec![button("Reset", 60.0), button("Done", 240.0)];
    let sheet = |kids: Vec<UiNode>| node(Role::Sheet, "", [44.0, 271.0, 300.0, 414.0], kids);
    let page = |kids: Vec<UiNode>| Page::new(vec![window(kids)]);

    let recorded = page(vec![sheet(vec![picker(), bar(both())])]);
    assert_eq!(asked(&recorded, "Done"), None);
    assert_eq!(asked(&recorded, "Reset"), Some(RiskCategory::Delete));

    let mut loose = vec![picker(), bar(vec![button("Reset", 60.0)])];
    loose.push(button("Done", 240.0));
    for (what, p) in [
        ("no picker", page(vec![sheet(vec![bar(both())])])),
        ("a question in the sheet", {
            page(vec![sheet(vec![
                text("Delete account?"),
                picker(),
                bar(both()),
            ])])
        }),
        ("no sheet", page(vec![picker(), bar(both())])),
        ("not in its toolbar", page(vec![sheet(loose)])),
        ("drawn by a page", {
            let drawn = sheet(vec![picker(), bar(both())]);
            page(vec![node(Role::WebView, "", FULL, vec![drawn])])
        }),
    ] {
        assert_eq!(asked(&p, "Done"), Some(RiskCategory::Delete), "{what}");
    }
}
