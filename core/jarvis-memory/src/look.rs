//! What a screen looked like when a step was learned, and whether it looks the same now.
//!
//! A routine keeps no text of a screen: a page, a control and an end are kept as hashes and
//! flags, enough to say "the same" or "another", not what was there. A hash of a short text
//! can be guessed, so numbers of [`LONG_NUMBER`] digits and more (codes, card and phone
//! numbers) are left out of it unless the owner's own request holds them.
//!
//! Words of the request are read on the screen: which of them could be seen, whether they
//! name the control, whether another control answers to them as well. A value that changes
//! from run to run (`{1}`) is marked before anything is compared, so a title or a row that
//! follows the value ("Anna" today, "Boss" tomorrow) is the same page or row to a routine
//! exactly when it follows the value of the present request.

use std::collections::BTreeSet;
use std::sync::Arc;

use jarvis_proto::{CompactScreen, Element, Role};
use serde::{Deserialize, Serialize};

use crate::flow::{fnv1a64, Bindings};
use crate::request::is_content;
use crate::words::{has_number, holds, mentions, numbers, tokens};

/// Numbers of this many digits are not even hashed (one-time codes have four or more).
const LONG_NUMBER: usize = 4;
/// Texts that may appear with the last step and still be a message of the page ("Sent", "No
/// connection to the hub"). More of them are content that was loaded: a list of results is
/// another one each time.
const MESSAGE_TEXTS: usize = 6;
/// Buttons, switches and fields kept of an end. A page with more of them (a web page) is
/// looked at by the model each time.
const MAX_CONTROLS: usize = 80;
/// Share of the controls of an end that has to be there again, in percent: less is a page
/// that is still loading, or another one.
const SAME_CONTROLS_PERCENT: usize = 75;
/// Part of the screen's height in which a page without a navigation bar has its heading.
const HEADING_SHARE: f64 = 0.25;
/// Difference (points) up to which two frames count as aligned.
const ALIGNED: f64 = 2.0;
/// Gap (points) up to which a text above or below a control belongs to it: about a line.
const CLOSE: f64 = 24.0;
/// Texts beside a control kept as its state.
const MAX_BESIDE: usize = 4;

/// What only the raw tree tells about the listed elements.
#[derive(Clone, Default, PartialEq)]
pub struct Around {
    /// For each element (by position), the text of the row or labelled container around it.
    pub rows: Vec<Arc<str>>,
    /// Elements (by index, ascending) only their order on the screen tells apart from
    /// another one.
    pub twins: Vec<u32>,
    /// Elements (by index, ascending) inside a navigation bar.
    pub title_bar: Vec<u32>,
    /// Elements (by index, ascending) inside any bar: fixed controls of the page, no
    /// content.
    pub bars: Vec<u32>,
    /// An alert or a sheet is in front (only it is listed then).
    pub front: bool,
}

/// Never shows what stands on the screen.
impl std::fmt::Debug for Around {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Around")
            .field("twins", &self.twins)
            .field("title_bar", &self.title_bar)
            .field("bars", &self.bars)
            .field("front", &self.front)
            .finish_non_exhaustive()
    }
}

/// One observation as a routine reads it. Cheap to clone.
#[derive(Clone, PartialEq)]
pub struct Look {
    /// The listed elements.
    pub screen: Arc<CompactScreen>,
    /// What the raw tree adds.
    pub around: Arc<Around>,
}

/// Never shows a screen.
impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Look")
            .field("app", &self.screen.app_bundle_id)
            .field("elements", &self.screen.elements.len())
            .finish_non_exhaustive()
    }
}

impl Look {
    /// A look at `screen` of which nothing but the element list is known.
    pub fn plain(screen: &CompactScreen) -> Self {
        Self {
            screen: Arc::new(screen.clone()),
            around: Arc::new(Around::default()),
        }
    }

    fn row(&self, e: &Element) -> &str {
        usize::try_from(e.index)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.around.rows.get(i))
            .map_or("", |r| r)
    }

    pub(crate) fn is_twin(&self, e: &Element) -> bool {
        self.around.twins.binary_search(&e.index).is_ok()
    }

    fn first_text(&self, keep: impl Fn(&Element) -> bool) -> Option<&str> {
        self.screen
            .elements
            .iter()
            .filter(|e| e.role == Role::StaticText && keep(e))
            .map(|e| e.label.trim())
            .find(|l| !l.is_empty())
    }

    /// The title of the page: the first text of its navigation bar (what stands under it,
    /// "online", "last seen today", changes by itself), or the names of the bar's buttons
    /// when it has no text (iOS 26 draws a chat's name as a button). For an alert or a sheet
    /// its own first text.
    fn title(&self) -> Option<String> {
        if self.around.front {
            return self.first_text(|_| true).map(str::to_owned);
        }
        let in_bar = |e: &Element| self.around.title_bar.binary_search(&e.index).is_ok();
        if let Some(t) = self.first_text(in_bar) {
            return Some(t.to_owned());
        }
        let names: Vec<String> = self
            .screen
            .elements
            .iter()
            .filter(|e| in_bar(e))
            .map(|e| {
                e.label
                    .chars()
                    .filter(|c| !c.is_numeric())
                    .collect::<String>()
            })
            .filter(|l| !l.trim().is_empty())
            .collect();
        (!names.is_empty()).then(|| names.join(" "))
    }

    /// The first text at the top of a page that has no title.
    fn heading(&self) -> Option<&str> {
        let limit = self.screen.size.height * HEADING_SHARE;
        self.first_text(|e| e.frame.center().y <= limit)
    }

    /// What the page is told from others by when nothing is known of the request.
    fn page(&self) -> (&str, bool, Option<String>) {
        let name = self.title().or_else(|| self.heading().map(str::to_owned));
        (&self.screen.app_bundle_id, self.around.front, name)
    }

    /// Whether `other` shows another page than this look.
    pub(crate) fn left_for(&self, other: &Look) -> bool {
        self.page() != other.page()
    }
}

