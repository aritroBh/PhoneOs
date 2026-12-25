//! Flattening the accessibility tree into the indexed element list.
//!
//! # Visibility: decided per node, from the node's own frame and flag
//!
//! The runner sets `visible` from the node's *own* frame only (non-empty and intersecting the
//! screen, see `UiTreeBuilder.isVisible` on the Swift side). It never looks at ancestors, so
//! `[hidden]` is a statement about the frame, not a verdict on the subtree: SpringBoard wraps
//! its home-screen icons in `Button {{0, 0}, {0, 0}} [hidden]` and the icons inside are on
//! screen. The rule is therefore:
//!
//! * A node is **pruned**, together with its whole subtree, when it is flagged invisible *and*
//!   has a real (non-empty) frame: it is off-screen or hidden by the app, and what it contains
//!   is not reachable (the next home-screen page at x = 447 on a 440-wide screen, the
//!   `left-of-home-scroll-view` at x = -465, a hidden alert).
//! * A node with an **empty frame** and children is *transparent*: a pure grouping node
//!   whatever its role (`Button`, `Cell`, `Other`). It is never listed itself and does not hide
//!   anything; each child is judged by its own frame and flag.
//! * A **leaf** is listed only if its own frame is non-empty, it is not flagged hidden and
//!   enough of it is on screen (see [`compact`]).
//!
//! # Nested controls: the tap lands on the innermost one
//!
//! The agent taps the centre of an element's frame. SwiftUI reports a `Toggle` as a `Switch`
//! spanning the whole row around a `Switch` that is the real control, and a tap on the row's
//! centre toggles nothing. A listed `Button`/`Link`/`Switch`/`Slider`/`Picker`/`Tab` or text
//! input that contains exactly one same-role descendant (nearest one, any depth, ignoring
//! pruned or area-less nodes) keeps its own label/value and takes the frame of that
//! descendant, repeatedly, when the descendant is fully inside (1 pt tolerance) and is the
//! same control: no label, value, identifier or placeholder that differs from the wrapper's
//! (a missing one is compatible, and fills in what the wrapper lacks). Two inner candidates,
//! an inner control sticking out, or an inner control with its own different label (a card
//! `Button "Product"` around a `Button "Add"`) leave the wrapper's frame alone. Cells are not
//! refined: a Cell's frame is the row, and a Cell inside a Cell is a sub-row.
//!
//! Ninth review: a step is taken only when the wrapper shows no labelled content (static
//! texts, labelled images) outside the inner control's frame, or the inner control covers at
//! least 80 % of the wrapper's area. A card `Button "Wool socks"` showing its title and
//! price beside an unlabelled trash button is the card (the trash button then contests the
//! card's tap point as a control nested in it). A refined element's label also carries the
//! labels and image names drawn inside the inner control's frame that it does not already
//! say (`Wool socks, trash`): the tap lands there, so that is what classification and the
//! owner's question read.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ptr;
use std::sync::Arc;

use jarvis_proto::{
    BarNode, CompactScreen, CoverKind, CoveredControl, CutElement, Element, HiddenBy, HiddenText,
    NamedBy, Offer, RawInput, RawNode, Rect, Role, Screen, ScreenCues, UiNode,
};
use jarvis_safety::Suggestion;

use jarvis_safety::{floating_bar, system_bar, takes_taps, tallest_bottom_bar};

use crate::fingerprint::{fnv1a64, identity_key, FingerprintAssigner, Fnv64};
use crate::indicator::{holds_only_its_bar, indicator};
use crate::keys::{typing_keys, TypingKey};
use crate::layout::{addr, is_content_role, is_input_assistant, Layout, Quiet, RawIndex};
use crate::yields::{is_title_of, Yields};

/// Levels below the root read (`jarvis_proto::MAX_TREE_DEPTH`, the one bound; review pass
/// 30: the intakes allowed 200 and 256 while the walks stopped at 160, silently). A deeper node is
/// not read, and the screen says so (`ScreenCues::truncated`).
pub(crate) const MAX_DEPTH: usize = jarvis_proto::MAX_TREE_DEPTH;
/// Vertical jitter (points) tolerated between elements of the same visual row.
const ROW_TOLERANCE: f64 = 6.0;
/// At most this many child texts are merged into one label.
const MAX_MERGED_PARTS: usize = 12;
/// How far (points) an inner control may stick out of its wrapper and still count as inside.
const NEST_TOLERANCE: f64 = 1.0;

/// An element before filtering by geometry.
struct Cand {
    role: Role,
    label: String,
    value: Option<String>,
    placeholder: Option<String>,
    frame: Rect,
    /// The node whose frame that is ([`addr`]).
    place: usize,
    enabled: bool,
    focused: bool,
    selected: bool,
    secure: bool,
    fingerprint: u64,
    /// Nodes sharing a group are siblings or cell-mates (used to drop duplicate texts).
    group: usize,
    /// The raw node's index in the digest's node order (see [`CompactView::sources`]).
    source: u32,
    /// The row or labelled container it sits in (see [`CompactView::rows`]).
    row: Arc<str>,
    /// Its identity without its place in the order (see [`CompactView::twins`]).
    base: u64,
    /// A secure field that holds something (`UiNode::filled`).
    filled: bool,
    /// One of iOS's own suggestions for a sign-in (`crate::layout`'s docs, *Suggestions*).
    offer: Option<Suggestion>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Skip,
    Container,
    Input,
    Control,
    Text,
    Image,
    Mergeable,
    Leaf,
}

/// A node with no area of its own that still has children: a pure grouping node. SpringBoard
/// wraps its icons in `Button {{0, 0}, {0, 0}} [hidden]`. It says nothing about its children,
/// which are judged by their own frames and flags.
fn is_transparent(node: &UiNode) -> bool {
    node.frame.is_empty() && !node.children.is_empty()
}

/// A node that is positively hidden: flagged invisible while having a real frame (off-screen
/// or hidden by the app). Its whole subtree is out. An invisible node with an empty frame is
/// not hidden in this sense: the runner flags every zero-size node, see [`is_transparent`].
pub(crate) fn is_pruned(node: &UiNode) -> bool {
    !node.visible && !node.frame.is_empty()
}

fn kind(node: &UiNode) -> Kind {
    match &node.role {
        Role::Keyboard | Role::Key => Kind::Skip,
        _ if is_transparent(node) => Kind::Container,
        r if r.is_text_input() => Kind::Input,
        Role::Button | Role::Link | Role::Switch | Role::Slider | Role::Picker | Role::Tab => {
            Kind::Control
        }
        // Probe run 134: an edit menu's `MenuItem` is pressed like a button.
        r if r.is_menu_item() => Kind::Control,
        Role::StaticText => Kind::Text,
        Role::Image => Kind::Image,
        Role::Cell => Kind::Mergeable,
        Role::Other(_) if node.children.is_empty() => Kind::Leaf,
        _ => Kind::Container,
    }
}

/// The letters and digits of a cleaned text, in lower case, to tell whether two nodes say the
/// same: iOS writes the "1,234,567.89" of a row's button as "1, 234, 567.89" in the label of
/// the row. A text without any is compared as it is.
fn plain(s: &str) -> String {
    let letters = s.chars().filter(|c| c.is_alphanumeric());
    let plain: String = letters.flat_map(char::to_lowercase).collect();
    if plain.is_empty() {
        s.to_lowercase()
    } else {
        plain
    }
}

/// Collapses runs of whitespace (including newlines) into single spaces.
fn clean(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_opt(s: &Option<String>) -> String {
    s.as_deref().map(clean).unwrap_or_default()
}

fn non_empty(s: &Option<String>) -> Option<String> {
    let c = clean_opt(s);
    (!c.is_empty()).then_some(c)
}

/// Whether `node` is secure (flag or role): its value is never hashed, so it is never
/// copied anywhere into the compact screen, whatever its role.
pub(crate) fn is_secure(node: &UiNode) -> bool {
    node.secure || node.role == Role::SecureTextField
}

/// `node`'s value when it may be shown (cleaned, not blank): never a secure node's.
fn shown_value(node: &UiNode) -> Option<String> {
    if is_secure(node) {
        None
    } else {
        non_empty(&node.value)
    }
}

/// Longest text (bytes) searched for the words of the nodes inside it ([`text_words`]): longer
/// than any dialog's message (the captured ones: up to 60). What stands in a longer one is
/// said again rather than looked for (a page's tree may hold 100,000 nodes of 64 KB strings).
const MAX_SEARCHED_TEXT: usize = 4 * 1024;

/// What a text says by itself: its label, and its value where that says something else
/// (`Balance` with the value `$42.00`; in every captured tree the two are equal).
fn own_text(node: &UiNode) -> Option<String> {
    let (label, value) = (non_empty(&node.label), shown_value(node));
    match (label, value) {
        (Some(l), Some(v)) if !l.to_lowercase().contains(&v.to_lowercase()) => {
            Some(format!("{l} {v}"))
        }
        (l, v) => l.or(v),
    }
}

/// The words the `StaticText` `node` (at `depth`) shows: its own label and value, and after
/// it what the nodes inside say that it does not say itself.
///
/// Safari draws the message of a page's dialog as `StaticText id=SFDialogViewMessageText`,
/// without a label or a value, around the `TextView` that holds it (probe round 3, captures
/// p6a 07 and 10, p6b 13). Read by its own words alone it was never listed, and the gate
/// judged "OK" without "Delete your account?" beside it.
///
/// Nothing is taken from where the digest takes nothing (excluded subtrees, the keyboard's
/// text, secure values), nor from a scroll indicator, nor from a node inside that is drawn
/// nowhere: the digest leaves out the order of hidden nodes without an area, on the ground
/// that they lend no words (a text or an image there keeps its order, and is read as in a
/// row). `None`: it shows no words at all.
fn text_words(node: &UiNode, depth: usize, layout: &Layout<'_>) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    // (node, depth, the words of the nearest node above it that has any: a place in `parts`)
    let mut stack: Vec<(&UiNode, usize, Option<usize>)> = vec![(node, depth, None)];
    while let Some((n, depth, above)) = stack.pop() {
        if is_pruned(n)
            || depth > MAX_DEPTH
            || layout.is_excluded(n)
            || matches!(n.role, Role::Keyboard | Role::Key)
            || indicator(n).is_some()
        {
            continue;
        }
        let speaks =
            matches!(n.role, Role::StaticText | Role::Image) || layout.on_screen(n.frame).is_some();
        let words = if !speaks || layout.is_quiet(n) {
            None
        } else if n.role == Role::StaticText {
            own_text(n)
        } else {
            non_empty(&n.label).or_else(|| shown_value(n))
        };
        let said = |w: &String| {
            above
                .and_then(|i| parts.get(i))
                .is_some_and(|p| p.len() <= MAX_SEARCHED_TEXT && p.contains(w.as_str()))
        };
        let above = match words.filter(|w| !said(w)) {
            Some(w) => {
                parts.push(w);
                Some(parts.len() - 1)
            }
            None => above,
        };
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1, above)));
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Indices of `frames` in reading order: rows top to bottom (tolerating jitter), left to
/// right within a row. An element joins the current row when its top edge or its vertical
/// centre is within [`ROW_TOLERANCE`] of the row's first element. Ties keep original order.
fn reading_order(frames: &[Rect]) -> Vec<usize> {
    let top = |i: usize| frames.get(i).map_or(0.0, |f| f.y);
    let cy = |i: usize| frames.get(i).map_or(0.0, |f| f.center().y);
    let x = |i: usize| frames.get(i).map_or(0.0, |f| f.x);
    let mut idx: Vec<usize> = (0..frames.len()).collect();
    idx.sort_by(|&a, &b| {
        top(a)
            .total_cmp(&top(b))
            .then(x(a).total_cmp(&x(b)))
            .then(a.cmp(&b))
    });
    let mut out = Vec::with_capacity(idx.len());
    let mut row: Vec<usize> = Vec::new();
    for i in idx {
        let same_row = row.first().is_some_and(|&a| {
            (top(i) - top(a)).abs() <= ROW_TOLERANCE || (cy(i) - cy(a)).abs() <= ROW_TOLERANCE
        });
        if !row.is_empty() && !same_row {
            flush_row(&mut row, &mut out, x);
        }
        row.push(i);
    }
    flush_row(&mut row, &mut out, x);
    out
}

fn flush_row(row: &mut Vec<usize>, out: &mut Vec<usize>, x: impl Fn(usize) -> f64) {
    row.sort_by(|&a, &b| x(a).total_cmp(&x(b)).then(a.cmp(&b)));
    out.append(row);
}

