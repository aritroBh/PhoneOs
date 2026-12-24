//! Random sentences of a GBNF grammar (the llama.cpp dialect, the part the core's grammar
//! uses), so that whatever constrained decoding can produce is fed to the core's parser.

use std::collections::HashMap;

use crate::bytes::Src;

#[derive(Debug, Clone)]
enum Item {
    Text(String),
    Class {
        not: bool,
        ranges: Vec<(char, char)>,
    },
    Rule(String),
    Group(Vec<Vec<Item>>),
    Repeat {
        of: Box<Item>,
        min: usize,
        max: Option<usize>,
    },
}

/// A parsed grammar.
#[derive(Debug, Clone)]
pub struct Grammar {
    rules: HashMap<String, Vec<Vec<Item>>>,
}

struct Reader<'a> {
    s: Vec<char>,
    i: usize,
    line: &'a str,
}

impl Reader<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn bump(&mut self) -> char {
        let c = self
            .peek()
            .unwrap_or_else(|| panic!("the rule ends early: {}", self.line));
        self.i += 1;
        c
    }

    fn spaces(&mut self) {
        while self.peek() == Some(' ') {
            self.i += 1;
        }
    }

    fn escaped(&mut self) -> char {
        match self.bump() {
            'n' => '\n',
            'r' => '\r',
            't' => '\t',
            'x' => {
                let hex: String = [self.bump(), self.bump()].iter().collect();
                char::from_u32(u32::from_str_radix(&hex, 16).expect("two hex digits"))
                    .expect("a character")
            }
            c => c,
        }
    }

    fn alternatives(&mut self) -> Vec<Vec<Item>> {
        let mut out = vec![Vec::new()];
        loop {
            self.spaces();
            match self.peek() {
                None | Some(')') => return out,
                Some('|') => {
                    self.i += 1;
                    out.push(Vec::new());
                }
                Some(_) => {
                    let item = self.item();
                    out.last_mut().expect("one alternative").push(item);
                }
            }
        }
    }

    fn item(&mut self) -> Item {
        let one = match self.bump() {
            '"' => {
                let mut t = String::new();
                loop {
                    match self.bump() {
                        '"' => break Item::Text(t),
                        '\\' => t.push(self.escaped()),
                        c => t.push(c),
                    }
                }
            }
            '[' => {
                let not = self.peek() == Some('^');
                if not {
                    self.i += 1;
                }
                let mut ranges = Vec::new();
                loop {
                    let lo = match self.bump() {
                        ']' => break Item::Class { not, ranges },
                        '\\' => self.escaped(),
                        c => c,
                    };
                    if self.peek() == Some('-') && self.s.get(self.i + 1) != Some(&']') {
                        self.i += 1;
                        let hi = match self.bump() {
                            '\\' => self.escaped(),
                            c => c,
                        };
                        ranges.push((lo, hi));
                    } else {
                        ranges.push((lo, lo));
                    }
                }
            }
            '(' => {
                let g = self.alternatives();
                assert_eq!(self.bump(), ')', "{}", self.line);
                Item::Group(g)
            }
            c if c.is_ascii_alphabetic() => {
                let mut name = c.to_string();
                while let Some(c) = self
                    .peek()
                    .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
                {
                    name.push(c);
                    self.i += 1;
                }
                Item::Rule(name)
            }
            c => panic!("{c:?} in {}", self.line),
        };
        match self.peek() {
            Some('?') => self.repeat(one, 0, Some(1)),
            Some('*') => self.repeat(one, 0, None),
            Some('+') => self.repeat(one, 1, None),
            Some('{') => {
                self.i += 1;
                let mut spec = String::new();
                while self.peek() != Some('}') {
                    spec.push(self.bump());
                }
                let (lo, hi) = spec.split_once(',').unwrap_or((&spec, &spec));
                let min = lo.trim().parse().expect("a number");
                let max = hi.trim().parse().ok();
                self.repeat(one, min, max)
            }
            _ => one,
        }
    }

    fn repeat(&mut self, of: Item, min: usize, max: Option<usize>) -> Item {
        self.i += 1;
        Item::Repeat {
            of: Box::new(of),
            min,
            max,
        }
    }
}

impl Grammar {
    /// Reads a grammar; panics on anything this reader does not know (the core's own text).
    pub fn parse(text: &str) -> Grammar {
        let mut rules = HashMap::new();
        for line in text.lines().filter(|l| !l.trim().is_empty()) {
            let (name, body) = line.split_once("::=").expect("name ::= body");
            let mut r = Reader {
                s: body.chars().collect(),
                i: 0,
                line,
            };
            let alternatives = r.alternatives();
            assert!(r.peek().is_none(), "left over in {line}");
            rules.insert(name.trim().to_owned(), alternatives);
        }
        Grammar { rules }
    }

    /// A random sentence of `rule`, at most about `limit` characters.
    pub fn sentence(&self, s: &mut Src<'_>, rule: &str, limit: usize) -> String {
        let mut out = String::new();
        self.rule(s, rule, 0, limit, &mut out);
        out
    }

    fn rule(&self, s: &mut Src<'_>, name: &str, depth: usize, limit: usize, out: &mut String) {
        let alternatives = self
            .rules
            .get(name)
            .unwrap_or_else(|| panic!("no rule {name}"));
        self.one_of(s, alternatives, depth + 1, limit, out);
    }

    fn one_of(
        &self,
        s: &mut Src<'_>,
        of: &[Vec<Item>],
        depth: usize,
        limit: usize,
        out: &mut String,
    ) {
        // Deep inside, the last alternative (`value`'s is `null`) so every sentence ends.
        let k = if depth > 40 {
            of.len() - 1
        } else {
            s.below(of.len())
        };
        for item in &of[k] {
            self.item(s, item, depth, limit, out);
        }
    }

    fn item(&self, s: &mut Src<'_>, item: &Item, depth: usize, limit: usize, out: &mut String) {
        match item {
            Item::Text(t) => out.push_str(t),
            Item::Rule(name) => self.rule(s, name, depth, limit, out),
            Item::Group(g) => self.one_of(s, g, depth, limit, out),
            Item::Class { not, ranges } => out.push(class_char(s, *not, ranges)),
            Item::Repeat { of, min, max } => {
                let mut n = *min;
                let most = max.unwrap_or(usize::MAX);
                while n < most && depth <= 40 && out.len() < limit && !s.done() && s.chance(70) {
                    n += 1;
                }
                for _ in 0..n {
                    self.item(s, of, depth, limit, out);
                }
            }
        }
    }
}

fn class_char(s: &mut Src<'_>, not: bool, ranges: &[(char, char)]) -> char {
    let inside = |c: char| ranges.iter().any(|(a, b)| *a <= c && c <= *b);
    if not {
        for _ in 0..4 {
            let c = if s.chance(80) {
                char::from(32 + s.u8() % 95)
            } else {
                crate::text::any_char(s)
            };
            if !inside(c) {
                return c;
            }
        }
        return 'x';
    }
    let (a, b) = *s.pick(ranges);
    let span = u32::from(b) - u32::from(a) + 1;
    char::from_u32(u32::from(a) + s.u16() as u32 % span).unwrap_or(a)
}
