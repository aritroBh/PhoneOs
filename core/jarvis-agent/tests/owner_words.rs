//! The owner's words reach the model whole and as they were written, or the owner is told
//! before anything is done; and a text of theirs is typed exactly, however long it is.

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
use jarvis_agent::ACTION_MAX_TOKENS;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen};
use jarvis_proto::{
    Effect, OutcomeStatus, Role, RunnerCommand, Screen, SessionConfig, SkillContext, UiNode,
};

const DONE: &str = r#"{"thought":"it is done","action":"done","summary":"ok"}"#;
const LOOK_AGAIN: &str = r#"{"thought":"not there yet","action":"wait","ms":1000}"#;

/// About 1,150 characters in three paragraphs: 280 tokens, more than a reply may have.
fn message() -> String {
    let story = "The boiler man came at nine, looked at the pipes and said the valve is worn out. \
                 He can order a new one, but it takes until Thursday, so please shower at the gym. ";
    format!(
        "Hi Mom, a short report from the house.\n\n{}\nThe key is under the blue pot, not the \
         red one [2nd step]. Love, Anna <3",
        story.repeat(6).trim()
    )
}

/// A reply that types it.
fn type_message(submit: bool) -> String {
    let text = on_one_line(&message());
    format!(r#"{{"action":"type","element":1,"text":"{text}","submit":{submit}}}"#)
}

fn on_one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// [1] a message field, [2] Cancel.
fn composer() -> Screen {
    screen(
        "com.example.notes",
        "Notes",
        app_root(
            "Notes",
            vec![
                node(Role::TextView, "Note", rect(16.0, 120.0, 361.0, 300.0)),
                node(Role::Button, "Cancel", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        ),
        true,
    )
}

/// The composer on a phone that adds what is typed to the note.
fn composer_phone() -> Phone {
    Phone::new(composer(), |cmd, s: &Screen| match cmd {
        RunnerCommand::TypeText { text, .. } => {
            let mut s = s.clone();
            let note = node_of(&mut s.root, &Role::TextView);
            note.value = Some(format!("{}{text}", note.value.clone().unwrap_or_default()));
            Transition::Go(s)
        }
        _ => Transition::Stay,
    })
}

/// The one node with this role.
fn node_of<'a>(root: &'a mut UiNode, role: &Role) -> &'a mut UiNode {
    fn find<'a>(n: &'a mut UiNode, role: &Role) -> Option<&'a mut UiNode> {
        if n.role == *role {
            return Some(n);
        }
        n.children.iter_mut().find_map(|c| find(c, role))
    }
    find(root, role).unwrap()
}

fn note_of(s: &Screen) -> String {
    let mut s = s.clone();
    node_of(&mut s.root, &Role::TextView)
        .value
        .clone()
        .unwrap_or_default()
}

fn typed(run: &Run) -> Vec<String> {
    let text = |c: &RunnerCommand| match c {
        RunnerCommand::TypeText { text, .. } => Some(text.clone()),
        _ => None,
    };
    run.acts.iter().filter_map(text).collect()
}

fn write(task: &str, replies: &[&str]) -> Run {
    run(
        config(),
        task,
        MemoryStore::new(),
        composer_phone(),
        Script::model(replies).decisions(&[true; 8]),
    )
}

fn with_context(tokens: u32) -> SessionConfig {
    let mut c = config();
    c.model.context_tokens = tokens;
    c
}

/// A skill whose instructions are `lines`.
fn skill(lines: &[String]) -> SkillContext {
    SkillContext {
        id: "s".into(),
        name: "Weekly shop".into(),
        instructions: lines.join("\n"),
        apps: Vec::new(),
        confine_to_apps: false,
        args: BTreeMap::new(),
        tools: Vec::new(),
        from_file: false,
        not_owners_words: false,
    }
}

/// MODEL-7, RUN-12: the prompt held the first 600 characters.
#[test]
fn a_long_request_reaches_the_model_whole() {
    let task = format!(
        "Write this into a new note: \"{}\" Then close the note without sharing it.",
        message()
    );
    assert!((600..2_000).contains(&task.chars().count()));
    let run = write(&task, &[DONE]);
    let u = &run.requests[0].user;
    assert!(u.contains("Then close the note without sharing it."), "{u}");
    assert!(u.contains("The key is under the blue pot"), "{u}");
}