/// The words a screen is read for: those of the request that say what it is about, and the
/// values of the present run.
#[derive(Clone)]
pub(crate) struct Own {
    /// Place in the key and normal form of each word that says something and is no number.
    words: Vec<(u16, String)>,
    /// Place in the key of each word that holds numbers, and the numbers.
    numbers: Vec<(u16, Vec<String>)>,
    /// Slot and words of each value, the longest first.
    values: Vec<(u32, Vec<String>)>,
}

impl Own {
    pub(crate) fn new(key: &str, values: &Bindings) -> Self {
        let mut words = Vec::new();
        let mut nums = Vec::new();
        let mut first = true;
        for (at, w) in key.split(' ').enumerate() {
            let Ok(at) = u16::try_from(at) else { break };
            if w.starts_with('{') || w.is_empty() {
                continue;
            }
            if has_number(w) {
                nums.push((at, numbers(w)));
            } else if is_content(w, first) {
                words.push((at, w.to_owned()));
            }
            first = false;
        }
        let mut values: Vec<(u32, Vec<String>)> = values
            .iter()
            .map(|(slot, v)| (*slot, tokens(v)))
            .filter(|(_, t)| !t.is_empty())
            .collect();
        values.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        Self {
            words,
            numbers: nums,
            values,
        }
    }

    /// Whether the owner's request holds the number `word`.
    fn holds_number(&self, word: &str) -> bool {
        let here = numbers(word);
        let own = |n: &String| {
            self.numbers.iter().any(|(_, k)| k.contains(n))
                || self
                    .values
                    .iter()
                    .flat_map(|(_, v)| v)
                    .any(|w| has_number(w) && numbers(w).contains(n))
        };
        !here.is_empty() && here.iter().all(own)
    }

    /// The words of `text` for comparing: long numbers that are not the owner's as `#`
    /// (see the module docs).
    fn plain(&self, text: &str) -> Vec<String> {
        tokens(text)
            .into_iter()
            .map(|w| {
                let long = w.chars().filter(|c| c.is_numeric()).count() >= LONG_NUMBER;
                if long && !self.holds_number(&w) {
                    "#".to_owned()
                } else {
                    w
                }
            })
            .collect()
    }

    /// `words` with the values of this run replaced by their slots.
    fn marked(&self, words: &[String]) -> Vec<String> {
        let mut out = Vec::with_capacity(words.len());
        let mut i = 0usize;
        while let Some(w) = words.get(i) {
            let rest = words.get(i..).unwrap_or_default();
            match self.values.iter().find(|(_, v)| rest.starts_with(v)) {
                Some((slot, v)) => {
                    out.push(format!("{{{slot}}}"));
                    i += v.len();
                }
                None => {
                    out.push(w.clone());
                    i += 1;
                }
            }
        }
        out
    }

    /// `text` as it is kept: long numbers out, values marked.
    fn kept(&self, text: &str) -> Vec<String> {
        self.marked(&self.plain(text))
    }

    /// Whether `text` is the one kept as `hash`: as it stands, or with the values of this
    /// run in it. (A value that happens to stand somewhere on every page would else make
    /// the page another one.)
    fn same(&self, hash: u64, text: &str) -> bool {
        let plain = self.plain(text);
        hash == hash_words(&plain) || hash == hash_words(&self.marked(&plain))
    }

    /// `text` for telling whether something new appeared: values marked, times and long
    /// numbers `#` (they change by themselves). Other numbers stay: "3 guests" is not "4
    /// guests".
    fn message(&self, text: &str) -> Vec<String> {
        self.kept(text)
            .into_iter()
            .map(|w| if is_time(&w) { "#".to_owned() } else { w })
            .collect()
    }

    /// [`Self::message`] for the name of a button, where a number counts something the
    /// button is not about ("Basket, 3 items").
    fn button(&self, name: &str) -> Vec<String> {
        self.kept(name)
            .into_iter()
            .map(|w| {
                if !w.starts_with('{') && has_number(&w) {
                    "#".to_owned()
                } else {
                    w
                }
            })
            .collect()
    }

