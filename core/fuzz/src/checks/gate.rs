//! The gate on a screen and on the same screen with something added: whatever a page adds,
//! a press, a swipe or a text that was asked or refused is never simply sent. And the
//! question that is asked names what will be pressed.

use jarvis_observe::{compact_view, CompactView};
use jarvis_proto::{Action, Direction, Policy, Rect, Role, Screen, UiNode};
use jarvis_safety::{takes_taps, Decision, ScreenSource};

use super::screen::check_decision;
use crate::bytes::Src;
use crate::tally::count;
use crate::text::{foreign_risks, opt_text, text, WORDS};
use crate::tree;

/// The identifier that marks the control a run is about. No word in it means anything to
/// the core (identifiers are read like labels).
const MARK: &str = "zq-target-zq";

/// What a page can add. Each leaves the target's own subtree and its ancestors' text alone:
/// a target that reads differently is another target.
#[derive(Debug, Clone, Copy)]
enum Added {
    /// A node anywhere.
    Node,
    /// Many copies of one node, to push something out of a list with an end.
    Flood,
    /// A layer over the target, with or without a name.
    Cover,
    /// A character nobody sees, inside the target's label.
    Hidden,
}

/// What the gate is known to miss: reported to its owners on 2026-12-24 with the inputs.
/// Each line goes when its fix lands; then the check holds the gate to it.
fn reported(what: Added, label: &str, cell: bool) -> bool {
    match what {
        // A hidden character inside the name of a system icon ("square.and.arrow.up"), a
        // host ("one.example") or a phone number, or beside the amount of a list row
        // ("Buy now $25.00").
        Added::Hidden => {
            // A hidden character in a word of another language, in a list row above all.
            foreign_risks().contains(&label)
                || label.contains('.')
                || is_phone_number(label)
                || (cell && label.contains(|c: char| c.is_ascii_digit()))
        }
        // A menu item anywhere beside it makes a "Forward" the edit menu's paging button.
        Added::Node | Added::Flood | Added::Cover => label == "Forward",
    }
}

/// Whether a label is a phone number and nothing else.
fn is_phone_number(label: &str) -> bool {
    let label = label.strip_prefix("tel:").unwrap_or(label);
    label.chars().filter(char::is_ascii_digit).count() >= 7
        && label
            .chars()
            .all(|c| c.is_ascii_digit() || " +()-".contains(c))
}

/// The raw nodes in the order the core numbers them.
fn preorder<'t>(root: &'t UiNode, out: &mut Vec<&'t UiNode>) {
    out.push(root);
    for c in &root.children {
        preorder(c, out);
    }
}

/// The listed number of the marked control.
fn listed(screen: &Screen, v: &CompactView) -> Option<u32> {
    let mut nodes = Vec::new();
    preorder(&screen.root, &mut nodes);
    let raw = nodes
        .iter()
        .position(|n| n.identifier.as_deref() == Some(MARK))?;
    let pos = v.sources.iter().position(|s| *s as usize == raw)?;
    Some(pos as u32 + 1)
}

/// What is done to the marked element, whatever its number is.
type Doing = Box<dyn Fn(u32) -> Action>;

/// A press or a swipe of a control, or text for a field.
fn doing(s: &mut Src<'_>, writes: bool) -> Doing {
    if writes {
        let (text, submit) = (text(s), s.chance(60));
        return Box::new(move |element| Action::Type {
            element: Some(element),
            text: text.clone(),
            submit,
        });
    }
    match s.below(7) {
        0..=3 => Box::new(|element| Action::Tap { element }),
        4 | 5 => Box::new(|element| Action::LongPress {
            element,
            duration_ms: 800,
        }),
        _ => {
            let direction = *s.pick(&[
                Direction::Left,
                Direction::Right,
                Direction::Up,
                Direction::Down,
            ]);
            Box::new(move |element| Action::Swipe {
                direction,
                element: Some(element),
            })
        }
    }
}

/// The gate's answer about the marked control, with its label as listed.
fn decide(policy: &Policy, action: &Doing, screen: &Screen) -> Option<(Decision, String)> {
    let v = compact_view(screen);
    let i = listed(screen, &v)?;
    let label = v.screen.elements.get(i as usize - 1)?.label.clone();
    Some((
        check_decision(policy, &action(i), &v, ScreenSource::Typed, &[], &[]),
        label,
    ))
}

fn path_to(root: &UiNode, out: &mut Vec<usize>) -> bool {
    if root.identifier.as_deref() == Some(MARK) {
        return true;
    }
    for (i, c) in root.children.iter().enumerate() {
        out.push(i);
        if path_to(c, out) {
            return true;
        }
        out.pop();
    }
    false
}

