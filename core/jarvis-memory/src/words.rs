//! Splitting a text into words without losing what a value is made of.
//!
//! A word is what stands between white space and sentence punctuation. Punctuation that only
//! opens or ends a word is dropped (`mom:`, `(now)`, `late!`, `"soon"`), and so is a hyphen
//! that joins letters (`Wi-Fi` is two words). Whatever belongs to a value stays part of the
//! word: the sign and the point of a number (`-12`, `.5`, `1,5`, `7:30`, `555-0100`) and
//! every character that is no sentence punctuation (`C++`, `C#`, `$20`, `50%`, an emoji).
//!
//! Two texts therefore have the same words only when they say the same, and a value cut out
//! at the words' places is the value as it was written.

use std::collections::BTreeSet;

use crate::intent::{EQUIVALENT_PHRASES, FILLER_PHRASES};

/// One word of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    /// Normal form: small letters, without apostrophes, spelling variants unified
    /// ([`EQUIVALENT_PHRASES`]).
    pub norm: String,
    /// Byte offset of its first character in the text.
    pub start: usize,
    /// Byte offset just past its last character.
    pub end: usize,
    /// It is part of a filler phrase ([`FILLER_PHRASES`]: "please", "can you", "the").
    pub filler: bool,
}

/// Hyphens, dashes and the minus sign.
fn is_dash(c: char) -> bool {
    matches!(
        c,
        '-' | '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE63}' | '\u{FF0D}'
    )
}

/// The apostrophe as it is typed, printed and (wrongly) quoted.
fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{02BC}')
}

fn is_currency(c: char) -> bool {
    matches!(c, '$' | '\u{A2}'..='\u{A5}' | '\u{20A0}'..='\u{20CF}')
}

/// Characters that are not drawn: zero-width ones, direction marks, variation selectors, the
/// soft hyphen and controls. They are left out of the normal form and separate nothing.
fn is_undrawn(c: char) -> bool {
    (c.is_control() && !c.is_whitespace())
        || matches!(
            c,
            '\u{AD}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
        )
}

/// Whether the character at `i` separates words there.
fn separates(chars: &[(usize, char)], i: usize) -> bool {
    let at = |k: Option<usize>| k.and_then(|k| chars.get(k)).map(|(_, c)| *c);
    let Some(c) = at(Some(i)) else {
        return true;
    };
    let prev = at(i.checked_sub(1));
    let next = at(Some(i + 1));
    let after = at(Some(i + 2));
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let digit = |c: Option<char>| c.is_some_and(char::is_numeric);
    match c {
        // Braces mark a slot in a stored key, so no word may hold one.
        '{' | '}' => true,
        c if c.is_whitespace() => true,
        c if is_apostrophe(c) => !(word(prev) && word(next)),
        // `example.com`, `0.25`, and `.5` at a number's start.
        '.' => !((word(prev) && word(next)) || (!word(prev) && digit(next))),
        // `1,200`, `1,5` and `,5`; a comma between letters separates.
        ',' => !((digit(prev) && digit(next)) || (!word(prev) && digit(next))),
        // `7:30` and `https://`.
        ':' => !((digit(prev) && digit(next)) || next == Some('/')),
        c if is_dash(c) => {
            let number = digit(next)
                || (matches!(next, Some('.' | ',')) && digit(after))
                || (next.is_some_and(is_currency) && digit(after));
            // A sign (`-12`, `-.5`, `-$5`) or a dash inside a number (`555-0100`); between
            // letters, or a letter and a digit (`covid-19`), it only joins.
            !(number && (!word(prev) || digit(prev)))
        }
        ';' | '!' | '?' | '\u{2026}' | '(' | ')' | '[' | ']' | '"' | '`' | '\u{201A}'
        | '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{AB}' | '\u{BB}' | '\u{2039}' | '\u{203A}'
        | '\u{BF}' | '\u{A1}' => true,
        _ => false,
    }
}

/// The normal form of one word, before spelling variants are unified.
fn norm(raw: &str) -> String {
    raw.chars()
        .filter(|c| !is_apostrophe(*c) && !is_undrawn(*c))
        .map(|c| if is_dash(c) { '-' } else { c })
        .flat_map(char::to_lowercase)
        .collect()
}