    /// Which of the request's words stand among `words`, or as a part of one
    /// ("alice@example.com" shows Alice): their places in the key.
    fn words_in(&self, words: &[String]) -> impl Iterator<Item = u16> + '_ {
        let here: BTreeSet<String> = words
            .iter()
            .flat_map(|w| {
                w.split(|c: char| !c.is_alphanumeric())
                    .chain(std::iter::once(w.as_str()))
            })
            .map(str::to_owned)
            .collect();
        self.words
            .iter()
            .filter(move |(_, w)| mentions(&here, w))
            .map(|(at, _)| *at)
    }

    fn numbers_in(&self, words: &[String]) -> impl Iterator<Item = u16> + '_ {
        let here: BTreeSet<String> = words
            .iter()
            .filter(|w| has_number(w))
            .flat_map(|w| numbers(w))
            .collect();
        self.numbers
            .iter()
            .filter(move |(_, n)| n.iter().all(|n| here.contains(n)))
            .map(|(at, _)| *at)
    }

    /// Everything of the request that `text` holds: words, numbers and values.
    fn said_by(&self, text: &str) -> BTreeSet<Said> {
        let words = tokens(text);
        self.words_in(&words)
            .chain(self.numbers_in(&words))
            .map(Said::Word)
            .chain(
                self.values
                    .iter()
                    .filter(|(_, v)| holds(&words, v))
                    .map(|(slot, _)| Said::Value(*slot)),
            )
            .collect()
    }

    /// The words and numbers of the request that say something, by place.
    pub(crate) fn places(&self) -> impl Iterator<Item = u16> + '_ {
        self.words
            .iter()
            .map(|(at, _)| *at)
            .chain(self.numbers.iter().map(|(at, _)| *at))
    }

    /// The slots that have a value in this run.
    fn slots(&self) -> impl Iterator<Item = u32> + '_ {
        self.values.iter().map(|(slot, _)| *slot)
    }

    /// Whether the value of `slot` is one number.
    fn is_number(&self, slot: u32) -> bool {
        self.values
            .iter()
            .any(|(s, v)| *s == slot && matches!(v.as_slice(), [w] if has_number(w)))
    }
}

/// A time of day or a date in numbers: digits joined by colons, or by two points or slashes.
fn is_time(word: &str) -> bool {
    let digits = word.chars().filter(|c| c.is_numeric()).count();
    let joins = |c: char| word.chars().filter(|x| *x == c).count();
    digits >= 2 && (joins(':') >= 1 || joins('.') >= 2 || joins('/') >= 2)
}

/// A part of the request a text holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Said {
    Word(u16),
    Value(u32),
}

fn hash_words(words: &[String]) -> u64 {
    fnv1a64(words.join(" ").as_bytes())
}

/// 32 bits are enough to tell the few texts of one page apart, and halve the store.
#[allow(clippy::cast_possible_truncation)] // folded on purpose
fn short_hash(role: &str, words: &[String]) -> u32 {
    let h = fnv1a64(format!("{role}\u{1}{}", words.join(" ")).as_bytes());
    (h >> 32) as u32 ^ h as u32
}

fn is_false(b: &bool) -> bool {
    !*b
}

// ---------------------------------------------------------------------------------------
// A page.
// ---------------------------------------------------------------------------------------

/// What a page looked like: enough to tell it from another page of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    /// Hash of the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<u64>,
    /// Hash of the first text at the top, of a page without a title and only where a wrong
    /// page would do harm (see `Strict`): a greeting or a date changes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    heading: Option<u64>,
    /// An alert or a sheet was in front.
    #[serde(default, skip_serializing_if = "is_false")]
    front: bool,
    /// The words of the request that could be seen beside the title, by place in the key.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    words: Vec<u16>,
    /// The words of the request with a number whose number could be seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    numbers: Vec<u16>,
    /// The slots whose value could be seen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    values: Vec<u32>,
}

/// What a look shows of the request.
struct Shown {
    words: BTreeSet<u16>,
    numbers: BTreeSet<u16>,
    values: BTreeSet<u32>,
}

impl Shown {
    fn on(look: &Look, own: &Own) -> Self {
        let mut out = Shown {
            words: BTreeSet::new(),
            numbers: BTreeSet::new(),
            values: BTreeSet::new(),
        };
        if own.words.is_empty() && own.numbers.is_empty() && own.values.is_empty() {
            return out;
        }
        for e in &look.screen.elements {
            let value = e.value.as_deref().filter(|_| !e.secure);
            for text in [Some(e.label.as_str()), value].into_iter().flatten() {
                let words = tokens(text);
                out.words.extend(own.words_in(&words));
                out.numbers.extend(own.numbers_in(&words));
                out.values.extend(
                    own.values
                        .iter()
                        .filter(|(_, v)| holds(&words, v))
                        .map(|(slot, _)| *slot),
                );
            }
        }
        out
    }
}

