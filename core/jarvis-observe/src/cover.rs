//! Which listed controls a tap would be refused for because something covers them.
//!
//! (What its scroll view does not show is marked before: `compact` knows it.)
//!
//! The decision is `jarvis_safety::tap_spot`'s (the one every tap, long press, `type` and
//! `clear` is planned with): a control is covered exactly when `tap_spot` finds no free spot
//! for it (`Err`), with the default preference and the screen as the session holds it (the
//! typed tree: its bars count). Nothing here approximates it: `jarvis_safety::cover_near` is
//! the same search, and this module only makes it cheap enough to ask for every control once
//! per observation.
//!
//! **Cost.** The search reads every drawn node once for its first candidate point, so a call
//! per control would be quadratic (the "sweep" of the architecture notes). The result does
//! not depend on a drawn node whose frame does not reach the target's frame (every candidate
//! point is inside it, and a node contests only a point it contains), so each call is given
//! the drawn nodes that reach the control's frame, found through an index over the screen
//! ([`Index`]), in node order.
//!
//! An app or a page chooses the frames, so no choice of cells is good for all of them. What
//! a control's neighbours cost to find is bounded by the number of nodes, and it is counted
//! as work like the comparisons themselves.

use std::cell::OnceCell;

use jarvis_proto::{BarNode, CompactScreen, CoveredControl, RawNode, Rect};
use jarvis_safety::{cover_near, inside_its_views, takes_taps, ScreenTree};

/// Grid columns and rows over the screen.
const COLS: usize = 16;
const ROWS: usize = 32;
/// Places of one grid row: its cells, and one for the nodes that are wide.
const ROW_PLACES: usize = COLS + 1;
/// A node reaching more columns than this is wide: kept once per row it reaches, not once
/// per cell. A list is full-width rows; by cell, each would be read once per column.
const NARROW_COLS: usize = COLS / 2;
/// A node with more places than this is not indexed but offered to every query.
const MAX_PLACES: usize = 16;
/// Candidate points a refused control is tried at (the default point and the 5 x 5 grid).
const TAP_CANDIDATES: usize = 26;
/// Most node comparisons one screen's cover pass may spend (some tens of milliseconds in a
/// release build; real screens use a few percent of it, a page of 20,000 clear rows about
/// 10 %).
const WORK_BUDGET: usize = 1_000_000;
/// Reading one entry of the index (two frames compared) costs about this part of a
/// comparison (the rule of what contests a point, for one node and one point).
const READS_PER_COMPARISON: usize = 16;
/// Looking through the ancestors of a node costs about this many comparisons. The rule does it
/// for every node over a control in a system bar (for a page and for modal containers), and
/// once for a control that floats over a page.
const ANCESTOR_COMPARISONS: usize = 8;

/// Inclusive grid columns and rows a frame reaches.
type Span = ((usize, usize), (usize, usize));

/// A drawn node that can contest a point at all: it is a control, part of the keyboard or
/// shows text (`jarvis_safety`'s `hit` module docs: nothing else ever contests).
struct Entry {
    /// Its position among the drawn nodes.
    at: u32,
    /// Its raw node.
    node: u32,
    frame: Rect,
    control: bool,
    keyboard: bool,
    /// [`RawNode::page_end`], `u32::MAX` without one.
    page_end: u32,
}

/// The entries by the part of the screen they reach, compressed (`starts[p]..starts[p + 1]`
/// of `items` are the entries at place `p`).
struct Index {
    w: f64,
    h: f64,
    /// In node order.
    entries: Vec<Entry>,
    starts: Vec<u32>,
    items: Vec<u32>,
    /// Entries with too many places.
    big: Vec<u32>,
}

/// The places a frame reaching `span` is kept at (`None`: too many).
fn places(span: Span) -> Option<impl Iterator<Item = usize>> {
    let ((c0, c1), (r0, r1)) = span;
    let (from, to) = if c1 - c0 + 1 > NARROW_COLS {
        (COLS, COLS)
    } else {
        (c0, c1)
    };
    ((to - from + 1) * (r1 - r0 + 1) <= MAX_PLACES)
        .then(|| (r0..=r1).flat_map(move |r| (from..=to).map(move |c| r * ROW_PLACES + c)))
}

/// The answer to one query, and what the queries share.
#[derive(Default)]
struct Neighbours {
    /// The query an entry was last read for: one kept at several places is taken once.
    seen: Vec<u32>,
    query: u32,
    /// The entries whose frame reaches the one asked about, ascending.
    found: Vec<u32>,
}

