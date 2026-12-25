//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): long requests,
//! which of two triggers counts, what belongs to a value, and every limit at its last
//! allowed value and one past it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeMap;

use common::*;
use jarvis_skills::{
    match_skills, Ambiguity, RunLimits, Schedule, Skill, SkillMatch, SkillStore, Step, Trigger,
    Weekday, Workflow, WorkflowEffect, WorkflowEvent, WorkflowRun, WorkflowStatus, WorkflowStore,
};

fn skill(id: &str, triggers: &[&str], params: &[&str]) -> Skill {
    Skill {
        id: id.into(),
        name: id.into(),
        triggers: triggers.iter().map(|&t| t.into()).collect(),
        params: params.iter().map(|p| param(p, true)).collect(),
        ..Skill::default()
    }
}

/// What the best match of `text` captured.
fn args(s: &SkillStore, text: &str) -> Option<BTreeMap<String, String>> {
    s.match_task(text).into_iter().next().map(|m| m.args)
}

// ---- matching a request to a skill ------------------------------------------------------------

/// The fixed words of a trigger are found and each value is whole, however long the values
/// are: also around 64 and 128 words, where the matcher's table begins a new row of bits.
#[test]
fn long_values_are_captured_whole() {
    let trigger = "remind {who} about {what} tonight";
    let s = store_with(vec![skill("remind", &[trigger], &["who", "what"])]);
    let said = |who: usize, what: usize| {
        let (a, b) = (vec!["x"; who].join(" "), vec!["y"; what].join(" "));
        let got = args(&s, &format!("remind {a} about {b} tonight"));
        let want = BTreeMap::from([("who".to_owned(), a), ("what".to_owned(), b)]);
        got == Some(want)
    };
    // A request may have 500 characters.
    for who in (1..230).step_by(3) {
        for what in 1..(232 - who) {
            assert!(said(who, what), "{who} and {what} words");
        }
    }
    let open = format!("remind mom about {}", ["y"; 70].join(" "));
    assert_eq!(args(&s, &open), None);
}

/// Three of four words in common is as few as a loose match has; the score says how far it
/// is from the trigger, and a trigger with values scores by its fixed words.
#[test]
fn scores_say_how_near_a_request_is() {
    let s = store_with(vec![
        skill("lights", &["dim big hall lights"], &[]),
        skill("call", &["ring {who}"], &["who"]),
        skill("order", &["order {what} from the corner bakery"], &["what"]),
    ]);
    let score = |text: &str| s.match_task(text).first().map(|m| (m.score, m.exact));
    assert_eq!(score("dim big hall lights"), Some((1000, true)));
    assert_eq!(score("dim big hall lamps"), Some((600, false)));
    assert_eq!(score("lights hall big dim"), Some((800, false)));
    assert_eq!(score("dim big lamps"), None);
    assert_eq!(score("ring mom"), Some((830, true)));
    assert_eq!(
        score("order bread from the corner bakery"),
        Some((920, true))
    );
}

/// A skill counts with the trigger that fits best, wherever it stands in the list.
#[test]
fn the_best_trigger_of_a_skill_counts() {
    let (loose, exact) = ("dim big hall lamps", "dim big hall lights");
    for triggers in [[loose, exact], [exact, loose]] {
        let s = store_with(vec![skill("lights", &triggers, &[])]);
        let m = &s.match_task(exact)[0];
        assert_eq!((m.score, m.matched_trigger.as_str()), (1000, exact));
    }
    // Two that fit equally well: the first one the owner wrote.
    let s = store_with(vec![skill("lights", &[loose, "dim big hall lamp"], &[])]);
    assert_eq!(s.match_task(exact)[0].matched_trigger, loose);
}

/// Two skills are near each other below fifty points of difference, not at fifty.
#[test]
fn two_skills_are_told_apart_from_fifty_points_on() {
    let at = |score: u32| SkillMatch {
        score,
        ..store_with(vec![wifi_skill()]).match_task("wifi off")[0].clone()
    };
    assert!(vec![at(900), at(851)].is_ambiguous());
    assert!(!vec![at(900), at(850)].is_ambiguous());
}

