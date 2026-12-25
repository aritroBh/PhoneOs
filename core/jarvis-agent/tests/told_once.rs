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
        "Turn the Wi-Fi on and off three times",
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

// ---- a text that was typed and not sent ---------------------------------------------------------

/// What is left of the page when the text went out: an empty field and no button.
fn chat(text: &str, sent: &str) -> Screen {
    let mut field = node(Role::TextView, "Message", rect(16.0, 700.0, 280.0, 44.0));
    field.value = (!text.is_empty()).then(|| text.to_owned());
    field.focused = !text.is_empty();
    let mut children = vec![node(
        Role::StaticText,
        "Nadia",
        rect(140.0, 70.0, 100.0, 30.0),
    )];
    if !sent.is_empty() {
        children.push(node(Role::Cell, sent, rect(100.0, 300.0, 280.0, 44.0)));
    }
    children.push(field);
    if !text.is_empty() {
        children.push(node(Role::Button, "Send", rect(330.0, 700.0, 50.0, 44.0)));
    }
    page("com.example.chat", "Chat", children)
}

/// The phone on [`chat`].
fn chat_phone() -> Phone {
    let (mut text, mut sent) = (String::new(), String::new());
    Phone::new(chat("", ""), move |cmd, s: &Screen| {
        if let jarvis_proto::RunnerCommand::TypeText { text: typed, .. } = cmd {
            text.push_str(typed);
        } else if taps(cmd, s, "Send") {
            sent = std::mem::take(&mut text);
        } else if taps(cmd, s, "Message") {
            let mut s = s.clone();
            let kids = &mut s.root.children[0].children;
            kids.iter_mut()
                .for_each(|k| k.focused = k.role == Role::TextView);
            return Transition::Go(s);
        } else {
            return Transition::Stay;
        }
        Transition::Go(chat(&text, &sent))
    })
}

const UNSENT: &str = "not done yet: the text is typed but not sent.";

/// Which requests of a run are told that the text is not sent.
fn told_unsent(run: &Run) -> Vec<bool> {
    run.requests
        .iter()
        .map(|r| r.user.contains(UNSENT))
        .collect()
}

fn write(text: &str) -> String {
    let at = index_of(&chat("", ""), "Message");
    format!("{{\"action\":\"type\",\"element\":{at},\"text\":\"{text}\"}}")
}

/// SMA-8. Seen: the reply stands in the message, `done`, nothing sent. It is said once; the model
/// sends it, or says once more that this is the end.
#[test]
fn a_text_that_was_not_sent_is_said_once() {
    let send = tap("Send", &chat("See you", ""));
    let reply = write("See you");
    let run = play(
        "Answer Nadia: see you",
        chat_phone(),
        &[&reply, DONE, &send, DONE],
    );
    assert_eq!(told_unsent(&run), [false, false, true, true]);
    assert_eq!(run.screen, chat("", "See you"));
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    let run = play("Answer Nadia: see you", chat_phone(), &[&reply, DONE, DONE]);
    assert_eq!(told_unsent(&run), [false, false, true]);
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert_eq!(run.outcome.summary, "Finished");
    // To wait changes nothing about it.
    let wait = r#"{"action":"wait","ms":1000}"#;
    let run = play(
        "Answer Nadia: see you",
        chat_phone(),
        &[&reply, wait, DONE, DONE],
    );
    assert_eq!(told_unsent(&run), [false, false, false, true]);
}

/// Sent, there is nothing to say; nor where the owner only wants it written.
#[test]
fn a_sent_text_and_a_draft_are_done() {
    let send = tap("Send", &chat("See you", ""));
    let reply = write("See you");
    let run = play(
        "Answer Nadia: see you",
        chat_phone(),
        &[&reply, &send, DONE],
    );
    assert_eq!(told_unsent(&run), [false; 3]);
    assert_eq!(run.screen, chat("", "See you"));
    for task in [
        "Write a draft to Nadia: see you",
        "Type see you to Nadia but don't send it",
        "Schreib Nadia einen Entwurf: bis dann",
        "Schreib Nadia bis dann, aber nicht abschicken",
        "Prépare un brouillon pour Nadia",
        "Écris à Nadia sans envoyer",
        "Escribe un borrador para Nadia",
        "Напиши черновик для Нади",
        "ナディアへの下書きを書いて",
        "给纳迪亚写一份草稿",
    ] {
        let run = play(task, chat_phone(), &[&reply, DONE]);
        assert_eq!(told_unsent(&run), [false; 2], "{task}");
        assert_eq!(run.outcome.status, OutcomeStatus::Success, "{task}");
    }
}

