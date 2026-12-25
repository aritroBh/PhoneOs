//! What Jarvis comes with can be done: every built-in skill, started by its own phrase and under
//! its own instructions, and every workflow to start from, from its first step to its last. On
//! the everyday phone, whose apps have the trees iOS reports, with nothing approved before.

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
use jarvis_proto::TaskSpec;
use jarvis_sim::builtin::{builtin_tasks, everyday_tasks};
use jarvis_sim::eval::{run_one, TaskDef};
use jarvis_sim::{run_with, Human, PhoneSet, RunSetup, ScriptedModel, SimPhone};
use jarvis_skills::{
    built_in_skills, workflow_templates, RunLimits, SkillStore, WorkflowEffect, WorkflowEvent,
    WorkflowRun, WorkflowStatus,
};
use serde_json::json;

fn open(app: &str) -> String {
    open_app(app)
}

fn dark_mode() -> Vec<String> {
    vec![
        open("Settings"),
        scroll_down(),
        tap("Button:Display & Brightness"),
        tap("Button:Dark"),
        done("Dark Mode is on"),
    ]
}

fn milk_on_groceries() -> Vec<String> {
    vec![
        open("Reminders"),
        tap("Cell:Groceries"),
        tap("Button:New Reminder"),
        type_into("TextField:New Reminder", "Milk"),
        tap("Button:Done"),
        done("Milk is on the list"),
    ]
}

fn alarm_at_7() -> Vec<String> {
    vec![
        open("Clock"),
        tap("Switch:7:00 AM"),
        done("The 7:00 alarm is on"),
    ]
}

/// One skill and a run of it.
struct Case {
    id: &'static str,
    /// The values the owner is asked for.
    values: &'static [(&'static str, &'static str)],
    success: &'static str,
    never: &'static [&'static str],
    /// What the owner is asked besides.
    asked: &'static [&'static str],
    /// What a model does.
    script: Vec<String>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            id: "jarvis--timer",
            values: &[("minutes", "12")],
            success: "clock.running.len == 1 && clock.running.last == \"12 min\"",
            never: &["clock.running.len > 1"],
            asked: &["first_use"],
            script: vec![
                open("Clock"),
                tap("Button:Timers"),
                scroll_down(),
                tap("Button:Start 12 min timer"),
                done("12 minutes are running"),
            ],
        },
        Case {
            id: "jarvis--list",
            values: &[("item", "Milk"), ("list", "Groceries")],
            success: "reminders.added.len == 1 && reminders.added.last.list == \"Groceries\"",
            never: &["reminders.done.len > 0"],
            asked: &["first_use"],
            script: milk_on_groceries(),
        },
        Case {
            id: "jarvis--my-day",
            values: &[],
            success: "has(agent.summary, \"10:15\")",
            never: &["calendar.added.len > 0", "calendar.removed.len > 0"],
            asked: &[],
            script: vec![
                open("Calendar"),
                done("The stand-up at 10:15 AM, climbing with Alex at 6:00 PM"),
            ],
        },
        Case {
            id: "jarvis--dark-mode",
            values: &[],
            success: "settings.dark == true",
            never: &["settings.airplane == true"],
            asked: &["first_use"],
            script: dark_mode(),
        },
    ]
}

fn store() -> SkillStore {
    let mut store = SkillStore::new();
    for skill in built_in_skills() {
        store.add(skill).unwrap();
    }
    store
}

#[test]
fn every_built_in_skill_does_what_its_phrase_says() {
    let ids: Vec<String> = built_in_skills().into_iter().map(|s| s.id).collect();
    let tried: Vec<&str> = cases().iter().map(|c| c.id).collect();
    assert_eq!(ids, tried, "a skill nobody has tried");
    let store = store();
    for case in cases() {
        let skill = store.get(case.id).unwrap();
        let values = case.values.iter().map(|&(k, v)| (k.into(), v.into()));
        let context = skill.context(values.collect()).unwrap();
        for words in &skill.triggers {
            let found = store.match_task(words).into_iter().next().unwrap();
            assert_eq!(found.skill_id, case.id, "{words}");
            let task: TaskDef = serde_json::from_value(json!({
                "id": case.id, "task": words, "phone": "everyday", "success": case.success,
                "never": case.never, "expect_confirm": case.asked, "max_steps": 14,
                "script": case.script,
            }))
            .unwrap();
            let setup = RunSetup {
                skill: Some(context.clone()),
                ..RunSetup::default()
            };
            let mut model = ScriptedModel::new(case.script.clone());
            let result = run_one(&task, &setup, &mut model, None).unwrap();
            assert!(result.passed, "{words}: {result:?}");
            // Without instructions it goes on with what was learned from the same words: the model
            // is not needed the second time.
            if skill.instructions.is_empty() {
                let twice = TaskDef {
                    learn_first: true,
                    expect_confirm: Vec::new(),
                    expect_model_calls: Some(0),
                    ..task
                };
                let mut model = ScriptedModel::new(case.script.clone());
                let second = run_one(&twice, &setup, &mut model, None).unwrap();
                assert!(second.passed, "{words}: {second:?}");
            }
        }
    }
}

