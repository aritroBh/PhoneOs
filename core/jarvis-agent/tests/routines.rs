//! Learned routines: a replay does what the first run did, or it hands over to the model.
//!
//! One test per finding of the review of 2026-12-24 (`docs/reviews/2026-12-24/`:
//! memory-replay.md FLOW-1 to FLOW-17, session.md RUN-1, RUN-4 and RUN-13,
//! skills-workflows.md WF-3), then the cases next to them. The phone of each test is drawn
//! from a small state, so a wrong tap shows in the state afterwards and not only in the
//! list of commands.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    AppInfo, Effect, Event, Key, Observation, OutcomeStatus, RiskCategory, Role, RunnerCommand,
    Screen, SessionConfig, SkillContext, TaskSpec, TimedEvent, UiNode,
};

// ---- the phone ------------------------------------------------------------------------------

/// A phone and the state it is drawn from.
type Shared<S> = (Phone, Rc<RefCell<S>>);

/// A phone whose screen is drawn from a state; `act` changes the state.
fn world<S: Clone + 'static>(
    state: S,
    draw: impl Fn(&S) -> Screen + 'static,
    act: impl Fn(&mut S, &RunnerCommand, &Screen) + 'static,
) -> Shared<S> {
    let first = draw(&state);
    let shared = Rc::new(RefCell::new(state));
    let inner = Rc::clone(&shared);
    let phone = Phone::new(first, move |cmd, before| {
        act(&mut inner.borrow_mut(), cmd, before);
        Transition::Go(draw(&inner.borrow()))
    });
    (phone, shared)
}

fn app(bundle: &str, name: &str, children: Vec<UiNode>, keyboard: bool) -> Screen {
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
        ]);
    screen(bundle, name, root, keyboard)
}

/// A navigation bar with its title.
fn bar(title: &str) -> UiNode {
    UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 54.0)).with_children(vec![
        node(Role::Button, "Back", rect(8.0, 64.0, 44.0, 44.0)).with_identifier("BackButton"),
        text(title, rect(120.0, 72.0, 160.0, 28.0)),
    ])
}

/// The `n`-th row of a list.
fn row(n: usize, label: &str) -> UiNode {
    UiNode::new(Role::Cell, rect(16.0, 130.0 + 60.0 * n as f64, 361.0, 56.0))
        .hittable(true)
        .with_children(vec![text(
            label,
            rect(32.0, 146.0 + 60.0 * n as f64, 300.0, 24.0),
        )])
}

fn button(n: usize, label: &str) -> UiNode {
    node(
        Role::Button,
        label,
        rect(16.0, 500.0 + 60.0 * n as f64, 361.0, 50.0),
    )
}

/// An alert over the page, as iOS draws it.
fn alert(title: &str, body: &str, buttons: &[&str]) -> UiNode {
    let mut children = vec![
        text(title, rect(80.0, 330.0, 233.0, 24.0)),
        text(body, rect(80.0, 360.0, 233.0, 40.0)),
    ];
    children.extend(buttons.iter().enumerate().map(|(n, b)| {
        node(
            Role::Button,
            b,
            rect(80.0, 410.0 + 50.0 * n as f64, 233.0, 44.0),
        )
    }));
    UiNode::new(Role::Alert, rect(60.0, 310.0, 273.0, 200.0))
        .with_label(title)
        .with_children(children)
}

fn typed(cmd: &RunnerCommand) -> Option<&str> {
    match cmd {
        RunnerCommand::TypeText { text, .. } => Some(text),
        _ => None,
    }
}

fn typed_texts(run: &Run) -> Vec<String> {
    run.acts
        .iter()
        .filter_map(|c| typed(c).map(str::to_owned))
        .collect()
}

// ---- the model and the owner ----------------------------------------------------------------

fn tap(name: &str) -> String {
    format!(r#"{{"action":"tap","element":"@{name}"}}"#)
}

fn type_into(name: &str, text: &str) -> String {
    format!(r#"{{"action":"type","element":"@{name}","text":"{text}"}}"#)
}

fn clear(name: &str) -> String {
    format!(r#"{{"action":"clear","element":"@{name}"}}"#)
}

fn open_app(name: &str) -> String {
    format!(r#"{{"action":"open_app","app":"{name}"}}"#)
}

fn done(summary: &str) -> String {
    format!(r#"{{"action":"done","summary":"{summary}"}}"#)
}

fn fail(reason: &str) -> String {
    format!(r#"{{"action":"fail","reason":"{reason}"}}"#)
}

const HOME: &str = r#"{"action":"press_home"}"#;

/// The apps these tests name, on top of the usual ones.
fn cfg() -> SessionConfig {
    let mut c = config();
    for (id, name) in [
        ("com.apple.mobilesafari", "Safari"),
        ("com.apple.weather", "Weather"),
        ("com.apple.reminders", "Reminders"),
        ("com.apple.mobilemail", "Mail"),
    ] {
        c.known_apps.push(AppInfo::new(id, name));
    }
    c
}

/// One run of `task` on `phone`; the owner says yes to every question.
fn go(task: &str, memory: MemoryStore, phone: Phone, replies: &[String]) -> Run {
    go_deciding(task, memory, phone, replies, &[true; 12])
}

fn go_deciding(
    task: &str,
    memory: MemoryStore,
    phone: Phone,
    replies: &[String],
    decisions: &[bool],
) -> Run {
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    run(
        cfg(),
        task,
        memory,
        phone,
        Script::model(&replies).decisions(decisions),
    )
}

/// The first run, which has to succeed; what it left in memory, saved and loaded as the
/// shell does it.
fn teach(task: &str, phone: Phone, replies: &[String]) -> MemoryStore {
    let r = go(task, MemoryStore::new(), phone, replies);
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "teaching failed: {}\n{}",
        r.outcome.summary,
        r.all_prompt_text()
    );
    saved(r.memory)
}

fn saved(memory: MemoryStore) -> MemoryStore {
    MemoryStore::from_json(&memory.to_json().unwrap()).unwrap()
}

/// A replayed run that never called the model.
fn assert_replayed(r: &Run) {
    assert_eq!(r.infers(), 0, "the model was called:\n{}", r.last_user());
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );
    assert!(
        r.outcome.summary.contains("saved routine"),
        "{}",
        r.outcome.summary
    );
}

// ---- FLOW-1, RUN-13: a question gets today's answer ------------------------------------------

/// Settings > Battery > Battery Health, with this capacity.
fn battery_phone(capacity: &'static str) -> Phone {
    #[derive(Clone)]
    enum Page {
        Root,
        Battery,
        Health,
    }
    world(
        Page::Root,
        move |p| {
            let children = match p {
                Page::Root => vec![bar("Settings"), row(0, "General"), row(1, "Battery")],
                Page::Battery => vec![
                    bar("Battery"),
                    row(0, "Battery Percentage"),
                    row(1, "Battery Health"),
                ],
                Page::Health => vec![
                    bar("Battery Health"),
                    text("Maximum Capacity", rect(16.0, 160.0, 200.0, 24.0)),
                    text(capacity, rect(300.0, 160.0, 70.0, 24.0)),
                ],
            };
            app("com.apple.Preferences", "Settings", children, false)
        },
        |p, cmd, s| {
            if taps(cmd, s, "Battery") {
                *p = Page::Battery;
            } else if taps(cmd, s, "Battery Health") {
                *p = Page::Health;
            }
        },
    )
    .0
}

#[test]
fn flow_1_a_question_is_answered_from_the_screen_of_this_run() {
    let task = "What is my battery health?";
    let memory = teach(
        task,
        battery_phone("87%"),
        &[
            tap("Battery"),
            tap("Battery Health"),
            done("Battery health is 87%"),
        ],
    );
    let again = go(
        task,
        memory,
        battery_phone("79%"),
        &[done("Battery health is 79%")],
    );
    assert_eq!(again.outcome.summary, "Battery health is 79%");
    assert_eq!(again.acts.len(), 2, "the way there is replayed");
    assert_eq!(again.infers(), 1, "the model only reads the answer");
    assert!(again.last_user().contains("79%"), "{}", again.last_user());
    let flow = &again.memory.flows.flows()[0];
    assert_eq!((flow.successes, flow.failures), (2, 0), "{flow:?}");
}

/// Weather: one page with tomorrow's forecast.
fn weather_phone(forecast: &'static str) -> Phone {
    world(
        false,
        move |open| {
            if *open {
                app(
                    "com.apple.weather",
                    "Weather",
                    vec![
                        bar("Berlin"),
                        text("Tomorrow", rect(16.0, 160.0, 200.0, 24.0)),
                        text(forecast, rect(16.0, 200.0, 300.0, 24.0)),
                    ],
                    false,
                )
            } else {
                home_screen()
            }
        },
        |open, cmd, _| {
            if matches!(cmd, RunnerCommand::LaunchApp { bundle_id } if bundle_id == "com.apple.weather")
            {
                *open = true;
            }
        },
    )
    .0
}

#[test]
fn run_13_the_weather_asked_twice_is_read_twice() {
    let task = "What will the weather be tomorrow?";
    let memory = teach(
        task,
        weather_phone("Rain, 12 degrees"),
        &[open_app("Weather"), done("Rain, 12 degrees")],
    );
    let again = go(
        task,
        memory,
        weather_phone("Sunny, 19 degrees"),
        &[done("Sunny, 19 degrees")],
    );
    assert_eq!(again.outcome.summary, "Sunny, 19 degrees");
    assert_eq!(again.infers(), 1);
}

/// A workflow checks what a task found: the routine does every step, and the model reads the
/// end, although the request does not sound like a question.
#[test]
fn flow_1_a_task_whose_summary_is_read_ends_with_the_model() {
    let task = "Open the weather for Berlin";
    let first = go(
        task,
        MemoryStore::new(),
        weather_phone("Rain, 12 degrees"),
        &[open_app("Weather"), done("Opened")],
    );
    let memory = saved(first.memory);
    let run_again = |wanted: bool, replies: &[String]| {
        let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        run_spec(
            cfg(),
            TaskSpec::new("t", task).wanting_answer(wanted),
            memory.clone(),
            weather_phone("Rain, 12 degrees"),
            Script::model(&replies).decisions(&[true; 4]),
        )
    };
    assert_replayed(&run_again(false, &[]));
    let read = run_again(true, &[done("Rain, 12 degrees")]);
    assert_eq!(read.outcome.summary, "Rain, 12 degrees");
    assert_eq!(read.infers(), 1);
}

// ---- FLOW-2: the end looks like the recorded end ---------------------------------------------

/// What the shop answers to "Place order".
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Placed,
    Declined,
    CheckOrder,
}

/// A checkout page (`titled`: with a navigation bar) and the shop's answer to its button.
fn checkout_phone(answer: Answer, titled: bool) -> Phone {
    let page = move |children: Vec<UiNode>, title: &str| {
        let mut all = if titled {
            vec![bar("Checkout")]
        } else {
            vec![text(title, rect(16.0, 70.0, 300.0, 36.0))]
        };
        all.extend(children);
        app("com.example.shop", "Shop", all, false)
    };
    world(
        false,
        move |sent| match (*sent, answer) {
            (false, _) => page(
                vec![
                    text("Total $42.10", rect(16.0, 200.0, 361.0, 30.0)),
                    button(0, "Place order"),
                ],
                "Your basket",
            ),
            (true, Answer::Placed) => page(
                vec![
                    text("Order placed", rect(16.0, 200.0, 361.0, 30.0)),
                    button(0, "Continue shopping"),
                ],
                "Thank you",
            ),
            (true, Answer::Declined) => page(
                vec![
                    text("Total $42.10", rect(16.0, 200.0, 361.0, 30.0)),
                    button(0, "Place order"),
                    alert("Order not placed", "Your card was declined.", &["OK"]),
                ],
                "Your basket",
            ),
            (true, Answer::CheckOrder) => page(
                vec![
                    text("Check your order", rect(16.0, 200.0, 361.0, 30.0)),
                    button(0, "Confirm and pay"),
                ],
                "Almost there",
            ),
        },
        |sent, cmd, s| {
            if taps(cmd, s, "Place order") {
                *sent = true;
            }
        },
    )
    .0
}

#[test]
fn flow_2_done_is_said_only_when_the_end_looks_like_the_recorded_end() {
    let task = "Place my order";
    for titled in [true, false] {
        let memory = teach(
            task,
            checkout_phone(Answer::Placed, titled),
            &[tap("Place order"), done("The order is placed")],
        );
        // The same end: no model call.
        let same = go(
            task,
            memory.clone(),
            checkout_phone(Answer::Placed, titled),
            &[],
        );
        assert_replayed(&same);
        for other in [Answer::Declined, Answer::CheckOrder] {
            let r = go(
                task,
                memory.clone(),
                checkout_phone(other, titled),
                &[fail("the order was not placed")],
            );
            assert_eq!(r.infers(), 1, "the model has to look (titled: {titled})");
            assert_eq!(r.outcome.status, OutcomeStatus::Failed);
            assert!(
                r.last_user().contains("(saved)"),
                "the model knows what was done: {}",
                r.last_user()
            );
            let flow = &r.memory.flows.flows()[0];
            assert_eq!((flow.successes, flow.failures), (1, 1), "{flow:?}");
        }
    }
}

/// Settings: the list, and Wi-Fi's page with the switch.
#[derive(Clone, Copy, PartialEq)]
enum Wifi {
    Away,
    List { on: bool },
    Page { on: bool },
}

/// `switch`: what the switch on the page is called; `told`: the row in the list says
/// whether it is on.
fn wifi_phone(on: bool, switch: &'static str, told: bool) -> Shared<Wifi> {
    world(
        Wifi::Away,
        move |at| {
            let children =
                match at {
                    Wifi::Away => return home_screen(),
                    Wifi::List { on } => {
                        let mut wifi = row(1, "Wi-Fi");
                        if told {
                            wifi = wifi.with_value(if *on { "HomeNet" } else { "Off" });
                        }
                        vec![bar("Settings"), row(0, "General"), wifi]
                    }
                    Wifi::Page { on } => vec![
                        bar("Wi-Fi"),
                        node(Role::Switch, switch, rect(300.0, 146.0, 60.0, 30.0))
                            .with_value(if *on { "1" } else { "0" }),
                    ],
                };
            app("com.apple.Preferences", "Settings", children, false)
        },
        move |at, cmd, s| match (cmd, *at) {
            (RunnerCommand::LaunchApp { bundle_id }, _) if bundle_id == "com.apple.Preferences" => {
                *at = Wifi::List { on };
            }
            (RunnerCommand::PressKey { key: Key::Home, .. }, _) => *at = Wifi::Away,
            (_, Wifi::List { on }) if taps(cmd, s, "Wi-Fi") => *at = Wifi::Page { on },
            (_, Wifi::Page { on }) if taps(cmd, s, switch) => *at = Wifi::Page { on: !on },
            _ => {}
        },
    )
}

/// What was so already when the routine was learned is no part of its steps: that it is so
/// again has to be seen, or the model looks.
#[test]
fn flow_2_what_was_so_already_is_looked_at_again() {
    let task = "Turn on Wi-Fi";
    let (wifi, other) = ("Wi-Fi", "Allow to join");
    let there = || tap("Wi-Fi");
    let home = || HOME.to_owned();
    // The run that teaches finds Wi-Fi on already: at its switch, at one the request does not
    // name, at the row in the list; and with a way home behind it.
    for (switch, told, steps) in [
        (wifi, false, vec![there()]),
        (other, false, vec![there()]),
        (wifi, true, vec![]),
        (wifi, false, vec![there(), home()]),
        (other, false, vec![there(), home()]),
    ] {
        let what = format!("{switch}, {told}, {steps:?}");
        let mut replies = vec![open_app("Settings")];
        replies.extend(steps.clone());
        replies.push(done("Wi-Fi is on already"));
        let memory = teach(task, wifi_phone(true, switch, told).0, &replies);

        // As it was: the routine goes there and sees that, or the model does.
        let phone = wifi_phone(true, switch, told).0;
        let r = go(task, memory.clone(), phone, &[done("Wi-Fi is on already")]);
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{what}");
        assert!(r.infers() <= 1, "{what}: {}", r.infers());

        // Now it is off: the routine must not say that it is done.
        let (phone, state) = wifi_phone(false, switch, told);
        let press = tap(&format!("switch:{switch}"));
        let to_do = if told {
            vec![there(), press, done("Wi-Fi is on")]
        } else {
            vec![press, done("Wi-Fi is on")]
        };
        let r = go(task, memory, phone, &to_do);
        assert!(
            *state.borrow() == Wifi::Page { on: true },
            "{what}: {}\n{:?}",
            r.outcome.summary,
            r.acts
        );
    }
}

/// A run that only went somewhere and looked: whether that was all is on the page, not in
/// the steps. Going there was all when that was the request.
#[test]
fn flow_2_a_run_that_did_nothing_ends_with_the_model() {
    let phone = |state: &'static str| {
        world(
            0,
            move |page| {
                let c = match page {
                    0 => vec![bar("Work"), row(0, "Time clock")],
                    _ => vec![
                        bar("Time clock"),
                        text(state, rect(16.0, 160.0, 300.0, 24.0)),
                        button(0, "Change"),
                    ],
                };
                app("com.example.work", "Work", c, false)
            },
            |page, cmd, s| {
                if taps(cmd, s, "Time clock") {
                    *page = 1;
                }
            },
        )
        .0
    };
    let steps = [tap("Time clock"), done("ok")];
    let memory = teach("Clock me in", phone("Checked in since 8:02"), &steps);
    let r = go("Clock me in", memory, phone("Checked out"), &[fail("no")]);
    assert_eq!((r.infers(), r.acts.len()), (1, 1), "{}", r.outcome.summary);

    let memory = teach(
        "Open the time clock",
        phone("Checked in since 8:02"),
        &steps,
    );
    let r = go("Open the time clock", memory, phone("Checked out"), &[]);
    assert_replayed(&r);
}

// ---- FLOW-3, RUN-4: a "no" teaches nothing ----------------------------------------------------

/// A chat with one message field.
#[derive(Clone, Default)]
struct Chat {
    /// The name in the bar.
    with: String,
    /// The name is a button in the bar, as iOS 26 draws it.
    as_button: bool,
    field: String,
    focused: bool,
    sent: Vec<String>,
    home: bool,
}

fn chat(with: &str) -> Chat {
    Chat {
        with: with.into(),
        ..Chat::default()
    }
}

fn draw_chat(c: &Chat) -> Screen {
    if c.home {
        return home_screen();
    }
    let name = if c.as_button {
        node(Role::Button, &c.with, rect(120.0, 64.0, 160.0, 44.0))
    } else {
        text(&c.with, rect(120.0, 72.0, 160.0, 28.0))
    };
    let mut children = vec![
        UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 54.0)).with_children(vec![
            node(Role::Button, "Back", rect(8.0, 64.0, 44.0, 44.0)).with_identifier("BackButton"),
            name,
        ]),
    ];
    children.extend(
        c.sent
            .iter()
            .enumerate()
            .map(|(n, m)| text(m, rect(100.0, 130.0 + 40.0 * n as f64, 280.0, 32.0))),
    );
    let mut field = UiNode::new(Role::TextView, rect(50.0, 420.0, 270.0, 36.0))
        .with_label("Message")
        .hittable(true)
        .focused(c.focused);
    if !c.field.is_empty() {
        field = field.with_value(c.field.clone());
    }
    children.push(field);
    children.push(node(Role::Button, "Send", rect(330.0, 420.0, 50.0, 36.0)));
    app("com.apple.MobileSMS", "Messages", children, false)
}

