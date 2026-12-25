//! What the digest and compaction both see of a raw tree: which subtrees are **excluded**,
//! which node is the overlay in front, and whether a node is **shown**.
//!
//! Both [`crate::screen_digest`] and [`crate::compact`] read a tree through one [`Layout`],
//! so what the compact screen lists and what the digest pins cannot drift apart.
//!
//! # Exclusions
//!
//! Only what screen content cannot imitate is excluded, and an excluded node is invisible
//! everywhere: it is not hashed, never a compact element (so never a target, a source of
//! summary facts or classifier context), and its subtree is skipped by the scroll cues.
//!
//! * **Status bar**, only on SpringBoard (the app id the runner reports): a node with role
//!   `StatusBar` that is a direct child of a top-level `Window` of the root. In any other
//!   app, and anywhere else, a `StatusBar` node is ordinary content.
//!
//! Nothing else is excluded: not by identifier (an app can set any identifier), not by
//! position, and **not the keyboard** (sixth review). An app's input accessory bar lives in
//! the keyboard's window right above the keys; it is hashed and listed like any content.
//!
//! # Keyboard
//!
//! Two kinds of subtree have their *text* left out of the digest (seventh review), while
//! their structure, frames and shown bits are hashed: a node with role `Keyboard`, and a
//! node whose identifier is `SystemInputAssistantView` that is in a top-level window (a
//! child of the root) holding a `Keyboard` node and has no web-view ancestor (the
//! prediction bar). Compaction lists nothing inside them and reads no text from them
//! (only the Return key's label, which the digest hashes): the one direction allowed is
//! "hashed need not be listed", never "listed but not hashed". The nodes of those two kinds
//! of subtree are the keyboard for the tap-point rule (`CompactView::nodes`); the keyboard
//! window's other nodes (its full-screen containers) are not.
//!
//! **The keyboard's area (audit of real trees, C4)** is larger than the `Keyboard` node:
//! real trees draw the Emoji and Dictate buttons below it, inside the input host
//! (`inputView`). The first shown keyboard's area (`keyboard_area`: the node, the strip from
//! its top to the screen's bottom, every input host holding it) is what occludes listing,
//! and the `Keyboard` node's drawn frame in `CompactView::nodes`, so a point anywhere in it
//! is the keyboard for the tap-point rule.
//!
//! **Only inside the root's frame (ninth review).** The reduced hashing covers a node of
//! such a subtree only when its frame lies inside the subtree root's own frame (1 pt
//! tolerance; only the part of its frame on screen counts, so a node with nothing on screen
//! draws nothing and counts as inside). Any node of
//! the subtree reaching outside it is **ordinary content**: hashed fully, listed, and
//! contesting taps like any node (an app's accessory view can carry the identifier
//! `SystemInputAssistantView` and draw a control over the app's Send button). The test is
//! per node: an escaped node's children inside the root's frame stay reduced.
//!
//! # Suggestions
//!
//! One thing in the prediction bar is listed: iOS's own suggestion to fill in a saved password,
//! a passkey or a one-time code (`jarvis_safety::signin::Suggestion`). A button of the bar is
//! one only when the bar is the system's as far as a tree can say (`suggestion_bar`): the one
//! input assistant of the keyboard's window, outside every web view, full width and directly on
//! top of the one plausible system keyboard, and that window is the last one, drawn over the
//! app's. Such a node is hashed and listed under the label Jarvis composes for it, which names
//! the account and never holds a password or a code (`Quiet::Offer`); its own text and its
//! subtree stay unread. It is the one element that lies in the keyboard's area.
//!
//! # Shown
//!
//! A node is shown when no ancestor (nor itself) is pruned (hidden with a real frame, see
//! `compact`'s module docs), it is within the depth cap, it is inside the alert while one is
//! up, and [`Layout::shown_frame`] keeps enough of its frame (on screen, above the keyboard
//! unless an alert is up). The digest hashes that bit per node; compaction lists an element
//! only when its frame passes the same [`Layout::shown_frame`].
//!
//! # In view
//!
//! A scroll view shows what is in it only between its top and its bottom (review of
//! 2026-12-24, OBS-7): a list that ends in the middle of the screen has rows below that edge
//! in the tree, with frames on the screen, and a touch there goes to whatever lies under the
//! list. [`Layout::in_view`] is the part of a node's on-screen frame between those edges, for
//! the nodes the tap rule reads, and [`Layout::seen`] decides whether enough of an element is
//! left to tap. One that is not in view **stays listed**, with a mark, and is refused: the
//! gate reads the words of the listing, and the price below the fold of a page that ends
//! above the "Continue" button is one it asks for. Sideways nothing is cut: a row whose swipe
//! actions show is shifted out of its list.

use std::collections::{HashMap, HashSet};

use jarvis_proto::{OfferKind, Rect, Role, Screen, UiNode, SPRINGBOARD_BUNDLE_ID};
use jarvis_safety::{is_modal, remote_container, Suggestion};

use crate::compact::{is_pruned, MAX_DEPTH};

