//! The prompt, the JSON schema, the GBNF grammar and the parser accept the same replies.
//!
//! The grammar's own text is read here and followed: it writes random replies, each of which
//! the parser has to read as exactly the action it spells, and it is asked whether it allows
//! a given one. What `jarvis-llm` and a llama.cpp server do with the same text was checked
//! with llama.cpp itself (docs/MODEL-EVAL.md, *Schema and grammar*).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use common::schema_allows;
use jarvis_agent::{
    action_examples, action_gbnf_for, action_json_schema_for, action_names, parse_model_output,
    system_prompt, Numbers, Offer, ParseError,
};
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::{Action, Direction};
use serde::de::{Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

// ------------------------------------------------------------------------------------------
// GBNF, as far as the core uses it.
// ------------------------------------------------------------------------------------------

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

struct Grammar {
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
    fn read(text: &str) -> Grammar {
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

    /// Writes a random text the grammar allows.
    fn write(&self, r: &mut Rng) -> String {
        let mut out = String::new();
        self.write_node(&self.rules["root"], r, 0, &mut out);
        out
    }

    fn write_node(&self, node: &Node, r: &mut Rng, depth: usize, out: &mut String) {
        // Deep inside nested arguments, or long enough: the way that ends soonest.
        let ending = depth > 12 || out.len() > 800;
        match node {
            Node::Text(t) => out.extend(t),
            Node::Class(ranges, not) => out.push(pick(ranges, *not, r)),
            Node::Rule(name) => self.write_node(&self.rules[name], r, depth + 1, out),
            Node::Seq(parts) => {
                for p in parts {
                    self.write_node(p, r, depth, out);
                }
            }
            Node::Alt(parts) => {
                let p = if ending {
                    parts
                        .iter()
                        .min_by_key(|p| self.depth_of(p).unwrap())
                        .unwrap()
                } else {
                    &parts[below(r, parts.len())]
                };
                self.write_node(p, r, depth, out);
            }
            Node::Repeat(inner, min, max) => {
                let most = max.unwrap_or(usize::MAX);
                let more = match below(r, 10) {
                    _ if ending => 0,
                    0 => 0,
                    1 => most - min,
                    _ => below(r, 9),
                };
                for _ in 0..min + more.min(most - min).min(300) {
                    self.write_node(inner, r, depth, out);
                }
            }
        }
    }

    /// Whether the grammar allows `text`.
    fn allows(&self, text: &str) -> bool {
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

fn below(r: &mut Rng, n: usize) -> usize {
    usize::try_from(r.below(n as u64)).unwrap()
}

fn in_ranges(ranges: &[(char, char)], c: char) -> bool {
    ranges.iter().any(|(a, b)| (*a..=*b).contains(&c))
}

fn pick(ranges: &[(char, char)], not: bool, r: &mut Rng) -> char {
    if not {
        // What people write, and what could be taken for something else.
        const ANY: &str =
            "aeinorstlüßéñ你好हि🙂 .,;:!?'`/()[]{}<>|=+-_#*@&0123456789\u{a0}\u{2028}";
        let all: Vec<char> = ANY.chars().filter(|c| !in_ranges(ranges, *c)).collect();
        return all[below(r, all.len())];
    }
    let (a, b) = ranges[below(r, ranges.len())];
    let span = u32::from(b) - u32::from(a) + 1;
    char::from_u32(u32::from(a) + u32::try_from(below(r, span as usize)).unwrap()).unwrap()
}

// ------------------------------------------------------------------------------------------
// JSON with its order and its duplicate keys, and what a reply spells.
// ------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Ordered {
    Object(Vec<(String, Ordered)>),
    List(Vec<Ordered>),
    Other(Value),
}

impl<'de> Deserialize<'de> for Ordered {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Ordered;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("JSON")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Ordered, A::Error> {
                let mut out = Vec::new();
                while let Some(pair) = m.next_entry()? {
                    out.push(pair);
                }
                Ok(Ordered::Object(out))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut s: A) -> Result<Ordered, A::Error> {
                let mut out = Vec::new();
                while let Some(v) = s.next_element()? {
                    out.push(v);
                }
                Ok(Ordered::List(out))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Ordered, E> {
                Ok(Ordered::Other(v.into()))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Ordered, E> {
                Ok(Ordered::Other(v.into()))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Ordered, E> {
                Ok(Ordered::Other(v.into()))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Ordered, E> {
                Ok(Ordered::Other(v.into()))
            }
            fn visit_str<E>(self, v: &str) -> Result<Ordered, E> {
                Ok(Ordered::Other(v.into()))
            }
            fn visit_unit<E>(self) -> Result<Ordered, E> {
                Ok(Ordered::Other(Value::Null))
            }
        }
        d.deserialize_any(V)
    }
}

impl Ordered {
    fn read(text: &str) -> Ordered {
        serde_json::from_str(text).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    fn pairs(&self) -> &[(String, Ordered)] {
        match self {
            Ordered::Object(p) => p,
            _ => &[],
        }
    }

    fn get(&self, key: &str) -> Option<&Ordered> {
        self.pairs().iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn keys(&self) -> Vec<&str> {
        self.pairs().iter().map(|(k, _)| k.as_str()).collect()
    }

    fn text(&self) -> Option<&str> {
        match self {
            Ordered::Other(v) => v.as_str(),
            _ => None,
        }
    }

    fn number(&self) -> Option<u64> {
        match self {
            Ordered::Other(v) => v.as_u64(),
            _ => None,
        }
    }

    /// One key twice in one object.
    fn repeats_a_key(&self) -> bool {
        match self {
            Ordered::Object(p) => {
                let keys: BTreeSet<&str> = p.iter().map(|(k, _)| k.as_str()).collect();
                keys.len() < p.len() || p.iter().any(|(_, v)| v.repeats_a_key())
            }
            Ordered::List(l) => l.iter().any(Ordered::repeats_a_key),
            Ordered::Other(_) => false,
        }
    }
}

/// The action a canonical reply spells, read by its keys alone.
fn spelled(v: &Value) -> Action {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
    let number = |k: &str| v[k].as_u64();
    let element = v["element"].as_u64().map(|n| u32::try_from(n).unwrap());
    let direction = || match v["direction"].as_str().unwrap() {
        "up" => Direction::Up,
        "down" => Direction::Down,
        "left" => Direction::Left,
        _ => Direction::Right,
    };
    match v["action"].as_str().unwrap() {
        "tap" => Action::Tap {
            element: element.unwrap(),
        },
        "long_press" => Action::LongPress {
            element: element.unwrap(),
            duration_ms: number("duration_ms").unwrap_or(800),
        },
        "type" => Action::Type {
            element: Some(element.unwrap()),
            // Line breaks (and other control characters) of a text to type are spaces.
            text: if text("text").contains(breaks) {
                let parts = text("text");
                let parts: Vec<&str> = parts
                    .split(breaks)
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .collect();
                parts.join(" ")
            } else {
                text("text")
            },
            submit: v["submit"].as_bool().unwrap_or(false),
        },
        "clear" => Action::Clear {
            element: element.unwrap(),
        },
        "scroll" => Action::Scroll {
            direction: direction(),
            element,
        },
        "swipe" => Action::Swipe {
            direction: direction(),
            element,
        },
        "tap_point" => Action::TapPoint {
            x: v["x"].as_f64().unwrap(),
            y: v["y"].as_f64().unwrap(),
        },
        "press_home" => Action::PressHome,
        "open_app" => Action::OpenApp { app: text("app") },
        "open_url" => Action::OpenUrl { url: text("url") },
        "wait" => Action::Wait {
            ms: number("ms").unwrap_or(1_000),
        },
        "call_tool" => Action::CallTool {
            name: text("name"),
            args: v
                .get("args")
                .cloned()
                .unwrap_or_else(|| Value::Object(serde_json::Map::new())),
        },
        "ask_user" => Action::AskUser {
            question: text("question"),
        },
        "look" => Action::Look,
        "done" => Action::Done {
            summary: text("summary"),
        },
        "fail" => Action::Fail {
            reason: text("reason"),
        },
        other => panic!("{other}"),
    }
}

fn breaks(c: char) -> bool {
    c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')
}

/// Equal, with a number that keeps its written form as text (`"5.00"`) equal to the number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|other| same(v, other)))
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Number(a), Value::Number(b)) => close(a.as_f64(), b.as_f64()),
        (Value::String(a), Value::Number(b)) => close(a.parse().ok(), b.as_f64()),
        _ => a == b,
    }
}

/// The same number: `serde_json` reads long fractions with an error in the last place.
fn close(a: Option<f64>, b: Option<f64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() <= a.abs() * 1e-15)
}

fn same_action(a: &Action, b: &Action) -> bool {
    match (a, b) {
        (
            Action::CallTool { name, args },
            Action::CallTool {
                name: other,
                args: with,
            },
        ) => name == other && same(args, with),
        _ => a == b,
    }
}

// ------------------------------------------------------------------------------------------
// The tests.
// ------------------------------------------------------------------------------------------

/// Requests of every kind: screens with no element, with one, with 9, 10 and 150 (where the
/// numbers get another digit), with the numbers a conversation leaves, and any; with a thought
/// before the action and without.
fn offers() -> Vec<Offer> {
    let text_only = |elements, tools| Offer {
        elements: Numbers::up_to(elements),
        tools,
        vision: false,
        picture: false,
        thought: elements % 2 == 1,
    };
    vec![
        text_only(0, false),
        text_only(1, false),
        text_only(9, true),
        text_only(10, false),
        text_only(150, true),
        Offer {
            elements: Numbers::up_to(14),
            tools: false,
            vision: true,
            picture: false,
            thought: true,
        },
        Offer {
            elements: Numbers::up_to(27),
            tools: true,
            vision: true,
            picture: true,
            thought: false,
        },
        Offer {
            elements: Numbers::of([3, 4, 5, 9, 12, 13, 98, 99, 100, 101, 230]),
            tools: false,
            vision: false,
            picture: false,
            thought: false,
        },
        Offer::any(),
    ]
}

#[test]
fn every_reply_the_grammar_can_write_is_read_as_the_action_it_spells() {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut repeated = 0;
    for (i, offer) in offers().into_iter().enumerate() {
        let g = Grammar::read(&action_gbnf_for(&offer));
        let schema: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
        for seed in 0..700u64 {
            let reply = g.write(&mut Rng::new(seed * 100 + i as u64));
            assert!(g.allows(&reply), "{reply}");
            let v: Value = serde_json::from_str(&reply).unwrap_or_else(|e| panic!("{e}: {reply}"));
            assert!(schema_allows(&schema, &v), "the schema refuses {reply}");
            let read = parse_model_output(&reply);
            if Ordered::read(&reply).repeats_a_key() {
                // JSON has no rule for one argument given twice, and no grammar can count:
                // refused, unless both say the same.
                repeated += 1;
                assert!(
                    matches!(
                        read,
                        Ok(_) | Err(ParseError::ConflictingField { field: "args", .. })
                    ),
                    "{read:?}: {reply}"
                );
                continue;
            }
            let read = read.unwrap_or_else(|e| panic!("{e}: {reply}"));
            let want = spelled(&v);
            assert!(
                same_action(&read.action, &want),
                "{reply}\nread {:?}\nwant {want:?}",
                read.action
            );
            assert_eq!(v.get("thought").is_some(), offer.thought, "{reply}");
            let thought = v["thought"].as_str().unwrap_or_default().trim();
            assert_eq!(read.thought.unwrap_or_default(), thought, "{reply}");
            *seen.entry(want.name().to_owned()).or_default() += 1;
        }
    }
    let names: Vec<&str> = seen.keys().map(String::as_str).collect();
    assert_eq!(names.len(), action_names().len(), "{seen:?}");
    assert!(seen.values().all(|n| *n >= 20), "too few of some: {seen:?}");
    assert!(repeated < 200, "{repeated} replies repeat an argument");
}

/// Replies written by the schema as llama.cpp follows it: the required keys in the order of
/// its text, then some of the optional ones.
#[test]
fn every_reply_the_schema_can_write_is_allowed_by_the_grammar() {
    fn value(schema: &Ordered, r: &mut Rng) -> String {
        if let Some(c) = schema.get("const") {
            return serde_json::to_string(c.text().unwrap()).unwrap();
        }
        if let Some(Ordered::List(one_of)) = schema.get("enum") {
            return serde_json::to_string(one_of[below(r, one_of.len())].text().unwrap()).unwrap();
        }
        match schema.get("type").and_then(Ordered::text).unwrap() {
            "integer" => {
                let limit = |k: &str| schema.get(k).and_then(Ordered::number).unwrap();
                let (min, max) = (limit("minimum"), limit("maximum"));
                let span = usize::try_from(max - min).unwrap() + 1;
                match below(r, 4) {
                    0 => min,
                    1 => max,
                    _ => min + below(r, span) as u64,
                }
                .to_string()
            }
            "number" => ["0", "1", "0.5", "0.0625", "1.0"][below(r, 5)].to_owned(),
            "boolean" => ["true", "false"][below(r, 2)].to_owned(),
            "string" => {
                let longest = schema.get("maxLength").and_then(Ordered::number);
                let text = "Hi \"Anna\",\nsee you 🙂 \\ ".repeat(below(r, 12));
                let text: String = text
                    .chars()
                    .take(longest.map_or(usize::MAX, |n| usize::try_from(n).unwrap()))
                    .collect();
                serde_json::to_string(&text).unwrap()
            }
            "object" => ["{}", r#"{"on":true,"n":-2.5,"l":["a",null]}"#][below(r, 2)].to_owned(),
            other => panic!("{other}"),
        }
    }
    for (i, offer) in offers().into_iter().enumerate() {
        let g = Grammar::read(&action_gbnf_for(&offer));
        let schema = Ordered::read(&action_json_schema_for(&offer));
        let Some(Ordered::List(variants)) = schema.get("oneOf") else {
            panic!("no list of actions")
        };
        for seed in 0..400u64 {
            let mut r = Rng::new(seed * 100 + i as u64);
            let variant = &variants[below(&mut r, variants.len())];
            let Some(Ordered::List(required)) = variant.get("required") else {
                panic!("no required keys")
            };
            let properties = variant.get("properties").unwrap();
            let is_required = |k: &str| required.iter().any(|r| r.text() == Some(k));
            let (first, last): (Vec<&str>, Vec<&str>) =
                properties.keys().into_iter().partition(|k| is_required(k));
            let written: Vec<&str> = first
                .into_iter()
                .chain(last.into_iter().filter(|_| r.chance(50)))
                .collect();
            let mut pairs = Vec::new();
            for k in written {
                pairs.push(format!(
                    "\"{k}\":{}",
                    value(properties.get(k).unwrap(), &mut r)
                ));
            }
            let reply = format!("{{{}}}", pairs.join(","));
            // The schema goes from the first number to the last. The grammar leaves out those
            // between them that name nothing any more, which the session refuses.
            let read = parse_model_output(&reply).unwrap_or_else(|e| panic!("{e}: {reply}"));
            let names_a_row = read.action.element().is_none_or(|n| offer.elements.has(n));
            assert_eq!(g.allows(&reply), names_a_row, "{reply}");
        }
    }
}

/// Found by fuzzing: a model could name an element no screen has. It can only name one that
/// the prompt lists.
#[test]
fn only_elements_of_the_screen_can_be_named() {
    for n in [
        1, 2, 9, 10, 11, 14, 19, 20, 99, 100, 101, 109, 110, 150, 199, 200, 234,
    ] {
        let offer = Offer {
            elements: Numbers::up_to(n),
            ..Offer::any()
        };
        let g = Grammar::read(&action_gbnf_for(&offer));
        let schema: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
        for i in 0..=n + 120 {
            let reply = format!(r#"{{"thought":"","action":"tap","element":{i}}}"#);
            let on_screen = (1..=n).contains(&i);
            assert_eq!(g.allows(&reply), on_screen, "{i} of {n}");
            let v = serde_json::from_str(&reply).unwrap();
            assert_eq!(schema_allows(&schema, &v), on_screen, "{i} of {n}");
        }
        assert!(!g.allows(r#"{"thought":"","action":"tap","element":01}"#));
    }
}

/// In a conversation the numbers count on: some are gone, and later ones came. The grammar
/// allows exactly those in front of the model; the schema everything from the first to the last
/// (`Numbers`), and the session refuses the rest.
#[test]
fn only_the_numbers_a_conversation_left_can_be_named() {
    let given = |numbers: &[u32]| {
        let offer = Offer {
            elements: Numbers::of(numbers.iter().copied()),
            ..Offer::any()
        };
        let schema: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
        (Grammar::read(&action_gbnf_for(&offer)), schema)
    };
    let tap = |i: u32| format!(r#"{{"thought":"","action":"tap","element":{i}}}"#);
    for numbers in [
        vec![7],
        vec![3, 4, 5, 9],
        vec![41, 9, 10, 40, 11, 41],
        (95..=112).chain(200..=201).chain([999, 1_000]).collect(),
    ] {
        let (g, schema) = given(&numbers);
        let last = numbers.iter().max().unwrap();
        let hull = numbers.iter().min().unwrap()..=last;
        for i in 0..=last + 30 {
            assert_eq!(
                g.allows(&tap(i)),
                numbers.contains(&i),
                "{i} of {numbers:?}"
            );
            let v = serde_json::from_str(&tap(i)).unwrap();
            assert_eq!(
                schema_allows(&schema, &v),
                hull.contains(&&i),
                "{i} of {numbers:?}"
            );
        }
    }
    // Every number stays allowed when there are more ranges than a grammar tells apart, and
    // the widest gaps stay closed.
    let scattered: Vec<u32> = (1..=20).map(|i| 3 * i).chain([500, 900]).collect();
    let (g, _) = given(&scattered);
    assert!(scattered.iter().all(|i| g.allows(&tap(*i))));
    assert!(!g.allows(&tap(499)) && !g.allows(&tap(700)));
    assert_eq!(Numbers::of([]), Numbers::up_to(0));
    assert_eq!(Numbers::of([2, 1, 3]), Numbers::up_to(3));
}

/// What would be refused whatever the model writes with it is not offered.
#[test]
fn an_action_that_cannot_be_used_is_not_offered() {
    let names = |offer: Offer| -> Vec<String> {
        let v: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
        let from_schema: Vec<String> = v["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| {
                a["properties"]["action"]["const"]
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .collect();
        let gbnf = action_gbnf_for(&offer);
        let line = gbnf.lines().find(|l| l.starts_with("action ::= ")).unwrap();
        let from_grammar: Vec<String> = line["action ::= ".len()..]
            .split(" | ")
            .map(|r| r.trim_start_matches("act-").replace('-', "_"))
            .collect();
        assert_eq!(from_schema, from_grammar);
        from_schema
    };
    assert_eq!(names(Offer::any()), action_names());
    let nothing = Offer {
        elements: Numbers::up_to(0),
        tools: false,
        vision: false,
        picture: false,
        thought: true,
    };
    assert_eq!(
        names(nothing.clone()),
        [
            "scroll",
            "swipe",
            "press_home",
            "open_app",
            "open_url",
            "wait",
            "ask_user",
            "done",
            "fail"
        ]
    );
    let g = Grammar::read(&action_gbnf_for(&nothing));
    assert!(g.allows(r#"{"thought":"","action":"scroll","direction":"up"}"#));
    assert!(!g.allows(r#"{"thought":"","action":"scroll","direction":"up","element":1}"#));
    let text_only = Offer {
        elements: Numbers::up_to(3),
        ..nothing
    };
    for missing in ["call_tool", "look", "tap_point"] {
        assert!(
            !names(text_only.clone()).iter().any(|n| n == missing),
            "{missing}"
        );
    }
}

/// An example as the prompt shows it: N for the element's number.
fn with_n(example: &str) -> String {
    match example.split_once("\"element\":") {
        Some((before, after)) => format!(
            "{before}\"element\":N{}",
            after.trim_start_matches(char::is_numeric)
        ),
        None => example.to_owned(),
    }
}

/// Every example the model is shown is a reply it may give: with the thought of the prompt's
/// format line in front, grammar and schema allow it as it stands, and the parser reads it
/// once the placeholders are filled in.
#[test]
fn every_example_in_the_prompt_is_a_reply() {
    for vision in [false, true] {
        let prompt = system_prompt(vision);
        let thought = prompt
            .lines()
            .find_map(|l| l.strip_prefix('{')?.split_once(",\"action\":\"<name>\""))
            .map(|(thought, _)| thought)
            .expect("the prompt shows the format");
        let examples: Vec<&str> = prompt
            .lines()
            .filter(|l| l.starts_with("{\"action\":"))
            .collect();
        let offer = Offer {
            elements: Numbers::up_to(17),
            tools: true,
            vision,
            picture: vision,
            thought: true,
        };
        let g = Grammar::read(&action_gbnf_for(&offer));
        let schema: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
        for ex in &examples {
            // N stands for a number of the screen.
            let ex = ex.replace("\"element\":N", "\"element\":17");
            let reply = format!("{{{thought},{}", &ex[1..]);
            assert!(g.allows(&reply), "{reply}");
            assert!(
                schema_allows(&schema, &serde_json::from_str(&reply).unwrap()),
                "{reply}"
            );
            let filled = reply.replace(['<', '>'], "");
            let v: Value = serde_json::from_str(&filled).unwrap();
            assert_eq!(
                parse_model_output(&filled).unwrap().action,
                spelled(&v),
                "{filled}"
            );
        }
        // The list holds what can be used with this model, and nothing else.
        let known = action_examples();
        let known: Vec<String> = known.iter().map(|e| with_n(e)).collect();
        assert!(examples.iter().all(|e| known.iter().any(|k| k == e)));
        let variants = schema["oneOf"].as_array().unwrap().len();
        assert_eq!(examples.len(), variants, "vision {vision}");
    }
}

/// The order of the keys, the thought, the element and the limits are part of the format.
#[test]
fn what_the_format_leaves_out_is_refused() {
    let offer = Offer {
        elements: Numbers::up_to(17),
        ..Offer::any()
    };
    let g = Grammar::read(&action_gbnf_for(&offer));
    for (reply, allowed) in [
        (r#"{"thought":"x","action":"tap","element":3}"#, true),
        // One way to write it, so that the engine writes what is fixed itself. (Single spaces
        // were allowed until 2026-12-25; the parser still reads them.)
        (r#"{"thought":"x", "action":"tap","element":3}"#, false),
        (r#"{"thought":"x","action": "tap","element":3}"#, false),
        (r#"{"action":"tap","element":3}"#, false),
        (r#"{"action":"tap","thought":"x","element":3}"#, false),
        (r#"{"thought":"x","element":3,"action":"tap"}"#, false),
        (r#"{"thought":"x","action":"tap"}"#, false),
        (r#"{"thought":"x","action":"tap","element":"3"}"#, false),
        (
            r#"{"thought":"x","action":"tap","element":3,"why":"y"}"#,
            false,
        ),
        (r#"{"thought":"x","action":"type","text":"a"}"#, false),
        (
            r#"{"thought":"x","action":"type","text":"a","element":3}"#,
            false,
        ),
        (
            r#"{"thought":"x","action":"type","element":3,"text":"a"}"#,
            true,
        ),
        (r#"{"thought":"x","action":"wait","ms":10000}"#, true),
        (r#"{"thought":"x","action":"wait","ms":10001}"#, false),
        (r#"{"thought":"x","action":"wait","ms":30000}"#, false),
        (r#"{"thought":"x","action":"wait","ms":0}"#, false),
        (
            r#"{"thought":"x","action":"long_press","element":3,"duration_ms":500}"#,
            true,
        ),
        (
            r#"{"thought":"x","action":"long_press","element":3,"duration_ms":5000}"#,
            true,
        ),
        (
            r#"{"thought":"x","action":"long_press","element":3,"duration_ms":499}"#,
            false,
        ),
        (
            r#"{"thought":"x","action":"long_press","element":3,"duration_ms":5001}"#,
            false,
        ),
        // Half a character.
        (r#"{"thought":"\ud83d","action":"look"}"#, false),
        (r#"{"thought":"\ud83d\ude42 \u00e9","action":"look"}"#, true),
        (r#"{"thought":"x","action":"look"} "#, false),
    ] {
        assert_eq!(g.allows(reply), allowed, "{reply}");
    }
    let long = |n: usize| format!(r#"{{"thought":"{}","action":"look"}}"#, "a".repeat(n));
    assert!(g.allows(&long(200)) && !g.allows(&long(201)));
    // A model that is not asked for a thought gives none.
    let offer = Offer {
        thought: false,
        ..offer
    };
    let g = Grammar::read(&action_gbnf_for(&offer));
    let schema: Value = serde_json::from_str(&action_json_schema_for(&offer)).unwrap();
    for (reply, allowed) in [
        (r#"{"action":"tap","element":3}"#, true),
        (r#"{"thought":"x","action":"tap","element":3}"#, false),
    ] {
        assert_eq!(g.allows(reply), allowed, "{reply}");
        let v = serde_json::from_str(reply).unwrap();
        assert_eq!(schema_allows(&schema, &v), allowed, "{reply}");
    }
}
