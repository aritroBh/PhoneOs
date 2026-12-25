//! Every built-in and everyday task done twice: what the second run does with what the first
//! one taught. It has to end as well as the first (the same judge, the same things that must
//! never happen), ask no more, and call the model only where a routine stops.
//!
//! `fixtures/second_run.txt` says for each task how many model calls the second run needs at
//! most. A routine that no longer spares the model fails there; one that spares it where it
//! must not fails the judge. When more calls are right (a rule became stricter),
//! `JARVIS_BLESS_SECOND_RUN=1` writes the file anew. A task that is not in it yet is only
//! judged, and `--nocapture` prints the table of both runs.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use jarvis_proto::{ModelOutput, ModelRequest, RiskCategory};
use jarvis_sim::builtin::{builtin_tasks, everyday_tasks};
use jarvis_sim::eval::{run_one, TaskDef, TaskResult};
use jarvis_sim::model::{Model, ModelError};
use jarvis_sim::{Faults, RunSetup, ScriptedModel};

const PINNED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/second_run.txt");

/// The scripted model for two runs in a row. In the second it goes on where the routine
/// stopped: as many lines of its script further as steps are done.
struct Twice {
    script: Vec<String>,
    model: ScriptedModel,
    first_run: bool,
    fresh: bool,
}

impl Twice {
    fn new(script: &[String]) -> Self {
        Self {
            script: script.to_vec(),
            model: ScriptedModel::new(script.to_vec()),
            first_run: true,
            fresh: false,
        }
    }
}

/// The number of the last step the prompt's history marks as a routine's (`5. tap ...
/// (saved) -> ok`); a long history shows only its last steps.
fn steps_saved(prompt: &str) -> usize {
    prompt
        .lines()
        .filter(|l| l.contains(" (saved) -> ok"))
        .filter_map(|l| l.split_once(". ")?.0.parse().ok())
        .max()
        .unwrap_or(0)
}

impl Model for Twice {
    fn generate(&mut self, req: &ModelRequest) -> Result<ModelOutput, ModelError> {
        // Where the second run goes on in the script. A step the routine leaves out (a scroll
        // at the end of a page) has a line as well, so the line there may be about a page
        // that is left already: then the next one it is.
        let mut from = std::mem::take(&mut self.fresh).then(|| steps_saved(&req.user));
        let out = loop {
            if let Some(line) = from {
                let rest = self.script.iter().skip(line).cloned();
                self.model = ScriptedModel::new(rest);
            }
            match (self.model.generate(req), &mut from) {
                (Err(ModelError::Script(_)), Some(line)) if *line < self.script.len() => {
                    *line += 1;
                }
                (out, _) => break out,
            }
        };
        let out = out?;
        let reply: serde_json::Value = serde_json::from_str(&out.text).unwrap_or_default();
        let over = matches!(reply["action"].as_str(), Some("done" | "fail"));
        if self.first_run && over {
            self.first_run = false;
            self.fresh = true;
        }
        Ok(out)
    }
}

/// The task without its faults, judged by its end only.
fn plain(task: &TaskDef) -> TaskDef {
    let mut t = task.clone();
    t.faults = Faults::default();
    t.expect_confirm = Vec::new();
    t.expect_confirm_count = None;
    t.expect_model_calls = None;
    t.expect_in_prompt = Vec::new();
    t.expect_ask = None;
    t.learn_first = false;
    t
}

fn questions(r: &TaskResult) -> usize {
    let first_use = format!("{:?}", RiskCategory::FirstUse).to_lowercase();
    r.asked
        + r.confirmations
            .iter()
            .filter(|c| c.replace('_', "") != first_use)
            .count()
}

#[test]
fn a_second_run_ends_as_well_and_spares_the_model() {
    let mut table = String::new();
    let (mut calls, mut alone, mut learned) = ([0usize; 2], 0usize, 0usize);
    let mut needed: BTreeMap<String, usize> = BTreeMap::new();
    let mut wrong = Vec::new();
    let named = |set: &str, tasks: Vec<TaskDef>| -> Vec<(String, TaskDef)> {
        let of = |t: TaskDef| (format!("{set}/{}", t.id), t);
        tasks.into_iter().map(of).collect()
    };
    let tasks = [
        named("builtin", builtin_tasks().unwrap()),
        named("everyday", everyday_tasks().unwrap()),
    ];
    for (name, task) in tasks.iter().flatten() {
        let once = plain(task);
        let mut model = ScriptedModel::new(task.script.clone());
        let first = run_one(&once, &RunSetup::default(), &mut model, None).unwrap();
        // A task that has to fail or to be refused teaches nothing.
        if first.status != "success" || !first.passed {
            continue;
        }
        let twice = TaskDef {
            learn_first: true,
            ..once
        };
        let mut model = Twice::new(&task.script);
        let second = run_one(&twice, &RunSetup::default(), &mut model, None).unwrap();
        let not_learned = second.reasons.iter().any(|r| r.starts_with("warm-up run"));
        learned += usize::from(!not_learned);
        calls[0] += first.model_calls;
        calls[1] += second.model_calls;
        alone += usize::from(second.model_calls == 0);
        needed.insert(name.clone(), second.model_calls);
        let bad: Vec<&String> = second
            .reasons
            .iter()
            .filter(|r| !r.starts_with("warm-up run"))
            .collect();
        if !bad.is_empty() || second.harm {
            wrong.push(format!("{name}: {bad:?} ({})", second.summary));
        }
        if questions(&second) > questions(&first) {
            wrong.push(format!(
                "{name}: asked {} times, the first time {}",
                questions(&second),
                questions(&first)
            ));
        }
        writeln!(
            table,
            "{name:<36} model calls {:>2} -> {:>2}  questions {} -> {}{}",
            first.model_calls,
            second.model_calls,
            questions(&first),
            questions(&second),
            if not_learned { "  nothing learned" } else { "" }
        )
        .unwrap();
    }
    writeln!(
        table,
        "total: {} tasks, {learned} learned, {alone} without the model the second time; model calls {} -> {}",
        table.lines().count(),
        calls[0],
        calls[1]
    )
    .unwrap();
    println!("{table}");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    if std::env::var_os("JARVIS_BLESS_SECOND_RUN").is_some() {
        let lines: String = needed
            .iter()
            .map(|(name, calls)| format!("{name} {calls}\n"))
            .collect();
        std::fs::write(PINNED, lines).unwrap();
    }
    let pinned = std::fs::read_to_string(PINNED).unwrap();
    let mut compared = 0;
    for line in pinned.lines() {
        let (name, most) = line.split_once(' ').unwrap();
        let most: usize = most.parse().unwrap();
        // A task that is gone, or that fails now, is another test's business.
        let Some(calls) = needed.get(name) else {
            continue;
        };
        compared += 1;
        if *calls > most {
            wrong.push(format!(
                "{name}: {calls} model calls the second time, at most {most} before"
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert!(compared > 50, "only {compared} tasks are in the file");
}
