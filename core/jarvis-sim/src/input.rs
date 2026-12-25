//! What a text input does with the keys it gets: where the caret stands, which characters it
//! takes, how it writes a number its own way, and what it tells about its text.
//!
//! An input that says nothing about this (`"input"` missing) takes every character and shows
//! its text. The caret and Delete work in every input, as on iOS: a tap sets the caret at the
//! end of the word nearest to the finger, and Delete removes one whole character (an emoji
//! with its skin tone, a letter with its accent).

use jarvis_proto::{Point, Rect, Role};
use serde::{Deserialize, Serialize};

use crate::app::{Effect, ElementDef};

/// How an input writes the number typed into it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    /// A phone number: `(555) 123-4567`.
    Phone,
    /// A card number: `4242 4242 4242 4242`.
    Card,
    /// A date: `12/27/2026`.
    Date,
    /// An amount of money: `$1,200.50`.
    Amount,
    /// An amount typed in cents: `1250` is `$12.50`.
    Cents,
    /// A bank account number: `DE89 3704 0044`.
    Iban,
}

/// What an input tells about the text it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    /// The text is its value.
    #[default]
    Text,
    /// One dot for every character, although it is no secure input.
    Dots,
    /// No value at all (a hand-made input without accessibility).
    Nothing,
}

/// Where iOS turns Shift on by itself while the owner touches keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capitals {
    /// For every word (a name).
    Words,
    /// For every sentence.
    Sentences,
}

/// The manners of one text input.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct InputDef {
    /// Writes numbers its own way; characters that do not belong to one are not taken.
    pub format: Option<Format>,
    /// Takes no more characters than this (without what `format` adds).
    pub max: Option<usize>,
    /// Effects once it holds `max` characters (a code that is checked at once, a field that
    /// empties itself).
    pub on_full: Vec<Effect>,
    /// What it tells about its text.
    pub shows: Shows,
    /// Where its keyboard turns Shift on by itself.
    pub capitals: Option<Capitals>,
}

impl Format {
    /// Whether `c` belongs to the number.
    fn takes(self, c: char) -> bool {
        match self {
            Format::Amount => c.is_ascii_digit() || c == '.',
            Format::Iban => c.is_ascii_alphanumeric(),
            _ => c.is_ascii_digit(),
        }
    }

    /// `text` without what the input added.
    fn bare(self, text: &str) -> String {
        text.chars().filter(|c| self.takes(*c)).collect()
    }

    /// The number as the input writes it.
    fn write(self, bare: &str) -> String {
        if bare.is_empty() {
            return String::new();
        }
        match self {
            Format::Phone => phone(bare),
            Format::Card => in_groups(bare, &[4; 8], ' '),
            Format::Date => in_groups(bare, &[2, 2, 4], '/'),
            Format::Iban => in_groups(&bare.to_uppercase(), &[4; 9], ' '),
            Format::Amount => match bare.split_once('.') {
                Some((whole, part)) => format!("${}.{part}", thousands(whole)),
                None => format!("${}", thousands(bare)),
            },
            Format::Cents => {
                let padded = format!("{bare:0>3}");
                let (whole, part) = padded.split_at(padded.len() - 2);
                format!("${}.{part}", thousands(whole))
            }
        }
    }
}

/// `(555) 123-4567`, growing as it is typed; digits before the last ten stand in front.
fn phone(digits: &str) -> String {
    let (country, own) = digits.split_at(digits.len().saturating_sub(10));
    let own = match own.len() {
        0..=3 => own.to_owned(),
        4..=6 => format!("({}) {}", &own[..3], &own[3..]),
        _ => format!("({}) {}-{}", &own[..3], &own[3..6], &own[6..]),
    };
    if country.is_empty() {
        own
    } else {
        format!("{country} {own}")
    }
}

/// `text` with `sep` between groups of these sizes; what is longer stays in the last group.
fn in_groups(text: &str, sizes: &[usize], sep: char) -> String {
    let mut out = String::new();
    let mut sizes = sizes.iter().copied();
    let mut left = sizes.next().unwrap_or(usize::MAX);
    for c in text.chars() {
        if left == 0 {
            match sizes.next() {
                Some(n) => {
                    out.push(sep);
                    left = n;
                }
                None => left = usize::MAX,
            }
        }
        out.push(c);
        left -= 1;
    }
    out
}