/// A word that differs is only its opposite when the two are a pair: "fast" is not the
/// opposite of "off", though "on" is.
#[test]
fn another_word_is_not_yet_the_opposite() {
    let s = store_with(vec![skill(
        "light",
        &["leave kitchen lamp on tonight"],
        &[],
    )]);
    assert!(s.match_task("leave kitchen lamp off tonight").is_empty());
    assert_eq!(s.match_task("leave kitchen lamp dim tonight").len(), 1);
    assert_eq!(s.match_task("leave kitchen lamp on early").len(), 1);
    let s = store_with(vec![skill(
        "light",
        &["leave kitchen lamp dim tonight"],
        &[],
    )]);
    assert_eq!(s.match_task("leave kitchen lamp off tonight").len(), 1);
}

/// "Turn on the lights" never runs the skill that turns them off, whichever of the two words
/// the skill has. Another word in the same place is near enough to be suggested.
#[test]
fn a_request_never_runs_its_opposite() {
    let pairs = [
        ("turn on", "turn off"),
        ("open", "close"),
        ("lock", "unlock"),
        ("play", "pause"),
        ("show", "hide"),
        ("connect", "disconnect"),
    ];
    let request = |verb: &str| format!("{verb} living room kitchen garage music tonight");
    for (one, other) in pairs {
        for (own, opposite) in [(one, other), (other, one)] {
            let s = store_with(vec![skill("music", &[&request(own)], &[])]);
            let found = |verb: &str| s.match_task(&request(verb)).len();
            assert_eq!([found(own), found("test")], [1, 1], "{own}");
            assert_eq!(found(opposite), 0, "{own}, asked for {opposite}");
            // The same without a store.
            assert_eq!(match_skills(s.list(), &request(own)).len(), 1);
        }
    }
}

/// What is written onto a value belongs to it, also at the very beginning of the request;
/// a quotation mark whose partner is missing does not.
#[test]
fn a_value_keeps_its_signs_and_loses_a_stray_quote() {
    let s = store_with(vec![
        skill("pay", &["{amount} for {who}"], &["amount", "who"]),
        text_skill(),
    ]);
    let value = |text: &str, name: &str| args(&s, text).and_then(|a| a.get(name).cloned());
    let is = |text: &str| Some(text.to_owned());
    assert_eq!(value("$20 for bob", "amount"), is("$20"));
    assert_eq!(value("+3 for bob", "amount"), is("+3"));
    let message = |text: &str| value(&format!("text mom {text}"), "message");
    assert_eq!(message("\"good night"), is("good night"));
    assert_eq!(message("good night\""), is("good night"));
    assert_eq!(message("\"good night\""), is("good night"));
    assert_eq!(message("she said \"hi\""), is("she said \"hi\""));
    assert_eq!(message("\"hi\" is all"), is("\"hi\" is all"));
}

// ---- limits -----------------------------------------------------------------------------------