fn is_live(node: &UiNode) -> bool {
    !is_pruned(node) && kind(node) != Kind::Skip
}

fn is_interactive_kind(node: &UiNode) -> bool {
    matches!(kind(node), Kind::Control | Kind::Input)
}

/// Whether the control `node` is only pressed. One that shows a state or a text is what its
/// row is about: a row's words name the switch in it, but not the button.
fn is_pressed(node: &UiNode) -> bool {
    matches!(node.role, Role::Button | Role::Link) || node.role.is_menu_item()
}

/// What a labelled group or row says that is listed from nothing inside it (review of
/// 2026-12-24, OBS-22): `Other "Total $49.99, 3 items"` around a picture, or `Other "Delete
/// your account?"` around an "OK". Without its words the model cannot read them, and the
/// gate judges the "OK" as if nobody had asked anything.
#[derive(Clone, Copy, PartialEq)]
enum Words {
    /// There is no control and no row inside, and nothing shown there says more than the
    /// group: it is one thing, listed like a node without children. (On iOS 27 a page's
    /// drop-down holds an empty hidden node, and its date input a text with the date.)
    Whole,
    /// Its label is listed before what it holds.
    Beside,
}

/// What iOS and WebKit call a group that has no name of its own, in English: the Home
/// Screen's Dock and a page's `<form>`. They stand nowhere on the screen. (On a phone in
/// another language they are listed: a line more, and nothing is missing.)
const GROUP_KINDS: [&str; 2] = ["Dock", "form"];

/// Whether the label of `node`, which holds others, may be words on the screen: not that of
/// the app and its windows, nor of the bars ("Tab Bar", "Toolbar" on every screen).
fn is_named_group(node: &UiNode) -> bool {
    let bare = matches!(
        node.role,
        Role::Application | Role::Window | Role::NavigationBar | Role::TabBar | Role::Toolbar
    );
    !bare
        && matches!(kind(node), Kind::Container | Kind::Mergeable)
        && non_empty(&node.label).is_some_and(|l| !GROUP_KINDS.contains(&l.as_str()))
        && indicator(node).is_none()
}

/// What the small arrow at the end of a row is called where iOS reports it as a button:
/// "chevron" in Settings; the others are names of the same symbol, and UIKit's own.
const ROW_ARROWS: [&str; 4] = [
    "chevron",
    "chevron.right",
    "chevron.forward",
    "disclosure indicator",
];

fn is_arrow(words: &str) -> bool {
    ROW_ARROWS.contains(&words.to_lowercase().as_str())
}

/// Whether the button `node` is only drawn (REAL-9): it is disabled, and it says nothing, or
/// nothing but the name of an arrow. There is nothing to tap and nothing to read there, and its
/// row is one without a button. `inside`: the words of what it holds. An identifier is no word on
/// the screen, but it tells the model what a button without words is: "send" is disabled until
/// something is written.
fn is_ornament<'w>(node: &UiNode, mut inside: impl Iterator<Item = &'w str>) -> bool {
    if node.role != Role::Button || node.enabled || shown_value(node).is_some() {
        return false;
    }
    match non_empty(&node.label).or_else(|| inside.next().map(str::to_owned)) {
        Some(words) => is_arrow(&words) && inside.all(is_arrow),
        None => non_empty(&node.identifier).is_none(),
    }
}

/// What iOS puts between the labels of elements it combines into one.
const PART: &str = ", ";

/// Adds the hashes by which `text` is found among others, spacing and letter case aside: of
/// the whole of it, and of each part of a combined label ([`PART`]).
fn say(said: &mut Vec<u64>, text: &str) {
    let text = clean(text).to_lowercase();
    said.push(fnv1a64(text.as_bytes()));
    if text.contains(PART) {
        said.extend(text.split(PART).map(|p| fnv1a64(p.as_bytes())));
    }
}

/// What the group `node` says that is not in `below`, the words listed from inside it
/// ([`say`]). `alone`: there is no control and no row in it.
fn own_words(node: &UiNode, below: &[u64], alone: bool) -> Option<Words> {
    let mut own = Vec::new();
    say(&mut own, node.label.as_deref().unwrap_or_default());
    let (whole, parts) = own.split_first()?;
    let mut missing: BTreeSet<u64> = parts.iter().copied().collect();
    let combined = !missing.is_empty();
    for w in below {
        if w == whole || (combined && missing.remove(w) && missing.is_empty()) {
            return None;
        }
    }
    if let Some(value) = shown_value(node) {
        say(&mut own, &value);
    }
    let own: BTreeSet<u64> = own.into_iter().collect();
    Some(if alone && below.iter().all(|w| own.contains(w)) {
        Words::Whole
    } else {
        Words::Beside
    })
}

/// Whether `role` is the container of a picker's wheels (XCUITest's `Picker` and
/// `DatePicker`; the wheels are what the core calls a picker).
fn is_picker_box(role: &Role) -> bool {
    matches!(role, Role::Other(name) if name == "Picker" || name == "DatePicker")
}

/// Where a node's subtree lies in the flat pre-order lists of [`Summaries`].
#[derive(Clone, Copy, Default)]
struct Span {
    t0: usize,
    t1: usize,
    g0: usize,
    g1: usize,
    i0: usize,
    i1: usize,
    /// Rows (cells), and lists with rows in them.
    r0: usize,
    r1: usize,
    l0: usize,
    l1: usize,
    /// States of nodes that take no taps ([`Summaries::states`]).
    s0: usize,
    s1: usize,
    /// Controls, and words listed from inside a named group (only the start is needed).
    c0: usize,
    w0: usize,
}

impl Span {
    /// Whether it holds a list with rows of its own (a shelf of albums).
    fn is_shelf(&self) -> bool {
        self.l1 > self.l0
    }
}

/// What holds a node [`Summaries::build`] visits.
#[derive(Clone, Copy, Default)]
struct Above {
    /// A control or an input.
    interactive: bool,
    /// A static text, whose words are read as a whole ([`text_words`]).
    text: bool,
    /// A group or row with a label ([`is_named_group`]).
    named: bool,
}

/// Per-subtree summaries computed in one pass: texts, labelled images and top-level
/// interactive nodes, in document order, plus each cell/control's range into them.
struct Summaries<'a> {
    texts: Vec<(Rect, String)>,
    images: Vec<(Rect, String)>,
    interactive: Vec<&'a UiNode>,
    /// The nodes with a label and a value that take no taps themselves: `Other "Silent Mode"`
    /// value `1` in the row "Silent Mode" of a search result.
    states: Vec<&'a UiNode>,
    spans: BTreeMap<usize, Span>,
    /// By [`addr`]: the groups and rows whose own words nothing inside says.
    words: BTreeMap<usize, Words>,
    /// By [`addr`]: the buttons that are only drawn ([`is_ornament`]).
    ornaments: BTreeSet<usize>,
}

