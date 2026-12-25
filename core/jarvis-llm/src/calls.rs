//! One call at a time, on a thread of its own, cancelled from anywhere.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::types::LlmError;

/// Told that a call goes on (`LocalModel::set_beat`).
pub type Beat = Arc<dyn Fn() + Send + Sync>;

/// The least time between two beats. Whoever listens takes ten seconds without one for a
/// suspended app (`SuspensionWatch` in the shell), and the question whether a call is cancelled,
/// which carries the beat, comes thousands of times a second.
const BEAT: Duration = Duration::from_secs(1);

/// The stack of the thread a call runs on. The caller's may be small (512 KB for most threads
/// on an iPhone), and llama.cpp puts large structures on it while it builds a model's graph.
const STACK_BYTES: usize = 8 * 1024 * 1024;

/// Something that answers one call at a time.
///
/// Calls are numbered as they arrive. `cancel` says "every call up to now", so it reaches the
/// one that runs and those that wait, and there is nothing left over to end a later call.
pub(crate) struct Calls<E> {
    engine: Mutex<E>,
    /// The number of the next call.
    next: AtomicU64,
    /// Calls with a lower number are cancelled.
    cancelled: AtomicU64,
    beat: Mutex<Option<Beat>>,
}

/// One call's beats: at its first look, and then at most one in `every`.
struct Pulse {
    beat: Option<Beat>,
    every: Duration,
    begun: Instant,
    /// When the next one is due, in milliseconds after `begun`.
    due: AtomicU64,
}

impl Pulse {
    fn new(beat: Option<Beat>, every: Duration) -> Self {
        Self {
            beat,
            every,
            begun: Instant::now(),
            due: AtomicU64::new(0),
        }
    }

    fn look(&self) {
        let Some(beat) = &self.beat else { return };
        let now = self.begun.elapsed();
        let millis = |time: Duration| u64::try_from(time.as_millis()).unwrap_or(u64::MAX);
        if millis(now) >= self.due.load(Ordering::Relaxed) {
            self.due.store(millis(now + self.every), Ordering::Relaxed);
            beat();
        }
    }
}

impl<E: Send> Calls<E> {
    pub fn new(engine: E) -> Self {
        Self {
            engine: Mutex::new(engine),
            next: AtomicU64::new(0),
            cancelled: AtomicU64::new(0),
            beat: Mutex::new(None),
        }
    }

    /// Who is told that a call goes on, for the calls that begin from now on.
    pub fn set_beat(&self, beat: Option<Beat>) {
        *self.beat.lock().unwrap_or_else(PoisonError::into_inner) = beat;
    }

    /// Waits for its turn and runs `work`, which is handed the question whether it has been
    /// cancelled. After a panic in `work`, `reset` puts the engine into a known state.
    pub fn run<T: Send>(
        &self,
        reset: fn(&mut E),
        work: impl FnOnce(&mut E, &dyn Fn() -> bool) -> Result<T, LlmError> + Send,
    ) -> Result<T, LlmError> {
        let number = self.next.fetch_add(1, Ordering::SeqCst);
        let is_cancelled = || number < self.cancelled.load(Ordering::SeqCst);
        // Poisoned only by a panic outside `work`, which leaves the engine as it was.
        let mut engine = self.engine.lock().unwrap_or_else(PoisonError::into_inner);
        if is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let beat = self.beat.lock().unwrap_or_else(PoisonError::into_inner);
        let pulse = Pulse::new(beat.clone(), BEAT);
        drop(beat);
        let cancelled = || {
            pulse.look();
            is_cancelled()
        };
        let engine: &mut E = &mut engine;
        match on_own_thread(|| work(engine, &cancelled)) {
            Ok(result) => result,
            Err(reason) => {
                reset(engine);
                Err(LlmError::Failed { reason })
            }
        }
    }

    /// Ends every call that has begun: the one running and those waiting.
    pub fn cancel(&self) {
        let up_to = self.next.load(Ordering::SeqCst);
        self.cancelled.fetch_max(up_to, Ordering::SeqCst);
    }
}

/// Runs `work` on a new thread with a stack of a known size and waits for it. The error is
/// the message of a panic, or why there was no thread.
pub(crate) fn on_own_thread<T: Send>(work: impl FnOnce() -> T + Send) -> Result<T, String> {
    thread::scope(|scope| {
        thread::Builder::new()
            .name("local-model".to_owned())
            .stack_size(STACK_BYTES)
            .spawn_scoped(scope, work)
            .map_err(|e| format!("no thread for the model: {e}"))?
            .join()
            .map_err(|panic| format!("internal error: {}", message(panic.as_ref())))
    })
}

