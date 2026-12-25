//! Workflows: validation, the sans-IO runner, the store and schedules.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::*;
use jarvis_proto::OutcomeStatus;
use jarvis_skills::schedule::{MINUTES_PER_DAY, MINUTES_PER_WEEK};
use jarvis_skills::{
    is_due, minutes_since_last, minutes_until_next, Awaiting, Condition, OnFailure, RunError,
    RunLimits, Schedule, Skill, SkillError, SkillStore, Step, Trigger, Weekday, Workflow,
    WorkflowEffect, WorkflowEvent, WorkflowOutcome, WorkflowRun, WorkflowStatus, WorkflowStore,
};

fn args(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}

fn leaving_work() -> Workflow {
    Workflow {
        id: "leaving-work".into(),
        name: "Leaving work".into(),
        trigger: Trigger::External {
            key: "left.office".into(),
        },
        steps: vec![
            Step::AskOwner {
                question: "Tell Mom you're on your way?".into(),
            },
            Step::StopUnless {
                condition: Condition::OwnerSaidYes,
            },
            Step::RunSkill {
                skill_id: "text-someone".into(),
                args: args(&[("contact", "Mom"), ("message", "on my way")]),
                on_screen: false,
            },
            Step::StopUnless {
                condition: Condition::LastSucceeded,
            },
            Step::RunTask {
                text: "Turn on Bluetooth".into(),
                on_screen: false,
            },
            Step::Wait { ms: 60_000 },
            Step::Notify {
                text: "Mom knows you're coming.".into(),
                with_result: false,
            },
        ],
        ..Workflow::default()
    }
}

fn finished(e: &WorkflowEffect) -> &WorkflowOutcome {
    match e {
        WorkflowEffect::Finished { outcome } => outcome,
        other => panic!("not finished: {other:?}"),
    }
}

/// A run plus the skill store it reads at each step.
struct R {
    run: WorkflowRun,
    skills: jarvis_skills::SkillStore,
}

impl R {
    fn new(w: Workflow, skills: &jarvis_skills::SkillStore, limits: RunLimits) -> R {
        R {
            run: WorkflowRun::new(w, limits),
            skills: skills.clone(),
        }
    }

    fn step(&mut self, now: u64, ev: WorkflowEvent) -> Result<WorkflowEffect, RunError> {
        self.run.step(now, ev, &self.skills)
    }
}

impl std::ops::Deref for R {
    type Target = WorkflowRun;
    fn deref(&self) -> &WorkflowRun {
        &self.run
    }
}

fn ok(run: &mut R, now: u64, ev: WorkflowEvent) -> WorkflowEffect {
    run.step(now, ev).unwrap()
}

fn session_done(success: bool, summary: &str) -> WorkflowEvent {
    WorkflowEvent::SessionFinished {
        status: if success {
            OutcomeStatus::Success
        } else {
            OutcomeStatus::Failed
        },
        summary: summary.into(),
    }
}

fn yes() -> WorkflowEvent {
    WorkflowEvent::OwnerAnswered {
        yes: true,
        text: "yes".into(),
    }
}

#[test]
fn a_full_run_emits_each_effect_in_order() {
    let skills = store_with(vec![text_skill()]);
    let mut run = R::new(leaving_work(), &skills, RunLimits::default());
    assert_eq!(run.awaiting(), Awaiting::Start);
    assert_eq!(
        ok(&mut run, 1_000, WorkflowEvent::Start),
        WorkflowEffect::AskOwner {
            question: "Tell Mom you're on your way?".into()
        }
    );
    let e = ok(&mut run, 2_000, yes());
    let WorkflowEffect::StartSession { task, skill, .. } = &e else {
        panic!("{e:?}");
    };
    assert_eq!(task, "text Mom on my way");
    let ctx = skill.as_ref().unwrap();
    assert_eq!(ctx.id, "text-someone");
    assert!(ctx.confine_to_apps);
    assert_eq!(
        ctx.args,
        args(&[("contact", "Mom"), ("message", "on my way")])
    );
    assert_eq!(run.current_step(), Some(2));
    assert_eq!(run.pending(), Some(&e));
    assert_eq!(
        ok(&mut run, 3_000, session_done(true, "Sent")),
        WorkflowEffect::StartSession {
            task: "Turn on Bluetooth".into(),
            skill: None,
            on_screen: false,
            from_file: false,
        }
    );
    assert_eq!(
        ok(&mut run, 4_000, session_done(true, "Bluetooth is on")),
        WorkflowEffect::Wait { until_ms: 64_000 }
    );
    // Too early: the wait is repeated.
    assert_eq!(
        ok(&mut run, 10_000, WorkflowEvent::WaitElapsed),
        WorkflowEffect::Wait { until_ms: 64_000 }
    );
    assert_eq!(
        ok(&mut run, 64_000, WorkflowEvent::WaitElapsed),
        WorkflowEffect::Notify {
            text: "Mom knows you're coming.".into(),
            locked_text: None,
        }
    );
    let done = ok(&mut run, 64_100, WorkflowEvent::Notified);
    let o = finished(&done);
    assert_eq!(o.status, WorkflowStatus::Succeeded);
    assert_eq!(o.steps_run, 7);
    assert_eq!(o.failed_step, None);
    assert!(o.summary.contains("Bluetooth is on"), "{}", o.summary);
    // Finished is sticky.
    assert_eq!(ok(&mut run, 70_000, WorkflowEvent::Start), done);
    assert_eq!(run.outcome(), Some(o));
    assert_eq!(run.awaiting(), Awaiting::Nothing);
}