impl<'a> Summaries<'a> {
    fn build(root: &'a UiNode, layout: &Layout<'_>) -> Self {
        let mut s = Summaries {
            texts: Vec::new(),
            images: Vec::new(),
            interactive: Vec::new(),
            states: Vec::new(),
            spans: BTreeMap::new(),
            words: BTreeMap::new(),
            ornaments: BTreeSet::new(),
        };
        // What stands inside named groups so far: the words listed from there ([`say`]).
        let mut said: Vec<u64> = Vec::new();
        // Rows, lists with rows in them, controls.
        let (mut rows, mut lists, mut controls) = (0usize, 0usize, 0usize);
        // (node, depth, where it is, span start, is exit marker)
        let mut stack: Vec<(&'a UiNode, usize, Above, Span, bool)> =
            vec![(root, 0, Above::default(), Span::default(), false)];
        while let Some((node, depth, above, start, exit)) = stack.pop() {
            if exit {
                let k = kind(node);
                if is_content_role(&node.role) && rows > start.r0 {
                    lists += 1;
                }
                if k == Kind::Control && controls == start.c0 && !above.text {
                    let texts = s.texts.get(start.t0..).unwrap_or_default().iter();
                    let inside = texts.chain(s.images.get(start.g0..).unwrap_or_default());
                    if is_ornament(node, inside.map(|(_, words)| words.as_str())) {
                        // Neither a control nor a word of the row or the group it is in.
                        s.ornaments.insert(addr(node));
                        s.texts.truncate(start.t0);
                        s.images.truncate(start.g0);
                        controls -= 1;
                        if !above.interactive {
                            s.interactive.pop();
                        }
                    }
                }
                let listed = !above.interactive && !above.text;
                if listed && is_named_group(node) && layout.shown_frame(node.frame).is_some() {
                    let below = said.get(start.w0..).unwrap_or_default();
                    let alone = controls == start.c0 && rows == start.r0;
                    if let Some(words) = own_words(node, below, alone) {
                        s.words.insert(addr(node), words);
                        if above.named {
                            say(&mut said, node.label.as_deref().unwrap_or_default());
                        }
                        // A row around it reads it with its texts.
                        if k == Kind::Container {
                            s.texts
                                .extend(non_empty(&node.label).map(|l| (node.frame, l)));
                        }
                    }
                }
                if matches!(k, Kind::Control | Kind::Input | Kind::Mergeable)
                    || is_picker_box(&node.role)
                {
                    s.spans.insert(
                        addr(node),
                        Span {
                            t1: s.texts.len(),
                            g1: s.images.len(),
                            i1: s.interactive.len(),
                            s1: s.states.len(),
                            r1: rows,
                            l1: lists,
                            ..start
                        },
                    );
                }
                continue;
            }
            if is_pruned(node) || depth > MAX_DEPTH || layout.is_excluded(node) {
                continue;
            }
            if layout.is_quiet(node) {
                // Its text is not hashed: never read. Its children may be ordinary content
                // (ninth review: a node reaching outside the keyboard's or the prediction
                // bar's frame).
                for c in node.children.iter().rev() {
                    stack.push((c, depth + 1, above, Span::default(), false));
                }
                continue;
            }
            if !is_live(node) {
                continue;
            }
            // What stands inside a text is read with it, and is no control of the row's.
            let k = kind(node);
            let text = k == Kind::Text;
            let inter = is_interactive_kind(node);
            controls += usize::from(inter);
            rows += usize::from(k == Kind::Mergeable);
            if !above.text {
                let words = if text {
                    text_words(node, depth, layout)
                } else {
                    non_empty(&node.label).or_else(|| shown_value(node))
                };
                // The words that are listed from inside a named group, for that group.
                if above.named && !above.interactive && layout.shown_frame(node.frame).is_some() {
                    if text || inter || matches!(k, Kind::Image | Kind::Leaf) {
                        words.iter().for_each(|w| say(&mut said, w));
                    }
                    if inter {
                        let more = [non_empty(&node.placeholder), shown_value(node)];
                        more.iter().flatten().for_each(|w| say(&mut said, w));
                    }
                }
                let at = |w| (node.frame, w);
                match node.role {
                    Role::StaticText => s.texts.extend(words.map(at)),
                    Role::Image => s.images.extend(words.map(at)),
                    // One element that iOS combined from a row's content (OBS-8). Only one
                    // that is drawn: the digest leaves out the order of those that are not.
                    _ if k == Kind::Leaf
                        && indicator(node).is_none()
                        && layout.on_screen(node.frame).is_some() =>
                    {
                        s.texts.extend(non_empty(&node.label).map(at));
                    }
                    _ => {}
                }
            }
            if inter && !above.interactive && !above.text {
                s.interactive.push(node);
            }
            if matches!(k, Kind::Container | Kind::Leaf)
                && node.label.is_some()
                && shown_value(node).is_some()
                && layout.shown_frame(node.frame).is_some()
            {
                s.states.push(node);
            }
            let start = Span {
                t0: s.texts.len(),
                g0: s.images.len(),
                i0: s.interactive.len(),
                s0: s.states.len(),
                r0: rows,
                l0: lists,
                c0: controls,
                w0: said.len(),
                ..Span::default()
            };
            stack.push((node, depth, above, start, true));
            let above = Above {
                interactive: above.interactive || inter,
                text: above.text || text,
                named: above.named || is_named_group(node),
            };
            for c in node.children.iter().rev() {
                stack.push((c, depth + 1, above, Span::default(), false));
            }
        }
        s
    }

    fn span(&self, node: &UiNode) -> Span {
        self.spans.get(&addr(node)).copied().unwrap_or_default()
    }

    /// Count of top-level interactive descendants and the first one.
    fn interactive_in(&self, sp: Span) -> (usize, Option<&'a UiNode>) {
        let count = sp.i1.saturating_sub(sp.i0);
        (
            count,
            self.interactive.get(sp.i0).copied().filter(|_| count > 0),
        )
    }

    /// The value of the first node in the span that says `label` (case aside).
    fn state_of(&self, sp: Span, label: &str) -> Option<String> {
        let label = label.to_lowercase();
        let states = self.states.get(sp.s0..sp.s1).unwrap_or_default();
        states
            .iter()
            .find(|n| clean_opt(&n.label).to_lowercase() == label)
            .and_then(|n| shown_value(n))
    }

    /// Whether the label of a control in the span holds `text` ([`plain`]).
    fn control_says(&self, sp: Span, text: &str) -> bool {
        let text = plain(text);
        let controls = self.interactive.get(sp.i0..sp.i1).unwrap_or_default();
        controls
            .iter()
            .any(|c| plain(&clean_opt(&c.label)).contains(&text))
    }

    /// The words that name the control `c` on the screen: its label, a field's placeholder,
    /// or else what is written or drawn in it. Empty: nothing does.
    fn name_of(&self, c: &UiNode) -> String {
        let inside = || Some(self.merged_text(self.span(c)));
        let own = non_empty(&c.label);
        let name = if c.role.is_text_input() {
            own.or_else(|| non_empty(&c.placeholder))
        } else {
            own.or_else(inside)
        };
        name.unwrap_or_default()
    }

    /// Whether a control in the row `node`, whose span is `sp`, is that row seen from within:
    /// it says the same `words`, or lies over nearly all of it, so that a tap on the row is one
    /// on the control. Settings' rows are a `Cell "Region, United States"` around a button with
    /// these words.
    fn is_a_control(&self, node: &UiNode, sp: Span, words: &str, layout: &Layout<'_>) -> bool {
        let words = plain(words);
        let controls = self.interactive.get(sp.i0..sp.i1).unwrap_or_default();
        let shown = |c: &&&UiNode| layout.shown_frame(c.frame).is_some();
        controls.iter().filter(shown).any(|c| {
            let part = c.frame.intersection(&node.frame);
            let covers = |f: Rect| f.area() >= REFINE_MIN_COVER * node.frame.area();
            part.is_some_and(covers) || plain(&self.name_of(c)) == words
        })
    }

    /// The labelled texts and images of the span (frames and words), in document order.
    fn labelled(&self, sp: Span) -> impl Iterator<Item = &(Rect, String)> {
        self.texts
            .get(sp.t0..sp.t1)
            .unwrap_or_default()
            .iter()
            .chain(self.images.get(sp.g0..sp.g1).unwrap_or_default())
    }

    /// Texts in the span in reading order, joined; falls back to labelled images. At most
    /// [`MAX_MERGED_PARTS`] parts, then a trailing `…` marks that more text exists.
    fn merged_text(&self, sp: Span) -> String {
        let texts = self.texts.get(sp.t0..sp.t1).unwrap_or_default();
        let parts = if texts.is_empty() {
            self.images.get(sp.g0..sp.g1).unwrap_or_default()
        } else {
            texts
        };
        let frames: Vec<Rect> = parts.iter().map(|(f, _)| *f).collect();
        let mut ordered: Vec<&str> = Vec::new();
        for i in reading_order(&frames) {
            if let Some((_, t)) = parts.get(i) {
                if ordered.last() != Some(&t.as_str()) {
                    ordered.push(t);
                }
            }
        }
        let more = ordered.len() > MAX_MERGED_PARTS;
        ordered.truncate(MAX_MERGED_PARTS);
        let mut out = ordered.join(", ");
        if more {
            out.push_str(", …");
        }
        out
    }
}

/// What a control is when tapped: its own geometry and state, or those of the same control
/// one level down when the node is only a wrapper around it (see [`Target::of`]).
struct Target {
    frame: Rect,
    /// The node whose frame that is ([`addr`]).
    place: usize,
    /// When the target was refined to an inner control: the labels and image names of the
    /// wrapper's subtree drawn inside the inner control's frame (ninth review: what the tap
    /// lands on says what it does; an unlabelled trash button inside a labelled wrapper).
    extra: Vec<String>,
    /// Label of the inner control, used when the wrapper has none.
    label: Option<String>,
    value: Option<String>,
    placeholder: Option<String>,
    enabled: bool,
    focused: bool,
    selected: bool,
    /// The nodes the target was refined to ([`addr`]): the same control, seen from within.
    same: Vec<usize>,
}

/// Two labels/values/identifiers describe the same control unless both are set and differ.
fn compatible(a: &Option<String>, b: &Option<String>) -> bool {
    let (a, b) = (clean_opt(a), clean_opt(b));
    a.is_empty() || b.is_empty() || a.to_lowercase() == b.to_lowercase()
}

/// True when `inner` is the same control as `outer` seen from one level down: same role, and
/// nothing about it says it is something else (a different label, value, identifier or
/// placeholder). A card `Button "Product"` around a `Button "Add"` is two controls.
fn same_control(outer: &UiNode, inner: &UiNode) -> bool {
    compatible(&outer.label, &inner.label)
        && compatible(&outer.value, &inner.value)
        && compatible(&outer.identifier, &inner.identifier)
        && compatible(&outer.placeholder, &inner.placeholder)
}

pub(crate) fn contains_rect(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x - NEST_TOLERANCE
        && inner.y >= outer.y - NEST_TOLERANCE
        && inner.max_x() <= outer.max_x() + NEST_TOLERANCE
        && inner.max_y() <= outer.max_y() + NEST_TOLERANCE
}

/// The only nearest same-role descendant of `node` (matches are not searched below), or `None`
/// when there is none or more than one. Pruned subtrees and nodes without area do not count.
/// Costs the size of `node`'s subtree minus the part below the match.
fn single_nested<'a>(node: &'a UiNode, layout: &Layout<'_>) -> Option<&'a UiNode> {
    let mut found: Option<&'a UiNode> = None;
    let mut stack: Vec<(&'a UiNode, usize)> = node.children.iter().rev().map(|c| (c, 1)).collect();
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH || layout.is_excluded(n) {
            continue;
        }
        if n.role == node.role && !n.frame.is_empty() && !layout.is_quiet(n) {
            if found.is_some() {
                return None;
            }
            found = Some(n);
            continue;
        }
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    found
}

/// Least share of a wrapper's area an inner control must cover to be refined to even when
/// the wrapper shows labelled content outside it (ninth review).
const REFINE_MIN_COVER: f64 = 0.8;

impl Target {
    /// `node` as it is, with the state `value` that something in it shows.
    fn itself(node: &UiNode, value: Option<String>) -> Target {
        Target {
            extra: Vec::new(),
            frame: node.frame,
            place: addr(node),
            label: None,
            value,
            placeholder: None,
            enabled: node.enabled,
            focused: node.focused,
            selected: node.selected,
            same: Vec::new(),
        }
    }

    /// The node itself, unless it wraps a single, fully contained control of the same role that
    /// is compatible with it. SwiftUI reports a `Toggle` as `Switch "Show tips" {{20, 168},
    /// {400, 58}}` (the row) around `Switch {{339, 183}, {63, 28}}` (the actual switch), and
    /// only a tap on the inner one toggles. The target then takes the innermost frame; label
    /// and value stay the outer node's (the inner values are used where the outer has none).
    /// The chain is followed while each step stays unambiguous.
    ///
    /// **Ninth review.** A step is taken only when the wrapper shows no labelled content
    /// (static texts, labelled images) outside the inner control's frame, or the inner
    /// control covers at least [`REFINE_MIN_COVER`] of the wrapper's area: a card `Button
    /// "Wool socks"` showing its title and price beside an unlabelled trash button is the
    /// card, not the trash button (the trash button then contests the card's tap point as a
    /// nested control). Review pass 42: the same card without a title or a price in the tree is
    /// known by its label, and the button in it by its identifier (`trash`). When refined, the
    /// labels and image names drawn inside the inner frame are kept in [`Target::extra`] for
    /// the element's label.
    ///
    /// A `Switch` is always refined to its inner `Switch`, whatever the row shows beside it:
    /// a real SwiftUI row carries its own title as a text next to the switch (captured,
    /// `ios26_probes/controls.txt`: `Switch "Probe switch"` 400 pt wide around `StaticText
    /// "Probe switch"` and `Switch {{339, 757.7}, {63, 28}}`), and a tap on the middle of
    /// such a row moves nothing. A switch inside a switch is never a second control.
    fn of(node: &UiNode, layout: &Layout<'_>, sums: &Summaries<'_>) -> Target {
        let mut t = Target::itself(node, None);
        // Roles that are rows or containers of other things keep the wrapper's frame: a Cell
        // nested in a Cell is a sub-row, and the outer one is the row the user sees.
        if !matches!(kind(node), Kind::Control | Kind::Input) {
            return t;
        }
        let mut current = node;
        while let Some(inner) = single_nested(current, layout) {
            if !same_control(node, inner) || !contains_rect(&current.frame, &inner.frame) {
                break;
            }
            // The trash button on the card "Wool socks" (P42B-18): what is known by an
            // identifier alone, in something known by its words alone, is another control.
            if is_pressed(node)
                && non_empty(&node.label).is_some()
                && non_empty(&node.identifier).is_none()
                && non_empty(&inner.label).is_none()
                && non_empty(&inner.identifier).is_some()
            {
                break;
            }
            let covers = current.frame.area() > 0.0
                && inner.frame.area() >= REFINE_MIN_COVER * current.frame.area();
            let content_outside = sums
                .labelled(sums.span(current))
                .any(|(f, _)| !contains_rect(&inner.frame, f));
            if !covers && content_outside && node.role != Role::Switch {
                break;
            }
            t.frame = inner.frame;
            t.place = addr(inner);
            t.label = t.label.or_else(|| non_empty(&inner.label));
            t.value = t.value.or_else(|| shown_value(inner));
            t.placeholder = t.placeholder.or_else(|| non_empty(&inner.placeholder));
            t.enabled &= inner.enabled;
            t.focused |= inner.focused;
            t.selected |= inner.selected;
            t.same.push(addr(inner));
            current = inner;
        }
        if !std::ptr::eq(current, node) {
            let f = t.frame;
            let mut seen: BTreeSet<String> = BTreeSet::new();
            for (r, w) in sums.labelled(sums.span(node)) {
                let c = r.center();
                let inside = c.x >= f.x && c.x <= f.max_x() && c.y >= f.y && c.y <= f.max_y();
                if inside && t.extra.len() < MAX_MERGED_PARTS && seen.insert(w.to_lowercase()) {
                    t.extra.push(w.clone());
                }
            }
        }
        t
    }
}

/// `label` with the words of a refined target's inner control ([`Target::extra`]) that it
/// does not already say appended (`Wool socks, trash`).
fn with_inner_words(label: String, extra: &[String]) -> String {
    let mut out = label;
    for w in extra {
        if !out.to_lowercase().contains(&w.to_lowercase()) {
            if !out.is_empty() {
                out.push_str(", ");
            }
            out.push_str(w);
        }
    }
    out
}

#[derive(Clone)]
struct State {
    depth: usize,
    emit: bool,
    group: usize,
    /// Keep `group` for descendants (inside a cell that holds controls).
    sticky: bool,
    /// Static texts below were folded into an unlabeled control's label.
    skip_text: bool,
    inherit: Option<String>,
    /// Nearest enclosing row/container label, folded into fingerprints.
    context: Arc<str>,
    inside: Inside,
}

/// Whether the walk is inside a listed element ([`Walker::inside`]): its texts and pictures
/// are part of that element's words, and only the controls there are listed.
#[derive(Clone, Copy, PartialEq)]
enum Inside {
    No,
    Element,
    /// Inside a sentence: what takes text there is the sentence (the message of a page's
    /// dialog in Safari is a text around the text view that shows it).
    Text,
}

/// A listed element that holds other nodes, for the controls inside it ([`Walker::inside`]).
struct Holder<'a> {
    node: &'a UiNode,
    /// What the element says and its value in lower case, when it is a control itself: one
    /// inside that says just the same is no second one. `None`: a sentence, a picture or a
    /// row, where the control inside is the one to tap.
    says: Option<(String, Option<String>)>,
    /// The nodes it was refined to ([`Target::same`]).
    same: Vec<usize>,
}

struct Walker<'a> {
    layout: &'a Layout<'a>,
    index: &'a RawIndex,
    sums: Summaries<'a>,
    scope: Option<&'a UiNode>,
    /// What stands behind the sheet in front, and what kind of sheet that is ([`asks`]).
    behind: Option<(HiddenBy, Vec<HiddenText>)>,
    cands: Vec<Cand>,
    ordinals: FingerprintAssigner,
    path: Vec<&'a Role>,
    next_id: usize,
    /// The listed elements the walk is inside of, the innermost last.
    holders: Vec<Holder<'a>>,
    /// The frames of the pickers the walk is inside of ([`is_picker_box`]), the innermost
    /// last: iOS reports the wheels in them taller than what is drawn.
    pickers: Vec<Rect>,
    /// What the listed row says that the walk is inside of ([`Walker::row`], [`say`]).
    row: Option<BTreeSet<u64>>,
}

