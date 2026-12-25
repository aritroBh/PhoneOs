#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 40, measured on every text of every real tree (pass 39's survey: six roles,
//! two apps): how many real texts hold a bidi control or a right-to-left character (none
//! is flagged by the direction rule), and what the new Trusted-under-a-deny rule adds — taps
//! that a `Trusted` app let through unasked while a category is denied and now asks.

mod common;

use std::collections::BTreeSet;

use common::ios::parse_screen;
use jarvis_proto::{
    Action, AppRule, CompactScreen, Element, Policy, Rect, RiskCategory, Role, TrustLevel, UiNode,
};
use jarvis_safety::reference::{cannot_be_read, is_bidi_control, is_rtl};
use jarvis_safety::{evaluate, Decision};

fn walk(dir: std::path::PathBuf, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if name == "target" || name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            walk(p, out);
        } else {
            let s = p.to_string_lossy().to_string();
            if s.contains("/tests/fixtures/")
                // The numbers here are of the iOS 26 screens; every tap on the iOS 27 ones is in
                // `jarvis-agent/tests/questions_on_real_screens.rs`.
                && !s.contains("/fixtures/ios27")
                && s.ends_with(".txt")
            {
                if let Ok(t) = std::fs::read_to_string(&p) {
                    out.push(t);
                }
            }
        }
    }
}

fn texts(n: &UiNode, out: &mut BTreeSet<String>) {
    for t in [&n.label, &n.value].into_iter().flatten() {
        if !t.trim().is_empty() {
            out.insert(t.clone());
        }
    }
    for c in &n.children {
        texts(c, out);
    }
}

fn real_texts() -> (usize, BTreeSet<String>) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let mut files = Vec::new();
    walk(root, &mut files);
    let mut all = BTreeSet::new();
    let mut trees = 0usize;
    for text in &files {
        let typed = text
            .split("\n== raw XCUITest snapshot")
            .next()
            .unwrap_or_default();
        if let Ok(s) = parse_screen(typed) {
            trees += 1;
            texts(&s.root, &mut all);
        }
    }
    (trees, all)
}

fn screen_with(label: &str, role: Role, bundle: &str) -> CompactScreen {
    CompactScreen {
        app_bundle_id: bundle.to_owned(),
        app_name: Some("Example".to_owned()),
        size: jarvis_proto::fixtures::IPHONE_SIZE,
        keyboard_visible: false,
        elements: vec![Element {
            index: 1,
            role,
            label: label.to_owned(),
            value: None,
            placeholder: None,
            frame: Rect::new(16.0, 120.0, 361.0, 44.0),
            enabled: true,
            focused: false,
            selected: false,
            secure: false,
            fingerprint: 1,
        }],
        cues: Default::default(),
    }
}

const ROLES: [Role; 6] = [
    Role::Button,
    Role::Cell,
    Role::Link,
    Role::StaticText,
    Role::Switch,
    Role::Tab,
];

/// Real texts with a bidi control or a right-to-left character, and none flagged.
#[test]
fn real_texts_with_direction_characters() {
    let (trees, all) = real_texts();
    let with: Vec<&String> = all
        .iter()
        .filter(|t| t.chars().any(|c| is_bidi_control(c) || is_rtl(c)))
        .collect();
    println!(
        "{trees} trees, {} texts; with a bidi control or RTL character: {with:?}",
        all.len()
    );
    for t in &with {
        for role in ROLES {
            let s = screen_with(t, role.clone(), "com.example.app");
            assert!(
                !cannot_be_read(&Action::Tap { element: 1 }, &s),
                "{role:?} {t:?}"
            );
        }
    }
    assert_eq!(with.len(), REAL_DIRECTION_TEXTS);
}

const REAL_DIRECTION_TEXTS: usize = 1;

/// The Trusted tier under a deny: taps allowed unasked in a `Trusted` app with no deny that
/// are now asked while `Delete` is denied (each `Unverified`: another language, an unknown
/// symbol name, no label), over the survey's 970 texts × six roles × two apps. 136 before
/// there were tables of other languages (`jarvis-safety/src/lang.rs`), 128 with them: the
/// German "Löschen" is a `Delete` now, asked without a deny and refused under it.
#[test]
fn trusted_under_a_deny_adds_these_questions() {
    let (_, all) = real_texts();
    let (mut allowed_free, mut allowed_denied, mut added) = (0usize, 0usize, Vec::new());
    for t in &all {
        for role in ROLES {
            for bundle in ["com.example.app", "com.apple.Preferences"] {
                let s = screen_with(t, role.clone(), bundle);
                let a = Action::Tap { element: 1 };
                let rule = vec![AppRule::new(bundle, TrustLevel::Trusted)];
                let free = Policy {
                    app_rules: rule.clone(),
                    ..Policy::default()
                };
                let denied = Policy {
                    app_rules: rule,
                    deny_categories: vec![RiskCategory::Delete],
                    ..Policy::default()
                };
                let f = evaluate(&free, &a, &s, None);
                let d = evaluate(&denied, &a, &s, None);
                allowed_free += usize::from(f == Decision::Allow);
                allowed_denied += usize::from(d == Decision::Allow);
                if f == Decision::Allow {
                    if let Decision::Confirm(r) = &d {
                        assert_eq!(r.category, RiskCategory::Unverified, "{t:?}");
                        assert!(
                            jarvis_safety::NEVER_REMOTE_APPROVE.contains(&r.category),
                            "{t:?}"
                        );
                        added.push(format!("{role:?} {bundle} {t:?}"));
                    }
                }
            }
        }
    }
    println!(
        "Trusted, no deny: {allowed_free} allowed; denying Delete: {allowed_denied} allowed; \
         {} taps now asked:",
        added.len()
    );
    for a in &added {
        println!("  {a}");
    }
    assert_eq!(added.len(), ADDED);
}

// Review pass 41 (b), a rule change: 40 more (was 128): tabs and a static text in another
// language are `Unverified` too, see `pass41_fixes.rs`.
const ADDED: usize = 168;
