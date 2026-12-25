//! A request fits the model's window, prompt and reply together, and shows at least one
//! control of a screen that has any. What does not fit is not sent: the task ends and says
//! why. (Found while fuzzing small windows: a long skill left no line for the screen in the
//! window of the models on the phone, and with a profile of 20 fields the prompt was 578
//! tokens longer than the window. Words of the owner that are too long are refused before
//! the first look: tests/owner_words.rs.)

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::Session;
use jarvis_memory::{MemoryStore, ProfileField};
use jarvis_observe::estimate_tokens;
use jarvis_proto::fixtures::{node, rect, screen};
use jarvis_proto::{
    AppInfo, Effect, Event, ModelOutput, ModelRequest, Observation, Outcome, OutcomeStatus, Role,
    Screen, SessionConfig, SkillContext, TaskSpec, TimedEvent,
};

const SHOP: &str = "com.example.shop";

/// `n` characters of a script that takes about a token for each of them.
fn japanese(n: usize) -> String {
    "この文章を短く書き直してください。"
        .chars()
        .cycle()
        .take(n)
        .collect()
}

fn page() -> Screen {
    let rows = (0..40)
        .map(|i| {
            node(
                Role::Button,
                &format!("Row number {i}"),
                rect(0.0, 100.0 + f64::from(i) * 18.0, 393.0, 18.0),
            )
        })
        .collect();
    let window = node(Role::Window, "", rect(0.0, 0.0, 393.0, 852.0)).with_children(rows);
    let root =
        node(Role::Application, "", rect(0.0, 0.0, 393.0, 852.0)).with_children(vec![window]);
    screen(SHOP, "Shop", root, false)
}

/// A session with a skill of `guidance` characters, `value` characters in each of its eight
/// values, and a profile of `fields` fields.
fn session(window: u32, guidance: usize, value: usize, fields: usize) -> Session {
    let mut config = SessionConfig {
        known_apps: vec![AppInfo::new(SHOP, "Shop")],
        ..SessionConfig::default()
    };
    config.model.context_tokens = window;
    config.skill = (guidance > 0).then(|| SkillContext {
        id: "k".to_owned(),
        name: "Rewrite".to_owned(),
        instructions: japanese(guidance),
        args: (0..8)
            .map(|k| (format!("value_{k}"), japanese(value)))
            .collect(),
        ..SkillContext::default()
    });
    let mut memory = MemoryStore::new();
    memory.approve_app(SHOP);
    for k in 0..fields {
        let field = ProfileField {
            value: "x".to_owned(),
            sensitive: false,
        };
        memory
            .profile
            .fields
            .insert(format!("{k} {}", japanese(36)), field);
    }
    Session::new(config, TaskSpec::new("t", "Tap row 3"), memory)
}

/// The first request, or how the task ended instead.
fn first(s: &mut Session) -> Result<ModelRequest, Outcome> {
    let mut event = Event::Start;
    for i in 0..10u64 {
        event = match s.step(TimedEvent::new(i * 100, event)) {
            Effect::Observe { .. } => Event::Observed(Observation::new(page())),
            Effect::Infer(r) => return Ok(r),
            Effect::Finished(o) => return Err(o),
            other => panic!("{other:?}"),
        };
    }
    panic!("no request and no end")
}

fn needs(r: &ModelRequest) -> u32 {
    estimate_tokens(&r.system) + estimate_tokens(&r.user) + r.max_tokens
}

fn elements(r: &ModelRequest) -> usize {
    r.user.lines().filter(|l| l.starts_with('[')).count()
}

#[test]
fn a_profile_that_leaves_no_room_ends_the_task_and_says_so() {
    // The window the app plans with for the models on the phone.
    let ended = first(&mut session(4_096, 1_000, 60, 100)).unwrap_err();
    assert_eq!(ended.status, OutcomeStatus::Failed);
    assert!(
        ended.summary.contains("does not fit")
            && ended.summary.contains("4096")
            && ended.summary.contains("profile"),
        "{}",
        ended.summary
    );
    // The same skill with a few fields runs, and so does a model with a larger window.
    for (window, fields) in [(4_096, 3), (16_384, 100)] {
        let request = first(&mut session(window, 1_000, 60, fields)).unwrap();
        assert!(elements(&request) >= 5, "{}", request.user);
    }
}

#[test]
fn a_window_too_small_for_any_task_says_so() {
    let ended = first(&mut session(512, 0, 0, 0)).unwrap_err();
    assert_eq!(ended.status, OutcomeStatus::Failed);
    assert!(ended.summary.contains("model"), "{}", ended.summary);
}

#[test]
fn whatever_is_sent_fits_and_shows_the_screen() {
    let mut sent = 0;
    for window in [512, 1_024, 1_536, 2_048, 3_072, 4_096, 6_144, 8_192] {
        for guidance in [0, 1, 300, 1_000, 2_000] {
            for (value, fields) in [(0, 0), (60, 5), (500, 0), (0, 40)] {
                let Ok(r) = first(&mut session(window, guidance, value, fields)) else {
                    continue;
                };
                sent += 1;
                assert!(
                    needs(&r) <= window && elements(&r) > 0,
                    "window {window}, guidance {guidance}, values {value}, fields {fields}: \
                     {} tokens, {} elements",
                    needs(&r),
                    elements(&r)
                );
            }
        }
    }
    // The rule is no excuse to send nothing: from 2,048 tokens on most of these are ordinary.
    // (75; more than 80 before the fixed part of the prompt grew by 177 tokens, which leaves a
    // window of 1,024 no room for a screen.)
    assert!(sent > 70, "{sent} of 160 were sent");
}

#[test]
fn the_longer_reply_after_a_cut_off_one_never_costs_the_screen() {
    let mut retried = 0;
    for guidance in (900..2_000).step_by(100) {
        let mut s = session(4_096, guidance, 60, 0);
        let Ok(before) = first(&mut s) else { continue };
        let cut = Event::ModelOutput(ModelOutput {
            text: r#"{"action":"type","element":3,"text":"half a sen"#.to_owned(),
        });
        let Effect::Infer(again) = s.step(TimedEvent::new(5_000, cut)) else {
            panic!("asked again")
        };
        retried += 1;
        assert!(again.max_tokens >= before.max_tokens);
        assert!(
            needs(&again) <= 4_096 && elements(&again) > 0,
            "guidance {guidance}: {} tokens, {} elements",
            needs(&again),
            elements(&again)
        );
    }
    assert!(retried > 3, "{retried}");
}
