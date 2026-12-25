//! The outcome of a task is what happened on the phone: what becomes of a command that was
//! never answered, and what a `done` needs to count as a success (`src/evidence.rs`;
//! findings RUN-2, RUN-3 and RUN-8 of the review of 2026-12-24).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Effect, Event, ModelOutput, Observation, OutcomeStatus, RiskCategory, Role, RunnerCommand,
    RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, ToolResult, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"All done"}"#;
const WAIT: &str = r#"{"action":"wait","ms":1000}"#;
const HOME: &str = r#"{"action":"press_home"}"#;
/// What the driver reports when the runner gave up waiting for its own command.
const LATE: &str = "act timed out after 16.0 seconds";
/// The line a question carries about a step that may already have happened.
const MAY_HAVE_HAPPENED: &str =
    "This may already have happened: the phone did not answer the first try";

fn page(app: &str, name: &str, children: Vec<UiNode>) -> Screen {
    screen(
        app,
        name,
        UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
            .with_label(name)
            .with_children(vec![
                UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
            ]),
        false,
    )
}

fn button(label: &str, y: f64) -> UiNode {
    node(Role::Button, label, rect(16.0, y, 300.0, 44.0))
}

fn tap(label: &str, screen: &Screen) -> String {
    format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(screen, label)
    )
}

fn late(after: Option<Screen>) -> Transition {
    Transition::Reply(after, RunnerResult::unanswered(LATE))
}

fn count_taps(run: &Run, screen: &Screen, label: &str) -> usize {
    run.acts.iter().filter(|c| taps(c, screen, label)).count()
}

/// A time clock: "Clock in" turns into the line "Working since 9:00".
fn clock(working: bool) -> Screen {
    let state = if working {
        text("Working since 9:00", rect(16.0, 300.0, 300.0, 44.0))
    } else {
        button("Clock in", 300.0)
    };
    page(
        "com.example.time",
        "Time",
        vec![
            text("Work", rect(16.0, 120.0, 200.0, 30.0)),
            button("Overview", 200.0),
            state,
        ],
    )
}

fn overview() -> Screen {
    page(
        "com.example.time",
        "Time",
        vec![
            text("Overview", rect(16.0, 120.0, 200.0, 30.0)),
            button("Work", 300.0),
        ],
    )
}

/// The time clock; its "Clock in" takes effect, but the answer comes too late.
fn late_clock() -> Phone {
    Phone::new(clock(false), |cmd, s: &Screen| {
        if taps(cmd, s, "Clock in") {
            return late(Some(clock(true)));
        }
        if taps(cmd, s, "Overview") {
            return Transition::Go(overview());
        }
        Transition::Stay
    })
}

// ---- RUN-2: carried out, answered too late --------------------------------------------------

#[test]
fn a_step_answered_too_late_is_no_failure_and_teaches_no_routine() {
    let r = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        late_clock(),
        Script::model(&[
            &tap("Clock in", &clock(false)),
            &tap("Overview", &clock(true)),
            DONE,
        ]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    let told = &r.requests[1].user;
    assert!(
        told.contains("seems done: no answer from the phone's runner"),
        "{told}"
    );
    assert!(!told.contains("failed"), "{told}");
    // A routine learned from this run would leave "Clock in" out.
    assert!(r.memory.flows.is_empty());
}

#[test]
fn done_after_a_late_answer_is_a_success_when_the_screen_shows_the_change() {
    let r = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        late_clock(),
        Script::model(&[&tap("Clock in", &clock(false)), DONE]),
    );
    assert_eq!(
        (r.outcome.status, r.outcome.summary.as_str()),
        (OutcomeStatus::Success, "All done")
    );
}

#[test]
fn done_while_nobody_knows_what_became_of_the_last_step_is_not_confirmed() {
    let phone = Phone::new(clock(false), |cmd, s: &Screen| {
        if taps(cmd, s, "Clock in") {
            return late(None);
        }
        Transition::Stay
    });
    let r = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap("Clock in", &clock(false)), DONE]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(
        r.outcome
            .summary
            .contains("the phone did not answer the last step"),
        "{}",
        r.outcome.summary
    );
    assert!(
        r.last_user()
            .contains("no answer from the phone's runner, and the screen shows no change"),
        "{}",
        r.last_user()
    );
    // One more look after a settle wait before saying so; the tap itself went out once.
    assert_eq!(r.settle_waits.len(), 1);
    assert_eq!(count_taps(&r, &clock(false), "Clock in"), 1);
}