impl Index {
    fn build(nodes: &[RawNode], w: f64, h: f64) -> Index {
        let entries: Vec<Entry> = nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| {
                let control = takes_taps(&n.role);
                (control || n.keyboard || n.text).then(|| Entry {
                    at: u32::try_from(i).unwrap_or(u32::MAX),
                    node: n.node,
                    frame: n.frame,
                    control,
                    keyboard: n.keyboard,
                    page_end: n.page_end.unwrap_or(u32::MAX),
                })
            })
            .collect();
        let mut x = Index {
            w,
            h,
            entries: Vec::new(),
            starts: vec![0; ROW_PLACES * ROWS + 1],
            items: Vec::new(),
            big: Vec::new(),
        };
        // Pass 1 counts per place, pass 2 fills.
        for (i, e) in (0u32..).zip(&entries) {
            let Some(places) = places(x.span(e.frame)) else {
                x.big.push(i);
                continue;
            };
            for p in places {
                if let Some(n) = x.starts.get_mut(p + 1) {
                    *n += 1;
                }
            }
        }
        let mut total = 0u32;
        for n in &mut x.starts {
            total += *n;
            *n = total;
        }
        x.items = vec![0; total as usize];
        let mut fill = x.starts.clone();
        for (i, e) in (0u32..).zip(&entries) {
            for p in places(x.span(e.frame)).into_iter().flatten() {
                if let Some(k) = fill.get_mut(p) {
                    if let Some(slot) = x.items.get_mut(*k as usize) {
                        *slot = i;
                    }
                    *k += 1;
                }
            }
        }
        x.entries = entries;
        x
    }

    /// Cell columns and rows (inclusive, clamped) a frame reaches.
    fn span(&self, f: Rect) -> Span {
        let cell = |v: f64, size: f64, n: usize| -> usize {
            let top = (n - 1) as f64;
            // Float to int saturates; NaN is 0.
            ((v / size * n as f64).floor().clamp(0.0, top)) as usize
        };
        (
            (
                cell(f.x, self.w, COLS),
                cell(f.max_x(), self.w, COLS).max(cell(f.x, self.w, COLS)),
            ),
            (
                cell(f.y, self.h, ROWS),
                cell(f.max_y(), self.h, ROWS).max(cell(f.y, self.h, ROWS)),
            ),
        )
    }

    /// The items at the places `from` to `to`.
    fn items(&self, from: usize, to: usize) -> &[u32] {
        let start = |p: usize| self.starts.get(p).copied().unwrap_or(0) as usize;
        self.items.get(start(from)..start(to + 1)).unwrap_or(&[])
    }

    /// Fills `out.found` with the entries that reach `f` and returns how many were read:
    /// never more than there are.
    fn near(&self, f: Rect, out: &mut Neighbours) -> usize {
        out.found.clear();
        let ((c0, c1), (r0, r1)) = self.span(f);
        let parts = || {
            (r0..=r1).flat_map(move |r| {
                let row = r * ROW_PLACES;
                [
                    self.items(row + c0, row + c1),
                    self.items(row + COLS, row + COLS),
                ]
            })
        };
        let reads = self.big.len() + parts().map(<[u32]>::len).sum::<usize>();
        let sized = self.w > 0.0 && self.h > 0.0;
        if reads >= self.entries.len() || !sized {
            // As cheap without the index (and right without a screen size to divide by).
            let all = (0u32..).zip(&self.entries);
            let hits = all.filter(|(_, e)| reaches(&e.frame, &f));
            out.found.extend(hits.map(|(i, _)| i));
            return self.entries.len();
        }
        out.query += 1;
        out.seen.resize(self.entries.len(), 0);
        for i in self.big.iter().chain(parts().flatten()).copied() {
            let at = i as usize;
            let (Some(seen), Some(e)) = (out.seen.get_mut(at), self.entries.get(at)) else {
                continue;
            };
            if *seen != out.query && reaches(&e.frame, &f) {
                out.found.push(i);
            }
            *seen = out.query;
        }
        out.found.sort_unstable();
        reads
    }
}

fn reaches(a: &Rect, f: &Rect) -> bool {
    !(a.x >= f.max_x() || a.max_x() <= f.x || a.y >= f.max_y() || a.max_y() <= f.y)
}

/// The raw tree's shape of a compact screen (the parts of `CompactView` a tap is planned
/// with).
pub(crate) struct Shape<'a> {
    pub sources: &'a [u32],
    pub parents: &'a [u32],
    pub ends: &'a [u32],
    pub bars: &'a [BarNode],
    pub nodes: &'a [RawNode],
}

