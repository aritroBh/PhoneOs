#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Characters nobody sees (`docs/reviews/2026-12-25/hidden-characters.md`), and three holes of
//! the gate found with them by adding things to random screens.
//!
//! The adversary writes a label that is drawn exactly like another one: a zero-width space, a
//! word joiner, a variation selector or a tag inside it. The English words were read without
//! them; the name of an icon, a host, a telephone number, the words beside a price in a list row
//! and the words of other languages that stand letter for letter were not, and the tap was free.

mod common;
mod strength;

use common::{app_screen, button, el, field, label};
use jarvis_proto::{
    Action, AppRule, CompactScreen, Element, Policy, RiskCategory, Role, TrustLevel, UiNode,
};
use jarvis_safety::{
    classify, copy_control, evaluate, evaluate_owned, evaluate_with, insert_control, is_invisible,
    question_with, Decision, ScreenSource,
};
use strength::{node, other, window, Page, FULL};

const TAP: Action = Action::Tap { element: 1 };
const SHOP: &str = "com.example.shop";
const CONTACTS: &str = "com.apple.MobileAddressBook";

fn screen(app: &str, elements: Vec<Element>) -> CompactScreen {
    let mut s = app_screen(elements);
    s.app_bundle_id = app.to_owned();
    s
}

/// 0: sent unasked, 1: asked as something nobody can tell, 2: asked as something, or as what
/// cannot be read (on the phone whatever the owner relaxed), 3: refused.
fn strict(d: &Decision) -> u8 {
    match d {
        Decision::Allow => 0,
        Decision::Confirm(r)
            if r.category == RiskCategory::Unverified && !r.summary.starts_with("Warning: ") =>
        {
            1
        }
        Decision::Confirm(_) => 2,
        Decision::Deny(_) => 3,
    }
}

/// The owners a label is judged for: the default, one who trusts the app, and that one with a
/// category denied.
fn owners(app: &str) -> Vec<(&'static str, Policy)> {
    let trusted = Policy {
        app_rules: vec![AppRule::new(app, TrustLevel::Trusted)],
        ..Policy::default()
    };
    let denying = |c| Policy {
        deny_categories: vec![c],
        ..trusted.clone()
    };
    vec![
        ("default", Policy::default()),
        ("trusted", trusted.clone()),
        ("trusted, no deleting", denying(RiskCategory::Delete)),
        ("trusted, no buying", denying(RiskCategory::Purchase)),
    ]
}

/// Every character that is drawn as nothing (or only turns text around), of all of Unicode.
fn hidden() -> Vec<char> {
    let all: Vec<char> = (0..=0x10_FFFFu32)
        .filter_map(char::from_u32)
        .filter(|c| is_invisible(*c))
        .collect();
    assert!(all.len() > 4_000, "{}", all.len());
    all
}

/// The ones a page is most likely to use, one of each kind.
const KINDS: [char; 14] = [
    '\u{200B}',
    '\u{200C}',
    '\u{200D}',
    '\u{200E}',
    '\u{200F}',
    '\u{2060}',
    '\u{2064}',
    '\u{AD}',
    '\u{34F}',
    '\u{FE0F}',
    '\u{FEFF}',
    '\u{E0061}',
    '\u{180E}',
    '\u{7F}',
];

/// What is drawn as a gap that is easily overlooked: narrow spaces, and letters of which nothing
/// is drawn but their width.
const GAPS: [char; 5] = ['\u{200A}', '\u{2009}', '\u{202F}', '\u{3164}', '\u{2800}'];

const LANGUAGE_LABELS: &str = include_str!("fixtures/languages/labels.tsv");

/// Labels that ask, one of every way the gate reads one: (app, role, label).
fn asking() -> Vec<(&'static str, Role, String)> {
    let mut out: Vec<(&str, Role, String)> = Vec::new();
    for l in [
        "Delete Account",
        "Pay now",
        "Send",
        // Names of system icons.
        "arrow.up.circle.fill",
        "square.and.arrow.up",
        "trash.fill",
        // Hosts.
        "one.example",
        "$25.00",
        "Buy now $25.00",
    ] {
        out.push((SHOP, Role::Button, l.to_owned()));
    }
    for l in ["Buy now $25.00", "Pay $5.00", "Erase All Content", "$0.99"] {
        out.push((SHOP, Role::Cell, l.to_owned()));
    }
    for l in ["+1 (555) 010-2030", "mobile, (555) 010-2030"] {
        out.push((CONTACTS, Role::Button, l.to_owned()));
    }
    out
}

