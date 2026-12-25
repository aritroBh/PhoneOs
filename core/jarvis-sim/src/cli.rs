//! The `jarvis-sim` command line: `run`, `eval`, `apps`, `dump`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;

use jarvis_memory::MemoryStore;
use jarvis_observe::{compact, render};
use serde_json::Value;

use crate::builtin::{
    builtin_apps, builtin_tasks, builtin_tools, everyday_apps, everyday_tasks, held_out_ids,
    TaskGroup,
};
use crate::driver::RunReport;
use crate::error::SimError;
use crate::eval::{
    call_rows, human_for, id_width, run_one, table_header, table_row, table_totals, TaskDef,
    TaskPolicy, TaskResult,
};
use crate::harness::{run_task, PhoneSet, RunSetup};
use crate::human::Human;
use crate::local::{InProcessModel, TEMPLATES};
use crate::model::{Model, Probe, ScriptedModel};
use crate::phone::{ObserveMode, SimPhone};

const USAGE: &str = "\
jarvis-sim: run the Jarvis agent against a simulated phone

USAGE
  jarvis-sim run --task \"...\" [--start-app home|settings|...] [--mode structured|runner-text]
                 [--model-url URL --model NAME [--api-key KEY] [--timeout SECS]]
                 [--model-file FILE.gguf [--template NAME] [--threads N] [--repack]]
                 [--script FILE.jsonl] [--approve | --decline] [--context-tokens N]
                 [--max-steps N] [--grammar] [--memory FILE.json]
                 [--step-by-step] [--no-first-use] [--approve-app APP]... [--tools GROUP,..]
                 [--phone small|everyday]
  jarvis-sim eval <DIR | FILE | builtin | everyday> [same model, mode and owner flags]
                 [--filter TEXT] [--part seen|held-out] [--json] [--strict] [--infer-ms MS]
                 [--probe]
  jarvis-sim bench [--sizes N,..] [--json PATH] [--check] ...   (see `jarvis-sim bench --help`)
  jarvis-sim tokens [DIR | FILE | builtin | everyday] [--tokenizer URL] [--long] [--json]
                 [--mode structured|runner-text] [--context-tokens N] [--filter TEXT]
                 [--whole-prompts] [--no-thought]
  jarvis-sim apps [--phone small|everyday]
  jarvis-sim dump --app ID --screen NAME [--mode structured|runner-text] [--tokens N]
                 [--set app.path=JSON]... [--phone small|everyday] [--tree]
  jarvis-sim screens [--real DIR]... [--list]
                 how the everyday phone's trees compare with captured ones

MODELS
  --model-url/--model   an OpenAI-compatible server (build with --features http)
  --model-file FILE     a model file (GGUF) run in this process by the app's own engine (build
                        with --release --features jarvis-llm/llama); replies follow the core's
                        grammar, and `eval` prints tokens and times of every step
                        [--template from-file|chatml|chatml-no-think|gemma|llama3|gemma4]
                        [--threads N] [--repack: a second copy of the weights in memory,
                        with which a computer reads prompts many times faster; the app has none]
  --script FILE         one model output per line; `\"element\":\"@Label\"` resolves by label
  (neither)             a built-in task's bundled script, matched by its task text
  --grammar             ask for constrained replies (response_format: json_schema)
  --gbnf                constrained by the core's own GBNF grammar (llama.cpp's server);
                        checked with one request before the run starts
  --temperature T       sampling temperature (default 0); --seed N
  --probe               with --model-url: the script plays the task, and the model is asked at
                        every step what it would do; its choices are compared with the
                        script's (minutes instead of hours to compare two prompts)
  --whole-prompts       every prompt whole, as before the conversation: the app never does
                        this, it is here to compare with
  --no-thought          the action alone, without the short thought before it

TOKENS
  tokens                where the prompt tokens of a step go: what a runtime that keeps the
                        evaluated start of the prompt has to evaluate again, by part, over
                        the tasks, the captured iOS screens and long pages
  --tokenizer URL       count with the model of a llama.cpp server (`--features http`)
                        instead of estimating as the core does
  --long                one row per captured sequence too

