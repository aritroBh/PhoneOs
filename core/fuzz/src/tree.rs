//! Screens: built from nothing, or a captured real tree with random changes.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use jarvis_proto::{Orientation, Rect, Role, Screen, Size, UiNode};

use crate::bytes::Src;
use crate::ios;
use crate::text::{opt_text, text};

/// What every secure field of a generated screen holds. It must never leave the raw tree.
pub const SECRET: &str = "Hunter2Zq9Canary";

/// Most nodes a generated tree has (a fuzz input is a few hundred bytes; the size search in
/// `growth` builds the big ones).
const MAX_NODES: usize = 220;

const ROLES: &[Role] = &[
    Role::Button,
    Role::StaticText,
    Role::Cell,
    Role::TextField,
    Role::SecureTextField,
    Role::TextView,
    Role::SearchField,
    Role::Link,
    Role::Image,
    Role::Switch,
    Role::Slider,
    Role::Picker,
    Role::Tab,
    Role::NavigationBar,
    Role::TabBar,
    Role::Toolbar,
    Role::Alert,
    Role::Sheet,
    Role::Keyboard,
    Role::Key,
    Role::ScrollView,
    Role::Table,
    Role::CollectionView,
    Role::WebView,
    Role::Window,
    Role::Application,
];

const OTHER_ROLES: &[&str] = &[
    "other",
    "StatusBar",
    "MenuItem",
    "Menu",
    "Icon",
    "Toggle",
    "Stepper",
    "PickerWheel",
    "NotificationBanner",
    "Popover",
    "ActivityList",
    "Dialog",
    "Grid",
    "Stepper",
    "web view",
    "SegmentedControl",
    "PageIndicator",
    "",
];

const IDS: &[&str] = &[
    "SystemInputAssistantView",
    "inputView",
    "TabBarItemTitle",
    "Return",
    "Send",
    "Go",
    "Emergency call",
    "Join:",
    "sendButton",
    "trash",
    "paperplane.fill",
    "xmark",
    "Paste",
    "ActivityListView",
    "RemoteViewContainer",
    "com.apple.mobilesafari",
    "dictation",
    "BackButton",
    "UIView-Encapsulated-Layout-Width",
    "PopoverDismissRegion",
    "SBFloatyFolderView",
    "Mail",
];

/// Apps in front.
pub const APPS: &[(&str, &str)] = &[
    ("com.example.shop", "Shop"),
    ("com.apple.springboard", " "),
    ("com.apple.mobilesafari", "Safari"),
    ("com.apple.Preferences", "Settings"),
    ("com.apple.MobileSMS", "Messages"),
    ("com.apple.mobilephone", "Phone"),
    ("com.apple.Spotlight", "Spotlight"),
    ("unknown.front.app", ""),
    ("org.mozilla.ios.Firefox", "Firefox"),
    ("com.apple.mobilemail", "Mail"),
    ("com.apple.MobileAddressBook", "Contacts"),
    ("dev.jarvis.app", "Jarvis"),
    ("com.apple.Passbook", "Wallet"),
];

const SIZES: &[(f64, f64)] = &[
    (393.0, 852.0),
    (440.0, 956.0),
    (852.0, 393.0),
    (1024.0, 1366.0),
    (0.0, 0.0),
    (1.0, 1.0),
];

fn role(s: &mut Src<'_>) -> Role {
    if s.chance(15) {
        // `from_name`, as every intake builds one: `Other` never names a known role.
        Role::from_name(s.pick(OTHER_ROLES))
    } else {
        s.pick(ROLES).clone()
    }
}

/// A coordinate no screen has.
fn odd_number(s: &mut Src<'_>) -> f64 {
    *s.pick(&[
        0.0,
        -0.0,
        -1.0,
        0.4,
        1e9,
        -1e9,
        1e300,
        -1e300,
        f64::MAX,
        f64::MIN_POSITIVE,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ])
}

/// A frame, usually laid out inside `parent`.
fn frame(s: &mut Src<'_>, parent: Rect, k: usize) -> Rect {
    let (w, h) = (parent.width, parent.height);
    match s.below(12) {
        // A row of the parent.
        0..=3 => {
            let rows = (1 + s.below(12)) as f64;
            let height = if h.is_finite() { h / rows } else { 44.0 };
            Rect::new(parent.x, parent.y + height * k as f64, w, height)
        }
        // A tile.
        4 | 5 => {
            let cols = 2 + s.below(4);
            let side = w / cols as f64;
            Rect::new(
                parent.x + side * (k % cols) as f64,
                parent.y + side * (k / cols) as f64,
                side,
                side,
            )
        }
        // The parent itself, or a little less.
        6 | 7 => {
            let by = f64::from(s.u8() % 24);
            Rect::new(parent.x + by, parent.y + by, w - 2.0 * by, h - 2.0 * by)
        }
        // Whole points anywhere near the screen.
        8 | 9 => Rect::new(
            f64::from(s.u16() % 1100) - 50.0,
            f64::from(s.u16() % 1100) - 50.0,
            f64::from(s.u16() % 600),
            f64::from(s.u16() % 600),
        ),
        // Nothing.
        10 => Rect::default(),
        _ => Rect::new(odd_number(s), odd_number(s), odd_number(s), odd_number(s)),
    }
}

