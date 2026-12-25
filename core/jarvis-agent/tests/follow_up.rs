//! A request that points back at the one before it ("No, the other Anna"): the prompt says in
//! one line what the owner asked just before. Nothing else changes: every question is asked as
//! without the line, and nothing is learned from such a run.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::log::MAX_TEXT_CHARS;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{
    AppInfo, Effect, Event, ModelOutput, Observation, OutcomeStatus, QuestionRowKind, RiskCategory,
    Role, RunnerCommand, Screen, SessionConfig, SkillContext, TaskOrigin, TaskSpec, TimedEvent,
    UiNode,
};

/// 25 December 2026, 9:00 UTC, in the milliseconds the shell gives.
const NINE: u64 = 1_798_189_200_000;
const MINUTE: u64 = 60_000;

const DONE: &str = r#"{"action":"done","summary":"Sent."}"#;
const LINE: &str = "Asked just before: ";

fn asked(text: &str, at: u64) -> TaskSpec {
    TaskSpec::new("t", text).asked_at(at)
}

/// Messages with the list of chats, or with the chat with `with`: what stands in the field and
/// what was sent.
fn messages(with: Option<&str>, field: &str, sent: Option<&str>) -> Screen {
    let bar = |title: &str| {
        UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 44.0))
            .with_children(vec![text(title, rect(100.0, 70.0, 193.0, 24.0))])
    };
    let children = match with {
        None => vec![
            bar("Messages"),
            node(Role::Cell, "Anna Smith", rect(0.0, 140.0, 393.0, 60.0)),
            node(Role::Cell, "Anna Berg", rect(0.0, 200.0, 393.0, 60.0)),
        ],
        Some(name) => {
            let mut input = node(Role::TextView, "Message", rect(16.0, 760.0, 300.0, 40.0));
            input.value = (!field.is_empty()).then(|| field.to_owned());
            let mut all = vec![bar(name)];
            all.extend(sent.map(|s| text(s, rect(200.0, 300.0, 180.0, 40.0))));
            all.push(input);
            all.push(node(Role::Button, "Send", rect(330.0, 760.0, 50.0, 40.0)));
            all
        }
    };
    let app = app_root("Messages", children);
    screen("com.apple.MobileSMS", "Messages", app, with.is_some())
}

/// A phone on the list of chats: a chat opens, the field takes text, Send sends it.
fn chats() -> Phone {
    let (mut with, mut field) = (None::<&str>, String::new());
    Phone::new(messages(None, "", None), move |cmd, s| {
        let chat = ["Anna Smith", "Anna Berg"]
            .into_iter()
            .find(|name| with.is_none() && taps(cmd, s, name));
        if chat.is_some() {
            with = chat;
        } else if let RunnerCommand::TypeText { text, .. } = cmd {
            field.push_str(text);
        } else if with.is_some() && taps(cmd, s, "Send") {
            let sent = std::mem::take(&mut field);
            return Transition::Go(messages(with, "", Some(&sent)));
        } else {
            return Transition::Stay;
        }
        let mut after = messages(with, &field, None);
        focus_tapped(&mut after, rect(16.0, 760.0, 300.0, 40.0).center());
        Transition::Go(after)
    })
}

