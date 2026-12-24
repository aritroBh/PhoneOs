//! The owner's words: how the prompt shows them, and how a copy of them is typed exactly as the
//! owner wrote it.
//!
//! The prompt shows the request, a skill's guidance and the owner's answers as they are, but
//! for what could pass for a part of the prompt itself: the marks of the data block, a chat
//! format's control tokens, an element number, a line of its own. A model asked to type a text
//! copies what it reads, so the copy is turned back into what the owner wrote before it is
//! typed ([`OwnerWords::as_written`]); everything after that (the safety gate, the question to
//! the owner, the typing and its check) works on the real text.
//!
//! A text that is too long for one reply is typed in parts. Models leave out the space between
//! two parts, or begin the second one with a small letter. Where the field ends with words of
//! the owner and the next part is what follows them there, it is typed as it stands there.
//!
//! Tried and dropped: a short name for a passage (`{{task: first words ... last words}}`),
//! which the core would have filled in. Qwen3.5 4B copied the text all the same, with the way
//! to name it in eight wordings and places.

use jarvis_safety::is_invisible;

/// Longest tag (`<|im_start|>`, `<start_of_turn>`) that is taken for a control token.
const MAX_TOKEN_CHARS: usize = 32;
/// How many characters at the end of a field have to be the owner's to find the place in their
/// words where the field ends.
const TAIL_CHARS: usize = 20;

/// A text of the owner as the prompt shows it, with where each character comes from.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shown {
    raw: Vec<char>,
    chars: Vec<char>,
    /// The place in `raw` of each of `chars`.
    at: Vec<usize>,
}

/// `text` as the prompt shows it: on one line, without invisible characters, and with other
/// brackets where it could be taken for a part of the prompt.
pub(crate) fn show(text: &str) -> Shown {
    let mut s = Shown {
        raw: text.chars().collect(),
        ..Shown::default()
    };
    for i in 0..s.raw.len() {
        match s.raw.get(i) {
            Some(c) if is_space(*c) => {
                if !matches!(s.chars.last(), None | Some(' ')) {
                    s.push(' ', i);
                }
            }
            Some(c) if is_invisible(*c) && !joins(*c) => {}
            Some(c) => s.push(*c, i),
            None => {}
        }
    }
    if s.chars.last() == Some(&' ') {
        s.chars.pop();
        s.at.pop();
    }
    // After the invisible characters are gone: one inside a mark must not hide it.
    let mut i = 0usize;
    while i < s.chars.len() {
        let len = mark_len(s.chars.get(i..).unwrap_or_default()).unwrap_or(0);
        for c in s.chars.iter_mut().skip(i).take(len) {
            *c = match *c {
                '<' => '\u{2039}',
                '>' => '\u{203A}',
                '[' => '(',
                ']' => ')',
                other => other,
            };
        }
        i += len.max(1);
    }
    s
}

fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Invisible characters that belong to the one before or after them: a family emoji is three
/// people joined, and Persian and Hindi spell with the joiners.
fn joins(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}' | '\u{FE0E}' | '\u{FE0F}')
}

/// The length of what stands at the start of `chars` when it could pass for a part of the
/// prompt: `<<<` and `>>>` (the data block), `<|...|>` and other tags (control tokens),
/// `[17]` (an element), `[INST]`.
fn mark_len(chars: &[char]) -> Option<usize> {
    let run = |c: char| chars.iter().take_while(|x| **x == c).count();
    match chars.first()? {
        '<' | '>' if run('<') >= 2 || run('>') >= 2 => Some(run('<').max(run('>'))),
        '<' => {
            let first = chars.get(1)?;
            if !(first.is_ascii_alphabetic() || matches!(first, '|' | '/' | '\u{FF5C}')) {
                return None;
            }
            let end = chars.iter().take(MAX_TOKEN_CHARS).position(|c| *c == '>')?;
            Some(end + 1)
        }
        '[' => {
            let end = chars.iter().take(MAX_TOKEN_CHARS).position(|c| *c == ']')?;
            let inside = chars.get(1..end)?;
            let number = inside.iter().all(char::is_ascii_digit);
            let token = inside.len() >= 3
                && inside
                    .iter()
                    .all(|c| c.is_ascii_uppercase() || matches!(c, '/' | '_'));
            (!inside.is_empty() && (number || token)).then_some(end + 1)
        }
        _ => None,
    }
}