/// One node without its children.
pub fn node(s: &mut Src<'_>, parent: Rect, k: usize) -> UiNode {
    let role = role(s);
    let f = frame(s, parent, k);
    let flags = s.u8();
    let mut n = UiNode::new(role, f);
    n.label = opt_text(s, 75);
    n.value = opt_text(s, 25);
    n.placeholder = opt_text(s, 10);
    n.identifier = s.chance(20).then(|| {
        if s.chance(70) {
            (*s.pick(IDS)).to_owned()
        } else {
            text(s)
        }
    });
    n.enabled = flags & 0x07 != 0x07;
    n.visible = flags & 0x38 != 0x38;
    n.hittable = flags & 0x40 == 0;
    n.focused = flags & 0x83 == 0x83;
    n.selected = flags & 0x8c == 0x8c;
    n.secure |= flags & 0xf0 == 0xf0;
    n
}

fn subtree(s: &mut Src<'_>, parent: Rect, k: usize, depth: usize, budget: &mut usize) -> UiNode {
    *budget = budget.saturating_sub(1);
    let mut n = node(s, parent, k);
    if depth < 14 && *budget > 0 && !s.done() {
        let most = if n.role.is_container() || n.role == Role::Cell {
            7
        } else {
            3
        };
        let kids = s.below(most + 1);
        for i in 0..kids {
            if *budget == 0 || s.done() {
                break;
            }
            let inside = if n.frame.is_empty() { parent } else { n.frame };
            n.children.push(subtree(s, inside, i, depth + 1, budget));
        }
    }
    n
}

/// A chain of `n` wrappers around `inner` (the intakes cut at 160 levels).
fn wrap(s: &mut Src<'_>, inner: UiNode, n: usize) -> UiNode {
    let role = role(s);
    let mut at = inner;
    for _ in 0..n {
        let f = at.frame;
        let mut w = UiNode::new(role.clone(), f);
        w.children.push(at);
        at = w;
    }
    at
}

/// The files of the repository's captured trees (`*.txt` under every crate's fixtures).
pub fn fixture_files() -> Vec<PathBuf> {
    fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                collect(&p, out);
            } else if p.extension().is_some_and(|x| x == "txt") {
                out.push(p);
            }
        }
    }
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut out = Vec::new();
    for c in ["jarvis-observe", "jarvis-agent"] {
        collect(&core.join(c).join("tests/fixtures"), &mut out);
    }
    out.sort();
    out
}

/// The captured trees that read as typed trees, with their file names.
pub fn real_screens() -> &'static [(String, Screen)] {
    static REAL: OnceLock<Vec<(String, Screen)>> = OnceLock::new();
    REAL.get_or_init(|| {
        fixture_files()
            .into_iter()
            .filter_map(|p| {
                let text = std::fs::read_to_string(&p).ok()?;
                let name = p.file_stem()?.to_string_lossy().into_owned();
                let mut screen = ios::parse_screen(&text).ok()?;
                hide_secrets(&mut screen.root);
                Some((name, screen))
            })
            .collect()
    })
}

/// The tree as indented lines, for a failure's message: role, texts, frame and what is not
/// as usual.
pub fn outline(root: &UiNode) -> String {
    let mut out = String::new();
    let mut stack = vec![(root, 0usize)];
    while let Some((n, depth)) = stack.pop() {
        let f = n.frame;
        out.push_str(&format!("{}{:?}", "  ".repeat(depth), n.role));
        for (name, text) in [
            ("", &n.label),
            ("value=", &n.value),
            ("placeholder=", &n.placeholder),
            ("id=", &n.identifier),
        ] {
            if let Some(t) = text {
                out.push_str(&format!(" {name}{t:?}"));
            }
        }
        out.push_str(&format!(" ({}, {}, {}, {})", f.x, f.y, f.width, f.height));
        let odd = [
            (!n.enabled, "disabled"),
            (!n.visible, "hidden"),
            (!n.hittable, "not hittable"),
            (n.focused, "focused"),
            (n.selected, "selected"),
            (n.secure, "secure"),
        ];
        for (_, name) in odd.iter().filter(|(is, _)| *is) {
            out.push_str(&format!(" {name}"));
        }
        out.push('\n');
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    out
}

/// Puts [`SECRET`] into every secure node, so any copy of its value can be recognised.
pub fn hide_secrets(root: &mut UiNode) {
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        // A fuzzer learns the word itself and writes it elsewhere.
        for text in [
            &mut n.label,
            &mut n.value,
            &mut n.identifier,
            &mut n.placeholder,
        ] {
            if let Some(t) = text.as_mut().filter(|t| t.contains(SECRET)) {
                *t = t.replace(SECRET, "");
            }
        }
        if n.role == Role::SecureTextField {
            n.secure = true;
        }
        if n.secure {
            n.value = Some(SECRET.to_owned());
        }
        stack.extend(n.children.iter_mut());
    }
}

