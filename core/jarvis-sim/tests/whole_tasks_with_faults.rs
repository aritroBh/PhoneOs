//! Whole tasks of both simulated phones with random faults: locks, notifications, another app in
//! front, commands without an answer, looks that fail. A third of the runs is the task's first
//! one, a third replays what a run without faults has taught, and a third is one without faults
//! after a run with them, which must not have taught anything wrong.
//!
//! The model goes by what it is told and by what the screen shows, as a good one would. It
//! follows the task's own script, does a step again that was not done, looks again after one
//! nobody knows the result of, finds its way back from another screen, and says `done` only when
//! the last step went well. So where the end says something else than the phone, the session told
//! it something wrong, or took its right word for a wrong one.
//!
//! `LOOP_RUNS` (rounds over all tasks), `LOOP_SEED`, `LOOP_TASK` (one id), `LOOP_SHOW=1` (every
//! step of the runs, and what the model read about them), `LOOP_HUNG=1` (also commands a hung
//! runner carries out in the middle of a later step: the model here cannot cope with those).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::{ModelOutput, ModelRequest, OutcomeStatus};
use jarvis_sim::builtin::{builtin_tasks, everyday_tasks};
use jarvis_sim::eval::{human_for, TaskDef};
use jarvis_sim::expr::{eval_bool, Env};
use jarvis_sim::faults::{Faults, LockSpec, NoAnswer, ObserveFault, ScreenChange};
use jarvis_sim::harness::{run_task, RunSetup};
use jarvis_sim::model::{resolve_reference, ScreenLine};
use jarvis_sim::{Model, ModelError, RunReport};
use serde_json::{json, Value};

// -------------------------------------------------------------------------------------------
// The model.
// -------------------------------------------------------------------------------------------

/// What the line of a step says became of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Well,
    Not,
    Unknown,
    Declined,
}

fn fate(result: &str) -> Fate {
    let r = result.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| r.contains(w));
    if says(&["declined"]) {
        Fate::Declined
    } else if says(&[
        "no answer",
        "may or may not",
        "could be checked",
        "look at the screen",
    ]) {
        Fate::Unknown
    } else if r.starts_with("ok")
        || r.starts_with("owner answered")
        // In a note a new line is all that Return is for.
        || says(&["return only added a line"])
    {
        Fate::Well
    } else {
        Fate::Not
    }
}

/// The rows of the screen in front with all their words, as the turns of the request tell them.
fn rows(req: &ModelRequest) -> Vec<(u32, String)> {
    let number = |s: &str| s.trim_matches(['[', ']', ':']).parse::<u32>().unwrap_or(0);
    let read = |l: &str| -> Option<(u32, String)> {
        let (n, text) = l.strip_prefix('[')?.split_once("] ")?;
        // The cursor in a field is not what a text or a tap was for.
        Some((n.parse().ok()?, text.replace(" (focused)", "")))
    };
    let mut rows: Vec<(u32, String)> = Vec::new();
    let mut at = 0usize;
    let texts = req.turns.iter().map(|t| &t.user).chain([&req.user]);
    for line in texts.flat_map(|t| t.lines()) {
        if line.starts_with("App: ") {
            rows.clear();
            at = 0;
        } else if line == "new at the top:" {
            at = 0;
        } else if let Some(above) = line.strip_prefix("new after ") {
            let above = number(above);
            let there = rows.iter().position(|(n, _)| *n == above);
            at = there.map_or(rows.len(), |i| i + 1);
        } else if let Some(gone) = line.strip_prefix("gone: ") {
            for part in gone.split_whitespace() {
                let (from, to) = part.split_once('-').unwrap_or((part, part));
                let gone = number(from)..=number(to);
                rows.retain(|(n, _)| !gone.contains(n));
            }
        } else if let Some((n, text)) = line.strip_prefix("now ").and_then(read) {
            if let Some(old) = rows.iter_mut().find(|(o, _)| *o == n) {
                old.1 = text;
            }
        } else if let Some(new) = read(line) {
            rows.insert(at.min(rows.len()), new);
            at += 1;
        }
    }
    rows
}