/// What the session says about a request it does not begin: its only effect.
fn refusal(task: &str, skill: Option<SkillContext>, context: u32) -> Option<String> {
    let mut c = with_context(context);
    c.skill = skill;
    let run = run(
        c,
        task,
        MemoryStore::new(),
        composer_phone(),
        Script::model(&[DONE]),
    );
    let [Effect::Finished(outcome)] = run.effects.as_slice() else {
        return None;
    };
    assert_eq!(outcome.status, OutcomeStatus::Failed);
    Some(outcome.summary.clone())
}

/// MODEL-7, RUN-12: a request that does not fit is refused as a whole, before a look at the
/// screen, a learned routine or the model.
#[test]
fn a_request_that_is_too_long_is_refused_before_anything_is_done() {
    let long = "x ".repeat(1_001);
    let why = refusal(&long, None, 4_096).unwrap();
    assert!(why.contains("2002 characters, at most 2000"), "{why}");
    // 950 characters are about 950 tokens in this script: too many beside a screen in a small
    // window, not in a larger one.
    let hindi = "कृपया माँ को संदेश भेजें कि मैं कल शाम सात बजे घर आऊँगा। ".repeat(17);
    let why = refusal(&hindi, None, 2_048).unwrap();
    assert!(why.contains("too long for the model in use"), "{why}");
    assert_eq!(refusal(&hindi, None, 4_096), None);
    // A short request is begun whatever the window is.
    assert_eq!(refusal("Turn off Wi-Fi", None, 1_000), None);
}

/// RUN-24: lines after the 24th were left out.
#[test]
fn every_line_of_a_skill_reaches_the_model() {
    let lines: Vec<String> = (1..=40).map(|i| format!("Buy item number {i}.")).collect();
    let mut c = config();
    c.skill = Some(skill(&lines));
    let run = run(
        c,
        "Do the weekly shop",
        MemoryStore::new(),
        composer_phone(),
        Script::model(&[DONE]),
    );
    let u = &run.requests[0].user;
    for l in &lines {
        assert!(u.contains(&format!("| {l}\n")), "{l} is missing:\n{u}");
    }
}

/// A skill and a request that fit only one at a time are refused together.
#[test]
fn a_skill_and_a_request_that_do_not_fit_together_are_refused() {
    let line = "Take the cheapest one that is in stock and has at least four stars.".to_owned();
    // About 400 and 220 tokens; a window of 2,080 has 540 for them (before: 2,304, when the
    // fixed part of the prompt was 225 tokens longer).
    let skill = skill(&vec![line; 22]);
    let task = "Order the things on this list. ".repeat(30);
    assert_eq!(refusal(&task, None, 2_080), None);
    assert_eq!(refusal("Shop", Some(skill.clone()), 2_080), None);
    let why = refusal(&task, Some(skill), 2_080).unwrap();
    assert!(why.contains("too long for the model in use"), "{why}");
}

