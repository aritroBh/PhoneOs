//! A spoken task begins behind whatever the owner had open (`SessionConfig::
//! front_app_by_chance`, review of 2026-12-24, GAP-2). An app on the deny list that the task does
//! not mean does not end it: Jarvis goes to the Home Screen first, and nothing of that app is in
//! a prompt or on a paired device.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{
    Effect, Event, Key, ModelOutput, Observation, OutcomeStatus, Phase, Role, RunnerCommand,
    RunnerResult, Screen, SessionConfig, TimedEvent, UiNode,
};

const MESSAGES: &str = "com.apple.MobileSMS";
const SETTINGS: &str = "com.apple.Preferences";
/// Stands on the screen of the app that is open, and nowhere else.
const PRIVATE: &str = "Zebra dinner at nine";
const OPEN_SETTINGS: &str = r#"{"action":"open_app","app":"Settings"}"#;
const DONE: &str = r#"{"action":"done","summary":"Done."}"#;
const HOME: RunnerCommand = RunnerCommand::PressKey {
    key: Key::Home,
    expect: None,
};

/// The full policy, for a task that need not mean the app in front.
fn by_chance() -> SessionConfig {
    SessionConfig {
        front_app_by_chance: true,
        ..config()
    }
}

/// A chat, with what the owner would not want read for another task.
fn chat() -> Screen {
    let row = node(Role::StaticText, PRIVATE, rect(16.0, 200.0, 361.0, 44.0));
    let send = node(Role::Button, "Send", rect(320.0, 780.0, 60.0, 40.0));
    screen(
        MESSAGES,
        "Messages",
        app_root("Messages", vec![row, send]),
        false,
    )
}

/// A phone with `front` open, whose apps open and whose Home Screen comes when it is asked for.
fn phone(front: Screen) -> Phone {
    let mine = front.clone();
    Phone::new(front, move |cmd, _| match cmd {
        c if *c == HOME => Transition::Go(home_screen()),
        RunnerCommand::LaunchApp { bundle_id } if bundle_id == SETTINGS => {
            Transition::Go(wifi_screen(false))
        }
        RunnerCommand::LaunchApp { bundle_id } if bundle_id == MESSAGES => Transition::Go(chat()),
        RunnerCommand::LaunchApp { bundle_id } if *bundle_id == mine.app_bundle_id => {
            Transition::Go(mine.clone())
        }
        _ => Transition::Stay,
    })
}

fn launches(r: &Run) -> Vec<&str> {
    let launched = r.acts.iter().filter_map(|a| match a {
        RunnerCommand::LaunchApp { bundle_id } => Some(bundle_id.as_str()),
        _ => None,
    });
    launched.collect()
}

/// Everything that left the session, as text.
fn all_that_left(r: &Run) -> String {
    serde_json::to_string(&r.effects).unwrap()
}

fn looked(at: Screen) -> Event {
    Event::Observed(Observation {
        screen: at,
        screenshot: None,
        device_locked: false,
    })
}

fn said(reply: &str) -> Event {
    Event::ModelOutput(ModelOutput { text: reply.into() })
}

/// A session stepped by hand, with the clock that goes with it.
struct ByHand {
    session: Session,
    now: u64,
}

impl ByHand {
    fn new(config: SessionConfig, task: &str) -> Self {
        let task = jarvis_proto::TaskSpec::new("t", task);
        let mut it = ByHand {
            session: Session::new(config, task, MemoryStore::new()),
            now: 1_000,
        };
        let first = it.step(Event::Start);
        assert!(matches!(first, Effect::Observe { .. }), "{first:?}");
        it
    }

    fn step(&mut self, event: Event) -> Effect {
        self.now += TICK_MS;
        self.session.step(TimedEvent::new(self.now, event))
    }

    fn hidden(&self) -> bool {
        self.session.progress().screen_hidden
    }
}

fn home_pressed(effect: &Effect) -> bool {
    matches!(effect, Effect::Act(c) if *c == HOME)
}

// ---- on the deny list: the Home Screen first --------------------------------------------------

