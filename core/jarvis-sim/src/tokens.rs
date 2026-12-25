//! `jarvis-sim tokens`: where the prompt tokens of a step go.
//!
//! A model runtime keeps the evaluated start of the prompt: a step costs the tokens after the
//! part it shares with the step before. The command plays the scripted tasks, the real screens
//! captured on the iOS simulator and long generated pages through the real `Session`, cuts
//! every prompt into its parts (`jarvis_agent::split_user`) and counts what is new.
//!
//! Tokens are estimated as the core does (`jarvis_observe::estimate_tokens`) unless
//! `--tokenizer URL` names a llama.cpp server, whose `/tokenize` counts them for the model it
//! runs.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use jarvis_agent::{split_user, PromptPart, Session};
use jarvis_memory::MemoryStore;
use jarvis_proto::{
    Effect, Event, ModelOutput, ModelRequest, Observation, RunnerResult, Screen, SessionConfig,
    TaskSpec, TimedEvent,
};
use serde_json::json;

use crate::bench::fixtures::parse_capture;
use crate::bench::gen::{generate, GenSpec, Shape, View, DEFAULT_SEED};
use crate::eval::{run_one, TaskDef};
use crate::harness::RunSetup;
use crate::model::{in_form, ScriptedModel};

/// Milliseconds per new prompt token and per reply token on an iPhone 17 Pro Max with llama.cpp
/// and Apple's Accelerate: 191 and 20 tokens a second, 96 and 5, 79 and 5
/// (docs/research/iphone/cpu-speed.md: what others measured, nothing on our phone yet; the
/// files were smaller than the app's for Gemma, larger for Qwen).
const PHONE: [(&str, f64, f64); 3] = [
    ("Gemma 4 E2B", 5.2, 50.0),
    ("Gemma 4 E4B", 10.4, 196.0),
    ("Qwen3.5-4B", 12.7, 200.0),
];
/// The request the captured and generated screens are shown with.
const SCREEN_TASK: &str = "Find the entry I need and open it";

/// The parts in the order the table shows them.
const PARTS: [(PromptPart, &str); 6] = [
    (PromptPart::Task, "task"),
    (PromptPart::Tools, "tools"),
    (PromptPart::History, "history"),
    (PromptPart::Notes, "notes"),
    (PromptPart::Screen, "screen"),
    (PromptPart::Frame, "frame"),
];

/// Counts the tokens of a text.
pub(crate) trait Counter {
    /// Tokens of `text`.
    fn count(&mut self, text: &str) -> Result<f64, String>;
    /// How the numbers were made, for the heading.
    fn name(&self) -> String;
}

/// The core's own estimate.
struct Estimate;

impl Counter for Estimate {
    fn count(&mut self, text: &str) -> Result<f64, String> {
        Ok(f64::from(jarvis_observe::estimate_tokens(text)))
    }

    fn name(&self) -> String {
        "estimated as the core does".to_owned()
    }
}

/// A llama.cpp server's `/tokenize`.
#[cfg(feature = "http")]
struct Server {
    url: String,
    seen: std::collections::HashMap<String, f64>,
}

#[cfg(feature = "http")]
impl Counter for Server {
    fn count(&mut self, text: &str) -> Result<f64, String> {
        if text.is_empty() {
            return Ok(0.0);
        }
        if let Some(n) = self.seen.get(text) {
            return Ok(*n);
        }
        let url = format!("{}/tokenize", self.url);
        let body = json!({"content": text, "add_special": false}).to_string();
        let reply = ureq::post(&url)
            .set("Content-Type", "application/json")
            .send_string(&body)
            .map_err(|e| format!("{url}: {e}"))?
            .into_string()
            .map_err(|e| format!("{url}: {e}"))?;
        let v: serde_json::Value =
            serde_json::from_str(&reply).map_err(|e| format!("{url}: {e}"))?;
        let n = v
            .get("tokens")
            .and_then(serde_json::Value::as_array)
            .ok_or_else(|| format!("{url}: no tokens in the reply"))?
            .len() as f64;
        self.seen.insert(text.to_owned(), n);
        Ok(n)
    }