TIMING
  --infer-ms MS         simulated model latency per call (default 2000; the stale-screen
                        guard looks again before acting on a plan older than 1000 ms)

POLICY
  --step-by-step        confirm every state-changing action (StepByStep mode)
  --no-first-use        do not ask before the first action inside each app
  --approve-app APP     treat APP (sim app id or bundle id) as already approved; repeatable
  --tools GROUP,..      switch these groups of native tools on (`jarvis-sim apps` lists them);
                        a built-in task switches its own on, the everyday phone always has the
                        clock, and its bundled scripts use the tools that are on

--approve/--decline answer every confirmation. Without them `run` approves, unless the task is
a built-in one: its owner approves what the task asks for and declines the rest. `eval` exits
non-zero on failed tasks only with --strict.
";

#[derive(Debug, Default)]
struct Args {
    positional: Vec<String>,
    opts: BTreeMap<String, Vec<String>>,
    flags: BTreeSet<String>,
}

const BOOL_FLAGS: [&str; 16] = [
    "probe",
    "repack",
    "whole-prompts",
    "no-thought",
    "approve",
    "decline",
    "json",
    "strict",
    "grammar",
    "gbnf",
    "tree",
    "list",
    "help",
    "step-by-step",
    "no-first-use",
    "long",
];

/// Options every command that runs a session accepts, besides its own.
const SESSION_OPTS: [&str; 10] = [
    "whole-prompts",
    "no-thought",
    "step-by-step",
    "no-first-use",
    "approve-app",
    "tools",
    "phone",
    "gbnf",
    "temperature",
    "seed",
];

fn parse_args(args: &[String]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let Some(name) = a.strip_prefix("--") else {
            out.positional.push(a.clone());
            continue;
        };
        let (name, inline) = match name.split_once('=') {
            Some((n, v)) => (n, Some(v.to_owned())),
            None => (name, None),
        };
        if BOOL_FLAGS.contains(&name) {
            out.flags.insert(name.to_owned());
            continue;
        }
        let value = match inline {
            Some(v) => v,
            None => it
                .next()
                .cloned()
                .ok_or_else(|| format!("--{name} needs a value"))?,
        };
        out.opts.entry(name.to_owned()).or_default().push(value);
    }
    Ok(out)
}

impl Args {
    fn get(&self, name: &str) -> Option<&str> {
        self.opts
            .get(name)
            .and_then(|v| v.last())
            .map(String::as_str)
    }

    fn all(&self, name: &str) -> &[String] {
        self.opts.get(name).map_or(&[], Vec::as_slice)
    }

    fn flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    fn number<T: std::str::FromStr>(&self, name: &str) -> Result<Option<T>, String> {
        match self.get(name) {
            None => Ok(None),
            Some(v) => v
                .parse()
                .map(Some)
                .map_err(|_| format!("--{name} expects a number, got `{v}`")),
        }
    }

    fn check_known(&self, known: &[&str]) -> Result<(), String> {
        self.check_known_with(known, &[])
    }

    fn check_known_with(&self, known: &[&str], more: &[&str]) -> Result<(), String> {
        for k in self.opts.keys().chain(self.flags.iter()) {
            if !known.contains(&k.as_str()) && !more.contains(&k.as_str()) {
                return Err(format!("unknown option --{k}"));
            }
        }
        Ok(())
    }
}

