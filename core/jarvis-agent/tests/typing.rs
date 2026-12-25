//! `check_typed` and `repair`: table-driven cases for what a field may show after the agent
//! typed into it, and what is done about it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::{
    arrived_inside, check_typed, repair, same_when_formatted, MismatchKind, Repair, TypedVerdict,
};

/// What a case expects.
#[derive(Debug, PartialEq)]
enum Want {
    Match,
    Mismatch(MismatchKind, &'static str),
    Unverifiable,
}

struct Case {
    name: &'static str,
    typed: &'static str,
    before: Option<&'static str>,
    after: Option<&'static str>,
    placeholder: Option<&'static str>,
    want: Want,
}

fn case(
    name: &'static str,
    typed: &'static str,
    before: Option<&'static str>,
    after: Option<&'static str>,
    want: Want,
) -> Case {
    Case {
        name,
        typed,
        before,
        after,
        placeholder: None,
        want,
    }
}

fn with_placeholder(mut c: Case, p: &'static str) -> Case {
    c.placeholder = Some(p);
    c
}

#[test]
fn check_typed_table() {
    use MismatchKind::*;
    use Want::Mismatch as M;
    let cases = vec![
        // Arrived intact.
        case(
            "exact",
            "running late",
            None,
            Some("running late"),
            Want::Match,
        ),
        case("empty prior", "hi", Some(""), Some("hi"), Want::Match),
        // Prior text: typing appends at the caret.
        case(
            "appended to prior",
            " there",
            Some("Hi"),
            Some("Hi there"),
            Want::Match,
        ),
        case(
            "appended without space",
            "late",
            Some("running "),
            Some("running late"),
            Want::Match,
        ),
        case(
            "caret in the middle",
            "big ",
            Some("a dog"),
            Some("a big dog"),
            Want::Match,
        ),
        case(
            "field replaced its content",
            "new",
            Some("old"),
            Some("new"),
            Want::Match,
        ),
        // The keyboard's legitimate changes.
        case(
            "auto-capitalised",
            "running late",
            None,
            Some("Running late"),
            Want::Match,
        ),
        case("all caps field", "abc", None, Some("ABC"), Want::Match),
        case(
            "trailing space added",
            "hello",
            None,
            Some("hello "),
            Want::Match,
        ),
        case(
            "trailing newline added",
            "hello",
            None,
            Some("hello\n"),
            Want::Match,
        ),
        case(
            "smart apostrophe",
            "I'm late",
            None,
            Some("I\u{2019}m late"),
            Want::Match,
        ),
        case(
            "smart quotes",
            "say \"hi\"",
            None,
            Some("say \u{201C}hi\u{201D}"),
            Want::Match,
        ),
        case("smart dash", "a--b", None, Some("a\u{2014}b"), Want::Match),
        case(
            "ellipsis",
            "wait...",
            None,
            Some("wait\u{2026}"),
            Want::Match,
        ),
        case(
            "non-breaking space",
            "a b",
            None,
            Some("a\u{00A0}b"),
            Want::Match,
        ),
        // Multi-byte text.
        case(
            "emoji intact",
            "on my way 🚗",
            None,
            Some("on my way 🚗"),
            Want::Match,
        ),
        case(
            "accented capitalised",
            "élan",
            None,
            Some("Élan"),
            Want::Match,
        ),
        case("cjk intact", "東京駅", None, Some("東京駅"), Want::Match),
        case(
            "emoji dropped",
            "on my way 🚗",
            None,
            Some("on my way "),
            M(Truncated, "on my way"),
        ),
        case(
            "cjk dropped",
            "東京駅",
            None,
            Some("東駅"),
            M(Dropped, "東駅"),
        ),
        // Lost characters.
        case(
            "dropped in the middle",
            "running late",
            None,
            Some("rnning lte"),
            M(Dropped, "rnning lte"),
        ),
        case(
            "dropped after prior",
            " there",
            Some("Hi"),
            Some("Hi thre"),
            M(Dropped, "thre"),
        ),
        case(
            "nothing arrived",
            "hello",
            Some(""),
            Some(""),
            M(Missing, ""),
        ),
        case(
            "nothing arrived after prior",
            "x",
            Some("Hi"),
            Some("Hi"),
            M(Missing, ""),
        ),
        // Doubled keystrokes.
        case(
            "doubled characters",
            "hello",
            None,
            Some("hheello"),
            M(Extra, "hheello"),
        ),
        case(
            "doubled after prior",
            "ok",
            Some("A "),
            Some("A ookk"),
            M(Extra, "ookk"),
        ),
        // Retyping what the field already held must not pass on the prior text alone.
        case(
            "prior already held it",
            "hello",
            Some("hello"),
            Some("hellohelo"),
            M(Dropped, "helo"),
        ),
        // Auto-correction rewriting a word is a difference the model must see.
        case(
            "autocorrected word",
            "teh cat",
            None,
            Some("the cat"),
            M(Different, "the cat"),
        ),
        // Length-limited fields keep the beginning.
        case(
            "max length truncates",
            "123456789",
            None,
            Some("12345"),
            M(Truncated, "12345"),
        ),
        // No value reported: cannot be checked.
        case("no value", "hello", None, None, Want::Unverifiable),
        case(
            "no value after prior",
            "hello",
            Some("x"),
            None,
            Want::Unverifiable,
        ),
        // Placeholders reported as values.
        with_placeholder(
            case(
                "placeholder shown when empty",
                "milk",
                None,
                Some("Search"),
                M(Missing, ""),
            ),
            "Search",
        ),
        with_placeholder(
            case(
                "placeholder as prior",
                "milk",
                Some("Search"),
                Some("milk"),
                Want::Match,
            ),
            "Search",
        ),
        with_placeholder(
            case(
                "typed text equals placeholder",
                "Search",
                Some(""),
                Some("Search"),
                M(Missing, ""),
            ),
            "Search",
        ),
        // Typing only whitespace checks nothing.
        case("whitespace only", "  ", None, Some(""), Want::Match),
    ];
    let mut failures = Vec::new();
    for c in &cases {
        let got = match check_typed(c.typed, c.before, c.after, c.placeholder) {
            TypedVerdict::Match => Want::Match,
            TypedVerdict::Unverifiable => Want::Unverifiable,
            TypedVerdict::Mismatch { kind, found } => {
                let found: &'static str = Box::leak(found.into_boxed_str());
                Want::Mismatch(kind, found)
            }
        };
        if got != c.want {
            failures.push(format!("{}: got {got:?}, want {:?}", c.name, c.want));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// RUN-6: a field that writes numbers, codes, dates and amounts its own way holds what was
/// typed; another amount, date or number is a difference, whatever separators it has.
#[test]
fn a_fields_own_formatting_is_no_error_and_another_amount_is_one() {
    let same = [
        ("5551234567", "(555) 123-4567"),
        ("555-123-4567", "(555) 123-4567"),
        ("555.123.4567", "5551234567"),
        ("+491701234567", "+49 170 1234567"),
        ("4242424242424242", "4242 4242 4242 4242"),
        ("1227", "12/27"),
        ("12/2027", "12/27"),
        ("25", "$25"),
        ("25", "$25.00"),
        ("25", "25,00 €"),
        ("25", "CHF 25.00"),
        ("25", "25 kg"),
        ("$25", "25"),
        ("-25", "-$25.00"),
        ("12.5", "$12.50"),
        ("1200", "1,200"),
        ("1200", "1.200,00"),
        ("1200.5", "1,200.50"),
        ("24122026", "24.12.2026"),
        ("24.12.2026", "24/12/2026"),
        ("1/5/2026", "01/05/2026"),
        ("1/5/26", "01/05/2026"),
        ("930", "9:30"),
        ("9:30", "09:30"),
        ("DE89370400440532013000", "DE89 3704 0044 0532 0130 00"),
        ("ab12cd", "AB-12-CD"),
        // Phone numbers come wrapped in direction marks and with hyphens that do not break.
        ("5551234567", "\u{202A}(555)\u{A0}123\u{2011}4567\u{202C}"),
        // The country's code.
        ("01701234567", "+49 170 1234567"),
        ("00491701234567", "+49 170 1234567"),
        ("5551234567", "+1 (555) 123-4567"),
        ("+15551234567", "(555) 123-4567"),
        ("+491701234567", "0170 1234567"),
    ];
    for (typed, shown) in same {
        assert!(same_when_formatted(typed, shown), "{typed} as {shown}");
        assert_eq!(
            check_typed(typed, None, Some(shown), None),
            TypedVerdict::Match,
            "{typed} as {shown}"
        );
    }
    let other = [
        // Another amount, both ways round.
        ("1250", "12.50"),
        ("12.50", "1250"),
        ("12.50", "125.0"),
        ("12.50", "12.05"),
        ("25", "2.5"),
        ("25", "25.01"),
        ("1200", "1,20"),
        ("-25", "$25.00"),
        ("25", "-25"),
        // Another date.
        ("1.12.2026", "11.22.026"),
        // A separator that was typed and is gone, where it carries the meaning.
        ("7:30", "730"),
        ("covid-19", "covid19"),
        ("v1.2-beta", "v12-beta"),
        ("10,25 10,25", "10251025"),
        // Cut off, or written short: nobody can tell.
        ("08/26/2020", "08/26/20"),
        ("1/12/2026", "11/2/2026"),
        ("24.12.2026", "12/24/2026"),
        ("12/27", "12/2037"),
        // Digits lost, doubled or swapped.
        ("5551234567", "(555) 123-456"),
        ("5551234567", "(555) 123-45677"),
        ("5551234567", "(555) 123-4576"),
        ("5551234567", "+1 (555) 123-4568"),
        // Not a number at all.
        ("flat 3", "flat3"),
        ("Anna", "An-na"),
        ("25", "25 people of 40"),
        ("2026", "+492026"),
    ];
    for (typed, shown) in other {
        assert!(!same_when_formatted(typed, shown), "{typed} as {shown}");
        assert!(
            matches!(
                check_typed(typed, None, Some(shown), None),
                TypedVerdict::Mismatch { .. }
            ),
            "{typed} as {shown}"
        );
    }
    // Typed on: the field writes the whole number anew.
    assert_eq!(
        check_typed("34567", Some("(555) 12"), Some("(555) 123-4567"), None),
        TypedVerdict::Match
    );
    // After words that were there already.
    assert_eq!(
        check_typed(
            "5551234567",
            Some("Call "),
            Some("Call (555) 123-4567"),
            None
        ),
        TypedVerdict::Match
    );
}

/// A field that hides its text: as many dots as characters is all it can say.
#[test]
fn dots_are_counted() {
    let check = |typed: &str, shown: &str| check_typed(typed, None, Some(shown), None);
    for (typed, shown) in [
        ("sesame", "••••••"),
        ("sesame", "•••••e"),
        ("4242424242424242", "•••• •••• •••• 4242"),
        ("48-29", "•••••"),
    ] {
        assert_eq!(check(typed, shown), TypedVerdict::Match, "{typed} {shown}");
    }
    // A fixed number of dots says nothing about what is behind them.
    assert_eq!(check("sesame", "••••••••"), TypedVerdict::Unverifiable);
    // Another character at the end was not typed.
    assert!(matches!(
        check("sesame", "•••••x"),
        TypedVerdict::Mismatch { .. }
    ));
}

/// RUN-28: values may come with their whitespace collapsed.
#[test]
fn runs_of_spaces_count_as_one() {
    assert_eq!(
        check_typed(
            "I am late.  Start without me.",
            None,
            Some("I am late. Start without me."),
            None
        ),
        TypedVerdict::Match
    );
    assert_eq!(
        check_typed("a\nb", None, Some("a b"), None),
        TypedVerdict::Match
    );
}

/// RUN-27: complete, but in the middle of what was there.
#[test]
fn text_that_landed_in_the_middle_is_noticed() {
    let inside = |before, after| arrived_inside("and eggs", Some(before), Some(after), None);
    assert!(inside("milk\nbread", "milk and eggs\nbread"));
    assert!(inside("milk", "and eggs milk"));
    assert!(!inside("milk", "milk and eggs"));
    assert!(!inside("milk ", "milk and eggs"));
    assert!(!inside("", "and eggs"));
    assert!(
        !inside("milk", "and eggs"),
        "the field replaced its content"
    );
    // It can be read as appended: then it was.
    assert!(!arrived_inside("ha", Some("ha"), Some("haha"), None));
}

fn rest(s: &str) -> Option<Repair> {
    Some(Repair::TypeRest(s.into()))
}

fn redo(deletes: usize, keeps: &str, rest: &str) -> Option<Repair> {
    Some(Repair::Redo {
        deletes,
        keeps: keeps.into(),
        rest: rest.into(),
    })
}

/// Before (`correction_deletes`): everything that had arrived was deleted and typed again,
/// the owner's trailing space with it, and characters that one Delete removes together were
/// counted one by one (RUN-7). Now what is right stays, and nothing is deleted that is not
/// certain.
#[test]
fn a_repair_keeps_what_is_right_and_what_was_there() {
    let fix = |typed, before, after| repair(typed, before, after, None, 64);
    // Stopped half-way: only the rest is typed.
    assert_eq!(fix("running late", None, "runn"), rest("ing late"));
    assert_eq!(fix("running late", None, "running "), rest("late"));
    assert_eq!(fix("late", Some("I am "), "I am "), rest("late"));
    assert_eq!(fix("on my way 🚗", None, "on my way "), rest("🚗"));
    assert_eq!(fix("I\u{2019}m \u{2026} ok", None, "I'm ..."), rest(" ok"));
    // Wrong from somewhere on: back to there.
    assert_eq!(
        fix("running late", None, "rnning lte"),
        redo(9, "r", "unning late")
    );
    assert_eq!(fix("hello", None, "hheello"), redo(6, "h", "ello"));
    assert_eq!(
        fix(
            "see you at Annas place",
            Some("Hello, "),
            "Hello, see you at Anna's place"
        ),
        redo(8, "Hello, see you at Anna", "s place")
    );
    // The space before it was the owner's, although the value read before did not show it.
    assert_eq!(
        fix("see you", Some("Hello Anna,"), "Hello Anna, sew you"),
        redo(5, "Hello Anna, se", "e you")
    );
    // The text that was there is not intact any more: hands off.
    assert_eq!(fix("x", Some("Hello Anna"), "Hallo Anna y"), None);
    // One Delete takes a whole family, flag or accented letter: how many are needed is not
    // certain.
    for shown in [
        "teh 👨‍👩‍👧",
        "teh 👍🏽",
        "teh 🇩🇪",
        "teh e\u{301}",
        "teh ❤\u{FE0F}",
    ] {
        assert_eq!(fix("the end", None, shown), None, "{shown}");
    }
    // Too much to delete.
    assert_eq!(repair("abcdef", None, "xbcdef", None, 5), None);
    // A number the field writes its own way: only what is missing at its end is typed.
    assert_eq!(fix("5551234567", None, "(555) 12"), rest("34567"));
    assert_eq!(fix("4242 4242 4242", None, "4242 42"), rest("42 4242"));
    assert_eq!(fix("5551234567", None, "(556) 123-4567"), None);
    // A placeholder reads as empty.
    assert_eq!(
        repair("milk", None, "Search", Some("Search"), 64),
        rest("milk")
    );
    // Nothing is missing: nothing to do.
    assert_eq!(fix("milk", None, "milk "), None);
}

/// iOS gives back the first 512 UTF-16 units of a value and does not say that there is more.
#[test]
fn a_reading_that_ends_at_the_limit_is_the_beginning_of_the_text() {
    let long: String = (0..200).map(|i| format!("word{i} ")).collect();
    let read = |s: &str| String::from_utf16_lossy(&s.encode_utf16().take(512).collect::<Vec<_>>());
    let check = |typed: &str, before: Option<&str>, after: &str| {
        check_typed(typed, before, Some(after), None)
    };
    assert_eq!(check(&long, None, &read(&long)), TypedVerdict::Match);
    // Behind a text that was there; the reading ends inside the new one.
    let (prior, typed) = long.split_at(500);
    assert_eq!(check(typed, Some(prior), &read(&long)), TypedVerdict::Match);
    // Half an emoji at the limit.
    let emoji = format!("{}😀 and more", "x".repeat(511));
    assert_eq!(check(&emoji, None, &read(&emoji)), TypedVerdict::Match);
    // All of it is behind the limit: nothing can be said.
    let full = read(&long);
    assert_eq!(
        check("the end", Some(&full), &full),
        TypedVerdict::Unverifiable
    );
    // Lost characters before the limit are still seen, and so is a text that ends earlier.
    let lossy = read(&long.replacen("word7 ", "wod7 ", 1));
    for after in [lossy.as_str(), &full[..400]] {
        let verdict = check(&long, None, after);
        assert!(
            matches!(verdict, TypedVerdict::Mismatch { .. }),
            "{verdict:?}"
        );
    }
}