/// Today the task ends here, although it has nothing to do with the app.
#[test]
fn a_denied_app_that_is_open_is_left_for_the_home_screen_unread() {
    let from = |front| {
        run(
            by_chance(),
            "Open the settings",
            MemoryStore::new(),
            phone(front),
            Script::model(&[OPEN_SETTINGS, DONE]),
        )
    };
    let r = from(passwords_screen());
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    assert_eq!(r.acts[0], HOME);
    assert_eq!(launches(&r), [SETTINGS]);
    assert!(r.confirms.is_empty(), "{:?}", r.confirms);
    // The press is no step of the task, and nothing of the app is in anything that left.
    assert_eq!(r.outcome.steps, from(home_screen()).outcome.steps);
    let left = all_that_left(&r);
    for private in ["example.com", "Passwords", "com.apple.Passwords"] {
        assert!(!left.contains(private), "{private}: {left}");
    }
    // The model knows that something was open, or it would guess what "it" is.
    let first = &r.requests[0].user;
    assert!(first.contains("left without reading it"), "{first}");
    assert!(!r.requests[1].user.contains("left without reading it"));
}

/// It is gone home once. An app that is still there ends the task, as one that is met later.
#[test]
fn a_denied_app_that_stays_in_front_ends_the_task() {
    for answer in [
        RunnerResult::ok(),
        RunnerResult::err("the button did not react"),
        RunnerResult::unanswered("timed out after 20 s"),
        RunnerResult::stale("com.apple.Passwords"),
    ] {
        let stays = Phone::new(passwords_screen(), move |_, _| {
            Transition::Reply(None, answer.clone())
        });
        let r = run(
            by_chance(),
            "Open the settings",
            MemoryStore::new(),
            stays,
            Script::model(&[OPEN_SETTINGS]),
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Blocked);
        assert!(r.outcome.summary.contains("is on the deny list"));
        assert_eq!(r.acts, [HOME]);
        assert_eq!(r.infers(), 0);
        assert!(!all_that_left(&r).contains("example.com"));
    }
}