    fn name(&self) -> String {
        format!("counted by the tokenizer of {}", self.url)
    }
}

/// The counter for `--tokenizer URL`, or the estimate.
pub(crate) fn counter(url: Option<&str>) -> Result<Box<dyn Counter>, String> {
    match url {
        None => Ok(Box::new(Estimate)),
        #[cfg(feature = "http")]
        Some(url) => Ok(Box::new(Server {
            url: url.trim_end_matches('/').trim_end_matches("/v1").to_owned(),
            seen: std::collections::HashMap::new(),
        })),
        #[cfg(not(feature = "http"))]
        Some(_) => Err("--tokenizer needs a build with `--features http`".to_owned()),
    }
}

/// What the prompts of one case (a task, a sequence of screens) cost.
#[derive(Debug, Clone, Default)]
struct Cost {
    /// Model calls.
    calls: usize,
    /// Tokens of the whole prompts, rules included.
    prompt: f64,
    /// Tokens after the start shared with the call before (the rules are evaluated ahead of
    /// the first call, so they are never new).
    new: BTreeMap<PromptPart, f64>,
    /// New tokens of the most expensive call.
    worst: f64,
    /// Tokens of the script's replies.
    reply: f64,
    /// Those of them a model has to be asked for: the grammar leaves no choice about the
    /// rest, and the engine writes it itself.
    asked: f64,
}

impl Cost {
    fn new_tokens(&self) -> f64 {
        // An empty sum of floats is -0.
        self.new.values().sum::<f64>() + 0.0
    }

    fn add(&mut self, other: &Cost) {
        self.calls += other.calls;
        self.prompt += other.prompt;
        self.worst = self.worst.max(other.worst);
        self.reply += other.reply;
        self.asked += other.asked;
        for (part, n) in &other.new {
            *self.new.entry(*part).or_insert(0.0) += n;
        }
    }
}

/// Bytes of the line starts `a` and `b` share: a runtime compares tokens, and none of ours
/// crosses a line break, so everything from the first line that differs is evaluated again.
fn shared_start(a: &str, b: &str) -> usize {
    let same = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
    if same == a.len() && same == b.len() {
        return same;
    }
    b.as_bytes()
        .get(..same)
        .and_then(|s| s.iter().rposition(|c| *c == b'\n'))
        .map_or(0, |i| i + 1)
}

/// The cost of `requests`, made one after the other in one conversation with the runtime.
fn cost(requests: &[ModelRequest], counter: &mut dyn Counter) -> Result<Cost, String> {
    let mut out = Cost::default();
    let mut before = "";
    for r in requests {
        // A request with turns goes on from the one before: all of them are evaluated.
        for t in &r.turns {
            out.prompt += counter.count(&t.user)? + counter.count(&t.reply)?;
        }
        let reused = if r.turns.is_empty() {
            shared_start(before, &r.user)
        } else {
            0
        };
        let mut at = 0usize;
        let mut call = 0.0;
        out.calls += 1;
        out.prompt += counter.count(&r.system)?;
        for (part, text) in split_user(&r.user) {
            let n = counter.count(text)?;
            out.prompt += n;
            if at >= reused {
                *out.new.entry(part).or_insert(0.0) += n;
                call += n;
            }
            at += text.len();
        }
        out.worst = out.worst.max(call);
        before = &r.user;
    }
    Ok(out)
}

