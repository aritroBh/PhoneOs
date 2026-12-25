//! Redaction positives and negatives.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{app_screen, el, field};
use jarvis_proto::Role;
use jarvis_safety::{
    contains_secret, redact, redact_element, redact_screen, CARD_MASK, CODE_MASK, KEY_MASK,
    SECRET_MASK,
};

#[test]
fn card_numbers_are_masked() {
    for (input, expected) in [
        ("4111 1111 1111 1111", CARD_MASK.to_owned()),
        ("4111111111111111", CARD_MASK.to_owned()),
        ("4111-1111-1111-1111", CARD_MASK.to_owned()),
        (
            "Card: 5555 5555 5555 4444 exp 12/29",
            format!("Card: {CARD_MASK} exp 12/29"),
        ),
        ("Amex 3782 822463 10005.", format!("Amex {CARD_MASK}.")),
        ("6011111111111117", CARD_MASK.to_owned()),
        (
            "pay with ４１１１１１１１１１１１１１１１",
            format!("pay with {CARD_MASK}"),
        ),
        // A card inside a longer grouped run is still found.
        (
            "Ref 1234 4111 1111 1111 1111",
            format!("Ref 1234 {CARD_MASK}"),
        ),
    ] {
        assert_eq!(redact(input), expected, "{input}");
        assert!(contains_secret(input), "{input}");
    }
}

#[test]
fn luhn_failures_and_short_runs_are_kept() {
    for input in [
        "4111 1111 1111 1112",       // fails Luhn
        "1234567890123",             // 13 digits, fails Luhn
        "Order 112-4417795-2236547", // Amazon order id, 17 digits, fails Luhn
        "Visa •••• 4242",
    ] {
        assert_eq!(redact(input), input, "{input}");
    }
}

#[test]
fn one_time_codes_near_keywords_are_masked() {
    for (input, expected) in [
        (
            "Your verification code is 482913.",
            format!("Your verification code is {CODE_MASK}."),
        ),
        (
            "482913 is your Instagram code",
            format!("{CODE_MASK} is your Instagram code"),
        ),
        (
            "G-582044 is your Google verification code.",
            format!("G-{CODE_MASK} is your Google verification code."),
        ),
        ("Your OTP: 5521", format!("Your OTP: {CODE_MASK}")),
        ("Passcode 12345678", format!("Passcode {CODE_MASK}")),
        (
            "Use code 123 456 to sign in",
            format!("Use code {CODE_MASK} to sign in"),
        ),
        ("Login code: 123-456", format!("Login code: {CODE_MASK}")),
        ("Your PIN is 0420", format!("Your PIN is {CODE_MASK}")),
        (
            "Apple ID Code: 771305. Don't share it",
            format!("Apple ID Code: {CODE_MASK}. Don't share it"),
        ),
    ] {
        assert_eq!(redact(input), expected, "{input}");
    }
}

#[test]
fn ordinary_numbers_are_kept() {
    for input in [
        "Call me at +1 415-555-2671",
        "(415) 555-2671",
        "+44 20 7946 0958",
        "Meeting on 2026-11-22 at 14:30",
        "22/11/2026",
        "Total $1,234.56",
        "Price: €4999",
        "Subtotal 1234.50",
        "Battery 100%",
        "ZIP code 94103",
        "Postal code 10115",
        "Area code 415",
        "Promo code SPRING2026",
        "Flight 1234 departs at 7",
        "Room 4021",
        "Apartment 12B, 1600 Amphitheatre Pkwy",
        "Order #12345 has shipped",
        "Version 18.2.1",
        "Step 3 of 5",
        "Your code is ready",
        "Error code 0x80070005",
    ] {
        assert_eq!(redact(input), input, "{input}");
    }
}

