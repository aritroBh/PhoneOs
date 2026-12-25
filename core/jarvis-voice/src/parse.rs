//! Reading a transcript: the wake phrase, the request after it, the stop words.
//!
//! Matching works on words: runs of letters and digits after invisible characters,
//! combining marks and apostrophes are dropped and each letter is folded the way
//! `jarvis-safety` folds it (lowercase, accents and look-alikes to ASCII). So case,
//! diacritics and punctuation do not matter: "Hey, JARVIS!" and "hey jarvís" both start
//! with the wake phrase. Only the listed phrases count; a mis-hearing ("hey service",
//! "hey travis") is not Jarvis. No mis-hearing is accepted on purpose, with one exception: when
//! the wake-word engine has just heard the phrase in the same sound, the recogniser's text only
//! has to agree with it ([`parse_after_report`]).

use std::ops::Range;

use jarvis_safety::{fold_char, is_combining, is_invisible};

/// The wake phrases, as words. Bare "jarvis" counts only at the start of an utterance
/// (every phrase is matched only there).
pub const WAKE_PHRASES: &[&[&str]] = &[
    &["hey", "jarvis"],
    &["hi", "jarvis"],
    &["ok", "jarvis"],
    &["okay", "jarvis"],
    &["jarvis"],
];

/// The stop words, as words. Outside a stop context the whole request (after the wake
/// phrase is stripped) must be made of them ([`Utterance::is_stop`]); in a stop context the
/// session reads them with [`wake_then_stop`] and [`only_stop_words`]. "nevermind" is how
/// recognisers often write "never mind".
pub const STOP_PHRASES: &[&[&str]] = &[
    &["stop"],
    &["cancel"],
    &["never", "mind"],
    &["nevermind"],
    &["abort"],
];

/// The word every wake phrase contains: no line Jarvis says may contain it, in any
/// spelling that reads the same once spaces and punctuation are gone.
const WAKE_WORD: &str = "jarvis";

/// A transcript is read up to this many characters as it arrives (before anything else);
/// a longer one is marked [`Utterance::too_long`] and refused by the session ("That was too
/// long."). Keeps every step linear in this bound, whatever the recogniser (or a script)
/// delivers.
pub const MAX_TRANSCRIPT_CHARS: usize = 20_000;

/// After its whitespace runs are collapsed, a transcript is read up to this many
/// characters; a longer one is marked [`Utterance::too_long`] (refused, never cut). Far
/// above the session's request cap, so a request at that cap always fits.
pub const MAX_PARSE_CHARS: usize = 2_000;

/// A transcript, read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Utterance {
    /// It starts with a wake phrase.
    pub wake: bool,
    /// The request: the text after the wake phrase, cleaned (invisible characters removed,
    /// whitespace collapsed, leading punctuation trimmed). The whole text without one.
    pub request: String,
    /// The request's words (folded).
    pub request_words: Vec<String>,
    /// Every word of the transcript, the wake phrase included (folded).
    pub words: Vec<String>,
    /// The transcript was longer than [`MAX_TRANSCRIPT_CHARS`], or than [`MAX_PARSE_CHARS`]
    /// once its whitespace runs were collapsed: only its start was read, and the session
    /// refuses it as too long (it never acts on a cut request; the stop words still stop).
    pub too_long: bool,
}

impl Utterance {
    /// The request is made of stop words only, however often they are said ("stop", "Stop,
    /// stop!", "stop. Jarvis, stop").
    pub fn is_stop(&self) -> bool {
        only_stop_words(&self.request_words)
    }

    /// Nothing after the wake phrase.
    pub fn request_is_empty(&self) -> bool {
        self.request_words.is_empty()
    }
}

/// The number of words of the longest phrase of `phrases` that `words` starts with (0:
/// none).
fn phrase_len(words: &[String], phrases: &[&[&str]]) -> usize {
    phrases
        .iter()
        .filter(|p| p.len() <= words.len() && words.iter().zip(p.iter()).all(|(w, p)| w == p))
        .map(|p| p.len())
        .max()
        .unwrap_or(0)
}

/// The stop grammar's first form, read on words: a wake phrase immediately followed by a
/// stop phrase anywhere in `words` ("…the weather tonight. Jarvis, stop", "Jarvis, stop
/// the music"). Returns the index just past the first such stop phrase. Only where the
/// session is in a stop context (a task starts or runs); in Idle the wake phrase counts at
/// the start only.
pub fn wake_then_stop(words: &[String]) -> Option<usize> {
    (0..words.len()).find_map(|at| {
        let rest = words.get(at..)?;
        WAKE_PHRASES
            .iter()
            .filter(|p| p.len() <= rest.len() && rest.iter().zip(p.iter()).all(|(w, p)| w == p))
            .find_map(|p| {
                let after = at + p.len();
                match phrase_len(words.get(after..)?, STOP_PHRASES) {
                    0 => None,
                    n => Some(after + n),
                }
            })
    })
}