/// The requests a session makes when it is shown `screens` one after the other (the model
/// waits in between), or why it made none.
fn requests_for(screens: &[Screen], setup: &RunSetup) -> Result<Vec<ModelRequest>, String> {
    let mut config = SessionConfig::default();
    config.model.context_tokens = setup.context_tokens;
    config.policy.first_use_approval = false;
    config.policy.max_steps = u32::MAX;
    config.policy.max_duration_ms = u64::MAX;
    let task = TaskSpec::new("tokens", SCREEN_TASK);
    let mut session = setup.talk(Session::new(config, task, MemoryStore::new()));
    let mut out: Vec<ModelRequest> = Vec::new();
    let mut now = 0;
    let mut effect = session.step(TimedEvent::new(now, Event::Start));
    // Each screen takes at most eight events: looks, a reply, a question, the wait.
    for _ in 0..screens.len() * 8 {
        now += 100;
        let event = match effect {
            // Every look until the next request sees the next screen.
            Effect::Observe { .. } => match screens.get(out.len()) {
                Some(s) => Event::Observed(Observation {
                    screen: s.clone(),
                    screenshot: None,
                    device_locked: false,
                }),
                None => break,
            },
            Effect::Infer(request) => {
                out.push(request);
                Event::ModelOutput(ModelOutput {
                    text: r#"{"action":"wait","ms":1000}"#.to_owned(),
                })
            }
            Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
            Effect::Confirm(_) => Event::phone_decision(true),
            Effect::Finished(o) if out.is_empty() => return Err(o.summary),
            _ => break,
        };
        effect = session.step(TimedEvent::new(now, event));
    }
    Ok(out)
}

/// The directories of captured screens in a checkout, and whether each file in it is a case of
/// its own (`false`: the numbered files of one probe are what one app showed in order).
const CAPTURES: [(&str, bool); 5] = [
    ("jarvis-observe/tests/fixtures/ios26", true),
    ("jarvis-observe/tests/fixtures/ios26_extra", true),
    ("jarvis-agent/tests/fixtures/ios26_probes", true),
    ("jarvis-agent/tests/fixtures/ios26_probes3", false),
    ("jarvis-agent/tests/fixtures/safari_form", false),
];

/// `p13h-uikit-01-table-rest` is capture 1 of `p13h-uikit`; `01` in a directory is capture 1
/// of the directory's own name.
fn sequence_of(stem: &str, dir: &str) -> String {
    let words: Vec<&str> = stem.split('-').collect();
    let number = words
        .iter()
        .position(|w| w.len() == 2 && w.bytes().all(|b| b.is_ascii_digit()));
    match number {
        Some(0) => dir.to_owned(),
        Some(i) => words.get(..i).unwrap_or_default().join("-"),
        None => stem.to_owned(),
    }
}

/// The captured screens under `core`, by name, in the order they were taken.
fn captures(core: &Path) -> Result<Vec<(String, Vec<Screen>)>, String> {
    let mut out: Vec<(String, Vec<Screen>)> = Vec::new();
    for (dir, alone) in CAPTURES {
        let path = core.join(dir);
        let entries = std::fs::read_dir(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        files.retain(|p| p.extension().is_some_and(|x| x == "txt"));
        files.sort();
        let dir_name = Path::new(dir)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        for f in files {
            let stem = f
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
            let screen = parse_capture(&text).map_err(|e| format!("{}: {e}", f.display()))?;
            let name = if alone {
                stem
            } else {
                sequence_of(&stem, &dir_name)
            };
            match out.last_mut() {
                Some((n, screens)) if *n == name => screens.push(screen),
                _ => out.push((name, vec![screen])),
            }
        }
    }
    Ok(out)
}

/// One line of the table, or a heading.
enum Line {
    Heading(String),
    Row(String, Cost),
}

/// Options of the command.
pub(crate) struct Options<'a> {
    /// `--tokenizer URL`.
    pub tokenizer: Option<&'a str>,
    /// `--json`.
    pub json: bool,
    /// `--long`: a row per captured screen sequence too.
    pub long: bool,
    /// The run's settings (mode, context window).
    pub setup: RunSetup,
}

