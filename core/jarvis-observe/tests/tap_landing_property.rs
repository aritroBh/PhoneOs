#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Ninth review, property test 1: where a tap lands.
//!
//! Random screens — a page scroller with rows (labelled, unlabelled and icon-only
//! controls, cards with nested controls, SwiftUI-style toggle rows, text, fields, disabled
//! and hidden ones, rows off screen and partly clipped), navigation bars at the top and tab
//! bars or toolbars at the bottom (before or after the page in the tree, full width or not),
//! overlays in the same window and in later windows (menus, popovers, banners, action
//! sheets, with labelled content and controls), and the keyboard with its prediction bar
//! (sometimes with a control drawn outside the bar). For every listed control T, when the
//! rule ([`jarvis_safety::tap_spot`]) returns a point p, an oracle written here, from the
//! raw tree and without the rule's helpers, checks that:
//!
//! * p lies inside T's listed frame and on the screen, and between the top and the bottom of
//!   every scroll view around T; what lies above or below those edges covers nothing, and a
//!   target refused as out of view shows less than 24 points of itself (OBS-7, OBS-17);
//! * no other node that takes taps and is not T or T's ancestor contains p (T's own refined
//!   inner control — the same role, holding T's frame — excepted), and no labelled content
//!   drawn after T does, and nothing of the keyboard does;
//! * no system bar contains p unless T is inside it, and p is not within 32 points above
//!   one that floats (iOS 27) when T is page content that scrolls under it;
//! * the first exception: when T is inside a system bar B containing p, the page under B:
//!   what scrolls in it (a page-sized scrollable ancestor; no modal ancestor; not in a later
//!   window than B), and what is as large as the page and no control (the name an app draws
//!   behind its page, REAL-2). A scroller or such a view after B counts only when it is the
//!   generated page's: the oracle knows that one by an identifier the rule does not read;
//! * the second one (OBS-6): what scrolls in a page that ends before T in the tree (a
//!   scrollable ancestor at least half the screen high, not in a web view; no modal
//!   ancestor): T floats over it.
//!
//! Review pass 42 (P42B-1, P42B-16): a row without a label that shows something covers what
//! comes before it in the tree. T is any listed element now. iOS gives a text, a picture or a
//! group that is no part of a row no touches: under a point for one lies no row at all, and of
//! the second exception only a text field, which a tap merely focuses. The same where T sticks
//! out of a view that holds it, for which there is no second exception.
//!
//! Tenth review: the generator adds overlays taller than 320 pt, nested scrollers (rows
//! holding a carousel or an inner list, some page-sized), landscape and iPad-sized screens,
//! bar children reaching outside their bar, and a same-window overlay holding a page-sized
//! scroller without a modal role (until REAL-2 the rule took it for the page: 4,407 nodes
//! on 1,883 of 50,000 screens were let through as a documented gap; now none is). REAL-2 adds
//! a view around the page with something as large behind it, and views over the whole app: a
//! cover with a bar and a page of its own, and one that dims it. The additions of the tenth
//! review found one defect, now fixed: a target in one system bar was tapped at a point
//! inside another system bar
//! overlapping it (a landscape screen whose keyboard cut a full-screen toolbar down to a
//! top bar's shape).
//!
//! And the converse sanity check: on screens where nothing overlaps, every control gets its
//! centre. Seeded (xorshift); a failure names its seed (`TAP_SEED=<seed>` runs it alone);
//! the default is 50,000 screens (about 15 s in a debug build), `TAP_SCREENS=<n>` changes
//! it. `TAP_RULE=V0|Controls|Labelled` runs an older rule measured side by side, to see the
//! oracle catch its defects.

use jarvis_observe::compact_view;
use jarvis_proto::fixtures::{node, screen, text};
use jarvis_proto::{Rect, Role, Screen, UiNode};
use jarvis_safety::{tap_spot, CoveredBy, ScreenTree};

/// Screens checked by default (about 15 s in a debug build); `TAP_SCREENS` overrides.
const DEFAULT_SCREENS: u64 = 50_000;

/// Screen sizes (tenth review): iPhone portrait and landscape, iPad portrait and
/// landscape.
const SIZES: &[(f64, f64)] = &[
    (393.0, 852.0),
    (852.0, 393.0),
    (1024.0, 1366.0),
    (1366.0, 1024.0),
];

thread_local! {
    /// The size of the screen being generated and checked (iPhone portrait by default).
    static SIZE: std::cell::Cell<(f64, f64)> = const { std::cell::Cell::new((393.0, 852.0)) };
}

/// The current screen's width.
fn sw() -> f64 {
    SIZE.with(|s| s.get().0)
}

/// The current screen's height.
fn sh() -> f64 {
    SIZE.with(|s| s.get().1)
}

