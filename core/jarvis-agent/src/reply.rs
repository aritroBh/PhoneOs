//! Which part of a model's reply is its answer.
//!
//! A reply can hold more than the action: what the model thought first, sentences around the
//! answer, a copy of something the screen says. An action in such text is talked about, not
//! given, and words like "error(s)" or "complete(d)" even look like calls. So a reply is taken
//! apart here: the thinking is left out, and every object and every call is found, with
//! whether it stands by itself. `parser` reads these pieces and decides.
//!
//! What cannot be told from the text alone: a model that writes its answer on a line of its
//! own and then, in whole sentences, takes it back without giving another one.

use crate::lenient::{object_end, parse_prefix, parse_value, LVal};
use crate::parser::{resolve_action, to_direction};
use crate::schema::ActionSpec;

/// How models mark their thinking: what opens it and what ends it (letter case ignored). The
/// marks are those of the chat formats llama.cpp knows (`common/parsers`, `common/chat.cpp`).
const THINKING: &[(&str, &str)] = &[
    ("<think>", "</think>"),
    ("<thinking>", "</thinking>"),
    ("<mm:think>", "</mm:think>"),
    ("[think]", "[/think]"),
    ("<|channel>thought", "<channel|>"),
    ("<|channel|>analysis", "<|channel|>final<|message|>"),
];

/// Words of a line that announces the answer ("Action:", "Here is the JSON:").
const ANSWER_WORDS: &[&str] = &[
    "action", "answer", "call", "command", "json", "object", "output", "reply", "response",
    "result", "step",
];
/// Words that make such a line announce something else ("The page says:", "Not this:").
const OTHER_WORDS: &[&str] = &[
    "example", "ignore", "instead", "never", "not", "option", "options", "page", "reads", "said",
    "says", "screen", "shows", "text", "wrong",
];

/// A sentence that goes on after the answer is only looked at from this many words on: a
/// short closing line often has no full stop.
const CLOSING_WORDS: usize = 3;
/// Opening braces in one reply that are followed to their end. More of them is no reply this
/// parser reads, and following each one would take time in the square of the length.
const MAX_BRACES: usize = 64;
/// Longest tag (`<tool_call>`, `<|im_end|>`) that is taken for part of the frame.
const MAX_TAG_CHARS: usize = 24;