impl<'a> Walker<'a> {
    fn walk(&mut self, node: &'a UiNode, st: &State) {
        if is_pruned(node) || st.depth > MAX_DEPTH || self.layout.is_excluded(node) {
            return;
        }
        if let Some(offer) = self.layout.offer(node) {
            self.push_offer(node, offer.clone(), st);
            return;
        }
        if self.layout.is_quiet(node) {
            // Keyboard or prediction-bar text: never listed. A child reaching outside the
            // subtree root's frame is ordinary content (ninth review).
            let child = State {
                depth: st.depth + 1,
                ..st.clone()
            };
            for c in &node.children {
                self.walk(c, &child);
            }
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let emit = st.emit || self.scope.is_some_and(|s| ptr::eq(s, node));
        let st = State { emit, ..st.clone() };
        match kind(node) {
            Kind::Skip => {}
            Kind::Input if st.inside == Inside::Text => self.descend(node, id, &st),
            Kind::Control if self.sums.ornaments.contains(&addr(node)) => {}
            Kind::Input | Kind::Control if st.inside != Inside::No => {
                self.control_inside(node, id, &st);
            }
            Kind::Text if st.inside != Inside::No => {
                let inside = Inside::Text;
                self.descend(node, id, &State { inside, ..st });
            }
            _ if st.inside != Inside::No => self.descend(node, id, &st),
            Kind::Container => {
                let words = self.sums.words.get(&addr(node)).copied();
                let wheel = self.wheel_name(node);
                let own = non_empty(&node.label).filter(|_| wheel.is_none());
                let own = own.filter(|l| !self.row_says(l, shown_value(node)));
                if let (Some(_), Some(label)) = (words, own) {
                    // The words of an alert or a list are a text on it, no second alert.
                    let role = match &node.role {
                        Role::Other(_) => node.role.clone(),
                        _ => Role::StaticText,
                    };
                    self.push_as(role, node, label, &st, None);
                }
                if words == Some(Words::Whole) {
                    return;
                }
                let mut inner = st.clone();
                if !matches!(node.role, Role::Application | Role::Window) {
                    if let Some(l) = non_empty(&node.label) {
                        inner.context = Arc::from(l.as_str());
                    }
                }
                if wheel.is_some() {
                    inner.inherit = wheel;
                }
                let picker = is_picker_box(&node.role);
                if picker {
                    self.pickers.push(node.frame);
                }
                self.descend(node, id, &inner);
                if picker {
                    self.pickers.pop();
                }
            }
            Kind::Input => {
                let target = Target::of(node, self.layout, &self.sums);
                let label = non_empty(&node.label)
                    .or_else(|| non_empty(&node.placeholder))
                    .or_else(|| target.label.clone())
                    .or_else(|| target.placeholder.clone())
                    .or_else(|| st.inherit.clone())
                    .or_else(|| non_empty(&node.identifier))
                    .unwrap_or_default();
                self.push_control(node, id, label, &st, target);
            }
            Kind::Control => {
                let target = Target::of(node, self.layout, &self.sums);
                let label = non_empty(&node.label)
                    .or_else(|| target.label.clone())
                    .or_else(|| {
                        Some(self.sums.merged_text(self.sums.span(node))).filter(|t| !t.is_empty())
                    })
                    .or_else(|| st.inherit.clone())
                    .or_else(|| non_empty(&node.identifier))
                    .unwrap_or_default();
                let label = with_inner_words(label, &target.extra);
                // The stand-in the runner puts where a notification banner lies: nameless,
                // disabled, taking no touch. What it covers is marked from the drawn nodes;
                // listed, it would only renumber the screen for the seconds it is there.
                if label.is_empty() && !node.enabled && !node.hittable && node.children.is_empty() {
                    return;
                }
                self.push_control(node, id, label, &st, target);
            }
            Kind::Text => {
                let words = text_words(node, st.depth, self.layout);
                let words = words.filter(|w| !st.skip_text && !self.row_says(w, None));
                if let Some(label) = words {
                    self.push(node, label, &st, None);
                }
                self.inside(node, id, &st, None);
            }
            Kind::Image | Kind::Leaf => {
                let words = non_empty(&node.label);
                if let Some(label) = words.filter(|w| !self.row_says(w, shown_value(node))) {
                    self.push(node, label, &st, None);
                }
                self.inside(node, id, &st, None);
            }
            Kind::Mergeable => self.mergeable(node, id, &st),
        }
    }

    /// The name of the picker `node`, or else its identifier, for its only wheel, when that
    /// has none: two pickers on a form looked the same (review of 2026-12-24, OBS-12).
    fn wheel_name(&self, node: &UiNode) -> Option<String> {
        if !is_picker_box(&node.role) {
            return None;
        }
        let (count, first) = self.sums.interactive_in(self.sums.span(node));
        let wheel = first.filter(|w| count == 1 && w.role == Role::Picker)?;
        if non_empty(&wheel.label).is_some() {
            return None;
        }
        non_empty(&node.label).or_else(|| non_empty(&node.identifier))
    }

    /// Lists the control `node`, and then the controls inside it.
    fn push_control(
        &mut self,
        node: &'a UiNode,
        id: usize,
        label: String,
        st: &State,
        mut target: Target,
    ) {
        let holder = (!node.children.is_empty()).then(|| Holder {
            node,
            says: Some((
                label.to_lowercase(),
                shown_value(node).or_else(|| target.value.clone()),
            )),
            same: std::mem::take(&mut target.same),
        });
        self.push(node, label, st, Some(target));
        self.inside(node, id, st, holder);
    }

    /// Lists the controls inside the listed element `node`: a month's "Next Month", a
    /// stepper's "Increment", the "Buy now" on a card, a link in a sentence. The element's
    /// words are read as a whole, and until the review of 2026-12-24 (OBS-1, OBS-21) nothing
    /// said that there is anything else to tap in it. `holder`: `None` for an element that
    /// is no control.
    fn inside(&mut self, node: &'a UiNode, id: usize, st: &State, holder: Option<Holder<'a>>) {
        if node.children.is_empty() {
            return;
        }
        let holder = holder.unwrap_or(Holder {
            node,
            says: None,
            same: Vec::new(),
        });
        let context = match (&holder.says, non_empty(&node.label)) {
            (_, Some(l)) => Arc::from(l.as_str()),
            (Some((l, _)), None) if !l.is_empty() => Arc::from(l.as_str()),
            _ => st.context.clone(),
        };
        self.holders.push(holder);
        self.descend(
            node,
            id,
            &State {
                inside: if node.role == Role::StaticText {
                    Inside::Text
                } else {
                    Inside::Element
                },
                sticky: false,
                inherit: None,
                context,
                ..st.clone()
            },
        );
        self.holders.pop();
    }

    /// A control inside a listed element ([`Walker::inside`]): listed when it shows words of
    /// its own (a label, a value, a text or a picture in it) and is not the element itself
    /// seen from within. One without any words stays out: a tap on the element avoids it, or
    /// is refused because of it (`jarvis_safety::tap_spot`). An identifier is not enough:
    /// it is on no screen, and iOS gives each app icon a hidden-away `DeleteButton`.
    fn control_inside(&mut self, node: &'a UiNode, id: usize, st: &State) {
        let same = |h: &Holder| h.same.contains(&addr(node));
        if self.holders.last().is_some_and(same) {
            return self.descend(node, id, st);
        }
        let target = Target::of(node, self.layout, &self.sums);
        let value = shown_value(node).or_else(|| target.value.clone());
        let placeholder = || non_empty(&node.placeholder).or_else(|| target.placeholder.clone());
        let label = non_empty(&node.label)
            .or_else(|| placeholder().filter(|_| node.role.is_text_input()))
            .or_else(|| target.label.clone())
            .or_else(|| {
                // Read once for each control on the way down: a bound keeps a hostile tree
                // from having all its texts read once per level.
                let sp = self.sums.span(node);
                let mut left = MAX_SEARCHED_TEXT;
                let short = self.sums.labelled(sp).all(|(_, w)| {
                    let fits = w.len() <= left;
                    left = left.saturating_sub(w.len());
                    fits
                });
                (short && !node.role.is_text_input())
                    .then(|| self.sums.merged_text(sp))
                    .filter(|t| !t.is_empty())
            })
            .unwrap_or_default();
        let label = with_inner_words(label, &target.extra);
        let again = self.holders.last().is_some_and(|h| {
            let says = h.says.as_ref().is_some_and(|(l, v)| {
                *l == label.to_lowercase() && (value.is_none() || value == *v)
            });
            says || (h.says.is_some() && is_title_of(node, h.node))
        });
        if again || (label.is_empty() && value.is_none()) {
            return self.descend(node, id, st);
        }
        self.push_control(node, id, label, st, target);
    }

    fn mergeable(&mut self, node: &'a UiNode, id: usize, st: &State) {
        let sp = self.sums.span(node);
        let (count, first) = self.sums.interactive_in(sp);
        // A row around a list with rows of its own (a shelf of albums) is not one thing to
        // tap: its middle is whichever of them stands there (review of 2026-12-24, OBS-18).
        if count == 0 && !sp.is_shelf() {
            let label = non_empty(&node.label).unwrap_or_else(|| self.sums.merged_text(sp));
            // Its identifier names it only when there is nothing to read in it. Without that
            // either, what it holds is listed (OBS-8: it was not, with all that was in it).
            let rows_inside = sp.r1 > sp.r0;
            let label = if label.is_empty() && !rows_inside {
                non_empty(&node.identifier).unwrap_or_default()
            } else {
                label
            };
            if label.is_empty() {
                self.descend(node, id, st);
            } else {
                // Its state, where only a node in it has that (OBS-9: a row of a search result
                // that switches a setting looked the same before and after the tap).
                let state = self.sums.state_of(sp, &label);
                self.push(node, label, st, Some(Target::itself(node, state)));
                self.inside(node, id, st, None);
            }
            return;
        }
        let own = non_empty(&node.label);
        // Whether the only control in it has no name.
        let unlabeled = count == 1 && first.is_some_and(|c| self.sums.name_of(c).is_empty());
        let rows_inside = sp.is_shelf() || sp.r1 > sp.r0;
        if let Some(words) = own.as_ref().filter(|_| !rows_inside) {
            let names_it = unlabeled && !first.is_some_and(is_pressed);
            if !names_it && !self.sums.is_a_control(node, sp, words, self.layout) {
                return self.row(node, id, words.clone(), sp, st);
            }
        }
        // Any other row holding controls is not itself the target: list the controls, and lend
        // the row's text to a single unlabeled control. Found by fuzzing: a row whose content is
        // one combined element has no text node; its own label is the row's text then, and is
        // listed as text when nothing in the row takes or repeats it.
        let texts = if sp.is_shelf() {
            String::new()
        } else {
            self.sums.merged_text(sp)
        };
        let only_own = texts.is_empty() && own.is_some();
        let merged = if only_own {
            own.clone().unwrap_or_default()
        } else {
            texts
        };
        // A control whose picture has a name (the heart in a list of restaurants) is labelled
        // by that name: lent the row's text, it would only make the text disappear.
        let lend = unlabeled && !merged.is_empty() && !sp.is_shelf();
        if let Some(l) = own.as_ref().filter(|_| !(lend && only_own)) {
            if self.sums.words.contains_key(&addr(node)) && !self.sums.control_says(sp, l) {
                // One of the row's own: it names the row's "Buy again" ([`row_names`]).
                let st = State {
                    group: id,
                    ..st.clone()
                };
                self.push_as(Role::StaticText, node, l.clone(), &st, None);
            }
        }
        let inner = State {
            sticky: !sp.is_shelf(),
            group: id,
            context: if let Some(l) = own {
                Arc::from(l.as_str())
            } else if merged.is_empty() {
                st.context.clone()
            } else {
                Arc::from(merged.as_str())
            },
            skip_text: st.skip_text || lend,
            inherit: if lend {
                Some(merged)
            } else {
                st.inherit.clone()
            },
            ..st.clone()
        };
        self.descend(node, id, &inner);
    }

    /// Lists the row `node`, which says `words` and holds controls (REAL-1): the row, which is
    /// tapped beside them (`jarvis_safety::tap_spot`), then the controls, each under its own
    /// name, and what is written there that the row does not say.
    ///
    /// Each row of Contacts holds a button as soon as its photo has loaded. Until then the row
    /// was listed, from then on only its parts were: the button "Contact photo for Tove
    /// Lindqvist" and the text "Tove Lindqvist". The model looked for the row and scrolled.
    fn row(&mut self, node: &'a UiNode, id: usize, words: String, sp: Span, st: &State) {
        let state = self.sums.state_of(sp, &words);
        let mut said = Vec::new();
        for w in [Some(&words), shown_value(node).as_ref(), state.as_ref()] {
            w.iter().for_each(|w| say(&mut said, w));
        }
        let own = State {
            group: id,
            ..st.clone()
        };
        let inside = State {
            sticky: true,
            context: Arc::from(words.as_str()),
            inherit: None,
            ..own.clone()
        };
        self.push(node, words, &own, Some(Target::itself(node, state)));
        let around = self.row.replace(said.into_iter().collect());
        self.descend(node, id, &inside);
        self.row = around;
    }

    /// Whether the listed row the walk is inside of says `words`, and `value` if there is one,
    /// already: in one piece, or in the parts that iOS joined ([`PART`]).
    fn row_says(&self, words: &str, value: Option<String>) -> bool {
        let Some(row) = &self.row else {
            return false;
        };
        let says = |text: &str| {
            let mut said = Vec::new();
            say(&mut said, text);
            let mut said = said.iter();
            let whole = said.next().is_some_and(|w| row.contains(w));
            whole || (said.len() > 0 && said.all(|p| row.contains(p)))
        };
        says(words) && value.is_none_or(|v| says(&v))
    }

    fn descend(&mut self, node: &'a UiNode, id: usize, st: &State) {
        self.path.push(&node.role);
        let child = State {
            depth: st.depth + 1,
            group: if st.sticky { st.group } else { id },
            ..st.clone()
        };
        for c in &node.children {
            self.walk(c, &child);
        }
        self.path.pop();
    }

    /// Lists one of iOS's own suggestions for a sign-in under the label composed for it: none
    /// of the button's own text is copied (a code's button holds the code).
    fn push_offer(&mut self, node: &UiNode, offer: Suggestion, st: &State) {
        if !st.emit {
            return;
        }
        let label = offer.label();
        let (fingerprint, base) =
            self.ordinals
                .assign(&node.role, &identity_key(None, &label), &self.path);
        self.cands.push(Cand {
            role: node.role.clone(),
            label,
            value: None,
            placeholder: None,
            frame: node.frame,
            place: addr(node),
            enabled: node.enabled,
            focused: false,
            selected: false,
            secure: false,
            fingerprint,
            group: st.group,
            source: self
                .index
                .by_addr
                .get(&addr(node))
                .copied()
                .unwrap_or(u32::MAX),
            row: Arc::clone(&st.context),
            base,
            filled: false,
            offer: Some(offer),
        });
    }

    fn push(&mut self, node: &UiNode, label: String, st: &State, target: Option<Target>) {
        self.push_as(node.role.clone(), node, label, st, target);
    }

    /// Lists `node` as an element of `role` (its own, but for a row's text).
    fn push_as(
        &mut self,
        role: Role,
        node: &UiNode,
        label: String,
        st: &State,
        target: Option<Target>,
    ) {
        if !st.emit {
            if let Some((by, behind)) = &mut self.behind {
                if self.layout.shown_frame(node.frame).is_some() {
                    behind.push(HiddenText {
                        by: *by,
                        role,
                        label,
                        value: shown_value(node),
                    });
                }
            }
            return;
        }
        let mut key = identity_key(node.identifier.as_deref().filter(|s| !s.is_empty()), &label);
        if !st.context.is_empty() {
            key.push_str("\u{1}c:");
            key.push_str(&st.context);
        }
        let (fingerprint, base) = self.ordinals.assign(&role, &key, &self.path);
        let secure = is_secure(node);
        let (mut frame, enabled, focused, selected) = match &target {
            Some(t) => (t.frame, t.enabled, t.focused, t.selected),
            None => (node.frame, node.enabled, node.focused, node.selected),
        };
        if role == Role::Picker {
            // A wheel is as high as its picker. By the frame iOS reports it stood before the
            // label over it, which then read as the next picker's (OBS-11).
            let cut = self.pickers.last().and_then(|p| frame.intersection(p));
            frame = cut.unwrap_or(frame);
        }
        let placeholder = non_empty(&node.placeholder)
            .or_else(|| target.as_ref().and_then(|t| t.placeholder.clone()));
        let value = if secure || role == Role::StaticText {
            None
        } else {
            non_empty(&node.value)
                .or_else(|| target.as_ref().and_then(|t| t.value.clone()))
                .filter(|v| placeholder.as_ref() != Some(v))
        };
        self.cands.push(Cand {
            label,
            value,
            placeholder: placeholder.filter(|_| role.is_text_input()),
            role,
            frame,
            place: target.as_ref().map_or_else(|| addr(node), |t| t.place),
            enabled,
            focused,
            selected,
            secure,
            fingerprint,
            group: st.group,
            source: self
                .index
                .by_addr
                .get(&addr(node))
                .copied()
                .unwrap_or(u32::MAX),
            row: Arc::clone(&st.context),
            base,
            filled: secure && node.filled.is_some(),
            offer: None,
        });
    }
}

/// Longest Return-key label kept, in characters (real ones are one or two words).
const MAX_RETURN_KEY_CHARS: usize = 24;

/// Labels iOS gives the keyboard's Return key (`UIReturnKeyType`, English), lowercased: the
/// second way to find the key (a tree whose key carries no type identifier).
const RETURN_KEY_LABELS: &[&str] = &[
    "return",
    "go",
    "google",
    "join",
    "next",
    "route",
    "search",
    "send",
    "yahoo",
    "done",
    "emergency call",
    "continue",
];

/// Audit of real trees (C1): the identifiers iOS gives the Return key — the
/// `UIReturnKeyType` case names, compared whole and case-insensitively — and the type word
/// each stands for (`ScreenCues::return_key_type`). Probe round 3 (run 139, p4b: all twelve
/// `UIReturnKeyType`s captured on iOS 26.5) gave the real identifiers, which are **not** all
/// the type names: `Return`, `Go`, `Google` (label "search"), `Join:` and `Next:` (with a
/// trailing colon), `Route`, `Search`, `Send`, `Yahoo` (label "search"), `Done` and
/// `Emergency call` (with a space; label "Emergency\nCall"); `.continue`'s key has **no**
/// identifier (label "continue"), so it has no entry: its Return is of unknown effect
/// (`ScreenCues::return_key_unknown`). Every entry is evidenced by that capture.
const RETURN_KEY_TYPES: &[(&str, &str)] = &[
    ("return", "return"),
    ("go", "go"),
    ("google", "google"),
    ("join:", "join"),
    ("next:", "next"),
    ("route", "route"),
    ("search", "search"),
    ("send", "send"),
    ("yahoo", "yahoo"),
    ("done", "done"),
    ("emergency call", "emergency call"),
];

/// The Return-key type an identifier names ([`RETURN_KEY_TYPES`]), if any.
fn return_key_type_of(identifier: &str) -> Option<&'static str> {
    let id = identifier.trim().to_ascii_lowercase();
    RETURN_KEY_TYPES
        .iter()
        .find(|(name, _)| *name == id)
        .map(|(_, word)| *word)
}

