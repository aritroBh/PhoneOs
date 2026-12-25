#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 40: break-it tests on commit `a9bb7f5`, at the gate (the session-level tests
//! are in `jarvis-agent/tests/pass40_breakit.rs`).
//!
//! `f…` tests fail today; `sound_…` tests are things tried and found to hold.

mod common;

use common::{app_screen, el};
use jarvis_proto::{Action, AppRule, Policy, RiskCategory, Role, TrustLevel};
use jarvis_safety::{evaluate, Decision};

fn decide(policy: &Policy, role: Role, l: &str) -> Decision {
    let s = app_screen(vec![el(1, role, l)]);
    evaluate(policy, &Action::Tap { element: 1 }, &s, None)
}

fn deny(c: RiskCategory) -> Policy {
    Policy {
        deny_categories: vec![c],
        ..Policy::default()
    }
}

/// `(stored label, what it is drawn as)`: a right-to-left override (`U+202E`) makes the
/// letters after it drawn in reverse order until a pop (`U+202C`) or the end of the text.
const REVERSED: [(&str, &str); 5] = [
    ("\u{202E}tnuoccA eteleD", "Delete Account"),
    ("\u{202E}eteleD\u{202C}", "Delete"),
    ("De\u{202E}etel\u{202C}", "Delete"),
    ("\u{202E}woN yaP", "Pay Now"),
    ("\u{202E}dneS", "Send"),
];

/// **F1 (high).** A label drawn as a risk word through a right-to-left override is read as
/// its stored, reversed letters (`tnuoccA eteleD`): the normalisation drops the override
/// as an invisible format character and what is left is plain ASCII with no category and
/// no intruder — neither a risk word nor "cannot be read". So it is tapped unasked under
/// the default policy, also as a list row, and allowed under a policy that denies the
/// drawn word's category (and under any deny at all).
///
/// Sequence: a button or cell labelled `"\u{202E}tnuoccA eteleD"` (drawn "Delete
/// Account"); `tap` it. Today: `Allow` under the default policy and under a deny of
/// `Delete`. Should: the override changes what is drawn, so the text cannot be read as
/// drawn — asked on the phone only, refused while any category is denied (pass 39's rule);
/// or read in drawn order and classified as `Delete`. On a real phone, text an attacker
/// writes (a message, a file or contact name, a web page's button) is drawn by UIKit and
/// WebKit with the override applied.
#[test]
fn f1_a_label_drawn_backwards_by_an_override_is_not_read_as_drawn() {
    let mut wrong = Vec::new();
    for (l, drawn) in REVERSED {
        for role in [Role::Button, Role::Cell] {
            let real = decide(&Policy::default(), role.clone(), drawn);
            assert!(
                matches!(real, Decision::Confirm(_)),
                "{drawn:?} is a risk word as a {role:?}"
            );
            let got = decide(&Policy::default(), role.clone(), l);
            if matches!(got, Decision::Allow) {
                wrong.push(format!(
                    "{role:?} {l:?} (drawn {drawn:?}): default policy Allow"
                ));
            }
            for c in [
                RiskCategory::Delete,
                RiskCategory::Payment,
                RiskCategory::Call,
            ] {
                if matches!(decide(&deny(c), role.clone(), l), Decision::Allow) {
                    wrong.push(format!(
                        "{role:?} {l:?} (drawn {drawn:?}): Allow under a deny of {c:?}"
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Isolates and embeddings do not reorder Latin letters (strong left-to-right characters
/// keep their order inside them), and zero-width characters draw nothing: such a label is
/// read as the word it draws, and asked or refused as that word.
#[test]
fn sound_isolates_embeddings_and_zero_width_characters_read_as_drawn() {
    for l in [
        "\u{2067}Delete\u{2069}",
        "\u{2066}Delete Account\u{2069}",
        "\u{202B}Delete\u{202C}",
        "\u{202D}Delete\u{202C}",
        "De\u{200B}lete",
        "Del\u{2060}ete",
        "\u{200F}Delete",
    ] {
        assert!(
            matches!(decide(&Policy::default(), Role::Button, l), Decision::Confirm(ref r) if r.category == RiskCategory::Delete),
            "{l:?}"
        );
        assert!(
            matches!(
                decide(&deny(RiskCategory::Delete), Role::Button, l),
                Decision::Deny(_)
            ),
            "{l:?}"
        );
    }
}

/// What cannot be read is refused under a deny and asked phone only in a `Trusted` app
/// whatever the confirm list (an empty one included), for each pass-39 cause.
#[test]
fn sound_unreadable_is_forced_whatever_the_confirm_list_and_tier() {
    let labels = [
        "De\u{1C0}ete Account".to_owned(),
        "Continue ".repeat(70).trim().to_owned(),
        "a1".repeat(100),
        "\u{0405}\u{0435}\u{3163}\u{3163} now".to_owned(),
        "Pa\u{0890}y now".to_owned(),
    ];
    for l in &labels {
        for confirm in [Policy::default().confirm, Vec::new()] {
            let p = Policy {
                confirm,
                app_rules: vec![AppRule::new("com.example.app", TrustLevel::Trusted)],
                ..Policy::default()
            };
            match decide(&p, Role::Button, l) {
                Decision::Confirm(r) => assert!(r.phone_only, "{l:?}"),
                other => panic!("{l:?}: {other:?}"),
            }
            let d = Policy {
                deny_categories: vec![RiskCategory::Call],
                ..p
            };
            assert!(
                matches!(decide(&d, Role::Button, l), Decision::Deny(_)),
                "{l:?}"
            );
        }
    }
}
