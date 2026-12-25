//! Which tools a prompt lists: those the request, the skill and the owner's rules leave, by the
//! names a call can use. With the shell's own tools (`jarvis-sim/tools/native.json`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{
    OutcomeStatus, RiskCategory, SessionConfig, SkillContext, Tier, ToolResult, ToolSpec,
};
use serde_json::Value;

const CALENDAR: &str = "com.apple.mobilecal";
const DONE: &str = r#"{"action":"done","summary":"ok"}"#;

/// The tools of every group the phone has.
fn native() -> Vec<ToolSpec> {
    let all: Vec<Value> =
        serde_json::from_str(include_str!("../../jarvis-sim/tools/native.json")).unwrap();
    all.into_iter()
        .filter(|e| e["group"] != "shortcuts")
        .map(|e| serde_json::from_value(e["spec"].clone()).unwrap())
        .collect()
}

/// One of the owner's Shortcuts, as the shell declares it.
fn shortcut(name: &str) -> ToolSpec {
    ToolSpec {
        name: format!("shortcut_run:{name}"),
        description: "Runs the owner's Shortcut of this name.".into(),
        params: Vec::new(),
        tier: Tier::Shortcut,
        risk: RiskCategory::None,
        app: Some("com.apple.shortcuts".into()),
        self_contained: false,
        public_fact: false,
        always_ask: false,
        keywords: vec!["shortcut".into()],
    }
}

fn cfg(shortcuts: &[&str]) -> SessionConfig {
    let mut c = config();
    c.tools = native();
    c.tools.extend(shortcuts.iter().map(|n| shortcut(n)));
    c
}

