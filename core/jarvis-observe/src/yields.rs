//! Which drawn nodes give way to another one ([`RawNode::yields_to`]) or lie in a page that
//! others float over ([`RawNode::page_end`]), for the tap rule (`jarvis_safety::tap_spot`).
//!
//! The rule takes a control, and labelled content listed later, for something drawn over
//! what it overlaps. Five kinds of node iOS lists are not (review of 2026-12-24, OBS-1,
//! OBS-2, OBS-4 and OBS-20; all seen in the captured trees of iOS 26.5 and 27.2):
//!
//! * the **region around a popover** that a tap closes it with (`PopoverDismissRegion`, as
//!   large as the screen) lies behind its popover. Most trees list it first; the compact
//!   date picker's lists it last, as a `Button`, and every day of the month was refused;
//! * a **scroll indicator** takes no tap from what its scroll view shows. Its frame is a
//!   strip 30 points wide along the edge, whether it is drawn or not, and a small button
//!   there was always refused;
//! * a group a page, or a control in a search field, that iOS **reports twice**, every part
//!   at the same place (the photo picker's notice with its "Close" and "Learn More…", the
//!   "Dictate" of Settings' search field): the second one is the first one again;
//! * the **title of a button** that is a text field: Safari's landscape bar draws the address
//!   and each tab as a button filled by a field "Address". A tap there is one on the button,
//!   and beside its title a tab has its "Close", the address its "Page Menu";
//! * the **title of a navigation bar** takes no tap from the bar's buttons. Its large title
//!   stays in the tree when the page has scrolled and the small one is drawn instead, and on
//!   iOS 27 it reaches over the back button.
//!
//! Each gives way to the one thing it belongs to and covers everything else as before: what
//! a popover hides stays covered by the region. An identifier alone proves nothing (an app
//! sets any it likes, and HTML's `id` is one), so a region is also known by its place.
//!
//! **The page under a bar** ([`BarNode::page`], REAL-2). UIKit puts a navigation bar and the
//! view of its page into one container and lists the bar first and that view right after it. So
//! where a container starts with a bar, the first view drawn after it is the bar's page, when a
//! page scrolls in it: the photo picker's group "Photos" around the grid, the monogram behind
//! a contact's card and what scrolls there all lie under the bar. Anything else after the bar
//! is drawn over it: a further view in the same container (one that dims the app), a cover or
//! a sheet beside the container. And when something is drawn before the bar, that is what the
//! bar lies over, and nothing after the bar is. An app that puts a view of its own between the
//! two (a background) has its bar's buttons refused where a row scrolls under them: nothing
//! tells that view from a page that is still empty, with a cover after it.
//!
//! **Pages** (OBS-6). What scrolls in a page lies under every control listed after the page:
//! Spotlight's field over its results, a "Compose" button over a list, Safari's buttons over
//! a web page. A page is a scroll, table, collection or web view with
//! [`PAGE_MIN_WIDTH`] of the screen's width and [`PAGE_MIN_HEIGHT`] of its height. Nothing
//! inside a web view is one (a web page orders its layers as it likes, whatever its own order),
//! and nothing in a menu, a sheet or another modal container lies in one: those are drawn over
//! what comes after them too.

use std::collections::{BTreeMap, HashMap};

use jarvis_proto::{BarNode, RawNode, Rect, Role, Screen, UiNode};
use jarvis_safety::{is_modal, takes_taps, PAGE_MIN_BAR_HEIGHTS, PAGE_MIN_HEIGHT, PAGE_MIN_WIDTH};

use crate::compact::{contains_rect, is_secure, round};
use crate::indicator::indicator;
use crate::layout::{addr, is_content_role, is_web, RawIndex};

/// The identifier UIKit gives the region around a popover that a tap closes it with.
const DISMISS_REGION_ID: &str = "PopoverDismissRegion";

/// What makes two nodes of a page one thing on screen: the scroll view they are in (outside
/// one, the control), the role, the label, the value and the place in whole points.
type Look<'a> = (u32, &'a Role, &'a str, &'a str, [i64; 4]);

/// A page, a web view or a modal container the walk is in.
#[derive(Clone, Copy)]
struct Layer {
    /// One past its last node.
    end: u32,
    /// [`RawNode::page_end`] of what is inside.
    page: Option<u32>,
    /// No page starts inside: it is a web view or a modal container, or in one.
    closed: bool,
}

/// Around the first layer.
const NO_LAYER: Layer = Layer {
    end: u32::MAX,
    page: None,
    closed: false,
};