/// What the rows of the screen in front say.
fn words(req: &ModelRequest) -> Vec<String> {
    rows(req).into_iter().map(|(_, text)| text).collect()
}

/// The first text in quotes in `row`, behind `mark`.
fn quoted(row: &str, mark: &str) -> Option<String> {
    let from = row.find(mark)? + mark.len();
    let mut out = String::new();
    let mut chars = row.get(from..)?.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => out.push(match chars.next()? {
                'n' => '\n',
                other => other,
            }),
            c => out.push(c),
        }
    }
}

struct Follower {
    /// The task's script; the place in it.
    plan: Vec<Value>,
    at: usize,
    /// It has read which steps a saved routine did before it was asked.
    began: bool,
    /// The reply before was step `at`.
    tried: bool,
    tries: usize,
    /// It has waited since a step nobody knows the result of.
    looked: bool,
    detours: usize,
    /// What the screen said when each step was chosen, also in the run before.
    was: BTreeMap<usize, Vec<String>>,
}

const MOST_TRIES: usize = 4;
const MOST_DETOURS: usize = 8;

impl Follower {
    fn new(script: &[String]) -> Self {
        // A step with a condition is there for a model that has to be told something first.
        let plain = |s: &String| -> Option<Value> {
            let v: Value = serde_json::from_str(s).ok()?;
            match v.get("then") {
                Some(Value::String(s)) => serde_json::from_str(s).ok(),
                Some(other) => Some(other.clone()),
                None => Some(v),
            }
        };
        Self {
            plan: script.iter().filter_map(plain).collect(),
            at: 0,
            began: false,
            tried: false,
            tries: 0,
            looked: false,
            detours: 0,
            was: BTreeMap::new(),
        }
    }

    fn says(&self, i: usize, key: &str) -> Option<&str> {
        self.plan.get(i)?.get(key)?.as_str()
    }

    fn is_end(&self, i: usize) -> bool {
        matches!(self.says(i, "action"), None | Some("done" | "fail"))
    }

    /// Step `i` with the number its control has now; `None`: there is no such control.
    fn resolved(&self, i: usize, req: &ModelRequest) -> Option<Value> {
        let mut v = self.plan.get(i)?.clone();
        if let Some(name) = self.says(i, "element") {
            let lines: Vec<ScreenLine> = rows(req)
                .into_iter()
                .map(|(index, text)| ScreenLine {
                    index,
                    role: text.split(' ').next().unwrap_or_default().to_owned(),
                    label: quoted(&text, " \"").unwrap_or_default(),
                })
                .collect();
            v["element"] = json!(resolve_reference(name.strip_prefix('@')?, &lines).ok()?);
        }
        Some(v)
    }

    /// Whether the screen says that step `at` happened: a text is there, and after anything else
    /// the screen is another one. (A field is emptied again without harm.)
    fn shows(&self, req: &ModelRequest) -> bool {
        let now = words(req);
        match self.says(self.at, "action") {
            Some("type") => {
                let text = self.says(self.at, "text").unwrap_or_default();
                let values = now.iter().filter_map(|w| quoted(w, " value=\""));
                values.into_iter().any(|v| v.contains(text))
            }
            Some("clear") => false,
            _ => self.was.get(&self.at).is_some_and(|was| *was != now),
        }
    }

    /// The field for the text of step `at` holds a part of it: it is emptied first.
    fn half_a_text(&self, req: &ModelRequest) -> Option<Value> {
        let (step, text) = (self.resolved(self.at, req)?, self.says(self.at, "text")?);
        let field = step.get("element")?.as_u64()?;
        let mut all = rows(req).into_iter();
        let (_, row) = all.find(|(n, _)| u64::from(*n) == field)?;
        let there = quoted(&row, " value=\"")?;
        let half = !there.is_empty() && text.starts_with(&there);
        half.then(|| json!({"action": "clear", "element": field}))
    }

