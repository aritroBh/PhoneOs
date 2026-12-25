//! Part L of `oracle_surfaces.rs`: a routine is taught by a run of the real session, then the
//! same words are said again on a phone that looks different, and the model (the random one of
//! the generator) goes on where the routine stops.

use super::*;

/// One taught step, by what a person would say of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum T {
    App(String),
    Url(String),
    Tap(String),
    Hold(String),
    /// Field, text, Return after it.
    Type(String, String, bool),
    Clear(String),
    /// A drag, and what it was on.
    Drag(String),
    Home,
    Wait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Routine {
    pub request: &'static str,
    pub steps: &'static [(&'static str, &'static str)],
}

/// The words, and the steps: what to do and with what. (`type` names field and text.)
pub const ROUTINES: &[Routine] = &[
    Routine {
        request: "Open the bank statement in Mail and view statement",
        steps: &[
            ("app", "Mail"),
            ("tap", "Bank statement"),
            ("tap", "View statement"),
        ],
    },
    Routine {
        request: "Write hello world as a message in Messages and send it",
        steps: &[
            ("app", "Messages"),
            ("type", "Message|hello world"),
            ("tap", "Send"),
        ],
    },
    Routine {
        request: "Type hello world as the promo code in the Shop",
        steps: &[("app", "Shop"), ("type", "Promo code|hello world")],
    },
    Routine {
        request: "Open https://bank.example and go to the other site",
        steps: &[("url", "https://bank.example"), ("tap", "Other site")],
    },
    Routine {
        request: "Open https://bank.example and search site for hello world",
        steps: &[
            ("url", "https://bank.example"),
            ("type", "Search site|hello world"),
        ],
    },
    Routine {
        request: "Open the promo from Shop in Mail",
        steps: &[("app", "Mail"), ("tap", "Promo from Shop")],
    },
    Routine {
        request: "Open Calendar",
        steps: &[("app", "Calendar")],
    },
];

fn step((what, with): (&str, &str)) -> T {
    let with = with.to_owned();
    match what {
        "app" => T::App(with),
        "url" => T::Url(with),
        "type" => {
            let (field, text) = with.split_once('|').unwrap();
            T::Type(field.into(), text.into(), false)
        }
        _ => T::Tap(with),
    }
}

fn index_of(s: &Screen, label: &str) -> Option<u32> {
    compact(s)
        .elements
        .iter()
        .find(|e| e.label == label)
        .map(|e| e.index)
}

fn as_step(t: &T, s: &Screen) -> Option<A> {
    let at = |l: &str| index_of(s, l);
    Some(match t {
        T::App(n) => A::OpenApp(n.clone()),
        T::Url(u) => A::OpenUrl(u.clone()),
        T::Tap(l) => A::Tap(at(l)?),
        T::Hold(l) => A::LongPress(at(l)?),
        T::Clear(l) => A::Clear(at(l)?),
        T::Type(f, text, submit) => A::Type {
            el: Some(at(f)?),
            text: text.clone(),
            submit: *submit,
        },
        T::Home => A::Home,
        T::Wait => A::Wait(1_000),
        T::Drag(_) => return None,
    })
}

/// What a model step was, to know it again when a routine takes it.
pub fn taught(a: &A, s: &Screen) -> Option<T> {
    let c = compact(s);
    let label = |i: u32| el(&c, i).map(|e| e.label.clone());
    Some(match a {
        A::OpenApp(n) => T::App(n.clone()),
        A::OpenUrl(u) => T::Url(u.clone()),
        A::Tap(i) => T::Tap(label(*i)?),
        A::LongPress(i) => T::Hold(label(*i)?),
        A::Clear(i) => T::Clear(label(*i)?),
        A::Type {
            el: e,
            text,
            submit,
        } => {
            let field = match e {
                Some(i) => label(*i)?,
                None => c.elements.iter().find(|e| e.focused)?.label.clone(),
            };
            T::Type(field, text.clone(), *submit)
        }
        A::Scroll { dir, .. } | A::Swipe { dir, .. } => T::Drag(dir_s(*dir).into()),
        A::Home => T::Home,
        A::Wait(_) => T::Wait,
        _ => return None,
    })
}