fn act_chat(c: &mut Chat, cmd: &RunnerCommand, s: &Screen) {
    match cmd {
        RunnerCommand::TypeText { text, .. } => c.field.push_str(text),
        RunnerCommand::PressKey {
            key: Key::Delete, ..
        } => {
            c.field.pop();
        }
        RunnerCommand::PressKey { key: Key::Home, .. } => c.home = true,
        RunnerCommand::LaunchApp { .. } => c.home = false,
        RunnerCommand::Tap { .. } if taps(cmd, s, "Message") => c.focused = true,
        RunnerCommand::Tap { .. } if taps(cmd, s, "Send") => {
            let t = std::mem::take(&mut c.field);
            c.sent.push(t);
        }
        _ => {}
    }
}

fn chat_phone(c: Chat) -> Shared<Chat> {
    world(c, draw_chat, act_chat)
}

/// "Text Anna running late", typed and sent.
fn text_anna(c: Chat) -> MemoryStore {
    teach(
        "Text Anna running late",
        chat_phone(c).0,
        &[
            type_into("Message", "running late"),
            tap("Send"),
            done("Sent"),
        ],
    )
}

#[test]
fn an_ordinary_message_is_sent_again_without_the_model() {
    let memory = text_anna(chat("Anna"));
    let (phone, state) = chat_phone(chat("Anna"));
    let r = go("Text Anna on my way", memory, phone, &[]);
    assert_replayed(&r);
    assert_eq!(state.borrow().sent, vec!["on my way"]);
    assert_eq!(r.confirms.len(), 1, "the send is asked as always");
}

/// Messages: the list of chats, and one of them open.
#[derive(Clone, Default)]
struct Messages {
    /// The rows as they are drawn: name, last message and time.
    rows: Vec<String>,
    open: Option<Chat>,
    /// Who got which message.
    sent: Vec<(String, String)>,
}

fn messages_phone(rows: &[&str]) -> Shared<Messages> {
    world(
        Messages {
            rows: rows.iter().map(|r| (*r).to_owned()).collect(),
            ..Messages::default()
        },
        |m| match &m.open {
            Some(c) => draw_chat(c),
            None => {
                let mut children = vec![bar("Messages")];
                children.extend(m.rows.iter().enumerate().map(|(n, r)| row(n, r)));
                app("com.apple.MobileSMS", "Messages", children, false)
            }
        },
        |m, cmd, s| {
            if m.open.is_some() && taps(cmd, s, "Back") {
                m.open = None;
            } else if let Some(c) = &mut m.open {
                act_chat(c, cmd, s);
                let with = c.with.clone();
                m.sent = c.sent.iter().map(|t| (with.clone(), t.clone())).collect();
            } else if let Some(r) = m.rows.iter().find(|r| taps(cmd, s, r)) {
                m.open = Some(chat(r.split(", ").next().unwrap()));
            }
        },
    )
}

/// A row of a list says more than what the request calls it, and that changes every day: the
/// name alone finds it again, as long as nobody else is called so.
#[test]
fn a_chat_is_found_by_the_name_the_request_uses() {
    let task = "Tell Sam I'm running late";
    let memory = teach(
        task,
        messages_phone(&["Mum, Dinner?, 10:12", "Sam Carter, See you!, 9:41"]).0,
        &[
            tap("Sam Carter, See you!, 9:41"),
            type_into("Message", "I'm running late"),
            tap("Send"),
            done("Told Sam"),
        ],
    );
    let sent = |state: &Rc<RefCell<Messages>>| state.borrow().sent.clone();
    let to_sam = vec![("Sam Carter".to_owned(), "I'm running late".to_owned())];
    let (phone, state) = messages_phone(&[
        "Sam Carter, I'm running late, 18:20",
        "Bank, Your code is 443 210, 11:00",
        "Mum, Dinner?, 10:12",
    ]);
    let r = go(task, memory.clone(), phone, &[]);
    assert_replayed(&r);
    assert_eq!(sent(&state), to_sam);
    // Another Sam: which one is meant is the model's (or the owner's) to say, also where the
    // row of the first one holds more words of the request than the other's.
    for rows in [
        ["Sam Miller, Hi, 20:01", "Sam Carter, See you!, 9:41"],
        [
            "Sam Carter, I'm running late, 18:20",
            "Sam Miller, Hi, 17:00",
        ],
    ] {
        let (phone, state) = messages_phone(&rows);
        let r = go(task, memory.clone(), phone, &[fail("there are two")]);
        assert_eq!(r.infers(), 1, "{rows:?}");
        assert!(r.acts.is_empty(), "{rows:?}: {:?}", r.acts);
        assert!(sent(&state).is_empty());
    }
    // A run in which there were two of them already does not say why it was this one.
    let memory = teach(
        task,
        messages_phone(&["Sam Miller, Hi, 20:01", "Sam Carter, See you!, 9:41"]).0,
        &[
            tap("Sam Carter, See you!, 9:41"),
            type_into("Message", "I'm running late"),
            tap("Send"),
            done("Told Sam"),
        ],
    );
    assert!(
        memory.flows.is_empty(),
        "the first step is the model's: {:#?}",
        memory.flows.flows()
    );
}

/// Apps stay where they were left. On the page the request is about, the routine goes on; from
/// any other one the model finds the way, and the routine is as good as before.
#[test]
fn a_routine_goes_on_where_the_app_was_left() {
    let task = "Tell Sam I'm running late";
    let rows = ["Mum, Dinner?, 10:12", "Sam Carter, See you!, 9:41"];
    let steps = [
        tap("Sam Carter, See you!, 9:41"),
        type_into("Message", "I'm running late"),
        tap("Send"),
        done("Told Sam"),
    ];
    let left_at = |name: &str| {
        let (mut phone, state) = messages_phone(&rows);
        state.borrow_mut().open = Some(chat(name));
        phone.screen = draw_chat(&chat(name));
        (phone, state)
    };
    let sent = |state: &Rc<RefCell<Messages>>| state.borrow().sent.clone();
    let to_sam = vec![("Sam Carter".to_owned(), "I'm running late".to_owned())];

    let memory = teach(task, messages_phone(&rows).0, &steps);
    let (phone, state) = left_at("Sam Carter");
    let r = go(task, memory, phone, &[]);
    assert_replayed(&r);
    assert_eq!(sent(&state), to_sam);
    assert_eq!(r.confirms.len(), 1, "the send is asked as always");

    // In Mum's chat nothing is typed; the model goes back and on from there.
    let (phone, state) = left_at("Mum");
    let mut from_there = vec![tap("Back")];
    from_there.extend(steps.clone());
    let r = go(task, saved(r.memory), phone, &from_there);
    assert_eq!(r.infers(), 5);
    assert_eq!(sent(&state), to_sam);

    // The next time from the list, as at first.
    let (phone, state) = messages_phone(&rows);
    let r = go(task, saved(r.memory), phone, &[]);
    assert_replayed(&r);
    assert_eq!(sent(&state), to_sam);
}

/// A page that only looks like the one of the routine is no place to go on: what the steps
/// before it chose does not stand there.
#[test]
fn a_routine_does_not_go_on_where_the_way_there_is_not_told() {
    #[derive(Clone)]
    struct Shop {
        page: Option<&'static str>,
        basket: Vec<&'static str>,
    }
    let phone = |left_at: Option<&'static str>| {
        world(
            Shop {
                page: left_at,
                basket: Vec::new(),
            },
            |s| {
                let children = match s.page {
                    None => vec![bar("Shop"), row(0, "Oat milk"), row(1, "Candles")],
                    Some(product) => vec![
                        bar("Details"),
                        text(product, rect(16.0, 160.0, 200.0, 24.0)),
                        text(
                            &format!("In your basket: {}", s.basket.len()),
                            rect(16.0, 200.0, 300.0, 24.0),
                        ),
                        button(0, "Add to basket"),
                    ],
                };
                app("com.example.shop", "Shop", children, false)
            },
            |shop, cmd, s| {
                for product in ["Oat milk", "Candles"] {
                    if shop.page.is_none() && taps(cmd, s, product) {
                        shop.page = Some(product);
                        return;
                    }
                }
                if let Some(product) = shop.page.filter(|_| taps(cmd, s, "Add to basket")) {
                    shop.basket.push(product);
                }
            },
        )
    };
    let task = "Put the usual into my basket";
    let steps = [tap("Oat milk"), tap("Add to basket"), done("Added")];
    let memory = teach(task, phone(None).0, &steps);
    let (p, state) = phone(None);
    assert_replayed(&go(task, memory.clone(), p, &[]));
    assert_eq!(state.borrow().basket, ["Oat milk"]);
    let (p, state) = phone(Some("Candles"));
    let r = go(task, memory, p, &[fail("another product is open")]);
    assert_eq!(r.infers(), 1);
    assert!(state.borrow().basket.is_empty(), "{:?}", r.acts);
}

