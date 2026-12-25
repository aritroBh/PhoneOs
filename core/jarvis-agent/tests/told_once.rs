//! What a run is told once instead of having it done or asked: that it is about to undo what it
//! did itself. Chosen again, the step goes the way every step goes, so nothing here keeps a task
//! from what it needs, and nothing counts as a failure.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, text, IPHONE_SIZE};
use jarvis_proto::{OutcomeStatus, Role, Screen, UiNode};

const DONE: &str = r#"{"action":"done","summary":"Finished"}"#;

fn page(app: &str, name: &str, children: Vec<UiNode>) -> Screen {
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![window]);
    jarvis_proto::fixtures::screen(app, name, root, false)
}

fn tap(label: &str, screen: &Screen) -> String {
    format!(
        "{{\"action\":\"tap\",\"element\":{}}}",
        index_of(screen, label)
    )
}

// ---- a switch the run has set ---------------------------------------------------------------------

/// A page of the settings with a switch, a stepper and a button.
fn settings(on: bool, count: u32) -> Screen {
    let value = |v: String| UiNode::new(Role::Switch, rect(312.0, 160.0, 51.0, 31.0)).with_value(v);
    let switch = value(u32::from(on).to_string()).with_label("Wi-Fi");
    let stepper = UiNode::new(
        Role::Other("Stepper".into()),
        rect(270.0, 220.0, 94.0, 32.0),
    )
    .with_label("Text Size")
    .with_value(count.to_string());
    let children = vec![
        text("Network", rect(120.0, 70.0, 200.0, 30.0)),
        switch.hittable(true),
        stepper.hittable(true),
        node(
            Role::Button,
            "Other Networks",
            rect(16.0, 300.0, 361.0, 44.0),
        ),
    ];
    page("com.apple.Preferences", "Settings", children)
}

/// The phone on [`settings`]: the switch turns, the stepper counts.
fn phone(on: bool) -> Phone {
    let (mut on, mut count) = (on, 0);
    Phone::new(settings(on, count), move |cmd, s: &Screen| {
        if taps(cmd, s, "Wi-Fi") {
            on = !on;
        } else if taps(cmd, s, "Text Size") {
            count += 1;
        } else {
            return Transition::Stay;
        }
        Transition::Go(settings(on, count))
    })
}

/// A run of `script` on `phone`; the owner says yes to everything.
fn play(task: &str, phone: Phone, script: &[&str]) -> Run {
    let script = Script::model(script).decisions(&[true; 9]);
    run(config(), task, MemoryStore::new(), phone, script)
}

/// Whether Wi-Fi is on at the end, and how often the owner was asked about it.
fn wifi(run: &Run) -> (bool, usize) {
    let on = run.screen == settings(true, 0);
    assert!(on || run.screen == settings(false, 0), "{:?}", run.screen);
    let about = |r: &&jarvis_proto::ConfirmRequest| r.summary.contains("Wi-Fi");
    (on, run.confirms.iter().filter(about).count())
}

/// SMA-5. Seen: Wi-Fi off, on, off, on, with a question to the owner each time. The first try to
/// undo it is answered with what the run did; nothing is asked and nothing failed.
#[test]
fn a_switch_the_run_has_set_is_not_set_back_at_once() {
    let flip = tap("Wi-Fi", &settings(true, 0));
    let run = play("Turn off Wi-Fi", phone(true), &[&flip, &flip, DONE]);
    assert_eq!(wifi(&run), (false, 1));
    let told = "-> not done: you turned \"Wi-Fi\" off in step 1. If that is what the task wants, use done.";
    assert!(run.last_user().contains(told), "{}", run.last_user());
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert_eq!(run.outcome.summary, "Finished");
}

/// Chosen again it goes through, with the question as always; and the next time as well.
#[test]
fn a_switch_is_set_back_when_that_is_chosen_again() {
    let flip = tap("Wi-Fi", &settings(true, 0));
    let script = [flip.as_str(); 4];
    let run = play(
        "Turn off Wi-Fi",
        phone(false),
        &[&script[..], &[DONE]].concat(),
    );
    assert_eq!(wifi(&run), (true, 3));
}

/// A task that wants it both ways is not told anything.
#[test]
fn a_task_may_ask_for_both_ways() {
    let flip = tap("Wi-Fi", &settings(true, 0));
    for task in [
        "Turn Wi-Fi off and on again",
        "Restart the Wi-Fi",
        "Schalte das WLAN aus und wieder ein",
        "Éteins le Wi-Fi puis rallume-le",
        "Apaga el wifi y vuelve a encenderlo",
        "Выключи и снова включи Wi-Fi",
        "Wi-Fiをオフにしてもう一度オンにして",
        "关闭Wi-Fi再打开",
    ] {
        let run = play(task, phone(true), &[&flip, &flip, DONE]);
        assert_eq!(wifi(&run), (true, 2), "{task}");
    }
    // Nor one whose owner says it later.
    let ask = r#"{"action":"ask_user","question":"Is it better now?"}"#;
    let script = Script::model(&[&flip, ask, &flip, DONE])
        .decisions(&[true; 9])
        .answers(&["No, turn it back on"]);
    let run = run(
        config(),
        "Turn off Wi-Fi",
        MemoryStore::new(),
        phone(true),
        script,
    );
    assert_eq!(wifi(&run), (true, 2));
}

/// A stepper is there to be pressed again, also from 0 to 1 to 2.
#[test]
fn a_stepper_is_no_switch() {
    let more = tap("Text Size", &settings(true, 0));
    let run = play(
        "Make the text larger",
        phone(true),
        &[&more, &more, &more, DONE],
    );
    assert_eq!(run.screen, settings(true, 3));
    assert!(!run.last_user().contains("not done"), "{}", run.last_user());
}

/// What someone else has turned since is not the run's own work.
#[test]
fn a_switch_that_changed_since_is_free() {
    let mut on = true;
    let phone = Phone::new(settings(true, 0), move |cmd, s: &Screen| {
        // The owner turns it on again while Jarvis waits.
        let waits = matches!(cmd, jarvis_proto::RunnerCommand::Wait { ms: 3000 });
        if !waits && !taps(cmd, s, "Wi-Fi") {
            return Transition::Stay;
        }
        on = !on;
        Transition::Go(settings(on, 0))
    });
    let flip = tap("Wi-Fi", &settings(true, 0));
    let wait = r#"{"action":"wait","ms":3000}"#;
    let run = play("Turn off Wi-Fi", phone, &[&flip, wait, &flip, DONE]);
    assert_eq!(wifi(&run), (false, 2));
}