#[test]
fn an_effect_that_shows_later_settles_it() {
    // Unanswered and without a visible effect at first; it shows while the model waits.
    let phone = Phone::new(clock(false), |cmd, s: &Screen| {
        if taps(cmd, s, "Clock in") {
            return late(None);
        }
        match cmd {
            RunnerCommand::Wait { ms: 1_000 } => Transition::Go(clock(true)),
            _ => Transition::Stay,
        }
    });
    let r = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap("Clock in", &clock(false)), WAIT, DONE]),
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
    assert!(r.memory.flows.is_empty());
}

#[test]
fn a_wait_that_is_not_answered_leaves_nothing_open() {
    let phone = Phone::new(clock(true), |cmd, _| match cmd {
        RunnerCommand::Wait { .. } => late(None),
        _ => Transition::Stay,
    });
    let r = run(
        config(),
        "Am I clocked in?",
        MemoryStore::new(),
        phone,
        Script::model(&[WAIT, DONE]),
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
}

#[test]
fn unanswered_steps_without_a_change_count_as_failures_in_a_row() {
    let labels = ["One", "Two", "Three", "Four", "Five", "Six"];
    let menu = page(
        "com.example.menu",
        "Menu",
        labels
            .iter()
            .enumerate()
            .map(|(i, l)| button(l, 120.0 + 60.0 * i as f64))
            .collect(),
    );
    let script: Vec<String> = labels.iter().map(|l| tap(l, &menu)).collect();
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    let phone = Phone::new(menu, |cmd, _| match cmd {
        RunnerCommand::Tap { .. } => late(None),
        _ => Transition::Stay,
    });
    let r = run(
        config(),
        "Open one of them",
        MemoryStore::new(),
        phone,
        Script::model(&refs),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(
        r.outcome
            .summary
            .contains("Gave up after 4 failed actions in a row"),
        "{}",
        r.outcome.summary
    );
}

#[test]
fn a_routine_whose_step_is_not_answered_hands_over_to_the_model() {
    let quick = |late_answer: bool| {
        Phone::new(clock(false), move |cmd, s: &Screen| {
            if taps(cmd, s, "Clock in") {
                return if late_answer {
                    late(Some(clock(true)))
                } else {
                    Transition::Go(clock(true))
                };
            }
            if taps(cmd, s, "Overview") {
                return Transition::Go(overview());
            }
            Transition::Stay
        })
    };
    let learned = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        quick(false),
        Script::model(&[
            &tap("Clock in", &clock(false)),
            &tap("Overview", &clock(true)),
            DONE,
        ]),
    );
    assert_eq!(learned.memory.flows.len(), 1);
    let r = run(
        config(),
        "Clock me in",
        learned.memory,
        quick(true),
        Script::model(&[DONE]),
    );
    assert_eq!(count_taps(&r, &clock(false), "Clock in"), 1);
    assert_eq!(r.infers(), 1, "the model looks at the screen and decides");
    assert!(
        r.last_user()
            .contains("A saved routine for this task stopped"),
        "{}",
        r.last_user()
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
}

// ---- An unknown step is not repeated blindly ------------------------------------------------

/// A message being written: the text field, Send, and the bubble once it was sent.
fn chat(draft: &str, sent: usize) -> Screen {
    let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 280.0, 40.0))
        .with_label("Message")
        .focused(true)
        .hittable(true);
    if !draft.is_empty() {
        field = field.with_value(draft);
    }
    let mut kids = vec![text("Mom", rect(16.0, 70.0, 200.0, 30.0))];
    for i in 0..sent {
        kids.push(node(
            Role::Cell,
            "On my way",
            rect(16.0, 120.0 + 50.0 * i as f64, 300.0, 40.0),
        ));
    }
    kids.push(field);
    kids.push(node(Role::Button, "Send", rect(310.0, 460.0, 60.0, 40.0)));
    let mut s = page("com.apple.MobileSMS", "Messages", kids);
    s.keyboard_visible = true;
    s
}