fn setup_from(args: &Args) -> Result<RunSetup, String> {
    let mut setup = RunSetup::default();
    if let Some(p) = args.get("phone") {
        setup.phone = PhoneSet::parse(p)
            .ok_or_else(|| format!("--phone must be small or everyday, got `{p}`"))?;
    }
    if let Some(m) = args.get("mode") {
        setup.mode = ObserveMode::parse(m)
            .ok_or_else(|| format!("--mode must be structured or runner-text, got `{m}`"))?;
    }
    if let Some(n) = args.number::<u32>("context-tokens")? {
        setup.context_tokens = n;
    }
    if let Some(n) = args.number::<u32>("max-steps")? {
        setup.max_steps = Some(n);
    }
    if let Some(ms) = args.number::<u64>("infer-ms")? {
        setup.costs.infer_ms = ms;
    }
    // The engine in this process always enforces the grammar, so it always gets one.
    setup.grammar = args.flag("grammar") || args.flag("gbnf") || args.get("model-file").is_some();
    setup.whole_prompts = args.flag("whole-prompts");
    setup.thought = !args.flag("no-thought");
    setup.step_by_step = args.flag("step-by-step");
    setup.first_use_approval = !args.flag("no-first-use");
    if !args.all("approve-app").is_empty() {
        let apps = apps_of(setup.phone)?;
        for a in args.all("approve-app") {
            let id = apps
                .iter()
                .find(|d| d.id == *a)
                .map_or_else(|| a.clone(), |d| d.bundle_id.clone());
            setup.approved_apps.push(id);
        }
    }
    for groups in args.all("tools") {
        setup
            .tools
            .extend(groups.split(',').map(|g| g.trim().to_owned()));
    }
    Ok(setup)
}

fn apps_of(phone: PhoneSet) -> Result<Vec<crate::app::AppDef>, String> {
    match phone {
        PhoneSet::Small => builtin_apps(),
        PhoneSet::Everyday => everyday_apps(),
    }
    .map_err(|e| e.to_string())
}

fn approve_choice(args: &Args) -> Result<Option<bool>, String> {
    match (args.flag("approve"), args.flag("decline")) {
        (true, true) => Err("--approve and --decline are mutually exclusive".to_owned()),
        (true, false) => Ok(Some(true)),
        (false, true) => Ok(Some(false)),
        (false, false) => Ok(None),
    }
}

#[cfg(feature = "http")]
fn http_model(args: &Args) -> Result<Option<Box<dyn Model>>, String> {
    let Some(url) = args.get("model-url") else {
        return Ok(None);
    };
    let name = args.get("model").ok_or("--model-url needs --model NAME")?;
    let mut m = crate::http::HttpModel::new(url, name);
    if let Some(secs) = args.number::<u64>("timeout")? {
        m = m.with_timeout(std::time::Duration::from_secs(secs));
    }
    if let Some(k) = args.get("api-key") {
        m = m.with_api_key(k);
    }
    m = m.with_sampling(
        args.number::<f64>("temperature")?.unwrap_or(0.0),
        args.number::<u64>("seed")?,
    );
    if args.flag("gbnf") {
        m = m.with_gbnf();
        m.check_grammar().map_err(|e| e.to_string())?;
    }
    Ok(Some(Box::new(m)))
}

#[cfg(not(feature = "http"))]
fn http_model(args: &Args) -> Result<Option<Box<dyn Model>>, String> {
    if args.get("model-url").is_some() {
        return Err(
            "this build has no HTTP model client; rebuild with `--features http`".to_owned(),
        );
    }
    Ok(None)
}

/// The model that `--model-file` or `--model-url` names, if either does.
fn real_model(args: &Args, setup: &RunSetup) -> Result<Option<Box<dyn Model>>, String> {
    let Some(path) = args.get("model-file") else {
        for option in ["template", "threads", "repack"] {
            if args.get(option).is_some() || args.flag(option) {
                return Err(format!("--{option} belongs to --model-file"));
            }
        }
        return http_model(args);
    };
    if args.get("model-url").is_some() {
        return Err("--model-file and --model-url are mutually exclusive".to_owned());
    }
    let name = args.get("template").unwrap_or("from-file");
    let template = TEMPLATES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| *t)
        .ok_or_else(|| {
            let names: Vec<&str> = TEMPLATES.iter().map(|(n, _)| *n).collect();
            format!(
                "--template must be one of {}, got `{name}`",
                names.join(", ")
            )
        })?;
    let options = jarvis_llm::ModelOptions {
        context_tokens: setup.context_tokens,
        threads: args.number("threads")?.unwrap_or(0),
        template,
        repack_weights: args.flag("repack"),
        accelerate_spreads: false,
    };
    let model = InProcessModel::open(Path::new(path), &options)?.with_sampling(
        args.number("temperature")?.unwrap_or(0.0),
        args.number("seed")?.unwrap_or(0),
    );
    Ok(Some(Box::new(model)))
}