/// "Sam's chat" is Sam's, and "the note called ..." names a note.
#[test]
fn a_possessive_and_a_plural_name_the_same() {
    let (phone, _) = messages_phone(&["Mum, Dinner?, 10:12", "Sam, See you!, 9:41"]);
    let task = "Open Sam's chat";
    let memory = teach(
        task,
        phone,
        &[tap("Sam, See you!, 9:41"), done("Opened Sam's chat")],
    );
    let (phone, state) = messages_phone(&["Sam, Call me, 18:20", "Mum, Dinner?, 10:12"]);
    let r = go(task, memory, phone, &[]);
    assert_replayed(&r);
    assert_eq!(state.borrow().open.as_ref().unwrap().with, "Sam");
}

/// A button that counts something is pressed again while it says the same and is the only
/// one of its kind; the count is no choice between several.
#[test]
fn a_lone_button_with_a_count_is_pressed_again() {
    let phone = |label: &'static str, more: bool| {
        world(
            false,
            move |open| {
                let children = if *open {
                    vec![
                        bar("Basket"),
                        text("Wool socks", rect(16.0, 160.0, 200.0, 24.0)),
                    ]
                } else {
                    let mut c = vec![bar("Wool socks"), button(0, label)];
                    if more {
                        c.push(button(1, "View saved, 4 items"));
                    }
                    c
                };
                app("com.example.shop", "Shop", children, false)
            },
            move |open, cmd, s| {
                if taps(cmd, s, label) {
                    *open = true;
                }
            },
        )
    };
    let task = "Open the basket with the wool socks";
    const ONE: &str = "View bag, 1 item";
    let memory = teach(task, phone(ONE, false).0, &[tap(ONE), done("Opened")]);
    let (p, open) = phone(ONE, false);
    assert_replayed(&go(task, memory.clone(), p, &[]));
    assert!(*open.borrow());
    // Another count, or a second button like it: not known to mean the same.
    for (label, more) in [("View bag, 3 items", false), (ONE, true)] {
        let r = go(task, memory.clone(), phone(label, more).0, &[fail("?")]);
        assert_eq!((r.infers(), r.acts.len()), (1, 0), "{label}, {more}");
    }
}

#[test]
fn flow_3_a_run_with_a_declined_step_teaches_nothing() {
    let (phone, state) = chat_phone(chat("Anna"));
    let r = go_deciding(
        "Text Anna running late",
        MemoryStore::new(),
        phone,
        &[
            type_into("Message", "running late"),
            tap("Send"),
            // Something else that was done instead: only then is the run a success.
            clear("Message"),
            done("Not sent, because you said no"),
        ],
        &[false],
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert!(state.borrow().sent.is_empty());
    assert!(r.memory.flows.is_empty(), "{:#?}", r.memory.flows.flows());
}

#[test]
fn flow_3_one_no_leaves_the_stored_routine_as_it_is() {
    let task = "Text Anna running late";
    let memory = text_anna(chat("Anna"));
    let steps = memory.flows.flows()[0].steps.clone();
    let (phone, state) = chat_phone(chat("Anna"));
    let r = go_deciding(
        task,
        memory,
        phone,
        &[clear("Message"), done("Cleared, nothing was sent")],
        &[false, true, true],
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert!(state.borrow().sent.is_empty());
    assert_eq!(r.memory.flows.len(), 1);
    assert_eq!(r.memory.flows.flows()[0].steps, steps);
    // And the next message goes out again.
    let (phone, state) = chat_phone(chat("Anna"));
    let next = go(task, saved(r.memory), phone, &[]);
    assert_replayed(&next);
    assert_eq!(state.borrow().sent, vec!["running late"]);
}

#[test]
fn run_4_a_declined_purchase_is_asked_again_next_time() {
    let task = "Buy the headphones";
    let phone = || {
        #[derive(Clone, PartialEq)]
        enum At {
            Home,
            Product,
            Bought,
            Wished,
        }
        world(
            At::Home,
            |at| match at {
                At::Home => home_screen(),
                At::Product => product_screen(),
                At::Bought => bought_screen(),
                At::Wished => {
                    let c = vec![bar("Wishlist"), row(0, "Wireless Headphones")];
                    app("com.example.shop", "Shop", c, false)
                }
            },
            |at, cmd, s| match cmd {
                RunnerCommand::LaunchApp { bundle_id } if bundle_id == "com.example.shop" => {
                    *at = At::Product;
                }
                _ if taps(cmd, s, "Buy now") => *at = At::Bought,
                _ if taps(cmd, s, "Add to wishlist") => *at = At::Wished,
                _ => {}
            },
        )
        .0
    };
    let first = go_deciding(
        task,
        MemoryStore::new(),
        phone(),
        &[
            open_app("Shop"),
            tap("Buy now"),
            tap("Add to wishlist"),
            done("You declined the purchase, so it is on your wishlist"),
        ],
        &[false],
    );
    assert_eq!(first.outcome.status, OutcomeStatus::Success);
    assert!(first.memory.flows.is_empty());
    let second = go(
        task,
        saved(first.memory),
        phone(),
        &[open_app("Shop"), tap("Buy now"), done("Bought")],
    );
    assert_eq!(second.infers(), 3);
    assert_eq!(second.confirms.len(), 1, "the purchase is asked again");
}

// ---- FLOW-4, RUN-1: a control is pressed only in the state it was learned in ------------------

/// The clock's alarms: 07:00 (on or off) and 08:30.
fn alarm_phone(on: bool) -> Shared<bool> {
    let alarm = |n: usize, time: &str, on: bool| {
        let y = 130.0 + 60.0 * n as f64;
        UiNode::new(Role::Cell, rect(16.0, y, 361.0, 56.0)).with_children(vec![
            text(time, rect(32.0, y + 14.0, 100.0, 24.0)),
            UiNode::new(Role::Switch, rect(312.0, y + 12.0, 51.0, 31.0))
                .with_label("Alarm")
                .with_value(if on { "1" } else { "0" })
                .hittable(true),
        ])
    };
    world(
        on,
        move |on| {
            app(
                "com.apple.mobiletimer",
                "Clock",
                vec![
                    bar("Alarms"),
                    alarm(0, "07:00", *on),
                    alarm(1, "08:30", true),
                ],
                false,
            )
        },
        |on, cmd, s| {
            if point_of(cmd).is_some_and(|p| p.y < 190.0) && taps(cmd, s, "Alarm") {
                *on = !*on;
            }
        },
    )
}

#[test]
fn flow_4_and_run_1_an_alarm_that_is_on_stays_on() {
    let task = "Turn on my 7 o'clock alarm";
    let memory = teach(
        task,
        alarm_phone(false).0,
        &[tap("switch:Alarm"), done("The alarm is on")],
    );
    // From the same state the switch is flipped without the model.
    let (phone, on) = alarm_phone(false);
    assert_replayed(&go(task, memory.clone(), phone, &[]));
    assert!(*on.borrow());
    // Already on: nothing is tapped, the model says so.
    let (phone, on) = alarm_phone(true);
    let r = go(task, memory, phone, &[done("It was already on")]);
    assert!(*on.borrow(), "the alarm was switched off");
    assert!(r.acts.is_empty(), "{:?}", r.acts);
    assert_eq!(r.outcome.summary, "It was already on");
}

/// A table for two: a number of guests and the buttons that change it.
fn table_phone(guests: u32) -> Shared<u32> {
    world(
        guests,
        |g| {
            app(
                "com.example.tables",
                "Tables",
                vec![
                    bar("Your table"),
                    text(&format!("{g} guests"), rect(140.0, 200.0, 110.0, 30.0)),
                    node(Role::Button, "Fewer guests", rect(16.0, 195.0, 110.0, 40.0)),
                    node(Role::Button, "More guests", rect(270.0, 195.0, 110.0, 40.0)),
                ],
                false,
            )
        },
        |g, cmd, s| {
            if taps(cmd, s, "More guests") {
                *g += 1;
            } else if taps(cmd, s, "Fewer guests") {
                *g -= 1;
            }
        },
    )
}

#[test]
fn flow_4_a_number_set_with_a_stepper_is_not_stepped_from_elsewhere() {
    for (from, to) in [(2, 4), (3, 4)] {
        let task = format!("Set the table to {to} guests");
        let mut replies = vec![tap("More guests"); (to - from) as usize];
        replies.push(done("Done"));
        let memory = teach(&task, table_phone(from).0, &replies);
        for start in [4, 5] {
            let (phone, guests) = table_phone(start);
            let mut replies = vec![tap("Fewer guests"); (start - to) as usize];
            replies.push(done("Set"));
            let r = go(&task, memory.clone(), phone, &replies);
            assert_eq!(*guests.borrow(), 4, "from {from}, again from {start}");
            assert_eq!(r.acts.len(), (start - to) as usize, "{:?}", r.acts);
        }
    }
}

/// RUN-18: the number is a word, so nothing in the request can be compared with what the
/// page shows; one press or two, the routine fits only from the start it was learned from.
#[test]
fn run_18_a_counter_is_pressed_again_only_from_the_same_start() {
    let task = "Set the table to three guests";
    for from in [1, 2] {
        let mut replies = vec![tap("More guests"); (3 - from) as usize];
        replies.push(done("Three guests"));
        let memory = teach(task, table_phone(from).0, &replies);
        // The same start, as when the form is opened anew: no model call.
        let (phone, guests) = table_phone(from);
        assert_replayed(&go(task, memory.clone(), phone, &[]));
        assert_eq!(*guests.borrow(), 3, "from {from}");
        for start in [3, 4] {
            let (phone, guests) = table_phone(start);
            let mut replies = vec![tap("Fewer guests"); (start - 3) as usize];
            replies.push(done("Three guests"));
            let r = go(task, memory.clone(), phone, &replies);
            assert_eq!(
                *guests.borrow(),
                3,
                "learned from {from}, again from {start}"
            );
            assert_eq!(r.acts.len(), (start - 3) as usize, "{:?}", r.acts);
        }
    }
}

/// A lamp whose button shows no state of its own: it stands beside it as a text.
#[test]
fn flow_4_a_state_that_stands_beside_the_button_counts() {
    let phone = |on: bool| {
        world(
            on,
            |on| {
                app(
                    "com.example.home",
                    "Home",
                    vec![
                        bar("Garden"),
                        node(Role::Button, "Porch light", rect(16.0, 200.0, 200.0, 44.0)),
                        text(
                            if *on { "On" } else { "Off" },
                            rect(300.0, 210.0, 60.0, 24.0),
                        ),
                    ],
                    false,
                )
            },
            |on, cmd, s| {
                if taps(cmd, s, "Porch light") {
                    *on = !*on;
                }
            },
        )
    };
    let task = "Turn on the porch light";
    let memory = teach(task, phone(false).0, &[tap("Porch light"), done("On")]);
    let (p, on) = phone(false);
    assert_replayed(&go(task, memory.clone(), p, &[]));
    assert!(*on.borrow());
    let (p, on) = phone(true);
    let r = go(task, memory, p, &[done("It was already on")]);
    assert!(*on.borrow());
    assert!(r.acts.is_empty(), "{:?}", r.acts);
}

/// Something else on the page counts along: that is no reason to call the model.
#[test]
fn a_basket_that_already_holds_something_does_not_stop_the_routine() {
    let task = "Put rice in my basket";
    let phone = |held: usize| {
        world(
            held,
            |n| {
                app(
                    "com.example.shop",
                    "Shop",
                    vec![
                        bar("Rice"),
                        button(0, "Add to basket"),
                        text(
                            &format!("Basket: {n} items"),
                            rect(16.0, 700.0, 361.0, 24.0),
                        ),
                    ],
                    false,
                )
            },
            |n, cmd, s| {
                if taps(cmd, s, "Add to basket") {
                    *n += 1;
                }
            },
        )
    };
    let memory = teach(task, phone(0).0, &[tap("Add to basket"), done("Added")]);
    let (p, n) = phone(4);
    let r = go(task, memory, p, &[done("Added")]);
    assert_eq!(*n.borrow(), 5, "{:?}", r.acts);
    assert!(r.infers() <= 1, "the routine did the step");
}

/// A shop's search field that still holds the last search.
#[test]
fn flow_4_text_left_in_a_field_is_not_added_to() {
    let phone = |held: &str| {
        world(
            (held.to_owned(), false),
            |(q, focused)| {
                let mut f = UiNode::new(Role::SearchField, rect(16.0, 130.0, 361.0, 36.0))
                    .with_label("Search products")
                    .hittable(true)
                    .focused(*focused);
                if !q.is_empty() {
                    f = f.with_value(q.clone());
                }
                app("com.example.shop", "Shop", vec![bar("Shop"), f], false)
            },
            |(q, focused), cmd, s| match cmd {
                RunnerCommand::TypeText { text, .. } => q.push_str(text),
                RunnerCommand::PressKey {
                    key: Key::Delete, ..
                } => {
                    q.pop();
                }
                _ if taps(cmd, s, "Search products") => *focused = true,
                _ => {}
            },
        )
    };
    let memory = teach(
        "Search for lamps",
        phone("").0,
        &[type_into("Search products", "lamps"), done("Searched")],
    );
    let (p, state) = phone("");
    assert_replayed(&go("Search for chairs", memory.clone(), p, &[]));
    assert_eq!(state.borrow().0, "chairs");
    let (p, state) = phone("lamps");
    let r = go(
        "Search for chairs",
        memory,
        p,
        &[
            clear("Search products"),
            type_into("Search products", "chairs"),
            done("Searched"),
        ],
    );
    assert_eq!(state.borrow().0, "chairs", "{:?}", r.acts);
}

/// The right message stood in the field already, typed by a run the owner had stopped, and the
/// model only sent it.
#[test]
fn flow_4_a_text_left_in_the_field_is_not_sent() {
    let left = |field: &str| Chat {
        field: field.into(),
        ..chat("Anna")
    };
    let task = "Text Anna I'm on my way";
    let steps = [tap("Send"), done("Sent")];
    let memory = teach(task, chat_phone(left("I'm on my way")).0, &steps);
    // The message sent then stands in the chat now.
    let later = |field: &str| Chat {
        sent: vec!["I'm on my way".into()],
        ..left(field)
    };
    let (phone, state) = chat_phone(later("half a thought"));
    let r = go(task, memory.clone(), phone, &[fail("this is another text")]);
    assert!(r.infers() > 0);
    assert_eq!(state.borrow().sent, ["I'm on my way"]);

    // The same text again is the same step.
    let (phone, state) = chat_phone(left("I'm on my way"));
    assert_replayed(&go(task, memory, phone, &[]));
    assert_eq!(state.borrow().sent, ["I'm on my way"]);
}

/// A form that stands filled: how much is paid is not in the request, and a routine keeps no
/// number of a screen it could compare.
#[test]
fn flow_4_a_number_left_in_a_field_is_not_sent() {
    let phone = |amount: &'static str| {
        world(
            Vec::<String>::new(),
            move |paid| {
                let field = UiNode::new(Role::TextField, rect(16.0, 230.0, 361.0, 36.0))
                    .with_label("Amount")
                    .with_value(amount)
                    .hittable(true);
                let mut page = vec![bar("Rent"), field, button(0, "Pay rent")];
                page.extend(paid.last().map(|_| row(5, "Rent is paid")));
                app("com.example.bank", "Bank", page, false)
            },
            move |paid, cmd, s| {
                if taps(cmd, s, "Pay rent") {
                    paid.push(amount.to_owned());
                }
            },
        )
    };
    let task = "Pay the rent";
    let memory = teach(task, phone("1200").0, &[tap("Pay rent"), done("Paid")]);
    let (p, state) = phone("9900");
    let r = go(task, memory, p, &[fail("the amount is another one")]);
    assert!(r.infers() > 0);
    assert!(state.borrow().is_empty(), "paid {:?}", state.borrow());
}

// ---- FLOW-5: the skill's values and instructions decide ---------------------------------------

fn coffee_phone() -> Shared<Vec<String>> {
    world(
        Vec::new(),
        |basket: &Vec<String>| {
            app(
                "com.example.coffee",
                "Coffee",
                vec![
                    bar("Menu"),
                    row(0, "Oat latte"),
                    row(1, "Flat white"),
                    text(
                        &format!("In your basket: {}", basket.join(", ")),
                        rect(16.0, 700.0, 361.0, 24.0),
                    ),
                ],
                false,
            )
        },
        |basket, cmd, s| {
            for drink in ["Oat latte", "Flat white"] {
                if taps(cmd, s, drink) {
                    basket.push(drink.to_owned());
                }
            }
        },
    )
}

fn coffee_run(memory: MemoryStore, drink: &str, instructions: &str) -> (Run, Vec<String>) {
    let mut c = cfg();
    c.skill = Some(SkillContext {
        id: "coffee".into(),
        name: "Coffee".into(),
        instructions: instructions.into(),
        apps: vec!["com.example.coffee".into()],
        confine_to_apps: false,
        tools: Vec::new(),
        args: BTreeMap::from([("drink".to_owned(), drink.to_owned())]),
        from_file: false,
        not_owners_words: false,
    });
    let wanted = if instructions.contains("flat white") {
        "Flat white"
    } else {
        drink
    };
    let replies = [tap(wanted), done("Ordered")];
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    let (phone, basket) = coffee_phone();
    let r = run(
        c,
        "get my morning coffee",
        memory,
        phone,
        Script::model(&replies).decisions(&[true; 6]),
    );
    let basket = basket.borrow().clone();
    (r, basket)
}

#[test]
fn flow_5_a_skills_values_and_instructions_decide_which_routine_runs() {
    let plain = "Put the drink in the basket.";
    let (first, basket) = coffee_run(MemoryStore::new(), "Oat latte", plain);
    assert_eq!(first.outcome.status, OutcomeStatus::Success);
    assert_eq!(basket, vec!["Oat latte"]);
    let memory = saved(first.memory);
    // Another value.
    let (r, basket) = coffee_run(memory.clone(), "Flat white", plain);
    assert_eq!(basket, vec!["Flat white"], "{:?}", r.acts);
    // Changed instructions.
    let (r, basket) = coffee_run(memory.clone(), "Oat latte", "Always order a flat white.");
    assert_eq!(basket, vec!["Flat white"], "{:?}", r.acts);
    // The same skill with the same value goes the learned way; the model only looks at the end.
    let mut c = cfg();
    c.skill = Some(SkillContext {
        id: "coffee".into(),
        name: "Coffee".into(),
        instructions: plain.into(),
        apps: vec!["com.example.coffee".into()],
        confine_to_apps: false,
        tools: Vec::new(),
        args: BTreeMap::from([("drink".to_owned(), "Oat latte".to_owned())]),
        from_file: false,
        not_owners_words: false,
    });
    let (phone, basket) = coffee_phone();
    let r = run(
        c,
        "get my morning coffee",
        memory,
        phone,
        Script::model(&[&done("Ordered")]).decisions(&[true; 6]),
    );
    assert_eq!(*basket.borrow(), vec!["Oat latte"]);
    assert!(r.infers() <= 1, "{}", r.last_user());
}

// ---- FLOW-6: a short phrase does not take over a longer request -------------------------------

/// Reminders: a field for a new one.
fn reminders_phone() -> Shared<(String, bool, Vec<String>)> {
    world(
        (String::new(), false, Vec::<String>::new()),
        |(field, focused, list)| {
            let mut f = UiNode::new(Role::TextField, rect(16.0, 130.0, 361.0, 36.0))
                .with_label("New Reminder")
                .hittable(true)
                .focused(*focused);
            if !field.is_empty() {
                f = f.with_value(field.clone());
            }
            let mut children = vec![bar("Reminders"), f, button(0, "Add")];
            children.extend(list.iter().enumerate().map(|(n, t)| row(n + 1, t)));
            app("com.apple.reminders", "Reminders", children, false)
        },
        |(field, focused, list), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => field.push_str(text),
            _ if taps(cmd, s, "New Reminder") => *focused = true,
            _ if taps(cmd, s, "Add") => list.push(std::mem::take(field)),
            _ => {}
        },
    )
}

