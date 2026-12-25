//! Intent keys: a deterministic normal form of a task text, plus slot extraction for text the
//! user dictated that is later typed (`"text mom running late"` -> `"text mom {1}"`).
//!
//! The words are split by [`crate::words`]: nothing that belongs to a value is lost, so
//! `-20` and `20`, `.5` and `5`, `C++` and `C#` give different keys, and a slot's value is
//! what the owner wrote.

use crate::flow::Bindings;
use crate::words::{tokens, words, Word};

/// Maximum number of slots in one flow's intent key.
pub const MAX_SLOTS: usize = 8;

/// Filler phrases dropped from intent keys, as lowercase word sequences; at each position
/// the longest matching phrase wins. Public (read-only) so other crates that tokenise task
/// text, such as the skill matcher, drop exactly the same words as [`intent_key`].
pub const FILLER_PHRASES: &[&[&str]] = &[
    &["i", "want", "you", "to"],
    &["i", "need", "you", "to"],
    &["go", "ahead", "and"],
    &["hey", "jarvis"],
    &["okay", "jarvis"],
    &["ok", "jarvis"],
    &["hi", "jarvis"],
    &["can", "you"],
    &["could", "you"],
    &["would", "you"],
    &["will", "you"],
    &["for", "me"],
    &["please"],
    &["kindly"],
    &["the"],
    &["a"],
    &["an"],
    &["my"],
];

/// Spelling variants of the same word or phrase, as lowercase word sequences (hyphens and
/// spaces are both separators, so `Wi-Fi` arrives as `wi fi`), and the one word they are
/// keyed as. Longest match wins. Deliberately small and explicit.
pub const EQUIVALENT_PHRASES: &[(&[&str], &str)] = &[
    (&["wi", "fi"], "wifi"),
    (&["e", "mail"], "email"),
    (&["e", "mails"], "emails"),
    (&["log", "in"], "login"),
    (&["log", "out"], "logout"),
    (&["sign", "in"], "signin"),
    (&["sign", "out"], "signout"),
    (&["sign", "up"], "signup"),
    (&["turn", "off"], "disable"),
    (&["switch", "off"], "disable"),
    (&["turn", "on"], "enable"),
    (&["switch", "on"], "enable"),
];

/// The length and canonical word of the longest [`EQUIVALENT_PHRASES`] entry starting at
/// `norms[i]`.
fn equivalent_at<S: AsRef<str>>(norms: &[S], i: usize) -> Option<(usize, &'static str)> {
    EQUIVALENT_PHRASES
        .iter()
        .filter(|(phrase, _)| {
            norms
                .get(i..i + phrase.len())
                .is_some_and(|w| w.iter().zip(phrase.iter()).all(|(a, b)| a.as_ref() == *b))
        })
        .map(|(phrase, canon)| (phrase.len(), *canon))
        .max_by_key(|(len, _)| *len)
}

/// Re-applies [`EQUIVALENT_PHRASES`] to a stored intent key (space-separated words and
/// `{n}` slots), so keys stored before an entry existed still match new task texts.
pub fn renormalize_key(key: &str) -> String {
    let toks: Vec<&str> = key.split(' ').filter(|t| !t.is_empty()).collect();
    let mut out: Vec<&str> = Vec::with_capacity(toks.len());
    let mut i = 0usize;
    while let Some(t) = toks.get(i) {
        match equivalent_at(&toks, i) {
            Some((len, canon)) => {
                out.push(canon);
                i += len;
            }
            None => {
                out.push(t);
                i += 1;
            }
        }
    }
    out.join(" ")
}

/// The fixed words of a piece of a request, in order, without the fillers.
fn kept(words: &[Word]) -> impl Iterator<Item = &str> {
    words.iter().filter(|w| !w.filler).map(|w| w.norm.as_str())
}

/// Normalises a task text: small letters, sentence punctuation dropped, spelling variants
/// unified ([`EQUIVALENT_PHRASES`]: `Wi-Fi`/`wifi`/`wi fi`, `turn off`/`switch off`/
/// `disable`...), filler words dropped, single spaces. Signs, points inside numbers and
/// symbols stay (see [`crate::words`]). Braces are punctuation, so the result never contains
/// a slot placeholder.
pub fn intent_key(task_text: &str) -> String {
    kept(&words(task_text)).collect::<Vec<_>>().join(" ")
}