/// Runs the command.
pub(crate) fn run(
    tasks: &[TaskDef],
    opts: &Options<'_>,
    out: &mut dyn Write,
) -> Result<(), String> {
    let mut counter = counter(opts.tokenizer)?;
    let mut lines = vec![Line::Heading(
        "scripted tasks (one row each, tokens per call)".to_owned(),
    )];
    let mut all = Cost::default();
    let setup = RunSetup {
        // The requests hold the grammar, which says what of a reply the model is asked for.
        grammar: true,
        ..opts.setup.clone()
    };
    for t in tasks {
        let mut model = ScriptedModel::new(t.script.clone());
        let r = run_one(t, &setup, &mut model, None).map_err(|e| e.to_string())?;
        let mut c = cost(&r.model_requests, counter.as_mut())?;
        let replies = r.transcript.iter().flat_map(|t| &t.replies);
        for (reply, req) in replies.zip(&r.model_requests) {
            let reply = in_form(reply, req);
            let all = counter.count(&reply)?;
            c.reply += all;
            let asked = req.grammar.as_deref();
            c.asked += match asked.and_then(|g| jarvis_llm::asked_for(g, &reply)) {
                Some(parts) => parts
                    .iter()
                    .map(|p| counter.count(p))
                    .sum::<Result<_, _>>()?,
                // Words the script's author chose and no grammar allows.
                None => all,
            };
        }
        all.add(&c);
        lines.push(Line::Row(t.id.clone(), c));
    }
    let total = all.clone();
    lines.push(Line::Row(format!("ALL {} tasks", tasks.len()), all));

    lines.push(Line::Heading(
        "screens captured on the iOS simulator (each sequence shown in order)".to_owned(),
    ));
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut first = Cost::default();
    let mut later = Cost::default();
    let mut skipped = 0usize;
    for (name, screens) in captures(&core)? {
        let requests = match requests_for(&screens, &opts.setup) {
            Ok(r) if !r.is_empty() => r,
            _ => {
                skipped += 1;
                continue;
            }
        };
        let whole = cost(&requests, counter.as_mut())?;
        let one = cost(requests.get(..1).unwrap_or_default(), counter.as_mut())?;
        first.add(&one);
        let mut rest = whole.clone();
        rest.calls -= one.calls;
        rest.prompt -= one.prompt;
        for (part, n) in &one.new {
            if let Some(v) = rest.new.get_mut(part) {
                *v -= n;
            }
        }
        if rest.calls > 0 {
            later.add(&rest);
        }
        if opts.long {
            lines.push(Line::Row(name, whole));
        }
    }
    lines.push(Line::Row("first look at a screen".to_owned(), first));
    lines.push(Line::Row("every look after it".to_owned(), later));
    if skipped > 0 {
        lines.push(Line::Heading(format!(
            "  ({skipped} sequences never reach the model: a denied app or no readable screen)"
        )));
    }

    lines.push(Line::Heading(
        "long pages (generated; shown twice, unchanged)".to_owned(),
    ));
    for shape in [Shape::List, Shape::Web] {
        for (view, nodes) in [
            (View::Page, 1_000),
            (View::Dense, 200),
            (View::Dense, 1_000),
        ] {
            let page = generate(&GenSpec {
                shape,
                view,
                nodes,
                seed: DEFAULT_SEED,
            });
            let requests = requests_for(&[page.clone(), page], &opts.setup)?;
            lines.push(Line::Row(
                format!("{} {} of {nodes} nodes", shape.name(), view.name()),
                cost(&requests, counter.as_mut())?,
            ));
        }
    }
    write_table(&lines, &counter.name(), opts.json, out);
    if !opts.json {
        write_times(&total, out);
    }
    Ok(())
}

