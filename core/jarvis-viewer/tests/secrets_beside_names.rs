//! A code or a password that stands in a text of its own beside its name: the Live view shows
//! neither the text nor, in a step's caption, the name of a control that is it (review of
//! 2026-12-24: PRIV-2, PRIV-6).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto as p;

const CODE: &str = "482913";
const PASSWORD: &str = "hunter22";

fn text(label: &str, x: f64, y: f64) -> N {
    node(p::Role::StaticText, Some(label), rect(x, y, 150.0, 20.0))
}

fn row(role: p::Role, label: Option<&str>, y: f64, inside: Vec<N>) -> N {
    node(role, label, rect(16.0, y, 361.0, 44.0)).children(inside)
}

fn screen(children: Vec<N>) -> p::UiNode {
    let full = PHONE.to_rect();
    node(p::Role::Application, Some("Stay"), full)
        .children(vec![node(p::Role::Window, None, full).children(children)])
        .build()
}

/// What the Live view shows of `children`, with a tap on everything in them.
fn shown(children: Vec<N>, typed: bool) -> (Vec<String>, String) {
    let root = screen(children);
    let whole = |n: &&p::UiNode| !matches!(n.role, p::Role::Application | p::Role::Window);
    let taps: Vec<p::Point> = root
        .iter()
        .filter(whole)
        .map(|n| n.frame.center())
        .collect();
    let mut run = Run::new("task-1");
    run.observe(match observed(root) {
        p::Event::Observed(o) if !typed => p::Event::ObservedRunnerText(o),
        e => e,
    });
    for at in taps {
        run.act(tap(at.x, at.y));
    }
    let t = run.timeline();
    let labels = t.current_screen().unwrap().elements.iter();
    (labels.filter_map(|e| e.label.clone()).collect(), json(&t))
}

fn nothing_of(secret: &str, children: Vec<N>, kept: &[&str]) {
    for typed in [true, false] {
        let (labels, all) = shown(children.clone(), typed);
        assert!(
            !all.contains(secret),
            "{secret}, typed {typed}: {labels:?}\n{all}"
        );
        for k in kept {
            assert!(labels.iter().any(|l| l == k), "{k}: {labels:?}");
        }
    }
}

/// The row says "Verification code, 482913" and is masked; the texts in it said it again.
#[test]
fn the_texts_in_a_masked_row_are_left_out() {
    for (label, name, secret) in [
        ("Verification code, 482913", "Verification code", CODE),
        ("Wi-Fi password, hunter22", "Wi-Fi password", PASSWORD),
    ] {
        for role in [
            p::Role::Cell,
            p::Role::Button,
            p::Role::Other("Other".into()),
        ] {
            let both = vec![text(name, 24.0, 212.0), text(secret, 200.0, 212.0)];
            nothing_of(
                secret,
                vec![row(role.clone(), Some(label), 200.0, both)],
                &[],
            );
            // The name is in the row's own label only.
            let value = vec![text(secret, 200.0, 212.0)];
            nothing_of(secret, vec![row(role, Some(label), 200.0, value)], &[]);
        }
    }
}

/// What can be pressed in such a row keeps its name.
#[test]
fn a_button_in_a_masked_row_keeps_its_name() {
    let copy = node(
        p::Role::Button,
        Some("Copy"),
        rect(320.0, 204.0, 50.0, 36.0),
    );
    let name = text("Wi-Fi password", 24.0, 212.0);
    let inside = vec![name, text(PASSWORD, 200.0, 212.0), copy];
    let label = Some("Wi-Fi password, hunter22");
    nothing_of(
        PASSWORD,
        vec![row(p::Role::Cell, label, 200.0, inside)],
        &["Copy"],
    );
}

/// A row without a label of its own, and texts that stand in no row.
#[test]
fn a_secret_in_a_text_of_its_own_is_known_by_the_text_beside_it() {
    for (name, secret) in [
        ("Your verification code", CODE),
        ("Enter the code we sent you.", "482 913"),
        ("Wi-Fi password", PASSWORD),
    ] {
        let pair = || vec![text(name, 24.0, 212.0), text(secret, 200.0, 212.0)];
        nothing_of(
            secret,
            vec![row(p::Role::Cell, None, 200.0, pair())],
            &[name],
        );
        nothing_of(secret, pair(), &[name]);
    }
}

/// The lines of one text are shown as one line.
#[test]
fn a_secret_on_a_line_of_its_own_is_masked() {
    for (label, secret) in [
        ("Your verification code is:\n482913", CODE),
        ("Your code is 482913\n120 seconds left", CODE),
        ("Your code is 482913\n10:24", CODE),
        ("Password:\nhunter22", PASSWORD),
    ] {
        nothing_of(secret, vec![text(label, 24.0, 212.0)], &[]);
    }
}

/// A page whose title holds a code is still drawn with its words.
#[test]
fn a_page_with_a_code_in_its_title_keeps_its_texts() {
    let title = Some("482913 is your Acme code");
    let page = node(p::Role::WebView, title, rect(0.0, 100.0, 393.0, 600.0));
    let page = page.children(vec![text("Hello Anna", 24.0, 212.0)]);
    nothing_of(CODE, vec![page], &["Hello Anna"]);
}

/// Numbers and words that only stand near such a name stay.
#[test]
fn ordinary_values_stay() {
    let pairs = [
        ("ZIP code", "94103"),
        ("Order number", "12345678"),
        ("Booking number", "48291377"),
        ("Door code", "15:00"),
        ("Member since", "2019"),
        ("Password", "Change"),
        ("Passcode", "$1299"),
        ("PIN", "10:24"),
    ];
    let mut children = Vec::new();
    for (y, (name, value)) in (0u32..).zip(&pairs) {
        let y = 100.0 + 50.0 * f64::from(y);
        children.extend([text(name, 24.0, y), text(value, 200.0, y)]);
    }
    let (labels, _) = shown(children, true);
    for l in pairs.iter().flat_map(|(name, value)| [name, value]) {
        assert!(labels.iter().any(|s| s == l), "{l}: {labels:?}");
    }
}