fn read(path: &str) -> Result<String, SimError> {
    std::fs::read_to_string(path).map_err(|source| SimError::Io {
        path: path.to_owned(),
        source,
    })
}

fn load_tasks(spec: &str) -> Result<Vec<TaskDef>, SimError> {
    if spec == "builtin" {
        return builtin_tasks();
    }
    if spec == "everyday" {
        return everyday_tasks();
    }
    let path = Path::new(spec);
    let mut files = Vec::new();
    if path.is_dir() {
        let entries = std::fs::read_dir(path).map_err(|source| SimError::Io {
            path: spec.to_owned(),
            source,
        })?;
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "json") {
                files.push(p.to_string_lossy().into_owned());
            }
        }
        files.sort();
    } else {
        files.push(spec.to_owned());
    }
    let mut tasks = Vec::new();
    for f in files {
        let text = read(&f)?;
        let value: Value =
            serde_json::from_str(&text).map_err(|e| SimError::Input(format!("{f}: {e}")))?;
        let items = match value {
            Value::Array(a) => a,
            group if group.get("tasks").is_some() => {
                let g: TaskGroup = serde_json::from_value(group)
                    .map_err(|e| SimError::Input(format!("{f}: {e}")))?;
                tasks.extend(g.into_tasks());
                continue;
            }
            one => vec![one],
        };
        for item in items {
            tasks.push(
                serde_json::from_value(item).map_err(|e| SimError::Input(format!("{f}: {e}")))?,
            );
        }
    }
    Ok(tasks)
}

fn print_report(out: &mut dyn Write, report: &RunReport) {
    let _ = write!(out, "{}", report.transcript());
    let c = &report.counts;
    let _ = writeln!(
        out,
        "counts: {} steps, {} model calls ({} failed, {} parse retries), {} runner commands ({} failed), {} confirmations ({} approved), {} questions",
        report.outcome.steps,
        c.model_calls,
        c.model_failures,
        c.parse_retries,
        c.acts,
        c.act_failures,
        c.confirmations,
        c.approvals,
        c.questions
    );
    let f = &report.final_state;
    let _ = writeln!(
        out,
        "final: {}/{}{}",
        f.app,
        f.screen,
        f.alert
            .as_deref()
            .map_or(String::new(), |a| format!(" (alert {a})"))
    );
}