/// `1200` as `1,200`.
fn thousands(digits: &str) -> String {
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return "0".to_owned();
    }
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl InputDef {
    /// `text` once `c` was typed at `caret` (counted in characters), and where the caret is
    /// then. Unchanged when the input does not take it.
    pub fn insert(&self, text: &str, caret: usize, c: char) -> (String, usize) {
        let as_is = || (text.to_owned(), caret);
        let full = |held: usize| self.max.is_some_and(|m| held >= m);
        if let Some(f) = self.format {
            // A number is always written on at its end.
            let mut bare = f.bare(text);
            if !f.takes(c) || full(bare.chars().count()) {
                return as_is();
            }
            bare.push(c);
            let out = f.write(&bare);
            let end = out.chars().count();
            return (out, end);
        }
        if full(text.chars().count()) {
            return as_is();
        }
        let mut chars: Vec<char> = text.chars().collect();
        let at = caret.min(chars.len());
        chars.insert(at, c);
        (chars.into_iter().collect(), at + 1)
    }

    /// `text` after one Delete at `caret`, and where the caret is then.
    pub fn delete(&self, text: &str, caret: usize) -> (String, usize) {
        if let Some(f) = self.format {
            let mut bare = f.bare(text);
            bare.pop();
            let out = f.write(&bare);
            let end = out.chars().count();
            return (out, end);
        }
        let mut before: Vec<char> = text.chars().take(caret).collect();
        let behind = text.chars().skip(caret);
        before.truncate(before.len() - last_character(&before));
        let from = before.len();
        (before.into_iter().chain(behind).collect(), from)
    }

    /// Whether its keyboard shows capitals once `before` stands in front of the caret.
    pub fn wants_capital(&self, before: &str) -> bool {
        let words = before.trim_end();
        match self.capitals {
            None => false,
            Some(Capitals::Words) => words.len() < before.len() || before.is_empty(),
            Some(Capitals::Sentences) => {
                words.is_empty() || (words.len() < before.len() && words.ends_with(['.', '!', '?']))
            }
        }
    }

    /// How many characters it holds, without what it added itself.
    pub fn held(&self, text: &str) -> usize {
        match self.format {
            Some(f) => f.bare(text).chars().count(),
            None => text.chars().count(),
        }
    }
}

/// The value `def`, an input of `role`, reports while it holds `text`.
pub fn reported(def: &ElementDef, role: &Role, text: &str) -> Option<String> {
    let dots = def.secure || *role == Role::SecureTextField || def.input.shows == Shows::Dots;
    if text.is_empty() || (def.input.shows == Shows::Nothing && !dots) {
        None
    } else if dots {
        Some("\u{2022}".repeat(text.chars().count()))
    } else {
        Some(text.to_owned())
    }
}

/// How many `char`s the last character of `text` consists of: what one Delete removes.
fn last_character(text: &[char]) -> usize {
    let joins = |c: char| {
        matches!(c,
            '\u{300}'..='\u{36F}' | '\u{200D}' | '\u{FE0E}' | '\u{FE0F}' | '\u{20E3}'
            | '\u{1F3FB}'..='\u{1F3FF}')
    };
    let flag = |c: char| matches!(c, '\u{1F1E6}'..='\u{1F1FF}');
    let mut n = 0;
    let mut rest = text;
    while let Some((c, before)) = rest.split_last() {
        n += 1;
        rest = before;
        // A joiner in front of it, or a mark on what stands in front of it: goes on.
        let joined = joins(*c) || before.last() == Some(&'\u{200D}');
        if !joined {
            if flag(*c) && before.iter().rev().take_while(|c| flag(**c)).count() % 2 == 1 {
                n += 1;
            }
            break;
        }
    }
    n
}

/// Average width of a character and height of a line in an input, in points (17-point text).
const CHAR_W: f64 = 8.6;
const LINE_H: f64 = 22.0;
/// Between an input's edge and its text.
const INSET: f64 = 8.0;

/// Where a tap at `p` sets the caret in `text`, shown in an input with this frame, counted in
/// characters: at the edge of a word nearest to the finger, and behind the last character
/// when the finger is below or beyond the text. Only a text view (`lines`) has several.
pub fn caret_at(text: &str, frame: Rect, lines: bool, p: Point) -> usize {
    let chars: Vec<char> = text.chars().collect();
    // Positions on a screen are small and not negative here.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let cells = |points: f64, size: f64| (points.max(0.0) / size).floor() as usize;
    let column = cells(p.x - frame.x - INSET + CHAR_W / 2.0, CHAR_W);
    let near = if lines {
        let per_line = cells(frame.width - 2.0 * INSET, CHAR_W).max(1);
        let rows = rows(&chars, per_line);
        match rows.get(cells(p.y - frame.y - INSET, LINE_H)) {
            Some(&(from, to)) => (from + column).min(to),
            None => chars.len(),
        }
    } else {
        column.min(chars.len())
    };
    let in_word = |i: usize| {
        let word = |i: usize| chars.get(i).is_some_and(|c| !c.is_whitespace());
        i > 0 && word(i - 1) && word(i)
    };
    // The nearest place that is not inside a word.
    (0..=chars.len())
        .filter(|i| !in_word(*i))
        .min_by_key(|i| i.abs_diff(near))
        .unwrap_or(chars.len())
}