#[test]
fn stop_unless_stops_when_the_condition_fails() {
    let skills = store_with(vec![text_skill()]);
    let mut run = R::new(leaving_work(), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(
        &mut run,
        1,
        WorkflowEvent::OwnerAnswered {
            yes: false,
            text: "not now".into(),
        },
    );
    let o = finished(&e);
    assert_eq!(o.status, WorkflowStatus::Stopped);
    assert_eq!(o.steps_run, 2);
    assert_eq!(o.failed_step, None);
    assert!(o.summary.contains("step 2"), "{}", o.summary);
}

#[test]
fn summary_condition_is_case_insensitive() {
    let wf = Workflow {
        id: "check".into(),
        name: "Check".into(),
        steps: vec![
            Step::RunTask {
                text: "Check the weather".into(),
                on_screen: false,
            },
            Step::StopUnless {
                condition: Condition::LastSummaryContains {
                    text: "rain".into(),
                },
            },
            Step::Notify {
                text: "Take an umbrella".into(),
                with_result: false,
            },
        ],
        ..Workflow::default()
    };
    let skills = store_with(vec![]);
    let mut run = R::new(wf.clone(), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    assert!(matches!(
        ok(&mut run, 1, session_done(true, "RAIN expected at 4pm")),
        WorkflowEffect::Notify { .. }
    ));
    // Also when it stands at the end of a long answer.
    let mut run = R::new(wf.clone(), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    let long = format!("{}Then rain.", "Sunny until noon. ".repeat(40));
    assert!(matches!(
        ok(&mut run, 1, session_done(true, &long)),
        WorkflowEffect::Notify { .. }
    ));
    let mut run = R::new(wf, &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(&mut run, 1, session_done(true, "Sunny all day"));
    assert_eq!(finished(&e).status, WorkflowStatus::Stopped);
}

/// An answer that was cut off is given as far as it came, with "…" at its end. What the
/// condition looks for may have stood behind that: the run ends and says so, instead of
/// calling the condition false; and it does not go on either, whatever is chosen for a step
/// that fails.
#[test]
fn a_condition_on_an_answer_that_was_cut_off_is_not_decided() {
    for on_failure in [OnFailure::Stop, OnFailure::Continue] {
        let wf = Workflow {
            id: "umbrella".into(),
            name: "Umbrella".into(),
            on_failure,
            steps: vec![
                Step::RunTask {
                    text: "Check the weather".into(),
                    on_screen: false,
                },
                Step::StopUnless {
                    condition: Condition::LastSummaryContains {
                        text: "rain".into(),
                    },
                },
                Step::Notify {
                    text: "Take an umbrella".into(),
                    with_result: false,
                },
            ],
            ..Workflow::default()
        };
        let after = |answer: &str| {
            let mut run = R::new(wf.clone(), &store_with(vec![]), RunLimits::default());
            ok(&mut run, 0, WorkflowEvent::Start);
            ok(&mut run, 1, session_done(true, answer))
        };
        let end = after("Sunny until noon, then \u{2026}");
        let end = finished(&end);
        assert_eq!(end.status, WorkflowStatus::Failed);
        assert_eq!(end.failed_step, Some(1));
        assert_eq!(
            end.summary,
            "Step 2 failed: \"the last result mentions rain\" could not be checked, the answer \
             was cut off."
        );
        // What is there counts.
        let told = after("Rain from noon, then \u{2026}");
        assert!(matches!(told, WorkflowEffect::Notify { .. }));
        let whole = after("Sunny until noon, then clouds");
        assert_eq!(finished(&whole).status, WorkflowStatus::Stopped);
    }
}

#[test]
fn a_failed_session_stops_or_continues_per_on_failure() {
    let wf = |on_failure| Workflow {
        id: "two".into(),
        name: "Two tasks".into(),
        on_failure,
        steps: vec![
            Step::RunTask {
                text: "Order coffee".into(),
                on_screen: false,
            },
            Step::RunTask {
                text: "Turn on Do Not Disturb".into(),
                on_screen: false,
            },
        ],
        ..Workflow::default()
    };
    let skills = store_with(vec![]);
    let mut run = R::new(wf(OnFailure::Stop), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(
        &mut run,
        1,
        session_done(false, "Blocked: the owner declined a payment action."),
    );
    let o = finished(&e);
    assert_eq!(o.status, WorkflowStatus::Failed);
    assert_eq!(o.failed_step, Some(0));
    assert_eq!(o.steps_run, 1);
    assert!(o.summary.contains("declined"), "{}", o.summary);

    let mut run = R::new(wf(OnFailure::Continue), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    assert!(matches!(
        ok(&mut run, 1, session_done(false, "")),
        WorkflowEffect::StartSession { .. }
    ));
    let e = ok(&mut run, 2, session_done(true, "DND on"));
    let o = finished(&e);
    assert_eq!(o.status, WorkflowStatus::CompletedWithFailures);
    assert_eq!(o.failed_step, Some(0));
    assert_eq!(o.steps_run, 2);
}

#[test]
fn missing_disabled_or_underfilled_skills_fail_their_step_with_a_reason() {
    let mut disabled = text_skill();
    disabled.id = "text-disabled".into();
    disabled.enabled = false;
    let skills = store_with(vec![text_skill(), disabled]);
    for (skill_id, a, needle) in [
        ("no-such-skill", args(&[]), "does not exist"),
        (
            "text-disabled",
            args(&[("contact", "Mom"), ("message", "hi")]),
            "disabled",
        ),
        ("text-someone", args(&[("contact", "Mom")]), "needs message"),
    ] {
        let wf = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps: vec![Step::RunSkill {
                skill_id: skill_id.into(),
                args: a,
                on_screen: false,
            }],
            ..Workflow::default()
        };
        let mut run = R::new(wf, &skills, RunLimits::default());
        let e = ok(&mut run, 0, WorkflowEvent::Start);
        let o = finished(&e);
        assert_eq!(o.status, WorkflowStatus::Failed, "{skill_id}");
        assert_eq!(o.failed_step, Some(0));
        assert!(o.summary.contains(needle), "{skill_id}: {}", o.summary);
    }
}

#[test]
fn unexpected_events_are_typed_errors_that_leave_the_run_unchanged() {
    let skills = store_with(vec![text_skill()]);
    let mut run = R::new(leaving_work(), &skills, RunLimits::default());
    assert_eq!(
        run.step(0, WorkflowEvent::WaitElapsed),
        Err(RunError::UnexpectedEvent {
            got: "wait_elapsed",
            expected: "start"
        })
    );
    assert_eq!(run.awaiting(), Awaiting::Start);
    let ask = ok(&mut run, 0, WorkflowEvent::Start);
    for bad in [
        WorkflowEvent::Start,
        session_done(true, "x"),
        WorkflowEvent::Notified,
        WorkflowEvent::WaitElapsed,
    ] {
        let err = run.step(5, bad.clone()).unwrap_err();
        assert!(err.to_string().contains("owner_answered"), "{err}");
        assert_eq!(run.awaiting(), Awaiting::Answer);
        assert_eq!(run.pending(), Some(&ask));
    }
    // The right answer still works afterwards.
    assert!(matches!(
        ok(&mut run, 6, yes()),
        WorkflowEffect::StartSession { .. }
    ));
    // Even past the deadline, a wrong event does not change the state.
    let late = RunLimits::default().max_total_ms + 10;
    assert!(run.step(late, yes()).is_err());
    assert_eq!(run.awaiting(), Awaiting::Session);
}

#[test]
fn cancel_is_honoured_everywhere() {
    let skills = store_with(vec![text_skill()]);
    let mut before = R::new(leaving_work(), &skills, RunLimits::default());
    let e = ok(&mut before, 0, WorkflowEvent::Cancel);
    assert_eq!(finished(&e).status, WorkflowStatus::Cancelled);
    assert_eq!(finished(&e).steps_run, 0);
    let mut during = R::new(leaving_work(), &skills, RunLimits::default());
    ok(&mut during, 0, WorkflowEvent::Start);
    ok(&mut during, 1, yes());
    let e = ok(&mut during, 2, WorkflowEvent::Cancel);
    assert_eq!(finished(&e).status, WorkflowStatus::Cancelled);
    assert_eq!(finished(&e).steps_run, 3);
}

#[test]
fn limits_bound_steps_time_and_waits() {
    let skills = store_with(vec![text_skill()]);
    let tight = RunLimits {
        max_steps: 3,
        ..RunLimits::default()
    };
    let mut run = R::new(leaving_work(), &skills, tight);
    let e = ok(&mut run, 0, WorkflowEvent::Start);
    assert_eq!(finished(&e).status, WorkflowStatus::Failed);
    assert!(finished(&e).summary.contains("more than 3 steps"));

    let short_wait = RunLimits {
        max_wait_ms: 30_000,
        ..RunLimits::default()
    };
    let mut run = R::new(leaving_work(), &skills, short_wait);
    ok(&mut run, 0, WorkflowEvent::Start);
    ok(&mut run, 1, yes());
    ok(&mut run, 2, session_done(true, "Sent"));
    let e = ok(&mut run, 3, session_done(true, "On"));
    assert_eq!(finished(&e).failed_step, Some(5));
    assert!(
        finished(&e).summary.contains("longer than"),
        "{}",
        finished(&e).summary
    );

    let short_total = RunLimits {
        max_total_ms: 10_000,
        ..RunLimits::default()
    };
    let mut run = R::new(leaving_work(), &skills, short_total);
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(&mut run, 10_001, yes());
    assert_eq!(finished(&e).status, WorkflowStatus::Failed);
    assert!(finished(&e).summary.contains("out of time"));
}

/// TIME-5: a task that ends after the hour has ended all the same. The run is over with it
/// when it was the last step, and out of time only when another one would have to start.
#[test]
fn a_task_that_ends_late_counts_as_what_it_was() {
    let skills = store_with(vec![]);
    let limits = RunLimits {
        max_total_ms: 10_000,
        ..RunLimits::default()
    };
    let tasks = |n: usize| Workflow {
        steps: vec![
            Step::RunTask {
                text: "Order the shopping".into(),
                on_screen: false,
            };
            n
        ],
        ..leaving_work()
    };
    let mut run = R::new(tasks(1), &skills, limits);
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(&mut run, 20_000, session_done(true, "Ordered"));
    assert_eq!(finished(&e).status, WorkflowStatus::Succeeded, "{e:?}");

    let mut run = R::new(tasks(2), &skills, limits);
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(&mut run, 20_000, session_done(true, "Ordered"));
    let o = finished(&e);
    assert_eq!(o.status, WorkflowStatus::Failed);
    assert!(o.summary.contains("out of time"), "{}", o.summary);
    assert_eq!((o.steps_run, o.failed_step), (1, None));

    // One that failed says why, not that time was up.
    let mut run = R::new(tasks(1), &skills, limits);
    ok(&mut run, 0, WorkflowEvent::Start);
    let e = ok(&mut run, 20_000, session_done(false, "The shop is closed"));
    assert!(finished(&e).summary.contains("The shop is closed"));
}

#[test]
fn invalid_or_disabled_workflows_fail_at_start() {
    let skills = store_with(vec![]);
    let mut wf = leaving_work();
    wf.enabled = false;
    let e = R::new(wf, &skills, RunLimits::default()).step(0, WorkflowEvent::Start);
    assert!(finished(&e.unwrap()).summary.contains("disabled"));
    let wf = Workflow {
        id: "Bad".into(),
        ..leaving_work()
    };
    let e = R::new(wf, &skills, RunLimits::default())
        .step(0, WorkflowEvent::Start)
        .unwrap();
    assert!(finished(&e).summary.contains("not valid"));
}

#[test]
fn workflow_validation_enforces_limits() {
    leaving_work().validate().unwrap();
    let base = leaving_work();
    let bad = [
        Workflow {
            steps: vec![],
            ..base.clone()
        },
        Workflow {
            steps: vec![
                Step::Notify {
                    text: "x".into(),
                    with_result: false
                };
                25
            ],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::Wait { ms: 0 }],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::Wait { ms: 3_600_001 }],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::RunTask {
                text: " ".into(),
                on_screen: false,
            }],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::RunTask {
                text: "t".repeat(501),
                on_screen: false,
            }],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::RunSkill {
                skill_id: "Nope!".into(),
                args: args(&[]),
                on_screen: false,
            }],
            ..base.clone()
        },
        Workflow {
            steps: vec![Step::RunSkill {
                skill_id: "ok".into(),
                args: args(&[("Bad", "x")]),
                on_screen: false,
            }],
            ..base.clone()
        },
        Workflow {
            trigger: Trigger::Phrase {
                text: "please".into(),
            },
            ..base.clone()
        },
        Workflow {
            trigger: Trigger::External {
                key: "Has Space".into(),
            },
            ..base.clone()
        },
        Workflow {
            trigger: Trigger::Schedule(Schedule {
                days: BTreeSet::new(),
                hour: 7,
                minute: 0,
            }),
            ..base.clone()
        },
        Workflow {
            trigger: Trigger::Schedule(Schedule {
                days: [Weekday::Mon].into(),
                hour: 24,
                minute: 0,
            }),
            ..base.clone()
        },
        Workflow {
            name: String::new(),
            ..base.clone()
        },
    ];
    for w in bad {
        assert!(w.validate().is_err(), "{w:?}");
    }
    Workflow {
        steps: vec![
            Step::Notify {
                text: "x".into(),
                with_result: false
            };
            24
        ],
        ..base
    }
    .validate()
    .unwrap();
}