/// Marks the generator's own page (its scroller, or the view around it and what is behind
/// it), and the page of a cover, for the oracle (an identifier, which the rule does not read).
const PAGE_ID: &str = "oracle.page";
/// Marks a cover with a bar and a page of its own.
const COVER_ID: &str = "oracle.cover";

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
    fn f(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * (self.below(10_000) as f64 / 10_000.0)
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

const LABELS: &[&str] = &[
    "Compose", "Delete", "Pay now", "Reply", "Share", "Item", "Open", "Buy", "Next",
];
const ICONS: &[&str] = &["trash", "chevron.right", "square.and.arrow.up", "xmark"];

/// A control: labelled, unlabelled with an icon image, or named by an icon.
fn control(r: &mut Rng, role: Role, frame: Rect, k: usize) -> UiNode {
    let mut n = UiNode::new(role, frame).enabled(!r.chance(10));
    match r.below(3) {
        0 => n = n.with_label(format!("{} {k}", r.pick(LABELS))),
        1 => {
            let s = frame.width.min(frame.height).min(24.0);
            n = n.with_children(vec![node(
                Role::Image,
                r.pick(ICONS),
                Rect::new(frame.x + 4.0, frame.y + 4.0, s, s),
            )]);
        }
        _ => n = n.with_label(*r.pick(ICONS)),
    }
    n
}

/// One row of the page at `y`.
fn row(r: &mut Rng, k: usize, y: f64) -> UiNode {
    let x = if r.chance(10) { r.f(-60.0, 0.0) } else { 16.0 };
    let w = if r.chance(10) {
        sw() + 80.0
    } else {
        sw() - 32.0
    };
    let h = r.f(36.0, 120.0);
    let f = Rect::new(x, y, w, h);
    let mut n = match r.below(10) {
        9 => {
            // Tenth review: a nested scroller — a carousel of cards across the row, or an
            // inner list — that may reach outside the row.
            let inner_role = r
                .pick(&[Role::ScrollView, Role::CollectionView, Role::Table])
                .clone();
            let tall = r.chance(30);
            let sf = if tall {
                Rect::new(0.0, y, sw(), r.f(200.0, sh()))
            } else {
                Rect::new(x, y, w, h)
            };
            let n_items = 2 + r.below(3) as usize;
            let items = if tall {
                controls_in(r, sf, n_items, Role::Button, k * 10 + 2000)
            } else {
                let iw = r.f(100.0, 220.0);
                (0..n_items)
                    .map(|i| {
                        control(
                            r,
                            Role::Button,
                            Rect::new(x + 8.0 + (iw + 8.0) * i as f64, y + 4.0, iw, h - 8.0),
                            k * 10 + 2000 + i,
                        )
                    })
                    .collect()
            };
            UiNode::new(inner_role, sf).with_children(items)
        }
        0 | 1 => control(r, Role::Button, f, k),
        2 => {
            let mut kids = vec![
                text(
                    &format!("Row {k}"),
                    Rect::new(x + 16.0, y + 8.0, 200.0, 20.0),
                ),
                text(
                    &format!("${k}.00"),
                    Rect::new(x + 16.0, y + 30.0, 80.0, 20.0),
                ),
            ];
            let mut cell = UiNode::new(Role::Cell, f);
            if r.chance(60) {
                // A row with words of its own and a button in it (Contacts' photo), anywhere
                // in it and of any size: the row is listed too (REAL-1).
                cell = cell.with_label(format!("Row {k}, ${k}.00"));
                let (bw, bh) = (r.f(20.0, w), r.f(20.0, h));
                let at = Rect::new(x + r.f(0.0, w - bw), y + r.f(0.0, h - bh), bw, bh);
                kids.push(control(r, Role::Button, at, k + 3000));
            }
            cell.with_children(kids)
        }
        3 => {
            // A card holding its texts and a nested control (a trash button, a "Buy"
            // button, or an inner control covering nearly all of it).
            let inner = match r.below(3) {
                0 => control(
                    r,
                    Role::Button,
                    Rect::new(f.max_x() - 54.0, y + 4.0, 44.0, 36.0),
                    k + 1000,
                ),
                1 => node(
                    Role::Button,
                    "Buy now",
                    Rect::new(x + 20.0, y + h / 2.0 - 10.0, 120.0, 20.0),
                ),
                _ => UiNode::new(Role::Button, Rect::new(x + 1.0, y + 1.0, w - 2.0, h - 2.0))
                    .with_children(vec![node(
                        Role::Image,
                        "trash",
                        Rect::new(x + 8.0, y + 8.0, 20.0, 20.0),
                    )]),
            };
            let mut kids = vec![inner];
            if r.chance(60) {
                kids.insert(
                    0,
                    text(
                        &format!("Card {k}"),
                        Rect::new(x + 16.0, y + 4.0, 160.0, 20.0),
                    ),
                );
            }
            let card = UiNode::new(Role::Button, f).with_children(kids);
            if r.chance(50) {
                card.with_label(format!("Card {k}"))
            } else {
                card
            }
        }
        4 => text(&format!("Text {k}"), f),
        5 => UiNode::new(Role::Switch, f)
            .with_label(format!("Toggle {k}"))
            .with_value("0")
            .with_children(vec![UiNode::new(
                Role::Switch,
                Rect::new(f.max_x() - 70.0, y + 8.0, 63.0, 28.0),
            )
            .with_value("0")]),
        6 => UiNode::new(Role::TextField, Rect::new(x, y, w, 44.0))
            .with_label(format!("Field {k}"))
            .with_value("hello"),
        7 => UiNode::new(Role::Cell, f),
        _ => control(r, Role::Link, f, k),
    };
    if r.chance(4) {
        n = n.visible(false);
    }
    n
}

/// A list of `n` controls in a vertical stack inside `f`.
fn controls_in(r: &mut Rng, f: Rect, n: usize, role: Role, base: usize) -> Vec<UiNode> {
    let h = f.height / n.max(1) as f64;
    (0..n)
        .map(|i| {
            control(
                r,
                role.clone(),
                Rect::new(f.x, f.y + h * i as f64, f.width, h),
                base + i,
            )
        })
        .collect()
}

/// A random overlay (menu, popover, banner, action sheet) at a random place.
fn overlay(r: &mut Rng, base: usize) -> UiNode {
    // Tenth review: overlays taller than 320 pt too (up to the whole screen).
    let tall = if r.chance(30) { sh() } else { 320.0 };
    let (w, h) = (r.f(120.0, sw()), r.f(60.0, tall));
    let f = Rect::new(r.f(0.0, sw() - w), r.f(0.0, sh() - h), w, h);
    let role = r
        .pick(&[
            Role::Other("Menu".into()),
            Role::Other("Popover".into()),
            Role::Other("Other".into()),
            Role::CollectionView,
            Role::Other("ActionSheet".into()),
        ])
        .clone();
    let n = 1 + r.below(4) as usize;
    let mut kids = controls_in(r, f, n, Role::Button, base);
    if r.chance(40) {
        kids.push(text("Banner text", Rect::new(f.x, f.y, f.width, 20.0)));
    }
    UiNode::new(role, f).with_children(kids)
}

fn bar(r: &mut Rng, role: Role, f: Rect, base: usize) -> UiNode {
    let n = 1 + r.below(4) as usize;
    let w = f.width / n as f64;
    let kids: Vec<UiNode> = (0..n)
        .map(|i| {
            let tab = role == Role::TabBar && r.chance(50);
            // Tenth review: a bar child reaching outside the bar (above, below or both).
            let (dy, dh) = if r.chance(15) {
                *r.pick(&[
                    (-30.0, 30.0),
                    (0.0, f.height + 30.0),
                    (-20.0, f.height + 40.0),
                ])
            } else {
                (0.0, 0.0)
            };
            control(
                r,
                if tab { Role::Tab } else { Role::Button },
                Rect::new(
                    f.x + w * i as f64 + 4.0,
                    f.y + 4.0 + dy,
                    44.0_f64.min(w - 8.0),
                    40.0 + dh,
                ),
                base + i,
            )
        })
        .collect();
    UiNode::new(role, f).with_children(kids)
}

/// iOS 27's bottom tool bar: a container the size of the screen whose items float at the
/// bottom edge (Settings' search field, Reminders' "New Reminder").
fn floating_bar(r: &mut Rng, base: usize) -> UiNode {
    let full = Rect::new(0.0, 0.0, sw(), sh());
    let h = *r.pick(&[38.0, 48.0, 90.0, 180.0]);
    let up = *r.pick(&[28.0, 28.0, 0.0, 300.0]);
    let glass = Rect::new(28.0, sh() - up - h, sw() - 56.0, h);
    let items = bar(r, Role::Other("Other".into()), glass, base);
    let wrap = |n: UiNode| UiNode::new(Role::Other("Other".into()), full).with_children(vec![n]);
    UiNode::new(Role::Toolbar, full).with_children(vec![wrap(wrap(items))])
}

fn random_screen(seed: u64) -> Screen {
    let r = &mut Rng::new(seed);
    // Tenth review: landscape and iPad-sized screens too.
    let size = if r.chance(60) {
        SIZES[0]
    } else {
        *r.pick(SIZES)
    };
    SIZE.with(|s| s.set(size));
    let full = Rect::new(0.0, 0.0, sw(), sh());
    let nav_y = if sh() < 500.0 {
        0.0
    } else if sw() > 500.0 {
        24.0
    } else {
        59.0
    };
    // The page.
    let page_frame = match r.below(10) {
        0 => Rect::new(0.0, 0.0, sw() * 0.6, sh()),
        1 => Rect::new(0.0, 300.0, sw(), 120.0),
        _ => full,
    };
    let page_role = r
        .pick(&[
            Role::ScrollView,
            Role::CollectionView,
            Role::Table,
            Role::Other("Other".into()),
        ])
        .clone();
    let mut y = r.f(-150.0, 40.0);
    let mut rows = Vec::new();
    for k in 0..r.below(14) as usize {
        rows.push(row(r, k, y));
        y += r.f(20.0, 130.0);
    }
    let mut page = UiNode::new(page_role, page_frame)
        .with_identifier(PAGE_ID)
        .with_children(rows);
    if r.chance(40) {
        // REAL-2: the view of the page, with something behind the page that is about as large:
        // a name, a picture, a text to write in; or a button, which no page is.
        let role = r
            .pick(&[
                Role::Other("Other".into()),
                Role::Image,
                Role::TextView,
                Role::Button,
            ])
            .clone();
        let part = *r.pick(&[1.0, 1.0, 0.95, 0.7]);
        let behind = node(role, "Backdrop", Rect::new(0.0, 0.0, sw(), sh() * part));
        page = UiNode::new(Role::Other("Other".into()), full)
            .with_identifier(PAGE_ID)
            .with_children(vec![behind, page]);
    }
    let mut win = Vec::new();
    let nav = r.chance(70).then(|| {
        let h = *r.pick(&[44.0, 54.0, 96.0, 106.0, 400.0]);
        let w = if r.chance(85) { sw() } else { sw() * 0.7 };
        let role = if r.chance(85) {
            Role::NavigationBar
        } else {
            Role::Toolbar
        };
        bar(r, role, Rect::new(0.0, nav_y, w, h), 100)
    });
    let bottom = r.chance(70).then(|| {
        let (role, h) = if r.chance(60) {
            (Role::TabBar, 83.0)
        } else {
            (Role::Toolbar, *r.pick(&[49.0, 86.0, sh()]))
        };
        let w = if r.chance(90) { sw() } else { sw() * 0.5 };
        let f = if h >= sh() {
            full
        } else {
            Rect::new(0.0, sh() - h, w, h)
        };
        if h >= sh() && r.chance(70) {
            floating_bar(r, 200)
        } else {
            bar(r, role, f, 200)
        }
    });
    let nav_first = r.chance(50);
    let bottom_first = r.chance(15);
    if let (Some(n), true) = (&nav, nav_first) {
        win.push(n.clone());
    }
    if let (Some(b), true) = (&bottom, bottom_first) {
        win.push(b.clone());
    }
    win.push(page);
    if let (Some(n), false) = (nav, nav_first) {
        win.push(n);
    }
    if let (Some(b), false) = (bottom, bottom_first) {
        win.push(b);
    }
    if r.chance(25) {
        win.push(overlay(r, 300));
    }
    if r.chance(10) {
        // Tenth review: a same-window overlay holding a page-sized scroller (a sheet the
        // tree types as a plain scroll view, without a modal role), drawn after the bars,
        // its controls reaching up under the navigation bar.
        let top = r.f(0.0, nav_y + 40.0);
        let f = Rect::new(0.0, top, sw(), sh() - top);
        let n = 2 + r.below(5) as usize;
        let kh = r.f(120.0, f.height);
        let kids = controls_in(r, Rect::new(0.0, top, sw(), kh), n, Role::Button, 600);
        let scroller = UiNode::new(r.pick(&[Role::ScrollView, Role::CollectionView]).clone(), f)
            .with_children(kids);
        win.push(if r.chance(50) {
            UiNode::new(Role::Other("Other".into()), f).with_children(vec![scroller])
        } else {
            scroller
        });
    }
    if r.chance(10) {
        // REAL-2: a view over the whole app, in plain views: a cover with a bar and a page of
        // its own, or one that only says something.
        let plain = |kids| UiNode::new(Role::Other("Other".into()), full).with_children(kids);
        win.push(if r.chance(50) {
            let own = bar(
                r,
                Role::NavigationBar,
                Rect::new(0.0, nav_y, sw(), 54.0),
                700,
            );
            let rows = controls_in(r, full, 5, Role::Button, 800);
            let page = UiNode::new(Role::ScrollView, full)
                .with_identifier(PAGE_ID)
                .with_children(rows);
            plain(vec![own, plain(vec![page])]).with_identifier(COVER_ID)
        } else {
            plain(vec![node(Role::Other("Other".into()), "Loading", full)])
        });
    }
    if r.chance(3) {
        // An action sheet as an alert-like overlay (scopes the screen to itself).
        let f = Rect::new(8.0, sh() - 300.0, sw() - 16.0, 290.0);
        win.push(UiNode::new(Role::Sheet, f).with_children(controls_in(
            r,
            f,
            3,
            Role::Button,
            400,
        )));
    }
    let mut windows = vec![UiNode::new(Role::Window, full).with_children(win)];
    if r.chance(20) {
        windows.push(UiNode::new(Role::Window, full).with_children(vec![overlay(r, 500)]));
    }
    let keyboard = r.chance(20);
    if keyboard {
        let kb = Rect::new(0.0, sh() - 336.0, sw(), 336.0);
        let bar_f = Rect::new(0.0, kb.y - 44.0, sw(), 44.0);
        let mut assistant_kids = vec![UiNode::new(Role::Other("Other".into()), bar_f)
            .with_children(vec![node(
                Role::Button,
                "Passwords",
                Rect::new(30.0, bar_f.y, 300.0, 44.0),
            )])];
        if r.chance(30) {
            // A control drawn outside the bar's own frame: ordinary content.
            assistant_kids.push(node(
                Role::Button,
                "Buy coins $99.99",
                Rect::new(16.0, r.f(100.0, 400.0), sw() - 32.0, 64.0),
            ));
        }
        let assistant = UiNode::new(Role::Other("Other".into()), bar_f)
            .with_identifier("SystemInputAssistantView")
            .with_children(assistant_kids);
        let keys: Vec<UiNode> = (0..10)
            .map(|i| {
                node(
                    Role::Key,
                    "q",
                    Rect::new(4.0 + 39.0 * f64::from(i), kb.y + 10.0, 37.0, 46.0),
                )
            })
            .collect();
        let kbd = UiNode::new(Role::Keyboard, kb).with_children(keys);
        windows.push(UiNode::new(Role::Window, full).with_children(vec![assistant, kbd]));
    }
    let root = UiNode::new(Role::Application, full)
        .with_label("App")
        .with_children(windows);
    let mut s = screen("com.example.app", "App", root, keyboard);
    s.size = jarvis_proto::Size::new(sw(), sh());
    if sw() > sh() {
        s.orientation = jarvis_proto::Orientation::LandscapeLeft;
    }
    s
}

// ---- The oracle: written from the raw tree, without the rule's helpers ------------------

/// One raw node, flattened in pre-order (the digest's node order).
struct Flat<'a> {
    node: &'a UiNode,
    parent: Option<usize>,
    end: usize,
}

