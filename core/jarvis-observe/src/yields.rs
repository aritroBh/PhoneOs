//! Which drawn nodes give way to another one ([`RawNode::yields_to`]), for the tap rule
//! (`jarvis_safety::tap_spot`).
//!
//! The rule takes a control, and labelled content listed later, for something drawn over
//! what it overlaps. Four kinds of node iOS lists are not (review of 2026-12-24, OBS-1,
//! OBS-2 and OBS-4; all seen in the captured trees of iOS 26.5 and 27.2):
//!
//! * the **region around a popover** that a tap closes it with (`PopoverDismissRegion`, as
//!   large as the screen) lies behind its popover. Most trees list it first; the compact
//!   date picker's lists it last, as a `Button`, and every day of the month was refused;
//! * a **scroll indicator** takes no tap from what its scroll view shows. Its frame is a
//!   strip 30 points wide along the edge, whether it is drawn or not, and a small button
//!   there was always refused;
//! * a group the page **reports twice**, every part at the same place (the photo picker's
//!   notice with its "Close" and "Learn More…"): the second one is the first one again;
//! * a **group around a page** that reaches up under the navigation bar (the photo picker's
//!   `Other "Photos"` around its grid) lies under the bar, as the page in it does.
//!
//! Each gives way to the one thing it belongs to and covers everything else as before: what
//! a popover hides stays covered by the region. An identifier alone proves nothing (an app
//! sets any it likes, and HTML's `id` is one), so a region is also known by its place.

use std::collections::HashMap;

use jarvis_proto::{BarNode, RawNode, Rect, Role, Screen, UiNode};
use jarvis_safety::{takes_taps, PAGE_MIN_BAR_HEIGHTS, PAGE_MIN_WIDTH};

use crate::compact::{is_secure, round};
use crate::digest::is_scroll_indicator;
use crate::layout::{addr, is_content_role, RawIndex};

/// The identifier UIKit gives the region around a popover that a tap closes it with.
const DISMISS_REGION_ID: &str = "PopoverDismissRegion";

/// What makes two nodes of a page one thing on screen: the scroll view they are in, the
/// role, the label, the value and the place in whole points.
type Look<'a> = (u32, &'a Role, &'a str, &'a str, [i64; 4]);

/// What the walk over the drawn nodes has seen so far (see the module docs).
pub(crate) struct Yields<'a> {
    index: &'a RawIndex,
    bounds: Rect,
    /// The screen's width.
    width: f64,
    /// A popover's region and the popover.
    regions: HashMap<u32, u32>,
    /// The scroll views the walk is in, the innermost last: the node, and one past its last
    /// descendant.
    scrollers: Vec<(u32, u32)>,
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
            regions: HashMap::new(),
            scrollers: Vec::new(),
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
        if !in_content {
            self.popover(node);
        }
    }

    /// Notes the region around a popover when `node` is the container of just the two, as
    /// in every captured tree. Anything else in there and the region covers it.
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

    /// What the node just entered gives way to, if it is drawn on the screen and no part of
    /// the keyboard.
    pub fn drawn(&mut self, i: u32, node: &'a UiNode) -> Option<u32> {
        let around = self.scrollers.last().map(|(s, _)| *s);
        if is_content_role(&node.role) {
            self.scrollers.push((i, self.index.end(i)));
        }
        if let Some(popover) = self.regions.get(&i) {
            return Some(*popover);
        }
        let around = around?;
        if is_scroll_indicator(node) {
            return Some(around);
        }
        self.first_copy(i, node, around)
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

    /// Last, with every drawn node: the groups around a page give way to the navigation bar
    /// beside them. UIKit puts the bar and the page's view into one container, and from there
    /// to the page lie only plain groups (`Other`). So a sheet, a popover or a menu with a
    /// page of its own covers the bar as before, and so does a group of another container. A
    /// bar at the bottom needs nothing: what lies under it is listed before it.
    pub fn under_bars(&self, nodes: &mut [RawNode], bars: &[BarNode]) {
        // The containers that hold a navigation bar directly, with the first one.
        let mut held: HashMap<u32, u32> = HashMap::new();
        let mut tallest = 0.0_f64;
        for b in bars.iter().filter(|b| b.role == Role::NavigationBar) {
            if let Some(container) = self.index.parent(b.node) {
                held.entry(container).or_insert(b.node);
                tallest = tallest.max(b.frame.height);
            }
        }
        if held.is_empty() {
            return;
        }
        let plain = |i: u32| {
            nodes
                .binary_search_by_key(&i, |n| n.node)
                .ok()
                .and_then(|k| nodes.get(k))
                .is_some_and(|n| matches!(&n.role, Role::Other(name) if name == PLAIN_GROUP))
        };
        // The bar each group around a page lies under, `None` for those under no bar. Each
        // group is looked at once.
        let mut above: HashMap<u32, Option<u32>> = HashMap::new();
        for page in nodes.iter().filter(|n| {
            is_content_role(&n.role)
                && n.frame.width >= PAGE_MIN_WIDTH * self.width
                && n.frame.height >= PAGE_MIN_BAR_HEIGHTS * tallest
        }) {
            let mut groups = Vec::new();
            let mut at = page.node;
            let bar = loop {
                let Some(up) = self.index.parent(at) else {
                    break None;
                };
                if let Some(known) = above.get(&up) {
                    break *known;
                }
                if let Some(bar) = held.get(&up) {
                    break Some(*bar);
                }
                groups.push(up);
                if !plain(up) {
                    break None;
                }
                at = up;
            };
            above.extend(groups.into_iter().map(|g| (g, bar)));
        }
        for n in nodes {
            if n.yields_to.is_none() {
                n.yields_to = above.get(&n.node).copied().flatten();
            }
        }
    }
}

/// XCUITest's type name of a view that is nothing in particular.
const PLAIN_GROUP: &str = "Other";