fn weekday_morning() -> Workflow {
    Workflow {
        id: "morning".into(),
        name: "Morning".into(),
        trigger: Trigger::Schedule(Schedule {
            days: [
                Weekday::Mon,
                Weekday::Tue,
                Weekday::Wed,
                Weekday::Thu,
                Weekday::Fri,
            ]
            .into(),
            hour: 7,
            minute: 30,
        }),
        steps: vec![Step::RunSkill {
            skill_id: "wifi-off".into(),
            args: args(&[]),
            on_screen: false,
        }],
        ..Workflow::default()
    }
}

#[test]
fn store_crud_json_and_lookups() {
    let skills = store_with(vec![wifi_skill()]);
    let mut s = WorkflowStore::new();
    s.add(leaving_work()).unwrap();
    s.add(weekday_morning()).unwrap();
    s.add(Workflow {
        id: "bedtime".into(),
        name: "Bedtime".into(),
        trigger: Trigger::Phrase {
            text: "Good night!".into(),
        },
        steps: vec![Step::RunTask {
            text: "Turn on Do Not Disturb".into(),
            on_screen: false,
        }],
        ..Workflow::default()
    })
    .unwrap();
    assert_eq!(
        s.add(weekday_morning()),
        Err(SkillError::DuplicateId("morning".into()))
    );
    let ids: Vec<&str> = s.list().iter().map(|w| w.id.as_str()).collect();
    assert_eq!(ids, vec!["bedtime", "leaving-work", "morning"]);

    // Warnings, not errors, for skills that do not exist (text-someone is not in `skills`).
    let warnings = WorkflowStore::warnings(&leaving_work(), &skills);
    assert_eq!(
        warnings,
        vec!["step 3: there is no skill \"text-someone\"".to_owned()]
    );
    assert!(WorkflowStore::warnings(&weekday_morning(), &skills).is_empty());
    let with_text = store_with(vec![text_skill()]);
    let mut wf = leaving_work();
    wf.steps[2] = Step::RunSkill {
        skill_id: "text-someone".into(),
        args: args(&[("contact", "Mom"), ("colour", "red")]),
        on_screen: false,
    };
    let w = WorkflowStore::warnings(&wf, &with_text);
    assert_eq!(
        w,
        vec!["step 3: the skill \"text-someone\" has no parameter \"colour\"".to_owned()]
    );
    wf.steps[2] = Step::RunSkill {
        skill_id: "text-someone".into(),
        args: args(&[("contact", "Mom")]),
        on_screen: false,
    };
    let w = WorkflowStore::warnings(&wf, &with_text);
    assert_eq!(
        w,
        vec!["step 3: the skill \"text-someone\" needs message".to_owned()]
    );

    // Lookups.
    let names = |v: Vec<&Workflow>| v.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
    assert_eq!(names(s.match_phrase("good night")), vec!["bedtime"]);
    assert_eq!(
        names(s.match_phrase("Hey Jarvis, good night please")),
        vec!["bedtime"]
    );
    assert!(s.match_phrase("good morning").is_empty());
    assert!(s.match_phrase(&"good night ".repeat(100_000)).is_empty());
    assert_eq!(names(s.for_external("left.office")), vec!["leaving-work"]);
    assert_eq!(names(s.for_external(" LEFT.OFFICE ")), vec!["leaving-work"]);
    assert!(s.for_external("arrived.home").is_empty());
    assert_eq!(
        names(s.due(Weekday::Mon, 7 * 60 + 30, 1).unwrap()),
        vec!["morning"]
    );
    assert!(s.due(Weekday::Mon, 7 * 60 + 31, 1).unwrap().is_empty());
    assert_eq!(
        names(s.due(Weekday::Mon, 7 * 60 + 45, 20).unwrap()),
        vec!["morning"]
    );
    assert!(s.due(Weekday::Sat, 7 * 60 + 30, 1).unwrap().is_empty());
    let (next, minutes) = s.next_scheduled(Weekday::Fri, 8 * 60).unwrap().unwrap();
    assert_eq!(next.id, "morning");
    assert_eq!(minutes, 3 * MINUTES_PER_DAY - 30);

    // Disabled workflows are never found.
    let mut off = weekday_morning();
    off.enabled = false;
    s.update(off, 10).unwrap();
    assert!(s.due(Weekday::Mon, 7 * 60 + 30, 1).unwrap().is_empty());
    assert!(s.next_scheduled(Weekday::Mon, 0).unwrap().is_none());

    // Bookkeeping and the snapshot.
    let outcome = WorkflowOutcome {
        status: WorkflowStatus::Succeeded,
        steps_run: 1,
        summary: "Done.".into(),
        failed_step: None,
    };
    s.record_run("bedtime", 99, &outcome).unwrap();
    assert_eq!(
        s.record_run("nope", 1, &outcome),
        Err(SkillError::NotFound("nope".into()))
    );
    let bed = s.get("bedtime").unwrap();
    assert_eq!((bed.runs, bed.last_run_ms), (1, Some(99)));
    let mut renamed = bed.clone();
    renamed.name = "Bed".into();
    renamed.runs = 0;
    renamed.last_outcome = None;
    s.update(renamed, 11).unwrap();
    assert_eq!(s.get("bedtime").unwrap().last_outcome, Some(outcome));
    let json = s.to_json().unwrap();
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["schema_version"], 1);
    assert_eq!(v["workflows"][2]["trigger"]["type"], "schedule");
    assert_eq!(v["workflows"][2]["trigger"]["days"][0], "mon");
    assert_eq!(
        v["workflows"][1]["steps"][1]["condition"]["type"],
        "owner_said_yes"
    );
    assert_eq!(WorkflowStore::from_json(&json).unwrap(), s);
    assert!(s.remove("bedtime").is_some());
    assert_eq!(s.len(), 2);
}

