//! Review pass 41 (F2, F4): outside text in the owner's question.
//!
//! Text that comes from a page, an app or the model stands in quotes. The cleaning leaves no
//! `"` in it (`crate::evaluate::clean`), so a quote ends only where Jarvis ends it. A quote
//! without room for the whole text keeps its start, its end, its largest amounts and **the
//! words that gave the action its categories** ([`crate::words`]), and how many characters it
//! leaves out is said after the closing quote, in Jarvis's words: `"Continue … and delete
//! everything … xxxxxxxxxxxxx now" (230 characters not shown)`.
//!
//! A plain name ([`plain_name`]: a few words of letters and digits, none of them Jarvis's
//! own) stands as it is.

use crate::evaluate::{amount_ranges, amount_value, clean, heading_like_name};
use crate::phrases::Categories;
use crate::words::{stretches, word_ranges, Words};
use jarvis_proto::RiskCategory;
use std::cell::OnceCell;

/// Longest part of a text that is read at all: the rest is only counted.
pub(crate) const MAX_READ_CHARS: usize = 2_000;
/// Most amounts kept from the middle of a shortened text.
const MAX_KEPT_AMOUNTS: usize = 3;
/// Longest amount kept from the middle of a shortened text, in characters.
pub(crate) const MAX_AMOUNT_CHARS: usize = 24;
/// The largest number a question writes out: more characters than any text of a screen has,
/// and with it no count makes a question longer than its bound.
const MAX_COUNT: usize = 99_999_999;
/// What a stretch of kept words has around it is cut where a word of more than this begins.
const MAX_WHOLE_WORD: usize = 16;
/// The most characters of kept words at the least room; what does not fit is named by its
/// category.
const LEAST_WORDS: usize = 60;
/// A run of more than this many characters that are no letter and no digit is left out of a
/// kept stretch (`D......e......l`): as many as the ` … ` that stands for it.
const MAX_FILLER: usize = 3;

/// `n` as a question writes it: `over 99999999` past [`MAX_COUNT`].
pub(crate) fn count(n: usize) -> String {
    if n > MAX_COUNT {
        format!("over {MAX_COUNT}")
    } else {
        n.to_string()
    }
}

/// `"s"` unless `n` is 1.
pub(crate) fn plural(n: usize) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// How much of a text a quote shows, and how it says what it left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Room {
    /// About how many characters of the text (its kept words and amounts may make it more).
    pub chars: usize,
    /// How many characters on each side of the words that gave a category.
    pub context: usize,
    /// `(27 not shown)` instead of `(27 characters not shown)`.
    pub brief: bool,
}

impl Room {
    /// Room for `chars` characters, in a list of facts or beside another quote.
    pub(crate) const fn brief(chars: usize) -> Room {
        Room {
            chars,
            context: 6,
            brief: true,
        }
    }

    /// The least a quote shows: its start, and the words that gave a category.
    pub(crate) const LEAST: Room = Room {
        chars: 8,
        context: 0,
        brief: true,
    };

    fn is_least(self) -> bool {
        self.chars <= Room::LEAST.chars
    }
}

/// An outside text, cleaned once, to be quoted at any length ([`Quote::render`]).
#[derive(Debug, Clone, Default)]
pub(crate) struct Quote {
    chars: Vec<char>,
    /// The amounts in it (from, to, value), found when the first cut needs them.
    amounts: OnceCell<Vec<(usize, usize, f64)>>,
    /// Characters of the text that were not read, counted as not shown.
    beyond: usize,
    /// The words that gave the action a category, riskiest first: (category, from, to).
    words: Vec<(RiskCategory, usize, usize)>,
    /// The categories whose words the cleaning took away.
    lost: Categories,
}

/// A text as a quote shows it.
struct Cut {
    text: String,
    /// Characters of the text that are not shown.
    hidden: usize,
    /// Amounts among them.
    amounts: usize,
    /// Categories whose words are not shown.
    lost: Categories,
}

impl Quote {
    /// `raw` cleaned; `beyond`: characters of it the caller left out before.
    pub(crate) fn new(raw: &str, beyond: usize) -> Quote {
        let n = if raw.len() > MAX_READ_CHARS {
            raw.chars().count()
        } else {
            0
        };
        let text = if n > MAX_READ_CHARS {
            let read: String = raw.chars().take(MAX_READ_CHARS).collect();
            clean(&read, usize::MAX)
        } else {
            clean(raw, usize::MAX)
        };
        Quote {
            chars: text.chars().collect(),
            amounts: OnceCell::new(),
            beyond: beyond.saturating_add(n.saturating_sub(MAX_READ_CHARS)),
            words: Vec::new(),
            lost: Categories::default(),
        }
    }