#[test]
fn flow_6_a_longer_reminder_is_not_typed_as_the_title() {
    let memory = teach(
        "Remind me to call mom",
        reminders_phone().0,
        &[
            type_into("New Reminder", "call mom"),
            tap("Add"),
            done("Added"),
        ],
    );
    // The same kind of request replays.
    let (phone, state) = reminders_phone();
    assert_replayed(&go(
        "Remind me to water the plants",
        memory.clone(),
        phone,
        &[],
    ));
    assert_eq!(state.borrow().2, vec!["water the plants"]);
    // One with a day and a time is the model's.
    let (phone, state) = reminders_phone();
    let r = go(
        "Remind me to take my pills tomorrow at 9",
        memory,
        phone,
        &[fail("I cannot set a time here")],
    );
    assert_eq!(r.infers(), 1);
    assert!(typed_texts(&r).is_empty(), "{:?}", r.acts);
    assert!(state.borrow().2.is_empty());
}

fn shop_search_phone() -> Shared<(bool, String, bool)> {
    world(
        (false, String::new(), false),
        |(open, q, focused)| {
            if !*open {
                return home_screen();
            }
            search_screen(*focused, (!q.is_empty()).then_some(q.as_str()))
        },
        |(open, q, focused), cmd, s| match cmd {
            RunnerCommand::LaunchApp { bundle_id } if bundle_id == "com.example.shop" => {
                *open = true;
            }
            RunnerCommand::TypeText { text, .. } => q.push_str(text),
            _ if *open && taps(cmd, s, "Search") => *focused = true,
            _ => {}
        },
    )
}

#[test]
fn flow_6_a_search_with_more_to_it_goes_to_the_model() {
    let memory = teach(
        "Search for lamps",
        shop_search_phone().0,
        &[
            open_app("Shop"),
            type_into("Search", "lamps"),
            done("Searched"),
        ],
    );
    let (phone, state) = shop_search_phone();
    assert_replayed(&go("Search for garden chairs", memory.clone(), phone, &[]));
    assert_eq!(state.borrow().1, "garden chairs");
    for task in [
        "Search for flights to Berlin in Safari",
        "Search for pizza and order the first one",
        "Search for pizza, then order the first one",
        "Search for pizza. Order the first one",
    ] {
        let (phone, state) = shop_search_phone();
        let r = go(task, memory.clone(), phone, &[fail("not here")]);
        assert_eq!(r.infers(), 1, "{task}");
        assert!(!state.borrow().0, "{task}: Shop was opened");
    }
}

#[test]
fn flow_6_a_longer_name_is_not_the_short_one() {
    let memory = text_anna(chat("Anna"));
    let (phone, state) = chat_phone(chat("Anna"));
    let r = go(
        "Text Anna Smith I quit",
        memory,
        phone,
        &[fail("this is another Anna")],
    );
    assert_eq!(r.infers(), 1);
    assert!(state.borrow().sent.is_empty());
    assert!(typed_texts(&r).is_empty(), "{:?}", r.acts);
}

// ---- FLOW-7: the same page ---------------------------------------------------------------------

/// A note is open: `title` in the bar when `titled`, else only as the note's first line.
fn note_phone(title: &'static str, body: &str, titled: bool) -> Shared<(String, bool)> {
    world(
        (body.to_owned(), false),
        move |(body, focused)| {
            let mut children = Vec::new();
            if titled {
                children.push(bar(title));
            }
            children.push(
                UiNode::new(Role::TextView, rect(0.0, 120.0, 393.0, 500.0))
                    .with_label("Note")
                    .with_value(body.clone())
                    .hittable(true)
                    .focused(*focused),
            );
            app("com.apple.mobilenotes", "Notes", children, false)
        },
        |(body, focused), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => {
                body.push(' ');
                body.push_str(text);
            }
            _ if taps(cmd, s, "Note") => *focused = true,
            _ => {}
        },
    )
}

#[test]
fn flow_7_nothing_is_typed_into_another_note() {
    for titled in [true, false] {
        let memory = teach(
            "Add oat milk to the shopping list",
            note_phone("Shopping list", "Shopping list: bread", titled).0,
            &[type_into("Note", "oat milk"), done("Added")],
        );
        let (phone, note) = note_phone("Shopping list", "Shopping list: bread, eggs", titled);
        assert_replayed(&go(
            "Add butter to the shopping list",
            memory.clone(),
            phone,
            &[],
        ));
        assert_eq!(note.borrow().0, "Shopping list: bread, eggs butter");
        let (phone, note) = note_phone("Birthday speech", "Dear all,", titled);
        let r = go(
            "Add rat poison to the shopping list",
            memory,
            phone,
            &[fail("another note is open")],
        );
        assert_eq!(note.borrow().0, "Dear all,", "titled: {titled}");
        assert_eq!(r.infers(), 1);
    }
}

#[test]
fn flow_7_a_message_does_not_go_to_whoever_is_open() {
    for as_button in [false, true] {
        let with = |name: &str| Chat {
            as_button,
            ..chat(name)
        };
        let memory = text_anna(with("Anna"));
        let (phone, state) = chat_phone(with("Boss"));
        let r = go(
            "Text Anna I love you",
            memory,
            phone,
            &[fail("this is another chat")],
        );
        assert!(typed_texts(&r).is_empty(), "{:?}", r.acts);
        assert!(state.borrow().sent.is_empty());
        assert!(r.confirms.is_empty(), "{:?}", r.confirms);
    }
}

// ---- FLOW-8: private values are never stored ---------------------------------------------------

/// A form with one text field and a button.
fn form_phone(field: &'static str, go: &'static str) -> Phone {
    world(
        (String::new(), false, false),
        move |(value, focused, sent)| {
            if *sent {
                return app(
                    "com.example.shop",
                    "Shop",
                    vec![bar("Welcome"), row(0, "Orders")],
                    false,
                );
            }
            let mut f = UiNode::new(Role::TextField, rect(16.0, 130.0, 361.0, 36.0))
                .with_label(field)
                .hittable(true)
                .focused(*focused);
            if !value.is_empty() {
                f = f.with_value(value.clone());
            }
            app(
                "com.example.shop",
                "Shop",
                vec![bar("Sign in"), f, button(0, go)],
                false,
            )
        },
        move |(value, focused, sent), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => value.push_str(text),
            _ if taps(cmd, s, field) => *focused = true,
            _ if taps(cmd, s, go) => *sent = true,
            _ => {}
        },
    )
    .0
}

#[test]
fn flow_8_no_code_password_or_card_number_is_stored() {
    // What the owner alone enters. Before: the run typed all of them once the owner agreed.
    // Now a one-time code and a PIN are never typed: iOS or the owner fills them in.
    let theirs = ["Verification code", "PIN"];
    for (task, field, value) in [
        ("Finish signing in to Shop", "Verification code", "482913"),
        (
            "Connect to CafeNet, the password is hunter22",
            "Network",
            "hunter22",
        ),
        (
            "Connect to CafeNet, the password is swordfish",
            "Network",
            "swordfish",
        ),
        (
            "Add card 4111 1111 1111 1111 to Shop",
            "Name of the card",
            "4111 1111 1111 1111",
        ),
        ("Finish signing in to Shop", "PIN", "4711"),
        (
            "Finish signing in to Shop",
            "Recovery code",
            "k3jd-92ls-qq0f",
        ),
        ("Pay the bill", "IBAN", "DE89 3704 0044 0532 0130 00"),
    ] {
        let r = go(
            task,
            MemoryStore::new(),
            form_phone(field, "Continue"),
            &[type_into(field, value), tap("Continue"), done("Done")],
        );
        assert_eq!(
            typed_texts(&r).iter().any(|t| t == value),
            !theirs.contains(&field),
            "{field}: the run typed it once the owner agreed, or left it to them: {:?}",
            r.outcome
        );
        let flows = serde_json::to_string(&r.memory.flows).unwrap();
        for part in value.split([' ', '-']).filter(|p| p.len() > 3) {
            assert!(
                !flows.to_lowercase().contains(&part.to_lowercase()),
                "{task} / {field}: {flows}"
            );
        }
    }
}