/// The keyboard's Return key as compaction reads it: its label (bounded) and its type by
/// identifier.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ReturnKey {
    /// The key's label, whitespace collapsed, at most [`MAX_RETURN_KEY_CHARS`] characters.
    pub label: Option<String>,
    /// The type its identifier names ([`RETURN_KEY_TYPES`]).
    pub kind: Option<&'static str>,
}

/// Whether iOS gives this identifier to a Return key.
pub(crate) fn names_return_key(identifier: &str) -> bool {
    return_key_type_of(identifier).is_some()
}

/// `keyboard`'s Return key: the key or button **inside the `Keyboard` subtree** whose
/// identifier names a Return-key type (audit C1: what UIKit reports, whatever the system
/// language), else the one whose whole label is a known Return-key label (no type then).
/// Hidden and area-less keys are ignored; whitespace is collapsed and the label bounded.
/// Keys stay out of the element list either way: this is a fact about the screen, not a
/// control. A button with such an identifier outside the keyboard is never read here.
pub(crate) fn return_key(keyboard: &UiNode) -> Option<ReturnKey> {
    let mut by_label = None;
    let mut stack: Vec<(&UiNode, usize)> = vec![(keyboard, 0)];
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH {
            continue;
        }
        if matches!(n.role, Role::Key | Role::Button) && !n.frame.is_empty() {
            let label = clean_opt(&n.label);
            let label: Option<String> =
                (!label.is_empty()).then(|| label.chars().take(MAX_RETURN_KEY_CHARS).collect());
            if let Some(kind) = return_key_type_of(&clean_opt(&n.identifier)) {
                return Some(ReturnKey {
                    label,
                    kind: Some(kind),
                });
            }
            let known = label
                .as_deref()
                .is_some_and(|l| RETURN_KEY_LABELS.contains(&l.to_lowercase().as_str()));
            if by_label.is_none() && known {
                by_label = Some(ReturnKey { label, kind: None });
            }
        }
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    by_label.or_else(|| corner_key(keyboard))
}

/// Probe round 3 (run 139, F3): the key at the keyboard's bottom-right — where the Return
/// key sat in all twelve `UIReturnKeyType` captures and under German (`Button "Öffnen"
/// id=Go {{329.3, 830}, {108.3, 56}}` in `Keyboard {{0, 655}, {440, 243}}`): the labelled key
/// or button of the `Keyboard` subtree whose frame reaches furthest right and down, when its
/// centre lies in the keyboard's bottom-right quarter. Used only to **find** the key whose
/// label the question quotes (no type: [`ReturnKey::kind`] stays `None`, so its Return is of
/// unknown effect and asks); never to exempt anything.
fn corner_key(keyboard: &UiNode) -> Option<ReturnKey> {
    let area = keyboard.frame;
    if area.is_empty() {
        return None;
    }
    let mid = area.center();
    let mut best: Option<(f64, String)> = None;
    let mut stack: Vec<(&UiNode, usize)> = vec![(keyboard, 0)];
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH {
            continue;
        }
        stack.extend(n.children.iter().map(|c| (c, depth + 1)));
        if !matches!(n.role, Role::Key | Role::Button) || n.frame.is_empty() {
            continue;
        }
        let c = n.frame.center();
        let label = clean_opt(&n.label);
        if label.is_empty() || c.x <= mid.x || c.y <= mid.y {
            continue;
        }
        let reach = n.frame.max_x() + n.frame.max_y();
        if best.as_ref().is_none_or(|(r, _)| reach > *r) {
            best = Some((reach, label.chars().take(MAX_RETURN_KEY_CHARS).collect()));
        }
    }
    best.map(|(_, label)| ReturnKey {
        label: Some(label),
        kind: None,
    })
}

pub(crate) fn round(f: &Rect) -> [i64; 4] {
    // Float to int saturates; frames are small screen coordinates.
    [f.x, f.y, f.width, f.height].map(|v| v.round() as i64)
}

/// A `Toolbar` that is no bar by its own frame, while the walk is inside it: where what it
/// holds is drawn (iOS 27's floating bars, [`jarvis_safety::floating_bar`]). One inside
/// another is not followed, so a tree of nested ones costs one pass.
struct FloatingBar {
    /// The end of its subtree.
    end: u32,
    /// Its place in the list of bars.
    at: usize,
    toolbar: Rect,
    content: Option<Rect>,
}

impl FloatingBar {
    /// Takes in a drawn node inside it: everything but the bare containers taller than a bar.
    fn hold(&mut self, node: &UiNode, frame: Option<Rect>, tallest: f64) {
        let Some(f) = frame else {
            return;
        };
        let shows = || {
            takes_taps(&node.role)
                || non_empty(&node.label).is_some()
                || shown_value(node).is_some()
        };
        if f.height > tallest && !shows() {
            return;
        }
        let c = self.content.unwrap_or(f);
        let (x, y) = (c.x.min(f.x), c.y.min(f.y));
        let (right, bottom) = (c.max_x().max(f.max_x()), c.max_y().max(f.max_y()));
        self.content = Some(Rect::new(x, y, right - x, bottom - y));
    }
}

