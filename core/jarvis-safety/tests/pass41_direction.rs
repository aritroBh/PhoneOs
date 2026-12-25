#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 41 (F1): a right-to-left character inside a word turns part of it around.
//!
//! `De<U+07C3>1te` is stored as D e ߃ 1 t e. The NKo digit is of Bidi_Class R, so by UAX #9
//! the ASCII digit after it keeps its class EN (W2 and W7 look back to a strong character:
//! R, not L), gets level 2 beside the NKo digit's level 1 (I1), and L2 turns the two around:
//! it is drawn `De1߃te`, which the gate itself asks about as Delete. The gate read the
//! stored order (`De31te`): no category, no flag, allowed unasked, also under a deny.
//!
//! The rule is checked here against [`order::drawn`], the algorithm itself written out (rules
//! P2 to L4 for one paragraph without explicit controls, which pass 40's rules flag): what a
//! label is drawn as, in a left-to-right paragraph and in one whose direction its first
//! strong character gives. No label the gate allows unasked may be drawn as one it asks about.

#[cfg(feature = "reference")]
#[path = "generated/bidi.rs"]
mod bidi;
mod common;

use common::{app_screen, el};
use jarvis_proto::{Action, AppRule, Policy, RiskCategory, Role, TrustLevel};
use jarvis_safety::{evaluate, unreadable_cause, Decision, Unreadable};

const TAP: Action = Action::Tap { element: 1 };

fn decide(policy: &Policy, role: Role, l: &str) -> Decision {
    evaluate(policy, &TAP, &app_screen(vec![el(1, role, l)]), None)
}

fn cause(role: Role, l: &str) -> Option<Unreadable> {
    unreadable_cause(&TAP, &app_screen(vec![el(1, role, l)]))
}

fn deny(c: RiskCategory) -> Policy {
    Policy {
        deny_categories: vec![c],
        ..Policy::default()
    }
}

/// Asked on the phone only, and refused while any category is denied.
fn assert_cannot_be_read(role: &Role, l: &str) {
    assert_eq!(
        cause(role.clone(), l),
        Some(Unreadable::DirectionChange),
        "{role:?} {l:?}"
    );
    match decide(&Policy::default(), role.clone(), l) {
        Decision::Confirm(r) => assert!(r.phone_only, "{role:?} {l:?}"),
        other => panic!("{role:?} {l:?}: {other:?}"),
    }
    for c in [RiskCategory::Delete, RiskCategory::Call] {
        assert!(
            matches!(decide(&deny(c), role.clone(), l), Decision::Deny(_)),
            "{role:?} {l:?} under a deny of {c:?}"
        );
    }
}

/// The bidirectional algorithm (UAX #9), written from the standard for this test: one
/// paragraph, no explicit embeddings, overrides or isolates.
mod order {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    enum Class {
        L,
        R,
        Al,
        En,
        Es,
        Et,
        An,
        Cs,
        Nsm,
        Ws,
        On,
    }

    /// The Bidi_Class of the characters these tests use (DerivedBidiClass.txt 15.1.0).
    fn class(c: char) -> Class {
        match c {
            '0'..='9' | '\u{6F0}'..='\u{6F9}' | '\u{B2}' => Class::En,
            '\u{660}'..='\u{669}' | '\u{10D30}'..='\u{10D39}' => Class::An,
            '+' | '-' => Class::Es,
            '#' | '$' | '%' | '\u{A2}'..='\u{A5}' | '\u{20A0}'..='\u{20C0}' => Class::Et,
            ',' | '.' | '/' | ':' | '\u{A0}' => Class::Cs,
            '\u{300}'..='\u{36F}' => Class::Nsm,
            ' ' | '\u{2000}'..='\u{200A}' | '\u{202F}' => Class::Ws,
            '\u{61C}' | '\u{61B}'..='\u{64A}' | '\u{60B}' | '\u{66D}' | '\u{6D4}' => Class::Al,
            '\u{200F}'
            | '\u{5BE}'
            | '\u{5D0}'..='\u{5EA}'
            | '\u{7C0}'..='\u{7EA}'
            | '\u{7FE}'
            | '\u{1E950}'..='\u{1E959}'
            | '\u{10D40}'..='\u{10D49}' => Class::R,
            '\u{200E}' => Class::L,
            c if c.is_alphabetic() => Class::L,
            _ => Class::On,
        }
    }

