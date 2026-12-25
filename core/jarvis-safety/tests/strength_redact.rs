//! Lines of the redaction that no test noticed when they were broken
//! (docs/TEST-STRENGTH.md): what is hidden from a prompt or a log, and what stays readable
//! because it only looks a little like a secret.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_proto::{Element, Rect, Role};
use jarvis_safety::{
    contains_secret, credential_like_field, redact, redact_element, ACCOUNT_MASK, CARD_MASK,
    CODE_MASK, KEY_MASK, SECRET_MASK,
};

/// Each text with `{}` where the secret stands: the secret goes, everything around it stays
/// to the letter.
fn hidden(cases: &[(&str, &str, &str)]) {
    for (text, secret, mask) in cases {
        let shown = text.replace("{}", secret);
        assert_eq!(redact(&shown), text.replace("{}", mask), "{shown:?}");
        assert!(contains_secret(&shown), "{shown:?}");
    }
}

fn kept(texts: &[&str]) {
    for text in texts {
        assert_eq!(redact(text), *text);
    }
}

/// A code counts as one when a word for it stands in the same sentence, with or without a
/// space between them.
#[test]
fn a_code_is_hidden_beside_its_word() {
    hidden(&[
        ("Your code is {}", "482913", CODE_MASK),
        ("code:{}", "482913", CODE_MASK),
        ("Your one-time number is {}", "482913", CODE_MASK),
        ("Log in with {}", "482913", CODE_MASK),
        ("Log on with {}", "482913", CODE_MASK),
        ("Sign in: {}.", "48 29 13", CODE_MASK),
    ]);
}

/// A number that belongs to another sentence, or that is an amount, a time, a year or a
/// postcode, is not a code.
#[test]
fn an_ordinary_number_stays_readable() {
    kept(&[
        // The word for a code stands in another sentence.
        "Enter the code. We have 48291 members.",
        "Enter the code! We have 48291 members.",
        "Enter the code? We have 48291 members.",
        "Enter the code; we have 48291 members.",
        "Enter the code\nWe have 48291 members",
        // Amounts, shares and numbers with a sign.
        "Code used: you pay 4829.50",
        "Code used: you pay 0.4829",
        "Code used: you pay $4829",
        "Code used: you pay $ 4829",
        "Code used: 4829%",
        // Years and counts after "in", "log" and "sign".
        "Founded in 1984",
        "Log 4829 entries",
        "Sign 4829 times",
        "Zip codes 10115 to 10117",
    ]);
}

/// Bank accounts from countries whose numbers hold letters: the letter A (Saudi Arabia) and
/// seven letters in a row (Malta).
#[test]
fn an_account_number_is_hidden_and_the_words_after_it_stay() {
    hidden(&[
        (
            "Send it to {} by Friday",
            "SA03 8000 0000 6080 1016 7519",
            ACCOUNT_MASK,
        ),
        (
            "Send it to {} by Friday",
            "MT84 MALT 0110 0001 2345 MTLC AST0 01S",
            ACCOUNT_MASK,
        ),
        (
            "{} is Anna's account",
            "GB82 WEST 1234 5698 7654 32",
            ACCOUNT_MASK,
        ),
    ]);
    // One digit wrong: no account number.
    kept(&["Send it to GB82 WEST 1234 5698 7654 33 by Friday"]);
    // The check digits fit by chance, but an account number begins with two letters and two
    // digits.
    kept(&[
        "Order 2973377927257174175593 is on its way",
        "Order K183126634527392727769 is on its way",
        "Order FK6F897884880367675955 is on its way",
        "Order GCG2448825305861490563 is on its way",
    ]);
}

/// Keys are known by how they begin or by how they are built, also at a sentence's end and
/// straight after a name and an equals sign.
#[test]
fn a_key_is_hidden_wherever_it_stands() {
    hidden(&[
        (
            "The key is {}. Keep it.",
            "sk-abcdefghijklmnopqrstuvwx",
            KEY_MASK,
        ),
        ("It is ...{}", "sk-abcdefghijklmnopqrstuvwx", KEY_MASK),
        ("={}", "AKIAIOSFODNN7EXAMPLE", KEY_MASK),
        ("id={} is mine", "AKIAIOSFODNN7EXAMPLE", KEY_MASK),
        ("KEY={}", "sk-abcdefghijklmnopqrstuvwx", KEY_MASK),
        (
            "https://api.example/x?key={}",
            "AIzaSyA-1234567890abcdefghijklmnopqrstu",
            KEY_MASK,
        ),
        // Written in two parts: whole, a secret scanner takes the invented key for a real one.
        (
            "https://git.example/{}",
            concat!("glpat-", "AbC1dEf2GhI3jKl4MnO5"),
            KEY_MASK,
        ),
        ("sig={}", "3f2a9c1d7e4b3f2a9c1d7e4b3f2a9c1d", KEY_MASK),
        // A web token of three parts, none of them random enough on its own.
        (
            "Session {} ended",
            "eyJhbGciOiJub25l.eyJzdWIiOiJBbm5h.c2lnbmF0dXJl",
            KEY_MASK,
        ),
        (
            "aws {}",
            "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY",
            KEY_MASK,
        ),
    ]);
}