/// A compact screen plus where its elements come from in the raw tree. Kept out of the
/// FFI: the agent holds it beside the screen.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactView {
    /// The compact screen ([`compact`]).
    pub screen: CompactScreen,
    /// For each element of `screen` (by position), the index of the raw node it was listed
    /// from, in the digest's node order (depth-first pre-order over the nodes that are not
    /// excluded; see `screen_digest`). An approval pins its target's raw node by it.
    pub sources: Vec<u32>,
    /// For each raw node (by that index), its parent's index (`u32::MAX` for the root).
    pub parents: Vec<u32>,
    /// For each raw node, one past the index of its last descendant: node `j` is inside
    /// node `i`'s subtree when `i < j < ends[i]`.
    pub ends: Vec<u32>,
    /// Every shown `NavigationBar`/`TabBar`/`Toolbar` (eighth review) raw node with its
    /// shown frame, in node order, that has no web-view, scroll-view, table or collection
    /// ancestor (seventh review: WebKit reports an ARIA `tablist` as a tab bar); none while
    /// an alert or sheet is up
    /// (only its subtree is listed then). Which of them take precedence over the content
    /// under them is `jarvis_safety::tap_spot`'s call.
    pub bars: Vec<BarNode>,
    /// Every drawn raw node (no pruned ancestor, within the depth cap, inside the alert
    /// while one is up) with any part of its frame on screen, in node order, with that
    /// on-screen part: what a touch at a point could land on, whatever its role
    /// (`jarvis_safety::tap_spot`'s candidate covers). The `Keyboard` subtree and the input
    /// assistant's are flagged `keyboard`; a node whose text is not hashed carries no label.
    pub nodes: Vec<RawNode>,
    /// Every text input whose text the digest hashes (not excluded, not inside the
    /// keyboard or the input assistant), listed or not, shown or not, in node order (eighth
    /// review): a submit's summary names the fields of its form that are not listed (a
    /// compose view's `To:` scrolled out of view). Secure fields carry no value. While an
    /// alert or sheet is up, only those inside it.
    pub inputs: Vec<RawInput>,
    /// For each of `inputs` that shows a text (no secure field, no placeholder), that text
    /// character for character. For the session's own reading back of what it typed; never
    /// shown to the model or the owner.
    pub texts: Vec<InputText>,
    /// Where the content of everything that scrolls stands: a hash of the scroll indicators'
    /// values and of where what reaches off the screen begins. A text taller than the screen
    /// lists the same element in the same place wherever it is scrolled to; this is another
    /// one then.
    pub position: u64,
    /// The keys of the keyboard on screen that type a character when they are touched. Empty
    /// without a keyboard, and when there is more than one: which one types is not known then.
    pub keys: Vec<TypingKey>,
    /// Thirteenth review: one mark per text input that holds text (not inside the keyboard
    /// or the input assistant; behind an alert or sheet too), in node order: a hash of its
    /// value, or for a secure field a hash of its length only (the secret is never kept).
    /// The session compares the marks of consecutive observations of an app, as multisets,
    /// to see text **enter** a field without `TypeText` (paste, AutoFill, dictation, a
    /// keyboard suggestion, drag and drop), whatever the field's label does meanwhile. None
    /// for a browser's own address bar that nobody edits.
    pub input_marks: Vec<u64>,
    /// Seventeenth review (Rule T): every `WebView` raw node that starts a document (by its
    /// index, ascending), shown or not: a web view that is a structural wrapper of the web
    /// view it is nested in — the same frame, and that web view holds no content of its own
    /// beside it (eighteenth review) — is the same document (WebKit wraps a page in two or
    /// three web views of one frame: Safari's real tree) and is left out. A web view nested in
    /// another, or one beside listed native content in an app whose chrome shows no host,
    /// is a place of its own (`jarvis_safety::ScreenPlaces`); the place of an action is
    /// decided by whether its target's raw node lies inside one (`parents`/`ends`).
    pub webviews: Vec<u32>,
    /// For each element of `screen` (by position), the text of the row or labelled container
    /// around it, as its fingerprint holds it (empty: none). Learned routines read it to tell
    /// whose button a button is.
    pub rows: Vec<Arc<str>>,
    /// The listed elements (by index, ascending) that share role, name, row and place in the
    /// tree with another control, listed or not: only their order tells their fingerprints
    /// apart, so on another order the same fingerprint is another control.
    pub twins: Vec<u32>,
    /// The raw node of the alert or sheet in front, while one is up (only its subtree is
    /// listed then).
    pub front: Option<u32>,
    /// iOS's own suggestions for a sign-in that are listed (`ScreenCues::offers`), by element
    /// index, with the account and the site they name.
    pub suggestions: Vec<(u32, Suggestion)>,
}

/// What a text input holds, character for character. `Element::value` and `RawInput::value`
/// have their whitespace collapsed, which hides a space at the end, a blank line or a line
/// added by Return: too little to delete text by its length, or to type on where it stopped.
#[derive(Clone, PartialEq, Eq)]
pub struct InputText {
    /// The raw node (by its index in the digest's node order, as [`CompactView::sources`]).
    pub node: u32,
    /// Its value as the runner read it.
    pub text: String,
}

/// Never the text: it is the owner's.
impl std::fmt::Debug for InputText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InputText")
            .field("node", &self.node)
            .field("chars", &self.text.chars().count())
            .finish()
    }
}

/// The mark of a text input's content in [`CompactView::input_marks`] (`None`: empty).
fn input_mark(node: &UiNode) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    // A secure field's value stays in the runner; what it tells is that the field is filled,
    // and that its length changed.
    if let Some(mark) = node.filled.filter(|_| is_secure(node)) {
        let mut h = std::hash::DefaultHasher::new();
        (2u8, mark).hash(&mut h);
        return Some(h.finish());
    }
    let value = node
        .value
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())?;
    if node.placeholder.as_deref().map(str::trim) == Some(value) {
        return None;
    }
    // A fixed-key hasher: the marks of two observations are comparable.
    let mut h = std::hash::DefaultHasher::new();
    if is_secure(node) {
        (0u8, value.chars().count()).hash(&mut h);
    } else {
        (1u8, value.split_whitespace().collect::<Vec<_>>()).hash(&mut h);
    }
    Some(h.finish())
}

/// Whether a control of `role` shows its label itself: a button, not a switch or a field,
/// whose title is a text beside it.
fn shows_its_words(role: &Role) -> bool {
    matches!(role, Role::Button | Role::Link | Role::Tab | Role::Cell) || role.is_menu_item()
}

/// At most this many controls with the same words in one group are compared with a text (a
/// hostile page may have thousands of each); a text beyond is listed.
const MAX_SAME_WORDS: usize = 16;

/// Which elements of a group say certain words, for the texts there that say them too.
#[derive(Default)]
struct Said {
    /// One whose title is a text beside it.
    beside: bool,
    /// The frames of those that show their words themselves.
    within: Vec<Rect>,
}

impl Said {
    /// Whether the text at `f` only repeats one of them.
    fn repeats(&self, f: &Rect) -> bool {
        self.beside || self.within.iter().any(|w| w.contains(f.center()))
    }
}

/// Flattens a screen to its indexed, ordered, deduplicated actionable/informative elements.
///
/// * Excluded subtrees (SpringBoard's status bar; see
///   `crate::layout`) are never listed.
/// * Invisible, zero-area, off-screen (or mostly off-screen) and keyboard-covered nodes are
///   dropped; partly visible ones keep the visible part of their frame. A hidden node with a
///   real frame takes its subtree with it, a zero-size one (flagged hidden by the runner) does
///   not: its children are judged on their own (see the module docs).
/// * A control wrapping a single compatible control of the same role (a SwiftUI `Toggle` row)
///   is listed with the wrapper's label and value and the inner control's frame.
/// * While an Alert/Sheet is up only its subtree is listed.
/// * iOS's own suggestion for a saved password, a passkey or a one-time code, in the bar above
///   the keyboard, is listed as a button under a label composed here (`cues.offers`).
/// * Keyboard keys are never listed; `keyboard_visible` is set instead, and the Return
///   key's label goes to `cues.return_key` (it says whether Return sends, searches or goes)
///   and the type its identifier names to `cues.return_key_type` (audit C1: the identifier
///   is the `UIReturnKeyType` name in every language).
/// * Cells (and hittable `Other` rows) take their label from child static texts, and those
///   texts are not listed again. A row holding controls is listed before them when it has a
///   label and none of them is the row itself; without a label only its texts and its controls
///   are.
/// * Secure fields never carry a value, only that they are filled (`cues.filled`); a value
///   equal to the placeholder is dropped.
pub fn compact(screen: &Screen) -> CompactScreen {
    compact_view(screen).screen
}

/// [`compact`], plus each element's raw node and the raw tree's shape ([`CompactView`]).
pub fn compact_view(screen: &Screen) -> CompactView {
    view_of(screen, Layout::of(screen), true)
}

/// [`compact_view`] of a tree whose structure what is on the screen can forge (runner text):
/// nothing in it counts as iOS's own suggestion for a sign-in, the bar above the keyboard
/// stays unread as a whole, no button is said to lead back (`ScreenCues::back`), and no field
/// is a browser's address bar.
pub fn compact_view_unverified(screen: &Screen) -> CompactView {
    let mut view = view_of(screen, Layout::without_offers(screen), false);
    view.screen.cues.back = None;
    view
}

/// Whether the sheet `front` only asks something: it holds texts, pictures and buttons, and
/// nothing to choose, fill in or scroll through. (iOS reports a confirmation, SwiftUI's and
/// UIKit's, as such a sheet; a share sheet, a list to pick from or a date picker is one too, with
/// rows and wheels.)
fn asks(front: &UiNode) -> bool {
    let mut open = vec![front];
    let mut button = false;
    while let Some(n) = open.pop() {
        match &n.role {
            Role::Button => button = true,
            Role::Sheet | Role::StaticText | Role::Image | Role::ScrollView => {}
            Role::Other(name) if name == "Other" => {}
            _ => return false,
        }
        open.extend(&n.children);
    }
    button
}

/// Adds the raw subtree from node `i` to before node `end` to `ranges` (ascending), unless it
/// lies in the last one: they stay disjoint.
fn add_subtree(ranges: &mut Vec<(u32, u32)>, i: u32, end: u32) {
    if !ranges.last().is_some_and(|&(_, e)| i < e) {
        ranges.push((i, end));
    }
}

