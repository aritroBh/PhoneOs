//! A command the runner never answers (`RunnerFailure::Unanswered`: a deadline passed, the
//! connection broke). It may or may not have been carried out, so it is neither a step that
//! worked nor one that failed (review finding RUN-2).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::settings_screen;
use jarvis_proto::{OutcomeStatus, RunnerCommand, Screen};

const OPEN_WIFI: &str = r#"{"thought":"open Wi-Fi","action":"tap","element":4}"#;
const DONE: &str = r#"{"thought":"done","action":"done","summary":"Wi-Fi is off"}"#;

fn switch_tap() -> String {
    let index = jarvis_observe::compact(&wifi_screen(true))
        .elements
        .iter()
        .find(|e| e.role == jarvis_proto::Role::Switch)
        .unwrap()
        .index;
    format!(r#"{{"thought":"turn it off","action":"tap","element":{index}}}"#)
}

/// Settings → Wi-Fi → switch off; the commands with these numbers (from 0) get no answer, and
/// `happens` says whether they were carried out all the same.
fn phone(silent: &'static [usize], happens: bool) -> Phone {
    let mut n = 0usize;
    Phone::new(settings_screen(), move |cmd, s: &Screen| {
        let next = if taps(cmd, s, "Wi-Fi, HomeNet") {
            Some(wifi_screen(true))
        } else if taps(cmd, s, "Wi-Fi") {
            let on = jarvis_observe::compact(s)
                .elements
                .iter()
                .any(|e| e.label == "Wi-Fi" && e.value.as_deref() == Some("1"));
            Some(wifi_screen(!on))
        } else {
            None
        };
        // The settle waits are not the commands meant here.
        let counted = !matches!(cmd, RunnerCommand::Wait { .. });
        let silent = counted && silent.contains(&n);
        n += usize::from(counted);
        match (silent, next) {
            (true, next) => Transition::Unanswered(next.filter(|_| happens)),
            (false, Some(next)) => Transition::Go(next),
            (false, None) => Transition::Stay,
        }
    })
}

fn turn_off(silent: &'static [usize], happens: bool, replies: &[&str], memory: MemoryStore) -> Run {
    run(
        config(),
        "Turn off Wi-Fi",
        memory,
        phone(silent, happens),
        Script::model(replies).decisions(&[true; 6]),
    )
}

#[test]
fn a_command_that_happened_without_an_answer_is_neither_a_failure_nor_learned() {
    let tap = switch_tap();
    // The first tap opened Wi-Fi, but no answer came.
    let run = turn_off(&[0], true, &[OPEN_WIFI, &tap, DONE], MemoryStore::new());
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert_eq!(run.outcome.summary, "Wi-Fi is off");
    let told = &run.requests[1].user;
    // Before: "it may or may not have happened, check the screen". The session has looked
    // since, and says what the look showed.
    assert!(
        told.contains("no answer from the phone's runner, but the screen shows a change (now in"),
        "{told}"
    );
    assert!(!told.contains("failed"), "{told}");
    // The recording would lack the tap that opened Wi-Fi: the next "Turn off Wi-Fi" would
    // press whatever the switch's place holds, or nothing, and call it done.
    assert_eq!(run.memory.flows.len(), 0, "a routine was learned");

    // The same task with every answer is learned, as before.
    let whole = turn_off(&[], true, &[OPEN_WIFI, &tap, DONE], MemoryStore::new());
    assert_eq!(whole.memory.flows.len(), 1);
}

#[test]
fn done_after_an_unanswered_command_goes_by_what_the_screen_shows() {
    let tap = switch_tap();
    // The last tap turned the switch off: the screen shows it.
    let run = turn_off(&[1], true, &[OPEN_WIFI, &tap, DONE], MemoryStore::new());
    assert_eq!(
        run.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run.outcome.summary
    );
    assert_eq!(run.outcome.summary, "Wi-Fi is off");

    // It never reached the phone and the model says done all the same.
    let run = turn_off(&[1], false, &[OPEN_WIFI, &tap, DONE], MemoryStore::new());
    assert_eq!(run.outcome.status, OutcomeStatus::Failed);
    let said = &run.outcome.summary;
    assert!(
        said.starts_with("Not confirmed: the phone did not answer the last step"),
        "{said}"
    );
    assert!(
        said.contains("nothing since shows that it worked"),
        "{said}"
    );

    // It is tried again and works: nothing is left to confirm.
    let run = turn_off(
        &[1],
        false,
        &[OPEN_WIFI, &tap, &tap, DONE],
        MemoryStore::new(),
    );
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert_eq!(run.acts.len(), 3);
}

#[test]
fn a_runner_that_answers_looks_and_no_command_ends_the_task() {
    // The screen moves back and forth, so neither the stuck rule nor the steps end it.
    let mut on = false;
    let phone = Phone::new(wifi_screen(true), move |cmd, _| {
        if matches!(cmd, RunnerCommand::Wait { .. }) {
            return Transition::Stay;
        }
        on = !on;
        Transition::Unanswered(Some(wifi_screen(!on)))
    });
    let tap = switch_tap();
    let run = run(
        config(),
        "Turn off Wi-Fi",
        MemoryStore::new(),
        phone,
        Script::model(&[tap.as_str(); 20]).decisions(&[true; 20]),
    );
    assert_eq!(run.outcome.status, OutcomeStatus::Failed);
    let limit = config().policy.max_consecutive_failures as usize;
    assert_eq!(run.acts.len(), limit, "{}", run.outcome.summary);
}

#[test]
fn a_learned_routine_stops_at_an_unanswered_step_and_the_model_goes_on() {
    let tap = switch_tap();
    let memory = turn_off(&[], true, &[OPEN_WIFI, &tap, DONE], MemoryStore::new()).memory;
    let learned = serde_json::to_string(&memory.flows).unwrap();
    // The routine's first tap happened, without an answer: the model takes over on the
    // Wi-Fi page and is told why.
    let run = turn_off(&[0], true, &[&tap, DONE], memory);
    assert_eq!(
        run.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run.outcome.summary
    );
    assert_eq!(run.infers(), 2);
    assert!(
        run.requests[0]
            .user
            .contains("the phone did not answer during a saved step"),
        "{}",
        run.requests[0].user
    );
    // The routine is still the whole one (not replaced by one that lacks its first step).
    let steps = |json: &str| json.matches("\"action\"").count();
    let kept = serde_json::to_string(&run.memory.flows).unwrap();
    assert_eq!(steps(&kept), steps(&learned), "{kept}");
}

/// Typing with Return: the text went out and no answer came. `arrived`: what the field holds.
/// Returns the run and how many commands followed the typing.
fn unanswered_typing(arrived: Option<&'static str>) -> (Run, usize) {
    let phone = Phone::new(search_screen(true, None), move |cmd, _| match cmd {
        RunnerCommand::TypeText { .. } => {
            Transition::Unanswered(Some(search_screen(true, arrived)))
        }
        _ => Transition::Stay,
    });
    let field = jarvis_observe::compact(&search_screen(true, None))
        .elements
        .iter()
        .find(|e| e.role.is_text_input())
        .unwrap()
        .index;
    let typed = format!(
        r#"{{"thought":"search","action":"type","element":{field},"text":"bluetooth","submit":true}}"#
    );
    let run = run(
        config(),
        "Search Bluetooth",
        MemoryStore::new(),
        phone,
        Script::model(&[
            typed.as_str(),
            r#"{"thought":"stop","action":"fail","reason":"stopped"}"#,
        ])
        .decisions(&[true; 4]),
    );
    let after = run
        .acts
        .iter()
        .skip_while(|c| !matches!(c, RunnerCommand::TypeText { .. }))
        .skip(1)
        .filter(|c| !matches!(c, RunnerCommand::Wait { .. }))
        .count();
    (run, after)
}

/// Before: with the text in the field too, nothing followed and the model was told that it may
/// or may not have happened. The look reads the field, so the text is known to be there: what
/// is left of the step is a Return that goes through its own gate on that screen.
#[test]
fn the_rest_of_an_action_is_sent_after_an_unanswered_command_only_when_the_look_shows_it() {
    let (run, after) = unanswered_typing(Some("bluetooth"));
    assert_eq!(after, 1, "{:?}", run.acts);
    assert!(
        matches!(run.acts.last(), Some(RunnerCommand::PressKey { .. })),
        "{:?}",
        run.acts
    );
    for arrived in [None, Some("blue")] {
        let (run, after) = unanswered_typing(arrived);
        assert_eq!(after, 0, "{arrived:?}: {:?}", run.acts);
        assert!(
            run.requests[1]
                .user
                .contains("may or may not have happened"),
            "{arrived:?}: {}",
            run.requests[1].user
        );
    }
}