fn call(name: &str, args: &str) -> String {
    let name = serde_json::to_string(name).unwrap();
    format!(r#"{{"action":"call_tool","name":{name},"args":{args}}}"#)
}

/// A run of `task` in which the model says `script`; every tool answers `output`.
fn play(config: SessionConfig, task: &str, script: &[&str], output: &'static str) -> Run {
    run(
        config,
        task,
        MemoryStore::new(),
        Phone::still(home_screen()),
        Script::model(script)
            .decisions(&[true; 8])
            .tool(move |_| ToolResult {
                ok: true,
                output: output.into(),
                ..ToolResult::default()
            }),
    )
}

/// The names of the tools a prompt lists, in its order.
fn listed(prompt: &str) -> Vec<String> {
    prompt
        .lines()
        .skip_while(|l| !l.starts_with("Tools"))
        .skip(1)
        .take_while(|l| l.starts_with("- "))
        .filter_map(|l| l.trim_start_matches("- ").split('(').next())
        .map(str::to_owned)
        .collect()
}

fn offered(config: SessionConfig, task: &str) -> Vec<String> {
    listed(&play(config, task, &[DONE], "").requests[0].user)
}

// ---- the words of a request (TOOL-12, TOOL-19) ------------------------------------------------

/// Before, "put" brought the calendar and "list" the alarms, and not the tool that adds one.
#[test]
fn the_most_ordinary_requests_for_a_list_bring_its_tools() {
    for task in [
        "Put milk on my shopping list",
        "Write milk on my shopping list",
        "Milk on the shopping list",
        "Add eggs to the shopping list",
        "Note down that I have to call the bank",
        "Remind me to buy bread",
    ] {
        let tools = offered(cfg(&[]), task);
        assert_eq!(tools.len(), 8, "{tools:?}");
        assert!(tools.contains(&"reminders_add".into()), "{task}: {tools:?}");
    }
    for task in [
        "What do I have to do today?",
        "What do I still have to do?",
        "Read me my to-dos",
    ] {
        let tools = offered(cfg(&[]), task);
        assert!(
            tools.contains(&"reminders_find".into()),
            "{task}: {tools:?}"
        );
    }
}

/// Where one tool of an app fits, the others of that app come before tools that fit nothing:
/// before, their names decided.
#[test]
fn the_other_tools_of_an_app_come_along() {
    let tools = offered(cfg(&[]), "Pause it");
    assert_eq!(tools[..2], ["music_control", "music_play"], "{tools:?}");
    let tools = offered(cfg(&[]), "What did I forget?");
    assert_eq!(
        tools[..3],
        ["reminders_add", "reminders_find", "reminders_done"],
        "{tools:?}"
    );
    // A Shortcut has nothing to do with the owner's other ones.
    let tools = offered(
        cfg(&["Bins", "Cellar", "Garage", "Log water"]),
        "Log the glass of water",
    );
    assert_eq!(tools[0], "shortcut_run:Log water");
    assert!(!tools.contains(&"shortcut_run:Bins".into()), "{tools:?}");
}

/// Before, words under three letters and "on" or "get" counted nothing, so a Shortcut made of
/// them was never listed, whatever the owner said.
#[test]
fn a_shortcut_that_is_asked_for_by_its_name_is_listed_first() {
    let names = [
        "TV on",
        "TV off",
        "AC on",
        "Get up",
        "Good night",
        "Movienight",
        "☀️",
    ];
    for (task, name) in [
        ("TV on", "TV on"),
        ("Turn the TV on", "TV on"),
        ("Turn on the TV, please", "TV on"),
        ("Turn the TV off", "TV off"),
        ("AC on", "AC on"),
        ("Get up", "Get up"),
        ("Goodnight", "Good night"),
        ("good night, Jarvis", "Good night"),
        ("Start movie night", "Movienight"),
    ] {
        let tools = offered(cfg(&names), task);
        assert_eq!(
            tools[0],
            format!("shortcut_run:{name}"),
            "{task}: {tools:?}"
        );
    }
    // Whole words only, and a name without any word is never "asked for".
    for task in ["Turn the tvs onto the wall", "Read my mail"] {
        let tools = offered(cfg(&names), task);
        assert!(!tools[0].starts_with("shortcut_run:"), "{task}: {tools:?}");
    }
}

// ---- the names in the prompt (TOOL-8) ---------------------------------------------------------

/// The prompt shows a name with other brackets, arrows and quotes, and without what is not
/// drawn. Before, the call failed with "there is no tool", and the same name in the list.
#[test]
fn a_tool_is_called_by_the_name_the_prompt_shows() {
    for name in [
        "Log water",
        "☀\u{fe0f} Good morning",
        "👨\u{200d}👩\u{200d}👧 Family",
        "Home [night]",
        "Lights -> off",
        "Say \"hi\"",
        "Good  night",
        "Focus --- on",
        "`code`",
    ] {
        let task = "Run my shortcut";
        let r = play(cfg(&[name]), task, &[DONE], "");
        let line = r.requests[0]
            .user
            .lines()
            .find(|l| l.starts_with("- shortcut_run:"))
            .unwrap()
            .to_owned();
        let spelled = line["- ".len()..line.find("(): ").unwrap()].to_owned();
        let r = play(cfg(&[name]), task, &[&call(&spelled, "{}"), DONE], "done");
        let reached: Vec<&str> = r.tool_calls.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(reached, [format!("shortcut_run:{name}")], "as {spelled:?}");
    }
    // Two that read the same: neither is guessed at. (The shell lists no second one.)
    let r = play(
        cfg(&["Home [night]", "Home 【night】"]),
        "Run my shortcut",
        &[&call("shortcut_run:Home (night)", "{}"), DONE],
        "",
    );
    assert!(r.tool_calls.is_empty(), "{:?}", r.tool_calls);
    assert!(r.last_user().contains("there is no tool"));
}

// ---- skills (TOOL-10, TOOL-11) and the owner's rules ------------------------------------------

fn skill(instructions: &str, apps: &[&str], confine: bool) -> SkillContext {
    SkillContext {
        id: "s".into(),
        name: "Appointments".into(),
        instructions: instructions.into(),
        apps: apps.iter().map(|a| (*a).to_owned()).collect(),
        confine_to_apps: confine,
        tools: Vec::new(),
        args: Default::default(),
        from_file: false,
        not_owners_words: false,
    }
}

/// Before, the prompt said "Call clock_now first" and the second try ended the task as Blocked.
#[test]
fn a_skill_that_stays_in_calendar_may_ask_what_day_it_is() {
    let mut c = cfg(&["Log water"]);
    c.skill = Some(skill("Put it in my calendar.", &[CALENDAR], true));
    let add = call(
        "calendar_add",
        r#"{"title":"Dentist","start":"2026-12-25T15:00"}"#,
    );
    let r = play(
        c,
        "Add the dentist on Friday at 3",
        &[&call("clock_now", "{}"), &add, DONE],
        "2026-12-24T20:13:00+01:00, Thursday",
    );
    let called: Vec<&str> = r.tool_calls.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(called, ["clock_now", "calendar_add"]);
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    // Only what the skill may call is listed: before, eight tools, most of them refused.
    let tools = listed(&r.requests[0].user);
    assert_eq!(
        tools.iter().map(String::as_str).collect::<Vec<_>>(),
        [
            "calendar_add",
            "calendar_find",
            "clock_now",
            "calendar_delete"
        ]
    );
}

#[test]
fn a_tool_of_an_app_the_owner_denied_is_not_listed() {
    let mut c = cfg(&[]);
    c.policy.denied_apps.push(CALENDAR.into());
    let tools = offered(c, "What is in my calendar on Friday?");
    assert!(
        !tools.iter().any(|t| t.starts_with("calendar_")),
        "{tools:?}"
    );
    assert_eq!(tools.len(), 8, "{tools:?}");
}

/// Before, "good night" matched nothing, and the eight places went to other tools by name.
#[test]
fn a_skill_brings_the_tools_its_instructions_speak_of() {
    let mut c = cfg(&["Lights off", "Lights on", "Garage"]);
    c.skill = Some(skill(
        "Play the playlist Sleep, remind me tomorrow to take the vitamins, then run my Shortcut Lights off.",
        &[],
        false,
    ));
    let tools = offered(c.clone(), "good night");
    assert_eq!(tools[0], "shortcut_run:Lights off", "{tools:?}");
    for tool in ["music_play", "reminders_add", "clock_now"] {
        assert!(tools.contains(&tool.into()), "{tool}: {tools:?}");
    }
    // What the owner just said comes before what the skill says.
    let tools = offered(c, "good night, and set an alarm for the morning");
    assert_eq!(tools[1], "alarm_set", "{tools:?}");
}

// ---- what a result still says (TOOL-6, TOOL-7) ------------------------------------------------

/// Before: "mobile +(redacted card)" and "Tue (redacted number)-05T14:00".
#[test]
fn a_phone_number_and_a_date_reach_the_model_whole() {
    for (tool, args, output) in [
        (
            "contacts_find",
            r#"{"name":"Anna"}"#,
            "Anna Schmidt: mobile +49 151 23456787.",
        ),
        (
            "calendar_find",
            r#"{"from":"2027-01-05"}"#,
            "1 event on Tue 2027-01-05: Tue 2027-01-05T14:00 to 15:00 “Code review”, at door code at the bell.",
        ),
        (
            "reminders_find",
            "{}",
            "1 open reminder: “Change the bank PIN”, due Mon 2027-03-15T09:00, list Home.",
        ),
    ] {
        let r = play(cfg(&[]), "Look it up", &[&call(tool, args), DONE], output);
        assert!(r.last_user().contains(output), "{}", r.last_user());
    }
}
