//! Where a tap lands: every point Jarvis taps or presses must land on the control it names.
//!
//! **Why the rule is what it is.** The accessibility tree is not the touch hierarchy.
//! Occlusion read from the tree can only catch covers that are *in* the tree, and a hostile
//! page can catch taps with elements that have no accessibility presence at all, or simply
//! mislabel a button. So occlusion is never the defence against hostile content (that is
//! the app's trust tier and the approval question). Its job is honest screens: no tap for
//! "Cancel" is sent when a sheet, a banner, the keyboard or another control visibly sits on
//! that point. A node contests a point when it carries evidence of being something the owner
//! would see there; bare containers never do (real SwiftUI and UIKit trees are full of
//! full-screen pass-through `Other` nodes after the content: a rule that counted them
//! refused 92 of 108 controls on the ten iOS 26 fixtures).
//!
//! **Rule v3** ([`OCCLUDER_RULE`], eighth review). For a target and a point inside its
//! shown frame, a drawn raw node ([`ScreenTree::nodes`]) whose on-screen frame contains the
//! point and that is not the target nor an ancestor of it contests the point when:
//!
//! 1. it is a **control** ([`takes_taps`]), enabled or disabled, in either document order. A
//!    `Cell` without a label, as most rows are, counts when it holds something to see or to
//!    press, and where it lies on top: over a control listed before it, and over whatever takes
//!    no taps itself (*what takes the tap*, below). Not over what is listed after it: the
//!    buttons a swiped row shows lie over the rows. A
//!    control **nested inside the target** contests too (a card `Button "Wool socks"`
//!    holding `Button "Buy now $25.00"` at its centre: a tap there lands on the nested
//!    button, which is never listed), except
//!    the target's own refined inner control: a descendant of the same role whose frame
//!    holds the target's listed frame (1 pt tolerance) and whose label is compatible with
//!    the target's (absent, or equal ignoring case), which is how compaction refines a
//!    wrapper to the control inside it (`jarvis_observe`'s `Target::of`; since the ninth
//!    review only when the wrapper shows no labelled content outside the inner control or
//!    the inner control covers at least 80 % of it, and the refined element's label then
//!    carries the inner control's labels and icon names, so the exempt control is
//!    classified and named in the question). Only controls of the target's own subtree
//!    contest; its labelled content and its other nodes never do, except in a tap on
//!    something that is no control itself (*groups*, below);
//! 2. it is part of the **keyboard**: the `Keyboard` node or its subtree, or the input
//!    assistant's (prediction bar) subtree, each clipped to its subtree root's frame, in
//!    either order; not the keyboard window's containers; a node of those subtrees reaching
//!    outside the root's frame is ordinary content (ninth review) and contests by (1) or (3).
//!    Audit of real trees (C4): the `Keyboard` node's drawn frame is the keyboard's whole
//!    area (`jarvis_proto::RawNode::frame`: the input host and the strip to the screen's
//!    bottom, where the Emoji and Dictate buttons sit), so every point there is the keyboard.
//!    One target lies in it: iOS's own suggestion for a sign-in (`ScreenCues::offers`), which
//!    only the bar's other buttons and the keys contest;
//! 3. it is **labelled content drawn later**: not a control, with a non-empty label or
//!    value, after the target's subtree in document order, not inside the target, and not
//!    a container role (window, application, scroll, table, collection and web views, bars,
//!    alerts, sheets).
//!
//! Nothing else contests: unlabelled `Other` nodes, windows, scroll/table/collection/web
//! views, empty cells and bars never cover a point by themselves.
//!
//! * **What gives way** (review of 2026-12-24, OBS-1, OBS-2, OBS-4, OBS-20). A node never
//!   contests a target that is, or is inside, the raw node it yields to
//!   ([`RawNode::yields_to`]): the full-screen control that closes a popover lies behind that
//!   popover, a scroll indicator takes no tap from what its scroll view shows, the text field
//!   that fills a button is the button's title. For every other target it contests by the
//!   rules above and below: what the popover hides stays covered.
//! * **Groups** (review of 2026-12-24, relative of OBS-22). A group listed for its words
//!   (the photo picker "Photos", a web page) holds other listed things, and its centre is
//!   where one of them lies: a tap on "Photos" chose the photo in the middle. A tap or press
//!   on a target that takes no taps itself is contested by everything listed inside it or
//!   after it (a row over the picture behind the page): it lands on a free place of the group,
//!   or is refused and names the part. A drag that starts there moves the group as before
//!   ([`point_is_clear`]).
//! * **What floats over a page** (review of 2026-12-24, OBS-6). A node that scrolls in a page
//!   never contests a control the tree lists after that page ([`RawNode::page_end`]): it
//!   lies under it. A *page* is a scroll, table, collection or web view that is wide
//!   ([`PAGE_MIN_WIDTH`]) and tall ([`PAGE_MIN_HEIGHT`]) enough to be the screen's content;
//!   what lies inside a web view (a web page orders its layers as it likes) or a modal
//!   container is none. Rows scroll under Spotlight's field, a web page under Safari's own
//!   buttons, a list under an app's "Compose" button, and before this rule none of them
//!   could be tapped wherever the list stood. The row under such a control is contested by
//!   it as before, and so is a control listed before the page: what comes later may be a
//!   sheet over it.
//! * **What takes the tap** (review pass 42, P42B-1, P42B-16). iOS gives a text, a picture or a
//!   group no touches: they go through to what lies there. So a tap meant for one floats over
//!   no page and gives way to every row, but for the parts of a row, whose tap is the row's.
//!   (A text field in the page gives way all the same: a tap merely focuses it.) A control
//!   that sticks out of a view that holds it gets no touches there either, and floats over
//!   nothing ([`inside_its_views`]). A drag moves what lies there and may start on any.
//! * **What a scroll view does not show** (review of 2026-12-24, OBS-7, OBS-17). A row above
//!   or below the edge of its list takes no touch: it is refused at every point
//!   ([`CoveredBy::OutOfView`], decided by `jarvis_observe` from the frames of the scroll
//!   views around it), and it covers nothing ([`RawNode::frame`] is the part they show).
//! * **Bar precedence** (ninth review). iOS draws navigation, tab and bottom tool bars
//!   above the page content that scrolls under them, and that is the one thing a bar's
//!   precedence is for. A *system bar* is a raw `NavigationBar`, `TabBar` or `Toolbar` node
//!   with no web-view, scroll-view, table or collection ancestor (WebKit reports an ARIA
//!   `tablist` as a tab bar; compaction does not list those, see
//!   `jarvis_observe::CompactView::bars`), on a typed tree (the session passes no bars for
//!   runner text), whose shown frame is full width ([`SYSTEM_BAR_MIN_WIDTH`]), anchored to
//!   the top ([`SYSTEM_BAR_TOP_REGION`]) or bottom ([`SYSTEM_BAR_BOTTOM_REGION`]) edge
//!   region and of bounded height ([`SYSTEM_BAR_MAX_TOP_HEIGHT`],
//!   [`SYSTEM_BAR_MAX_BOTTOM_HEIGHT`], never below [`SYSTEM_BAR_MIN_CAP`]; [`system_bar`]).
//!   For a target T inside system bar B, at a point inside B's frame, a node N outside B
//!   that would contest the point is ignored **only if** it is part of the page under B
//!   ([`lies_under`]). These facts of the tree decide it:
//!   1. *There is a page.* A page is a scrollable view (scroll, table, collection or web
//!      view, or a text view: a note) that is page-sized on screen: at least
//!      [`PAGE_MIN_WIDTH`] of the screen's width and [`PAGE_MIN_BAR_HEIGHTS`] times B's
//!      height tall.
//!   2. *It is the page of this bar.* It comes before B in the tree: a view is drawn over
//!      what is listed before it. Or B is the first view of its container and the page is
//!      the next one, where UIKit lists it ([`BarNode::page`], REAL-2; so it is for all 128
//!      navigation bars of the captured trees). What else comes after the bar is drawn over
//!      it: a full-screen cover, a sheet the tree types as plain views, a view that dims
//!      the app.
//!   3. *N belongs to it.* N scrolls in it, or is that text; or N lies in the view that
//!      UIKit lists after the bar, fills that view ([`BACKDROP_MIN_SHARE`]) and is no
//!      control: the picture or the name an app draws behind its whole page (REAL-2: the
//!      monogram "RB" behind a contact's card, for which "Back" and "Edit" were refused).
//!      A button of that size is what closes something, and contests.
//!   4. *Nothing modal.* N is no alert, sheet, action sheet, popover, menu or dialog and in
//!      none, and is not in a later top-level window than B.
//!
//!   Everything else — the bar's own nodes, the keyboard, a menu or banner drawn over the
//!   bar — contests as for any target (the eighth review let everything outside the bar
//!   give way, so a menu's "Delete" over the toolbar's "Compose" took the tap). For any
//!   target outside a system bar, every point inside the bar is unusable (the bar would
//!   take the touch).
//! * **Bars that float** (iOS 27). A bottom `Toolbar` is a container the size of the screen
//!   or of its sheet there; the bar is the strip its items take ([`floating_bar`]). It also
//!   takes what the page under it gets up to [`FLOATING_BAR_REACH`] points above it, so such
//!   a point is unusable for page content scrolled under the bar, and only for that.
//! * The default point (the centre, or the action's own preferred point) is tried first,
//!   then a fixed 5 × 5 grid of inset points of the target's frame ([`GRID`]: fractions
//!   1/6 … 5/6 in each axis, nearest the centre first); the first usable one is used.
//!   Deterministic: the same screen always gives the same point.
//! * When every candidate is unusable the action is not sent ([`Covered`]), naming what
//!   takes the first candidate: another listed element, a bar, the keyboard, a control
//!   nested inside the target, or an unlisted node by its label.
//! * A raw point (`tap_point`, [`control_at`]) on the keyboard is refused in every app
//!   ([`PointError::Keyboard`]: Jarvis does not tap keys; `type` enters text). Otherwise it
//!   resolves to the smallest listed control containing it (inside a system bar, that bar's
//!   controls), contested by the same rule. When what contests it is, or belongs to, a
//!   control that nothing contests there, the point is that control's: the row behind
//!   Spotlight's field takes no touch from it. A point on no listed control is the session's
//!   to gate.
//!
//! Without the raw tree's nodes (hand-built screens) the listed controls stand in, enabled
//! or not, either order. The rules the fixture sweep measured side by side are the other
//! [`OccluderRule`] variants ([`tap_spot_under`]); acting always uses [`OCCLUDER_RULE`].

