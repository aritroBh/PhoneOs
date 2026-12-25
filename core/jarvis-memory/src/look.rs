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

mod control;
mod end;
mod page;

pub(crate) use control::{
    called, goes_back, is_called, is_no_choice, is_only_one_called_so, leads_on, named, said_of,
    says_what_is_meant, texts_of, Mark, Named, Seen, Unfound,
};
pub(crate) use end::{End, Last, Way};
pub(crate) use page::{number_appeared, Reading, Sight};

/// Numbers of this many digits are not even hashed (one-time codes have four or more).
const LONG_NUMBER: usize = 4;
/// Part of the screen's height in which a page without a navigation bar has its heading.
const HEADING_SHARE: f64 = 0.25;

/// The website a page shows. All pages of a browser look alike to a routine otherwise: they
/// have no title bar, and any site may have a field called "Email" and a button "Send".
#[derive(Clone, Default, PartialEq, Eq)]
pub enum Site {
    /// None: a page of an app (what an app shows of the web is taken for a page of its own).
    #[default]
    None,
    /// The one with this address, as the session writes it.
    Of(Arc<str>),
    /// One whose address cannot be read.
    Unread,
}

impl Site {
    /// Whether this and `other` are known to be two.
    pub(crate) fn is_another(&self, other: &Site) -> bool {
        self != other && *self != Site::Unread && *other != Site::Unread
    }
}

/// Which part of a screen an element belongs to: a page of the web can draw a control that is
/// called like one of the app's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Part {
    /// The app's own.
    #[default]
    App,
    /// The web page it shows.
    Web,
    /// A page inside that page.
    Frame,
}

impl Part {
    fn is_app(&self) -> bool {
        *self == Part::App
    }
}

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
    /// Elements (by index, ascending) inside a web page.
    pub web: Vec<u32>,
    /// Those of them inside a page of another site that the web page holds.
    pub frames: Vec<u32>,
    /// The website, in a browser.
    pub site: Site,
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

    /// The bytes of text on the listed elements.
    pub(crate) fn text_len(&self) -> usize {
        let len = |t: &Option<String>| t.as_ref().map_or(0, String::len);
        let elements = self.screen.elements.iter();
        elements
            .map(|e| e.label.len() + len(&e.value) + len(&e.placeholder))
            .sum()
    }

    fn row(&self, e: &Element) -> &str {
        usize::try_from(e.index)
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| self.around.rows.get(i))
            .map_or("", |r| r)
    }

    /// Whether `e` stands in a navigation bar, a tab bar or a toolbar.
    pub(crate) fn is_in_a_bar(&self, e: &Element) -> bool {
        self.around.bars.binary_search(&e.index).is_ok()
    }

    /// Whether `e` is a text field of the browser itself ("Address"): what is written there is
    /// the same to it whichever website is open.
    pub(crate) fn is_the_browsers_field(&self, e: &Element) -> bool {
        self.around.site != Site::None && e.role.is_text_input() && self.part_of(e) == Part::App
    }

    /// This look without what the web page shows.
    pub(crate) fn without_the_web(&self) -> Look {
        let mut screen = (*self.screen).clone();
        screen.elements.retain(|e| self.part_of(e) == Part::App);
        Look {
            screen: Arc::new(screen),
            around: self.around.clone(),
        }
    }

    /// The part of the screen `e` belongs to.
    pub(crate) fn part_of(&self, e: &Element) -> Part {
        let is_in = |list: &[u32]| list.binary_search(&e.index).is_ok();
        if is_in(&self.around.frames) {
            Part::Frame
        } else if is_in(&self.around.web) {
            Part::Web
        } else {
            Part::App
        }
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
    pub(crate) fn title(&self) -> Option<String> {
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
    fn page(&self) -> (&str, &Site, bool, Option<String>) {
        let name = self.title().or_else(|| self.heading().map(str::to_owned));
        let app = &self.screen.app_bundle_id;
        (app, &self.around.site, self.around.front, name)
    }

    /// Whether `other` shows another page than this look.
    pub(crate) fn left_for(&self, other: &Look) -> bool {
        self.page() != other.page()
    }

    /// Whether `later`, a look some seconds later, shows this page: the same app and website,
    /// the same title (or heading, where there is no title) in whatever letter case, and no
    /// alert or sheet in front, then or now. Not where that cannot be told: a page without a
    /// name, a website whose address cannot be read.
    pub fn is_the_page_of(&self, later: &Look) -> bool {
        let (app, site, front, name) = self.page();
        let (app_now, site_now, front_now, name_now) = later.page();
        let small = |name: Option<String>| name.map(|n| n.to_lowercase());
        app == app_now
            && site == site_now
            && *site != Site::Unread
            && !front
            && !front_now
            && name.is_some()
            && small(name) == small(name_now)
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
    /// Every word of the key.
    all: BTreeSet<String>,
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
            all: key.split(' ').map(str::to_owned).collect(),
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

    /// The slot whose value `words` start with, and how many words that takes.
    fn value_at(&self, words: &[String]) -> Option<(u32, usize)> {
        self.values
            .iter()
            .find(|(_, v)| words.starts_with(v))
            .map(|(slot, v)| (*slot, v.len()))
    }

    /// `words` with the values of this run replaced by their slots.
    fn marked(&self, words: &[String]) -> Vec<String> {
        let mut out = Vec::with_capacity(words.len());
        let mut i = 0usize;
        while let Some(w) = words.get(i) {
            match self.value_at(words.get(i..).unwrap_or_default()) {
                Some((slot, n)) => {
                    out.push(format!("{{{slot}}}"));
                    i += n;
                }
                None => {
                    out.push(w.clone());
                    i += 1;
                }
            }
        }
        out
    }

    /// The words of the value of `slot`.
    fn value(&self, slot: u32) -> &[String] {
        self.values
            .iter()
            .find(|(s, _)| *s == slot)
            .map_or(&[], |(_, v)| v)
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

    /// Whether the request is about nothing but what `names` say: "open the calendar app" is
    /// about the app called Calendar.
    pub(crate) fn is_only_about(&self, names: &[&str]) -> bool {
        let known: BTreeSet<String> = names
            .iter()
            .flat_map(|n| tokens(n))
            .chain(["app".to_owned()])
            .collect();
        self.values.is_empty()
            && self.numbers.is_empty()
            && self.words.iter().all(|(_, w)| mentions(&known, w))
    }

    /// Whether `text` is made of the request's words and values alone.
    pub(crate) fn is_all_of_it(&self, text: &str) -> bool {
        let words = self.kept(text);
        let is_own = |w: &String| self.all.contains(w) || w.starts_with('{');
        !words.is_empty() && words.iter().all(is_own)
    }

    /// Whether `text` holds something of the request.
    pub(crate) fn is_mentioned_in(&self, text: &str) -> bool {
        !self.said_by(text).is_empty()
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

// What an element says.

/// The name of a control: its label, or a text field's placeholder.
pub(crate) fn name_of(e: &Element) -> &str {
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

fn is_control(role: &Role) -> bool {
    role.is_text_input()
        || role.is_menu_item()
        || matches!(
            role,
            Role::Button | Role::Switch | Role::Slider | Role::Picker | Role::Tab
        )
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