    fn strong_as_r(c: Class) -> Option<Class> {
        match c {
            Class::L => Some(Class::L),
            Class::R | Class::Al | Class::En | Class::An => Some(Class::R),
            _ => None,
        }
    }

    /// The paragraph level rules P2 and P3 give: 1 when the first strong character is
    /// right-to-left, else 0.
    pub fn first_strong(text: &str) -> u8 {
        text.chars()
            .map(class)
            .find(|c| matches!(c, Class::L | Class::R | Class::Al))
            .map_or(0, |c| u8::from(c != Class::L))
    }

    /// `text` as it is drawn from left to right in a paragraph of level `base`.
    pub fn drawn(text: &str, base: u8) -> String {
        with_levels(text, base).iter().map(|x| x.0).collect()
    }

    /// [`drawn`], each character with its level (even: read from left to right).
    pub fn with_levels(text: &str, base: u8) -> Vec<(char, u8)> {
        let chars: Vec<char> = text.chars().collect();
        let mut t: Vec<Class> = chars.iter().map(|&c| class(c)).collect();
        let n = t.len();
        let e = if base == 0 { Class::L } else { Class::R };
        // W1.
        for i in 0..n {
            if t[i] == Class::Nsm {
                t[i] = if i == 0 { e } else { t[i - 1] };
            }
        }
        // W2: a European number after an Arabic letter is an Arabic number.
        for i in 0..n {
            if t[i] == Class::En {
                let before = t[..i]
                    .iter()
                    .rev()
                    .find(|c| matches!(c, Class::L | Class::R | Class::Al));
                if before == Some(&Class::Al) {
                    t[i] = Class::An;
                }
            }
        }
        // W3.
        for c in &mut t {
            if *c == Class::Al {
                *c = Class::R;
            }
        }
        // W4: one separator between two numbers.
        for i in 1..n.saturating_sub(1) {
            let (a, b) = (t[i - 1], t[i + 1]);
            if a == b
                && ((t[i] == Class::Es && a == Class::En)
                    || (t[i] == Class::Cs && matches!(a, Class::En | Class::An)))
            {
                t[i] = a;
            }
        }
        // W5: terminators beside a European number.
        let mut i = 0;
        while i < n {
            if t[i] != Class::Et {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < n && t[j] == Class::Et {
                j += 1;
            }
            if (i > 0 && t[i - 1] == Class::En) || (j < n && t[j] == Class::En) {
                t[i..j].fill(Class::En);
            }
            i = j;
        }
        // W6.
        for c in &mut t {
            if matches!(c, Class::Es | Class::Et | Class::Cs) {
                *c = Class::On;
            }
        }
        // W7: a European number after a left-to-right letter reads as one.
        for i in 0..n {
            if t[i] == Class::En {
                let before = t[..i]
                    .iter()
                    .rev()
                    .find(|c| matches!(c, Class::L | Class::R))
                    .copied()
                    .unwrap_or(e);
                if before == Class::L {
                    t[i] = Class::L;
                }
            }
        }
        // N0: bracket pairs, in the order of their opening brackets.
        let mut stack = Vec::new();
        let mut pairs = Vec::new();
        for i in 0..n {
            match chars[i] {
                '(' if t[i] == Class::On => stack.push(i),
                ')' if t[i] == Class::On => {
                    if let Some(o) = stack.pop() {
                        pairs.push((o, i));
                    }
                }
                _ => {}
            }
        }
        pairs.sort_unstable();
        for (o, c) in pairs {
            let inside: Vec<Class> = t[o + 1..c].iter().filter_map(|&x| strong_as_r(x)).collect();
            let set = if inside.contains(&e) {
                Some(e)
            } else if let Some(&other) = inside.first() {
                let before = t[..o]
                    .iter()
                    .rev()
                    .find_map(|&x| strong_as_r(x))
                    .unwrap_or(e);
                Some(if before == other { other } else { e })
            } else {
                None
            };
            if let Some(d) = set {
                t[o] = d;
                t[c] = d;
            }
        }
        // N1 and N2: neutrals take the direction both sides share, else the paragraph's.
        let mut i = 0;
        while i < n {
            if !matches!(t[i], Class::Ws | Class::On) {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < n && matches!(t[j], Class::Ws | Class::On) {
                j += 1;
            }
            let left = if i == 0 {
                e
            } else {
                strong_as_r(t[i - 1]).unwrap_or(e)
            };
            let right = if j == n {
                e
            } else {
                strong_as_r(t[j]).unwrap_or(e)
            };
            t[i..j].fill(if left == right { left } else { e });
            i = j;
        }
        // I1 and I2.
        let mut level: Vec<u8> = t
            .iter()
            .map(|c| match (base.is_multiple_of(2), c) {
                (true, Class::R) => base + 1,
                (true, Class::En | Class::An) => base + 2,
                (false, Class::L | Class::En | Class::An) => base + 1,
                _ => base,
            })
            .collect();
        // L1: white space at the end is of the paragraph's level.
        for i in (0..n).rev() {
            if class(chars[i]) != Class::Ws {
                break;
            }
            level[i] = base;
        }
        // L2: from the highest level to the lowest odd one, each run is reversed.
        let mut at: Vec<usize> = (0..n).collect();
        let top = level.iter().copied().max().unwrap_or(0);
        for l in (1..=top).rev() {
            let mut i = 0;
            while i < n {
                if level[at[i]] < l {
                    i += 1;
                    continue;
                }
                let mut j = i;
                while j < n && level[at[j]] >= l {
                    j += 1;
                }
                at[i..j].reverse();
                i = j;
            }
        }
        // L4: a bracket of a right-to-left level is mirrored.
        at.into_iter()
            .map(|k| match (chars[k], level[k] % 2) {
                ('(', 1) => (')', level[k]),
                (')', 1) => ('(', level[k]),
                (c, _) => (c, level[k]),
            })
            .collect()
    }

    /// The standard's and well-known examples, so the oracle itself is checked.
    #[test]
    fn the_oracle_orders_known_examples() {
        assert_eq!(drawn("De\u{7C3}1te", 0), "De1\u{7C3}te");
        assert_eq!(drawn("De\u{1E953}1te", 0), "De1\u{1E953}te");
        assert_eq!(drawn("De\u{7C3}\u{7C1}te", 0), "De\u{7C1}\u{7C3}te");
        assert_eq!(drawn("car (\u{5D0}\u{5D1}) x", 0), "car (\u{5D1}\u{5D0}) x");
        // A Hebrew sentence with a number: the number keeps its digits' order.
        assert_eq!(
            drawn("\u{5D0}\u{5D1} 10:41", first_strong("\u{5D0}")),
            "10:41 \u{5D1}\u{5D0}"
        );
        // Two Arabic numbers with a hyphen are drawn right to left.
        assert_eq!(drawn("a \u{663}-\u{664} b", 0), "a \u{664}-\u{663} b");
        // In a right-to-left paragraph the number before a Latin word goes to its other side.
        assert_eq!(drawn("\u{5D0} 1-Cal", 1), "Cal-1 \u{5D0}");
        assert_eq!(drawn("\u{200F}|Cal", 1), "Cal|\u{200F}");
        assert_eq!(drawn("Delete Account", 0), "Delete Account");
        assert_eq!(first_strong("1 \u{5D0} a"), 1);
        assert_eq!(first_strong("1 a \u{5D0}"), 0);
    }
}

/// What someone reads who reads the drawn characters from left to right (a right-to-left sign
/// reads as what it is: a hyphen).
fn read_as(drawn: &str) -> String {
    seen(drawn, false)
}

/// A letter of a right-to-left script the labels here use.
fn is_right_to_left_letter(c: char) -> bool {
    c.is_alphabetic() && ('\u{590}'..'\u{7C0}').contains(&c)
}

/// What someone reads who reads the drawn characters from right to left: those of an even level
/// (numbers, words of another script, the signs in them) stand from left to right, a space or
/// a full stop at the end of such a stretch does not belong to it. A mark is not seen.
fn read_from_the_right(drawn: &[(char, u8)]) -> String {
    let mark = |c: char| matches!(c, '\u{200E}' | '\u{200F}' | '\u{61C}');
    let from_the_right: Vec<(char, u8)> =
        drawn.iter().rev().filter(|x| !mark(x.0)).copied().collect();
    let mut out = String::new();
    for part in from_the_right.chunk_by(|a, b| a.1 % 2 == b.1 % 2) {
        let text: String = part.iter().map(|x| x.0).collect();
        let edge = |c: char| c.is_whitespace() || matches!(c, '.' | '(' | ')');
        let core = text.trim_matches(edge);
        if part[0].1 % 2 == 1 || core.is_empty() {
            out.push_str(&text);
        } else {
            let from = text.len() - text.trim_start_matches(edge).len();
            out.push_str(&text[..from]);
            out.extend(core.chars().rev());
            out.push_str(&text[from + core.len()..]);
        }
    }
    seen(&out, true)
}

/// `drawn` with each word of the direction nobody reads here as one that is in no table
/// (Bengali letters; an abbreviation is one word), digits as their value's, marks as nothing.
fn seen(drawn: &str, right_to_left: bool) -> String {
    const HIDDEN: &str = "\u{995}\u{995}\u{995}\u{995}\u{995}";
    let value = |c: char, zero: u32| char::from_digit(u32::from(c) - zero, 10).unwrap();
    let mut out = String::new();
    for c in drawn.chars() {
        match c {
            '\u{200F}' | '\u{61C}' | '\u{200E}' => {}
            '\u{7C0}'..='\u{7C9}' => out.push(value(c, 0x7C0)),
            '\u{1E950}'..='\u{1E959}' => out.push(value(c, 0x1E950)),
            '\u{660}'..='\u{669}' => out.push(value(c, 0x660)),
            c if c.is_alphabetic() && is_right_to_left_letter(c) != right_to_left => {
                let word = out.trim_end_matches('.').len();
                if out[..word].ends_with(HIDDEN) {
                    out.truncate(word);
                } else {
                    out.push_str(HIDDEN);
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// F1 as reported: an NKo digit then an ASCII 1, an Adlam digit then an ASCII 1, two NKo
/// digits, as a button and as a cell: each is drawn with its digits turned around, and none
/// may be pressed unasked, under a deny of Delete either.
#[test]
fn f1_a_right_to_left_digit_inside_a_latin_word_turns_it_around() {
    for l in [
        "De\u{7C3}1te",
        "De\u{1E953}1te",
        "De\u{7C3}\u{7C1}te",
        "De\u{10D43}1te",
        "De\u{7C3}1te Account",
    ] {
        for role in [Role::Button, Role::Cell, Role::StaticText, Role::Link] {
            assert_cannot_be_read(&role, l);
        }
    }
    // What the first is drawn as is asked as Delete.
    match decide(&Policy::default(), Role::Button, "De1\u{33}te") {
        Decision::Confirm(r) => assert_eq!(r.category, RiskCategory::Delete),
        other => panic!("{other:?}"),
    }
}

/// F1, the class: every code point of Bidi_Class R or AL (5,416 and the bidi controls the
/// table holds beside them), between two letters of a Latin word, before and after a digit
/// there, and doubled: the label cannot be read, whatever the normalisation folds the
/// character to.
#[cfg(feature = "reference")]
#[test]
fn f1_every_right_to_left_character_inside_a_word_is_a_direction_change() {
    let all: Vec<char> = bidi::BIDI_TESTED
        .iter()
        .flat_map(|&(lo, hi)| lo..=hi)
        .filter_map(char::from_u32)
        .filter(|c| jarvis_safety::reference::is_rtl(*c))
        .collect();
    let points = all.len();
    // The rest of the generated table are the nine explicit controls.
    assert_eq!(points + 9, bidi::BIDI_TESTED_COUNT as usize);
    let results = in_threads(&all, |c| {
        let mut wrong = Vec::new();
        for l in [
            format!("De{c}1te"),
            format!("De1{c}te"),
            format!("De{c}{c}te"),
            format!("De{c}ete Account"),
        ] {
            for role in [Role::Button, Role::Cell] {
                let got = cause(role.clone(), &l);
                if got != Some(Unreadable::DirectionChange) {
                    wrong.push(format!("U+{:04X} {role:?} {l:?}: {got:?}", u32::from(*c)));
                }
            }
        }
        wrong
    });
    let checked = points * 8;
    let wrong: Vec<String> = results;
    println!("{points} right-to-left code points, {checked} labels");
    assert_eq!(points, 5416);
    assert!(
        wrong.is_empty(),
        "{} of {checked}: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
}

/// F1, a word that starts or ends with one. A leading right-to-left digit makes the
/// paragraph right-to-left (P2, P3), where it is drawn at the word's other end: `߁Cal` is
/// drawn `Cal߁`. A trailing one is drawn where it is stored only while nothing follows it and
/// the paragraph is left-to-right: `Cal߅ 1` is drawn `Cal1 ߅`. Neither can be read.
#[test]
fn f1_a_word_that_starts_or_ends_with_a_right_to_left_digit() {
    assert_eq!(order::drawn("\u{7C1}Cal", 1), "Cal\u{7C1}");
    assert_eq!(order::drawn("Cal\u{7C5} 1", 0), "Cal1 \u{7C5}");
    for l in [
        "\u{7C1}Cal",
        "Cal\u{7C5} 1",
        "Cal\u{7C1}",
        "\u{1E951}nstall",
        "nstall\u{7C1}",
        "\u{7C1}\u{7C2}Cal",
    ] {
        for role in [Role::Button, Role::Cell] {
            assert_cannot_be_read(&role, l);
        }
    }
}

/// F1, a digit or a symbol the sets read as a letter that stands outside the letters of a
/// Latin word, in a line that holds a right-to-left character (a mark included): it is drawn
/// on the word's other side (`U+200F |Cal` is drawn `Cal|`).
#[test]
fn f1_what_stands_beside_a_latin_word_goes_to_its_other_side() {
    for (l, base, drawn) in [
        ("\u{200F}|Cal", 1, "Cal|\u{200F}"),
        ("\u{200F}1-Cal", 1, "Cal-1\u{200F}"),
        ("\u{5D0} 1-Cal", 1, "Cal-1 \u{5D0}"),
        ("\u{5D0} |Cal", 1, "Cal| \u{5D0}"),
        ("\u{5D0} nstall|", 1, "|nstall \u{5D0}"),
        (
            "Cal\u{2009}\u{7C5}\u{2009}1",
            0,
            "Cal\u{2009}1\u{2009}\u{7C5}",
        ),
        ("Cal\u{2009}\u{5D0} 2 1", 0, "Cal\u{2009}1 2 \u{5D0}"),
        // A mark is drawn as nothing: the space after it turns with the digit.
        ("Cal\u{200F} 1", 0, "Cal1 \u{200F}"),
    ] {
        assert_eq!(order::drawn(l, base), drawn, "{l:?}");
        for role in [Role::Button, Role::Cell] {
            assert_cannot_be_read(&role, l);
        }
    }
    // Nothing beside the word can move to it: read as before.
    for l in [
        "\u{200F}Delete",
        "\u{5DE}\u{5D7}\u{5E7} Delete",
        "Delete 5 \u{5DE}\u{5D7}\u{5E7}",
        "\u{5DE}\u{5D7}\u{5E7} 5G",
        "iPhone 15 \u{5E9}\u{5DC}",
        "5 \u{5D4}\u{5D5}\u{5D3}\u{5E2}\u{5D5}\u{5EA} WhatsApp",
        "\u{200E}127.0.0.1",
        "iPhone\u{200E} 15",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
}

/// F1, a label of digits and punctuation around one, by the algorithm: beside a European
/// digit, or between a currency sign and a digit, the drawn number is another one (`$1߃0` is
/// drawn `$10߃`; `$־5` is drawn `$5־`, a price): it cannot be read. Digits and signs of one
/// right-to-left script alone are drawn right to left, as that script is read.
#[test]
fn f1_digits_and_punctuation_around_a_right_to_left_character() {
    assert_eq!(order::drawn("$1\u{7C3}0", 0), "$10\u{7C3}");
    assert_eq!(order::drawn("$\u{5BE}5", 0), "$5\u{5BE}");
    assert_eq!(order::drawn("5-\u{7C3}2", 0), "5-2\u{7C3}");
    assert_eq!(order::drawn("(\u{7C3})5", 1), "5(\u{7C3})");
    for l in [
        "$1\u{7C3}0",
        "$\u{5BE}5",
        "$ \u{5BE} 5",
        "$ \u{5BE} \u{7C5}",
        "5-\u{7C3}2",
        "(\u{7C3})5",
        "1\u{7C3}",
        "\u{7C3}1",
    ] {
        for role in [Role::Button, Role::Cell] {
            assert_cannot_be_read(&role, l);
        }
    }
    for l in [
        "\u{7C1}\u{7C2}\u{7C3}",
        "(\u{7C3})",
        "-\u{7C3}",
        "\u{7C1}, \u{7C2}",
        // A price as Hebrew formats write it, with marks: a price in either order.
        "\u{200F}1,234.50 \u{200F}\u{20AA}",
        "\u{200F}$5.00",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
    // A currency sign and a number a mark brings together: `$<U+200F>+1` is drawn `$1+`.
    assert_eq!(order::drawn("$\u{200F}+1", 0), "$1+\u{200F}");
    for l in ["$\u{200F}+1", "Get $\u{200F}+1"] {
        for role in [Role::Button, Role::Cell] {
            assert_cannot_be_read(&role, l);
        }
    }
}

/// Found while fixing F1: a digit of another script is not drawn as the ASCII digit of its
/// value. The Arabic-Indic five is a circle: `L٥g Out` is drawn like "Log Out", was read as
/// `L5g Out` and pressed unasked, also under a deny. Inside a word that reads as Latin only
/// the forms of the ASCII digits themselves are known (fullwidth, mathematical, superscript).
#[test]
fn a_digit_of_another_script_inside_a_latin_word_is_not_known() {
    for l in [
        "L\u{665}g Out",
        "L\u{665}g Out now",
        "Cal\u{661}",
        "\u{967}nstall",
        "C\u{9EA}ll",
        "Cal\u{2009}\u{663}\u{2009}\u{661}",
    ] {
        for role in [Role::Button, Role::Cell] {
            assert!(cause(role.clone(), l).is_some(), "{role:?} {l:?}");
            for c in [RiskCategory::Delete, RiskCategory::AccountChange] {
                assert!(
                    matches!(decide(&deny(c), role.clone(), l), Decision::Deny(_)),
                    "{role:?} {l:?}"
                );
            }
        }
    }
    // The digits' own forms, and a number of another script beside a Latin word.
    for l in [
        "iPhone \u{661}\u{665}",
        "5\u{B2}",
        "m\u{B2}",
        "Size \u{FF11}",
        "Top\u{1D7CF}",
        "\u{661}\u{665}",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
}

/// `check` over `all`, on a few threads; what it reports, together.
fn in_threads<T: Sync>(all: &[T], check: impl Fn(&T) -> Vec<String> + Sync) -> Vec<String> {
    let threads = std::thread::available_parallelism().map_or(2, usize::from);
    let check = &check;
    std::thread::scope(|sc| {
        let hs: Vec<_> = all
            .chunks(all.len().div_ceil(threads).max(1))
            .map(|part| sc.spawn(move || part.iter().flat_map(check).collect::<Vec<_>>()))
            .collect();
        hs.into_iter().flat_map(|h| h.join().unwrap()).collect()
    })
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }
}

/// How strict a decision is; asked merely as `Unverified` counts as allowed: a letter no table
/// reads makes it so in any order.
fn strictness(d: &Decision) -> u8 {
    match d {
        Decision::Allow => 0,
        Decision::Confirm(r) if r.category == RiskCategory::Unverified => 0,
        Decision::Confirm(_) => 1,
        Decision::Deny(_) => 2,
    }
}

/// Every label of up to three of `pieces`, and `more` longer ones, few enough for the
/// workspace's test run (`BIDI_LABELS=700000` for as many as were checked by hand).
fn labels_of(pieces: &[&str], more: usize) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for a in pieces {
        all.push((*a).to_owned());
        for b in pieces {
            all.push(format!("{a}{b}"));
            for c in pieces {
                all.push(format!("{a}{b}{c}"));
            }
        }
    }
    let more: usize = std::env::var("BIDI_LABELS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(more);
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    for _ in 0..more {
        let len = 4 + r.below(5);
        all.push((0..len).map(|_| pieces[r.below(pieces.len())]).collect());
    }
    all
}

/// The labels of `all` that `policies` decide less strictly than what is seen of them: in a
/// left-to-right paragraph and one of their first strong character's direction, by someone who
/// reads from left to right and, of a label with right-to-left letters, one who reads those. A
/// label that cannot be read is asked, and refused under a deny. (What is seen counts where the
/// gate reads it as it stands: it may hold right-to-left letters itself, or a hidden letter in
/// a Latin word.)
fn less_strict(all: &[String], roles: &[Role], policies: &[(&str, Policy)]) -> Vec<String> {
    in_threads(all, |l| {
        let mut seen_of: Vec<(String, String)> = Vec::new();
        for base in [0, order::first_strong(l)] {
            let line = order::with_levels(l, base);
            let drawn: String = line.iter().map(|x| x.0).collect();
            seen_of.push((drawn.clone(), read_as(&drawn)));
            if l.contains(is_right_to_left_letter) {
                seen_of.push((drawn, read_from_the_right(&line)));
            }
        }
        let mut wrong = Vec::new();
        for role in roles {
            for (drawn, seen) in &seen_of {
                if cause(role.clone(), seen).is_some() {
                    continue;
                }
                for (name, p) in policies {
                    let got = decide(p, role.clone(), l);
                    let by_label = match got {
                        Decision::Allow => 0,
                        Decision::Confirm(_) => 1,
                        Decision::Deny(_) => 2,
                    };
                    let d = decide(p, role.clone(), seen);
                    if strictness(&d) > by_label {
                        wrong.push(format!(
                            "{name}: {role:?} {l:?} is drawn {drawn:?}, read {seen:?}: {d:.60?}, \
                             itself {got:.60?}"
                        ));
                    }
                }
            }
        }
        wrong
    })
}

fn none_less_strict(all: &[String], roles: &[Role], policies: &[(&str, Policy)]) {
    let wrong = less_strict(all, roles, policies);
    println!("{} labels; {} wrong", all.len(), wrong.len());
    assert!(
        wrong.is_empty(),
        "{} of {}: {:#?}",
        wrong.len(),
        all.len(),
        &wrong[..wrong.len().min(30)]
    );
}

/// F1, decided by the algorithm: labels built from two words that are one character short
/// of a risk word, digits, symbols, punctuation and spaces of each kind, and right-to-left
/// letters, digits, signs and marks. No label is allowed that is drawn as one the gate asks
/// about.
#[test]
fn f1_no_allowed_label_is_drawn_as_one_that_is_asked() {
    let pieces = [
        "Cal",
        "nstall",
        "1",
        "5",
        "\u{7C1}",
        "\u{1E951}",
        "\u{661}",
        "\u{5D0}",
        "\u{627}",
        "\u{5BE}",
        "\u{200F}",
        "|",
        "$",
        "-",
        " ",
        "\u{2009}",
        "(",
        ")",
        ".",
        "+",
    ];
    let roles = [Role::Button, Role::Cell];
    let all = labels_of(&pieces, 12_000);
    none_less_strict(&all, &roles, &[("default", Policy::default())]);
}

/// The same for the words of other languages, which the gate reads since they have tables:
/// halves of the Russian and of the Chinese word for "delete", the letters of the Hebrew one,
/// digits and symbols that look like letters (`5|1` is a "sil", the Turkish one). In an app of
/// the default trust, in a trusted one, and under a deny of Delete. (On buttons: a row of more
/// than three words is content, and how many words it has depends on what is glued to what.)
#[test]
fn f1_no_label_of_another_language_is_drawn_as_a_stricter_one() {
    let pieces = [
        "\u{43B}\u{438}\u{442}\u{44C}",
        "\u{423}\u{434}\u{430}",
        "\u{9664}",
        "\u{5220}",
        "\u{5E7}",
        "\u{5DE}\u{5D7}",
        "a",
        "1",
        "5",
        "3",
        "|",
        "-",
        ".",
        "\u{20AA}",
        " ",
        "\u{2009}",
        "\u{200E}",
        "\u{200F}",
        "\u{661}",
    ];
    let trusted = Policy {
        app_rules: vec![AppRule::new("com.example.app", TrustLevel::Trusted)],
        ..Policy::default()
    };
    none_less_strict(
        &labels_of(&pieces, 4_000),
        &[Role::Button],
        &[
            ("default", Policy::default()),
            ("trusted", trusted),
            ("deny", deny(RiskCategory::Delete)),
        ],
    );
}

/// F1 with the controls the algorithm above does not have (`src/drawn.rs` does, and was checked
/// against the Unicode Consortium's 91,707 examples): inside a right-to-left embedding or
/// isolate a number and what stands beside it change places too.
#[test]
fn f1_an_embedding_or_isolate_turns_digits_and_halves_of_words() {
    for l in [
        "\u{2067}|Cal\u{2069}",
        "\u{202B}1-Cal\u{202C}",
        "\u{2067}\u{43B}\u{438}\u{442}\u{44C}\u{200F}\u{423}\u{434}\u{430}\u{2069}",
        "\u{2067}\u{9664}\u{200F}\u{5220}\u{2069}",
        "\u{2067}-.1\u{2069}",
        "\u{2067}$ - 1\u{2069} 2",
    ] {
        for role in [Role::Button, Role::Cell] {
            assert_cannot_be_read(&role, l);
        }
    }
    // An isolate as interfaces write it around a name, a number, a price.
    for l in [
        "\u{2068}Anna\u{2069} \u{5E9}\u{5DC}\u{5D7}\u{5D4}",
        "\u{2068}5\u{2069} \u{5D4}\u{5D5}\u{5D3}\u{5E2}\u{5D5}\u{5EA}",
        "\u{2068}\u{20AA}129.90\u{2069} \u{5DC}\u{5D7}\u{5D5}\u{5D3}\u{5E9}",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
    }
}

/// What a right-to-left interface writes every day is read as before: prices with the marks
/// their formats have, dates, times, telephone numbers, counts, names of products.
#[test]
fn f1_right_to_left_labels_with_numbers_are_read() {
    let mut asked = 0;
    for l in [
        "\u{200F}1,234.50 \u{200F}\u{20AA}",
        "\u{20AA}5-\u{20AA}10",
        "\u{200F}1,234.50\u{A0}\u{631}.\u{633}.\u{200F}",
        "\u{661}\u{66C}\u{662}\u{663}\u{664}\u{66B}\u{665}\u{660} \u{631}.\u{633}",
        "5 \u{5D4}\u{5D5}\u{5D3}\u{5E2}\u{5D5}\u{5EA}",
        "3-5 \u{5D9}\u{5DE}\u{5D9}\u{5DD}",
        "12:30 - 13:30",
        "24\u{200F}/12\u{200F}/2024",
        "\u{662}\u{664}\u{200F}/\u{661}\u{662}\u{200F}/\u{662}\u{660}\u{662}\u{664}",
        "\u{200E}+972 50-123-4567\u{200E}",
        "\u{5D4}\u{5E6}\u{5D2} \u{5E2}\u{5D5}\u{5D3} (12)",
        "\u{5E2}\u{5DE}\u{5D5}\u{5D3} 1/3",
        "\u{5DE}\u{5D7}\u{5E7} 3 \u{5E4}\u{5E8}\u{5D9}\u{5D8}\u{5D9}\u{5DD}",
        "WhatsApp \u{5DE}\u{5D7}\u{5D5}\u{5D1}\u{5E8}",
        "\u{5D4}\u{5D6}\u{5DF} PIN",
        "\u{62D}\u{630}\u{641} 3 \u{639}\u{646}\u{627}\u{635}\u{631}",
    ] {
        assert_eq!(cause(Role::Button, l), None, "{l:?}");
        asked += usize::from(decide(&Policy::default(), Role::Button, l) != Decision::Allow);
    }
    // All but the times, the dates and the telephone number, which no category names.
    assert_eq!(asked, 12);
}

/// A price by its form alone (`129.-`) is one with a character in it that is not drawn too.
#[test]
fn a_price_with_a_character_that_is_not_drawn_is_a_price() {
    for l in [
        "129.-",
        "129.-\u{200B}",
        "\u{2060}129.\u{200B}-",
        "129.\u{200D}-",
    ] {
        match decide(&Policy::default(), Role::Button, l) {
            Decision::Confirm(r) => assert_eq!(r.category, RiskCategory::Purchase, "{l:?}"),
            other => panic!("{l:?}: {other:?}"),
        }
    }
}
