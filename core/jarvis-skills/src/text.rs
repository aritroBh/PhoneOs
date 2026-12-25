//! Tokenising owner text the way `jarvis_memory::intent_key` does, keeping byte spans so
//! slot values can be cut from the original text.
//!
//! The pipeline mirrors `intent_key` step by step: words are runs of alphanumerics (an
//! apostrophe stays inside a word but vanishes from its normal form), normal forms are
//! lowercased alphanumerics, filler phrases from [`jarvis_memory::FILLER_PHRASES`] are
//! flagged (longest first), and spelling variants merge through
//! [`jarvis_memory::EQUIVALENT_PHRASES`] (longest first; filler words inside a phrase do not
//! keep it apart). Joining the normal forms of the non-filler words gives exactly
//! `intent_key(text)` (tested).
//!
//! Every step is linear in the text length (the tables are small and fixed).

use jarvis_memory::{EQUIVALENT_PHRASES, FILLER_PHRASES};

/// One word of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Word {
    /// Normal form (lowercase alphanumerics, spelling variants unified).
    pub norm: String,
    /// Byte offset of the first character in the original text.
    pub start: usize,
    /// Byte offset just past the last character.
    pub end: usize,
    /// Part of a filler phrase ("please", "can you", "the").
    pub filler: bool,
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '\'' || c == '\u{2019}'
}

fn raw_words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut current: Option<(usize, usize)> = None;
    for (i, c) in text.char_indices() {
        if is_word_char(c) {
            let end = i + c.len_utf8();
            current = Some(match current {
                Some((s, _)) => (s, end),
                None => (i, end),
            });
        } else if let Some((s, e)) = current.take() {
            push_word(&mut out, text, s, e);
        }
    }
    if let Some((s, e)) = current {
        push_word(&mut out, text, s, e);
    }
    out
}

fn push_word(out: &mut Vec<Word>, text: &str, start: usize, end: usize) {
    let Some(raw) = text.get(start..end) else {
        return;
    };
    let norm: String = raw
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect();
    if !norm.is_empty() {
        out.push(Word {
            norm,
            start,
            end,
            filler: false,
        });
    }
}

/// Whether the phrase matches the words starting at `i`.
fn phrase_at(words: &[Word], i: usize, phrase: &[&str]) -> bool {
    words
        .get(i..i + phrase.len())
        .is_some_and(|w| w.iter().zip(phrase.iter()).all(|(a, b)| a.norm == *b))
}

/// The end of `phrase` when it starts at word `i`, filler words between its words skipped:
/// the place of its last word.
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

/// Merges the spelling variants. `words` carry their filler flags already.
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

fn mark_fillers(words: &mut [Word]) {
    let mut i = 0usize;
    while i < words.len() {
        let matched = FILLER_PHRASES
            .iter()
            .filter(|phrase| !phrase.is_empty() && phrase_at(words, i, phrase))
            .map(|phrase| phrase.len())
            .max()
            .unwrap_or(0);
        if matched == 0 {
            i += 1;
        } else {
            for w in words.iter_mut().skip(i).take(matched) {
                w.filler = true;
            }
            i += matched;
        }
    }
}

/// The words of `text` with spans, normal forms and filler flags.
pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut ws = raw_words(text);
    mark_fillers(&mut ws);
    merge_equivalents(ws)
}

/// What a phrase says: its words without filler, and the signs that make another phrase of it
/// (`volume +`, `-20`, `C++`, `5%`). `intent_key` has the words only, so "volume +" and
/// "volume -" have one key.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Said {
    /// Words in normal form and signs, in the order of the text.
    pub tokens: Vec<String>,
    /// Emoji and the like, in the order of the text.
    pictures: String,
}

impl Said {
    /// Whether both texts say the same.
    pub fn same(&self, other: &Said) -> bool {
        self.tokens == other.tokens && self.same_pictures(other)
    }

