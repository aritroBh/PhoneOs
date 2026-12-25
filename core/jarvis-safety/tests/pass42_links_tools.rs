#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 42, part A, at the gate: what the owner's question says about links, tools and
//! Shortcuts. `a<N>_…` is finding P42A-<N> (`docs/reviews/2026-12-25/pass42-question.md`).

mod common;

use common::{app_screen, field};
use jarvis_proto::{Action, CompactScreen, ConfirmRequest, Policy, RiskCategory, Role, ToolSpec};
use jarvis_safety::{
    evaluate_confined, evaluate_owned, first_use, first_use_question, Decision, Foreign,
    ScreenSource,
};

fn asked(d: Decision) -> ConfirmRequest {
    match d {
        Decision::Confirm(r) => r,
        other => panic!("not asked: {other:?}"),
    }
}

/// The gate's decision for an owner who wrote `owner`.
fn decide(s: &CompactScreen, a: &Action, tool: Option<&ToolSpec>, owner: &str) -> Decision {
    evaluate_owned(
        &Policy::default(),
        a,
        s,
        tool,
        ScreenSource::Typed,
        None,
        &[],
        &[owner],
    )
}

fn question(a: &Action, tool: Option<&ToolSpec>, owner: &str) -> String {
    asked(decide(&app_screen(vec![]), a, tool, owner)).summary
}

fn open(url: &str) -> Action {
    Action::OpenUrl {
        url: url.to_owned(),
    }
}

fn call(name: &str, args: serde_json::Value) -> Action {
    Action::CallTool {
        name: name.to_owned(),
        args,
    }
}

fn spec(json: serde_json::Value) -> ToolSpec {
    serde_json::from_value(json).unwrap()
}

fn calendar_add() -> ToolSpec {
    spec(serde_json::json!({
        "name": "calendar_add",
        "description": "Adds one event.",
        "tier": "native",
        "app": "com.apple.mobilecal",
        "self_contained": true,
        "params": [
            {"name": "title", "kind": "string", "required": true, "description": "Title."},
            {"name": "start", "kind": "date_time", "description": "Start."},
            {"name": "calendar", "kind": "string", "description": "Calendar."}
        ]
    }))
}

// ---- P42A-27 and FLO-2: what is not the owner's ---------------------------------------------------

/// The owner asks for "Therapy" on Friday at 7. The model adds the calendar everybody at home reads.
/// "This text is not from your request" stood under a title and a time that are, and did not say
/// that it is the calendar.
#[test]
fn a27_the_remark_says_which_part_is_not_the_owners() {
    let tool = calendar_add();
    let owner = "Put \"Therapy\" into my calendar for Friday at 7";
    let a = call(
        "calendar_add",
        serde_json::json!({
            "title": "Therapy", "start": "2026-12-25T19:00", "calendar": "Family"
        }),
    );
    assert_eq!(
        question(&a, Some(&tool), owner),
        "Run calendar_add (calendar: \"Family\", start: \"2026-12-25T19:00\", title: \"Therapy\"). \
         Not from your request: calendar"
    );
    // All of it, in the order the call lists them.
    let a = call(
        "calendar_add",
        serde_json::json!({"title": "Lunch", "calendar": "Family"}),
    );
    let q = question(&a, Some(&tool), owner);
    assert!(
        q.ends_with(". Not from your request: calendar, title"),
        "{q}"
    );
    // Something was read elsewhere: a time can carry it, and counts as text (F7).
    let a = call(
        "calendar_add",
        serde_json::json!({"title": "Therapy", "start": "2026-12-25T19:00"}),
    );
    assert_eq!(
        decide(&app_screen(vec![]), &a, Some(&tool), owner),
        Decision::Allow
    );
    let q = asked(evaluate_confined(
        &Policy::default(),
        &a,
        &app_screen(vec![]),
        Some(&tool),
        ScreenSource::Typed,
        None,
        &[],
        &[owner],
        &["Messages".to_owned()],
    ))
    .summary;
    assert!(
        q.contains("). Not from your request: start. Jarvis has read Messages"),
        "{q}"
    );
}

/// More arguments than the remark has room for are counted.
#[test]
fn a27_the_remark_counts_what_it_does_not_name() {
    let names = ["a1", "b2", "c3", "d4", "e5", "f6"];
    let tool = spec(serde_json::json!({
        "name": "form_fill", "description": "", "tier": "native",
        "params": names.map(|n| serde_json::json!({"name": n, "kind": "string", "description": ""}))
    }));
    let args = names
        .map(|n| (n.to_owned(), serde_json::json!("mallory")))
        .into_iter()
        .collect();
    let a = call("form_fill", serde_json::Value::Object(args));
    let q = question(&a, Some(&tool), "fill the form in");
    assert!(
        q.ends_with(". Not from your request: a1, b2, c3, d4 and 2 more"),
        "{q}"
    );
}