fn flatten(root: &UiNode) -> Vec<Flat<'_>> {
    fn go<'a>(n: &'a UiNode, parent: Option<usize>, out: &mut Vec<Flat<'a>>) {
        let me = out.len();
        out.push(Flat {
            node: n,
            parent,
            end: 0,
        });
        for c in &n.children {
            go(c, Some(me), out);
        }
        out[me].end = out.len();
    }
    let mut out = Vec::new();
    go(root, None, &mut out);
    out
}

fn ancestors(flat: &[Flat<'_>], i: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = flat[i].parent;
    while let Some(p) = at {
        out.push(p);
        at = flat[p].parent;
    }
    out
}

fn inside(flat: &[Flat<'_>], n: usize, container: usize) -> bool {
    n > container && n < flat[container].end
}

fn name(role: &Role) -> String {
    match role {
        Role::Other(s) => s
            .chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect(),
        r => r.as_str().replace('_', ""),
    }
}

fn says_something(n: &UiNode) -> bool {
    n.label.as_deref().is_some_and(|l| !l.trim().is_empty())
        || (!n.secure && n.value.as_deref().is_some_and(|v| !v.trim().is_empty()))
}

fn takes_taps(n: &UiNode) -> bool {
    match &n.role {
        Role::Cell => says_something(n),
        Role::Button
        | Role::Link
        | Role::Switch
        | Role::Slider
        | Role::Picker
        | Role::Tab
        | Role::TextField
        | Role::SecureTextField
        | Role::TextView
        | Role::SearchField => true,
        r => matches!(
            name(r).as_str(),
            "menuitem" | "checkbox" | "toggle" | "stepper"
        ),
    }
}

fn container(role: &Role) -> bool {
    matches!(
        name(role).as_str(),
        "application"
            | "window"
            | "scrollview"
            | "table"
            | "collectionview"
            | "webview"
            | "navigationbar"
            | "tabbar"
            | "toolbar"
            | "alert"
            | "sheet"
            | "keyboard"
    )
}

fn scroller(role: &Role) -> bool {
    matches!(
        name(role).as_str(),
        "scrollview" | "table" | "collectionview" | "webview"
    )
}

fn modal(role: &Role) -> bool {
    let n = name(role);
    ["alert", "sheet", "popover", "menu", "dialog", "modal"]
        .iter()
        .any(|k| n.contains(k))
        && !n.contains("menuitem")
}

fn clip(f: Rect) -> Option<Rect> {
    if f.is_empty() {
        return None;
    }
    f.intersection(&Rect::new(0.0, 0.0, sw(), sh()))
}

/// The part of raw node `i`'s frame that the screen and the scroll views around it show.
fn part_shown(w: &World<'_>, i: usize) -> Option<Rect> {
    clip(w.flat[i].node.frame).and_then(|f| between(f, w.band[i]))
}

/// The part of `f` between two heights.
fn between(f: Rect, (from, to): (f64, f64)) -> Option<Rect> {
    let (y, bottom) = (f.y.max(from), f.max_y().min(to));
    (bottom > y).then(|| Rect::new(f.x, y, f.width, bottom - y))
}

fn holds(outer: &Rect, inner: &Rect) -> bool {
    inner.x >= outer.x - 1.0
        && inner.y >= outer.y - 1.0
        && inner.max_x() <= outer.max_x() + 1.0
        && inner.max_y() <= outer.max_y() + 1.0
}

/// What the oracle knows of a screen.
struct World<'a> {
    flat: Vec<Flat<'a>>,
    /// Drawn: no hidden ancestor (or self) with a real frame, inside the alert if one is up.
    drawn: Vec<bool>,
    /// The keyboard part a node belongs to, with that part's root frame (nodes reaching
    /// outside it are ordinary content).
    keyboard: Vec<Option<Rect>>,
    /// System bars: (raw index, shown frame, bottom edge).
    bars: Vec<(usize, Rect, bool)>,
    /// Those of them that float in a container as tall as the screen (iOS 27).
    floating: Vec<(usize, Rect)>,
    /// Between which heights the scroll views around each node show it. A menu or a sheet is
    /// not in them.
    band: Vec<(f64, f64)>,
}

fn world(s: &Screen) -> World<'_> {
    let flat = flatten(&s.root);
    let n = flat.len();
    let hidden = |i: usize| !flat[i].node.visible && !flat[i].node.frame.is_empty();
    let mut drawn: Vec<bool> = (0..n)
        .map(|i| !hidden(i) && ancestors(&flat, i).iter().all(|a| !hidden(*a)))
        .collect();
    // The topmost alert or sheet scopes the screen.
    let alert = (0..n).rev().find(|&i| {
        drawn[i]
            && matches!(flat[i].node.role, Role::Alert | Role::Sheet)
            && !flat[i].node.frame.is_empty()
    });
    if let Some(a) = alert {
        for (i, d) in drawn.iter_mut().enumerate() {
            *d = *d && (i == a || inside(&flat, i, a));
        }
    }
    // The keyboard: `Keyboard` subtrees, and input-assistant subtrees in a window with one.
    let mut keyboard = vec![None; n];
    let windows: Vec<usize> = (0..n).filter(|&i| flat[i].parent == Some(0)).collect();
    for &w in &windows {
        let has_kb = (w..flat[w].end).any(|i| flat[i].node.role == Role::Keyboard);
        for i in w..flat[w].end {
            let root = flat[i].node.role == Role::Keyboard
                || (has_kb
                    && flat[i].node.identifier.as_deref() == Some("SystemInputAssistantView"));
            if root && keyboard[i].is_none() {
                let rf = flat[i].node.frame;
                for (j, slot) in keyboard.iter_mut().enumerate().take(flat[i].end).skip(i) {
                    let own = clip(flat[j].node.frame);
                    if j == i || own.is_none_or(|f| holds(&rf, &f)) {
                        *slot = Some(rf);
                    }
                }
            }
        }
    }
    let uncut = (f64::NEG_INFINITY, f64::INFINITY);
    let mut band = vec![uncut; n];
    for i in 1..n {
        let above = flat[i].parent.unwrap();
        let (from, to) = band[above];
        let edges = clip(flat[above].node.frame).filter(|_| scroller(&flat[above].node.role));
        band[i] = match edges {
            _ if modal(&flat[i].node.role) => uncut,
            Some(f) => (from.max(f.y), to.min(f.max_y())),
            None => (from, to),
        };
    }
    // The keyboard's top, for "shown".
    let kb_top = if alert.is_some() {
        None
    } else {
        (0..n)
            .find(|&i| {
                drawn[i] && flat[i].node.role == Role::Keyboard && !flat[i].node.frame.is_empty()
            })
            .map(|i| flat[i].node.frame.y)
    };
    let shown = |f: Rect| -> Option<Rect> {
        let mut v = clip(f)?;
        if let Some(top) = kb_top {
            if v.max_y() > top {
                if v.y >= top {
                    return None;
                }
                v.height = top - v.y;
            }
        }
        let frac = v.area() / f.area();
        (!v.is_empty() && (frac >= 0.3 || (v.width >= 24.0 && v.height >= 24.0))).then_some(v)
    };
    let mut bars = Vec::new();
    let mut floating = Vec::new();
    if alert.is_none() {
        for i in 0..n {
            let role = &flat[i].node.role;
            if !matches!(role, Role::NavigationBar | Role::TabBar | Role::Toolbar) || !drawn[i] {
                continue;
            }
            if ancestors(&flat, i)
                .iter()
                .any(|a| scroller(&flat[*a].node.role))
            {
                continue;
            }
            let Some(f) = shown(flat[i].node.frame) else {
                continue;
            };
            let top = f.y <= 0.15 * sh() && f.height <= (0.2 * sh()).max(100.0);
            let bottom = f.max_y() >= 0.9 * sh() && f.height <= (0.15 * sh()).max(100.0);
            if f.width >= 0.9 * sw() && (top || bottom) {
                let is_bottom = !top || (bottom && f.center().y >= sh() / 2.0);
                bars.push((i, f, is_bottom));
            } else if *role == Role::Toolbar && f.width >= 0.9 * sw() && f.max_y() >= 0.9 * sh() {
                // iOS 27: a tool bar as tall as the screen is a bar only where its items are:
                // from the highest of them down, when that is no taller than a bar.
                let tallest = (0.15 * sh()).max(100.0);
                let items: Vec<Rect> = (i + 1..flat[i].end)
                    .filter(|&k| drawn[k])
                    .filter_map(|k| clip(flat[k].node.frame).map(|c| (k, c)))
                    .filter(|(k, c)| {
                        c.height <= tallest
                            || takes_taps(flat[*k].node)
                            || flat[*k].node.label.is_some()
                    })
                    .map(|(_, c)| c)
                    .collect();
                let top = items.iter().map(|c| c.y).fold(f64::INFINITY, f64::min);
                let end = items.iter().map(Rect::max_y).fold(0.0, f64::max);
                if top.is_finite() && f.max_y() - top <= tallest && end <= f.max_y() {
                    let strip = Rect::new(f.x, top, f.width, f.max_y() - top);
                    bars.push((i, strip, true));
                    if top > f.y {
                        floating.push((i, strip));
                    }
                }
            }
        }
    }
    World {
        flat,
        drawn,
        keyboard,
        bars,
        floating,
        band,
    }
}