/// Every list and text of a skill may be as long as its limit says, and no longer.
#[test]
fn a_skill_is_as_big_as_allowed_and_no_bigger() {
    use jarvis_skills::skill as j;
    let many = |n: usize, one: &dyn Fn(usize) -> String| (0..n).map(one).collect::<Vec<_>>();
    let long = |n: usize| "x".repeat(n);
    type Fill<'a> = &'a dyn Fn(&mut Skill, usize);
    let limits: [(&str, usize, Fill); 10] = [
        ("name", j::MAX_NAME_CHARS, &|s, n| s.name = long(n)),
        ("summary", j::MAX_SUMMARY_CHARS, &|s, n| s.summary = long(n)),
        ("instructions", j::MAX_INSTRUCTIONS_CHARS, &|s, n| {
            s.instructions = long(n);
        }),
        ("triggers", j::MAX_TRIGGERS, &|s, n| {
            s.triggers = many(n, &|i| format!("go {i}"));
        }),
        ("a trigger", j::MAX_TRIGGER_CHARS, &|s, n| {
            s.triggers = vec![long(n)];
        }),
        ("apps", j::MAX_APPS, &|s, n| {
            s.apps = many(n, &|i| format!("com.example.a{i}"));
        }),
        ("an app", j::MAX_BUNDLE_ID_CHARS, &|s, n| {
            s.apps = vec![long(n)]
        }),
        ("tools", j::MAX_TOOLS, &|s, n| {
            s.tools = many(n, &|i| format!("tool{i}"));
        }),
        ("flow keys", j::MAX_FLOW_KEYS, &|s, n| {
            s.flow_keys = many(n, &|i| format!("key {i}"));
        }),
        ("params", j::MAX_PARAMS, &|s, n| {
            s.params = many(n, &|i| format!("p{i}"))
                .iter()
                .map(|p| param(p, false))
                .collect();
        }),
    ];
    for (what, max, fill) in limits {
        let valid = |n: usize| {
            let mut s = wifi_skill();
            fill(&mut s, n);
            s.validate().is_ok()
        };
        assert!(valid(max), "{max}: {what}");
        assert!(!valid(max + 1), "{}: {what}", max + 1);
        assert!(valid(1), "one: {what}");
    }
    let mut s = wifi_skill();
    s.apps = vec![String::new()];
    assert!(s.validate().is_err(), "an app without a name");
}

fn workflow(id: &str, steps: Vec<Step>) -> Workflow {
    Workflow {
        id: id.into(),
        name: id.into(),
        steps,
        ..Workflow::default()
    }
}

fn say(text: &str) -> Step {
    Step::Notify {
        text: text.into(),
        with_result: false,
    }
}

/// The same for a workflow: its steps, the values of a step, and the time of day.
#[test]
fn a_workflow_is_as_big_as_allowed_and_no_bigger() {
    use jarvis_skills::workflow as j;
    let steps = |n: usize| workflow("w", vec![say("hi"); n]).validate().is_ok();
    assert!(steps(j::MAX_WORKFLOW_STEPS) && !steps(j::MAX_WORKFLOW_STEPS + 1) && !steps(0));
    let values = |n: usize| {
        let args = (0..n).map(|i| (format!("p{i}"), "x".to_owned())).collect();
        let skill_id = "text-someone".into();
        let run = Step::RunSkill {
            skill_id,
            args,
            on_screen: false,
        };
        workflow("w", vec![run]).validate().is_ok()
    };
    assert!(values(j::MAX_STEP_ARGS) && !values(j::MAX_STEP_ARGS + 1));
    let at = |hour: u8, minute: u8| {
        let days = [Weekday::Mon].into_iter().collect();
        let mut w = workflow("w", vec![say("hi")]);
        w.trigger = Trigger::Schedule(Schedule { days, hour, minute });
        w.validate().is_ok()
    };
    assert!(at(0, 0) && at(23, 59));
    assert!(!at(24, 0) && !at(23, 60));
}

// ---- running a workflow -----------------------------------------------------------------------

fn wait(ms: u64) -> Step {
    Step::Wait { ms }
}

/// Runs `steps` within `limits`, each effect answered after `after_ms`, and gives back how
/// it ended.
fn ended(steps: Vec<Step>, limits: RunLimits, after_ms: u64) -> (WorkflowStatus, String) {
    let skills = SkillStore::new();
    let mut run = WorkflowRun::new(workflow("w", steps), limits);
    let (mut now, mut event) = (1_000, WorkflowEvent::Start);
    for _ in 0..50 {
        event = match run.step(now, event, &skills).unwrap() {
            WorkflowEffect::Finished { outcome } => return (outcome.status, outcome.summary),
            WorkflowEffect::Notify { .. } => {
                now += after_ms;
                WorkflowEvent::Notified
            }
            WorkflowEffect::Wait { until_ms } => {
                now = until_ms;
                WorkflowEvent::WaitElapsed
            }
            other => panic!("{other:?}"),
        };
    }
    panic!("it never ended")
}

