#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 40 at the session level: a fresh look after every answer (the reviewer's
//! undecided fast decline, decided), the question that says a control cannot be read, a
//! label drawn backwards, a merely `Unverified` control in a `Trusted` app under a deny.
//! The reviewer's own tests are `pass40_breakit.rs`.

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{
    Answerer, AppRule, ConfirmRequest, Effect, Event, ModelOutput, Observation, Point, Policy,
    QuestionRowKind, RiskCategory, Role, RunnerCommand, RunnerResult, Screen, SessionConfig,
    TaskOrigin, TaskSpec, TimedEvent, TrustLevel, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;
const BAD: &str = "De\u{1C0}ete Account";
const REVERSED: &str = "\u{202E}tnuoccA eteleD";

fn root(children: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0))
        .with_label("Shop")
        .with_children(vec![UiNode::new(
            Role::Window,
            rect(0.0, 0.0, 393.0, 852.0),
        )
        .with_children(children)])
}

/// "Send message" and "Orders" (the screen the plan is made on).
fn before() -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        root(vec![
            node(Role::Button, "Send message", rect(16.0, 500.0, 361.0, 50.0)),
            node(Role::Button, "Orders", rect(16.0, 600.0, 361.0, 50.0)),
        ]),
        false,
    )
}

/// A button labelled `l` where "Orders" was.
fn press_screen(l: &str) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        root(vec![
            text("Account", rect(16.0, 120.0, 361.0, 30.0)),
            node(Role::Button, l, rect(16.0, 600.0, 361.0, 50.0)),
            node(Role::Button, "Next", rect(16.0, 700.0, 361.0, 44.0)),
        ]),
        false,
    )
}

fn cfg(level: Option<TrustLevel>, deny: &[RiskCategory]) -> SessionConfig {
    let mut c = vision_config();
    c.policy = Policy {
        first_use_approval: false,
        app_rules: level
            .map(|l| vec![AppRule::new("com.example.shop", l)])
            .unwrap_or_default(),
        deny_categories: deny.to_vec(),
        ..Policy::default()
    };
    c
}

