//! What a request offers the model (`crate::schema`, [`Offer`]): every action, but only where it
//! can come to something.
//!
//! The grammar of a request is made from this, so a model that is held to it cannot choose what
//! is left out: that costs no step, no question and no tokens. It is a help and not the check.
//! What a session without a grammar gets as a reply, or an owner's saved step, passes the same
//! refusals as before (`Session::prepare`, `Session::propose`), and those here are the same
//! functions, asked ahead ([`Session::possible`], [`Session::is_repeated`]).
//!
//! Left out is, for as long as it holds:
//!
//! * what the session would refuse for what the screen shows, or as a step chosen too often on
//!   this very screen;
//! * what has just come to nothing here ([`DeadEnds`]): a step that should have changed the
//!   screen after the second time, since the first may have come too early; one that need not
//!   change anything, or that was refused, after the first. As soon as the screen is another
//!   one, all of it is offered again;
//! * a wait no longer than one that has just changed nothing;
//! * a question to the owner right after their answer to one ([`Asking`]).
//!
//! `done`, `fail`, `open_app` and `open_url` are always offered.

use jarvis_proto::Direction;
use jarvis_safety::gestures::{finger_direction, GestureKind};
use jarvis_safety::{rows_let_drags_pass, signin, unplaced_target, validate_action};

use super::*;
use crate::commands::drag_start;
use crate::schema::{Drag, Drags};
use crate::wording::asks_back;

/// In the order of [`Drags`].
const DIRECTIONS: [Direction; 4] = [
    Direction::Up,
    Direction::Down,
    Direction::Left,
    Direction::Right,
];

/// How many nodes may be read in a request to see whether rows of the page stand against its
/// sideways drags. Where it would be more, the drags are offered unread, and the session refuses
/// as always. The largest captured page has 662 nodes and room for all its rows; it is the long
/// pages of the web that go beyond.
const MAX_NODES_READ: usize = 200_000;

/// How often a step may come to nothing on one screen before it is not offered there again.
const TRIES_HERE: u32 = 2;

/// The screen in front, as far as a step that did something would have changed it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    /// `screen_hash`: the app, the keyboard and everything the elements say.
    hash: u64,
    /// How far what scrolls is scrolled, and whether there is more of it.
    position: u64,
    more: (bool, bool, Option<(u32, u32)>),
    /// The control with the focus.
    focus: Option<u64>,
}

/// A control whatever its number is: its fingerprint, and which of those that share it.
type Control = (u64, usize);

/// A step as it is known when it comes again on the same screen. A long press is the same one
/// however long it is, and a scroll down the same as a swipe up: the finger goes the same way.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Move {
    Tap(Control),
    LongPress(Control),
    Type(Control),
    Clear(Control),
    /// The finger drawn in this direction (its place in [`DIRECTIONS`]) over a control or the
    /// page.
    Draw(usize, Option<Control>),
    Home,
    Wait(u64),
}

/// The step the model chose last.
#[derive(Debug, Clone)]
struct Chosen {
    on: Place,
    what: Move,
    /// How many tries it counts as when nothing comes of it.
    counts: u32,
}

/// Whether the model may ask the owner something. With an answer in hand it does something
/// first: small models ask the same again in other words, and get the same answer again. What
/// the session asks itself (an approval, a sign-in, which app is meant) is not touched by this,
/// and a question of a model that is not held to the grammar is not refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Asking {
    #[default]
    Free,
    /// The answer was a question itself: one question back.
    Back,
    /// The owner answered, and nothing was done since. On another screen than the one the
    /// answer was read on (`None`: not read yet) there may be something new to ask.
    Answered(Option<Place>),
}

/// The steps that came to nothing on the screen in front.
#[derive(Debug, Clone, Default)]
pub(super) struct DeadEnds {
    /// That screen.
    on: Option<Place>,
    tries: BTreeMap<Move, u32>,
    /// The longest wait there that changed nothing, in milliseconds.
    waited: u64,
    /// The step whose result the next look shows.
    chosen: Option<Chosen>,
    asking: Asking,
}