    /// Whether both have the same signs at the same words. The words themselves were compared
    /// in another way ("switch off" where the trigger has `turn {state}`).
    pub fn same_signs(&self, other: &Said) -> bool {
        let word = |t: &String| t.contains(char::is_alphanumeric);
        self.tokens.len() == other.tokens.len()
            && self
                .tokens
                .iter()
                .zip(&other.tokens)
                .all(|(a, b)| a == b || (word(a) && word(b)))
            && self.same_pictures(other)
    }

    /// Different pictures say different things; where one side has none they are decoration
    /// ("good night" with a moon is said without it).
    fn same_pictures(&self, other: &Said) -> bool {
        self.pictures == other.pictures || self.pictures.is_empty() || other.pictures.is_empty()
    }
}

/// Words that say a sign, in normal form: speech has no other way to say one.
const SAID_SIGNS: &[(&str, &str)] = &[
    ("plus", "+"),
    ("minus", "-"),
    ("percent", "%"),
    ("and", "&"),
];

/// Reads what `text` says; see [`Said`].
pub(crate) fn said(text: &str) -> Said {
    said_within(text, false, None)
}

/// [`said`] for a part of a text: `after_word` when a word stands directly before it, `next`
/// the first character of the word behind it.
pub(crate) fn said_within(text: &str, after_word: bool, next: Option<char>) -> Said {
    let mut out = Said::default();
    let ws = words(text);
    let real = |w: &&Word| !w.filler;
    let mut from = 0usize;
    for (i, w) in ws.iter().enumerate() {
        // Filler says nothing: "volume - please" ends with the sign.
        let first = ws
            .iter()
            .skip(i)
            .find(real)
            .and_then(|w| text.get(w.start..)?.chars().next())
            .or(next);
        let gap = text.get(from..w.start).unwrap_or("");
        push_signs(&mut out, gap, after_word || i > 0, first);
        if real(&w) {
            let sign = SAID_SIGNS.iter().find(|(word, _)| *word == w.norm);
            out.tokens
                .push(sign.map_or_else(|| w.norm.clone(), |(_, sign)| (*sign).to_owned()));
        }
        from = w.end;
    }
    let gap = text.get(from..).unwrap_or("");
    push_signs(&mut out, gap, after_word || !ws.is_empty(), next);
    out
}

/// Adds the signs of `gap`, the text between two words or at an edge. `after_word`: a word
/// stands directly before it. `next`: the first character of the next word that says something.
fn push_signs(out: &mut Said, gap: &str, after_word: bool, next: Option<char>) {
    for (i, c) in gap.char_indices() {
        // Written onto the word before, and onto the word behind.
        let (follows, leads) = (after_word && i == 0, i + c.len_utf8() == gap.len());
        let before_number = next.is_some_and(char::is_numeric);
        let c = plain(c);
        if is_dash(c) {
            // A minus before a number or at the end; between two words a dash only separates.
            if next.is_none() || before_number && !follows {
                out.tokens.push("-".to_owned());
            }
        } else if is_sign(c) || matches!(c, '.' | ',') && before_number && leads && !follows {
            // (A point is a sign only in ".5".)
            out.tokens.push(c.to_string());
        } else if !is_separator(c) {
            out.pictures.push(c);
        }
    }
}

/// The full-width signs of Japanese and Chinese keyboards, as the ones they stand for.
fn plain(c: char) -> char {
    match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0).unwrap_or(c),
        '\u{ffe0}' => '\u{a2}',
        '\u{ffe1}' => '\u{a3}',
        '\u{ffe5}' => '\u{a5}',
        '\u{ffe6}' => '\u{20a9}',
        '\u{266f}' => '#',
        _ => c,
    }
}

/// Hyphens, the en and the em dash and the minus sign: written for one another.
pub(crate) fn is_dash(c: char) -> bool {
    matches!(plain(c), '-' | '\u{2010}'..='\u{2014}' | '\u{2212}')
}