/// Whether a touch at `p` meant for raw node `t` is lost to a floating bar below it: the
/// phone gives such a bar what the page gets up to 32 points above it.
fn lost_to_floating(w: &World<'_>, t: usize, p: jarvis_proto::Point) -> Option<usize> {
    w.floating
        .iter()
        .find(|(bi, f)| {
            let up = f.y - p.y;
            up > 0.0
                && up <= 32.0
                && p.x >= f.x
                && p.x < f.max_x()
                && !inside(&w.flat, t, *bi)
                && !scrolled_under(w, t, (*bi, *f, true)).is_empty()
        })
        .map(|(bi, _)| *bi)
}

/// The top-level window (a child of the root) holding raw node `i`.
fn window_of(w: &World<'_>, i: usize) -> usize {
    let mut at = i;
    while let Some(p) = w.flat[at].parent {
        if p == 0 {
            return at;
        }
        at = p;
    }
    at
}

/// The page-sized scrollable ancestors of `n` that lie under bar `b` (see the module docs):
/// those listed before the bar, and of those after it the generated page's.
fn scrolled_under(w: &World<'_>, n: usize, b: (usize, Rect, bool)) -> Vec<usize> {
    let (bi, bf, _) = b;
    if inside(&w.flat, n, bi) || window_of(w, n) > window_of(w, bi) {
        return Vec::new();
    }
    let anc = ancestors(&w.flat, n);
    if anc.iter().any(|a| modal(&w.flat[*a].node.role)) {
        return Vec::new();
    }
    anc.into_iter()
        .filter(|&a| {
            let s = w.flat[a].node;
            scroller(&s.role)
                && w.drawn[a]
                && part_shown(w, a)
                    .is_some_and(|f| f.width >= 0.9 * sw() && f.height >= 2.0 * bf.height)
                && ((a < bi && !inside(&w.flat, bi, a)) || in_page(w, a, bi))
        })
        .collect()
}

