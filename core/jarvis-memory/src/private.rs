//! Requests that hold a code, a password, a card or account number: what is done for them is
//! never kept.
//!
//! `jarvis_safety::redact` finds values by their shape and by the word in front of them; it
//! cannot see that "swordfish" is a password. Here the word alone is enough: whoever writes
//! "password", "IBAN" or "verification code" has something private in the request, or
//! repeats it seldom enough that a routine is no loss.

use jarvis_safety::contains_secret;

use crate::words::{holds, tokens};

/// Words that come with a private value, as word sequences. Single common words ("code",
/// "pin", "card", "key") are not here: `contains_secret` judges those by what follows them.
const ANNOUNCING: &[&str] = &[
    "password",
    "passwords",
    "passcode",
    "passcodes",
    "passphrase",
    "passkey",
    "cvv",
    "cvc",
    "csc",
    "otp",
    "2fa",
    "iban",
    "ssn",
    "social security",
    "security code",
    "security number",
    "security answer",
    "verification code",
    "confirmation code",
    "authentication code",
    "login code",
    "signin code",
    "access code",
    "door code",
    "gate code",
    "alarm code",
    "one time code",
    "pin code",
    "pin number",
    "card number",
    "credit card",
    "debit card",
    "account number",
    "routing number",
    "sort code",
    "recovery code",
    "recovery key",
    "recovery phrase",
    "backup code",
    "seed phrase",
    "secret phrase",
    "api key",
    "secret key",
    "private key",
    "access token",
    "passport number",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "passwort",
    "passw\u{f6}rter",
    "kennwort",
    "geheimzahl",
    "kontonummer",
    "kartennummer",
    "kreditkarte",
    "sicherheitscode",
    "mot de passe",
    "code secret",
    "num\u{e9}ro de carte",
    "contrase\u{f1}a",
    "clave",
    "n\u{fa}mero de tarjeta",
    "parola d ordine",
    "senha",
    "wachtwoord",
    "pincode",
];

/// Whether `text` holds a private value, or announces one.
pub(crate) fn is_private(text: &str) -> bool {
    let words = tokens(text);
    ANNOUNCING.iter().any(|a| holds(&words, &tokens(a)))
        || contains_secret(text)
        || text.split_whitespace().any(contains_secret)
}

/// Letters and digits only, small: how private values are compared, whatever blanks and
/// hyphens stand in them.
pub(crate) fn squeezed(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether `text` holds one of `values` (the profile values the owner marked sensitive), or
/// a long part of one: all of the text, or a word of it with a digit ("London" is a part of
/// a private address and says nothing). A short value has to be all of the text, or a word
/// of it: `4821` inside `48219` is another number.
pub(crate) fn holds_value(text: &str, values: &[String]) -> bool {
    let all = squeezed(text);
    if all.is_empty() {
        return false;
    }
    let words: Vec<String> = text.split_whitespace().map(squeezed).collect();
    let is_part = |part: &str, v: &str| part.len() >= LONG_VALUE && v.contains(part);
    values.iter().map(|v| squeezed(v)).any(|v| {
        if v.len() >= LONG_VALUE {
            all.contains(&v)
                || is_part(&all, &v)
                || words
                    .iter()
                    .any(|w| w.contains(|c: char| c.is_numeric()) && is_part(w, &v))
        } else {
            !v.is_empty() && (v == all || words.contains(&v))
        }
    })
}

/// Length from which a private value is looked for inside a longer text, and a part of it
/// counts.
const LONG_VALUE: usize = 6;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_request_is_told_from_an_ordinary_one() {
        for text in [
            "Connect to CafeNet, the password is swordfish",
            "Type my IBAN into the form",
            "Add card 4111 1111 1111 1111 to Shop",
            "my pin is 4711",
            "Enter the verification code 482913",
            "Log-in code 1234 for the bank",
            "Passwort f\u{fc}r das WLAN eingeben: Sommer",
            "use token=abcdef123456",
        ] {
            assert!(is_private(text), "{text}");
        }
        for text in [
            "Turn on Wi-Fi",
            "Text mom I'm running late, be there at 7:30",
            "Pin the note about the garden",
            "Set the thermostat to 21",
            "Order 2 large pizzas",
            "Open the QR code scanner",
            "Text +491701234567 saying hello",
            "Send the birthday card to Tom",
        ] {
            assert!(!is_private(text), "{text}");
        }
    }

    #[test]
    fn sensitive_values_are_found_in_a_text() {
        let values = ["4821".to_owned(), "X1234567".to_owned()];
        for (text, found) in [
            ("4821", true),
            ("48-21", true),
            ("the door code is 4821.", true),
            ("48219", false),
            ("my passport is x1234567", true),
            ("123456", true),
            ("ask about 123456 today", true),
            ("12345", false),
            ("on my way", false),
            ("...", false),
        ] {
            assert_eq!(holds_value(text, &values), found, "{text}");
        }
    }
}
