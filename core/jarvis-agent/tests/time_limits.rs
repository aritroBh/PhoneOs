//! What ends a task that takes long: the words that come after the time is up (TIME-4), and a
//! notification that nobody swipes away (TIME-7; findings of the review of 2026-12-24,
//! `docs/reviews/2026-12-24/time-limits.md`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::*;
use jarvis_agent::{Session, BANNER_IN_THE_WAY};
use jarvis_memory::MemoryStore;
use jarvis_proto::{
    Answerer, Effect, Event, ModelOutput, Observation, Outcome, OutcomeStatus, RunnerCommand,
    RunnerFailure, RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent,
};

const LIMIT_MS: u64 = 60_000;

/// A task that has looked at the screen and asked the model; it has a minute in all.
struct Late {
    session: Session,
}

impl Late {
    fn new(task: &str) -> Self {
        let mut c: SessionConfig = config();
        c.policy.max_duration_ms = LIMIT_MS;
        let mut session = Session::new(c, TaskSpec::new("t", task), MemoryStore::new());
        session.step(TimedEvent::new(0, Event::Start));
        let look = Event::Observed(Observation {
            screen: wifi_screen(true),
            screenshot: None,
            device_locked: false,
        });
        let asked = session.step(TimedEvent::new(1_000, look));
        assert!(matches!(asked, Effect::Infer(_)), "{asked:?}");
        Self { session }
    }

    fn reply(&mut self, at_ms: u64, text: &str) -> Effect {
        let reply = Event::ModelOutput(ModelOutput { text: text.into() });
        self.session.step(TimedEvent::new(at_ms, reply))
    }
}

fn ended(effect: Effect) -> Outcome {
    match effect {
        Effect::Finished(outcome) => outcome,
        other => panic!("goes on after its time: {other:?}"),
    }
}

#[test]
fn the_words_that_the_task_is_over_count_after_the_limit_too() {
    let done = r#"{"action":"done","summary":"The form is filled in to its last page."}"#;
    let o = ended(Late::new("Fill in the form").reply(LIMIT_MS + 41_000, done));
    assert_eq!(o.status, OutcomeStatus::Success);
    assert_eq!(o.summary, "The form is filled in to its last page.");

    let fail = r#"{"action":"fail","reason":"The form needs a passport number."}"#;
    let o = ended(Late::new("Fill in the form").reply(LIMIT_MS + 41_000, fail));
    assert_eq!(o.status, OutcomeStatus::Failed);
    assert_eq!(o.summary, "The form needs a passport number.");
}

#[test]
fn nothing_else_the_model_says_after_the_limit_is_acted_on_or_asked_about_again() {
    let tap = tap("Wi-Fi", &wifi_screen(true));
    for reply in [
        tap.as_str(),
        r#"{"action":"wait","ms":1000}"#,
        r#"{"action":"look"}"#,
        r#"{"action":"ask_user","question":"Which network?"}"#,
        // Cut off, and no action at all: before the limit the model is asked again.
        r#"{"action":"done","summary":"The form is fil"#,
        "I think it is finished.",
        "",
    ] {
        let o = ended(Late::new("Fill in the form").reply(LIMIT_MS, reply));
        assert_eq!(o.status, OutcomeStatus::Failed, "{reply}");
        assert_eq!(o.summary, "Time budget used up.", "{reply}");
    }
    // The question once more is no answer; before the limit the model is told so and asked again.
    let echo = r#"{"action":"done","summary":"Is Wi-Fi on?"}"#;
    let o = ended(Late::new("Is Wi-Fi on?").reply(LIMIT_MS, echo));
    assert_eq!(o.summary, "Time budget used up.");
    // One millisecond earlier it is an ordinary reply.
    let goes_on = Late::new("Fill in the form").reply(LIMIT_MS - 1, &tap);
    assert!(!matches!(goes_on, Effect::Finished(_)), "{goes_on:?}");
}