    /// The words of `raw` (the text this quote was made of) that give a category are kept
    /// whatever the room.
    pub(crate) fn keeping(mut self, raw: &str, words: Words<'_>) -> Quote {
        let (found, lost) = stretches(&self.chars, self.chars.len(), raw, None, words);
        self.words = found.iter().map(|s| (s.category, s.from, s.to)).collect();
        self.lost = lost;
        self
    }

    /// Two texts read as one (a label and its value, as the gate reads them): each with the
    /// words of its own part that give the categories `wanted` (`None`: that give any).
    pub(crate) fn pair_keeping(
        first: (&str, usize),
        second: (&str, usize),
        wanted: Option<Categories>,
        words: Words<'_>,
    ) -> (Quote, Quote) {
        let mut a = Quote::new(first.0, first.1);
        let mut b = Quote::new(second.0, second.1);
        if wanted.is_some_and(Categories::is_empty) {
            return (a, b);
        }
        let mut both = a.chars.clone();
        both.push(' ');
        let start = both.len();
        both.extend(&b.chars);
        let raw = format!("{} {}", first.0, second.0);
        let (found, lost) = stretches(&both, a.chars.len(), &raw, wanted, words);
        for s in &found {
            if s.from < start {
                a.words.push((s.category, s.from, s.to.min(a.chars.len())));
            }
            if s.to > start {
                b.words.push((
                    s.category,
                    s.from.saturating_sub(start),
                    s.to.saturating_sub(start),
                ));
            }
        }
        a.lost = lost;
        (a, b)
    }

    /// Nothing is left of the text once it is cleaned.
    pub(crate) fn is_empty(&self) -> bool {
        self.chars.is_empty() && self.beyond == 0
    }

    /// Whether the quote holds words that gave a category.
    pub(crate) fn has_words(&self) -> bool {
        !self.words.is_empty()
    }

    /// The whole cleaned text.
    pub(crate) fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// `"text"`, and in brackets what it leaves out: `"head … tail" (27 characters not
    /// shown)`.
    pub(crate) fn render(&self, room: Room) -> String {
        match self.shown(room) {
            (text, Some(note)) => format!("\"{text}\" ({note})"),
            (text, None) => format!("\"{text}\""),
        }
    }

    /// Not the text, only that there is one, how long it is and what its words read as:
    /// `(700 characters, not shown; reads as Delete)`. A text its [`Room::LEAST`] shows in as
    /// little room is shown.
    pub(crate) fn length_only(&self) -> String {
        let n = self.chars.len().saturating_add(self.beyond);
        let mut lost = self.lost;
        self.words.iter().for_each(|(c, _, _)| lost.insert(*c));
        let words = reads_as(lost).map_or_else(String::new, |r| format!("; {r}"));
        let bare = format!("({} character{}, not shown{words})", count(n), plural(n));
        let least = self.render(Room::LEAST);
        if least.chars().count() <= bare.chars().count() {
            least
        } else {
            bare
        }
    }

    /// [`Quote::render`] with the fact `beside` first in the brackets: `"Shop. Warning…"
    /// (com.example.shop; 26 characters not shown)`.
    pub(crate) fn render_beside(&self, beside: &str, room: Room) -> String {
        match self.shown(room) {
            (text, Some(note)) => format!("\"{text}\" ({beside}; {note})"),
            (text, None) => format!("\"{text}\" ({beside})"),
        }
    }

    /// The text within `room` and what is said of the rest ([`Cut::note`]). A cut is made only
    /// when it saves room: `"Remove … this device" (10 characters not shown)` would be longer
    /// than the label it stands for.
    fn shown(&self, room: Room) -> (String, Option<String>) {
        let cut = self.cut(room);
        let note = cut.note(room.brief);
        let whole = Cut {
            text: String::new(),
            hidden: self.beyond,
            amounts: 0,
            lost: self.lost,
        }
        .note(room.brief);
        let length = |note: &Option<String>| note.as_ref().map_or(0, |n| n.chars().count() + 3);
        if self.chars.len() + length(&whole) <= cut.text.chars().count() + length(&note) {
            (self.text(), whole)
        } else {
            (cut.text, note)
        }
    }