impl Sight {
    /// The page of `look`; with `strict` its heading counts when it has no title.
    pub(crate) fn of(look: &Look, own: &Own, strict: bool) -> Self {
        let title = look.title().map(|t| own.kept(&t));
        let heading = if title.is_none() && strict {
            look.heading().map(|h| own.kept(h))
        } else {
            None
        };
        let shown = Shown::on(look, own);
        // A word the title holds is seen when the title is the same.
        let titled: BTreeSet<u16> = title
            .as_deref()
            .map(|t| own.words_in(t).collect())
            .unwrap_or_default();
        Self {
            title: title.as_deref().map(hash_words),
            heading: heading.as_deref().map(hash_words),
            front: look.around.front,
            words: shown.words.difference(&titled).copied().collect(),
            numbers: shown.numbers.into_iter().collect(),
            values: shown.values.into_iter().collect(),
        }
    }

    /// The request's words and numbers that can be seen on `look`, its title included.
    pub(crate) fn said_on(look: &Look, own: &Own) -> BTreeSet<u16> {
        let shown = Shown::on(look, own);
        shown.words.union(&shown.numbers).copied().collect()
    }

    /// Whether anything tells this page from another one of the app. A title that is only a
    /// long number (kept as `#`) does not.
    pub(crate) fn tells_the_page(&self, look: &Look, own: &Own) -> bool {
        let clear = |t: &str| {
            let words = own.kept(t);
            !words.is_empty() && !words.iter().any(|w| w == "#")
        };
        let named = match look.title() {
            Some(t) => clear(&t),
            None => self.heading.is_some() && look.heading().is_some_and(clear),
        };
        named || !self.words.is_empty() || !self.values.is_empty()
    }

    /// Whether `look` is of this page: the same alert or none, the same title or none, the
    /// same heading where it counted.
    pub(crate) fn is_page(&self, look: &Look, own: &Own) -> bool {
        let same_title = match (self.title, look.title()) {
            (Some(h), Some(t)) => own.same(h, &t),
            (None, None) => true,
            _ => false,
        };
        let same_heading = self
            .heading
            .is_none_or(|h| look.heading().is_some_and(|t| own.same(h, t)));
        self.front == look.around.front && same_title && same_heading
    }

    /// Whether `look` shows of the request what the page showed then: every word, every value
    /// that is `typed` by now, and exactly the same of its numbers (one that is there now
    /// and was not says that what the step was to bring about is there already). A value that
    /// stood there before it was typed ("running late" from yesterday) was there by chance.
    pub(crate) fn shows_the_same(&self, look: &Look, own: &Own, typed: &BTreeSet<u32>) -> bool {
        let now = Shown::on(look, own);
        let numbers: BTreeSet<u16> = self.numbers.iter().copied().collect();
        let new_number = now
            .values
            .iter()
            .any(|v| own.is_number(*v) && !self.values.contains(v));
        self.words.iter().all(|w| now.words.contains(w))
            && self
                .values
                .iter()
                .all(|v| now.values.contains(v) || !typed.contains(v))
            && now.numbers == numbers
            && !new_number
    }
}

/// Whether a number of the request can be seen on `after` that could not on `before`.
pub(crate) fn number_appeared(before: &Look, after: &Look, own: &Own) -> bool {
    let (b, a) = (Shown::on(before, own), Shown::on(after, own));
    !a.numbers.is_subset(&b.numbers)
        || a.values
            .difference(&b.values)
            .any(|slot| own.is_number(*slot))
}

// ---------------------------------------------------------------------------------------
// A control.
// ---------------------------------------------------------------------------------------

/// What a step's control looked like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// Hash of its name.
    name: u64,
    /// Hash of the row or container around it, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    row: Option<u64>,
    /// Hash of the first part of a name with several ("Anna" of "Anna, On my way, 9:41"),
    /// where that part is what the request names and the step opened something: the rest of
    /// such a row changes by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    head: Option<u64>,
    /// Hash of its state: selected or not, and its value where the value is a state (see
    /// [`state`]). `None` for a text field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    state: Option<u64>,
    /// For a text field: whether it was empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    empty: Option<bool>,
    /// Texts beside it that the step made go away, as short hashes: a state that is not
    /// shown on the control ("Off", "2 guests"). They have to be there again.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    beside: Vec<u32>,
    /// The step opened another page, so a value that is no state ("HomeNet" beside Wi-Fi) is
    /// only news about what is behind it.
    #[serde(default, skip_serializing_if = "is_false")]
    opens: bool,
    /// Its place among the controls like it, when the request does not name it: then the
    /// place may be what it was chosen by ("the one at the top" in any language), or that
    /// there was no other.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    place: Option<Place>,
    /// How many other controls held as much of the request as it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    rivals: Option<u16>,
}

/// The page and the control a step was learned on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// The page.
    #[serde(default)]
    pub(crate) page: Sight,
    /// The control, for a step that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mark: Option<Mark>,
}