/// An element must keep this share of its area visible...
const MIN_VISIBLE_FRACTION: f64 = 0.3;
/// ...or at least this many points in both directions.
const MIN_VISIBLE_SIDE: f64 = 24.0;

/// The node's address, an identity for the duration of one borrow of the tree.
pub(crate) fn addr(node: &UiNode) -> usize {
    node as *const UiNode as usize
}

/// Whether `role` is the status bar (`StatusBar`, any naming style).
fn is_status_bar(role: &Role) -> bool {
    match role {
        Role::Other(name) => {
            let n: String = name
                .chars()
                .filter(|c| !matches!(c, '_' | '-' | ' '))
                .flat_map(char::to_lowercase)
                .collect();
            n == "statusbar"
        }
        _ => false,
    }
}

/// The excluded subtree roots of `screen` (see the module docs), by address.
fn exclusions(screen: &Screen) -> HashSet<usize> {
    let root = &screen.root;
    let mut out = HashSet::new();
    let springboard = screen
        .app_bundle_id
        .trim()
        .eq_ignore_ascii_case(SPRINGBOARD_BUNDLE_ID);
    if springboard {
        for w in root.children.iter().filter(|w| w.role == Role::Window) {
            for c in w.children.iter().filter(|c| is_status_bar(&c.role)) {
                out.insert(addr(c));
            }
        }
    }
    out
}

/// The identifier iOS gives the input assistant (the prediction bar above the keyboard).
pub(crate) const INPUT_ASSISTANT_ID: &str = "SystemInputAssistantView";

/// How much of a node's text the digest takes (see the module docs, *Keyboard*).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quiet {
    /// All of it.
    No,
    /// Inside a `Keyboard`-role node (itself included): role, frame and shown bit only.
    Keyboard,
    /// Inside the input assistant next to a keyboard: no labels, values or placeholders.
    Assistant,
    /// A button of the input assistant that is iOS's own suggestion for a sign-in: hashed and
    /// listed under the label [`Layout::offer`] composes, never its own.
    Offer,
}

/// What [`Layout::walk`] knows of a node besides the node itself.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Visit {
    /// Depth from the root.
    pub depth: u32,
    /// The node is shown (see the module docs).
    pub shown: bool,
    /// The node is drawn: no pruned ancestor (nor itself), within the depth cap, inside the
    /// alert while one is up. Its frame may still lie off screen.
    pub live: bool,
    /// Inside the alert while one is up (always, without one).
    pub in_scope: bool,
    /// How much of its text is hashed (and so may be listed).
    pub quiet: Quiet,
    /// Inside a keyboard or input-assistant subtree: that subtree root's frame, which
    /// clips where its nodes are drawn (the prediction bar's scroll content reports a
    /// screen-high frame but is drawn only inside the 44 pt bar).
    pub quiet_clip: Option<Rect>,
    /// It has an ancestor that is a web view, scroll view, table or collection view.
    pub in_content: bool,
}

/// XCUITest's type name of a view that is nothing in particular: most nodes of a real tree.
pub(crate) const PLAIN_GROUP: &str = "Other";

/// Whether `role` is a web view, scroll view, table or collection view.
pub(crate) fn is_content_role(role: &Role) -> bool {
    match role {
        Role::WebView | Role::ScrollView | Role::Table | Role::CollectionView => true,
        Role::Other(name) if name == PLAIN_GROUP => false,
        Role::Other(name) => {
            let n: String = name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            matches!(
                n.as_str(),
                "webview" | "scrollview" | "table" | "tableview" | "collectionview"
            )
        }
        _ => false,
    }
}

/// The quiet subtree roots (keyboards and qualifying input assistants), by address (see the
/// module docs, *Keyboard*).
fn keyboard_parts(screen: &Screen, excluded: &HashSet<usize>) -> HashMap<usize, Quiet> {
    let mut quiet = HashMap::new();
    for w in &screen.root.children {
        if excluded.contains(&addr(w)) || is_pruned(w) {
            continue;
        }
        let mut keyboards = Vec::new();
        let mut assistants = Vec::new();
        // (node, depth, a web view above it)
        let mut stack: Vec<(&UiNode, usize, bool)> = vec![(w, 1, false)];
        while let Some((n, depth, web)) = stack.pop() {
            if is_pruned(n) || depth > MAX_DEPTH || excluded.contains(&addr(n)) {
                continue;
            }
            if n.role == Role::Keyboard {
                keyboards.push(addr(n));
            }
            if !web && is_input_assistant(n) {
                assistants.push(addr(n));
            }
            let web = web || is_web(&n.role);
            stack.extend(n.children.iter().rev().map(|c| (c, depth + 1, web)));
        }
        if keyboards.is_empty() {
            continue;
        }
        for a in assistants {
            quiet.insert(a, Quiet::Assistant);
        }
        for k in keyboards {
            quiet.insert(k, Quiet::Keyboard);
        }
    }
    quiet
}

