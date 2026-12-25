//! The core's GBNF grammars, read and followed: which texts one allows, and random texts it
//! can write.
//!
//! It reads as much of the notation as the core uses. What llama.cpp does with the same text was
//! checked with llama.cpp itself (docs/MODEL-EVAL.md, *Schema and grammar*).

#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::{BTreeMap, BTreeSet};

/// Chance: a number below the one given (0 for 0).
pub type Below<'a> = &'a mut dyn FnMut(usize) -> usize;
/// A caller's own words for a rule ([`Grammar::write_with`]).
pub type Instead<'a> = &'a mut dyn FnMut(&str, &str) -> Option<String>;

#[derive(Debug, Clone)]
enum Node {
    Text(Vec<char>),
    /// Ranges, and whether everything but them is meant.
    Class(Vec<(char, char)>, bool),
    Rule(String),
    Seq(Vec<Node>),
    Alt(Vec<Node>),
    /// At least, at most.
    Repeat(Box<Node>, usize, Option<usize>),
}

/// A grammar as the core writes it, one rule a line.
pub struct Grammar {
    rules: BTreeMap<String, Node>,
    /// Rules to go through at least until a rule is written out.
    depth: BTreeMap<String, usize>,
}

struct Reader<'a> {
    s: &'a [char],
    i: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.s.get(self.i) == Some(&' ') {
            self.i += 1;
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.space();
        self.s.get(self.i).copied()
    }

    /// One character of a text or a class, with its escapes.
    fn escaped(&mut self) -> char {
        let c = self.s[self.i];
        self.i += 1;
        if c != '\\' {
            return c;
        }
        let e = self.s[self.i];
        self.i += 1;
        match e {
            'x' => {
                let hex: String = self.s[self.i..self.i + 2].iter().collect();
                self.i += 2;
                char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap()
            }
            'n' => '\n',
            '"' | '\\' | ']' | '[' => e,
            other => panic!("escape \\{other}"),
        }
    }

    fn alternatives(&mut self) -> Node {
        let mut out = vec![self.sequence()];
        while self.peek() == Some('|') {
            self.i += 1;
            out.push(self.sequence());
        }
        if out.len() == 1 {
            out.remove(0)
        } else {
            Node::Alt(out)
        }
    }

    fn sequence(&mut self) -> Node {
        let mut out = Vec::new();
        while let Some(c) = self.peek() {
            let node = match c {
                '|' | ')' => break,
                '"' => {
                    self.i += 1;
                    let mut text = Vec::new();
                    while self.s[self.i] != '"' {
                        text.push(self.escaped());
                    }
                    self.i += 1;
                    Node::Text(text)
                }
                '[' => {
                    self.i += 1;
                    let not = self.s[self.i] == '^';
                    self.i += usize::from(not);
                    let mut ranges = Vec::new();
                    while self.s[self.i] != ']' {
                        let from = self.escaped();
                        let to = if self.s[self.i] == '-' && self.s[self.i + 1] != ']' {
                            self.i += 1;
                            self.escaped()
                        } else {
                            from
                        };
                        ranges.push((from, to));
                    }
                    self.i += 1;
                    Node::Class(ranges, not)
                }
                '(' => {
                    self.i += 1;
                    let inner = self.alternatives();
                    assert_eq!(self.peek(), Some(')'));
                    self.i += 1;
                    inner
                }
                c if c.is_ascii_alphanumeric() => {
                    let from = self.i;
                    while self
                        .s
                        .get(self.i)
                        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == '-')
                    {
                        self.i += 1;
                    }
                    Node::Rule(self.s[from..self.i].iter().collect())
                }
                other => panic!("{other:?} in the grammar"),
            };
            out.push(self.repeated(node));
        }
        if out.len() == 1 {
            out.remove(0)
        } else {
            Node::Seq(out)
        }
    }

    fn repeated(&mut self, node: Node) -> Node {
        let (min, max) = match self.s.get(self.i) {
            Some('?') => (0, Some(1)),
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('{') => {
                let end = self.i + self.s[self.i..].iter().position(|c| *c == '}').unwrap();
                let inside: String = self.s[self.i + 1..end].iter().collect();
                self.i = end;
                match inside.split_once(',') {
                    None => (inside.parse().unwrap(), Some(inside.parse().unwrap())),
                    Some((a, "")) => (a.parse().unwrap(), None),
                    Some((a, b)) => (a.parse().unwrap(), Some(b.parse().unwrap())),
                }
            }
            _ => return node,
        };
        self.i += 1;
        Node::Repeat(Box::new(node), min, max)
    }
}

impl Grammar {
    /// Reads `text`; a mistake in it is a panic, as in the test that asks.
    pub fn read(text: &str) -> Grammar {
        let mut rules = BTreeMap::new();
        for line in text.lines() {
            let (name, body) = line.split_once(" ::= ").unwrap();
            let s: Vec<char> = body.chars().collect();
            let mut r = Reader { s: &s, i: 0 };
            let node = r.alternatives();
            assert_eq!(r.i, s.len(), "{line}");
            assert!(rules.insert(name.to_owned(), node).is_none(), "{name}");
        }
        let mut g = Grammar {
            rules,
            depth: BTreeMap::new(),
        };
        // Every rule that can be written out gets its depth; the others are a mistake.
        while g.depth.len() < g.rules.len() {
            let found: Vec<(String, usize)> = g
                .rules
                .iter()
                .filter(|(name, _)| !g.depth.contains_key(*name))
                .filter_map(|(name, node)| Some((name.clone(), 1 + g.depth_of(node)?)))
                .collect();
            assert!(!found.is_empty(), "a rule is missing or never ends");
            g.depth.extend(found);
        }
        g
    }