impl Seen {
    /// What tells the step's control from others: its name and its row.
    pub(crate) fn control(&self) -> Option<(u64, Option<u64>)> {
        self.mark.as_ref().map(|m| (m.name, m.row))
    }
}

/// Values that say a control is on, off or in between. Other values are content.
fn is_state(value: &str) -> bool {
    matches!(
        value.trim().to_lowercase().as_str(),
        "0" | "1"
            | "2"
            | "on"
            | "off"
            | "true"
            | "false"
            | "yes"
            | "no"
            | "mixed"
            | "checked"
            | "unchecked"
            | "not checked"
            | "selected"
            | "not selected"
            | "enabled"
            | "disabled"
            | "expanded"
            | "collapsed"
    )
}

/// The name of a control: its label, or a text field's placeholder.
fn name_of(e: &Element) -> &str {
    if e.label.trim().is_empty() && e.role.is_text_input() {
        return e.placeholder.as_deref().unwrap_or_default();
    }
    &e.label
}

/// The first of several parts of a name.
fn head_of(name: &str) -> Option<&str> {
    name.split_once(", ")
        .map(|(head, _)| head.trim())
        .filter(|h| !h.is_empty())
}

/// Whether a text field shows no text of its own.
pub(crate) fn is_empty_field(e: &Element) -> bool {
    let value = e.value.as_deref().unwrap_or_default().trim();
    value.is_empty() || e.placeholder.as_deref().map(str::trim) == Some(value)
}

/// The state of a control as it is kept. When the step `opens` another page only a value
/// that is a state counts; of a tab only whether it is selected (its value is a badge).
fn state(e: &Element, opens: bool, own: &Own) -> Option<u64> {
    if e.role.is_text_input() {
        return None;
    }
    let value = e
        .value
        .as_deref()
        .filter(|_| e.role != Role::Tab)
        .filter(|v| !opens || is_state(v))
        .map(|v| {
            if is_state(v) {
                v.trim().to_lowercase()
            } else {
                own.kept(v).join(" ")
            }
        });
    Some(fnv1a64(
        format!("{}\u{1}{}", e.selected, value.unwrap_or_default()).as_bytes(),
    ))
}

/// Whether `a` and `b` are drawn as two of a kind: the rows of a list (same column), the
/// tiles of a grid (same size).
fn alike(a: &Element, b: &Element) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() <= ALIGNED;
    a.role == b.role
        && near(a.frame.width, b.frame.width)
        && (near(a.frame.x, b.frame.x) || near(a.frame.height, b.frame.height))
}

/// Where a control stands among the controls like it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    /// There is none like it.
    Alone,
    /// So many of them stand before it.
    Among(u16),
}

/// How many controls like `target` stand before it, and how many there are.
fn others_like(look: &Look, target: &Element) -> (u16, u16) {
    let count = |before: bool| {
        let n = look
            .screen
            .elements
            .iter()
            .filter(|e| e.index != target.index && alike(e, target))
            .filter(|e| !before || e.index < target.index)
            .count();
        u16::try_from(n).unwrap_or(u16::MAX)
    };
    (count(true), count(false))
}

/// Whether a control belongs to the page itself and is not one of its contents.
fn is_fixed(look: &Look, e: &Element) -> bool {
    e.role == Role::Tab || look.around.bars.binary_search(&e.index).is_ok()
}

/// Whether nothing on the page is like `e`: then it was not chosen among several.
pub(crate) fn is_no_choice(look: &Look, e: &Element) -> bool {
    is_fixed(look, e) || others_like(look, e).1 == 0
}

/// The place of `target` among the controls like it, where that may say something. Which of
/// several switches or fields is meant is said by their names, not by their order.
fn place_of(look: &Look, target: &Element) -> Option<Place> {
    if is_fixed(look, target) || target.role.is_text_input() {
        return None;
    }
    let by_name = matches!(target.role, Role::Switch | Role::Slider | Role::Picker);
    match others_like(look, target) {
        (_, 0) => Some(Place::Alone),
        _ if by_name => None,
        (before, _) => Some(Place::Among(before)),
    }
}

/// Whether the first part of the name of `e` holds something of the request ("Sam Carter, See
/// you!, 9:41" for "tell Sam ...") and no other control's does.
pub(crate) fn is_only_one_called_so(look: &Look, e: &Element, own: &Own) -> bool {
    head_of(name_of(e)).is_some_and(|h| !own.said_by(h).is_empty())
        && rivals(look, e, own, true) == Some(0)
}