/// Whether `role` is a web view.
pub(crate) fn is_web(role: &Role) -> bool {
    match role {
        Role::WebView => true,
        Role::Other(name) if name == PLAIN_GROUP => false,
        Role::Other(name) => {
            let n: String = name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect();
            n == "webview"
        }
        _ => false,
    }
}

/// How far (points) a node of a keyboard or input-assistant subtree may reach outside the
/// subtree root's frame and still count as inside it.
const QUIET_TOLERANCE: f64 = 1.0;

/// Whether the on-screen part of `inner` (clipped to `bounds`, unless they are empty) lies
/// inside `outer` (within [`QUIET_TOLERANCE`]); a frame with nothing on screen draws
/// nothing and counts as inside (a prediction bar's candidates scrolled off the edge).
fn quiet_inside(outer: &Rect, inner: &Rect, bounds: &Rect) -> bool {
    let inner = if inner.is_empty() {
        None
    } else if bounds.is_empty() {
        Some(*inner)
    } else {
        inner.intersection(bounds)
    };
    let Some(inner) = inner.filter(|f| !f.is_empty()) else {
        return true;
    };
    inner.x >= outer.x - QUIET_TOLERANCE
        && inner.y >= outer.y - QUIET_TOLERANCE
        && inner.max_x() <= outer.max_x() + QUIET_TOLERANCE
        && inner.max_y() <= outer.max_y() + QUIET_TOLERANCE
}

/// Every node whose text is left out (see the module docs, *Keyboard*): the nodes of the
/// quiet subtrees (`roots`) that lie inside their outermost root's frame, with their kind
/// (a keyboard inside the assistant is still a keyboard). Nodes reaching outside are left
/// out of the map: they are ordinary content.
fn quiet_nodes(
    screen: &Screen,
    roots: &HashMap<usize, Quiet>,
    excluded: &HashSet<usize>,
) -> HashMap<usize, Quiet> {
    let mut out = HashMap::new();
    if roots.is_empty() {
        return out;
    }
    let bounds = screen.bounds();
    // (node, inherited kind, outermost root frame)
    let mut stack: Vec<(&UiNode, Quiet, Option<Rect>)> = vec![(&screen.root, Quiet::No, None)];
    while let Some((n, kind, clip)) = stack.pop() {
        if excluded.contains(&addr(n)) {
            continue;
        }
        let (kind, clip) = match roots.get(&addr(n)) {
            Some(q) => {
                let k = if kind == Quiet::Keyboard { kind } else { *q };
                (k, clip.or(Some(n.frame)))
            }
            None => (kind, clip),
        };
        if kind != Quiet::No {
            let root = roots.contains_key(&addr(n));
            if root || clip.is_some_and(|c| quiet_inside(&c, &n.frame, &bounds)) {
                out.insert(addr(n), kind);
            }
        }
        stack.extend(n.children.iter().rev().map(|c| (c, kind, clip)));
    }
    out
}

/// Audit of real trees (C4): the identifier iOS gives the keyboard window's input host,
/// which holds the keys, the row under them (`Button "Emoji"`, `Button "Dictate"
/// id=dictation`, outside the `Keyboard` node) and the prediction bar: in every real
/// keyboard capture of iOS 26.5 (`login_keyboard`, Safari's form, Spotlight, the edit
/// menus).
pub(crate) const INPUT_HOST_ID: &str = "inputView";

/// How far (points) the input host's frame may fall short of the keyboard's and still hold
/// it.
const HOST_TOLERANCE: f64 = 1.0;

/// The smallest rectangle holding `a` and `b`.
fn bounding(a: Rect, b: Rect) -> Rect {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Rect::new(
        x,
        y,
        a.max_x().max(b.max_x()) - x,
        a.max_y().max(b.max_y()) - y,
    )
}

/// Audit of real trees (C4): where the keyboard `k` takes touches. Real trees put the
/// keys' bottom row outside the `Keyboard` node (`Keyboard {{0, 655}, {440, 243}}` ends at
/// y 898; Emoji and Dictate sit at y 887–956 in a sibling), inside the input host
/// (`Other id=inputView {{0, 611}, {440, 345}}`). The area is the smallest rectangle holding
/// the `Keyboard` node's frame, the strip from its top to the screen's bottom (full width),
/// and every drawn input host ([`INPUT_HOST_ID`], not excluded) whose frame holds the
/// keyboard's — clipped to the screen. The identifier only ever enlarges the area (an app
/// can set any identifier: at worst more of its screen counts as keyboard, fail closed).
///
/// Review pass 29 (M2): only a keyboard that is plausibly the system's ([`system_keyboard`])
/// gets the strip and the input hosts; any other `Keyboard` node (a 1 × 1 node an app draws
/// anywhere, one above the screen) counts with its own frame only — it can no longer hide
/// the screen under a strip — and makes Return of unknown effect ([`Layout::odd_keyboards`]).
/// Review pass 29 (L1): the input hosts are collected once per screen (`hosts`), not once
/// per keyboard.
fn keyboard_area(screen: &Screen, k: &UiNode, hosts: &[Rect]) -> Rect {
    let kb = k.frame;
    let bounds = screen.bounds();
    let mut area = kb;
    if system_keyboard(kb, bounds) {
        if !bounds.is_empty() && kb.y < bounds.max_y() {
            let top = kb.y.max(bounds.y);
            area = bounding(
                area,
                Rect::new(bounds.x, top, bounds.width, bounds.max_y() - top),
            );
        }
        let holds = |f: &Rect| {
            f.x <= kb.x + HOST_TOLERANCE
                && f.y <= kb.y + HOST_TOLERANCE
                && f.max_x() >= kb.max_x() - HOST_TOLERANCE
                && f.max_y() >= kb.max_y() - HOST_TOLERANCE
        };
        for f in hosts.iter().filter(|f| holds(f)) {
            area = bounding(area, *f);
        }
    }
    if bounds.is_empty() {
        area
    } else {
        area.intersection(&bounds).unwrap_or(area)
    }
}

