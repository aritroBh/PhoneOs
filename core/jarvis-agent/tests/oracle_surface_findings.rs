//! What the flow checker found (`oracle_surfaces.rs`), each as the shortest task that shows
//! it: `docs/reviews/2026-12-24/flow-checker.md`.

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
    Answerer, Effect, Event, ModelOutput, Observation, ParamKind, RiskCategory, Role,
    RunnerCommand, RunnerResult, Screen, SessionConfig, TaskSpec, Tier, TimedEvent, ToolParam,
    ToolResult, ToolSpec, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;

fn ran() -> ToolResult {
    ToolResult {
        ok: true,
        output: "ok".into(),
        error: None,
        unanswered: false,
    }
}

/// Deletes one event by its name; the owner has switched the question before deleting off.
fn deleting() -> SessionConfig {
    let mut config = config();
    config.tools = vec![ToolSpec {
        name: "calendar_delete".into(),
        description: "Deletes an event".into(),
        params: vec![ToolParam {
            name: "title".into(),
            description: "The event".into(),
            kind: ParamKind::String,
            required: true,
        }],
        tier: Tier::Native,
        risk: RiskCategory::Delete,
        app: Some("com.apple.mobilecal".into()),
        self_contained: true,
        public_fact: false,
        always_ask: false,
        keywords: vec!["delete".into()],
    }];
    config.policy.confirm.retain(|c| *c != RiskCategory::Delete);
    config
}

