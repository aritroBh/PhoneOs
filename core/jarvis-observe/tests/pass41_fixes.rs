#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 41, measured on every real tree of the repository: what asking a tab like a
//! button (a label in another language is `Unverified` there too) and carrying every category
//! a control's words give add, and that no element of a real screen, pressed in its own role,
//! is asked or refused differently. The numbers before the pass (at `5b18e88`) are beside
//! each count; `JARVIS_SURVEY_DUMP=<file>` writes one line per element to compare two
//! versions.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::ios::parse_screen;
use jarvis_proto::{
    Action, AppRule, CompactScreen, Element, Policy, Rect, RiskCategory, Role, Screen, TrustLevel,
    UiNode,
};
use jarvis_safety::{classify, evaluate, Decision};

fn walk(dir: std::path::PathBuf, out: &mut Vec<(String, String)>) {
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
                    out.push((s, t));
                }
            }
        }
    }
}

/// Every real tree, in the order of its path.
fn real_trees() -> Vec<(String, Screen)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf();
    let mut files = Vec::new();
    walk(root, &mut files);
    files.sort();
    files
        .into_iter()
        .filter_map(|(name, text)| {
            let typed = text.split("\n== raw XCUITest snapshot").next()?;
            Some((name, parse_screen(typed).ok()?))
        })
        .collect()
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
const APPS: [&str; 2] = ["com.example.app", "com.apple.Preferences"];
const DENIED: [RiskCategory; 8] = [
    RiskCategory::Delete,
    RiskCategory::Payment,
    RiskCategory::Purchase,
    RiskCategory::SendMessage,
    RiskCategory::PublicPost,
    RiskCategory::AccountChange,
    RiskCategory::SystemSetting,
    RiskCategory::Call,
];

fn denying(c: RiskCategory) -> Policy {
    Policy {
        deny_categories: vec![c],
        ..Policy::default()
    }
}

/// The survey of passes 38 to 40 (970 texts of the real trees, each as six roles in two apps):
/// the taps that became `Unverified` are tabs with a text that is `Unverified` on a button
/// too, all of them, and static texts that are a word known to be a risk in another language.
/// ("Löschen", which was one of both, has its category from the German table in every role.)
#[test]
fn b_tabs_and_known_words_in_another_language_are_newly_unverified() {
    let trees = real_trees();
    let mut all = BTreeSet::new();
    for (_, s) in &trees {
        texts(&s.root, &mut all);
    }
    let mut by_role: BTreeMap<String, usize> = BTreeMap::new();
    let mut tabs = BTreeSet::new();
    let mut buttons = BTreeSet::new();
    let mut statics = BTreeSet::new();
    for t in &all {
        for role in ROLES {
            for app in APPS {
                let s = screen_with(t, role.clone(), app);
                if classify(&Action::Tap { element: 1 }, &s, None) != RiskCategory::Unverified {
                    continue;
                }
                *by_role.entry(format!("{role:?}")).or_default() += 1;
                match role {
                    Role::Tab => drop(tabs.insert((t.clone(), app))),
                    Role::Button => drop(buttons.insert((t.clone(), app))),
                    Role::StaticText => drop(statics.insert(t.as_str())),
                    _ => {}
                }
            }
        }
    }
    let labels: BTreeSet<&String> = tabs.iter().map(|(t, _)| t).collect();
    println!(
        "{} trees, {} texts; Unverified by role {by_role:?}; tabs: {labels:?}; static \
         texts: {statics:?}",
        trees.len(),
        all.len()
    );
    assert_eq!(trees.len(), 142);
    assert_eq!(all.len(), 970);
    // A tab is unread exactly where a button is (was: never).
    assert_eq!(tabs, buttons);
    let newly: Vec<&str> = labels.iter().map(|l| l.as_str()).collect();
    assert_eq!(newly, UNREAD_TABS);
    assert_eq!(Vec::from_iter(statics), ["Zahlen"]);
    // Before: 123 in all, none on a tab or a static text.
    assert_eq!(by_role["Tab"], 38, "{by_role:?}");
    assert_eq!(by_role["StaticText"], 2, "{by_role:?}");
    assert_eq!(by_role.values().sum::<usize>(), 163, "{by_role:?}");
}

/// The texts of the real trees that are `Unverified` as a tab: names of symbols and addresses
/// the app gave as a label, and words in another language. (None of them is on a tab in the
/// trees themselves: `no_real_element_is_decided_differently`.)
const UNREAD_TABS: [&str; 19] = [
    "1.circle.fill",
    "2.circle.fill",
    "3.circle.fill",
    "Zahlen",
    "apple.id",
    "arrow.up.forward.app.fill",
    "battery.100",
    "batterywidget.bolt",
    "batterywidget.bolt.mask",
    "document.on.document",
    "example.com",
    "examples.com",
    "hand.tap.fill",
    "photo.on.rectangle",
    "Öffnen",
    "ä",
    "ö",
    "ü",
    "\u{2002}—\u{2002}",
];