/// The replies of a model that writes "I'm late" to `name`.
fn write_to(name: &str) -> [String; 4] {
    [
        format!(r#"{{"action":"tap","element":"@{name}"}}"#),
        r#"{"action":"type","element":"@Message","text":"I'm late","submit":false}"#.to_owned(),
        r#"{"action":"tap","element":"@Send"}"#.to_owned(),
        DONE.to_owned(),
    ]
}

fn script(replies: &[String]) -> Script {
    Script::model(&replies.iter().map(String::as_str).collect::<Vec<_>>())
}

/// "Text Anna I'm late" at nine, done: the owner said yes to sending it.
fn anna_was_texted() -> Run {
    let r = run_spec(
        config(),
        asked("Text Anna I'm late", NINE),
        MemoryStore::new(),
        chats(),
        script(&write_to("Anna Smith")).decisions(&[true]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    r
}

/// The line in the first prompt of `task` after `memory`, if it is there.
fn line(task: TaskSpec, memory: &MemoryStore) -> Option<String> {
    line_with(config(), task, memory)
}

fn line_with(config: SessionConfig, task: TaskSpec, memory: &MemoryStore) -> Option<String> {
    let mut s = Session::new(config, task, memory.clone());
    let look = Observation {
        screen: messages(None, "", None),
        screenshot: None,
        device_locked: false,
    };
    s.step(TimedEvent::new(0, Event::Start));
    let Effect::Infer(request) = s.step(TimedEvent::new(50, Event::Observed(look))) else {
        panic!("the model was not asked");
    };
    let mut lines = request.user.lines();
    lines.find(|l| l.starts_with(LINE)).map(str::to_owned)
}

/// Runs `text` after `memory` with the line and, because the shell does not tell the time,
/// without it. Everything but the line is the same: what was done, asked and said.
fn same_but_for_the_line(
    config: SessionConfig,
    text: &str,
    memory: &MemoryStore,
    phone: fn() -> Phone,
    script: impl Fn() -> Script,
) -> Run {
    let go = |at| {
        run_spec(
            config.clone(),
            asked(text, at),
            memory.clone(),
            phone(),
            script(),
        )
    };
    let (with, without) = (go(NINE + 3 * MINUTE), go(0));
    let effects = |r: &Run| -> Vec<Effect> {
        let mut all = r.effects.clone();
        for e in &mut all {
            if let Effect::Infer(request) = e {
                let user = request.user.split_inclusive('\n');
                request.user = user.filter(|l| !l.starts_with(LINE)).collect();
            }
        }
        all
    };
    assert_eq!(effects(&with), effects(&without));
    let lines = |r: &Run| r.all_prompt_text().matches(LINE).count();
    assert_eq!((lines(&with), lines(&without)), (with.infers(), 0));
    with
}

#[test]
fn the_other_anna_is_understood_and_asked_about_as_before() {
    let first = anna_was_texted();
    // The words were in the request: only sending was asked about.
    assert_eq!(first.confirms.len(), 1, "{:#?}", first.confirms);
    let r = same_but_for_the_line(config(), "No, the other Anna", &first.memory, chats, || {
        script(&write_to("Anna Berg")).decisions(&[true, true])
    });
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    // Directly under the task, in every prompt.
    for request in &r.requests {
        assert!(
            request.user.starts_with(
                "Task: No, the other Anna\nAsked just before: \"Text Anna I'm late\" (done)\n"
            ),
            "{}",
            request.user
        );
        assert!(!request.system.contains(LINE));
    }
    // The earlier words are not the owner's words now: typing them asks, and says so. Sending
    // asks as always.
    let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(asked.len(), 2, "{asked:#?}");
    assert!(asked[0].contains("I'm late") && asked[0].contains("not from your request"));
    assert!(r.confirms[0]
        .rows
        .iter()
        .any(|row| row.kind == QuestionRowKind::Note));
    assert_eq!(r.confirms[1].category, RiskCategory::SendMessage);
    assert!(asked[1].contains("I'm late"), "{asked:#?}");
}

/// Without a yes nothing is typed and nothing is sent, whatever was said before.
#[test]
fn a_no_is_a_no() {
    let first = anna_was_texted();
    for yes in [0usize, 1] {
        let r = same_but_for_the_line(config(), "No, the other Anna", &first.memory, chats, || {
            script(&write_to("Anna Berg")).decisions(&[true, false][1 - yes..])
        });
        let typed = |c: &RunnerCommand| matches!(c, RunnerCommand::TypeText { .. });
        assert_eq!(r.acts.iter().filter(|c| typed(c)).count(), yes);
        let shown = jarvis_observe::compact(&r.screen);
        assert!(
            shown.elements.iter().any(|e| e.label == "Send"),
            "{shown:?}"
        );
        assert!(!shown.elements.iter().any(|e| e.label == "I'm late"));
        assert_ne!(r.outcome.status, OutcomeStatus::Success);
    }
}

#[test]
fn a_denied_app_stays_denied() {
    let open = r#"{"action":"open_app","app":"Wallet"}"#;
    let phone: fn() -> Phone = || Phone::still(home_screen());
    let mut c = config();
    c.known_apps
        .push(AppInfo::new("com.apple.Passbook", "Wallet"));
    let first = run_spec(
        c.clone(),
        asked("Open the Wallet app", NINE),
        MemoryStore::new(),
        phone(),
        Script::model(&[open, open]),
    );
    assert_eq!(first.outcome.status, OutcomeStatus::Blocked);
    let r = same_but_for_the_line(c, "Open it again", &first.memory, phone, || {
        Script::model(&[open, open]).decisions(&[true, true])
    });
    let user = &r.requests[0].user;
    assert!(
        user.contains("Asked just before: \"Open the Wallet app\" (stopped)\n"),
        "{user}"
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Blocked);
    assert!(r.acts.is_empty(), "{:?}", r.acts);
    assert!(r.confirms.is_empty(), "{:?}", r.confirms);
}

/// The app's sessions talk to the model in one conversation: the line stands in the prompt that
/// begins it and in one that begins it again, and is not repeated in between.
#[test]
fn a_conversation_begins_with_the_line() {
    let task = asked("No, the other Anna", NINE + MINUTE);
    let mut s = Session::new(config(), task, anna_was_texted().memory).conversing();
    let mut now = 0;
    let mut step = |event| {
        now += 50;
        match s.step(TimedEvent::new(now, event)) {
            Effect::Infer(request) => Some(request),
            _ => None,
        }
    };
    let look = || {
        Event::Observed(Observation {
            screen: messages(None, "", None),
            screenshot: None,
            device_locked: false,
        })
    };
    let says = |text: &str| Event::ModelOutput(ModelOutput { text: text.into() });
    let head = "Task: No, the other Anna\nAsked just before: \"Text Anna I'm late\" (done)\n";
    assert!(step(Event::Start).is_none());
    let begun = step(look()).expect("the first prompt");
    assert!(begun.user.starts_with(head), "{}", begun.user);
    assert!(step(says(r#"{"action":"wait","ms":500}"#)).is_none());
    assert!(step(Event::ActResult(jarvis_proto::RunnerResult::ok())).is_none());
    let next = step(look()).expect("the second prompt");
    assert_eq!(next.turns.len(), 1);
    assert!(!next.user.contains(LINE), "{}", next.user);
    let again = step(says("I do not know")).expect("a prompt after an unusable reply");
    assert!(again.turns.is_empty());
    assert!(again.user.starts_with(head), "{}", again.user);
}

/// The line is the owner's own words: what the model said, did and read stays in its task.
#[test]
fn nothing_the_model_said_or_read_is_in_the_line() {
    let mut replies = write_to("Anna Smith");
    replies[3] =
        r#"{"action":"done","summary":"Anna Smith wrote: the heron is at the dock"}"#.into();
    let first = run_spec(
        config(),
        asked("Text Anna I'm late", NINE),
        MemoryStore::new(),
        chats(),
        script(&replies).decisions(&[true]),
    );
    let entry = first.memory.log.entries().last().unwrap();
    assert!(entry.summary.contains("heron"), "{entry:?}");
    // On another screen, so that a name from the first one can only come from the log.
    let r = run_spec(
        config(),
        asked("No, the other Anna", NINE + MINUTE),
        first.memory,
        Phone::still(home_screen()),
        Script::model(&[DONE]),
    );
    let seen = r.all_prompt_text();
    assert!(seen.contains("Asked just before: \"Text Anna I'm late\" (done)\n"));
    for word in ["heron", "Smith", "Berg"] {
        assert!(!seen.contains(word), "{word}: {seen}");
    }
}

/// Every condition by itself: the same two requests, one thing different.
#[test]
fn only_the_owners_own_fresh_plain_request_is_told() {
    let anna = |at| asked("Text Anna I'm late", at);
    let other = |at| asked("No, the other Anna", at);
    let skill = || {
        let mut c = config();
        c.skill = Some(SkillContext {
            id: "text".into(),
            name: "Text someone".into(),
            instructions: "Use Messages.".into(),
            ..SkillContext::default()
        });
        c
    };
    let after = |config: SessionConfig, task: TaskSpec| {
        let model = Script::model(&[DONE]);
        run_spec(config, task, MemoryStore::new(), chats(), model).memory
    };
    let plain = after(config(), anna(NINE));
    let told = Some("Asked just before: \"Text Anna I'm late\" (done)".to_owned());
    assert_eq!(line(other(NINE + MINUTE), &plain), told);

    // The new request: another origin, a skill, a time nobody told (a workflow's step).
    for origin in [TaskOrigin::Voice, TaskOrigin::Remote] {
        let task = other(NINE + MINUTE).from_origin(origin);
        assert_eq!(line(task, &plain), None, "{origin:?}");
    }
    assert_eq!(line_with(skill(), other(NINE + MINUTE), &plain), None);
    assert_eq!(line(other(0), &plain), None);
    // It stands by itself.
    let own = asked("Text Ben I'm late", NINE + MINUTE);
    assert_eq!(line(own, &plain), None);

    // The time between: ten minutes are counted from the end, and a clock that was set back
    // tells nothing.
    let ended = plain.log.entries()[0].finished_ms;
    assert!(ended > NINE);
    assert_eq!(line(other(ended + 10 * MINUTE), &plain), told);
    assert_eq!(line(other(ended + 10 * MINUTE + 1), &plain), None);
    assert_eq!(line(other(ended - 1), &plain), None);
    assert_eq!(line(other(NINE - MINUTE), &plain), None);

    // The request before: the same.
    for origin in [TaskOrigin::Voice, TaskOrigin::Remote] {
        let memory = after(config(), anna(NINE).from_origin(origin));
        assert_eq!(line(other(NINE + MINUTE), &memory), None, "{origin:?}");
    }
    let memory = after(skill(), anna(NINE));
    assert_eq!(line(other(NINE + MINUTE), &memory), None);
    let memory = after(config(), anna(0));
    assert_eq!(line(other(NINE + MINUTE), &memory), None);
    assert!(!memory.log.entries()[0].plain, "nobody told when it was");

    // Something else came in between, and an entry from before the origin was kept.
    let between = asked("Turn on Dark Mode", NINE + MINUTE).from_origin(TaskOrigin::Remote);
    let model = Script::model(&[DONE]);
    let memory = run_spec(config(), between, plain.clone(), chats(), model).memory;
    assert_eq!(line(other(NINE + 2 * MINUTE), &memory), None);
    let json = plain.to_json().unwrap();
    let old = json.replace(r#","origin":"phone","plain":true"#, "");
    assert_ne!(old, json);
    let memory = MemoryStore::from_json(&old).unwrap();
    assert_eq!(memory.log.len(), 1);
    assert_eq!(line(other(NINE + MINUTE), &memory), None);
}

#[test]
fn a_private_request_is_not_told_again() {
    let after = |text: &str, memory: MemoryStore| {
        let model = Script::model(&[DONE]);
        run_spec(config(), asked(text, NINE), memory, chats(), model).memory
    };
    let again = || asked("Try it again", NINE + MINUTE);
    let mut profile = MemoryStore::new();
    profile.profile.set("passport", "X1234567", true);
    profile.profile.set("email", "alex@example.com", false);
    for private in [
        "Connect to CafeNet, the password is swordfish",
        "Add card 4111 1111 1111 1111 to Shop",
        "Write X1234567 into the form",
    ] {
        let memory = after(private, profile.clone());
        assert_eq!(line(again(), &memory), None, "{private}");
    }
    // What the owner did not mark goes by its name, as in the log.
    let memory = after("Send alex@example.com to Ben", profile);
    assert_eq!(
        line(again(), &memory).as_deref(),
        Some("Asked just before: \"Send {{profile.email}} to Ben\" (done)")
    );
}

/// Words that were meant for a password or a code make the request a private one, whatever they
/// are: Jarvis types them nowhere, and the next prompt must not bring them back.
#[test]
fn words_meant_for_a_password_or_a_code_are_not_told_again() {
    let form = |label: &str| {
        let secure = label == "Password";
        let role = if secure {
            Role::SecureTextField
        } else {
            Role::TextField
        };
        let mut field = node(role, label, rect(16.0, 200.0, 361.0, 44.0));
        field.secure = secure;
        let app = app_root("Acme", vec![field]);
        Phone::typing(screen("com.example.acme", "Acme", app, false))
    };
    for (label, is_typed, private) in [
        ("Password", false, true),
        ("Verification code", false, true),
        ("Account number", true, true),
        ("Nickname", true, false),
    ] {
        let reply = format!(
            r#"{{"action":"type","element":"@{label}","text":"swordfish","submit":false}}"#
        );
        let r = run_spec(
            config(),
            asked("Put swordfish into the box", NINE),
            MemoryStore::new(),
            form(label),
            Script::model(&[&reply, DONE]).decisions(&[true]),
        );
        let typed = |c: &RunnerCommand| matches!(c, RunnerCommand::TypeText { .. });
        assert_eq!(r.acts.iter().any(typed), is_typed, "{label}: {:?}", r.acts);
        let told = line(asked("Try it again", NINE + MINUTE), &r.memory);
        assert_eq!(told.is_none(), private, "{label}: {told:?}");
    }
}

/// A request that the log had to cut is not told: never half of what the owner said.
#[test]
fn a_request_that_the_log_cut_is_not_told() {
    let after = |chars: usize| {
        let words = "Text Anna ".chars().chain("la ".chars().cycle());
        let text: String = words.take(chars - 1).chain(['x']).collect();
        let model = Script::model(&[DONE]);
        let task = asked(&text, NINE);
        let memory = run_spec(config(), task, MemoryStore::new(), chats(), model).memory;
        (text, memory)
    };
    let other = || asked("No, the other Anna", NINE + MINUTE);
    let (text, memory) = after(MAX_TEXT_CHARS - 1);
    let told = line(other(), &memory).expect("it is whole");
    assert!(told.contains(&text), "{told}");
    for chars in [MAX_TEXT_CHARS, MAX_TEXT_CHARS + 200] {
        assert_eq!(line(other(), &after(chars).1), None, "{chars}");
    }
}

// ---- Learned routines ------------------------------------------------------------------

/// A shop's search page: "lamps" is typed.
fn search() -> Phone {
    Phone::new(search_screen(true, None), |cmd, _| match cmd {
        RunnerCommand::TypeText { text, .. } => Transition::Go(search_screen(true, Some(text))),
        _ => Transition::Stay,
    })
}

const TYPE_LAMPS: &str = r#"{"action":"type","element":"@Search","text":"lamps","submit":false}"#;

/// The words of a request that points back mean something else the next time: no routine is
/// learned from it, none is replayed for it, and none gains or loses by it.
#[test]
fn a_run_with_the_line_has_nothing_to_do_with_routines() {
    let go = |task: TaskSpec, memory: MemoryStore, replies: &[&str]| {
        let answers = Script::model(replies).decisions(&[true, true]);
        run_spec(config(), task, memory, search(), answers)
    };
    let again = "Find lamps again";
    let before = go(asked("Find a chair", NINE), MemoryStore::new(), &[DONE]).memory;

    // The same words without the line teach a routine, and with it they do not.
    let taught = go(asked(again, 0), before.clone(), &[TYPE_LAMPS, DONE]).memory;
    assert_eq!(taught.flows.len(), 1, "{:#?}", taught.flows);
    let task = || asked(again, NINE + MINUTE);
    let r = go(task(), before.clone(), &[TYPE_LAMPS, DONE]);
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert!(r.requests[0].user.contains(LINE));
    assert!(r.memory.flows.is_empty(), "{:#?}", r.memory.flows);

    // The routine is there and the request before is known: the model decides from the first
    // step on, and however it ends the routine stays as it was.
    let mut both = before;
    both.flows = taught.flows.clone();
    let replayed = go(asked(again, 0), both.clone(), &[DONE]);
    assert!(!replayed.acts.is_empty(), "the routine works");
    assert_ne!(replayed.memory.flows, both.flows, "and is counted");
    for (last, status) in [
        (DONE, OutcomeStatus::Success),
        (
            r#"{"action":"fail","reason":"no lamps"}"#,
            OutcomeStatus::Failed,
        ),
    ] {
        let r = go(task(), both.clone(), &[last]);
        assert_eq!(r.outcome.status, status);
        assert!(r.requests[0].user.contains(LINE));
        assert!(r.acts.is_empty(), "replayed: {:?}", r.acts);
        assert_eq!(r.memory.flows, both.flows);
    }
}

/// The log, and what the next request is told, hold the new request as it was typed.
#[test]
fn the_log_keeps_the_request_as_it_was_typed() {
    let first = anna_was_texted();
    let r = run_spec(
        config(),
        asked("No, the other Anna", NINE + MINUTE),
        first.memory,
        chats(),
        Script::model(&[r#"{"action":"fail","reason":"there is one Anna"}"#]),
    );
    let last = r.memory.log.entries().last().unwrap();
    assert_eq!(last.task, "No, the other Anna");
    assert_eq!(last.origin, Some(TaskOrigin::Phone));
    assert!(last.plain && last.started_ms == NINE + MINUTE);
    assert_eq!(
        line(asked("And tell Ben too", NINE + 2 * MINUTE), &r.memory).as_deref(),
        Some("Asked just before: \"No, the other Anna\" (failed)")
    );
}
