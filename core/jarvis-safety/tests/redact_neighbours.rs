//! A code or a password that is one only by what stands beside it: in a row, on a line or in a
//! text of its own (review of 2026-12-24: PRIV-2, PRIV-6). What only stands near such a name
//! stays readable: the model has to read ordinary screens.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{app_screen, el};
use jarvis_proto::{Element, Role};
use jarvis_safety::{
    redact, redact_element, redact_lines, redact_screen, CARD_MASK, CODE_MASK, SECRET_MASK,
};

fn all_read(texts: &[&str]) {
    for text in texts {
        assert_eq!(redact(text), *text);
    }
}

fn masked(cases: &[(&str, &str, &str)]) {
    for (text, secret, mask) in cases {
        assert_eq!(
            redact(&text.replace("{}", secret)),
            text.replace("{}", mask),
            "{text}"
        );
    }
}

/// The labels of a screen with these texts, in the order the model reads them.
fn read(texts: &[(Role, &str)]) -> Vec<String> {
    let elements = (1u32..)
        .zip(texts)
        .map(|(i, (role, label))| el(i, role.clone(), label));
    let shown = redact_screen(&app_screen(elements.collect()));
    shown.elements.into_iter().map(|e| e.label).collect()
}

fn texts(labels: &[&str]) -> Vec<String> {
    read(
        &labels
            .iter()
            .map(|l| (Role::StaticText, *l))
            .collect::<Vec<_>>(),
    )
}

// ---- PRIV-6: a row of a name and a value ------------------------------------------------

#[test]
fn a_password_after_the_comma_of_its_row_is_masked() {
    masked(&[
        ("Password, {}", "hunter22", SECRET_MASK),
        ("Wi-Fi password, {}", "hunter22", SECRET_MASK),
        // The text on the left ends with a colon.
        ("Password:, {}", "hunter22", SECRET_MASK),
        (
            "Network, CafeNet, Password, {}, Copy",
            "bokpoz-2herqi-gywnyB",
            SECRET_MASK,
        ),
        // As the texts of a screen are joined for a paired device, and as people write it.
        ("Settings · Password · {} · Copy", "hunter22", SECRET_MASK),
        ("Password – {}", "p@ssword", SECRET_MASK),
        ("CVV, {}", "123", SECRET_MASK),
        ("PIN, {}", "4821", CODE_MASK),
    ]);
}

/// The word with the colon was taken for the password, and the password stayed.
#[test]
fn a_password_after_a_longer_name_is_masked() {
    masked(&[
        ("Your password is: {}", "hunter22", SECRET_MASK),
        ("Password (guest): {}", "hunter22", SECRET_MASK),
        ("Password confirmation: {}", "hunter22", SECRET_MASK),
        ("PIN code: {}", "4821", CODE_MASK),
    ]);
}

#[test]
fn what_else_stands_beside_a_passwords_name_is_read() {
    all_read(&[
        "Password, Change",
        "Password, Not set",
        "Password, Wi-Fi",
        "Password, Sign-In & Security",
        "Password, Last changed 24.12.2026",
        "Password, 2 min ago",
        "Password, 8+ characters",
        "Password, ••••••••",
        "Password, $1299",
        "CVV, 100%",
        "Password, anna@example.com",
        "Password hint: my first pet",
        "Require Passcode, After 5 minutes",
        "Passcode, 4 digits",
        "Pin, 10:24",
        "Passwords, 14 accounts",
        "Token, abc123def",
        "Serial Number, ZJLGNW7555",
    ]);
}

#[test]
fn the_value_beside_a_name_is_masked_in_every_element() {
    let row = |role: Role, label: &str, value: &str| -> Option<String> {
        let mut e: Element = el(1, role, label);
        e.value = Some(value.to_owned());
        redact_element(&e).value
    };
    for (label, value, shown) in [
        ("Password", "hunter22", SECRET_MASK),
        ("Wi-Fi Password", "hunter22", SECRET_MASK),
        ("Verification code", "482913", CODE_MASK),
        ("SMS-Code", "482913", CODE_MASK),
        // What is said of a password, and values of other things.
        ("Password", "Change", "Change"),
        ("Require Passcode", "After 5 minutes", "After 5 minutes"),
        ("ZIP code", "94103", "94103"),
        ("Order number", "48291377", "48291377"),
        ("Name", "iPhone", "iPhone"),
    ] {
        for role in [Role::Cell, Role::Button] {
            assert_eq!(row(role, label, value).as_deref(), Some(shown), "{label}");
        }
    }
    assert_eq!(
        row(Role::Switch, "Show password", "1").as_deref(),
        Some("1")
    );
}