#[test]
fn a_send_of_unknown_result_is_asked_again_with_the_reason() {
    let send = tap("Send", &chat("On my way", 0));
    let tries = Rc::new(Cell::new(0));
    let t = tries.clone();
    let phone = Phone::new(chat("On my way", 0), move |cmd, s: &Screen| {
        if taps(cmd, s, "Send") {
            t.set(t.get() + 1);
            return if t.get() == 1 {
                late(None)
            } else {
                Transition::Go(chat("", 1))
            };
        }
        Transition::Stay
    });
    let r = run(
        config(),
        "Tell Mom: On my way",
        MemoryStore::new(),
        phone,
        Script::model(&[&send, &send, DONE]).decisions(&[true, true]),
    );
    assert_eq!(r.confirms.len(), 2);
    assert_eq!(r.confirms[1].category, RiskCategory::SendMessage);
    assert!(!r.confirms[0].summary.contains(MAY_HAVE_HAPPENED));
    assert!(
        r.confirms[1].summary.contains(MAY_HAVE_HAPPENED),
        "{}",
        r.confirms[1].summary
    );
    // With the owner's yes it goes out, once, and is known again.
    assert_eq!(tries.get(), 2);
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
}

#[test]
fn an_owner_who_does_not_ask_about_sending_is_asked_about_sending_twice() {
    // The owner's policy sends without asking. The first try has no known result: only the
    // second is asked, and a no keeps it from going out.
    let mut c: SessionConfig = config();
    c.policy.confirm.retain(|x| *x != RiskCategory::SendMessage);
    let send = tap("Send", &chat("On my way", 0));
    let tries = Rc::new(Cell::new(0));
    let t = tries.clone();
    let phone = Phone::new(chat("On my way", 0), move |cmd, s: &Screen| {
        if taps(cmd, s, "Send") {
            t.set(t.get() + 1);
            return late(None);
        }
        Transition::Stay
    });
    let r = run(
        c,
        "Tell Mom: On my way",
        MemoryStore::new(),
        phone,
        Script::model(&[&send, &send, DONE]).decisions(&[false]),
    );
    assert_eq!(r.confirms.len(), 1, "{:?}", r.confirms);
    assert_eq!(r.confirms[0].category, RiskCategory::SendMessage);
    assert!(r.confirms[0].summary.contains(MAY_HAVE_HAPPENED));
    assert_eq!(tries.get(), 1);
    // The "no" was to doing it twice, so it does not say that nothing was sent (before: Blocked,
    // "Not done: the owner declined"). Nobody knows about the first try, and that is what is told.
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(
        r.outcome
            .summary
            .starts_with("Not confirmed: the owner declined a second try"),
        "{}",
        r.outcome.summary
    );
}

#[test]
fn a_harmless_step_of_unknown_result_may_be_done_again_unasked() {
    let tries = Rc::new(Cell::new(0));
    let t = tries.clone();
    let phone = Phone::new(clock(false), move |cmd, s: &Screen| {
        if taps(cmd, s, "Clock in") {
            t.set(t.get() + 1);
            return if t.get() == 1 {
                late(None)
            } else {
                Transition::Go(clock(true))
            };
        }
        Transition::Stay
    });
    let again = tap("Clock in", &clock(false));
    let r = run(
        config(),
        "Clock me in",
        MemoryStore::new(),
        phone,
        Script::model(&[&again, &again, DONE]),
    );
    assert!(r.confirms.is_empty(), "{:?}", r.confirms);
    assert_eq!(tries.get(), 2);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
}

fn config_with_tool() -> SessionConfig {
    let mut c = config();
    c.tools = vec![serde_json::from_value(serde_json::json!({
        "name": "add_reminder",
        "description": "Adds a reminder",
        "params": [{"name": "text", "kind": "string", "description": "what", "required": true}],
        "tier": "native",
        "risk": "none",
        "self_contained": true
    }))
    .unwrap()];
    c
}