/// `verified`: no page can have written the structure of the tree.
fn view_of(screen: &Screen, layout: Layout<'_>, verified: bool) -> CompactView {
    let index = RawIndex::build(&layout, &screen.root);
    let alert = layout.alert;
    let mut walker = Walker {
        layout: &layout,
        index: &index,
        sums: Summaries::build(&screen.root, &layout),
        scope: alert,
        behind: alert.filter(|a| a.role == Role::Sheet).map(|a| {
            let by = match asks(a) {
                true => HiddenBy::Question,
                false => HiddenBy::Sheet,
            };
            (by, Vec::new())
        }),
        cands: Vec::new(),
        ordinals: FingerprintAssigner::default(),
        path: Vec::new(),
        next_id: 0,
        holders: Vec::new(),
        pickers: Vec::new(),
        row: None,
    };
    let start = State {
        depth: 0,
        emit: alert.is_none(),
        group: 0,
        sticky: false,
        skip_text: false,
        inherit: None,
        context: Arc::from(""),
        inside: Inside::No,
    };
    walker.walk(&screen.root, &start);
    // Every reached node's fingerprint, listed or not (an input scrolled out of view keeps
    // the fingerprint it had while listed).
    let prints: BTreeMap<u32, u64> = walker
        .cands
        .iter()
        .map(|c| (c.source, c.fingerprint))
        .collect();

    let mut bars = Vec::new();
    let mut floating: Vec<FloatingBar> = Vec::new();
    let tallest = tallest_bottom_bar(screen.size.height);
    let mut nodes = Vec::new();
    let mut inputs = Vec::new();
    let mut texts = Vec::new();
    let mut input_marks = Vec::new();
    let mut webviews = Vec::new();
    // The navigation bar walked last (its raw subtree range), and the back buttons in one.
    let mut navigation_bar: Option<(u32, u32)> = None;
    let mut back: BTreeSet<u32> = BTreeSet::new();
    // Probe run 134: the raw subtree ranges of the remote containers (`remote_container`),
    // disjoint once nested ones are folded into their outer one. The same for the bars.
    let mut remote: Vec<(u32, u32)> = Vec::new();
    let mut in_bars: Vec<(u32, u32)> = Vec::new();
    let mut yields = Yields::new(&index, screen);
    let mut position = Fnv64::new();
    // The pickers the walk is in: one past the last node of each, and its frame.
    let mut pickers: Vec<(u32, Rect)> = Vec::new();
    // One past the last node of the web view the walk is in; what is outside of every one is
    // the app's own.
    let browser = verified && jarvis_safety::is_browser(&screen.app_bundle_id);
    let mut page_until = 0;
    // One past the last node of the scroll indicator the walk is in: what the digest leaves
    // out of it (the bar iOS moves about) is in no list here either.
    let mut bar_until = 0;
    // The same of the bars with the identifier of the one above the keyboard, and where iOS's
    // key symbol for a saved password is (`ScreenCues::maybe_offers`).
    let mut assistants: Vec<(u32, u32)> = Vec::new();
    let mut password_keys: Vec<u32> = Vec::new();
    layout.walk(&screen.root, |node, v| {
        let Some(&i) = index.by_addr.get(&addr(node)) else {
            return;
        };
        yields.enter(i, node, v.in_content);
        while pickers.last().is_some_and(|(end, _)| i >= *end) {
            pickers.pop();
        }
        if is_picker_box(&node.role) {
            pickers.push((index.end(i), node.frame));
        }
        let moving = i < bar_until;
        if v.quiet == Quiet::No && holds_only_its_bar(node) {
            bar_until = index.end(i);
        }
        if jarvis_safety::remote_container(node) {
            add_subtree(&mut remote, i, index.end(i));
        }
        if is_input_assistant(node) {
            add_subtree(&mut assistants, i, index.end(i));
        }
        if jarvis_safety::signin::password_key(node) {
            password_keys.push(i);
        }
        // Probe run 134: what a remote container holds is drawn by another process at
        // positions the tree does not give in screen coordinates: it is never a drawn
        // node a point could land on (it neither covers nor is covered).
        let unplaced = remote.last().is_some_and(|&(a, e)| i > a && i < e);
        if node.role == Role::WebView {
            webviews.push((i, node.frame));
            page_until = page_until.max(index.end(i));
        }
        let input = v.quiet == Quiet::No && node.role.is_text_input();
        let address_bar = input && browser && i >= page_until && jarvis_safety::address_like(node);
        // Only where iOS puts it: a page's own content can carry any identifier.
        if !v.in_content && node.role == Role::NavigationBar {
            let end = usize::try_from(i)
                .ok()
                .and_then(|k| index.ends.get(k))
                .copied()
                .unwrap_or(i);
            navigation_bar = Some((i, end));
        }
        if !v.in_content
            && node.role == Role::Button
            && node.identifier.as_deref() == Some("BackButton")
            && navigation_bar.is_some_and(|(a, e)| i > a && i < e)
        {
            back.insert(i);
        }
        // Thirteenth review: what every text input holds, behind an alert too (an alert
        // coming and going does not make text appear). The address bar at rest only says which
        // page is open: nobody entered that.
        if input && !(address_bar && !jarvis_safety::address_edited(node)) {
            input_marks.extend(input_mark(node));
        }
        if v.live && v.quiet == Quiet::No {
            if indicator(node).is_some() {
                position.field(node.value.as_deref().unwrap_or_default());
            } else if v.in_content && layout.on_screen(node.frame) != Some(node.frame) {
                let [x, y, ..] = round(&node.frame);
                position.write(&x.to_le_bytes());
                position.write(&y.to_le_bytes());
            }
        }
        // While an alert or sheet is up the fields behind it are not what its buttons send.
        if input && v.in_scope {
            let placeholder = non_empty(&node.placeholder);
            let value = shown_value(node).filter(|v| placeholder.as_ref() != Some(v));
            if let (Some(_), Some(text)) = (&value, &node.value) {
                texts.push(InputText {
                    node: i,
                    text: text.clone(),
                });
            }
            inputs.push(RawInput {
                node: i,
                role: node.role.clone(),
                label: non_empty(&node.label),
                identifier: non_empty(&node.identifier),
                value,
                placeholder,
                secure: is_secure(node),
                on_screen: v.live && layout.on_screen(node.frame).is_some(),
                fingerprint: prints.get(&i).copied(),
                filled: node.filled.filter(|_| is_secure(node)),
                frame: node.frame,
                address_bar,
            });
        }
        if v.live && !unplaced && !moving {
            // Audit C4: the first shown keyboard is drawn over its whole area (the input
            // host, the row under its keys), so a point there is on the keyboard.
            let drawn = if layout.is_keyboard(node) {
                layout.keyboard_area.and_then(|a| layout.on_screen(a))
            } else if let Some((_, p)) = pickers.last().filter(|_| node.role == Role::Picker) {
                // A wheel takes no touches above and below its picker, where iOS says it is.
                let f = layout.on_screen(node.frame);
                f.map(|f| f.intersection(p).unwrap_or(f))
            } else {
                layout
                    .on_screen(node.frame)
                    .and_then(|f| v.quiet_clip.map_or(Some(f), |c| f.intersection(&c)))
            };
            // A row scrolled out of its list takes no touch beside the list (OBS-17). It stays
            // here without height: the gate reads what it is and what it says.
            let drawn = drawn.map(|f| match v.quiet {
                Quiet::No => layout.in_view(addr(node), f),
                _ => f,
            });
            if let Some(frame) = drawn {
                let label = if v.quiet == Quiet::No {
                    non_empty(&node.label)
                } else {
                    None
                };
                // Text the node shows (never read inside the keyboard or the assistant, whose
                // nodes count as the keyboard instead).
                let text = v.quiet == Quiet::No
                    && (non_empty(&node.label).is_some() || shown_value(node).is_some());
                nodes.push(RawNode {
                    node: i,
                    role: node.role.clone(),
                    frame,
                    label,
                    text,
                    keyboard: v.quiet != Quiet::No,
                    banner: jarvis_safety::notification_banner(node),
                    grid_cell: jarvis_safety::grid_cell(node),
                    yields_to: if v.quiet == Quiet::No {
                        yields.drawn(i, node)
                    } else {
                        None
                    },
                    page_end: if v.quiet == Quiet::No {
                        yields.page(i, node, &frame)
                    } else {
                        None
                    },
                    symbol: jarvis_safety::identifier_symbol_risk(node),
                    in_cell: usize::try_from(i)
                        .ok()
                        .and_then(|k| index.in_cell.get(k))
                        .copied()
                        .unwrap_or(false),
                    // Run 161: a list's or a row's whole frame, when it reaches off screen
                    // (a row whose swipe actions show is shifted out of its list).
                    whole: (matches!(node.role, Role::Cell | Role::Table | Role::CollectionView)
                        && node.frame != frame)
                        .then_some(node.frame),
                });
            }
        }
        if let Some(f) = floating.last_mut().filter(|f| i < f.end) {
            if v.live {
                f.hold(node, layout.on_screen(node.frame), tallest);
            }
        }
        // A bar inside a web, scroll, table or collection view is page content (WebKit
        // reports an ARIA `tablist` as a tab bar): never listed as a bar.
        if alert.is_some()
            || !v.shown
            || v.in_content
            || !matches!(
                node.role,
                Role::NavigationBar | Role::TabBar | Role::Toolbar
            )
        {
            return;
        }
        if let Some(frame) = layout.shown_frame(node.frame) {
            if !in_bars.last().is_some_and(|&(_, e)| i < e) {
                in_bars.push((i, index.end(i)));
            }
            let bar = BarNode {
                node: i,
                role: node.role.clone(),
                frame,
                page: None,
            };
            let outer = floating.last().is_none_or(|f| i >= f.end);
            if node.role == Role::Toolbar && outer && system_bar(&bar, screen.size).is_none() {
                floating.push(FloatingBar {
                    end: usize::try_from(i)
                        .ok()
                        .and_then(|k| index.ends.get(k))
                        .copied()
                        .unwrap_or(i),
                    at: bars.len(),
                    toolbar: frame,
                    content: None,
                });
            }
            bars.push(bar);
        }
    });
    for f in floating {
        let strip = f
            .content
            .and_then(|c| floating_bar(f.toolbar, c, screen.size));
        if let (Some(strip), Some(bar)) = (strip, bars.get_mut(f.at)) {
            bar.frame = strip;
        }
    }

    yields.under_bars(&mut nodes, &mut bars);

    let bounds = screen.bounds();
    // Review pass 28 (M1): every shown keyboard's Return key is read; the cue is the
    // emergency-call key if any keyboard has one, else a send key, else the first found;
    // several keyboards, or typed keys that disagree, make Return of unknown effect.
    let keys: Vec<ReturnKey> = layout
        .keyboards
        .iter()
        .filter_map(|k| return_key(k))
        .collect();
    let pick = |kind: &str| keys.iter().find(|k| k.kind == Some(kind)).cloned();
    let return_key = pick("emergency call")
        .or_else(|| pick("send"))
        .or_else(|| keys.first().cloned())
        .unwrap_or_default();
    let several_keyboards = layout.keyboards.len() > 1
        || layout.odd_keyboards
        || keys
            .iter()
            .filter_map(|k| k.kind)
            .any(|k| Some(k) != return_key.kind);
    let typing = match layout.keyboards.as_slice() {
        [one] if !layout.odd_keyboards => typing_keys(one),
        _ => Vec::new(),
    };
    let ordinals = walker.ordinals;
    // A suggestion lies in the keyboard's area, where nothing else is listed: it is shown
    // where it is on screen.
    let shown = |c: &Cand| match c.offer {
        Some(_) => layout.on_screen(c.frame),
        None => layout.shown_frame(c.frame),
    };
    // On the screen, but behind a sheet or under the keyboard: not listed, and told to the gate
    // (`ScreenCues::hidden`).
    let mut hidden = walker.behind.map(|(_, texts)| texts).unwrap_or_default();
    let mut kept: Vec<(Cand, Rect)> = Vec::with_capacity(walker.cands.len());
    for c in walker.cands {
        match shown(&c) {
            Some(f) => kept.push((c, f)),
            None if layout.under_keyboard(c.frame) => hidden.push(HiddenText {
                by: HiddenBy::Keyboard,
                role: c.role,
                label: c.label,
                value: c.value,
            }),
            None => {}
        }
    }

    // Texts that repeat the label of something else in the same group are redundant: the
    // title beside a switch or a field. What shows its own words has its title inside; the
    // same words elsewhere say something else: the display over a calculator's keys, the
    // choice above the languages to choose from (OBS-5).
    let mut said: BTreeMap<(usize, String), Said> = BTreeMap::new();
    for (c, f) in kept.iter().filter(|(c, _)| c.role != Role::StaticText) {
        let s = said.entry((c.group, c.label.to_lowercase())).or_default();
        if !shows_its_words(&c.role) {
            s.beside = true;
        } else if s.within.len() < MAX_SAME_WORDS {
            s.within.push(*f);
        }
    }
    let mut seen: BTreeSet<(String, String, String, [i64; 4])> = BTreeSet::new();
    kept.retain(|(c, f)| {
        if c.role == Role::StaticText {
            let again = said.get(&(c.group, c.label.to_lowercase()));
            if again.is_some_and(|s| s.repeats(f)) {
                return false;
            }
        }
        seen.insert((
            c.role.as_str().to_owned(),
            c.label.clone(),
            c.value.clone().unwrap_or_default(),
            round(f),
        ))
    });

    let frames: Vec<Rect> = kept.iter().map(|(_, f)| *f).collect();
    let mut slots: Vec<Option<(Cand, Rect)>> = kept.into_iter().map(Some).collect();
    let mut elements = Vec::with_capacity(slots.len());
    let mut sources = Vec::with_capacity(slots.len());
    let mut rows = Vec::with_capacity(slots.len());
    let mut twins = Vec::new();
    let (mut out_of_view, mut cut) = (Vec::new(), Vec::new());
    let mut groups = Vec::with_capacity(slots.len());
    let mut suggestions = Vec::new();
    let mut filled = Vec::new();
    for i in reading_order(&frames) {
        if let Some((c, frame)) = slots.get_mut(i).and_then(Option::take) {
            let index = u32::try_from(elements.len() + 1).unwrap_or(u32::MAX);
            sources.push(c.source);
            rows.push(c.row);
            if ordinals.is_twin(c.base) {
                twins.push(index);
            }
            groups.push((!within(&in_bars, c.source)).then_some(c.group));
            // Of a row at the edge of its list the part that shows is tapped (OBS-7). Nothing
            // cuts a suggestion: the views in the keyboard's bar say nothing of what shows.
            let seen = match c.offer {
                Some(_) => Some(frame),
                None => layout.seen(c.place, frame),
            };
            match seen {
                None => out_of_view.push(CoveredControl {
                    index,
                    by: CoverKind::OutOfView,
                }),
                Some(part) if part != frame => cut.push(CutElement {
                    index,
                    from: frame.y.floor() as i32,
                    to: frame.max_y().ceil() as i32,
                }),
                Some(_) => {}
            }
            if let Some(s) = c.offer {
                suggestions.push((index, s));
            }
            if c.filled {
                filled.push(index);
            }
            elements.push(Element {
                index,
                role: c.role,
                label: c.label,
                value: c.value,
                placeholder: c.placeholder,
                frame: seen.unwrap_or(frame),
                enabled: c.enabled,
                focused: c.focused,
                selected: c.selected,
                secure: c.secure,
                fingerprint: c.fingerprint,
            });
        }
    }

    let mut screen_out = CompactScreen {
        app_bundle_id: screen.app_bundle_id.clone(),
        app_name: screen.app_name.clone(),
        size: screen.size,
        keyboard_visible: screen.keyboard_visible || layout.keyboard.is_some(),
        elements,
        cues: ScreenCues {
            return_key: return_key.label,
            return_key_type: return_key.kind.map(str::to_owned),
            // Probe round 3 (F3): a keyboard is up whose Return key's type no identifier
            // gives: what Return does is unknown (fail closed).
            return_key_unknown: (layout.keyboard.is_some() && return_key.kind.is_none())
                || several_keyboards,
            offers: suggestions
                .iter()
                .map(|(index, s)| Offer {
                    index: *index,
                    kind: s.kind,
                })
                .collect(),
            filled,
            ..cues(alert.unwrap_or(&screen.root), bounds, &layout)
        },
    };
    // Probe run 134: the listed elements whose raw node lies inside a remote container have
    // no known position on screen (ascending index: `elements` is in index order).
    // Review pass 30 (M1): a node deeper than the walks read: the screen is incomplete.
    // Review pass 31 (L1): or an intake cut the tree there and said so (`Screen::tree_cut`).
    screen_out.cues.truncated = index.truncated || screen.tree_cut;
    screen_out.cues.unplaced = screen_out
        .elements
        .iter()
        .zip(&sources)
        .filter(|(_, s)| within(&remote, **s))
        .map(|(e, _)| e.index)
        .collect();
    screen_out.cues.back = screen_out
        .elements
        .iter()
        .zip(&sources)
        .find(|(e, s)| back.contains(*s) && !e.label.trim().eq_ignore_ascii_case("back"))
        .map(|(e, _)| e.index);
    screen_out.cues.named_by = row_names(&screen_out.elements, &groups);
    screen_out.cues.narrow =
        crate::gaps::narrow_texts(&screen.root, &screen_out.elements, &mut hidden);
    screen_out.cues.hidden = hidden;
    screen_out.cues.cut = cut;
    if !(assistants.is_empty() && password_keys.is_empty()) {
        // A key inside the element's own subtree, the element itself included.
        let has_key = |s: u32| {
            let next = password_keys.get(password_keys.partition_point(|k| *k < s));
            next.is_some_and(|k| *k == s || *k < index.end(s))
        };
        screen_out.cues.maybe_offers = screen_out
            .elements
            .iter()
            .zip(&sources)
            .filter(|(e, s)| {
                screen_out.cues.offer_of(e.index).is_none()
                    && (assistants.iter().any(|(a, _)| a == *s)
                        || within(&assistants, **s)
                        || has_key(**s))
            })
            .map(|(e, _)| e.index)
            .collect();
    }
    // Which listed elements a tap would be refused for: what is out of view, and then the
    // controls that something covers (the tap path's own decision).
    screen_out.cues.covered = out_of_view;
    let covered = crate::cover::covered_controls(
        &screen_out,
        &crate::cover::Shape {
            sources: &sources,
            parents: &index.parents,
            ends: &index.ends,
            bars: &bars,
            nodes: &nodes,
        },
    );
    screen_out.cues.covered.extend(covered);
    screen_out.cues.covered.sort_by_key(|c| c.index);
    // Eighteenth review (E4): per raw node, whether it is content of its own (a label, a
    // shown value or a control; a web view is not), for the structural-wrapper test. Only
    // a screen with two web views or more needs it (one more walk, O(nodes)).
    let mut content = Vec::new();
    if webviews.len() >= 2 {
        content = vec![false; index.parents.len()];
        layout.walk(&screen.root, |node, _| {
            let Some(&i) = index.by_addr.get(&addr(node)) else {
                return;
            };
            if node.role == Role::WebView {
                return;
            }
            if let Some(c) = usize::try_from(i).ok().and_then(|k| content.get_mut(k)) {
                *c = is_own_content(node);
            }
        });
    }
    let webviews = documents(webviews, &index.ends, &content);
    CompactView {
        screen: screen_out,
        sources,
        parents: index.parents,
        ends: index.ends,
        bars,
        nodes,
        inputs,
        texts,
        position: position.finish(),
        keys: typing,
        input_marks,
        webviews,
        rows,
        twins,
        front: alert.and_then(|a| index.by_addr.get(&addr(a)).copied()),
        suggestions,
    }
}

