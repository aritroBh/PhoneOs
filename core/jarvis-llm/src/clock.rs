//! The clocks of this machine, for the pacer.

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

/// What this process has used.
pub(crate) fn uses() -> Arc<Mutex<Uses>> {
    static USES: OnceLock<Arc<Mutex<Uses>>> = OnceLock::new();
    USES.get_or_init(Arc::default).clone()
}
