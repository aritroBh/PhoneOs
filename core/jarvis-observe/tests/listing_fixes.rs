#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What the listing says of real screens (`docs/reviews/2026-12-24/observe.md`, OBS-1 to
//! OBS-13): each test is driven by the captured tree the finding names. The gate judges what
//! the listing says, so a text that is missing here is a question that is not asked, and a
//! control listed in the wrong place is a tap on something else.

mod common;

use common::ios::capture;
use common::*;
use jarvis_observe::{compact, diff, screen_digest};
use jarvis_proto::fixtures::{node, text};
use jarvis_proto::{Role, Screen, UiNode};

/// The folders with the same probes' captures: iOS 26.5, and iOS 27.2 (what the phone runs).
const BOTH_SYSTEMS: [&str; 2] = ["ios26_probes3", "ios27_probes"];

/// Safari's `confirm()`, `prompt()` and sign-in dialogs.
const JS_CONFIRM: &str = "p6a-safari-page-07-js-confirm-tree";
const JS_PROMPT: &str = "p6a-safari-page-10-js-prompt-tree";
const BASIC_AUTH: &str = "p6b-safari-inputs-13-basic-auth-tree";

/// Applies `f` to every node of `n`'s subtree.
fn edit(n: &mut UiNode, f: &mut impl FnMut(&mut UiNode)) {
    f(n);
    for c in &mut n.children {
        edit(c, f);
    }
}

/// `s` with the words `from` of every label and value replaced by `to`.
fn reworded(s: &Screen, from: &str, to: &str) -> Screen {
    let mut s = s.clone();
    edit(&mut s.root, &mut |n| {
        for t in [&mut n.label, &mut n.value] {
            if let Some(v) = t.as_mut() {
                *v = v.replace(from, to);
            }
        }
    });
    s
}

// ---- OBS-3: the message of Safari's page dialogs --------------------------------------------

/// The message of a page's dialog is `StaticText id=SFDialogViewMessageText`, which has no
/// label and no value: the words are in the text view inside it. They are listed as the text
/// they are (a text, not a field to type into), once, above the dialog's buttons.
#[test]
fn obs3_safari_dialog_messages_are_listed() {
    for (name, message) in [
        (JS_CONFIRM, "Probe confirm text"),
        (JS_PROMPT, "Probe prompt text"),
        (
            BASIC_AUTH,
            "Sign in to 127.0.0.1 Your password will be sent unencrypted.",
        ),
    ] {
        for system in BOTH_SYSTEMS {
            let name = format!("{system}/{name}");
            let c = compact(&capture(&name));
            let listing = compact_text(&c);
            let found: Vec<_> = c.elements.iter().filter(|e| e.label == message).collect();
            assert_eq!(found.len(), 1, "{name}: {message:?} in\n{listing}");
            assert_eq!(found[0].role, Role::StaticText, "{name}\n{listing}");
            assert!(
                found[0].index < by_label(&c, "Cancel").index,
                "{name}\n{listing}"
            );
            // Nothing of it twice, and the text view around the words is no field to type into.
            assert!(
                c.elements.iter().all(|e| e.role != Role::TextView),
                "{name}\n{listing}"
            );
        }
    }
}

/// The listing changes when the dialog's words change (`diff` sees it), as the digest does.
#[test]
fn obs3_another_message_is_another_screen() {
    for system in BOTH_SYSTEMS {
        let one = capture(&format!("{system}/{JS_CONFIRM}"));
        let two = reworded(&one, "Probe confirm text", "Delete your account?");
        assert_ne!(screen_digest(&one), screen_digest(&two));
        let d = diff(&compact(&one), &compact(&two));
        assert!(d.changed, "{system}: {d:?}");
    }
}

/// A text without words of its own around `inside`, as the dialogs draw it.
fn wrapping_text(inside: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::StaticText, r(20.0, 200.0, 353.0, 60.0)).with_children(inside)
}