use std::cell::OnceCell;
use std::cmp::Ordering;

use jarvis_proto::{BarNode, CompactScreen, CoverKind, Element, Point, RawNode, Role};

use crate::classify::is_pressable;
use crate::evaluate::ScreenTree;

/// The fallback candidates, as fractions of the target's frame (x, y), after the default
/// point: a 5 × 5 grid at sixths (1/6 … 5/6) in each axis, nearest the centre first: the
/// centre, the inner ring (edge middles, then corners), then the outer ring (edge middles,
/// the points beside them, then corners).
pub const GRID: [(f64, f64); 25] = {
    const A: f64 = 1.0 / 6.0;
    const B: f64 = 2.0 / 6.0;
    const C: f64 = 0.5;
    const D: f64 = 4.0 / 6.0;
    const E: f64 = 5.0 / 6.0;
    [
        (C, C),
        // Inner ring.
        (C, B),
        (C, D),
        (B, C),
        (D, C),
        (B, B),
        (D, B),
        (B, D),
        (D, D),
        // Outer ring.
        (C, A),
        (C, E),
        (A, C),
        (E, C),
        (B, A),
        (D, A),
        (B, E),
        (D, E),
        (A, B),
        (E, B),
        (A, D),
        (E, D),
        (A, A),
        (E, A),
        (A, E),
        (E, E),
    ]
};

/// Least share of the screen's width a `NavigationBar`/`TabBar`/`Toolbar` spans to be a
/// system bar.
pub const SYSTEM_BAR_MIN_WIDTH: f64 = 0.9;
/// A top bar's top edge lies within this share of the screen's height from the top (iOS 26
/// fixtures: navigation bars at y 62 of 956, 6.5 %).
pub const SYSTEM_BAR_TOP_REGION: f64 = 0.15;
/// A bottom bar's bottom edge lies within this share of the screen's height from the
/// bottom (fixtures: the tab bar and the floating toolbar end at 956 of 956).
pub const SYSTEM_BAR_BOTTOM_REGION: f64 = 0.1;
/// Tallest top bar, as a share of the screen's height, at least [`SYSTEM_BAR_MIN_CAP`]
/// points (fixtures: large-title navigation bars 106 pt of 956, 11 %; standard 54 pt).
pub const SYSTEM_BAR_MAX_TOP_HEIGHT: f64 = 0.2;
/// Tallest bottom bar, as a share of the screen's height, at least [`SYSTEM_BAR_MIN_CAP`]
/// points (fixtures: tab bar 83 pt, floating toolbar 86 pt of 956, 9 %).
pub const SYSTEM_BAR_MAX_BOTTOM_HEIGHT: f64 = 0.15;
/// The height cap is never below this many points (a landscape phone is 440 pt high).
pub const SYSTEM_BAR_MIN_CAP: f64 = 100.0;
/// How far above a bar that floats at the bottom edge ([`floating_bar`]) a touch on the page
/// still goes to the bar, in points. Measured on an iPhone 17 Pro with iOS 27.3 (Settings,
/// touches sent by XCTest): lost up to 19 points above the bar's container, through from 20;
/// a touch sent by the hardware interface up to 29. The same project keeps 32 points clear
/// (<https://github.com/callstack/agent-device/issues/5829>). A tab bar takes nothing above
/// its frame.
pub const FLOATING_BAR_REACH: f64 = 32.0;
/// Page content under a bar sits in a scrollable container at least this share of the
/// screen's width wide...
pub const PAGE_MIN_WIDTH: f64 = 0.9;
/// ...and at least this many times the bar's height tall.
pub const PAGE_MIN_BAR_HEIGHTS: f64 = 2.0;
/// What is drawn behind a whole page covers at least this share of the page's view in width and
/// in height (the monogram behind a contact's card: all of it, 440 x 956 points).
pub const BACKDROP_MIN_SHARE: f64 = 0.9;
/// What controls float over ([`RawNode::page_end`]) is at least this share of the screen's
/// height tall: the page itself (956 of 956 points under Spotlight's field and under Safari's
/// buttons), not a list of suggestions that opened over a form.
pub const PAGE_MIN_HEIGHT: f64 = 0.5;