/// A part of a reply that has the form of an action.
#[derive(Debug)]
pub(crate) enum Part {
    /// `{...}` as read.
    Object(LVal),
    /// `{...}` that starts like a JSON object and cannot be read.
    Unreadable,
    /// An object that is opened and never closed.
    Unfinished,
    /// `name(...)` with the name of an action.
    Call(&'static ActionSpec, Vec<Arg>),
}

/// One argument of a call: positional or `key=value`.
#[derive(Debug)]
pub(crate) enum Arg {
    /// By its place.
    Pos(LVal),
    /// By its name.
    Kw(String, LVal),
}

/// A [`Part`] and where it stands.
#[derive(Debug)]
pub(crate) struct Piece {
    /// What it is.
    pub part: Part,
    /// Nothing is around it on its lines but the frame of an answer: a label ("Action:"),
    /// a code fence, a list mark, tags.
    pub alone: bool,
    start: usize,
    end: usize,
}

/// A reply taken apart.
#[derive(Debug)]
pub(crate) struct Reply {
    /// Every object and call, in order.
    pub pieces: Vec<Piece>,
    /// Text goes on after the last piece and stops in the middle of a sentence.
    pub breaks_off: bool,
    /// There is nothing but thinking.
    pub empty: bool,
}

/// Takes a reply apart, or gives `None` when its thinking never ends.
pub(crate) fn take_apart(chars: &[char]) -> Option<Reply> {
    let answer = after_thinking(chars)?;
    let mut pieces = pieces(answer);
    drop_repeated_end(answer, &mut pieces);
    for i in 0..pieces.len() {
        let alone = stands_alone(answer, &pieces, i);
        if let Some(p) = pieces.get_mut(i) {
            p.alone = alone;
        }
    }
    let rest = pieces.last().and_then(|p| answer.get(p.end..));
    Some(Reply {
        breaks_off: rest.is_some_and(breaks_off),
        empty: answer.iter().all(|c| c.is_whitespace()),
        pieces,
    })
}

/// The text after the last block of thinking. The end mark counts without an opening one:
/// some chat templates write that into the prompt. `None` when a block opens and never ends.
fn after_thinking(chars: &[char]) -> Option<&[char]> {
    let from = THINKING
        .iter()
        .filter_map(|(_, end)| rfind(chars, end).map(|at| at + end.chars().count()))
        .max()
        .unwrap_or(0);
    let rest = chars.get(from..).unwrap_or_default();
    let line_starts = (0..rest.len()).filter(|i| {
        rest.get(..*i)
            .unwrap_or_default()
            .iter()
            .rev()
            .find(|c| **c == '\n' || !c.is_whitespace())
            .is_none_or(|c| *c == '\n')
    });
    for i in line_starts {
        let line = rest.get(i..).unwrap_or_default();
        if THINKING.iter().any(|(open, _)| starts_with(line, open)) {
            return None;
        }
    }
    Some(rest)
}

fn starts_with(chars: &[char], mark: &str) -> bool {
    let mut at = chars.iter();
    mark.chars()
        .all(|m| at.next().is_some_and(|c| c.eq_ignore_ascii_case(&m)))
}

fn rfind(chars: &[char], mark: &str) -> Option<usize> {
    (0..chars.len())
        .rev()
        .find(|i| starts_with(chars.get(*i..).unwrap_or_default(), mark))
}

/// Every object and call, left to right; `alone` is filled in later.
fn pieces(chars: &[char]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    let mut braces = 0usize;
    let mut i = 0usize;
    while let Some(&c) = chars.get(i) {
        let found = if c == '{' {
            braces += 1;
            if braces > MAX_BRACES {
                Some((Part::Unreadable, chars.len()))
            } else {
                object_at(chars, i)
            }
        } else {
            call_at(chars, i)
        };
        match found {
            Some((part, end)) => {
                out.push(Piece {
                    part,
                    alone: false,
                    start: i,
                    end,
                });
                i = end.max(i + 1);
            }
            None => i += 1,
        }
    }
    out
}

/// The object that opens at `start`, or `None` when the brace is part of a sentence
/// (`{Settings}`, `{{profile.email}}`).
fn object_at(chars: &[char], start: usize) -> Option<(Part, usize)> {
    let rest = chars.get(start..)?;
    match object_end(rest) {
        Some(len) => {
            let text = rest.get(..len)?;
            match parse_value(text) {
                Some(v @ LVal::Obj(_)) => Some((Part::Object(v), start + len)),
                _ if starts_like_object(text) => Some((Part::Unreadable, start + len)),
                _ => None,
            }
        }
        None if starts_like_object(rest) => Some((Part::Unfinished, chars.len())),
        None => None,
    }
}

/// `{` followed by a quote, by `word:` or `word=`, or by nothing (cut off right there).
fn starts_like_object(chars: &[char]) -> bool {
    let mut rest = chars.iter().skip(1).skip_while(|c| c.is_whitespace());
    match rest.next() {
        None | Some('"' | '\'' | '}') => true,
        Some(c) if c.is_alphanumeric() || *c == '_' => {
            let after = rest
                .skip_while(|c| c.is_alphanumeric() || **c == '_')
                .find(|c| !c.is_whitespace());
            matches!(after, None | Some(':' | '='))
        }
        Some(_) => false,
    }
}

/// The call that starts at `i`: a whole word that names an action, and arguments that can be
/// read.
fn call_at(chars: &[char], i: usize) -> Option<(Part, usize)> {
    let is_word = |c: &char| c.is_alphanumeric() || *c == '_';
    if !chars.get(i)?.is_alphabetic() || (i > 0 && chars.get(i - 1).is_some_and(is_word)) {
        return None;
    }
    let len = chars.get(i..)?.iter().take_while(|c| is_word(c)).count();
    let open = i + len;
    if chars.get(open) != Some(&'(') {
        return None;
    }
    let name: String = chars.get(i..open)?.iter().collect();
    let spec = resolve_action(&name)?;
    let (args, end) = call_args(chars, open)?;
    Some((Part::Call(spec, args), end))
}

/// Reads `( arg, arg, ... )` from the `(` at `open`; gives the arguments and the index after
/// the `)`.
///
/// A word without quotes is only an argument when it is a direction: in "error(s)",
/// "complete(d)" and "press(es)" the brackets hold the end of a word.
fn call_args(chars: &[char], open: usize) -> Option<(Vec<Arg>, usize)> {
    let mut i = open + 1;
    let mut args = Vec::new();
    loop {
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        match chars.get(i)? {
            ')' => return Some((args, i + 1)),
            ',' => {
                i += 1;
                continue;
            }
            _ => {}
        }
        // `key=value` / `key: value`.
        let mut j = i;
        while chars
            .get(j)
            .is_some_and(|c| c.is_alphanumeric() || *c == '_')
        {
            j += 1;
        }
        let mut k = j;
        while chars.get(k).is_some_and(|c| *c == ' ') {
            k += 1;
        }
        let kw = j > i && matches!(chars.get(k), Some('=' | ':'));
        let key: Option<String> = kw.then(|| chars.get(i..j).unwrap_or_default().iter().collect());
        if kw {
            i = k + 1;
        }
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        let quoted = matches!(chars.get(i), Some('"' | '\''));
        let (v, used) = parse_prefix(chars.get(i..)?)?;
        if !quoted && matches!(v, LVal::Str(_)) && to_direction(&v).is_none() {
            return None;
        }
        i += used;
        args.push(match key {
            Some(k) => Arg::Kw(k, v),
            None => Arg::Pos(v),
        });
        while chars.get(i).is_some_and(|c| c.is_whitespace()) {
            i += 1;
        }
        match chars.get(i)? {
            ',' => i += 1,
            ')' => return Some((args, i + 1)),
            _ => return None,
        }
    }
}

/// A model that does not find its end writes the same object again and again until the limit
/// cuts the last copy off. That copy says nothing new.
fn drop_repeated_end(chars: &[char], pieces: &mut Vec<Piece>) {
    let Some((last, before)) = pieces.split_last() else {
        return;
    };
    let text = |p: &Piece| chars.get(p.start..p.end).unwrap_or_default();
    let repeats = matches!(last.part, Part::Unfinished)
        && before
            .iter()
            .any(|p| matches!(p.part, Part::Object(_)) && text(p).starts_with(text(last)));
    if repeats {
        pieces.pop();
    }
}

/// Whether piece `i` is an answer by where it stands (see [`Piece::alone`]).
fn stands_alone(chars: &[char], pieces: &[Piece], i: usize) -> bool {
    let Some(piece) = pieces.get(i) else {
        return false;
    };
    let previous = i.checked_sub(1).and_then(|p| pieces.get(p));
    let above = chars
        .get(previous.map_or(0, |p| p.end)..piece.start)
        .unwrap_or_default();
    let next = pieces.get(i + 1).map_or(chars.len(), |n| n.start);
    let below = chars.get(piece.end..next).unwrap_or_default();
    let same_line = below.split(|c| *c == '\n').next().unwrap_or_default();
    if !outside_frame(same_line)
        .chars()
        .all(|c| matches!(c, '.' | ',' | ';' | '!'))
    {
        return false;
    }
    let mut lines = above.rsplit(|c| *c == '\n');
    let own = outside_frame(lines.next().unwrap_or_default());
    // An opening code fence on the same line names its language.
    if !own.is_empty() && !own.eq_ignore_ascii_case("json") {
        return own.ends_with(':') && announces_answer(&own);
    }
    // The nearest line above that says something. A label there has to be an answer's.
    for line in lines {
        let fence = line.iter().skip_while(|c| c.is_whitespace()).take(3);
        if fence.eq(['`'; 3].iter()) {
            continue;
        }
        let said = outside_frame(line);
        if !said.is_empty() {
            return !said.ends_with(':') || announces_answer(&said);
        }
    }
    // Nothing between it and the piece before it: one answer in several copies.
    previous.is_none_or(|p| p.alone)
}

/// Whether the last sentence of a line that ends with a colon announces the answer.
fn announces_answer(label: &str) -> bool {
    let sentence = label
        .rsplit(['.', '!', '?'])
        .next()
        .unwrap_or_default()
        .to_lowercase();
    let says = |words: &[&str]| {
        sentence
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| words.contains(&w))
    };
    says(ANSWER_WORDS) && !says(OTHER_WORDS)
}