/// The `k`-th node (depth-first), counting round.
pub fn nth_mut(root: &mut UiNode, k: usize) -> &mut UiNode {
    let n = root.count();
    let mut left = k % n.max(1);
    let mut at = root;
    'down: loop {
        if left == 0 {
            return at;
        }
        left -= 1;
        // Which child holds the `left`-th remaining node.
        let mut pick = 0;
        for (i, c) in at.children.iter().enumerate() {
            let size = c.count();
            if left < size {
                pick = i;
                at = &mut at.children[pick];
                continue 'down;
            }
            left -= size;
        }
        // Not reached: `left` is below the subtree's size.
        return &mut at.children[pick];
    }
}

/// Random changes to a tree: nodes dropped, doubled, moved, relabelled, reshaped, wrapped.
fn mutate(s: &mut Src<'_>, screen: &mut Screen) {
    let bounds = screen.size.to_rect();
    let n = 1 + s.below(10);
    for k in 0..n {
        if s.done() {
            break;
        }
        let at = usize::from(s.u16());
        let how = s.below(12);
        let node_at = nth_mut(&mut screen.root, at);
        match how {
            0 | 1 => node_at.label = opt_text(s, 85),
            2 => node_at.value = opt_text(s, 80),
            3 => node_at.frame = frame(s, bounds, k),
            4 => node_at.role = role(s),
            5 => {
                let f = s.u8();
                node_at.visible ^= f & 1 != 0;
                node_at.enabled ^= f & 2 != 0;
                node_at.focused ^= f & 4 != 0;
                node_at.secure ^= f & 8 != 0;
                node_at.selected ^= f & 16 != 0;
                node_at.hittable ^= f & 32 != 0;
            }
            6 => {
                let i = s.below(node_at.children.len().max(1));
                if i < node_at.children.len() {
                    node_at.children.remove(i);
                }
            }
            7 => {
                let i = s.below(node_at.children.len().max(1));
                if let Some(c) = node_at.children.get(i).cloned() {
                    if c.count() < 400 {
                        node_at.children.push(c);
                    }
                }
            }
            8 | 9 => {
                let mut budget = 12;
                let new = subtree(s, bounds, k, 8, &mut budget);
                let i = s.below(node_at.children.len() + 1);
                node_at.children.insert(i, new);
            }
            10 => node_at.children.reverse(),
            _ => {
                let taken = std::mem::take(node_at);
                let deep = if s.chance(10) { 170 } else { s.below(6) };
                *node_at = wrap(s, taken, deep);
            }
        }
    }
}

/// A screen from the fuzzer's bytes: half built from nothing, half a real one changed.
/// Every secure node holds [`SECRET`].
pub fn screen(s: &mut Src<'_>) -> Screen {
    let real = real_screens();
    let mut out = if s.u8() & 1 == 0 && !real.is_empty() {
        let mut one = real[usize::from(s.u8()) % real.len()].1.clone();
        if s.chance(15) {
            let (id, name) = *s.pick(APPS);
            one.app_bundle_id = id.to_owned();
            one.app_name = Some(name.to_owned());
        }
        mutate(s, &mut one);
        one
    } else {
        let (w, h) = *s.pick(SIZES);
        let size = Size::new(w, h);
        let (id, name) = *s.pick(APPS);
        let mut budget = MAX_NODES;
        let bounds = if w > 0.0 {
            size.to_rect()
        } else {
            Rect::new(0.0, 0.0, 393.0, 852.0)
        };
        let mut root = UiNode::new(Role::Application, bounds).with_label(name);
        let windows = 1 + s.below(3);
        for _ in 0..windows {
            let mut w = UiNode::new(Role::Window, bounds);
            let kids = 1 + s.below(8);
            for i in 0..kids {
                if budget == 0 || s.done() {
                    break;
                }
                w.children.push(subtree(s, bounds, i, 0, &mut budget));
            }
            root.children.push(w);
        }
        Screen {
            tree_cut: s.chance(3),
            app_bundle_id: id.to_owned(),
            app_name: Some(name.to_owned()),
            size,
            root,
            keyboard_visible: s.chance(20),
            orientation: Orientation::Portrait,
        }
    };
    // As every intake does (the FFI, the runner wire, the text parser).
    if jarvis_proto::cut_tree(&mut out.root) {
        out.tree_cut = true;
    }
    hide_secrets(&mut out.root);
    out
}
