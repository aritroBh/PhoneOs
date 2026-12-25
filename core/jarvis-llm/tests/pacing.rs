//! The limit on processor time with a real model, measured from outside. One test in a file
//! of its own, because it counts the processor time of the whole process.
#![cfg(feature = "llama")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use jarvis_llm::{CpuLimit, CpuScope, LocalModel, ModelOptions, Phase, Request, Template};
use rustix::time::{clock_gettime, ClockId};

fn processor_time() -> Duration {
    let t = clock_gettime(ClockId::ProcessCPUTime);
    Duration::new(t.tv_sec.try_into().unwrap(), t.tv_nsec.try_into().unwrap())
}

/// Runs `work` and returns its result with the processor time the process had used at many
/// moments meanwhile.
fn watched<T>(work: impl FnOnce() -> T) -> (T, Vec<(Duration, Duration)>) {
    let done = AtomicBool::new(false);
    let begun = Instant::now();
    thread::scope(|s| {
        let watch = s.spawn(|| {
            let mut seen = Vec::new();
            while !done.load(Ordering::SeqCst) {
                seen.push((begun.elapsed(), processor_time()));
                thread::sleep(Duration::from_millis(20));
            }
            seen
        });
        let result = work();
        done.store(true, Ordering::SeqCst);
        (result, watch.join().unwrap())
    })
}

/// The most processor time used in any `window`.
fn most(seen: &[(Duration, Duration)], window: Duration) -> Duration {
    let mut most = Duration::ZERO;
    let mut from = 0;
    for (when, used) in seen {
        while seen[from].0 + window < *when {
            from += 1;
        }
        most = most.max(*used - seen[from].1);
    }
    most
}

/// The threads of this process, by the system's count.
#[cfg(target_os = "linux")]
fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}
#[cfg(not(target_os = "linux"))]
fn threads() -> usize {
    0
}

#[test]
fn in_the_background_the_model_keeps_to_the_limit() {
    let dir = std::env::var_os("JARVIS_LLM_MODELS")
        .expect("set JARVIS_LLM_MODELS to the directory scripts/fetch-test-models.py filled");
    let model = LocalModel::open(
        &PathBuf::from(dir).join("Qwen3-0.6B-Q4_K_M.gguf"),
        &ModelOptions {
            context_tokens: 2_048,
            threads: 2,
            template: Template::FromFile,
            repack_weights: false,
            accelerate_spreads: false,
        },
    )
    .unwrap();
    let request = |start: &str| Request {
        turns: Vec::new(),
        // Another start each time, so that all of it has to be evaluated.
        system: format!(
            "{start}. {}",
            "Use only numbers listed on the screen. ".repeat(130)
        ),
        user: "[1] Button \"Wi-Fi\"".to_owned(),
        grammar: Some("root ::= [a-z ]{30}".to_owned()),
        max_reply_tokens: 40,
        temperature: 0.0,
        seed: 0,
    };

    // In front: at full speed.
    model.set_in_front(true);
    let threads_before = threads();
    let (reply, seen) = watched(|| model.generate(&request("One")).unwrap());
    assert_eq!(reply.waited_ms, 0);
    let took = seen.last().unwrap().1 - seen[0].1;
    let time = Duration::from_millis(reply.prompt_ms + reply.reply_ms);

    // Nothing is left that uses the processor, or even a thread.
    assert_eq!(threads(), threads_before);
    let (_, idle) = watched(|| thread::sleep(Duration::from_secs(1)));
    let idle = idle.last().unwrap().1 - idle[0].1;
    assert!(idle < Duration::from_millis(50), "{idle:?} while idle");

    // In the background: two thirds of that work fit into each window, and a window is a
    // third longer than that work took. On a busy machine it takes longer, and in a window of
    // a fixed length less than the limit would be used without any waiting.
    let window = time * 4 / 3;
    let limit = took * 2 / 3;
    model
        .set_cpu_limits(&[CpuLimit {
            scope: CpuScope::App,
            cpu_ms: limit.as_millis().try_into().unwrap(),
            window_ms: window.as_millis().try_into().unwrap(),
        }])
        .unwrap();
    model.set_in_front(false);
    let ((reply, waits), seen) = watched(|| {
        thread::scope(|s| {
            let call = s.spawn(|| model.generate(&request("Two")).unwrap());
            let mut waits = 0;
            while !call.is_finished() {
                let now = model.progress();
                assert!(now.prompt_tokens_done <= now.prompt_tokens);
                assert!(now.waiting_ms.is_none() || now.phase != Phase::Idle);
                waits += usize::from(now.waiting_ms.is_some_and(|ms| ms > 0));
                thread::sleep(Duration::from_millis(50));
            }
            (call.join().unwrap(), waits)
        })
    });
    let used = most(&seen, window);
    println!("{took:?} of processor time; limit {limit:?} in {window:?}, used {used:?}; {reply:?}");
    assert!(used <= limit, "{used:?} of {limit:?}");
    // It did have to wait, and said so while it did and afterwards.
    assert!(waits > 0 && reply.waited_ms > 1_000, "{waits} {reply:?}");
    // It used what it was given: the prompt goes in as three pieces, each half of the limit. On a
    // machine with other work a piece can cost more than in the first call, and then only one
    // fits into a window. How exactly the limit is used is tested with a clock of its own
    // (`pace.rs`).
    assert!(used > limit / 3, "{used:?} of {limit:?}");
}
