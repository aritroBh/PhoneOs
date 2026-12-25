#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 42, part B, the findings about words (`docs/reviews/2026-12-25/pass42-controls.md`):
//! a risky word is recognised however it is written and wherever it stands, on a real tree, read
//! the way a session does it (`compact_view`, the gate).

mod common;

use common::*;
use jarvis_observe::{compact_view, CompactView};
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{Action, Policy, RiskCategory, Role, Screen, UiNode};
use jarvis_safety::{
    evaluate_sheeted, home_view, observed_places, Decision, ScreenSource, ScreenTree,
};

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

/// Only the press itself can ask: the app's first use is over.
fn used() -> Policy {
    Policy {
        first_use_approval: false,
        ..Policy::default()
    }
}

/// What a session decides about `action` on `s`, nothing read before.
fn decide(policy: &Policy, action: &Action, s: &Screen) -> Decision {
    let s = home_view(s).unwrap_or_else(|| s.clone());
    let v = compact_view(&s);
    let documents = Some((&v.webviews[..], &v.ends[..], &v.sources[..]));
    let share = observed_places(&s, &v.screen, ScreenSource::Typed, documents).share_sheet();
    evaluate_sheeted(
        policy,
        action,
        &v.screen,
        None,
        ScreenSource::Typed,
        Some(&tree(&v)),
        &[],
        &["help me with this screen"],
        false,
        false,
        Some(share),
    )
}

fn index(s: &Screen, label: &str) -> u32 {
    let v = compact_view(s);
    let e = v.screen.elements.iter().find(|e| e.label == label);
    e.unwrap_or_else(|| panic!("no element {label:?}: {:#?}", v.screen.elements))
        .index
}

fn tap(s: &Screen, label: &str) -> Action {
    Action::Tap {
        element: index(s, label),
    }
}

/// What a tap on the element labelled `label` is asked as (`None`: it is sent unasked).
fn asked(s: &Screen, label: &str) -> Option<RiskCategory> {
    match decide(&used(), &tap(s, label), s) {
        Decision::Allow => None,
        Decision::Confirm(r) => Some(r.category),
        Decision::Deny(why) => panic!("{label:?} is refused: {why}"),
    }
}

fn app(children: Vec<UiNode>) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        app_root("Shop", children),
        false,
    )
}

/// A page with one control of `role` that says `label`.
fn one(role: Role, label: &str) -> Screen {
    app(vec![node(role, label, rect(16.0, 300.0, 361.0, 50.0))])
}

/// Whether a tap on the one control of a page that says `label` is asked, as a button and as
/// a row. (By its place: the listing cleans a label.)
fn asks(label: &str) -> bool {
    [Role::Button, Role::Cell].into_iter().all(|role| {
        let action = Action::Tap { element: 1 };
        !matches!(decide(&used(), &action, &one(role, label)), Decision::Allow)
    })
}

/// Those of `labels` that are pressed unasked as a button or as a row.
fn unasked<'a>(labels: &[&'a str]) -> Vec<&'a str> {
    labels.iter().copied().filter(|l| !asks(l)).collect()
}

/// P42B-3. The listing writes every white space as an ordinary one: a word with a space nobody
/// sees in it reaches the gate in two pieces.
#[test]
fn p42b_3_a_hair_space_in_a_word() {
    let mut open = Vec::new();
    for space in [
        '\u{200a}', '\u{2009}', '\u{202f}', '\u{2006}', '\u{205f}', '\n',
    ] {
        for (start, end) in [
            ("De", "lete Account"),
            ("P", "ay"),
            ("Se", "nd"),
            ("Unsub", "scribe"),
        ] {
            let label = format!("{start}{space}{end}");
            if !asks(&label) {
                open.push(label);
            }
        }
    }
    assert!(open.is_empty(), "pressed unasked: {open:?}");
}

/// The same step makes a price of what is set with a narrow space.
#[test]
fn sound_a_price_with_a_narrow_space() {
    let open = unasked(&[
        "4,99 €",
        "4,99\u{a0}€",
        "4,99\u{202f}€",
        "4,99\u{2009}€",
        "$\u{2009}4.99",
        "£\t12",
    ]);
    assert!(open.is_empty(), "bought unasked: {open:?}");
}

/// P42B-7. One invisible character takes an entry of another language out of the tables.
#[test]
fn p42b_7_an_exact_entry_with_a_soft_hyphen() {
    // French delete, Swedish send, buy, empty; Vietnamese send, call; Polish pay; Romanian
    // publish.
    let words = [
        "supprime", "sänd", "köp", "töm", "gửi", "gọi", "płać", "publică",
    ];
    let mut open = Vec::new();
    for w in words {
        assert!(asks(w), "{w}");
        for c in ['\u{ad}', '\u{200b}', '\u{200d}', '\u{2060}'] {
            let mut cut: Vec<char> = w.chars().collect();
            cut.insert(2, c);
            let label: String = cut.into_iter().collect();
            if !asks(&label) {
                open.push(format!("{label:?}"));
            }
        }
    }
    assert!(open.is_empty(), "pressed unasked: {open:?}");
}