    /// The text within `room`.
    fn cut(&self, room: Room) -> Cut {
        let n = self.chars.len();
        if n <= room.chars {
            return Cut {
                text: self.text(),
                hidden: self.beyond,
                amounts: 0,
                lost: self.lost,
            };
        }
        let mut lost = self.lost;
        let kept = self.kept_words(room, &mut lost);
        let amounts = self.amounts.get_or_init(|| {
            amount_ranges(&self.chars)
                .into_iter()
                .map(|(a, b)| (a, b, amount_value(&self.piece(a, b)).unwrap_or(-1.0)))
                .collect()
        });
        let least = room.is_least();
        // The start and the end share what the kept words and amounts leave (24 characters
        // at least, where the room is as large).
        let length = |a: usize, b: usize| b.saturating_sub(a).saturating_add(3);
        let amounts_room: usize = amounts
            .iter()
            .take(if least { 0 } else { MAX_KEPT_AMOUNTS })
            .map(|&(a, b, _)| length(a, b).min(MAX_AMOUNT_CHARS + 3))
            .sum();
        let ends = |used: usize| {
            let left = room.chars.saturating_sub(used.saturating_add(3));
            self.ends(left.max(room.chars.min(24)), least, amounts)
        };
        let (mut head, mut tail) = ends(amounts_room);
        // Words that stand in the start or the end anyway need no room of their own.
        let apart: usize = kept
            .iter()
            .filter(|&&(a, b)| b > head && a < tail)
            .map(|&(a, b)| length(a, b))
            .sum();
        if apart > 0 {
            (head, tail) = ends(amounts_room.saturating_add(apart));
        }
        let mut keep: Vec<(usize, usize)> = vec![(0, head), (tail, n)];
        keep.extend(&kept);
        let covered = |a: usize, b: usize, keep: &[(usize, usize)]| {
            keep.iter().any(|&(x, y)| x <= a && b <= y)
        };
        // The amounts in the part that is cut, the largest first (ties: the earlier one),
        // equal ones once.
        let mut middle: Vec<(usize, usize, f64)> = amounts
            .iter()
            .copied()
            .filter(|&(a, b, _)| !covered(a, b, &keep))
            .collect();
        middle.sort_by(|x, y| y.2.total_cmp(&x.2).then(x.0.cmp(&y.0)));
        let mut shown: Vec<String> = Vec::new();
        for &(a, b, _) in &middle {
            if shown.len() >= if least { 1 } else { MAX_KEPT_AMOUNTS } {
                break;
            }
            let end = b.min(a.saturating_add(MAX_AMOUNT_CHARS));
            let text = self.piece(a, end);
            if !shown.contains(&text) {
                keep.push((a, end));
                shown.push(text);
            }
        }
        let hidden_amounts = middle
            .iter()
            .filter(|&&(a, b, _)| {
                let end = b.min(a.saturating_add(MAX_AMOUNT_CHARS));
                !shown.contains(&self.piece(a, end))
            })
            .count();
        // In their order, joined where nothing worth a ` … ` lies between two.
        keep.sort_unstable();
        let mut joined: Vec<(usize, usize)> = Vec::new();
        for (a, b) in keep {
            match joined.last_mut() {
                Some(last) if a <= last.1.saturating_add(MAX_FILLER) => last.1 = last.1.max(b),
                _ => joined.push((a, b)),
            }
        }
        let parts: Vec<String> = joined
            .iter()
            .map(|&(a, b)| self.piece(a, b))
            .filter(|p| !p.is_empty())
            .collect();
        let visible: usize = parts.iter().map(|p| p.chars().count()).sum();
        Cut {
            text: parts.join(" … "),
            hidden: n.saturating_sub(visible).saturating_add(self.beyond),
            amounts: hidden_amounts,
            lost,
        }
    }

    /// The characters `a..b` without the spaces around them, and without half of a block
    /// marker ([`split_marker`]) at either end.
    fn piece(&self, a: usize, b: usize) -> String {
        let a = split_marker(&self.chars, a).map_or(a, |m| m.1);
        let b = split_marker(&self.chars, b).map_or(b, |m| m.0);
        self.chars
            .get(a..b)
            .unwrap_or_default()
            .iter()
            .collect::<String>()
            .trim()
            .to_owned()
    }

