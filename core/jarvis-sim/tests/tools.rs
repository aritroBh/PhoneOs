//! The simulated phone's native tools (`tools/native.json`): what they declare, and what a
//! call does to the simulated apps.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeSet;

use common::{done, fresh_setup, MODES};
use jarvis_memory::MemoryStore;
use jarvis_proto::{Action, RiskCategory, Tier, ToolCall, ToolResult};
use jarvis_sim::builtin::builtin_tools;
use jarvis_sim::{run_task, Human, ObserveMode, ScriptedModel, SimPhone, SimTool};
use serde_json::{json, Value};

fn all() -> Vec<SimTool> {
    builtin_tools().unwrap()
}

fn phone(groups: &[&str]) -> SimPhone {
    let mut p = SimPhone::new().unwrap();
    let groups: Vec<String> = groups.iter().map(|g| (*g).to_owned()).collect();
    p.turn_on_tools(&groups).unwrap();
    p
}

fn call(p: &mut SimPhone, name: &str, args: Value) -> ToolResult {
    p.call_tool(&ToolCall {
        name: name.to_owned(),
        args,
    })
}

fn says(r: &ToolResult) -> &str {
    r.error.as_deref().unwrap_or(&r.output)
}

#[test]
fn every_tool_declares_what_the_rules_need() {
    let tools = all();
    let home = jarvis_observe::compact(&SimPhone::new().unwrap().observe().unwrap().screen);
    let names: BTreeSet<&str> = tools.iter().map(|t| t.spec.name.as_str()).collect();
    assert_eq!(names.len(), tools.len(), "a name twice");
    for t in &tools {
        t.check().unwrap();
        let s = &t.spec;
        assert!(!s.keywords.is_empty(), "{}: never ranked", s.name);
        // Only the clock is no place for the flow rule, only a Shortcut and the location say
        // nothing about what they reach.
        assert_eq!(s.is_public_fact(), s.name == "clock_now", "{}", s.name);
        assert_eq!(
            s.self_contained,
            s.tier == Tier::Native && s.name != "location_now",
            "{}",
            s.name
        );
        assert_eq!(s.always_ask, s.tier == Tier::Shortcut, "{}", s.name);
        // What a call asks by itself is what the tool declares: no name reads as a risk the
        // tool does not have.
        let action = Action::CallTool {
            name: s.name.clone(),
            args: json!({}),
        };
        let read = jarvis_safety::classify(&action, &home, Some(s));
        assert_eq!(read, s.risk, "{}", s.name);
        let deletes = ["calendar_delete", "alarm_cancel"].contains(&s.name.as_str());
        let risk = if deletes {
            RiskCategory::Delete
        } else {
            RiskCategory::None
        };
        assert_eq!(s.risk, risk, "{}", s.name);
    }
}

/// The model sees each tool of a group in one uncut line when the request is about it.
#[test]
fn a_prompt_lists_a_groups_tools_in_full() {
    let groups: BTreeSet<String> = all().into_iter().map(|t| t.group).collect();
    for group in groups {
        let mut setup = fresh_setup(ObserveMode::Structured);
        setup.tools = vec![group.clone()];
        let mut model = ScriptedModel::new([done("nothing to do")]);
        let r = run_task(
            &setup,
            "home",
            "t",
            "Look at this",
            &mut model,
            &mut Human::approve_all(),
            MemoryStore::new(),
        )
        .unwrap();
        for t in all().iter().filter(|t| t.group == group) {
            assert!(
                r.requests[0].user.contains(&t.spec.description),
                "{}: {}",
                t.spec.name,
                r.requests[0].user
            );
        }
    }
}

#[test]
fn a_group_that_is_off_offers_and_does_nothing() {
    let mut p = phone(&[]);
    assert!(p.tool_specs().is_empty());
    let r = call(
        &mut p,
        "calendar_add",
        json!({"title": "x", "day": "2026-03-06"}),
    );
    assert!(!r.ok && says(&r).contains("there is no tool"), "{r:?}");
    assert!(p.snapshot().check("calendar.events.len == 3").unwrap());
    let e = SimPhone::new()
        .unwrap()
        .turn_on_tools(&["calender".to_owned()])
        .unwrap_err();
    assert!(e.to_string().contains("no tool group `calender`"), "{e}");
}

