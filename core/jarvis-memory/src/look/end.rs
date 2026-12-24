//! The end of a run: whether the screen says again what it said when the task was done.

use std::collections::BTreeSet;

use jarvis_proto::Role;
use serde::{Deserialize, Serialize};

use super::control::{state, Mark};
use super::page::{Reading, Sight};
use super::{is_control, is_empty_field, is_false, messages, name_of, short_hash, Look, Own};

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
    /// To be in the app is all that was wanted, on whatever page it was left: the request
    /// only opens it, or the last step went to the home screen.
    #[serde(default, skip_serializing_if = "is_false")]
    anywhere: bool,
}

fn controls(look: &Look, own: &Own) -> BTreeSet<u32> {
    look.screen
        .elements
        .iter()
        .filter(|e| is_control(&e.role))
        .map(|e| short_hash(e.role.as_str(), &own.button(name_of(e))))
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

impl End {
    /// The end of a run on `end`; `anywhere`: see [`End::anywhere`]. `None` when it cannot be
    /// kept: then the model looks at the end each time.
    pub(crate) fn of(end: &Look, last: Last<'_>, own: &Own, anywhere: bool) -> Option<Self> {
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
            page: Sight::of(end, own, true, Reading::End),
            target: if moved { None } else { last.state_on(end, own) },
            least: u16::try_from(controls.len()).unwrap_or(u16::MAX),
            controls: controls.into_iter().collect(),
            appeared,
            anywhere,
        })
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
        if !self.is_the_page(look, own) || !self.page.is_in_the_same_state(look, own, true) {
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