/// Review TOOL-6: one mobile number in ten with a country code passes the check of a card
/// number, and the owner was asked about a call to "+(redacted card)".
#[test]
fn phone_numbers_with_a_country_code_are_kept() {
    for input in [
        "mobile +49 151 23456787",
        "tel:+4915123456787",
        "0049 151 23456787",
        "sms:004915123456787",
        "Anna: +49-151-23456787, +86 139 0000 0009",
    ] {
        assert_eq!(redact(input), input, "{input}");
    }
    // Every number of these shapes, also those that pass the check.
    for n in 0..2_000u64 {
        for (code, length) in [("49 15", 9), ("86 13", 9), ("55 11 9", 8), ("43 66", 9)] {
            let rest = (n * 7_919_993 + 12_345) % 10u64.pow(length);
            let digits = format!("{rest:0width$}", width = length as usize);
            for input in [format!("+{code}{digits}"), format!("00{code}{digits}")] {
                assert_eq!(redact(&input), input);
            }
        }
    }
    // A card number behind a plus or two zeros is longer than any phone number.
    for (input, masked) in [
        ("+4111 1111 1111 1111", format!("+{CARD_MASK}")),
        ("+1 4111 1111 1111 1111", format!("+1 {CARD_MASK}")),
        ("card 4222222222222", format!("card {CARD_MASK}")),
    ] {
        assert_eq!(redact(input), masked, "{input}");
    }
    assert!(!redact("00 4111 1111 1111 1111").contains("1111 1111"));
}

/// Review TOOL-7: a title with "code", "PIN" or "login" in it took the year and the month from
/// the date beside it.
#[test]
fn dates_beside_a_code_word_are_kept() {
    for input in [
        "Tue 2027-01-05T14:00 to 15:00 “Code review”",
        "Wed 2027-01-06T10:00 to 11:00 “Dentist”, at door code at the bell",
        "“Change the bank PIN”, due Mon 2027-03-15T09:00, list Home",
        "\"Change the bank PIN\", due 2027-03-15",
        "Alarm set: Fri 2026-12-25T07:00 “Login shift”",
        "Your code review is on Tuesday, January 5, 2027",
        "Your code review is on January 5 2027 at 14:00",
        "Der Code Review ist am 5. Januar 2027",
        "La révision du code est le 5 février 2027",
        "La revisión del code es el 5 de enero de 2027",
        "The code freeze starts in March 2027",
    ] {
        assert_eq!(redact(input), input, "{input}");
    }
    // What is no date stays hidden, also where a date stands beside it.
    for (input, hidden) in [
        ("Your code is 482913", "482913"),
        ("Your code is 482-913", "482-913"),
        ("Your code is 2027-14", "2027-14"),
        ("Your code 2027-01 is valid", "2027-01"),
        ("Code 2027-01-05X7 for login", "2027-01"),
        ("Login code 2031, valid until January 5, 2027", "2031"),
        ("In January your code is 2027", "2027"),
        ("PIN: “4821”", "4821"),
        ("the PIN is \"4821\"", "4821"),
    ] {
        assert!(
            !redact(input).contains(hidden),
            "{input} -> {}",
            redact(input)
        );
    }
}

#[test]
fn api_keys_and_tokens_are_masked() {
    for (input, expected) in [
        (
            "key sk-proj-a8F3kLm29QzX7wYp4Rt6Vb1N here",
            format!("key {KEY_MASK} here"),
        ),
        ("ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789", KEY_MASK.to_owned()),
        ("xoxb-123456789012-abcdefghijkl", KEY_MASK.to_owned()),
        ("AKIAIOSFODNN7EXAMPLE", KEY_MASK.to_owned()),
        ("AIzaSyD-9tSrke72PouQMnMX-a7eZSW0jkFMBWY", KEY_MASK.to_owned()),
        (
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U",
            KEY_MASK.to_owned(),
        ),
        (
            "token Zx8Qp2Lr7Vt5Kw3Nb9Hc4Jd6Mf1Gs0Ya",
            format!("token {KEY_MASK}"),
        ),
        (
            "sha 9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
            format!("sha {KEY_MASK}"),
        ),
    ] {
        assert_eq!(redact(input), expected, "{input}");
    }
}

