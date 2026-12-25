//! One-time codes in what the phone shows (a message, a mail): what the model reads instead.
//! The words are those real services send.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use jarvis_safety::redact;

const CODE: &str = "482913";

/// The usual ways to write one: near its keyword, before or after it, in groups, with a prefix,
/// in another language that has the word.
#[test]
fn a_code_near_its_word_is_never_read() {
    for text in [
        "Your Acme code is 482913",
        "482913 is your Acme verification code.",
        "G-482913 is your Google verification code.",
        "Use 482 913 to sign in to Acme.",
        "482-913 is your chat code",
        "Your login code: 482913. Don't give this code to anyone",
        "Dein Code ist 482913",
    ] {
        let seen = redact(text);
        assert!(!seen.contains("482") && !seen.contains("913"), "{seen}");
    }
}

/// The form iOS itself reads (`@site #code`, the last line) holds the code a second time, with
/// no keyword near it. Failed before: the second one was left.
#[test]
fn the_line_for_ios_is_masked_too() {
    for text in [
        "Your one-time passcode is 482913. @acme.example #482913",
        "Acme sent you this.\n\n@acme.example #482913",
        "@www.acme.example #482913 %pay.example",
        "Your code is 482 913.\n@acme.example #482913",
        "482913 again: 482913. Your code is 482913",
    ] {
        let seen = redact(text);
        assert!(!seen.contains(CODE), "{seen}");
        assert!(seen.contains("[redacted number]"), "{seen}");
    }
    assert!(!redact("@acme.example #AB12CD").contains("AB12CD"));
    // The rest of the line stays, and so does what only looks like it.
    assert_eq!(
        redact("Ask @acme.example #482913 today"),
        "Ask @acme.example #[redacted number] today"
    );
    for kept in [
        "@acme #482913",
        "Ticket #482913",
        "@acme.example has 482913 followers",
        "@acme.example #sale",
        "Order 48291377 is on its way",
    ] {
        assert_eq!(redact(kept), kept);
    }
}

/// What is still read, as before: a number with neither the word nor the line. The model may
/// see it in the sender's message; it is never typed into a code field all the same.
#[test]
fn a_bare_number_is_read_as_before() {
    for kept in ["Enter 482913 to confirm your phone number", "482913"] {
        assert_eq!(redact(kept), kept);
    }
}