// ---- PRIV-2: codes ----------------------------------------------------------------------

#[test]
fn a_code_said_to_be_one_is_masked_after_a_number_sign_too() {
    masked(&[
        ("Your code is #{}", "482913", CODE_MASK),
        ("Your verification code: #{}.", "482913", CODE_MASK),
    ]);
    all_read(&[
        "Order #12345 has shipped",
        "Code for order #12345",
        "Issue #48291: login page broken",
        "#48291 Fix sign in on iPad",
        "Fix login (#4829)",
        "Refactor code (#4829)",
    ]);
}

#[test]
fn a_word_with_a_dash_is_read_like_two() {
    masked(&[
        ("Your SMS-code is {}", "482913", CODE_MASK),
        ("Ihr SMS-Code lautet {}", "482913", CODE_MASK),
        ("PIN-code {}", "4829", CODE_MASK),
        ("one-time-code {}", "482913", CODE_MASK),
        ("sign-in {}", "482913", CODE_MASK),
    ]);
    all_read(&[
        "ZIP-code: 94103",
        "qr-code 12345",
        "error-code 12345",
        "Code-Review am 48291377",
    ]);
}

/// The lines of a text reach the model as one line.
#[test]
fn a_time_a_date_or_a_count_beside_a_code_is_no_part_of_it() {
    masked(&[
        ("Your code is {} 10:24", "482913", CODE_MASK),
        ("Your code is {} 10:24 AM", "482 913", CODE_MASK),
        ("Your code is {} 120 seconds left", "482913", CODE_MASK),
        ("Your code: {} 2026-12-25", "482913", CODE_MASK),
        ("Your code is {} 25.12.2026", "482913", CODE_MASK),
        ("10:24 {} is your Acme code", "482913", CODE_MASK),
        ("2026-12-25 {} is your Acme code", "482913", CODE_MASK),
        ("Dec 24 {} is your Acme code", "48291377", CODE_MASK),
    ]);
    // More digits than a code has, and nobody says that they are one.
    all_read(&[
        "Call 555010 2030 to get your code",
        "Get your code at 555 010 2030",
        "Log in with 0151 2345678",
    ]);
}

/// What is shown as one line is read as it stands and as that line.
#[test]
fn a_secret_over_lines_is_found_in_both_readings() {
    for (text, secret, mask) in [
        ("Your verification code is:\n{}", "482913", CODE_MASK),
        ("Your code is {}\n120 seconds left", "482913", CODE_MASK),
        ("Acme login {}\n1205 Main St", "482913", CODE_MASK),
        ("Wi-Fi password:\r\n{}\nCopy", "hunter22", SECRET_MASK),
        // The first group alone is a code beside "login": masked first, it left twelve digits.
        ("Login card {} ok", "4111\n1111\n1111\n1111", CARD_MASK),
    ] {
        let shown = redact_lines(&text.replace("{}", secret));
        assert_eq!(shown, text.replace("{}", mask), "{text:?}");
    }
    assert_eq!(
        redact_lines("Dear Anna,\n\nsee you  at 7"),
        "Dear Anna,\n\nsee you  at 7"
    );
}

/// "Order 12345678" is no code. The word at the end of the sentence before says nothing of it.
#[test]
fn an_order_in_the_sentence_before_does_not_free_a_code() {
    masked(&[
        (
            "Thanks for your order. {} is your verification code.",
            "482913",
            CODE_MASK,
        ),
        // Nor does the word in a mask.
        ("Your codes: [redacted number] {}", "482913", CODE_MASK),
    ]);
    all_read(&[
        "Order No. 12345678, log in to track it",
        "Ref. 48291377 login",
    ]);
}

#[test]
fn the_line_for_ios_may_hold_dashes() {
    assert_eq!(
        redact("@acme.example #G-482913"),
        format!("@acme.example #{CODE_MASK}")
    );
    all_read(&["@acme.example #black-friday"]);
}

// ---- A text of its own ------------------------------------------------------------------

