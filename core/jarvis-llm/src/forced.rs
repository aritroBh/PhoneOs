//! The text a grammar leaves no choice about.
//!
//! Most of a short reply is decided by its grammar and not by the model: after `{` only
//! `"action":"` can follow, after the action's name only `","element":`. To ask the model for
//! every token of that costs an evaluation each, which is as much as 5 to 9 tokens inside a
//! longer piece (`pace.rs`). So the engine reads the grammar itself, and appends such text in
//! one piece with the token before it.
//!
//! What stands here decides nothing: the backend's own grammar still has to accept every token.
//! A grammar with too many ways to go on has no such text, and the model is asked for all of it.
//! One that is not read here to its end is refused (`gbnf::check`).

use std::collections::HashMap;
use std::iter::Peekable;
use std::rc::Rc;
use std::str::Chars;

/// The most steps taken to find what can come next. The core's grammars need fewer than 200;
/// one that refers to itself before any character would never end.
const MOST_STEPS: usize = 5_000;
/// The longest text handed out at once, in characters. The core's longest is under 20.
const LONGEST: usize = 256;
/// How deep parentheses may be nested. The core's grammar nests 6 deep. The reader and llama.cpp's
/// parser call themselves for each level, until the stack is full.
const DEEPEST: usize = 100;

/// A part of a grammar, by its place in [`Forced::nodes`].
type Id = usize;

#[derive(Debug, Clone, PartialEq)]
enum Node {
    /// One character out of these ranges, or (`not`) one that is in none of them.
    One {
        ranges: Vec<(char, char)>,
        not: bool,
    },
    /// These, one after the other.
    All(Vec<Id>),
    /// Any one of these.
    Any(Vec<Id>),
    /// The same part at least and at most so many times.
    Repeat {
        part: Id,
        least: u32,
        most: Option<u32>,
    },
    /// A rule, by its place in [`Forced::rules`].
    Rule(usize),
}

/// What still has to come: a part of the grammar, then the rest.
#[derive(Debug)]
struct Rest {
    first: First,
    then: Way,
}

/// One way to go on; `None` where the grammar can end.
type Way = Option<Rc<Rest>>;