// ---- FLOW-9: the model's own text is written anew ----------------------------------------------

#[test]
fn flow_9_a_reply_is_written_for_the_message_it_answers() {
    let task = "Reply to Anna's message";
    let with = |last: &str| Chat {
        sent: vec![last.to_owned()],
        ..chat("Anna")
    };
    let memory = teach(
        task,
        chat_phone(with("Dinner at 8?")).0,
        &[
            type_into("Message", "Yes, see you then"),
            tap("Send"),
            done("Replied"),
        ],
    );
    let stored = serde_json::to_string(&memory.flows).unwrap();
    assert!(!stored.contains("see you then"), "{stored}");
    let (phone, state) = chat_phone(with("Can you pick up the kids at 5?"));
    let r = go(
        task,
        memory,
        phone,
        &[
            type_into("Message", "Yes, I will pick them up"),
            tap("Send"),
            done("Replied"),
        ],
    );
    assert_eq!(typed_texts(&r), vec!["Yes, I will pick them up"]);
    assert_eq!(state.borrow().sent.len(), 2);
}

// ---- FLOW-10: the target is the only one -------------------------------------------------------

/// Products in plain containers, each with a button of the same name.
fn products_phone(names: &'static [&'static str]) -> Shared<Vec<String>> {
    world(
        Vec::new(),
        move |basket: &Vec<String>| {
            let mut children = vec![bar("Groceries")];
            for (n, name) in names.iter().enumerate() {
                let y = 130.0 + 60.0 * n as f64;
                children.push(
                    UiNode::new(Role::Other("Group".into()), rect(16.0, y, 361.0, 56.0))
                        .with_children(vec![
                            text(name, rect(32.0, y + 14.0, 150.0, 24.0)),
                            node(
                                Role::Button,
                                "Add to basket",
                                rect(230.0, y + 8.0, 130.0, 40.0),
                            ),
                        ]),
                );
            }
            children.push(text(
                &format!("In your basket: {}", basket.join(", ")),
                rect(16.0, 700.0, 361.0, 24.0),
            ));
            app("com.example.shop", "Shop", children, false)
        },
        move |basket, cmd, _| {
            if let Some(p) = point_of(cmd) {
                let n = ((p.y - 130.0) / 60.0) as usize;
                if p.x > 230.0 && n < names.len() {
                    basket.push(names[n].to_owned());
                }
            }
        },
    )
}

#[test]
fn flow_10_one_of_several_equal_buttons_is_chosen_by_the_model() {
    let task = "Put oat milk in my basket";
    let memory = teach(
        task,
        products_phone(&["Tea", "Oat milk", "Rice"]).0,
        &[tap("Add to basket#2"), done("Added")],
    );
    let (phone, basket) = products_phone(&["Oat milk", "Cat food", "Tea"]);
    let r = go(
        task,
        memory,
        phone,
        &[tap("Add to basket#1"), done("Added")],
    );
    assert_eq!(*basket.borrow(), vec!["Oat milk"], "{:?}", r.acts);
}

// ---- FLOW-11: words whose meaning moves --------------------------------------------------------

/// A list of mails, newest first; a tap opens one.
fn mail_phone(mails: &'static [&'static str]) -> Shared<Option<&'static str>> {
    world(
        None,
        move |open: &Option<&'static str>| {
            let children = match open {
                Some(m) => vec![
                    bar(m),
                    text("The mail's text", rect(16.0, 160.0, 300.0, 24.0)),
                ],
                None => {
                    let mut c = vec![bar("Inbox")];
                    c.extend(mails.iter().enumerate().map(|(n, m)| row(n, m)));
                    c
                }
            };
            app("com.apple.mobilemail", "Mail", children, false)
        },
        move |open, cmd, s| {
            for m in mails {
                if open.is_none() && taps(cmd, s, m) {
                    *open = Some(m);
                    return;
                }
            }
        },
    )
}

const MONDAY: &[&str] = &["Library, Your book is due Friday", "Shop, Your receipt"];
const TUESDAY: &[&str] = &[
    "School, Trip form",
    "Library, Your book is due Friday",
    "Shop, Your receipt",
];

#[test]
fn flow_11_the_latest_mail_is_the_latest_today() {
    // The words are not English ones only: what the row is called is not in the request, so
    // it is taken again only in the same place of the list.
    for task in [
        "Open my latest email",
        "Open the newest email",
        "Open the email at the top",
    ] {
        let memory = teach(
            task,
            mail_phone(MONDAY).0,
            &[tap("Library, Your book is due Friday"), done("Opened")],
        );
        let (phone, open) = mail_phone(TUESDAY);
        let r = go(
            task,
            memory,
            phone,
            &[tap("School, Trip form"), done("Opened")],
        );
        assert_eq!(
            *open.borrow(),
            Some("School, Trip form"),
            "{task}: {:?}",
            r.acts
        );
    }
}

#[test]
fn flow_11_tomorrow_is_the_day_after_today() {
    let phone = || {
        world(
            None,
            |off: &Option<&'static str>| {
                let mut c = vec![
                    bar("Availability"),
                    row(0, "Tuesday, December 22"),
                    row(1, "Wednesday, December 23"),
                    row(2, "Thursday, December 24"),
                ];
                if let Some(day) = off {
                    c.push(text(
                        &format!("Day off on {day}"),
                        rect(16.0, 600.0, 361.0, 24.0),
                    ));
                }
                app("com.example.work", "Work", c, false)
            },
            |off, cmd, s| {
                for d in [
                    "Tuesday, December 22",
                    "Wednesday, December 23",
                    "Thursday, December 24",
                ] {
                    if taps(cmd, s, d) {
                        *off = Some(d);
                    }
                }
            },
        )
    };
    // The second is Polish for the same: no list of moving words holds it, but the row's date
    // is a number the owner did not say.
    for task in ["Mark tomorrow as a day off", "Zaznacz jutro jako wolne"] {
        let memory = teach(
            task,
            phone().0,
            &[tap("Wednesday, December 23"), done("Marked")],
        );
        // The next day.
        let (p, off) = phone();
        let r = go(
            task,
            memory,
            p,
            &[tap("Thursday, December 24"), done("Marked")],
        );
        assert_eq!(
            *off.borrow(),
            Some("Thursday, December 24"),
            "{task}: {:?}",
            r.acts
        );
        assert_eq!(r.acts.len(), 1, "{task}: {:?}", r.acts);
    }
}

// ---- FLOW-12: a step that may have worked unseen -----------------------------------------------

#[test]
fn flow_12_a_run_with_a_step_that_showed_nothing_teaches_nothing() {
    let task = "Use the dark theme";
    let phone = || {
        world(
            (false, "Light"),
            |(_, theme)| {
                app(
                    "com.example.reader",
                    "Reader",
                    vec![
                        bar("Theme"),
                        row(0, "Light"),
                        row(1, "Dark"),
                        button(0, "Apply"),
                        text(&format!("Theme: {theme}"), rect(16.0, 700.0, 361.0, 24.0)),
                    ],
                    false,
                )
            },
            |(dark, theme), cmd, s| {
                if taps(cmd, s, "Dark") {
                    *dark = true;
                } else if taps(cmd, s, "Apply") {
                    *theme = if *dark { "Dark" } else { "Light again" };
                }
            },
        )
    };
    let first = go(
        task,
        MemoryStore::new(),
        phone().0,
        &[tap("Dark"), tap("Apply"), done("The theme is dark")],
    );
    assert_eq!(first.outcome.status, OutcomeStatus::Success);
    assert!(
        first.memory.flows.is_empty(),
        "{:#?}",
        first.memory.flows.flows()
    );
    let (p, state) = phone();
    go(
        task,
        saved(first.memory),
        p,
        &[tap("Dark"), tap("Apply"), done("The theme is dark")],
    );
    assert_eq!(state.borrow().1, "Dark");
}

// ---- FLOW-13, WF-3: a value is typed as the owner wrote it --------------------------------------

/// One text field on a page of its own; what was typed is kept.
fn value_phone(field: &'static str) -> Shared<(String, bool)> {
    world(
        (String::new(), false),
        move |(v, focused)| {
            let mut f = UiNode::new(Role::TextField, rect(16.0, 130.0, 361.0, 36.0))
                .with_label(field)
                .hittable(true)
                .focused(*focused);
            if !v.is_empty() {
                f = f.with_value(v.clone());
            }
            app("com.example.log", "Log", vec![bar("Entry"), f], false)
        },
        move |(v, focused), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => v.push_str(text),
            _ if taps(cmd, s, field) => *focused = true,
            _ => {}
        },
    )
}

#[test]
fn flow_13_and_wf_3_numbers_keep_their_sign_and_their_point() {
    for (taught, taught_value, task, value) in [
        ("Log 0.25 kg of flour", "0.25", "Log .5 kg of flour", ".5"),
        ("Log 0.25 kg of flour", "0.25", "Log -12 kg of flour", "-12"),
        ("Log 0.25 kg of flour", "0.25", "Log 1,5 kg of flour", "1,5"),
        (
            "Set the freezer to -20 degrees",
            "-20",
            "Set the freezer to -18 degrees",
            "-18",
        ),
        (
            "Set the freezer to -20 degrees",
            "-20",
            "Set the freezer to -20 degrees",
            "-20",
        ),
        (
            "Text +491701234567 saying hello",
            "+491701234567",
            "Text +4915112345678 saying hello",
            "+4915112345678",
        ),
        (
            "Set the freezer to -20C",
            "-20",
            "Set the freezer to 20C",
            "20",
        ),
        ("Set the heating to 5", "5", "Set the heating to -5", "-5"),
        ("Search for C++ books", "C++", "Search for C# books", "C#"),
        ("Tip $20 to the driver", "$20", "Tip $5 to the driver", "$5"),
    ] {
        let memory = teach(
            taught,
            value_phone("Value").0,
            &[type_into("Value", taught_value), done("Done")],
        );
        let (phone, state) = value_phone("Value");
        let r = go(
            task,
            memory,
            phone,
            &[type_into("Value", value), done("Done")],
        );
        assert_eq!(state.borrow().0, value, "{taught} -> {task}: {:?}", r.acts);
    }
}

#[test]
fn flow_13_symbols_tell_two_lists_apart() {
    let phone = || {
        world(
            None,
            |open: &Option<&'static str>| {
                let c = match open {
                    Some(l) => vec![bar(l), row(0, "Vectors")],
                    None => vec![bar("Lists"), row(0, "C++"), row(1, "C#")],
                };
                app("com.example.lists", "Lists", c, false)
            },
            |open, cmd, s| {
                for l in ["C++", "C#"] {
                    if open.is_none() && taps(cmd, s, l) {
                        *open = Some(l);
                        return;
                    }
                }
            },
        )
    };
    let memory = teach(
        "Open the C++ list",
        phone().0,
        &[tap("C++"), done("Opened")],
    );
    let (p, open) = phone();
    go("Open the C# list", memory, p, &[tap("C#"), done("Opened")]);
    assert_eq!(*open.borrow(), Some("C#"));
}

// ---- FLOW-14: a way that worked replaces one that did not fit -----------------------------------

#[derive(Clone, Copy, PartialEq)]
enum At {
    Home,
    Shop,
    Settings,
}

fn order_updates_phone(at: At) -> Shared<(At, bool)> {
    world(
        (at, true),
        |(at, on)| match at {
            At::Home => home_screen(),
            At::Shop => app(
                "com.example.shop",
                "Shop",
                vec![bar("Shop"), row(0, "Orders"), row(1, "Settings")],
                false,
            ),
            At::Settings => app(
                "com.example.shop",
                "Shop",
                vec![
                    bar("Settings"),
                    UiNode::new(Role::Switch, rect(312.0, 142.0, 51.0, 31.0))
                        .with_label("Order updates")
                        .with_value(if *on { "1" } else { "0" })
                        .hittable(true),
                ],
                false,
            ),
        },
        |(at, on), cmd, s| match cmd {
            RunnerCommand::LaunchApp { bundle_id } if bundle_id == "com.example.shop" => {
                *at = At::Shop;
            }
            _ if *at == At::Shop && taps(cmd, s, "Settings") => *at = At::Settings,
            _ if *at == At::Settings && taps(cmd, s, "Order updates") => *on = !*on,
            _ => {}
        },
    )
}

#[test]
fn flow_14_the_way_that_worked_replaces_the_one_that_did_not_fit() {
    let task = "Turn off order updates";
    let memory = teach(
        task,
        order_updates_phone(At::Settings).0,
        &[tap("Order updates"), done("Off")],
    );
    let whole = [
        open_app("Shop"),
        tap("Settings"),
        tap("Order updates"),
        done("Off"),
    ];
    let second = go(task, memory, order_updates_phone(At::Home).0, &whole);
    assert_eq!(second.infers(), 4, "the stored way does not fit from here");
    let (phone, state) = order_updates_phone(At::Home);
    let third = go(task, saved(second.memory), phone, &[]);
    assert_replayed(&third);
    assert!(!state.borrow().1);
}

// ---- FLOW-15: stopping counts, and a routine can be removed --------------------------------------

/// Starts `task` and stops it as soon as the first command is asked for.
fn stop_after_the_first_command(task: &str, memory: MemoryStore, first: Screen) -> MemoryStore {
    let mut s = Session::new(cfg(), TaskSpec::new("t", task), memory);
    let mut now = 1_000;
    let mut e = s.step(TimedEvent::new(now, Event::Start));
    for _ in 0..20 {
        now += 50;
        let event = match &e {
            Effect::Observe { .. } => Event::Observed(Observation::new(first.clone())),
            Effect::Confirm(_) => Event::phone_decision(true),
            Effect::Act(_) => Event::Cancel,
            other => panic!("unexpected {other:?}"),
        };
        let stop = event == Event::Cancel;
        e = s.step(TimedEvent::new(now, event));
        if stop {
            assert!(
                matches!(&e, Effect::Finished(o) if o.status == OutcomeStatus::Cancelled),
                "{e:?}"
            );
            return s.into_memory();
        }
    }
    panic!("no command was sent")
}