/// Every drawn input host ([`INPUT_HOST_ID`]) outside the excluded subtrees, in one walk.
fn input_hosts(screen: &Screen, excluded: &HashSet<usize>) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut stack: Vec<(&UiNode, usize)> = vec![(&screen.root, 0)];
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH || excluded.contains(&addr(n)) {
            continue;
        }
        if n.identifier.as_deref().map(str::trim) == Some(INPUT_HOST_ID) && !n.frame.is_empty() {
            out.push(n.frame);
        }
        stack.extend(n.children.iter().map(|c| (c, depth + 1)));
    }
    out
}

/// How far (points) a system keyboard's frame may fall short of the screen's edges.
const SYSTEM_KEYBOARD_TOLERANCE: f64 = 2.0;
/// A system keyboard's top is below this share of the screen height ...
const SYSTEM_KEYBOARD_MIN_TOP: f64 = 0.25;
/// ... it is at least this share of the height tall (the real one: 25 %) ...
const SYSTEM_KEYBOARD_MIN_HEIGHT: f64 = 0.1;
// ... and it ends on the screen: its strip then runs from its top to the screen's bottom
// (where its bottom row is, outside the node).
/// A landscape keyboard (centred, not full width) spans at least this share of the width.
const LANDSCAPE_KEYBOARD_MIN_WIDTH: f64 = 0.6;

/// Review pass 29 (M2): whether a `Keyboard` node's frame `kb` is plausibly the system
/// keyboard on a screen of `bounds`. Every real capture (iOS 26.5, 25 portrait trees of the
/// probe rounds and fixtures): `Keyboard {{0, 655}, {440, 243}}` on 440 × 956 — the full
/// width, its top at 69 % of the height, its bottom 58 pt (6 %) above the screen's bottom
/// (the bottom row is in a sibling). Landscape (`p7-landscape-04`, 956 × 440): the keyboard's
/// window reports the frame **rotated**, `{{2, 117}, {162, 722}}`, where the input host is
/// `{{117, 276}, {722, 164}}`: turned back (x' = y, y' = height − (x + w), w' = h, h' = w)
/// it is `{{117, 276}, {722, 162}}`, centred, 76 % of the width, its bottom at the screen's
/// bottom — accepted as such (and its strip, from the reported top, over-covers as before).
/// Anything else is not the system keyboard. `false` on a screen of unknown size.
fn system_keyboard(kb: Rect, bounds: Rect) -> bool {
    if bounds.is_empty() || kb.is_empty() {
        return false;
    }
    let (w, h) = (bounds.width, bounds.height);
    let lower = |top: f64, bottom: f64| {
        top >= bounds.y + h * SYSTEM_KEYBOARD_MIN_TOP
            && bottom - top >= h * SYSTEM_KEYBOARD_MIN_HEIGHT
            && bottom <= bounds.max_y() + SYSTEM_KEYBOARD_TOLERANCE
    };
    let full_width = (kb.x - bounds.x).abs() <= SYSTEM_KEYBOARD_TOLERANCE
        && (kb.max_x() - bounds.max_x()).abs() <= SYSTEM_KEYBOARD_TOLERANCE;
    if full_width && lower(kb.y, kb.max_y()) {
        return true;
    }
    // The rotated landscape frame, turned back.
    if w > h && kb.height > kb.width {
        let (x, y, rw, rh) = (
            bounds.x + kb.y,
            bounds.max_y() - kb.max_x(),
            kb.height,
            kb.width,
        );
        let centred = (x + rw / 2.0 - (bounds.x + w / 2.0)).abs() <= SYSTEM_KEYBOARD_TOLERANCE;
        return centred && rw >= w * LANDSCAPE_KEYBOARD_MIN_WIDTH && lower(y, y + rh);
    }
    false
}

/// How far (points) the suggestion bar's bottom edge may lie from the keyboard's top. Every
/// real capture (iOS 26.5): bar `{{0, 611}, {440, 44}}`, keyboard `{{0, 655}, {440, 243}}`.
const BAR_TOLERANCE: f64 = 2.0;
/// The tallest a suggestion bar may be, in its real height's multiples: twice the 44 points of
/// every capture (two accounts can take two lines).
const BAR_MAX_HEIGHT: f64 = 88.0;