/// One after the other and not one inside the other: a reply can open thousands of brackets,
/// and the stack is small.
impl Drop for Rest {
    fn drop(&mut self) {
        let mut next = self.then.take();
        while let Some(mut rest) = next.and_then(Rc::into_inner) {
            next = rest.then.take();
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum First {
    Part(Id),
    /// The parts of a [`Node::All`] from this place on.
    From(Id, usize),
    Repeat {
        part: Id,
        least: u32,
        most: Option<u32>,
    },
}

fn way(first: First, then: Way) -> Way {
    Some(Rc::new(Rest { first, then }))
}

/// A grammar at some point of a reply.
#[derive(Debug)]
pub(crate) struct Forced {
    nodes: Vec<Node>,
    rules: Vec<Option<Id>>,
    /// All ways to go on. Empty once the reply left the grammar or it got too large to
    /// follow: then nothing is forced any more.
    ways: Vec<Way>,
    /// The first bytes of a character whose last ones have not come yet.
    part: Vec<u8>,
}

impl Forced {
    /// Reads a grammar in llama.cpp's notation; the error says why it cannot be read.
    pub fn new(grammar: &str) -> Result<Self, String> {
        let mut reader = Reader {
            rest: grammar.chars().peekable(),
            depth: 0,
            nodes: Vec::new(),
            rules: Vec::new(),
            names: HashMap::new(),
        };
        if reader.read().is_none() {
            let rest: String = reader.rest.take(20).collect();
            return Err(format!("the engine cannot read it before {rest:?}"));
        }
        let root = reader.names.get("root").and_then(|r| reader.rules.get(*r));
        let Some(Some(root)) = root else {
            return Err("it has no rule \"root\"".to_owned());
        };
        Ok(Self {
            ways: vec![way(First::Part(*root), None)],
            nodes: reader.nodes,
            rules: reader.rules,
            part: Vec::new(),
        })
    }

    /// Whether a rule comes back to itself before any character. llama.cpp refuses a grammar for
    /// that, but overlooks a rule that can be empty when none of its alternatives is: with
    /// `a ::= x a "c" | "b"`, `x ::= y y` and `y ::= "q"?` it goes round until the memory is full.
    pub fn loops(&self) -> bool {
        // Found one after the other: whether a rule can be empty may depend on others.
        let mut empty = vec![false; self.rules.len()];
        loop {
            let now: Vec<bool> = self
                .rules
                .iter()
                .map(|body| body.is_some_and(|body| self.can_be_empty(body, &empty)))
                .collect();
            if now == empty {
                break;
            }
            empty = now;
        }
        // What begins with no rule that is left is taken out. What stays begins with itself.
        let mut left = vec![true; self.rules.len()];
        loop {
            let now: Vec<bool> = self
                .rules
                .iter()
                .map(|body| body.is_some_and(|body| self.begins_with(body, &left, &empty)))
                .collect();
            if now == left {
                return now.contains(&true);
            }
            left = now;
        }
    }

    /// Whether a part can be nothing at all, when of the rules those in `empty` can.
    fn can_be_empty(&self, part: Id, empty: &[bool]) -> bool {
        match self.nodes.get(part) {
            Some(Node::All(parts)) => parts.iter().all(|p| self.can_be_empty(*p, empty)),
            Some(Node::Any(parts)) => parts.iter().any(|p| self.can_be_empty(*p, empty)),
            Some(Node::Repeat { part, least, .. }) => {
                *least == 0 || self.can_be_empty(*part, empty)
            }
            Some(Node::Rule(rule)) => empty.get(*rule) == Some(&true),
            Some(Node::One { .. }) | None => false,
        }
    }

    /// Whether one of `rules` can stand at the very beginning of a part.
    fn begins_with(&self, part: Id, rules: &[bool], empty: &[bool]) -> bool {
        match self.nodes.get(part) {
            Some(Node::All(parts)) => {
                for part in parts {
                    if self.begins_with(*part, rules, empty) {
                        return true;
                    }
                    if !self.can_be_empty(*part, empty) {
                        break;
                    }
                }
                false
            }
            Some(Node::Any(parts)) => parts.iter().any(|p| self.begins_with(*p, rules, empty)),
            Some(Node::Repeat { part, .. }) => self.begins_with(*part, rules, empty),
            Some(Node::Rule(rule)) => rules.get(*rule) == Some(&true),
            Some(Node::One { .. }) | None => false,
        }
    }

    /// The text that has to come next whatever the model would say, and moves on past it.
    pub fn take(&mut self) -> String {
        let mut text = String::new();
        // Half a character is no place to go on from.
        while self.part.is_empty() && text.len() < LONGEST {
            let Some((open, can_end)) = self.open() else {
                self.ways.clear();
                break;
            };
            let mut only = None;
            let single = open.iter().all(|(node, _)| {
                let Some(Node::One { ranges, not: false }) = self.nodes.get(*node) else {
                    return false;
                };
                ranges
                    .iter()
                    .all(|(from, to)| from == to && *only.get_or_insert(*from) == *from)
            });
            let Some(c) = only.filter(|_| single && !can_end) else {
                break;
            };
            text.push(c);
            self.ways = open.into_iter().map(|(_, then)| then).collect();
        }
        text
    }

    /// Moves on by what the model wrote.
    pub fn accept(&mut self, bytes: &[u8]) {
        self.part.extend_from_slice(bytes);
        let whole = match std::str::from_utf8(&self.part) {
            Ok(_) => self.part.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => {
                self.ways.clear();
                return;
            }
        };
        let rest = self.part.split_off(whole);
        let text = String::from_utf8(std::mem::replace(&mut self.part, rest)).unwrap_or_default();
        for c in text.chars() {
            let open = self.open().map(|(open, _)| open).unwrap_or_default();
            self.ways = open
                .into_iter()
                .filter(|(node, _)| self.allows(*node, c))
                .map(|(_, then)| then)
                .collect();
        }
    }

    fn allows(&self, node: Id, c: char) -> bool {
        match self.nodes.get(node) {
            Some(Node::One { ranges, not }) => {
                ranges.iter().any(|(from, to)| (*from..=*to).contains(&c)) != *not
            }
            _ => false,
        }
    }

    /// The characters that can come next, each with what follows it, and whether the grammar
    /// can end here. `None` when there are too many ways.
    fn open(&self) -> Option<(Vec<(Id, Way)>, bool)> {
        let mut left = self.ways.clone();
        let (mut open, mut can_end) = (Vec::new(), left.is_empty());
        for _ in 0..MOST_STEPS {
            let Some(next) = left.pop() else {
                return Some((open, can_end));
            };
            let Some(rest) = next else {
                can_end = true;
                continue;
            };
            let then = || rest.then.clone();
            let (part, least, most) = match rest.first {
                First::Repeat { part, least, most } => (part, least, most),
                First::From(all, place) => {
                    let Some(Node::All(parts)) = self.nodes.get(all) else {
                        return None;
                    };
                    left.push(match parts.get(place) {
                        Some(part) => {
                            way(First::Part(*part), way(First::From(all, place + 1), then()))
                        }
                        None => then(),
                    });
                    continue;
                }
                First::Part(id) => match self.nodes.get(id)? {
                    Node::One { .. } => {
                        open.push((id, then()));
                        continue;
                    }
                    Node::Rule(rule) => {
                        left.push(way(First::Part((*self.rules.get(*rule)?)?), then()));
                        continue;
                    }
                    Node::All(_) => {
                        left.push(way(First::From(id, 0), then()));
                        continue;
                    }
                    Node::Any(parts) => {
                        left.extend(parts.iter().map(|p| way(First::Part(*p), then())));
                        continue;
                    }
                    Node::Repeat { part, least, most } => (*part, *least, *most),
                },
            };
            if least == 0 {
                left.push(then());
            }
            if most != Some(0) {
                let again = First::Repeat {
                    part,
                    least: least.saturating_sub(1),
                    most: most.map(|m| m - 1),
                };
                left.push(way(First::Part(part), way(again, then())));
            }
        }
        None
    }
}

/// The parts of `reply` that a model held to `grammar` is asked for; everything between them
/// the engine writes itself. `None` for a reply the grammar does not allow, and for a grammar
/// the engine does not read.
pub fn asked_for(grammar: &str, reply: &str) -> Option<Vec<String>> {
    let mut g = Forced::new(grammar).ok()?;
    let mut parts = vec![String::new()];
    let mut rest = reply;
    loop {
        let forced = g.take();
        rest = rest.strip_prefix(forced.as_str())?;
        if !forced.is_empty() {
            parts.push(String::new());
        }
        let mut left = rest.chars();
        let Some(c) = left.next() else { break };
        parts.last_mut()?.push(c);
        g.accept(c.encode_utf8(&mut [0; 4]).as_bytes());
        if g.ways.is_empty() {
            return None;
        }
        rest = left.as_str();
    }
    parts.retain(|p| !p.is_empty());
    Some(parts)
}

/// Reads the notation: the rules, in any order.
struct Reader<'a> {
    rest: Peekable<Chars<'a>>,
    /// How many parentheses are open.
    depth: usize,
    nodes: Vec<Node>,
    rules: Vec<Option<Id>>,
    names: HashMap<String, usize>,
}

impl Reader<'_> {
    fn read(&mut self) -> Option<()> {
        self.space(true);
        while self.rest.peek().is_some() {
            let rule = self.name()?;
            self.space(false);
            for c in "::=".chars() {
                self.expect(c)?;
            }
            self.space(true);
            let body = self.alternatives(false)?;
            *self.rules.get_mut(rule)? = Some(body);
            if !matches!(self.rest.peek(), None | Some('\n' | '\r')) {
                return None;
            }
            self.space(true);
        }
        Some(())
    }

    fn expect(&mut self, c: char) -> Option<()> {
        self.rest.next_if_eq(&c).map(|_| ())
    }

    /// Skips spaces and comments; line breaks too where a rule may go on over them.
    fn space(&mut self, lines: bool) {
        while let Some(c) = self.rest.peek() {
            match c {
                ' ' | '\t' => {
                    self.rest.next();
                }
                '\n' | '\r' if lines => {
                    self.rest.next();
                }
                '#' => while self.rest.next_if(|c| !matches!(c, '\n' | '\r')).is_some() {},
                _ => break,
            }
        }
    }

    /// The place of the rule with the name that stands here.
    fn name(&mut self) -> Option<usize> {
        let mut name = String::new();
        while let Some(c) = self
            .rest
            .next_if(|c| c.is_ascii_alphanumeric() || *c == '-')
        {
            name.push(c);
        }
        if name.is_empty() {
            return None;
        }
        let next = self.rules.len();
        let place = *self.names.entry(name).or_insert(next);
        if place == next {
            self.rules.push(None);
        }
        Some(place)
    }

    fn add(&mut self, node: Node) -> Id {
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn alternatives(&mut self, inside: bool) -> Option<Id> {
        let mut any = vec![self.sequence(inside)?];
        while self.expect('|').is_some() {
            self.space(true);
            any.push(self.sequence(inside)?);
        }
        Some(match any.as_slice() {
            [one] => *one,
            _ => self.add(Node::Any(any)),
        })
    }

    /// `inside`: within parentheses, where a line break ends nothing.
    fn sequence(&mut self, inside: bool) -> Option<Id> {
        let mut all: Vec<Id> = Vec::new();
        while let Some(&c) = self.rest.peek() {
            match c {
                '"' => {
                    self.rest.next();
                    let mut text = Vec::new();
                    while self.expect('"').is_none() {
                        let c = self.character()?;
                        text.push(self.add(Node::One {
                            ranges: vec![(c, c)],
                            not: false,
                        }));
                    }
                    all.push(self.add(Node::All(text)));
                }
                '[' => {
                    self.rest.next();
                    let not = self.expect('^').is_some();
                    let mut ranges = Vec::new();
                    while self.expect(']').is_none() {
                        let from = self.character()?;
                        let to = if self.expect('-').is_none() {
                            from
                        } else if self.rest.peek() == Some(&']') {
                            // A `-` at the end stands for itself.
                            ranges.push(('-', '-'));
                            from
                        } else {
                            self.character()?
                        };
                        ranges.push((from, to));
                    }
                    if ranges.is_empty() {
                        // No character at all, or any: llama.cpp takes both for nothing.
                        return None;
                    }
                    all.push(self.add(Node::One { ranges, not }));
                }
                '(' if self.depth < DEEPEST => {
                    self.rest.next();
                    self.depth += 1;
                    self.space(true);
                    let group = self.alternatives(true)?;
                    self.expect(')')?;
                    self.depth -= 1;
                    all.push(group);
                }
                '*' | '+' | '?' | '{' => {
                    self.rest.next();
                    let (least, most) = match c {
                        '*' => (0, None),
                        '+' => (1, None),
                        '?' => (0, Some(1)),
                        _ => self.bounds(inside)?,
                    };
                    let part = all.pop()?;
                    all.push(self.add(Node::Repeat { part, least, most }));
                }
                c if c.is_ascii_alphanumeric() || c == '-' => {
                    let rule = self.name()?;
                    all.push(self.add(Node::Rule(rule)));
                }
                _ => break,
            }
            self.space(inside);
        }
        Some(self.add(Node::All(all)))
    }

    /// What follows the `{` of a repetition. `inside`: as for [`Reader::sequence`].
    fn bounds(&mut self, inside: bool) -> Option<(u32, Option<u32>)> {
        self.space(inside);
        let least = self.number()?;
        self.space(inside);
        if self.expect('}').is_some() {
            return Some((least, Some(least)));
        }
        self.expect(',')?;
        self.space(inside);
        if self.expect('}').is_some() {
            return Some((least, None));
        }
        let most = self.number()?;
        self.space(inside);
        self.expect('}')?;
        // At most fewer than at least: llama.cpp counts the difference down past zero.
        (least <= most).then_some((least, Some(most)))
    }

    fn number(&mut self) -> Option<u32> {
        let mut digits = String::new();
        while let Some(c) = self.rest.next_if(char::is_ascii_digit) {
            digits.push(c);
        }
        digits.parse().ok()
    }

    /// One character of a text or a set, with its escapes.
    fn character(&mut self) -> Option<char> {
        let c = self.rest.next()?;
        if c != '\\' {
            return Some(c);
        }
        let hex = |reader: &mut Self, digits: u32| {
            let mut code = 0;
            for _ in 0..digits {
                code = code * 16 + reader.rest.next()?.to_digit(16)?;
            }
            char::from_u32(code)
        };
        match self.rest.next()? {
            'x' => hex(self, 2),
            'u' => hex(self, 4),
            'U' => hex(self, 8),
            't' => Some('\t'),
            'r' => Some('\r'),
            'n' => Some('\n'),
            c @ ('\\' | '"' | '[' | ']') => Some(c),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grammar like the core's (`jarvis-agent`, `action_gbnf_for`), on a screen with rows 1
    /// to 12.
    const ACTIONS: &str = r#"root ::= "{" "\"action\"" ":" action "}"
action ::= tap | type | open-app | press-home # a comment
tap ::= "\"tap\"" ",\"element\":" element
type ::= "\"type\"" ",\"element\":" element ",\"text\":" string ( ",\"submit\":" boolean )?
open-app ::= "\"open_app\"" ",\"app\":" string
press-home ::= "\"press_home\""
element ::= [1-9] | "1" [0-2]
boolean ::= "true" | "false"
string ::= "\"" char{0,200} "\""
char ::= [^"\\\x7F\x00-\x1F] | "\\" (["\\/bfnrt] | "u" [0-9a-fA-F]{4})
"#;

    /// What is forced and what is written, in turns.
    fn dialogue(grammar: &str, writes: &[&str]) -> Vec<String> {
        let mut g = Forced::new(grammar).unwrap();
        let mut out = vec![g.take()];
        for w in writes {
            g.accept(w.as_bytes());
            out.push(g.take());
        }
        out
    }

    #[test]
    fn a_model_only_writes_what_it_has_a_choice_about() {
        let forced = |writes: &[&str]| dialogue(ACTIONS, writes);
        assert_eq!(
            forced(&["tap", "7"]),
            [r#"{"action":""#, r#"","element":"#, "}"]
        );
        // 1 can go on to 12: whether it does is the model's choice.
        assert_eq!(
            forced(&["tap", "1", "}"]),
            [r#"{"action":""#, r#"","element":"#, "", ""]
        );
        assert_eq!(
            forced(&["tap", "1", "2"]),
            [r#"{"action":""#, r#"","element":"#, "", "}"]
        );
        // `t` alone is a tap or a type.
        assert_eq!(
            forced(&["t", "y", "4", "see you", "\"", ",", "t"]),
            [
                r#"{"action":""#,
                "",
                r#"pe","element":"#,
                r#","text":""#,
                "",
                "",
                r#""submit":"#,
                "rue}"
            ]
        );
        assert_eq!(forced(&["press"]), [r#"{"action":""#, r#"_home"}"#]);
        assert_eq!(
            forced(&["o", "Maps\\u00", "e9\""]),
            [r#"{"action":""#, r#"pen_app","app":""#, "", "}"]
        );
    }

    #[test]
    fn a_reply_is_split_into_what_the_model_is_asked_for() {
        for (reply, asked) in [
            (r#"{"action":"tap","element":7}"#, Some(vec!["ta", "7"])),
            // Whether 1 goes on is asked too.
            (r#"{"action":"tap","element":1}"#, Some(vec!["ta", "1}"])),
            (
                r#"{"action":"open_app","app":"Maps"}"#,
                Some(vec!["o", "Maps\""]),
            ),
            (r#"{"action":"tap","element":13}"#, None),
            (r#"{ "action":"tap","element":7}"#, None),
        ] {
            let parts = asked_for(ACTIONS, reply);
            let parts: Option<Vec<&str>> = parts
                .as_ref()
                .map(|p| p.iter().map(String::as_str).collect());
            assert_eq!(parts, asked, "{reply}");
        }
        assert_eq!(asked_for("yes|no", "yes"), None);
    }

    #[test]
    fn half_a_character_is_waited_for() {
        let mut g = Forced::new("root ::= \"[\" [^\\]] \"]\" \"!\"").unwrap();
        assert_eq!(g.take(), "[");
        for byte in "é".bytes().take(1) {
            g.accept(&[byte]);
            assert_eq!(g.take(), "");
        }
        g.accept(&"é".as_bytes()[1..]);
        assert_eq!(g.take(), "]!");
    }

    /// What does not follow the grammar, or cannot be followed, forces nothing any more.
    #[test]
    fn nothing_is_forced_where_the_grammar_is_not_understood() {
        for (g, said) in [
            // Not in the grammar; then no text at all.
            (ACTIONS, "tip"),
            (ACTIONS, "\u{0}"),
            // Refers to itself before any character.
            ("root ::= root \"a\"", ""),
            ("root ::= (\"\")* \"a\"", ""),
            // A rule that is nowhere.
            ("root ::= other", ""),
        ] {
            let mut g = Forced::new(g).unwrap();
            g.take();
            g.accept(said.as_bytes());
            assert_eq!(g.take(), "", "{said}");
            g.accept(b"\xFF\xFF");
            assert_eq!(g.take(), "", "{said}");
        }
        for g in [
            "",
            "other ::= \"a\"",
            "root ::= \"a",
            "root ::= [a",
            "root ::= (\"a\"",
            "root ::= \"a\")",
            "root ::= \"\\q\"",
            "root ::= \"a\"{1",
            "root ::= \"a\"{99999999999}",
            "root ::= \"a\"{3,1}",
            "root ::= # a comment ends here:\r\"a\"{3,1}",
            "root ::= (\"a\"{3 # }\n, 1})",
            "root ::= *",
            "root ::= .",
            "root ::= <[12]>",
            "root ::= [] \"a\"",
            "root ::= [^] \"a\"",
            "root = \"a\"",
            "root ::= \"a\" other ::= \"b\"",
        ] {
            let reason = Forced::new(g).err();
            assert!(reason.is_some_and(|r| !r.is_empty()), "{g}");
        }
    }

    #[test]
    fn a_rule_that_comes_back_to_itself_is_found_behind_what_can_be_empty() {
        let loops = |g: &str| Forced::new(g).unwrap().loops();
        for g in [
            "root ::= root \"a\"",
            "root ::= a\na ::= x a \"c\" | \"b\"\nx ::= y y\ny ::= \"q\"?",
            "root ::= \"x\" a\na ::= (\"q\"* | \"r\") \"\" a \"c\" | \"b\"",
            "root ::= \"x\" | a\na ::= b{0,3}\nb ::= (\"q\"? a \"c\")+",
            "root ::= [a] unused\nunused ::= (\"b\" | (unused))",
        ] {
            assert!(loops(g), "{g}");
        }
        for g in [
            ACTIONS,
            // Behind a character it is no loop: brackets in brackets.
            "root ::= \"[\" root? \"]\"",
            "root ::= v\nv ::= o | \"1\"\no ::= \"{\" ( v ( \",\" v )* )? \"}\"",
            "root ::= x x y\nx ::= y?\ny ::= \"a\"? \"b\"? root2\nroot2 ::= \"c\" root",
            "root ::= ((\"a\"?) (\"b\"?))* \"c\"",
            // Neither does a rule that is nowhere.
            "root ::= other \"a\"",
        ] {
            assert!(!loops(g), "{g}");
        }
    }

    #[test]
    fn repetitions_and_line_breaks_are_read() {
        for (g, forced) in [
            ("root ::= \"ab\"{3} \"c\"?", "ababab"),
            ("root ::= \"ab\"{ 2 , } \"c\"", "abab"),
            ("root ::= \"ab\"{2,2} \"c\"{0,0} \"d\"+", "ababd"),
            ("root ::= (\n \"a\" | # one\n \"a\" \"b\" )\n\n", "a"),
            ("root ::=\n  x x\nx ::= \"\\x41\\u0042\\n\"\n", "AB\nAB\n"),
            ("x ::= \"no\"\nroot ::= x\nx ::= \"yes\"", "yes"),
            ("root ::= [a] [a-a] [^a]", "aa"),
            ("root ::= [aa] [a-]", "a"),
        ] {
            assert_eq!(Forced::new(g).unwrap().take(), forced, "{g}");
        }
    }

    /// A random grammar, as something that can be written out and written with.
    enum Part {
        Text(&'static str),
        Class(&'static str),
        All(Vec<Part>),
        Any(Vec<Part>),
        Repeat(Box<Part>, u32, u32),
    }

    /// Below `n`, by a multiplicative generator: the same numbers in every run.
    fn below(seed: &mut u64, n: u64) -> u64 {
        *seed = seed
            .wrapping_mul(0x5851_F42D_4C95_7F2D)
            .wrapping_add(0x1405_7B7E_F767_814F);
        (*seed >> 33) % n
    }

    impl Part {
        fn random(seed: &mut u64, depth: u32) -> Self {
            let some = |seed: &mut u64| {
                (0..1 + below(seed, 3))
                    .map(|_| Part::random(seed, depth - 1))
                    .collect()
            };
            match below(seed, if depth == 0 { 2 } else { 6 }) {
                0 => Part::Text(["a", "ab", "b", "ba\"", "\\", ""][below(seed, 6) as usize]),
                1 => Part::Class(["a", "ab", "cd]", "a"][below(seed, 4) as usize]),
                2 | 3 => Part::All(some(seed)),
                4 => Part::Any(some(seed)),
                _ => {
                    let least = below(seed, 3) as u32;
                    let most = least + below(seed, 3) as u32;
                    Part::Repeat(Box::new(Part::random(seed, depth - 1)), least, most)
                }
            }
        }

        /// In llama.cpp's notation.
        fn notation(&self) -> String {
            let list = |parts: &[Part], between: &str| {
                let parts: Vec<String> = parts.iter().map(Part::notation).collect();
                format!("({})", parts.join(between))
            };
            match self {
                Part::Text(t) => {
                    format!("\"{}\"", t.replace('\\', "\\\\").replace('"', "\\\""))
                }
                Part::Class(t) => format!("[{}]", t.replace(']', "\\]")),
                Part::All(parts) => list(parts, " "),
                Part::Any(parts) => list(parts, " | "),
                Part::Repeat(part, least, most) => {
                    format!("{}{{{least},{most}}}", part.notation())
                }
            }
        }

        fn write(&self, seed: &mut u64, out: &mut String) {
            match self {
                Part::Text(t) => out.push_str(t),
                Part::Class(t) => {
                    let at = below(seed, t.len() as u64) as usize;
                    out.extend(t.chars().nth(at));
                }
                Part::All(parts) => parts.iter().for_each(|p| p.write(seed, out)),
                Part::Any(parts) => {
                    parts[below(seed, parts.len() as u64) as usize].write(seed, out)
                }
                Part::Repeat(part, least, most) => {
                    let times = least + below(seed, u64::from(most - least) + 1) as u32;
                    (0..times).for_each(|_| part.write(seed, out));
                }
            }
        }
    }

    /// Whatever can be written goes on with what is said to be forced, at every point of it;
    /// and where nothing is forced, something else was written there or the text could end.
    #[test]
    fn what_is_forced_stands_in_every_text_the_grammar_can_write() {
        let mut seed = 1;
        let (mut took, mut free, mut gave_up) = (0, 0, 0);
        for _ in 0..600 {
            let grammar = Part::random(&mut seed, 4);
            let notation = format!("root ::= {}", grammar.notation());
            let texts: Vec<String> = (0..60)
                .map(|_| {
                    let mut text = String::new();
                    grammar.write(&mut seed, &mut text);
                    text
                })
                .filter(|t| t.len() < 60)
                .collect();
            'texts: for text in &texts {
                let mut g = Forced::new(&notation).unwrap_or_else(|e| panic!("{notation}: {e}"));
                let mut at = 0;
                loop {
                    let forced = g.take();
                    assert!(
                        text[at..].starts_with(&forced),
                        "{notation} writes {text:?}, forced at {at}: {forced:?}"
                    );
                    took += usize::from(!forced.is_empty());
                    at += forced.len();
                    let Some(next) = text[at..].chars().next() else {
                        break;
                    };
                    free += 1;
                    g.accept(next.to_string().as_bytes());
                    if g.ways.is_empty() {
                        // `(a{2,4}){2,4}` is an `a` in more and more ways.
                        gave_up += 1;
                        continue 'texts;
                    }
                    at += next.len_utf8();
                }
                // The end is one of the ways there.
                assert!(
                    g.open().is_some_and(|(_, can_end)| can_end),
                    "{notation} {text:?}"
                );
            }
        }
        assert!(
            took > 5_000 && free > 5_000 && gave_up < 200,
            "{took} forced, {free} free, {gave_up} given up"
        );
    }

    /// Thousands of brackets: neither following them nor letting them go uses up the stack.
    #[test]
    fn deep_nesting_does_not_use_up_the_stack() {
        let deep = 200_000;
        let run = move || {
            let mut g = Forced::new("root ::= \"[\" root? \"]\"").unwrap();
            for _ in 0..deep / 100 {
                g.accept("[".repeat(100).as_bytes());
            }
            g.accept(b"]");
            assert_eq!(g.take().len(), LONGEST);
        };
        let small = std::thread::Builder::new().stack_size(128 * 1024);
        small.spawn(run).unwrap().join().unwrap();
    }
}