/// Symbols that change what a phrase means, dashes apart.
pub(crate) fn is_sign(c: char) -> bool {
    matches!(
        plain(c),
        '+' | '%' | '#' | '@' | '&' | '*' | '=' | '<' | '>' | '^' | '~' | '$'
        // Cents, pounds, yen and the generic sign; section, degree, plus-minus, times, divided.
        | '\u{a2}'..='\u{a5}' | '\u{a7}' | '\u{b0}' | '\u{b1}' | '\u{d7}' | '\u{f7}'
        // Per mille, currency signs, arrows and mathematical operators (the minus is a dash).
        | '\u{2030}' | '\u{2031}' | '\u{20a0}'..='\u{20cf}' | '\u{2190}'..='\u{21ff}'
        | '\u{2200}'..='\u{2211}' | '\u{2213}'..='\u{22ff}'
    )
}

/// What only stands between words: spaces, punctuation, quotes, brackets, and characters that
/// show nothing (the variation selector behind an emoji).
fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || c.is_ascii()
        || is_invisible(c)
        || matches!(
            c,
            // Inverted ! and ?, guillemets, the middle dot, (c), (r).
            '\u{a1}' | '\u{bf}' | '\u{ab}' | '\u{bb}' | '\u{b7}' | '\u{a9}' | '\u{ae}'
            // General and CJK punctuation, and the half-width Japanese marks.
            | '\u{2010}'..='\u{205e}' | '\u{3000}'..='\u{303f}' | '\u{ff5f}'..='\u{ff65}'
        )
}

/// The normal forms of the non-filler words of `text` (what `intent_key` joins).
#[cfg(test)]
pub(crate) fn key_tokens(text: &str) -> Vec<String> {
    words(text)
        .into_iter()
        .filter(|w| !w.filler)
        .map(|w| w.norm)
        .collect()
}

/// `text` cut to at most `max_chars` characters (on a character boundary).
pub(crate) fn truncate_chars(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((i, _)) => text.get(..i).unwrap_or(text),
        None => text,
    }
}

/// Whether `text` is longer than `max_chars` characters, without counting past the limit.
pub(crate) fn longer_than(text: &str, max_chars: usize) -> bool {
    // A char is at most 4 bytes, so a short byte length settles it without iterating.
    if text.len() <= max_chars {
        return false;
    }
    text.chars().nth(max_chars).is_some()
}

/// Characters that render as nothing or reorder text: zero-width and joiner characters,
/// bidi embeddings, overrides and isolates, the soft hyphen, word joiners and invisible
/// operators, variation selectors, tag characters, Hangul fillers and the BOM. In owner-
/// facing names, triggers and ids they let two different strings look identical. Review
/// pass 35: every character of Unicode general category Cf (15.1) is among them (the
/// prepended concatenation marks and the Egyptian format controls were missing); the
/// table the test walks is `jarvis_remote::text::FORMAT_RANGES`, copied (no dependency).
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{0600}'..='\u{0605}'
            | '\u{061C}'
            | '\u{06DD}'
            | '\u{070F}'
            | '\u{0890}'..='\u{0891}'
            | '\u{08E2}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{110BD}'
            | '\u{110CD}'
            | '\u{13430}'..='\u{1343F}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E007F}'
            | '\u{E0100}'..='\u{E01EF}'
    )
}

/// Whether `text` contains a control or invisible character.
pub(crate) fn has_hidden(text: &str) -> bool {
    text.chars().any(|c| c.is_control() || is_invisible(c))
}

/// An argument value cleaned for a session: control and invisible characters removed,
/// whitespace runs collapsed to one space, trimmed. Content is otherwise kept as given.
pub(crate) fn clean_arg(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars().filter(|c| !is_invisible(*c)) {
        if c.is_whitespace() || c.is_control() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
    }
    out.trim_end().to_owned()
}

