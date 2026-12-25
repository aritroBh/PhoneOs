//! A page of an app: which one it is, and what it shows of the request.

use std::collections::BTreeSet;

use jarvis_proto::{Element, Role};
use serde::{Deserialize, Serialize};

use super::{
    hash_words, head_of, is_empty_field, is_false, is_state, name_of, short_hash, Look, Own, Said,
};
use crate::flow::fnv1a64;
use crate::words::{has_number, holds, tokens};

/// What a page looked like: enough to tell it from another page of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    /// Hash of the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) title: Option<u64>,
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
    /// What was on, off or selected.
    #[serde(default, skip_serializing_if = "States::is_none")]
    states: States,
    /// The text fields that were filled, as short hashes: with which words of the request, or
    /// with something else. "Add" was pressed because the item stood in the field already;
    /// with another text there it would add that.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    fields: BTreeSet<u32>,
    /// Hash of everything it said, where a routine begins on it with a step that does
    /// something and neither its title nor the control says for what: the product whose "Add
    /// to basket" is pressed for "the usual" is told by this alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    texts: Option<u64>,
}

/// The filled text fields of a page: for each the hash of its name with what stands in it, and
/// that of its name with "something".
fn filled_fields<'a>(look: &'a Look, own: &'a Own) -> impl Iterator<Item = (&'a str, u32, u32)> {
    let filled = |e: &&Element| e.role.is_text_input() && !e.secure && !is_empty_field(e);
    look.screen.elements.iter().filter(filled).map(|e| {
        let value = e.value.as_deref().unwrap_or_default();
        // Without its value: a field without a label is not called like what stands in it.
        let name = own.button(name_of(e)).join(" ");
        (
            value,
            short_hash(&name, &own.kept(value)),
            short_hash(&name, &["\u{1}".to_owned()]),
        )
    })
}

/// Texts kept of a page (see [`Sight::keep_texts`]). A page that says more is not compared as
/// a whole.
const MAX_TEXTS: usize = 40;

/// The names and texts of a page. Numbers that are not the owner's count something and are
/// left out ("In your basket: 2"), and so is what stands in a field.
fn all_texts(look: &Look, own: &Own) -> BTreeSet<u32> {
    look.screen
        .elements
        .iter()
        .flat_map(|e| {
            let value = e.value.as_deref().filter(|_| !e.role.is_text_input());
            [Some(name_of(e)), value]
        })
        .flatten()
        .filter(|t| !t.trim().is_empty())
        .map(|t| short_hash("", &own.button(t)))
        .collect()
}

/// What a page is read for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reading {
    /// A step on a control the request names: nothing else on the page decided it.
    OnNamed,
    /// Any other step: the way on, or away from here.
    OnOther,
    /// The end of the run.
    End,
}

/// One hash of a set of them, `None` of an empty one: however many controls a page has, a step
/// keeps one number.
fn hash_all(hashes: &BTreeSet<u32>) -> Option<u64> {
    let bytes: Vec<u8> = hashes.iter().flat_map(|h| h.to_le_bytes()).collect();
    (!bytes.is_empty()).then(|| fnv1a64(&bytes))
}

/// The states of the controls of a page, as one hash. What was so already when a routine was
/// learned ("Wi-Fi is on, nothing to do") is no step of it: it has to be so again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum States {
    /// Of the controls the request names; `None` when none of them was on or off.
    Named(Option<u64>),
    /// The request names no such control: of every switch and of whatever else is on, off or
    /// selected.
    All(u64),
}

impl Default for States {
    fn default() -> Self {
        States::Named(None)
    }
}

impl States {
    fn is_none(&self) -> bool {
        *self == States::Named(None)
    }

    fn on(look: &Look, own: &Own, reading: Reading) -> Self {
        let named = Self::named(look, own, reading == Reading::End);
        match Self::all(look, own) {
            Some(all) if named.is_none() && reading != Reading::OnNamed => States::All(all),
            _ => States::Named(named),
        }
    }

    /// Whether `look` shows these states and no others.
    fn are_on(&self, look: &Look, own: &Own, at_the_end: bool) -> bool {
        let named = Self::named(look, own, at_the_end);
        match self {
            States::Named(then) => named == *then,
            States::All(then) => named.is_none() && Self::all(look, own) == Some(*then),
        }
    }

