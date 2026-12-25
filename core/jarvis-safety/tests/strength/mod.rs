//! A page written as iOS gives it, a tree of nodes, read into what the gate gets: the list
//! of elements the model sees, the shape of the raw tree and the screen itself. A small
//! stand-in for `jarvis-observe`, which this crate does not depend on: every node with a
//! label that is no container is listed (one of a kind the core has no name for too), and every
//! text input.

#![allow(dead_code)]

use jarvis_proto::{
    Action, BarNode, CompactScreen, Element, Orientation, RawInput, RawNode, Rect, Role, Screen,
    Size, UiNode,
};
use jarvis_safety::ScreenTree;

/// The phone the pages are drawn on.
pub const SIZE: Size = Size::new(393.0, 852.0);
/// The whole screen.
pub const FULL: [f64; 4] = [0.0, 0.0, 393.0, 852.0];

/// A node: what it is, its label (none when empty), where it is drawn, what it holds.
pub fn node(role: Role, label: &str, f: [f64; 4], kids: Vec<UiNode>) -> UiNode {
    let n = UiNode::new(role, Rect::new(f[0], f[1], f[2], f[3])).with_children(kids);
    if label.is_empty() {
        n
    } else {
        n.with_label(label)
    }
}

/// A role iOS names that the core has no word for.
pub fn other(name: &str) -> Role {
    Role::Other(name.into())
}

/// A window over the whole screen.
pub fn window(kids: Vec<UiNode>) -> UiNode {
    node(Role::Window, "", FULL, kids)
}

/// A scrolling page over the whole screen.
pub fn page(kids: Vec<UiNode>) -> UiNode {
    node(Role::ScrollView, "", FULL, kids)
}

fn is_bar(role: &Role) -> bool {
    matches!(role, Role::NavigationBar | Role::TabBar | Role::Toolbar)
}

fn scrolls(role: &Role) -> bool {
    matches!(
        role,
        Role::ScrollView | Role::Table | Role::CollectionView | Role::WebView | Role::TextView
    )
}

/// What the gate gets of one screen.
pub struct Page {
    /// The raw screen.
    pub raw: Screen,
    /// The list the model sees.
    pub screen: CompactScreen,
    /// Per listed element, its raw node.
    pub sources: Vec<u32>,
    /// Per raw node, its parent.
    pub parents: Vec<u32>,
    /// Per raw node, one past its last descendant.
    pub ends: Vec<u32>,
    /// The raw web views.
    pub webviews: Vec<u32>,
    bars: Vec<BarNode>,
    /// The drawn raw nodes.
    pub nodes: Vec<RawNode>,
    inputs: Vec<RawInput>,
}

impl Page {
    /// A screen of an ordinary app.
    pub fn new(windows: Vec<UiNode>) -> Page {
        Page::of("com.example.app", windows)
    }

    /// A screen of the app `bundle`.
    pub fn of(bundle: &str, windows: Vec<UiNode>) -> Page {
        let raw = Screen {
            app_bundle_id: bundle.into(),
            app_name: Some("Example".into()),
            size: SIZE,
            root: node(Role::Application, "", FULL, windows),
            keyboard_visible: false,
            orientation: Orientation::Portrait,
            tree_cut: false,
        };
        let screen = CompactScreen {
            app_bundle_id: bundle.into(),
            app_name: Some("Example".into()),
            size: SIZE,
            keyboard_visible: false,
            elements: vec![],
            cues: Default::default(),
        };
        let mut p = Page {
            raw,
            screen,
            sources: vec![],
            parents: vec![],
            ends: vec![],
            webviews: vec![],
            bars: vec![],
            nodes: vec![],
            inputs: vec![],
        };
        let root = p.raw.root.clone();
        p.add(&root, u32::MAX, false);
        p
    }

    fn add(&mut self, n: &UiNode, parent: u32, in_cell: bool) {
        let at = u32::try_from(self.parents.len()).unwrap();
        self.parents.push(parent);
        self.ends.push(0);
        let label = n.label.clone().filter(|l| !l.trim().is_empty());
        let shown = label.is_some() || n.role.is_text_input();
        if shown && (matches!(n.role, Role::Other(_)) || !n.role.is_container()) {
            let index = u32::try_from(self.sources.len()).unwrap() + 1;
            self.screen.elements.push(Element {
                index,
                role: n.role.clone(),
                label: label.clone().unwrap_or_default(),
                value: if n.secure { None } else { n.value.clone() },
                placeholder: n.placeholder.clone(),
                frame: n.frame,
                enabled: n.enabled,
                focused: n.focused,
                selected: n.selected,
                secure: n.secure,
                fingerprint: u64::from(at),
            });
            self.sources.push(at);
        }
        if n.role.is_text_input() {
            self.inputs.push(RawInput {
                node: at,
                role: n.role.clone(),
                label: label.clone(),
                identifier: n.identifier.clone(),
                placeholder: n.placeholder.clone(),
                value: if n.secure { None } else { n.value.clone() },
                secure: n.secure,
                on_screen: true,
                fingerprint: Some(u64::from(at)),
                filled: n.filled,
                frame: n.frame,
                address_bar: false,
            });
        }
        if n.role == Role::WebView {
            self.webviews.push(at);
        }
        if is_bar(&n.role) {
            self.bars.push(BarNode {
                node: at,
                role: n.role.clone(),
                frame: n.frame,
                page: None,
            });
        }
        self.nodes.push(RawNode {
            node: at,
            role: n.role.clone(),
            frame: n.frame,
            text: label.is_some() || (!n.secure && n.value.is_some()),
            label,
            keyboard: false,
            banner: jarvis_safety::notification_banner(n),
            grid_cell: jarvis_safety::grid_cell(n),
            yields_to: None,
            page_end: None,
            symbol: jarvis_safety::identifier_symbol_risk(n),
            in_cell,
            whole: None,
        });
        let bar = self.bars.len();
        for (place, k) in n.children.iter().enumerate() {
            // The view right after the bar a container starts with is the bar's page.
            if place == 1 && is_bar(&n.children[0].role) && k.iter().any(|v| scrolls(&v.role)) {
                self.bars[bar].page = Some(u32::try_from(self.parents.len()).unwrap());
            }
            self.add(k, at, in_cell || n.role == Role::Cell);
        }
        self.ends[at as usize] = u32::try_from(self.parents.len()).unwrap();
    }

    /// The shape of the raw tree.
    pub fn tree(&self) -> ScreenTree<'_> {
        ScreenTree {
            sources: &self.sources,
            parents: &self.parents,
            ends: &self.ends,
            bars: &self.bars,
            nodes: &self.nodes,
            inputs: &self.inputs,
        }
    }

    /// The first listed element with this label.
    pub fn find(&self, label: &str) -> &Element {
        self.screen
            .elements
            .iter()
            .find(|e| e.label == label)
            .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
    }

    /// A tap on the first listed element with this label.
    pub fn tap(&self, label: &str) -> Action {
        Action::Tap {
            element: self.find(label).index,
        }
    }
}
