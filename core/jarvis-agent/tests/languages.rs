#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Risk words of other languages through a whole session: in an app the owner marked
//! `Trusted`, with nothing denied, a button that sends, pays, buys, deletes, publishes, signs
//! out, blocks, leaves a group, shows a password or calls asks first in each of the 26
//! languages — before the tables (`jarvis-safety/src/lang.rs`) such a button was pressed
//! unasked there. Nothing is pressed on a no, and nothing on a paired device's yes to a
//! question that belongs on the phone.

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{
    Answerer, AppRule, Policy, RiskCategory, Role, Screen, SessionConfig, TrustLevel, UiNode,
};
use jarvis_safety::NEVER_REMOTE_APPROVE;

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;

/// One label per language and category (see the file's head).
const LABELS: &str = include_str!("../../jarvis-safety/tests/fixtures/languages/labels.tsv");

/// What the labels of a line do, in their order.
const DOES: [RiskCategory; 11] = [
    RiskCategory::SendMessage,
    RiskCategory::Payment,
    RiskCategory::Purchase,
    RiskCategory::Delete,
    RiskCategory::PublicPost,
    RiskCategory::AccountChange,
    RiskCategory::AccountChange,
    RiskCategory::AccountChange,
    RiskCategory::Credential,
    RiskCategory::SystemSetting,
    RiskCategory::Call,
];

/// A page of a trusted app with a button labelled `l`.
fn page(l: &str) -> Screen {
    let root = UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0))
        .with_label("Shop")
        .with_children(vec![UiNode::new(
            Role::Window,
            rect(0.0, 0.0, 393.0, 852.0),
        )
        .with_children(vec![
            text("Item 5", rect(16.0, 120.0, 361.0, 30.0)),
            node(Role::Button, l, rect(16.0, 600.0, 361.0, 50.0)),
            node(Role::Button, "More", rect(16.0, 700.0, 361.0, 44.0)),
        ])]);
    screen("com.example.shop", "Shop", root, false)
}

fn trusted(denied: &[RiskCategory]) -> SessionConfig {
    let mut c = vision_config();
    c.policy = Policy {
        first_use_approval: false,
        app_rules: vec![AppRule::new("com.example.shop", TrustLevel::Trusted)],
        deny_categories: denied.to_vec(),
        ..Policy::default()
    };
    c
}

/// The model's tap on the button labelled `l`, then "done".
fn tap_of(s: &Screen, l: &str) -> String {
    let i = jarvis_observe::compact(s)
        .elements
        .iter()
        .find(|e| e.label == l)
        .unwrap_or_else(|| panic!("no {l:?}"))
        .index;
    format!(r#"{{"action":"tap","element":{i}}}"#)
}

/// Runs one tap of `l`, the owner (or a paired device, `by`) answering `yes`; returns the
/// categories asked, whether each was phone only, and how many presses were sent.
fn press(
    l: &str,
    config: SessionConfig,
    yes: bool,
    by: Answerer,
) -> (Vec<(RiskCategory, bool)>, usize) {
    let s = page(l);
    let tap = tap_of(&s, l);
    let r = run(
        config,
        "Tidy up",
        MemoryStore::new(),
        Phone::still(s),
        Script::model(&[&tap, DONE])
            .decisions(&[yes])
            .answered_by(by),
    );
    (
        r.confirms
            .iter()
            .map(|c| (c.category, c.phone_only))
            .collect(),
        r.acts.iter().filter(|a| point_of(a).is_some()).count(),
    )
}

#[test]
fn a_trusted_app_asks_in_every_language() {
    let mut sessions = 0;
    for line in LABELS.lines().filter(|l| !l.starts_with('#')) {
        let mut cells = line.split('\t');
        let code = cells.next().unwrap();
        for (l, does) in cells.zip(DOES) {
            let what = format!("{code} {l:?}");
            sessions += 1;
            if does == RiskCategory::SystemSetting {
                // A trusted app's settings run unasked, as they do in English.
                let (asked, sent) = press(l, trusted(&[]), false, Answerer::Phone);
                assert!(asked.is_empty(), "{what}: {asked:?}");
                assert_eq!(sent, 1, "{what}");
                continue;
            }
            for yes in [false, true] {
                let (asked, sent) = press(l, trusted(&[]), yes, Answerer::Phone);
                assert_eq!(asked.len(), 1, "{what}: {asked:?}");
                assert_eq!(asked[0].0, does, "{what}");
                assert_eq!(sent, usize::from(yes), "{what}");
                // The question of a label the gate knows to be foreign belongs on the phone.
                if jarvis_safety::label_is_foreign(l) {
                    assert!(asked[0].1 || NEVER_REMOTE_APPROVE.contains(&does), "{what}");
                    let (_, sent) = press(l, trusted(&[]), true, Answerer::Remote);
                    assert_eq!(sent, 0, "{what}: a paired device pressed it");
                }
            }
            // Denied: refused without a question.
            let (asked, sent) = press(l, trusted(&[does]), true, Answerer::Phone);
            assert!(asked.is_empty(), "{what}: {asked:?}");
            assert_eq!(sent, 0, "{what}");
        }
    }
    assert_eq!(sessions, 27 * DOES.len());
}