/// The bar iOS draws its suggestions in above the keyboard `k`, if the tree holds exactly one
/// that can be it (see the module docs, *Suggestions*); `quiet` are the quiet roots.
fn suggestion_bar<'a>(
    screen: &'a Screen,
    k: &UiNode,
    quiet: &HashMap<usize, Quiet>,
) -> Option<&'a UiNode> {
    // The keyboard's window is the last one: nothing of the app is drawn over it.
    let window = screen
        .root
        .children
        .iter()
        .rfind(|w| w.role == Role::Window && !is_pruned(w))?;
    let mut bars = window
        .iter()
        .filter(|n| quiet.get(&addr(n)) == Some(&Quiet::Assistant));
    let bar = bars.next()?;
    if bars.next().is_some() || !window.iter().any(|n| std::ptr::eq(n, k)) {
        return None;
    }
    let (f, bounds) = (bar.frame, screen.bounds());
    let full_width = (f.x - bounds.x).abs() <= BAR_TOLERANCE
        && (f.max_x() - bounds.max_x()).abs() <= BAR_TOLERANCE;
    let on_top = (f.max_y() - k.frame.y).abs() <= BAR_TOLERANCE;
    (full_width && on_top && f.height <= BAR_MAX_HEIGHT && f.height > 0.0).then_some(bar)
}

/// The sign-in suggestions among the buttons of `bar`, in tree order. What is inside a
/// suggestion belongs to it.
fn suggestions(bar: &UiNode) -> Vec<(&UiNode, Suggestion)> {
    let mut out = Vec::new();
    let mut stack = vec![(bar, 0usize)];
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH {
            continue;
        }
        if let Some(s) = Suggestion::read(n).filter(|_| !n.frame.is_empty()) {
            out.push((n, s));
            continue;
        }
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    out
}

/// Whether `node` is the root of an input assistant (the bar above the keyboard) by its
/// identifier alone: what whoever draws the raw tree shows no text of, whether or not it is
/// the system's.
pub fn is_input_assistant(node: &UiNode) -> bool {
    node.identifier.as_deref() == Some(INPUT_ASSISTANT_ID)
}

/// iOS's own suggestions for a sign-in in `screen` (the ones `ScreenCues::offers` lists), each
/// by its place in the whole tree (parents first, counting every node from 0), with what it
/// fills in: for whoever draws the raw tree, whose own text names the account, or is the code.
pub fn offered(screen: &Screen) -> Vec<(usize, OfferKind)> {
    // Most screens have no such bar: no need to read the layout.
    if !screen.root.iter().any(is_input_assistant) {
        return Vec::new();
    }
    let layout = Layout::of(screen);
    if layout.offers.is_empty() {
        return Vec::new();
    }
    screen
        .root
        .iter()
        .enumerate()
        .filter_map(|(at, n)| layout.offer(n).map(|s| (at, s.kind)))
        .collect()
}

/// One screen as both the digest and compaction read it (see the module docs).
pub(crate) struct Layout<'a> {
    excluded: HashSet<usize>,
    /// Roots of the subtrees whose text is not hashed (keyboards, the input assistant).
    quiet: HashMap<usize, Quiet>,
    /// Every node whose text is not hashed: the quiet subtrees' nodes inside their root's
    /// frame (ninth review; see the module docs).
    quiet_nodes: HashMap<usize, Quiet>,
    /// iOS's own suggestions for a sign-in, by address (see the module docs, *Suggestions*).
    offers: HashMap<usize, Suggestion>,
    /// The topmost shown Alert/Sheet (last in document order), outside excluded subtrees.
    pub alert: Option<&'a UiNode>,
    /// The first shown keyboard: its node is drawn over the keyboards' whole area.
    pub keyboard: Option<&'a UiNode>,
    /// Review pass 28 (M1): every shown keyboard, in tree order (an app can draw a node
    /// typed `Keyboard` of its own before the real one): their Return keys are all read
    /// (`compact::return_key`), and their areas are one.
    pub keyboards: Vec<&'a UiNode>,
    /// Review pass 29 (M2): a shown `Keyboard` node is not plausibly the system keyboard
    /// (`system_keyboard`): it counts with its own frame only, and Return's effect is
    /// unknown (`ScreenCues::return_key_unknown`), as with several keyboards.
    pub odd_keyboards: bool,
    /// Audit of real trees (C4): where the keyboard takes touches — larger than the
    /// `Keyboard` node (see [`keyboard_area`]); review pass 28: the union over every shown
    /// keyboard.
    pub keyboard_area: Option<Rect>,
    bounds: Rect,
    occluder: Option<Rect>,
    /// The nodes that reach above or below what the scroll views around them show, by
    /// address, with what those show ([`Band`]; see the module docs, *In view*).
    bands: HashMap<usize, Band>,
}

/// What the scroll views around a node show: from this height on the screen to that one.
type Band = (f64, f64);