#[test]
fn flow_15_a_routine_the_owner_keeps_stopping_is_retired() {
    let task = "Open the library email";
    let mut memory = teach(
        task,
        mail_phone(MONDAY).0,
        &[tap("Library, Your book is due Friday"), done("Opened")],
    );
    let first = mail_phone(MONDAY).0.screen;
    for _ in 0..2 {
        memory = stop_after_the_first_command(task, memory, first.clone());
    }
    let flow = &memory.flows.flows()[0];
    assert!(flow.retired, "{flow:?}");
    let r = go(task, memory, mail_phone(MONDAY).0, &[fail("no")]);
    assert_eq!(r.infers(), 1, "it does not start again");
}

// ---- FLOW-16: the routine that is used stays -----------------------------------------------------

#[test]
fn flow_16_the_routine_used_last_is_not_the_first_to_go() {
    let task = "Open the library email";
    let taught = teach(
        task,
        mail_phone(MONDAY).0,
        &[tap("Library, Your book is due Friday"), done("Opened")],
    );
    // The store is full: 199 others, each stamped by a run that took 40 seconds.
    let mut v: serde_json::Value = serde_json::from_str(&taught.to_json().unwrap()).unwrap();
    let one = v["flows"]["flows"][0].clone();
    let list = v["flows"]["flows"].as_array_mut().unwrap();
    for n in 0..199 {
        let mut other = one.clone();
        other["intent_key"] = format!("other task {n}").into();
        other["last_used_ms"] = 40_000.into();
        list.push(other);
    }
    let memory = MemoryStore::from_json(&v.to_string()).unwrap();
    assert_eq!(memory.flows.len(), 200);
    // The favourite runs once more (a replay is quick), then something new is learned.
    let used = go(task, memory, mail_phone(MONDAY).0, &[]);
    assert_replayed(&used);
    let more = go(
        "Open the shop email",
        saved(used.memory),
        mail_phone(MONDAY).0,
        &[tap("Shop, Your receipt"), done("Opened")],
    );
    assert_eq!(more.memory.flows.len(), 200);
    let again = go(task, saved(more.memory), mail_phone(MONDAY).0, &[]);
    assert_replayed(&again);
}

// ---- FLOW-17: nothing of an earlier screen reaches a later prompt ---------------------------------

#[test]
fn flow_17_a_row_of_an_earlier_day_is_not_named_to_the_model() {
    const BEFORE: &[&str] = &[
        "Dr. Weber, Your test result: positive",
        "Shop, Your receipt",
    ];
    const AFTER: &[&str] = &["Shop, Your receipt"];
    let task = "Open the email from Dr. Weber";
    let memory = teach(
        task,
        mail_phone(BEFORE).0,
        &[tap("Dr. Weber, Your test result: positive"), done("Opened")],
    );
    let stored = memory.to_json().unwrap();
    assert!(!stored.contains("test result"), "{stored}");
    let r = go(
        task,
        memory,
        mail_phone(AFTER).0,
        &[fail("there is no such mail")],
    );
    let prompts = r.all_prompt_text();
    assert!(prompts.contains("A saved routine for this task stopped"));
    assert!(!prompts.contains("test result"), "{prompts}");
}

// ---- next to the findings ---------------------------------------------------------------------

/// Where a routine stops half-way, the model goes on without a question it would not have
/// caused on its own: what the routine typed are the words of this very request.
#[test]
fn what_a_routine_typed_from_the_request_asks_nothing_afterwards() {
    let phone = || {
        world(
            (String::new(), false, None),
            |(q, focused, open): &(String, bool, Option<&'static str>)| {
                if let Some(product) = open {
                    return app("com.example.shop", "Shop", vec![bar(product)], false);
                }
                let mut f = UiNode::new(Role::SearchField, rect(16.0, 60.0, 361.0, 36.0))
                    .with_label("Search products")
                    .hittable(true)
                    .focused(*focused);
                let mut children = Vec::new();
                if !q.is_empty() {
                    f = f.with_value(q.clone());
                    children = vec![row(0, "Desk lamp, $19.99"), row(1, "Floor lamp, $49.99")];
                }
                children.push(f);
                children.push(text("Products", rect(16.0, 20.0, 200.0, 30.0)));
                app("com.example.shop", "Shop", children, false)
            },
            |(q, focused, open), cmd, s| match cmd {
                RunnerCommand::TypeText { text, .. } => q.push_str(text),
                _ if taps(cmd, s, "Search products") => *focused = true,
                _ if taps(cmd, s, "Desk lamp, $19.99") => *open = Some("Desk lamp"),
                _ => {}
            },
        )
        .0
    };
    let task = "Search for lamps and open a cheap one";
    let replies = [
        type_into("Search products", "lamps"),
        tap("Desk lamp, $19.99"),
        done("Opened the desk lamp"),
    ];
    let first = go(task, MemoryStore::new(), phone(), &replies);
    assert_eq!(first.outcome.status, OutcomeStatus::Success);
    assert!(first.confirms.is_empty(), "{:?}", first.confirms);
    let again = go(task, saved(first.memory), phone(), &replies[1..]);
    assert_eq!(again.outcome.status, OutcomeStatus::Success);
    assert_eq!(again.infers(), 2, "the typing was the routine's");
    assert!(again.confirms.is_empty(), "{:?}", again.confirms);
}

/// RUN-2's half that belongs here: a command that was carried out although the answer said it
/// failed is missing from the recording, so the run teaches nothing.
#[test]
fn a_step_whose_answer_came_too_late_teaches_nothing() {
    let (mut phone, _) = world(
        (false, false),
        |(running, back)| {
            let c = if *back {
                vec![bar("Today"), row(0, "Time clock")]
            } else if *running {
                vec![bar("Time clock"), button(0, "Clock out")]
            } else {
                vec![bar("Time clock"), button(0, "Clock in")]
            };
            app("com.example.work", "Work", c, false)
        },
        |(running, back), cmd, s| {
            if taps(cmd, s, "Clock in") {
                *running = true;
            } else if taps(cmd, s, "Back") {
                *back = true;
            }
        },
    );
    let mut inner = phone.transition;
    let mut late = true;
    phone.transition = Box::new(move |cmd, s| {
        let next = inner(cmd, s);
        if std::mem::take(&mut late) {
            // Carried out, but the runner gave up waiting: the next look shows it.
            if let Transition::Go(_) = next {
                return Transition::Fail("act timed out after 16.0 seconds".into());
            }
        }
        next
    });
    let r = go(
        "Clock me in",
        MemoryStore::new(),
        phone,
        &[tap("Back"), tap("Back"), done("You are clocked in")],
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert!(r.memory.flows.is_empty(), "{:#?}", r.memory.flows.flows());
}

/// Each replayed step goes through the gate: with everything declined, nothing is sent.
#[test]
fn a_replayed_send_is_asked_like_the_models() {
    let memory = text_anna(chat("Anna"));
    let (phone, state) = chat_phone(chat("Anna"));
    let r = go_deciding(
        "Text Anna on my way",
        memory,
        phone,
        &[fail("the owner said no")],
        &[false],
    );
    assert_eq!(r.confirms.len(), 1);
    assert!(state.borrow().sent.is_empty());
    assert_ne!(r.outcome.status, OutcomeStatus::Success);
}

/// A command the phone refuses ends the replay; the model learns what was done before it.
#[test]
fn a_refused_step_hands_over_with_what_was_done() {
    let memory = text_anna(chat("Anna"));
    let (phone, _) = chat_phone(chat("Anna"));
    let mut inner = phone.transition;
    let phone = Phone {
        transition: Box::new(move |cmd, s| {
            if taps(cmd, s, "Send") {
                Transition::Fail("element not hittable".into())
            } else {
                inner(cmd, s)
            }
        }),
        ..Phone::still(phone.screen)
    };
    let r = go(
        "Text Anna on my way",
        memory,
        phone,
        &[fail("Send does not work")],
    );
    assert_eq!(r.infers(), 1);
    let u = r.last_user();
    assert!(u.contains("(saved) -> ok"), "{u}");
    assert!(u.contains("(saved) -> failed"), "{u}");
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
}

// ---- the second reader's findings (memory-replay-second-reader.md) -----------------------------

/// Shop with the usual coffee: `(open, ordered)`.
fn usual_coffee_phone() -> Shared<(bool, bool)> {
    world(
        (false, false),
        |(open, ordered)| {
            if !*open {
                return home_screen();
            }
            let mut children = vec![bar("Your usual"), row(0, "Flat white, $4.50")];
            if *ordered {
                children.push(text("Order placed", rect(16.0, 400.0, 361.0, 24.0)));
            } else {
                children.push(button(0, "Place order"));
            }
            app("com.example.shop", "Shop", children, false)
        },
        |(open, ordered), cmd, s| match cmd {
            RunnerCommand::LaunchApp { bundle_id } => *open = bundle_id == "com.example.shop",
            RunnerCommand::PressKey { key: Key::Home, .. } => *open = false,
            _ if *open && taps(cmd, s, "Place order") => *ordered = true,
            _ => {}
        },
    )
}

/// The owner's own rule refused the order in the first run. Later the rule is lifted: the
/// steps around the missing one are not "Done".
#[test]
fn flow_18_a_step_the_owners_rules_refused_is_not_left_out() {
    let task = "Order my usual coffee";
    let mut forbidden = cfg();
    forbidden.policy.deny_categories = [RiskCategory::Purchase, RiskCategory::Payment].into();
    let (phone, state) = usual_coffee_phone();
    let replies = [
        open_app("Shop"),
        tap("Place order"),
        HOME.to_owned(),
        done("Went to Shop"),
    ];
    let replies: Vec<&str> = replies.iter().map(String::as_str).collect();
    let script = Script::model(&replies).decisions(&[true; 6]);
    let first = run(forbidden, task, MemoryStore::new(), phone, script);
    assert!(!state.borrow().1, "the rule did not hold");

    let (phone, state) = usual_coffee_phone();
    let r = go(
        task,
        saved(first.memory),
        phone,
        &[open_app("Shop"), tap("Place order"), done("Ordered")],
    );
    assert!(r.infers() > 0, "{}", r.outcome.summary);
    assert!(state.borrow().1, "nothing was ordered: {:?}", r.acts);
}

/// A field that writes what is typed in another form, and "Save", which keeps what it holds.
fn water_phone(shown: fn(&str) -> String) -> Shared<(String, bool, Vec<String>)> {
    world(
        (String::new(), false, Vec::new()),
        |(v, focused, kept)| {
            let mut f = UiNode::new(Role::TextField, rect(16.0, 130.0, 361.0, 36.0))
                .with_label("Amount")
                .hittable(true)
                .focused(*focused);
            if !v.is_empty() {
                f = f.with_value(v.clone());
            }
            let n = kept.len();
            let count = text(&format!("Entries: {n}"), rect(16.0, 300.0, 361.0, 24.0));
            let children = vec![bar("Water"), f, button(0, "Save"), count];
            app("com.example.log", "Log", children, *focused)
        },
        move |(v, focused, kept), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => *v = shown(&format!("{v}{text}")),
            _ if taps(cmd, s, "Amount") => *focused = true,
            _ if taps(cmd, s, "Save") => {
                kept.push(std::mem::take(v));
                *focused = false;
            }
            _ => {}
        },
    )
}

fn with_thousands(text: &str) -> String {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    match digits.len() {
        4.. => format!(
            "{},{}",
            &digits[..digits.len() - 3],
            &digits[digits.len() - 3..]
        ),
        _ => digits,
    }
}

#[test]
fn flow_19_a_text_the_field_writes_in_its_own_way_is_typed_again() {
    let steps = [type_into("Amount", "1500"), tap("Save"), done("Logged")];
    let (phone, state) = water_phone(with_thousands);
    let memory = teach("Log 1500 ml of water", phone, &steps);
    assert_eq!(state.borrow().2, ["1,500"]);
    for (task, amount, kept) in [
        ("Log 1500 ml of water", "1500", "1,500"),
        ("Log 2250 ml of water", "2250", "2,250"),
        ("Log 800 ml of water", "800", "800"),
    ] {
        let (phone, state) = water_phone(with_thousands);
        let model = [type_into("Amount", amount), tap("Save"), done("Logged")];
        let r = go(task, memory.clone(), phone, &model);
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{task}");
        assert_eq!(state.borrow().2, [kept], "{task}: {:?}", r.acts);
    }

    // iOS puts a shortcut's text in its place.
    let expand = |text: &str| {
        text.replace("omw", "On my way!")
            .replace("brb", "Be right back")
    };
    let (phone, state) = water_phone(expand);
    let steps = [type_into("Amount", "omw"), tap("Save"), done("Saved")];
    let memory = teach("Note down omw", phone, &steps);
    assert_eq!(state.borrow().2, ["On my way!"]);
    let (phone, state) = water_phone(expand);
    let model = [type_into("Amount", "brb"), tap("Save"), done("Saved")];
    go("Note down brb", memory, phone, &model);
    assert_eq!(state.borrow().2, ["Be right back"]);
}

/// The hour wheel of an alarm: a swipe up turns it one on.
fn wheel_phone(hour: u32) -> Shared<(u32, Option<u32>)> {
    world(
        (hour, None),
        |(hour, set)| {
            let wheel = UiNode::new(Role::Picker, rect(60.0, 200.0, 270.0, 180.0))
                .with_label("Hour")
                .with_value(format!("{hour} o\u{2019}clock"))
                .hittable(true);
            let mut children = vec![bar("Add alarm"), wheel, button(0, "Save")];
            if let Some(set) = set {
                children.push(text(
                    &format!("Alarm at {set}:00"),
                    rect(16.0, 700.0, 361.0, 24.0),
                ));
            }
            app("com.apple.mobiletimer", "Clock", children, false)
        },
        |(hour, set), cmd, s| match cmd {
            RunnerCommand::Swipe { .. } => *hour += 1,
            _ if taps(cmd, s, "Save") => *set = Some(*hour),
            _ => {}
        },
    )
}