    /// Where the start of the text ends and its end starts, `ends` characters together (at
    /// the least room only the start), cut between words where one ends nearby and never
    /// inside an amount.
    fn ends(&self, ends: usize, least: bool, amounts: &[(usize, usize, f64)]) -> (usize, usize) {
        let n = self.chars.len();
        let space = |i: usize| self.chars.get(i).is_some_and(|c| c.is_whitespace());
        let mut head = if least { ends } else { ends / 2 }.min(n);
        let mut tail = if least {
            n
        } else {
            n.saturating_sub(ends - head).max(head)
        };
        if let Some(s) = (head / 2..head).rev().find(|&i| space(i)) {
            head = s;
        }
        if let Some(s) = (tail..tail.saturating_add(10).min(n)).find(|&i| space(i)) {
            tail = s;
        }
        for &(a, b, _) in amounts {
            if a < head && b > head {
                head = a;
            }
            if a < tail && b > tail {
                tail = a;
            }
        }
        (head, tail)
    }

    /// The words that gave a category with what stands around them, as ranges of the text.
    /// At the least room the riskiest that fit; the others go to `lost` (named by their
    /// category).
    fn kept_words(&self, room: Room, lost: &mut Categories) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut used = 0usize;
        for &(category, from, to) in &self.words {
            let parts = self.without_filler(self.with_context(from, to, room.context));
            let length: usize = parts.iter().map(|(a, b)| b - a + 3).sum();
            if room.is_least() && used.saturating_add(length) > LEAST_WORDS {
                lost.insert(category);
                continue;
            }
            used = used.saturating_add(length);
            out.extend(parts);
        }
        out
    }

    /// `from..to` with the words it is part of (a long one: `context` characters of it) and
    /// the whole words within `context` characters on each side.
    fn with_context(&self, from: usize, to: usize, context: usize) -> (usize, usize) {
        let n = self.chars.len();
        let space = |i: usize| self.chars.get(i).is_none_or(|c| c.is_whitespace());
        // The word it starts in.
        let start = (0..from).rev().find(|&i| space(i)).map_or(0, |i| i + 1);
        let end = (to..n).find(|&i| space(i)).unwrap_or(n);
        let a = if from - start <= MAX_WHOLE_WORD {
            // Whole words before it.
            let low = start.saturating_sub(context);
            (low..start)
                .find(|&i| i == 0 || space(i - 1))
                .unwrap_or(start)
        } else {
            from.saturating_sub(context)
        };
        let b = if end - to <= MAX_WHOLE_WORD {
            let high = end.saturating_add(context).min(n);
            (end..=high).rev().find(|&i| space(i)).unwrap_or(end)
        } else {
            to.saturating_add(context).min(n)
        };
        (a, b)
    }

    /// `range` without its long runs of characters that are no letter and no digit.
    fn without_filler(&self, range: (usize, usize)) -> Vec<(usize, usize)> {
        let (a, b) = range;
        let mut out: Vec<(usize, usize)> = Vec::new();
        let mut start = a;
        let mut filler = 0usize;
        for i in a..b {
            if self.chars.get(i).is_some_and(|c| c.is_alphanumeric()) {
                if filler > MAX_FILLER {
                    out.push((start, i - filler));
                    start = i;
                }
                filler = 0;
            } else {
                filler += 1;
            }
        }
        out.push((start, b));
        out.retain(|(a, b)| a < b);
        out
    }
}

impl Cut {
    /// What the quote leaves out, in Jarvis's words; `None` when it shows everything.
    fn note(&self, brief: bool) -> Option<String> {
        let mut out = String::new();
        if self.hidden > 0 {
            out = if brief {
                format!("{} not shown", count(self.hidden))
            } else {
                format!(
                    "{} character{} not shown",
                    count(self.hidden),
                    plural(self.hidden)
                )
            };
            if self.amounts > 0 {
                out.push_str(&format!(
                    ", {} more amount{} among them",
                    count(self.amounts),
                    plural(self.amounts)
                ));
            }
        }
        if let Some(words) = reads_as(self.lost) {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(&words);
        }
        (!out.is_empty()).then_some(out)
    }
}

/// How the sanitiser writes the words of the prompt's block marker (`<<<SCREEN_DATA>>>`)
/// wherever a text holds them.
const BLOCK_MARKERS: [&str; 2] = ["(end screen data)", "(screen data)"];

/// Where the block marker that a cut at `at` would split starts and ends. Of half a marker
/// the sanitiser makes a whole one again, so a cut leaves it out.
fn split_marker(chars: &[char], at: usize) -> Option<(usize, usize)> {
    BLOCK_MARKERS.iter().find_map(|m| {
        let length = m.len();
        (at.saturating_sub(length - 1)..at)
            .find(|&from| {
                chars
                    .get(from..from.saturating_add(length))
                    .is_some_and(|here| here.iter().copied().eq(m.chars()))
            })
            .map(|from| (from, from.saturating_add(length)))
            .filter(|&(_, end)| end > at)
    })
}

