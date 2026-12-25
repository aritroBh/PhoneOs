//! A web page while one of its fields has the keyboard (`safari_form_keyboard`): the browser's
//! bar is small then and shows only the address, and where other keyboards have their
//! predictions this one has a bar with "Previous", "Next" and "Done".
//!
//! Assumed, since nobody captured it: that a tap on the small bar does nothing.

use jarvis_proto::{Role, UiNode};

use super::{
    empty_scope, full, other, rect, text_w, wrapped, Builder, BARE_KEYBOARD_Y, SCREEN_H, SCREEN_W,
};
use crate::app::Effect;

/// Top of the small bar.
pub(super) const SMALL_BAR_Y: f64 = 538.0;
/// Top of the bar with "Done".
const DONE_Y: f64 = 580.0;

impl Builder<'_> {
    /// The browser's small bar with the `address`.
    pub(super) fn small_bar(&mut self, address: &str) -> UiNode {
        let lower = rect(0.0, SMALL_BAR_Y, SCREEN_W, SCREEN_H - SMALL_BAR_Y);
        let shade = || other(rect(0.0, SMALL_BAR_Y, SCREEN_W, 98.0));
        // Its letters are smaller than a page's.
        let w = text_w(address, 300.0) * 0.63;
        let capsule = rect(SCREEN_W / 2.0 - w / 2.0 - 18.0, SMALL_BAR_Y, w + 36.0, 32.0);
        self.swallow(capsule, Role::Other("Other".to_owned()));
        let text = other(rect(capsule.x + 18.0, SMALL_BAR_Y + 9.0, w, 14.3))
            .with_label("Address")
            .with_value(format!("\u{200e}{address}"))
            .with_identifier("TabBarItemTitle");
        let bar = other(capsule)
            .with_identifier(
                "CapsuleNavigationBar?isSelected=true&isDistractionControlOverlayUp=false",
            )
            .selected(true)
            .with_children(vec![text]);
        other(full())
            .with_identifier("CapsuleViewController")
            .with_children(vec![other(lower).with_children(vec![
                wrapped(
                    lower,
                    3,
                    vec![
                        wrapped(lower, 2, vec![shade()]),
                        other(lower).with_children(vec![shade()]),
                    ],
                ),
                wrapped(capsule, 3, vec![bar]),
            ])])
    }

    /// The keyboard's bar: to the field before or after the one that has the keyboard (of
    /// `inputs`, all of the page), or no keyboard.
    pub(super) fn done_bar(&mut self) -> UiNode {
        let bar = rect(0.0, DONE_Y, SCREEN_W, 48.0);
        self.swallow(bar, Role::Toolbar);
        let at = self
            .inputs
            .iter()
            .position(|key| Some(key.as_str()) == self.focus);
        let before = at.and_then(|i| self.inputs.get(i.checked_sub(1)?)).cloned();
        let after = at.and_then(|i| self.inputs.get(i + 1)).cloned();
        let inner = rect(20.0, DONE_Y, 400.0, 48.0);
        let mut buttons = Vec::new();
        for (label, x, to) in [
            ("Previous", 20.0, before),
            ("Next", 74.0, after),
            ("Done", 370.0, Some(String::new())),
        ] {
            let frame = rect(x + 5.0, DONE_Y + 5.0, 40.0, 38.0);
            let enabled = to.is_some();
            if let Some(id) = to {
                let effect = Effect::Focus { id };
                self.press(frame, Role::Button, label, vec![effect], &empty_scope());
            }
            let button = UiNode::new(Role::Button, frame)
                .with_label(label)
                .enabled(enabled);
            buttons.push(
                other(rect(x, DONE_Y, 50.0, 48.0)).with_children(vec![wrapped(
                    frame,
                    2,
                    vec![button],
                )]),
            );
        }
        let holder = other(rect(20.0, DONE_Y, 0.0, 0.0))
            .visible(false)
            .with_children(vec![other(inner).with_children(buttons)]);
        let tools = UiNode::new(Role::Toolbar, bar)
            .with_label("Toolbar")
            .with_identifier("Toolbar")
            .with_children(vec![other(bar).with_children(vec![wrapped(
                inner,
                2,
                vec![holder],
            )])]);
        let around = rect(0.0, DONE_Y - 10.0, SCREEN_W, 68.0);
        let whole = rect(0.0, SMALL_BAR_Y, SCREEN_W, BARE_KEYBOARD_Y - SMALL_BAR_Y);
        other(whole).with_children(vec![wrapped(around, 2, vec![tools])])
    }
}