impl DeadEnds {
    /// Whether nothing came of `what` here as often as it may.
    fn closed(&self, what: &Move) -> bool {
        self.tries.get(what).is_some_and(|n| *n >= TRIES_HERE)
    }

    /// The step chosen last was refused, and would be again: the screen is the same.
    pub(super) fn refused(&mut self) {
        if let Some(chosen) = &mut self.chosen {
            // What a text is refused for says nothing about the field it was for.
            if !matches!(chosen.what, Move::Type(_)) {
                chosen.counts = TRIES_HERE;
            }
        }
    }

    /// The step chosen last was given back before it was done (the phone was locked, another app
    /// or a notification was in front, the screen moved after the owner's yes): nothing came to
    /// nothing, and it may be what the task needs.
    pub(super) fn given_back(&mut self) {
        self.chosen = None;
    }

    /// The field the step chosen last was to type into did not take the focus.
    pub(super) fn no_focus(&mut self) {
        if let Some(chosen) = &mut self.chosen {
            chosen.counts = 1;
        }
    }

    /// The owner answered a question of the model.
    pub(super) fn answered(&mut self, answer: &str) {
        self.asking = if self.asking != Asking::Back && asks_back(answer) {
            Asking::Back
        } else {
            Asking::Answered(None)
        };
    }

    /// `action` was carried out, or the owner said no to it.
    pub(super) fn acted(&mut self, action: &Action) {
        if !matches!(action, Action::Wait { .. }) {
            self.asking = Asking::Free;
        }
    }

    /// The shortest wait that is still of use here.
    fn shortest_wait(&self) -> Option<u64> {
        (self.waited < MAX_WAIT_MS).then_some(self.waited.saturating_add(1))
    }
}

