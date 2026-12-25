//! The system's search as iOS 26 reports it (`com.apple.Spotlight`, its own process).
//!
//! Drawn after `spotlight_settings` and `spotlight_search_key`: the field above the keyboard,
//! an app as the top hit (`Identifier:GridCell` with the app's icon), further apps and the
//! contents of apps as `Identifier:ResultCell` rows under their sections' titles. The
//! suggestions before anything is typed are those of iOS 27 (`ios27/fact-spotlight-rows-01`);
//! iOS 26 was not captured without a text.
//!
//! Assumed, since nobody captured it: where "No Results" stands, and the field without the
//! keyboard.

use jarvis_proto::{Rect, Role, UiNode};
use serde_json::Value;

use super::{
    empty_scope, full, image, other, rect, scroll_bar, shift, static_text, text_w, wrapped,
    Builder, SCREEN_H, SCREEN_W, SPOTLIGHT_FIELD, SPOTLIGHT_QUERY,
};
use crate::app::{Effect, ElementDef};
use crate::engine::{get_path, Hit, HitAction};
use crate::expr::display;
use crate::input::InputDef;
use crate::search::{Found, Look, Section};

/// Top of the keyboard, which has no prediction bar here.
pub(super) const KEYBOARD_Y: f64 = 638.0;
/// Where the results begin.
const TOP: f64 = 62.0;
/// Height of a row with two lines, and of one with an app's name only.
const ROW_H: f64 = 92.0;
const APP_ROW_H: f64 = 96.0;
/// Height of a row of icons.
const ICONS_H: f64 = 126.0;

fn float(n: usize) -> f64 {
    f64::from(u32::try_from(n).unwrap_or(u32::MAX))
}

/// The picture of an app and the name below it, 72 points wide at `x`; as the top hit it also
/// has the frames of its highlight.
fn icon(name: &str, x: f64, y: f64, best: bool) -> UiNode {
    let art = rect(x + 2.0, y + 2.0, 68.0, 68.0);
    let mut kids = Vec::new();
    if best {
        kids.extend([other(rect(x - 1.0, y - 1.0, 74.0, 74.0)), other(art)]);
    }
    let name_at = rect(x + 3.7, y + 73.0, 64.3, 19.7);
    kids.push(
        other(rect(x + 2.0, y + 2.0, 68.0, 82.0)).with_children(vec![
            wrapped(art, 3, Vec::new()),
            UiNode::new(Role::Image, name_at).with_identifier("label-view"),
        ]),
    );
    UiNode::new(Role::Button, rect(x, y, 72.0, 94.7))
        .with_label(name)
        .with_identifier(name)
        .with_children(kids)
}