/// The press failed, or nobody knows, and the Home Screen is there all the same: what the look
/// shows counts.
#[test]
fn the_look_after_the_home_press_decides_not_its_answer() {
    let away = Phone::new(passwords_screen(), |cmd, _| match cmd {
        c if *c == HOME => Transition::Unanswered(Some(home_screen())),
        _ => Transition::Go(wifi_screen(false)),
    });
    let r = run(
        by_chance(),
        "Open the settings",
        MemoryStore::new(),
        away,
        Script::model(&[OPEN_SETTINGS, DONE]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    assert_eq!(r.acts.len(), 2);
}

/// "Reply to this" means the app that is open: there is nothing Jarvis could do instead.
#[test]
fn a_task_about_the_denied_app_in_front_still_ends_there() {
    for task in [
        "Copy this password",
        "What does it say here",
        "Scroll down",
        "Add a password in Passwords",
    ] {
        let r = run(
            by_chance(),
            task,
            MemoryStore::new(),
            phone(passwords_screen()),
            Script::model(&[DONE]),
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Blocked, "{task}");
        assert!(r.acts.is_empty(), "{task}: {:?}", r.acts);
        assert_eq!(r.infers(), 0, "{task}");
    }
}

/// A step of a workflow that says "Start with the app that is open" means it.
#[test]
fn without_the_setting_a_denied_app_in_front_ends_the_task() {
    let r = run(
        config(),
        "Open the settings",
        MemoryStore::new(),
        phone(passwords_screen()),
        Script::model(&[OPEN_SETTINGS, DONE]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Blocked);
    assert!(r.acts.is_empty());
}

/// Only the app the task began behind is left alone. Where the task itself leads into a denied
/// app, it ends.
#[test]
fn a_denied_app_met_later_ends_the_task() {
    let leads = Phone::new(home_screen(), |cmd, _| match cmd {
        RunnerCommand::LaunchApp { .. } => Transition::Go(wifi_screen(false)),
        RunnerCommand::Tap { .. } => Transition::Go(passwords_screen()),
        _ => Transition::Stay,
    });
    let r = run(
        by_chance(),
        "Open the settings",
        MemoryStore::new(),
        leads,
        Script::model(&[
            OPEN_SETTINGS,
            r#"{"action":"tap","element":"@switch:Wi-Fi"}"#,
        ])
        .decisions(&[true]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Blocked, "{:?}", r.outcome);
    assert!(!r.acts.contains(&HOME), "{:?}", r.acts);
}

/// From the first look to the one at the Home Screen a paired device is told that the screen is
/// withheld: the shell holds the look the session dropped.
#[test]
fn the_dropped_look_never_reaches_a_paired_device() {
    let mut it = ByHand::new(by_chance(), "Open the settings");
    assert!(!it.hidden(), "nothing was seen yet");
    let press = it.step(looked(passwords_screen()));
    assert!(home_pressed(&press), "{press:?}");
    let progress = it.session.progress();
    assert!(progress.screen_hidden);
    assert_eq!((progress.app, progress.step), (None, 0));
    assert_eq!(progress.phase, Phase::Observing);
    let look = it.step(Event::ActResult(RunnerResult::ok()));
    assert!(matches!(look, Effect::Observe { screenshot: false }));
    assert!(it.hidden(), "the look at the Home Screen is not there yet");
    let ask = it.step(looked(home_screen()));
    assert!(matches!(ask, Effect::Infer(_)), "{ask:?}");
    assert!(!it.hidden());
}

/// A lock comes in between, reported by the shell or by the runner: after the unlock Jarvis
/// looks first, and leaves the app that is in front again. Not for ever.
#[test]
fn a_lock_during_the_home_press_begins_again_with_a_look() {
    let locks: [fn() -> Event; 2] = [
        || Event::DeviceLocked,
        || Event::ActResult(RunnerResult::device_locked()),
    ];
    for lock in locks {
        let mut it = ByHand::new(by_chance(), "Open the settings");
        assert!(home_pressed(&it.step(looked(passwords_screen()))));
        assert!(matches!(it.step(lock()), Effect::AwaitUnlock { .. }));
        assert!(it.hidden());
        let look = it.step(Event::DeviceUnlocked);
        assert!(matches!(look, Effect::Observe { .. }), "{look:?}");
        assert!(it.hidden());
        assert!(home_pressed(&it.step(looked(passwords_screen()))));
        let _ = it.step(Event::ActResult(RunnerResult::ok()));
        assert!(matches!(it.step(looked(home_screen())), Effect::Infer(_)));
    }
    // A runner that calls the phone locked at every press.
    let mut it = ByHand::new(by_chance(), "Open the settings");
    let mut effect = it.step(looked(passwords_screen()));
    let mut presses = 0;
    for _ in 0..20 {
        effect = match effect {
            Effect::Act(c) if c == HOME => {
                presses += 1;
                it.step(Event::ActResult(RunnerResult::device_locked()))
            }
            Effect::AwaitUnlock { .. } => it.step(Event::DeviceUnlocked),
            Effect::Observe { .. } => it.step(looked(passwords_screen())),
            other => {
                let Effect::Finished(o) = &other else {
                    panic!("{other:?}")
                };
                assert_eq!(o.status, OutcomeStatus::Blocked);
                break;
            }
        };
    }
    assert!((2..=3).contains(&presses), "{presses}");
}

/// A sheet only the owner may answer lies over the denied app: Home would answer it with no.
#[test]
fn a_sheet_of_the_owners_is_not_closed_by_going_home() {
    let mut pay = passwords_screen();
    let button = node(Role::Button, "Pay", rect(20.0, 700.0, 300.0, 50.0));
    pay.root.children.push(
        UiNode::new(Role::Sheet, rect(0.0, 400.0, 393.0, 452.0)).with_children(vec![
            text("Double Click to Pay", rect(20.0, 500.0, 300.0, 40.0)),
            button,
        ]),
    );
    for owner in jarvis_safety::SHEET_OWNERS.iter().map(|(id, _)| *id) {
        let mut config = by_chance();
        config.policy.denied_apps.push(owner.to_owned());
        let sheet = Screen {
            app_bundle_id: owner.to_owned(),
            ..pay.clone()
        };
        let mut it = ByHand::new(config, "Open the settings");
        let effect = it.step(looked(sheet));
        assert!(!matches!(effect, Effect::Act(_)), "{owner}: {effect:?}");
    }
}

/// Teaches "Turn off Wi-Fi" from the Home Screen, or runs it behind `front`.
fn turn_off_wifi(memory: MemoryStore, front: Screen) -> Run {
    let phone = Phone::new(front, |cmd, s| match cmd {
        c if *c == HOME => Transition::Go(home_screen()),
        RunnerCommand::LaunchApp { .. } => Transition::Go(wifi_screen(true)),
        RunnerCommand::Tap { .. } if s.app_bundle_id == SETTINGS => {
            Transition::Go(wifi_screen(false))
        }
        _ => Transition::Stay,
    });
    let turn_off = r#"{"action":"tap","element":"@switch:Wi-Fi"}"#;
    let script = Script::model(&[OPEN_SETTINGS, turn_off, DONE]).decisions(&[true, true]);
    run(by_chance(), "Turn off Wi-Fi", memory, phone, script)
}

/// A learned routine begins at the Home Screen then: no model call, and it keeps its good name.
#[test]
fn a_learned_routine_starts_from_the_home_screen() {
    let taught = turn_off_wifi(MemoryStore::new(), home_screen()).memory;
    assert_eq!(taught.flows.len(), 1);
    let r = turn_off_wifi(taught, passwords_screen());
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    assert_eq!(r.infers(), 0);
    assert_eq!(r.acts[0], HOME);
    assert_eq!(launches(&r), [SETTINGS]);
    let flow = &r.memory.flows.flows()[0];
    assert_eq!((flow.successes, flow.failures), (2, 0));
}

/// Stop, a wrong answer and the end of the time end the run while Home is being pressed.
#[test]
fn the_home_press_can_be_stopped() {
    let pressed = || {
        let mut it = ByHand::new(by_chance(), "Open the settings");
        assert!(home_pressed(&it.step(looked(passwords_screen()))));
        it
    };
    let ended = |e: Effect| match e {
        Effect::Finished(o) => o,
        other => panic!("{other:?}"),
    };
    let stopped = ended(pressed().step(Event::Cancel));
    assert_eq!(stopped.status, OutcomeStatus::Cancelled);
    let wrong = ended(pressed().step(said("{}")));
    assert_eq!(wrong.status, OutcomeStatus::Failed);
    assert!(wrong.summary.contains("while waiting for the runner"));
    let mut late = pressed();
    late.now += by_chance().policy.max_duration_ms;
    let late = ended(late.step(Event::ActResult(RunnerResult::ok())));
    assert_eq!(late.summary, "Time budget used up.");
}

/// Jarvis's own app and the Home Screen are what they were: a page that is not shown, and the
/// phone's own screen, which is read.
#[test]
fn jarvis_itself_and_the_home_screen_are_as_before() {
    for chance in [false, true] {
        let mut config = config();
        config.agent_bundle_ids = vec!["dev.jarvis.app".into()];
        config.front_app_by_chance = chance;
        let mut own = chat();
        own.app_bundle_id = "dev.jarvis.app".into();
        for drives in [false, true] {
            config.drive_own_app = drives;
            let mut it = ByHand::new(config.clone(), "Open the settings");
            let Effect::Infer(request) = it.step(looked(own.clone())) else {
                panic!()
            };
            assert_eq!(request.user.contains(PRIVATE), drives, "{chance}");
            assert_eq!(it.hidden(), !drives, "{chance}");
        }
        let mut it = ByHand::new(config.clone(), "Open the settings");
        let Effect::Infer(request) = it.step(looked(home_screen())) else {
            panic!()
        };
        assert!(request.user.contains("Shop"), "{}", request.user);
        assert!(!it.hidden());
    }
}