/// Which screen edge a system bar is anchored to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The top (navigation bars): page content may come before or after it in the tree
    /// (SwiftUI lists the bar before its content).
    Top,
    /// The bottom (tab bars, bottom toolbars): page content comes before it.
    Bottom,
}

/// A system bar (see the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bar {
    /// A full-width `NavigationBar`.
    Navigation,
    /// A full-width `TabBar`.
    Tab,
    /// A full-width `Toolbar` (a bottom tool bar; eighth review).
    Tool,
}

impl Bar {
    /// How a refusal names it: "the navigation bar", "the tab bar".
    pub fn name(self) -> &'static str {
        match self {
            Bar::Navigation => "the navigation bar",
            Bar::Tab => "the tab bar",
            Bar::Tool => "the toolbar",
        }
    }
}

/// What would take a touch meant for the target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoveredBy {
    /// Another listed control (compact index).
    Control(u32),
    /// A system bar drawn over the target (the target is not inside it).
    Bar(Bar),
    /// The keyboard: a key, its prediction bar, or anything else in its window.
    Keyboard,
    /// Another raw node that is not a listed control (its index in the raw tree; its
    /// label, if any, is in [`ScreenTree::nodes`]).
    Node(u32),
    /// A control nested inside the target, which is never listed (its index in the raw
    /// tree; its label, if any, is in [`ScreenTree::nodes`]).
    Inner(u32),
    /// Nothing: the scroll view it is in does not show it ([`CoverKind::OutOfView`]), and what
    /// lies beside that scroll view would take the touch.
    OutOfView,
}

/// A tap that would not land on its control alone: the target (compact index) and what
/// takes the first candidate point (or, for a raw point, the other node containing it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Covered {
    /// The control the action names (or the one a raw point resolves to).
    pub target: u32,
    /// Another control or node, a system bar, or the keyboard that could receive the touch.
    pub by: CoveredBy,
}

/// Why a raw point (`tap_point`) is not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointError {
    /// The point is on the keyboard (a key, or the prediction bar): Jarvis does not tap
    /// keys; text goes in with `type`.
    Keyboard,
    /// It resolves to a listed control, but another node could take the touch.
    Covered(Covered),
}

/// Which drawn raw nodes contest a point (see the module docs). Only [`OCCLUDER_RULE`] is
/// used to act; the others exist so the fixture sweep can measure them side by side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OccluderRule {
    /// The sixth review's rule: other *listed* controls that are enabled, either order.
    V0,
    /// Controls (enabled or not, either order) and the keyboard (either order) only.
    Controls,
    /// [`OccluderRule::Controls`] plus labelled content drawn after the target.
    Labelled,
    /// [`OccluderRule::Labelled`], except a sibling of the target whose frame lies within
    /// the target's (the target's own visible label).
    LabelledNotOwnLabel,
    /// [`OccluderRule::LabelledNotOwnLabel`], and labelled content only from another
    /// top-level window, or a later subtree of the target's window.
    LabelledOtherSubtree,
    /// Rule v3 (eighth review): [`OccluderRule::Labelled`], and controls nested inside the
    /// target contest too, except its own refined inner control.
    LabelledNested,
}

/// The rule in force: v3, v2 with labelled content plus nested controls (see the module
/// docs and the sweep in `jarvis-observe/tests/ios26.rs`).
pub const OCCLUDER_RULE: OccluderRule = OccluderRule::LabelledNested;

/// How far (points) a refined inner control's frame may differ from the target's listed
/// frame (compaction's nesting tolerance).
const NEST_TOLERANCE: f64 = 1.0;

/// `Other` role names that are controls (lower-case, without separators).
const CONTROL_OTHER_NAMES: &[&str] = &[
    "icon",
    "menuitem",
    "menubutton",
    "menubaritem",
    "checkbox",
    "radiobutton",
    "toggle",
    "stepper",
    "segmentedcontrol",
    "popupbutton",
    "disclosuretriangle",
    "colorwell",
    "incrementarrow",
    "decrementarrow",
    "ratingindicator",
    "datepicker",
    "pickerwheel",
];

/// Whether an element of `role` takes taps: the classifier's pressable roles
/// ([`is_pressable`]) that are controls rather than containers, plus text inputs.
/// Containers (bars, scroll and table views, windows, alerts, the keyboard) and `Other`
/// roles not named like a control are not controls, nor are static texts and images; they
/// still cover a point as raw nodes (see the module docs).
pub fn takes_taps(role: &Role) -> bool {
    match role {
        Role::Button
        | Role::Link
        | Role::Cell
        | Role::Switch
        | Role::Slider
        | Role::Picker
        | Role::Tab
        | Role::TextField
        | Role::SecureTextField
        | Role::TextView
        | Role::SearchField => true,
        Role::Other(name) => plain_name_is(name, CONTROL_OTHER_NAMES) && is_pressable(role),
        _ => false,
    }
}

/// Whether `name`, in lower case and without anything but letters and digits, is one of
/// `names` (written that way, none of them empty).
///
/// Asked for every drawn node at every candidate point of a tap, and most nodes of a real
/// tree are `Other`: no string is built, and most names differ in their first letter.
fn plain_name_is(name: &str, names: &[&str]) -> bool {
    let plain = || {
        name.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
    };
    plain().next().is_some_and(|first| {
        names
            .iter()
            .any(|n| n.starts_with(first) && plain().eq(n.chars()))
    })
}

/// Whether `a` and `b` are the same raw node or one holds the other in the raw tree.
fn related(a: &Element, b: &Element, tree: Option<&ScreenTree<'_>>) -> bool {
    if a.index == b.index {
        return true;
    }
    let Some(tree) = tree else {
        return false;
    };
    match (tree.source(a), tree.source(b)) {
        (Some(sa), Some(sb)) => tree.related_nodes(sa, sb),
        _ => false,
    }
}

/// The system bar `b` is, and the edge it is anchored to, if it is one on a screen of
/// `size` (ninth review): full width ([`SYSTEM_BAR_MIN_WIDTH`]), anchored to the top or the
/// bottom edge region ([`SYSTEM_BAR_TOP_REGION`], [`SYSTEM_BAR_BOTTOM_REGION`]) and of
/// bounded height ([`SYSTEM_BAR_MAX_TOP_HEIGHT`], [`SYSTEM_BAR_MAX_BOTTOM_HEIGHT`], never
/// below [`SYSTEM_BAR_MIN_CAP`]). A full-screen `Toolbar` is no bar by its own frame; what
/// iOS 27 draws in one is ([`floating_bar`]). (Bars inside page content are never in
/// [`ScreenTree::bars`].)
pub fn system_bar(b: &BarNode, size: jarvis_proto::Size) -> Option<(Bar, Edge)> {
    let kind = match b.role {
        Role::NavigationBar => Bar::Navigation,
        Role::TabBar => Bar::Tab,
        Role::Toolbar => Bar::Tool,
        _ => return None,
    };
    let (w, h) = (size.width, size.height);
    if !(w > 0.0 && h > 0.0 && b.frame.width >= SYSTEM_BAR_MIN_WIDTH * w) {
        return None;
    }
    let f = b.frame;
    let top = f.y <= SYSTEM_BAR_TOP_REGION * h
        && f.height <= (SYSTEM_BAR_MAX_TOP_HEIGHT * h).max(SYSTEM_BAR_MIN_CAP);
    let bottom =
        f.max_y() >= (1.0 - SYSTEM_BAR_BOTTOM_REGION) * h && f.height <= tallest_bottom_bar(h);
    match (top, bottom) {
        (true, false) => Some((kind, Edge::Top)),
        (false, true) => Some((kind, Edge::Bottom)),
        (true, true) if f.center().y < h / 2.0 => Some((kind, Edge::Top)),
        (true, true) => Some((kind, Edge::Bottom)),
        (false, false) => None,
    }
}