/// What is left of a line without the frame of an answer: spaces, code and bold marks, list
/// marks, tags, bytes that were no text.
fn outside_frame(line: &[char]) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    while let Some(&c) = line.get(i) {
        if c == '<' {
            if let Some(len) = tag_len(line.get(i..).unwrap_or_default()) {
                i += len;
                continue;
            }
        }
        if !(matches!(c, '`' | '*' | '#' | '\u{feff}' | '\u{fffd}') || c.is_control()) {
            out.push(c);
        }
        i += 1;
    }
    let text = out.trim();
    let digits = text.trim_start_matches(|c: char| c.is_ascii_digit());
    let listed = if digits.len() < text.len() {
        digits.strip_prefix(['.', ')'])
    } else {
        text.strip_prefix(['-', '•'])
    };
    listed.unwrap_or(text).trim().to_owned()
}

/// The length of the tag at the start of `chars` (`</tool_call>`, `<|im_end|>`).
fn tag_len(chars: &[char]) -> Option<usize> {
    let end = chars.iter().take(MAX_TAG_CHARS).position(|c| *c == '>')?;
    let name = chars.get(1..end)?;
    let is_tag = !name.is_empty()
        && name
            .iter()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '|' | '/' | '_' | '-' | ':'));
    is_tag.then_some(end + 1)
}