/// No scroll view around it.
const UNCUT: Band = (f64::NEG_INFINITY, f64::INFINITY);

/// How far (points) a node may reach over the edge of its scroll view and still count as
/// inside it: the frames of a tree are rounded.
const EDGE_TOLERANCE: f64 = 1.0;

/// What [`Layout::of`] knows of the nodes above one.
#[derive(Clone, Copy)]
struct Above {
    /// One of them is excluded.
    excluded: bool,
    /// One of them is another process's container: the frames in it are not the screen's.
    foreign: bool,
    band: Band,
}

/// `frame` clipped to the screen of `bounds` (all of it on a screen of unknown size).
fn clipped(frame: Rect, bounds: &Rect) -> Option<Rect> {
    if frame.is_empty() {
        None
    } else if bounds.is_empty() {
        Some(frame)
    } else {
        frame.intersection(bounds)
    }
}

/// Whether `vis` is enough of `frame` to tap it.
fn enough(vis: &Rect, frame: &Rect) -> bool {
    let fraction = vis.area() / frame.area();
    let big_enough = vis.width >= MIN_VISIBLE_SIDE && vis.height >= MIN_VISIBLE_SIDE;
    !vis.is_empty() && (fraction >= MIN_VISIBLE_FRACTION || big_enough)
}

