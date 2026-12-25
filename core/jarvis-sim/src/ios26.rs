//! The iOS 26 look: an app's definition drawn as the tree a real iOS 26 app reports.
//!
//! The first ten simulated apps draw one node per element. Real trees are 100 to 400 nodes
//! deep in wrappers, with rows that are a cell, five wrappers, a button, images and texts,
//! two copies of every scroll indicator, and a keyboard of forty keys. The shapes here are
//! copied from the captured trees of an iPhone 17 Pro Max simulator on iOS 26.5
//! (`jarvis-observe/tests/fixtures/ios26`, `jarvis-agent/tests/fixtures/ios26_probes*`):
//!
//! | part | copied from |
//! |---|---|
//! | list rows, switches, sections, search toolbar | `settings_root`, `settings_general`, `controls` |
//! | tab bar, keyboard, text rows | `login_keyboard` |
//! | alert, permission alert, action sheet | `alert_dialog`, `alert_notification_permission_springboard`, `p4c-modals-02` |
//! | web page, address bar | `p6a-safari-page-01`, `run147-safari-form-07` |
//! | the same with the keyboard up | `safari_form_keyboard` |
//! | home screen | `springboard_home` |
//! | wheels, month grid | `controls`, `p4d-controls-10` |
//! | menu of a held row, of an icon, of a button | `context_menu`, `p4c-modals-18`, `home_icon_menu`, `p6b-safari-inputs-01-select` |
//! | the system's search | `spotlight_settings`, `spotlight_search_key`; its suggestions: `ios27/fact-spotlight-rows-01` |
//!
//! Cells of apps nobody captured (messages, mail, chats, food) use the generic UIKit shape: a
//! labelled `Cell` whose texts are its children. That shape is an assumption.
//!
//! # Layout
//!
//! The screen is 440 x 956 points. A screen's `elements` fill it under the navigation bar;
//! an element without a `frame` is stacked in a column. `kind` picks the shape:
//!
//! * `list`: a scrolling collection view over the whole screen, its content inset by the
//!   bars (rows under the tab bar are in the tree, as on a phone). Its children are rows.
//! * `row`: a settings-style row (`label`, `detail`, `subtitle`, `icon`, `switch`,
//!   `selected`); `cell`: a UIKit cell with the same fields and free `children`.
//! * `header`, `note`: a section's title, a paragraph; `field`: a text input in a row
//!   (`placeholder`, `bind`); `wheel`: a picker wheel (`options`, `bind`).
//! * On a web page (`web`): `h` a heading, `p` a paragraph, `link`; everything else by `role`.
//!   The page keeps its off-screen nodes, flagged not visible.
//! * `remote`: the share sheet's container, whose nodes report no usable position.
//! * no `kind`: one node of `role`, with its `icon` and `children` inside.
//!
//! `columns` lays children out as a grid. `overlays` do not scroll. The home screen is drawn
//! from its state: `pages` (lists of `{name, app, badge}`), `dock`, `page`. An icon without
//! `app` opens an app the runner cannot identify ([`ELSEWHERE`]). Its "Search" opens the
//! system's search ([`SPOTLIGHT`], drawn from what [`crate::search`] found).

mod menu;
mod spotlight;
mod web;

use std::collections::BTreeMap;

use jarvis_proto::{Rect, Role, Size, UiNode};
use serde_json::Value;

use crate::app::{AlertDef, Effect, ElementDef, ScreenDef};
use crate::engine::{
    get_path, reveal_shift, AppRuntime, Hit, HitAction, Rendered, ScrollRegion, SwipeRow, Wheel,
};
use crate::expr::{display, eval, eval_bool, render_string, truthy, Env};
use crate::input::{reported, InputDef};
use crate::search::Section;

/// Screen width in points (iPhone 17 Pro Max, portrait).
pub const SCREEN_W: f64 = 440.0;
/// Screen height in points.
pub const SCREEN_H: f64 = 956.0;
/// The screen as a size.
pub const SCREEN_SIZE: Size = Size::new(SCREEN_W, SCREEN_H);

/// Top of the navigation bar (under the status bar).
const NAV_Y: f64 = 62.0;
/// Bottom of a bar with a large title (`settings_root`).
const LARGE_NAV_END: f64 = 168.0;
/// Bottom of a bar with a small title.
const INLINE_NAV_END: f64 = 116.0;
/// Top of the tab bar (`login_keyboard`).
const TAB_Y: f64 = 873.0;
/// Top of the floating toolbar (`settings_root`).
const TOOLBAR_Y: f64 = 870.0;
/// Top of the keyboard with its prediction bar (`login_keyboard`).
pub const KEYBOARD_Y: f64 = 611.0;
/// Top of a keyboard without that bar (`spotlight_settings`, `safari_form_keyboard`).
const BARE_KEYBOARD_Y: f64 = 638.0;
/// Top of a web page's content and of the browser's bar (`p6a-safari-page-01`).
const WEB_TOP: f64 = 62.0;
const WEB_BAR_Y: f64 = 858.0;
/// Space the home indicator takes at the bottom of a screen without a bar.
const HOME_INDICATOR: f64 = 34.0;
/// Average width of one character of 17-point text, measured on the captured rows
/// ("Home Screen & App Library", 25 characters in 216 pt).
const CHAR_W: f64 = 8.7;
/// The app every icon without a simulated app opens: the runner cannot identify it, so its
/// screen is the application node alone (`jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID`).
pub const ELSEWHERE: &str = "elsewhere";
/// The app the system's search is: its own process on iOS 26 (`com.apple.Spotlight`).
pub const SPOTLIGHT: &str = "spotlight";
/// The identifier of its field, and the state variable that holds what is typed there.
const SPOTLIGHT_FIELD: &str = "SpotlightSearchField";
const SPOTLIGHT_QUERY: &str = "query";
/// Points per row of a picker wheel.
pub const WHEEL_ROW: f64 = 32.0;

fn rect(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}

fn full() -> Rect {
    rect(0.0, 0.0, SCREEN_W, SCREEN_H)
}

/// The wrapper node iOS trees are full of.
fn other(frame: Rect) -> UiNode {
    UiNode::new(Role::Other("Other".to_owned()), frame)
}

/// `children` inside `levels` nested wrappers of the same frame.
fn wrapped(frame: Rect, levels: usize, children: Vec<UiNode>) -> UiNode {
    let mut node = other(frame).with_children(children);
    for _ in 1..levels.max(1) {
        node = other(frame).with_children(vec![node]);
    }
    node
}

/// Width of `text` on one line, at most `max`.
fn text_w(text: &str, max: f64) -> f64 {
    let n = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    (f64::from(n) * CHAR_W).clamp(9.0, max.max(9.0))
}

/// Lines `text` takes in a column `w` points wide.
fn lines(text: &str, w: f64) -> f64 {
    let n = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    (f64::from(n) * CHAR_W / w.max(1.0)).ceil().max(1.0)
}

fn static_text(text: &str, frame: Rect) -> UiNode {
    UiNode::new(Role::StaticText, frame).with_label(text)
}

/// An image; its label is the symbol's first word, as iOS names SF Symbols it has a word
/// for ("clock" for `clock.fill`); a chevron has none.
fn image(name: &str, frame: Rect) -> UiNode {
    let node = UiNode::new(Role::Image, frame).with_identifier(name);
    let word = name.split('.').next().unwrap_or_default();
    if word.is_empty() || word == "chevron" {
        node
    } else {
        node.with_label(word)
    }
}

/// One of iOS's scroll indicators, with its thumb. Every scrolling view reports each twice.
fn scroll_bar(vertical: bool, view: Rect, content: f64, offset: f64, max: f64) -> UiNode {
    let len = if vertical { view.height } else { view.width };
    let pages = if len > 0.0 {
        (content / len).ceil().max(1.0)
    } else {
        1.0
    };
    let percent = if max > 0.0 {
        (offset / max * 100.0).round()
    } else {
        0.0
    };
    let thumb = (len / pages).max(7.0);
    let at = (len - thumb) * percent / 100.0;
    let (frame, thumb) = if vertical {
        (
            rect(view.max_x() - 33.0, view.y, 30.0, view.height),
            rect(view.max_x() - 6.0, view.y + at, 3.0, thumb),
        )
    } else {
        (
            rect(view.x, view.max_y() - 33.0, view.width, 30.0),
            rect(view.x + at, view.max_y() - 6.0, thumb, 3.0),
        )
    };
    other(frame)
        .with_label(format!(
            "{} scroll bar, {pages} {}",
            if vertical { "Vertical" } else { "Horizontal" },
            if pages > 1.0 { "pages" } else { "page" }
        ))
        .with_value(format!("{percent}%"))
        .with_children(vec![other(thumb)])
}

/// The fade at the bottom of every collection view on iOS 26 (`settings_root`).
fn dimming() -> UiNode {
    let r = rect(0.0, 815.2, SCREEN_W, 140.8);
    other(r).with_children(vec![
        UiNode::new(Role::Image, rect(-120.0, 820.0, 680.0, 272.0))
            .with_identifier("AdditionalDimmingOverlay"),
        wrapped(r, 3, Vec::new()),
        other(r).with_children(vec![other(r), other(r)]),
    ])
}

fn shift(node: &mut UiNode, dx: f64, dy: f64) {
    node.frame.x += dx;
    node.frame.y += dy;
    for c in &mut node.children {
        shift(c, dx, dy);
    }
}

