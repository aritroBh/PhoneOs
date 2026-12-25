//! Requests that hold a code, a password, a card or account number: what is done for them is
//! never kept.
//!
//! `jarvis_safety::redact` finds values by their shape and by the word in front of them; it
//! cannot see that "swordfish" is a password. Here the word alone is enough: whoever writes
//! "password", "IBAN" or "verification code" has something private in the request, or
//! repeats it seldom enough that a routine is no loss.

use std::sync::OnceLock;

use jarvis_safety::{
    contains_secret, redact, ACCOUNT_MASK, CARD_MASK, CODE_MASK, KEY_MASK, NO_VALUE, SECRET_MASK,
};

use crate::words::{holds, tokens};

/// Words that come with a private value which can be any word ("the password swordfish"), as
/// word sequences. Single common words ("code", "pin", "card", "key") are in neither list:
/// `contains_secret` judges those by what follows them.
const WITH_A_WORD: &[&str] = &[
    "password",
    "passwords",
    "passcode",
    "passcodes",
    "passphrase",
    "passkey",
    "pwd",
    "pw",
    "security answer",
    "recovery key",
    "recovery phrase",
    "seed phrase",
    "secret phrase",
    "api key",
    "secret key",
    "private key",
    "access token",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "passwort",
    "passw\u{f6}rter",
    "kennwort",
    "mot de passe",
    "contrase\u{f1}a",
    "clave",
    "parola d ordine",
    "senha",
    "wachtwoord",
];

/// Words that come with a private number.
const WITH_A_NUMBER: &[&str] = &[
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
    "backup code",
    "passport number",
    // German, French, Spanish, Dutch.
    "geheimzahl",
    "kontonummer",
    "kartennummer",
    "kreditkarte",
    "sicherheitscode",
    "code secret",
    "num\u{e9}ro de carte",
    "n\u{fa}mero de tarjeta",
    "pincode",
];

/// Both lists, each entry split into words as every text is.
struct Names {
    with_a_word: Vec<Vec<String>>,
    with_a_number: Vec<Vec<String>>,
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    let split = |list: &[&str]| list.iter().map(|n| tokens(n)).collect();
    NAMES.get_or_init(|| Names {
        with_a_word: split(WITH_A_WORD),
        with_a_number: split(WITH_A_NUMBER),
    })
}

/// Whether `text` holds a private value, or announces one.
pub(crate) fn is_private(text: &str) -> bool {
    let words = tokens(text);
    let names = names();
    names
        .with_a_word
        .iter()
        .chain(&names.with_a_number)
        .any(|name| holds(&words, name))
        || contains_secret(text)
        || text.split_whitespace().any(contains_secret)
}

/// What the list of past tasks keeps of a task ([`kept_task`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptTask {
    /// The owner's words with a mask where something private stood, or one mask in place of
    /// them all.
    pub words: String,
    /// Whether anything in `words` is masked. Such words are no task to start again: the mask
    /// would be typed as the password.
    pub hides: bool,
    /// The answers, each masked the same way.
    pub answers: Vec<String>,
}

/// What may be kept of a task where the owner reads it again: its `words`, and `answers`, what
/// Jarvis said (the result, a question, a step).
///
/// Values that show what they are are masked where they stand ([`redact`]). After a word that
/// announces one ("with the password swordfish") only the owner can tell the value from the
/// other words, so nothing is kept of words that have such a word and no mask right behind it.
/// That also hides "Change my Netflix password", which gives nothing away; what the entry says
/// besides (when, which app, how it ended) stays. A word that comes with a number hides the
/// words only when a number is there: "When is my credit card bill due?" is kept.
///
/// An answer is written by Jarvis. It may repeat what the owner said ("Connected with
/// hunter22"), so what is hidden in the words is masked in it too. A password it names stands
/// behind the word or is said to be one ("swordfish is the password"); then nothing of it is
/// kept. "Please enter the password in Acme" is.
pub fn kept_task(words: &str, answers: &[String]) -> KeptTask {
    let masked = mask_shaped(words);
    let (kept, hidden) = if owner_names_more(&masked) {
        (SECRET_MASK.to_owned(), told_apart_by_nobody(words))
    } else if has_mask(&masked) {
        let left = tokens(&masked);
        let mut hidden = tokens(words);
        hidden.retain(|w| !left.contains(w));
        (masked, hidden)
    } else {
        (words.to_owned(), Vec::new())
    };
    let answer = |a: &String| {
        let answer = without(&mask_shaped(a), &hidden);
        if answer_names_more(&answer) {
            SECRET_MASK.to_owned()
        } else if has_mask(&answer) {
            answer
        } else {
            a.clone()
        }
    };
    KeptTask {
        hides: has_mask(&kept),
        words: kept,
        answers: answers.iter().map(answer).collect(),
    }
}