    fn depth_of(&self, node: &Node) -> Option<usize> {
        match node {
            Node::Text(_) | Node::Class(..) | Node::Repeat(_, 0, _) => Some(0),
            Node::Rule(name) => {
                assert!(self.rules.contains_key(name), "no rule {name}");
                self.depth.get(name).copied()
            }
            Node::Seq(parts) => parts
                .iter()
                .map(|p| self.depth_of(p))
                .try_fold(0, |a, b| Some(a.max(b?))),
            Node::Alt(parts) => parts.iter().filter_map(|p| self.depth_of(p)).min(),
            Node::Repeat(inner, ..) => self.depth_of(inner),
        }
    }

    /// Writes a random text the grammar allows. `below` gives a number below the one it gets.
    pub fn write(&self, below: Below<'_>) -> String {
        self.write_with(below, &mut |_, _| None)
    }

    /// The same with words of the caller's for some rules: `instead` gets a rule's name and what
    /// is written so far, and gives a text of that rule or `None`.
    pub fn write_with(&self, below: Below<'_>, instead: Instead<'_>) -> String {
        let mut out = String::new();
        self.write_node(&self.rules["root"], below, instead, 0, &mut out);
        out
    }

    fn write_node(
        &self,
        node: &Node,
        r: Below<'_>,
        instead: Instead<'_>,
        depth: usize,
        out: &mut String,
    ) {
        // Deep inside nested arguments, or long enough: the way that ends soonest.
        let ending = depth > 12 || out.len() > 800;
        match node {
            Node::Text(t) => out.extend(t),
            Node::Class(ranges, not) => out.push(pick(ranges, *not, r)),
            Node::Rule(name) => match instead(name, out) {
                Some(text) => out.push_str(&text),
                None => self.write_node(&self.rules[name], r, instead, depth + 1, out),
            },
            Node::Seq(parts) => {
                for p in parts {
                    self.write_node(p, r, instead, depth, out);
                }
            }
            Node::Alt(parts) => {
                let p = if ending {
                    parts
                        .iter()
                        .min_by_key(|p| self.depth_of(p).unwrap())
                        .unwrap()
                } else {
                    &parts[r(parts.len())]
                };
                self.write_node(p, r, instead, depth, out);
            }
            Node::Repeat(inner, min, max) => {
                let most = max.unwrap_or(usize::MAX);
                let more = match r(10) {
                    _ if ending => 0,
                    0 => 0,
                    1 => most - min,
                    _ => r(9),
                };
                for _ in 0..min + more.min(most - min).min(300) {
                    self.write_node(inner, r, instead, depth, out);
                }
            }
        }
    }

    /// Whether the grammar allows `text`.
    pub fn allows(&self, text: &str) -> bool {
        let s: Vec<char> = text.chars().collect();
        self.ends(&self.rules["root"], &s, 0).contains(&s.len())
    }

    /// Where `node` can end when it starts at `at`.
    fn ends(&self, node: &Node, s: &[char], at: usize) -> BTreeSet<usize> {
        match node {
            Node::Text(t) => {
                let end = at + t.len();
                (s.get(at..end) == Some(t))
                    .then_some(end)
                    .into_iter()
                    .collect()
            }
            Node::Class(ranges, not) => s
                .get(at)
                .filter(|c| in_ranges(ranges, **c) != *not)
                .map(|_| at + 1)
                .into_iter()
                .collect(),
            Node::Rule(name) => self.ends(&self.rules[name], s, at),
            Node::Seq(parts) => parts.iter().fold(BTreeSet::from([at]), |from, p| {
                from.into_iter().flat_map(|i| self.ends(p, s, i)).collect()
            }),
            Node::Alt(parts) => parts.iter().flat_map(|p| self.ends(p, s, at)).collect(),
            Node::Repeat(inner, min, max) => {
                let mut reached = BTreeSet::from([at]);
                let mut out = if *min == 0 {
                    reached.clone()
                } else {
                    BTreeSet::new()
                };
                let mut n = 0;
                while !reached.is_empty() && max.is_none_or(|m| n < m) {
                    n += 1;
                    reached = reached
                        .iter()
                        .flat_map(|i| self.ends(inner, s, *i))
                        .filter(|i| !out.contains(i))
                        .collect();
                    if n >= *min {
                        out.extend(&reached);
                    }
                }
                out
            }
        }
    }
}

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges.iter().any(|(a, b)| (*a..=*b).contains(&c))
}

fn pick(ranges: &[(char, char)], not: bool, r: Below<'_>) -> char {
    if not {
        // What people write, and what could be taken for something else.
        const ANY: &str =
            "aeinorstlüßéñ你好हि🙂 .,;:!?'`/()[]{}<>|=+-_#*@&0123456789\u{a0}\u{2028}";
        let all: Vec<char> = ANY.chars().filter(|c| !in_ranges(ranges, *c)).collect();
        return all[r(all.len())];
    }
    let (a, b) = ranges[r(ranges.len())];
    let span = u32::from(b) - u32::from(a) + 1;
    char::from_u32(u32::from(a) + u32::try_from(r(span as usize)).unwrap()).unwrap()
}
