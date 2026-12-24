//! A page of an app: which one it is, and what it shows of the request.

use std::collections::BTreeSet;

use jarvis_proto::{Element, Role};
use serde::{Deserialize, Serialize};

use super::{hash_words, head_of, is_false, is_state, name_of, short_hash, Look, Own};
use crate::words::{has_number, holds, tokens};

/// What a page looked like: enough to tell it from another page of the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sight {
    /// Hash of the title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) title: Option<u64>,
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

/// The states of the controls of a page, as short hashes. What was so already when a routine
/// was learned ("Wi-Fi is on, nothing to do") is no step of it: it has to be so again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum States {
    /// Of the controls the request names; empty when none of them was on or off.
    Named(BTreeSet<u32>),
    /// The request names no such control: of every switch and of whatever else is on, off or
    /// selected.
    All(BTreeSet<u32>),
}

impl Default for States {
    fn default() -> Self {
        States::Named(BTreeSet::new())
    }
}

impl States {
    fn is_none(&self) -> bool {
        matches!(self, States::Named(s) if s.is_empty())
    }

    fn on(look: &Look, own: &Own, reading: Reading) -> Self {
        let named = Self::named(look, own, reading == Reading::End);
        let all = Self::all(look, own);
        if !named.is_empty() || reading == Reading::OnNamed || all.is_empty() {
            States::Named(named)
        } else {
            States::All(all)
        }
    }

    /// Whether `look` shows these states and no others.
    fn are_on(&self, look: &Look, own: &Own, at_the_end: bool) -> bool {
        let named = Self::named(look, own, at_the_end);
        match self {
            States::Named(then) => named == *then,
            States::All(then) => named.is_empty() && Self::all(look, own) == *then,
        }
    }

    /// At the end every value of a control the request names counts ("Wi-Fi: HomeNet"): the
    /// model read it when it said that the task was done.
    fn named(look: &Look, own: &Own, at_the_end: bool) -> BTreeSet<u32> {
        let counts = |e: &Element, value: Option<&str>| {
            e.role == Role::Switch || e.selected || value.is_some_and(|v| is_state(v) || at_the_end)
        };
        Self::of(look, own, |e, value| {
            counts(e, value) && !own.said_by(name_of(e)).is_empty()
        })
    }

    /// A number alone ("1", "2") is a state on a switch only; elsewhere it counts something.
    fn all(look: &Look, own: &Own) -> BTreeSet<u32> {
        Self::of(look, own, |e, value| {
            e.role == Role::Switch
                || e.selected
                || value.is_some_and(|v| is_state(v) && !has_number(v))
        })
    }

    fn of(
        look: &Look,
        own: &Own,
        counts: impl Fn(&Element, Option<&str>) -> bool,
    ) -> BTreeSet<u32> {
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
        out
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
        }
    }

    /// Whether `look` shows what was on, off or selected as it was then.
    pub(crate) fn is_in_the_same_state(&self, look: &Look, own: &Own, at_the_end: bool) -> bool {
        self.states.are_on(look, own, at_the_end)
    }

    /// Whether the page shows the state of something the request names.
    pub(crate) fn shows_a_named_state(&self) -> bool {
        matches!(&self.states, States::Named(s) if !s.is_empty())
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