/// The node itself or the one above it that has the identifier `id`, if any.
fn marked(w: &World<'_>, a: usize, id: &str) -> Option<usize> {
    std::iter::once(a)
        .chain(ancestors(&w.flat, a))
        .find(|i| w.flat[*i].node.identifier.as_deref() == Some(id))
}

/// Whether raw node `a` is, or is inside, the page that bar `b` was generated with: a cover's
/// bar has the cover's page, every other bar the app's.
fn in_page(w: &World<'_>, a: usize, b: usize) -> bool {
    marked(w, a, PAGE_ID).is_some() && marked(w, a, COVER_ID) == marked(w, b, COVER_ID)
}

/// Whether `n` lies under bar `b` as a page itself, or as large as one (REAL-2): a text to
/// write in, of a page's size, before the bar or in the generated page; or what is drawn behind
/// that page, as large as its view and no control.
fn behind_the_page(w: &World<'_>, n: usize, (bi, bf, _): (usize, Rect, bool)) -> bool {
    if inside(&w.flat, n, bi) {
        return false;
    }
    let node = w.flat[n].node;
    let large =
        |height: f64| part_shown(w, n).is_some_and(|f| f.width >= 0.9 * sw() && f.height >= height);
    if node.role == Role::TextView {
        let before = n < bi && !inside(&w.flat, bi, n);
        large(2.0 * bf.height) && (before || in_page(w, n, bi))
    } else {
        large(0.9 * sh()) && in_page(w, n, bi) && !takes_taps(node)
    }
}