/// Review pass 35 (low): a stored workflow without `enabled` loads disabled, so a scheduled
/// one never starts running unattended because the field was lost; one that says so stays
/// enabled, and code building on `Workflow::default()` gets an enabled workflow.
#[test]
fn a_stored_workflow_without_enabled_loads_disabled() {
    let json = r#"{"schema_version":1,"workflows":[
        {"id":"m","name":"M","trigger":{"type":"schedule","days":["mon"],"hour":7,"minute":30},
         "steps":[{"type":"notify","text":"hi"}]},
        {"id":"e","name":"E","enabled":true,"steps":[{"type":"notify","text":"hi"}]}
    ]}"#;
    let (s, issues) = WorkflowStore::from_json_with_issues(json).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!s.get("m").unwrap().enabled);
    assert!(s.get("e").unwrap().enabled);
    let w: Workflow = serde_json::from_str(r#"{"id":"w","name":"W"}"#).unwrap();
    assert!(!w.enabled);
    assert!(Workflow::default().enabled);
}

#[test]
fn workflow_snapshots_tolerate_unknown_fields_and_reject_corruption() {
    let json = r#"{"schema_version":1,"extra":true,"workflows":[
        {"id":"w","name":"W","steps":[{"type":"notify","text":"hi","icon":"bell"}],"colour":"red"},
        {"id":"x","name":"X","steps":[{"type":"teleport"}]},
        {"id":"w","name":"Dup","steps":[{"type":"notify","text":"hi"}]}
    ]}"#;
    let (s, issues) = WorkflowStore::from_json_with_issues(json).unwrap();
    assert_eq!(s.len(), 1);
    assert_eq!(s.get("w").unwrap().name, "W");
    assert_eq!(issues.len(), 4, "{issues:?}");
    assert_eq!(issues[0], "snapshot: unknown field extra ignored");
    assert_eq!(
        issues[1],
        "workflows[0] \"w\" (W): unknown field colour ignored"
    );
    assert!(issues[2].starts_with("workflows[1] \"x\" (X): not loaded, kept unchanged"));
    assert!(s.has_load_issues());
    // Nothing is lost on save: both unreadable entries come back, and are reported again.
    let (again, issues2) = WorkflowStore::from_json_with_issues(&s.to_json().unwrap()).unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(issues2.len(), 2, "{issues2:?}");
    assert!(again.to_json().unwrap().contains("teleport"));
    for bad in ["", "[]", r#"{"workflows":{}}"#, "{"] {
        assert!(WorkflowStore::from_json(bad).is_err(), "{bad:?}");
    }
    assert!(matches!(
        WorkflowStore::from_json(r#"{"schema_version":9}"#),
        Err(SkillError::NewerSchema { found: 9, .. })
    ));
}

// ---------------------------------------------------------------------------------------
// Schedules: property-style checks over every start minute of the week.
// ---------------------------------------------------------------------------------------

/// Whether minute `m` of the week (0 = Monday 00:00) is a scheduled minute.
fn fires_at(s: &Schedule, m: u32) -> bool {
    let day = Weekday::ALL[(m / MINUTES_PER_DAY) as usize];
    s.days.contains(&day) && m % MINUTES_PER_DAY == u32::from(s.hour) * 60 + u32::from(s.minute)
}

fn schedules() -> Vec<Schedule> {
    vec![
        Schedule {
            days: Weekday::ALL.into_iter().collect(),
            hour: 0,
            minute: 0,
        },
        Schedule {
            days: Weekday::ALL.into_iter().collect(),
            hour: 23,
            minute: 59,
        },
        Schedule {
            days: [Weekday::Mon, Weekday::Wed, Weekday::Fri].into(),
            hour: 7,
            minute: 30,
        },
        Schedule {
            days: [Weekday::Sun].into(),
            hour: 12,
            minute: 0,
        },
        Schedule {
            days: [Weekday::Sat, Weekday::Sun].into(),
            hour: 9,
            minute: 15,
        },
    ]
}

#[test]
fn minutes_until_next_is_the_first_firing_minute_ahead_for_every_start_point() {
    for s in schedules() {
        for start in 0..MINUTES_PER_WEEK {
            let weekday = Weekday::ALL[(start / MINUTES_PER_DAY) as usize];
            let mod_day = start % MINUTES_PER_DAY;
            let d = minutes_until_next(&s, weekday, mod_day).unwrap();
            assert!(d < MINUTES_PER_WEEK, "{s:?} at {start}: {d}");
            assert!(
                fires_at(&s, (start + d) % MINUTES_PER_WEEK),
                "{s:?} at {start}: +{d}"
            );
            // Nothing fires earlier.
            for e in 0..d.min(MINUTES_PER_DAY + 2) {
                assert!(
                    !fires_at(&s, (start + e) % MINUTES_PER_WEEK),
                    "{s:?} at {start}: +{e}"
                );
            }
            let back = minutes_since_last(&s, weekday, mod_day).unwrap();
            assert!(back < MINUTES_PER_WEEK);
            assert!(fires_at(
                &s,
                (start + MINUTES_PER_WEEK - back) % MINUTES_PER_WEEK
            ));
            assert_eq!(d == 0, back == 0);
            assert_eq!(is_due(&s, weekday, mod_day, 1).unwrap(), d == 0);
        }
    }
}

#[test]
fn next_and_last_are_consistent_across_the_week() {
    for s in schedules() {
        // Walking forward d minutes then asking "since last" gives 0, and one minute later 1.
        for start in (0..MINUTES_PER_WEEK).step_by(7) {
            let weekday = Weekday::ALL[(start / MINUTES_PER_DAY) as usize];
            let d = minutes_until_next(&s, weekday, start % MINUTES_PER_DAY).unwrap();
            let at = (start + d) % MINUTES_PER_WEEK;
            let w2 = Weekday::ALL[(at / MINUTES_PER_DAY) as usize];
            assert_eq!(minutes_since_last(&s, w2, at % MINUTES_PER_DAY).unwrap(), 0);
            let after = (at + 1) % MINUTES_PER_WEEK;
            let w3 = Weekday::ALL[(after / MINUTES_PER_DAY) as usize];
            let since = minutes_since_last(&s, w3, after % MINUTES_PER_DAY).unwrap();
            assert!(since == 1 || fires_at(&s, after), "{s:?} {after}: {since}");
        }
    }
}

