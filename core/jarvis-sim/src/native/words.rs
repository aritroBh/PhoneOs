//! How the app's tools write what they found, and compare what they were given with it
//! (`PlainText` and `ResultList` in the shell).

/// Entries one answer lists at most, and characters they may take.
const MAX_ENTRIES: usize = 10;
const MAX_CHARS: usize = 700;

/// `text` as one line of an answer: its double quotes plain, runs of spaces made one, and at
/// most `max` characters, a cut shown as `…`.
pub(super) fn line(text: &str, max: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let plain: String = words
        .join(" ")
        .chars()
        .map(|c| match c {
            '"' | '\u{201c}' | '\u{201d}' | '\u{201e}' | '\u{201f}' => '\'',
            _ => c,
        })
        .collect();
    if plain.chars().count() <= max {
        return plain;
    }
    let start: String = plain.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", start.trim())
}

/// `text` as names are compared: without case, quotes and brackets.
pub(super) fn key(text: &str) -> String {
    let drawn = |c: &char| {
        !matches!(
            c,
            '\'' | '`' | '<' | '>' | '(' | ')' | '[' | ']' | '{' | '}' | '\u{2018}'
                ..='\u{201f}' | '\u{ab}' | '\u{bb}'
        )
    };
    let mut out = String::new();
    for c in line(text, 1_000).chars().filter(drawn) {
        let c = if matches!(c, '\u{2010}'..='\u{2015}') {
            '-'
        } else {
            jarvis_safety::fold_char(c)
        };
        if !(matches!(c, ' ' | '-') && out.ends_with(c)) {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

/// Whether `given` names `title`: the same, or a start of it cut with `…`.
pub(super) fn names(given: &str, title: &str) -> bool {
    let (given, title) = (key(given), key(title));
    match given.strip_suffix('\u{2026}') {
        Some(start) if !start.is_empty() => title.starts_with(start),
        _ => !given.is_empty() && given == title,
    }
}

/// Whether every word of `given` is in one of `texts` (a search).
pub(super) fn matches(given: &str, texts: &[&str]) -> bool {
    let (given, all) = (key(given), key(&texts.join(" ")));
    !given.is_empty() && given.split(' ').all(|word| all.contains(word))
}

/// `“title”`, as an answer quotes it.
pub(super) fn quoted(text: &str) -> String {
    format!("\u{201c}{}\u{201d}", line(text, 60))
}

/// The first entries that fit into an answer, joined, and how many they are.
pub(super) fn fitting(entries: &[String]) -> (String, usize) {
    let mut kept: Vec<&str> = Vec::new();
    let mut length = 0;
    for entry in entries.iter().take(MAX_ENTRIES) {
        length += entry.chars().count() + 2;
        if !kept.is_empty() && length > MAX_CHARS {
            break;
        }
        kept.push(entry);
    }
    (kept.join("; "), kept.len())
}

/// `3 events on Fri 2026-03-13: …`; with `, the first 7` when not all are listed.
pub(super) fn sentence(one: &str, many: &str, about: &str, entries: &[String]) -> String {
    let (text, listed) = fitting(entries);
    let what = if entries.len() == 1 {
        format!("1 {one}")
    } else {
        format!("{} {many}", entries.len())
    };
    let cut = if listed < entries.len() {
        format!(", the first {listed}")
    } else {
        String::new()
    };
    format!("{what}{about}{cut}: {text}.")
}

/// The one of `names` that is called `given`, or a refusal that says which there are.
pub(super) fn one_of(names: &[String], given: &str, what: &str) -> Result<String, String> {
    let exact = names.iter().find(|n| *n == given);
    let same = || names.iter().find(|n| key(n) == key(given));
    if let Some(name) = exact.or_else(same) {
        return Ok(name.clone());
    }
    let all: Vec<String> = names.iter().map(|n| quoted(n)).collect();
    let given = quoted(given);
    Err(super::invalid(format!(
        "there is no {what} {given}; the {what}s are {}",
        fitting(&all).0
    )))
}
