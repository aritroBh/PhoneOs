//! The menu iOS 26 shows over a held row, a held icon or under a pressed button.
//!
//! Nothing of the app behind it is in the tree. The held thing's preview (`Other "Preview"`)
//! and the menu lie one over the other: the menu below the preview in the upper half of the
//! screen, above it in the lower half (`context_menu`, `p4c-modals-18-context-menu`,
//! `home_icon_menu`). A button's menu is the same list without a preview
//! (`p6b-safari-inputs-01-select`).
//!
//! Assumed, since nobody captured it: that the preview of a conversation or a mail is as large
//! as its row (a phone shows more of the contents), and where a button's menu stands.

use jarvis_proto::{Rect, Role, UiNode};
use serde_json::Value;

use super::{full, image, other, rect, scroll_bar, wrapped, Builder, SCREEN_H, SCREEN_W};
use crate::app::{AlertDef, Effect};

/// Width of a menu, height of one of its items, room above the first and below the last, and
/// the gap between the menu and the preview.
const MENU_W: f64 = 250.0;
const ITEM_H: f64 = 42.0;
const PAD: f64 = 10.0;
const GAP: f64 = 20.0;
/// How close to an edge of the screen a menu comes.
const MARGIN: f64 = 8.0;

/// Where the menu of `items` rows for something at `at` is.
fn place(at: Rect, items: usize) -> Rect {
    let h = 2.0 * PAD + ITEM_H * f64::from(u32::try_from(items).unwrap_or(1));
    let x = if at.width >= MENU_W {
        at.x + (at.width - MENU_W) / 2.0
    } else if at.center().x > SCREEN_W / 2.0 {
        at.max_x() - MENU_W
    } else {
        at.x
    };
    let y = if at.center().y < SCREEN_H / 2.0 {
        at.max_y() + GAP
    } else {
        at.y - GAP - h
    };
    rect(
        x.clamp(MARGIN, SCREEN_W - MENU_W - MARGIN),
        y.clamp(62.0, (SCREEN_H - 34.0 - h).max(62.0)),
        MENU_W,
        h,
    )
}

impl Builder<'_> {
    /// The windows of the app while the menu `def` is up, opened by something at `at`.
    pub(super) fn menu_windows(&mut self, def: &AlertDef, scope: &Value, at: Rect) -> Vec<UiNode> {
        // A touch anywhere else closes it.
        self.press(
            full(),
            Role::Other("Other".to_owned()),
            "",
            vec![Effect::Dismiss],
            scope,
        );
        let items: Vec<_> = def
            .buttons
            .iter()
            .filter(|b| b.when.as_ref().is_none_or(|w| self.truth(w, scope, false)))
            .collect();
        let m = place(at, items.len());
        let mut rows = Vec::new();
        let mut y = m.y + PAD;
        for b in items {
            let frame = rect(m.x, y, MENU_W, ITEM_H);
            y += ITEM_H;
            let label = self.text(&b.label, scope);
            let mut effects = vec![Effect::Dismiss];
            effects.extend(b.then.iter().cloned());
            self.press(frame, Role::Button, &label, effects, scope);
            let mut button = UiNode::new(Role::Button, frame).with_label(label);
            if let Some(icon) = &b.icon {
                let name = self.text(icon, scope);
                button.children.push(image(
                    &name,
                    rect(frame.x + 30.0, frame.y + 11.4, 20.0, 19.7),
                ));
            }
            rows.push(UiNode::new(Role::Cell, frame).with_children(vec![button]));
        }
        // Its scroll indicators, inset by its corners.
        let inner = rect(m.x, m.y + 30.0, MENU_W, (m.height - 60.0).max(1.0));
        let across = rect(m.x + 62.0, inner.y, 188.0, inner.height);
        for _ in 0..2 {
            rows.push(scroll_bar(true, inner, inner.height, 0.0, 0.0));
            rows.push(scroll_bar(false, across, across.width, 0.0, 0.0));
        }
        let top = rect(m.x, m.y, MENU_W, 44.0);
        let list = rect(m.x, m.y, MENU_W, SCREEN_H);
        let items = UiNode::new(Role::CollectionView, list).with_children(rows);
        let glass = wrapped(
            m,
            3,
            vec![
                wrapped(m, 2, vec![other(top)]),
                wrapped(m, 1, vec![other(top)]),
            ],
        );
        let menu = wrapped(
            m,
            2,
            vec![other(m).with_children(vec![other(m), items]), glass],
        );
        let title = self.text(&def.title, scope);
        let mut parts = vec![menu];
        if !title.is_empty() {
            let wide = rect(at.x - 50.0, at.y, at.width + 100.0, at.height);
            let preview = other(at).with_label("Preview").with_children(vec![
                other(at).with_children(vec![other(wide)]),
                wrapped(at, 3, vec![other(at).with_label(title)]),
            ]);
            // The upper one comes first.
            let first = usize::from(at.y > m.y);
            parts.insert(first, preview);
        }
        vec![
            UiNode::new(Role::Window, full()).with_children(vec![other(full())
                .with_children(vec![other(full()), other(full()).with_children(parts)])]),
            UiNode::new(Role::Window, full())
                .with_children(vec![other(full()).with_children(vec![other(full())])]),
        ]
    }
}