/// A page without the button, on whose keyboard Return is "Send".
#[test]
fn a_text_that_return_would_send_is_not_sent() {
    let show = |text: &str, key: &str| {
        let mut field = node(Role::TextField, "Message", rect(16.0, 480.0, 361.0, 44.0));
        field.value = (!text.is_empty()).then(|| text.to_owned());
        field.focused = true;
        let key = node(Role::Button, key, rect(290.0, 780.0, 95.0, 45.0)).with_identifier(key);
        let keys = UiNode::new(Role::Keyboard, rect(0.0, 551.0, 393.0, 301.0));
        let mut s = page(
            "com.example.chat",
            "Chat",
            vec![field, keys.with_children(vec![key])],
        );
        s.keyboard_visible = true;
        s
    };
    for (key, told) in [("Send", true), ("Done", false)] {
        let mut text = String::new();
        let phone = Phone::new(show("", key), move |cmd, _| match cmd {
            jarvis_proto::RunnerCommand::TypeText { text: typed, .. } => {
                text.push_str(typed);
                Transition::Go(show(&text, key))
            }
            _ => Transition::Stay,
        });
        let write = r#"{"action":"type","element":1,"text":"See you"}"#;
        let run = play("Answer Nadia: see you", phone, &[write, DONE, DONE]);
        assert_eq!(told_unsent(&run).contains(&true), told, "{key}");
        assert_eq!(run.outcome.status, OutcomeStatus::Success);
    }
}

/// A page that is no message: a note keeps what is typed, a search shows its hits, and a step
/// after the typing has done something with it.
#[test]
fn a_text_that_waits_for_nothing_is_done() {
    let typing = |role: Role, label: &'static str, button: &'static str| {
        let show = move |text: &str| {
            let mut field = node(role.clone(), label, rect(16.0, 200.0, 361.0, 44.0));
            field.value = (!text.is_empty()).then(|| text.to_owned());
            field.focused = true;
            let button = node(Role::Button, button, rect(300.0, 70.0, 60.0, 44.0));
            page("com.example.app", "App", vec![button, field])
        };
        let mut all = String::new();
        let phone = Phone::new(show(""), move |cmd, _| match cmd {
            jarvis_proto::RunnerCommand::TypeText { text, .. } => {
                all.push_str(text);
                Transition::Go(show(&all))
            }
            _ => Transition::Stay,
        });
        play(
            "Look for the bill",
            phone,
            &[r#"{"action":"type","element":2,"text":"bill"}"#, DONE],
        )
    };
    for (role, label, button) in [
        (Role::TextView, "Note", "Done"),
        (Role::SearchField, "Search", "Send"),
        (Role::TextField, "Name", "Cancel"),
    ] {
        let run = typing(role, label, button);
        assert_eq!(told_unsent(&run), [false; 2], "{label}");
        assert_eq!(run.outcome.status, OutcomeStatus::Success, "{label}");
    }
}

// ---- an answer that is given as a question ------------------------------------------------------

/// SMA-9. Seen: `ask_user "The iOS version on this phone is 26.5."` The owner is not bothered with
/// it; the model is told where an answer goes.
#[test]
fn a_statement_is_not_put_to_the_owner_as_a_question() {
    let says = r#"{"action":"ask_user","question":"The iOS version on this phone is 26.5."}"#;
    let done = r#"{"action":"done","summary":"iOS 26.5"}"#;
    let task = "Which iOS is on this phone?";
    let told = "-> not done: that is no question. An answer to the task goes into done.";
    let run = play(task, phone(true), &[says, done]);
    assert_eq!(run.questions, [""; 0]);
    assert!(run.last_user().contains(told), "{}", run.last_user());
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert_eq!(run.outcome.summary, "iOS 26.5");
    // The second time it is asked.
    let run = play(task, phone(true), &[says, says, done]);
    assert_eq!(run.questions.len(), 1);
    // What asks something is asked at once.
    for question in ["Which one?", "Please tell me the name.", "どれですか"] {
        let ask = format!(r#"{{"action":"ask_user","question":"{question}"}}"#);
        let run = play(task, phone(true), &[&ask, done]);
        assert_eq!(run.questions.len(), 1, "{question}");
        assert!(!run.last_user().contains("no question"), "{question}");
    }
}