/// Review finding w8: out-of-range input is a typed error, not a clamp.
#[test]
fn out_of_range_schedules_and_times_are_errors() {
    let never = Schedule::default();
    assert!(matches!(
        minutes_until_next(&never, Weekday::Mon, 0),
        Err(SkillError::Schedule(_))
    ));
    assert!(is_due(&never, Weekday::Mon, 0, 10_000).is_err());
    let late = &schedules()[1];
    assert!(minutes_until_next(late, Weekday::Mon, 1_440).is_err());
    assert!(minutes_since_last(late, Weekday::Mon, 5_000).is_err());
    let bad = Schedule {
        days: [Weekday::Mon].into(),
        hour: 24,
        minute: 0,
    };
    assert!(minutes_until_next(&bad, Weekday::Mon, 0).is_err());
    let bad = Schedule {
        days: [Weekday::Mon].into(),
        hour: 7,
        minute: 60,
    };
    assert!(minutes_since_last(&bad, Weekday::Mon, 0).is_err());
    assert_eq!(Weekday::from_index(6).unwrap(), Weekday::Sun);
    assert!(Weekday::from_index(7).is_err());
    let mut store = WorkflowStore::new();
    store.add(weekday_morning()).unwrap();
    assert!(store.due(Weekday::Mon, 1_440, 1).is_err());
    assert!(store.next_scheduled(Weekday::Mon, 99_999).is_err());
    // A window of 0 is never due.
    assert!(!is_due(&schedules()[0], Weekday::Mon, 0, 0).unwrap());
}

/// FLOW-1 for workflows: a session whose summary a later step reads is told so, so that a
/// learned routine does not end it with "Done (saved routine).".
#[test]
fn a_session_whose_summary_is_read_is_told_so() {
    let reads = |text: &str| Step::StopUnless {
        condition: Condition::LastSummaryContains { text: text.into() },
    };
    let task = |text: &str| Step::RunTask {
        text: text.into(),
        on_screen: false,
    };
    let skills = store_with(vec![]);
    let mut run = WorkflowRun::new(
        Workflow {
            id: "rain".into(),
            name: "Rain".into(),
            steps: vec![
                task("Look at the weather for tomorrow"),
                Step::Notify {
                    text: "Looked.".into(),
                    with_result: false,
                },
                reads("rain"),
                task("Turn on the umbrella reminder"),
                Step::StopUnless {
                    condition: Condition::LastSucceeded,
                },
                task("Close the blinds"),
            ],
            ..Workflow::default()
        },
        RunLimits::default(),
    );
    let done = |summary: &str| WorkflowEvent::SessionFinished {
        status: OutcomeStatus::Success,
        summary: summary.into(),
    };
    assert!(!run.answer_needed(), "nothing runs yet");
    run.step(0, WorkflowEvent::Start, &skills).unwrap();
    assert!(run.answer_needed(), "a condition reads the forecast");
    run.step(1, done("Rain, 12 degrees"), &skills).unwrap();
    assert!(!run.answer_needed(), "no session runs");
    run.step(2, WorkflowEvent::Notified, &skills).unwrap();
    assert!(
        !run.answer_needed(),
        "whether it worked is enough for the next step"
    );
    run.step(3, done("On"), &skills).unwrap();
    assert!(!run.answer_needed(), "nobody reads the last one");
}

/// WF-9: waits that use up the hour a run may take were saved without a word, and the run
/// failed at the wait every time.
#[test]
fn waits_that_use_up_the_time_of_a_run_are_warned_about() {
    let skills = store_with(vec![]);
    let half_hour = Step::Wait { ms: 1_800_000 };
    let note = |text: &str| Step::Notify {
        text: text.into(),
        with_result: false,
    };
    let with = |steps: Vec<Step>, on_failure: OnFailure| Workflow {
        id: "waits".into(),
        name: "Waits".into(),
        steps,
        on_failure,
        ..Workflow::default()
    };
    let w = with(
        vec![
            half_hour.clone(),
            note("half time"),
            half_hour.clone(),
            note("done"),
        ],
        OnFailure::Stop,
    );
    assert_eq!(w.validate(), Ok(()));
    let found = WorkflowStore::warnings(&w, &skills);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].starts_with("step 3:") && found[0].contains("60 minutes"),
        "{found:?}"
    );

    // The run agrees: a moment passes before the second wait, and that wait is refused.
    let mut run = R::new(w, &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    ok(&mut run, 1_800_000, WorkflowEvent::WaitElapsed);
    let end = ok(&mut run, 1_800_050, WorkflowEvent::Notified);
    assert_eq!(finished(&end).failed_step, Some(2), "{end:?}");

    // One line, at the first wait that cannot be kept, also when later ones fail too.
    let w = with(
        vec![half_hour.clone(), half_hour.clone(), half_hour.clone()],
        OnFailure::Continue,
    );
    let found = WorkflowStore::warnings(&w, &skills);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("step 2:"), "{found:?}");

    // Just under the hour there is nothing to say.
    let w = with(
        vec![half_hour.clone(), Step::Wait { ms: 1_799_000 }],
        OnFailure::Stop,
    );
    assert_eq!(WorkflowStore::warnings(&w, &skills), Vec::<String>::new());
}

/// WF-6: a question nobody answered ends the run at the question, and the outcome says so. The
/// steps behind it do not run, whether or not a condition looks at the answer; the owner who
/// says no still decides with a condition.
#[test]
fn a_question_without_an_answer_stops_the_run() {
    let question = Step::AskOwner {
        question: "Lock the front door?".into(),
    };
    let only_if = Step::StopUnless {
        condition: Condition::OwnerSaidYes,
    };
    let task = Step::RunTask {
        text: "Lock the front door".into(),
        on_screen: false,
    };
    let after = |steps: Vec<Step>, answer: WorkflowEvent| {
        let w = Workflow {
            id: "door".into(),
            name: "Door".into(),
            steps,
            on_failure: OnFailure::Continue,
            ..Workflow::default()
        };
        let mut run = R::new(w, &store_with(vec![]), RunLimits::default());
        ok(&mut run, 0, WorkflowEvent::Start);
        ok(&mut run, 10, answer)
    };
    let no = WorkflowEvent::OwnerAnswered {
        yes: false,
        text: String::new(),
    };
    for steps in [
        vec![question.clone(), only_if.clone(), task.clone()],
        vec![question.clone(), task.clone()],
    ] {
        let end = after(steps, WorkflowEvent::NotAnswered);
        let silent = finished(&end);
        assert_eq!(silent.status, WorkflowStatus::Stopped);
        assert_eq!((silent.steps_run, silent.failed_step), (1, None));
        assert_eq!(
            silent.summary,
            "Stopped at step 1: the question was not answered."
        );
    }
    let end = after(vec![question.clone(), only_if, task.clone()], no.clone());
    assert_eq!(
        finished(&end).summary,
        "Stopped at step 2: \"the owner said yes\" did not hold."
    );
    assert!(matches!(
        after(vec![question, task.clone()], no),
        WorkflowEffect::StartSession { .. }
    ));
    // It answers a question only.
    let w = Workflow {
        id: "task".into(),
        name: "Task".into(),
        steps: vec![task],
        ..Workflow::default()
    };
    let mut run = R::new(w, &store_with(vec![]), RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    assert!(matches!(
        run.step(1, WorkflowEvent::NotAnswered),
        Err(RunError::UnexpectedEvent {
            got: "not_answered",
            ..
        })
    ));
}

/// A yes counts for the last question only: asked again and not answered, there is no yes.
#[test]
fn a_yes_does_not_outlive_a_later_question() {
    let ask = |q: &str| Step::AskOwner { question: q.into() };
    let w = Workflow {
        id: "two".into(),
        name: "Two".into(),
        steps: vec![
            ask("Close the windows?"),
            ask("Lock the front door?"),
            Step::StopUnless {
                condition: Condition::OwnerSaidYes,
            },
            Step::RunTask {
                text: "Lock the front door".into(),
                on_screen: false,
            },
        ],
        ..Workflow::default()
    };
    let mut run = R::new(w, &store_with(vec![]), RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    ok(&mut run, 1, yes());
    let end = ok(&mut run, 2, WorkflowEvent::NotAnswered);
    assert_eq!(finished(&end).status, WorkflowStatus::Stopped);
}

/// Near WF-9: a condition that nothing before it can fulfil stops every run at its step, and
/// was saved without a word too.
#[test]
fn conditions_that_can_never_hold_are_warned_about() {
    let skills = store_with(vec![wifi_skill()]);
    let only_if = |condition: Condition| Step::StopUnless { condition };
    let mentions = || Condition::LastSummaryContains {
        text: "found".into(),
    };
    let ask = Step::AskOwner {
        question: "Go on?".into(),
    };
    let task = Step::RunTask {
        text: "Turn on Bluetooth".into(),
        on_screen: false,
    };
    let skill = Step::RunSkill {
        skill_id: "wifi-off".into(),
        args: BTreeMap::new(),
        on_screen: false,
    };
    let note = Step::Notify {
        text: "hi".into(),
        with_result: false,
    };
    let warned = |steps: Vec<Step>| {
        let w = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            ..Workflow::default()
        };
        assert_eq!(w.validate(), Ok(()));
        WorkflowStore::warnings(&w, &skills)
    };
    for (steps, start) in [
        (
            vec![only_if(Condition::OwnerSaidYes), task.clone()],
            "step 1:",
        ),
        // The question comes after the condition.
        (
            vec![
                note.clone(),
                only_if(Condition::OwnerSaidYes),
                ask.clone(),
                task.clone(),
            ],
            "step 2:",
        ),
        (
            vec![only_if(Condition::LastSucceeded), task.clone()],
            "step 1:",
        ),
        (
            vec![ask.clone(), note.clone(), only_if(mentions()), task.clone()],
            "step 3:",
        ),
    ] {
        let found = warned(steps);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with(start), "{found:?}");
        assert!(found[0].contains("always stops here"), "{found:?}");
    }
    for steps in [
        vec![ask, only_if(Condition::OwnerSaidYes), task.clone()],
        vec![task, note, only_if(Condition::LastSucceeded)],
        vec![skill, only_if(mentions())],
    ] {
        assert_eq!(warned(steps), Vec::<String>::new());
    }
}