/// How many controls of the kind of `target` hold everything of the request that it holds;
/// `None` when it holds nothing of it. With `by_head`, and where the first part of its name
/// holds all of that (the sender of a mail), only the first parts are compared: a mail that
/// mentions Anna is not from her, and that Sam's last message repeats the request does not
/// make him another Sam.
fn rivals(look: &Look, target: &Element, own: &Own, by_head: bool) -> Option<u16> {
    let whole = |e: &Element| own.said_by(&format!("{} {}", name_of(e), look.row(e)));
    let first = |e: &Element| own.said_by(head_of(name_of(e)).unwrap_or(name_of(e)));
    let by_head = by_head || (head_of(name_of(target)).is_some() && first(target) == whole(target));
    let said = |e: &Element| if by_head { first(e) } else { whole(e) };
    let its = said(target);
    if its.is_empty() {
        return None;
    }
    let n = look
        .screen
        .elements
        .iter()
        .filter(|e| e.index != target.index && e.role == target.role)
        .filter(|e| its.is_subset(&said(e)))
        .count();
    Some(u16::try_from(n).unwrap_or(u16::MAX))
}

/// Names too common to find a control by when its fingerprint is not there.
const GENERIC_NAMES: &[&str] = &[
    "ok", "done", "continue", "yes", "no", "allow", "delete", "send", "pay", "buy", "confirm",
    "cancel", "next", "back", "close", "save", "submit", "remove", "accept", "agree",
];

/// Why a control was not found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Unfound {
    Missing,
    Several(usize),
}

impl Mark {
    /// The mark of `target`, chosen on `look`, where the step led to `after`. `named`: whether
    /// the request (or the skill) names it.
    pub(crate) fn of(
        look: &Look,
        after: Option<&Look>,
        target: &Element,
        own: &Own,
        named: Named,
    ) -> Self {
        let row = look.row(target);
        let opens = after.is_some_and(|a| look.left_for(a));
        let head = head_of(name_of(target))
            .filter(|_| opens && named != Named::No)
            .filter(|h| named == Named::Head || !own.said_by(h).is_empty())
            .map(|h| hash_words(&own.kept(h)));
        Self {
            name: hash_words(&own.kept(name_of(target))),
            row: (!row.trim().is_empty()).then(|| hash_words(&own.kept(row))),
            state: state(target, opens, own),
            empty: target.role.is_text_input().then(|| is_empty_field(target)),
            beside: after
                .filter(|_| !opens && !target.role.is_text_input())
                .map(|a| changed_beside(look, a, target, own))
                .unwrap_or_default(),
            opens,
            place: place_of(look, target).filter(|_| named == Named::No),
            rivals: rivals(look, target, own, head.is_some()),
            head,
        }
    }

    /// Finds the control on `look`: by its fingerprint, which has to be the only one and
    /// carry the same name; else by kind, name and row, where a value of this run may stand
    /// in the place of the one it was learned with; else, for a row the request names, by
    /// the first part of its name.
    pub(crate) fn find<'l>(
        &self,
        fingerprint: Option<u64>,
        role: Option<&Role>,
        look: &'l Look,
        own: &Own,
    ) -> Result<&'l Element, Unfound> {
        let all = &look.screen.elements;
        let same_role = |e: &&Element| role.is_none_or(|r| *r == e.role);
        if let Some(fp) = fingerprint {
            let hits: Vec<&Element> = all.iter().filter(|e| e.fingerprint == fp).collect();
            match hits.as_slice() {
                [] => {}
                [one] if same_role(one) && own.same(self.name, name_of(one)) => return Ok(one),
                [_] => return Err(Unfound::Missing),
                many => return Err(Unfound::Several(many.len())),
            }
        }
        if role.is_none() {
            return Err(Unfound::Missing);
        }
        let hits: Vec<&Element> = all
            .iter()
            .filter(same_role)
            .filter(|e| own.same(self.name, name_of(e)) && self.same_row(look.row(e), own))
            .collect();
        match hits.as_slice() {
            [] => {}
            // Only a name of its own: two letters or more, or a field that is the only one.
            [one] if self.is_specific(one, all) => return Ok(one),
            [_] => return Err(Unfound::Missing),
            many => return Err(Unfound::Several(many.len())),
        }
        let Some(head) = self.head else {
            return Err(Unfound::Missing);
        };
        let hits: Vec<&Element> = all
            .iter()
            .filter(same_role)
            .filter(|e| own.same(head, head_of(name_of(e)).unwrap_or(name_of(e))))
            .collect();
        match hits.as_slice() {
            [] => Err(Unfound::Missing),
            [one] => Ok(one),
            many => Err(Unfound::Several(many.len())),
        }
    }

    fn same_row(&self, row: &str, own: &Own) -> bool {
        match self.row {
            Some(h) => own.same(h, row),
            None => row.trim().is_empty(),
        }
    }

    fn is_specific(&self, e: &Element, all: &[Element]) -> bool {
        let name = name_of(e)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if e.role.is_text_input() && name.is_empty() {
            return all.iter().filter(|o| o.role.is_text_input()).count() == 1;
        }
        name.chars().count() >= 2 && !GENERIC_NAMES.contains(&name.as_str())
    }

    /// Whether the step changed something beside the control that has to be there again
    /// before it is taken again.
    pub(crate) fn starts_from_what_is_shown(&self) -> bool {
        !self.beside.is_empty()
    }

    /// Whether `e` on `look` is in the state it was learned in.
    pub(crate) fn same_state(&self, look: &Look, e: &Element, own: &Own) -> bool {
        let empty = e.role.is_text_input().then(|| is_empty_field(e));
        if self.state != state(e, self.opens, own) || self.empty != empty {
            return false;
        }
        if self.beside.is_empty() {
            return true;
        }
        let shown = messages(look, own);
        self.beside.iter().all(|t| shown.contains(t))
    }

    /// Whether nothing else on `look` could be meant as well as `e`: it is no twin, it has
    /// its old place where the place may have been the reason, and no more controls than
    /// then answer to the request's words.
    pub(crate) fn still_the_one(&self, look: &Look, e: &Element, own: &Own) -> bool {
        let rivals = rivals(look, e, own, self.head.is_some());
        !look.is_twin(e)
            && self.place.is_none_or(|p| place_of(look, e) == Some(p))
            && rivals.unwrap_or(0) <= self.rivals.unwrap_or(0)
    }
}