impl<'a> Layout<'a> {
    /// [`Layout::of`] with nothing in the prediction bar taken for iOS's own suggestion.
    pub fn without_offers(screen: &'a Screen) -> Layout<'a> {
        let mut out = Layout::of(screen);
        for a in std::mem::take(&mut out.offers).into_keys() {
            out.quiet_nodes.insert(a, Quiet::Assistant);
        }
        out
    }

    /// Reads `screen`'s exclusions and overlays.
    pub fn of(screen: &'a Screen) -> Layout<'a> {
        let excluded = exclusions(screen);
        let bounds = screen.bounds();
        let mut alert = None;
        let mut keyboards: Vec<&UiNode> = Vec::new();
        let mut bands = HashMap::new();
        let top = Above {
            excluded: false,
            foreign: false,
            band: UNCUT,
        };
        let mut stack = vec![(&screen.root, top)];
        while let Some((n, mut above)) = stack.pop() {
            if is_pruned(n) {
                continue;
            }
            above.excluded |= excluded.contains(&addr(n));
            match n.role {
                Role::Alert | Role::Sheet if !above.excluded && !n.frame.is_empty() => {
                    alert = Some(n);
                }
                Role::Keyboard if !above.excluded && !n.frame.is_empty() => keyboards.push(n),
                _ => {}
            }
            if is_modal(&n.role) {
                // A menu or a sheet is drawn over what it was opened from.
                above.band = UNCUT;
            }
            // By what is on the screen alone, which the digest holds.
            if let Some(f) = clipped(n.frame, &bounds).filter(|_| !above.foreign) {
                let (from, to) = above.band;
                if f.y < from - EDGE_TOLERANCE || f.max_y() > to + EDGE_TOLERANCE {
                    bands.insert(addr(n), above.band);
                }
                if is_content_role(&n.role) {
                    above.band = (from.max(f.y), to.min(f.max_y()));
                }
            }
            above.foreign |= remote_container(n);
            stack.extend(n.children.iter().rev().map(|c| (c, above)));
        }
        // Review pass 29 (M2): the keyboard whose node is drawn over the whole area is the
        // first plausible system keyboard (else the first); one that is not plausible is odd.
        let keyboard = keyboards
            .iter()
            .copied()
            .find(|k| system_keyboard(k.frame, bounds))
            .or_else(|| keyboards.first().copied());
        let odd_keyboards = keyboards.iter().any(|k| !system_keyboard(k.frame, bounds));
        let hosts = if keyboards.is_empty() {
            Vec::new()
        } else {
            input_hosts(screen, &excluded)
        };
        let keyboard_area = keyboards
            .iter()
            .map(|k| keyboard_area(screen, k, &hosts))
            .reduce(bounding);
        let occluder = if alert.is_some() { None } else { keyboard_area };
        let quiet = keyboard_parts(screen, &excluded);
        let mut quiet_nodes = quiet_nodes(screen, &quiet, &excluded);
        let mut offers = HashMap::new();
        if let ([k], false) = (keyboards.as_slice(), odd_keyboards) {
            if let Some(bar) = suggestion_bar(screen, k, &quiet) {
                for (node, s) in suggestions(bar) {
                    // Only a node the bar holds: one drawn outside it is ordinary content.
                    if let Some(q) = quiet_nodes.get_mut(&addr(node)) {
                        *q = Quiet::Offer;
                        offers.insert(addr(node), s);
                    }
                }
            }
        }
        Layout {
            excluded,
            quiet,
            quiet_nodes,
            offers,
            alert,
            keyboard,
            keyboards,
            odd_keyboards,
            keyboard_area,
            bounds,
            occluder,
            bands,
        }
    }

    /// Whether `node` is the first shown keyboard ([`Layout::keyboard`]), whose drawn frame
    /// is the keyboard's whole area ([`Layout::keyboard_area`]).
    pub fn is_keyboard(&self, node: &UiNode) -> bool {
        self.keyboard.is_some_and(|k| std::ptr::eq(k, node))
    }

    /// Whether `node` (and so its whole subtree) is excluded.
    pub fn is_excluded(&self, node: &UiNode) -> bool {
        !self.excluded.is_empty() && self.excluded.contains(&addr(node))
    }

    /// Whether `node` is the root of a subtree whose text is not hashed, and how.
    pub fn quiet_root(&self, node: &UiNode) -> Option<Quiet> {
        if self.quiet.is_empty() {
            return None;
        }
        self.quiet.get(&addr(node)).copied()
    }

    /// How much of `node`'s own text is hashed (and so may be listed): [`Quiet::No`] for
    /// ordinary content, including a node of a quiet subtree that reaches outside its
    /// root's frame (ninth review).
    pub fn quiet_of(&self, node: &UiNode) -> Quiet {
        if self.quiet_nodes.is_empty() {
            return Quiet::No;
        }
        self.quiet_nodes
            .get(&addr(node))
            .copied()
            .unwrap_or(Quiet::No)
    }

    /// What `node` fills in, when it is one of iOS's own suggestions for a sign-in (see the
    /// module docs, *Suggestions*).
    pub fn offer(&self, node: &UiNode) -> Option<&Suggestion> {
        if self.offers.is_empty() {
            return None;
        }
        self.offers.get(&addr(node))
    }

    /// Whether `node`'s own text is left out (see [`Layout::quiet_of`]): it is never
    /// listed nor read, but its children may be ordinary content.
    pub fn is_quiet(&self, node: &UiNode) -> bool {
        self.quiet_of(node) != Quiet::No
    }

    /// `frame` clipped to the screen (`None` when nothing of it is on screen): where a
    /// node is drawn, whether or not it is shown.
    pub fn on_screen(&self, frame: Rect) -> Option<Rect> {
        clipped(frame, &self.bounds)
    }

    /// The part of `frame`, where the node at address `node` is on the screen, that the
    /// scroll views around it show (see the module docs, *In view*); without height when they
    /// show nothing of it.
    pub fn in_view(&self, node: usize, frame: Rect) -> Rect {
        let Some(&(from, to)) = self.bands.get(&node) else {
            return frame;
        };
        let y = frame.y.max(from);
        let bottom = frame.max_y().min(to).max(y);
        Rect::new(frame.x, y, frame.width, bottom - y)
    }

    /// The part of `shown` ([`Layout::shown_frame`] of the node at address `node`) that a tap
    /// can land on, or `None` when its scroll views show too little of it.
    pub fn seen(&self, node: usize, shown: Rect) -> Option<Rect> {
        let part = self.in_view(node, shown);
        enough(&part, &shown).then_some(part)
    }

    /// `frame` clipped to the screen and above the keyboard (no keyboard clip while an alert
    /// is up); `None` when too little of it remains: the one geometric test of "shown".
    pub fn shown_frame(&self, frame: Rect) -> Option<Rect> {
        if frame.is_empty() {
            return None;
        }
        let mut vis = self.on_screen(frame)?;
        if let Some(kb) = self.occluder {
            if kb.intersects(&vis) {
                if vis.y >= kb.y {
                    return None;
                }
                vis.height = kb.y - vis.y;
            }
        }
        enough(&vis, &frame).then_some(vis)
    }

    /// Whether `frame` would be shown ([`Layout::shown_frame`]) if no keyboard were up.
    pub fn under_keyboard(&self, frame: Rect) -> bool {
        let there = self.on_screen(frame).filter(|_| !frame.is_empty());
        self.occluder
            .is_some_and(|kb| there.is_some_and(|vis| kb.intersects(&vis) && enough(&vis, &frame)))
            && self.shown_frame(frame).is_none()
    }

    /// Visits every non-excluded node of `root` in depth-first pre-order with what is known
    /// of it ([`Visit`]: depth, shown, drawn, quiet, keyboard window). Iterative: any depth.
    pub fn walk(&self, root: &'a UiNode, mut f: impl FnMut(&'a UiNode, Visit)) {
        self.walk_pruning(root, |n, v| {
            f(n, v);
            true
        });
    }

    /// [`Layout::walk`], but a node's children are visited only when `f` returns `true` for
    /// it (the digest hashes a canonical run of order-free subtrees in one record).
    pub fn walk_pruning(&self, root: &'a UiNode, mut f: impl FnMut(&'a UiNode, Visit) -> bool) {
        struct Frame<'n> {
            node: &'n UiNode,
            depth: u32,
            /// An ancestor is pruned or past the cap.
            hidden_above: bool,
            in_scope: bool,
            quiet_clip: Option<Rect>,
            in_content: bool,
        }
        let mut stack: Vec<Frame<'a>> = vec![Frame {
            node: root,
            depth: 0,
            hidden_above: false,
            in_scope: self.alert.is_none(),
            quiet_clip: None,
            in_content: false,
        }];
        while let Some(fr) = stack.pop() {
            let node = fr.node;
            if self.is_excluded(node) {
                continue;
            }
            let cut = fr.hidden_above
                || is_pruned(node)
                || usize::try_from(fr.depth).is_ok_and(|d| d > MAX_DEPTH);
            let in_scope = fr.in_scope || self.alert.is_some_and(|a| std::ptr::eq(a, node));
            let shown = !cut && in_scope && self.shown_frame(node.frame).is_some();
            // The node's own text: reduced only inside its quiet root's frame (ninth review).
            let quiet = self.quiet_of(node);
            // The outermost quiet root clips the subtree's quiet nodes; an escaped node is
            // drawn where its frame says.
            let sub_clip = fr
                .quiet_clip
                .or_else(|| self.quiet_root(node).map(|_| node.frame));
            let quiet_clip = sub_clip.filter(|_| quiet != Quiet::No);
            let descend = f(
                node,
                Visit {
                    depth: fr.depth,
                    shown,
                    live: !cut && in_scope,
                    in_scope,
                    quiet,
                    quiet_clip,
                    in_content: fr.in_content,
                },
            );
            if !descend {
                continue;
            }
            let child = fr.depth.saturating_add(1);
            let in_content = fr.in_content || is_content_role(&node.role);
            stack.extend(node.children.iter().rev().map(|c| Frame {
                node: c,
                depth: child,
                hidden_above: cut,
                in_scope,
                quiet_clip: sub_clip,
                in_content,
            }));
        }
    }
}