/// Words before a stop phrase that [`stop_follows`] still reads as what the recogniser made of
/// the wake phrase ("Travis, stop", "hey service stop").
const LEFT_OF_WAKE: usize = 2;

/// The stop grammar right after the wake-word engine reported the wake phrase: a stop phrase at
/// the start of `words`, after at most two others ("stop the music", "please stop"), or right
/// after the name as [`parse_after_report`] finds it.
pub fn stop_follows(words: &[String]) -> bool {
    let stops = |at: usize| {
        words
            .get(at..)
            .is_some_and(|rest| phrase_len(rest, STOP_PHRASES) > 0)
    };
    (0..=LEFT_OF_WAKE).any(stops)
        || name_after_report(words.iter().map(String::as_str)).is_some_and(|at| stops(at + 1))
}

/// `words` begin with a stop phrase.
pub(crate) fn starts_with_stop(words: &[String]) -> bool {
    phrase_len(words, STOP_PHRASES) > 0
}

/// There is a stop phrase in `words`.
pub(crate) fn holds_stop(words: &[String]) -> bool {
    (0..words.len()).any(|at| words.get(at..).is_some_and(starts_with_stop))
}

/// Where the first wake phrase in `words` stands; with `called`, the first one that is more
/// than the bare name.
pub(crate) fn first_wake_phrase(words: &[String], called: bool) -> Option<Range<usize>> {
    (0..words.len())
        .map(|at| at..at + wake_phrase_at(words, at))
        .find(|phrase| phrase.len() > usize::from(called))
}

/// The same for the last of several in a row ("Hey Jarvis, hey Jarvis").
pub(crate) fn wake_phrase_said_again(words: &[String], called: bool) -> Option<Range<usize>> {
    let mut phrase = first_wake_phrase(words, called)?;
    loop {
        let next = phrase.end..phrase.end + wake_phrase_at(words, phrase.end);
        // (A bare name after it may belong to the request: "Hey Jarvis, Jarvis Cocker".)
        if next.len() < 2 {
            return Some(phrase);
        }
        phrase = next;
    }
}

/// The number of words of the wake phrase that stands at `at` (0: none).
fn wake_phrase_at(words: &[String], at: usize) -> usize {
    words
        .get(at..)
        .map_or(0, |rest| phrase_len(rest, WAKE_PHRASES))
}

/// The last of `words` are a wake phrase.
pub(crate) fn ends_with_wake_phrase(words: &[String]) -> bool {
    WAKE_PHRASES.iter().any(|p| {
        words
            .len()
            .checked_sub(p.len())
            .and_then(|at| words.get(at..))
            .is_some_and(|last| last.iter().zip(p.iter()).all(|(w, p)| w == p))
    })
}

/// The stop grammar's second form, read on words: `words` is made only of stop phrases and
/// wake phrases, in any order and number, with at least one stop phrase ("Stop, stop!",
/// "Stop, Jarvis!", "Cancel, cancel"). Acts only where a bare stop does.
pub fn only_stop_words(words: &[String]) -> bool {
    let mut at = 0;
    let mut stops = 0usize;
    while at < words.len() {
        let rest = words.get(at..).unwrap_or(&[]);
        let stop = phrase_len(rest, STOP_PHRASES);
        let wake = phrase_len(rest, WAKE_PHRASES);
        match (stop, wake) {
            (0, 0) => return false,
            (s, w) if s >= w => {
                stops += 1;
                at += s;
            }
            (_, w) => at += w,
        }
    }
    stops > 0
}

/// One word and where it is in the text (byte offsets).
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) start: usize,
    end: usize,
}