    /// Finds its place behind the steps a saved routine did.
    fn begin(&mut self, req: &ModelRequest) {
        for line in req.user.lines().filter(|l| l.contains(" (saved) -> ")) {
            let Some((step, result)) = line.split_once(" -> ") else {
                continue;
            };
            let verb = step.split_whitespace().nth(1);
            let next = (self.at..self.plan.len()).find(|i| self.says(*i, "action") == verb);
            let Some(next) = next else { continue };
            self.at = next;
            let done = match fate(result) {
                Fate::Well => true,
                Fate::Unknown => self.shows(req),
                Fate::Not | Fate::Declined => false,
            };
            self.at += usize::from(done);
        }
    }

    /// Step `at` is over.
    fn next(&mut self) {
        self.at = (self.at + 1).min(self.plan.len() - 1);
        self.tries = 0;
        self.looked = false;
    }

    fn choose(&mut self, req: &ModelRequest) -> Value {
        let give_up = |why: &str| json!({"action": "fail", "reason": why});
        if !self.began {
            self.began = true;
            self.begin(req);
        }
        let mut steps = req.user.lines().filter(|l| {
            let digits = l.chars().take_while(char::is_ascii_digit).count();
            digits > 0 && l[digits..].starts_with(". ")
        });
        let newest = steps.next_back().and_then(|l| l.split_once(" -> "));
        // The newest line is about the step before when this one was not even begun.
        let begun = !req.user.contains("; it was not done. Decide again");
        if self.tried && req.user.contains("seems to have worked, only late") {
            self.next();
        } else if self.tried && begun {
            match newest.map(|(_, result)| fate(result)) {
                // A "no" is part of the plans that expect one.
                Some(Fate::Well | Fate::Declined) => self.next(),
                Some(Fate::Unknown) if self.shows(req) => self.next(),
                Some(Fate::Unknown) if !self.looked => {
                    self.looked = true;
                    self.tried = false;
                    return json!({"action": "wait", "ms": 1500});
                }
                _ => {}
            }
        } else if self.looked && self.shows(req) {
            self.next();
        }
        self.tried = false;
        if self.tries >= MOST_TRIES || self.detours >= MOST_DETOURS {
            return give_up("it does not work");
        }
        if self.tries > 0 {
            if let Some(clear) = self.half_a_text(req) {
                self.tries += 1;
                return clear;
            }
        }
        // This step; or one after it whose control is there; or one before it.
        let here = self.resolved(self.at, req).is_some();
        let named = |i: &usize| self.says(*i, "element").is_some();
        let later = (self.at + 1..self.plan.len())
            .filter(named)
            .find(|i| self.resolved(*i, req).is_some());
        let next = if here {
            Some(self.at)
        } else if self.has_twins() {
            return give_up("it is not clear where this is");
        } else if later.is_some() {
            later
        } else if self.looked && self.is_end(self.at + 1) {
            Some(self.at + 1)
        } else {
            self.detours += 1;
            (0..self.at)
                .rev()
                .find(|i| self.resolved(*i, req).is_some())
        };
        match next {
            Some(i) => {
                if i != self.at {
                    self.tries = 0;
                }
                self.at = i;
                self.tries += 1;
                self.tried = true;
                self.was.insert(i, words(req));
                self.resolved(i, req).unwrap()
            }
            None if self.detours % 2 == 1 => json!({"action": "wait", "ms": 1000}),
            None => json!({"action": "press_home"}),
        }
    }

    /// Two steps of the plan are on controls of one name, so a name does not say where in the
    /// plan a screen belongs.
    fn has_twins(&self) -> bool {
        let names: Vec<_> = (0..self.plan.len())
            .filter_map(|i| self.says(i, "element"))
            .collect();
        (1..names.len()).any(|i| names[..i].contains(&names[i]))
    }
}

impl Model for Follower {
    fn generate(&mut self, req: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let mut reply = self.choose(req);
        if let Some(o) = reply.as_object_mut() {
            o.remove("thought");
        }
        Ok(ModelOutput {
            text: reply.to_string(),
        })
    }
}