/// Every category a control's words give is carried, so a denial of any of them refuses ("Pay
/// and delete everything" under a deny of Delete was only asked). What that adds on the
/// survey's 11,640 taps, for a deny of each category, and on every element of the real screens
/// in its own role.
#[test]
fn a_deny_refuses_for_every_category_of_the_words() {
    let trees = real_trees();
    let mut all = BTreeSet::new();
    for (_, s) in &trees {
        texts(&s.root, &mut all);
    }
    let real: Vec<CompactScreen> = trees
        .iter()
        .map(|(_, s)| jarvis_observe::compact(s))
        .collect();
    let refused = |c: &CompactScreen, i: u32, p: &Policy| {
        matches!(
            evaluate(p, &Action::Tap { element: i }, c, None),
            Decision::Deny(_)
        )
    };
    let mut got = Vec::new();
    for c in DENIED {
        let p = denying(c);
        let mut survey = 0usize;
        for t in &all {
            for role in ROLES {
                for app in APPS {
                    survey += usize::from(refused(&screen_with(t, role.clone(), app), 1, &p));
                }
            }
        }
        let own: usize = real
            .iter()
            .flat_map(|s| s.elements.iter().map(move |e| (s, e.index)))
            .filter(|(s, i)| refused(s, *i, &p))
            .count();
        got.push((format!("{c:?}"), survey, own));
    }
    println!("{got:#?}");
    let want: Vec<(String, usize, usize)> = REFUSED
        .iter()
        .map(|(c, a, b)| ((*c).to_owned(), *a, *b))
        .collect();
    assert_eq!(got, want);
}

/// For a deny of each category: how many of the survey's taps and of the real elements' taps
/// are refused. Before the pass all were the same but two. (Of the real elements, ten fewer in
/// each line since REAL-9: the disabled buttons "chevron" in Settings are not listed any more.)
const REFUSED: [(&str, usize, usize); 8] = [
    ("Delete", 234, 59),
    ("Payment", 0, 14),
    ("Purchase", 86, 32),
    // Was 112: "Probe submit" in Settings (six roles), an account change there and a submit.
    ("SendMessage", 118, 50),
    ("PublicPost", 40, 24),
    // Was 34 and 26: "Delete account" (six roles, two apps, and the real one), asked as a deletion
    // and an account change as well (`deleting_an_account_changes_it_as_well` in jarvis-safety).
    ("AccountChange", 46, 17),
    // Was 25: "Allow" on the system's question about notifications, asked as `SendMessage`.
    ("SystemSetting", 937, 16),
    ("Call", 48, 23),
];

/// Every element of the real screens, pressed in its own role: allowed, asked and refused as
/// before the pass, with the default policy, in a trusted app, and in one under a deny.
#[test]
fn no_real_element_is_decided_differently() {
    let mut lines = Vec::new();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut elements = 0usize;
    for (name, s) in real_trees() {
        let c = jarvis_observe::compact(&s);
        let trusted = vec![AppRule::new(&c.app_bundle_id, TrustLevel::Trusted)];
        let delete = vec![RiskCategory::Delete];
        for e in &c.elements {
            elements += 1;
            let tap = Action::Tap { element: e.index };
            let mut line = format!("{name}\t{}\t{:?}\t{:?}", e.index, e.role, e.label);
            for (tag, p) in [
                ("default", Policy::default()),
                ("denied", denying(RiskCategory::Delete)),
                (
                    "trusted",
                    Policy {
                        app_rules: trusted.clone(),
                        ..Policy::default()
                    },
                ),
                (
                    "trusted, denied",
                    Policy {
                        app_rules: trusted.clone(),
                        deny_categories: delete.clone(),
                        ..Policy::default()
                    },
                ),
            ] {
                let d = match evaluate(&p, &tap, &c, None) {
                    Decision::Allow => "allowed".to_owned(),
                    Decision::Deny(_) => "refused".to_owned(),
                    Decision::Confirm(r) => format!("asked {:?}", r.category),
                };
                line.push_str(&format!("\t{tag}: {d}"));
                let kind = d.split(' ').next().unwrap_or_default();
                *counts.entry(format!("{tag}: {kind}")).or_default() += 1;
            }
            lines.push(line);
        }
    }
    println!("{elements} elements: {counts:#?}");
    if let Ok(p) = std::env::var("JARVIS_SURVEY_DUMP") {
        std::fs::write(p, lines.join("\n")).unwrap();
    }
    let want: BTreeMap<String, usize> =
        DECIDED.iter().map(|(k, n)| ((*k).to_owned(), *n)).collect();
    assert_eq!(counts, want);
}

/// The same before the pass (`5b18e88`), where every line of the dump was the same too. (Ten
/// refused ones fewer since REAL-9, see [`REFUSED`].)
const DECIDED: [(&str, usize); 12] = [
    ("default: allowed", 2123),
    ("default: asked", 125),
    ("default: refused", 14),
    ("denied: allowed", 2123),
    ("denied: asked", 80),
    ("denied: refused", 59),
    ("trusted, denied: allowed", 2124),
    ("trusted, denied: asked", 79),
    ("trusted, denied: refused", 59),
    ("trusted: allowed", 2124),
    ("trusted: asked", 124),
    ("trusted: refused", 14),
];
