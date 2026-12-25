//! The keys of the software keyboard that a text can be typed with by touching them, one after
//! the other. The way out where iOS loses characters of a text that is sent as a whole
//! (`docs/research/iphone/xcuitest-speed.md`, rule 19).

use jarvis_proto::{Rect, Role, UiNode};

use crate::compact::names_return_key;

/// Deepest node of a keyboard that is looked at. In iOS 26 and 27 the keys are four levels
/// below the `Keyboard` node.
const MAX_KEY_DEPTH: usize = 12;

/// What a key does when it is touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCap {
    /// Types this character.
    Char(char),
    /// Changes what the letters type: small or capital. Beside the numbers iOS has the key
    /// for more signs at this place.
    Shift,
    /// Shows other keys: the numbers, or the letters again.
    More,
}

/// A key of the keyboard on screen.
#[derive(Debug, Clone, PartialEq)]
pub struct TypingKey {
    /// What it does.
    pub cap: KeyCap,
    /// By what the runner finds it again: iOS's identifier for a key that types no letter,
    /// else the label.
    pub name: String,
    /// Where it is.
    pub frame: Rect,
}

/// The keys of `keyboard` (a `Keyboard` node) that type one character, and the two that change
/// what the others type. Told by a label of one character or by iOS's own identifiers, never
/// by a word, and only when the key lies inside the keyboard. Not among them: Return in any
/// of its forms, Delete, the emoji and dictation keys, and the suggestions above.
pub(crate) fn typing_keys(keyboard: &UiNode) -> Vec<TypingKey> {
    let mut out = Vec::new();
    let mut stack: Vec<(&UiNode, usize)> = vec![(keyboard, 0)];
    while let Some((n, depth)) = stack.pop() {
        if !n.visible || depth > MAX_KEY_DEPTH {
            continue;
        }
        if let Some((cap, name)) = cap_of(n).filter(|_| inside(n.frame, keyboard.frame)) {
            out.push(TypingKey {
                cap,
                name: name.to_owned(),
                frame: n.frame,
            });
        }
        stack.extend(n.children.iter().rev().map(|c| (c, depth + 1)));
    }
    out
}

/// What the key `n` does, and its name.
fn cap_of(n: &UiNode) -> Option<(KeyCap, &str)> {
    if !n.enabled || !matches!(n.role, Role::Key | Role::Button) {
        return None;
    }
    let id = n.identifier.as_deref().unwrap_or_default().trim();
    if names_return_key(id) {
        return None;
    }
    match id {
        "shift" => return Some((KeyCap::Shift, id)),
        "more" => return Some((KeyCap::More, id)),
        "space" => return Some((KeyCap::Char(' '), id)),
        _ => {}
    }
    let label = n.label.as_deref().unwrap_or_default();
    if n.role == Role::Key && (label == " " || label == "space") {
        return Some((KeyCap::Char(' '), label));
    }
    let mut chars = label.trim().chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if n.role == Role::Key && !c.is_control() => Some((KeyCap::Char(c), label)),
        _ => None,
    }
}

fn inside(key: Rect, keyboard: Rect) -> bool {
    !key.is_empty() && keyboard.contains(key.center())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_proto::fixtures::rect;

    /// The page with the letters as iOS 26 and 27 report it (`p6b-safari-inputs-11`), cut to
    /// one key of each kind.
    #[test]
    fn only_keys_that_type_are_keys() {
        let key = |role: Role, label: &str, id: &str, x: f64| {
            UiNode::new(role, rect(x, 660.0, 43.0, 56.0))
                .with_label(label)
                .with_identifier(id)
        };
        let area = rect(0.0, 653.0, 440.0, 245.0);
        let keyboard = UiNode::new(Role::Keyboard, area).with_children(vec![
            UiNode::new(Role::Key, rect(0.0, 653.0, 0.0, 0.0)).with_label("Padding-Left"),
            key(Role::Key, "q", "", 4.0),
            key(Role::Button, "shift", "shift", 50.0),
            key(Role::Key, "delete", "delete", 100.0),
            key(Role::Key, "numbers", "more", 150.0),
            key(Role::Key, "space", "space", 200.0),
            key(Role::Button, "go", "Go", 250.0),
            key(Role::Button, "x", "", 300.0),
            key(Role::Key, "w", "", 350.0).enabled(false),
            key(Role::Key, "e", "", 600.0),
        ]);
        let keys = typing_keys(&keyboard);
        let keys: Vec<(KeyCap, &str)> = keys.iter().map(|k| (k.cap, k.name.as_str())).collect();
        assert_eq!(
            keys,
            [
                (KeyCap::Char('q'), "q"),
                (KeyCap::Shift, "shift"),
                (KeyCap::More, "more"),
                (KeyCap::Char(' '), "space")
            ]
        );
    }
}