/// The lines `text` is shown in: from which character to which (the line break, if any, comes
/// after it).
fn rows(text: &[char], per_line: usize) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c) in text.iter().enumerate() {
        if *c == '\n' {
            out.push((from, i));
            from = i + 1;
        } else if i - from == per_line {
            out.push((from, i));
            from = i;
        }
    }
    out.push((from, text.len()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(input: &InputDef, text: &str) -> String {
        let step = |(s, at): (String, usize), c| input.insert(&s, at, c);
        text.chars().fold((String::new(), 0), step).0
    }

    #[test]
    fn numbers_are_written_as_the_fields_of_real_apps_write_them() {
        for (format, keys, shown) in [
            (Format::Phone, "5551234567", "(555) 123-4567"),
            (Format::Phone, "55512", "(555) 12"),
            (Format::Phone, "+1 555-123-4567", "1 (555) 123-4567"),
            (Format::Card, "4242424242424242", "4242 4242 4242 4242"),
            (Format::Date, "12272026", "12/27/2026"),
            (Format::Amount, "1200.5", "$1,200.5"),
            (Format::Amount, "25", "$25"),
            (Format::Cents, "1250", "$12.50"),
            (Format::Cents, "5", "$0.05"),
            (Format::Iban, "de8937040044", "DE89 3704 0044"),
        ] {
            let input = InputDef {
                format: Some(format),
                ..InputDef::default()
            };
            assert_eq!(typed(&input, keys), shown, "{format:?} {keys}");
        }
    }

    #[test]
    fn shift_goes_on_by_itself_where_a_word_or_a_sentence_begins() {
        let on = |capitals, before: &str| {
            let input = InputDef {
                capitals,
                ..InputDef::default()
            };
            input.wants_capital(before)
        };
        let begins = |capitals| {
            ["", "Ada", "Ada ", "Hi.", "Hi. ", "at 5.3"].map(|before| on(Some(capitals), before))
        };
        assert_eq!(
            begins(Capitals::Words),
            [true, false, true, false, true, false]
        );
        assert_eq!(
            begins(Capitals::Sentences),
            [true, false, false, false, true, false]
        );
        assert!(!on(None, ""));
    }

    #[test]
    fn delete_takes_one_whole_character() {
        let input = InputDef::default();
        let all = |s: &str| input.delete(s, s.chars().count()).0;
        assert_eq!(all("ab"), "a");
        assert_eq!(all(""), "");
        // A thumb with its skin tone, a family joined of three, a flag of two letters, an
        // accent of its own.
        assert_eq!(all("ok \u{1F44D}\u{1F3FD}"), "ok ");
        assert_eq!(all("x\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), "x");
        assert_eq!(
            all("\u{1F1E9}\u{1F1EA}\u{1F1EB}\u{1F1F7}"),
            "\u{1F1E9}\u{1F1EA}"
        );
        assert_eq!(all("cafe\u{301}"), "caf");
        // In front of the caret, not at the end.
        assert_eq!(input.delete("abc", 1), ("bc".to_owned(), 0));
        // A formatted number loses its last digit, not its last sign.
        let phone = InputDef {
            format: Some(Format::Phone),
            ..InputDef::default()
        };
        assert_eq!(phone.delete("(555) 1", 7).0, "555");
    }

    #[test]
    fn a_full_input_takes_no_more() {
        let input = InputDef {
            max: Some(3),
            ..InputDef::default()
        };
        assert_eq!(typed(&input, "abcdef"), "abc");
        assert_eq!(input.held("abc"), 3);
    }

    #[test]
    fn a_tap_sets_the_caret_at_the_nearest_word_edge() {
        let line = Rect::new(0.0, 0.0, 400.0, 44.0);
        let tap = |text: &str, x: f64| caret_at(text, line, false, Point::new(x, 22.0));
        assert_eq!(tap("Hello big world", 0.0), 0);
        assert_eq!(tap("Hello big world", 390.0), 15);
        assert_eq!(tap("Hello big world", INSET + 5.2 * CHAR_W), 5);
        // Several lines: beyond the last one is the end, in the middle it is the middle.
        let note = Rect::new(0.0, 0.0, 400.0, 300.0);
        let text = "milk\nbread\nbutter";
        let at = |y: f64| caret_at(text, note, true, Point::new(390.0, y));
        assert_eq!(at(INSET + 1.0), 4);
        assert_eq!(at(INSET + LINE_H + 1.0), 10);
        assert_eq!(at(290.0), 17);
        // A long paragraph is wrapped, not cut.
        let long = "word ".repeat(30);
        assert_eq!(
            caret_at(&long, note, true, Point::new(390.0, 290.0)),
            long.chars().count()
        );
    }
}
