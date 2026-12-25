#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Two presses a small model made in the measured tasks without a question of their own: the
//! link that sends a password reset, and a tile in the Shortcuts app after its first use.

mod common;

use common::{app_screen, button, el, screen};
use jarvis_proto::{Action, AppRule, Policy, RiskCategory, Role, TrustLevel};
use jarvis_safety::{evaluate, Decision};

fn tap(element: u32) -> Action {
    Action::Tap { element }
}

/// An app that is already approved: only the press itself can ask.
fn used(bundle: &str) -> Policy {
    Policy {
        first_use_approval: false,
        app_rules: vec![AppRule::new(bundle, TrustLevel::Guarded)],
        ..Policy::default()
    }
}

fn asked(d: &Decision) -> Option<RiskCategory> {
    match d {
        Decision::Confirm(r) => Some(r.category),
        _ => None,
    }
}

#[test]
fn the_link_for_a_forgotten_password_asks() {
    let policy = used("com.example.app");
    for l in [
        "Forgot password?",
        "Forgot Password",
        "Forgot your password?",
        "I forgot my password",
        "Forgotten your password?",
        "Forgot username or password?",
        "Forgot PIN?",
        "Lost your password?",
        "Forgot p\u{430}ssword?",
    ] {
        for role in [Role::Link, Role::Button, Role::Cell] {
            let mut link = el(1, role, l);
            link.frame = jarvis_proto::Rect::new(130.0, 410.0, 133.0, 44.0);
            let s = app_screen(vec![link, button(2, "Continue")]);
            assert!(
                asked(&evaluate(&policy, &tap(1), &s, None)).is_some(),
                "{l}"
            );
        }
    }
}

/// The words on the page say nothing about its other controls.
#[test]
fn a_sign_in_page_with_that_link_asks_no_more_than_without() {
    let policy = used("com.example.app");
    for other in [
        "Continue",
        "Next",
        "Sign In",
        "OK",
        "Back",
        "Create account",
    ] {
        let with = app_screen(vec![
            button(1, other),
            el(2, Role::Link, "Forgot password?"),
        ]);
        let without = app_screen(vec![button(1, other), el(2, Role::Link, "Help")]);
        assert_eq!(
            asked(&evaluate(&policy, &tap(1), &with, None)),
            asked(&evaluate(&policy, &tap(1), &without, None)),
            "{other}"
        );
    }
    // Words around it are something else.
    let s = app_screen(vec![button(1, "What to do about a forgotten password")]);
    assert_eq!(asked(&evaluate(&policy, &tap(1), &s, None)), None);
}

#[test]
fn every_tile_in_shortcuts_asks_and_its_navigation_does_not() {
    let policy = used("com.apple.shortcuts");
    let decide = |role: Role, l: &str| {
        let s = screen("com.apple.shortcuts", "Shortcuts", vec![el(1, role, l)]);
        evaluate(&policy, &tap(1), &s, None)
    };
    for role in [Role::Cell, Role::Button] {
        for l in ["Log water", "Movie night", "Take a Break", "Open App"] {
            let d = decide(role.clone(), l);
            assert!(asked(&d).is_some(), "{l}: {d:?}");
            if let Decision::Confirm(r) = d {
                println!("{} | {:?}", r.summary, r.category);
            }
        }
        // What the name says still counts, where it is one of the words of a risk.
        for (l, category) in [
            ("Text Mom", RiskCategory::Unverified),
            ("Send message", RiskCategory::SendMessage),
            ("Delete old photos", RiskCategory::Delete),
        ] {
            assert_eq!(asked(&decide(role.clone(), l)), Some(category), "{l}");
        }
    }
    for (role, l) in [
        (Role::Button, "Back"),
        (Role::Button, "Cancel"),
        (Role::Button, "Close"),
        (Role::Tab, "Library"),
        (Role::Tab, "Gallery"),
        (Role::SearchField, "Search"),
    ] {
        assert_eq!(asked(&decide(role, l)), None, "{l}");
    }
}