/// Tallest bottom bar on a screen `height` points high.
pub fn tallest_bottom_bar(height: f64) -> f64 {
    (SYSTEM_BAR_MAX_BOTTOM_HEIGHT * height).max(SYSTEM_BAR_MIN_CAP)
}

/// The bar iOS 27 draws in a `Toolbar` that is itself no bar ([`system_bar`]). iOS 26 gave a
/// bottom tool bar its own frame (Settings: `{{0, 870}, {440, 86}}`); iOS 27 makes the node a
/// container the size of the screen, or of its sheet, whose `content` floats at the bottom
/// edge (`{{0, 0}, {440, 956}}` around `{{28, 880}, {384, 48}}`), above the list that scrolls
/// under it. The bar is the strip from the top of the content to the bottom of the container:
/// without it every search field at the bottom of a list counted as covered by the row behind
/// it. `None` when that strip is no bottom bar (content elsewhere, or too tall).
pub fn floating_bar(
    toolbar: jarvis_proto::Rect,
    content: jarvis_proto::Rect,
    size: jarvis_proto::Size,
) -> Option<jarvis_proto::Rect> {
    let strip = jarvis_proto::Rect::new(
        toolbar.x,
        content.y,
        toolbar.width,
        toolbar.max_y() - content.y,
    );
    let bar = BarNode {
        node: 0,
        role: Role::Toolbar,
        frame: strip,
        page: None,
    };
    let bottom = matches!(system_bar(&bar, size), Some((_, Edge::Bottom)));
    (bottom && content.max_y() <= toolbar.max_y()).then_some(strip)
}

/// The system bars of `screen` (none without a tree), with their kinds and edges.
fn system_bars<'t>(
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'t>>,
) -> impl Iterator<Item = (&'t BarNode, Bar, Edge)> {
    let size = screen.size;
    tree.map_or(&[][..], |t| t.bars)
        .iter()
        .filter_map(move |b| system_bar(b, size).map(|(k, e)| (b, k, e)))
}

/// The system bar `el` is inside, if any, with its edge.
fn bar_of<'t>(
    el: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'t>>,
) -> Option<(&'t BarNode, Edge)> {
    let t = tree?;
    system_bars(screen, tree)
        .map(|(b, _, e)| (b, e))
        .find(|(b, _)| t.inside(el, b.node))
}

/// Whether `el` sits in a system bar that also holds a listed control labelled "Back" (a
/// browser's navigation bar; ninth review: its "Forward" is navigation, not a send).
pub(crate) fn in_bar_with_back(
    el: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
) -> bool {
    let (Some(t), Some((b, _))) = (tree, bar_of(el, screen, tree)) else {
        return false;
    };
    screen.elements.iter().any(|e| {
        e.index != el.index
            && takes_taps(&e.role)
            && t.inside(e, b.node)
            && crate::text::tokens(&e.label).iter().any(|w| w == "back")
    })
}

/// Whether bar `b` is one that floats in a container of its own ([`floating_bar`]): its
/// drawn node reaches higher than the bar.
fn floats(b: &BarNode, tree: &ScreenTree<'_>) -> bool {
    b.role == Role::Toolbar && raw_node(tree, b.node).is_some_and(|n| n.frame.y < b.frame.y)
}

/// Whether a touch at `p`, just above floating bar `b`, is lost to the bar
/// ([`FLOATING_BAR_REACH`]): only one meant for page content that scrolls under the bar. A
/// menu or a sheet the bar opened lies above the bar and takes its own touches.
fn in_reach(
    p: Point,
    b: &BarNode,
    edge: Edge,
    target: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
) -> bool {
    let f = b.frame;
    edge == Edge::Bottom
        && p.y < f.y
        && p.y >= f.y - FLOATING_BAR_REACH
        && (f.x..f.max_x()).contains(&p.x)
        && tree.is_some_and(|t| {
            floats(b, t)
                && t.source(target)
                    .is_some_and(|n| lies_under(n, b, screen, t))
        })
}

/// The drawn raw node with index `i`, if it is drawn (nodes are in node order).
pub(crate) fn raw_node<'t>(tree: &ScreenTree<'t>, i: u32) -> Option<&'t RawNode> {
    tree.nodes
        .binary_search_by(|n| n.node.cmp(&i))
        .ok()
        .and_then(|k| tree.nodes.get(k))
}

/// Normalised `Other` role name (letters and digits, lower case).
fn other_name(role: &Role) -> Option<String> {
    match role {
        Role::Other(name) => Some(
            name.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect(),
        ),
        _ => None,
    }
}

/// Scroll views, tables, collection views and web views: what page content scrolls in.
/// Twenty-first review (R21-A): also what a scroll may name and stay a scroll
/// ([`crate::InputKind::of`]).
pub(crate) fn is_scroller(role: &Role) -> bool {
    match role {
        Role::ScrollView | Role::Table | Role::CollectionView | Role::WebView => true,
        Role::Other(name) => plain_name_is(
            name,
            &[
                "scrollview",
                "table",
                "tableview",
                "collectionview",
                "webview",
            ],
        ),
        _ => false,
    }
}

/// Modal containers: alerts, sheets, action sheets, popovers, menus, dialogs (whatever the
/// tree types have for them; `MenuItem`/`MenuButton` are controls, not containers).
pub fn is_modal(role: &Role) -> bool {
    match role {
        Role::Alert | Role::Sheet => true,
        // XCUITest's name of most nodes of a real tree.
        Role::Other(name) if name == "Other" => false,
        _ => other_name(role).is_some_and(|n| {
            ["alert", "sheet", "popover", "menu", "dialog", "modal"]
                .iter()
                .any(|k| n.contains(k))
                && !["menuitem", "menubutton", "menubaritem"]
                    .iter()
                    .any(|k| n.contains(k))
        }),
    }
}