/// Whether the owner's words name a control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Named {
    /// Its whole name.
    Whole,
    /// The first part of its name.
    Head,
    No,
}

/// See [`Named`]; `is_owners` tells whether a piece of text is made of the owner's words.
pub(crate) fn named(e: &Element, is_owners: impl Fn(&str) -> bool) -> Named {
    if is_owners(name_of(e)) {
        Named::Whole
    } else if head_of(name_of(e)).is_some_and(is_owners) {
        Named::Head
    } else {
        Named::No
    }
}

/// Every text that belongs to a control: its name and its row.
pub(crate) fn texts_of(look: &Look, e: &Element) -> [String; 2] {
    [name_of(e).to_owned(), look.row(e).to_owned()]
}

// ---------------------------------------------------------------------------------------
// An end.
// ---------------------------------------------------------------------------------------

/// The texts the last step made appear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Appeared {
    /// Not kept: the step went to another page, which its title and its controls tell.
    Page,
    /// A few: whatever else appears is news the model has to read.
    Texts(Vec<u32>),
    /// Many: content that is another one each time.
    Content,
}

/// What the last screen of the run that taught a flow looked like.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct End {
    /// The app in front.
    app: String,
    /// The page.
    #[serde(default)]
    page: Sight,
    /// The state of the last step's control afterwards (`None`: it was gone, or the step
    /// has none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<u64>,
    /// The buttons, switches and fields, as short hashes, ascending.
    #[serde(default)]
    controls: Vec<u32>,
    /// The fewest of them an end that was right has shown.
    #[serde(default)]
    least: u16,
    /// What the last step made appear.
    appeared: Appeared,
}

fn is_control(role: &Role) -> bool {
    role.is_text_input()
        || role.is_menu_item()
        || matches!(
            role,
            Role::Button | Role::Switch | Role::Slider | Role::Picker | Role::Tab
        )
}

fn controls(look: &Look, own: &Own) -> BTreeSet<u32> {
    look.screen
        .elements
        .iter()
        .filter(|e| is_control(&e.role))
        .map(|e| short_hash(e.role.as_str(), &own.button(name_of(e))))
        .collect()
}

/// The texts of an element that is no control.
fn texts(e: &Element) -> impl Iterator<Item = &str> {
    [
        Some(e.label.as_str()),
        e.value.as_deref().filter(|_| !e.secure),
    ]
    .into_iter()
    .flatten()
    .filter(|t| !t.trim().is_empty() && !is_control(&e.role))
}

fn messages(look: &Look, own: &Own) -> BTreeSet<u32> {
    look.screen
        .elements
        .iter()
        .flat_map(texts)
        .map(|t| short_hash("", &own.message(t)))
        .collect()
}

/// Whether `e` stands beside `target`: in the same row, or right above or below it.
fn is_beside(e: &Element, target: &Element) -> bool {
    let overlap = |a: f64, a_len: f64, b: f64, b_len: f64| a < b + b_len && b < a + a_len;
    let (a, b) = (&e.frame, &target.frame);
    let same_row = overlap(a.y, a.height, b.y, b.height);
    let same_column = overlap(a.x, a.width, b.x, b.width);
    let gap = (a.y - b.max_y()).max(b.y - a.max_y());
    same_row || (same_column && gap <= CLOSE)
}

/// What stood beside `target` and is gone after the step ("Off", "2 guests"): the state the
/// step changed, where the control does not show it itself. Bars are left out: what counts
/// there is not what the step is about.
fn changed_beside(before: &Look, after: &Look, target: &Element, own: &Own) -> Vec<u32> {
    let left = messages(after, own);
    let mut out: Vec<u32> = before
        .screen
        .elements
        .iter()
        .filter(|e| before.around.bars.binary_search(&e.index).is_err())
        .filter(|e| is_beside(e, target))
        .flat_map(texts)
        .map(|t| short_hash("", &own.message(t)))
        .filter(|h| !left.contains(h))
        .collect();
    out.sort_unstable();
    out.dedup();
    out.truncate(MAX_BESIDE);
    out
}

