//! What the Live view takes from an observed screen: no more of it than the model is shown,
//! and the control a touch lands on as the core's own hit test finds it.
//!
//! The runner sends a screen whole. The session shows the model less of some screens, and
//! the Live view (which streams to paired devices) follows it exactly:
//!
//! - the Home Screen without what its widgets show (`jarvis_safety::home_view`: a widget is
//!   a box without words);
//! - nothing of the Home Screen in edit mode, the App Library or an open folder (the session
//!   reads those as a screen it cannot read, `jarvis_safety::home_screen_mode`);
//! - nothing of Jarvis's own screens while the run does not drive them (they show the task
//!   in the owner's words, its steps with whole links, the approval sheet);
//! - nothing of an app the owner's rules deny (`jarvis_safety::check_app`: a password
//!   manager, a bank): the session ends at the first look at one, or leaves it, before the
//!   model is asked, but that look has been taken;
//! - nothing of a sheet that is the owner's alone (`signin::owner_sheet`: Face ID, a purchase);
//! - a field for a password or a code as a secure field that holds nothing, as the session
//!   reads it (`signin::holds_secret`).
//!
//! A step's target is looked up on the list the core makes of that screen, among what the core
//! itself would tap at that point (`jarvis_safety::point_is_clear`). The deepest node of the
//! tree under the point is another thing: under a tab bar it is the row scrolled behind it.

use jarvis_observe::{compact_view, is_input_assistant, offered, CompactView};
use jarvis_proto as p;
use jarvis_safety::{
    check_app, control_at, home_screen_mode, home_view, point_is_clear, signin, takes_taps,
    PointError, ScreenTree,
};

/// Of the elements at one point, this many are looked at for the one on top, which reads every
/// node of the tree for each. A real screen has a handful; a page can pile up thousands.
const MAX_TRIED: usize = 32;

/// How much of an observed screen the view shows.
#[derive(Debug, Clone)]
enum Part {
    /// All of it.
    Whole,
    /// With something taken out: the words of the Home Screen's widgets, what a field for a
    /// password or a code holds.
    Less(Box<p::Screen>),
    /// Nothing.
    Nothing,
}

/// The current (unlocked) screen.
#[derive(Debug, Clone)]
pub(crate) struct CurrentScreen {
    /// As observed: what a question's digest is of.
    raw: p::Screen,
    part: Part,
    /// The number of the effect that observed it.
    pub observation: u64,
    /// A typed tree (else the runner's text, parsed): only a typed tree gives a step its
    /// target.
    pub typed: bool,
    /// iOS's own suggestions for a sign-in on it (`jarvis_observe::offered`).
    offers: Vec<(usize, p::OfferKind)>,
    /// The core's list of it, made at the first step on it.
    list: Option<Box<List>>,
}

impl CurrentScreen {
    /// `own_apps`: Jarvis's own bundle ids while the run does not drive them, matched
    /// exactly, as the session does. `rules`: the owner's rules for the run.
    pub fn new(
        raw: p::Screen,
        observation: u64,
        typed: bool,
        own_apps: &[String],
        rules: &p::Policy,
    ) -> Self {
        let own = own_apps
            .iter()
            .any(|id| !id.is_empty() && *id == raw.app_bundle_id);
        let withheld = own
            || check_app(rules, &raw.app_bundle_id).is_denied()
            || signin::owner_sheet(&raw).is_some();
        let emptied = without_secrets(&raw);
        let home = home_view(emptied.as_ref().unwrap_or(&raw));
        let part = match (home, emptied) {
            _ if withheld => Part::Nothing,
            (Some(_), _) if home_screen_mode(&raw.root).is_some() => Part::Nothing,
            (Some(less), _) | (None, Some(less)) => Part::Less(Box::new(less)),
            (None, None) => Part::Whole,
        };
        let mut current = CurrentScreen {
            raw,
            part,
            observation,
            typed,
            offers: Vec::new(),
            list: None,
        };
        current.offers = current
            .shown()
            .filter(|_| typed)
            .map_or_else(Vec::new, offered);
        current
    }

    /// The screen as observed.
    pub fn raw(&self) -> &p::Screen {
        &self.raw
    }

    /// The screen as the model is shown it; `None` when it is shown nothing of it.
    pub fn shown(&self) -> Option<&p::Screen> {
        match &self.part {
            Part::Whole => Some(&self.raw),
            Part::Less(less) => Some(less),
            Part::Nothing => None,
        }
    }

    /// iOS's own suggestions for a sign-in among the nodes of [`Self::shown`], by place; none
    /// on runner text, which cannot vouch for where they are drawn.
    pub fn offers(&self) -> &[(usize, p::OfferKind)] {
        &self.offers
    }

    /// The control a touch at `point` lands on, on a typed screen.
    pub fn touched(&mut self, point: p::Point) -> Option<Touched> {
        self.list()?.at(point)
    }

    /// The control a drag belongs to: the one it stays on. Most drags belong to none. The
    /// core scrolls a page from wherever there is room, and starts many drags beside the
    /// thing they move, so the control under the start says nothing.
    pub fn dragged(&mut self, from: p::Point, to: p::Point) -> Option<Touched> {
        self.list()?.along(from, to)
    }

