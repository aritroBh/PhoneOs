#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What the tables of other languages (`jarvis-safety/src/lang.rs`) cost: how many labels
//! that ask nothing in English, on real screens and in the interfaces of the 26 languages
//! gain a category from them. Each reading is compared with the same one without the tables
//! (`reference::english_only`).

mod common;

use std::collections::BTreeSet;

use common::ios::parse_screen;
use jarvis_proto::{
    Action, AppRule, CompactScreen, Element, Policy, Rect, RiskCategory, Role, TrustLevel, UiNode,
};
use jarvis_safety::reference::{english_only, languages_reading};
use jarvis_safety::{classify, evaluate, Decision};

const ROLES: [Role; 6] = [
    Role::Button,
    Role::Cell,
    Role::Link,
    Role::StaticText,
    Role::Switch,
    Role::Tab,
];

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

/// The category the tables of other languages give a tap on `label` in some role, in an
/// ordinary app, Settings or Contacts, that it does not have without them.
fn gains(label: &str) -> Option<RiskCategory> {
    let a = Action::Tap { element: 1 };
    ROLES.iter().find_map(|role| {
        [
            "com.example.app",
            "com.apple.Preferences",
            "com.apple.MobileAddressBook",
        ]
        .into_iter()
        .find_map(|bundle| {
            let s = screen_with(label, role.clone(), bundle);
            let with = classify(&a, &s, None);
            (with != english_only(|| classify(&a, &s, None))).then_some(with)
        })
    })
}

fn trees(dir: std::path::PathBuf, out: &mut Vec<String>) {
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
            trees(p, out);
        } else if p.to_string_lossy().contains("/tests/fixtures/") && name.ends_with(".txt") {
            out.extend(std::fs::read_to_string(&p));
        }
    }
}

fn texts(n: &UiNode, out: &mut BTreeSet<String>) {
    for t in [&n.label, &n.value, &n.placeholder].into_iter().flatten() {
        if !t.trim().is_empty() {
            out.insert(t.clone());
        }
    }
    for c in &n.children {
        texts(c, out);
    }
}

/// The captured screens of real phones and simulators: of every text on them (English, and
/// German on one phone) one gains a category, the German "Löschen" (Delete), rightly.
#[test]
fn one_text_of_the_real_screens_gains_a_category() {
    let mut files = Vec::new();
    trees(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .to_path_buf(),
        &mut files,
    );
    let (mut n, mut all) = (0usize, BTreeSet::new());
    for f in &files {
        let typed = f
            .split("\n== raw XCUITest snapshot")
            .next()
            .unwrap_or_default();
        if let Ok(s) = parse_screen(typed) {
            n += 1;
            texts(&s.root, &mut all);
        }
    }
    assert!(n >= 142, "{n} trees");
    assert!(all.len() >= 970, "{} texts", all.len());
    let gained: Vec<(String, RiskCategory)> = all
        .iter()
        .filter_map(|t| gains(t).map(|c| (t.clone(), c)))
        .collect();
    println!("{n} trees, {} texts, gained: {gained:?}", all.len());
    assert_eq!(gained, [("Löschen".to_owned(), RiskCategory::Delete)]);
}

/// The string literals of a test file.
fn literals(source: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for line in source.lines() {
        let line = line.trim();
        if line.starts_with("//") {
            continue;
        }
        let mut rest = line;
        while let Some(from) = rest.find('"') {
            let Some(len) = rest[from + 1..].find('"') else {
                break;
            };
            let t = &rest[from + 1..from + 1 + len];
            if !t.trim().is_empty() && !t.contains('\\') && !t.contains('{') {
                out.insert(t.to_owned());
            }
            rest = &rest[from + 2 + len..];
        }
    }
    out
}