/// Reads `text`: whether it starts with a wake phrase, and the request after it. Whitespace
/// runs are collapsed first (padding never pushes the request past the bound); a transcript
/// over either bound is read only in part and marked [`Utterance::too_long`]. A remainder
/// that is itself only wake phrases ("Hey Jarvis, hey Jarvis") is the wake phrase alone.
pub fn parse_utterance(text: &str) -> Utterance {
    let (collapsed, mut too_long) = collapse_whitespace(text);
    let text = bounded(&collapsed);
    too_long |= text.len() < collapsed.len();
    let words = words(text);
    let mut wake_len = wake_phrase_len(&words);
    if wake_len > 0 {
        // Nothing but wake phrases after the first: the wake phrase alone.
        let mut at = wake_len;
        while at < words.len() {
            match wake_phrase_len(words.get(at..).unwrap_or(&[])) {
                0 => break,
                n => at += n,
            }
        }
        if at == words.len() {
            wake_len = at;
        }
    }
    let rest_start = match wake_len.checked_sub(1) {
        Some(last) => words.get(last).map_or(0, |w| w.end),
        None => 0,
    };
    let request = clean_request(text.get(rest_start..).unwrap_or(""));
    Utterance {
        wake: wake_len > 0,
        request,
        request_words: words
            .iter()
            .skip(wake_len)
            .map(|w| w.text.clone())
            .collect(),
        words: words.into_iter().map(|w| w.text).collect(),
        too_long,
    }
}

/// Words that may come before the name in [`parse_after_report`]: "hey", and before it the end
/// of what was said until then. The shell gives the recogniser the sound from 1.6 s before the
/// report on; the phrase itself takes more than half a second of it, and
/// people say three to four words a second.
pub(crate) const BEFORE_NAME: usize = 5;

/// Letters by which a word may be off and still be what the recogniser made of the name, after
/// a report of the wake-word engine ("jervis", "javis", "darvis"). Of synthetic voices near the
/// phone a recogniser wrote the name itself in 87 % of the cases and within two letters in 94 %,
/// in 25 false reports never (`jarvis-wake/measure/README.md`).
const LETTERS_OFF: usize = 2;

/// Reads the transcript of sound in which the wake-word engine has just heard the wake phrase.
/// The name must be in it, among the first words and at most [`LETTERS_OFF`] letters off; the
/// request is what follows it. Without the name it is a transcript without the wake phrase.
pub fn parse_after_report(text: &str) -> Utterance {
    let (collapsed, _) = collapse_whitespace(text);
    let words = words(bounded(&collapsed));
    match name_after_report(words.iter().map(|w| w.text.as_str())).and_then(|at| words.get(at)) {
        Some(name) => after_name(&collapsed, name),
        None => parse_utterance(text),
    }
}

/// The wake phrase has two words, also misheard.
const PHRASE_WORDS: usize = 2;

/// Reads the transcript of an exchange that opened with a report of the wake-word engine: the
/// request is what follows the phrase, however the recogniser wrote it.
///
/// - Until there was a pause (`phrase` is empty): what follows the name, as in
///   [`parse_after_report`]. Without the name, one or two words are the phrase misheard and no
///   request yet; more are taken whole.
/// - After a pause `phrase` holds the words until then, and the request is what follows them.
///   A text that does not begin with them was started over by the recogniser and is all
///   request.
pub fn parse_reported(text: &str, phrase: &[String]) -> Utterance {
    let (collapsed, _) = collapse_whitespace(text);
    let words = words(bounded(&collapsed));
    if phrase.is_empty() {
        let heard = parse_after_report(text);
        if heard.wake || words.len() > PHRASE_WORDS {
            return heard;
        }
        return parse_utterance(WAKE_WORD);
    }
    let goes_on =
        words.len() >= phrase.len() && words.iter().zip(phrase).all(|(w, p)| w.text == *p);
    match phrase.len().checked_sub(1).and_then(|last| words.get(last)) {
        Some(last) if goes_on => after_name(&collapsed, last),
        _ => parse_utterance(text),
    }
}

/// What follows `word` in `text`, read as if the name stood before it.
fn after_name(text: &str, word: &Word) -> Utterance {
    let rest = text.get(word.end..).unwrap_or("");
    parse_utterance(&format!("{WAKE_WORD} {rest}"))
}

/// Which of the first words is the name, or the nearest to it (see [`LETTERS_OFF`]): the last
/// one called ("hey") when there is such a one, because the phrase was heard just now and what
/// was said before it is no request.
fn name_after_report<'a>(words: impl Iterator<Item = &'a str>) -> Option<usize> {
    let mut before = "";
    words
        .take(BEFORE_NAME + 1)
        .enumerate()
        .filter_map(|(at, word)| {
            let called = calls(std::mem::replace(&mut before, word));
            let off = letters_off(word);
            let order = if called { BEFORE_NAME - at } else { at };
            (off <= LETTERS_OFF).then_some(((!called, off, order), at))
        })
        .min()
        .map(|(_, at)| at)
}