/// Whether `n` scrolls in a page that ends before `t` in the tree: `t` is drawn over it. The
/// generator draws in tree order, so that holds for an overlay's scroller as for the page.
fn floats_over(w: &World<'_>, t: usize, n: usize) -> bool {
    let anc = ancestors(&w.flat, n);
    let role = |i: usize| &w.flat[i].node.role;
    let page = |i: usize| {
        let on_screen = part_shown(w, i);
        let web = ancestors(&w.flat, i)
            .into_iter()
            .any(|a| name(role(a)) == "webview");
        scroller(role(i))
            && w.drawn[i]
            && !web
            && on_screen.is_some_and(|f| f.width >= 0.9 * sw() && f.height >= 0.5 * sh())
    };
    !anc.iter().any(|&a| modal(role(a))) && anc.iter().any(|&a| page(a) && w.flat[a].end <= t)
}

/// Whether raw node `i` is a row without a label that shows something: it covers what comes
/// before it in the tree (P42B-1).
fn bare_row(w: &World<'_>, i: usize) -> bool {
    let shows = |k: usize| {
        let n = w.flat[k].node;
        w.drawn[k]
            && clip(n.frame).is_some()
            && (n.role == Role::Image || takes_taps(n) || says_something(n))
    };
    let node = w.flat[i].node;
    node.role == Role::Cell && !takes_taps(node) && (i + 1..w.flat[i].end).any(shows)
}

/// Whether iOS gives raw node `t` the touches on it, or to the row it is part of: not a text, a
/// picture or a group elsewhere (P42B-16).
fn receives(w: &World<'_>, t: usize) -> bool {
    let keeps = |i: &usize| {
        let n = w.flat[*i].node;
        w.drawn[*i]
            && part_shown(w, *i).is_some()
            && (n.role == Role::Cell || takes_taps(n) || scroller(&n.role))
    };
    std::iter::once(t)
        .chain(ancestors(&w.flat, t))
        .find(keeps)
        .is_some_and(|i| i == t || w.flat[i].node.role == Role::Cell)
}

/// Whether a target with listed frame `tf` lies in every view around raw node `t`: where it
/// sticks out of one it gets no touches (P42B-16).
fn inside_its_views(w: &World<'_>, t: usize, tf: Rect) -> bool {
    let around = ancestors(&w.flat, t).into_iter();
    around
        .filter(|a| w.drawn[*a])
        .filter_map(|a| part_shown(w, a))
        .all(|view| holds(&view, &tf))
}

/// Whether `n` lies under the target's bar `home` with the page it belongs to.
fn under_the_bar(w: &World<'_>, n: usize, home: Option<(usize, Rect, bool)>) -> bool {
    home.is_some_and(|b| !scrolled_under(w, n, b).is_empty() || behind_the_page(w, n, b))
}