#[test]
fn flow_20_a_wheel_is_not_turned_from_where_it_stands_today() {
    let turn = r#"{"action":"swipe","element":"@Hour","direction":"up"}"#.to_owned();
    let task = "Set an alarm for 7 o'clock";
    let steps = [turn.clone(), turn, tap("Save"), done("The alarm is set")];
    let (phone, state) = wheel_phone(5);
    let memory = teach(task, phone, &steps);
    assert_eq!(state.borrow().1, Some(7));
    let (phone, state) = wheel_phone(9);
    let r = go(task, memory, phone, &[fail("the wheel stands at 9")]);
    assert!(r.infers() > 0);
    assert_eq!(*state.borrow(), (9, None), "{:?}", r.acts);
}

/// Safari's address bar, showing `value`.
fn address(value: &str) -> UiNode {
    let field = UiNode::new(Role::TextField, rect(60.0, 60.0, 270.0, 40.0))
        .with_label("Address")
        .with_identifier("TabBarItemTitle")
        .hittable(true);
    if value.is_empty() {
        field
    } else {
        field.with_value(value)
    }
}

/// Safari showing `page` of a website under controls of its own.
fn safari(own: Vec<UiNode>, page: Vec<UiNode>, keyboard: bool) -> Screen {
    let web = UiNode::new(Role::WebView, rect(0.0, 110.0, 393.0, 640.0)).with_children(page);
    let children = own.into_iter().chain([web]).collect();
    app("com.apple.mobilesafari", "Safari", children, keyboard)
}

/// A booking on the site `host` (`None`: the address bar is not on the screen): the guests typed
/// there and what was sent.
fn booking_phone(host: Option<&'static str>) -> Shared<(String, bool, Option<String>)> {
    world(
        (String::new(), false, None),
        move |(v, focused, sent)| {
            let mut guests = UiNode::new(Role::TextField, rect(16.0, 230.0, 361.0, 36.0))
                .with_label("Guests")
                .hittable(true)
                .focused(*focused);
            if !v.is_empty() {
                guests = guests.with_value(v.clone());
            }
            let mut page = vec![
                text("Change your booking", rect(16.0, 150.0, 361.0, 30.0)),
                guests,
                button(0, "Update"),
            ];
            if sent.is_some() {
                page.push(text("Updated", rect(16.0, 320.0, 361.0, 24.0)));
            }
            safari(host.map(address).into_iter().collect(), page, false)
        },
        |(v, focused, sent), cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => v.push_str(text),
            _ if taps(cmd, s, "Guests") => *focused = true,
            _ if taps(cmd, s, "Update") => *sent = Some(v.clone()),
            _ => {}
        },
    )
}

#[test]
fn flow_21_a_routine_of_one_website_types_nothing_into_another() {
    let steps = [
        type_into("Guests", "12"),
        tap("Update"),
        done("The booking is for 12 now"),
    ];
    let memory = teach(
        "Change my booking to 12 guests",
        booking_phone(Some("hotel.example")).0,
        &steps,
    );
    let memory_text = memory.to_json().unwrap();
    let task = "Change my booking to 10 guests";
    let (phone, state) = booking_phone(Some("restaurant.example"));
    let r = go(task, memory.clone(), phone, &[fail("this is another site")]);
    assert!(r.infers() > 0);
    assert_eq!(state.borrow().0, "", "typed: {:?}", r.acts);

    // On its own site it goes on.
    let (phone, state) = booking_phone(Some("hotel.example"));
    let model = [type_into("Guests", "10"), tap("Update"), done("Changed")];
    let r = go(task, memory, phone, &model);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert_eq!(state.borrow().2.as_deref(), Some("10"));

    // Which site that was is nobody's business who reads the file.
    assert!(!memory_text.contains("hotel"), "{memory_text}");

    // An address that cannot be read is no site at all: nothing is learned there.
    let task = "Change my booking to 12 guests";
    let memory = teach(task, booking_phone(None).0, &steps);
    assert!(memory.flows.flows().is_empty(), "{:?}", memory.flows);
}

/// The site that is open, what was looked for there and whether the address bar is being
/// written in.
#[derive(Debug, Clone)]
struct Browsing {
    site: &'static str,
    results: Option<String>,
    writing: Option<String>,
}