fn raw_words(text: &str) -> Vec<Word> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::new();
    let mut open: Option<usize> = None;
    let mut push = |start: usize, end: usize| {
        let norm = norm(text.get(start..end).unwrap_or_default());
        if !norm.is_empty() {
            out.push(Word {
                norm,
                start,
                end,
                filler: false,
            });
        }
    };
    for (i, (at, _)) in chars.iter().enumerate() {
        if separates(&chars, i) {
            if let Some(start) = open.take() {
                push(start, *at);
            }
        } else if open.is_none() {
            open = Some(*at);
        }
    }
    if let Some(start) = open {
        push(start, text.len());
    }
    out
}

/// Whether `phrase` stands at word `i`.
fn phrase_at(words: &[Word], i: usize, phrase: &[&str]) -> bool {
    !phrase.is_empty()
        && words
            .get(i..i + phrase.len())
            .is_some_and(|w| w.iter().zip(phrase.iter()).all(|(a, b)| a.norm == *b))
}

/// The place of the last word of `phrase` when it starts at word `i`. Filler words between
/// its words are stepped over ("turn, please, off"): a key drops them, so a phrase seen only
/// without them would be seen the next time the key is read from disk.
fn phrase_over_fillers(words: &[Word], i: usize, phrase: &[&str]) -> Option<usize> {
    let mut last = None;
    let mut rest = words.iter().enumerate().skip(i).filter(|(_, w)| !w.filler);
    for part in phrase {
        let (at, w) = rest.next()?;
        if w.norm != *part {
            return None;
        }
        last = Some(at);
    }
    last
}

/// Replaces spelling variants by the one word they are keyed as; the longest phrase wins.
/// The words carry their filler flags already.
fn merge_equivalents(words: Vec<Word>) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut i = 0usize;
    while let Some(w) = words.get(i) {
        let best = EQUIVALENT_PHRASES
            .iter()
            .filter(|_| !w.filler)
            .filter_map(|(phrase, canon)| {
                Some((
                    phrase.len(),
                    phrase_over_fillers(&words, i, phrase)?,
                    *canon,
                ))
            })
            .max_by_key(|(len, _, _)| *len);
        match best {
            Some((_, last, canon)) => {
                out.push(Word {
                    norm: canon.to_owned(),
                    start: w.start,
                    end: words.get(last).map_or(w.end, |l| l.end),
                    filler: false,
                });
                i = last + 1;
            }
            None => {
                out.push(w.clone());
                i += 1;
            }
        }
    }
    out
}

/// Flags the words of filler phrases; the longest phrase wins.
fn mark_fillers(words: &mut [Word]) {
    let mut i = 0usize;
    while i < words.len() {
        let matched = FILLER_PHRASES
            .iter()
            .filter(|phrase| phrase_at(words, i, phrase))
            .map(|phrase| phrase.len())
            .max()
            .unwrap_or(0);
        for w in words.iter_mut().skip(i).take(matched) {
            w.filler = true;
        }
        i += matched.max(1);
    }
}

/// The words of `text`, in order (see the module docs).
pub fn words(text: &str) -> Vec<Word> {
    let mut out = raw_words(text);
    mark_fillers(&mut out);
    merge_equivalents(out)
}

/// The normal forms of the words of `text`, fillers included.
pub fn tokens(text: &str) -> Vec<String> {
    words(text).into_iter().map(|w| w.norm).collect()
}

/// Letters a word has at least before an "s" at its end is taken for a possessive or a
/// plural ("Mom's", but not "is").
const MIN_STEM: usize = 3;

/// Whether `all` holds `word`, with or without an "s" at its end: "Sam's chat" is the chat
/// called Sam, a note is found on the page called Notes. Only for looking whether something
/// was mentioned; what two texts say is never the same because of it.
pub(crate) fn mentions(all: &BTreeSet<String>, word: &str) -> bool {
    let long = |w: &str| w.chars().filter(|c| c.is_alphabetic()).count() >= MIN_STEM;
    all.contains(word)
        || word
            .strip_suffix('s')
            .is_some_and(|stem| long(stem) && all.contains(stem))
        || (long(word) && all.contains(&format!("{word}s")))
}

/// Whether `part` occurs in `all` as it stands (no word between, none missing).
pub(crate) fn holds(all: &[String], part: &[String]) -> bool {
    !part.is_empty() && all.windows(part.len()).any(|w| w == part)
}