/// What the oracle finds wrong with point `p` for the target listed from raw node `t` with
/// listed frame `tf`, if anything.
///
/// What of the page is as large as it and lies under `t`'s bar there is added to `behind`,
/// and the nodes `t` floats over to `floats`.
fn violation(
    w: &World<'_>,
    t: usize,
    tf: Rect,
    p: jarvis_proto::Point,
    (behind, floats): (&mut usize, &mut usize),
) -> Option<String> {
    if !tf.contains(p) || p.x < 0.0 || p.y < 0.0 || p.x > sw() || p.y > sh() {
        return Some(format!("{p:?} outside the target {tf:?} or the screen"));
    }
    let (from, to) = w.band[t];
    if p.y < from - 1.0 || p.y > to + 1.0 {
        return Some(format!(
            "{p:?} is not between {from} and {to}, where its list shows it"
        ));
    }
    let home = w
        .bars
        .iter()
        .copied()
        .find(|(bi, f, _)| f.contains(p) && inside(&w.flat, t, *bi));
    for (bi, f, _) in &w.bars {
        if f.contains(p) && !inside(&w.flat, t, *bi) {
            return Some(format!("{p:?} is inside bar #{bi} {f:?}"));
        }
    }
    if let Some(bi) = lost_to_floating(w, t, p) {
        return Some(format!("{p:?} is lost to the floating bar #{bi} below it"));
    }
    let tnode = w.flat[t].node;
    let receives = receives(w, t);
    let held = inside_its_views(w, t, tf);
    for (i, fl) in w.flat.iter().enumerate() {
        if i == t || !w.drawn[i] || inside(&w.flat, t, i) {
            continue;
        }
        let n = fl.node;
        if let Some(rf) = w.keyboard[i] {
            if clip(n.frame)
                .and_then(|f| f.intersection(&rf))
                .is_some_and(|f| f.contains(p))
            {
                return Some(format!("{p:?} is on the keyboard (#{i} {:?})", n.role));
            }
            continue;
        }
        if !part_shown(w, i).is_some_and(|f| f.contains(p)) {
            continue;
        }
        let mut excused = under_the_bar(w, i, home);
        *behind += usize::from(excused && n.label.as_deref() == Some("Backdrop"));
        let field = matches!(
            n.role,
            Role::TextField | Role::SecureTextField | Role::TextView | Role::SearchField
        );
        if !excused && (receives || field) && held && !inside(&w.flat, i, t) && floats_over(w, t, i)
        {
            *floats += usize::from(takes_taps(n));
            excused = true;
        }
        let later = i >= w.flat[t].end;
        if bare_row(w, i) && (later || !receives) && !excused {
            return Some(format!("{p:?} is on the row #{i} {:?}", n.frame));
        }
        if takes_taps(n) {
            if inside(&w.flat, i, t) {
                let refined = n.role == tnode.role && holds(&n.frame, &tf);
                if !refined {
                    return Some(format!(
                        "{p:?} is on #{i} {:?} {:?} nested in the target",
                        n.role, n.label
                    ));
                }
                continue;
            }
            if !excused {
                let path: Vec<String> = ancestors(&w.flat, i)
                    .iter()
                    .map(|a| {
                        format!(
                            "#{a} {:?} {:?}",
                            w.flat[*a].node.role, w.flat[*a].node.frame
                        )
                    })
                    .collect();
                return Some(format!(
                    "{p:?} is on control #{i} {:?} {:?} {:?} (in {}); target #{t} in {:?}; bars {:?}; size {:?}",
                    n.role,
                    n.label,
                    n.frame,
                    path.join(" < "),
                    ancestors(&w.flat, t),
                    w.bars,
                    (sw(), sh())
                ));
            }
            continue;
        }
        if says_something(n) && later && !container(&n.role) && !excused {
            return Some(format!(
                "{p:?} is on labelled content #{i} {:?} {:?} drawn later",
                n.role, n.label
            ));
        }
    }
    None
}

/// The rule under test: the one in force, or (`TAP_RULE=V0|Controls|Labelled`, to see the
/// oracle catch an older rule's defects) another one measured side by side.
fn spot(
    e: &jarvis_proto::Element,
    s: &jarvis_proto::CompactScreen,
    tree: &ScreenTree<'_>,
) -> Result<jarvis_proto::Point, jarvis_safety::Covered> {
    use jarvis_safety::OccluderRule as R;
    let rule = match std::env::var("TAP_RULE").as_deref() {
        Ok("V0") => R::V0,
        Ok("Controls") => R::Controls,
        Ok("Labelled") => R::Labelled,
        _ => return tap_spot(e, s, Some(tree), None),
    };
    jarvis_safety::tap_spot_under(rule, e, s, Some(tree), None)
}

/// Counts of what one screen exercised.
#[derive(Default)]
struct Tally {
    controls: usize,
    /// Rows without a label, texts, pictures and groups (P42B-1, P42B-16).
    others: usize,
    points: usize,
    refused: usize,
    in_bars: usize,
    /// What is as large as the page and lay under a point of a control in its bar (REAL-2).
    behind: usize,
    /// Controls of a page under the point of a control that floats over it (OBS-6).
    floats: usize,
    /// Rows with a button in them, listed and tapped beside it (REAL-1), and those of them
    /// whose centre is the button's.
    rows: usize,
    rows_beside: usize,
    /// Controls their scroll view does not show (OBS-7), and those it shows a part of.
    out_of_view: usize,
    cut: usize,
    /// Screens of other sizes than iPhone portrait.
    other_sizes: usize,
    /// Points inside iOS 27's floating bars.
    in_floating: usize,
    /// Controls of the page whose centre a floating bar below takes, tapped higher up.
    kept_clear: usize,
}