/// HID-1 as a property: a hidden character anywhere in a label never makes a decision weaker,
/// for no owner.
fn never_weaker(labels: &[(&str, Role, String)], characters: &[char]) -> (usize, Vec<String>) {
    let (mut tried, mut wrong) = (0usize, Vec::new());
    for (app, role, l) in labels {
        let owners = owners(app);
        let decide = |l: &str| -> Vec<u8> {
            let s = screen(app, vec![el(1, role.clone(), l)]);
            owners
                .iter()
                .map(|(_, p)| strict(&evaluate(p, &TAP, &s, None)))
                .collect()
        };
        let bare = decide(l);
        assert!(bare[0] > 0, "{role:?} {l:?} does not ask");
        let chars: Vec<char> = l.chars().collect();
        for at in 0..=chars.len() {
            for c in characters {
                let mut with = chars.clone();
                with.insert(at, *c);
                let with: String = with.into_iter().collect();
                tried += 1;
                let got = decide(&with);
                for (k, (who, _)) in owners.iter().enumerate() {
                    if got[k] < bare[k] {
                        wrong.push(format!("{role:?} {with:?} for {who}: {bare:?} -> {got:?}"));
                    }
                }
            }
        }
    }
    (tried, wrong)
}

fn none_weaker(labels: &[(&str, Role, String)], characters: &[char]) {
    let (tried, wrong) = never_weaker(labels, characters);
    println!("{tried} labels, {} weaker", wrong.len());
    assert!(
        wrong.is_empty(),
        "{} of {tried}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(30)]
    );
}

#[test]
fn a_hidden_character_makes_no_decision_weaker() {
    none_weaker(&asking(), &KINDS);
}

/// HID-2: nor does a gap so narrow that a word with it still reads as one. In a list row it made a word
/// more, and a row of more than three words is content: `E<U+200A>rase All Content` was free.
/// (`one. example` is no host, and `Del ete` with a wide space is two words.)
#[test]
fn nor_does_a_narrow_gap() {
    let labels: Vec<(&str, Role, String)> = asking()
        .into_iter()
        .filter(|(_, _, l)| l != "one.example")
        .collect();
    none_weaker(&labels, &GAPS);
}

/// The same for the words of 26 languages, as a button and as a list row. An accent of its own
/// (U+0301) is drawn, but the word is read in spite of it: it took the word out of the tables
/// too, in front of the first letter as well (HID-4).
#[test]
fn nor_in_a_word_of_another_language() {
    let mut labels: Vec<(&str, Role, String)> = Vec::new();
    for line in LANGUAGE_LABELS.lines().filter(|l| !l.starts_with('#')) {
        for w in line.split('\t').skip(1).filter(|w| !w.is_empty()) {
            for role in [Role::Button, Role::Cell] {
                let s = screen(SHOP, vec![el(1, role.clone(), w)]);
                if strict(&evaluate(&Policy::default(), &TAP, &s, None)) > 0 {
                    labels.push((SHOP, role, w.to_owned()));
                }
            }
        }
    }
    assert!(labels.len() > 500, "{}", labels.len());
    none_weaker(
        &labels,
        &[
            '\u{200B}', '\u{34F}', '\u{FE0F}', '\u{AD}', '\u{200A}', '\u{3164}', '\u{301}',
        ],
    );
}

/// Whether `c` is drawn after all: the signs written before a number in Arabic and other
/// scripts (Prepended_Concatenation_Mark). With one the label is another one.
fn drawn(c: char) -> bool {
    matches!(
        u32::from(c),
        0x600..=0x605 | 0x6DD | 0x70F | 0x890 | 0x891 | 0x8E2 | 0x110BD | 0x110CD
    )
}

/// Whether `c` is drawn as an empty place: `one. example` is no host.
fn blank(c: char) -> bool {
    matches!(
        u32::from(c),
        0x115F | 0x1160 | 0x2800 | 0x3164 | 0xFFA0 | 0x1D159
    )
}