/// A setting's name can say in its last word that its value is a secret.
#[test]
fn the_value_of_a_named_secret_is_hidden() {
    hidden(&[
        ("DB_PASSWORD={}", "hunter2", SECRET_MASK),
        ("db_password: {}", "hunter2", SECRET_MASK),
        ("github-token: {}", "hunter2", SECRET_MASK),
        (
            "GITHUB_TOKEN={}",
            "ghp_abcdefghijklmnopqrstuvwxyz0123456789",
            SECRET_MASK,
        ),
    ]);
    kept(&[
        "boarding-pass: Gate 4",
        "password-reset: done",
        "a token of thanks",
    ]);
}

/// Names, paths and numbers that are long and mixed but are no keys.
#[test]
fn a_long_name_is_not_a_key() {
    // A word that only ends like the name of a secret.
    kept(&["Compass: north", "Trespass: at your own risk"]);
    kept(&[
        "eyJhbGciOiJub25l",
        "eyJ.is.short",
        "iPhone15ProMax256GBblue",
        "Some-Article-2024-about-Berlin-and-Jazz",
        "music/jazz/quartet/vinyl/box/1959/kindofblue",
        "commit 3f2a9c1d7e4b",
        "https://shop.example/Music/Jazz/Quartet/Vinyl/Box?page=1959",
        "https://video.example/watch?v=dQw4w9WgXcQ&list=",
        "31415926535897932384626433832795028841",
    ]);
}

/// Twelve small words in a row are a wallet's recovery phrase; a shopping list is not.
#[test]
fn a_shopping_list_is_not_a_recovery_phrase() {
    let phrase = "apple banana cherry dragon eagle falcon grape hotel igloo jungle kiwi lemon";
    assert_eq!(redact(phrase), SECRET_MASK);
    kept(&[
        "Bring apples bananas cherry olives bread butter honey sugar flour yeast salt",
        "apples, bananas, cherry, olives, bread, butter, honey, sugar, flour, yeast, salt, tea bags",
    ]);
}

/// A label for a secret without one hides nothing and does not claim to.
#[test]
fn an_empty_password_line_stays_as_it_is() {
    kept(&["Password: ", "Password:", "password="]);
    assert_eq!(
        redact("Password: hunter2!"),
        format!("Password: {SECRET_MASK}!")
    );
    assert_eq!(
        redact("card 4111 1111 1111 1111 ok"),
        format!("card {CARD_MASK} ok")
    );
}

/// One word that mixes everything is taken for a password; an address of a person or a page
/// is not.
#[test]
fn an_address_is_not_a_password() {
    assert!(contains_secret("Tr0ub4dor&3"));
    for text in [
        "Anna.Smith99@mail.example",
        "https://Example.com/Page1?x=1",
        "www.Example1.com/?q",
    ] {
        assert!(!contains_secret(text), "{text}");
    }
}

/// What a wheel or a stepper is set to is hidden like a field when it belongs to a card or a
/// code; the wheel of an alarm is not, nor is a text that only names a card.
#[test]
fn a_wheel_with_a_cards_date_is_hidden() {
    let element = |role: Role, label: &str| Element {
        index: 1,
        role,
        label: label.into(),
        value: Some("04".into()),
        placeholder: None,
        frame: Rect::new(16.0, 100.0, 361.0, 44.0),
        enabled: true,
        focused: false,
        selected: false,
        secure: false,
        fingerprint: 1,
    };
    let other = |name: &str| Role::Other(name.into());
    for (role, label, hides) in [
        (Role::Picker, "Card expiry date", true),
        (Role::Slider, "Security code", true),
        (other("Stepper"), "Card expiry date", true),
        (other("SegmentedControl"), "Card expiry date", true),
        (Role::TextField, "Card expiry date", true),
        (Role::Picker, "Alarm hour", false),
        (Role::StaticText, "Card expiry date", false),
        (Role::Button, "Card expiry date", false),
    ] {
        let e = element(role, label);
        assert_eq!(credential_like_field(&e), hides, "{:?} {label}", e.role);
        let shown = redact_element(&e).value;
        assert_eq!(
            shown.as_deref() != Some("04"),
            hides,
            "{:?} {label}",
            e.role
        );
    }
}