/// `word` stands before the name in a wake phrase ("hey").
fn calls(word: &str) -> bool {
    WAKE_PHRASES
        .iter()
        .any(|phrase| phrase.len() > 1 && phrase.first() == Some(&word))
}

/// How many letters have to be changed, added or left out to make the name of `word`.
fn letters_off(word: &str) -> usize {
    let mut row: Vec<usize> = (0..=WAKE_WORD.len()).collect();
    for letter in word.chars() {
        let (mut diagonal, mut left) = (0, 0);
        for (column, cell) in row.iter_mut().enumerate() {
            let above = *cell;
            let name_letter = column.checked_sub(1).and_then(|c| WAKE_WORD.chars().nth(c));
            *cell = match name_letter {
                None => above + 1,
                Some(n) => (above.min(left) + 1).min(diagonal + usize::from(n != letter)),
            };
            (diagonal, left) = (above, *cell);
        }
    }
    row.last().copied().unwrap_or(usize::MAX)
}

/// The number of words of the longest wake phrase `words` starts with (0: none).
fn wake_phrase_len(words: &[Word]) -> usize {
    WAKE_PHRASES
        .iter()
        .filter(|p| starts_with(words, p))
        .map(|p| p.len())
        .max()
        .unwrap_or(0)
}

/// The first [`MAX_TRANSCRIPT_CHARS`] characters of `text` with every whitespace run made one
/// space, and whether `text` was longer than that bound.
pub(crate) fn collapse_whitespace(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len().min(4 * MAX_TRANSCRIPT_CHARS));
    let mut in_space = false;
    for (read, c) in text.chars().enumerate() {
        if read == MAX_TRANSCRIPT_CHARS {
            return (out, true);
        }
        if c.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(c);
            in_space = false;
        }
    }
    (out, false)
}

/// Whether `text` contains the wake word in any spacing or punctuation ("Jarvis",
/// "jar vis", "J.A.R.V.I.S."): every letter folded, everything else dropped.
pub fn contains_wake_word(text: &str) -> bool {
    let squashed: String = bounded(text)
        .chars()
        .filter(|c| !is_invisible(*c) && !is_combining(*c))
        .map(fold_char)
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    squashed.contains(WAKE_WORD)
}

/// The folded words of `text` (for the echo check).
pub(crate) fn word_list(text: &str) -> Vec<String> {
    words(bounded(text)).into_iter().map(|w| w.text).collect()
}

/// Whether `heard` (non-empty) appears as consecutive words inside `spoken`.
pub(crate) fn contained_in(heard: &[String], spoken: &[String]) -> bool {
    if heard.is_empty() || heard.len() > spoken.len() {
        return false;
    }
    spoken.windows(heard.len()).any(|w| w == heard)
}

/// A request as typed into a task: invisible and control characters removed, whitespace
/// collapsed to single spaces, leading punctuation and spaces trimmed.
pub(crate) fn clean_request(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        if c.is_control() || is_invisible(c) {
            continue;
        }
        if out.is_empty() && is_leading_punctuation(c) {
            continue;
        }
        out.push(c);
    }
    let trimmed = out.trim_end();
    trimmed.to_owned()
}

fn is_leading_punctuation(c: char) -> bool {
    matches!(
        c,
        ',' | '.' | ':' | ';' | '!' | '?' | '-' | '\u{2013}' | '\u{2014}' | '\u{2026}'
    )
}

fn is_apostrophe(c: char) -> bool {
    matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{02BC}' | '`')
}

/// The first [`MAX_PARSE_CHARS`] characters of `text`.
fn bounded(text: &str) -> &str {
    match text.char_indices().nth(MAX_PARSE_CHARS) {
        Some((end, _)) => text.get(..end).unwrap_or(text),
        None => text,
    }
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut start = 0usize;
    let mut end = 0usize;
    for (i, raw) in text.char_indices() {
        if is_invisible(raw) || is_combining(raw) || is_apostrophe(raw) {
            continue;
        }
        let folded = fold_char(raw);
        if folded.is_alphanumeric() {
            if cur.is_empty() {
                start = i;
            }
            cur.extend(folded.to_lowercase());
            end = i + raw.len_utf8();
        } else if !cur.is_empty() {
            out.push(Word {
                text: std::mem::take(&mut cur),
                start,
                end,
            });
        }
    }
    if !cur.is_empty() {
        out.push(Word {
            text: cur,
            start,
            end,
        });
    }
    out
}

fn starts_with(words: &[Word], phrase: &[&str]) -> bool {
    phrase.len() <= words.len() && words.iter().zip(phrase).all(|(w, p)| w.text == *p)
}