/// Two waits that take the whole hour a run has: that is said once, not also that they leave
/// the task too little of it.
#[test]
fn waits_that_leave_nothing_are_told_once() {
    let task = Step::RunTask {
        text: "Turn off the lights".into(),
        on_screen: false,
    };
    let told = |last_ms: u64| {
        let steps = vec![wait(1_800_000), wait(last_ms), task.clone()];
        WorkflowStore::warnings(&workflow("w", steps), &store_with(vec![]))
    };
    let all = told(1_800_000);
    assert!(
        all.len() == 1 && all[0].contains("ends after 60"),
        "{all:?}"
    );
    let nearly = told(1_799_000);
    assert!(
        nearly.len() == 1 && nearly[0].contains("too much"),
        "{nearly:?}"
    );
}

/// A run may take all of its time and all of its steps, and not more.
#[test]
fn a_run_may_use_up_what_it_has() {
    let limits = |max_steps: u32, max_total_ms: u64| RunLimits {
        max_steps,
        max_total_ms,
        ..RunLimits::default()
    };
    let status = |steps, limits, after| ended(steps, limits, after).0;
    let (done, failed) = (WorkflowStatus::Succeeded, WorkflowStatus::Failed);
    let three = || vec![say("a"), say("b"), say("c")];
    assert_eq!(status(three(), limits(3, 9_000), 0), done);
    assert_eq!(status(three(), limits(2, 9_000), 0), failed);
    assert_eq!(status(three(), limits(3, 9_000), 3_000), done);
    assert_eq!(status(three(), limits(3, 8_999), 3_000), failed);
    let pause = || vec![wait(4_000), wait(5_000)];
    assert_eq!(status(pause(), limits(3, 9_000), 0), done);
    assert_eq!(status(pause(), limits(3, 8_999), 0), failed);
}

