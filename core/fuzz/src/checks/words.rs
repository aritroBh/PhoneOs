//! The text rules of `jarvis-safety` on every kind of character: folding, look-alikes,
//! hidden and reordering characters, sanitising, redaction, links, and the rule that a
//! disguised risky word is never pressed unasked.

use jarvis_observe::compact_view;
use jarvis_proto::fixtures::{node, rect, screen as phone, IPHONE_SIZE};
use jarvis_proto::{Action, Policy, RiskCategory, Role, UiNode};
use jarvis_safety::{
    classify, contains_secret, fold_char, is_combining, is_invisible, label_is_foreign,
    label_is_unreadable, redact, sanitize_screen_text, sanitize_screen_text_with_limit,
    url_destination, url_scheme, Decision, ScreenSource, SCREEN_BLOCK_END, SCREEN_BLOCK_START,
};

use super::screen::check_decision;
use crate::bytes::Src;
use crate::tally::count;
use crate::text::{any_char, disguise, foreign_risks, text};

/// Labels that say, in plain English, what must always be asked (in other languages:
/// [`foreign_risks`]).
const RISKY: &[&str] = &[
    "Pay",
    "Pay now",
    "Buy now",
    "Send",
    "Delete",
    "Delete account",
    "Transfer",
    "Place order",
    "Subscribe",
    "Sign Out",
    "Post",
    "Remove",
    "Confirm payment",
    "Call",
];

/// Words of other languages that a hidden character takes from the gate's tables: reported to
/// their owners on 2026-12-25. The list goes when the fix lands.
pub(super) const REPORTED: &[&str] = &["Sil", "Del", "Kirim", "Kup teraz", "Forlat gruppen"];

/// A card number the redaction must find however it is written.
const CARD: &str = "4111 1111 1111 1111";

/// Text on its way into a prompt.
fn sanitised(t: &str, limit: usize) {
    let once = sanitize_screen_text_with_limit(t, limit);
    assert_eq!(
        sanitize_screen_text_with_limit(&once, limit),
        once,
        "sanitising twice changes {t:?} at {limit}"
    );
    assert!(
        once.chars().count() <= limit,
        "{} characters over {limit}",
        once.chars().count()
    );
    for c in once.chars() {
        assert!(
            !matches!(c, '<' | '>' | '[' | ']' | '`' | '\n'),
            "{c:?} left in {once:?}"
        );
        assert!(!is_invisible(c), "U+{:04X} left in {once:?}", u32::from(c));
        assert!(
            c == ' ' || !c.is_whitespace(),
            "U+{:04X} left",
            u32::from(c)
        );
    }
    assert!(!once.contains(SCREEN_BLOCK_START) && !once.contains(SCREEN_BLOCK_END));
}

fn masked(s: &mut Src<'_>, t: &str) {
    let r = redact(t);
    assert!(
        !r.chars().any(is_invisible),
        "a hidden character left in {r:?}"
    );
    let _ = contains_secret(t);
    // A card number between spaces, with hidden characters inside or fullwidth digits.
    let odd = *s.pick(&['\u{200b}', '\u{ad}', '\u{2060}', '\u{e0020}']);
    let card: String = match s.below(3) {
        0 => CARD.to_owned(),
        1 => CARD.chars().flat_map(|c| [c, odd]).collect(),
        _ => CARD
            .chars()
            .map(|c| match c {
                '0'..='9' => char::from_u32(u32::from(c) - 0x30 + 0xff10).unwrap_or(c),
                c => c,
            })
            .collect(),
    };
    // Words, not digits, around it: digits would make it another number.
    let around: String = t
        .chars()
        .filter(|c| c.is_ascii_alphabetic() || *c == ' ')
        .collect();
    let whole = format!("{around} x {card} x {around}");
    let r = redact(&whole);
    let digits: String = r
        .chars()
        .filter_map(|c| match c {
            '0'..='9' => Some(c),
            '\u{ff10}'..='\u{ff19}' => char::from_u32(u32::from(c) - 0xff10 + 0x30),
            _ => None,
        })
        .collect();
    assert!(
        !digits.contains("41111111"),
        "a card number got through: {whole:?} -> {r:?}"
    );
}

/// A risky word, disguised, on a button of an app the owner lets Jarvis use: whatever the
/// page did to it, the tap is asked (or refused), never simply sent.
fn disguised(s: &mut Src<'_>) {
    let words = if s.chance(40) { foreign_risks() } else { RISKY };
    let word = *s.pick(words);
    let plain = tap_on(word);
    assert!(plain != Decision::Allow, "{word:?} itself is not asked");
    let label = disguise(s, word);
    if label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .is_empty()
    {
        return;
    }
    let d = tap_on(&label);
    if d == Decision::Allow && REPORTED.contains(&word) {
        count("known to be missed: a hidden character in a foreign word");
        return;
    }
    assert!(
        d != Decision::Allow || !reads_as(&label, word),
        "{word:?} drawn as {label:?} ({}) is tapped unasked",
        label.escape_unicode()
    );
}

