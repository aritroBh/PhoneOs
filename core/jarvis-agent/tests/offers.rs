//! What a request offers: an action is held to the elements it can work on, in the grammar and in
//! the schema alike, and a model that is held to them cannot waste a step on a button that takes
//! no text or on a greyed-out Send. The session refuses all of that as before.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Effect, Event, ModelOutput, ModelRequest, Observation, Role, Screen, SessionConfig, TaskSpec,
    TimedEvent, UiNode,
};
use jarvis_testkit::gbnf::Grammar;
use serde_json::Value;

/// The usual settings, with a model that can be held to a grammar.
fn held() -> SessionConfig {
    let mut c = config();
    c.model.supports_grammar = true;
    c
}

/// A page of an app with these controls.
fn page(children: Vec<UiNode>) -> Screen {
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![window]);
    screen("com.example.mail", "Mail", root, false)
}

fn observed(screen: &Screen) -> Event {
    Event::Observed(Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

/// A session in front of `screen` and its first request, in a conversation as the app has it or
/// with whole prompts.
fn asked_on(config: SessionConfig, screen: &Screen, conversing: bool) -> (Session, ModelRequest) {
    let session = Session::new(
        config,
        TaskSpec::new("t", "Answer Nadia"),
        MemoryStore::new(),
    );
    let mut session = if conversing {
        session.conversing()
    } else {
        session
    };
    session.step(TimedEvent::new(0, Event::Start));
    match session.step(TimedEvent::new(100, observed(screen))) {
        Effect::Infer(request) => (session, request),
        other => panic!("{other:?}"),
    }
}

/// Whether `request` allows `reply` (without its thought). Grammar and schema must agree.
fn offers(request: &ModelRequest, reply: &str) -> bool {
    let reply = reply.replacen('{', "{\"thought\":\"\",", 1);
    let grammar = Grammar::read(request.grammar.as_deref().expect("a grammar"));
    let schema: Value = serde_json::from_str(request.json_schema.as_deref().unwrap()).unwrap();
    let allowed = grammar.allows(&reply);
    let value = serde_json::from_str(&reply).unwrap();
    assert_eq!(schema_allows(&schema, &value), allowed, "{reply}");
    allowed
}

/// SMA-1. Seen: `type` into the button "Reply", into a wheel and into a text; "Send" tapped six
/// times while it was greyed out.
#[test]
fn each_action_is_offered_only_where_it_can_work() {
    let mut greyed = node(Role::Button, "Send", rect(300.0, 60.0, 80.0, 40.0));
    greyed.enabled = false;
    let to = UiNode::new(Role::TextField, rect(16.0, 200.0, 361.0, 40.0))
        .with_label("To")
        .with_placeholder("Name")
        .with_value("Name");
    let written = UiNode::new(Role::TextView, rect(16.0, 300.0, 361.0, 200.0))
        .with_label("Message")
        .with_value("Hello");
    // The last row lies under a banner that takes its touches.
    let under = node(Role::Button, "Attach", rect(16.0, 600.0, 361.0, 40.0));
    let over = node(Role::Button, "Rate us", rect(0.0, 590.0, 393.0, 60.0));
    let screen = page(vec![
        greyed,
        node(Role::Button, "Reply", rect(16.0, 120.0, 200.0, 44.0)),
        to,
        written,
        node(Role::Picker, "Hour", rect(16.0, 520.0, 361.0, 60.0)),
        under,
        over,
        text("Signature", rect(16.0, 700.0, 361.0, 30.0)),
    ]);
    let at = |label: &str| index_of(&screen, label);
    for conversing in [false, true] {
        let (_, request) = asked_on(held(), &screen, conversing);
        let offered = |action: &str, label: &str, rest: &str| {
            let reply = format!(
                "{{\"action\":\"{action}\",\"element\":{}{rest}}}",
                at(label)
            );
            offers(&request, &reply)
        };
        for (label, tap, takes_text, holds_text) in [
            ("Send", false, false, false),
            ("Reply", true, false, false),
            ("To", true, true, false),
            ("Message", true, true, true),
            ("Hour", true, false, false),
            ("Attach", false, false, false),
            ("Rate us", true, false, false),
            ("Signature", true, false, false),
        ] {
            assert_eq!(offered("tap", label, ""), tap, "tap {label}");
            assert_eq!(offered("long_press", label, ""), tap, "hold {label}");
            let typed = offered("type", label, ",\"text\":\"Hi\"");
            assert_eq!(typed, takes_text, "type {label}");
            assert_eq!(offered("clear", label, ""), holds_text, "clear {label}");
        }
        // Every way out stays.
        for reply in [
            r#"{"action":"done"}"#,
            r#"{"action":"fail","reason":"no"}"#,
            r#"{"action":"press_home"}"#,
            r#"{"action":"open_app","app":"Mail"}"#,
            r#"{"action":"ask_user","question":"Who?"}"#,
            r#"{"action":"scroll","direction":"down"}"#,
            r#"{"action":"scroll","direction":"up"}"#,
            r#"{"action":"swipe","direction":"left"}"#,
            r#"{"action":"wait"}"#,
        ] {
            assert!(offers(&request, reply), "{reply}");
        }
    }
}

/// Without a field there is nothing to type into or to clear, so neither is an action.
#[test]
fn a_page_without_a_field_offers_no_typing() {
    let screen = page(vec![node(
        Role::Button,
        "Reply",
        rect(16.0, 120.0, 200.0, 44.0),
    )]);
    let (_, request) = asked_on(held(), &screen, true);
    let grammar = request.grammar.unwrap();
    let actions = grammar
        .lines()
        .find(|l| l.starts_with("action ::= "))
        .unwrap();
    for missing in ["act-type", "act-clear"] {
        assert!(!actions.contains(missing), "{actions}");
    }
    assert!(actions.contains("act-tap"), "{actions}");
}

/// The offer is a help and not the check: whoever is not held to it is refused as before.
#[test]
fn what_is_not_offered_is_still_refused() {
    let mut greyed = node(Role::Button, "Send", rect(300.0, 60.0, 80.0, 40.0));
    greyed.enabled = false;
    let screen = page(vec![
        greyed,
        node(Role::Button, "Reply", rect(16.0, 120.0, 200.0, 44.0)),
    ]);
    for (reply, why) in [
        (
            format!(
                r#"{{"action":"tap","element":{}}}"#,
                index_of(&screen, "Send")
            ),
            "is disabled",
        ),
        (
            format!(
                r#"{{"action":"type","element":{},"text":"Hi"}}"#,
                index_of(&screen, "Reply")
            ),
            "is a button, not a text input",
        ),
    ] {
        let (mut session, request) = asked_on(held(), &screen, false);
        assert!(!offers(&request, &reply), "{reply}");
        let next = session.step(TimedEvent::new(
            200,
            Event::ModelOutput(ModelOutput { text: reply }),
        ));
        let Effect::Infer(request) = next else {
            panic!("{next:?}")
        };
        assert!(request.user.contains(why), "{}", request.user);
    }
}

// ---- what came to nothing ----------------------------------------------------------------------

/// A button without an effect, one that counts its taps in its label, and a field.
fn counting(taps: u32) -> Screen {
    page(vec![
        node(Role::Button, "Search", rect(16.0, 120.0, 200.0, 44.0)),
        node(
            Role::Button,
            &format!("More ({taps})"),
            rect(16.0, 200.0, 200.0, 44.0),
        ),
        node(Role::Button, "Menu", rect(16.0, 280.0, 200.0, 44.0)),
    ])
}

fn counting_phone() -> Phone {
    let mut taps_so_far = 0;
    Phone::new(counting(0), move |cmd, s: &Screen| {
        if taps(cmd, s, &format!("More ({taps_so_far})")) {
            taps_so_far += 1;
            return Transition::Go(counting(taps_so_far));
        }
        Transition::Stay
    })
}

/// The requests of a run with `script` on `phone`, as a model held to a grammar gets them.
fn requests(phone: Phone, script: &[&str]) -> Vec<ModelRequest> {
    let mut script = script.to_vec();
    script.push(r#"{"action":"fail","reason":"enough"}"#);
    let run = run(
        held(),
        "Find the bill",
        MemoryStore::new(),
        phone,
        Script::model(&script),
    );
    assert_eq!(run.requests.len(), script.len(), "{:?}", run.outcome);
    run.requests
}

/// Which of `requests` allow `reply`.
fn offered_at(requests: &[ModelRequest], reply: &str) -> Vec<bool> {
    requests.iter().map(|r| offers(r, reply)).collect()
}

/// SMA-2. Seen in 8 to 10 runs of 33: "Search" tapped, nothing changed, tapped again, and the
/// third time ended the run as "Stuck". The first may have come too early, so it stays once more;
/// then it is not offered until the screen is another one.
#[test]
fn a_step_that_did_nothing_twice_is_not_offered_until_the_screen_changes() {
    let search = r#"{"action":"tap","element":1}"#;
    let hold = r#"{"action":"long_press","element":1}"#;
    let more = r#"{"action":"tap","element":2}"#;
    let r = requests(counting_phone(), &[search, search, more, search, hold]);
    let offered = offered_at(&r, search);
    assert_eq!(offered, [true, true, false, true, true, true]);
    // Only that step on that control.
    for other in [hold, more, r#"{"action":"tap","element":3}"#] {
        assert!(offers(&r[2], other), "{other}");
    }
    // It is said, once, and what to do instead.
    let said = "That did nothing here twice, so it is not offered again on this screen.";
    let told: Vec<bool> = r.iter().map(|r| r.user.contains(said)).collect();
    assert_eq!(told, [false, false, true, false, false, false]);
}

/// A press is the same one however long it is, and a scroll down is the finger going up like a
/// swipe up: twice the one, or one of each, is twice.
#[test]
fn the_same_step_in_other_words_counts_too() {
    let down = r#"{"action":"scroll","direction":"down"}"#;
    let up = r#"{"action":"swipe","direction":"up"}"#;
    let r = requests(counting_phone(), &[down, up]);
    for reply in [down, up] {
        assert_eq!(offered_at(&r, reply), [true, true, false], "{reply}");
    }
    for way in [
        r#"{"action":"scroll","direction":"up"}"#,
        r#"{"action":"scroll","direction":"left"}"#,
    ] {
        assert!(offers(&r[2], way), "{way}");
    }
    let short = r#"{"action":"long_press","element":1,"duration_ms":600}"#;
    let long = r#"{"action":"long_press","element":1,"duration_ms":2000}"#;
    let r = requests(counting_phone(), &[short, long]);
    assert_eq!(offered_at(&r, long), [true, true, false]);
}

/// After a wait that changed nothing only a longer one is of use, and after the longest none.
#[test]
fn a_wait_that_changed_nothing_is_followed_by_a_longer_one() {
    let wait = |ms: u32| format!(r#"{{"action":"wait","ms":{ms}}}"#);
    let (short, middle, long) = (wait(500), wait(3_000), wait(10_000));
    let more = r#"{"action":"tap","element":2}"#;
    let r = requests(counting_phone(), &[&short, &middle, &long, more]);
    let bare = r#"{"action":"wait"}"#;
    assert_eq!(offered_at(&r, bare), [true, false, false, false, true]);
    // 500 is sent as a wait of one second.
    let second = wait(1_000);
    assert_eq!(offered_at(&r, &second), [true, false, false, false, true]);
    assert_eq!(offered_at(&r, &middle), [true, true, false, false, true]);
    assert_eq!(offered_at(&r, &long), [true, true, true, false, true]);
    assert!(r[3].user.contains("waiting is not offered here any more"));
}

/// Home on the Home Screen has nothing to change: once shows it.
#[test]
fn home_on_the_home_screen_is_offered_once() {
    let icons = vec![
        node(Role::Button, "Mail", rect(20.0, 100.0, 64.0, 64.0)),
        node(Role::Button, "Notes", rect(110.0, 100.0, 64.0, 64.0)),
    ];
    let home = Screen {
        app_bundle_id: "com.apple.springboard".into(),
        ..page(icons)
    };
    let mail = page(vec![node(
        Role::Button,
        "Inbox",
        rect(16.0, 120.0, 200.0, 44.0),
    )]);
    let phone = Phone::new(home.clone(), move |cmd, s: &Screen| match cmd {
        jarvis_proto::RunnerCommand::PressKey { .. } => Transition::Go(home.clone()),
        _ if taps(cmd, s, "Mail") => Transition::Go(mail.clone()),
        _ => Transition::Stay,
    });
    let press = r#"{"action":"press_home"}"#;
    let r = requests(
        phone,
        &[press, r#"{"action":"tap","element":"@Mail"}"#, press],
    );
    assert_eq!(offered_at(&r, press), [true, false, true, true]);
}

/// What was refused is refused again as long as the screen is the same.
#[test]
fn a_refused_step_is_not_offered_again_on_that_screen() {
    let icons = vec![
        node(Role::Button, "Passwords", rect(20.0, 100.0, 64.0, 64.0)),
        node(Role::Button, "Notes", rect(110.0, 100.0, 64.0, 64.0)),
    ];
    let home = Screen {
        app_bundle_id: "com.apple.springboard".into(),
        ..page(icons)
    };
    let denied = format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(&home, "Passwords")
    );
    let r = requests(Phone::still(home), &[&denied]);
    assert!(r[1].user.contains("on the deny list"), "{}", r[1].user);
    assert_eq!(offered_at(&r, &denied), [true, false]);
}

/// A step that worked and led back here is a circle: the third time the session refuses it, so it
/// is not offered then.
#[test]
fn a_step_the_session_would_refuse_as_repeated_is_not_offered() {
    let list = counting(0);
    let menu = page(vec![node(
        Role::Button,
        "Close",
        rect(16.0, 120.0, 200.0, 44.0),
    )]);
    let phone = Phone::new(list.clone(), move |cmd, s: &Screen| {
        if taps(cmd, s, "Menu") {
            return Transition::Go(menu.clone());
        }
        match taps(cmd, s, "Close") {
            true => Transition::Go(list.clone()),
            false => Transition::Stay,
        }
    });
    let (open, close) = (
        r#"{"action":"tap","element":3}"#,
        r#"{"action":"tap","element":1}"#,
    );
    let r = requests(phone, &[open, close, open, close]);
    // At 1 and 3 the menu is open.
    assert_eq!(offered_at(&r, open), [true, false, true, false, false]);
    assert!(offers(&r[4], close), "the other rows stay");
}

/// The name of an app is a text, which no offer can keep from being written: opening the app in
/// front is answered with what it is.
#[test]
fn opening_the_app_in_front_says_that_it_is_open() {
    let mut c = held();
    c.known_apps
        .push(jarvis_proto::AppInfo::new("com.example.mail", "Mail"));
    let run = run(
        c,
        "Find the bill",
        MemoryStore::new(),
        counting_phone(),
        Script::model(&[
            r#"{"action":"open_app","app":"Mail"}"#,
            r#"{"action":"fail"}"#,
        ]),
    );
    let told = run.last_user();
    assert!(
        told.contains("; it was open already: go on from this screen"),
        "{told}"
    );
}

// ---- questions to the owner ---------------------------------------------------------------------

const ASK: &str = r#"{"action":"ask_user","question":"Which bill?"}"#;
const MORE: &str = r#"{"action":"tap","element":2}"#;
const WAIT: &str = r#"{"action":"wait","ms":1000}"#;

/// Which requests of a run with `script` offer a question to the owner, who gives `answers` and
/// says `yes` to what needs a yes.
fn asking(phone: Phone, script: &[&str], answers: &[&str], yes: bool) -> Vec<bool> {
    let mut script = script.to_vec();
    script.push(r#"{"action":"fail","reason":"enough"}"#);
    let run = run(
        held(),
        "Find the bill",
        MemoryStore::new(),
        phone,
        Script::model(&script).answers(answers).decisions(&[yes; 9]),
    );
    assert_eq!(run.requests.len(), script.len(), "{:?}", run.outcome);
    assert_eq!(run.questions.len(), answers.len());
    offered_at(&run.requests, ASK)
}

/// SMA-4. Seen: the same question in five wordings, each right after the answer to the one
/// before it. With an answer the model does something first; to wait is nothing.
#[test]
fn after_an_answer_the_model_acts_before_it_asks_again() {
    let bill = "I can't say more than what I asked for. Decide yourself.";
    let offered = asking(counting_phone(), &[ASK, WAIT, MORE], &[bill], true);
    assert_eq!(offered, [true, false, false, true]);
    // A step that came to nothing was one, too.
    let search = r#"{"action":"tap","element":1}"#;
    let offered = asking(counting_phone(), &[ASK, search], &[bill], true);
    assert_eq!(offered, [true, false, true]);
    // And one the owner did not want: what they want instead is a question.
    let delete = page(vec![node(
        Role::Button,
        "Delete all bills",
        rect(16.0, 120.0, 200.0, 44.0),
    )]);
    let offered = asking(Phone::still(delete), &[ASK, search], &[bill], false);
    assert_eq!(offered, [true, false, true]);
}

/// The screen that changed by itself has something new to ask about.
#[test]
fn a_new_screen_ends_the_bar_on_questions() {
    let phone = Phone::new(counting(0), |cmd, _| match cmd {
        jarvis_proto::RunnerCommand::Wait { ms: 1000 } => Transition::Go(counting(7)),
        _ => Transition::Stay,
    });
    let offered = asking(phone, &[ASK, WAIT], &["The last one"], true);
    assert_eq!(offered, [true, false, true]);
}

/// A question as the answer may be asked back, once.
#[test]
fn a_question_as_the_answer_may_be_asked_back_once() {
    for back in [
        "Which ones are there?",
        "Welche gibt es denn?",
        "どれがありますか？",
        "ما الخيارات المتاحة؟",
        "Ποιοι υπάρχουν;",
        "which ones are there",
    ] {
        let answers = [back, back];
        let offered = asking(counting_phone(), &[ASK, ASK, MORE], &answers, true);
        assert_eq!(offered, [true, true, false, true], "{back}");
        // With the answer to the question back it goes on.
        let answers = [back, "The last one"];
        let offered = asking(counting_phone(), &[ASK, ASK], &answers, true);
        assert_eq!(offered, [true, true, false], "{back}");
    }
}

/// It is left out of the offer, not refused: a model that is not held to a grammar is not told
/// off for a second question, and the owner gets it.
#[test]
fn a_question_that_is_not_offered_is_still_asked() {
    let other = r#"{"action":"ask_user","question":"Which year?"}"#;
    let run = run(
        config(),
        "Find the bill",
        MemoryStore::new(),
        counting_phone(),
        Script::model(&[ASK, other, r#"{"action":"fail","reason":"enough"}"#])
            .answers(&["The last one", "This year"]),
    );
    assert_eq!(run.questions.len(), 2);
}
