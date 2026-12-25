//! Texts of the owner: words, lengths, hidden characters.
//!
//! The words are those of `jarvis_memory::words`, the ones an intent key is made of, with
//! their places in the text, but without the signs written onto them: a key says how a routine
//! was asked for, a phrase is what the owner may write or say in several ways ("volume+",
//! "volume +", "volume plus"). What the signs say is read from the text between the words
//! ([`said`]). For a text without signs, joining the normal forms of the words that are no
//! fillers gives exactly `intent_key(text)` (tested).
//!
//! Every step is linear in the text length (the tables are small and fixed).

pub(crate) use jarvis_memory::words::Word;

/// The words of `text`, with their places in it. A sign or a picture on a word is no part of
/// it: `C++` is the word "c", `-20` is "20".
pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut bare = String::with_capacity(text.len());
    let mut before = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_word(c, before, chars.peek().copied()) {
            bare.push(c);
        } else {
            // As many spaces as it has bytes: every place stays the place in `text`.
            bare.extend(std::iter::repeat_n(' ', c.len_utf8()));
        }
        before = Some(c);
    }
    jarvis_memory::words::words(&bare)
}

/// Whether `c` between `before` and `after` is left to `jarvis_memory::words`, which knows what
/// joins a word and what ends it. Signs, pictures and the punctuation of other scripts are not.
fn in_word(c: char, before: Option<char>, after: Option<char>) -> bool {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let digit = |c: Option<char>| c.is_some_and(char::is_numeric);
    match c {
        c if c.is_alphanumeric() || is_invisible(c) => true,
        // Apostrophes, or the quotes that look like them.
        '\u{2018}' | '\u{2019}' => true,
        // Inside a value (`555-0100`, `0.5`, `1,200`); at its start they are signs (`-.5`).
        '.' | ',' => letter(before) && letter(after),
        // `3/4`; between words it only separates (`AC/DC`).
        '/' => digit(before) && digit(after),
        c if is_dash(c) => letter(before) && letter(after),
        c if is_sign(c) || is_picture(c) => false,
        c => c.is_ascii() || !is_separator(plain(c)),
    }
}

/// What a phrase says: its words without filler, and the signs that make another phrase of it
/// (`volume +`, `-20`, `C++`, `5%`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Said {
    /// Words in normal form and signs, in the order of the text.
    pub tokens: Vec<String>,
    /// Emoji and the like, in the order of the text.
    pictures: String,
}

impl Said {
    /// Whether both texts say the same, wherever the gaps between the words are: a phrase is said
    /// too, and a recogniser writes "Good night" for "goodnight". A gap beside a number is heard
    /// ("7 30" is not "73 0").
    pub fn same(&self, other: &Said) -> bool {
        self.as_heard() == other.as_heard() && self.same_pictures(other)
    }

    fn as_heard(&self) -> String {
        let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
        let mut out = String::new();
        for token in &self.tokens {
            if !(letter(out.chars().last()) && letter(token.chars().next())) {
                out.push(' ');
            }
            out.push_str(token);
        }
        out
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
            match SAID_SIGNS.iter().find(|(word, _)| *word == w.norm) {
                Some((_, sign)) => out.tokens.push((*sign).to_owned()),
                // `7:30`, `7.30` and `7 30` are one time.
                None => out.tokens.extend(
                    w.norm
                        .split(['.', ',', ':', '/', '-'])
                        .filter(|part| !part.is_empty())
                        .map(str::to_owned),
                ),
            }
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
        } else if is_picture(c) {
            out.pictures.push(c);
        }
    }
}

/// The full-width signs of Japanese and Chinese keyboards and the signs among the emoji, as the
/// ones they stand for.
fn plain(c: char) -> char {
    match c {
        '\u{2795}' => '+',
        '\u{2796}' => '-',
        '\u{2716}' => '\u{d7}',
        '\u{2797}' => '\u{f7}',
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

/// Emoji and other pictures.
fn is_picture(c: char) -> bool {
    matches!(c, '\u{2300}'..='\u{27bf}' | '\u{2900}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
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
            ("covid-19 test, 3/4 of AC/DC", "covid 19 test 3 4 of ac dc"),
            ("volume \u{2795} or \u{2796}", "volume + or -"),
            ("good \u{2013} night", "good night"),
            ("search for C++ and C#", "search for c + + & c #"),
            ("50 % or 50% or 50 percent", "50 % or 50 % or 50 %"),
            // The first is a plus sign of a Japanese keyboard, the second a full stop.
            ("\u{ff0b} \u{3002} \u{201e}hi\u{201c}", "+ hi"),
            ("from .5 to 0.5, then 7:30", "from . 5 to 0 5 then 7 30"),
            ("", ""),
        ] {
            assert_eq!(tokens(text), expected, "{text:?}");
        }
        let pieces = [
            "Volume", "wi", "fi", "the", "please", "can", "you", "turn", "off", "7", "20", "it's",
            " ", " ", " ", ", ", ". ", "(", ")", "\u{201c}", "\u{200b}", "\u{fe0f}",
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