/// Whether raw node `n`, which contests a point inside system bar `bar`, belongs to the page
/// that lies under the bar, the one thing a bar's precedence is for (ninth review, REAL-2): the
/// facts of the tree that decide it are listed in the module docs (*Bar precedence*).
/// Everything else drawn over the bar — a cover, a menu, a sheet, a banner, a popover —
/// contests like over any target.
fn lies_under(n: u32, bar: &BarNode, screen: &CompactScreen, tree: &ScreenTree<'_>) -> bool {
    if top_path(n, tree).0 > top_path(bar.node, tree).0 {
        return false;
    }
    let after = |i: u32| {
        bar.page
            .is_some_and(|page| i == page || tree.node_inside(i, page))
    };
    let under = |i: u32| after(i) || (i < bar.node && !tree.node_inside(bar.node, i));
    let is_page = |r: &RawNode| {
        r.frame.width >= PAGE_MIN_WIDTH * screen.size.width
            && r.frame.height >= PAGE_MIN_BAR_HEIGHTS * bar.frame.height
    };
    let own = raw_node(tree, n);
    // A text view is the page and its text in one; what else scrolls never contests by itself.
    let text = |r: &RawNode| r.role == Role::TextView && is_page(r);
    let mut page = own.is_some_and(text) && under(n);
    let mut at = Some(n);
    let mut steps = 0usize;
    while let Some(i) = at {
        steps += 1;
        if steps > tree.parents.len() {
            return false;
        }
        if let Some(r) = raw_node(tree, i) {
            if is_modal(&r.role) {
                return false;
            }
            page |= i != n && is_scroller(&r.role) && is_page(r) && under(i);
        }
        at = usize::try_from(i)
            .ok()
            .and_then(|i| tree.parents.get(i))
            .copied()
            .filter(|p| *p != u32::MAX);
    }
    let behind = || {
        let (Some(r), Some(view)) = (own, bar.page.and_then(|page| raw_node(tree, page))) else {
            return false;
        };
        let fills = r.frame.intersection(&view.frame).is_some_and(|f| {
            f.width >= BACKDROP_MIN_SHARE * view.frame.width
                && f.height >= BACKDROP_MIN_SHARE * view.frame.height
        });
        after(n) && !takes_taps(&r.role) && fills
    };
    page || behind()
}

/// Roles that never contest a point by themselves (containers): windows, the app, scroll,
/// table, collection and web views, bars, alerts and sheets, the keyboard node itself
/// (its keys do, as the keyboard).
fn is_container(role: &Role) -> bool {
    match role {
        Role::Application
        | Role::Window
        | Role::ScrollView
        | Role::Table
        | Role::CollectionView
        | Role::WebView
        | Role::NavigationBar
        | Role::TabBar
        | Role::Toolbar
        | Role::Alert
        | Role::Sheet => true,
        Role::Other(name) => plain_name_is(
            name,
            &[
                "webview",
                "scrollview",
                "table",
                "tableview",
                "collectionview",
                "window",
            ],
        ),
        _ => false,
    }
}

/// The top-level window (a child of the root) and that window's child holding raw node `n`.
fn top_path(n: u32, tree: &ScreenTree<'_>) -> (Option<u32>, Option<u32>) {
    let mut chain = vec![n];
    let mut at = n;
    while let Some(p) = usize::try_from(at)
        .ok()
        .and_then(|i| tree.parents.get(i))
        .copied()
        .filter(|p| *p != u32::MAX)
    {
        if chain.len() > tree.parents.len() {
            break;
        }
        chain.push(p);
        at = p;
    }
    // chain: n … root; the window is the one below the root.
    let len = chain.len();
    let window = len.checked_sub(2).and_then(|i| chain.get(i)).copied();
    let child = len.checked_sub(3).and_then(|i| chain.get(i)).copied();
    (window, child)
}

/// Whether the scroll view `target` is in does not show it (see the module docs).
fn out_of_view(target: &Element, screen: &CompactScreen) -> bool {
    screen.cues.cover_of(target.index) == Some(CoverKind::OutOfView)
}

/// What a touch is meant for, as the contest rule reads it.
struct Aim<'a> {
    target: &'a Element,
    /// Its raw node.
    own: Option<u32>,
    /// The target is one of iOS's own suggestions in the bar above the keyboard
    /// (`ScreenCues::offers`). It is part of the keyboard, so the keyboard's surface under it
    /// does not contest it; another button of the bar, or a key, at the point still does.
    offer: bool,
    /// The raw nodes of what is listed inside the target or after it, ascending, when a tap is
    /// meant for a target that takes no taps itself (*groups* in the module docs); else empty.
    parts: Vec<u32>,
    /// The touch is given to the target, or to the row it is part of (*what takes the tap* in
    /// the module docs).
    takes: bool,
    /// [`inside_its_views`], looked up at most once and only where it decides.
    held: OnceCell<bool>,
}

/// Whether `target` lies inside every drawn view that holds it, within a point. iOS gives a
/// control no touches where it sticks out of one.
pub fn inside_its_views(target: &Element, tree: &ScreenTree<'_>) -> bool {
    let f = target.frame;
    let views = tree.ancestors(target).into_iter();
    views.filter_map(|a| raw_node(tree, a)).all(|view| {
        let v = view.frame;
        v.is_empty()
            || (f.x >= v.x - NEST_TOLERANCE
                && f.y >= v.y - NEST_TOLERANCE
                && f.max_x() <= v.max_x() + NEST_TOLERANCE
                && f.max_y() <= v.max_y() + NEST_TOLERANCE)
    })
}

impl<'a> Aim<'a> {
    /// A touch at a given point of `target`.
    fn at(target: &'a Element, screen: &CompactScreen, tree: Option<&ScreenTree<'_>>) -> Self {
        Aim {
            target,
            own: tree.and_then(|t| t.source(target)),
            offer: screen.cues.offer_of(target.index).is_some(),
            parts: Vec::new(),
            takes: true,
            held: OnceCell::new(),
        }
    }

    /// A tap or a press on `target`, wherever it is free.
    fn tap(target: &'a Element, screen: &CompactScreen, tree: Option<&ScreenTree<'_>>) -> Self {
        let mut aim = Aim::at(target, screen, tree);
        if let (false, Some(t), Some(own)) = (takes_taps(&target.role), tree, aim.own) {
            aim.parts = t.sources.iter().copied().filter(|n| *n > own).collect();
            aim.parts.sort_unstable();
            aim.takes = raw_node(t, own).is_some_and(|n| n.in_cell || takes_taps(&n.role));
        }
        aim
    }

    /// Whether the target floats over `n`, which scrolls in a page listed before it.
    fn floats_over(&self, n: &RawNode, tree: &ScreenTree<'_>) -> bool {
        let held = || inside_its_views(self.target, tree);
        (self.takes || n.role.is_text_input()) && *self.held.get_or_init(held)
    }
}

/// Most nodes read in a row without a label for something to see or to press; one with more
/// before the first counts as holding it.
const MAX_BLANK_NODES: usize = 64;

/// Whether the row `n`, which has no label, holds something the owner sees or presses. (The top
/// of a contact's card on iOS 27 is a `Cell` around groups that say nothing.)
fn holds_something(n: &RawNode, tree: &ScreenTree<'_>) -> bool {
    let from = tree.nodes.partition_point(|k| k.node <= n.node);
    let after = tree.nodes.get(from..).unwrap_or_default().iter();
    let mut inside = after.take_while(|k| tree.node_inside(k.node, n.node));
    let shown = |k: &RawNode| k.text || k.role == Role::Image || takes_taps(&k.role);
    inside.by_ref().take(MAX_BLANK_NODES).any(shown) || inside.next().is_some()
}