#[test]
fn labelled_secrets_are_masked() {
    assert_eq!(
        redact("Wi-Fi password: Tr0ub4dor&3"),
        format!("Wi-Fi password: {SECRET_MASK}")
    );
    assert_eq!(redact("api_key=abc123"), format!("api_key={SECRET_MASK}"));
    assert_eq!(
        redact("Authorization: Bearer abc.def"),
        format!("Authorization: Bearer {SECRET_MASK}")
    );
    // Labels without a value are untouched.
    assert_eq!(redact("Forgot password?"), "Forgot password?");
    assert_eq!(redact("Password"), "Password");
}

#[test]
fn prose_urls_and_ids_are_kept() {
    for input in [
        "https://www.example.com/news/2026/Some-Article-Title-With-Words",
        "https://apps.apple.com/us/app/example/id1234567890",
        "550e8400-e29b-41d4-a716-446655440000",
        "Supercalifragilisticexpialidocious",
        "The quick brown fox jumps over the lazy dog.",
        "iPhone15,2",
    ] {
        assert_eq!(redact(input), input, "{input}");
        assert!(!contains_secret(input), "{input}");
    }
}

#[test]
fn masks_are_stable_under_re_redaction() {
    for input in [
        "Your verification code is 482913.",
        "Card 4111 1111 1111 1111 and key ghp_aBcDeFgHiJkLmNoPqRsTuVwXyZ0123456789",
        "password: hunter2",
    ] {
        let once = redact(input);
        assert_eq!(redact(&once), once);
    }
}

#[test]
fn elements_and_screens_are_redacted() {
    let mut secure = el(1, Role::SecureTextField, "Password");
    secure.secure = true;
    secure.value = Some("hunter2".to_owned());
    assert_eq!(redact_element(&secure).value, None);

    let mut otp = field(2, Role::TextField, "Verification code");
    otp.value = Some("482913".to_owned());
    assert_eq!(redact_element(&otp).value.as_deref(), Some(SECRET_MASK));

    let mut bubble = el(3, Role::StaticText, "Your code is 771305");
    bubble.value = Some("4111 1111 1111 1111".to_owned());
    let r = redact_element(&bubble);
    assert_eq!(r.label, format!("Your code is {CODE_MASK}"));
    assert_eq!(r.value.as_deref(), Some(CARD_MASK));

    let mut email = field(4, Role::TextField, "Email");
    email.value = Some("alex@example.com".to_owned());
    let s = app_screen(vec![secure, otp, bubble, email.clone()]);
    let rs = redact_screen(&s);
    assert_eq!(rs.elements.len(), 4);
    assert_eq!(rs.elements[3], email);
    assert_eq!(rs.app_bundle_id, s.app_bundle_id);
}

/// What a page or the core says of a password is no password: "is needed", "is incorrect". The
/// model has to read why it could not sign in, and the owner why a task stopped.
#[test]
fn what_is_said_of_a_password_is_not_the_password() {
    for text in [
        "Face ID or your passcode is needed in Acme.",
        "The password is incorrect.",
        "Your password is not correct, try again",
        "The password was changed",
        "Your PIN is still required.",
        "The password is already saved!",
    ] {
        assert_eq!(redact(text), text);
    }
    for (text, masked) in [
        ("password is swordfish", "password is [redacted secret]"),
        (
            "the password is needed2",
            "the password is [redacted secret]",
        ),
        (
            "the password is not swordfish",
            "the password is not [redacted secret]",
        ),
        (
            "The password is now swordfish.",
            "The password is now [redacted secret].",
        ),
        ("the password is now", "the password is [redacted secret]"),
        ("PIN is", "PIN is"),
    ] {
        assert_eq!(redact(text), masked);
    }
}