#[test]
fn a_tool_call_of_unknown_result_is_not_made_again_unasked() {
    let call = r#"{"action":"call_tool","name":"add_reminder","args":{"text":"milk"}}"#;
    let other = r#"{"action":"call_tool","name":"add_reminder","args":{"text":"eggs"}}"#;
    let run_with = |script: &[&str], decisions: &[bool]| {
        let first = Cell::new(true);
        run(
            config_with_tool(),
            "Remind me: milk, eggs",
            MemoryStore::new(),
            Phone::still(home_screen()),
            Script::model(script).decisions(decisions).tool(move |_| {
                if first.replace(false) {
                    ToolResult::unanswered("tool timed out after 30.0 seconds")
                } else {
                    ToolResult {
                        ok: true,
                        output: "added".into(),
                        ..ToolResult::default()
                    }
                }
            }),
        )
    };
    let r = run_with(&[call, call, DONE], &[false]);
    assert!(
        r.requests[1]
            .user
            .contains("interrupted: no answer from the tool; it may or may not have happened"),
        "{}",
        r.requests[1].user
    );
    assert_eq!(r.tool_calls.len(), 1, "the second call waits for the owner");
    assert_eq!(r.confirms.len(), 1);
    assert!(r.confirms[0].summary.contains(MAY_HAVE_HAPPENED));
    // Another call of the same tool is another thing.
    let r = run_with(&[call, other, DONE], &[]);
    assert_eq!(r.tool_calls.len(), 2);
    assert!(r.confirms.is_empty(), "{:?}", r.confirms);
    // `done` straight after it: nobody knows.
    let r = run_with(&[call, DONE], &[]);
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(r
        .outcome
        .summary
        .contains("no answer came to the last step"));
}

// ---- RUN-3: a success needs something that worked -------------------------------------------

#[test]
fn a_wait_does_not_take_back_a_decline_or_a_failure() {
    let buy = tap("Buy now", &product_screen());
    let open = r#"{"action":"open_app","app":"Shop"}"#;
    for between in [WAIT, open] {
        let r = run(
            config(),
            "Buy the headphones",
            MemoryStore::new(),
            Phone::still(product_screen()),
            Script::model(&[&buy, between, DONE]).decisions(&[false]),
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Blocked,
            "{between}: {}",
            r.outcome.summary
        );
        assert!(r.memory.flows.is_empty(), "{between}");
        let r = run(
            config(),
            "Open the headphones",
            MemoryStore::new(),
            Phone::still(product_screen()),
            Script::model(&[
                &tap("Wireless Headphones", &product_screen()),
                between,
                DONE,
            ]),
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Failed,
            "{between}: {}",
            r.outcome.summary
        );
        assert!(r.outcome.summary.contains("the last step failed"));
    }
}

#[test]
fn failures_with_waits_between_them_are_failures_in_a_row() {
    let labels = ["One", "Two", "Three", "Four", "Five", "Six"];
    let menu = page(
        "com.example.menu",
        "Menu",
        labels
            .iter()
            .enumerate()
            .map(|(i, l)| button(l, 120.0 + 60.0 * i as f64))
            .collect(),
    );
    let mut script = Vec::new();
    for l in labels {
        script.push(tap(l, &menu));
        script.push(WAIT.to_owned());
    }
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    let r = run(
        config(),
        "Open one of them",
        MemoryStore::new(),
        Phone::still(menu),
        Script::model(&refs),
    );
    assert!(
        r.outcome
            .summary
            .contains("Gave up after 4 failed actions in a row"),
        "{}",
        r.outcome.summary
    );
    assert_eq!(r.outcome.steps, 7, "four taps, three waits");
}