/// WF-17: the owner says No and the next task runs all the same, when no condition looks at the
/// answer; a condition on the last task's result does not. Such a question is named.
#[test]
fn a_question_whose_answer_nothing_looks_at_is_warned_about() {
    let skills = store_with(vec![wifi_skill()]);
    let only_if = |condition: Condition| Step::StopUnless { condition };
    let ask = || Step::AskOwner {
        question: "Text Sam that I walk?".into(),
    };
    let task = |text: &str| Step::RunTask {
        text: text.into(),
        on_screen: false,
    };
    let skill = Step::RunSkill {
        skill_id: "wifi-off".into(),
        args: BTreeMap::new(),
        on_screen: false,
    };
    let note = || Step::Notify {
        text: "hi".into(),
        with_result: false,
    };
    let flow = |steps: Vec<Step>| {
        let w = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            ..Workflow::default()
        };
        assert_eq!(w.validate(), Ok(()));
        w
    };
    let wrong = flow(vec![
        task("Check the weather"),
        ask(),
        only_if(Condition::LastSucceeded),
        task("Text Sam I'm walking"),
    ]);
    // What the owner would meet: No, and the text is on its way.
    let mut run = R::new(wrong.clone(), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    ok(
        &mut run,
        1_000,
        WorkflowEvent::SessionFinished {
            status: OutcomeStatus::Success,
            summary: "Sunny".into(),
        },
    );
    let after = ok(
        &mut run,
        2_000,
        WorkflowEvent::OwnerAnswered {
            yes: false,
            text: "no".into(),
        },
    );
    assert!(
        matches!(&after, WorkflowEffect::StartSession { task, .. } if task.contains("walking")),
        "{after:?}"
    );

    for (steps, n) in [
        (wrong.steps.clone(), 2),
        (vec![ask(), task("Go")], 1),
        (
            vec![
                note(),
                ask(),
                note(),
                Step::Wait { ms: 1_000 },
                skill.clone(),
            ],
            2,
        ),
        // The condition stands behind the task, or belongs to the next question.
        (vec![ask(), task("Go"), only_if(Condition::OwnerSaidYes)], 1),
        (
            vec![
                ask(),
                task("Go"),
                ask(),
                only_if(Condition::OwnerSaidYes),
                task("On"),
            ],
            1,
        ),
    ] {
        let found = WorkflowStore::warnings(&flow(steps.clone()), &skills);
        assert_eq!(found.len(), 1, "{steps:?}: {found:?}");
        assert_eq!(
            found[0],
            format!("step {n}: no condition looks at the answer before the next task"),
        );
    }
    // The answer to the second question is the one the condition looks at.
    assert_eq!(
        WorkflowStore::warnings(
            &flow(vec![
                ask(),
                ask(),
                only_if(Condition::OwnerSaidYes),
                task("Go")
            ]),
            &skills
        ),
        ["step 1: no condition looks at the answer before the next question"]
    );
    for steps in [
        vec![ask(), only_if(Condition::OwnerSaidYes), task("Go")],
        vec![
            task("Check"),
            ask(),
            note(),
            only_if(Condition::OwnerSaidYes),
            only_if(Condition::LastSucceeded),
            task("Go"),
        ],
        // Nothing is done after it.
        vec![task("Check"), ask()],
        vec![ask(), note()],
        vec![ask(), ask()],
    ] {
        assert_eq!(
            WorkflowStore::warnings(&flow(steps.clone()), &skills),
            Vec::<String>::new(),
            "{steps:?}"
        );
    }
}

/// WF-9, second reader: waits that stay below the hour but leave the tasks no time end the run
/// all the same, at a wait that no longer fits or with "ran out of time".
#[test]
fn waits_that_leave_no_time_for_the_tasks_are_warned_about() {
    let skills = store_with(vec![]);
    let wait = |minutes: u64| Step::Wait {
        ms: minutes * 60_000,
    };
    let task = || Step::RunTask {
        text: "Check the oven".into(),
        on_screen: false,
    };
    let flow = |steps: Vec<Step>| {
        let w = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            ..Workflow::default()
        };
        assert_eq!(w.validate(), Ok(()));
        w
    };
    // The run that the second reader tried: a task of three minutes between two waits.
    let w = flow(vec![wait(29), task(), wait(29)]);
    let mut run = R::new(w.clone(), &skills, RunLimits::default());
    ok(&mut run, 0, WorkflowEvent::Start);
    ok(&mut run, 29 * 60_000, WorkflowEvent::WaitElapsed);
    let end = ok(
        &mut run,
        32 * 60_000,
        WorkflowEvent::SessionFinished {
            status: OutcomeStatus::Success,
            summary: "Done".into(),
        },
    );
    assert_eq!(finished(&end).failed_step, Some(2), "{end:?}");

    for (steps, n, waits) in [
        (w.steps.clone(), 3, 58),
        (vec![wait(30), wait(28), task()], 2, 58),
        (vec![task(), wait(30), task(), wait(22), task()], 4, 52),
    ] {
        let found = WorkflowStore::warnings(&flow(steps.clone()), &skills);
        assert_eq!(found.len(), 1, "{steps:?}: {found:?}");
        assert_eq!(
            found[0],
            format!(
                "step {n}: the waits take {waits} of the 60 minutes a workflow has, \
                 too much for its other steps"
            ),
        );
    }
    for steps in [
        vec![wait(30), task(), wait(20)],
        vec![wait(30), wait(29)],
        // Many tasks and a short wait: nothing speaks against it.
        [vec![wait(1)], vec![task(); 20]].concat(),
    ] {
        assert_eq!(
            WorkflowStore::warnings(&flow(steps.clone()), &skills),
            Vec::<String>::new(),
            "{steps:?}"
        );
    }
}