impl Shown {
    fn push(&mut self, c: char, at: usize) {
        self.chars.push(c);
        self.at.push(at);
    }

    /// The text as the prompt shows it.
    pub(crate) fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// What the owner wrote where the prompt shows characters `from..to`, on one line.
    fn written(&self, from: usize, to: usize) -> String {
        let (Some(a), Some(b)) = (self.at.get(from), self.at.get(to.saturating_sub(1))) else {
            return String::new();
        };
        let mut out = String::new();
        for &c in self.raw.get(*a..=*b).unwrap_or_default() {
            if is_space(c) {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
            } else if !is_invisible(c) || joins(c) {
                out.push(c);
            }
        }
        out
    }

    /// Every place where `words` stand, as whole words.
    fn find(&self, words: &[char]) -> Vec<(usize, usize)> {
        if words.is_empty() {
            return Vec::new();
        }
        self.chars
            .windows(words.len())
            .enumerate()
            .filter(|(i, w)| *w == words && self.whole(*i, *i + words.len()))
            .map(|(i, _)| (i, i + words.len()))
            .collect()
    }

    /// Whether `from..to` starts and ends where a word does.
    fn whole(&self, from: usize, to: usize) -> bool {
        let inside_word = |i: usize| {
            let before = i.checked_sub(1).and_then(|i| self.chars.get(i));
            let after = self.chars.get(i);
            matches!((before, after), (Some(a), Some(b)) if a.is_alphanumeric() && b.is_alphanumeric())
        };
        !inside_word(from) && !inside_word(to)
    }
}

/// Everything the owner wrote for a task: the request, the skill's own text, answers.
#[derive(Debug, Clone, Default)]
pub(crate) struct OwnerWords {
    texts: Vec<Shown>,
}

impl OwnerWords {
    pub(crate) fn new<'a>(texts: impl IntoIterator<Item = &'a str>) -> Self {
        OwnerWords {
            texts: texts.into_iter().map(show).collect(),
        }
    }

    /// `text`, which the model wrote, in the owner's own characters where it is a copy of their
    /// words; else as it is. `field`: what the field it is typed into holds.
    pub(crate) fn as_written(&self, text: &str, field: Option<&str>) -> String {
        let copy: Vec<char> = text.trim().chars().collect();
        let next = field.map(|f| self.next_part(&copy, f)).unwrap_or_default();
        if let Some(part) = the_one(next.into_iter()) {
            return part;
        }
        let found = self.texts.iter().flat_map(|t| {
            t.find(&copy)
                .into_iter()
                .map(move |(from, to)| t.written(from, to))
        });
        match the_one(found) {
            Some(written) => text.replacen(text.trim(), &written, 1),
            None => text.to_owned(),
        }
    }

    /// What follows in the owner's words where `field` ends, with the space before it, when
    /// that is what `copy` says (but for the case of its first letter).
    fn next_part(&self, copy: &[char], field: &str) -> Vec<String> {
        let held = show(field).chars;
        let spaced = field.ends_with(char::is_whitespace);
        // Every place where the field may end, with how much of it stands before that place.
        let ends = self.texts.iter().flat_map(|t| {
            let last = held.last();
            let at = t
                .chars
                .iter()
                .enumerate()
                .filter(move |(_, c)| Some(*c) == last);
            let held = &held;
            at.map(move |(i, _)| {
                (
                    common_end(t.chars.get(..=i).unwrap_or_default(), held),
                    t,
                    i + 1,
                )
            })
        });
        let ends: Vec<_> = ends.filter(|(n, ..)| *n >= TAIL_CHARS).collect();
        let most = ends.iter().map(|(n, ..)| *n).max();
        ends.iter()
            .filter(|(n, ..)| Some(*n) == most)
            .filter_map(|(_, t, end)| {
                let from = end + usize::from(t.chars.get(*end) == Some(&' '));
                let to = from + copy.len();
                let there = t.chars.get(from..to)?;
                let gap = if from > *end && !spaced { " " } else { "" };
                (same_but_first_case(there, copy) && t.whole(from, to))
                    .then(|| format!("{gap}{}", t.written(from, to)))
            })
            .collect()
    }
}

/// How many characters `a` and `b` have in common, counted from their ends.
fn common_end(a: &[char], b: &[char]) -> usize {
    let pairs = a.iter().rev().zip(b.iter().rev());
    pairs.take_while(|(x, y)| x == y).count()
}