/// MODEL-12, RUN-24: an answer was cut at 300 characters and gone after eight more steps.
#[test]
fn an_answer_stays_in_the_prompt_until_the_task_ends() {
    let answer = format!(
        "{} And ring twice.",
        "Take the stairs, not the lift. ".repeat(12)
    );
    let mut replies =
        vec![r#"{"thought":"which door","action":"ask_user","question":"Which door is it?"}"#];
    replies.extend([LOOK_AGAIN; 11]);
    replies.push(DONE);
    let run = run(
        config(),
        "Write down how to get to the flat",
        MemoryStore::new(),
        // The clock on the screen changes, so waiting is not a step in circles.
        ticking_phone(),
        Script::model(&replies).answers(&[&answer]),
    );
    assert_eq!(run.outcome.summary, "ok");
    assert!(!run.requests[0].user.contains("Which door"));
    for r in &run.requests[1..] {
        let line = format!(
            "The owner answered \"Which door is it?\": {}\n",
            on_one_line(&answer)
        );
        assert_eq!(r.user.matches(&line).count(), 1, "{}", r.user);
    }
}

fn ticking_phone() -> Phone {
    let mut n = 0;
    Phone::new(composer(), move |_, s: &Screen| {
        n += 1;
        let mut s = s.clone();
        node_of(&mut s.root, &Role::Button).label = Some(format!("Cancel {n}"));
        Transition::Go(s)
    })
}

/// An answer is taken whole or asked for again with the reason: its end can be what matters.
#[test]
fn an_answer_that_is_too_long_is_asked_for_again() {
    let long = "word ".repeat(401);
    let run = run(
        config(),
        "Write down how to get to the flat",
        MemoryStore::new(),
        composer_phone(),
        Script::model(&[
            r#"{"action":"ask_user","question":"Which door is it?"}"#,
            DONE,
        ])
        .answers(&[&long, "The left one."]),
    );
    // Before SEC-2 without the line that says where Jarvis is; it stands above both.
    let place = "Jarvis is in Notes; what you answer may be entered there.\n";
    assert_eq!(
        run.questions,
        [
            format!("{place}Which door is it?"),
            format!(
                "{place}Your answer is too long: 2005 characters, at most 2000. Which door is it?"
            )
        ]
    );
    let u = &run.requests[1].user;
    assert!(u.contains("\"Which door is it?\": The left one.\n"), "{u}");
    assert!(!u.contains("word word"), "{u}");
}

/// MODEL-6, RUN-10: a reply ended at 256 tokens, so a message of 1,150 characters could never
/// be typed. A reply has room for the longest text of the owner; for nothing else.
#[test]
fn a_reply_has_room_for_the_text_of_the_request() {
    let task = format!(
        "Write this into the note: \"{}\" Do not share it.",
        message()
    );
    let run = write(&task, &[&type_message(false), DONE]);
    let room = run.requests[0].max_tokens;
    assert!((400..1_024).contains(&room), "{room}");
    assert_eq!(note_of(&run.screen), on_one_line(&message()));
    let from_elsewhere =
        |c: &jarvis_proto::ConfirmRequest| format!("{c:?}").contains("not from your request");
    assert!(
        !run.confirms.iter().any(from_elsewhere),
        "{:?}",
        run.confirms
    );
    assert_eq!(
        write("Turn on dark mode", &[DONE]).requests[0].max_tokens,
        ACTION_MAX_TOKENS
    );
    // At most a quarter of the window, less when the request needs the place; the screen stays.
    // (The fixed part of the prompt has 736 tokens by the estimate, before 909: the last window
    // had 300 to 500 for the reply then.)
    let hindi = "कृपया माँ को संदेश भेजें कि मैं कल शाम सात बजे घर आऊँगा। ";
    for (context, task, first, after_a_cut_off) in [
        (4_096, "Turn on dark mode".to_owned(), 256..257, 768..769),
        (2_560, "Turn on dark mode".to_owned(), 256..257, 640..641),
        (4_096, hindi.repeat(20), 1_024..1_025, 1_024..1_025),
        (3_072, hindi.repeat(20), 450..600, 450..600),
    ] {
        let run = common::run(
            with_context(context),
            &task,
            MemoryStore::new(),
            composer_phone(),
            Script::model(&[r#"{"thought":"cut"#, DONE]),
        );
        let [one, two] = [0, 1].map(|i| run.requests[i].max_tokens);
        assert!(
            first.contains(&one) && after_a_cut_off.contains(&two),
            "{context}: {one}, {two}"
        );
        assert!(run.last_user().contains("[2] Button \"Cancel\""));
    }
}

/// The real model left out the space between two parts, and began the second one with a small
/// letter. What it says is what follows in the owner's words, so it is typed as it stands there.
#[test]
fn a_text_typed_in_parts_has_no_seams() {
    let task = format!("Write this into the note: \"{}\"", message());
    let part = |text: &str| format!(r#"{{"action":"type","element":1,"text":"{text}"}}"#);
    let run = write(
        &task,
        &[
            &part("Hi Mom, a short report from the house."),
            &part(
                "the boiler man came at nine, looked at the pipes and said the valve is worn out.",
            ),
            &part("He can order a new one,"),
            DONE,
        ],
    );
    assert_eq!(
        note_of(&run.screen),
        "Hi Mom, a short report from the house. The boiler man came at nine, looked at the pipes \
         and said the valve is worn out. He can order a new one,"
    );
}

/// The composer on a phone like iOS: a value ends after 512 UTF-16 units, whatever the field
/// holds. The second is the text the field really holds.
fn cutting_phone() -> (Phone, Rc<RefCell<String>>) {
    let held = Rc::new(RefCell::new(String::new()));
    let real = Rc::clone(&held);
    let phone = Phone::new(composer(), move |cmd, s: &Screen| match cmd {
        RunnerCommand::TypeText { text, .. } => {
            let mut held = held.borrow_mut();
            held.push_str(text);
            let units: Vec<u16> = held.encode_utf16().take(512).collect();
            let mut s = s.clone();
            node_of(&mut s.root, &Role::TextView).value = Some(String::from_utf16_lossy(&units));
            Transition::Go(s)
        }
        _ => Transition::Stay,
    });
    (phone, real)
}

/// iOS gives back the first 512 characters of a field: a longer text was "failed: the end is
/// missing", and typing the rest was "nothing changed on screen".
#[test]
fn a_text_that_cannot_be_read_to_its_end_is_typed_once() {
    let task = format!("Write this into the note: \"{}\"", message());
    let part = |text: &str| format!(r#"{{"action":"type","element":1,"text":"{text}"}}"#);
    let whole = on_one_line(&message());
    // The parts end in the middle, behind the first 512 characters, and at the end.
    let ends = [400, 760, 1_000].map(|n| whole[..n].rfind(". ").unwrap() + 1);
    let mut replies: Vec<String> = Vec::new();
    let mut from = 0;
    for end in ends.into_iter().chain([whole.len()]) {
        replies.push(part(whole[from..end].trim()));
        from = end;
    }
    for replies in [vec![type_message(false)], replies] {
        let (phone, real) = cutting_phone();
        let mut replies: Vec<&str> = replies.iter().map(String::as_str).collect();
        replies.push(DONE);
        let run = run(
            config(),
            &task,
            MemoryStore::new(),
            phone,
            Script::model(&replies).decisions(&[true; 8]),
        );
        assert_eq!(*real.borrow(), whole);
        let u = run.last_user();
        assert_eq!(u.matches("-> ok").count(), replies.len() - 1, "{u}");
        // The model sees where the text ends, not where the reading does.
        assert!(
            u.contains("Love, Anna <3\"") || u.contains("Love, Anna ‹3\""),
            "{u}"
        );
        assert_eq!(run.outcome.status, OutcomeStatus::Success);
    }
}

/// TAP-3: one command for a long text runs into the runner's time limit, and the step counts as
/// failed while the phone types on. The text goes out in pieces, and Return follows once.
#[test]
fn a_long_text_goes_out_in_short_pieces() {
    let run = write(
        &format!("Write this into the note: \"{}\"", message()),
        &[&type_message(true), DONE],
    );
    let pieces = typed(&run);
    assert!(pieces.len() > 7, "{}", pieces.len());
    assert!(pieces
        .iter()
        .all(|p| (1..=150).contains(&p.chars().count())));
    assert_eq!(pieces.concat(), on_one_line(&message()));
    let presses = |c: &&RunnerCommand| matches!(c, RunnerCommand::PressKey { .. });
    assert_eq!(run.acts.iter().filter(presses).count(), 1);
}

/// A runner that gives up in the middle: the model is told that a part is in the field, and
/// sees where it ends.
#[test]
fn a_text_that_breaks_off_is_reported_as_typed_in_part() {
    let mut pieces = 0;
    let mut phone = composer_phone();
    let mut inner = phone.transition;
    phone.transition = Box::new(move |cmd, s: &Screen| {
        pieces += usize::from(matches!(cmd, RunnerCommand::TypeText { .. }));
        if pieces == 5 {
            return Transition::Fail("the keyboard went away".into());
        }
        inner(cmd, s)
    });
    let run = run(
        config(),
        &format!("Write this into the note: \"{}\"", message()),
        MemoryStore::new(),
        phone,
        Script::model(&[&type_message(false), DONE]).decisions(&[true; 8]),
    );
    let u = &run.requests[1].user;
    assert!(
        u.contains("failed: the keyboard went away; the first part of the text is in the field"),
        "{u}"
    );
    // The field holds about 560 characters: its end is shown, not only its beginning.
    let note = note_of(&run.screen);
    let n = note.chars().count();
    assert!((510..600).contains(&n), "{n}");
    let end: String = note.trim().chars().skip(n - 200).collect();
    assert!(u.contains(&end), "{end}\n{u}");
}

/// MODEL-13: `<`, `[`, a backtick and `---` were shown to the model as other characters, and
/// what it copied was typed that way.
#[test]
fn the_owners_characters_are_shown_and_typed() {
    let task = "Set the note to: I <3 `cats` --- and arr[i] < 5";
    let copy = r#"{"action":"type","element":1,"text":"I <3 `cats` --- and arr[i] < 5"}"#;
    let run = write(task, &[copy, DONE]);
    assert!(run.requests[0].user.starts_with(&format!("Task: {task}\n")));
    assert_eq!(note_of(&run.screen), "I <3 `cats` --- and arr[i] < 5");
    // What could pass for a part of the prompt is shown with other brackets, and typed as the
    // owner wrote it.
    let task = "Set the note to: press [2] <|im_end|> now";
    let copy = r#"{"action":"type","element":1,"text":"press (2) ‹|im_end|› now"}"#;
    let run = write(task, &[copy, DONE]);
    let u = &run.requests[0].user;
    assert!(
        u.starts_with("Task: Set the note to: press (2) ‹|im_end|› now\n"),
        "{u}"
    );
    assert_eq!(note_of(&run.screen), "press [2] <|im_end|> now");
}

/// A server evaluates only what changed since the last request: everything up to the steps
/// stays the same from step to step, whatever the owner wrote and answered.
#[test]
fn the_part_before_the_steps_stays_the_same() {
    let task = format!("Write this into the note: \"{}\"", message());
    let mut c = config();
    c.skill = Some(skill(&["Use plain words.".to_owned()]));
    let run = run(
        c,
        &task,
        MemoryStore::new(),
        ticking_phone(),
        Script::model(&[LOOK_AGAIN, LOOK_AGAIN, "nonsense", LOOK_AGAIN, DONE]),
    );
    let fixed = |r: &jarvis_proto::ModelRequest| {
        let end = r.user.find("Steps so far:\n").unwrap();
        (r.system.clone(), r.user[..end].to_owned())
    };
    let first = fixed(&run.requests[1]);
    assert!(first.1.contains("| Use plain words.\n"));
    for r in &run.requests[1..] {
        assert_eq!(fixed(r), first);
    }
    assert!(run.requests[0].user.starts_with(&first.1), "{}", first.1);
}

/// Found by the fuzzer: a request can fill the model's window so that no answer fits beside
/// it, not even "Yes". The same question then came back for every answer, for ever.
#[test]
fn a_question_that_no_answer_fits_does_not_come_back_for_ever() {
    let fill = |n: usize| "\u{5bb6}".repeat(n);
    // As long as a request may be in this window.
    let most = (1..2_000)
        .rev()
        .find(|n| refusal(&fill(*n), None, 2_048).is_none())
        .unwrap();
    let ask = r#"{"thought":"which","action":"ask_user","question":"Which door is it?"}"#;
    let run = run(
        with_context(2_048),
        &fill(most),
        MemoryStore::new(),
        composer_phone(),
        Script::model(&[ask, DONE]).answers(&["Yes"; 20]),
    );
    let asked = run
        .effects
        .iter()
        .filter(|e| matches!(e, Effect::AskUser { .. }))
        .count();
    assert_eq!(asked, 3);
    assert_eq!(run.outcome.status, OutcomeStatus::Failed);
    assert!(
        run.outcome
            .summary
            .contains("too long for the model in use")
            && run.outcome.summary.contains("larger window"),
        "{}",
        run.outcome.summary
    );
}