#[test]
fn a_number_alone_is_a_code_by_the_text_beside_it() {
    for before in [
        "Your verification code",
        "Enter the code we sent you.",
        "Your verification code is:",
        "We sent a code to your phone. It expires in 10 minutes.",
    ] {
        assert_eq!(texts(&[before, "482913"])[1], CODE_MASK, "{before}");
        assert_eq!(texts(&[before, "482 913"])[1], CODE_MASK, "{before}");
    }
    // The two as one row, which the list joins.
    masked(&[(
        "Enter the code we sent you., {}, Copy",
        "482 913",
        CODE_MASK,
    )]);
    for after in [
        "is your Acme code",
        "This code expires in 5 minutes.",
        "Your verification code",
    ] {
        assert_eq!(texts(&["482913", after])[0], CODE_MASK, "{after}");
    }
    // Under one heading, a time between, a button beside the heading.
    let list = texts(&["Your backup codes", "4829 1377", "1.", "10:24", "3012 4590"]);
    assert_eq!(
        list,
        ["Your backup codes", CODE_MASK, "1.", "10:24", CODE_MASK]
    );
    let copy = [
        (Role::StaticText, "Your code"),
        (Role::Button, "Copy"),
        (Role::StaticText, "482913"),
    ];
    assert_eq!(read(&copy)[2], CODE_MASK);
    assert_eq!(
        read(&[(Role::Button, "Hide PIN"), (Role::StaticText, "4821")])[1],
        CODE_MASK
    );
}

#[test]
fn a_password_alone_is_one_by_the_name_before_it() {
    let row = [
        (Role::StaticText, "Wi-Fi password"),
        (Role::StaticText, "hunter22"),
        (Role::Button, "Copy"),
    ];
    assert_eq!(read(&row), ["Wi-Fi password", SECRET_MASK, "Copy"]);
    // The names in one row, the values in the next.
    let table = texts(&["Username", "Password", "anna@example.com", "hunter22"]);
    assert_eq!(
        table,
        ["Username", "Password", "anna@example.com", SECRET_MASK]
    );
}

/// The texts of a row say again what the row says.
#[test]
fn a_value_that_is_masked_elsewhere_on_the_screen_is_masked() {
    let shown = read(&[
        (Role::Cell, "Wi-Fi password, hunter22"),
        (Role::Image, "wifi"),
        (Role::Button, "hunter22"),
        (Role::StaticText, "Acme, Your code is 482913"),
        (Role::StaticText, "Hello"),
        (Role::StaticText, "482 913"),
        (Role::StaticText, "USD 482913"),
    ]);
    assert_eq!(shown[2], SECRET_MASK);
    assert_eq!(shown[5], CODE_MASK);
    assert_eq!(shown[6], "USD 482913");
}

#[test]
fn other_numbers_and_words_stay_where_a_name_is_near() {
    for screen in [
        // Names and values in turn: the text after a value is the next name.
        &["Booking number", "48291377", "Door code", "Sent by SMS"][..],
        &[
            "Phone",
            "5550134",
            "Password",
            "Change",
            "Member since",
            "2019",
            "PIN",
            "Change",
        ],
        &[
            "ZIP code",
            "94103",
            "Order number",
            "12345678",
            "Country code",
            "0049",
        ],
        &["Login history", "2026", "Berlin"],
        &["2026", "Code review", "10:00", "2027"],
        &[
            "Password",
            "80%",
            "10:24",
            "24.12.2026",
            "+49 151 2345678",
            "$1299",
        ],
        &["Passcode", "Immediately"],
        &["Your code", "USD1299"],
    ] {
        assert_eq!(texts(screen), screen);
    }
    for screen in [
        // What a button does, and what a field holds, says nothing of a number beside it.
        &[
            (Role::StaticText, "Total"),
            (Role::StaticText, "1299"),
            (Role::Button, "Verify"),
        ][..],
        &[
            (Role::Button, "Sign in"),
            (Role::StaticText, "1200"),
            (Role::StaticText, "points"),
        ],
        &[
            (Role::SecureTextField, "Password"),
            (Role::StaticText, "v2.1.0"),
        ],
        &[
            (Role::Button, "Forgot password?"),
            (Role::StaticText, "v2.1.0"),
        ],
        &[
            (Role::Button, "Password"),
            (Role::Button, "Log-out"),
            (Role::Button, "Wi-Fi"),
        ],
    ] {
        let labels: Vec<&str> = screen.iter().map(|(_, l)| *l).collect();
        assert_eq!(read(screen), labels);
    }
}

/// The question reads a part of the screen: what stood far apart there is not beside each other.
#[test]
fn texts_with_others_between_them_are_no_neighbours() {
    let mut elements = vec![
        el(1, Role::StaticText, "Your code"),
        el(9, Role::StaticText, "482913"),
    ];
    let apart = redact_screen(&app_screen(elements.clone()));
    assert_eq!(apart.elements[1].label, "482913");
    elements[1].index = 2;
    let beside = redact_screen(&app_screen(elements));
    assert_eq!(beside.elements[1].label, CODE_MASK);
}