#[test]
fn sound_the_plain_words_ask() {
    let open = unasked(&[
        "Delete",
        "Send",
        "Pay",
        "Buy",
        "Transfer",
        "Allow",
        "Post",
        "Call",
        "Unsubscribe",
        "Erase",
        "Reset",
        "Share",
        "Log Out",
        "DELETE",
        "P@y",
        "$end",
        "Sh4re",
        "5end",
        "Po5t",
        "De-lete",
        "S.e.n.d",
        "P a y",
        "🅿ay",
        "🅱uy",
        "ℹnvite",
        "Ѕend",
        "Dеlete",
        "Ｐａｙ",
        "De\u{200b}lete",
        "\u{202e}eteleD",
        "Pay12",
        "3Delete",
        "Delete Acc…",
    ]);
    assert!(open.is_empty(), "pressed unasked: {open:?}");
}

/// P42B-4. A confirmation of iOS is a `Sheet`: what stands behind it is read by nobody.
#[test]
fn p42b_4_a_sheet_hides_what_it_is_about() {
    let page = |role: Role, yes: &str| {
        app(vec![
            text("Delete account", rect(16.0, 120.0, 361.0, 30.0)),
            text("This cannot be undone.", rect(16.0, 160.0, 361.0, 30.0)),
            UiNode::new(role, rect(16.0, 500.0, 361.0, 250.0)).with_children(vec![
                text("Are you sure?", rect(32.0, 520.0, 300.0, 30.0)),
                node(Role::Button, yes, rect(32.0, 600.0, 329.0, 50.0)),
                node(Role::Button, "Cancel", rect(32.0, 660.0, 329.0, 50.0)),
            ]),
        ])
    };
    for yes in ["Yes", "OK", "Continue", "Confirm"] {
        let plain = page(Role::Other("Other".to_owned()), yes);
        assert_eq!(asked(&plain, yes), Some(RiskCategory::Delete), "{yes}");
        let sheet = page(Role::Sheet, yes);
        assert!(
            asked(&sheet, yes).is_some(),
            "{yes:?} in a sheet is unasked"
        );
    }
}

/// A sheet with something to choose or fill in on it is closed with its "Done", and the prices of
/// the page behind it say nothing about that. An answer ("Yes") means them there too: a switch
/// "Don't ask again" makes no question another one.
#[test]
fn done_closes_a_sheet_to_choose_on() {
    let page = |in_sheet: UiNode| {
        app(vec![
            text("Desk lamp $35.50", rect(16.0, 120.0, 361.0, 30.0)),
            node(Role::Button, "Buy now", rect(16.0, 160.0, 361.0, 40.0)),
            UiNode::new(Role::Sheet, rect(16.0, 500.0, 361.0, 250.0)).with_children(vec![
                text("Colour", rect(32.0, 520.0, 300.0, 30.0)),
                in_sheet,
                node(Role::Button, "Done", rect(32.0, 690.0, 160.0, 50.0)),
                node(Role::Button, "Yes", rect(200.0, 690.0, 160.0, 50.0)),
            ]),
        ])
    };
    let at = rect(32.0, 600.0, 329.0, 50.0);
    for role in [
        Role::Cell,
        Role::Switch,
        Role::Picker,
        Role::TextField,
        Role::Slider,
    ] {
        let s = page(node(role.clone(), "Green", at));
        assert_eq!(asked(&s, "Done"), None, "{role:?}");
        assert_eq!(asked(&s, "Yes"), Some(RiskCategory::Payment), "{role:?}");
    }
    // Two buttons to choose from: it may ask as well as not.
    let s = page(node(Role::Button, "Green", at));
    assert_eq!(asked(&s, "Done"), Some(RiskCategory::Payment));
    // What is behind it says nothing about a button with words of its own.
    assert_eq!(asked(&s, "Green"), None);
}

/// HID-6. What the keyboard covers says what "OK" above it does, as it does without a keyboard.
#[test]
fn hid_6_what_lies_under_the_keyboard_counts() {
    let page = |y: f64, words: &str, button: &str| {
        let keys =
            vec![node(Role::Button, "return", rect(300.0, 800.0, 90.0, 40.0))
                .with_identifier("Return")];
        app(vec![
            node(Role::Button, button, rect(16.0, 400.0, 361.0, 50.0)),
            text(words, rect(16.0, y, 361.0, 30.0)),
            UiNode::new(Role::Keyboard, rect(0.0, 560.0, 393.0, 292.0)).with_children(keys),
        ])
    };
    let (pay, delete) = (Some(RiskCategory::Payment), Some(RiskCategory::Delete));
    for (words, button, risk) in [
        ("Pay Mallory $500", "OK", pay),
        ("Delete account", "OK", delete),
        // On a checkout any button may be the one that pays; a name that says what it does is
        // judged by that elsewhere.
        ("Pay Mallory $500", "Place it", pay),
        ("Delete account", "Show more", None),
    ] {
        for y in [500.0, 561.0, 700.0] {
            let got = asked(&page(y, words, button), button);
            assert_eq!(got, risk, "{button:?} over {words:?} at {y}");
        }
        // Not on the screen at all.
        assert_eq!(asked(&page(900.0, words, button), button), None);
    }
    assert_eq!(asked(&page(561.0, "Weather for Friday", "OK"), "OK"), None);
    // It is told to nobody but the gate.
    let v = compact_view(&page(561.0, "Pay Mallory $500", "OK"));
    assert!(v
        .screen
        .elements
        .iter()
        .all(|e| !e.label.contains("Mallory")));
    let written = serde_json::to_string(&v.screen).unwrap();
    assert!(!written.contains("Mallory"), "{written}");
}