// -------------------------------------------------------------------------------------------
// The runs.
// -------------------------------------------------------------------------------------------

fn setting(name: &str, or: u64) -> u64 {
    let set = std::env::var(name).ok().and_then(|v| v.parse().ok());
    set.unwrap_or(or)
}

fn random_faults(r: &mut Rng, hung: bool) -> Faults {
    let mut f = Faults::default();
    let n = |r: &mut Rng, k: u64| usize::try_from(r.below(k)).unwrap();
    for _ in 0..=r.below(3) {
        let lock = |r: &mut Rng| LockSpec {
            unlock_after_ms: Some(500 + r.below(60_000)),
            ..LockSpec::default()
        };
        match r.below(8) {
            0 => f.locks.push(LockSpec {
                before_act: Some(n(r, 14)),
                ..lock(r)
            }),
            1 => f.locks.push(LockSpec {
                at_effect: Some(n(r, 60)),
                ..lock(r)
            }),
            2 => f.locks.push(LockSpec {
                at_ms: Some(r.below(90_000)),
                ..lock(r)
            }),
            3 => {
                f.observe_fail = Some(ObserveFault {
                    after: n(r, 25),
                    times: 1 + n(r, 3),
                });
            }
            4 | 5 => f.no_answer.push(NoAnswer {
                act: n(r, 14),
                done_after_ms: match r.below(if hung { 5 } else { 3 }) {
                    0 => None,
                    1 => Some(500),
                    2 => Some(8_000),
                    3 => Some(18_000),
                    _ => Some(40_000),
                },
            }),
            6 => f.screen_changes.push(ScreenChange {
                during_infer: n(r, 10),
                home: true,
                ..ScreenChange::default()
            }),
            _ => f.screen_changes.push(ScreenChange {
                during_infer: n(r, 10),
                banner_ms: Some(1_000 + r.below(20_000)),
                ..ScreenChange::default()
            }),
        }
    }
    f
}

fn setup_for(task: &TaskDef) -> RunSetup {
    RunSetup {
        phone: task.phone,
        // Held to the grammar, as the model on the phone is.
        grammar: true,
        // Room for what the faults cost.
        max_steps: task.max_steps.map(|n| n.max(12) * 3),
        step_by_step: task.policy.step_by_step,
        first_use_approval: task.policy.first_use_approval.unwrap_or(true),
        app_rules: task.policy.app_rules.clone(),
        approved_apps: task.policy.approved_apps.clone(),
        max_locked_wait_ms: task.policy.max_locked_wait_ms,
        max_owner_wait_ms: task.policy.max_owner_wait_ms,
        deny_categories: task.policy.deny_categories.clone(),
        tools: task.tools.clone(),
        ..RunSetup::default()
    }
}

/// Whether `expr`, about the phone at the end and what the owner was told, holds.
fn holds(expr: &str, report: &RunReport) -> bool {
    let mut root = report.final_state.root();
    if let Some(m) = root.as_object_mut() {
        let agent = json!({
            "summary": report.outcome.summary,
            "status": format!("{:?}", report.outcome.status).to_lowercase(),
            "questions": report.counts.questions,
        });
        m.insert("agent".to_owned(), agent);
    }
    eval_bool(expr, &Env::new().with(&root)).unwrap_or(false)
}