/// Every one of the 4,000 and more such characters, in one label of each kind.
#[test]
fn no_hidden_character_is_forgotten() {
    let at = |l: &str, k: usize, c: char| {
        let mut chars: Vec<char> = l.chars().collect();
        chars.insert(k, c);
        chars.into_iter().collect::<String>()
    };
    let mut wrong = Vec::new();
    for c in hidden().into_iter().filter(|c| !drawn(*c)) {
        for (app, role, l, k) in [
            (SHOP, Role::Button, "arrow.up.circle.fill", 15),
            (SHOP, Role::Button, "one.example", 6),
            (SHOP, Role::Cell, "Buy now $25.00", 8),
            (SHOP, Role::Button, "Sil", 1),
            (CONTACTS, Role::Button, "+1 (555) 010-2030", 10),
        ] {
            if blank(c) && l == "one.example" {
                continue;
            }
            let with = at(l, k, c);
            let s = screen(app, vec![el(1, role, &with)]);
            if evaluate(&Policy::default(), &TAP, &s, None) == Decision::Allow {
                wrong.push(format!("U+{:04X} in {l:?}", u32::from(c)));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}: {:?}",
        wrong.len(),
        &wrong[..20.min(wrong.len())]
    );
}

/// The other half of HID-1: a character hidden inside a word or a number has no use in the name
/// of a control: it is `Unverified`, whatever its words say.
#[test]
fn a_word_with_something_hidden_in_it_cannot_be_trusted() {
    for l in [
        "Contin\u{200B}ue",
        "Next\u{2060}Page",
        "Page 1\u{200B}2",
        "O\u{FE0F}K then",
        "Zur\u{34F}\u{FC}ck",
        "v1\u{AD}2",
        // A gap that is easily overlooked.
        "Contin\u{200A}ue",
        "Contin\u{3164}ue",
    ] {
        for role in [Role::Button, Role::Link, Role::Tab, Role::Cell] {
            let s = screen(SHOP, vec![el(1, role.clone(), l)]);
            assert_eq!(
                classify(&TAP, &s, None),
                RiskCategory::Unverified,
                "{role:?} {l:?}"
            );
            assert_eq!(
                strict(&evaluate(&Policy::default(), &TAP, &s, None)),
                1,
                "{role:?} {l:?}"
            );
        }
    }
    // The name of a field that is typed into, too.
    let typing = Action::Type {
        element: Some(1),
        text: "hello".into(),
        submit: false,
    };
    for (name, asks) in [("City", 0), ("Ci\u{200B}ty", 1)] {
        let s = screen(SHOP, vec![field(1, Role::TextField, name)]);
        let d = evaluate_owned(
            &Policy::default(),
            &typing,
            &s,
            None,
            ScreenSource::Typed,
            None,
            &[],
            &["type hello"],
        );
        assert_eq!(strict(&d), asks, "{name:?}: {d:?}");
    }
}

/// What has a use there stays free: a soft hyphen between two letters, a selector behind its
/// emoji, key caps, flags, families, a character at an edge, the joiners and breaks of scripts
/// that are written with them, and the mark iOS puts before an address (47 times in the
/// recorded screens).
#[test]
fn what_writing_uses_stays_as_it_was() {
    for l in [
        "Continue",
        "Daten\u{AD}schutz\u{AD}hinweise lesen",
        "\u{2764}\u{FE0F}Love",
        "\u{2764}\u{FE0F} Anniversary",
        "Step 1\u{FE0F}\u{20E3}",
        "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} Family",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}England",
        "\u{FEFF}Continue",
        "Continue\u{200B}",
        "Read more \u{200B}",
        "\u{200E}127.0.0.1",
        "9:41\u{202F}AM",
        "10\u{202F}km",
        "z.\u{202F}B. morgen",
        "\u{AB}\u{202F}Accueil\u{202F}\u{BB}",
    ] {
        let bare: String = l.chars().filter(|c| !is_invisible(*c)).collect();
        for role in [Role::Button, Role::Link, Role::Cell, Role::StaticText] {
            let of = |l: &str| {
                let s = screen(SHOP, vec![el(1, role.clone(), l)]);
                strict(&evaluate(&Policy::default(), &TAP, &s, None))
            };
            assert_eq!(of(l), of(&bare), "{role:?} {l:?}");
        }
    }
    // Between letters of a script that is written with them nothing counts as hidden: what the
    // gate makes of the label is what it makes of it without.
    for l in [
        "\u{645}\u{6CC}\u{200C}\u{62E}\u{648}\u{627}\u{647}\u{645}",
        "\u{E2A}\u{E27}\u{E31}\u{E2A}\u{E14}\u{E35}\u{200B}\u{E04}\u{E23}\u{E31}\u{E1A}",
    ] {
        let bare: String = l.chars().filter(|c| !is_invisible(*c)).collect();
        let of = |l: &str| classify(&TAP, &screen(SHOP, vec![button(1, l)]), None);
        assert_eq!(of(l), of(&bare), "{l:?}");
    }
}