/// Whether raw node `n` contests a point for `aim` under `rule` (see the module docs).
fn contests(n: &RawNode, aim: &Aim<'_>, tree: &ScreenTree<'_>, rule: OccluderRule) -> bool {
    let target = aim.target;
    if let Some(t) = aim.own {
        if t == n.node || tree.node_inside(t, n.node) {
            // The target itself, or an ancestor of it.
            return false;
        }
        if n.yields_to
            .is_some_and(|y| t == y || tree.node_inside(t, y))
        {
            return false;
        }
        if n.page_end.is_some_and(|end| t >= end) && aim.floats_over(n, tree) {
            return false;
        }
    }
    // Drawn after the target's subtree.
    let later = || {
        aim.own.is_none_or(|t| {
            let end = usize::try_from(t).ok().and_then(|i| tree.ends.get(i));
            n.node >= end.copied().unwrap_or(0)
        })
    };
    // 1. A control, enabled or not, either order; a row without a label only on top.
    let bare_row = n.role == Role::Cell && !n.text;
    let on_top = || (!aim.takes || later()) && holds_something(n, tree);
    let control = takes_taps(&n.role) && (!bare_row || on_top());
    if aim.own.is_some_and(|t| tree.node_inside(n.node, t)) {
        // Inside the target: only a nested control contests (rule v3), never the target's own
        // refined inner control; and in a group what is listed inside it.
        let nested = control && !refined_inner(n, target);
        return rule == OccluderRule::LabelledNested
            && (nested || aim.parts.binary_search(&n.node).is_ok());
    }
    // 2. The keyboard: its subtree and the prediction bar's, either order.
    if control || (n.keyboard && !aim.offer) {
        return true;
    }
    // A row listed by the texts in it, over a group or a text.
    if rule == OccluderRule::LabelledNested && aim.parts.binary_search(&n.node).is_ok() {
        return true;
    }
    if matches!(rule, OccluderRule::V0 | OccluderRule::Controls) {
        return false;
    }
    // 3. Labelled content drawn after the target's subtree.
    if !n.text || !later() || n.role == Role::Keyboard || is_container(&n.role) {
        return false;
    }
    let own_label = aim.own.is_some_and(|t| {
        let parent = |i: u32| {
            usize::try_from(i)
                .ok()
                .and_then(|i| tree.parents.get(i))
                .copied()
        };
        let f = target.frame;
        let inside = n.frame.x >= f.x - 1.0
            && n.frame.y >= f.y - 1.0
            && n.frame.max_x() <= f.max_x() + 1.0
            && n.frame.max_y() <= f.max_y() + 1.0;
        parent(t) == parent(n.node) && inside
    });
    match rule {
        OccluderRule::LabelledNotOwnLabel => !own_label,
        OccluderRule::LabelledOtherSubtree => {
            !own_label
                && aim
                    .own
                    .is_none_or(|t| top_path(t, tree) != top_path(n.node, tree))
        }
        _ => true,
    }
}

/// Whether raw node `n` (inside the target) is the target's own refined inner control: the
/// same role, a frame holding the target's listed frame (compaction gives a wrapper the
/// frame of the same control nested in it), and a label compatible with the target's.
pub(crate) fn refined_inner(n: &RawNode, target: &Element) -> bool {
    let (f, t) = (n.frame, target.frame);
    let holds = t.x >= f.x - NEST_TOLERANCE
        && t.y >= f.y - NEST_TOLERANCE
        && t.max_x() <= f.max_x() + NEST_TOLERANCE
        && t.max_y() <= f.max_y() + NEST_TOLERANCE;
    let compatible = n.label.as_deref().is_none_or(|l| {
        let (a, b) = (l.trim(), target.label.trim());
        a.is_empty() || b.is_empty() || a.to_lowercase() == b.to_lowercase()
    });
    n.role == target.role && holds && compatible
}

/// What a contesting raw node is, as a cover: the keyboard, a listed control (or what is
/// listed inside a group), a control nested inside the target, or a node.
fn cover_of(n: &RawNode, aim: &Aim<'_>, tree: &ScreenTree<'_>) -> CoveredBy {
    if n.keyboard {
        return CoveredBy::Keyboard;
    }
    let inside = aim.own.is_some_and(|t| tree.node_inside(n.node, t));
    if inside && aim.parts.binary_search(&n.node).is_err() {
        return CoveredBy::Inner(n.node);
    }
    match tree.element_of(n.node) {
        Some(i) => CoveredBy::Control(i),
        None => CoveredBy::Node(n.node),
    }
}

/// What would take a touch at `p` meant for `target` (see the module docs; the parts of a
/// group do not count), if anything: a
/// system bar over a target outside it; else, with the raw tree's drawn nodes, the first
/// contesting node containing `p` (keyboard nodes first, then the smallest); without them
/// (a hand-built screen), the first other listed control containing `p` that is not
/// related to `target`. For a target inside a system bar at `p`, only nodes inside that
/// same bar (and the keyboard) contest.
fn blocker(
    p: Point,
    target: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
    rule: OccluderRule,
) -> Option<CoveredBy> {
    if out_of_view(target, screen) {
        return Some(CoveredBy::OutOfView);
    }
    let aim = Aim::at(target, screen, tree);
    let all = tree.map(|t| t.nodes.iter());
    blocker_among(p, &aim, screen, tree, rule, all, Ask::Which).map(|b| b.cover(&aim, tree))
}

/// What [`blocker`] found, before a contesting raw node is named as a cover (which looks
/// the node up among the listed elements: only the first candidate's cover is ever named).
enum Blocker<'n> {
    /// Named already: a system bar or a listed control.
    Cover(CoveredBy),
    /// The contesting raw node.
    Node(&'n RawNode),
}

impl Blocker<'_> {
    fn cover(self, aim: &Aim<'_>, tree: Option<&ScreenTree<'_>>) -> CoveredBy {
        match (self, tree) {
            (Blocker::Cover(c), _) => c,
            (Blocker::Node(n), Some(t)) => cover_of(n, aim, t),
            (Blocker::Node(n), None) => CoveredBy::Node(n.node),
        }
    }
}

/// What is asked about a point.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ask {
    /// Which node takes it: the rule's order decides among all that contest.
    Which,
    /// Whether one of the nodes given takes it, all of them known to contest: the first one
    /// found will do.
    Whether,
}