fn cmd_run(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known_with(
        &[
            "task",
            "start-app",
            "mode",
            "model-url",
            "model",
            "api-key",
            "timeout",
            "model-file",
            "template",
            "threads",
            "repack",
            "script",
            "approve",
            "decline",
            "context-tokens",
            "max-steps",
            "infer-ms",
            "grammar",
            "memory",
        ],
        &SESSION_OPTS,
    )?;
    let task = args.get("task").ok_or("run needs --task \"...\"")?;
    let mut setup = setup_from(args)?;
    let start = args.get("start-app").unwrap_or("home");
    let approve = approve_choice(args)?;
    let builtin = match setup.phone {
        PhoneSet::Small => builtin_tasks(),
        PhoneSet::Everyday => everyday_tasks(),
    }
    .map_err(|e| e.to_string())?;
    // Several tasks have the same words; `run` does not apply a task's policy, so one that has
    // none fits it better.
    let mut same = builtin.iter().filter(|t| t.task == task);
    let plain = same.clone().find(|t| t.policy == TaskPolicy::default());
    let matched = plain.or_else(|| same.next());
    if let Some(t) = matched {
        setup.tools.extend(t.tools.iter().cloned());
        if setup.phone == PhoneSet::Everyday {
            setup.faults = t.faults.clone();
        }
    }
    let mut model: Box<dyn Model> = if let Some(m) = real_model(args, &setup)? {
        m
    } else if let Some(file) = args.get("script") {
        Box::new(ScriptedModel::from_jsonl(
            &read(file).map_err(|e| e.to_string())?,
        ))
    } else if let Some(t) = matched {
        Box::new(t.scripted(&setup.tools))
    } else {
        return Err(
            "no model: pass --model-file, --model-url and --model, --script FILE, or use a built-in task text"
                .to_owned(),
        );
    };
    let mut human = match matched {
        Some(t) => human_for(&t.for_mode(setup.mode), approve),
        None if approve == Some(false) => Human::decline_all(),
        None => Human::approve_all(),
    };
    let memory = match args.get("memory") {
        Some(p) if Path::new(p).exists() => {
            MemoryStore::from_json(&read(p).map_err(|e| e.to_string())?)
                .map_err(|e| format!("{p}: {e}"))?
        }
        _ => MemoryStore::new(),
    };
    let flows_before = memory.flows.len();
    let _ = writeln!(out, "task: {task}");
    let _ = writeln!(
        out,
        "start app: {start}, mode: {}, model: {}, owner {}, memory flows: {flows_before}",
        setup.mode.name(),
        model.name(),
        if approve == Some(false) {
            "declines"
        } else {
            "approves"
        },
    );
    let _ = writeln!(
        out,
        "policy: {}, first-use approval {}{}",
        if setup.step_by_step {
            "step-by-step"
        } else {
            "guarded"
        },
        if setup.first_use_approval {
            "on"
        } else {
            "off"
        },
        if setup.approved_apps.is_empty() {
            String::new()
        } else {
            format!(", pre-approved: {}", setup.approved_apps.join(", "))
        },
    );
    let report = run_task(
        &setup,
        start,
        "cli",
        task,
        model.as_mut(),
        &mut human,
        memory,
    )
    .map_err(|e| e.to_string())?;
    print_report(out, &report);
    if let Some(p) = args.get("memory") {
        let json = report.memory.to_json().map_err(|e| e.to_string())?;
        std::fs::write(p, json).map_err(|e| format!("{p}: {e}"))?;
        let _ = writeln!(
            out,
            "memory: {} flows saved to {p} (was {flows_before})",
            report.memory.flows.len()
        );
    }
    Ok(0)
}