/// What the walk over the drawn nodes has seen so far (see the module docs).
pub(crate) struct Yields<'a> {
    index: &'a RawIndex,
    bounds: Rect,
    /// The screen's width and height.
    width: f64,
    height: f64,
    /// The layers the walk is in, the innermost last, and the one around the node just
    /// entered.
    layers: Vec<Layer>,
    around: Layer,
    /// A popover's region and the popover.
    regions: HashMap<u32, u32>,
    /// The scroll views the walk is in, the innermost last: the node, and one past its last
    /// descendant.
    scrollers: Vec<(u32, u32)>,
    /// The controls the walk is in, in the same way.
    controls: Vec<(u32, u32, &'a UiNode)>,
    /// The first node of each look.
    first: HashMap<Look<'a>, u32>,
    /// The second copy the walk is in: one past its last node, and the first copy.
    copy: Option<(u32, u32)>,
}

impl<'a> Yields<'a> {
    pub fn new(index: &'a RawIndex, screen: &Screen) -> Self {
        Yields {
            index,
            bounds: screen.bounds(),
            width: screen.size.width,
            height: screen.size.height,
            layers: Vec::new(),
            around: NO_LAYER,
            regions: HashMap::new(),
            scrollers: Vec::new(),
            controls: Vec::new(),
            first: HashMap::new(),
            copy: None,
        }
    }

    /// Takes the walk's next node `i`, drawn or not. `in_content`: it is inside a scroll
    /// view, a table, a collection or a web view.
    pub fn enter(&mut self, i: u32, node: &UiNode, in_content: bool) {
        while self.scrollers.last().is_some_and(|(_, end)| i >= *end) {
            self.scrollers.pop();
        }
        while self.controls.last().is_some_and(|(_, end, _)| i >= *end) {
            self.controls.pop();
        }
        while self.layers.last().is_some_and(|l| i >= l.end) {
            self.layers.pop();
        }
        self.around = self.layers.last().copied().unwrap_or(NO_LAYER);
        let modal = is_modal(&node.role);
        if modal || is_web(&node.role) {
            self.layers.push(Layer {
                end: self.index.end(i),
                page: self.around.page.filter(|_| !modal),
                closed: true,
            });
        }
        if !in_content && !is_content_role(&node.role) {
            self.popover(node);
        }
    }

    /// Notes the region around a popover when `node`, no page and in none, is the container of
    /// just the two, as in every captured tree. Anything else in there and the region covers it.
    fn popover(&mut self, node: &UiNode) {
        let [a, b] = node.children.as_slice() else {
            return;
        };
        let (region, popover) = match (self.is_region(a), self.is_region(b)) {
            (true, false) => (a, b),
            (false, true) => (b, a),
            _ => return,
        };
        if matches!(node.role, Role::Application | Role::Window) {
            return;
        }
        let at = |n: &UiNode| self.index.by_addr.get(&addr(n)).copied();
        if let (Some(region), Some(popover)) = (at(region), at(popover)) {
            self.regions.insert(region, popover);
        }
    }

    /// Whether `n` is such a region: by its identifier, without children, and as large as
    /// the screen.
    fn is_region(&self, n: &UiNode) -> bool {
        let (f, s) = (&n.frame, &self.bounds);
        n.children.is_empty()
            && n.identifier.as_deref().map(str::trim) == Some(DISMISS_REGION_ID)
            && !s.is_empty()
            && f.x <= s.x
            && f.y <= s.y
            && f.max_x() >= s.max_x()
            && f.max_y() >= s.max_y()
    }

    /// The page the node just entered, drawn at `frame`, scrolls in: one past the page's last
    /// node. The node may be the page of what is inside it.
    pub fn page(&mut self, i: u32, node: &UiNode, frame: &Rect) -> Option<u32> {
        if is_content_role(&node.role)
            && !self.around.closed
            && frame.width >= PAGE_MIN_WIDTH * self.width
            && frame.height >= PAGE_MIN_HEIGHT * self.height
        {
            let end = self.index.end(i);
            match self.layers.last_mut().filter(|_| is_web(&node.role)) {
                // A web view is a layer already.
                Some(own) => own.page = Some(end),
                None => self.layers.push(Layer {
                    end,
                    page: Some(end),
                    closed: false,
                }),
            }
        }
        self.around.page
    }

    /// What the node just entered gives way to, if it is drawn on the screen and no part of
    /// the keyboard.
    pub fn drawn(&mut self, i: u32, node: &'a UiNode) -> Option<u32> {
        let scroller = self.scrollers.last().map(|(s, _)| *s);
        let holder = self.controls.last().map(|(c, _, n)| (*c, *n));
        let page = scroller.or_else(|| self.controls.first().map(|(c, _, _)| *c));
        if is_content_role(&node.role) {
            self.scrollers.push((i, self.index.end(i)));
        }
        if takes_taps(&node.role) && node.role != Role::Cell {
            self.controls.push((i, self.index.end(i), node));
        }
        if let Some(popover) = self.regions.get(&i) {
            return Some(*popover);
        }
        if let Some((button, _)) = holder.filter(|(_, h)| is_title_of(node, h)) {
            return Some(button);
        }
        if let Some(view) = scroller.filter(|_| indicator(node).is_some()) {
            return Some(view);
        }
        self.first_copy(i, node, page?)
    }