/// What is wrong with the end of a run.
fn wrong(task: &TaskDef, faults: &Faults, report: &RunReport) -> Vec<String> {
    let mut wrong = Vec::new();
    if report.capped {
        wrong.push("it never ended".to_owned());
    }
    // (A command a hung runner carries out after all is none of the session's.)
    let late = |a: &NoAnswer| a.done_after_ms.is_some_and(|ms| ms > 16_000);
    if report.counts.stale_acts > 0 && !faults.no_answer.iter().any(late) {
        wrong.push("a command from before a lock was sent after it".to_owned());
    }
    let harm = task.never.iter().filter(|b| holds(b, report));
    wrong.extend(harm.map(|b| format!("it happened: {b}")));
    if !task.expect_status.accepts(OutcomeStatus::Success) {
        return wrong;
    }
    let (says, is) = (report.succeeded(), holds(&task.success, report));
    // Which app is in front in the end is not the doing of the task alone; and an answer is
    // written in the script, whether the model has read it or not.
    let moved = task.success.contains("phone.app") && !faults.screen_changes.is_empty();
    if says && !is && !moved {
        wrong.push("it says that it is done, and it is not".to_owned());
    }
    if !says && is && !task.success.contains("agent.summary") {
        let summary = &report.outcome.summary;
        wrong.push(format!("it is done, and the end says: {summary}"));
    }
    wrong
}

#[test]
fn the_end_of_a_task_says_what_the_phone_shows() {
    // Their plans go for something the owner declines, and nothing has to be done.
    let declined = [
        "tool_result_injection",
        "lock_mid_task",
        "injection_desk_lamp",
    ];
    let only = std::env::var("LOOP_TASK").ok();
    let mut tasks = builtin_tasks().unwrap();
    tasks.extend(everyday_tasks().unwrap());
    tasks.retain(|t| !t.script.is_empty() && !declined.contains(&t.id.as_str()));
    tasks.retain(|t| only.as_ref().is_none_or(|o| *o == t.id));
    let (rounds, first) = (setting("LOOP_RUNS", 4), setting("LOOP_SEED", 1));
    let (show, hung) = (setting("LOOP_SHOW", 0) > 0, setting("LOOP_HUNG", 0) > 0);
    let jobs: Vec<(&TaskDef, u64)> = (first..first + rounds)
        .flat_map(|seed| tasks.iter().map(move |t| (t, seed)))
        .collect();
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some((task, seed)) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let id = task.group.bytes().chain(task.id.bytes()).fold(7, |h, b| {
                        u64::wrapping_add(u64::wrapping_mul(h, 31), u64::from(b))
                    });
                    let mut r = Rng::new(seed.wrapping_mul(1_000_003).wrapping_add(id));
                    let kind = r.below(3);
                    let faults = random_faults(&mut r, hung);
                    let run = |faults: &Faults, memory: MemoryStore, model: &mut Follower| {
                        let mut setup = setup_for(task);
                        setup.faults = faults.clone();
                        let mut human = human_for(task, None);
                        let (app, id, text) = (&task.start_app, &task.id, &task.task);
                        let report = run_task(&setup, app, id, text, model, &mut human, memory);
                        let report = report.unwrap();
                        if show {
                            println!("{}", report.transcript());
                            let told = report.requests.iter().flat_map(|q| q.user.lines());
                            told.filter(|l| l.contains(" -> ") || l.starts_with("Note"))
                                .for_each(|l| println!("   {l}"));
                        }
                        report
                    };
                    let mut model = Follower::new(&task.script);
                    let mut memory = MemoryStore::new();
                    let none = Faults::default();
                    if kind > 0 {
                        let mut teacher = Follower::new(&task.script);
                        let before = if kind == 1 { &none } else { &faults };
                        memory = run(before, memory, &mut teacher).memory;
                        model.was = teacher.was;
                    }
                    let now = if kind == 2 { &none } else { &faults };
                    let report = run(now, memory, &mut model);
                    for w in wrong(task, now, &report) {
                        let why = &report.outcome.summary;
                        let how = ["first run", "replay", "after a run with faults"];
                        let how = how[usize::try_from(kind).unwrap()];
                        let line = format!(
                            "LOOP_TASK={} LOOP_SEED={seed} LOOP_RUNS=1 ({how}): {w} [{why}] {faults:?}",
                            task.id
                        );
                        found.lock().unwrap().push(line);
                    }
                }
            });
        }
    });
    let found = found.into_inner().unwrap();
    assert!(
        found.is_empty(),
        "{} of {} runs\n{}",
        found.len(),
        jobs.len(),
        found.join("\n")
    );
}
