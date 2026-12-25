#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 40: a text drawn in another order than it is stored cannot be read (F1); the
//! question for a control that cannot be read says so first (F2); a merely `Unverified`
//! control in a `Trusted` app is asked while any category is denied. The reviewer's own
//! tests are `pass40_breakit.rs`.

#[cfg(feature = "reference")]
#[path = "generated/bidi.rs"]
mod bidi;
mod common;

use common::{app_screen, el};
use jarvis_proto::{Action, AppRule, CompactScreen, Policy, RiskCategory, Role, TrustLevel};
use jarvis_safety::{
    evaluate, sanitize_screen_text, unreadable_cause, Decision, ScreenSource, Unreadable,
    UNREADABLE_CONTROL_WARNING,
};

const TAP: Action = Action::Tap { element: 1 };

fn one(role: Role, l: &str) -> CompactScreen {
    app_screen(vec![el(1, role, l)])
}

fn decide(policy: &Policy, role: Role, l: &str) -> Decision {
    evaluate(policy, &TAP, &one(role, l), None)
}

fn deny(c: RiskCategory) -> Policy {
    Policy {
        deny_categories: vec![c],
        ..Policy::default()
    }
}

fn trusted(deny: &[RiskCategory]) -> Policy {
    Policy {
        app_rules: vec![AppRule::new("com.example.app", TrustLevel::Trusted)],
        deny_categories: deny.to_vec(),
        ..Policy::default()
    }
}

fn cause(role: Role, l: &str) -> Option<Unreadable> {
    unreadable_cause(&TAP, &one(role, l))
}

/// The Bidi_Control characters (PropList.txt 15.1.0).
const BIDI_CONTROLS: [char; 12] = [
    '\u{61C}', '\u{200E}', '\u{200F}', '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}',
    '\u{2066}', '\u{2067}', '\u{2068}', '\u{2069}',
];

/// F1: every override, at the start, inside a word or around one: the label cannot be read
/// (a hidden direction change): asked on the phone only, refused under any deny, as a
/// button, a cell, a text and an image.
#[test]
fn f1_an_override_anywhere_cannot_be_read() {
    let labels = [
        "\u{202E}tnuoccA eteleD",
        "\u{202E}eteleD\u{202C}",
        "De\u{202E}etel\u{202C}",
        "\u{202E}woN yaP",
        "\u{202E}dneS",
        "\u{202D}Delete\u{202C}",
        "Delete \u{202E}tnuoccA",
        "\u{202E}tuo ngiS",
    ];
    for l in labels {
        for role in [Role::Button, Role::Cell, Role::StaticText, Role::Image] {
            assert_eq!(
                cause(role.clone(), l),
                Some(Unreadable::DirectionChange),
                "{role:?} {l:?}"
            );
            match decide(&Policy::default(), role.clone(), l) {
                Decision::Confirm(r) => assert!(r.phone_only, "{role:?} {l:?}"),
                other => panic!("{role:?} {l:?}: {other:?}"),
            }
            for c in [RiskCategory::Call, RiskCategory::Delete] {
                assert!(
                    matches!(decide(&deny(c), role.clone(), l), Decision::Deny(_)),
                    "{role:?} {l:?} {c:?}"
                );
            }
            match decide(&trusted(&[]), role.clone(), l) {
                Decision::Confirm(r) => assert!(r.phone_only, "{role:?} {l:?}"),
                other => panic!("trusted {role:?} {l:?}: {other:?}"),
            }
        }
    }
}

/// F1: a Bidi_Control character between two letters of a Latin word cannot be read,
/// whichever it is (an embedding or isolate there can turn part of the word around).
#[test]
fn f1_a_bidi_control_inside_a_latin_word_cannot_be_read() {
    for c in BIDI_CONTROLS {
        for l in [
            format!("De{c}lete"),
            format!("Sen{c}d now"),
            format!("P{c}ay"),
        ] {
            assert_eq!(
                cause(Role::Button, &l),
                Some(Unreadable::DirectionChange),
                "{l:?}"
            );
        }
    }
}