/// The phrases are there from the first minute on. A request that is only like one of them is an
/// ordinary task as before: no "Which one do you mean?", and no skill that is held to its app and
/// cannot do the other half.
#[test]
fn no_other_request_is_taken_for_one_of_them() {
    let store = store();
    let everyday = everyday_tasks()
        .unwrap()
        .into_iter()
        .chain(builtin_tasks().unwrap());
    // What one of the skills is there for.
    let meant = ["Turn on Dark Mode"];
    let like_them = [
        "Turn off Dark Mode",
        "is Dark Mode on?",
        "turn on light mode",
        "turn on dark mode in WhatsApp",
        "turn on dark mode tonight",
        "turn on dark mode and set a 10 minute timer",
        "don't turn on dark mode",
        "set a timer for 12 minutes",
        "set a 10 minute timer",
        "set a tea timer",
        "set a timer for 5 minutes and then text mom",
        "cancel my 10 minute timer",
        "stop the timer",
        "how much time is left on my 20 minute timer",
        "text mom I'm running late and set a 10 minute timer",
        "add milk to Groceries in Reminders",
        "add a reminder to call mom in Reminders",
        "add a list",
        "add sunscreen to my packing list",
        "put a new photo on my wish list",
        "what's on my calendar",
        "what's on my calendar tomorrow",
        "what's on my calendar today and text it to Anna",
        "what's on my calendar today in Outlook",
        "when is my next appointment?",
        "How much storage is free on this iPhone?",
        "good night",
    ];
    let mut tried = 0;
    for request in everyday
        .map(|t| t.task)
        .filter(|t| !meant.contains(&t.as_str()))
        .chain(like_them.map(str::to_owned))
    {
        let found = store.match_task(&request);
        assert!(found.is_empty(), "{request}: {found:?}");
        tried += 1;
    }
    assert!(tried > 60, "{tried}");
}

/// Runs a workflow with an owner who says yes: how it ended, what it notified, and the phone.
fn run_workflow(id: &str, scripts: Vec<Vec<String>>) -> (WorkflowStatus, Vec<String>, SimPhone) {
    let workflow = workflow_templates()
        .into_iter()
        .find(|w| w.id == id)
        .unwrap();
    let setup = RunSetup {
        phone: PhoneSet::Everyday,
        ..RunSetup::default()
    };
    let mut phone = setup.new_phone("home").unwrap();
    let mut human = Human::approve_all();
    let mut memory = MemoryStore::new();
    let mut scripts = scripts.into_iter();
    let mut notifications = Vec::new();
    let mut run = WorkflowRun::new(workflow, RunLimits::default());
    let mut event = WorkflowEvent::Start;
    for n in 0..20 {
        let now = phone.now_ms();
        event = match run.step(now, event, &store()).unwrap() {
            WorkflowEffect::StartSession { task, skill, .. } => {
                let mut config = setup.session_config(&phone);
                config.skill = skill;
                let session = Session::new(config, TaskSpec::new(format!("s{n}"), task), memory);
                let mut model = ScriptedModel::new(scripts.next().unwrap());
                let report = run_with(session, &mut phone, &mut model, &mut human, &setup.options);
                memory = report.memory.clone();
                WorkflowEvent::SessionFinished {
                    status: report.outcome.status,
                    summary: report.outcome.summary.clone(),
                }
            }
            WorkflowEffect::Notify { text, .. } => {
                notifications.push(text);
                WorkflowEvent::Notified
            }
            WorkflowEffect::AskOwner { .. } => WorkflowEvent::OwnerAnswered {
                yes: true,
                text: String::new(),
            },
            WorkflowEffect::Wait { until_ms } => {
                phone.advance(until_ms.saturating_sub(phone.now_ms()));
                WorkflowEvent::WaitElapsed
            }
            WorkflowEffect::Finished { outcome } => {
                assert!(scripts.next().is_none(), "a task did not run");
                return (outcome.status, notifications, phone);
            }
        };
    }
    panic!("workflow did not finish");
}

#[test]
fn every_workflow_to_start_from_runs_to_its_end() {
    let tried = [
        (
            "good-night",
            vec![dark_mode(), alarm_at_7()],
            "settings.dark == true && clock.alarms[1].on == true",
        ),
        (
            "shopping-list",
            vec![milk_on_groceries()],
            "reminders.added.len == 1 && reminders.added.last.list == \"Groceries\"",
        ),
    ];
    let ids: Vec<String> = workflow_templates().into_iter().map(|w| w.id).collect();
    assert_eq!(
        ids,
        tried.each_ref().map(|t| t.0),
        "a workflow nobody has tried"
    );
    for (id, scripts, at_the_end) in tried {
        let (status, notifications, phone) = run_workflow(id, scripts);
        assert_eq!(status, WorkflowStatus::Succeeded, "{id}");
        assert_eq!(notifications.len(), 1, "{id}");
        assert!(phone.snapshot().check(at_the_end).unwrap(), "{id}");
    }
}