fn text_view(value: &str) -> UiNode {
    let mut n = UiNode::new(Role::TextView, r(20.0, 200.0, 353.0, 60.0));
    n.value = Some(value.to_owned());
    n
}

/// Each word of a text is said once, whatever is nested in it, and in a row or a button it is
/// part of the row's or the button's label like any other text.
#[test]
fn obs3_a_text_is_read_with_what_is_inside_it() {
    // Paragraphs without a node that says them together; one of them nested twice.
    let paragraphs = || {
        wrapping_text(vec![
            text("Delete your account?", r(20.0, 200.0, 353.0, 20.0)),
            UiNode::new(Role::Other("Other".into()), r(20.0, 220.0, 353.0, 20.0)).with_children(
                vec![text("This cannot be undone.", r(20.0, 220.0, 353.0, 20.0))
                    .with_children(vec![text("cannot be undone", r(40.0, 220.0, 100.0, 20.0))])],
            ),
        ])
    };
    const BOTH: &str = "Delete your account? This cannot be undone.";
    assert_eq!(labels(&compacted(vec![paragraphs()])), [BOTH]);

    let mut cell = UiNode::new(Role::Cell, r(20.0, 200.0, 353.0, 60.0));
    cell.children = vec![paragraphs()];
    let c = compacted(vec![cell]);
    assert_eq!(labels(&c), [BOTH]);
    assert_eq!(c.elements[0].role, Role::Cell);

    // The text view inside the text is no control of the row: the row keeps its words.
    let mut cell = UiNode::new(Role::Cell, r(20.0, 200.0, 353.0, 60.0));
    cell.children = vec![wrapping_text(vec![text_view("Your order\nhas shipped")])];
    let c = compacted(vec![cell]);
    assert_eq!(labels(&c), ["Your order has shipped"]);
    assert_eq!(c.elements[0].role, Role::Cell);

    let mut button = UiNode::new(Role::Button, r(20.0, 200.0, 353.0, 60.0));
    button.children = vec![wrapping_text(vec![text_view("Delete account")])];
    let c = compacted(vec![button]);
    assert_eq!(labels(&c), ["Delete account"]);
    assert_eq!(c.elements[0].role, Role::Button);

    // Its own words come first, and are not said twice.
    let mut own = wrapping_text(vec![text_view("Read our terms"), text_view("and privacy")]);
    own.label = Some("Read our terms".to_owned());
    assert_eq!(
        labels(&compacted(vec![own])),
        ["Read our terms and privacy"]
    );
}

/// What is never shown stays out of it: a secure value, a hidden part, a part drawn nowhere,
/// the position of a scroll bar. A text too long to be searched says its words again rather
/// than losing any.
#[test]
fn obs3_a_text_holds_no_secret_and_loses_nothing() {
    let mut secret = text_view("hunter2");
    secret.secure = true;
    let mut hidden = text_view("off the page");
    hidden.visible = false;
    let mut nowhere = text_view("drawn nowhere");
    nowhere.frame = r(0.0, 0.0, 0.0, 0.0);
    let mut bar = node(
        Role::Other("Other".into()),
        "Vertical scroll bar, 1 page",
        r(360.0, 200.0, 13.0, 60.0),
    );
    bar.value = Some("0%".to_owned());
    let c = compacted(vec![wrapping_text(vec![
        text_view("Sign in"),
        secret,
        hidden,
        nowhere,
        bar,
    ])]);
    assert_eq!(labels(&c), ["Sign in"]);

    let long = "word ".repeat(2_000) + "Delete everything";
    let mut whole = text_view(&long);
    whole.children = vec![text("Delete everything", r(20.0, 240.0, 353.0, 20.0))];
    let c = compacted(vec![wrapping_text(vec![whole])]);
    assert_eq!(c.elements.len(), 1);
    assert!(c.elements[0].label.starts_with(long.trim()));
    assert!(c.elements[0].label.ends_with("Delete everything"));
}