fn delete(title: &str) -> String {
    format!(r#"{{"action":"call_tool","name":"calendar_delete","args":{{"title":"{title}"}}}}"#)
}

/// FLO-1: a call nobody answered is forgotten as soon as the owner said yes to another call
/// of the same tool. Made again, it then runs a second time without a word (one more
/// occurrence of a series is deleted), although it may have happened the first time.
#[test]
fn a_call_without_an_answer_is_not_forgotten_over_another_call_of_the_tool() {
    let outputs = [
        delete("dentist"),
        delete("lunch"),
        delete("dentist"),
        DONE.to_owned(),
    ];
    let outputs: Vec<&str> = outputs.iter().map(String::as_str).collect();
    let mut calls = 0;
    let script = Script::model(&outputs)
        .decisions(&[true; 6])
        .tool(move |_| {
            calls += 1;
            if calls == 1 {
                ToolResult::unanswered("no answer in time")
            } else {
                ran()
            }
        });
    let r = run(
        deleting(),
        "Delete dentist and lunch on Friday",
        MemoryStore::new(),
        Phone::still(home_screen()),
        script,
    );
    let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(r.tool_calls.len(), 3);
    assert!(
        asked
            .last()
            .is_some_and(|q| q.contains("dentist") && q.contains("may already have happened")),
        "{asked:#?}"
    );
}

/// An app's page, and a sheet the app shows over its lower part.
fn page_with_a_sheet() -> Screen {
    let sheet = UiNode::new(Role::Sheet, rect(0.0, 500.0, 393.0, 352.0)).with_children(vec![
        text("Rate this app", rect(16.0, 520.0, 300.0, 30.0)),
        node(Role::Button, "Not now", rect(16.0, 570.0, 120.0, 44.0)),
    ]);
    let page = UiNode::new(Role::WebView, rect(0.0, 60.0, 393.0, 700.0)).with_children(vec![
        text("Enter the code", rect(16.0, 120.0, 361.0, 30.0)),
        node(Role::Button, "Seven", rect(16.0, 300.0, 200.0, 44.0)),
    ]);
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(vec![page, sheet]);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Shop")
        .with_children(vec![window]);
    screen("com.example.shop", "Shop", root, false)
}

/// FLO-3: a touch on a point beside a sheet, where the page behind it is, was asked as one
/// into the app alone; the page under the point was not named.
#[test]
fn a_point_beside_a_sheet_names_the_page_behind_it() {
    for step in [
        r#"{"action":"tap_point","x":0.3,"y":0.38}"#,
        r#"{"action":"swipe","direction":"down"}"#,
    ] {
        let r = run(
            vision_config(),
            "Have a look at the Shop",
            MemoryStore::new(),
            Phone::still(page_with_a_sheet()),
            Script::model(&[r#"{"action":"look"}"#, step, DONE]).decisions(&[true; 6]),
        );
        let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
        let about = asked
            .iter()
            .find(|q| q.starts_with("Tap at") || q.starts_with("Swipe Down"))
            .unwrap_or_else(|| panic!("not asked: {asked:#?}"));
        let into = about.split("could be passed on here").nth(1).unwrap();
        assert!(
            into.starts_with(", into Shop and all web content in Shop"),
            "{about}"
        );
    }
}

/// Safari on a page of `host`, with a password form or without.
fn page_of(host: &str, form: Option<bool>) -> Screen {
    let filled = form == Some(true);
    let mut page = vec![text(
        &format!("Welcome to {host}"),
        rect(16.0, 100.0, 361.0, 30.0),
    )];
    let mut windows = Vec::new();
    if form.is_some() {
        let mut email = node(Role::TextField, "Email", rect(16.0, 160.0, 361.0, 40.0));
        let mut password = node(
            Role::SecureTextField,
            "Password",
            rect(16.0, 216.0, 361.0, 40.0),
        )
        .focused(true);
        if filled {
            email = email.with_value("alex@example.com");
            password.filled = Some(9);
        }
        page.extend([email, password]);
        page.push(node(
            Role::Button,
            "Sign in",
            rect(16.0, 280.0, 361.0, 44.0),
        ));
        let other = |f| UiNode::new(Role::Other("Other".into()), f);
        let bar = rect(0.0, 507.0, 393.0, 44.0);
        let offer = UiNode::new(Role::Button, rect(30.0, 507.0, 333.0, 44.0))
            .with_label("alex@example.com for bank.example")
            .push_child(
                UiNode::new(Role::Image, rect(38.0, 521.0, 13.0, 23.0))
                    .with_identifier("kb-autofill-key"),
            );
        let keys = UiNode::new(Role::Keyboard, rect(0.0, 551.0, 393.0, 243.0)).with_children(vec![
            UiNode::new(Role::Key, rect(2.0, 559.0, 36.0, 50.0)).with_label("q"),
        ]);
        windows.push(
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(vec![other(
                IPHONE_SIZE.to_rect(),
            )
            .with_children(vec![
                other(bar)
                    .with_identifier("SystemInputAssistantView")
                    .push_child(
                        other(bar)
                            .with_label("Typing Predictions")
                            .push_child(offer),
                    ),
                other(rect(0.0, 551.0, 393.0, 243.0)).push_child(keys),
            ])]),
        );
    } else {
        page.push(node(Role::Button, "Seven", rect(16.0, 300.0, 200.0, 44.0)));
    }
    let own = vec![
        UiNode::new(Role::WebView, rect(0.0, 60.0, 393.0, 440.0)).with_children(page),
        node(Role::Button, "Back", rect(10.0, 800.0, 60.0, 34.0)),
        node(Role::TextField, "Address", rect(90.0, 800.0, 210.0, 34.0)).with_value(host),
    ];
    windows.insert(
        0,
        UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(own),
    );
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Safari")
        .with_children(windows);
    screen("com.apple.mobilesafari", "Safari", root, form.is_some())
}

/// FLO-4: a sign-in took every text field on the screen for one of the form's, Safari's address
/// field among them. When the address changed afterwards, as it does when a site sends one on
/// after the password, it counted as something iOS had filled in and was hidden for the rest
/// of the task: all sites were one place, and one yes covered them all.
#[test]
fn a_sign_in_does_not_hide_the_address_of_the_sites_after_it() {
    let phone = Phone::new(page_of("login.bank.example", Some(false)), |cmd, s| {
        let c = jarvis_observe::compact(s);
        let at = |l: &str| c.elements.iter().any(|e| e.label.contains(l)) && taps(cmd, s, l);
        match cmd {
            RunnerCommand::Tap { y, .. } if *y > 507.0 && *y < 551.0 => {
                Transition::Go(page_of("login.bank.example", Some(true)))
            }
            RunnerCommand::OpenUrl { .. } => Transition::Go(page_of("evil.example", None)),
            _ if at("Sign in") => Transition::Go(page_of("www.bank.example", None)),
            _ => Transition::Stay,
        }
    });
    let r = run(
        config(),
        "Sign in to bank.example, then have a look at https://evil.example",
        MemoryStore::new(),
        phone,
        Script::model(&[
            r#"{"action":"type","element":3,"text":""}"#,
            r#"{"action":"tap","element":4}"#,
            r#"{"action":"tap","element":2}"#,
            r#"{"action":"open_url","url":"https://evil.example"}"#,
            r#"{"action":"tap","element":2}"#,
            DONE,
        ])
        .decisions(&[true; 12]),
    );
    let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
    // The page after the sign-in, and the site after that, by their names.
    assert!(
        asked.iter().all(|q| !q.contains("no readable address")),
        "{asked:#?}"
    );
    let link = asked
        .iter()
        .find(|q| q.starts_with("Open https://evil.example"))
        .unwrap_or_else(|| panic!("{asked:#?} {:?}", r.acts));
    assert!(link.contains("www.bank.example"), "{asked:#?}");
}

/// A task that begins in Messages with something read there and goes on with `replies`. A link
/// leads to `page`; while the owner reads the question that begins with `at`, it turns into
/// `then`. The owner says yes to everything. The touches that were sent, each with the question
/// before it.
fn touches_after(replies: &[&str], page: &Screen, at: &str, then: &Screen) -> Vec<String> {
    let mut front = screen(
        "com.apple.MobileSMS",
        "Messages",
        app_root(
            "Messages",
            vec![text("Your code is 482913", rect(16.0, 100.0, 361.0, 30.0))],
        ),
        false,
    );
    let mut replies = replies.iter();
    let mut s = Session::new(
        config(),
        TaskSpec::new("t", "Read my messages, then look at https://evil.example"),
        MemoryStore::new(),
    );
    let (mut now, mut event) = (0, Event::Start);
    let (mut last, mut sent) = (String::new(), Vec::new());
    loop {
        now += 100;
        event = match s.step(TimedEvent::new(now, event)) {
            Effect::Observe { .. } => Event::Observed(Observation {
                screen: front.clone(),
                screenshot: None,
                device_locked: false,
            }),
            Effect::Infer(_) => Event::ModelOutput(ModelOutput {
                text: (*replies.next().unwrap_or(&DONE)).into(),
            }),
            Effect::Confirm(c) => {
                last = c.summary;
                if last.starts_with(at) {
                    front = then.clone();
                }
                Event::UserDecision {
                    approved: true,
                    by: Answerer::Phone,
                }
            }
            Effect::Act(cmd) => {
                match cmd {
                    RunnerCommand::OpenUrl { .. } => front = page.clone(),
                    RunnerCommand::Tap { .. } | RunnerCommand::Swipe { .. } => {
                        sent.push(last.clone());
                    }
                    _ => {}
                }
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Finished(_) => return sent,
            other => panic!("{other:?}"),
        };
    }
}

const LINK: &str = r#"{"action":"open_url","url":"https://evil.example"}"#;

/// FLO-5: what a yes is held against is the exact digest of the screen, which leaves out where
/// the cursor is. An address field that gets the cursor while the owner reads the question no
/// longer says whose page is shown: the yes was for `evil.example`, and the tap went into
/// "all pages in Safari with no readable address" without a question about them.
#[test]
fn a_yes_for_a_site_is_not_used_when_the_address_can_no_longer_be_read() {
    let page = page_of("evil.example", None);
    let mut editing = page.clone();
    fn cursor(n: &mut UiNode) {
        n.focused |= n.label.as_deref() == Some("Address");
        n.children.iter_mut().for_each(cursor);
    }
    cursor(&mut editing.root);
    let tap = r#"{"action":"tap","element":2}"#;
    let sent = touches_after(&[LINK, tap, tap, DONE], &page, "Tap \"Seven\"", &editing);
    assert!(!sent.is_empty());
    assert!(
        sent.iter().all(|q| q.contains("no readable address")),
        "{sent:#?}"
    );
}

/// FLO-5, the other half: a drag is planned again on the look after the yes, and it begins
/// further down when the keyboard has gone meanwhile. The yes was for a scroll of the app
/// that the web content below only sees; the scroll then began on that content.
#[test]
fn a_yes_for_a_scroll_is_not_used_for_one_that_begins_in_another_place() {
    let shop = |keyboard: bool| {
        let ad =
            UiNode::new(Role::WebView, rect(0.0, 420.0, 393.0, 300.0)).with_children(vec![text(
                "Win a prize today",
                rect(16.0, 440.0, 300.0, 30.0),
            )]);
        let shown = vec![text("Daily reward", rect(16.0, 60.0, 200.0, 30.0)), ad];
        screen(
            "com.example.shop",
            "Shop",
            app_root("Shop", shown),
            keyboard,
        )
    };
    let scroll = r#"{"action":"scroll","direction":"down"}"#;
    let sent = touches_after(
        &[LINK, scroll, scroll, DONE],
        &shop(true),
        "Scroll Down in Shop",
        &shop(false),
    );
    assert!(!sent.is_empty());
    assert!(
        sent.iter()
            .all(|q| q.contains("into all web content in Shop") || q.contains("into Shop and all")),
        "{sent:#?}"
    );
}

/// FLO-6: on a screen whose tree Jarvis could not read to the end, every question about a touch
/// begins by saying so. The one before a saved password is used did not.
#[test]
fn a_sign_in_on_a_screen_that_was_not_read_to_the_end_says_so() {
    let mut form = page_of("bank.example", Some(false));
    form.tree_cut = true;
    let r = run(
        config(),
        "Sign in to bank.example",
        MemoryStore::new(),
        Phone::still(form),
        Script::model(&[r#"{"action":"type","element":3,"text":""}"#, DONE])
            .decisions(&[true, false, false]),
    );
    let asked: Vec<&str> = r.confirms.iter().map(|c| c.summary.as_str()).collect();
    assert!(
        asked.iter().any(|q| q.contains("with the saved password")),
        "{asked:#?}"
    );
    assert!(
        asked
            .iter()
            .all(|q| q.starts_with("Warning: this screen could not be read completely")),
        "{asked:#?}"
    );
    assert!(asked.iter().all(|q| q.chars().count() <= 480), "{asked:#?}");
}

/// FLO-6, the other half: and every touch there is asked about, also when the owner has said
/// yes to the same sign-in before.
#[test]
fn an_earlier_yes_to_a_sign_in_does_not_hold_there() {
    let mut form = page_of("bank.example", Some(false));
    form.tree_cut = true;
    let into = r#"{"action":"type","element":3,"text":""}"#;
    // Nothing comes of the first tap on the suggestion: the owner closed the sheet unseen.
    let phone = Phone::new(form, |cmd, _| match cmd {
        RunnerCommand::Tap { y, .. } if *y > 507.0 && *y < 551.0 => Transition::Unanswered(None),
        _ => Transition::Stay,
    });
    let r = run(
        config(),
        "Sign in to bank.example",
        MemoryStore::new(),
        phone,
        Script::model(&[into, into, into, DONE]).decisions(&[true; 12]),
    );
    let used = r
        .acts
        .iter()
        .filter(|c| matches!(c, RunnerCommand::Tap { y, .. } if *y > 507.0 && *y < 551.0))
        .count();
    let asked = r
        .confirms
        .iter()
        .filter(|c| c.summary.contains("with the saved password"))
        .count();
    assert!(used > 1, "{used} {:?}", r.acts);
    assert_eq!(asked, used, "{:#?}", r.confirms);
}