/// [`blocker`], looking only at `drawn` among the tree's drawn nodes: every drawn node that
/// could contain `p`, in node order (all of them, or the ones [`near`] a set of points).
/// The rule and its order are [`blocker`]'s: with drawn nodes in the tree, a contesting
/// node is looked for among them (and none found means `p` is clear); without, the listed
/// controls stand in.
fn blocker_among<'n>(
    p: Point,
    aim: &Aim<'_>,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
    rule: OccluderRule,
    drawn: Option<impl Iterator<Item = &'n RawNode>>,
    ask: Ask,
) -> Option<Blocker<'n>> {
    let target = aim.target;
    // Precedence holds only where the bar is drawn: a control the tree puts inside a bar but
    // that lies outside the bar's frame at `p` is ordinary content there.
    let home = bar_of(target, screen, tree).filter(|(h, _)| h.frame.contains(p));
    // A system bar the target is not in takes the point, also where it overlaps the
    // target's own bar (tenth review: two overlapping bars let the tap through).
    // One that floats also takes the points just above it (iOS 27, [`FLOATING_BAR_REACH`]).
    if let Some((_, kind, _)) = system_bars(screen, tree).find(|(b, _, edge)| {
        (b.frame.contains(p) || in_reach(p, b, *edge, target, screen, tree))
            && !tree.is_some_and(|t| t.inside(target, b.node))
    }) {
        return Some(Blocker::Cover(CoveredBy::Bar(kind)));
    }
    // Inside its bar, a target gives way to everything but the page under the bar (ninth
    // review): the bar's own nodes, the keyboard, overlays drawn over the bar.
    let yields = |n: u32, t: &ScreenTree<'_>| {
        home.is_none_or(|(h, _)| t.node_inside(n, h.node) || !lies_under(n, h, screen, t))
    };
    if let (Some(t), Some(drawn)) = (
        tree.filter(|t| !t.nodes.is_empty() && rule != OccluderRule::V0),
        drawn,
    ) {
        let mut found = drawn
            .filter(|n| n.frame.contains(p))
            .filter(|n| ask == Ask::Whether || contests(n, aim, t, rule))
            .filter(|n| n.keyboard || yields(n.node, t));
        return match ask {
            Ask::Whether => found.next(),
            Ask::Which => found.min_by(|a, b| named_first(a, b)),
        }
        .map(Blocker::Node);
    }
    screen
        .elements
        .iter()
        .find(|e| {
            e.index != target.index
                && (e.enabled || rule != OccluderRule::V0)
                && takes_taps(&e.role)
                && e.frame.contains(p)
                // Probe run 134: an element with no known position covers nothing.
                && !screen.cues.is_unplaced(e.index)
                && !out_of_view(e, screen)
                && !related(target, e, tree)
                && tree.is_none_or(|t| t.source(e).is_none_or(|n| yields(n, t)))
        })
        .map(|e| Blocker::Cover(CoveredBy::Control(e.index)))
}

/// The order in which nodes that take the same point are named as the cover: the keyboard, then
/// the smallest, then one with words before one of the same size without.
fn named_first(a: &RawNode, b: &RawNode) -> Ordering {
    b.keyboard
        .cmp(&a.keyboard)
        .then(a.frame.area().total_cmp(&b.frame.area()))
        .then(b.text.cmp(&a.text))
        .then(a.node.cmp(&b.node))
}

/// Those of `drawn` that could contain any of `points`, in the same order: those whose
/// frame reaches the points' bounding box (a node that contains a point reaches every box
/// holding the point, so none is left out).
fn near<'n>(drawn: impl Iterator<Item = &'n RawNode>, points: &[Point]) -> Vec<&'n RawNode> {
    let Some(first) = points.first() else {
        return Vec::new();
    };
    let (mut x0, mut x1, mut y0, mut y1) = (first.x, first.x, first.y, first.y);
    for p in points {
        x0 = x0.min(p.x);
        x1 = x1.max(p.x);
        y0 = y0.min(p.y);
        y1 = y1.max(p.y);
    }
    drawn
        .filter(|n| {
            let f = n.frame;
            !(f.x > x1 || f.max_x() <= x0 || f.y > y1 || f.max_y() <= y0)
        })
        .collect()
}

/// The point to tap or press `target` at (see the module docs): `preferred` (the action's
/// own default, e.g. the trailing edge a `clear` taps; the centre when `None`) when it is
/// inside the target's frame and usable, else the first usable point of [`GRID`].
/// `Err(Covered)` when every candidate is taken, naming what takes the first one.
pub fn tap_spot(
    target: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
    preferred: Option<Point>,
) -> Result<Point, Covered> {
    tap_spot_under(OCCLUDER_RULE, target, screen, tree, preferred)
}

/// [`tap_spot`] under another [`OccluderRule`], for measuring rules side by side (the
/// fixture sweep). Acting always uses [`OCCLUDER_RULE`].
#[doc(hidden)]
pub fn tap_spot_under(
    rule: OccluderRule,
    target: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
    preferred: Option<Point>,
) -> Result<Point, Covered> {
    let aim = Aim::tap(target, screen, tree);
    let all = tree.map(|t| t.nodes.iter());
    spot_among(rule, &aim, screen, tree, preferred, all).map_err(|by| Covered {
        target: target.index,
        by: by.map_or(CoveredBy::Control(target.index), |b| b.cover(&aim, tree)),
    })
}

/// What a tap on `target` would be refused for, by kind: `None` exactly when [`tap_spot`]
/// finds a point for it (default preference). For the marker of the screen text, which asks
/// about every control of a screen.
///
/// `near` holds positions in `tree.nodes`, ascending: at least those of every drawn node
/// whose frame reaches the target's. No other node contains one of the target's points, so
/// leaving them out changes only how long the answer takes. `held`: [`inside_its_views`] of the
/// target, when the caller has looked it up.
pub fn cover_near(
    target: &Element,
    screen: &CompactScreen,
    tree: &ScreenTree<'_>,
    near: &[u32],
    held: Option<bool>,
) -> Option<CoverKind> {
    let drawn = near
        .iter()
        .filter_map(|i| usize::try_from(*i).ok().and_then(|i| tree.nodes.get(i)));
    let mut aim = Aim::tap(target, screen, Some(tree));
    aim.held = held.map_or_else(OnceCell::new, OnceCell::from);
    let by = spot_among(OCCLUDER_RULE, &aim, screen, Some(tree), None, Some(drawn)).err()?;
    Some(match by {
        Some(Blocker::Cover(CoveredBy::Bar(bar))) => match bar {
            Bar::Navigation => CoverKind::NavigationBar,
            Bar::Tab => CoverKind::TabBar,
            Bar::Tool => CoverKind::Toolbar,
        },
        Some(Blocker::Cover(CoveredBy::OutOfView)) => CoverKind::OutOfView,
        Some(Blocker::Node(n)) if n.keyboard => CoverKind::Keyboard,
        _ => CoverKind::Other,
    })
}

/// The first usable point for `aim`, or what takes the first candidate (`None` when the
/// frame has no point to try), among `drawn`: drawn nodes in node order, at least every one
/// whose frame reaches the target's.
fn spot_among<'n>(
    rule: OccluderRule,
    aim: &Aim<'_>,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
    preferred: Option<Point>,
    drawn: Option<impl Iterator<Item = &'n RawNode> + Clone>,
) -> Result<Point, Option<Blocker<'n>>> {
    if out_of_view(aim.target, screen) {
        return Err(Some(Blocker::Cover(CoveredBy::OutOfView)));
    }
    let f = aim.target.frame;
    let first = preferred
        .filter(|p| f.contains(*p))
        .unwrap_or_else(|| f.center());
    let grid = GRID
        .iter()
        .map(|(fx, fy)| Point::new(f.x + f.width * fx, f.y + f.height * fy));
    let mut candidates = std::iter::once(first)
        .chain(grid)
        .filter(|p| f.contains(*p));
    let Some(p0) = candidates.next() else {
        return Err(None);
    };
    // The first candidate against every node; it is the one a refusal names.
    let taker = blocker_among(p0, aim, screen, tree, rule, drawn.clone(), Ask::Which);
    let Some(taker) = taker else {
        return Ok(p0);
    };
    // The others (up to 25, inside the target's frame) only against the nodes that reach
    // them and contest (which no point changes, so it is asked once), and only until one of
    // those is found on the point.
    let rest: Vec<Point> = candidates.collect();
    let reach = drawn.zip(tree).map(|(d, t)| {
        let mut reach = near(d, &rest);
        reach.retain(|n| contests(n, aim, t, rule));
        reach
    });
    for p in rest {
        let drawn = reach.as_ref().map(|r| r.iter().copied());
        if blocker_among(p, aim, screen, tree, rule, drawn, Ask::Whether).is_none() {
            return Ok(p);
        }
    }
    Err(Some(taker))
}

