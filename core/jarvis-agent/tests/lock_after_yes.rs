//! SEC-17. A yes is for the screen the owner saw. When the phone locks (or a sheet of the
//! system's comes up) after it and before the step, nothing of the yes is left: on the same
//! screen the question comes again, also when it was only about carrying what Jarvis read into
//! another place. Such a yes is for the one action, so it was kept beside the session's lasting
//! ones, and the lock forgot to take it away. (A sign-in: `signin.rs`.)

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
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    AppInfo, ConfirmRequest, Effect, Event, ModelOutput, Observation, Role, RunnerCommand,
    RunnerResult, Screen, TaskSpec, TimedEvent, UiNode,
};

const NOTES: &str = "com.example.notes";
const SHOP: &str = "com.example.shop";
const FLOW: &str = "what it read there could be passed on here";
/// An input that keeps no approval for the task: every swipe is asked about.
const SWIPE: &str = r#"{"action":"swipe","direction":"up"}"#;

fn page(app: &str, name: &str, children: Vec<UiNode>) -> Screen {
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
        ]);
    screen(app, name, root, false)
}

/// What Jarvis reads first.
fn notes() -> Screen {
    page(
        NOTES,
        "Notes",
        vec![
            text("The gate opens with 4821", rect(16.0, 140.0, 361.0, 40.0)),
            node(Role::Button, "Shop", rect(16.0, 300.0, 361.0, 44.0)),
        ],
    )
}

/// Where a swipe could carry it.
fn shop(deal: &str) -> Screen {
    let mut rows = vec![text(deal, rect(16.0, 100.0, 361.0, 30.0))];
    for k in 0..6 {
        rows.push(node(
            Role::Button,
            &format!("Item {k}"),
            rect(16.0, 150.0 + 60.0 * f64::from(k), 361.0, 44.0),
        ));
    }
    page(SHOP, "Shop", rows)
}

/// An app whose page holds a page: three places, their names too long for one question.
fn three_places() -> Screen {
    page(
        SHOP,
        "Shop $1000.00 $2000.00 $3000.00 $4000.00",
        vec![
            node(Role::Button, "Menu", rect(8.0, 50.0, 80.0, 40.0)),
            UiNode::new(Role::WebView, rect(0.0, 140.0, 393.0, 600.0)).with_children(vec![
                text("Outer page", rect(16.0, 160.0, 361.0, 30.0)),
                UiNode::new(Role::WebView, rect(0.0, 400.0, 393.0, 200.0))
                    .with_children(vec![text("Inner frame", rect(16.0, 420.0, 361.0, 30.0))]),
            ]),
        ],
    )
}

/// The process that shows Face ID, in front.
fn face_id() -> Screen {
    page("com.apple.LocalAuthenticationUIService", "", Vec::new())
}

struct Task {
    s: Session,
    now: u64,
}

impl Task {
    /// Jarvis has read Notes, is on `second` now and wants to swipe there: the question.
    fn asked(second: &Screen) -> (Task, ConfirmRequest) {
        let mut c = config();
        c.known_apps.push(AppInfo::new(NOTES, "Notes"));
        c.known_apps.push(AppInfo::new(SHOP, "Shop"));
        let task = TaskSpec::new("t", "Look through the shop");
        let mut t = Task {
            s: Session::new(c, task, MemoryStore::new()),
            now: 1_000,
        };
        t.step(Event::Start);
        t.look(&notes());
        let open = format!(
            r#"{{"action":"tap","element":{}}}"#,
            index_of(&notes(), "Shop")
        );
        let e = t.model(&open);
        assert!(matches!(e, Effect::Act(RunnerCommand::Tap { .. })), "{e:?}");
        t.done();
        t.look(second);
        let e = t.model(SWIPE);
        let q = question(e);
        assert!(q.flow_only && q.summary.contains(FLOW), "{q:?}");
        (t, q)
    }

    fn step(&mut self, e: Event) -> Effect {
        self.now += 50;
        self.s.step(TimedEvent::new(self.now, e))
    }

    fn look(&mut self, s: &Screen) -> Effect {
        self.step(Event::Observed(Observation::new(s.clone())))
    }

    fn model(&mut self, reply: &str) -> Effect {
        self.step(Event::ModelOutput(ModelOutput { text: reply.into() }))
    }

    fn done(&mut self) -> Effect {
        self.step(Event::ActResult(RunnerResult::ok()))
    }