/// Whether anything in `text` is masked. Where nothing is, the text stays to the letter:
/// [`redact`] leaves out what cannot be seen, which also takes an emoji apart that is made of
/// several (a family).
fn has_mask(text: &str) -> bool {
    MASKS.iter().any(|m| text.contains(m))
}

const MASKS: [&str; 5] = [ACCOUNT_MASK, CARD_MASK, CODE_MASK, KEY_MASK, SECRET_MASK];

/// What stands for a mask among the words of a text: no word of any language.
const A_MASK: &str = "xxmaskxx";

/// Words that may stand between the name of a private value and the value.
const BETWEEN: &[&str] = &[
    "is", "was", "are", "to", "ist", "lautet", "est", "es", "\u{e9}", "\u{e8}",
];

/// Words that follow the name of a private value where an answer does not tell the value, beside
/// those of [`NO_VALUE`].
const TELLS_NONE: &[&str] = &[
    "in", "into", "on", "at", "by", "from", "has", "had", "not", "now", "still", "again", "yet",
    "yourself", "before", "after", "first",
];

/// Length from which a word of a private request is taken for a part of what is private.
const TELLING: usize = 4;

/// Longer ones that are no part of it.
const JOINING: &[&str] = &[
    "with", "from", "into", "that", "this", "then", "your", "have", "please",
];

/// `text` with [`redact`]'s masks, and one for each word that looks like a password.
fn mask_shaped(text: &str) -> String {
    each_word(&redact(text), contains_secret)
}

/// `text` with a mask for each word that has one of `hidden` in it.
fn without(text: &str, hidden: &[String]) -> String {
    each_word(text, |w| tokens(w).iter().any(|t| hidden.contains(t)))
}

/// `text` with a mask in place of the words that `is_private`.
fn each_word(text: &str, is_private: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    for word in text.split_inclusive(char::is_whitespace) {
        let bare = word.trim_end();
        if is_private(bare) {
            // What closes the sentence stays.
            let end = bare.trim_end_matches(['.', ',', ';', '!', '?']).len();
            out.push_str(SECRET_MASK);
            out.push_str(word.get(end..).unwrap_or_default());
        } else {
            out.push_str(word);
        }
    }
    out
}

/// The words of a request that is hidden as a whole, but for those that only name what is
/// private in it, that join others, and the short ones: any of them can be the password.
fn told_apart_by_nobody(words: &str) -> Vec<String> {
    let names = names();
    let names = names
        .with_a_word
        .iter()
        .chain(&names.with_a_number)
        .flatten();
    let mut all = tokens(words);
    all.retain(|w| {
        let telling = w.chars().count() >= TELLING || w.contains(char::is_numeric);
        telling && !JOINING.contains(&w.as_str()) && !names.clone().any(|n| n == w)
    });
    all
}

/// The words of `masked` with [`A_MASK`] for each mask.
fn words_and_masks(masked: &str) -> Vec<String> {
    let mut text = masked.to_owned();
    for mask in MASKS {
        text = text.replace(mask, &format!(" {A_MASK} "));
    }
    tokens(&text)
}