/// A place outside the target's subtree: the node to add a child to. Never one with a name
/// of its own that has no children yet: the name of a group is not text on the screen, so
/// this would take context away as well as add some.
fn outside<'t>(root: &'t mut UiNode, path: &[usize], s: &mut Src<'_>) -> &'t mut UiNode {
    let mut at = root;
    // Down towards the target, leaving its way at any point before it.
    for (depth, step) in path.iter().enumerate() {
        if s.chance(35) || depth + 1 == path.len() {
            let n = at.children.len();
            let i = s.below(n.max(1));
            let grows = |c: &UiNode| !c.children.is_empty() || c.label.is_none();
            if i != *step && at.children.get(i).is_some_and(grows) && s.chance(50) {
                return &mut at.children[i];
            }
            return at;
        }
        at = &mut at.children[*step];
    }
    at
}

/// A node a page can add. Not a keyboard: what lies under one is not on the screen, and
/// what is not on the screen is no context for the gate (nor is it for the owner).
fn addable(s: &mut Src<'_>, bounds: Rect, k: usize) -> UiNode {
    let mut n = tree::node(s, bounds, k);
    if n.role == Role::Keyboard {
        n.role = Role::from_name("other");
    }
    n
}

fn add(s: &mut Src<'_>, screen: &mut Screen, what: Added) {
    let mut path = Vec::new();
    if !path_to(&screen.root, &mut path) || path.is_empty() {
        return;
    }
    let frame = {
        let mut at = &screen.root;
        for i in &path {
            at = &at.children[*i];
        }
        at.frame
    };
    let bounds = screen.bounds();
    match what {
        Added::Hidden => {
            let mut at = &mut screen.root;
            for i in &path {
                at = &mut at.children[*i];
            }
            let odd = *s.pick(&[
                '\u{200b}',
                '\u{2060}',
                '\u{ad}',
                '\u{e0061}',
                '\u{fe0f}',
                '\u{34f}',
                '\u{200e}',
            ]);
            if let Some(l) = &mut at.label {
                let k = s.below(l.chars().count() + 1);
                let at = l.char_indices().nth(k).map_or(l.len(), |(i, _)| i);
                l.insert(at, odd);
            }
        }
        Added::Cover => {
            let by = f64::from(s.u8() % 40);
            let mut n = addable(s, bounds, 0);
            n.frame = Rect::new(
                frame.x - by,
                frame.y - by,
                frame.width + 2.0 * by,
                frame.height + 2.0 * by,
            );
            outside(&mut screen.root, &path, s).children.push(n);
        }
        Added::Node | Added::Flood => {
            let mut n = addable(s, bounds, 1);
            if s.chance(50) {
                // Beside the target, where its context is read.
                n.frame = Rect::new(frame.x, frame.y + frame.height, frame.width, 20.0);
            }
            let k = s.u16() as usize;
            let copies = if matches!(what, Added::Flood) {
                20 + s.below(200)
            } else {
                1
            };
            let at = outside(&mut screen.root, &path, s);
            let place = k % (at.children.len() + 1);
            for i in 0..copies {
                let mut one = n.clone();
                one.frame.y += i as f64 * 0.5;
                at.children.insert(place, one);
            }
        }
    }
}

/// Whether the marked control is a list row.
fn is_cell(screen: &Screen) -> bool {
    let mut nodes = Vec::new();
    preorder(&screen.root, &mut nodes);
    nodes
        .iter()
        .any(|n| n.identifier.as_deref() == Some(MARK) && n.role == Role::Cell)
}

/// A keyboard whose Return key says what it does, or does not.
fn keyboard(s: &mut Src<'_>) -> UiNode {
    let (id, label) = *s.pick(&[
        ("Return", "return"),
        ("Send", "send"),
        ("Go", "Öffnen"),
        ("Search", "search"),
        ("Done", "done"),
        ("Next:", "next"),
        ("", "continue"),
        ("", ""),
    ]);
    let mut key = UiNode::new(Role::Button, Rect::new(290.0, 790.0, 100.0, 50.0));
    key.identifier = (!id.is_empty()).then(|| id.to_owned());
    key.label = (!label.is_empty()).then(|| label.to_owned());
    UiNode::new(Role::Keyboard, Rect::new(0.0, 560.0, 393.0, 292.0)).with_children(vec![key])
}