/// What can be done with one element.
struct Row {
    index: u32,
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
        let page = self.drawn(None, true);
        // Two drags a row go sideways, and each reads the whole tree for the rows it crosses.
        let reads = self.current.parents.len().saturating_mul(2 * rows.len());
        let crossing = reads <= MAX_NODES_READ
            && !rows_let_drags_pass(&self.current.screen, Some(&self.tree()));
        let rows: Vec<Row> = rows
            .iter()
            .filter_map(|(index, number)| self.row(*index, *number, crossing))
            .collect();
        let numbers = |can: &dyn Fn(&Row) -> bool| {
            Numbers::of(rows.iter().filter(|r| can(r)).map(|r| r.number))
        };
        // A scroll down is the finger going up.
        let drags = |kind: GestureKind| -> Drags {
            DIRECTIONS.map(|direction| {
                let finger = finger_direction(kind, direction);
                let goes = |open: &[bool; 4], element: Option<u32>| {
                    let mut ways = DIRECTIONS.iter().zip(open);
                    ways.any(|(way, open)| *open && *way == finger)
                        && !self.is_repeated(&match kind {
                            GestureKind::Scroll => Action::Scroll { direction, element },
                            GestureKind::Swipe => Action::Swipe { direction, element },
                        })
                };
                Drag {
                    page: goes(&page, None),
                    elements: numbers(&|r| goes(&r.drawn, Some(r.index))),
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
            home: self.is_open(&Move::Home, &Action::PressHome),
            wait: self.dead_ends.shortest_wait(),
            ask: !matches!(self.dead_ends.asking, Asking::Answered(_)),
            ..Offer::on(Numbers::default())
        }
    }

    /// The step the model chose is about to be decided. What becomes of it is seen at the next
    /// request ([`Self::note_dead_end`]).
    pub(super) fn chose(&mut self, action: &Action) {
        let on = |e: &u32| self.control(*e);
        let drawn = |kind, direction: &Direction, e: &Option<u32>| {
            let finger = finger_direction(kind, *direction);
            let way = DIRECTIONS.iter().position(|d| *d == finger)?;
            let control = match e {
                Some(e) => Some(on(e)?),
                None => None,
            };
            Some(Move::Draw(way, control))
        };
        let what = match action {
            Action::Tap { element } => on(element).map(Move::Tap),
            Action::LongPress { element, .. } => on(element).map(Move::LongPress),
            Action::Type { element, .. } => element.as_ref().and_then(on).map(Move::Type),
            Action::Clear { element } => on(element).map(Move::Clear),
            Action::Scroll { direction, element } => drawn(GestureKind::Scroll, direction, element),
            Action::Swipe { direction, element } => drawn(GestureKind::Swipe, direction, element),
            Action::PressHome => Some(Move::Home),
            Action::Wait { ms } => Some(Move::Wait(*ms)),
            _ => None,
        };
        let counts = match action {
            // A typing that did not arrive says nothing about the next text.
            Action::Type { .. } => 0,
            _ if should_change(action, &self.current.screen) => 1,
            _ => TRIES_HERE,
        };
        let on = self.place();
        self.dead_ends.chosen = what.map(|what| Chosen { on, what, counts });
    }

    /// Before each request: whether anything came of the step the model chose last. On another
    /// screen everything is open again. Says when a step is not offered any more.
    pub(super) fn note_dead_end(&mut self) -> Option<&'static str> {
        let here = self.place();
        let dead = &mut self.dead_ends;
        let chosen = dead.chosen.take();
        if dead.on.as_ref() != Some(&here) {
            *dead = DeadEnds {
                on: Some(here.clone()),
                asking: std::mem::take(&mut dead.asking),
                ..DeadEnds::default()
            };
        }
        if let Asking::Answered(read_on) = &mut dead.asking {
            if read_on.get_or_insert_with(|| here.clone()) != &here {
                dead.asking = Asking::Free;
            }
        }
        let Chosen { what, counts, .. } = chosen.filter(|c| c.on == here && c.counts > 0)?;
        if let Move::Wait(ms) = what {
            dead.waited = dead.waited.max(ms);
            return dead
                .shortest_wait()
                .is_none()
                .then_some(prompt::NO_MORE_WAITING);
        }
        let tries = dead.tries.entry(what).or_default();
        let before = *tries;
        *tries = tries.saturating_add(counts);
        // A refusal says itself why, and Home on the Home Screen needs no words.
        (before < TRIES_HERE && *tries >= TRIES_HERE && counts < TRIES_HERE)
            .then_some(prompt::DEAD_END)
    }

    fn place(&self) -> Place {
        let cur = &self.current;
        let cues = &cur.screen.cues;
        Place {
            hash: cur.hash,
            position: cur.position,
            more: (cues.more_above, cues.more_below, cues.page),
            focus: cur
                .screen
                .elements
                .iter()
                .find(|e| e.focused)
                .map(|e| e.fingerprint),
        }
    }

    /// Element `index` as [`Move`] knows it.
    fn control(&self, index: u32) -> Option<Control> {
        let elements = &self.current.screen.elements;
        let at = elements.iter().position(|e| e.index == index)?;
        let fingerprint = elements.get(at)?.fingerprint;
        let before = elements.iter().take(at);
        Some((
            fingerprint,
            before.filter(|e| e.fingerprint == fingerprint).count(),
        ))
    }

    /// Whether `action`, which is `what`, may be chosen once more on this screen.
    fn is_open(&self, what: &Move, action: &Action) -> bool {
        !self.dead_ends.closed(what) && !self.is_repeated(action)
    }

    /// What can be done with element `index`, which the model knows by `number`. `crossing`: the
    /// rows of the page may stand against a drag.
    fn row(&self, index: u32, number: u32, crossing: bool) -> Option<Row> {
        let element = self.current.screen.get(index)?;
        let control = self.control(index)?;
        let tap = Action::Tap { element: index };
        let reached = self.possible(&tap);
        // It is pressed where it is tapped.
        let suggested = self.current.screen.cues.offer_of(index).is_some();
        let long_press = Action::LongPress {
            element: index,
            duration_ms: DEFAULT_LONG_PRESS_MS,
        };
        let clear = Action::Clear { element: index };
        let field = element.role.is_text_input() && element.enabled;
        // Nothing is typed into a password field: the cursor is put there, and iOS or the owner
        // fills it in (`signin`).
        let type_into = match element.secure {
            true => field && (element.focused || reached),
            false => {
                field
                    && self.possible(&Action::Type {
                        element: Some(index),
                        text: "x".to_owned(),
                        submit: false,
                    })
            }
        };
        Some(Row {
            index,
            number,
            tap: reached && self.is_open(&Move::Tap(control), &tap),
            long_press: reached
                && !suggested
                && self.is_open(&Move::LongPress(control), &long_press),
            type_into: type_into && !self.dead_ends.closed(&Move::Type(control)),
            clear: field
                && self.holds_something(element)
                && self.possible(&clear)
                && self.is_open(&Move::Clear(control), &clear),
            drawn: self.drawn(Some((element, control)), crossing),
        })
    }

    /// Whether nothing on the screen in front stands against `action`: what `prepare` refuses
    /// before it asks what the action means, whatever its text is.
    fn possible(&self, action: &Action) -> bool {
        self.plan_of(action).is_some()
    }

    /// The commands of `action`, if it is [`Self::possible`].
    fn plan_of(&self, action: &Action) -> Option<VecDeque<RunnerCommand>> {
        if self.stands_against(action) {
            return None;
        }
        plan(action, &self.current.screen, Some(&self.tree())).ok()
    }

    /// Whether `action` is refused before anything of it is planned.
    fn stands_against(&self, action: &Action) -> bool {
        let screen = &self.current.screen;
        (uses_foreground_app(action) && self.withheld.is_some())
            || unplaced_target(action, screen).is_some()
            || validate_action(action, screen).is_err()
            || (!matches!(action, Action::Tap { .. })
                && !screen.cues.offers.is_empty()
                && signin::offer_touched(action, screen).is_some())
    }

    /// In which directions a finger can be drawn over an element (with what it is as a control),
    /// or over the page. A scroll and a swipe of the same finger take the same path.
    ///
    /// A drag has a shortest length, so on a small element it begins beside it: up and down on a
    /// row of a list, any way on a button. Such a step is given back as "covered" at the fresh
    /// look every reply that took its time gets (`Session::plan_holds`), and no yes of the owner
    /// carries it (`Session::recheck_approved`).
    ///
    /// `crossing`: whether the rows a sideways drag crosses are read (see
    /// [`Session::offer_on`]). Unread, a drag that they stand against is offered.
    fn drawn(&self, on: Option<(&Element, Control)>, crossing: bool) -> [bool; 4] {
        let control = on.map(|(_, control)| control);
        let mut open = [false; 4];
        for (way, (open, direction)) in open.iter_mut().zip(DIRECTIONS).enumerate() {
            let swipe = Action::Swipe {
                direction,
                element: on.map(|(e, _)| e.index),
            };
            let sideways = matches!(direction, Direction::Left | Direction::Right);
            *open = !self.dead_ends.closed(&Move::Draw(way, control))
                && match on {
                    None => self.possible(&swipe),
                    Some((e, _)) => {
                        let begins = if sideways && !crossing {
                            let (screen, tree) = (&self.current.screen, self.tree());
                            let start = drag_start(GestureKind::Swipe, direction, e, screen, &tree);
                            start.ok().filter(|_| !self.stands_against(&swipe))
                        } else {
                            let plan = self.plan_of(&swipe);
                            plan.and_then(|plan| planned_point(&Exec::Runner(plan)))
                        };
                        begins.is_some_and(|p| e.frame.contains(p))
                    }
                };
        }
        open
    }

    /// Whether field `e` holds a text that can be deleted: one it shows, or the hidden one of a
    /// password field.
    fn holds_something(&self, e: &Element) -> bool {
        let text = e.value.as_deref().filter(|v| !v.is_empty());
        (text.is_some() && text != e.placeholder.as_deref())
            || self.current.screen.cues.is_filled(e.index)
    }
}
