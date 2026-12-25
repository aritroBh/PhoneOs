//! What a request offers the model (`crate::schema`, [`Offer`]): every action, but only where it
//! can come to something.
//!
//! The grammar of a request is made from this, so a model that is held to it cannot choose what
//! is left out: that costs no step, no question and no tokens. It is a help and not the check.
//! What a session without a grammar gets as a reply, or an owner's saved step, passes the same
//! refusals as before (`Session::prepare`), and those here are the same functions, asked ahead
//! ([`Session::possible`]). So nothing that would go through is ever left out.
//!
//! `done`, `fail`, `open_app` and `open_url` are always offered, and so is every scroll of the
//! page the phone would make.

use jarvis_proto::Direction;
use jarvis_safety::gestures::{finger_direction, GestureKind};
use jarvis_safety::{signin, unplaced_target, validate_action};

use super::*;
use crate::schema::{Drag, Drags};

/// In the order of [`Drags`].
const DIRECTIONS: [Direction; 4] = [
    Direction::Up,
    Direction::Down,
    Direction::Left,
    Direction::Right,
];

/// What can be done with one element.
struct Row {
    /// The number the model knows it by.
    number: u32,
    tap: bool,
    long_press: bool,
    type_into: bool,
    clear: bool,
    /// Per direction of [`DIRECTIONS`]: whether a finger can be drawn over it that way.
    drawn: [bool; 4],
}

impl Session {
    /// What can be done on the screen in front: with `rows`, the elements the prompt shows (the
    /// place of each on the screen, and the number the model knows it by), and without one.
    pub(super) fn offer_on(&self, rows: &[(u32, u32)]) -> Offer {
        let page = self.drawn(None);
        let rows: Vec<Row> = rows
            .iter()
            .filter_map(|(index, number)| self.row(*index, *number))
            .collect();
        let numbers = |can: &dyn Fn(&Row) -> bool| {
            Numbers::of(rows.iter().filter(|r| can(r)).map(|r| r.number))
        };
        // A scroll down is the finger going up.
        let drags = |kind: GestureKind| -> Drags {
            DIRECTIONS.map(|direction| {
                let finger = finger_direction(kind, direction);
                let goes = |open: &[bool; 4]| {
                    let mut ways = DIRECTIONS.iter().zip(open);
                    ways.any(|(way, open)| *open && *way == finger)
                };
                Drag {
                    page: goes(&page),
                    elements: numbers(&|r| goes(&r.drawn)),
                }
            })
        };
        Offer {
            tap: numbers(&|r| r.tap),
            long_press: numbers(&|r| r.long_press),
            type_into: numbers(&|r| r.type_into),
            clear: numbers(&|r| r.clear),
            scroll: drags(GestureKind::Scroll),
            swipe: drags(GestureKind::Swipe),
            ..Offer::on(Numbers::default())
        }
    }

    /// What can be done with element `index`, which the model knows by `number`.
    fn row(&self, index: u32, number: u32) -> Option<Row> {
        let element = self.current.screen.get(index)?;
        let tap = self.possible(&Action::Tap { element: index });
        // It is pressed where it is tapped.
        let offered = self.current.screen.cues.offer_of(index).is_some();
        let field = element.role.is_text_input() && element.enabled;
        // Nothing is typed into a password field: the cursor is put there, and iOS or the owner
        // fills it in (`signin`).
        let type_into = match element.secure {
            true => field && (element.focused || tap),
            false => {
                field
                    && self.possible(&Action::Type {
                        element: Some(index),
                        text: "x".to_owned(),
                        submit: false,
                    })
            }
        };
        let clear = field
            && self.holds_something(element)
            && self.possible(&Action::Clear { element: index });
        Some(Row {
            number,
            tap,
            long_press: tap && !offered,
            type_into,
            clear,
            drawn: self.drawn(Some(index)),
        })
    }

    /// Whether nothing on the screen in front stands against `action`: what `prepare` refuses
    /// before it asks what the action means, whatever its text is.
    fn possible(&self, action: &Action) -> bool {
        self.plan_of(action).is_some()
    }

    /// The commands of `action`, if it is [`Self::possible`].
    fn plan_of(&self, action: &Action) -> Option<VecDeque<RunnerCommand>> {
        let screen = &self.current.screen;
        let stands = (uses_foreground_app(action) && self.own_hidden)
            || unplaced_target(action, screen).is_some()
            || validate_action(action, screen).is_err()
            || (!matches!(action, Action::Tap { .. })
                && !screen.cues.offers.is_empty()
                && signin::offer_touched(action, screen).is_some());
        if stands {
            return None;
        }
        plan(action, screen, Some(&self.tree())).ok()
    }

    /// In which directions a finger can be drawn over element `index`, or over the page. A scroll
    /// and a swipe of the same finger take the same path.
    ///
    /// A drag has a shortest length, so on a small element it begins beside it: up and down on a
    /// row of a list, any way on a button. Such a step is given back as "covered" at the fresh
    /// look every reply that took its time gets (`Session::plan_holds`), and no yes of the owner
    /// carries it (`Session::recheck_approved`).
    fn drawn(&self, index: Option<u32>) -> [bool; 4] {
        let element = index.and_then(|i| self.current.screen.get(i));
        DIRECTIONS.map(|direction| {
            let swipe = Action::Swipe {
                direction,
                element: index,
            };
            let begins = |plan| planned_point(&Exec::Runner(plan));
            self.plan_of(&swipe).is_some_and(|plan| {
                element.is_none_or(|e| begins(plan).is_some_and(|p| e.frame.contains(p)))
            })
        })
    }

    /// Whether field `e` holds a text that can be deleted: one it shows, or the hidden one of a
    /// password field.
    fn holds_something(&self, e: &Element) -> bool {
        let text = e.value.as_deref().filter(|v| !v.is_empty());
        (text.is_some() && text != e.placeholder.as_deref())
            || self.current.screen.cues.is_filled(e.index)
    }
}