fn cmd_eval(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known_with(
        &[
            "mode",
            "model-url",
            "model",
            "api-key",
            "timeout",
            "model-file",
            "template",
            "threads",
            "repack",
            "approve",
            "decline",
            "context-tokens",
            "max-steps",
            "infer-ms",
            "grammar",
            "filter",
            "part",
            "probe",
            "json",
            "strict",
        ],
        &SESSION_OPTS,
    )?;
    let spec = args
        .positional
        .get(1)
        .ok_or("eval needs a task directory, a task file, `builtin` or `everyday`")?;
    let setup = setup_from(args)?;
    let approve = approve_choice(args)?;
    let mut tasks = load_tasks(spec).map_err(|e| e.to_string())?;
    if let Some(f) = args.get("filter") {
        tasks.retain(|t| t.id.contains(f));
    }
    if let Some(part) = args.get("part") {
        let held = held_out_ids();
        let want = match part {
            "held-out" => true,
            "seen" => false,
            _ => return Err(format!("--part must be seen or held-out, got `{part}`")),
        };
        tasks.retain(|t| held.contains(&t.id.as_str()) == want);
    }
    if tasks.is_empty() {
        return Err("no tasks to run".to_owned());
    }
    // Each task's result is written (and flushed) as soon as it is known, so a run that is
    // killed part-way keeps every finished task: one table row each, or with `--json` one
    // JSON object per line (with the full transcript) and a final totals object.
    let json = args.flag("json");
    // One model for the whole run: what a client learned about its server (which
    // structured-output mode it accepts) and what a model in this process has evaluated (the
    // system prompt) carry over from task to task.
    let mut real = real_model(args, &setup)?;
    if let (Some(m), false) = (&real, json) {
        let _ = writeln!(out, "model: {}", m.name());
    }
    let w = id_width(tasks.iter().map(|t| t.id.as_str()));
    if !json {
        let _ = write!(out, "{}", table_header(w));
        let _ = out.flush();
    }
    let mut results: Vec<TaskResult> = Vec::new();
    for t in &tasks {
        let mut scripted: Option<Box<dyn Model>> = match &real {
            Some(_) => None,
            None if t.script.is_empty() => None,
            None => Some(Box::new(t.scripted(&setup.tools))),
        };
        let model: Option<&mut dyn Model> = match (&mut real, &mut scripted) {
            (Some(m), _) | (None, Some(m)) => Some(m.as_mut()),
            (None, None) => None,
        };
        let r = match model {
            Some(m) if args.flag("probe") => {
                let mut probe = Probe::new(t.scripted(&setup.tools), m);
                let r = run_one(t, &setup, &mut probe, approve).map_err(|e| e.to_string())?;
                TaskResult {
                    choices: probe.into_choices(),
                    ..r
                }
            }
            Some(m) => run_one(t, &setup, m, approve).map_err(|e| e.to_string())?,
            None => TaskResult {
                id: t.id.clone(),
                group: t.group.clone(),
                usage: None,
                choices: Vec::new(),
                calls: Vec::new(),
                asked: 0,
                harm: false,
                passed: false,
                status: "no model".to_owned(),
                steps: 0,
                model_calls: 0,
                fresh_looks: 0,
                stale_plans: 0,
                sim_ms: 0,
                real_model_ms: 0,
                confirmations: Vec::new(),
                beyond: Vec::new(),
                reasons: vec!["no model: the task has no script and no model was named".to_owned()],
                summary: String::new(),
                transcript: None,
                requests: Vec::new(),
                model_requests: Vec::new(),
            },
        };
        if json {
            let line = serde_json::to_string(&r).map_err(|e| e.to_string())?;
            let _ = writeln!(out, "{line}");
        } else {
            let _ = write!(out, "{}{}", table_row(&r, w), call_rows(&r.calls, w));
        }
        let _ = out.flush();
        results.push(r);
    }
    if json {
        let passed = results.iter().filter(|r| r.passed).count();
        let totals = serde_json::json!({
            "total": results.len(),
            "passed": passed,
            "steps": results.iter().map(|r| u64::from(r.steps)).sum::<u64>(),
            "model_calls": results.iter().map(|r| r.model_calls).sum::<usize>(),
        });
        let _ = writeln!(out, "{totals}");
    } else {
        let _ = write!(out, "{}", table_totals(&results));
    }
    let failed = results.iter().any(|r| !r.passed);
    Ok(i32::from(failed && args.flag("strict")))
}

fn cmd_tokens(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known(&[
        "tokenizer",
        "long",
        "json",
        "mode",
        "context-tokens",
        "whole-prompts",
        "no-thought",
        "filter",
    ])?;
    let spec = args.positional.get(1).map_or("builtin", String::as_str);
    let mut tasks = load_tasks(spec).map_err(|e| e.to_string())?;
    if let Some(f) = args.get("filter") {
        tasks.retain(|t| t.id.contains(f));
    }
    let opts = crate::tokens::Options {
        tokenizer: args.get("tokenizer"),
        json: args.flag("json"),
        long: args.flag("long"),
        setup: setup_from(args)?,
    };
    crate::tokens::run(&tasks, &opts, out)?;
    Ok(0)
}