/// Words that negate a request, in normal form (`don't` is `dont`). A request containing
/// one that its trigger does not contain never matches loosely.
pub(crate) const NEGATORS: &[&str] = &[
    "not", "no", "never", "dont", "doesnt", "didnt", "wont", "cant", "stop", "cancel", "without",
];

/// Pairs of words with opposite meaning, in normal form (`turn on`/`turn off` arrive as
/// `enable`/`disable`). A loose match whose differing words include such a pair is refused.
pub(crate) const OPPOSITES: &[(&str, &str)] = &[
    ("on", "off"),
    ("enable", "disable"),
    ("open", "close"),
    ("start", "stop"),
    ("lock", "unlock"),
    ("mute", "unmute"),
    ("add", "remove"),
    ("send", "delete"),
    ("connect", "disconnect"),
    ("increase", "decrease"),
    ("up", "down"),
    ("play", "pause"),
    ("show", "hide"),
    ("login", "logout"),
    ("signin", "signout"),
];

/// Whether `a` and `b` are an [`OPPOSITES`] pair, or plus and minus (either order).
pub(crate) fn opposite(a: &str, b: &str) -> bool {
    OPPOSITES
        .iter()
        .chain(&[("+", "-")])
        .any(|(x, y)| (*x == a && *y == b) || (*x == b && *y == a))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_memory::intent_key;

    /// Every character of Unicode general category Cf, version 15.1, as inclusive ranges (a
    /// copy of `jarvis_remote::text::FORMAT_RANGES`, generated from the Unicode Character
    /// Database).
    const FORMAT_RANGES: [(char, char); 21] = [
        ('\u{00AD}', '\u{00AD}'),
        ('\u{0600}', '\u{0605}'),
        ('\u{061C}', '\u{061C}'),
        ('\u{06DD}', '\u{06DD}'),
        ('\u{070F}', '\u{070F}'),
        ('\u{0890}', '\u{0891}'),
        ('\u{08E2}', '\u{08E2}'),
        ('\u{180E}', '\u{180E}'),
        ('\u{200B}', '\u{200F}'),
        ('\u{202A}', '\u{202E}'),
        ('\u{2060}', '\u{2064}'),
        ('\u{2066}', '\u{206F}'),
        ('\u{FEFF}', '\u{FEFF}'),
        ('\u{FFF9}', '\u{FFFB}'),
        ('\u{110BD}', '\u{110BD}'),
        ('\u{110CD}', '\u{110CD}'),
        ('\u{13430}', '\u{1343F}'),
        ('\u{1BCA0}', '\u{1BCA3}'),
        ('\u{1D173}', '\u{1D17A}'),
        ('\u{E0001}', '\u{E0001}'),
        ('\u{E0020}', '\u{E007F}'),
    ];

    /// Review pass 35: every Cf character is hidden in names, triggers and ids, and is
    /// removed from an argument.
    #[test]
    fn every_format_character_is_invisible() {
        let mut count = 0u32;
        for (lo, hi) in FORMAT_RANGES {
            for c in lo..=hi {
                count += 1;
                let text = format!("Wi{c}Fi");
                assert!(is_invisible(c), "U+{:04X}", u32::from(c));
                assert!(has_hidden(&text), "U+{:04X}", u32::from(c));
                assert_eq!(clean_arg(&text), "WiFi", "U+{:04X}", u32::from(c));
            }
        }
        assert_eq!(count, 170, "Unicode 15.1 has 170 Cf characters");
    }

    #[test]
    fn key_tokens_join_to_the_intent_key() {
        for t in [
            "Turn off Wi-Fi",
            "please text Mom I'm on my way",
            "Can you switch on the e-mail sign in for me",
            "  hey jarvis   open the  door!! ",
            "Log in to Acme",
            "",
            "the a an",
            "Ünïcödé wörds and 123 numbers",
            // Filler words inside a two-word phrase.
            "Turn, please, off the lights",
            "log, can you, in to the Wi the Fi",
            "turn the the my on sign please",
            "turn please",
        ] {
            assert_eq!(key_tokens(t).join(" "), intent_key(t), "{t:?}");
        }
    }

    /// What a phrase says is its key with the signs put in: without signs the two agree.
    #[test]
    fn said_is_the_intent_key_with_its_signs() {
        let tokens = |t: &str| said(t).tokens.join(" ");
        for (text, expected) in [
            ("Turn off Wi-Fi!", "disable wifi"),
            ("volume +", "volume +"),
            ("Volume plus, please.", "volume +"),
            ("volume - please", "volume -"),
            ("freezer: -20", "freezer - 20"),
            ("freezer \u{2212}20", "freezer - 20"),
            ("5-3", "5 3"),
            ("good \u{2013} night", "good night"),
            ("search for C++ and C#", "search for c + + & c #"),
            ("50 % or 50% or 50 percent", "50 % or 50 % or 50 %"),
            // The first is a plus sign of a Japanese keyboard, the second a full stop.
            ("\u{ff0b} \u{3002} \u{201e}hi\u{201c}", "+ hi"),
            ("from .5 to 0.5, then 7", "from . 5 to 0 5 then 7"),
            ("", ""),
        ] {
            assert_eq!(tokens(text), expected, "{text:?}");
        }
        let pieces = [
            "Volume", "wi", "fi", "the", "please", "can", "you", "turn", "off", "7", "20", "it's",
            " ", " ", " ", ", ", ". ", "/", "(", ")", "\u{201c}", "\u{3002}", "\u{200b}",
            "\u{fe0f}",
        ];
        let mut seed = 7u32;
        for _ in 0..2_000 {
            let mut text = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                text.push_str(pieces[(seed >> 16) as usize % pieces.len()]);
            }
            assert_eq!(tokens(&text), intent_key(&text), "{text:?}");
            assert!(said(&text).pictures.is_empty(), "{text:?}");
        }
    }

    #[test]
    fn spans_cut_the_original_words() {
        let t = "Text Mom: I'm late";
        let ws = words(t);
        let cut: Vec<&str> = ws.iter().map(|w| &t[w.start..w.end]).collect();
        assert_eq!(cut, vec!["Text", "Mom", "I'm", "late"]);
        let ws = words("turn off the Wi-Fi");
        assert_eq!(ws[0].norm, "disable");
        assert!(ws[1].filler);
        assert_eq!(ws[2].norm, "wifi");
        assert_eq!(&"turn off the Wi-Fi"[ws[2].start..ws[2].end], "Wi-Fi");
        let t = "please turn, please, off the lights";
        let cut: Vec<&str> = words(t).iter().map(|w| &t[w.start..w.end]).collect();
        assert_eq!(cut, vec!["please", "turn, please, off", "the", "lights"]);
    }

    #[test]
    fn negators_and_opposites_are_in_normal_form() {
        for w in NEGATORS
            .iter()
            .chain(OPPOSITES.iter().flat_map(|(a, b)| [a, b]))
        {
            assert_eq!(key_tokens(w), vec![(*w).to_owned()], "{w}");
        }
        assert_eq!(key_tokens("don't"), vec!["dont".to_owned()]);
        assert!(opposite("disable", "enable") && !opposite("on", "on"));
    }

    #[test]
    fn hidden_characters_are_found_and_args_cleaned() {
        assert!(has_hidden("a\u{200B}b") && has_hidden("n\u{202E}evil") && has_hidden("a\nb"));
        assert!(!has_hidden("Café menu"));
        assert_eq!(clean_arg("  on\u{200B} my\n\tway  "), "on my way");
    }

    #[test]
    fn length_helpers_count_characters() {
        assert!(!longer_than("héllo", 5));
        assert!(longer_than("héllo!", 5));
        assert_eq!(truncate_chars("héllo", 2), "hé");
        assert_eq!(truncate_chars("hi", 5), "hi");
    }
}