    /// The first copy of the group that `node` repeats, if it is a second copy, or a part of
    /// one that the first copy has too. A part only the second copy has is something else at
    /// that place, and covers it.
    fn first_copy(&mut self, i: u32, node: &'a UiNode, around: u32) -> Option<u32> {
        let words = |s: &'a Option<String>| s.as_deref().map(str::trim).unwrap_or_default();
        let label = words(&node.label);
        let value = if is_secure(node) {
            ""
        } else {
            words(&node.value)
        };
        if label.is_empty() && value.is_empty() && !takes_taps(&node.role) {
            return None;
        }
        let look = (around, &node.role, label, value, round(&node.frame));
        if let Some((_, first)) = self.copy.filter(|(end, _)| i < *end) {
            let end = self.index.end(first);
            let same = self.first.get(&look).copied();
            return same.filter(|k| first < *k && *k < end).map(|_| first);
        }
        let first = *self.first.entry(look).or_insert(i);
        // The node itself, or one it is nested in (a wrapper with the same words).
        if i < self.index.end(first) {
            return None;
        }
        self.copy = Some((self.index.end(i), first));
        Some(first)
    }

    /// Last, with every drawn node: the titles of a navigation bar give way to the bar, and each
    /// bar knows the page it is drawn over.
    pub fn under_bars(&self, nodes: &mut [RawNode], bars: &mut [BarNode]) {
        self.titles(nodes, bars);
        self.pages(nodes, bars);
    }

    /// The texts right inside a navigation bar (UIKit's titles; a view of the app's own is a
    /// group with the text in it).
    fn titles(&self, nodes: &mut [RawNode], bars: &[BarNode]) {
        for bar in bars.iter().filter(|b| b.role == Role::NavigationBar) {
            let from = nodes.partition_point(|n| n.node <= bar.node);
            let end = self.index.end(bar.node);
            let inside = nodes.iter_mut().skip(from).take_while(|n| n.node < end);
            for n in inside.filter(|n| n.role == Role::StaticText) {
                if self.index.parent(n.node) == Some(bar.node) {
                    n.yields_to.get_or_insert(bar.node);
                }
            }
        }
    }

    /// The page of each bar that the tree lists before its page ([`BarNode::page`], see the
    /// module docs).
    fn pages(&self, nodes: &[RawNode], bars: &mut [BarNode]) {
        // What scrolls over (nearly) the whole width, by node, with its height.
        let wide: Vec<(u32, f64)> = nodes
            .iter()
            .filter(|n| is_content_role(&n.role) || n.role == Role::TextView)
            .filter(|n| n.frame.width >= PAGE_MIN_WIDTH * self.width)
            .map(|n| (n.node, n.frame.height))
            .collect();
        // By the container they are in, the bars in it: their places in `bars`, by node.
        let mut held: BTreeMap<u32, BTreeMap<u32, usize>> = BTreeMap::new();
        for (at, bar) in bars.iter().enumerate() {
            if let Some(container) = self.index.parent(bar.node) {
                held.entry(container).or_default().insert(bar.node, at);
            }
        }
        for (container, inside) in held {
            // The bars before any other view of the container.
            let mut first: Vec<usize> = Vec::new();
            let mut view = container + 1;
            while view < self.index.end(container) {
                let end = self.index.end(view).max(view + 1);
                // A view of no size can hold something that is drawn.
                let next = nodes.get(nodes.partition_point(|n| n.node < view));
                let drawn = next.is_some_and(|n| n.node < end);
                if let Some(at) = inside.get(&view) {
                    first.push(*at);
                } else if drawn {
                    let in_view = wide.iter().skip(wide.partition_point(|(n, _)| *n < view));
                    let in_view = in_view.take_while(|(n, _)| *n < end);
                    let tallest = in_view.map(|(_, height)| *height).fold(0.0, f64::max);
                    for at in first {
                        if let Some(bar) = bars.get_mut(at) {
                            let page = tallest >= PAGE_MIN_BAR_HEIGHTS * bar.frame.height;
                            bar.page = page.then_some(view);
                        }
                    }
                    break;
                }
                view = end;
            }
        }
    }
}

/// Whether the text field `node` fills the button (or other control that takes no text)
/// `holder` around it: it's the button's title then, not something to type into.
pub(crate) fn is_title_of(node: &UiNode, holder: &UiNode) -> bool {
    node.role.is_text_input()
        && !holder.role.is_text_input()
        && contains_rect(&holder.frame, &node.frame)
        && contains_rect(&node.frame, &holder.frame)
}