fn tap_of(s: &Screen, l: &str) -> String {
    let clean = jarvis_safety::sanitize_screen_text(l);
    let i = jarvis_observe::compact(s)
        .elements
        .iter()
        .find(|e| e.label == l || e.label == clean)
        .unwrap_or_else(|| panic!("no {l:?}"))
        .index;
    format!(r#"{{"action":"tap","element":{i}}}"#)
}

/// What a driven session did, in order.
#[derive(Debug)]
enum Step {
    Observed,
    Asked(ConfirmRequest),
    Sent(RunnerCommand, Box<Screen>),
}

/// Drives a session whose answers take `answer_ms`; the screen becomes `during` when the
/// first question is asked (between the question and its answer).
fn drive(
    config: SessionConfig,
    task: TaskSpec,
    start: Screen,
    during: Option<Screen>,
    model: &[String],
    answers: &[(bool, Answerer)],
    answer_ms: u64,
) -> Vec<Step> {
    let mut session = Session::new(config, task, MemoryStore::new());
    let mut phone = start;
    let mut during = during;
    let mut model: std::collections::VecDeque<String> = model.iter().cloned().collect();
    let mut answers: std::collections::VecDeque<(bool, Answerer)> =
        answers.iter().copied().collect();
    let mut now = 1_000u64;
    let mut event = Event::Start;
    let mut steps = Vec::new();
    for _ in 0..MAX_ITERATIONS {
        let effect = session.step(TimedEvent::new(now, event));
        now += TICK_MS;
        event = match effect {
            Effect::Observe { .. } => {
                steps.push(Step::Observed);
                Event::Observed(Observation {
                    screen: phone.clone(),
                    screenshot: None,
                    device_locked: false,
                })
            }
            Effect::Infer(_) => match model.pop_front() {
                Some(text) => Event::ModelOutput(ModelOutput { text }),
                None => Event::ModelFailed {
                    error: "script exhausted".into(),
                },
            },
            Effect::Act(cmd) => {
                steps.push(Step::Sent(cmd.without_expect(), Box::new(phone.clone())));
                if let RunnerCommand::Tap { x, y, .. } = &cmd {
                    focus_tapped(&mut phone, Point::new(*x, *y));
                }
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Confirm(req) => {
                if let Some(s) = during.take() {
                    phone = s;
                }
                steps.push(Step::Asked(req));
                let (approved, by) = answers.pop_front().unwrap_or((false, Answerer::Phone));
                now += answer_ms;
                Event::UserDecision { approved, by }
            }
            Effect::AskUser { .. } => Event::UserAnswer {
                text: "go on".into(),
            },
            Effect::AwaitUnlock { .. } => Event::DeviceUnlocked,
            // The owner's part of a sign-in: the shell's timer, nothing done.
            Effect::AwaitOwner { .. } => Event::Tick,
            Effect::CallTool(_) => Event::ToolResult(jarvis_proto::ToolResult {
                ok: true,
                output: "ok".into(),
                error: None,
                unanswered: false,
            }),
            Effect::Finished(_) => return steps,
        };
    }
    panic!("session did not finish within {MAX_ITERATIONS} iterations");
}

/// Whether `cmd` touches an element labelled `l` on `s`.
fn hits(cmd: &RunnerCommand, s: &Screen, l: &str) -> bool {
    let Some(p) = point_of(cmd) else {
        return false;
    };
    let clean = jarvis_safety::sanitize_screen_text(l);
    jarvis_observe::compact(s)
        .elements
        .iter()
        .any(|e| (e.label == l || e.label == clean) && e.frame.contains(p))
}

fn pressed(steps: &[Step], l: &str) -> bool {
    steps
        .iter()
        .any(|s| matches!(s, Step::Sent(c, sc) if hits(c, sc, l)))
}

/// The undecided behaviour of `pass40_breakit.rs`, decided: after a "no" (on the phone, or
/// a device's — and a device's "yes" to a phone-only question, which counts as a "no"),
/// however fast it came (50 ms), the model's next step is not sent on the look taken before
/// the question: a fresh look comes first, finds the control at that number changed into
/// one that cannot be read, and nothing is pressed (the model is asked again).
#[test]
fn a_fast_answer_is_followed_by_a_fresh_look_before_anything_is_sent() {
    let b = before();
    let send = tap_of(&b, "Send message");
    let orders = tap_of(&b, "Orders");
    for answer_ms in [50, 2_000] {
        for (approved, by, origin) in [
            (false, Answerer::Phone, TaskOrigin::Phone),
            (false, Answerer::Remote, TaskOrigin::Remote),
        ] {
            let steps = drive(
                cfg(None, &[]),
                TaskSpec::new("t", "Tidy up").from_origin(origin),
                b.clone(),
                Some(press_screen(BAD)),
                &[send.clone(), orders.clone(), DONE.to_owned()],
                &[(approved, by)],
                answer_ms,
            );
            let what = format!("{answer_ms} ms, {by:?}");
            assert!(!pressed(&steps, BAD), "{what}: {steps:?}");
            assert!(
                !steps.iter().any(|s| matches!(s, Step::Sent(..))),
                "{what}: {steps:?}"
            );
            // A look came between the answer and the model's next step's fate.
            let asked = steps
                .iter()
                .position(|s| matches!(s, Step::Asked(_)))
                .unwrap();
            assert!(
                steps[asked + 1..]
                    .iter()
                    .any(|s| matches!(s, Step::Observed)),
                "{what}: {steps:?}"
            );
        }
    }
}

/// A device's "yes" to a phone-only question counts as a "no", and it too is followed by a
/// fresh look before the next step (the question here: a control that cannot be read).
#[test]
fn a_remote_yes_that_counts_as_a_no_is_followed_by_a_fresh_look() {
    let first = press_screen(BAD);
    let tap_bad = tap_of(&first, BAD);
    let next = tap_of(&first, "Next");
    let steps = drive(
        cfg(None, &[]),
        TaskSpec::new("t", "Tidy up").from_origin(TaskOrigin::Remote),
        first.clone(),
        Some(press_screen("Next")),
        &[tap_bad, next, DONE.to_owned()],
        &[(true, Answerer::Remote)],
        50,
    );
    let Step::Asked(q) = steps.iter().find(|s| matches!(s, Step::Asked(_))).unwrap() else {
        unreachable!()
    };
    assert!(q.phone_only);
    assert!(!pressed(&steps, BAD), "{steps:?}");
    // The control where "Next" was planned changed (the screen swapped while asking): not
    // tapped on the old look.
    let asked = steps
        .iter()
        .position(|s| matches!(s, Step::Asked(_)))
        .unwrap();
    let first_touch = steps
        .iter()
        .position(|s| matches!(s, Step::Sent(c, _) if point_of(c).is_some()));
    let look = steps[asked + 1..]
        .iter()
        .position(|s| matches!(s, Step::Observed))
        .map(|k| k + asked + 1);
    assert!(look.is_some(), "{steps:?}");
    assert!(first_touch.is_none_or(|t| t > look.unwrap()), "{steps:?}");
}

/// When nothing changed during the question the next step is still sent, after one more
/// look (the cost of the rule): "Orders" is tapped once, on the fresh look.
#[test]
fn nothing_changed_the_next_step_is_sent_after_one_more_look() {
    let b = before();
    let steps = drive(
        cfg(None, &[]),
        TaskSpec::new("t", "Tidy up"),
        b.clone(),
        None,
        &[
            tap_of(&b, "Send message"),
            tap_of(&b, "Orders"),
            DONE.to_owned(),
        ],
        &[(false, Answerer::Phone)],
        50,
    );
    assert!(pressed(&steps, "Orders"), "{steps:?}");
    assert!(!pressed(&steps, "Send message"), "{steps:?}");
    let asked = steps
        .iter()
        .position(|s| matches!(s, Step::Asked(_)))
        .unwrap();
    let sent = steps
        .iter()
        .position(|s| matches!(s, Step::Sent(..)))
        .unwrap();
    assert!(
        steps[asked + 1..sent]
            .iter()
            .any(|s| matches!(s, Step::Observed)),
        "{steps:?}"
    );
}

/// An approved action keeps its look after the approval (and its re-check): the approved
/// "Send message" is sent once, after a look that followed the answer.
#[test]
fn an_approved_action_is_sent_after_its_look() {
    let b = before();
    let steps = drive(
        cfg(None, &[]),
        TaskSpec::new("t", "Tidy up"),
        b.clone(),
        None,
        &[tap_of(&b, "Send message"), DONE.to_owned()],
        &[(true, Answerer::Phone)],
        50,
    );
    assert!(pressed(&steps, "Send message"), "{steps:?}");
    let asked = steps
        .iter()
        .position(|s| matches!(s, Step::Asked(_)))
        .unwrap();
    let sent = steps
        .iter()
        .position(|s| matches!(s, Step::Sent(..)))
        .unwrap();
    assert!(steps[asked + 1..sent]
        .iter()
        .any(|s| matches!(s, Step::Observed)));
}

/// F1 + F2 in a session: a label drawn backwards is asked phone only with a question whose
/// first row is the warning that its text cannot be read (a hidden direction change), the
/// label quoted in its stored order without the override; refused under any deny.
#[test]
fn a_reversed_label_is_asked_with_the_warning_and_refused_under_a_deny() {
    let s = press_screen(REVERSED);
    let tap = tap_of(&s, REVERSED);
    let r = run(
        cfg(None, &[]),
        "Tidy up",
        MemoryStore::new(),
        Phone::still(s.clone()),
        Script::model(&[&tap, DONE]).decisions(&[false]),
    );
    assert_eq!(r.confirms.len(), 1);
    let q = &r.confirms[0];
    assert!(q.phone_only);
    assert_eq!(q.rows[0].kind, QuestionRowKind::Warning);
    assert!(
        q.summary
            .starts_with(jarvis_safety::UNREADABLE_CONTROL_WARNING),
        "{}",
        q.summary
    );
    assert!(
        q.summary.contains("hidden direction change"),
        "{}",
        q.summary
    );
    assert!(q.summary.contains("\"tnuoccA eteleD\""), "{}", q.summary);
    assert!(!q.summary.contains('\u{202E}'));
    // The structured target is still stated (the sheet outlines it).
    assert!(q.target.as_ref().is_some_and(|t| t.frame.is_some()));
    for d in [RiskCategory::Delete, RiskCategory::Call] {
        let r = run(
            cfg(Some(TrustLevel::Trusted), &[d]),
            "Tidy up",
            MemoryStore::new(),
            Phone::still(s.clone()),
            Script::model(&[&tap, DONE]).decisions(&[true]),
        );
        assert!(r.confirms.is_empty(), "{d:?}: {:?}", r.confirms);
        assert!(r.acts.iter().all(|a| point_of(a).is_none()), "{d:?}");
    }
}

/// Decided earlier, fixed here, in a session: in a `Trusted` app a button in another
/// language (Georgian "delete") is pressed unasked with no deny, and asked on the phone while
/// a category is denied (a device's "yes" presses nothing). The label was 削除, which the
/// tables of other languages read now: `languages.rs` presses those.
#[test]
fn trusted_unverified_under_a_deny_is_asked_on_the_phone() {
    let l = "წაშლა";
    let s = press_screen(l);
    let tap = tap_of(&s, l);
    let free = run(
        cfg(Some(TrustLevel::Trusted), &[]),
        "Tidy up",
        MemoryStore::new(),
        Phone::still(s.clone()),
        Script::model(&[&tap, DONE]),
    );
    assert!(free.confirms.is_empty(), "{:?}", free.confirms);
    assert_eq!(
        free.acts.iter().filter(|a| point_of(a).is_some()).count(),
        1
    );
    for (by, sent) in [(Answerer::Phone, 1), (Answerer::Remote, 0)] {
        let r = run(
            cfg(Some(TrustLevel::Trusted), &[RiskCategory::Delete]),
            "Tidy up",
            MemoryStore::new(),
            Phone::still(s.clone()),
            Script::model(&[&tap, DONE])
                .decisions(&[true])
                .answered_by(by),
        );
        assert_eq!(r.confirms.len(), 1, "{by:?}");
        assert!(jarvis_safety::NEVER_REMOTE_APPROVE.contains(&r.confirms[0].category));
        assert_eq!(r.confirms[0].category, RiskCategory::Unverified);
        assert_eq!(
            r.acts.iter().filter(|a| point_of(a).is_some()).count(),
            sent,
            "{by:?}"
        );
    }
}