    fn list(&mut self) -> Option<&List> {
        if !self.typed {
            return None;
        }
        if self.list.is_none() {
            let list = List::of(self.shown()?);
            self.list = Some(Box::new(list));
        }
        self.list.as_deref()
    }
}

/// A listed control, as the view outlines and names it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Touched {
    pub role: p::Role,
    /// The visible part of it.
    pub frame: p::Rect,
    pub secure: bool,
    /// The words on it, not yet redacted; `None` when it has none.
    pub words: Option<String>,
}

/// The core's list of a screen.
#[derive(Debug, Clone)]
struct List {
    /// The list the session acts on.
    seen: CompactView,
    /// The list of the same tree without values and identifiers, for the names. The core
    /// names a row without a label by the texts in it, by their values if they have no
    /// label, and a control without any words by its identifier. The Live view keeps no
    /// value, wherever the tree repeats it, and an identifier is nothing the screen shows (a
    /// folder's holds its name). Neither decides how nodes are counted, so a node has the same
    /// number in both.
    words: CompactView,
}

impl List {
    fn of(screen: &p::Screen) -> List {
        let mut bare = screen.clone();
        only_names(&mut bare.root);
        List {
            seen: compact_view(screen),
            words: compact_view(&bare),
        }
    }

    fn at(&self, point: p::Point) -> Option<Touched> {
        self.under(point).map(|e| self.outline(e))
    }

    fn along(&self, from: p::Point, to: p::Point) -> Option<Touched> {
        let control = |at| self.under(at).filter(|e| takes_taps(&e.role));
        let (start, end) = (control(from)?, control(to)?);
        (start.index == end.index).then(|| self.outline(start))
    }

    /// The listed element a touch at `point` lands on: the smallest control the core would tap
    /// there, or, where there is none, the smallest text, picture or group. `None` on the
    /// keyboard, which the core never touches.
    ///
    /// Elements lie in each other (a group and the texts in it, a month and its "Next Month")
    /// and over each other (Spotlight's field over its results), so the smallest one at a
    /// point need not be on top, and of two with the same frame the one listed later is the
    /// inner one.
    fn under(&self, point: p::Point) -> Option<&p::Element> {
        let v = &self.seen;
        let tree = ScreenTree {
            sources: &v.sources,
            parents: &v.parents,
            ends: &v.ends,
            bars: &v.bars,
            nodes: &v.nodes,
            inputs: &v.inputs,
        };
        match control_at(point, &v.screen, Some(&tree)) {
            Ok(Some(control)) => return Some(control),
            Err(PointError::Keyboard) => return None,
            Ok(None) | Err(PointError::Covered(_)) => {}
        }
        let mut there: Vec<&p::Element> = v
            .screen
            .elements
            .iter()
            .filter(|e| e.frame.contains(point) && !v.screen.cues.is_unplaced(e.index))
            .collect();
        there.sort_by(|a, b| {
            takes_taps(&b.role)
                .cmp(&takes_taps(&a.role))
                .then(a.frame.area().total_cmp(&b.frame.area()))
                .then(b.index.cmp(&a.index))
        });
        there
            .into_iter()
            .take(MAX_TRIED)
            .find(|e| point_is_clear(point, e, &v.screen, Some(&tree)).is_ok())
    }

    fn outline(&self, element: &p::Element) -> Touched {
        Touched {
            role: element.role.clone(),
            frame: element.frame,
            secure: element.secure,
            words: self.words_of(element),
        }
    }

    fn words_of(&self, element: &p::Element) -> Option<String> {
        let at = |list: &CompactView, index: u32| {
            let i = usize::try_from(index).ok()?.checked_sub(1)?;
            list.sources.get(i).copied()
        };
        let node = at(&self.seen, element.index)?;
        let i = self.words.sources.iter().position(|n| *n == node)?;
        let label = &self.words.screen.elements.get(i)?.label;
        (!label.trim().is_empty()).then(|| label.clone())
    }
}

/// `raw` as the session reads it, with nothing in its fields for a password or a code
/// (`Session::hide_secrets`); `None` when there is nothing to take out.
fn without_secrets(raw: &p::Screen) -> Option<p::Screen> {
    let telling = |n: &p::UiNode| {
        signin::holds_secret(n) && (!n.secure || n.value.is_some() || !n.children.is_empty())
    };
    if !raw.root.iter().any(telling) {
        return None;
    }
    let mut less = raw.clone();
    let mut stack = vec![&mut less.root];
    while let Some(node) = stack.pop() {
        if telling(node) {
            node.secure = true;
            signin::empty_field(node);
        }
        stack.extend(node.children.iter_mut());
    }
    Some(less)
}

/// Removes every value, what a field holds wherever the tree repeats it, the words of a bar
/// above the keyboard, and every identifier. Iterative: a deep tree cannot overflow the stack
/// here.
fn only_names(root: &mut p::UiNode) {
    // (node, it lies in such a bar)
    let mut stack = vec![(root, false)];
    while let Some((node, bar)) = stack.pop() {
        let bar = bar || is_input_assistant(node);
        if node.role.is_text_input() {
            signin::empty_field(node);
        }
        if bar {
            node.label = None;
        }
        node.value = None;
        node.identifier = None;
        stack.extend(node.children.iter_mut().map(|c| (c, bar)));
    }
}