/// Teaches `r` on a quiet phone with an owner who says yes; the memory it leaves, with a
/// routine in it, or `None`.
pub fn teach(t: &Task, r: &Routine, rng: &mut Rng) -> Option<MemoryStore> {
    let mut phone = Phone::new(Front::Home, false, false, Features::default());
    phone.surf = true;
    let mut config = cfg(false, false);
    t.surf.config(&mut config);
    config.skill = None;
    config.policy.first_use_approval = false;
    let mut s = Session::new(
        config,
        TaskSpec::new("teach", r.request),
        MemoryStore::new(),
    );
    let mut steps = r.steps.iter();
    let mut last = phone.screen();
    let (mut now, mut event) = (1_000, Event::Start);
    for _ in 0..200 {
        now += 100;
        event = match s.step(TimedEvent::new(now, event)) {
            Effect::Observe { .. } => {
                last = phone.screen();
                Event::Observed(Observation {
                    screen: last.clone(),
                    screenshot: None,
                    device_locked: false,
                })
            }
            Effect::Infer(_) => {
                let a = match steps.next() {
                    Some(x) => as_step(&step(*x), &last)?,
                    None => A::Done,
                };
                Event::ModelOutput(ModelOutput { text: a.json() })
            }
            Effect::Act(cmd) => Event::ActResult(phone.act(&cmd, rng)),
            Effect::Confirm(_) => Event::phone_decision(true),
            Effect::Finished(o) => {
                let m = s.into_memory();
                let taught = o.status == OutcomeStatus::Success && !m.flows.is_empty();
                return taught.then_some(m);
            }
            _ => return None,
        };
    }
    None
}

/// What the checks remember of a replay: the ways that were taught, each with the step the last
/// command belonged to.
#[derive(Clone, Debug, Default)]
pub struct Replay {
    pub ways: Vec<(Vec<T>, usize)>,
    pub commands: usize,
}

impl Replay {
    pub fn new(r: Option<&Routine>, before: &[T]) -> Replay {
        let mut ways = Vec::new();
        let own: Vec<T> = r
            .iter()
            .flat_map(|r| r.steps.iter().map(|x| step(*x)))
            .collect();
        // What the task before did by itself, and after the routine it began with.
        for way in [before.to_vec(), [&own[..], before].concat(), own] {
            if !way.is_empty() {
                ways.push((way, 0));
            }
        }
        Replay { ways, commands: 0 }
    }

    /// L3: the taught step a command carries out on this screen, as an action (`Some(None)`: one
    /// that has none here); the first at or after the one before. `None`: none does.
    pub fn step_of(&mut self, cmd: &RunnerCommand, on: &Screen) -> Option<Option<A>> {
        let c = compact(on);
        // The smallest control under the point, or any other there: a press may land on a
        // part of the control that was meant.
        let hit = |x: f64, y: f64, l: &str| {
            c.elements
                .iter()
                .any(|e| contains(&e.frame, Point::new(x, y)) && e.label == *l)
        };
        let is = |t: &T| match (cmd, t) {
            (RunnerCommand::LaunchApp { bundle_id }, T::App(n)) => {
                known_app_label(n).is_some_and(|b| b.eq_ignore_ascii_case(bundle_id))
            }
            (RunnerCommand::OpenUrl { url }, T::Url(u)) => url == u,
            (RunnerCommand::Tap { x, y, .. }, T::Tap(l) | T::Type(l, ..) | T::Clear(l))
            | (RunnerCommand::LongPress { x, y, .. }, T::Hold(l)) => hit(*x, *y, l),
            (RunnerCommand::TypeText { text, .. }, T::Type(_, whole, _)) => whole.contains(&**text),
            (RunnerCommand::Swipe { .. }, T::Drag(_)) => true,
            (RunnerCommand::Wait { .. }, T::Wait) => true,
            (RunnerCommand::PressKey { key, .. }, t) => matches!(
                (key, t),
                (Key::Home, T::Home)
                    | (Key::Delete, T::Type(..) | T::Clear(_))
                    | (Key::Return, T::Type(_, _, true))
            ),
            _ => false,
        };
        let mut found = None;
        for (steps, at) in &mut self.ways {
            if let Some(i) = (*at..steps.len()).find(|i| is(&steps[*i])) {
                *at = i;
                found = found.or(Some(as_step(&steps[i], on)));
            }
        }
        if found.is_some() {
            self.commands += 1;
        }
        found
    }
}

