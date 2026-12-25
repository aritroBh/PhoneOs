#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 42, part B, the findings about words (`docs/reviews/2026-12-25/pass42-controls.md`):
//! a risky word is recognised however it is written, on a real tree, read the way a session
//! does it (`compact_view`, the gate).

mod common;

use common::*;
use jarvis_observe::{compact_view, CompactView};
use jarvis_proto::fixtures::{node, rect, screen};
use jarvis_proto::{Action, Policy, Role, Screen, UiNode};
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