/// Where each of `names` stands in `words`: its first word, and the word after its last.
fn places<'a>(
    names: &'a [Vec<String>],
    words: &'a [String],
) -> impl Iterator<Item = (usize, usize)> + 'a {
    names.iter().flat_map(move |name| {
        let there = move |i: &usize| words.get(*i..i + name.len()).is_some_and(|w| w == name);
        (0..words.len())
            .filter(there)
            .map(move |i| (i, i + name.len()))
    })
}

/// The word at `i` or, behind "is" and the like, the next one.
fn next_word(words: &[String], i: usize) -> Option<&str> {
    let mut rest = words.iter().skip(i).map(String::as_str);
    rest.find(|w| !BETWEEN.contains(w))
}

/// Whether the owner's words announce a private value that no mask stands for.
fn owner_names_more(masked: &str) -> bool {
    let words = words_and_masks(masked);
    let open = |names: &[Vec<String>]| {
        places(names, &words).any(|(_, end)| next_word(&words, end) != Some(A_MASK))
    };
    // "with the key hunter22": such a word alone says little, unless one with letters and
    // digits follows ([`redact`] knows those that digits alone follow).
    let mixed = |w: &str| {
        w.chars().count() >= LONG_VALUE
            && w.contains(char::is_numeric)
            && w.contains(char::is_alphabetic)
    };
    let key = |(i, w): (usize, &String)| {
        ["key", "code", "pin", "pass", "login", "token"].contains(&w.as_str())
            && next_word(&words, i + 1).is_some_and(|w| w != A_MASK && mixed(w))
    };
    open(&names().with_a_word)
        || (has_a_number(masked) && open(&names().with_a_number))
        || words.iter().enumerate().any(key)
}

/// Whether an answer tells a private value that no mask stands for.
fn answer_names_more(masked: &str) -> bool {
    let words = words_and_masks(masked);
    let word = |(start, end): (usize, usize)| {
        let after = next_word(&words, end)
            .is_some_and(|w| w != A_MASK && !NO_VALUE.contains(&w) && !TELLS_NONE.contains(&w));
        // "swordfish is the password", "I used swordfish as the password".
        let before = words
            .get(start.saturating_sub(4)..start)
            .unwrap_or_default();
        after
            || before
                .iter()
                .any(|w| matches!(w.as_str(), "is" | "as" | "was"))
    };
    let number = |(_, end)| next_word(&words, end).is_some_and(|w| w.contains(char::is_numeric));
    places(&names().with_a_word, &words).any(word)
        || places(&names().with_a_number, &words).any(number)
}

