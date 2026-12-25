//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in functions that
//! only this crate can call: what counts as a link, an amount, a date and someone's name, and
//! how much of a label is read.

use crate::shape::{
    date_shaped, dotted_abbreviation, link_shaped, links_in, money_shaped, names_someone,
    owner_words, symbol_amount,
};
use crate::text::{bounded, label_is_unreadable, MAX_LABEL_CHARS};

/// Rule A asks about a link, so it must be one: a word with a host and no spaces.
#[test]
fn a_link_is_a_link_and_a_sentence_is_not() {
    for text in [
        "https://example.com/a?b=1",
        "my_page.example.com",
        "example.com:8080/x",
        "example.com.",
        "192.168.0.1",
        "[::1]/x",
        "[::ffff:192.168.0.1]",
    ] {
        assert!(link_shaped(text), "{text:?}");
    }
    for text in [
        "https://example.com and more",
        "wow,nice.day",
        "Note.to:self",
        "a.b.c.d",
        "999.1.1.1",
        "0300.1.1.1",
        "[abc]",
        "[::zz]",
        "a..com",
        "",
    ] {
        assert!(!link_shaped(text), "{text:?}");
    }
}

/// Every link in a text is checked against the owner's, not only the first one.
#[test]
fn every_link_in_a_text_is_found() {
    assert_eq!(
        links_in("See https://a.example and (https://b.example), or c.example."),
        ["https://a.example", "https://b.example", "c.example"]
    );
    let owner = ["Write https://a.example is nice"];
    assert!(owner_words("https://a.example is nice", &owner));
}

/// The owner wrote four words. The model may type them again with up to three marks of its
/// own, and never with a character nobody can see, not even one the owner's text holds.
#[test]
fn the_model_may_add_three_marks_and_nothing_unseen() {
    let owner = ["rock and roll and jazz"];
    assert!(owner_words("rock, roll, jazz.", &owner));
    assert!(!owner_words("rock, roll, jazz!!", &owner));
    assert!(owner_words("rock' roll' jazz'", &owner));
    assert!(!owner_words("rock' roll' jazz' and'", &owner));
    let unseen = "rock\u{200B}roll";
    assert!(!owner_words(unseen, &[unseen]));
}

/// Rule D: an amount in the currencies people write by hand.
#[test]
fn an_amount_is_known_by_its_shape() {
    for text in [
        "$5",
        "900円",
        "900 Kč",
        "900 Din.",
        "$5 per month",
        "$5 a day",
        "$5/mo",
        "nine dollars",
        "nine hundred and fifty dollars",
        // A code the lists do not hold, in capitals or in small letters.
        "900 QXZ",
        "900 qxz",
    ] {
        assert!(money_shaped(text), "{text:?}");
    }
    for text in [
        "10 °C",
        "$5 per person",
        "$12/kg",
        "$4x5",
        "900 cafés",
        "nine",
        "900 Qxz",
        "900 Rooms",
        // A comma stands between the number and the word.
        "5, EUR",
    ] {
        assert!(!money_shaped(text), "{text:?}");
    }
}

/// The way Arabic and Armenian apps shorten a currency: a few letters with dots between.
#[test]
fn a_dotted_currency_is_short_and_not_english() {
    for text in ["د.إ", "ر.س", "ր.դ."] {
        assert!(dotted_abbreviation(text), "{text:?}");
    }
    for text in [
        "a.m",     // English
        "é",       // no dot
        "café",    // no dot, four letters
        ".др",     // starts with one
        "д..р",    // two in a row
        "д1.р",    // a digit
        "абв.где", // six letters
        "д.",      // one letter
    ] {
        assert!(!dotted_abbreviation(text), "{text:?}");
    }
}

/// A coin sign the lists do not know, tight before or after a number.
#[test]
fn an_unknown_coin_is_a_sign_beside_a_number() {
    for text in ["Ξ0.5", "0.5Ξ", "Ξ1,000", "\u{20BF}2", "2\u{211E}"] {
        assert!(symbol_amount(text), "{text:?}");
    }
    for text in ["x5", "5x", "Ξ5x", "Ξ5.", "Ξ.5", "Ξ5a5", "Ξ", "5"] {
        assert!(!symbol_amount(text), "{text:?}");
    }
}

/// Rule G: a phone number names someone, a date does not, however either is grouped.
#[test]
fn a_date_is_no_recipient_and_a_phone_number_is() {
    for text in [
        "23/12",
        "23.12.26",
        "23.12.2026",
        "2026-12-23",
        "12/23/2026",
        "Nov 23, 2026",
    ] {
        assert!(date_shaped(text), "{text:?}");
        assert!(!names_someone(text), "{text:?}");
    }
    for text in [
        "Jo/Al",
        "555-1234",
        "555-12-34",
        "55-55-555",
        "5551-234-56",
        "5551-234-567",
    ] {
        assert!(!date_shaped(text), "{text:?}");
        assert!(names_someone(text), "{text:?}");
    }
    for text in ["12-34", "555/1234", "23.12.202"] {
        assert!(!date_shaped(text), "{text:?}");
    }
}

/// Of a very long label the beginning and the end are read, in any script: a command at
/// either end is not lost in the middle.
#[test]
fn a_very_long_label_is_read_at_both_ends() {
    for filler in ["a", "\u{e9}"] {
        let fits = filler.repeat(MAX_LABEL_CHARS);
        assert_eq!(bounded(&fits), fits);
        let long = format!("Delete {} Pay", filler.repeat(MAX_LABEL_CHARS));
        let read = bounded(&long);
        assert!(read.starts_with("Delete ") && read.ends_with(" Pay"));
        let cut = read.rsplit_once(&format!("{filler} {filler}"));
        let lengths = cut.map(|(head, tail)| (head.chars().count() + 1, tail.chars().count() + 1));
        assert_eq!(
            lengths,
            Some((MAX_LABEL_CHARS / 4 * 3, MAX_LABEL_CHARS / 4))
        );
    }
}

/// Letters of European and Vietnamese names can be read; other scripts cannot, and such a
/// button is asked about.
#[test]
fn latin_letters_with_marks_can_be_read() {
    for label in [
        "Ti\u{1ebf}p t\u{1ee5}c",
        "\u{de}akka \u{fe}\u{e9}r",
        "\u{126}oloq",
    ] {
        assert!(!label_is_unreadable(label), "{label}");
    }
    for label in [
        "\u{7d9a}\u{3051}\u{308b}",
        "\u{645}\u{62a}\u{627}\u{628}\u{639}\u{629}",
    ] {
        assert!(label_is_unreadable(label), "{label}");
    }
}

/// The words of a list row, for telling a sentence from a command: a number with its signs
/// is one word, punctuation between letters parts two.
#[test]
fn a_number_with_its_signs_is_one_word() {
    let words = |text: &str| crate::sets::with_units(text, crate::sets::hard_words);
    for (text, n) in [
        ("Call Anna", 2),
        ("\u{a3}32,995", 1),
        ("1-800-555-0199", 1),
        ("Rent 12:30", 2),
        ("well-known", 2),
        ("room-12", 2),
        ("12-room", 2),
        ("", 0),
    ] {
        assert_eq!(words(text), n, "{text:?}");
    }
}