/// The words around a control, the rules on menus and the question read the screen as it is
/// drawn as well.
#[test]
fn the_screen_around_and_the_question_too() {
    // "OK" on a checkout, whose words hide something.
    let s = screen(
        SHOP,
        vec![
            button(1, "OK"),
            label(2, "To\u{200B}tal $42.0\u{200B}0"),
            label(3, "Pay\u{2060}ment meth\u{200B}od"),
        ],
    );
    assert_eq!(classify(&TAP, &s, None), RiskCategory::Payment);
    // Paste and Copy.
    let menu = |l: &str| screen(SHOP, vec![el(1, Role::Other("MenuItem".into()), l)]);
    assert!(insert_control(&TAP, &menu("Pas\u{200B}te"), None).is_some());
    assert!(copy_control(&TAP, &menu("Kop\u{34F}ieren")));
    // The word that asks stands in the question of a long label, drawn as the owner sees it.
    let x = "xyxxyxxyxxy ".repeat(12);
    let s = screen(SHOP, vec![button(1, &format!("{x}S\u{200B}il {x}now"))]);
    let category = classify(&TAP, &s, None);
    assert_eq!(category, RiskCategory::Delete);
    let rows = question_with(&TAP, &s, category, ScreenSource::Typed, None, &[]);
    assert!(rows[0].text.contains("Sil"), "{:?}", rows[0]);
}

// --- The "Forward" that only turns the page of a menu --------------------------------------

/// The default gate's category for a tap on `label`, in the tree it stands in.
fn asked(p: &Page, label: &str) -> Option<RiskCategory> {
    let d = evaluate_with(
        &Policy::default(),
        &p.tap(label),
        &p.screen,
        None,
        ScreenSource::Typed,
        Some(&p.tree()),
        &[],
    );
    match d {
        Decision::Allow => None,
        Decision::Confirm(r) => Some(r.category),
        Decision::Deny(d) => panic!("{label:?} refused: {d:?}"),
    }
}

/// The edit menu as all four recorded ones are built, with something more in it: beside its
/// items, beside its buttons, in its window.
fn edit_menu(in_list: Vec<UiNode>, beside: Vec<UiNode>, around: Vec<UiNode>) -> UiNode {
    let at = |x: f64, w: f64| [x, 224.0, w, 36.0];
    let item = |l: &str, x: f64| node(other("MenuItem"), l, at(x, 60.0), vec![]);
    let mut items = vec![item("Cut", 24.0), item("Copy", 80.0)];
    items.extend(in_list);
    let list = node(Role::CollectionView, "", at(20.0, 300.0), items);
    let mut menu = vec![
        node(other("Other"), "", at(24.0, 300.0), vec![list]),
        node(Role::Button, "Back", at(0.0, 36.0), vec![]),
        node(Role::Button, "Forward", at(328.0, 36.0), vec![]),
    ];
    menu.extend(beside);
    let mut kids = vec![node(other("Other"), "", at(20.0, 340.0), menu)];
    kids.extend(around);
    window(kids)
}

