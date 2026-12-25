//! What a model knows of the screen in front from a request that goes on from earlier ones,
//! read out of the request's own words (docs/ARCHITECTURE.md, "The conversation") and nothing
//! else: neither the session's table of numbers nor the screen is asked.

use std::collections::BTreeMap;

use jarvis_proto::{ChatTurn, ModelRequest};
use jarvis_safety::{SCREEN_BLOCK_END, SCREEN_BLOCK_START};

/// The rows of the screen in front, top to bottom, each with its number.
#[derive(Default)]
pub struct Told {
    pub rows: Vec<(u32, String)>,
    /// Something was left out or cut for want of room.
    pub cut: bool,
    /// The highest number a row had so far.
    highest: u32,
    /// Where the next new row goes.
    at: usize,
}

/// `[7] Button "Add"` as 7 and the rest.
fn numbered(line: &str) -> Option<(u32, String)> {
    let (n, text) = line.strip_prefix('[')?.split_once("] ")?;
    Some((n.parse().ok()?, text.to_owned()))
}

/// `[7]-[9]` or `[7]`.
fn range(part: &str) -> std::ops::RangeInclusive<u32> {
    let number = |s: &str| {
        let digits = s.strip_prefix('[').and_then(|s| s.strip_suffix(']'));
        digits.and_then(|d| d.parse::<u32>().ok())
    };
    let (from, to) = part.split_once('-').unwrap_or((part, part));
    match (number(from), number(to)) {
        (Some(from), Some(to)) if from <= to => from..=to,
        _ => panic!("no numbers: {part:?}"),
    }
}

impl Told {
    pub fn by(request: &ModelRequest) -> Told {
        let mut told = Told::default();
        for text in (request.turns.iter().map(|t| &t.user)).chain([&request.user]) {
            let mut inside = false;
            for line in text.lines() {
                match line {
                    SCREEN_BLOCK_START => {
                        assert!(!inside, "a screen inside a screen: {text}");
                        (inside, told.at) = (true, 0);
                    }
                    SCREEN_BLOCK_END => inside = false,
                    _ if inside => told.read(line),
                    _ => {}
                }
            }
            assert!(!inside, "a screen that does not end: {text}");
        }
        told
    }

    fn place(&self, n: u32) -> usize {
        let found = self.rows.iter().position(|r| r.0 == n);
        found.unwrap_or_else(|| panic!("row [{n}] is spoken of and not there"))
    }

    fn read(&mut self, line: &str) {
        if line.starts_with("App: ") {
            self.rows.clear();
            self.cut = false;
        } else if line == "new at the top:" {
            self.at = 0;
        } else if let Some(above) = line.strip_prefix("new after ") {
            let above = range(above.strip_suffix(':').expect("a colon"));
            self.at = self.place(*above.start()) + 1;
        } else if let Some(gone) = line.strip_prefix("gone: ") {
            for n in gone.split(' ').flat_map(range) {
                let at = self.place(n);
                self.rows.remove(at);
            }
        } else if let Some(row) = line.strip_prefix("now ") {
            let (n, text) = numbered(row).expect("a row");
            let at = self.place(n);
            self.rows[at].1 = text;
        } else if let Some((n, text)) = numbered(line) {
            assert!(n > self.highest, "the number {n} is given twice");
            self.highest = n;
            self.rows.insert(self.at.min(self.rows.len()), (n, text));
            self.at += 1;
        }
        // Everything else is a line above or below the rows. A cut text ends in "…" too.
        let left_out = line.contains(" omitted") || line.contains("more elements below");
        self.cut |= line.contains('…') && (left_out || numbered(line).is_some());
        self.cut |= line.starts_with("now ") && line.contains('…');
    }
}

/// The role and the label of a row: what it is, without how it stands.
fn name(row: &str) -> &str {
    let Some(start) = row.find('"') else {
        return row.split(" (").next().unwrap_or(row);
    };
    let before = &row[..start];
    if before.contains('=') {
        // No label: the first quoted text is a value.
        return before.split(' ').next().unwrap_or(row);
    }
    let mut escaped = false;
    for (i, c) in row[start + 1..].char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return &row[..start + 1 + i],
            _ => {}
        }
    }
    row
}

/// What the model was told so far in one task.
#[derive(Default)]
pub struct Talk {
    /// The last request's turns, its user part and what was answered.
    last: Option<(Vec<ChatTurn>, String, Option<String>)>,
    /// What each number was given to.
    named: BTreeMap<u32, String>,
}

impl Talk {
    /// The next request of a session. In a conversation (`talks`) it goes on from the last one
    /// word for word (a runtime keeps what it has evaluated), or it begins afresh; and no
    /// number means a second control. Otherwise every request stands by itself.
    pub fn asked(&mut self, request: &ModelRequest, talks: bool) -> Told {
        if !talks {
            assert!(request.turns.is_empty(), "turns without a conversation");
            return Told::by(request);
        }
        if !request.turns.is_empty() {
            let (mut turns, user, reply) = self.last.take().expect("turns before any request");
            // Without an answer the same is asked again.
            if let Some(reply) = reply {
                turns.push(ChatTurn { user, reply });
            }
            assert_eq!(
                request.turns, turns,
                "the turns are not what was said before"
            );
        }
        self.last = Some((request.turns.clone(), request.user.clone(), None));
        let told = Told::by(request);
        for (n, row) in told.rows.iter().filter(|_| !told.cut) {
            let name = name(row);
            let first = self.named.entry(*n).or_insert_with(|| name.to_owned());
            assert_eq!(first, name, "the number {n} has another meaning now");
        }
        told
    }

    pub fn answered(&mut self, reply: &str) {
        if let Some(last) = &mut self.last {
            last.2 = Some(reply.to_owned());
        }
    }
}