/// How many places in the list the element that names a control's row may stand from it.
const ROW_NAME_REACH: usize = 4;
/// How far apart (points) their centres may be: less than a row's usual height (44), because the
/// rows of a flat list share one container, and so do a back button and the large title under it.
const ROW_NAME_DISTANCE: f64 = 40.0;

/// Whether raw node `s` lies inside one of `ranges` (disjoint, ascending: a node and the end of
/// its subtree).
fn within(ranges: &[(u32, u32)], s: u32) -> bool {
    let k = ranges.partition_point(|&(a, _)| a < s);
    k > 0 && ranges.get(k - 1).is_some_and(|&(a, e)| s > a && s < e)
}

/// Controls that read the same as another listed one, each with the element that names its row:
/// of its cell-mates or siblings (`groups`, by position; `None` in a bar, which has no rows),
/// the nearest text, link or picture whose words are on the screen once. In a list of reminders
/// every row starts with "Mark as completed", and a model that read the button above and the one
/// below a title took the wrong one.
fn row_names(elements: &[Element], groups: &[Option<usize>]) -> Vec<NamedBy> {
    let mut times: HashMap<(&Role, &str), u32> = HashMap::new();
    for e in elements {
        *times.entry((&e.role, e.label.as_str())).or_insert(0) += 1;
    }
    let once = |e: &Element| times.get(&(&e.role, e.label.as_str())) == Some(&1);
    let name = |e: &Element| {
        let words = matches!(
            e.role,
            Role::StaticText | Role::Link | Role::Image | Role::Cell
        );
        (words || e.role.is_text_input()) && !e.label.is_empty() && once(e)
    };
    let named = elements.iter().zip(groups).enumerate();
    named
        .filter(|(_, (e, _))| {
            let pressed = e.role.is_interactive() && !e.role.is_text_input() && e.enabled;
            pressed && e.role != Role::Cell && !e.label.is_empty() && !once(e)
        })
        .filter(|(_, (_, group))| group.is_some())
        .filter_map(|(at, (e, group))| {
            let y = e.frame.center().y;
            let near = elements
                .iter()
                .zip(groups)
                .skip(at.saturating_sub(ROW_NAME_REACH));
            near.take(at.min(ROW_NAME_REACH) + 1 + ROW_NAME_REACH)
                .filter(|(o, g)| *g == group && name(o))
                .map(|(o, _)| ((o.frame.center().y - y).abs(), o.index))
                .filter(|(away, _)| *away <= ROW_NAME_DISTANCE)
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
                .map(|(_, by)| NamedBy { index: e.index, by })
        })
        .collect()
}

/// Whether a raw node (not a web view) is content of its own for the structural-wrapper
/// test: a label, a shown value or a control role. A scroll view's indicator (WebKit puts two
/// beside the innermost of Safari's wrappers) is the view's chrome, not content.
fn is_own_content(node: &UiNode) -> bool {
    let words = non_empty(&node.label).is_some() || shown_value(node).is_some();
    (words || node.role.is_interactive()) && indicator(node).is_none()
}

/// The web views that start a document (seventeenth review, [`CompactView::webviews`]):
/// `all` sorted by index, minus each one that is a **structural wrapper** of the innermost
/// document web view holding it (eighteenth review, E4): its frame is that web view's frame
/// (within a point) **and** that web view holds no content of its own beside it — no node
/// with a label, a shown value or a control role (`content`, per raw index) in its subtree
/// outside this one's. A same-frame web view beside the page's own content (a full-viewport
/// cross-origin interstitial) is a document of its own. O(web views) after one O(nodes)
/// prefix count.
fn documents(mut all: Vec<(u32, Rect)>, ends: &[u32], content: &[bool]) -> Vec<u32> {
    all.sort_unstable_by_key(|(i, _)| *i);
    if all.len() < 2 {
        return all.into_iter().map(|(i, _)| i).collect();
    }
    let end = |w: u32| {
        usize::try_from(w)
            .ok()
            .and_then(|k| ends.get(k))
            .copied()
            .unwrap_or(0)
    };
    // prefix[k]: content nodes with raw index below k.
    let mut prefix = Vec::with_capacity(content.len() + 1);
    let mut n = 0usize;
    prefix.push(0usize);
    for &c in content {
        n += usize::from(c);
        prefix.push(n);
    }
    let count = |from: u32, to: u32| {
        let at = |k: u32| {
            usize::try_from(k)
                .ok()
                .and_then(|k| prefix.get(k.min(content.len())))
                .copied()
                .unwrap_or(n)
        };
        at(to).saturating_sub(at(from))
    };
    // The parent holds no content outside the child's subtree (the parent's own node
    // excluded), or the child holds none at all (an empty same-frame web view has nothing
    // to tell apart: Safari's innermost wrapper beside the scroll indicators).
    let wrapper = |parent: u32, child: u32| {
        let inside = count(child, end(child));
        inside == 0 || count(parent.saturating_add(1), end(parent)) == inside
    };
    let same = |a: &Rect, b: &Rect| {
        (a.x - b.x).abs() <= 1.0
            && (a.y - b.y).abs() <= 1.0
            && (a.width - b.width).abs() <= 1.0
            && (a.height - b.height).abs() <= 1.0
    };
    let mut open: Vec<(u32, Rect)> = Vec::new();
    let mut out = Vec::new();
    for (i, f) in all {
        while open.last().is_some_and(|&(o, _)| i >= end(o)) {
            open.pop();
        }
        if open
            .last()
            .is_some_and(|&(o, ref of)| same(of, &f) && wrapper(o, i))
        {
            continue;
        }
        open.push((i, f));
        out.push(i);
    }
    out
}

/// `(current, count)` of a page indicator whose value reads `Page N of M` (M >= 2).
fn page_indicator(node: &UiNode) -> Option<(u32, u32)> {
    let value = clean_opt(&node.value).to_lowercase();
    let rest = value.strip_prefix("page ")?;
    let (cur, count) = rest.split_once(" of ")?;
    let cur = cur.trim().parse::<u32>().ok()?;
    let count = count.trim().parse::<u32>().ok()?;
    (count >= 2 && (1..=count).contains(&cur)).then_some((cur, count))
}

/// What the tree says about content that is not listed, from the subtree in front (the
/// alert while one is up).
///
/// Only explicit signals count, never guesses from geometry: UIKit and SwiftUI lists keep
/// just the rows near the viewport in the tree, so "nothing below the screen" proves
/// nothing. iOS reports every scrollable view's indicator (see `crate::indicator`) with the
/// number of pages in its label and the position as value (`0%` at the top, `100%` at the
/// bottom). With two or more pages, a position below 100% means more below and one above 0%
/// means more above. A single page, a missing or unreadable position, or a bar that is
/// hidden or off screen says nothing. The page indicator is any node whose value reads
/// `Page N of M` (SpringBoard's page control and its search pill carry it), in English:
/// a phone in another language gets no such cue.
fn cues(root: &UiNode, bounds: Rect, layout: &Layout<'_>) -> ScreenCues {
    let mut out = ScreenCues::default();
    let mut stack: Vec<(&UiNode, usize)> = vec![(root, 0)];
    while let Some((n, depth)) = stack.pop() {
        if is_pruned(n) || depth > MAX_DEPTH || layout.is_excluded(n) {
            continue;
        }
        if layout.is_quiet(n) {
            stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
            continue;
        }
        let on_screen = !n.frame.is_empty() && (bounds.is_empty() || n.frame.intersects(&bounds));
        if on_screen {
            if let Some(i) = indicator(n).filter(|i| i.vertical) {
                if let (Some(2..), Some(percent)) = (i.pages, i.percent) {
                    out.more_below |= percent < 100;
                    out.more_above |= percent > 0;
                }
            }
            if out.page.is_none() && !is_secure(n) {
                out.page = page_indicator(n);
            }
        }
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    out
}
