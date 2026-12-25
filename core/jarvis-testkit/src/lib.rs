//! What the tests of several crates share. Only ever a dev-dependency.
#![forbid(unsafe_code)]

pub mod gbnf;

use rustix::time::{clock_gettime, ClockId};
use std::time::Duration;

/// The processor time of the current thread, for tests that put a limit on how long a piece
/// of work may take. Unlike `std::time::Instant` it stands still while another program has the
/// processor: a limit read from the wall clock failed on machines that were merely busy, with
/// the code unchanged. It counts only the thread that calls it, so the work must run there.
#[derive(Debug, Clone, Copy)]
pub struct CpuTimer(Duration);

impl CpuTimer {
    /// Starts now.
    #[allow(clippy::new_without_default)]
    pub fn now() -> Self {
        Self(thread_time())
    }

    /// Processor time this thread has used since [`CpuTimer::now`].
    pub fn elapsed(&self) -> Duration {
        thread_time().saturating_sub(self.0)
    }
}

/// The shortest of `runs` runs of `work`: caches and a sibling thread on the same core still
/// slow single runs down, never speed them up.
pub fn best_cpu_time<T>(runs: usize, mut work: impl FnMut() -> T) -> Duration {
    (0..runs.max(1))
        .map(|_| {
            let t = CpuTimer::now();
            std::hint::black_box(work());
            t.elapsed()
        })
        .min()
        .unwrap_or_default()
}

/// The shortest times of two pieces of work that are compared with each other, in seconds.
/// They run in turn: a machine that slows down between the first and the second (a stalled
/// virtual machine made a linear cost look quadratic in CI) slows both down.
pub fn compare_cpu_time<A, B>(
    runs: usize,
    mut first: impl FnMut() -> A,
    mut second: impl FnMut() -> B,
) -> [f64; 2] {
    let mut best = [f64::INFINITY; 2];
    for _ in 0..runs.max(1) {
        best[0] = best[0].min(best_cpu_time(1, &mut first).as_secs_f64());
        best[1] = best[1].min(best_cpu_time(1, &mut second).as_secs_f64());
    }
    best
}

fn thread_time() -> Duration {
    let t = clock_gettime(ClockId::ThreadCPUTime);
    Duration::new(
        u64::try_from(t.tv_sec).unwrap_or(0),
        u32::try_from(t.tv_nsec).unwrap_or(0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The point of the clock: waiting costs nothing, working does.
    #[test]
    fn counts_work_and_not_waiting() {
        let t = CpuTimer::now();
        std::thread::sleep(Duration::from_millis(120));
        let waiting = t.elapsed();
        assert!(
            waiting < Duration::from_millis(60),
            "waiting counted: {waiting:?}"
        );

        let t = CpuTimer::now();
        let mut n = 0u64;
        while t.elapsed() < Duration::from_millis(20) {
            n = std::hint::black_box(n + 1);
        }
        assert!(n > 0);
    }

    #[test]
    fn best_of_some_runs_calls_the_work_that_often() {
        let mut calls = 0;
        best_cpu_time(4, || calls += 1);
        assert_eq!(calls, 4);
        let order = std::cell::RefCell::new(String::new());
        let t = compare_cpu_time(
            3,
            || order.borrow_mut().push('a'),
            || order.borrow_mut().push('b'),
        );
        assert_eq!(order.into_inner(), "ababab");
        assert!(t.iter().all(|t| t.is_finite()));
    }
}