/// Whether the drag or press starting at `p` on `target` is uncontested (no point is
/// moved: a gesture's path is what the classifier read). Bar precedence applies as for
/// [`tap_spot`]. What is listed inside a group contests no drag: it moves with the group.
pub fn point_is_clear(
    p: Point,
    target: &Element,
    screen: &CompactScreen,
    tree: Option<&ScreenTree<'_>>,
) -> Result<(), Covered> {
    match blocker(p, target, screen, tree, OCCLUDER_RULE) {
        None => Ok(()),
        Some(by) => Err(Covered {
            target: target.index,
            by,
        }),
    }
}

/// The listed control a raw screen point (in points) lands on, if any.
///
/// A point on the keyboard (a drawn node of the `Keyboard` subtree or of the prediction
/// bar's) is [`PointError::Keyboard`], in every app. Otherwise the smallest listed control
/// that takes taps and contains `p` (inside a system bar, only that bar's controls: the bar
/// is on top of the rest) is the target, contested by [`tap_spot`]'s rule. What contests it
/// takes the point when it is (part of) a listed control that nothing contests there: Safari's
/// own button over a link of the page. Else the point is refused ([`PointError::Covered`]).
/// `Ok(None)` when no listed control contains it (the session gates such a point as it always
/// did).
pub fn control_at<'a>(
    p: Point,
    screen: &'a CompactScreen,
    tree: Option<&ScreenTree<'_>>,
) -> Result<Option<&'a Element>, PointError> {
    if tree.is_some_and(|t| t.nodes.iter().any(|n| n.keyboard && n.frame.contains(p))) {
        return Err(PointError::Keyboard);
    }
    let over = system_bars(screen, tree)
        .map(|(b, _, _)| b)
        .find(|b| b.frame.contains(p));
    let Some(smallest) = screen
        .elements
        .iter()
        // Probe run 134: an element with no known position is never what a point lands on,
        // nor is one that its scroll view does not show.
        .filter(|e| takes_taps(&e.role) && e.frame.contains(p) && !screen.cues.is_unplaced(e.index))
        .filter(|e| !out_of_view(e, screen))
        .filter(|e| over.is_none_or(|b| tree.is_some_and(|t| t.inside(e, b.node))))
        .min_by(|a, b| a.frame.area().total_cmp(&b.frame.area()))
    else {
        return Ok(None);
    };
    let Some(by) = blocker(p, smallest, screen, tree, OCCLUDER_RULE) else {
        return Ok(Some(smallest));
    };
    match control_on_top(p, by, screen, tree) {
        Some(top) => Ok(Some(top)),
        None => Err(PointError::Covered(Covered {
            target: smallest.index,
            by,
        })),
    }
}

/// The listed control that `by`, which takes a touch at `p` from another, is or belongs to,
/// when nothing takes the point from it in turn. Two controls that lie over each other as far
/// as the tree says contest each other, and neither is on top.
fn control_on_top<'a>(
    p: Point,
    by: CoveredBy,
    screen: &'a CompactScreen,
    tree: Option<&ScreenTree<'_>>,
) -> Option<&'a Element> {
    let t = tree?;
    let node = match by {
        CoveredBy::Control(i) => t.source(screen.get(i)?)?,
        CoveredBy::Node(n) | CoveredBy::Inner(n) => n,
        _ => return None,
    };
    let top = screen
        .elements
        .iter()
        .filter(|e| takes_taps(&e.role) && e.frame.contains(p) && !screen.cues.is_unplaced(e.index))
        .filter(|e| {
            t.source(e)
                .is_some_and(|s| s == node || t.node_inside(node, s))
        })
        .max_by_key(|e| t.source(e))?;
    blocker(p, top, screen, tree, OCCLUDER_RULE)
        .is_none()
        .then_some(top)
}

/// The tap-point search as it was before the candidates after the first were checked only
/// against the drawn nodes near them and only the first cover was named: the reference the
/// differential test (`jarvis-observe/tests/perf_equivalence.rs`) holds [`tap_spot_under`]
/// to. Built for tests only (feature `reference`).
#[cfg(feature = "reference")]
pub mod reference {
    use super::*;

    fn blocker(
        p: Point,
        aim: &Aim<'_>,
        screen: &CompactScreen,
        tree: Option<&ScreenTree<'_>>,
        rule: OccluderRule,
    ) -> Option<CoveredBy> {
        let target = aim.target;
        if out_of_view(target, screen) {
            return Some(CoveredBy::OutOfView);
        }
        let home = bar_of(target, screen, tree).filter(|(h, _)| h.frame.contains(p));
        if let Some((_, kind, _)) = system_bars(screen, tree).find(|(b, _, edge)| {
            (b.frame.contains(p) || in_reach(p, b, *edge, target, screen, tree))
                && !tree.is_some_and(|t| t.inside(target, b.node))
        }) {
            return Some(CoveredBy::Bar(kind));
        }
        let yields = |n: u32, t: &ScreenTree<'_>| {
            home.is_none_or(|(h, _)| t.node_inside(n, h.node) || !lies_under(n, h, screen, t))
        };
        if let Some(t) = tree.filter(|t| !t.nodes.is_empty() && rule != OccluderRule::V0) {
            return t
                .nodes
                .iter()
                .filter(|n| n.frame.contains(p) && contests(n, aim, t, rule))
                .filter(|n| n.keyboard || yields(n.node, t))
                .min_by(|a, b| named_first(a, b))
                .map(|n| cover_of(n, aim, t));
        }
        screen
            .elements
            .iter()
            .find(|e| {
                e.index != target.index
                    && (e.enabled || rule != OccluderRule::V0)
                    && takes_taps(&e.role)
                    && e.frame.contains(p)
                    && !out_of_view(e, screen)
                    && !related(target, e, tree)
                    && tree.is_none_or(|t| t.source(e).is_none_or(|n| yields(n, t)))
            })
            .map(|e| CoveredBy::Control(e.index))
    }

    /// [`super::tap_spot_under`] as it was.
    pub fn tap_spot_under(
        rule: OccluderRule,
        target: &Element,
        screen: &CompactScreen,
        tree: Option<&ScreenTree<'_>>,
        preferred: Option<Point>,
    ) -> Result<Point, Covered> {
        let aim = Aim::tap(target, screen, tree);
        let f = target.frame;
        let first = preferred
            .filter(|p| f.contains(*p))
            .unwrap_or_else(|| f.center());
        let grid = GRID
            .iter()
            .map(|(fx, fy)| Point::new(f.x + f.width * fx, f.y + f.height * fy));
        let mut first_blocker: Option<CoveredBy> = None;
        for p in std::iter::once(first).chain(grid) {
            if !f.contains(p) {
                continue;
            }
            match blocker(p, &aim, screen, tree, rule) {
                None => return Ok(p),
                Some(b) => {
                    first_blocker.get_or_insert(b);
                }
            }
        }
        Err(Covered {
            target: target.index,
            by: first_blocker.unwrap_or(CoveredBy::Control(target.index)),
        })
    }
}