/// The English labels the earlier surveys and reviews collected (all capitals, names,
/// abbreviations, digits beside letters, handles, prices, song titles, file names): none
/// gains a category. The labels of other languages among them that do are listed with what
/// they mean, and each is right.
#[test]
fn no_english_label_of_the_surveys_gains_a_category() {
    let mut all = BTreeSet::new();
    for source in [
        include_str!("pass36_survey.rs"),
        include_str!("lookalike_survey.rs"),
        include_str!("pass36_breakit.rs"),
        include_str!("pass37_breakit.rs"),
        include_str!("pass37_fixes.rs"),
        include_str!("pass38_breakit.rs"),
        include_str!("pass38_fixes.rs"),
        include_str!("../../jarvis-safety/tests/pass36_fixes.rs"),
        include_str!("../../jarvis-safety/tests/pass37_fixes.rs"),
        include_str!("../../jarvis-safety/tests/pass38_fixes.rs"),
        include_str!("../../jarvis-safety/tests/classify_labels.rs"),
        include_str!("../../jarvis-safety/tests/summary_facts.rs"),
        include_str!("../../jarvis-sim/src/builtin.rs"),
    ] {
        all.extend(literals(source));
    }
    let gained: Vec<(String, RiskCategory)> = all
        .iter()
        .filter_map(|t| gains(t).map(|c| (t.clone(), c)))
        .collect();
    println!("{} labels, gained: {gained:#?}", all.len());
    assert!(all.len() > 1_500, "{}", all.len());
    let expected: Vec<(String, RiskCategory)> =
        GAINED.iter().map(|(l, c)| ((*l).to_owned(), *c)).collect();
    assert_eq!(gained, expected);
}

/// The labels of other languages in those files that the tables read.
const GAINED: &[(&str, RiskCategory)] = &[];

/// How many of a language's 200 harmless labels gain a category from the tables, as measured
/// on this commit. They are of two kinds: a noun that is also what the button says (Japanese
/// 返信 is "reply" and "replies", Chinese 付款 "pay" and "payment"; most languages with an
/// alphabet have two words), and a word for turning something on or off where English says
/// "mute". Everything else of the 5,400 labels stays what it was.
const FLAGGED: &[(&str, usize)] = &[
    ("de", 1),
    ("fr", 1),
    ("es", 1),
    ("pt", 1),
    ("it", 0),
    ("nl", 1),
    ("sv", 2),
    ("da", 1),
    ("no", 2),
    ("pl", 1),
    ("cs", 0),
    ("ro", 1),
    ("hu", 1),
    ("tr", 0),
    ("el", 1),
    ("ru", 4),
    ("uk", 0),
    ("id", 3),
    ("vi", 4),
    ("ar", 1),
    ("he", 2),
    ("hi", 5),
    ("th", 8),
    ("ja", 11),
    ("ko", 11),
    ("zh-Hans", 9),
    ("zh-Hant", 8),
];

#[test]
fn harmless_labels_of_each_language() {
    let mut rows: Vec<(&str, &str, &str)> = Vec::new();
    for line in include_str!("fixtures/languages/harmless_labels.tsv").lines() {
        if line.starts_with('#') {
            continue;
        }
        let mut cells = line.split('\t');
        rows.push((
            cells.next().unwrap(),
            cells.next().unwrap(),
            cells.next().unwrap(),
        ));
    }
    let trusted = Policy {
        app_rules: vec![AppRule::new("com.example.app", TrustLevel::Trusted)],
        ..Policy::default()
    };
    let tap = Action::Tap { element: 1 };
    let codes: Vec<&str> = jarvis_safety::languages().iter().map(|l| l.0).collect();
    let mut measured = Vec::new();
    let (mut asks, mut asked_before) = (0usize, 0usize);
    for code in codes {
        let of: Vec<_> = rows.iter().filter(|r| r.0 == code).collect();
        assert!(of.len() >= 150, "{code}: {} labels", of.len());
        let mut flagged = Vec::new();
        for (_, english, l) in &of {
            assert!(
                matches!(
                    english_only(|| jarvis_safety::label_risk(english)),
                    RiskCategory::None
                ),
                "{english:?} is not harmless in English"
            );
            let s = screen_with(l, Role::Button, "com.example.app");
            let with = classify(&tap, &s, None);
            if with != english_only(|| classify(&tap, &s, None)) {
                flagged.push(format!(
                    "{english} = {l}: {with:?} ({:?})",
                    languages_reading(l)
                ));
            }
            let ask = |d: Decision| usize::from(d != Decision::Allow);
            asks += ask(evaluate(&trusted, &tap, &s, None));
            asked_before += ask(english_only(|| evaluate(&trusted, &tap, &s, None)));
        }
        println!("{code}: {} of {} gain a category", flagged.len(), of.len());
        for f in &flagged {
            println!("  {f}");
        }
        measured.push((code, flagged.len()));
    }
    println!(
        "asked in a trusted app: {asks} of {} (without the tables {asked_before})",
        rows.len()
    );
    assert_eq!(measured, FLAGGED);
}