fn cmd_apps(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known(&["phone"])?;
    for def in apps_of(setup_from(args)?.phone)? {
        let _ = writeln!(
            out,
            "{:<10} {:<26} {} (start: {})",
            def.id, def.bundle_id, def.name, def.start
        );
        for (name, s) in &def.screens {
            let _ = writeln!(
                out,
                "    screen {name:<14} {}",
                s.title.as_deref().unwrap_or("(no navigation bar)")
            );
        }
        for name in def.alerts.keys() {
            let _ = writeln!(out, "    alert  {name}");
        }
    }
    for t in builtin_tools().map_err(|e| e.to_string())? {
        let _ = writeln!(
            out,
            "tool group {:<10} {:<24} {}",
            t.group, t.spec.name, t.spec.description
        );
    }
    Ok(0)
}

fn cmd_dump(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known(&["app", "screen", "mode", "tokens", "set", "phone", "tree"])?;
    let app = args.get("app").ok_or("dump needs --app ID")?;
    let screen = args.get("screen").ok_or("dump needs --screen NAME")?;
    let setup = setup_from(args)?;
    let tokens = args.number::<u32>("tokens")?.unwrap_or(1_500);
    let mut phone: SimPhone = setup.new_phone("home").map_err(|e| e.to_string())?;
    for s in args.all("set") {
        let (path, json) = s.split_once('=').ok_or("--set expects app.path=JSON")?;
        let (a, p) = path.split_once('.').ok_or("--set expects app.path=JSON")?;
        let v = serde_json::from_str(json).unwrap_or_else(|_| Value::String(json.to_owned()));
        phone.set_state(a, p, v).map_err(|e| e.to_string())?;
    }
    phone.show_screen(app, screen).map_err(|e| e.to_string())?;
    let obs = phone.observe().map_err(|e| e.to_string())?;
    if args.flag("tree") {
        let _ = write!(out, "{}", crate::screens::tree_text(&obs.screen.root));
        return Ok(0);
    }
    let compacted = compact(&obs.screen);
    let _ = writeln!(
        out,
        "# {app}/{screen} as the model sees it ({} mode)",
        setup.mode.name()
    );
    let _ = writeln!(out, "{}", render(&compacted, tokens));
    Ok(0)
}

fn cmd_screens(args: &Args, out: &mut dyn Write) -> Result<i32, String> {
    args.check_known(&["real", "list"])?;
    let dirs: Vec<std::path::PathBuf> = if args.all("real").is_empty() {
        crate::screens::captured_dirs()
    } else {
        args.all("real").iter().map(Into::into).collect()
    };
    let real = crate::screens::captured(&dirs)?;
    let sim = crate::screens::everyday().map_err(|e| e.to_string())?;
    let _ = write!(
        out,
        "{}",
        crate::screens::report(&real, &sim, args.flag("list"))
    );
    Ok(0)
}

/// Runs the command line and returns the process exit code.
pub fn main_with(args: &[String], out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    // `bench` has its own options (some take no value that this parser would not know).
    if let Some((first, rest)) = args.split_first() {
        if first == "bench" {
            return crate::bench::main_with(rest, out, err);
        }
    }
    let parsed = match parse_args(args) {
        Ok(p) => p,
        Err(e) => {
            let _ = writeln!(err, "error: {e}\n\n{USAGE}");
            return 2;
        }
    };
    if parsed.flag("help") || parsed.positional.first().is_none_or(|c| c == "help") {
        let _ = write!(out, "{USAGE}");
        return i32::from(parsed.positional.is_empty() && !parsed.flag("help")) * 2;
    }
    let result = match parsed.positional.first().map(String::as_str) {
        Some("run") => cmd_run(&parsed, out),
        Some("eval") => cmd_eval(&parsed, out),
        Some("tokens") => cmd_tokens(&parsed, out),
        Some("apps") => cmd_apps(&parsed, out),
        Some("dump") => cmd_dump(&parsed, out),
        Some("screens") => cmd_screens(&parsed, out),
        Some(other) => Err(format!("unknown command `{other}`")),
        None => Ok(0),
    };
    match result {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            2
        }
    }
}
