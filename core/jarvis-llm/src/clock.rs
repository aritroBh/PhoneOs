//! What the system measures of this process: its clocks, for the pacer, and its waits for
//! storage.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use rustix::time::{clock_gettime, ClockId};

use crate::pace::{Clock, Uses};

/// The system's clocks.
#[derive(Debug)]
pub(crate) struct System;

impl Clock for System {
    fn now(&self) -> Duration {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed()
    }

    fn app(&self) -> Duration {
        processor_time(ClockId::ProcessCPUTime)
    }

    fn thread(&self) -> Duration {
        processor_time(ClockId::ThreadCPUTime)
    }

    fn wait<'a, T>(
        &self,
        changed: &Condvar,
        guard: MutexGuard<'a, T>,
        most: Duration,
    ) -> MutexGuard<'a, T> {
        changed
            .wait_timeout(guard, most)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

fn processor_time(clock: ClockId) -> Duration {
    let t = clock_gettime(clock);
    Duration::new(
        u64::try_from(t.tv_sec).unwrap_or(0),
        u32::try_from(t.tv_nsec).unwrap_or(0),
    )
}

/// How often this process has waited for storage because a page was not in memory.
///
/// The weights are only mapped, so the system may take them away when memory is short, and
/// reads them again when they are needed.
#[allow(unsafe_code)]
pub(crate) fn page_reads() -> u64 {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` has room for what the call writes; when it fails, which it cannot for
    // the calling process, the zeroes stay, and they are a valid value of these numbers.
    let usage = unsafe {
        libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr());
        usage.assume_init()
    };
    u64::try_from(usage.ru_majflt).unwrap_or(0)
}

/// What this process has used.
pub(crate) fn uses() -> Arc<Mutex<Uses>> {
    static USES: OnceLock<Arc<Mutex<Uses>>> = OnceLock::new();
    USES.get_or_init(Arc::default).clone()
}