fn write_table(lines: &[Line], counted: &str, as_json: bool, out: &mut dyn Write) {
    if as_json {
        let mut section = String::new();
        for l in lines {
            match l {
                Line::Heading(h) => section = h.clone(),
                Line::Row(name, c) => {
                    let parts: BTreeMap<&str, f64> = PARTS
                        .iter()
                        .map(|(p, n)| (*n, c.new.get(p).copied().unwrap_or(0.0)))
                        .collect();
                    let row = json!({
                        "section": section, "case": name, "calls": c.calls,
                        "prompt_tokens": c.prompt, "new_tokens": c.new_tokens(),
                        "worst_call": c.worst, "reply_tokens": c.reply,
                        "asked_tokens": c.asked, "new_by_part": parts,
                        "counted": counted,
                    });
                    let _ = writeln!(out, "{row}");
                }
            }
        }
        return;
    }
    let w = lines
        .iter()
        .map(|l| match l {
            Line::Row(n, _) => n.len(),
            Line::Heading(_) => 0,
        })
        .max()
        .unwrap_or(0);
    let _ = writeln!(
        out,
        "tokens per model call ({counted})\nprompt: the whole prompt. new: what the runtime has to evaluate, by part. worst: the call with the most new tokens. reply: the script's replies. asked: what of them the grammar leaves to the model."
    );
    for l in lines {
        match l {
            Line::Heading(h) => {
                let _ = writeln!(out, "\n{h}");
                if h.starts_with("  ") {
                    continue;
                }
                let _ = write!(
                    out,
                    "{:<w$}  {:>5}  {:>6}  {:>5}  {:>5}  {:>5}  {:>5} |",
                    "", "calls", "prompt", "new", "worst", "reply", "asked"
                );
                for (_, name) in PARTS {
                    let _ = write!(out, " {name:>7}");
                }
                let _ = writeln!(out);
            }
            Line::Row(name, c) => {
                let per = |v: f64| v / c.calls.max(1) as f64;
                let _ = write!(
                    out,
                    "{name:<w$}  {:>5}  {:>6.0}  {:>5.0}  {:>5.0}  {:>5.0}  {:>5.0} |",
                    c.calls,
                    per(c.prompt),
                    per(c.new_tokens()),
                    c.worst,
                    per(c.reply),
                    per(c.asked)
                );
                for (part, _) in PARTS {
                    let _ = write!(
                        out,
                        " {:>7.0}",
                        per(c.new.get(&part).copied().unwrap_or(0.0))
                    );
                }
                let _ = writeln!(out);
            }
        }
    }
}

/// What a call of the tasks takes on the phone.
fn write_times(tasks: &Cost, out: &mut dyn Write) {
    let per = |v: f64| v / tasks.calls.max(1) as f64;
    let _ = write!(
        out,
        "\na call of the tasks on the phone, from speeds others measured:"
    );
    for (model, prompt_ms, reply_ms) in PHONE {
        let prompt = per(tasks.new_tokens()) * prompt_ms / 1_000.0;
        // The engine appends the rest of a reply like a prompt.
        let given = per(tasks.reply - tasks.asked) * prompt_ms / 1_000.0;
        let reply = per(tasks.asked) * reply_ms / 1_000.0 + given;
        let _ = write!(
            out,
            " {:.1} s with {model} ({prompt:.1} prompt, {reply:.1} reply);",
            prompt + reply
        );
    }
    let _ = writeln!(out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_follows_the_shared_lines_is_new() {
        assert_eq!(shared_start("", "Task: a\n"), 0);
        assert_eq!(shared_start("Task: a\nx\n", "Task: a\ny\n"), 8);
        assert_eq!(shared_start("Task: a\nxy\n", "Task: a\nxz\n"), 8);
        assert_eq!(shared_start("Task: a\n", "Task: a\n"), 8);
        let ask = |user: &str| ModelRequest {
            system: "rule".into(),
            user: user.into(),
            ..ModelRequest::default()
        };
        let c = cost(
            &[ask("Task: abc\n"), ask("Task: abc\nNote: abcdef\n")],
            &mut Estimate,
        )
        .unwrap();
        assert_eq!(c.calls, 2);
        // 4 tokens a line: a word, `:`, a word, the line break.
        assert_eq!(c.new.get(&PromptPart::Task), Some(&4.0));
        assert_eq!(c.new.get(&PromptPart::Notes), Some(&4.0));
        assert_eq!(c.worst, 4.0);
    }

    #[test]
    fn captures_are_grouped_by_probe() {
        assert_eq!(
            sequence_of("p13h-uikit-01-table-rest-tree", "x"),
            "p13h-uikit"
        );
        assert_eq!(sequence_of("01", "safari_form"), "safari_form");
        assert_eq!(sequence_of("settings_root", "ios26"), "settings_root");
    }
}