/// The doubts about a `done` are the same as before the limit.
#[test]
fn done_after_the_limit_is_no_success_when_the_last_step_failed() {
    let mut late = Late::new("Turn off Wi-Fi");
    let mut at = 2_000;
    let mut effect = late.reply(at, &tap("Wi-Fi", &wifi_screen(true)));
    // The tap does nothing, however often the phone is looked at.
    loop {
        at += 500;
        let event = match effect {
            Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
            Effect::Observe { .. } => Event::Observed(Observation {
                screen: wifi_screen(true),
                screenshot: None,
                device_locked: false,
            }),
            Effect::Confirm(_) => Event::UserDecision {
                approved: true,
                by: Answerer::Phone,
            },
            Effect::Infer(_) => break,
            other => panic!("{other:?}"),
        };
        effect = late.session.step(TimedEvent::new(at, event));
    }
    let o = ended(late.reply(
        LIMIT_MS + 1,
        r#"{"action":"done","summary":"Wi-Fi is off"}"#,
    ));
    assert_eq!(o.status, OutcomeStatus::Failed);
    assert!(o.summary.starts_with("Not confirmed: "), "{}", o.summary);
}

// ---- TIME-7: a notification that stays ------------------------------------------------------

fn tap(label: &str, screen: &Screen) -> String {
    format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(screen, label)
    )
}

fn refused() -> RunnerResult {
    RunnerResult {
        ok: false,
        error: Some("not carried out: a notification banner was up".into()),
        failure: Some(RunnerFailure::BannerStays),
    }
}

/// A phone that refuses `refusals` gestures because of a notification, then works.
fn covered(refusals: u32) -> (Phone, Rc<Cell<u32>>) {
    let met = Rc::new(Cell::new(0));
    let count = met.clone();
    let phone = Phone::new(wifi_screen(true), move |cmd, s: &Screen| {
        if count.get() < refusals && !matches!(cmd, RunnerCommand::Wait { .. }) {
            count.set(count.get() + 1);
            return Transition::Reply(None, refused());
        }
        if taps(cmd, s, "Wi-Fi") {
            return Transition::Go(wifi_screen(false));
        }
        Transition::Stay
    });
    (phone, met)
}

fn all_yes() -> Vec<bool> {
    vec![true; 40]
}

#[test]
fn a_notification_nobody_swipes_away_ends_the_task_soon_and_is_named_to_both() {
    let screen = wifi_screen(true);
    let same = vec![tap("Wi-Fi", &screen); 20];
    let swipe = r#"{"action":"swipe","direction":"up"}"#.to_owned();
    let in_turn: Vec<String> = (0..20)
        .map(|n| {
            if n % 2 == 0 {
                same[0].clone()
            } else {
                swipe.clone()
            }
        })
        .collect();
    for replies in [same, in_turn] {
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        let (phone, met) = covered(u32::MAX);
        let r = run(
            config(),
            "Turn off Wi-Fi",
            MemoryStore::new(),
            phone,
            Script::model(&replies).decisions(&all_yes()),
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Failed);
        assert_eq!(r.outcome.summary, BANNER_IN_THE_WAY);
        // One refused gesture is one failed step, not one in three.
        assert_eq!(met.get(), config().policy.max_consecutive_failures);
        for request in &r.requests[1..] {
            assert!(
                request.user.contains("a notification is in the way"),
                "the model is not told: {}",
                request.user
            );
            assert!(!request.user.contains("another app"), "{}", request.user);
        }
    }
}

#[test]
fn once_the_owner_has_swiped_it_away_the_task_goes_on() {
    let screen = wifi_screen(true);
    let (phone, met) = covered(2);
    let tap = tap("Wi-Fi", &screen);
    let wait = r#"{"action":"wait","ms":2000}"#;
    let done = r#"{"action":"done","summary":"Wi-Fi is off"}"#;
    let r = run(
        config(),
        "Turn off Wi-Fi",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap, wait, &tap, wait, &tap, done]).decisions(&all_yes()),
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
    assert_eq!(met.get(), 2);
}

/// Failures after the notification was gone are failures of their own.
#[test]
fn a_task_that_fails_for_another_reason_does_not_blame_the_notification() {
    let screen = wifi_screen(true);
    let tap = tap("Wi-Fi", &screen);
    let met = Cell::new(0);
    let phone = Phone::new(screen, move |_, _: &Screen| {
        met.set(met.get() + 1);
        if met.get() == 1 {
            return Transition::Reply(None, refused());
        }
        Transition::Fail("the runner could not do it".into())
    });
    let swipe = r#"{"action":"swipe","direction":"up"}"#;
    let r = run(
        config(),
        "Turn off Wi-Fi",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap, swipe, &tap, swipe, &tap, swipe]).decisions(&all_yes()),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert_ne!(r.outcome.summary, BANNER_IN_THE_WAY);
}