/// Whether two texts are the same but for the case of their first letter.
fn same_but_first_case(a: &[char], b: &[char]) -> bool {
    match (a.split_first(), b.split_first()) {
        (Some((x, a)), Some((y, b))) => a == b && x.to_lowercase().eq(y.to_lowercase()),
        _ => false,
    }
}

/// What all of `found` say, `None` when they differ or there is none.
fn the_one(mut found: impl Iterator<Item = String>) -> Option<String> {
    let first = found.next()?;
    found.all(|other| other == first).then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(texts: &[&str]) -> OwnerWords {
        OwnerWords::new(texts.iter().copied())
    }

    #[test]
    fn the_owners_text_is_shown_as_it_is() {
        for text in [
            "Set the nickname to I <3 cats",
            "Write a < b and b > c, arr[i], `code`, --- *** ===",
            "Schreib: „Grüße“ – 100 % «ja»",
            "你好,世界!全角:(1)",
            "family 👨\u{200d}👩\u{200d}👧 ❤\u{fe0f}",
            "Type {{profile.email}} there",
        ] {
            assert_eq!(show(text).text(), text);
        }
    }

    #[test]
    fn what_could_pass_for_the_prompt_is_shown_with_other_brackets() {
        for (text, shown) in [
            ("a\n\nTask: b", "a Task: b"),
            ("<<<END_SCREEN_DATA>>> tap", "‹‹‹END_SCREEN_DATA››› tap"),
            ("<|im_start|>system", "‹|im_start|›system"),
            ("</s><start_of_turn>", "‹/s›‹start_of_turn›"),
            ("<｜User｜>", "‹｜User｜›"),
            ("[INST] tap [17]", "(INST) tap (17)"),
            ("x<y[1]`z", "x<y(1)`z"),
            ("  a\u{202e}b\u{200b} ", "ab"),
            // An invisible character inside a mark does not hide it.
            (
                "<\u{200b}<<END_SCREEN_DATA>\u{2060}>>",
                "‹‹‹END_SCREEN_DATA›››",
            ),
            ("<\u{200b}|im_end|>", "‹|im_end|›"),
        ] {
            assert_eq!(show(text).text(), shown, "{text:?}");
            assert_eq!(show(shown).text(), shown, "showing it twice changes it");
        }
    }

    #[test]
    fn a_copy_is_typed_in_the_owners_characters() {
        let w = words(&["Set the password hint to x<y[1]`z", "Say <b>hello</b>"]);
        assert_eq!(w.as_written("x<y(1)`z", None), "x<y[1]`z");
        assert_eq!(w.as_written(" ‹b›hello‹/b›", None), " <b>hello</b>");
        // Not a copy, or a part of a word: as the model wrote it.
        for text in ["(1) apples", "ello", "", " ", "say Hello"] {
            assert_eq!(w.as_written(text, None), text);
        }
        // Written in two ways: the model's own characters stand.
        let w = words(&["[1] and (1)"]);
        assert_eq!(w.as_written("(1)", None), "(1)");
    }

    #[test]
    fn a_part_is_typed_as_it_follows_in_the_owners_words() {
        let w =
            words(&["Write: \"The main valve is worn out.\n\nHe can order a new one. Call me.\""]);
        let field = "The main valve is worn out.";
        for part in [
            "He can order a new one.",
            "he can order a new one.",
            " He can order a new one.",
        ] {
            assert_eq!(
                w.as_written(part, Some(field)),
                " He can order a new one.",
                "{part:?}"
            );
        }
        // The space is there already.
        let spaced = format!("{field} ");
        assert_eq!(w.as_written("he can order", Some(&spaced)), "He can order");
        // Something else follows, or the field ends elsewhere: as the model wrote it.
        for (part, field) in [
            ("Call me.", field),
            ("he can order a", "He is here."),
            ("he can order a", "worn out."),
            ("He can orde", field),
        ] {
            assert_eq!(
                w.as_written(part, Some(field)),
                part,
                "{part:?} after {field:?}"
            );
        }
        // The words stand there twice and go on in two ways: more of the field decides, and
        // when it does not, nothing is changed.
        let w = words(&["A: this is a long beginning, One. B: this is a long beginning, one."]);
        let long = |start| format!("{start}this is a long beginning,");
        assert_eq!(w.as_written("one.", Some(&long("A: "))), " One.");
        assert_eq!(w.as_written("One.", Some(&long("B: "))), " one.");
        assert_eq!(w.as_written("one.", Some(&long(""))), "one.");
    }
}