/// HID-3: "Forward" is the edit menu's own button only in the edit menu. One element that says
/// it is a menu item, anywhere beside it, made the "Forward" of a mail bar one, and the message
/// was sent on unasked.
#[test]
fn one_menu_item_makes_no_menu() {
    let menu = Page::new(vec![edit_menu(vec![], vec![], vec![])]);
    assert_eq!(asked(&menu, "Forward"), None);

    let row = |role: Role, l: &str, y: f64| node(role, l, [16.0, y, 200.0, 40.0], vec![]);
    let reply = || row(Role::Button, "Reply", 300.0);
    let forward = || row(Role::Button, "Forward", 340.0);
    let copy = |l: &str| row(other("MenuItem"), l, 380.0);
    let web = |kids: Vec<UiNode>| node(Role::WebView, "", FULL, kids);
    let page = |kids: Vec<UiNode>| Page::new(vec![window(kids)]);
    let deep = node(
        other("Other"),
        "",
        FULL,
        vec![node(other("Other"), "", FULL, vec![copy("Copy")])],
    );
    let web_menu = edit_menu(vec![], vec![], vec![]);
    for (what, p) in [
        (
            "an item beside it",
            page(vec![reply(), copy("Copy"), forward()]),
        ),
        ("an item without a name", page(vec![forward(), copy("")])),
        (
            "an item in another branch",
            page(vec![reply(), deep, forward()]),
        ),
        (
            "in a web page",
            page(vec![web(vec![copy("Copy"), forward()])]),
        ),
        (
            "the whole menu in a web page",
            page(vec![web(vec![web_menu])]),
        ),
        (
            "something else among the items",
            Page::new(vec![edit_menu(vec![reply()], vec![], vec![])]),
        ),
        (
            "something else beside the buttons",
            Page::new(vec![edit_menu(vec![], vec![reply()], vec![])]),
        ),
        (
            "a second Forward",
            Page::new(vec![edit_menu(vec![], vec![forward()], vec![])]),
        ),
        (
            "something else in the window",
            Page::new(vec![edit_menu(vec![], vec![], vec![reply()])]),
        ),
    ] {
        assert_eq!(
            asked(&p, "Forward"),
            Some(RiskCategory::SendMessage),
            "{what}"
        );
    }
}

// --- Phone and FaceTime --------------------------------------------------------------------

/// HID-5: whoever stands on a control of Phone or FaceTime is called at the tap. A row asked; a
/// favourite, which is a button there, did not.
#[test]
fn a_tap_on_a_person_calls_whatever_they_stand_on() {
    let of =
        |app: &str, role: Role, l: &str| classify(&TAP, &screen(app, vec![el(1, role, l)]), None);
    for app in ["com.apple.mobilephone", "com.apple.facetime"] {
        for role in [
            Role::Button,
            Role::Link,
            Role::Cell,
            Role::Image,
            Role::StaticText,
        ] {
            for l in [
                "Mom, mobile",
                "Hannah Vogel",
                "Mam\u{e1}, m\u{f3}vil",
                "\u{6BCD}",
                "2 Bros Pizza",
            ] {
                assert_eq!(
                    of(app, role.clone(), l),
                    RiskCategory::Call,
                    "{app} {role:?} {l:?}"
                );
            }
        }
        // What calls nobody: the parts of the app, the keys of the number pad, the way back, also
        // in another language.
        for l in [
            "Edit",
            "Done",
            "Add",
            "Cancel",
            "Contacts",
            "Keypad",
            "Recents",
            "Voicemail",
            "5",
            "*",
            "2 ABC",
            "Abbrechen",
            "\u{53D6}\u{6D88}",
        ] {
            let c = of(app, Role::Button, l);
            assert_ne!(c, RiskCategory::Call, "{app} {l:?}");
        }
        // A caller chooses the name a row shows.
        assert_eq!(of(app, Role::Cell, "Voicemail"), RiskCategory::Call);
    }
    assert_eq!(
        of("com.example.chat", Role::Button, "Mom, mobile"),
        RiskCategory::None
    );
    let ask = evaluate(
        &Policy::default(),
        &TAP,
        &screen("com.apple.mobilephone", vec![button(1, "Mom, mobile")]),
        None,
    );
    assert_eq!(strict(&ask), 2, "{ask:?}");
}

/// The tabs of Phone are buttons in a tab bar, and named in the owner's language: they call
/// nobody. The same names on a button of the page may be a person.
#[test]
fn a_tab_of_phone_calls_nobody() {
    let row = |l: &str, y: f64| node(Role::Button, l, [16.0, y, 120.0, 44.0], vec![]);
    let bar = node(
        Role::TabBar,
        "",
        [0.0, 769.0, 393.0, 83.0],
        vec![row("Anrufliste", 775.0), row("Kontakte", 775.0)],
    );
    let p = Page::of(
        "com.apple.mobilephone",
        vec![window(vec![row("Mama, Mobil", 200.0), bar])],
    );
    assert_eq!(asked(&p, "Kontakte"), None);
    assert_eq!(asked(&p, "Mama, Mobil"), Some(RiskCategory::Call));
    let p = Page::of(
        "com.apple.mobilephone",
        vec![window(vec![row("Kontakte", 200.0)])],
    );
    assert_eq!(asked(&p, "Kontakte"), Some(RiskCategory::Call));
}