/// The last step of a flow, for reading its end.
#[derive(Clone, Copy)]
pub(crate) struct Last<'a> {
    /// The screen before it.
    pub before: &'a Look,
    /// Its control.
    pub mark: Option<&'a Mark>,
    pub fingerprint: Option<u64>,
    pub role: Option<&'a Role>,
    /// It cannot be taken back (a purchase, a message...): whatever its page says afterwards
    /// matters.
    pub risky: bool,
}

impl Last<'_> {
    /// The state of its control on `end`.
    fn state_on(&self, end: &Look, own: &Own) -> Option<u64> {
        let e = self
            .mark?
            .find(self.fingerprint, self.role, end, own)
            .ok()?;
        let filled = e.role.is_text_input().then(|| u64::from(is_empty_field(e)));
        filled.or_else(|| state(e, false, own))
    }
}

impl End {
    /// The end of a run on `end`. `None` when it cannot be kept: then the model looks at the
    /// end each time.
    pub(crate) fn of(end: &Look, last: Last<'_>, own: &Own) -> Option<Self> {
        let moved = last.before.left_for(end);
        let appeared: Vec<u32> = messages(end, own)
            .difference(&messages(last.before, own))
            .copied()
            .collect();
        let appeared = match (moved, last.risky) {
            (true, false) => Appeared::Page,
            _ if appeared.len() <= MESSAGE_TEXTS => Appeared::Texts(appeared),
            // What a purchase led to is not told from a page full of news.
            (_, true) => return None,
            _ => Appeared::Content,
        };
        let controls = controls(end, own);
        if controls.len() > MAX_CONTROLS {
            return None;
        }
        Some(Self {
            app: end.screen.app_bundle_id.clone(),
            page: Sight::of(end, own, true),
            target: if moved { None } else { last.state_on(end, own) },
            least: u16::try_from(controls.len()).unwrap_or(u16::MAX),
            controls: controls.into_iter().collect(),
            appeared,
        })
    }

    /// The app in front at the end.
    pub(crate) fn app(&self) -> &str {
        &self.app
    }

    /// Whether `look` shows the page of the end (what it says may differ).
    pub(crate) fn is_the_page(&self, look: &Look, own: &Own) -> bool {
        self.app == look.screen.app_bundle_id
            && self.page.is_page(look, own)
            && self.page.shows_the_same(look, own, &own.slots().collect())
    }

    /// Whether `look` is this end: the page, the last control in the same state, no button
    /// that was not there and most of those that were, and no message that did not appear
    /// then.
    pub(crate) fn is(&self, look: &Look, last: Last<'_>, own: &Own) -> bool {
        if !self.is_the_page(look, own) {
            return false;
        }
        let moved = last.before.left_for(look);
        if !matches!(self.appeared, Appeared::Page)
            && !moved
            && self.target != last.state_on(look, own)
        {
            return false;
        }
        // What was typed from the request and now stands on the page is what was wanted.
        let wanted: BTreeSet<u32> = own
            .slots()
            .map(|slot| short_hash("", &[format!("{{{slot}}}")]))
            .collect();
        let new_texts: Vec<u32> = messages(look, own)
            .difference(&messages(last.before, own))
            .filter(|t| !wanted.contains(t))
            .copied()
            .collect();
        let now = controls(look, own);
        let known: BTreeSet<u32> = self.controls.iter().copied().collect();
        let there = now.intersection(&known).count();
        let enough = there * 100 >= usize::from(self.least) * SAME_CONTROLS_PERCENT;
        match &self.appeared {
            Appeared::Page => now.is_subset(&known) && enough,
            Appeared::Texts(texts) => {
                now.is_subset(&known) && enough && new_texts.iter().all(|t| texts.contains(t))
            }
            // Results again, not one line that says there are none.
            Appeared::Content => enough && new_texts.len() > MESSAGE_TEXTS / 2,
        }
    }

    /// Takes over what another end that was right looked like: "Delivered" may stand under a
    /// message or not yet. `other` is the newer one.
    pub(crate) fn joined_with(self, other: End) -> End {
        if self.app != other.app || self.page.title != other.page.title {
            return other;
        }
        let join = |a: &[u32], b: &[u32]| -> Vec<u32> {
            a.iter()
                .chain(b)
                .copied()
                .collect::<BTreeSet<u32>>()
                .into_iter()
                .collect()
        };
        let controls = join(&self.controls, &other.controls);
        let appeared = match (&self.appeared, &other.appeared) {
            (Appeared::Texts(a), Appeared::Texts(b)) => Appeared::Texts(join(a, b)),
            _ => other.appeared.clone(),
        };
        // What grows without end tells nothing any more: start again from the newer one.
        if controls.len() > MAX_CONTROLS
            || matches!(&appeared, Appeared::Texts(t) if t.len() > MESSAGE_TEXTS * 4)
        {
            return other;
        }
        End {
            controls,
            least: self.least.min(other.least),
            appeared,
            ..other
        }
    }
}