impl Builder<'_> {
    /// A section's title, with its button if it has one.
    fn found_title(&mut self, n: usize, section: &Section, y: f64, h: f64) -> UiNode {
        let r = rect(20.0, y, 400.0, h);
        let line = y + h - 26.0;
        let title = &section.title;
        let mut kids = vec![static_text(
            title,
            rect(20.0, line, text_w(title, 280.0), 18.0),
        )];
        if section.more {
            let at = rect(340.3, line, 79.7, 18.0);
            let all = vec![Effect::Set {
                var: "whole".to_owned(),
                value: Value::String(title.clone()),
            }];
            self.press(at, Role::Button, "Show More", all, &empty_scope());
            kids.push(UiNode::new(Role::Button, at).with_label("Show More"));
        }
        other(r)
            .with_identifier(format!(
                "Identifier:SectionHeader,Section:{n},Title:{title}"
            ))
            .with_children(vec![wrapped(r, 3, kids)])
    }

    fn open_found(&mut self, frame: Rect, role: Role, row: &Found) {
        self.press(frame, role, &row.label, vec![row.open.clone()], &row.scope);
    }

    /// The row of the best app (`Identifier:GridCell`).
    fn top_hit(&mut self, n: usize, row: &Found, y: f64) -> Vec<UiNode> {
        let r = rect(25.3, y, 389.3, ICONS_H);
        let app = icon(&row.label, 38.0, y + 18.0, true);
        self.open_found(app.frame, Role::Button, row);
        vec![
            wrapped(rect(20.0, y, 400.0, ICONS_H), 3, Vec::new()),
            UiNode::new(Role::Cell, r)
                .with_label(row.label.clone())
                .with_identifier(format!("Identifier:GridCell,Section:{n},Row:0"))
                .with_children(vec![
                    other(r),
                    other(r),
                    wrapped(
                        r,
                        2,
                        vec![other(r)
                            .with_label(row.label.clone())
                            .with_children(vec![other(r).with_children(vec![app])])],
                    ),
                ]),
        ]
    }

    /// The suggested apps in one row.
    fn suggested(&mut self, n: usize, rows: &[Found], y: f64) -> UiNode {
        let r = rect(20.0, y, 400.0, ICONS_H);
        let names: Vec<&str> = rows.iter().map(|x| x.label.as_str()).collect();
        let mut cells = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let app = icon(&row.label, 38.0 + 97.3 * float(i), y + 18.0, false);
            self.open_found(app.frame, Role::Button, row);
            let at = app.frame;
            cells.push(
                UiNode::new(Role::Cell, at)
                    .with_label(row.label.clone())
                    .with_identifier(format!("Identifier:ResultCell,Section:{n},Row:{i}"))
                    .with_children(vec![
                        other(rect(at.x + 2.0, at.y + 2.0, 68.0, 82.0)).with_children(vec![app])
                    ]),
            );
        }
        UiNode::new(Role::Cell, r)
            .with_label(names.join(", "))
            .with_children(cells)
    }

    /// One row of text, and the line above it.
    fn found_row(&mut self, n: usize, i: usize, row: &Found, y: f64) -> (Vec<UiNode>, f64) {
        let name_only = row.subtitle.is_empty();
        let h = if name_only { APP_ROW_H } else { ROW_H };
        let r = rect(0.0, y, SCREEN_W, h);
        self.open_found(r, Role::Cell, row);
        let (label, inner) = if name_only {
            let text = other(r).with_label(row.label.clone());
            (row.label.clone(), vec![text])
        } else {
            let art = rect(20.0, y + 14.0, 64.0, 64.0);
            let picture = || UiNode::new(Role::Image, art);
            let line =
                |t: &str, dy: f64, h: f64| static_text(t, rect(98.0, y + dy, text_w(t, 320.0), h));
            (
                format!("{}, {}", row.label, row.subtitle),
                vec![
                    picture(),
                    picture(),
                    line(&row.label, 25.7, 20.3),
                    line(&row.subtitle, 48.4, 18.0),
                ],
            )
        };
        let cell = UiNode::new(Role::Cell, r)
            .with_label(label)
            .with_identifier(format!("Identifier:ResultCell,Section:{n},Row:{i}"))
            .with_children(vec![
                other(r),
                other(r),
                other(r).with_children(vec![other(r).with_children(inner)]),
            ]);
        let above = if i == 0 {
            wrapped(rect(20.0, y - 1.0, 400.0, 1.0), 4, Vec::new())
        } else {
            other(rect(98.0, y - 1.0, 322.0, 1.0))
        };
        (vec![cell, above], h)
    }

    /// The results, their view scrolled as it is.
    fn found_list(&mut self, found: &[Section]) -> UiNode {
        let from = (self.hits.len(), self.rows.len(), self.wheels.len());
        let mut kids = Vec::new();
        let mut y = TOP;
        let mut last = None;
        for (n, section) in found.iter().enumerate() {
            let icons = section.look != Look::Rows;
            // Room above a title: after a row of icons it stands further away and lower.
            let (gap, h) = match last {
                None if icons => (0.0, 36.0),
                None => (0.0, 38.0),
                Some(Look::Rows) => (4.0, 38.0),
                Some(_) => (16.0, 33.0),
            };
            y += gap;
            kids.push(self.found_title(n, section, y, h));
            y += h;
            match (section.look, section.rows.first()) {
                (Look::TopHit, Some(best)) => {
                    kids.extend(self.top_hit(n, best, y));
                    y += ICONS_H;
                }
                (Look::Icons, _) => {
                    kids.push(self.suggested(n, &section.rows, y));
                    y += ICONS_H;
                }
                _ => {
                    for (i, row) in section.rows.iter().enumerate() {
                        let (nodes, h) = self.found_row(n, i, row, y);
                        kids.extend(nodes);
                        y += h;
                    }
                }
            }
            last = Some(section.look);
        }
        if found.is_empty() {
            let words = "No Results";
            let w = text_w(words, 200.0);
            kids.push(static_text(
                words,
                rect((SCREEN_W - w) / 2.0, 300.0, w, 24.0),
            ));
        }
        let view = full();
        let covered = SCREEN_H - self.found_field_y();
        let results = ElementDef {
            id: Some("results".to_owned()),
            ..ElementDef::default()
        };
        let (offset, max) = self.scroll_region(&results, &empty_scope(), view, y + covered, from);
        for k in &mut kids {
            shift(k, 0.0, -offset);
        }
        kids.retain(|k| k.frame.intersects(&view));
        let foot = rect(0.0, 517.2, SCREEN_W, 185.6);
        let mut children = vec![
            other(view).with_children(vec![other(rect(0.0, 0.0, SCREEN_W, 126.8)), other(foot)]),
            other(view).with_children(vec![other(foot).with_children(vec![
                UiNode::new(Role::Image, rect(-120.0, 522.0, 680.0, 361.6))
                    .with_identifier("AdditionalDimmingOverlay"),
                wrapped(foot, 2, Vec::new()),
                other(foot).with_children(vec![other(foot), other(foot)]),
            ])]),
        ];
        children.extend(kids);
        let down = rect(0.0, 55.7, SCREEN_W, 815.3);
        let across = rect(56.0, 56.0, 328.0, 815.0);
        for _ in 0..2 {
            children.push(scroll_bar(true, down, down.height + max, offset, max));
            children.push(scroll_bar(false, across, across.width, 0.0, 0.0));
        }
        UiNode::new(Role::CollectionView, view).with_children(children)
    }

    fn found_field_y(&self) -> f64 {
        if self.keyboard {
            582.0
        } else {
            870.0
        }
    }

    /// The search field, above the keyboard while it is up. Return opens the top hit.
    fn found_field(&mut self, query: &str, best: Option<&Found>) -> UiNode {
        let y = self.found_field_y();
        let frame = rect(8.0, y, 424.0, 48.0);
        self.focus_found = self.focus == Some(SPOTLIGHT_FIELD);
        self.return_key = if best.is_some() { "go" } else { "search" }.to_owned();
        self.hits.push(Hit {
            frame,
            role: Role::TextField,
            label: "Search".to_owned(),
            key: Some(SPOTLIGHT_FIELD.to_owned()),
            action: HitAction::Effects,
            on_tap: Vec::new(),
            on_hold: Vec::new(),
            on_submit: best.iter().map(|b| b.open.clone()).collect(),
            bind: Some(SPOTLIGHT_QUERY.to_owned()),
            input: InputDef::default(),
            enabled: true,
            scope: best.map_or_else(empty_scope, |b| b.scope.clone()),
        });
        let mut kids =
            vec![image("magnifyingglass", rect(20.0, y + 14.0, 20.7, 19.3)).with_label("Search")];
        let mut field = UiNode::new(Role::TextField, frame)
            .with_placeholder("Search")
            .with_identifier(SPOTLIGHT_FIELD)
            .focused(self.focus_found);
        if !query.is_empty() {
            field = field.with_value(query);
            let clear = rect(394.7, y + 14.7, 19.7, 19.0);
            let effects = vec![
                Effect::Set {
                    var: SPOTLIGHT_QUERY.to_owned(),
                    value: Value::String(String::new()),
                },
                Effect::Focus {
                    id: SPOTLIGHT_FIELD.to_owned(),
                },
            ];
            self.press(clear, Role::Button, "Clear text", effects, &empty_scope());
            kids.push(UiNode::new(Role::Button, clear).with_label("Clear text"));
        }
        let inside = rect(48.7, y, 349.3, 48.0);
        let mut text = Vec::new();
        // The whole name of an app is typed: iOS writes "— Open" behind it.
        if let Some(b) = best.filter(|b| b.label.eq_ignore_ascii_case(query.trim())) {
            field = field.with_label(b.label.clone());
            let line = rect(48.7, y + 14.0, 349.3, 20.3);
            let w = text_w(&b.label, 200.0);
            let at = |x: f64, w: f64| rect(line.x + x, line.y, w, line.height);
            text.push(other(line).with_children(vec![
                static_text(&b.label, at(0.0, w)),
                static_text(" \u{2014} ", at(w, 27.7)),
                static_text("Open", at(w + 27.7, 37.3)),
            ]));
        }
        kids.push(other(inside).with_children(text));
        field.with_children(kids)
    }

    /// The windows of the system's search with `found` in it.
    pub(super) fn spotlight(&mut self, found: &[Section]) -> Vec<UiNode> {
        let view = full();
        let query = display(&get_path(&self.rt.state, SPOTLIGHT_QUERY));
        let list = self.found_list(found);
        let best = found
            .iter()
            .find(|s| s.look == Look::TopHit)
            .and_then(|s| s.rows.first());
        let field = self.found_field(&query, best);
        let f = field.frame;
        let bar = rect(0.0, f.y, SCREEN_W, 51.0);
        let mut out = vec![UiNode::new(Role::Window, view).with_children(vec![wrapped(
            view,
            3,
            vec![
                other(rect(0.0, 0.0, SCREEN_W, 54.0)),
                other(view).with_children(vec![
                    other(rect(-160.0, -480.0, 760.0, 1596.0)),
                    wrapped(view, 5, vec![list]),
                    wrapped(view, 2, Vec::new()),
                ]),
                other(bar).with_children(vec![other(rect(f.x, f.y, f.width, 51.0))
                    .with_children(vec![other(f).with_children(vec![field])])]),
            ],
        )])];
        if self.keyboard {
            out.extend(self.keyboard());
        } else {
            out.push(
                UiNode::new(Role::Window, view)
                    .with_children(vec![other(view).with_children(vec![other(view)])]),
            );
        }
        out
    }
}