/// Whether there is a number in `masked` that is no amount of money.
fn has_a_number(masked: &str) -> bool {
    let money = |w: &str| {
        w.contains(['$', '\u{20ac}', '\u{a3}', '\u{a5}'])
            || ["dollar", "euro", "pound", "usd", "eur", "gbp", "cent"]
                .iter()
                .any(|m| w.to_lowercase().starts_with(m))
    };
    let words: Vec<&str> = masked.split_whitespace().collect();
    words.iter().enumerate().any(|(i, w)| {
        w.contains(char::is_numeric)
            && !money(w)
            && !words.get(i + 1).is_some_and(|next| money(next))
    })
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

    fn words(text: &str) -> KeptTask {
        kept_task(text, &[])
    }

    fn answer(task: &str, text: &str) -> String {
        kept_task(task, &[text.to_owned()]).answers.remove(0)
    }

    #[test]
    fn what_shows_that_it_is_private_is_masked_where_it_stands() {
        for (text, kept) in [
            (
                "Connect to CafeNet, the password is hunter22",
                "Connect to CafeNet, the password is [redacted secret]",
            ),
            (
                "Add the card 4111 1111 1111 1111 to the shop",
                "Add the card [redacted card] to the shop",
            ),
            (
                "Enter the verification code 482913",
                "Enter the verification code [redacted number]",
            ),
            (
                "Sign in with Tr0ub4dor&3, then open Mail",
                "Sign in with [redacted secret], then open Mail",
            ),
        ] {
            let task = words(text);
            assert_eq!((task.words.as_str(), task.hides), (kept, true), "{text}");
        }
    }

    #[test]
    fn nothing_is_kept_where_only_the_owner_can_tell_the_value() {
        for text in [
            "Connect to CafeNet with the password hunter",
            "Connect to CafeNet with the password swordfish and the code 482913",
            "swordfish is my password",
            "Type swordfish into the password field",
            "pw hunter22",
            "Connect to CafeNet with the key hunter22",
            "Wi-Fi passphrase: correct horse",
            "Passwort f\u{fc}r das WLAN eingeben: Sommer",
            "The security code of my credit card is 1 2 3",
            "My door code is star 47",
            "Use the recovery key maple river stone",
            // Its own words give nothing away; nobody but the owner can tell.
            "Change my Netflix password",
        ] {
            let task = words(text);
            assert_eq!(
                (task.words.as_str(), task.hides),
                (SECRET_MASK, true),
                "{text}"
            );
        }
    }

    #[test]
    fn ordinary_tasks_and_answers_are_kept_as_they_are() {
        for text in [
            "Turn off Wi-Fi",
            "Text mom I'm running late, be there at 7:30",
            "Order 2 large pizzas for $42.50",
            "When is my credit card bill due?",
            "Pay the $120 with my debit card",
            "Pay 20 euros with my credit card",
            "Type my IBAN into the form",
            "Pin the note about the garden",
            "Open the QR code scanner",
            "Set the key signature to G major",
            "Order the Sony WH-1000XM5 in black",
            "Text +491701234567 saying hello",
            "Order #12345: where is it?",
            "Read me chapter 12 of the code book",
            "Send \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} to Mom",
            "\u{6253}\u{5f00} Wi-Fi",
            "",
        ] {
            let task = words(text);
            assert_eq!((task.words.as_str(), task.hides), (text, false));
            assert_eq!(answer("Turn off Wi-Fi", text), text);
        }
        // Why a task ended, in the core's own sentences, and what an answer may say.
        for text in [
            "Please enter the password in Acme.",
            "Face ID or your passcode is needed in Acme.",
            "Stopped: the owner did not confirm it with Face ID or the passcode.",
            "The password was changed.",
            "Your credit card bill of $120.50 is due on 3 May.",
        ] {
            assert_eq!(answer("Order oat milk in Acme", text), text);
        }
    }

    #[test]
    fn an_answer_does_not_say_what_the_words_hide() {
        for (task, text, kept) in [
            (
                "Connect to CafeNet, the password is hunter22",
                "Connected to CafeNet with hunter22.",
                "Connected to CafeNet with [redacted secret].",
            ),
            (
                "Connect to CafeNet with the password swordfish",
                "I typed Swordfish and am connected.",
                "I typed [redacted secret] and am connected.",
            ),
            (
                "Connect to CafeNet with the password swordfish",
                "Cancelled by the owner.",
                "Cancelled by the owner.",
            ),
            (
                "Add the card 4111 1111 1111 1111 to the shop",
                "Card 4111 1111 1111 1111 was added.",
                "Card [redacted card] was added.",
            ),
            (
                "What is the Wi-Fi called?",
                "It is CafeNet. The password is swordfish.",
                SECRET_MASK,
            ),
            (
                "What is on the note?",
                "swordfish is the Wi-Fi password",
                SECRET_MASK,
            ),
            ("What is on the note?", "The door code is 47", SECRET_MASK),
        ] {
            assert_eq!(answer(task, text), kept, "{task}");
        }
    }

    #[test]
    fn what_is_kept_stays_as_it_is_when_it_is_looked_at_again() {
        for text in [
            "Connect to CafeNet, the password is hunter22",
            "Connect to CafeNet with the password hunter",
            "Add the card 4111 1111 1111 1111, then DE89 3704 0044 0532 0130 00",
            "Your code is 482913 and the key is sk-abcdefghijklmnopqrstuvwxyz123456",
            "Sign in with Tr0ub4dor&3 at the library",
            "Turn off Wi-Fi",
        ] {
            let once = kept_task(text, &[text.to_owned(), format!("Done: {text}")]);
            assert_eq!(kept_task(&once.words, &once.answers), once, "{text}");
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