fn message(panic: &(dyn Any + Send)) -> &str {
    if let Some(text) = panic.downcast_ref::<&str>() {
        text
    } else if let Some(text) = panic.downcast_ref::<String>() {
        text
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    /// Long enough for any machine; reached only when something is wrong.
    const PATIENCE: Duration = Duration::from_secs(30);

    fn no_reset(_: &mut u32) {}

    /// A call that says when it runs and then lasts until it is told to end or is cancelled.
    fn until_told(
        calls: &Calls<u32>,
        running: &mpsc::Sender<()>,
        end: &Mutex<mpsc::Receiver<()>>,
    ) -> Result<(), LlmError> {
        calls.run(no_reset, |engine, cancelled| {
            *engine += 1;
            assert_eq!(*engine, 1, "two calls at once");
            running.send(()).unwrap();
            let end = end.lock().unwrap();
            let r = loop {
                if cancelled() {
                    break Err(LlmError::Cancelled);
                }
                if end.recv_timeout(Duration::from_millis(1)).is_ok() {
                    break Ok(());
                }
            };
            *engine -= 1;
            r
        })
    }

    #[test]
    fn a_second_caller_waits_for_the_first() {
        let calls = Calls::new(0);
        let (running, is_running) = mpsc::channel();
        let (tell, end) = mpsc::channel();
        let end = Mutex::new(end);
        let begun = AtomicUsize::new(0);
        thread::scope(|s| {
            for _ in 0..4 {
                let (running, end, calls, begun) = (running.clone(), &end, &calls, &begun);
                s.spawn(move || {
                    begun.fetch_add(1, Ordering::SeqCst);
                    until_told(calls, &running, end).unwrap();
                });
            }
            for done in 0..4 {
                is_running.recv_timeout(PATIENCE).unwrap();
                // While one runs none of the others does, however long they have been here.
                while begun.load(Ordering::SeqCst) < 4 {
                    thread::yield_now();
                }
                assert!(is_running.try_recv().is_err(), "after {done}");
                tell.send(()).unwrap();
            }
        });
    }

    #[test]
    fn cancelling_ends_the_running_call_and_the_waiting_ones_and_no_later_one() {
        let calls = Calls::new(0);
        let (running, is_running) = mpsc::channel();
        let (tell, end) = mpsc::channel();
        let end = Mutex::new(end);
        thread::scope(|s| {
            let started: Vec<_> = (0..3)
                .map(|_| {
                    let (running, end, calls) = (running.clone(), &end, &calls);
                    s.spawn(move || until_told(calls, &running, end))
                })
                .collect();
            is_running.recv_timeout(PATIENCE).unwrap();
            // All three have their number: one runs, two wait.
            while calls.next.load(Ordering::SeqCst) < 3 {
                thread::yield_now();
            }
            calls.cancel();
            for call in started {
                assert_eq!(call.join().unwrap(), Err(LlmError::Cancelled));
            }
            assert!(is_running.try_recv().is_err(), "a waiting call has run");
        });
        tell.send(()).unwrap();
        assert_eq!(until_told(&calls, &running, &end), Ok(()));
    }

    #[test]
    fn cancelling_when_nothing_runs_is_forgotten() {
        let calls = Calls::new(0);
        calls.cancel();
        calls.cancel();
        let r = calls.run(no_reset, |_, cancelled| Ok(cancelled()));
        assert_eq!(r, Ok(false));
    }

    #[test]
    fn a_call_says_that_it_goes_on_wherever_it_looks_whether_it_is_cancelled() {
        let calls = Calls::new(0);
        let beats = Arc::new(AtomicUsize::new(0));
        let count = beats.clone();
        calls.set_beat(Some(Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
        })));
        let one_call = || {
            calls
                .run(no_reset, |_, cancelled| Ok(cancelled() || cancelled()))
                .unwrap()
        };
        assert!(!one_call());
        // The second look comes within the second.
        assert_eq!(beats.load(Ordering::SeqCst), 1);
        one_call();
        assert_eq!(beats.load(Ordering::SeqCst), 2);
        calls.set_beat(None);
        one_call();
        assert_eq!(beats.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn beats_keep_their_distance() {
        let beats = Arc::new(AtomicUsize::new(0));
        let looks = |every: Duration| {
            let count = beats.clone();
            beats.store(0, Ordering::SeqCst);
            let pulse = Pulse::new(
                Some(Arc::new(move || {
                    count.fetch_add(1, Ordering::SeqCst);
                })),
                every,
            );
            for _ in 0..1_000 {
                pulse.look();
            }
            beats.load(Ordering::SeqCst)
        };
        assert_eq!(looks(Duration::ZERO), 1_000);
        assert_eq!(looks(Duration::from_secs(3_600)), 1);
    }

    #[test]
    fn a_panic_is_an_error_and_the_next_call_finds_the_engine_reset() {
        let calls = Calls::new(5);
        let r: Result<(), _> = calls.run(
            |engine| *engine = 0,
            |engine, _| {
                *engine = 77;
                panic!("lost count");
            },
        );
        assert_eq!(
            r,
            Err(LlmError::Failed {
                reason: "internal error: lost count".to_owned()
            })
        );
        assert_eq!(calls.run(no_reset, |engine, _| Ok(*engine)), Ok(0));
    }

    #[test]
    fn a_call_has_room_on_its_stack_whatever_the_callers_thread_has() {
        fn deep(left: usize) -> usize {
            let room = std::hint::black_box([left as u8; 4096]);
            if left == 0 {
                0
            } else {
                usize::from(room[0] == left as u8) + deep(left - 1)
            }
        }
        let small = thread::Builder::new().stack_size(64 * 1024);
        // 4 MB of stack from a thread with 64 KB.
        let r = small.spawn(|| on_own_thread(|| deep(1_000))).unwrap();
        assert_eq!(r.join().unwrap(), Ok(1_000));
    }
}