/// A relative of RUN-3: leaving the app after the owner's no does nothing for the task.
#[test]
fn going_somewhere_else_does_not_take_back_a_decline() {
    let buy = tap("Buy now", &product_screen());
    let settings = r#"{"action":"open_app","app":"Settings"}"#;
    for away in [HOME, settings] {
        let phone = Phone::new(product_screen(), |cmd, _| match cmd {
            RunnerCommand::PressKey { .. } => Transition::Go(home_screen()),
            RunnerCommand::LaunchApp { .. } => Transition::Go(wifi_screen(true)),
            _ => Transition::Stay,
        });
        let r = run(
            config(),
            "Buy the headphones",
            MemoryStore::new(),
            phone,
            Script::model(&[&buy, away, DONE]).decisions(&[false]),
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Blocked,
            "{away}: {}",
            r.outcome.summary
        );
    }
    // Something done instead does.
    let phone = Phone::new(product_screen(), |cmd, s: &Screen| {
        if taps(cmd, s, "Add to wishlist") {
            return Transition::Go(bought_screen());
        }
        Transition::Stay
    });
    let wish = tap("Add to wishlist", &product_screen());
    let r = run(
        config(),
        "Buy the headphones or save them",
        MemoryStore::new(),
        phone,
        Script::model(&[&buy, &wish, DONE]).decisions(&[false]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
}

/// A declined place is another matter than a declined deed: another place will do.
#[test]
fn a_declined_app_is_made_up_for_by_another_one_but_not_by_going_home() {
    let shop = r#"{"action":"open_app","app":"Shop"}"#;
    for (then, expected) in [
        (shop, OutcomeStatus::Success),
        (HOME, OutcomeStatus::Blocked),
    ] {
        let phone = Phone::new(wifi_screen(true), |cmd, _| match cmd {
            RunnerCommand::LaunchApp { .. } => Transition::Go(product_screen()),
            RunnerCommand::PressKey { .. } => Transition::Go(home_screen()),
            _ => Transition::Stay,
        });
        // "Let Jarvis act in Settings?" is declined; opening Shop (which could pass on what
        // Settings showed) is approved.
        let r = run(
            first_use_config(),
            "What do the headphones cost?",
            MemoryStore::new(),
            phone,
            Script::model(&[&tap("Wi-Fi", &wifi_screen(true)), then, DONE])
                .decisions(&[false, true]),
        );
        assert_eq!(r.confirms[0].category, RiskCategory::FirstUse);
        assert_eq!(r.outcome.status, expected, "{then}: {}", r.outcome.summary);
    }
}

/// RUN-25: a tool that declares no risk may only have looked something up.
#[test]
fn a_tool_that_may_only_read_does_not_take_back_a_decline() {
    let buy = tap("Buy now", &product_screen());
    let call = r#"{"action":"call_tool","name":"add_reminder","args":{"text":"milk"}}"#;
    for (risk, expected) in [
        (RiskCategory::None, OutcomeStatus::Blocked),
        (RiskCategory::Delete, OutcomeStatus::Success),
    ] {
        let mut c = config_with_tool();
        c.tools[0].risk = risk;
        let r = run(
            c,
            "Buy the headphones",
            MemoryStore::new(),
            Phone::still(product_screen()),
            Script::model(&[&buy, call, DONE]).decisions(&[false, true]),
        );
        assert_eq!(r.tool_calls.len(), 1);
        assert_eq!(
            r.outcome.status, expected,
            "{risk:?}: {}",
            r.outcome.summary
        );
    }
}

/// The owner does by hand what Jarvis may not (a password): the step Jarvis failed at is
/// history then, and it is not when the screen is still the same.
#[test]
fn what_the_owner_did_while_being_asked_settles_a_failed_step() {
    let sign_in = |inside: bool| {
        let body = if inside {
            text("Welcome back", rect(16.0, 200.0, 300.0, 30.0))
        } else {
            UiNode::new(Role::SecureTextField, rect(16.0, 200.0, 300.0, 44.0))
                .with_label("Password")
                .hittable(true)
        };
        page(
            "com.example.bank",
            "Bank",
            vec![body, button("Help", 600.0)],
        )
    };
    let script = [
        &tap("Help", &sign_in(false)),
        r#"{"action":"ask_user","question":"Please sign in, then tell me."}"#,
        DONE,
    ];
    for (signed_in, expected) in [
        (true, OutcomeStatus::Success),
        (false, OutcomeStatus::Failed),
    ] {
        let mut s = Session::new(
            config(),
            TaskSpec::new("t", "Open my bank account"),
            MemoryStore::new(),
        );
        let mut screen = sign_in(false);
        let mut model = script.iter();
        let mut event = Event::Start;
        let mut outcome = None;
        for t in 1..60u64 {
            event = match s.step(TimedEvent::new(t * 100, event)) {
                Effect::Observe { .. } => observed(&screen),
                Effect::Infer(_) => Event::ModelOutput(ModelOutput {
                    text: (*model.next().unwrap()).to_owned(),
                }),
                Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
                Effect::AskUser { .. } => {
                    screen = sign_in(signed_in);
                    Event::UserAnswer {
                        text: "done".into(),
                    }
                }
                Effect::Finished(o) => {
                    outcome = Some(o);
                    break;
                }
                e => panic!("{e:?}"),
            };
        }
        let o = outcome.unwrap();
        assert_eq!(o.status, expected, "{}", o.summary);
    }
}

// ---- RUN-22: the owner's time is not the task's ---------------------------------------------

fn observed(screen: &Screen) -> Event {
    Event::Observed(Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

#[test]
fn the_time_a_question_is_up_does_not_use_up_the_task() {
    // Ten minutes are the default; each of the two questions stays up for nine and a half.
    const NINE_AND_A_HALF_MINUTES: u64 = 570_000;
    let ask = r#"{"action":"ask_user","question":"Which colour?"}"#;
    let buy = tap("Buy now", &product_screen());
    let mut model = [ask, &buy, DONE].into_iter();
    let mut s = Session::new(
        config(),
        TaskSpec::new("t", "Buy the headphones"),
        MemoryStore::new(),
    );
    let mut screen = product_screen();
    let mut now = 1_000;
    let mut event = Event::Start;
    let mut bought = 0;
    let outcome = loop {
        now += 100;
        event = match s.step(TimedEvent::new(now, event)) {
            Effect::Observe { .. } => observed(&screen),
            Effect::Infer(_) => Event::ModelOutput(ModelOutput {
                text: model.next().unwrap().to_owned(),
            }),
            Effect::AskUser { .. } => {
                now += NINE_AND_A_HALF_MINUTES;
                Event::UserAnswer {
                    text: "black".into(),
                }
            }
            Effect::Confirm(_) => {
                now += NINE_AND_A_HALF_MINUTES;
                Event::phone_decision(true)
            }
            Effect::Act(_) => {
                bought += 1;
                screen = bought_screen();
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Finished(o) => break o,
            e => panic!("{e:?}"),
        };
    };
    assert_eq!(bought, 1);
    assert_eq!(
        outcome.status,
        OutcomeStatus::Success,
        "{}",
        outcome.summary
    );
    assert!(outcome.duration_ms < 10_000, "{}", outcome.duration_ms);
}

// ---- RUN-8: Return fails after the typing ---------------------------------------------------

/// A chat whose field takes what is typed; `returns` answers each Return.
fn typing_chat(
    draft: Rc<RefCell<String>>,
    sent: Rc<RefCell<Vec<String>>>,
    mut returns: impl FnMut() -> Option<RunnerResult> + 'static,
) -> Phone {
    Phone::new(chat("", 0), move |cmd, s: &Screen| {
        let send = |draft: &Rc<RefCell<String>>, sent: &Rc<RefCell<Vec<String>>>| {
            sent.borrow_mut().push(draft.take());
            chat("", sent.borrow().len())
        };
        match cmd {
            RunnerCommand::TypeText { text, .. } => {
                draft.borrow_mut().push_str(text);
                Transition::Go(chat(&draft.borrow(), sent.borrow().len()))
            }
            RunnerCommand::PressKey { .. } => match returns() {
                None => Transition::Go(send(&draft, &sent)),
                Some(refused) => Transition::Reply(None, refused),
            },
            c if taps(c, s, "Send") => Transition::Go(send(&draft, &sent)),
            _ => Transition::Stay,
        }
    })
}

const TYPE_AND_RETURN: &str =
    r#"{"action":"type","element":"FIELD","text":"On my way","submit":true}"#;

fn type_and_return() -> String {
    TYPE_AND_RETURN.replace("\"FIELD\"", &index_of(&chat("", 0), "Message").to_string())
}

#[test]
fn a_refused_return_says_that_the_text_is_in_the_field() {
    let refusal =
        "no software keyboard and no focused element in \"Messages\"; tap a text field first";
    let sent = Rc::new(RefCell::new(Vec::new()));
    let r = run(
        config(),
        "Tell Mom: On my way",
        MemoryStore::new(),
        typing_chat(Rc::default(), sent.clone(), move || {
            Some(RunnerResult::err(refusal))
        }),
        Script::model(&[
            &type_and_return(),
            &tap("Send", &chat("On my way", 0)),
            DONE,
        ])
        .decisions(&[true, true]),
    );
    let told = &r.requests[1].user;
    assert!(
        told.contains(
            "not done: the text is typed in the field, but Return was not pressed: no software keyboard"
        ),
        "{told}"
    );
    assert_eq!(*sent.borrow(), ["On my way"]);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
}

#[test]
fn a_return_that_was_not_answered_may_have_sent_and_the_send_button_says_so() {
    let sent = Rc::new(RefCell::new(Vec::new()));
    let r = run(
        config(),
        "Tell Mom: On my way",
        MemoryStore::new(),
        typing_chat(Rc::default(), sent.clone(), || {
            Some(RunnerResult::unanswered(LATE))
        }),
        Script::model(&[
            &type_and_return(),
            &tap("Send", &chat("On my way", 0)),
            DONE,
        ])
        .decisions(&[true, false]),
    );
    assert!(
        r.requests[1].user.contains(
            "the text is typed in the field, but no answer from the phone's runner when Return was pressed"
        ),
        "{}",
        r.requests[1].user
    );
    assert_eq!(r.confirms.len(), 2);
    assert!(
        r.confirms[1].summary.contains(MAY_HAVE_HAPPENED),
        "{}",
        r.confirms[1].summary
    );
    assert!(sent.borrow().is_empty());
}

#[test]
fn a_return_that_changes_nothing_did_not_send() {
    // Return is accepted and has no effect: the text stays in the field.
    let r = run(
        config(),
        "Tell Mom: On my way",
        MemoryStore::new(),
        typing_chat(Rc::default(), Rc::default(), || Some(RunnerResult::ok())),
        Script::model(&[&type_and_return(), DONE]).decisions(&[true]),
    );
    assert!(
        r.last_user()
            .contains("pressing Return changed nothing, so nothing was sent"),
        "{}",
        r.last_user()
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.outcome.summary
    );
}

/// Return in a search field need not change anything: the results are there while typing.
/// Nothing hangs on it, so the step is the typing (with the result it listed), and the model is
/// told about the Return.
#[test]
fn a_search_whose_return_changes_nothing_is_typed_and_says_so() {
    let phone = Phone::new(search_screen(false, None), |cmd, _| match cmd {
        RunnerCommand::TypeText { text, .. } => Transition::Go(search_screen(true, Some(text))),
        _ => Transition::Stay,
    });
    let typing = format!(
        r#"{{"action":"type","element":{},"text":"milk","submit":true}}"#,
        index_of(&search_screen(false, None), "Search")
    );
    let r = run(
        config(),
        "Search the shop for milk",
        MemoryStore::new(),
        phone,
        Script::model(&[&typing, DONE]),
    );
    assert!(
        r.last_user()
            .contains(r#"field now "milk"; new Cell "Results for milk"; pressing Return changed nothing on the screen"#),
        "{}",
        r.last_user()
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
}

// ---- What a step may change without another element on the screen (OBS-15, OBS-16) -----------

/// Terms of 5,000 points on a screen of 700, "Agree" below them. `offset`: how far they are
/// scrolled; `bar`: iOS's scroll indicator is in the tree.
fn terms(offset: f64, bar: bool, agreed: bool) -> Screen {
    let view = rect(0.0, 100.0, 393.0, 700.0);
    let mut kids = vec![
        text(
            "Terms and conditions, all of them",
            rect(16.0, 110.0 - offset, 361.0, 5_000.0),
        ),
        button(if agreed { "Agreed" } else { "Agree" }, 5_130.0 - offset),
    ];
    if bar {
        let percent = (offset / 4_400.0 * 100.0).round();
        kids.push(
            UiNode::new(Role::Other("Other".into()), rect(387.0, 100.0, 3.0, 700.0))
                .with_label("Vertical scroll bar, 7 pages")
                .with_value(format!("{percent}%")),
        );
    }
    page(
        "com.example.shop",
        "Terms",
        vec![UiNode::new(Role::ScrollView, view).with_children(kids)],
    )
}

/// The same one text is on the screen at every place of the page. It was "nothing changed (end
/// of the list?)" at the first scroll and "Stuck" at the fourth, with "Agree" never reached.
#[test]
fn a_text_taller_than_the_screen_is_scrolled_to_its_end() {
    for bar in [true, false] {
        let at = Rc::new(Cell::new(0.0_f64));
        let pressed = Rc::new(Cell::new(false));
        let (offset, agreed) = (at.clone(), pressed.clone());
        let phone = Phone::new(terms(0.0, bar, false), move |cmd, s| {
            match cmd {
                RunnerCommand::Swipe { from, to, .. } => {
                    offset.set((offset.get() + from.y - to.y).clamp(0.0, 4_400.0));
                }
                _ if taps(cmd, s, "Agree") => agreed.set(true),
                _ => return Transition::Stay,
            }
            Transition::Go(terms(offset.get(), bar, agreed.get()))
        });
        let mut scrolls = 0;
        let mut model = Vec::new();
        let mut reached = 0.0;
        while reached < 4_400.0 {
            // As far as one scroll goes on this screen (`jarvis_safety::gestures`).
            reached += 340.0;
            scrolls += 1;
            model.push(r#"{"action":"scroll","direction":"down"}"#.to_owned());
        }
        model.push(tap("Agree", &terms(4_400.0, bar, false)));
        model.push(DONE.to_owned());
        let outputs: Vec<&str> = model.iter().map(String::as_str).collect();
        let r = run(
            config(),
            "Agree to the terms",
            MemoryStore::new(),
            phone,
            Script::model(&outputs).decisions(&[true; 4]),
        );
        assert!(
            pressed.get(),
            "{scrolls} scrolls to {}: {}\n{}",
            at.get(),
            r.outcome.summary,
            r.last_user()
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Success);
        assert!(!r.requests[3].user.contains("nothing changed"));
    }
}

/// At the end of the page a scroll moves nothing, and that is told as before.
#[test]
fn a_scroll_at_the_end_of_a_page_says_so() {
    let r = run(
        config(),
        "Read the terms",
        MemoryStore::new(),
        Phone::still(terms(4_400.0, true, false)),
        Script::model(&[r#"{"action":"scroll","direction":"down"}"#, DONE]),
    );
    assert!(
        r.last_user()
            .contains("failed: nothing changed (end of the list?)"),
        "{}",
        r.last_user()
    );
}

/// The keyboard is up in one field, a tap gives it to the next: nothing else on the screen is
/// different, and that is what the tap was for.
#[test]
fn a_tap_that_only_moves_the_keyboard_is_done() {
    let form = |city: bool| {
        let field = |label: &str, y: f64, focused: bool| {
            UiNode::new(Role::TextField, rect(16.0, y, 361.0, 40.0))
                .with_label(label)
                .hittable(true)
                .focused(focused)
        };
        Screen {
            keyboard_visible: true,
            ..page(
                "com.example.acme",
                "Address",
                vec![
                    field("First name", 120.0, !city),
                    field("City", 180.0, city),
                ],
            )
        }
    };
    let phone = Phone::new(form(false), move |cmd, s| {
        if taps(cmd, s, "City") {
            Transition::Go(form(true))
        } else {
            Transition::Stay
        }
    });
    let r = run(
        config(),
        "Go to the city field",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap("City", &form(false)), DONE]),
    );
    assert!(
        r.last_user()
            .contains("ok; screen unchanged; the field has the keyboard now"),
        "{}",
        r.last_user()
    );
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
}