/// Intent key of `task_text` with the given `(start, end, slot)` byte spans replaced by `{slot}`.
///
/// Returns `None` when a span is out of range, does not start and end with a word, or spans
/// overlap.
pub fn slotted_key(task_text: &str, spans: &[(usize, usize, u32)]) -> Option<String> {
    let mut sorted: Vec<(usize, usize, u32)> = spans.to_vec();
    sorted.sort();
    let ws = words(task_text);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0usize;
    for (start, end, slot) in sorted {
        while let Some(w) = ws.get(i).filter(|w| w.end <= start) {
            if !w.filler {
                out.push(w.norm.clone());
            }
            i += 1;
        }
        // The value is made of whole words: `20` inside `-20` or `20C` is not one.
        if ws.get(i)?.start != start {
            return None;
        }
        let from = i;
        while ws.get(i).is_some_and(|w| w.end <= end) {
            i += 1;
        }
        if i == from || ws.get(i).is_some_and(|w| w.start < end) {
            return None;
        }
        out.push(format!("{{{slot}}}"));
    }
    out.extend(
        ws.get(i..)?
            .iter()
            .filter(|w| !w.filler)
            .map(|w| w.norm.clone()),
    );
    Some(out.join(" "))
}

/// Finds the one place where the words of `needle` stand in `task_text`, one behind the
/// other: capitals, sentence punctuation and spelling variants aside ("Running late." is
/// "running late"), signs, points and symbols not (`5` is not in `-5` or `7:35`).
///
/// Returns `None` when `needle` is shorter than two characters (one digit is enough), is not
/// already trimmed, or its words occur nowhere or several times.
pub fn find_span(task_text: &str, needle: &str) -> Option<(usize, usize)> {
    let short = needle.chars().count() < 2 && !needle.chars().all(char::is_numeric);
    if needle.is_empty() || needle != needle.trim() || short {
        return None;
    }
    let part = tokens(needle);
    let all = words(task_text);
    if part.is_empty() {
        return None;
    }
    let mut places = all
        .windows(part.len())
        .filter(|w| w.iter().zip(&part).all(|(a, b)| a.norm == *b));
    let place = places.next()?;
    if places.next().is_some() {
        return None;
    }
    Some((place.first()?.start, place.last()?.end))
}

enum Part {
    Lit(String),
    Slot(u32),
}

fn parse_template(key: &str) -> Vec<Part> {
    key.split(' ')
        .filter(|t| !t.is_empty())
        .map(|t| {
            t.strip_prefix('{')
                .and_then(|r| r.strip_suffix('}'))
                .and_then(|n| n.parse::<u32>().ok())
                .map_or_else(|| Part::Lit(t.to_owned()), Part::Slot)
        })
        .collect()
}

/// True when the key contains at least one `{n}` placeholder.
pub fn is_slotted(key: &str) -> bool {
    parse_template(key)
        .iter()
        .any(|p| matches!(p, Part::Slot(_)))
}