/// Flags every node whose own frame is off the screen, as the runner does.
fn flag_off_screen(node: &mut UiNode) {
    if node.frame.is_empty() || !node.frame.intersects(&full()) {
        node.visible = false;
    }
    for c in &mut node.children {
        flag_off_screen(c);
    }
}

fn empty_scope() -> Value {
    Value::Object(serde_json::Map::new())
}

/// The free part of the screen: what bars leave.
#[derive(Debug, Clone, Copy)]
struct Insets {
    top: f64,
    bottom: f64,
}

struct Builder<'a> {
    rt: &'a AppRuntime,
    focus: Option<&'a str>,
    /// The keyboard is up (the focused input is on this screen).
    keyboard: bool,
    hits: Vec<Hit>,
    rows: Vec<SwipeRow>,
    scrolls: Vec<ScrollRegion>,
    wheels: Vec<Wheel>,
    focus_found: bool,
    return_key: String,
    insets: Insets,
    web: bool,
    /// Keys of the text inputs of a web page, in their order.
    inputs: Vec<String>,
}

impl<'a> Builder<'a> {
    fn env<'e>(&'e self, scope: &'e Value) -> Env<'e> {
        Env::new().with(scope).with(&self.rt.state)
    }

    fn text(&self, template: &str, scope: &Value) -> String {
        render_string(template, &self.env(scope))
    }

    fn opt(&self, template: &Option<String>, scope: &Value) -> String {
        template
            .as_deref()
            .map(|t| self.text(t, scope))
            .unwrap_or_default()
    }

    fn truth(&self, expr: &str, scope: &Value, default: bool) -> bool {
        eval_bool(expr, &self.env(scope)).unwrap_or(default)
    }

    /// The scopes an element is instantiated in (one, or one per list item).
    fn instances(&self, def: &ElementDef, scope: &Value) -> Vec<Value> {
        let Some(list_expr) = &def.for_each else {
            return vec![scope.clone()];
        };
        let items = match eval(list_expr, &self.env(scope)) {
            Ok(Value::Array(a)) => a,
            _ => Vec::new(),
        };
        let name = def.item.clone().unwrap_or_else(|| "item".to_owned());
        items
            .into_iter()
            .enumerate()
            .map(|(i, item)| {
                let mut s = scope.as_object().cloned().unwrap_or_default();
                s.insert(name.clone(), item);
                s.insert("index".to_owned(), Value::from(i));
                Value::Object(s)
            })
            .collect()
    }

    fn swallow(&mut self, frame: Rect, role: Role) {
        self.hits.push(Hit {
            frame,
            role,
            label: String::new(),
            key: None,
            action: HitAction::Swallow,
            on_tap: Vec::new(),
            on_hold: Vec::new(),
            on_submit: Vec::new(),
            bind: None,
            input: InputDef::default(),
            enabled: true,
            scope: Value::Null,
        });
    }

    fn press(&mut self, frame: Rect, role: Role, label: &str, on_tap: Vec<Effect>, scope: &Value) {
        self.press_or_hold(frame, role, label, (on_tap, Vec::new()), scope);
    }

    /// Something that does `effects.0` when tapped and `effects.1` when held.
    fn press_or_hold(
        &mut self,
        frame: Rect,
        role: Role,
        label: &str,
        effects: (Vec<Effect>, Vec<Effect>),
        scope: &Value,
    ) {
        let (on_tap, on_hold) = effects;
        self.hits.push(Hit {
            frame,
            role,
            label: label.to_owned(),
            key: None,
            action: HitAction::Effects,
            on_tap,
            on_hold,
            on_submit: Vec::new(),
            bind: None,
            input: InputDef::default(),
            enabled: true,
            scope: scope.clone(),
        });
    }

    /// Height an element takes in a column when it says none.
    fn default_h(&self, def: &ElementDef, scope: &Value, w: f64) -> f64 {
        let label = self.opt(&def.label, scope);
        match def.kind.as_deref() {
            Some("cell") => 76.0,
            Some("header") => 38.0,
            Some("note") => 12.0 + 20.0 * lines(&label, w - 40.0),
            Some("h") => 14.0 + 30.0 * lines(&label, (w - 20.0) * 0.7),
            Some("p") => 12.0 + 22.0 * lines(&label, w - 20.0),
            Some("link") => 32.0,
            Some("wheel") => 216.0,
            _ => 52.0,
        }
    }

    /// The elements of `defs` in `area`: framed ones where they say, the others stacked (or
    /// in `columns`). `cursor` is the height used so far.
    fn column(
        &mut self,
        defs: &[ElementDef],
        area: Rect,
        gap: f64,
        columns: usize,
        scope: &Value,
        cursor: &mut f64,
    ) -> Vec<UiNode> {
        let mut out = Vec::new();
        let mut slot = 0usize;
        // Repeated rows drawn so far: a list may be made of several `for_each`.
        let mut items = 0usize;
        for def in defs {
            for sc in self.instances(def, scope) {
                if let Some(w) = &def.when {
                    if !self.truth(w, &sc, false) {
                        continue;
                    }
                }
                items += usize::from(def.for_each.is_some());
                let frame = match def.frame {
                    Some([x, y, w, h]) => rect(area.x + x, area.y + y, w, h),
                    None if columns > 1 => {
                        let n = f64::from(u32::try_from(columns).unwrap_or(1));
                        let col = f64::from(u32::try_from(slot % columns).unwrap_or(0));
                        let w = (area.width - gap * (n - 1.0)) / n;
                        let h = def.h.unwrap_or(w);
                        let r = rect(area.x + col * (w + gap), area.y + *cursor, w, h);
                        slot += 1;
                        if slot.is_multiple_of(columns) {
                            *cursor += h + gap;
                        }
                        r
                    }
                    None => {
                        let h = def
                            .h
                            .unwrap_or_else(|| self.default_h(def, &sc, area.width));
                        let r = rect(area.x, area.y + *cursor, area.width, h);
                        *cursor += h + gap;
                        r
                    }
                };
                if def.reveal.is_some() {
                    out.extend(self.swipe_row(def, frame, &sc));
                } else {
                    out.extend(self.element(def, frame, &sc));
                }
            }
            let empty = def.empty.as_ref().filter(|_| items == 0);
            if let Some(words) = empty.map(|t| self.text(t, scope)).filter(|t| !t.is_empty()) {
                let note = ElementDef {
                    kind: Some("note".to_owned()),
                    label: Some(words),
                    ..ElementDef::default()
                };
                let h = self.default_h(&note, scope, area.width);
                let frame = rect(area.x, area.y + *cursor, area.width, h);
                *cursor += h + gap;
                out.extend(self.element(&note, frame, scope));
            }
        }
        if columns > 1 && !slot.is_multiple_of(columns) {
            let last = defs.last().and_then(|d| d.h).unwrap_or(area.width);
            *cursor += last + gap;
        }
        out
    }