/// Where each non-excluded raw node sits in the pre-order sequence [`Layout::walk`] visits
/// (the digest's node order): its index by address, and per index its parent's index and
/// one past its last descendant's.
pub(crate) struct RawIndex {
    pub by_addr: std::collections::HashMap<usize, u32>,
    pub parents: Vec<u32>,
    pub ends: Vec<u32>,
    /// Review pass 29 (M3): per index, whether a raw ancestor at any depth has the role
    /// `Cell` — drawn or not, whatever its frame (zero, off screen, negative, NaN).
    pub in_cell: Vec<bool>,
    /// Review pass 30 (M1): a node that is not pruned (no hidden ancestor, not hidden itself)
    /// lies deeper than the walks read (`MAX_DEPTH`): the screen is incomplete.
    pub truncated: bool,
}

/// One entry of [`RawIndex::build`]'s walk.
struct IndexFrame<'a> {
    node: &'a UiNode,
    parent: u32,
    /// Set on the exit marker: the node's index.
    exit: Option<u32>,
    /// A `Cell` holds the node.
    held: bool,
    depth: usize,
    /// The node or an ancestor is pruned (hidden on screen): not read whatever its depth.
    pruned: bool,
}

impl RawIndex {
    /// The parent of raw node `i`, if it has one.
    pub fn parent(&self, i: u32) -> Option<u32> {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.parents.get(i))
            .copied()
            .filter(|p| *p != u32::MAX)
    }

    /// One past the last descendant of raw node `i`.
    pub fn end(&self, i: u32) -> u32 {
        usize::try_from(i)
            .ok()
            .and_then(|k| self.ends.get(k))
            .copied()
            .unwrap_or(i)
    }

    /// Indexes `root` as `layout` walks it. Iterative.
    pub fn build(layout: &Layout<'_>, root: &UiNode) -> RawIndex {
        let mut out = RawIndex {
            by_addr: std::collections::HashMap::new(),
            parents: Vec::new(),
            ends: Vec::new(),
            in_cell: Vec::new(),
            truncated: false,
        };
        let mut stack = vec![IndexFrame {
            node: root,
            parent: u32::MAX,
            exit: None,
            held: false,
            depth: 0,
            pruned: false,
        }];
        while let Some(f) = stack.pop() {
            if let Some(i) = f.exit {
                let end = u32::try_from(out.parents.len()).unwrap_or(u32::MAX);
                if let Some(e) = usize::try_from(i).ok().and_then(|i| out.ends.get_mut(i)) {
                    *e = end;
                }
                continue;
            }
            let node = f.node;
            if layout.is_excluded(node) {
                continue;
            }
            let pruned = f.pruned || is_pruned(node);
            if f.depth > MAX_DEPTH && !pruned {
                out.truncated = true;
            }
            let i = u32::try_from(out.parents.len()).unwrap_or(u32::MAX);
            out.by_addr.insert(addr(node), i);
            out.parents.push(f.parent);
            out.ends.push(i.saturating_add(1));
            out.in_cell.push(f.held);
            let held = f.held || node.role == Role::Cell;
            let depth = f.depth.saturating_add(1);
            stack.push(IndexFrame { exit: Some(i), ..f });
            stack.extend(node.children.iter().rev().map(|c| IndexFrame {
                node: c,
                parent: i,
                exit: None,
                held,
                depth,
                pruned,
            }));
        }
        out
    }
}