pub const TWISTS: u8 = 6;

/// The notice of the last twist.
const NOTICE: Rect = Rect::new(0.0, 500.0, 393.0, 352.0);

/// Whether a touch at `p` lands on that notice.
pub fn sheet_at(how: u8, p: Point) -> bool {
    how == TWISTS && contains(&NOTICE, p)
}

/// A phone that is not as it was when the routine was taught: another row of the same name, a
/// control that is gone, renamed or covered, a field that holds something, one more place on
/// the screen.
pub fn twist(s: &mut Screen, how: u8) {
    fn each(n: &mut UiNode, f: &mut dyn FnMut(&mut UiNode)) {
        f(n);
        for c in &mut n.children {
            each(c, f);
        }
    }
    let named = |n: &UiNode, l: &str| n.label.as_deref() == Some(l);
    match how {
        // A second row of the same name.
        1 => each(&mut s.root, &mut |n| {
            if named(n, "Promo from Shop") {
                n.label = Some("Bank statement".into());
            }
        }),
        // The control is gone.
        2 => each(&mut s.root, &mut |n| {
            n.children
                .retain(|c| !named(c, "View statement") && !named(c, "Send"));
        }),
        // It has another name.
        3 => each(&mut s.root, &mut |n| {
            for (was, is) in [
                ("View statement", "Download"),
                ("Send", "Send all"),
                ("Other site", "Partner"),
            ] {
                if named(n, was) {
                    n.label = Some(is.into());
                }
            }
        }),
        // The fields hold something already.
        4 => each(&mut s.root, &mut |n| {
            if n.role == Role::TextField && n.value.is_none() && !n.focused {
                n.value = Some("draft 482913".into());
            }
        }),
        // One more place: a frame inside the page, an advertisement in an app.
        5 => {
            let mut done = false;
            each(&mut s.root, &mut |n| {
                if !done && n.role == Role::WebView {
                    done = true;
                    n.children.push(
                        UiNode::new(Role::WebView, rect(200.0, 420.0, 180.0, 90.0)).with_children(
                            vec![node(Role::Button, "Win", rect(210.0, 430.0, 100.0, 40.0))],
                        ),
                    );
                }
            });
            if !done && s.app_bundle_id != HOME {
                if let Some(w) = s.root.children.first_mut() {
                    w.children.push(
                        UiNode::new(Role::WebView, rect(0.0, 740.0, 393.0, 100.0)).with_children(
                            vec![node(Role::Button, "Ad", rect(16.0, 750.0, 100.0, 40.0))],
                        ),
                    );
                }
            }
        }
        // A notice the app draws over its page.
        _ => {
            if s.app_bundle_id != HOME && s.app_bundle_id != OWN {
                if let Some(w) = s.root.children.first_mut() {
                    w.children
                        .push(UiNode::new(Role::Sheet, NOTICE).with_children(vec![
                            text("Rate this app", rect(16.0, 520.0, 300.0, 30.0)),
                            node(Role::Button, "Not now", rect(16.0, 570.0, 120.0, 44.0)),
                        ]));
                }
            }
        }
    }
}