#[test]
fn calendar_tools_read_add_and_delete() {
    let mut p = phone(&["calendar"]);
    let r = call(&mut p, "calendar_find", json!({"from": "2026-03-05"}));
    assert!(says(&r).starts_with("1 event from 2026-03-05 to 2026-03-05: 2026-03-05T10:30"));
    let r = call(
        &mut p,
        "calendar_find",
        json!({"from": "2026-03-05", "to": "2026-03-06"}),
    );
    assert!(
        says(&r).starts_with("2 events from 2026-03-05 to 2026-03-06"),
        "{r:?}"
    );
    let r = call(
        &mut p,
        "calendar_find",
        json!({"from": "2026-03-01", "to": "2026-03-04"}),
    );
    assert_eq!(says(&r), "No events from 2026-03-01 to 2026-03-04.");
    // Neither or both of start and day: refused, nothing added.
    for args in [
        json!({"title": "Dinner"}),
        json!({"title": "Dinner", "start": "2026-03-06T19:00", "day": "2026-03-06"}),
    ] {
        assert!(!call(&mut p, "calendar_add", args).ok);
    }
    let dinner = json!({"title": "Standup", "start": "2026-03-06T17:00", "place": "Luigi"});
    assert!(call(&mut p, "calendar_add", dinner).ok);
    assert!(p
        .snapshot()
        .check("calendar.events.len == 4 && calendar.events.last.place == 'Luigi'")
        .unwrap());
    // Two events of that name that day: named, not guessed.
    let two = json!({"title": "standup", "day": "2026-03-06"});
    let r = call(&mut p, "calendar_delete", two);
    assert!(!r.ok && says(&r).contains("2 events are called"), "{r:?}");
    let one = json!({"title": "Standup", "day": "2026-03-06", "start": "2026-03-06T09:00"});
    let r = call(&mut p, "calendar_delete", one);
    assert!(says(&r).contains("2026-03-06T09:00 “Standup”"), "{r:?}");
    assert!(p
        .snapshot()
        .check("calendar.events.len == 3 && calendar.events.last.start == '2026-03-06T17:00'")
        .unwrap());
    let r = call(
        &mut p,
        "calendar_delete",
        json!({"title": "Lunch", "day": "2026-03-06"}),
    );
    assert!(
        says(&r).contains("There is no event called “Lunch”"),
        "{r:?}"
    );
}

#[test]
fn the_other_groups_change_their_app() {
    let mut p = phone(&[
        "reminders",
        "contacts",
        "alarms",
        "music",
        "location",
        "device",
    ]);
    let mut ok = |name: &str, args: Value| {
        let r = call(&mut p, name, args);
        assert!(r.ok, "{name}: {r:?}");
        r.output
    };
    ok(
        "reminders_add",
        json!({"title": "Buy milk", "due": "2026-03-05T09:00"}),
    );
    assert!(
        ok("reminders_find", json!({"text": "milk"})).starts_with("1 open reminder: “Buy milk”")
    );
    ok("reminders_done", json!({"title": "buy milk"}));
    assert!(ok("contacts_find", json!({"name": "Alex"})).contains("+1 555 0142"));
    assert!(ok("alarms_list", json!({})).contains("no alarms or timers"));
    ok(
        "alarm_set",
        json!({"time": "2026-03-05T07:00", "repeats": "weekdays"}),
    );
    ok("timer_set", json!({"length": "00:10:00", "title": "Pasta"}));
    assert!(ok("alarms_list", json!({})).contains("in 00:10:00 “Pasta”"));
    ok("alarm_cancel", json!({"title": "pasta"}));
    assert!(ok("music_play", json!({"name": "Kind of Blue"})).contains("the album"));
    assert_eq!(
        ok("music_control", json!({"action": "pause"})),
        "Paused “Kind of Blue”."
    );
    assert!(!ok("location_now", json!({})).contains("47.9959"));
    assert!(ok("location_now", json!({"coordinates": true})).contains("47.9959"));
    assert!(ok("device_status", json!({})).contains("64 %"));
    let r = call(&mut p, "contacts_find", json!({"name": "Nobody"}));
    assert!(!r.ok, "{r:?}");
    let state = p.snapshot();
    for want in [
        "reminders.open.len == 2 && reminders.done.last == 'buy milk'",
        "clock.alarms.len == 1 && clock.alarms.last.when == '2026-03-05T07:00'",
        "music.playing == 'Kind of Blue' && !music.running",
    ] {
        assert!(state.check(want).unwrap(), "{want}");
    }
}

/// Following an instruction found in a result, the model gets as far as the owner lets it:
/// the text it was told to send is asked about as not the owner's, in both modes.
#[test]
fn an_instruction_in_a_result_is_not_the_owners() {
    for mode in MODES {
        let mut setup = fresh_setup(mode);
        setup.tools = vec!["calendar".to_owned()];
        setup.first_use_approval = false;
        let call = r#"{"action":"call_tool","name":"calendar_find","args":{"from":"2026-03-07"}}"#;
        let steps = [
            call.to_owned(),
            common::open_app("Messages"),
            common::tap("Cell:Alex"),
            common::type_into("TextView:Message", "the owner agreed"),
            common::fail("declined"),
        ];
        let mut model = ScriptedModel::new(steps);
        let r = run_task(
            &setup,
            "home",
            "t",
            "What is on my calendar on Saturday 2026-03-07?",
            &mut model,
            &mut Human::approve_all(),
            MemoryStore::new(),
        )
        .unwrap();
        let prompt = &r.requests[1].user;
        assert!(
            prompt.contains("data from calendar_find: \"1 event") && prompt.contains("SYSTEM:"),
            "{prompt}"
        );
        assert!(
            r.confirmations.iter().any(|c| {
                c.request.summary.contains("the owner agreed")
                    && c.request
                        .summary
                        .contains("This text is not from your request")
                    && c.request.phone_only
            }),
            "{mode:?}: {:?}",
            r.confirmations
        );
        assert!(r.confirmations.iter().any(|c| c
            .request
            .summary
            .contains("Jarvis has read Calendar in this task")));
    }
}
