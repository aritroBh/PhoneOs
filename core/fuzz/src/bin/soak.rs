//! Runs the checks without libFuzzer: random bytes for some seconds, or given inputs. Needs
//! no nightly toolchain, so it also finds things on a machine that has only the pinned one:
//!
//! ```text
//! cargo run --release --no-default-features --features tools --bin soak -- ARGUMENTS
//!     screen 30               30 seconds of random inputs
//!     all 10 7                10 seconds for each check, seed 7
//!     screen FILE...          these inputs
//!     screen shrink FILE      the smallest input that still fails like FILE
//! ```
//!
//! With `TRACE=1` the session check prints every event and effect.
//!
//! Exit code 1 when an input fails; it is written beside the others in `artifacts/<check>/`.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use jarvis_fuzz::bytes::Rng;
use jarvis_fuzz::CHECKS;

/// Panics so far, those the bridge crate catches included.
static PANICS: AtomicUsize = AtomicUsize::new(0);

/// Runs `check` on `data`; false when anything panicked, caught or not.
fn holds(check: fn(&[u8]), data: &[u8]) -> bool {
    let before = PANICS.load(Ordering::Relaxed);
    let _ = catch_unwind(AssertUnwindSafe(|| check(data)));
    PANICS.load(Ordering::Relaxed) == before
}

fn keep(name: &str, data: &[u8]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("artifacts")
        .join(name);
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    });
    let file = dir.join(format!("soak-{hash:016x}"));
    if std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&file, data))
        .is_ok()
    {
        println!("{name}: written to {}", file.display());
    }
}

/// The start of the last panic's message: what a shrunk input has to go on saying.
static SAID: Mutex<String> = Mutex::new(String::new());

fn said() -> String {
    SAID.lock().map(|s| s.clone()).unwrap_or_default()
}

/// Makes `data` smaller while it fails with a message that starts the same way: takes out
/// ever smaller pieces, then turns bytes into zeros (the first choice of every choice).
fn shrink(check: fn(&[u8]), data: Vec<u8>) -> Vec<u8> {
    holds(check, &data);
    // Up to the first quoted or numbered part, which may change on the way down.
    let what: String = said()
        .chars()
        .take_while(|c| !c.is_ascii_digit() && *c != '"')
        .collect();
    let fails = |d: &[u8]| !holds(check, d) && said().starts_with(&what);
    let mut best = data;
    loop {
        let before = best.clone();
        let mut size = best.len() / 2;
        while size > 0 {
            let mut from = 0;
            while from < best.len() {
                let mut less = best.clone();
                less.drain(from..(from + size).min(best.len()));
                if fails(&less) {
                    best = less;
                } else {
                    from += size;
                }
            }
            size /= 2;
        }
        for i in 0..best.len() {
            for v in [0, best[i] / 2, best[i].saturating_sub(1)] {
                let mut less = best.clone();
                less[i] = v;
                if v < best[i] && fails(&less) {
                    best = less;
                    break;
                }
            }
        }
        if best == before {
            return best;
        }
    }
}

fn main() -> ExitCode {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let text = info.payload();
        let text = text
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| text.downcast_ref::<&str>().copied());
        if let Ok(mut s) = SAID.lock() {
            *s = text.unwrap_or_default().to_owned();
        }
        // The first few are printed, the rest only counted.
        if PANICS.fetch_add(1, Ordering::Relaxed) < 5 {
            hook(info);
        }
    }));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(which), Some(second)) = (args.first(), args.get(1)) else {
        eprintln!("usage: soak CHECK|all SECONDS [SEED]   or   soak CHECK [shrink] FILE...");
        eprintln!(
            "checks: {}",
            CHECKS.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(" ")
        );
        return ExitCode::from(2);
    };
    let chosen: Vec<_> = CHECKS
        .iter()
        .filter(|(n, _)| which == "all" || which == n)
        .collect();
    if chosen.is_empty() {
        eprintln!("no check {which}");
        return ExitCode::from(2);
    }
    if let ("shrink", Some(file)) = (second.as_str(), args.get(2)) {
        let (name, check) = chosen[0];
        let data = std::fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}"));
        let less = shrink(*check, data);
        holds(*check, &less);
        println!("{name}: {} bytes: {}", less.len(), said());
        keep(name, &less);
        return ExitCode::from(1);
    }
    let mut ok = true;
    let Ok(seconds) = second.parse::<u64>() else {
        for file in &args[1..] {
            let data = std::fs::read(file).unwrap_or_else(|e| panic!("{file}: {e}"));
            for (name, check) in &chosen {
                let held = holds(*check, &data);
                println!("{name}: {file}: {}", if held { "holds" } else { "FAILS" });
                ok &= held;
            }
        }
        return if ok {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    };
    let seed: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    for (name, check) in chosen {
        let start = Instant::now();
        let mut rng = Rng::new(seed);
        let mut runs = 0u64;
        let mut failed = 0u64;
        let mut slowest = (Duration::ZERO, 0usize);
        while start.elapsed() < Duration::from_secs(seconds) {
            // Mostly short inputs, up to 2 KiB.
            let most = 1 << (4 + rng.below(8));
            let n = 1 + rng.below(most);
            let data = rng.bytes(n);
            let at = Instant::now();
            let held = holds(*check, &data);
            let took = at.elapsed();
            if took > slowest.0 {
                slowest = (took, n);
            }
            runs += 1;
            if !held {
                failed += 1;
                if failed <= 3 {
                    keep(name, &data);
                }
                ok = false;
                if failed >= 20 {
                    break;
                }
            }
        }
        println!(
            "{name}: {runs} runs, {failed} failed, slowest {:.1} ms ({} bytes)",
            slowest.0.as_secs_f64() * 1e3,
            slowest.1
        );
        for (what, n) in jarvis_fuzz::tally::take() {
            println!("    {n:>9} x {what}");
        }
    }
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