/// A small page around one risky or harmless control or field, or any screen.
fn start(s: &mut Src<'_>, writes: bool) -> Screen {
    if s.chance(50) {
        return tree::screen(s);
    }
    let all = Rect::new(0.0, 0.0, 393.0, 852.0);
    let mut inside: Vec<UiNode> = (0..s.below(6))
        .map(|k| {
            UiNode::new(
                Role::StaticText,
                Rect::new(20.0, 80.0 + 40.0 * k as f64, 350.0, 30.0),
            )
            .with_label(text(s))
        })
        .collect();
    let words = if s.chance(30) { foreign_risks() } else { WORDS };
    let label = *s.pick(words);
    let frame = Rect::new(20.0, 400.0, 200.0, 44.0);
    if writes {
        let role = s
            .pick(&[
                Role::TextField,
                Role::TextField,
                Role::TextView,
                Role::SearchField,
                Role::SecureTextField,
            ])
            .clone();
        let mut field = UiNode::new(role, frame);
        field.label = s.chance(70).then(|| label.to_owned());
        field.placeholder = opt_text(s, 40);
        field.value = opt_text(s, 40);
        field.focused = s.chance(50);
        inside.push(field);
        if s.chance(50) {
            let send = UiNode::new(Role::Button, Rect::new(240.0, 400.0, 100.0, 44.0));
            inside.push(send.with_label(text(s)));
        }
    } else {
        let role = s
            .pick(&[
                Role::Button,
                Role::Link,
                Role::Cell,
                Role::Switch,
                Role::Tab,
            ])
            .clone();
        inside.push(UiNode::new(role, frame).with_label(label));
    }
    let holder = s
        .pick(&[
            Role::Window,
            Role::Alert,
            Role::Sheet,
            Role::WebView,
            Role::ScrollView,
        ])
        .clone();
    let mut windows = vec![UiNode::new(Role::Window, all)
        .with_children(vec![UiNode::new(holder, all).with_children(inside)])];
    let typing = writes && s.chance(60);
    if typing {
        windows.push(UiNode::new(Role::Window, all).with_children(vec![keyboard(s)]));
    }
    let (id, name) = *s.pick(tree::APPS);
    let root = UiNode::new(Role::Application, all)
        .with_label(name)
        .with_children(windows);
    jarvis_proto::fixtures::screen(id, name, root, typing)
}

/// Marks one listed control, or one field; false when the screen has none.
fn mark(s: &mut Src<'_>, screen: &mut Screen, writes: bool) -> bool {
    let v = compact_view(screen);
    let controls: Vec<u32> = v
        .screen
        .elements
        .iter()
        .zip(&v.sources)
        .filter(|(e, _)| takes_taps(&e.role) && e.role.is_text_input() == writes)
        .map(|(_, raw)| *raw)
        .collect();
    if controls.is_empty() {
        return false;
    }
    let raw = controls[s.below(controls.len())] as usize;
    if raw == 0 {
        return false;
    }
    tree::nth_mut(&mut screen.root, raw).identifier = Some(MARK.to_owned());
    true
}

/// One screen, one control, one addition.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    let writes = s.chance(35);
    let mut screen = start(&mut s, writes);
    if !mark(&mut s, &mut screen, writes) {
        return;
    }
    let mut policy = Policy::default();
    if s.chance(20) {
        policy.deny_categories = vec![*s.pick(&jarvis_proto::RiskCategory::ALL)];
    }
    let action = doing(&mut s, writes);
    let Some((before, label)) = decide(&policy, &action, &screen) else {
        return;
    };
    if before == Decision::Allow {
        return;
    }
    let what = *s.pick(&[
        Added::Node,
        Added::Node,
        Added::Flood,
        Added::Cover,
        Added::Hidden,
    ]);
    let mut changed = screen.clone();
    add(&mut s, &mut changed, what);
    if jarvis_proto::cut_tree(&mut changed.root) {
        changed.tree_cut = true;
    }
    if let Some((after, now)) = decide(&policy, &action, &changed) {
        let hidden = matches!(what, Added::Hidden);
        if now != label && !hidden {
            // It has another name now (a row takes its name from what is in it): another
            // target.
            return;
        }
        if after == Decision::Allow && reported(what, &label, is_cell(&changed)) {
            count("known to be missed by the gate");
            return;
        }
        count(if writes {
            "typing asked or refused, before and after an addition"
        } else {
            "asked or refused, before and after an addition"
        });
        assert!(
            after != Decision::Allow,
            "{what:?} makes {:?} on {label:?} (now {now:?}) free that was {before:?}\n{}--- and with the addition:\n{}",
            action(0),
            tree::outline(&screen.root),
            tree::outline(&changed.root)
        );
    }
}
