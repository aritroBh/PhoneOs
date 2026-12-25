//! The end of a run: whether the screen says again what it said when the task was done.

use std::collections::{BTreeMap, BTreeSet};

use jarvis_proto::Role;
use serde::{Deserialize, Serialize};

use super::control::{state, Mark};
use super::page::{Reading, Sight};
use super::{is_control, is_empty_field, is_false, name_of, short_hash, texts, Look, Own};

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

/// The texts the last step made appear.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Appeared {
    /// Not kept: the step went to another page, which its title and its controls tell.
    Page,
    /// A few: whatever else appears is news the model has to read. A line whose number the
    /// step changed ("In your basket: 2") is kept without the number, see [`appeared`].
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
    /// To be in the app is all that was wanted, on whatever page it was left: the request
    /// only opens it, or the last step went to the home screen.
    #[serde(default, skip_serializing_if = "is_false")]
    anywhere: bool,
    /// The steps only led to this page, and it says by itself that it is the one the request
    /// is about: when it is open already, nothing is left to be done.
    #[serde(default, skip_serializing_if = "is_false")]
    told: bool,
}

fn controls(look: &Look, own: &Own) -> BTreeSet<u32> {
    look.screen
        .elements
        .iter()
        .filter(|e| is_control(&e.role))
        .map(|e| short_hash(e.role.as_str(), &own.button(name_of(e))))
        .collect()
}

/// The texts on `after` that did not stand on `before`, each by the hashes one of which has
/// to be known at the end: as it is, and, when the same line stood there with another
/// number, without its numbers. What was typed from the request and now stands on the page is
/// what was wanted, so it is left out when `but_wanted`.
fn appeared(before: &Look, after: &Look, own: &Own, but_wanted: bool) -> Vec<Vec<u32>> {
    let line = |t: &str| short_hash("#", &own.button(t));
    let of = |look: &Look| -> BTreeMap<u32, u32> {
        look.screen
            .elements
            .iter()
            .flat_map(texts)
            .map(|t| (short_hash("", &own.message(t)), line(t)))
            .collect()
    };
    let was = of(before);
    let lines: BTreeSet<u32> = was.values().copied().collect();
    let wanted: BTreeSet<u32> = own
        .slots()
        .map(|slot| short_hash("", &[format!("{{{slot}}}")]))
        .collect();
    of(after)
        .into_iter()
        .filter(|(text, _)| !was.contains_key(text) && !(but_wanted && wanted.contains(text)))
        .map(|(text, line)| {
            let counted = lines.contains(&line).then_some(line);
            counted.into_iter().chain([text]).collect()
        })
        .collect()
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

/// How the run came to the page it ended on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Way {
    /// See [`End::anywhere`].
    pub anywhere: bool,
    /// See [`End::told`].
    pub told: bool,
    /// The run itself opened the website the page is of.
    pub to_the_site: bool,
}

impl End {
    /// The end of a run on `end`. `None` when it cannot be kept: then the model looks at the
    /// end each time.
    pub(crate) fn of(end: &Look, last: Last<'_>, own: &Own, way: Way) -> Option<Self> {
        let moved = last.before.left_for(end);
        let appeared: Vec<u32> = appeared(last.before, end, own, false)
            .iter()
            .filter_map(|forms| forms.first().copied())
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
        let mut page = Sight::of(end, own, true, Reading::End);
        if way.to_the_site && !page.keep_site(end) {
            return None;
        }
        Some(Self {
            app: end.screen.app_bundle_id.clone(),
            page,
            target: if moved { None } else { last.state_on(end, own) },
            least: u16::try_from(controls.len()).unwrap_or(u16::MAX),
            controls: controls.into_iter().collect(),
            appeared,
            anywhere: way.anywhere,
            told: way.told,
        })
    }

    /// For a run that only went somewhere and found there that nothing was to be done: the end
    /// is right only where the page says exactly the same again. `false`: it says too much.
    pub(crate) fn only_if_it_says_the_same(&mut self, end: &Look, own: &Own) -> bool {
        self.page.keep_texts(end, own)
    }

    /// At least as many values as this holds when it is stored (`Flow::values`).
    pub(crate) fn values(&self) -> usize {
        let texts = match &self.appeared {
            Appeared::Texts(texts) => texts.len(),
            Appeared::Page | Appeared::Content => 0,
        };
        11 + self.page.values() + self.controls.len() + texts
    }

    /// The app, and what the page is called.
    pub(crate) fn place(&self) -> (String, Option<u64>) {
        (self.app.clone(), self.page.name())
    }

    /// See [`End::told`].
    pub(crate) fn is_told(&self) -> bool {
        self.told
    }

    /// Whether the end shows the state of something the request names.
    pub(crate) fn shows_a_named_state(&self) -> bool {
        self.page.shows_a_named_state()
    }

    /// Whether being in the app was all, and `look` is there.
    pub(crate) fn is_just_there(&self, look: &Look) -> bool {
        self.anywhere && self.app == look.screen.app_bundle_id && !look.around.front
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
        if !self.is_the_page(look, own)
            || !self.page.is_in_the_same_state(look, own, true)
            || !self.page.says_the_same(look, own)
        {
            return false;
        }
        let moved = last.before.left_for(look);
        if !matches!(self.appeared, Appeared::Page)
            && !moved
            && self.target != last.state_on(look, own)
        {
            return false;
        }
        let new_texts = appeared(last.before, look, own, true);
        let now = controls(look, own);
        let known: BTreeSet<u32> = self.controls.iter().copied().collect();
        let there = now.intersection(&known).count();
        let enough = there * 100 >= usize::from(self.least) * SAME_CONTROLS_PERCENT;
        match &self.appeared {
            Appeared::Page => now.is_subset(&known) && enough,
            Appeared::Texts(texts) => {
                let is_known = |forms: &Vec<u32>| forms.iter().any(|t| texts.contains(t));
                now.is_subset(&known) && enough && new_texts.iter().all(is_known)
            }
            // Results again, not one line that says there are none.
            Appeared::Content => enough && new_texts.len() > MESSAGE_TEXTS / 2,
        }
    }

    /// Takes over what another end that was right looked like: "Delivered" may stand under a
    /// message or not yet. `other` is the newer one.
    pub(crate) fn joined_with(self, other: End) -> End {
        if self.app != other.app || !self.page.is_called_like(&other.page) {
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