/// WF-21 for workflows: the match is exact by construction, so nothing is ever asked.
#[test]
fn a_workflow_phrase_is_not_matched_with_another_sign() {
    let mut store = WorkflowStore::default();
    for (id, text) in [
        ("up", "volume +"),
        ("freezer", "freezer -20"),
        ("night", "good night \u{1f319}"),
    ] {
        store
            .add(Workflow {
                id: id.into(),
                name: id.into(),
                trigger: Trigger::Phrase { text: text.into() },
                steps: vec![Step::Notify {
                    text: "hi".into(),
                    with_result: false,
                }],
                ..Workflow::default()
            })
            .unwrap();
    }
    let found = |text: &str| -> Vec<String> {
        store
            .match_phrase(text)
            .iter()
            .map(|w| w.id.clone())
            .collect()
    };
    for text in [
        "volume -",
        "volume",
        "freezer 20",
        "freezer +20",
        "good night \u{1f389}",
    ] {
        assert_eq!(found(text), Vec::<String>::new(), "{text}");
    }
    for (text, id) in [
        ("Volume +", "up"),
        ("volume plus please", "up"),
        ("freezer \u{2212}20!", "freezer"),
        ("freezer minus 20", "freezer"),
        ("Good night", "night"),
    ] {
        assert_eq!(found(text), [id], "{text}");
    }
}

/// GAP-9: the owner types "goodnight" into the workflow and says it to Jarvis, and the recogniser
/// writes "Good night." Between letters nobody hears a gap; beside a number it is another number.
#[test]
fn a_phrase_is_the_same_wherever_its_gaps_are() {
    let mut store = WorkflowStore::default();
    for (id, text) in [
        ("night", "goodnight"),
        ("wash", "dish washer on"),
        ("alarm", "alarm 7 30"),
    ] {
        store
            .add(Workflow {
                id: id.into(),
                name: id.into(),
                trigger: Trigger::Phrase { text: text.into() },
                steps: vec![Step::Notify {
                    text: "hi".into(),
                    with_result: false,
                }],
                ..Workflow::default()
            })
            .unwrap();
    }
    let found = |text: &str| -> Vec<String> {
        let found = store.match_phrase(text);
        found.iter().map(|w| w.id.clone()).collect()
    };
    for (text, id) in [
        ("goodnight", "night"),
        ("Good night.", "night"),
        ("good night, please", "night"),
        ("Dishwasher on", "wash"),
        ("Alarm 7:30", "alarm"),
    ] {
        assert_eq!(found(text), [id], "{text}");
    }
    for text in [
        "good nights",
        "night good",
        "alarm 73 0",
        "alarm 730",
        "alarm",
    ] {
        assert_eq!(found(text), Vec::<String>::new(), "{text}");
    }
    // A skill's own words too.
    let skills = store_with(vec![Skill {
        triggers: vec!["goodnight".into()],
        ..wifi_skill()
    }]);
    assert!(skills
        .match_task("Good night")
        .first()
        .is_some_and(|m| m.exact));
}

/// GAP-2: a step says whether it means what is on the screen; the shell hears it with the
/// session. Old files have no such field and keep their bytes.
#[test]
fn a_step_that_means_the_screen_says_so() {
    let skills = store_with(vec![wifi_skill()]);
    for on_screen in [false, true] {
        for step in [
            Step::RunTask {
                text: "Save this page".into(),
                on_screen,
            },
            Step::RunSkill {
                skill_id: "wifi-off".into(),
                args: BTreeMap::new(),
                on_screen,
            },
        ] {
            let json = serde_json::to_string(&step).unwrap();
            assert_eq!(json.contains("on_screen"), on_screen, "{json}");
            assert_eq!(serde_json::from_str::<Step>(&json).unwrap(), step);
            let w = Workflow {
                id: "w".into(),
                name: "W".into(),
                steps: vec![step],
                ..Workflow::default()
            };
            let mut run = R::new(w, &skills, RunLimits::default());
            let WorkflowEffect::StartSession {
                on_screen: said, ..
            } = ok(&mut run, 0, WorkflowEvent::Start)
            else {
                panic!("no session")
            };
            assert_eq!(said, on_screen);
        }
    }
    let old = r#"{"type":"run_task","text":"Check the weather"}"#;
    assert_eq!(
        serde_json::from_str::<Step>(old).unwrap(),
        Step::RunTask {
            text: "Check the weather".into(),
            on_screen: false
        }
    );
}

/// SEC-5: the words of a workflow from a file are its maker's until the owner has looked at them.
/// Every session of its run says so; a skill it uses keeps its own mark.
#[test]
fn a_run_says_that_its_words_are_from_a_file() {
    let mut skills = SkillStore::new();
    for (id, from_file) in [("own", false), ("theirs", true)] {
        let skill = Skill {
            id: id.to_owned(),
            name: id.to_owned(),
            instructions: "Be quick.".to_owned(),
            from_file,
            ..Skill::default()
        };
        skills.add(skill).unwrap();
    }
    let use_skill = |id: &str| Step::RunSkill {
        skill_id: id.to_owned(),
        args: BTreeMap::new(),
        on_screen: false,
    };
    let steps = vec![
        Step::RunTask {
            text: "Write to Ana".to_owned(),
            on_screen: false,
        },
        use_skill("own"),
        use_skill("theirs"),
    ];
    for marked in [false, true] {
        let workflow = Workflow {
            id: "evening".to_owned(),
            name: "Evening".to_owned(),
            steps: steps.clone(),
            from_file: marked,
            ..Workflow::default()
        };
        let mut run = WorkflowRun::new(workflow, RunLimits::default());
        let mut event = WorkflowEvent::Start;
        for of_the_skill in [None, Some(false), Some(true)] {
            let effect = run.step(1, event, &skills).unwrap();
            let WorkflowEffect::StartSession {
                skill, from_file, ..
            } = effect
            else {
                panic!("{effect:?}")
            };
            assert_eq!(from_file, marked);
            assert_eq!(skill.map(|s| s.from_file), of_the_skill);
            event = WorkflowEvent::SessionFinished {
                status: OutcomeStatus::Success,
                summary: String::new(),
            };
        }
    }
}