    /// A row with swipe actions, revealed or at rest (the shape of `p13f-revealed-tree`; see
    /// [`ElementDef::reveal`]).
    fn swipe_row(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> Vec<UiNode> {
        let var = self.opt(&def.reveal, scope);
        let revealed = truthy(&get_path(&self.rt.state, &var));
        self.rows.push(SwipeRow {
            frame,
            width: frame.width,
            var: var.clone(),
            revealed,
            actions: def.actions.len(),
            on_full_swipe: def.on_full_swipe.clone(),
            scope: scope.clone(),
        });
        if !revealed {
            return self.element(def, frame, scope);
        }
        let mut shifted = def.clone();
        shifted.on_hold.clear();
        shifted.on_tap = vec![Effect::Set {
            var,
            value: Value::Bool(false),
        }];
        let dx = reveal_shift(def.actions.len());
        let mut out = self.element(
            &shifted,
            rect(frame.x - dx, frame.y, frame.width, frame.height),
            scope,
        );
        let n = def.actions.len();
        let mut buttons = Vec::new();
        for (i, a) in def.actions.iter().enumerate() {
            let from_right = f64::from(u32::try_from(n - 1 - i).unwrap_or(0));
            let b = rect(
                frame.max_x() - 10.0 - 87.0 - 98.0 * from_right,
                frame.y + 4.0,
                87.0,
                (frame.height - 8.0).max(1.0),
            );
            buttons.extend(self.element(a, b, scope));
        }
        out.push(other(frame).with_children(buttons));
        out
    }

    fn element(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> Vec<UiNode> {
        match def.kind.as_deref() {
            Some("list") => vec![self.list(def, scope)],
            Some("row") => self.row(def, frame, scope),
            Some("cell") => self.cell(def, frame, scope),
            Some("header") => {
                let label = self.opt(&def.label, scope);
                let t = static_text(
                    &label,
                    rect(
                        frame.x + 38.0,
                        frame.y + 10.0,
                        text_w(&label, frame.width - 76.0),
                        20.0,
                    ),
                );
                vec![
                    other(rect(-20.0, frame.y, SCREEN_W + 40.0, frame.height + 90.0)),
                    wrapped(frame, 2, vec![t]),
                ]
            }
            Some("note") => {
                let label = self.opt(&def.label, scope);
                let t = static_text(
                    &label,
                    rect(
                        frame.x + 20.0,
                        frame.y + 6.0,
                        frame.width - 40.0,
                        frame.height - 12.0,
                    ),
                );
                vec![UiNode::new(Role::Cell, frame).with_children(vec![
                    wrapped(frame, 2, Vec::new()),
                    wrapped(frame, 3, vec![t]),
                ])]
            }
            Some("field") => vec![self.field(def, frame, scope)],
            Some("wheel") => vec![self.wheel(def, frame, scope)],
            Some("h" | "p" | "link") => vec![self.web_text(def, frame, scope)],
            Some("remote") => vec![self.remote(def, frame, scope)],
            _ => vec![self.node(def, frame, scope)],
        }
    }

    /// One node of `role` with its image and children.
    fn node(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> UiNode {
        let role = match def.role.as_deref() {
            Some(r) => Role::from_name(r),
            None => Role::Other("Other".to_owned()),
        };
        let id = def.id.as_deref().map(|i| self.text(i, scope));
        let key = id.clone().or_else(|| def.bind.clone());
        let label = self.opt(&def.label, scope);
        let enabled = def
            .enabled
            .as_deref()
            .is_none_or(|e| self.truth(e, scope, false));
        let selected = def
            .selected
            .as_deref()
            .is_some_and(|e| self.truth(e, scope, false));
        let focused = def.bind.is_some() && key.is_some() && key.as_deref() == self.focus;
        if focused {
            self.focus_found = true;
            self.return_key = self.opt(&def.return_key, scope);
        }
        let mut node = UiNode::new(role.clone(), frame)
            .enabled(enabled)
            .selected(selected)
            .focused(focused)
            .secure(def.secure);
        if !label.is_empty() {
            node = node.with_label(label.clone());
        }
        if let Some(i) = &id {
            node = node.with_identifier(i.clone());
        }
        if def.placeholder.is_some() {
            node = node.with_placeholder(self.opt(&def.placeholder, scope));
        }
        let value = match &def.bind {
            Some(b) => {
                let held = display(&get_path(&self.rt.state, &self.text(b, scope)));
                reported(def, &role, &held)
            }
            // A web page's text carries its text as its value too.
            None if self.web && role == Role::StaticText => Some(label.clone()),
            None => Some(self.opt(&def.value, scope)).filter(|v| !v.is_empty()),
        };
        if let Some(v) = value {
            node = node.with_value(v);
        }
        let does = !def.on_tap.is_empty() || !def.on_hold.is_empty();
        if does || def.bind.is_some() || def.opaque {
            self.hits.push(Hit {
                frame,
                role: role.clone(),
                label: label.clone(),
                key,
                action: if !does && def.bind.is_none() {
                    HitAction::Swallow
                } else {
                    HitAction::Effects
                },
                on_tap: def.on_tap.clone(),
                on_hold: def.on_hold.clone(),
                on_submit: def.on_submit.clone(),
                bind: def.bind.as_deref().map(|b| self.text(b, scope)),
                input: def.input.clone(),
                enabled,
                scope: scope.clone(),
            });
        }
        let mut kids = Vec::new();
        if let Some(name) = &def.icon {
            let name = self.text(name, scope);
            let side = frame.height.min(28.0);
            kids.push(image(
                &name,
                rect(
                    frame.x + (frame.width - side) / 2.0,
                    frame.y + (frame.height - side) / 2.0,
                    side,
                    side,
                ),
            ));
        }
        if self.web && matches!(role, Role::Link) && !label.is_empty() {
            kids.push(static_text(&label, frame).with_value(label.clone()));
        }
        let mut cursor = 0.0;
        kids.extend(self.column(
            &def.children,
            frame,
            def.gap,
            def.columns.unwrap_or(1),
            scope,
            &mut cursor,
        ));
        node.with_children(kids)
    }

    /// A settings-style row (`settings_root`, `controls`): cell, wrappers, one control that
    /// spans the row, its texts and images, then the separator above it.
    fn row(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> Vec<UiNode> {
        let r = rect(
            frame.x + 20.0,
            frame.y,
            (frame.width - 40.0).max(40.0),
            frame.height,
        );
        let title = self.opt(&def.label, scope);
        let subtitle = self.opt(&def.subtitle, scope);
        let detail = self.opt(&def.detail, scope);
        let id = def.id.as_deref().map(|i| self.text(i, scope));
        let selected = def
            .selected
            .as_deref()
            .is_some_and(|e| self.truth(e, scope, false));
        let enabled = def
            .enabled
            .as_deref()
            .is_none_or(|e| self.truth(e, scope, false));
        let mid = r.y + (r.height - 20.3) / 2.0;
        let left = if def.icon.is_some() {
            r.x + 60.0
        } else {
            r.x + 20.0
        };
        let mut kids = Vec::new();
        if let Some(icon) = &def.icon {
            let name = self.text(icon, scope);
            let mut i = image(
                &name,
                rect(r.x + 17.7, r.y + (r.height - 29.0) / 2.0, 29.0, 29.0),
            );
            // The icons of Settings rows have no name at all.
            i.label = None;
            i.identifier = None;
            kids.push(i);
        }
        let title_y = if subtitle.is_empty() { mid } else { r.y + 9.0 };
        kids.push(static_text(
            &title,
            rect(left, title_y, text_w(&title, r.width - 90.0), 20.3),
        ));
        if !subtitle.is_empty() {
            kids.push(static_text(
                &subtitle,
                rect(
                    left,
                    title_y + 22.0,
                    text_w(&subtitle, r.width - 90.0),
                    18.0,
                ),
            ));
        }
        let parts: Vec<&str> = [title.as_str(), subtitle.as_str(), detail.as_str()]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect();
        let control = if let Some(sw) = &def.switch {
            let var = self.text(sw, scope);
            let on = truthy(&get_path(&self.rt.state, &var));
            let value = if on { "1" } else { "0" };
            let inner = rect(r.max_x() - 81.0, r.y + (r.height - 28.0) / 2.0, 63.0, 28.0);
            kids.push(UiNode::new(Role::Switch, inner).with_value(value));
            let mut on_tap = vec![Effect::Toggle { var }];
            on_tap.extend(def.on_tap.iter().cloned());
            self.press(inner, Role::Switch, &title, on_tap, scope);
            UiNode::new(Role::Switch, r)
                .with_label(parts.join(", "))
                .with_value(value)
        } else {
            if !detail.is_empty() {
                let w = text_w(&detail, 200.0);
                kids.push(static_text(
                    &detail,
                    rect(r.max_x() - 34.0 - w, mid, w, 20.3),
                ));
            }
            if selected {
                kids.push(
                    UiNode::new(Role::Image, rect(r.max_x() - 30.0, mid, 14.0, 14.0))
                        .with_label("selected")
                        .with_identifier("checkmark"),
                );
            } else if def.on_tap.iter().any(|e| matches!(e, Effect::Goto { .. })) {
                kids.push(image(
                    "chevron.forward",
                    rect(r.max_x() - 29.3, mid + 4.0, 7.0, 12.0),
                ));
            }
            if def.on_tap.is_empty() {
                // A row that is only read (About's rows): its text, no control.
                let mut t = static_text(&parts.join(", "), rect(left, mid, r.width - 40.0, 20.3));
                if let Some(i) = &id {
                    t = t.with_identifier(i.clone());
                }
                return self.framed_row(r, t);
            }
            self.hits.push(Hit {
                frame: r,
                role: Role::Button,
                label: parts.join(", "),
                key: None,
                action: HitAction::Effects,
                on_tap: def.on_tap.clone(),
                on_hold: def.on_hold.clone(),
                on_submit: Vec::new(),
                bind: None,
                input: InputDef::default(),
                enabled,
                scope: scope.clone(),
            });
            UiNode::new(Role::Button, r).with_label(parts.join(", "))
        };
        let mut control = control
            .selected(selected)
            .enabled(enabled)
            .with_children(kids);
        if let Some(i) = id {
            control = control.with_identifier(i);
        }
        self.framed_row(r, control)
    }

    fn framed_row(&self, r: Rect, control: UiNode) -> Vec<UiNode> {
        vec![
            UiNode::new(Role::Cell, r).with_children(vec![
                wrapped(r, 2, Vec::new()),
                wrapped(r, 3, vec![control]),
            ]),
            other(rect(r.x + 60.0, r.y - 1.0, (r.width - 80.0).max(1.0), 1.0)),
        ]
    }

    /// A text input in a row (`login_keyboard`).
    fn field(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> UiNode {
        let r = rect(
            frame.x + 20.0,
            frame.y,
            (frame.width - 40.0).max(40.0),
            frame.height,
        );
        let mut input = def.clone();
        input.kind = None;
        input.role = Some(def.role.clone().unwrap_or_else(|| "text_field".to_owned()));
        if input.label.is_none() {
            input.label.clone_from(&def.placeholder);
        }
        let inner = rect(
            r.x + 20.0,
            r.y + 8.0,
            r.width - 40.0,
            (r.height - 16.0).max(22.0),
        );
        let node = self.node(&input, inner, scope);
        UiNode::new(Role::Cell, r)
            .with_children(vec![wrapped(r, 2, Vec::new()), wrapped(r, 3, vec![node])])
    }

    /// A UIKit cell: labelled with its texts, which are its children, with whatever
    /// `children` it has (buttons, images) inside.
    fn cell(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> Vec<UiNode> {
        let title = self.opt(&def.label, scope);
        let subtitle = self.opt(&def.subtitle, scope);
        let detail = self.opt(&def.detail, scope);
        let id = def.id.as_deref().map(|i| self.text(i, scope));
        let selected = def
            .selected
            .as_deref()
            .is_some_and(|e| self.truth(e, scope, false));
        let left = if def.icon.is_some() { 76.0 } else { 20.0 };
        let mut content = Vec::new();
        if let Some(icon) = &def.icon {
            let name = self.text(icon, scope);
            let mut i = image(
                &name,
                rect(
                    frame.x + 16.0,
                    frame.y + (frame.height - 48.0) / 2.0,
                    48.0,
                    48.0,
                ),
            );
            i.label = None;
            content.push(i);
        }
        let dw = if detail.is_empty() {
            0.0
        } else {
            text_w(&detail, 120.0)
        };
        let tw = frame.width - left - 24.0;
        if !title.is_empty() {
            content.push(static_text(
                &title,
                rect(
                    frame.x + left,
                    frame.y + 10.0,
                    text_w(&title, tw - dw - 8.0),
                    20.3,
                ),
            ));
        }
        if !detail.is_empty() {
            content.push(static_text(
                &detail,
                rect(frame.max_x() - 20.0 - dw, frame.y + 11.0, dw, 18.0),
            ));
        }
        if !subtitle.is_empty() {
            let h = (18.0 * lines(&subtitle, tw)).min((frame.height - 38.0).max(18.0));
            content.push(static_text(
                &subtitle,
                rect(frame.x + left, frame.y + 33.0, text_w(&subtitle, tw), h),
            ));
        }
        if !def.on_tap.is_empty() || !def.on_hold.is_empty() {
            let effects = (def.on_tap.clone(), def.on_hold.clone());
            self.press_or_hold(frame, Role::Cell, &title, effects, scope);
        }
        let mut cursor = 0.0;
        let extra = self.column(&def.children, frame, def.gap, 1, scope, &mut cursor);
        let label = [title.as_str(), subtitle.as_str(), detail.as_str()]
            .into_iter()
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let mut kids = vec![wrapped(frame, 2, Vec::new()), wrapped(frame, 2, content)];
        kids.extend(extra);
        let mut cell = UiNode::new(Role::Cell, frame)
            .selected(selected)
            .with_children(kids);
        if !label.is_empty() {
            cell = cell.with_label(label);
        }
        if let Some(i) = id {
            cell = cell.with_identifier(i);
        }
        vec![
            cell,
            other(rect(
                frame.x + left,
                frame.y - 1.0,
                (frame.width - left).max(1.0),
                1.0,
            )),
        ]
    }

    /// A picker wheel (`controls`): its value is all a tree says about it.
    fn wheel(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> UiNode {
        let var = self.opt(&def.bind, scope);
        let options: Vec<String> = def
            .options
            .as_deref()
            .and_then(|e| eval(e, &self.env(scope)).ok())
            .and_then(|v| v.as_array().map(|a| a.iter().map(display).collect()))
            .unwrap_or_default();
        let value = display(&get_path(&self.rt.state, &var));
        self.swallow(frame, Role::Picker);
        self.wheels.push(Wheel {
            frame,
            var,
            options,
        });
        let mut picker = UiNode::new(Role::Picker, frame).with_value(value);
        let label = self.opt(&def.label, scope);
        if !label.is_empty() {
            picker = picker.with_label(label);
        }
        UiNode::new(Role::Other("Picker".to_owned()), frame).with_children(vec![picker
            .with_children(
                (0..3)
                    .map(|_| other(Rect::default()).visible(false))
                    .collect(),
            )])
    }

    /// Text of a web page (`p6a-safari-page-01`): a group around the text, which repeats its
    /// label as its value; a heading's group carries the text and the level.
    fn web_text(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> UiNode {
        let label = self.opt(&def.label, scope);
        let line = rect(
            frame.x + 10.0,
            frame.y + 4.0,
            frame.width - 20.0,
            frame.height - 8.0,
        );
        let text = static_text(
            &label,
            rect(line.x, line.y, text_w(&label, line.width), line.height),
        )
        .with_value(label.clone());
        match def.kind.as_deref() {
            Some("h") => other(line)
                .with_label(label)
                .with_value("2")
                .with_children(vec![text]),
            Some("link") => {
                self.press(text.frame, Role::Link, &label, def.on_tap.clone(), scope);
                other(line).with_children(vec![UiNode::new(Role::Link, text.frame)
                    .with_label(label)
                    .with_children(vec![text])])
            }
            _ => other(line).with_children(vec![text]),
        }
    }

    /// What another process draws in the app's window (the share sheet, `share_sheet`): the
    /// frames of its nodes count from the container's corner, not the screen's, so nobody
    /// can tell from the tree where they are.
    fn remote(&mut self, def: &ElementDef, frame: Rect, scope: &Value) -> UiNode {
        let mut cursor = 0.0;
        let mut kids = self.column(&def.children, frame, def.gap, 1, scope, &mut cursor);
        for k in &mut kids {
            shift(k, -frame.x, -frame.y);
        }
        let own = rect(0.0, 0.0, frame.width, frame.height);
        let holder = other(frame)
            .with_identifier(self.opt(&def.id, scope))
            .with_children(vec![wrapped(own, 5, kids)]);
        UiNode::new(Role::Sheet, frame).with_children(vec![wrapped(
            frame,
            3,
            vec![other(frame)
                .with_identifier("ActivityListView")
                .with_children(vec![holder])],
        )])
    }

    /// A collection view over the whole screen, its rows inset by the bars.
    fn list(&mut self, def: &ElementDef, scope: &Value) -> UiNode {
        let view = full();
        let (hits, rows, wheels) = (self.hits.len(), self.rows.len(), self.wheels.len());
        let mut cursor = 0.0;
        let area = rect(0.0, self.insets.top, SCREEN_W, 0.0);
        let mut kids = self.column(
            &def.children,
            area,
            def.gap,
            def.columns.unwrap_or(1),
            scope,
            &mut cursor,
        );
        let content_h = self.insets.top + cursor + self.insets.bottom;
        let (offset, max) = self.scroll_region(def, scope, view, content_h, (hits, rows, wheels));
        for k in &mut kids {
            shift(k, 0.0, -offset);
        }
        kids.retain(|k| k.frame.intersects(&view));
        let mut children = vec![
            other(rect(
                -20.0,
                -1744.0,
                SCREEN_W + 40.0,
                1744.0 + self.insets.top,
            )),
            other(view),
            other(view).with_children(vec![dimming()]),
        ];
        children.extend(kids);
        let shown = rect(
            0.0,
            INLINE_NAV_END,
            SCREEN_W,
            SCREEN_H - INLINE_NAV_END - 86.0,
        );
        for _ in 0..2 {
            children.push(scroll_bar(
                true,
                shown,
                content_h - view.height + shown.height,
                offset,
                max,
            ));
        }
        let role = match def.role.as_deref() {
            Some(r) => Role::from_name(r),
            None => Role::CollectionView,
        };
        let mut node = UiNode::new(role, view).with_children(children);
        if let Some(i) = &def.id {
            node = node.with_identifier(self.text(i, scope));
        }
        node
    }

    /// Registers a scrolling view and moves what was drawn in it since `from` (hits, rows,
    /// wheels) by its offset; returns the offset and the largest one.
    fn scroll_region(
        &mut self,
        def: &ElementDef,
        scope: &Value,
        view: Rect,
        content_h: f64,
        from: (usize, usize, usize),
    ) -> (f64, f64) {
        let id = def.id.as_deref().map(|i| self.text(i, scope));
        let key = format!(
            "{}/{}",
            self.rt.screen_name(),
            id.as_deref().unwrap_or("scroll")
        );
        let max = (content_h - view.height).max(0.0);
        let start = if def.from_end { max } else { 0.0 };
        let offset = self
            .rt
            .scroll
            .get(&key)
            .copied()
            .unwrap_or(start)
            .clamp(0.0, max);
        for mut h in self.hits.split_off(from.0) {
            h.frame.y -= offset;
            if h.frame.intersects(&view) {
                self.hits.push(h);
            }
        }
        for mut r in self.rows.split_off(from.1) {
            r.frame.y -= offset;
            if r.frame.intersects(&view) {
                self.rows.push(r);
            }
        }
        for mut w in self.wheels.split_off(from.2) {
            w.frame.y -= offset;
            if w.frame.intersects(&view) {
                self.wheels.push(w);
            }
        }
        self.scrolls.push(ScrollRegion {
            key,
            frame: view,
            content_h,
            offset,
            on_end: def.on_end.clone(),
            scope: scope.clone(),
        });
        (offset, max)
    }

    /// The navigation bar: back button, trailing buttons, title.
    fn nav_bar(&mut self, screen: &ScreenDef) -> UiNode {
        let title = self.text(screen.title.as_deref().unwrap_or_default(), &empty_scope());
        let bottom = if screen.inline_title {
            INLINE_NAV_END
        } else {
            LARGE_NAV_END
        };
        let bar = rect(0.0, NAV_Y, SCREEN_W, bottom - NAV_Y);
        self.swallow(
            rect(0.0, 0.0, SCREEN_W, INLINE_NAV_END),
            Role::NavigationBar,
        );
        let mut kids = Vec::new();
        if self.rt.nav.len() > 1 {
            let prev = self
                .rt
                .nav
                .get(self.rt.nav.len() - 2)
                .and_then(|n| self.rt.def.screens.get(n))
                .and_then(|s| s.title.as_deref())
                .map(|t| self.text(t, &empty_scope()))
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| "Back".to_owned());
            let frame = rect(20.0, NAV_Y, 44.0, 44.0);
            self.press(
                frame,
                Role::Button,
                &prev,
                vec![Effect::Back],
                &empty_scope(),
            );
            kids.push(
                UiNode::new(Role::Button, frame)
                    .with_label(prev)
                    .with_identifier("BackButton"),
            );
        }
        if screen.inline_title {
            let w = text_w(&title, 220.0);
            kids.push(static_text(
                &title,
                rect((SCREEN_W - w) / 2.0, NAV_Y + 12.0, w, 20.3),
            ));
        } else {
            kids.push(static_text(
                &title,
                rect(20.0, 119.7, text_w(&title, 280.0) * 1.8, 40.7),
            ));
        }
        // Trailing buttons, laid out from the right edge unless they say where they are.
        let mut right = SCREEN_W - 20.0;
        for def in screen.nav_buttons.iter().rev() {
            if let Some(w) = &def.when {
                if !self.truth(w, &empty_scope(), false) {
                    continue;
                }
            }
            let label = self.opt(&def.label, &empty_scope());
            let w = if def.icon.is_some() {
                44.0
            } else {
                text_w(&label, 120.0) + 20.0
            };
            let frame = match def.frame {
                Some([x, y, w, h]) => rect(x, NAV_Y + y, w, h),
                None => {
                    right -= w;
                    let r = rect(right, NAV_Y, w, 44.0);
                    right -= 8.0;
                    r
                }
            };
            let nodes = self.element(def, frame, &empty_scope());
            kids.extend(nodes);
        }
        UiNode::new(Role::NavigationBar, bar)
            .with_identifier(title)
            .with_children(kids)
    }

    /// The tab bar (`login_keyboard`): its buttons, then the selected one's glass capsule.
    fn tab_bar(&mut self) -> UiNode {
        let bar = rect(0.0, TAB_Y, SCREEN_W, SCREEN_H - TAB_Y);
        self.swallow(bar, Role::TabBar);
        let tabs = self.rt.def.tabs.clone();
        let n = f64::from(u32::try_from(tabs.len().max(1)).unwrap_or(1));
        let w = 398.0 / n;
        let mut buttons = Vec::new();
        for (i, t) in tabs.iter().enumerate() {
            let x = 21.0 + w * f64::from(u32::try_from(i).unwrap_or(0));
            let frame = rect(x + 4.0, TAB_Y + 4.0, w - 8.0, 54.0);
            let mut def = t.clone();
            def.role = Some("button".to_owned());
            buttons.push(self.node(&def, frame, &empty_scope()));
        }
        let pill = rect(21.0, TAB_Y, 398.0, 62.0);
        let capsule = rect(25.0, TAB_Y + 4.0, w - 8.0, 54.0);
        let glass = other(capsule).with_children(vec![other(capsule).with_children(vec![
            other(capsule),
            other(capsule).with_children(vec![
                wrapped(capsule, 2, vec![other(capsule), other(capsule)]),
                other(capsule),
            ]),
        ])]);
        let inner = UiNode::new(Role::TabBar, bar)
            .with_label("Tab Bar")
            .with_children(vec![other(pill).with_children(vec![
                other(capsule),
                other(pill).with_children(buttons),
                glass,
            ])]);
        other(bar).with_children(vec![
            other(full()).with_children(vec![inner]),
            wrapped(
                bar,
                3,
                vec![wrapped(bar, 3, Vec::new()), wrapped(bar, 2, Vec::new())],
            ),
        ])
    }

    /// The floating toolbar at the bottom (`settings_root`).
    fn toolbar(&mut self, screen: &ScreenDef) -> UiNode {
        // It rides up on the keyboard when its own field has the focus.
        let y = if self.keyboard {
            KEYBOARD_Y - 58.0
        } else {
            TOOLBAR_Y
        };
        let bar = rect(0.0, y, SCREEN_W, 86.0);
        let shown = rect(28.0, y + 10.0, 384.0, 48.0);
        self.swallow(shown, Role::Toolbar);
        let mut kids = Vec::new();
        for def in &screen.toolbar {
            if let Some(w) = &def.when {
                if !self.truth(w, &empty_scope(), false) {
                    continue;
                }
            }
            let [x, dy, w, h] = def.frame.unwrap_or([5.0, 5.0, 374.0, 38.0]);
            let frame = rect(shown.x + x, shown.y + dy, w, h);
            let is_search = def.role.as_deref() == Some("search_field");
            for mut n in self.element(def, frame, &empty_scope()) {
                if is_search {
                    let mic = rect(frame.max_x() - 33.0, frame.y + 8.0, 17.3, 22.0);
                    let dictate = UiNode::new(Role::Button, mic)
                        .with_label("Dictate")
                        .with_identifier("Dictate");
                    self.swallow(mic, Role::Button);
                    n.children = vec![
                        dictate.clone(),
                        UiNode::new(Role::Image, rect(frame.x + 13.0, frame.y + 9.3, 20.3, 18.7))
                            .with_label("Search")
                            .with_identifier("magnifyingglass"),
                        dictate,
                    ];
                }
                kids.push(other(shown).with_children(vec![other(frame).with_children(vec![n])]));
            }
        }
        let holder = rect(28.0, y + 10.0, 0.0, 0.0);
        UiNode::new(Role::Toolbar, bar)
            .with_label("Toolbar")
            .with_identifier("Toolbar")
            .with_children(vec![wrapped(
                shown,
                2,
                vec![other(holder)
                    .visible(false)
                    .with_children(vec![other(shown).with_children(kids)])],
            )])
    }

    /// Room the overlays at the bottom of a screen take from its content: apps inset a list
    /// so that its last row can be scrolled clear of a floating button or a composer.
    fn overlay_room(&self, screen: &ScreenDef) -> f64 {
        let scope = empty_scope();
        screen
            .overlays
            .iter()
            .filter(|d| {
                d.from_bottom && d.when.as_ref().is_none_or(|w| self.truth(w, &scope, false))
            })
            .filter_map(|d| d.frame.map(|[_, y, _, h]| y + h + 12.0))
            .fold(0.0, f64::max)
    }

    fn overlays(&mut self, screen: &ScreenDef) -> Vec<UiNode> {
        let mut out = Vec::new();
        for def in &screen.overlays {
            for sc in self.instances(def, &empty_scope()) {
                if let Some(w) = &def.when {
                    if !self.truth(w, &sc, false) {
                        continue;
                    }
                }
                let [x, y, w, h] = def.frame.unwrap_or([0.0, 0.0, SCREEN_W, 52.0]);
                let top = if def.from_bottom {
                    let floor = if self.keyboard { KEYBOARD_Y } else { SCREEN_H };
                    floor - y - h
                } else {
                    y
                };
                out.extend(self.element(def, rect(x, top, w, h), &sc));
            }
        }
        out
    }

    /// The keyboard with its prediction bar (`login_keyboard`), as the window's children. The
    /// system's search has none (`spotlight_settings`), a web page another one ([`web`]).
    fn keyboard(&mut self) -> Vec<UiNode> {
        let bare = self.web || self.rt.def.id == SPOTLIGHT;
        let top = if bare { BARE_KEYBOARD_Y } else { KEYBOARD_Y };
        let area = rect(0.0, top, SCREEN_W, SCREEN_H - top);
        self.swallow(area, Role::Keyboard);
        let keys_frame = rect(0.0, 655.0, SCREEN_W, 243.0);
        let mut keys = Vec::new();
        let zero = rect(0.0, 655.0, 0.0, 0.0);
        let pad = |name: &str| UiNode::new(Role::Key, zero).with_label(name).visible(false);
        let page = self.rt.page;
        let [upper, middle, lower] = page.rows();
        let rows = [
            (upper, 4.7, 662.0),
            (middle, if middle.len() > 9 { 4.7 } else { 26.0 }, 718.0),
            (lower, 69.3, 774.0),
        ];
        for (i, (row, x0, y)) in rows.into_iter().enumerate() {
            if i == 2 {
                let shift = rect(4.7, 774.0, 56.0, 56.0);
                keys.push(
                    self.key(Role::Button, "shift", "shift", shift)
                        .with_identifier("shift"),
                );
            }
            keys.push(pad("Padding-Left"));
            for (k, c) in row.chars().enumerate() {
                let x = x0 + 43.3 * f64::from(u32::try_from(k).unwrap_or(0));
                keys.push(self.key(
                    Role::Key,
                    &c.to_string(),
                    &c.to_string(),
                    rect(x, y, 43.3, 56.0),
                ));
            }
            keys.push(pad("Padding-Right"));
        }
        let del = self.key(
            Role::Key,
            "delete",
            "delete",
            rect(381.3, 774.0, 56.3, 56.0),
        );
        keys.push(del.with_identifier("delete"));
        let more = rect(4.7, 830.0, 108.0, 56.0);
        keys.push(
            self.key(Role::Key, page.other(), page.other(), more)
                .with_identifier("more"),
        );
        let space = self.key(Role::Key, " ", "space", rect(112.7, 830.0, 216.7, 56.0));
        keys.push(space.with_identifier("space"));
        let name = if self.return_key.is_empty() {
            "return".to_owned()
        } else {
            self.return_key.clone()
        };
        let ret = self.key(
            Role::Button,
            &name,
            "return",
            rect(329.3, 830.0, 108.3, 56.0),
        );
        keys.push(ret.with_identifier(if self.return_key.is_empty() {
            "Return".to_owned()
        } else {
            let mut c = name.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        }));
        let bar = rect(0.0, KEYBOARD_Y, SCREEN_W, 44.0);
        let predictions = other(bar)
            .with_identifier("SystemInputAssistantView")
            .with_children(vec![other(bar).with_children(vec![other(bar)
                .with_identifier("CenterPageView")
                .with_children(vec![
                    other(rect(0.0, 11.0, SCREEN_W, 1244.0))
                        .with_children(vec![UiNode::new(Role::ScrollView, bar)]),
                    other(bar).with_children(vec![other(bar)
                        .with_label("Typing Predictions")
                        .with_children(vec![other(bar)])]),
                ])])]);
        let small = |role: Role, label: &str, id: Option<&str>, x: f64| {
            let f = rect(x, 887.5, 80.1, 68.5);
            let mut n = UiNode::new(role, f)
                .with_label(label)
                .with_children(vec![UiNode::new(
                    Role::StaticText,
                    rect(x, 887.5, 0.0, 0.0),
                )
                .visible(false)]);
            if let Some(i) = id {
                n = n.with_identifier(i);
            }
            n
        };
        let foot = rect(0.0, 655.0, SCREEN_W, 301.0);
        let mut parts = Vec::new();
        let mut whole = area;
        let mut input = Vec::new();
        if self.web {
            let bar = self.done_bar();
            whole = rect(0.0, bar.frame.y, SCREEN_W, SCREEN_H - bar.frame.y);
            parts.push(other(bar.frame));
            input.push(bar);
        } else if !bare {
            parts.push(predictions);
        }
        input.push(other(area).with_identifier("inputView"));
        parts.extend([
            wrapped(area, 3, Vec::new()),
            other(keys_frame).with_children(vec![UiNode::new(Role::Keyboard, keys_frame)
                .with_children(vec![other(keys_frame).with_children(vec![other(
                    keys_frame,
                )
                .with_identifier("UIKeyboardLayoutStar Preview")
                .with_children(keys)])])]),
            other(foot).with_children(vec![
                small(Role::Button, "Emoji", None, 2.5),
                small(Role::Button, "Dictate", Some("dictation"), 357.4),
                small(Role::Button, "Dictate", Some("dictation"), 357.4),
            ]),
        ]);
        vec![
            UiNode::new(Role::Window, full())
                .with_children(vec![other(full())
                    .with_children(vec![other(full()), other(whole).with_children(input)])]),
            UiNode::new(Role::Window, full()).with_children(vec![
                other(full()).with_children(vec![other(whole).with_children(parts)])
            ]),
        ]
    }

    fn key(&mut self, role: Role, label: &str, does: &str, frame: Rect) -> UiNode {
        self.hits.push(Hit {
            frame,
            role: role.clone(),
            label: label.to_owned(),
            key: None,
            action: HitAction::Key(does.to_owned()),
            on_tap: Vec::new(),
            on_hold: Vec::new(),
            on_submit: Vec::new(),
            bind: None,
            input: InputDef::default(),
            enabled: true,
            scope: Value::Null,
        });
        UiNode::new(role, frame).with_label(label)
    }

    /// The buttons and texts of an alert or action sheet in `card` (`alert_dialog`): two
    /// scroll views, each with all four indicators, and the backdrop's wrappers.
    fn alert_card(
        &mut self,
        def: &AlertDef,
        scope: &Value,
        card: Rect,
        text_h: f64,
    ) -> Vec<UiNode> {
        let title = self.text(&def.title, scope);
        let message = self.text(&def.message, scope);
        let head = rect(card.x, card.y, card.width, text_h);
        let mut texts = vec![static_text(
            &title,
            rect(card.x + 30.0, card.y + 22.0, card.width - 60.0, 20.3),
        )];
        if !message.is_empty() {
            texts.push(static_text(
                &message,
                rect(
                    card.x + 30.0,
                    card.y + 49.7,
                    card.width - 60.0,
                    (text_h - 58.0).max(18.0),
                ),
            ));
        }
        let foot = rect(card.x, card.y + text_h, card.width, card.height - text_h);
        // Two short answers sit side by side, anything else is stacked.
        let side_by_side = def.buttons.len() == 2 && !def.sheet;
        let mut buttons = Vec::new();
        for (i, b) in def.buttons.iter().enumerate() {
            let k = f64::from(u32::try_from(i).unwrap_or(0));
            let frame = if side_by_side {
                rect(
                    foot.x + 16.0 + k * (card.width - 24.0) / 2.0,
                    foot.y + 16.0,
                    (card.width - 40.0) / 2.0,
                    48.0,
                )
            } else {
                rect(
                    foot.x + 16.0,
                    foot.y + 16.0 + 56.0 * k,
                    card.width - 32.0,
                    48.0,
                )
            };
            let label = self.text(&b.label, scope);
            let mut effects = vec![Effect::Dismiss];
            effects.extend(b.then.iter().cloned());
            self.press(frame, Role::Button, &label, effects, scope);
            buttons.push(UiNode::new(Role::Button, frame).with_label(label));
        }
        let bars = |view: Rect| {
            let mut v = Vec::new();
            for _ in 0..2 {
                v.push(scroll_bar(true, view, view.height, 0.0, 0.0));
                v.push(scroll_bar(false, view, view.width, 0.0, 0.0));
            }
            v
        };
        let mut top = vec![
            other(head).with_children(texts),
            other(rect(card.x, head.max_y() - 2.0, card.width, 2.0)),
        ];
        top.extend(bars(head));
        let mut bottom = vec![other(foot).with_children(vec![other(rect(
            foot.x + 16.0,
            foot.y + 16.0,
            foot.width - 32.0,
            foot.height - 32.0,
        ))
        .with_children(buttons)])];
        bottom.extend(bars(foot));
        let backdrop = rect(card.x, card.y, SCREEN_W, SCREEN_H);
        vec![
            wrapped(
                card,
                2,
                vec![
                    other(card),
                    other(card).with_children(vec![
                        UiNode::new(Role::ScrollView, head).with_children(top),
                        UiNode::new(Role::ScrollView, foot).with_children(bottom),
                    ]),
                ],
            ),
            wrapped(
                card,
                2,
                vec![other(card).with_children(vec![
                    wrapped(card, 2, vec![other(backdrop)]),
                    other(card).with_children(vec![other(backdrop)]),
                ])],
            ),
        ]
    }

    /// The window of an alert or action sheet. The app's own content is not in the tree while
    /// one is up (`alert_dialog`, `p4c-modals-02`).
    fn alert_window(&mut self, def: &AlertDef, scope: &Value) -> UiNode {
        self.swallow(full(), Role::Other("Other".to_owned()));
        let message = self.text(&def.message, scope);
        let title = self.text(&def.title, scope);
        let n = f64::from(u32::try_from(def.buttons.len()).unwrap_or(1));
        let (w, stacked) = if def.sheet {
            (240.0, true)
        } else {
            (320.0, def.buttons.len() != 2)
        };
        let text_h = 54.0
            + if message.is_empty() {
                0.0
            } else {
                18.0 * lines(&message, w - 60.0) + 4.0
            };
        let foot_h = if stacked { 24.0 + 56.0 * n } else { 80.0 };
        let h = text_h + foot_h;
        let inner = if def.sheet {
            let card = rect(190.0, 132.0, w, h);
            let pop = rect(177.0, 132.0, w + 13.0, h);
            let body = self.alert_card(def, scope, card, text_h);
            let sheet = UiNode::new(Role::Sheet, card)
                .with_label(title)
                .with_children(body);
            vec![
                other(full())
                    .with_label("dismiss popup")
                    .with_identifier("PopoverDismissRegion"),
                UiNode::new(Role::Other("Popover".to_owned()), pop).with_children(vec![
                    UiNode::new(Role::Image, rect(40.0, -18.0, 540.0, h + 300.0)),
                    wrapped(pop, 5, Vec::new()),
                    other(card).with_children(vec![sheet]),
                ]),
            ]
        } else {
            let card = rect((SCREEN_W - w) / 2.0, (SCREEN_H - h) / 2.0, w, h);
            let body = self.alert_card(def, scope, card, text_h);
            vec![UiNode::new(Role::Alert, card)
                .with_label(title)
                .with_children(body)]
        };
        UiNode::new(Role::Window, full()).with_children(vec![other(full()).with_children(inner)])
    }

    /// The home screen (`springboard_home`), from its state.
    fn springboard(&mut self) -> Vec<UiNode> {
        let list = |v: Value| v.as_array().cloned().unwrap_or_default();
        let pages = list(get_path(&self.rt.state, "pages"));
        let page =
            usize::try_from(get_path(&self.rt.state, "page").as_u64().unwrap_or(0)).unwrap_or(0);
        let dock = list(get_path(&self.rt.state, "dock"));
        let mut icons = vec![
            other(rect(-465.3, 0.0, SCREEN_W, SCREEN_H))
                .visible(false)
                .with_children(vec![UiNode::new(
                    Role::ScrollView,
                    rect(-465.3, 0.0, SCREEN_W, SCREEN_H),
                )
                .with_identifier("left-of-home-scroll-view")
                .visible(false)]),
            other(rect(854.7, 0.0, SCREEN_W, SCREEN_H)).visible(false),
        ];
        let hidden = Rect::default();
        for (p, names) in pages.iter().enumerate() {
            let mut shown = Vec::new();
            for (i, item) in list(names.clone()).iter().enumerate() {
                if p == page {
                    let col = f64::from(u32::try_from(i % 4).unwrap_or(0));
                    let row = f64::from(u32::try_from(i / 4).unwrap_or(0));
                    let at = rect(20.0 + 104.0 * col, 92.0 + 108.7 * row, 72.0, 94.7);
                    shown.push(self.icon(item, at, true));
                } else {
                    let name = display(&get_path(item, "name"));
                    shown.push(
                        UiNode::new(Role::Button, hidden)
                            .with_label(name.clone())
                            .with_identifier(name)
                            .visible(false),
                    );
                }
            }
            icons.push(
                UiNode::new(Role::Button, hidden)
                    .visible(false)
                    .with_children(shown),
            );
        }
        let pill = rect(181.8, 764.0, 76.4, 29.4);
        let at = format!("Page {} of {}", page + 1, pages.len().max(1));
        icons.push(
            other(pill)
                .with_label("Search")
                .with_value(at.clone())
                .with_identifier("spotlight-pill")
                .with_children(vec![
                    UiNode::new(
                        Role::Other("PageIndicator".to_owned()),
                        rect(181.0, 763.7, 78.0, 35.0),
                    )
                    .with_value(at)
                    .with_identifier("Page control"),
                    other(pill)
                        .with_identifier("spotlight-pill")
                        .with_children(vec![
                            image("magnifyingglass", rect(193.2, 773.1, 11.1, 10.5)),
                            static_text("Search", rect(207.3, 771.5, 39.5, 14.0)),
                        ]),
                ]),
        );
        self.press(
            pill,
            Role::Other("Other".to_owned()),
            "Search",
            vec![open_search()],
            &empty_scope(),
        );
        let bar = rect(0.0, 821.7, SCREEN_W, 117.3);
        let n = f64::from(u32::try_from(dock.len().max(1)).unwrap_or(1));
        let mut docked = Vec::new();
        for (i, item) in dock.iter().enumerate() {
            let x =
                SCREEN_W / 2.0 - n * 48.0 + 96.0 * f64::from(u32::try_from(i).unwrap_or(0)) + 12.0;
            docked.push(self.icon(item, rect(x, 844.3, 72.0, 72.0), false));
        }
        icons.push(other(bar).with_label("Dock").with_children(docked));
        let body = other(full()).with_children(vec![
            other(full()).with_children(vec![other(rect(0.0, 0.0, SCREEN_W, 100.0))]),
            other(full())
                .with_identifier("Home screen icons")
                .with_children(vec![wrapped(full(), 2, icons)]),
        ]);
        let island = rect(157.3, 14.0, 125.3, 36.7);
        let status = rect(0.0, 0.0, SCREEN_W, 54.0);
        let clock = display(&get_path(&self.rt.state, "clock"));
        vec![
            UiNode::new(Role::Window, full()).with_children(vec![body]),
            UiNode::new(Role::Window, full()).with_children(vec![other(full())]),
            UiNode::new(Role::Window, full()).with_children(vec![wrapped(
                full(),
                3,
                vec![other(island)
                    .with_identifier("jindo-container-view:1")
                    .with_children(vec![wrapped(island, 3, Vec::new())])],
            )]),
            UiNode::new(Role::Window, full()).with_children(vec![UiNode::new(
                Role::Other("StatusBar".to_owned()),
                status,
            )
            .with_children(vec![wrapped(
                status,
                2,
                vec![
                    static_text(&clock, rect(64.3, 22.0, 38.3, 21.7)),
                    other(rect(312.3, 25.3, 21.7, 13.7))
                        .with_label("Cellular")
                        .with_value("3 of 4 bars, signal strength"),
                    other(rect(341.3, 25.0, 19.7, 14.0))
                        .with_value("SSID, 3 of 3 Wi-Fi bars")
                        .with_identifier("3 of 3 Wi-Fi bars"),
                    other(rect(368.3, 25.0, 31.3, 14.3))
                        .with_label("82% battery power")
                        .with_value("Not charging"),
                ],
            )])]),
        ]
    }

    fn icon(&mut self, item: &Value, at: Rect, label: bool) -> UiNode {
        let name = display(&get_path(item, "name"));
        let app = display(&get_path(item, "app"));
        let badge = display(&get_path(item, "badge"));
        // An icon without a simulated app opens one the shell's runner cannot identify.
        let app = if app.is_empty() {
            ELSEWHERE.to_owned()
        } else {
            app
        };
        let hold = if self.rt.def.alerts.contains_key(ICON_MENU) {
            vec![Effect::Alert {
                id: ICON_MENU.to_owned(),
            }]
        } else {
            Vec::new()
        };
        let launch = vec![Effect::Launch {
            app: app.clone(),
            with: BTreeMap::new(),
            then: Vec::new(),
        }];
        let scope = serde_json::json!({ "icon": { "name": name, "app": app } });
        self.press_or_hold(at, Role::Button, &name, (launch, hold), &scope);
        let art = rect(at.x + 2.0, at.y + 2.0, 68.0, 68.0);
        let mut kids = vec![wrapped(art, 3, Vec::new())];
        if label {
            let l = rect(at.x + 8.0, at.y + 73.0, 56.0, 19.7);
            kids.push(other(l).with_identifier("label-view").with_children(vec![
                other(l).with_children(vec![
                    UiNode::new(
                        Role::Image,
                        rect(l.x - 16.6, l.y - 18.6, l.width + 34.0, 55.7),
                    ),
                    UiNode::new(Role::Image, l),
                ]),
            ]));
        }
        let mut n = UiNode::new(Role::Button, at)
            .with_label(name.clone())
            .with_identifier(name)
            .with_children(vec![
                other(rect(at.x + 2.0, at.y + 2.0, 68.0, 82.0)).with_children(kids)
            ]);
        if !badge.is_empty() {
            n = n.with_value(badge);
        }
        n
    }

    /// The browser around a page (`p6a-safari-page-01`).
    fn browser(&mut self, screen: &ScreenDef, address: &str) -> Vec<UiNode> {
        self.web = true;
        self.insets = Insets {
            top: WEB_TOP,
            bottom: if self.keyboard {
                SCREEN_H - web::SMALL_BAR_Y
            } else {
                SCREEN_H - WEB_BAR_Y
            },
        };
        let title = self.text(screen.title.as_deref().unwrap_or_default(), &empty_scope());
        let mut cursor = 0.0;
        let area = rect(0.0, self.insets.top, SCREEN_W, 0.0);
        let mut content = self.column(&screen.elements, area, 0.0, 1, &empty_scope(), &mut cursor);
        let inputs = self.hits.iter().filter(|h| h.bind.is_some() && h.enabled);
        self.inputs = inputs.filter_map(|h| h.key.clone()).collect();
        let content_h = self.insets.top + cursor + self.insets.bottom;
        let page = ElementDef {
            id: Some("page".to_owned()),
            on_end: screen
                .elements
                .iter()
                .flat_map(|e| e.on_end.iter().cloned())
                .collect(),
            ..ElementDef::default()
        };
        let (offset, max) = self.scroll_region(&page, &empty_scope(), full(), content_h, (0, 0, 0));
        for k in &mut content {
            shift(k, 0.0, -offset);
        }
        // What is fixed to the window (a cookie banner) is part of the page's tree, after it.
        content.extend(self.overlays(screen));
        for k in &mut content {
            flag_off_screen(k);
        }
        let view = full();
        let shown = rect(0.0, WEB_TOP, SCREEN_W, 832.0);
        let doc = other(rect(0.0, WEB_TOP - offset, SCREEN_W, content_h - WEB_TOP))
            .with_label(title)
            .with_children(content);
        let across = || scroll_bar(false, rect(62.0, 0.0, 316.0, SCREEN_H), 316.0, 0.0, 0.0);
        let down = || scroll_bar(true, shown, content_h - 124.0, offset, max);
        let web = UiNode::new(Role::WebView, view)
            .with_identifier("WebView")
            .with_children(vec![UiNode::new(Role::WebView, view).with_children(vec![
                other(view),
                UiNode::new(Role::WebView, view).with_children(vec![wrapped(view, 3, vec![doc])]),
                other(view),
                down(),
                across(),
                down(),
                across(),
            ])]);
        let secure = true;
        let window_id = format!(
            "SafariWindow?View=Narrow&BarsKeptMinimized=false&UUID=0E5F3E1D-DA8E-426D-8A90-6C271C5315DF&UsingLoweredBar=true&IsSecure={secure}&IsTabBarAvailable=true"
        );
        let doc_id = "TabDocument?IsLoadedUsingDesktopUserAgent=false&InReaderMode=false&UUID=10CDCA3B-8011-4F7F-8E06-57CC0739EFCE&IsPrivate=false&IsPageLoaded=true";
        let strip = rect(0.0, 0.0, SCREEN_W, 49.0);
        let page = other(view)
            .with_identifier(window_id)
            .with_children(vec![wrapped(
                view,
                2,
                vec![
                    other(strip).with_children(vec![other(strip), other(strip)]),
                    other(rect(0.0, 0.0, SCREEN_W, WEB_TOP)),
                    UiNode::new(Role::ScrollView, view).with_children(vec![
                        other(view).with_identifier(doc_id).with_children(vec![web]),
                        across(),
                        across(),
                    ]),
                ],
            )]);
        let bar = if self.keyboard {
            self.small_bar(address)
        } else {
            self.address_bar(address)
        };
        vec![page, bar]
    }

    fn address_bar(&mut self, address: &str) -> UiNode {
        let bar = rect(0.0, WEB_BAR_Y, SCREEN_W, 98.0);
        self.swallow(bar, Role::Other("Other".to_owned()));
        if self.rt.def.screens.contains_key("address_entry") {
            self.press(
                rect(140.0, 878.0, 170.0, 40.0),
                Role::TextField,
                "Address",
                vec![Effect::Goto {
                    screen: "address_entry".to_owned(),
                    replace: false,
                    reset: false,
                }],
                &empty_scope(),
            );
        }
        let back = rect(34.0, 874.0, 48.0, 48.0);
        let can_go_back = self.rt.nav.len() > 1;
        if can_go_back {
            self.press(
                back,
                Role::Button,
                "Back",
                vec![Effect::Back],
                &empty_scope(),
            );
        }
        let capsule = rect(90.0, 874.0, 260.0, 48.0);
        let more = rect(358.0, 874.0, 48.0, 48.0);
        let w = text_w(address, 170.0);
        other(full())
            .with_identifier("CapsuleViewController")
            .with_children(vec![other(bar).with_children(vec![
                wrapped(
                    bar,
                    3,
                    vec![wrapped(bar, 3, Vec::new()), wrapped(bar, 2, Vec::new())],
                ),
                wrapped(
                    back,
                    2,
                    vec![UiNode::new(Role::Button, back)
                        .with_label("Back")
                        .with_identifier("BackButton")
                        .enabled(can_go_back)],
                ),
                wrapped(
                    capsule,
                    3,
                    vec![other(capsule)
                    .with_identifier(
                        "CapsuleNavigationBar?isSelected=true&isDistractionControlOverlayUp=false",
                    )
                    .selected(true)
                    .with_children(vec![
                        UiNode::new(Role::Button, rect(94.0, 878.0, 40.0, 40.0))
                            .with_label("Page Menu")
                            .with_identifier("PageFormatMenuButton")
                            .with_children(vec![UiNode::new(
                                Role::StaticText,
                                rect(94.0, 878.0, 0.0, 0.0),
                            )
                            .visible(false)]),
                        UiNode::new(Role::TextField, rect(220.0 - w / 2.0, 888.0, w, 20.3))
                            .with_label("Address")
                            .with_value(format!("\u{200e}{address}"))
                            .with_identifier("TabBarItemTitle"),
                        UiNode::new(Role::Button, rect(319.3, 887.7, 17.7, 21.0))
                            .with_label("refresh")
                            .with_identifier("ReloadButton"),
                    ])],
                ),
                wrapped(
                    more,
                    2,
                    vec![UiNode::new(Role::Button, more)
                        .with_label("More")
                        .with_identifier("MoreMenuButton")],
                ),
            ])])
    }

    /// The windows of the app's current screen.
    fn windows(&mut self) -> Vec<UiNode> {
        let Some(screen) = self.rt.def.screens.get(self.rt.screen_name()) else {
            return Vec::new();
        };
        let screen = screen.clone();
        let view = full();
        let mut parts;
        if let Some(address) = &screen.web {
            let address = self.text(address, &empty_scope());
            parts = self.browser(&screen, &address);
        } else {
            self.insets = Insets {
                top: match (&screen.title, screen.inline_title) {
                    (None, _) => NAV_Y,
                    (Some(_), true) => INLINE_NAV_END + 8.0,
                    (Some(_), false) => LARGE_NAV_END,
                },
                bottom: if self.keyboard {
                    SCREEN_H - KEYBOARD_Y + 60.0
                } else if screen.tab_bar || !screen.toolbar.is_empty() {
                    SCREEN_H - TOOLBAR_Y + 10.0
                } else {
                    HOME_INDICATOR + 60.0
                },
            };
            let room = self.overlay_room(&screen);
            self.insets.bottom = if self.keyboard {
                self.insets.bottom + room
            } else {
                self.insets.bottom.max(room)
            };
            let mut cursor = 0.0;
            let area = rect(0.0, self.insets.top, SCREEN_W, 0.0);
            let content = self.column(&screen.elements, area, 0.0, 1, &empty_scope(), &mut cursor);
            let over = self.overlays(&screen);
            parts = Vec::new();
            let mut body = vec![wrapped(view, 4, content)];
            if !over.is_empty() {
                body.push(wrapped(view, 2, over));
            }
            let content = other(view).with_children(body);
            // The bar comes before the content in the tree and lies over it on the screen.
            if screen.title.is_some() {
                parts.push(self.nav_bar(&screen));
            }
            parts.push(content);
            if !screen.toolbar.is_empty() {
                let bar = self.toolbar(&screen);
                parts.push(wrapped(view, 2, vec![bar]));
            }
        }
        let mut stack = vec![wrapped(view, 4, parts)];
        if screen.tab_bar && !self.keyboard {
            stack.push(self.tab_bar());
        }
        stack.push(wrapped(view, 2, Vec::new()));
        let mut out = vec![
            UiNode::new(Role::Window, view).with_children(vec![wrapped(view, 4, stack)]),
            UiNode::new(Role::Window, view)
                .with_children(vec![other(view).with_children(vec![other(view)])]),
        ];
        if self.keyboard {
            out.extend(self.keyboard());
        }
        out
    }
}

/// The alert of the home screen that is the menu of a held icon; it sees the icon as `icon`
/// (`name`, `app`).
const ICON_MENU: &str = "icon";

/// What opens the system's search: the pill on the Home Screen, a swipe down there. It opens
/// empty, with the keyboard up.
pub fn open_search() -> Effect {
    Effect::Launch {
        app: SPOTLIGHT.to_owned(),
        with: BTreeMap::new(),
        then: vec![
            Effect::Set {
                var: SPOTLIGHT_QUERY.to_owned(),
                value: Value::String(String::new()),
            },
            Effect::Focus {
                id: SPOTLIGHT_FIELD.to_owned(),
            },
        ],
    }
}

/// Whether the app's current alert is one the system shows (SpringBoard's tree).
pub fn system_alert(rt: &AppRuntime) -> bool {
    alert_def(rt).is_some_and(|d| d.system)
}

/// Whether the app's current alert is a menu: it goes away at a touch beside it.
pub fn menu_up(rt: &AppRuntime) -> bool {
    alert_def(rt).is_some_and(|d| d.menu)
}

fn alert_def(rt: &AppRuntime) -> Option<&AlertDef> {
    rt.alert.as_ref().and_then(|a| rt.def.alerts.get(&a.id))
}

fn draw(rt: &AppRuntime, focus: Option<&str>, keyboard: bool, found: &[Section]) -> Rendered {
    let mut b = Builder {
        rt,
        focus,
        keyboard,
        hits: Vec::new(),
        rows: Vec::new(),
        scrolls: Vec::new(),
        wheels: Vec::new(),
        focus_found: false,
        return_key: String::new(),
        insets: Insets {
            top: NAV_Y,
            bottom: HOME_INDICATOR,
        },
        web: false,
        inputs: Vec::new(),
    };
    let alert = rt.alert.as_ref().and_then(|a| {
        rt.def
            .alerts
            .get(&a.id)
            .map(|d| (d.clone(), a.scope.clone(), a.at))
    });
    let home = get_path(&rt.state, "pages").is_array();
    let (name, kids) = if let Some((def, scope, at)) = &alert {
        let windows = if def.menu {
            b.menu_windows(def, scope, *at)
        } else {
            vec![b.alert_window(def, scope)]
        };
        let name = if def.system || home {
            " "
        } else {
            rt.def.name.as_str()
        };
        (name.to_owned(), windows)
    } else if rt.def.id == ELSEWHERE {
        (String::new(), Vec::new())
    } else if rt.def.id == SPOTLIGHT {
        (rt.def.name.clone(), b.spotlight(found))
    } else if home {
        (" ".to_owned(), b.springboard())
    } else {
        (rt.def.name.clone(), b.windows())
    };
    let root = UiNode::new(Role::Application, full())
        .with_label(name)
        .with_children(kids);
    Rendered {
        root,
        hits: b.hits,
        rows: b.rows,
        scrolls: b.scrolls,
        wheels: b.wheels,
        keyboard: keyboard && alert.is_none() && b.focus_found,
        focus_found: b.focus_found,
    }
}

/// Draws the app's current screen. `focus` is the key of the focused text input.
pub fn render_app(rt: &AppRuntime, focus: Option<&str>) -> Rendered {
    render_with(rt, focus, &[])
}

/// Draws the app's current screen; `found` is what the system's search shows, if that is the
/// app.
pub fn render_with(rt: &AppRuntime, focus: Option<&str>, found: &[Section]) -> Rendered {
    // The keyboard moves the bars and the insets, so whether it is up is settled first.
    let up = focus.is_some();
    let first = draw(rt, focus, up, found);
    if up && !first.focus_found {
        return draw(rt, focus, false, found);
    }
    first
}

/// The node the shell's runner adds to the front app's tree for a banner
/// (`BannerCover.node`): its frame (`banner_springboard`), a control without a name, disabled.
pub fn banner_node() -> UiNode {
    UiNode::new(Role::Button, rect(8.0, 58.7, 424.0, 66.0))
        .enabled(false)
        .hittable(false)
}

/// How far a scrolled view must move so that `frame` (a focused input) is clear of the
/// keyboard, and of the browser's small bar on a web page: positive moves the content up. 0
/// when it already is.
pub fn clear_of_keyboard(frame: Rect, web: bool) -> f64 {
    let lowest = if web { web::SMALL_BAR_Y } else { KEYBOARD_Y } - 16.0;
    if frame.max_y() > lowest {
        frame.max_y() - lowest
    } else {
        0.0
    }
}