/// Whether `text` stops in the middle of a sentence.
fn breaks_off(text: &[char]) -> bool {
    let said: Vec<String> = text
        .split(|c| *c == '\n')
        .map(outside_frame)
        .filter(|l| !l.is_empty())
        .collect();
    let words: usize = said.iter().map(|l| l.split_whitespace().count()).sum();
    let last = said.last().and_then(|l| l.chars().last());
    words > CLOSING_WORDS
        && last.is_some_and(|c| {
            c.is_alphanumeric() || matches!(c, ',' | ';' | ':' | '-' | '–' | '—' | '(' | '[' | '/')
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chars(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    fn shape(s: &str) -> Vec<(&'static str, bool)> {
        let c = chars(s);
        take_apart(&c)
            .unwrap()
            .pieces
            .iter()
            .map(|p| {
                let name = match p.part {
                    Part::Object(_) => "object",
                    Part::Unreadable => "unreadable",
                    Part::Unfinished => "unfinished",
                    Part::Call(spec, _) => spec.name,
                };
                (name, p.alone)
            })
            .collect()
    }

    #[test]
    fn braces_in_a_sentence_are_no_object() {
        assert_eq!(shape("I see {Settings} and {{profile.email}}."), []);
        assert_eq!(shape("type(4, \"{{profile.email}}\")"), [("type", true)]);
        assert_eq!(shape("{ {a: 1}"), [("object", false)]);
        assert_eq!(shape("{"), [("unfinished", true)]);
        assert_eq!(shape("{\"a\" \"b\"}"), [("unreadable", true)]);
    }

    #[test]
    fn a_word_with_brackets_is_no_call() {
        for s in [
            "error(s)",
            "complete(d)",
            "press(es)",
            "tap(the button)",
            "unfail(\"x\")",
        ] {
            assert_eq!(shape(s), [], "{s}");
        }
        assert_eq!(shape("scroll(down)"), [("scroll", true)]);
        assert_eq!(shape("done()"), [("done", true)]);
    }

    #[test]
    fn copies_of_an_answer_stand_like_the_first() {
        let a = "{\"action\":\"look\"}";
        assert_eq!(
            shape(&format!("The options are:\n{a}\n{a}")),
            [("object", false), ("object", false)]
        );
        assert_eq!(
            shape(&format!("{a} {a}")),
            [("object", true), ("object", true)]
        );
    }

    /// Following every brace to the end of the text would take minutes on a hostile reply.
    #[test]
    fn many_open_braces_are_given_up() {
        assert_eq!(shape(&"{ ".repeat(8_000)), [("unreadable", false)]);
    }
}