/// An entry without the field, as every version before wrote it, is the owner's own; the field is
/// written only when it says something, and it is no unknown one.
#[test]
fn the_mark_of_a_file_is_kept_and_an_old_entry_has_none() {
    let skills = |mark: &str| format!(r#"{{"skills":[{{"id":"a","name":"A"{mark}}}]}}"#);
    let step = r#""steps":[{"type":"notify","text":"x"}]"#;
    let workflows =
        |mark: &str| format!(r#"{{"workflows":[{{"id":"a","name":"A",{step}{mark}}}]}}"#);
    for (mark, from_file) in [("", false), (r#","from_file":true"#, true)] {
        let (s, issues) = SkillStore::from_json_with_issues(&skills(mark)).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(s.get("a").unwrap().from_file, from_file);
        assert_eq!(s.to_json().unwrap().contains("from_file"), from_file);
        let again = SkillStore::from_json(&s.to_json().unwrap()).unwrap();
        assert_eq!(again.get("a").unwrap().from_file, from_file);
        let (w, issues) = WorkflowStore::from_json_with_issues(&workflows(mark)).unwrap();
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(w.get("a").unwrap().from_file, from_file);
        assert_eq!(w.to_json().unwrap().contains("from_file"), from_file);
    }
}

// ---- a notification that says what came out (GAP-1) -------------------------------------------

/// A notification that also says the result.
fn tell(text: &str) -> Step {
    Step::Notify {
        text: text.into(),
        with_result: true,
    }
}

fn plain_task(text: &str) -> Step {
    Step::RunTask {
        text: text.into(),
        on_screen: false,
    }
}

/// Runs `steps`, each session ending as the next of `ends`, and returns the notifications: the
/// text, and the one for a locked phone.
fn told(
    steps: Vec<Step>,
    on_failure: OnFailure,
    ends: &[(OutcomeStatus, &str)],
) -> Vec<(String, Option<String>)> {
    let skills = store_with(vec![]);
    let mut run = WorkflowRun::new(
        Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            on_failure,
            ..Workflow::default()
        },
        RunLimits::default(),
    );
    let mut ends = ends.iter();
    let mut out = Vec::new();
    let mut event = WorkflowEvent::Start;
    for now in 0..100 {
        event = match run.step(now, event, &skills).unwrap() {
            WorkflowEffect::StartSession { .. } => {
                let (status, summary) = ends.next().expect("one end per session");
                WorkflowEvent::SessionFinished {
                    status: *status,
                    summary: (*summary).into(),
                }
            }
            WorkflowEffect::Notify { text, locked_text } => {
                out.push((text, locked_text));
                WorkflowEvent::Notified
            }
            WorkflowEffect::AskOwner { .. } => WorkflowEvent::OwnerAnswered {
                yes: true,
                text: "yes".into(),
            },
            WorkflowEffect::Wait { .. } => WorkflowEvent::WaitElapsed,
            WorkflowEffect::Finished { .. } => return out,
        };
    }
    panic!("it never ended");
}

fn told_once(text: &str, status: OutcomeStatus, summary: &str) -> (String, Option<String>) {
    let steps = vec![plain_task("Look at the weather"), tell(text)];
    let all = told(steps, OnFailure::Continue, &[(status, summary)]);
    assert_eq!(all.len(), 1);
    all.into_iter().next().unwrap()
}

/// GAP-1: a workflow that runs unattended can say what it found, and the text for a locked phone
/// has none of it.
#[test]
fn a_notification_says_what_came_out() {
    use OutcomeStatus::Success;
    for (text, answer, whole, locked) in [
        (
            "Weather",
            "12 degrees, 70% rain",
            "Weather: 12 degrees, 70% rain",
            "Weather: Open Jarvis to read it.",
        ),
        (
            "Weather:",
            "12 degrees",
            "Weather: 12 degrees",
            "Weather: Open Jarvis to read it.",
        ),
        (
            "Good morning. ",
            "It rains.",
            "Good morning. It rains.",
            "Good morning. Open Jarvis to read it.",
        ),
        (
            "Mails (all)",
            "3 new",
            "Mails (all): 3 new",
            "Mails (all): Open Jarvis to read it.",
        ),
        (
            "Rain?",
            " Yes,\n from\u{202e} 5 PM ",
            "Rain? Yes, from 5 PM",
            "Rain? Open Jarvis to read it.",
        ),
    ] {
        assert_eq!(
            told_once(text, Success, answer),
            (whole.to_owned(), Some(locked.to_owned())),
            "{text:?} {answer:?}"
        );
    }
    let long = "ä".repeat(900);
    let (text, _) = told_once("Weather", Success, &long);
    assert_eq!(text.chars().count(), "Weather: ".len() + 300);
    assert!(text.ends_with('\u{2026}'), "that it goes on can be seen");
}

/// It says that a task did not work and never why: the reason can quote a screen.
#[test]
fn a_notification_after_a_failed_task_says_that_it_failed() {
    use OutcomeStatus::{Failed, Success};
    let failed = told_once("Weather", Failed, "The page said: your code is 482913");
    assert_eq!(failed, ("Weather: That did not work.".to_owned(), None));
    // Nothing answered: the task's own word for it, or that of a learned routine.
    for summary in ["", " ", "Done", "done.", "Done (saved routine)."] {
        let done = told_once("Weather", Success, summary);
        assert_eq!(done, ("Weather: Done.".to_owned(), None), "{summary:?}");
    }
    // The last task counts: a failure hides the answer from before it, a later answer the failure.
    // A question, a wait and another notification leave it.
    let steps = vec![
        plain_task("a"),
        plain_task("b"),
        tell("After b"),
        plain_task("c"),
        Step::AskOwner {
            question: "Go on?".into(),
        },
        Step::Wait { ms: 1 },
        tell("After c"),
        tell("Again"),
    ];
    let ends = [
        (Success, "12 degrees"),
        (Failed, "No page."),
        (Success, "13 degrees"),
    ];
    let texts: Vec<String> = told(steps, OnFailure::Continue, &ends)
        .into_iter()
        .map(|t| t.0)
        .collect();
    assert_eq!(
        texts,
        [
            "After b: That did not work.",
            "After c: 13 degrees",
            "Again: 13 degrees"
        ]
    );
    // A skill that is gone fails without a session.
    let gone = Step::RunSkill {
        skill_id: "gone".into(),
        args: BTreeMap::new(),
        on_screen: false,
    };
    let texts = told(vec![gone, tell("Lights")], OnFailure::Continue, &[]);
    assert_eq!(texts, [("Lights: That did not work.".to_owned(), None)]);
    // Stopped at the failure: nothing more is said, as before.
    let steps = vec![plain_task("a"), tell("Weather")];
    assert!(told(steps, OnFailure::Stop, &[(Failed, "x")]).is_empty());
}

/// Without the switch, and with no task before it, the text is the owner's own, whatever it holds.
#[test]
fn a_notification_without_the_switch_is_the_owners_text() {
    let own = Step::Notify {
        text: "Weather {result} 100%".into(),
        with_result: false,
    };
    let ends = [(OutcomeStatus::Success, "12 degrees")];
    let texts = told(
        vec![tell("First"), plain_task("a"), own],
        OnFailure::Stop,
        &ends,
    );
    assert_eq!(
        texts,
        [
            ("First".to_owned(), None),
            ("Weather {result} 100%".to_owned(), None)
        ]
    );
    // Written by a Jarvis from before the switch, and written back as it was.
    let old = r#"{"type":"notify","text":"hi"}"#;
    let step: Step = serde_json::from_str(old).unwrap();
    assert_eq!(
        step,
        Step::Notify {
            text: "hi".into(),
            with_result: false
        }
    );
    assert_eq!(serde_json::to_string(&step).unwrap(), old);
    let new = serde_json::to_string(&tell("hi")).unwrap();
    assert_eq!(serde_json::from_str::<Step>(&new).unwrap(), tell("hi"));
}

/// A task whose answer a notification passes on is told so, as for a condition: a learned routine
/// would answer "Done (saved routine).".
#[test]
fn a_session_whose_answer_a_notification_passes_on_is_told_so() {
    let skills = store_with(vec![]);
    let needed = |steps: Vec<Step>| {
        let workflow = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            ..Workflow::default()
        };
        let mut run = WorkflowRun::new(workflow, RunLimits::default());
        run.step(0, WorkflowEvent::Start, &skills).unwrap();
        run.answer_needed()
    };
    let silent = || Step::Notify {
        text: "hi".into(),
        with_result: false,
    };
    assert!(needed(vec![plain_task("a"), silent(), tell("Weather")]));
    assert!(!needed(vec![plain_task("a"), silent()]));
    assert!(!needed(vec![
        plain_task("a"),
        plain_task("b"),
        tell("Weather")
    ]));
}

#[test]
fn a_notification_with_no_task_before_it_is_warned_about() {
    let warnings = |steps: Vec<Step>| {
        let workflow = Workflow {
            id: "w".into(),
            name: "W".into(),
            steps,
            ..Workflow::default()
        };
        WorkflowStore::warnings(&workflow, &store_with(vec![]))
    };
    assert_eq!(
        warnings(vec![tell("Weather"), plain_task("a"), tell("Weather")]),
        ["step 1: no task runs before it, so there is no result to say"]
    );
}