/// The numbers in a word, each with its sign and its point and without leading zeros:
/// `07:00` is `7` and `0`, `-20°c` is `-20`, `$42.10` is `42.10`.
pub(crate) fn numbers(word: &str) -> Vec<String> {
    let chars: Vec<char> = word.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    let digit = |k: usize| chars.get(k).is_some_and(|c| c.is_numeric());
    while i < chars.len() {
        if !digit(i) {
            i += 1;
            continue;
        }
        let mut number = String::new();
        // `.5` is 0.5; a sign counts only where a number starts (`555-0100` holds none).
        let point =
            i > 0 && matches!(chars.get(i - 1), Some('.' | ',')) && (i < 2 || !digit(i - 2));
        let sign_at = i.checked_sub(if point { 2 } else { 1 });
        let signed = sign_at.is_some_and(|k| {
            chars.get(k) == Some(&'-')
                && (k == 0 || !chars.get(k - 1).is_some_and(|c| c.is_alphanumeric()))
        });
        if signed {
            number.push('-');
        }
        if point {
            number.push_str("0.");
        }
        let start = i;
        while digit(i) || (matches!(chars.get(i), Some('.' | ',')) && digit(i + 1)) {
            i += 1;
        }
        let mut body: String = chars.get(start..i).unwrap_or_default().iter().collect();
        if !point {
            while body.len() > 1
                && body.starts_with('0')
                && body.chars().nth(1).is_some_and(char::is_numeric)
            {
                body.remove(0);
            }
        }
        number.push_str(&body);
        out.push(number);
    }
    out
}

/// Whether `word` names a number.
pub(crate) fn has_number(word: &str) -> bool {
    word.chars().any(char::is_numeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn norms(text: &str) -> Vec<String> {
        tokens(text)
    }

    #[test]
    fn what_belongs_to_a_value_stays_and_punctuation_goes() {
        for (text, want) in [
            ("Log .5 kg", vec!["log", ".5", "kg"]),
            ("Log -12 kg", vec!["log", "-12", "kg"]),
            ("Log \u{2212}12 kg", vec!["log", "-12", "kg"]),
            ("Log -.5 kg.", vec!["log", "-.5", "kg"]),
            ("to -20C, now", vec!["to", "-20c", "now"]),
            (
                "Open C++, C# and F#.",
                vec!["open", "c++", "c#", "and", "f#"],
            ),
            (
                "call +49 170 123-4567",
                vec!["call", "+49", "170", "123-4567"],
            ),
            ("at 7:30, or 07:30?", vec!["at", "7:30", "or", "07:30"]),
            ("pay $20 (50%)", vec!["pay", "$20", "50%"]),
            ("Wi-Fi e-mail log-in", vec!["wifi", "email", "login"]),
            ("covid-19 test", vec!["covid", "19", "test"]),
            ("mom's o'clock 'quoted'", vec!["moms", "oclock", "quoted"]),
            (
                "Caf\u{e9} \u{2014} r\u{e9}servation",
                vec!["caf\u{e9}", "r\u{e9}servation"],
            ),
            (
                "see https://example.com/a.",
                vec!["see", "https://example.com/a"],
            ),
            ("a{2}b", vec!["a", "2", "b"]),
            (
                "I love you \u{2764}\u{FE0F}!",
                vec!["i", "love", "you", "\u{2764}"],
            ),
            ("salt & pepper", vec!["salt", "&", "pepper"]),
            ("- - ...", vec![]),
        ] {
            assert_eq!(norms(text), want, "{text}");
        }
    }

    #[test]
    fn a_words_place_is_the_value_as_written() {
        let text = "Text +491701234567 saying -5\u{b0}, \"ok?\"";
        let cut: Vec<&str> = words(text).iter().map(|w| &text[w.start..w.end]).collect();
        assert_eq!(
            cut,
            vec!["Text", "+491701234567", "saying", "-5\u{b0}", "ok"]
        );
    }

    #[test]
    fn numbers_are_read_with_their_sign_and_point() {
        for (word, want) in [
            ("07:00", vec!["7", "0"]),
            ("7", vec!["7"]),
            ("-20\u{b0}c", vec!["-20"]),
            ("-.5", vec!["-0.5"]),
            (".5", vec!["0.5"]),
            ("0.25", vec!["0.25"]),
            ("$42.10", vec!["42.10"]),
            ("555-0100", vec!["555", "100"]),
            ("1,5", vec!["1,5"]),
            ("c++", vec![]),
        ] {
            assert_eq!(numbers(word), want, "{word}");
        }
    }
}