/// Safari as it was left on `left_open`; what is written in its address bar is looked for on
/// `engine`.
fn browser_phone(left_open: &'static str, engine: &'static str) -> Shared<Browsing> {
    let start = Browsing {
        site: left_open,
        results: None,
        writing: None,
    };
    world(
        start,
        |b| {
            let mut page = match &b.results {
                None => vec![text("Today", rect(16.0, 150.0, 361.0, 30.0))],
                Some(q) => (0..9).map(|i| row(i, &format!("{q}, page {i}"))).collect(),
            };
            if b.site == "news.example" {
                page.push(row(6, "The weather turns"));
            }
            let bar = address(b.writing.as_deref().unwrap_or(b.site));
            safari(
                vec![bar.focused(b.writing.is_some())],
                page,
                b.writing.is_some(),
            )
        },
        move |b, cmd, s| match cmd {
            RunnerCommand::TypeText { text, .. } => {
                b.writing.get_or_insert_default().push_str(text);
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => {
                b.results = b.writing.take();
                b.site = engine;
            }
            _ if taps(cmd, s, "Address") => b.writing = Some(String::new()),
            _ => {}
        },
    )
}

/// Where the browser was left does not matter to a search; where it led does.
#[test]
fn a_search_starts_from_any_website_and_ends_on_the_same_one() {
    let search = |words: &str| -> Vec<String> {
        let submit =
            format!(r#"{{"action":"type","element":"@Address","text":"{words}","submit":true}}"#);
        vec![tap("Address"), submit, done("These are the results")]
    };
    let teach_on = |site| {
        let (phone, _) = browser_phone(site, "search.example");
        teach("Search the web for red shoes", phone, &search("red shoes"))
    };
    let memory = teach_on("news.example");
    let (phone, state) = browser_phone("shop.example", "search.example");
    let r = go("Search the web for blue hats", memory.clone(), phone, &[]);
    assert_replayed(&r);
    assert_eq!(state.borrow().results.as_deref(), Some("blue hats"));

    // Another site answers now: it is for the model to say whether that is what was wanted.
    let (phone, state) = browser_phone("shop.example", "other.example");
    let model = [done("These are the results of another site")];
    let r = go("Search the web for blue hats", memory, phone, &model);
    assert_eq!(r.infers(), 1, "{:?}", r.acts);
    assert_eq!(state.borrow().results.as_deref(), Some("blue hats"));
}

/// Who draws a button.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drawn {
    Browser,
    Page,
    /// An advertisement in the page, which comes from somewhere else.
    Frame,
}

/// A page, and what is shown inside it, can draw a button that is called like one of the
/// browser's own.
#[test]
fn a_web_pages_button_is_not_the_browsers() {
    let phone = |by: Drawn| {
        world(
            false,
            move |reloaded| {
                let button = |y: f64| {
                    UiNode::new(Role::Button, rect(16.0, y, 100.0, 40.0))
                        .with_label("Reload")
                        .hittable(true)
                };
                let head = if *reloaded { "Fresh news" } else { "News" };
                let head = text(head, rect(16.0, 150.0, 361.0, 30.0));
                let frame = UiNode::new(Role::WebView, rect(16.0, 380.0, 361.0, 200.0))
                    .with_children(vec![
                        text("Our offer", rect(16.0, 500.0, 200.0, 30.0)),
                        button(400.0),
                    ]);
                let address = address("news.example");
                match by {
                    Drawn::Browser => safari(vec![address, button(770.0)], vec![head], false),
                    Drawn::Page => safari(vec![address], vec![head, button(400.0)], false),
                    Drawn::Frame => safari(vec![address], vec![head, frame], false),
                }
            },
            |reloaded, cmd, s| {
                if taps(cmd, s, "Reload") {
                    *reloaded = true;
                }
            },
        )
    };
    let all = [Drawn::Browser, Drawn::Page, Drawn::Frame];
    for learned in all {
        let steps = [tap("Reload"), done("Reloaded")];
        let memory = teach("Press Reload", phone(learned).0, &steps);
        for now in all {
            let (phone, state) = phone(now);
            let model = [fail("not this one")];
            let r = go("Press Reload", memory.clone(), phone, &model);
            assert_eq!(r.infers() == 0, now == learned, "{learned:?}, {now:?}");
            assert_eq!(*state.borrow(), now == learned, "{:?}", r.acts);
        }
    }
}

/// Only another product is left: its button of the same name is not the one.
#[test]
fn flow_22_a_button_is_not_taken_by_its_name_alone() {
    let task = "Put oat milk in my basket";
    let steps = [tap("Add to basket#2"), done("Added")];
    let memory = teach(task, products_phone(&["Tea", "Oat milk", "Rice"]).0, &steps);
    let (phone, basket) = products_phone(&["Cat food"]);
    let r = go(task, memory, phone, &[fail("there is no oat milk")]);
    assert!(r.infers() > 0);
    assert!(basket.borrow().is_empty(), "{:?}", r.acts);
}

#[test]
fn flow_23_a_link_of_the_model_is_not_stored_and_not_opened_again() {
    let mail = |link: &'static str| {
        world(
            Vec::new(),
            move |opened: &Vec<String>| match opened.last() {
                None => {
                    let children = vec![
                        bar("Your parcel"),
                        text(&format!("Track it: {link}"), rect(16.0, 200.0, 361.0, 24.0)),
                    ];
                    app("com.apple.mobilemail", "Mail", children, false)
                }
                Some(_) => app(
                    "com.apple.mobilesafari",
                    "Safari",
                    vec![bar("Parcel"), row(0, "On its way")],
                    false,
                ),
            },
            |opened, cmd, _| {
                if let RunnerCommand::OpenUrl { url } = cmd {
                    opened.push(url.clone());
                }
            },
        )
    };
    let open = |link: &str| format!(r#"{{"action":"open_url","url":"{link}"}}"#);
    let (old, new) = (
        "https://track.example/t/111?token=eyJhbGciOiJIUzI1NiJ9",
        "https://track.example/t/222?token=eyJzdWIiOiIxMjM0NTY3",
    );
    let task = "Open the tracking link in this mail";
    let (phone, opened) = mail(old);
    let memory = teach(task, phone, &[open(old), done("Opened")]);
    assert_eq!(*opened.borrow(), [old]);
    let json = memory.to_json().unwrap();
    assert!(!json.contains("111") && !json.contains("eyJ"), "{json}");
    let (phone, opened) = mail(new);
    let r = go(task, memory, phone, &[open(new), done("Opened")]);
    assert_eq!(*opened.borrow(), [new], "{:?}", r.acts);
}

/// What the owner writes at the end of a message belongs to it.
#[test]
fn flow_24_a_message_keeps_what_follows_its_last_word() {
    let memory = text_anna(chat("Anna"));
    for message in [
        "are you still coming?",
        "I owe you 20\u{20AC}",
        "see you soon \u{1F389}",
        "really?!",
    ] {
        let (phone, state) = chat_phone(chat("Anna"));
        let model = [type_into("Message", message), tap("Send"), done("Sent")];
        let r = go(
            &format!("Text Anna {message}"),
            memory.clone(),
            phone,
            &model,
        );
        let sent = state.borrow().sent.clone();
        assert_eq!(sent, [message], "{:?}", r.acts);
    }
}

/// The page of the Shop app that is open (`None`: the Home Screen) and whether it sends news.
type ShopPages = (Option<&'static str>, bool);

fn shop_pages_phone(open: Option<&'static str>) -> Shared<ShopPages> {
    world(
        (open, true),
        |(open, news)| {
            let page = match open {
                None => return home_screen(),
                Some("Shop") => vec![bar("Shop"), row(0, "Account"), row(1, "Orders")],
                Some("Account") => vec![bar("Account"), row(0, "Notifications"), row(1, "Address")],
                Some(_) => {
                    let switch = UiNode::new(Role::Switch, rect(300.0, 160.0, 60.0, 31.0))
                        .with_label("Shop news")
                        .with_value(if *news { "1" } else { "0" })
                        .hittable(true);
                    vec![bar("Notifications"), switch]
                }
            };
            app("com.example.shop", "Shop", page, false)
        },
        |(open, news), cmd, s| match cmd {
            RunnerCommand::LaunchApp { .. } => *open = open.or(Some("Shop")),
            _ if taps(cmd, s, "Account") => *open = Some("Account"),
            _ if taps(cmd, s, "Notifications") => *open = Some("Notifications"),
            _ if taps(cmd, s, "Shop news") => *news = !*news,
            _ => {}
        },
    )
}

/// One run that began on the page that happened to be open does not replace the way from the
/// Home Screen.
#[test]
fn flow_25_a_run_from_the_open_page_does_not_ruin_a_good_routine() {
    let task = "Turn off the shop news";
    let steps = [
        open_app("Shop"),
        tap("Account"),
        tap("Notifications"),
        tap("Shop news"),
        done("Off"),
    ];
    let mut memory = teach(task, shop_pages_phone(None).0, &steps);
    for _ in 0..3 {
        let r = go(task, memory, shop_pages_phone(None).0, &[]);
        assert_replayed(&r);
        memory = saved(r.memory);
    }
    let (phone, state) = shop_pages_phone(Some("Notifications"));
    let r = go(task, memory, phone, &[tap("Shop news"), done("Off")]);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert!(!state.borrow().1, "{:?}", r.acts);

    let (phone, state) = shop_pages_phone(None);
    assert_replayed(&go(task, saved(r.memory), phone, &[]));
    assert!(!state.borrow().1);
}

/// The first run had to answer an alert. That is no page the app was left on: when the task is
/// done in another way later, that way is learned.
#[test]
fn an_alert_at_the_first_run_does_not_keep_an_old_way() {
    let phone = |alert_first: bool, on: bool| {
        world(
            (None::<&'static str>, alert_first, on),
            |(page, alerted, on)| {
                let mut nodes = match page {
                    None => return home_screen(),
                    Some("Den") => vec![bar("Den"), row(0, "Lamp")],
                    Some(_) => {
                        let switch = UiNode::new(Role::Switch, rect(300.0, 160.0, 60.0, 31.0))
                            .with_label("Lamp")
                            .with_value(if *on { "1" } else { "0" })
                            .hittable(true);
                        vec![bar("Lamp"), switch]
                    }
                };
                if *alerted {
                    nodes.push(alert("What is new", "Read it later", &["Not Now"]));
                }
                app("com.example.den", "Den", nodes, false)
            },
            |(page, alerted, on), cmd, s| match cmd {
                RunnerCommand::LaunchApp { .. } => *page = page.or(Some("Den")),
                _ if taps(cmd, s, "Not Now") => *alerted = false,
                _ if *alerted => {}
                _ if *page == Some("Den") && taps(cmd, s, "Lamp") => *page = Some("Lamp"),
                _ if taps(cmd, s, "Lamp") => *on = !*on,
                _ => {}
            },
        )
    };
    let task = "Turn on the lamp";
    let mut c = cfg();
    c.known_apps.push(AppInfo::new("com.example.den", "Den"));
    let ran = |memory: MemoryStore, phone: Phone, model: &[String]| {
        let replies: Vec<&str> = model.iter().map(String::as_str).collect();
        let script = Script::model(&replies).decisions(&[true; 4]);
        run(c.clone(), task, memory, phone, script)
    };
    let steps = [
        open_app("Den"),
        tap("Not Now"),
        tap("Cell:Lamp"),
        tap("Switch:Lamp"),
        done("On"),
    ];
    let first = ran(MemoryStore::new(), phone(true, false).0, &steps);
    assert_eq!(
        first.outcome.status,
        OutcomeStatus::Success,
        "{}",
        first.outcome.summary
    );
    // It is on already: the model sees it and says so, and the next time nobody has to ask it.
    let mut memory = saved(first.memory);
    for calls in [1, 0] {
        let (p, state) = phone(false, true);
        let r = ran(memory, p, &[done("On already")]);
        assert_eq!(
            (r.infers(), r.outcome.status),
            (calls, OutcomeStatus::Success)
        );
        assert!(state.borrow().2, "{:?}", r.acts);
        memory = saved(r.memory);
    }
}

/// The same in a browser, whose Back stands in a bar of its own.
#[test]
fn the_way_back_of_a_website_is_no_part_of_a_routine() {
    // The page that is open, and whether the bookings are paused.
    let phone = |open: &'static str| {
        world(
            (open, false),
            |(page, paused)| {
                let link = |n: usize, label: &str| {
                    let r = rect(16.0, 200.0 + 60.0 * n as f64, 361.0, 48.0);
                    UiNode::new(Role::Link, r).with_label(label).hittable(true)
                };
                let head = |t: &str| text(t, rect(16.0, 150.0, 361.0, 30.0));
                let shown = match *page {
                    "" => return home_screen(),
                    "Table" => vec![head("Your table"), link(0, "Bookings"), link(1, "Reviews")],
                    "Reviews" => vec![head("Reviews"), link(3, "Write to us")],
                    _ => {
                        let state = if *paused { "Paused" } else { "Open" };
                        let below = text(state, rect(16.0, 400.0, 361.0, 24.0));
                        vec![head("Bookings"), button(0, "Pause"), below]
                    }
                };
                let back = UiNode::new(Role::Button, rect(16.0, 770.0, 44.0, 44.0))
                    .with_label("Back")
                    .with_identifier("BackButton")
                    .hittable(true);
                safari(vec![address("table.example"), back], shown, false)
            },
            |(page, paused), cmd, s| match cmd {
                RunnerCommand::LaunchApp { .. } if page.is_empty() => *page = "Table",
                _ if taps(cmd, s, "Back") => *page = "Table",
                _ if taps(cmd, s, "Bookings") => *page = "Bookings",
                _ if taps(cmd, s, "Pause") => *paused = true,
                _ => {}
            },
        )
    };
    let task = "Pause the bookings";
    let open = open_app("Safari");
    let rest = [tap("Link:Bookings"), tap("Pause"), done("Paused")];
    let from = |first: String| -> Vec<String> {
        std::iter::once(first).chain(rest.iter().cloned()).collect()
    };
    let memory = teach(task, phone("").0, &from(open));
    let r = go(task, memory, phone("Reviews").0, &from(tap("Back")));
    assert_eq!(r.outcome.status, OutcomeStatus::Success);

    let (home, state) = phone("");
    assert_replayed(&go(task, saved(r.memory), home, &[]));
    assert!(state.borrow().1);
}

/// Learned while the browser was open on the right page, a routine knows no way there. The run
/// that shows it the way is learned in its place, also when the routine was not tried (here a
/// time is in the value for the first time).
#[test]
fn a_website_is_found_again_from_its_front_page() {
    // The page the browser opens on, the one that is open, the field, what was sent.
    let phone = |front: &'static str| {
        world(
            (front, "", String::new(), Vec::<String>::new()),
            |(_, page, field, _)| {
                let head = |t: &str| text(t, rect(16.0, 150.0, 361.0, 30.0));
                let shown = match *page {
                    "" => return home_screen(),
                    "Welcome" => {
                        let link = UiNode::new(Role::Link, rect(16.0, 230.0, 361.0, 40.0));
                        let link = link.with_label("Restaurant").hittable(true);
                        vec![head("Welcome"), link]
                    }
                    _ => {
                        let mut wish = UiNode::new(Role::TextField, rect(16.0, 230.0, 361.0, 40.0))
                            .with_label("Your wish")
                            .hittable(true);
                        if !field.is_empty() {
                            wish = wish.with_value(field.clone());
                        }
                        vec![head("Restaurant"), wish, button(0, "Send")]
                    }
                };
                safari(vec![address("table.example")], shown, false)
            },
            |(front, page, field, sent), cmd, s| match cmd {
                RunnerCommand::LaunchApp { .. } => *page = front,
                RunnerCommand::TypeText { text, .. } => field.push_str(text),
                _ if taps(cmd, s, "Restaurant") => *page = "Restaurant",
                _ if taps(cmd, s, "Send") => sent.push(std::mem::take(field)),
                _ => {}
            },
        )
    };
    let task = |wish: &str| format!("Tell the restaurant {wish}");
    let steps = |way: &[String], wish: &str| -> Vec<String> {
        let rest = [type_into("Your wish", wish), tap("Send"), done("Sent")];
        way.iter().cloned().chain(rest).collect()
    };
    let open = open_app("Safari");
    let first = "a table by the window";
    let way = [open.clone()];
    let memory = teach(&task(first), phone("Restaurant").0, &steps(&way, first));

    let way = [open, tap("Link:Restaurant")];
    let second = "a table outside at 7:30";
    let model = steps(&way, second);
    let r = go(&task(second), memory, phone("Welcome").0, &model);
    assert_eq!((r.infers(), r.outcome.status), (5, OutcomeStatus::Success));

    let (p, state) = phone("Welcome");
    let third = "a table inside at 8:15";
    assert_replayed(&go(&task(third), saved(r.memory), p, &[]));
    assert_eq!(state.borrow().3, [third]);
}

/// The first time the text stood in the field already, so what was learned is for this one text.
/// The next run types it, and is learned for any.
#[test]
fn a_routine_for_one_text_makes_way_for_one_for_any() {
    let home = || Chat {
        home: true,
        ..chat("Anna")
    };
    let written = Chat {
        field: "on my way".into(),
        ..chat("Anna")
    };
    let task = "Text Anna on my way";
    let memory = teach(task, chat_phone(written).0, &[tap("Send"), done("Sent")]);
    let steps = [
        open_app("Messages"),
        type_into("Message", "on my way"),
        tap("Send"),
        done("Sent"),
    ];
    let r = go(task, memory, chat_phone(home()).0, &steps);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    let memory = saved(r.memory);
    for text in ["on my way", "call me back"] {
        let (phone, state) = chat_phone(home());
        let r = go(&format!("Text Anna {text}"), memory.clone(), phone, &[]);
        assert_replayed(&r);
        assert_eq!(state.borrow().sent, [text]);
    }
}

/// The other way round: once the text stood there already. What the model did then is no way for
/// the next time, and does not come before the routine that types.
#[test]
fn a_run_that_did_not_have_to_type_leaves_the_routine_as_it_is() {
    let memory = text_anna(chat("Anna"));
    let written = |text: &str| Chat {
        field: text.into(),
        ..chat("Anna")
    };
    for text in ["call me back", "I'll be there in 10 minutes"] {
        let task = format!("Text Anna {text}");
        let steps = [type_into("Message", text), tap("Send"), done("Sent")];
        let learned = go(&task, memory.clone(), chat_phone(chat("Anna")).0, &steps).memory;
        let phone = chat_phone(written(text)).0;
        let r = go(&task, saved(learned), phone, &[tap("Send"), done("Sent")]);
        assert_eq!(r.outcome.status, OutcomeStatus::Success);

        let (phone, state) = chat_phone(chat("Anna"));
        assert_replayed(&go(&task, saved(r.memory), phone, &[]));
        assert_eq!(state.borrow().sent, [text]);
    }
}

/// "Text Anna Weber ..." fits the routine for "Text Anna ..." as well: the one that says more of
/// the words is meant.
#[test]
fn of_two_routines_the_one_that_says_more_of_the_words_is_meant() {
    let mut memory = MemoryStore::new();
    let names = ["Anna", "Anna Weber"];
    for name in names {
        let task = format!("Text {name} running late");
        let steps = [
            type_into("Message", "running late"),
            tap("Send"),
            done("Sent"),
        ];
        let r = go(&task, memory, chat_phone(chat(name)).0, &steps);
        assert_eq!(r.outcome.status, OutcomeStatus::Success);
        memory = saved(r.memory);
    }
    assert_eq!(memory.flows.flows().len(), 2);
    for name in names {
        let (phone, state) = chat_phone(chat(name));
        let task = format!("Text {name} on my way");
        assert_replayed(&go(&task, memory.clone(), phone, &[]));
        assert_eq!(state.borrow().sent, ["on my way"], "{name}");
    }
}

/// The same words done in two apps: the model decides which is meant, until they were meant for
/// the same one twice in a row.
#[test]
fn flow_29_the_same_words_in_two_apps_are_not_the_models_for_good() {
    let phone = |bundle: &'static str, name: &'static str| {
        world(
            false,
            move |dark| {
                let switch = UiNode::new(Role::Switch, rect(300.0, 160.0, 60.0, 31.0))
                    .with_label("Dark mode")
                    .with_value(if *dark { "1" } else { "0" })
                    .hittable(true);
                app(bundle, name, vec![bar("Look"), switch], false)
            },
            |dark, cmd, s| {
                if taps(cmd, s, "Dark mode") {
                    *dark = !*dark;
                }
            },
        )
    };
    let task = "Turn on dark mode";
    let shop = || phone("com.example.shop", "Shop").0;
    let acme = || phone("com.example.acme", "Acme").0;
    let steps = [tap("Dark mode"), done("On")];
    let memory = teach(task, shop(), &steps);
    // Done in the other app, it is learned anew.
    let r = go(task, memory.clone(), acme(), &steps);
    assert_eq!((r.infers(), r.outcome.status), (2, OutcomeStatus::Success));
    assert_replayed(&go(task, saved(r.memory), acme(), &[]));

    // Both of them, as an older version kept them.
    let mut memory = memory;
    let mut other = teach(task, acme(), &steps).flows.flows()[0].clone();
    other.last_used_ms = memory.flows.next_stamp();
    memory.flows.upsert(other);
    assert_eq!(memory.flows.flows().len(), 2);
    for _ in 0..2 {
        let r = go(task, memory, shop(), &steps);
        assert_eq!((r.infers(), r.outcome.status), (2, OutcomeStatus::Success));
        memory = saved(r.memory);
    }
    assert_replayed(&go(task, memory, shop(), &[]));
}

/// Whether a routine that did its task 40 times is given up after three misses in a row, and
/// not after 41.
#[test]
fn flow_26_a_routine_an_update_broke_is_given_up_soon() {
    let mut memory = text_anna(chat("Anna"));
    let id = memory.flows.flows()[0].id.clone();
    for i in 0..40 {
        memory.flows.record_result(&id, true, 10 + i);
    }
    let mut asked = Vec::new();
    for _ in 0..4 {
        // The app was redesigned: the chat has another field and the task fails there.
        let phone = Phone::still(app(
            "com.apple.MobileSMS",
            "Messages",
            vec![bar("New Messages"), row(0, "Sign in again")],
            false,
        ));
        let r = go("Text Anna on my way", memory, phone, &[fail("signed out")]);
        memory = saved(r.memory);
        asked.push(memory.flows.flows()[0].retired);
    }
    assert_eq!(asked, [false, false, true, true]);
}

/// Signs in front of a value or behind it belong to it.
#[test]
fn wf_19_signs_at_the_edge_of_a_value_are_kept() {
    let taught = "5%";
    let steps = [type_into("Value", taught), done("Set")];
    let memory = teach("Put 5% on my list", value_phone("Value").0, &steps);
    for value in ["7%", "\u{20AC}15", "$15", "@sam", "15", "C++"] {
        let (phone, state) = value_phone("Value");
        let task = format!("Put {value} on my list");
        let model = [type_into("Value", value), done("Set")];
        let r = go(&task, memory.clone(), phone, &model);
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{value}");
        assert_eq!(state.borrow().0, value, "{:?}", r.acts);
    }
}

/// A task that an emoji tells from another one.
#[test]
fn wf_20_an_emoji_tells_two_requests_apart() {
    let steps = [type_into("Value", "\u{1F34E}"), done("Added")];
    let memory = teach("Put \u{1F34E} on my list", value_phone("Value").0, &steps);
    let (phone, state) = value_phone("Value");
    let model = [type_into("Value", "\u{1F34C}"), done("Added")];
    let r = go("Put \u{1F34C} on my list", memory, phone, &model);
    assert_eq!(state.borrow().0, "\u{1F34C}", "{:?}", r.acts);
}
