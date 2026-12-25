//! Measures one model on this machine: speed of prompt and reply, processor time, tokens
//! reused, memory.
//!
//! ```text
//! RUSTFLAGS="-C target-cpu=native" cargo run --release --features llama --example measure -- \
//!     MODEL.gguf [--threads N] [--context N] [--steps N] [--system FILE] [--user FILE] [--grammar FILE] \
//!     [--cancels N] [--repack] [--spread] [--background]
//! ```
//!
//! `--background` keeps the limit on processor time that holds while Jarvis is not in front.
//! `--cancels N` cancels N calls at moments spread over a long prompt and its reply, and says
//! how long each took to end.
//!
//! Without files it uses texts of about the size of a real step: 600 tokens of system prompt
//! and 150 of screen.

use std::path::Path;
use std::time::Instant;

use jarvis_llm::{LocalModel, ModelOptions, Request, Template};
use rustix::time::{clock_gettime, ClockId};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let option = |name: &str| {
        let at = arguments.iter().position(|a| a == name)?;
        arguments.get(at + 1).cloned()
    };
    let flag = |name: &str| arguments.iter().any(|a| a == name);
    let number = |name: &str, default: u32| -> Result<u32, Box<dyn std::error::Error>> {
        Ok(option(name).map_or(Ok(default), |v| v.parse())?)
    };
    let text = |name: &str, default: String| -> Result<String, std::io::Error> {
        option(name).map_or(Ok(default), std::fs::read_to_string)
    };
    let model = arguments.first().ok_or("which model file?")?;
    let system = text(
        "--system",
        "- Use only numbers listed on the screen.\n".repeat(60),
    )?;
    let user = text(
        "--user",
        (1..=12)
            .map(|i| format!("[{i}] Button \"Setting number {i}\"\n"))
            .collect(),
    )?;
    let grammar = option("--grammar")
        .map(std::fs::read_to_string)
        .transpose()?;

    let options = ModelOptions {
        context_tokens: number("--context", 4096)?,
        threads: number("--threads", 0)?,
        template: Template::FromFile,
        repack_weights: flag("--repack"),
        accelerate_spreads: flag("--spread"),
    };
    let started = Instant::now();
    let need = LocalModel::memory_need(Path::new(model), &options)?;
    let mb = |bytes: u64| bytes / (1024 * 1024);
    println!(
        "needs {} MB of its own ({} weights, {} context, {} working) and {} MB mapped; found in {} ms",
        mb(need.counted_bytes()),
        mb(need.repacked_bytes),
        mb(need.context_bytes),
        mb(need.working_bytes),
        mb(need.mapped_bytes),
        started.elapsed().as_millis()
    );
    memory("before");
    let started = Instant::now();
    let model = LocalModel::open(Path::new(model), &options)?;
    model.set_in_front(!flag("--background"));
    println!(
        "open: {} ms, {:?}",
        started.elapsed().as_millis(),
        model.info()
    );
    memory("open");

    let (started, before) = (Instant::now(), processor());
    let tokens = model.warm_up(&system)?;
    speed("system prompt", tokens, started.elapsed().as_secs_f64());
    println!("  {:.2} processor seconds", processor() - before);
    memory("system prompt evaluated");

    for step in 1..=number("--steps", 3)? {
        let before = processor();
        let reply = model.generate(&Request {
            turns: Vec::new(),
            system: system.clone(),
            user: format!("Step {step}\n{user}"),
            grammar: grammar.clone(),
            max_reply_tokens: 48,
            temperature: 0.0,
            seed: 0,
        })?;
        println!(
            "step {step}: prompt {} tokens, {} reused; reply {} tokens, {:?}: {:?}",
            reply.prompt_tokens, reply.reused_tokens, reply.reply_tokens, reply.stop, reply.text
        );
        let seconds = |ms: u64| ms as f64 / 1_000.0;
        speed(
            "  prompt",
            reply.prompt_tokens - reply.reused_tokens,
            seconds(reply.prompt_ms),
        );
        speed("  reply", reply.reply_tokens, seconds(reply.reply_ms));
        println!("  {:.2} processor seconds", processor() - before);
        if reply.waited_ms > 0 {
            println!("  waited {:.1} s", seconds(reply.waited_ms));
        }
        if reply.page_reads > 0 {
            println!("  waited {} times for storage", reply.page_reads);
        }
    }
    memory("done");
    cancels(&model, &system, number("--cancels", 0)?);
    Ok(())
}

fn cancels(model: &LocalModel, system: &str, times: u32) {
    let mut waits = Vec::new();
    for i in 0..times {
        // Another text each time, so that all of it has to be evaluated.
        let request = Request {
            turns: Vec::new(),
            system: system.to_owned(),
            user: format!(
                "{i} {}",
                "Scroll down to see more of the list. ".repeat(120)
            ),
            grammar: None,
            max_reply_tokens: 200,
            temperature: 0.0,
            seed: 0,
        };
        let wait = std::thread::scope(|s| {
            let call = s.spawn(|| (model.generate(&request), Instant::now()));
            std::thread::sleep(std::time::Duration::from_millis(u64::from(137 + 731 * i)));
            let cancelled = Instant::now();
            model.cancel();
            let (result, ended) = call.join().ok()?;
            result
                .is_err()
                .then(|| ended.saturating_duration_since(cancelled).as_millis())
        });
        waits.extend(wait);
    }
    if times > 0 {
        waits.sort_unstable();
        println!(
            "cancelled {} of {times} calls; they ended after {waits:?} ms",
            waits.len()
        );
    }
}

fn speed(what: &str, tokens: u32, seconds: f64) {
    println!(
        "{what}: {tokens} tokens in {seconds:.2} s, {:.1} tokens/s",
        f64::from(tokens) / seconds.max(1e-9)
    );
}

/// The processor time all threads of this process have used, in seconds.
fn processor() -> f64 {
    let t = clock_gettime(ClockId::ProcessCPUTime);
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}

/// Linux only: what the process holds of its own (what an iPhone counts against an app) and
/// what is mapped from the model file (which the system can drop).
fn memory(when: &str) {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let mb = |key: &str| {
        status
            .lines()
            .find_map(|l| l.strip_prefix(key))
            .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
            .unwrap_or(0)
            / 1024
    };
    println!(
        "memory, {when}: {} MB own, {} MB mapped, peak {} MB",
        mb("RssAnon:"),
        mb("RssFile:"),
        mb("VmHWM:")
    );
}