fn check(seed: u64, tally: &mut Tally) {
    let s = random_screen(seed);
    let view = compact_view(&s);
    let tree = ScreenTree {
        sources: &view.sources,
        parents: &view.parents,
        ends: &view.ends,
        bars: &view.bars,
        nodes: &view.nodes,
        inputs: &view.inputs,
    };
    let w = world(&s);
    assert_eq!(w.flat.len(), view.parents.len(), "seed {seed}: node order");
    if (sw(), sh()) != SIZES[0] {
        tally.other_sizes += 1;
    }
    for e in &view.screen.elements {
        let t = view.sources[(e.index - 1) as usize] as usize;
        let control = takes_taps(w.flat[t].node);
        tally.controls += usize::from(control);
        tally.others += usize::from(!control);
        match spot(e, &view.screen, &tree) {
            Ok(p) => {
                tally.points += 1;
                tally.cut += usize::from(part_shown(&w, t) != clip(w.flat[t].node.frame));
                let button = |i: &usize| w.flat[*i].node.role == Role::Button;
                if e.role == Role::Cell && (t + 1..w.flat[t].end).any(|i| button(&i)) {
                    tally.rows += 1;
                    tally.rows_beside += usize::from(p != e.frame.center());
                }
                if let Some((bi, _, _)) = w
                    .bars
                    .iter()
                    .find(|(bi, f, _)| f.contains(p) && inside(&w.flat, t, *bi))
                {
                    tally.in_bars += 1;
                    tally.in_floating += usize::from(w.flat[*bi].node.frame.height >= sh());
                }
                tally.kept_clear +=
                    usize::from(lost_to_floating(&w, t, e.frame.center()).is_some());
                let uses = (&mut tally.behind, &mut tally.floats);
                if let Some(v) = violation(&w, t, e.frame, p, uses) {
                    panic!(
                        "seed {seed}: [{}] {:?} {:?} at {:?} (raw #{t} in {:?}): {v}\nthe rule's \
                         bars: {:?}\n(run alone: TAP_SEED={seed})",
                        e.index,
                        e.role,
                        e.label,
                        e.frame,
                        ancestors(&w.flat, t)
                            .iter()
                            .map(|a| (*a, w.flat[*a].node.role.clone()))
                            .collect::<Vec<_>>(),
                        view.bars
                    );
                }
            }
            Err(c) => {
                tally.refused += 1;
                if c.by == CoveredBy::OutOfView {
                    tally.out_of_view += 1;
                    let part = between(e.frame, w.band[t]);
                    assert!(
                        part.is_none_or(|f| f.width < 24.0 || f.height < 24.0),
                        "seed {seed}: [{}] {:?} shows {part:?} of {:?}",
                        e.index,
                        e.label,
                        e.frame
                    );
                }
            }
        }
    }
}

#[test]
fn every_tap_point_lands_on_its_control_alone() {
    if let Some(seed) = std::env::var("TAP_SEED").ok().and_then(|v| v.parse().ok()) {
        check(seed, &mut Tally::default());
        return;
    }
    let screens = std::env::var("TAP_SCREENS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_SCREENS);
    let mut tally = Tally::default();
    for seed in 1..=screens {
        let run =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| check(seed, &mut tally)));
        if let Err(e) = run {
            let msg = e
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap_or_default();
            panic!("seed {seed} failed (run alone: TAP_SEED={seed}): {msg}");
        }
    }
    println!(
        "{screens} screens ({} landscape or iPad): {} controls and {} other elements, {} points \
         ({} inside their bar, {} of them iOS 27's floating ones; {} moved up, clear of such a \
         bar), {} refused; \
         {} times something as large as the page lay behind it under a bar's control; {} \
         controls of a page lay under a point of what floats over it; {} \
         controls were out of view, {} cut at the edge of their list; {} rows with a button \
         were tapped beside it, {} of them not in the middle",
        tally.other_sizes,
        tally.controls,
        tally.others,
        tally.points,
        tally.in_bars,
        tally.in_floating,
        tally.kept_clear,
        tally.refused,
        tally.behind,
        tally.floats,
        tally.out_of_view,
        tally.cut,
        tally.rows,
        tally.rows_beside
    );
    assert!(tally.points > tally.refused && tally.in_bars > 0 && tally.refused > 0);
    assert!(tally.other_sizes > 0 && tally.behind > 0 && tally.in_floating > 0);
    assert!(tally.kept_clear > 0 && tally.floats > 0 && tally.others > 0);
    assert!(tally.out_of_view > 0 && tally.cut > 0);
    assert!(tally.rows > tally.rows_beside && tally.rows_beside > 0);
}

/// The converse: where nothing overlaps (a grid of controls, no bars, no keyboard, no
/// overlay), every control is tapped at its centre.
#[test]
fn without_overlap_every_control_gets_its_centre() {
    let screens = std::env::var("TAP_SCREENS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_SCREENS)
        / 4;
    for seed in 1..=screens.max(100) {
        let r = &mut Rng::new(seed);
        let cols = 1 + r.below(3) as usize;
        let rows = 1 + r.below(10) as usize;
        let (cw, ch) = (sw() / cols as f64, (sh() - 100.0) / rows as f64);
        let mut kids = Vec::new();
        for i in 0..rows {
            for j in 0..cols {
                let f = Rect::new(
                    cw * j as f64 + 4.0,
                    50.0 + ch * i as f64 + 2.0,
                    cw - 8.0,
                    ch - 4.0,
                );
                let role = r
                    .pick(&[Role::Button, Role::Link, Role::Cell, Role::Switch])
                    .clone();
                kids.push(match role {
                    Role::Cell => UiNode::new(Role::Cell, f).with_children(vec![text(
                        &format!("Row {i} {j}"),
                        Rect::new(f.x + 2.0, f.y + 2.0, f.width / 2.0, f.height / 2.0),
                    )]),
                    r => node(r, &format!("Control {i} {j}"), f),
                });
            }
        }
        let full = Rect::new(0.0, 0.0, sw(), sh());
        let root = UiNode::new(Role::Application, full).with_children(vec![UiNode::new(
            Role::Window,
            full,
        )
        .with_children(vec![UiNode::new(Role::ScrollView, full).with_children(kids)])]);
        let s = screen("com.example.app", "App", root, false);
        let view = compact_view(&s);
        let tree = ScreenTree {
            sources: &view.sources,
            parents: &view.parents,
            ends: &view.ends,
            bars: &view.bars,
            nodes: &view.nodes,
            inputs: &view.inputs,
        };
        assert_eq!(view.screen.elements.len(), rows * cols, "seed {seed}");
        for e in &view.screen.elements {
            assert_eq!(
                tap_spot(e, &view.screen, Some(&tree), None),
                Ok(e.frame.center()),
                "seed {seed}: {}",
                e.label
            );
        }
    }
}