/// The listed controls ([`takes_taps`]) of `screen` a tap would be refused for, by
/// ascending index, with what covers each; those its cues mark already are left out.
pub(crate) fn covered_controls(screen: &CompactScreen, shape: &Shape<'_>) -> Vec<CoveredControl> {
    let tree = ScreenTree {
        sources: shape.sources,
        parents: shape.parents,
        ends: shape.ends,
        bars: shape.bars,
        nodes: shape.nodes,
        inputs: &[],
    };
    let index = Index::build(shape.nodes, screen.size.width, screen.size.height);
    let bars = subtrees(shape);
    let mut out = Vec::new();
    let mut work = 0usize;
    let mut near = Neighbours::default();
    let mut rivals: Vec<u32> = Vec::new();
    for (pos, e) in screen.elements.iter().enumerate() {
        // Probe run 134: an element with no known position is refused as such, never as
        // covered (one marker, `cues.unplaced`).
        if !takes_taps(&e.role) || screen.cues.is_unplaced(e.index) {
            continue;
        }
        if screen.cues.cover_of(e.index).is_some() {
            continue;
        }
        if work >= WORK_BUDGET {
            // A pathological screen (thousands of controls stacked on each other): the
            // rest are left unmarked, which only means the model may try the tap once.
            break;
        }
        let own = shape.sources.get(pos).copied();
        work += index.near(e.frame, &mut near) / READS_PER_COMPARISON;
        let held = OnceCell::new();
        let floats = || *held.get_or_init(|| inside_its_views(e, &tree));
        rivals.clear();
        rivals.extend(
            near.found
                .iter()
                .filter_map(|i| index.entries.get(*i as usize))
                .filter(|n| own.is_none_or(|own| may_contest(n, own, floats, shape)))
                .map(|n| n.at),
        );
        let held = held.into_inner();
        work += held.map_or(0, |_| ANCESTOR_COMPARISONS);
        let by = cover_near(e, screen, &tree, &rivals, held);
        // Every point is held against the bars first.
        let seen = rivals.len() + shape.bars.len() + 1;
        let each = if own.is_some_and(|own| in_any(&bars, own)) {
            ANCESTOR_COMPARISONS
        } else {
            1
        };
        // A refusal tried every candidate point.
        let points = if by.is_some() { TAP_CANDIDATES } else { 1 };
        work += seen * each * points;
        out.extend(by.map(|by| CoveredControl { index: e.index, by }));
    }
    out.sort_by_key(|c| c.index);
    out.dedup_by_key(|c| c.index);
    out
}

/// Whether `n` can contest a point of the control listed from raw node `own` at all
/// (`jarvis_safety`'s `hit`, rule v3): not the control's own node nor an ancestor of it,
/// inside it only a control, content that is no control only when it is drawn later, and
/// nothing of a page listed before the control when that `floats` over it. Most of a crowded
/// page is none of these, and a deeply nested one would hand every control its whole chain of
/// wrappers.
fn may_contest(n: &Entry, own: u32, floats: impl Fn() -> bool, shape: &Shape<'_>) -> bool {
    let holds = n.node <= own && own < end_of(shape, n.node);
    let under = n.page_end <= own && floats();
    !holds && !under && (n.control || n.keyboard || n.node >= end_of(shape, own))
}

/// The bars' subtrees as ascending ranges of raw nodes, a bar inside another one left out.
fn subtrees(shape: &Shape<'_>) -> Vec<(u32, u32)> {
    let mut all: Vec<(u32, u32)> = shape
        .bars
        .iter()
        .map(|b| (b.node, end_of(shape, b.node)))
        .collect();
    all.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (from, end) in all {
        // Subtrees are nested or apart: one that starts before the last one's end is in it.
        if out.last().is_none_or(|(_, e)| from >= *e) {
            out.push((from, end));
        }
    }
    out
}

/// Whether raw node `n` is in one of `ranges` ([`subtrees`]).
fn in_any(ranges: &[(u32, u32)], n: u32) -> bool {
    let after = ranges.partition_point(|(from, _)| *from <= n);
    let last = after.checked_sub(1).and_then(|i| ranges.get(i));
    last.is_some_and(|(_, end)| n < *end)
}

fn end_of(shape: &Shape<'_>, node: u32) -> u32 {
    usize::try_from(node)
        .ok()
        .and_then(|i| shape.ends.get(i))
        .copied()
        .unwrap_or(0)
}