    /// The owner's yes: Jarvis looks at the screen once more before it acts.
    fn yes(&mut self) {
        let e = self.step(Event::phone_decision(true));
        assert!(matches!(e, Effect::Observe { .. }), "{e:?}");
    }

    /// The owner unlocks the phone, and `s` is in front.
    fn unlocked_on(&mut self, s: &Screen) -> Effect {
        let e = self.step(Event::DeviceUnlocked);
        assert!(matches!(e, Effect::Observe { .. }), "{e:?}");
        self.look(s)
    }
}

fn question(e: Effect) -> ConfirmRequest {
    match e {
        Effect::Confirm(q) => q,
        other => panic!("not asked: {other:?}"),
    }
}

fn is_swipe(e: &Effect) -> bool {
    matches!(e, Effect::Act(RunnerCommand::Swipe { .. }))
}

fn waits_for_unlock(e: &Effect) {
    assert!(matches!(e, Effect::AwaitUnlock { .. }), "{e:?}");
}

/// Every moment between the yes and the step at which the lock can come.
#[test]
fn a_yes_for_one_action_is_asked_for_again_after_a_lock() {
    type Lock = fn(&mut Task) -> Effect;
    let moments: [(&str, Lock); 4] = [
        ("while Jarvis looks once more", |t| {
            t.step(Event::DeviceLocked)
        }),
        ("the look shows the lock screen", |t| {
            let mut locked = Observation::new(shop("Deals"));
            locked.device_locked = true;
            t.step(Event::Observed(locked))
        }),
        ("while the screen settles", |t| {
            let e = t.look(&shop("Deals of the day"));
            assert!(
                matches!(e, Effect::Act(RunnerCommand::Wait { .. })),
                "{e:?}"
            );
            t.step(Event::DeviceLocked)
        }),
        ("the runner refuses to wait on a locked phone", |t| {
            t.look(&shop("Deals of the day"));
            t.step(Event::ActResult(RunnerResult::device_locked()))
        }),
    ];
    for (when, lock) in moments {
        let (mut t, first) = Task::asked(&shop("Deals"));
        t.yes();
        waits_for_unlock(&lock(&mut t));
        let again = question(t.unlocked_on(&shop("Deals")));
        assert_eq!(again, first, "{when}");
        // That yes counts: nothing came between it and the step.
        t.yes();
        let e = t.look(&shop("Deals"));
        assert!(is_swipe(&e), "{when}: {e:?}");
    }
}

/// The runner refused the approved step because the phone was locked: it never ran, and the
/// model, which decides again, does not find the yes still there.
#[test]
fn a_step_the_locked_phone_refused_is_asked_about_again() {
    let (mut t, first) = Task::asked(&shop("Deals"));
    t.yes();
    let e = t.look(&shop("Deals"));
    assert!(is_swipe(&e), "{e:?}");
    waits_for_unlock(&t.step(Event::ActResult(RunnerResult::device_locked())));
    let e = t.unlocked_on(&shop("Deals"));
    assert!(matches!(e, Effect::Infer(_)), "{e:?}");
    assert_eq!(question(t.model(SWIPE)), first);
}

/// A sheet that is the owner's (Face ID, a purchase) is a lock's small sister: what was
/// approved before it is asked about again when it is gone.
#[test]
fn a_yes_is_asked_for_again_after_a_sheet_of_the_systems() {
    let (mut t, first) = Task::asked(&shop("Deals"));
    t.yes();
    let e = t.look(&face_id());
    assert!(matches!(e, Effect::AwaitOwner { .. }), "{e:?}");
    let e = t.step(Event::Tick);
    assert!(matches!(e, Effect::Observe { .. }), "{e:?}");
    assert_eq!(question(t.look(&shop("Deals"))), first);
}

/// A question that does not fit is asked in parts, each on a look of its own. The phone locks
/// during that look, or while the second part is on the screen: the yes to the first one is gone
/// with it, and the asking starts at the first.
#[test]
fn a_yes_to_the_first_part_of_a_question_does_not_outlive_a_lock_either() {
    for second_was_asked in [false, true] {
        let (mut t, first) = Task::asked(&three_places());
        t.yes();
        if second_was_asked {
            let second = question(t.look(&three_places()));
            assert_ne!(second.summary, first.summary);
        }
        waits_for_unlock(&t.step(Event::DeviceLocked));
        let again = question(t.unlocked_on(&three_places()));
        assert_eq!(again, first, "second part asked: {second_was_asked}");
    }
}