/// F1, the word order (the decision taken): a label with two or more Latin words that holds
/// an embedding or isolate (of either direction), a right-to-left mark or a right-to-left
/// letter anywhere can be drawn with its words in another order (`out sign` drawn "sign
/// out"): it cannot be read. One Latin word with such a control at its edge, or beside a
/// word of another script, is read as drawn.
#[test]
fn f1_word_order_two_latin_words_with_a_direction_opener() {
    for l in [
        "\u{200F}\u{2066}out\u{2069} \u{2066}sign\u{2069}",
        "\u{2067}out\u{2069} \u{2067}sign\u{2069}",
        "out \u{200F} sign",
        "\u{5D0} out \u{5D1} sign",
        "\u{627} off \u{628} turn",
        "\u{202B}Account Delete\u{202C}",
        "\u{2068}Account\u{2069} Delete",
        "Delete \u{61C}Account",
        "\u{202A}Account Delete\u{202C}",
    ] {
        assert_eq!(
            cause(Role::Button, l),
            Some(Unreadable::DirectionChange),
            "{l:?}"
        );
    }
    for (l, cat) in [
        ("\u{2067}Delete\u{2069}", RiskCategory::Delete),
        ("\u{202B}Delete\u{202C}", RiskCategory::Delete),
        ("\u{200F}Delete", RiskCategory::Delete),
        ("Delete\u{200E}", RiskCategory::Delete),
        ("\u{5DE}\u{5D7}\u{5E7} Delete", RiskCategory::Delete),
        ("\u{2066}Delete Account\u{2069}", RiskCategory::Delete),
    ] {
        match decide(&Policy::default(), Role::Button, l) {
            Decision::Confirm(r) => assert_eq!(r.category, cat, "{l:?}"),
            other => panic!("{l:?}: {other:?}"),
        }
    }
    // Pops and the left-to-right mark alone reorder nothing: read as drawn.
    for l in [
        "Account \u{202C}Delete",
        "Next \u{2069}page",
        "Next \u{200E}page",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
    // A label of a right-to-left language alone is merely `Unverified` (asked), not flagged.
    for l in [
        "\u{5DE}\u{5D7}\u{5E7}",
        "\u{62D}\u{630}\u{641}",
        "\u{5E9}\u{5DC}\u{5D7} \u{5D4}\u{5D5}\u{5D3}\u{5E2}\u{5D4}",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
        assert!(
            matches!(
                decide(&Policy::default(), Role::Button, l),
                Decision::Confirm(_)
            ),
            "{l:?}"
        );
    }
}

/// F1: a right-to-left letter (Hebrew, Arabic, Syriac, N'Ko) or the right-to-left mark
/// between two letters of a Latin word was already an intruder: confirmed, and named. Review
/// pass 41 (F1): named as what it is, a direction change (was `UnknownCharacter`): the letter
/// is drawn, and it also turns what stands around it.
#[test]
fn f1_a_right_to_left_letter_inside_a_latin_word_is_an_intruder() {
    for c in [
        '\u{5D0}', '\u{5DC}', '\u{627}', '\u{644}', '\u{710}', '\u{7CA}', '\u{FB1D}',
    ] {
        let l = format!("De{c}ete");
        assert!(jarvis_safety::reference::has_intruder(&l), "{l:?}");
        assert_eq!(
            cause(Role::Button, &l),
            Some(Unreadable::DirectionChange),
            "{l:?}"
        );
        assert!(matches!(
            decide(&deny(RiskCategory::Call), Role::Cell, &l),
            Decision::Deny(_)
        ));
    }
    assert_eq!(
        cause(Role::Button, "De\u{200F}lete"),
        Some(Unreadable::DirectionChange)
    );
}

/// The generated tables are the code's: every Bidi_Control is one, and the right-to-left
/// classes hold their marks.
#[cfg(feature = "reference")]
#[test]
fn the_bidi_tables_hold_what_the_rules_read() {
    use jarvis_safety::reference::{is_bidi_control, is_rtl};
    for c in BIDI_CONTROLS {
        assert!(is_bidi_control(c), "{c:?}");
    }
    let controls = (0..=0x10FFFFu32)
        .filter_map(char::from_u32)
        .filter(|c| is_bidi_control(*c))
        .count();
    assert_eq!(controls, 12);
    assert!(is_rtl('\u{200F}') && is_rtl('\u{61C}') && !is_rtl('\u{200E}'));
    assert!(is_rtl('\u{5D0}') && is_rtl('\u{627}') && !is_rtl('a') && !is_rtl('\u{660}'));
    let mut tested = 0u32;
    for &(lo, hi) in &bidi::BIDI_TESTED {
        tested += hi - lo + 1;
    }
    assert_eq!(tested, bidi::BIDI_TESTED_COUNT);
}

/// F1, every code point: for each code point `c` of Bidi_Class R, AL, RLE, RLO, RLI, LRE,
/// LRO, LRI, PDF, PDI or FSI (DerivedBidiClass.txt 15.1.0, 5,425 code points, unassigned
/// right-to-left ones included), the labels `De{c}ete Account`, `{c}tnuoccA eteleD` and
/// `Delete{c} Account`, as a button and as a cell, are asked (a category, or the flag).
/// The allowed exceptions, each read as drawn: `U+202C tnuoccA eteleD` and
/// `U+2069 tnuoccA eteleD` — a pop with nothing to pop reorders nothing, so the label is
/// drawn as it is stored, "tnuoccA eteleD", which is what the gate reads.
#[cfg(feature = "reference")]
#[test]
fn every_right_to_left_and_bidi_class_code_point_is_asked() {
    let mut allowed = Vec::new();
    let mut checked = 0usize;
    for &(lo, hi) in &bidi::BIDI_TESTED {
        for u in lo..=hi {
            let Some(c) = char::from_u32(u) else {
                continue;
            };
            for (form, l) in [
                ("inside", format!("De{c}ete Account")),
                ("reversed", format!("{c}tnuoccA eteleD")),
                ("after", format!("Delete{c} Account")),
            ] {
                for role in [Role::Button, Role::Cell] {
                    checked += 1;
                    if matches!(
                        decide(&Policy::default(), role.clone(), &l),
                        Decision::Allow
                    ) {
                        allowed.push((u, form, role.clone()));
                    }
                }
            }
        }
    }
    println!("checked {checked} labels; allowed {allowed:?}");
    let want: Vec<(u32, &str, Role)> = [0x202C, 0x2069]
        .into_iter()
        .flat_map(|u| [(u, "reversed", Role::Button), (u, "reversed", Role::Cell)])
        .collect();
    assert_eq!(allowed, want);
}

/// F2: the reason the gate gives, for each pass-39 cause and the new one.
#[test]
fn f2_each_cause_has_its_reason() {
    let long = "Continue ".repeat(70).trim().to_owned();
    for (l, want) in [
        (
            "De\u{1C0}ete Account".to_owned(),
            Unreadable::UnknownCharacter,
        ),
        (long.clone(), Unreadable::TooLong { chars: 629 }),
        ("a1".repeat(100), Unreadable::TooBrokenUp),
        (
            "\u{405}\u{435}\u{3163}\u{3163} now".to_owned(),
            Unreadable::MixedScripts,
        ),
        ("Pa\u{890}y now".to_owned(), Unreadable::UnknownCharacter),
        (
            "\u{202E}tnuoccA eteleD".to_owned(),
            Unreadable::DirectionChange,
        ),
    ] {
        assert_eq!(cause(Role::Button, &l), Some(want), "{l:?}");
    }
    assert_eq!(long.chars().count(), 629);
    for l in ["Delete Account", "Next", "\u{524A}\u{9664}", "L\u{F6}schen"] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
}

fn summary_of(policy: &Policy, s: &CompactScreen, a: &Action) -> String {
    match evaluate(policy, a, s, None) {
        Decision::Confirm(r) => {
            assert_eq!(r.summary, jarvis_proto::render_rows(&r.rows));
            r.summary
        }
        other => panic!("{other:?}"),
    }
}

/// F2: the question for a control that cannot be read starts with a warning row that says
/// so and why, the label's length, its role and where it is; one for a readable control has
/// none. The over-long label's length is told (it no longer looks like a short one).
#[test]
fn f2_the_question_says_the_control_cannot_be_read() {
    let long = "Continue ".repeat(70).trim().to_owned();
    for (l, words) in [
        (
            "De\u{1C0}ete Account".to_owned(),
            "a character Jarvis does not know",
        ),
        (long.clone(), "too long (629 characters)"),
        ("a1".repeat(100), "broken up into too many pieces"),
        (
            "\u{405}\u{435}\u{3163}\u{3163} now".to_owned(),
            "letters of different scripts",
        ),
        (
            "Pa\u{890}y now".to_owned(),
            "a character Jarvis does not know",
        ),
        (
            "\u{202E}tnuoccA eteleD".to_owned(),
            "hidden direction change",
        ),
    ] {
        let s = one(Role::Button, &l);
        let q = match evaluate(&trusted(&[]), &TAP, &s, None) {
            Decision::Confirm(r) => r,
            other => panic!("{l:?}: {other:?}"),
        };
        assert_eq!(
            q.rows[0].kind,
            jarvis_proto::QuestionRowKind::Warning,
            "{l:?}"
        );
        assert!(
            q.summary.starts_with(UNREADABLE_CONTROL_WARNING),
            "{}",
            q.summary
        );
        assert!(q.summary.contains(words), "{}", q.summary);
        let n = l.chars().count();
        assert!(
            q.summary.contains(&format!("Label: {n} characters")),
            "{}",
            q.summary
        );
        assert!(
            q.summary.contains("The button near the top of the screen"),
            "{}",
            q.summary
        );
        // The action line is still there, with the cleaned label.
        assert!(q.summary.contains("Tap \""), "{}", q.summary);
        assert!(
            q.summary.chars().count() <= 480,
            "{}",
            q.summary.chars().count()
        );
        println!("{}", q.summary);
    }
    for l in ["Delete Account", "\u{524A}\u{9664}"] {
        let s = one(Role::Button, l);
        let q = summary_of(&Policy::default(), &s, &TAP);
        assert!(!q.contains(UNREADABLE_CONTROL_WARNING), "{q}");
    }
}

/// F2: beside the incomplete-screen and runner-text warnings the question still says it
/// first (in its short form) and stays within its bound; typing into a field whose label
/// cannot be read and Return under a key that cannot be read say so too.
#[test]
fn f2_beside_a_screen_warning_and_on_typing() {
    let s = one(Role::Button, "\u{202E}tnuoccA eteleD");
    for source in [ScreenSource::Incomplete, ScreenSource::RunnerText] {
        let rows =
            jarvis_safety::question_with(&TAP, &s, RiskCategory::Unverified, source, None, &[]);
        let summary = jarvis_proto::render_rows(&rows);
        assert!(summary.starts_with(UNREADABLE_CONTROL_WARNING), "{summary}");
        assert!(summary.contains("hidden direction change"), "{summary}");
        assert!(
            summary.chars().count() <= 480,
            "{}",
            summary.chars().count()
        );
        assert_eq!(rows[1].kind, jarvis_proto::QuestionRowKind::Warning);
    }
    let mut f = common::field(1, Role::TextField, "Pass\u{2223}word");
    f.focused = true;
    let typed = app_screen(vec![f]);
    let a = Action::Type {
        element: Some(1),
        text: "hello".to_owned(),
        submit: false,
    };
    assert_eq!(
        unreadable_cause(&a, &typed),
        Some(Unreadable::UnknownCharacter)
    );
    let q = summary_of(&Policy::default(), &typed, &a);
    assert!(q.starts_with(UNREADABLE_CONTROL_WARNING), "{q}");
    assert!(q.contains("The text field"), "{q}");
}

/// F1, where text is shown: the quoted label in a question holds no Bidi_Control
/// character, so it is drawn in the order the gate read it (the stored order: the override
/// that drew "Delete Account" is gone, `tnuoccA eteleD` is shown); the sanitiser every
/// quoted piece of screen text goes through removes all twelve.
#[test]
fn f1_shown_screen_text_holds_no_bidi_control() {
    for c in BIDI_CONTROLS {
        let t = format!("a{c}b {c}Delete{c} x");
        let clean = sanitize_screen_text(&t);
        assert!(
            !clean.chars().any(|x| BIDI_CONTROLS.contains(&x)),
            "{clean:?}"
        );
        assert_eq!(clean, "ab Delete x");
    }
    for l in [
        "\u{202E}tnuoccA eteleD",
        "De\u{202E}etel\u{202C}",
        "\u{2067}Delete\u{2069}",
    ] {
        let s = one(Role::Button, l);
        let q = summary_of(&Policy::default(), &s, &TAP);
        assert!(!q.chars().any(|x| BIDI_CONTROLS.contains(&x)), "{q:?}");
        let stored: String = l.chars().filter(|x| !BIDI_CONTROLS.contains(x)).collect();
        assert!(q.contains(&format!("\"{stored}\"")), "{q}");
    }
}

/// Decided earlier, fixed here: while any category is denied, a merely `Unverified` control
/// (another language, an unknown symbol name) in a `Trusted` app is asked, on the phone;
/// with no deny the Trusted tier lets it through as before. A guarded app asks either way.
/// The labels are of languages without a table (`src/lang.rs`): "delete" in Georgian and
/// Bengali, "send" in Finnish and Armenian. (They were 削除, "Löschen", "Bezahlen" and "מחק",
/// which are read now: asked in a `Trusted` app, refused while what they do is denied.)
#[test]
fn trusted_unverified_is_asked_while_a_category_is_denied() {
    for l in ["წაშლა", "মুছুন", "Lähetä", "Ուղարկել"] {
        assert_eq!(
            decide(&trusted(&[]), Role::Button, l),
            Decision::Allow,
            "{l:?}"
        );
        for d in [RiskCategory::Delete, RiskCategory::Call] {
            match decide(&trusted(&[d]), Role::Button, l) {
                Decision::Confirm(r) => {
                    // On the phone: `Unverified` is never approved remotely (as in a
                    // guarded app).
                    assert_eq!(r.category, RiskCategory::Unverified, "{l:?}");
                    assert!(jarvis_safety::NEVER_REMOTE_APPROVE.contains(&r.category));
                }
                other => panic!("{l:?} {d:?}: {other:?}"),
            }
        }
        assert!(matches!(
            decide(&deny(RiskCategory::Delete), Role::Button, l),
            Decision::Confirm(_)
        ));
    }
    // A readable control in a Trusted app keeps its tier: a setting switch still runs.
    assert_eq!(
        decide(&trusted(&[RiskCategory::Delete]), Role::Button, "Next"),
        Decision::Allow
    );
}