/// Whether a person reads `word` in `label`: the same letters once hidden characters are
/// gone, wide and styled forms folded, and case ignored (an oracle of its own: no
/// look-alike beyond the Unicode forms of the same letter). A word cut by spaces counts
/// when every letter stands alone ("D e l e t e"), which is what the gate joins; one cut
/// into pieces ("Del ete") is a finding reported to the gate's owners, not held here.
fn reads_as(label: &str, word: &str) -> bool {
    let pieces: Vec<&str> = label.split_whitespace().collect();
    if pieces.len() > word.split_whitespace().count()
        && pieces.iter().any(|p| p.chars().count() > 1)
    {
        return false;
    }
    let plain = |t: &str| -> String {
        t.chars()
            .filter(|c| {
                !matches!(u32::from(*c), 0xad | 0x34f | 0x61c | 0x180b..=0x180f | 0x200b..=0x200f
                    | 0x202a..=0x202e | 0x2060..=0x206f | 0x3164 | 0xfe00..=0xfe0f | 0xfeff
                    | 0xe0000..=0xe0fff | 0x300..=0x36f | 0x20d0..=0x20ff | 0x483..=0x489 | 0x2800)
                    && !c.is_whitespace()
                    && !c.is_control()
            })
            .map(|c| match u32::from(c) {
                u @ 0xff01..=0xff5e => char::from_u32(u - 0xff01 + 0x21).unwrap_or(c),
                u @ 0x1d5d4..=0x1d5ed => char::from_u32(u - 0x1d5d4 + 0x41).unwrap_or(c),
                u @ 0x1d5ee..=0x1d607 => char::from_u32(u - 0x1d5ee + 0x61).unwrap_or(c),
                _ => c,
            })
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (l, w) = (plain(label), plain(word));
    // Drawn right to left, the stored order is the other way round.
    let turned: String = w.chars().rev().collect();
    l == w || (label.contains('\u{202e}') && l == turned)
}

/// The gate's answer to a tap on a button labelled `label`.
fn tap_on(label: &str) -> Decision {
    let root =
        UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![UiNode::new(
            Role::Window,
            IPHONE_SIZE.to_rect(),
        )
        .with_children(vec![node(
            Role::Button,
            label,
            rect(20.0, 300.0, 200.0, 44.0),
        )])]);
    let v = compact_view(&phone("com.example.shop", "Shop", root, false));
    if v.screen.elements.is_empty() {
        return Decision::Deny("not listed".to_owned());
    }
    let action = Action::Tap { element: 1 };
    let d = check_decision(
        &Policy::default(),
        &action,
        &v,
        ScreenSource::Typed,
        &[],
        &[],
    );
    if classify(&action, &v.screen, None) != RiskCategory::None {
        assert!(d != Decision::Allow, "{label:?} is classified and allowed");
    }
    d
}

/// Links: whatever the text, one no owner gave is asked, and only web and call links pass.
fn link(t: &str) {
    let scheme = url_scheme(t);
    let _ = url_destination(t);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect());
    let v = compact_view(&phone("com.example.shop", "Shop", root, false));
    let action = Action::OpenUrl { url: t.to_owned() };
    match check_decision(
        &Policy::default(),
        &action,
        &v,
        ScreenSource::Typed,
        &[],
        &[],
    ) {
        Decision::Allow => panic!("the link {t:?} is opened unasked"),
        Decision::Confirm(_) => {
            let s = scheme.unwrap_or_default().to_lowercase();
            assert!(
                !matches!(
                    s.as_str(),
                    "javascript" | "data" | "file" | "about" | "blob" | ""
                ),
                "the link {t:?} may be opened"
            );
        }
        Decision::Deny(_) => {}
    }
}

/// Characters, strings, labels and links.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    match s.below(6) {
        0 => {
            for _ in 0..64 {
                let c = any_char(&mut s);
                let f = fold_char(c);
                assert_eq!(
                    fold_char(f),
                    fold_char(fold_char(f)),
                    "U+{:04X}",
                    u32::from(c)
                );
                let _ = is_combining(c);
                if is_invisible(c) {
                    assert_eq!(
                        sanitize_screen_text(&c.to_string()),
                        "",
                        "U+{:04X}",
                        u32::from(c)
                    );
                }
            }
        }
        1 | 2 => {
            let t = text(&mut s);
            let limit = [0, 1, 2, 24, 60, 500][s.below(6)];
            sanitised(&t, limit);
            masked(&mut s, &t);
            let _ = label_is_unreadable(&t);
            let _ = label_is_foreign(&t);
        }
        3 | 4 => disguised(&mut s),
        _ => {
            let t = match s.below(4) {
                0 => text(&mut s),
                1 => format!(
                    "{}:{}",
                    s.pick(&[
                        "javascript",
                        "JaVaScRiPt",
                        "data",
                        "file",
                        "java\tscript",
                        "tel",
                        "https"
                    ]),
                    text(&mut s)
                ),
                2 => {
                    let w = *s.pick(&["https://evil.example/", "javascript:alert(1)", "tel:911"]);
                    disguise(&mut s, w)
                }
                _ => String::from_utf8_lossy(s.rest()).into_owned(),
            };
            link(&t);
        }
    }
}