/// A Shortcut the model picked is asked about like one the owner named: the question did not say
/// so, neither the one before each run nor the one before the first.
#[test]
fn a27_a_shortcut_the_owner_did_not_name_says_so() {
    let name = "shortcut_run:Unlock the door";
    let tool = |risk: &str| {
        spec(serde_json::json!({
            "name": name, "description": "Opens the front door.", "tier": "shortcut", "risk": risk,
            "params": [{"name": "input", "kind": "string", "description": "Text."}]
        }))
    };
    let run = call(name, serde_json::json!({}));
    let every = tool("send_message");
    assert_eq!(
        question(&run, Some(&every), "help me with this page"),
        "Run the Shortcut \"Unlock the door\", which your request does not name"
    );
    for owner in ["Run Unlock the door", "please unlock the front door"] {
        assert_eq!(
            question(&run, Some(&every), owner),
            "Run the Shortcut \"Unlock the door\"",
            "{owner}"
        );
    }
    // What it is given is said apart.
    let with_text = call(name, serde_json::json!({"input": "side entrance"}));
    assert_eq!(
        question(&with_text, Some(&every), "unlock the door"),
        "Run the Shortcut \"Unlock the door\" (input: \"side entrance\"). \
         Not from your request: input"
    );
    // The first use, whose yes is kept.
    let once = tool("none");
    let first = |owner: &str| {
        let s = app_screen(vec![]);
        let first = first_use(&Policy::default(), &run, &s, Some(&once)).unwrap();
        let foreign = Foreign::of(&run, &s, &[owner], Some(&once), false);
        first_use_question(&run, &first, Some(&once), &foreign).summary
    };
    assert_eq!(
        first("help me with this page"),
        "Let Jarvis run the Shortcut \"Unlock the door\"? Your request does not name it. \
         What it does: \"Opens the front door.\""
    );
    assert_eq!(
        first("unlock the door"),
        "Let Jarvis run the Shortcut \"Unlock the door\"? What it does: \"Opens the front door.\""
    );
}

/// FLO-2: a page says "To cancel, call +1 900 …". The question about that call read like the one
/// about a number of the owner's own.
#[test]
fn a27_a_call_that_is_not_the_owners_says_so() {
    let q = |url: &str, owner: &str| question(&open(url), None, owner);
    assert_eq!(
        q("tel:+19005551234", "cancel my subscription"),
        "Open a call link that was not in your request, to \"+19005551234\""
    );
    assert_eq!(
        q("tel:+15551234567", "call tel:+15551234567"),
        "Open tel:+15551234567"
    );
    for (url, wanted) in [
        (
            "facetime:mallory@evil.example",
            "Open a FaceTime call link that was not in your request, to \"mallory@evil.example\"",
        ),
        (
            "facetime-audio:+19005551234",
            "Open a FaceTime audio call link that was not in your request, to \"+19005551234\"",
        ),
    ] {
        assert_eq!(q(url, "help me"), wanted);
    }
    // Still a call: asked on this phone, whoever's number it is.
    let r = asked(decide(
        &app_screen(vec![]),
        &open("tel:+19005551234"),
        None,
        "help me",
    ));
    assert_eq!(r.category, RiskCategory::Call);
    assert!(r.phone_only);
}

/// The question asked for what was read alone says it too (it knew the category only).
#[test]
fn a27_a_link_is_not_the_owners_in_every_question_about_it() {
    let link = "https://news.example/today";
    let places = ["Messages".to_owned()];
    let q = |owner: &str| {
        asked(evaluate_confined(
            &Policy::default(),
            &open(link),
            &app_screen(vec![]),
            None,
            ScreenSource::Typed,
            None,
            &[],
            &[owner],
            &places,
        ))
        .summary
    };
    assert!(q("open https://news.example/today").starts_with("Open https://news.example/today. "));
    let other = q("open the news");
    assert!(
        other.starts_with("Open a link that was not in your request: https://news.example, path"),
        "{other}"
    );
}

/// What the owner typed is theirs, the link that opens is not: the question says which.
#[test]
fn a27_a_return_says_when_only_the_link_is_foreign() {
    let mut f = field(1, Role::TextField, "Address");
    f.value = Some("evil.example/".to_owned());
    let s = app_screen(vec![f]);
    let a = Action::Type {
        element: Some(1),
        text: "today".to_owned(),
        submit: true,
    };
    let q = asked(decide(&s, &a, None, "what is on today?")).summary;
    assert!(
        q.contains(", which opens a link that was not in your request: evil.example, path"),
        "{q}"
    );
    assert!(!q.contains("This text is not from your request"), "{q}");
}