/// The words of a key without the marks of its slots: `{1}` stands for a value and is no
/// number anybody wrote.
pub(crate) fn words_of_key(key: &str) -> String {
    let words = parse_template(key).into_iter().filter_map(|p| match p {
        Part::Lit(word) => Some(word),
        Part::Slot(_) => None,
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Whether the key `a` holds the literal words of the key `b`, in their order, and more of its
/// own: "text anna weber {1}" and "text anna {1}".
pub(crate) fn says_more(a: &str, b: &str) -> bool {
    let words = |key: &str| -> Vec<String> {
        parse_template(key)
            .into_iter()
            .filter_map(|p| match p {
                Part::Lit(word) => Some(word),
                Part::Slot(_) => None,
            })
            .collect()
    };
    let (a, b) = (words(a), words(b));
    let mut rest = a.iter();
    a.len() > b.len() && b.iter().all(|w| rest.any(|x| x == w))
}

/// Number of literal (non-slot) tokens in a slotted key.
pub fn literal_count(key: &str) -> usize {
    parse_template(key)
        .iter()
        .filter(|p| matches!(p, Part::Lit(_)))
        .count()
}

/// The value whose words stand at `words` in `text`, with what is written onto them: a
/// question or exclamation mark ("are you home?", "happy birthday!"), brackets and marks
/// around some of them ("(see you)", "*very* late"). Quotes and sentence punctuation at its
/// edges are not part of it, nor is a bracket whose partner is outside, nor what joins it to
/// the word before or after (which end and start at `before` and `after`).
fn as_written(
    text: &str,
    before: Option<usize>,
    words: std::ops::Range<usize>,
    after: Option<usize>,
) -> Option<&str> {
    let sets_off = |c: char| {
        matches!(
            c,
            '.' | ','
                | ';'
                | ':'
                | '\u{2026}'
                | '"'
                | '\''
                | '\u{2018}'
                | '\u{2019}'
                | '\u{201c}'
                | '\u{201d}'
                | '\u{201e}'
                | '\u{ab}'
                | '\u{bb}'
        )
    };
    let gap = text.get(before.unwrap_or(0)..words.start)?;
    let front = match gap.rfind(char::is_whitespace) {
        Some(space) => gap.get(space..)?.trim_start(),
        None if before.is_none() => gap,
        None => "",
    }
    .trim_start_matches(sets_off);
    let gap = text.get(words.end..after.unwrap_or(text.len()))?;
    let back = match gap.find(char::is_whitespace) {
        Some(space) => gap.get(..space)?,
        None if after.is_none() => gap,
        None => "",
    }
    .trim_end_matches(sets_off);
    let mut value = text.get(words.start - front.len()..words.end + back.len())?;
    for (open, close) in [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>')] {
        let count = |c: char| value.matches(c).count();
        if count(open) > count(close) {
            value = value.trim_start_matches(open);
        } else if count(close) > count(open) {
            value = value.trim_end_matches(close);
        }
    }
    Some(value.trim())
}

/// Matches `task_text` against a slotted intent key and returns the slot values.
///
/// Literals must appear in order (filler words may be interspersed). A slot swallows words up
/// to the next literal, which must occur exactly once after the slot starts; a trailing slot
/// swallows the rest. Values are the task's own words as written ([`as_written`]).
/// Returns `None` for non-slotted keys, adjacent or repeated slots, any mismatch, and any
/// ambiguity.
pub fn match_slotted(key: &str, task_text: &str) -> Option<Bindings> {
    let template = parse_template(key);
    if !template.iter().any(|p| matches!(p, Part::Slot(_))) {
        return None;
    }
    let ws = words(task_text);
    let filler = |i: usize| ws.get(i).is_some_and(|w| w.filler);
    let n = ws.len();
    let mut out = Bindings::new();
    let mut i = 0usize;
    for (t, part) in template.iter().enumerate() {
        match part {
            Part::Lit(l) => {
                while filler(i) {
                    i += 1;
                }
                if ws.get(i)?.norm != *l {
                    return None;
                }
                i += 1;
            }
            Part::Slot(id) => {
                let first = ws.get(i)?;
                let last_idx = match template.get(t + 1) {
                    None => n.checked_sub(1)?,
                    Some(Part::Slot(_)) => return None,
                    Some(Part::Lit(next)) => {
                        let hits: Vec<usize> = ws
                            .iter()
                            .enumerate()
                            .skip(i + 1)
                            .filter(|(_, w)| !w.filler && w.norm == *next)
                            .map(|(j, _)| j)
                            .collect();
                        match hits.as_slice() {
                            [j] => j.checked_sub(1)?,
                            _ => return None,
                        }
                    }
                };
                let before = i.checked_sub(1).and_then(|b| ws.get(b)).map(|w| w.end);
                let after = ws.get(last_idx + 1).map(|w| w.start);
                let words = first.start..ws.get(last_idx)?.end;
                let value = as_written(task_text, before, words, after)?;
                if out.insert(*id, value.to_owned()).is_some() {
                    return None;
                }
                i = last_idx + 1;
            }
        }
    }
    (i..n).all(filler).then_some(out)
}