/// The summary of a run ends with what its last task said, when it said something.
#[test]
fn a_run_without_a_last_word_is_simply_done() {
    let skills = SkillStore::new();
    let summary = |said: &str| {
        let task = Step::RunTask {
            text: "check the weather".into(),
            on_screen: false,
        };
        let mut run = WorkflowRun::new(workflow("w", vec![task]), RunLimits::default());
        run.step(0, WorkflowEvent::Start, &skills).unwrap();
        let end = WorkflowEvent::SessionFinished {
            status: jarvis_proto::OutcomeStatus::Success,
            summary: said.into(),
        };
        match run.step(1, end, &skills).unwrap() {
            WorkflowEffect::Finished { outcome } => outcome.summary,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(summary("It will rain."), "Done. It will rain.");
    assert_eq!(summary(" "), "Done.");
}

// ---- the stores ---------------------------------------------------------------------------------

/// A store of workflows: full at its limit, a damaged entry goes when a workflow with its
/// name is saved or removed and stays otherwise, and what loading found is told.
#[test]
fn a_workflow_store_keeps_what_it_could_not_read() {
    let full = {
        let mut s = WorkflowStore::new();
        for i in 0..jarvis_skills::MAX_WORKFLOWS {
            s.add(workflow(&format!("w{i}"), vec![say("hi")])).unwrap();
        }
        s
    };
    assert_eq!(full.len(), jarvis_skills::MAX_WORKFLOWS);
    let mut one_more = full.clone();
    assert!(one_more.add(workflow("last", vec![say("hi")])).is_err());

    let damaged = |ids: &[&str]| {
        let entries: Vec<String> = ids
            .iter()
            .map(|id| format!(r#"{{"id":"{id}","name":"N","steps":[]}}"#))
            .collect();
        let list = entries.join(",");
        let json = format!(r#"{{"schema_version":1,"workflows":[{list}]}}"#);
        WorkflowStore::from_json(&json).unwrap()
    };
    let left = |s: &WorkflowStore| s.damaged_ids().into_iter().flatten().collect::<Vec<_>>();
    let mut s = damaged(&["a", "b"]);
    assert_eq!(left(&s), ["a", "b"]);
    assert!(s.has_load_issues());
    assert_eq!(s.load_issues().len(), 2, "{:?}", s.load_issues());
    s.add(workflow("a", vec![say("hi")])).unwrap();
    assert_eq!(left(&s), ["b"]);
    assert!(s.remove("a").is_some());
    assert_eq!(left(&s), ["b"]);
    assert!(s.remove("b").is_none());
    assert_eq!(left(&s), Vec::<String>::new());

    let sound = WorkflowStore::from_json(&full.to_json().unwrap()).unwrap();
    assert!(!sound.has_load_issues() && sound.load_issues().is_empty());
}

/// Of two workflows that are due at the same minute the first by name is told; of two at
/// different times the one that comes first.
#[test]
fn the_next_workflow_is_the_one_that_comes_first() {
    let at = |id: &str, hour: u8| {
        let days = [Weekday::Mon].into_iter().collect();
        let mut w = workflow(id, vec![say("hi")]);
        w.trigger = Trigger::Schedule(Schedule {
            days,
            hour,
            minute: 0,
        });
        w
    };
    let next = |hours: [u8; 2]| {
        let mut s = WorkflowStore::new();
        s.add(at("a", hours[0])).unwrap();
        s.add(at("b", hours[1])).unwrap();
        let (w, minutes) = s.next_scheduled(Weekday::Mon, 60).unwrap().unwrap();
        (w.id.clone(), minutes)
    };
    assert_eq!(next([8, 9]), ("a".to_owned(), 7 * 60));
    assert_eq!(next([9, 8]), ("b".to_owned(), 7 * 60));
    assert_eq!(next([8, 8]), ("a".to_owned(), 7 * 60));
}

/// A phrase is compared with a request of up to four times its own longest length.
#[test]
fn a_long_request_can_still_be_a_workflows_phrase() {
    let mut s = WorkflowStore::new();
    let mut w = workflow("night", vec![say("hi")]);
    w.trigger = Trigger::Phrase {
        text: "good night".into(),
    };
    s.add(w).unwrap();
    let said = |chars: usize| {
        let text = format!("good{}night", " ".repeat(chars - 9));
        s.match_phrase(&text).len()
    };
    assert_eq!((said(480), said(481)), (1, 0));
}

fn learned(key: &str) -> jarvis_memory::Flow {
    jarvis_memory::Flow::new(key.into(), MESSAGES.into(), Vec::new())
}

/// A learned task becomes a skill: a value it names twice is one parameter, and its words
/// are a trigger as long as a trigger may be.
#[test]
fn a_learned_task_becomes_a_skill() {
    let mut s = SkillStore::new();
    let id = s.promote_flow(&learned("text {1} at {2}"), "", 5).unwrap();
    let names: Vec<&str> = s
        .get(&id)
        .unwrap()
        .params
        .iter()
        .map(|p| p.name.as_str())
        .collect();
    assert_eq!(names, ["slot1", "slot2"]);
    let fits = |chars: usize| {
        let key = "a".repeat(chars);
        SkillStore::new()
            .promote_flow(&learned(&key), "Long", 5)
            .is_ok()
    };
    assert!(fits(120) && !fits(121));
}

/// The id made from a name: letters and digits, one dash for anything between them, none at
/// the ends, short enough for a number behind it.
#[test]
fn an_id_is_made_from_the_name() {
    let mut s = SkillStore::new();
    assert_eq!(s.unique_id("Text -- Mom & Dad!"), "text-mom-dad");
    assert_eq!(s.unique_id("--- 7 up"), "7-up");
    assert_eq!(s.unique_id("\u{1f600}"), "skill");
    let long = s.unique_id(&"a".repeat(100));
    assert_eq!(long, "a".repeat(44));
    s.add(skill(&long, &["go"], &[])).unwrap();
    assert_eq!(s.unique_id(&"a".repeat(100)), format!("{long}-2"));
}