    /// At the end every value of a control the request names counts ("Wi-Fi: HomeNet"): the
    /// model read it when it said that the task was done.
    fn named(look: &Look, own: &Own, at_the_end: bool) -> Option<u64> {
        let counts = |e: &Element, value: Option<&str>| {
            e.role == Role::Switch || e.selected || value.is_some_and(|v| is_state(v) || at_the_end)
        };
        Self::of(look, own, |e, value| {
            counts(e, value) && !own.said_by(name_of(e)).is_empty()
        })
    }

    /// A number alone ("1", "2") is a state on a switch only; elsewhere it counts something.
    fn all(look: &Look, own: &Own) -> Option<u64> {
        Self::of(look, own, |e, value| {
            e.role == Role::Switch
                || e.selected
                || value.is_some_and(|v| is_state(v) && !has_number(v))
        })
    }

    fn of(look: &Look, own: &Own, counts: impl Fn(&Element, Option<&str>) -> bool) -> Option<u64> {
        let mut out = BTreeSet::new();
        for e in &look.screen.elements {
            if e.role.is_text_input() || e.role == Role::StaticText {
                continue;
            }
            // A tab's value is a badge.
            let value = e
                .value
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty() && e.role != Role::Tab);
            if !counts(e, value) {
                continue;
            }
            let state = match value {
                Some(v) if is_state(v) => v.to_lowercase(),
                Some(v) => own.button(v).join(" "),
                None => String::new(),
            };
            let name = head_of(name_of(e)).unwrap_or(name_of(e));
            out.insert(short_hash(
                &format!("{} {state}", e.selected),
                &own.button(name),
            ));
        }
        hash_all(&out)
    }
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
    /// At least as many values as this holds when it is stored (`Flow::values`).
    pub(super) fn values(&self) -> usize {
        let lists = self.words.len() + self.numbers.len() + self.values.len() + self.fields.len();
        12 + lists
    }

    /// The page of `look`, read for `reading`; with `strict` its heading counts when it has no
    /// title.
    pub(crate) fn of(look: &Look, own: &Own, strict: bool, reading: Reading) -> Self {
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
            states: States::on(look, own, reading),
            fields: filled_fields(look, own)
                .map(|(value, text, any)| if own.is_all_of_it(value) { text } else { any })
                .collect(),
            texts: None,
        }
    }

    /// Whether the same fields of `look` are filled, and with the request's words where they
    /// were.
    pub(crate) fn is_filled_the_same(&self, look: &Look, own: &Own) -> bool {
        let now: Vec<(&str, u32, u32)> = filled_fields(look, own).collect();
        let is_known = |(_, text, any): &(&str, u32, u32)| {
            self.fields.contains(text) || self.fields.contains(any)
        };
        now.len() == self.fields.len() && now.iter().all(is_known)
    }

    /// Keeps everything `look`, this page, says. `false`: that is too much.
    pub(crate) fn keep_texts(&mut self, look: &Look, own: &Own) -> bool {
        let texts = all_texts(look, own);
        self.texts = hash_all(&texts).filter(|_| texts.len() <= MAX_TEXTS);
        self.texts.is_some()
    }

    /// Whether `look` says what the page said, where that was kept.
    pub(crate) fn says_the_same(&self, look: &Look, own: &Own) -> bool {
        self.texts
            .as_ref()
            .is_none_or(|t| Some(*t) == hash_all(&all_texts(look, own)))
    }

    /// Whether `look` shows what was on, off or selected as it was then.
    pub(crate) fn is_in_the_same_state(&self, look: &Look, own: &Own, at_the_end: bool) -> bool {
        self.states.are_on(look, own, at_the_end)
    }

    /// Whether `look` can only be the page the request is about: its title (or heading) holds
    /// words of the request, and every one of the request's words in `named` can be seen.
    pub(crate) fn can_only_be_this(look: &Look, own: &Own, named: &[String]) -> bool {
        let title = look.title().or_else(|| look.heading().map(str::to_owned));
        if !title.is_some_and(|t| own.is_mentioned_in(&t)) {
            return false;
        }
        let shown = Shown::on(look, own);
        named
            .iter()
            .flat_map(|t| own.said_by(t))
            .all(|said| match said {
                Said::Word(at) => shown.words.contains(&at) || shown.numbers.contains(&at),
                Said::Value(slot) => shown.values.contains(&slot),
            })
    }

    /// Whether the page was an alert or a sheet.
    pub(crate) fn is_in_front(&self) -> bool {
        self.front
    }

    /// Whether the page shows the state of something the request names.
    pub(crate) fn shows_a_named_state(&self) -> bool {
        matches!(self.states, States::Named(Some(_)))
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