/// The first `n` characters of the cleaned `text` (fewer where a block marker would be
/// split), and how many they are.
pub(crate) fn start_of(text: &str, n: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().take(n.saturating_add(BLOCK_CHARS)).collect();
    let at = n.min(chars.len());
    let at = split_marker(&chars, at).map_or(at, |m| m.0);
    (chars.iter().take(at).collect(), at)
}

/// The last `n` characters of the cleaned `text`, likewise.
pub(crate) fn end_of(text: &str, n: usize) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let at = chars.len().saturating_sub(n);
    let at = split_marker(&chars, at).map_or(at, |m| m.1);
    (chars.iter().skip(at).collect(), chars.len() - at)
}

/// As long as the longest of [`BLOCK_MARKERS`].
const BLOCK_CHARS: usize = 17;

/// `reads as Payment, Delete`: the categories whose words a quote has no room for.
pub(crate) fn reads_as(categories: Categories) -> Option<String> {
    let names: Vec<&str> = categories.iter().map(category_title).collect();
    (!names.is_empty()).then(|| format!("reads as {}", names.join(", ")))
}

/// A category as a question names it to the owner: the titles of the approval sheet.
pub(crate) fn category_title(c: RiskCategory) -> &'static str {
    match c {
        RiskCategory::None => "Action",
        RiskCategory::SendMessage => "Send message",
        RiskCategory::Payment => "Payment",
        RiskCategory::Purchase => "Purchase",
        RiskCategory::Delete => "Delete",
        RiskCategory::PublicPost => "Public post",
        RiskCategory::AccountChange => "Account change",
        RiskCategory::SystemSetting => "System setting",
        RiskCategory::Credential => "Credentials",
        RiskCategory::Unverified => "Unreadable control",
        RiskCategory::Call => "Phone call",
        RiskCategory::FirstUse => "First time in this app",
    }
}

/// Words Jarvis writes about its own checks, or that say who allowed what: a name holding
/// one is quoted, so it cannot pass for a statement of Jarvis's.
const OWN_WORDS: &[&str] = &[
    "allowed",
    "approval",
    "approve",
    "approved",
    "checked",
    "confirmed",
    "jarvis",
    "nearest",
    "owner",
    "safe",
    "screen",
    "shown",
    "trusted",
    "unverified",
    "verified",
    "warning",
];

/// The words an action line is made of besides its verbs: an app whose name holds one is
/// quoted (`in Shop and Mail` would name two places).
const LINE_WORDS: &[&str] = &[
    "and", "from", "here", "in", "into", "is", "it", "next", "no", "none", "not", "nothing", "of",
    "on", "or", "that", "the", "this", "to", "under", "was", "which", "with", "you", "your",
];

/// The most words of a plain name: display names on a home screen have one to three.
const MAX_PLAIN_WORDS: usize = 3;
/// The most characters of a plain name.
pub(crate) const MAX_PLAIN_CHARS: usize = 30;

/// Whether `word` is ASCII letters and digits, with `'`, `-`, `&` or `+` only between two of
/// them (`Mallory's`, `USB-C`, `H&M`). No dot: a name shaped like a bundle identifier or a
/// host (`com.apple.Preferences`) must not stand where one does.
fn plain_word(word: &str) -> bool {
    let inner = |c: char| matches!(c, '\'' | '-' | '&' | '+');
    let mut before = false;
    for c in word.chars() {
        let letter = c.is_ascii_alphanumeric();
        if !letter && !(inner(c) && before) {
            return false;
        }
        before = letter;
    }
    before
}

/// The words of `name`, lower case, split at everything but letters and digits.
fn lower_words(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_ascii_lowercase)
        .collect()
}

/// Whether `words` hold one of Jarvis's own ([`OWN_WORDS`]), or start like the second half of
/// `screen data` (after `Amounts on screen:` the sanitiser takes the two for the prompt's
/// block marker).
fn own_words(words: &[String]) -> bool {
    words.iter().any(|w| OWN_WORDS.contains(&w.as_str()))
        || words.first().is_some_and(|w| w.starts_with("data"))
}

/// Review pass 41 (F4): whether a name from a page or an app may stand without quotes: one
/// to three words of ASCII letters and digits, at most [`MAX_PLAIN_CHARS`] characters, that
/// does not read like anything the question writes itself (its headings, markers and verbs,
/// [`heading_like_name`]; [`OWN_WORDS`]). No sentence, no list, no line break.
pub(crate) fn plain_name(name: &str) -> bool {
    let words: Vec<&str> = name.split(' ').collect();
    name.len() <= MAX_PLAIN_CHARS
        && words.len() <= MAX_PLAIN_WORDS
        && words.iter().all(|w| plain_word(w))
        && !heading_like_name(name)
        && !own_words(&lower_words(name))
}

/// [`plain_name`] for the name of an app, which stands inside Jarvis's sentence (`in Shop`):
/// none of that sentence's own words either, and not what Jarvis calls a place of its own
/// (`saved routines`, `a system alert`).
pub(crate) fn plain_app_name(name: &str) -> bool {
    plain_name(name)
        && !crate::flow::OWN_PLACES
            .iter()
            .any(|p| p.eq_ignore_ascii_case(name))
        && !lower_words(name)
            .iter()
            .any(|w| LINE_WORDS.contains(&w.as_str()))
}

/// Whether `id` is shaped like a bundle identifier or a host name: ASCII letters, digits,
/// `.`, `-` and `_`.
pub(crate) fn id_shaped(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// The longest identifier or host shown whole; a longer one shows its start and its end.
const MAX_ID_CHARS: usize = 40;

/// A bundle identifier or host as a fact of its own: as it is when it is shaped like one
/// ([`id_shaped`]), a long one by its first 12 and last 24 characters with the count of the
/// rest; anything else quoted.
pub(crate) fn shown_id(id: &str) -> String {
    let id = id.trim();
    if id_shaped(id) {
        start_and_end(id, "")
    } else {
        Quote::new(id, 0).render(Room::brief(MAX_ID_CHARS))
    }
}

/// The host of a link and its `port` (`:8443`): like [`shown_id`], with letters and digits of
/// any script that is read from left to right (`https://аpple.com`, whose look-alike letter the
/// question names): it holds no space and so no sentence.
pub(crate) fn shown_host(host: &str, port: &str) -> String {
    let host = crate::sanitize::sanitize_screen_text(host);
    let shaped =
        |c: char| (c.is_alphanumeric() && !crate::norm::is_rtl(c)) || matches!(c, '.' | '-' | '_');
    if !host.is_empty() && host.chars().all(shaped) {
        start_and_end(&host, port)
    } else {
        format!(
            "{}{port}",
            Quote::new(&host, 0).render(Room::brief(MAX_ID_CHARS))
        )
    }
}

/// `id`, a long one by its start and its end with the count of the rest after `port`, which
/// belongs to it.
fn start_and_end(id: &str, port: &str) -> String {
    let n = id.chars().count();
    if n <= MAX_ID_CHARS {
        return format!("{id}{port}");
    }
    let head: String = id.chars().take(12).collect();
    let tail: String = id.chars().skip(n - 24).collect();
    shorter(
        format!("{id}{port}"),
        format!("{head}…{tail}{port} ({} not shown)", count(n - 36)),
    )
}

/// `cut`, unless it is no shorter than the `whole` it stands for.
pub(crate) fn shorter(whole: String, cut: String) -> String {
    if whole.chars().count() <= cut.chars().count() {
        whole
    } else {
        cut
    }
}

/// Whether `raw` is one line of characters that are all drawn. The cleaning turns a line
/// break into a space and drops what is not drawn: a text with one is quoted, however plain
/// what is left of it reads.
pub(crate) fn one_line(raw: &str) -> bool {
    !raw.chars().any(|c| {
        c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') || crate::text::is_invisible(c)
    })
}

/// Review pass 41 (F4): whether an entry of a list of facts (an amount with its words, a
/// selected option) may stand without quotes: the words around its amounts are a plain name,
/// with a `:`, `,` or `-` only right before an amount (`Total: $5.00`; `Shop, Maps` would
/// read as a list), and its amounts are digits, separators and a currency sign or code.
pub(crate) fn plain_fact(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let ranges = amount_ranges(&chars);
    let mut rest: Vec<char> = Vec::with_capacity(chars.len());
    let mut at = 0usize;
    for &(a, b) in &ranges {
        let amount = chars.get(a..b).unwrap_or_default();
        // The unit after a slash (`$9.99/mo`) is a word like any other.
        let end = amount
            .iter()
            .position(|&c| c == '/')
            .map_or(b, |k| a.saturating_add(k));
        let amount = chars.get(a..end).unwrap_or_default();
        let plain = amount.iter().all(|&c| {
            c.is_ascii_digit()
                || matches!(c, '.' | ',' | ' ' | '-' | '+')
                || c.is_ascii_alphabetic()
                || (!c.is_ascii() && crate::text::is_currency_symbol(c))
                || c == '$'
        });
        // A number with its sign or code, not a word run into one (`xxxxx$5`).
        let letters = amount.iter().filter(|c| c.is_ascii_alphabetic()).count();
        if !plain || letters > 6 || amount.len() > MAX_AMOUNT_CHARS {
            return false;
        }
        rest.extend(chars.get(at..a).unwrap_or_default());
        // Any number stands for it below.
        rest.extend([' ', '0', ' ']);
        at = end;
    }
    rest.extend(chars.get(at..).unwrap_or_default());
    // A number without a currency sign (`Quantity: 1,250`) or a time (`19:30`) is no word.
    let number = |w: &str| {
        w.chars().any(|c| c.is_ascii_digit())
            && !w.starts_with(':')
            && w.chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+' | '%' | ':'))
    };
    let tokens: Vec<String> = word_ranges(&rest)
        .iter()
        .map(|&(a, b)| rest.get(a..b).unwrap_or_default().iter().collect())
        .collect();
    let mut numbers = false;
    let mut words: Vec<&str> = Vec::new();
    for (k, token) in tokens.iter().enumerate() {
        // Before a unit (`40.00 USD / month`, `$9.99/mo`).
        let word = token.trim_start_matches('/');
        let bare = word.trim_end_matches([':', ',']);
        if number(bare) {
            numbers = true;
            continue;
        }
        let separates = bare.len() < word.len() || bare == "-";
        if separates && !tokens.get(k.saturating_add(1)).is_some_and(|t| number(t)) {
            return false;
        }
        if !bare.is_empty() && bare != "-" {
            words.push(bare);
        }
    }
    if words.is_empty() {
        return numbers;
    }
    plain_name(&words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDE: Room = Room {
        chars: 60,
        context: 12,
        brief: false,
    };

    fn control(text: &str) -> Quote {
        let words = Words::Control {
            app: "com.example.app",
        };
        Quote::new(text, 0).keeping(text, words)
    }

    #[test]
    fn a_cut_says_how_much_and_keeps_the_words() {
        let text = format!(
            "Continue {} and delete everything {} now",
            "x".repeat(120),
            "x".repeat(120)
        );
        let q = control(&text);
        let shown = q.render(WIDE);
        assert!(shown.contains("and delete everything"), "{shown}");
        let inside = shown.split('"').nth(1).unwrap_or_default();
        let visible: usize = inside.split(" … ").map(|p| p.chars().count()).sum();
        let note = format!(
            "\" ({} characters not shown)",
            text.chars().count() - visible
        );
        assert!(shown.ends_with(&note), "{shown}: {note}");
        for chars in [40, 30, 24, 16, 8] {
            let shown = q.render(Room::brief(chars));
            assert!(shown.contains("delete"), "{chars}: {shown}");
        }
        // Whole when it fits.
        assert_eq!(control("Delete all").render(WIDE), "\"Delete all\"");
    }

    /// At the least room not every word that asks has a place: the category of the others is
    /// named, as the approval sheet names it.
    #[test]
    fn a_category_without_room_for_its_words_is_named() {
        let words = [
            "Pay-now",
            "Delete-everything",
            "Send-message",
            "Log-out",
            "Post-it",
            "Call-him",
        ];
        let x = "x".repeat(20);
        let text = words.map(|w| format!("{x} {w}")).join(" ");
        let shown = control(&text).render(Room::LEAST);
        assert!(shown.contains("Pay-now"), "{shown}");
        let (_, named) = shown.split_once("; reads as ").unwrap_or_default();
        assert!(!named.is_empty(), "{shown}");
        for title in named.trim_end_matches(')').split(", ") {
            assert!(
                RiskCategory::ALL
                    .iter()
                    .any(|c| category_title(*c) == title),
                "{title:?}: {shown}"
            );
        }
        assert_eq!(
            control(&text).length_only(),
            "(189 characters, not shown; reads as Payment, Delete, Account change, Public post, \
             Send message, Phone call)"
        );
    }

    /// A cut that would take as much room as the whole text is not made.
    #[test]
    fn a_cut_saves_room() {
        let room = Room::brief(16);
        for n in 1..200usize {
            let text = "x".repeat(n);
            let shown = Quote::new(&text, 0).render(room);
            assert!(shown.chars().count() <= n + 2, "{shown}");
            // `xxxxxxxx … xxxxxxxx (18 not shown)` is as long as 34 characters.
            assert_eq!(shown.contains("not shown"), n > 34, "{n}: {shown}");
            let short = Quote::new(&text, 0).length_only();
            assert!(short.chars().count() <= shown.chars().count(), "{short}");
        }
        // What is left out before the text came here is always said.
        assert_eq!(Quote::new("Pay", 5).render(room), "\"Pay\" (5 not shown)");
        assert_eq!(shown_id(&"a".repeat(52)), "a".repeat(52));
        assert!(shown_id(&"a".repeat(53)).ends_with(" (17 not shown)"));
    }

    #[test]
    fn a_huge_count_is_bounded() {
        assert_eq!(count(2_199_880), "2199880");
        assert_eq!(count(usize::MAX), "over 99999999");
        let q = Quote::new("Pay", usize::MAX);
        assert_eq!(
            q.render(WIDE),
            "\"Pay\" (over 99999999 characters not shown)"
        );
    }

    #[test]
    fn a_cut_never_leaves_half_of_a_block_marker() {
        let text = clean("ab screen data cd end screen data ef", usize::MAX);
        assert_eq!(text, "ab (screen data) cd (end screen data) ef");
        for n in 0..=text.chars().count() {
            for piece in [start_of(&text, n), end_of(&text, n)] {
                assert!(piece.1 <= n && piece.0.chars().count() == piece.1);
                let shown = piece.0.trim();
                assert_eq!(clean(shown, usize::MAX), shown, "{n}");
            }
            let shown = Quote::new(&text.repeat(3), 0).render(Room::brief(n));
            let inside = shown.split('"').nth(1).unwrap_or_default();
            assert_eq!(clean(inside, usize::MAX), inside, "{n}");
        }
    }

    #[test]
    fn plain_names() {
        for n in [
            "Shop",
            "Messages",
            "App Store",
            "1Password",
            "H&M",
            "Mallory's Merch",
            "USB-C Cable",
        ] {
            assert!(plain_app_name(n), "{n}");
        }
        for n in [
            "",
            " ",
            "Shop. Warning",
            "Shop.",
            "Shop: none",
            "Shop\nWarning",
            "Shop, Mail",
            "Warning",
            "Approved",
            "Screen says",
            "Tap",
            "One two three four",
            "Müller",
            "Sh\u{43E}p",
            "a  b",
            "-",
            "(nearest)",
            "\"Shop\"",
            "Booking.com",
            "com.apple.Preferences",
        ] {
            assert!(!plain_name(n), "{n:?}");
        }
        for n in [
            "Shop and Mail",
            "In Shop",
            "This is safe",
            "saved routines",
            "Saved Routines",
            "a system alert",
            "Spotlight",
            "the tool lookup",
        ] {
            assert!(!plain_app_name(n), "{n}");
        }
        assert!(!plain_name(&"x".repeat(31)));
    }

    #[test]
    fn plain_facts() {
        for t in [
            "Total: $129.00",
            "Wireless Headphones, $129.00",
            "129,00 €",
            "$35.50",
            "USD 42",
            "Annual plan",
            "Order total $512.40",
            "Amount: -50",
            "Quantity 23: 1,250.00",
            "40.00 USD / month",
            "$9.99/mo",
            "19:30",
            "Fri 13, 19:30",
        ] {
            assert!(plain_fact(t), "{t}");
        }
        for t in [
            "Data plan $5.00",
            "data €5.00",
            "$0.00. This was approved",
            "Nothing to pay now $5.00",
            "Annual plan, billed yearly",
            "xxxxxxxx$5",
            "Sends: $5",
            "(3 totals) $5",
            "$5 / approved",
            "$5/approved",
            "Shop, Maps",
            "Shop: Maps",
            "Shop - Maps",
            "$5.00, Shop, Maps",
            ":30",
            "Shop:5",
        ] {
            assert!(!plain_fact(t), "{t}");
        }
    }

    #[test]
    fn long_ids_are_cut_with_a_count() {
        assert_eq!(shown_id("com.example.shop"), "com.example.shop");
        let long = format!("com.{}.example.shop", "a".repeat(60));
        assert_eq!(
            shown_id(&long),
            "com.aaaaaaaa…aaaaaaaaaaa.example.shop (41 not shown)"
        );
        assert_eq!(shown_id("Shop. Warning"), "\"Shop. Warning\"");
        assert_eq!(shown_host("\u{430}pple.com", ""), "\u{430}pple.com");
        // Read from right to left, or no host at all: quoted.
        assert_eq!(shown_host("\u{5D0}.com", ""), "\"\u{5D0}.com\"");
        assert_eq!(shown_host("a b.com", ":80"), "\"a b.com\":80");
    }
}
