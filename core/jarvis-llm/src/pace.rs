//! Keeps the app's use of the processor under what iOS allows an app in the background.
//!
//! iOS ends an app in the background that uses 48 seconds of processor time within 60, also
//! while it plays audio (`docs/research/iphone/cpu-limit.md`). Jarvis is in the background
//! whenever it works, and a model evaluated at full speed by two threads gets there in 24
//! seconds. So while Jarvis is not in front the engine asks here before every piece of a
//! prompt and every token of a reply, and waits until the piece fits a limit well below that
//! one ([`CpuLimit::STRICT`]).
//!
//! * What counts is measured, not planned: the processor clock of the whole process, so the
//!   rest of the app counts too, and that of the threads that compute, one after the other.
//! * The rest of the app cannot be made to wait. What it uses is measured while the engine is
//!   idle, and room is left for it. Until a second of that has been seen, and when it suddenly
//!   uses more, a window can hold more than the limit by just that. While it uses the limit up
//!   alone, the model waits.
//! * The window moves on across calls and across models: what one step used, the next lacks.
//! * A wait ends at once when the call is cancelled and when Jarvis comes to the front.
//! * Only the moment of a piece is decided here, never its size, so the reply is the same
//!   with and without a limit.
//!
//! Nothing keeps a processor busy while it waits: the call sleeps, and llama.cpp's other
//! threads exist only during a single evaluation.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::types::{CpuLimit, CpuScope, LlmError, Phase, Progress};

/// The longest time between two looks at the clocks during a wait. What was used between two
/// looks further apart than this (between two calls) is taken as spread evenly over the time.
const LOOK: Duration = Duration::from_secs(5);
/// Of the looks during evaluations at most two are kept in this time, so that a quick model
/// does not fill the memory with them.
const CLOSE: Duration = Duration::from_millis(100);
/// Less idle time than this says nothing about what the rest of the app uses ...
const SHORTEST_REST: Duration = Duration::from_secs(1);
/// ... and more is not needed: the last minute of it counts.
const LONGEST_REST: Duration = Duration::from_secs(60);
/// The longest window a limit may have; older looks are forgotten.
const LONGEST_WINDOW: Duration = Duration::from_secs(600);
/// An evaluation of one token costs about as much as this many within a long piece: 5 to 9
/// were measured with models of 0.6 to 4 billion parameters.
const START_TOKENS: u32 = 8;

/// What the pacer reads and how it waits. The tests have a clock of their own.
pub(crate) trait Clock {
    /// The time since some fixed moment.
    fn now(&self) -> Duration;
    /// The processor time the whole process has used, ended threads included.
    fn app(&self) -> Duration;
    /// The processor time the calling thread has used.
    fn thread(&self) -> Duration;
    /// Waits until `changed` is notified or `most` has passed.
    fn wait<'a, T>(
        &self,
        changed: &Condvar,
        guard: MutexGuard<'a, T>,
        most: Duration,
    ) -> MutexGuard<'a, T>;
}

/// One look at the clocks.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// The moment.
    when: Duration,
    /// The use up to then.
    used: Duration,
    /// Nothing was evaluated since the look before, and Jarvis was in the background: the use
    /// since then is that of the rest of the app.
    idle: bool,
}

/// How much processor time had been used at which moments.
#[derive(Debug, Default)]
pub(crate) struct Use {
    /// Moments and uses, both rising.
    looks: VecDeque<Look>,
}

impl Use {
    /// Notes that `used` had been used at the moment `now`.
    fn look(&mut self, now: Duration, used: Duration, idle: bool) {
        if let Some(last) = self.looks.back().copied() {
            if now <= last.when {
                return;
            }
            let before = self
                .looks
                .len()
                .checked_sub(2)
                .and_then(|i| self.looks.get(i));
            if !idle && !last.idle && before.is_some_and(|look| now < look.when + CLOSE) {
                self.looks.pop_back();
            }
            let (gap, more) = (now - last.when, used.saturating_sub(last.used));
            let steps = u32::try_from(gap.as_nanos() / LOOK.as_nanos()).unwrap_or(u32::MAX - 1);
            // No more of them than the longest window needs, and one before it: a night without a
            // call is one long gap.
            let most = u32::try_from(LONGEST_WINDOW.as_nanos() / LOOK.as_nanos()).unwrap_or(1);
            for i in steps.saturating_sub(most + 1) + 1..=steps {
                let share = |of: Duration| (of / (steps + 1)).saturating_mul(i);
                self.looks.push_back(Look {
                    when: last.when + share(gap),
                    used: last.used + share(more),
                    idle,
                });
            }
        }
        self.looks.push_back(Look {
            when: now,
            used,
            idle,
        });
        while self
            .looks
            .get(1)
            .is_some_and(|look| look.when + LONGEST_WINDOW < now)
        {
            self.looks.pop_front();
        }
    }

    /// What the rest of the app uses in `window`, by its use in the last idle time.
    fn rest(&self, window: Duration) -> Duration {
        let (mut time, mut used) = (Duration::ZERO, Duration::ZERO);
        let looks = || self.looks.iter().rev();
        for (b, a) in looks().zip(looks().skip(1)).filter(|(b, _)| b.idle) {
            time += b.when - a.when;
            used += b.used.saturating_sub(a.used);
            if time > LONGEST_REST {
                break;
            }
        }
        if time < SHORTEST_REST {
            return Duration::ZERO;
        }
        used.mul_f64(window.as_secs_f64() / time.as_secs_f64())
    }

    /// The moment from which work of `cost` fits into `limit`, `None` when it does already.
    /// `used` is what has been used up to `now`; what was used before `since`, a moment and
    /// the use up to then, does not count. `rest` is what others will use in a whole window,
    /// whatever is decided here.
    fn fits(
        &self,
        limit: &CpuLimit,
        cost: Duration,
        rest: Duration,
        (now, used): (Duration, Duration),
        since: Option<(Duration, Duration)>,
    ) -> Option<Duration> {
        let (budget, window) = (millis_of(limit.cpu_ms), millis_of(limit.window_ms));
        // Work too large for what the others leave runs when nothing else is in the window: it
        // would otherwise wait for one that never comes. The others never use quite the same,
        // so a tenth stays free for that. An app whose others alone use the limit up has none
        // left for a model, and it does wait.
        let cost = cost.min(budget.saturating_sub(rest) / 10 * 9);
        // Whatever moment the fullest window will begin at: the use since then, this work, and
        // what the others use until that window ends must fit.
        let full = |(when, before): (Duration, Duration)| {
            let until_end = (when + window).saturating_sub(now);
            let others = rest.mul_f64(until_end.as_secs_f64() / window.as_secs_f64());
            used.saturating_sub(before) + cost + others > budget
        };
        // The latest such moment has to leave the window, and with it all before.
        let mut after = now;
        let counted = self
            .looks
            .iter()
            .rev()
            .map(|look| (look.when, look.used))
            .take_while(|look| since.is_none_or(|since| look.0 > since.0));
        for look in counted.chain(since) {
            if full(look) {
                return Some(after + window).filter(|until| *until > now);
            }
            after = look.0;
        }
        None
    }
}

/// What this process has used, one record for all its models: a model opened after another one
/// was closed does not start with an empty window.
#[derive(Debug, Default)]
pub(crate) struct Uses {
    /// The whole app.
    app: Use,
    /// The threads that compute, as if they were one. Each call has a new one, for which iOS
    /// would count from the start again; but if Accelerate may use helpers
    /// ([`ModelOptions::accelerate_spreads`](crate::ModelOptions::accelerate_spreads)), these go
    /// on from call to call, and they are never busier than the thread they help.
    own: Use,
    /// The sum of those threads' clocks.
    own_used: Duration,
}

/// A moment, and what had been used by then.
#[derive(Debug, Clone, Copy)]
struct Moment {
    when: Duration,
    app: Duration,
    own: Duration,
}

/// What the pacer knows about one model.
#[derive(Debug)]
struct State {
    in_front: bool,
    /// Something is being evaluated or prepared: a call runs and is not waiting here, or the
    /// model is being opened.
    busy: bool,
    /// The moment Jarvis last left the front: only what was used later counts.
    since: Option<Moment>,
    limits: Vec<CpuLimit>,
    /// What a token of a long piece costs: the whole app and the thread that computes.
    /// `None` before the first evaluation.
    cost: Option<(Duration, Duration)>,
    progress: Progress,
    /// When the present wait is expected to end.
    until: Option<Duration>,
}

/// One model's pacer. Everything that may be asked or told while a call runs is here, so none
/// of it waits for the call.
#[derive(Debug)]
pub(crate) struct Pacer<C> {
    clock: C,
    uses: Arc<Mutex<Uses>>,
    state: Mutex<State>,
    /// Notified when something a wait depends on has changed.
    changed: Condvar,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // Nothing panics while it holds one of these, and if it did the numbers would still be
    // numbers.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl<C: Clock> Pacer<C> {
    /// A pacer for a model of an app that is in the background until it says otherwise.
    pub fn new(clock: C, uses: Arc<Mutex<Uses>>) -> Self {
        let this = Self {
            state: Mutex::new(State {
                in_front: false,
                busy: true,
                since: None,
                limits: vec![CpuLimit::STRICT],
                cost: None,
                progress: Progress::default(),
                until: None,
            }),
            clock,
            uses,
            changed: Condvar::new(),
        };
        this.look(&lock(&this.state));
        this
    }

    /// Looks at the time and at the use of the whole app. What the computing thread has used is
    /// what it said itself last: no other thread can read its clock.
    fn look(&self, state: &State) -> Moment {
        let (when, app) = (self.clock.now(), self.clock.app());
        let mut uses = lock(&self.uses);
        let own = uses.own_used;
        uses.app.look(when, app, !state.busy && !state.in_front);
        Moment { when, app, own }
    }

    /// Says that the model is open and idle.
    pub fn opened(&self) {
        let mut state = lock(&self.state);
        self.look(&state);
        state.busy = false;
    }

    /// Whether Jarvis is on the screen: no limit then, and what is used there does not count
    /// afterwards.
    pub fn set_in_front(&self, in_front: bool) {
        let mut state = lock(&self.state);
        let now = self.look(&state);
        if state.in_front && !in_front {
            state.since = Some(now);
        }
        state.in_front = in_front;
        self.changed.notify_all();
    }

    /// The limits to keep while Jarvis is in the background, all of them at once.
    pub fn set_limits(&self, limits: &[CpuLimit]) -> Result<(), LlmError> {
        for limit in limits {
            let window = millis_of(limit.window_ms);
            if limit.cpu_ms == 0 || window.is_zero() || window > LONGEST_WINDOW {
                return Err(LlmError::Unsupported {
                    reason: format!(
                        "{} ms of processor time in {} ms; both must be above 0, and the \
                         window at most {} ms",
                        limit.cpu_ms,
                        limit.window_ms,
                        LONGEST_WINDOW.as_millis()
                    ),
                });
            }
        }
        lock(&self.state).limits = limits.to_vec();
        self.changed.notify_all();
        Ok(())
    }

    /// Wakes a wait, for a caller that has just cancelled the call.
    pub fn wake(&self) {
        // With the lock held a wait has either not looked yet whether it is cancelled, or is
        // already waiting to be woken.
        let _state = lock(&self.state);
        self.changed.notify_all();
    }

    /// How far the running call is.
    pub fn progress(&self) -> Progress {
        let state = lock(&self.state);
        Progress {
            waiting_ms: state
                .until
                .map(|until| millis(until.saturating_sub(self.clock.now()))),
            ..state.progress
        }
    }

    /// What a call asks while it runs. Made on the thread the call runs on.
    pub fn call<'a>(&'a self, cancelled: &'a dyn Fn() -> bool) -> Call<'a, C> {
        let mut state = lock(&self.state);
        let start = self.look(&state);
        state.busy = true;
        drop(state);
        Call {
            pacer: self,
            cancelled,
            start,
            thread: Cell::new(self.clock.thread()),
            begun: Cell::new(start),
            waited: Cell::new(Duration::ZERO),
        }
    }
}

/// What the engine asks and tells between two evaluations.
pub(crate) trait Control {
    /// Whether the call has been cancelled.
    fn cancelled(&self) -> bool;
    /// Says what the call is about to do.
    fn begins(&self, phase: Phase, prompt: usize, reused: usize);
    /// Waits until `tokens` more may be evaluated. The error is `Cancelled`.
    fn before(&self, tokens: usize) -> Result<(), LlmError>;
    /// Says that they have been.
    fn after(&self, tokens: usize);
    /// How long this call has waited.
    fn waited(&self) -> Duration;
}

/// One call's side of the pacer.
pub(crate) struct Call<'a, C: Clock> {
    pacer: &'a Pacer<C>,
    cancelled: &'a dyn Fn() -> bool,
    start: Moment,
    /// This thread's clock at the last look.
    thread: Cell<Duration>,
    /// When the present evaluation began.
    begun: Cell<Moment>,
    waited: Cell<Duration>,
}

impl<C: Clock> Control for Call<'_, C> {
    fn cancelled(&self) -> bool {
        (self.cancelled)()
    }

    fn begins(&self, phase: Phase, prompt: usize, reused: usize) {
        let mut state = lock(&self.pacer.state);
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        state.progress = Progress {
            phase,
            prompt_tokens: count(prompt),
            prompt_tokens_done: count(reused),
            waited_ms: millis(self.waited.get()),
            ..Progress::default()
        };
    }

    fn before(&self, tokens: usize) -> Result<(), LlmError> {
        let mut state = lock(&self.pacer.state);
        let started = self.pacer.clock.now();
        let before = self.waited.get();
        let result = loop {
            let now = self.look(&state);
            self.begun.set(now);
            if state.until.is_some() {
                self.waited.set(before + now.when.saturating_sub(started));
                state.progress.waited_ms = millis(self.waited.get());
            }
            if (self.cancelled)() {
                break Err(LlmError::Cancelled);
            }
            if state.in_front {
                break Ok(());
            }
            state.until = self.fits(&state, tokens, now);
            let Some(until) = state.until else {
                break Ok(());
            };
            let most = (until - now.when).min(LOOK);
            state.busy = false;
            state = self.pacer.clock.wait(&self.pacer.changed, state, most);
        };
        state.until = None;
        state.busy = true;
        result
    }

    fn after(&self, tokens: usize) {
        let mut state = lock(&self.pacer.state);
        let (now, begun) = (self.look(&state), self.begun.get());
        let tokens = u32::try_from(tokens).unwrap_or(u32::MAX);
        let each = |now: Duration, then: Duration| now.saturating_sub(then) / units(tokens);
        let (app, own) = (each(now.app, begun.app), each(now.own, begun.own));
        // Dearer than before counts at once, cheaper by half: a piece that costs more than
        // expected is what must not happen.
        state.cost = Some(match state.cost {
            Some((a, o)) => (app.max((a + app) / 2), own.max((o + own) / 2)),
            None => (app, own),
        });
        let progress = &mut state.progress;
        match progress.phase {
            Phase::Prompt => progress.prompt_tokens_done += tokens,
            Phase::Reply => progress.reply_tokens += tokens,
            Phase::Idle => {}
        }
    }

    fn waited(&self) -> Duration {
        self.waited.get()
    }
}

impl<C: Clock> Call<'_, C> {
    /// As [`Pacer::look`], with this thread's own clock.
    fn look(&self, state: &State) -> Moment {
        let now = self.pacer.look(state);
        let thread = self.pacer.clock.thread();
        let mut uses = lock(&self.pacer.uses);
        uses.own_used += thread.saturating_sub(self.thread.replace(thread));
        let own = uses.own_used;
        uses.own.look(now.when, own, false);
        Moment { own, ..now }
    }

    /// From when on an evaluation of `tokens` fits every limit; `None` when it does now.
    fn fits(&self, state: &State, tokens: usize, now: Moment) -> Option<Duration> {
        let units = units(u32::try_from(tokens).unwrap_or(u32::MAX));
        let uses = lock(&self.pacer.uses);
        // A call that goes on into the background takes its thread along, with all it used.
        let own_since = state.since.map(|since| {
            if self.start.when < since.when {
                self.start
            } else {
                since
            }
        });
        let one = |limit: &CpuLimit| {
            // Before anything was measured, a quarter of the limit. Afterwards a quarter more
            // than measured, because no two evaluations cost the same.
            let unknown = millis_of(limit.cpu_ms) / 4;
            let more = |each: Duration| each.saturating_mul(units) / 4 * 5;
            let (app, own) = state
                .cost
                .map_or((unknown, unknown), |c| (more(c.0), more(c.1)));
            // The threads that compute count whatever the scope.
            let since = own_since.map(|m| (m.when, m.own));
            let own = uses
                .own
                .fits(limit, own, Duration::ZERO, (now.when, now.own), since);
            let app = match limit.scope {
                CpuScope::App => {
                    let rest = uses.app.rest(millis_of(limit.window_ms));
                    let since = state.since.map(|m| (m.when, m.app));
                    uses.app.fits(limit, app, rest, (now.when, now.app), since)
                }
                CpuScope::Thread => None,
            };
            own.max(app)
        };
        state.limits.iter().filter_map(one).max()
    }
}

impl<C: Clock> Drop for Call<'_, C> {
    fn drop(&mut self) {
        let mut state = lock(&self.pacer.state);
        self.look(&state);
        state.busy = false;
        state.progress = Progress::default();
    }
}

/// The cost of evaluating `tokens` in one go, in tokens of a long piece.
fn units(tokens: u32) -> u32 {
    tokens.saturating_add(START_TOKENS)
}

fn millis_of(ms: u32) -> Duration {
    Duration::from_millis(ms.into())
}

/// Whole milliseconds.
pub(crate) fn millis(time: Duration) -> u64 {
    u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    const fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    /// Clocks that the test moves: by work, by time passing and by waiting, which takes no
    /// time here.
    #[derive(Clone, Default)]
    struct Hand(Arc<Mutex<Times>>);

    #[derive(Default)]
    struct Times {
        now: Duration,
        app: Duration,
        thread: Duration,
        /// Thousandths of a processor that the rest of the app uses all the time.
        rest: u32,
        /// Every moment something changed at, with the use of the app and of the thread.
        trace: Vec<(Duration, Duration, Duration)>,
        /// How long each wait was.
        waits: Vec<Duration>,
    }

    impl Hand {
        /// Time passes while the call's thread uses `thread` and others `threads`.
        fn pass(&self, time: Duration, thread: Duration, threads: Duration) {
            let t = &mut *lock(&self.0);
            if t.trace.is_empty() {
                t.trace.push((t.now, t.app, t.thread));
            }
            t.now += time;
            t.app += thread + threads + time * t.rest / 1_000;
            t.thread += thread;
            t.trace.push((t.now, t.app, t.thread));
        }

        /// Two threads at full speed for `cpu` in all.
        fn work(&self, cpu: Duration) {
            self.pass(cpu / 2, cpu / 2, cpu / 2);
        }

        fn waited(&self) -> Duration {
            lock(&self.0).waits.iter().sum()
        }

        /// The most of the app and of the thread that any window of this length has seen.
        fn most(&self, window: Duration) -> (Duration, Duration) {
            let trace = &lock(&self.0).trace;
            // Use rises evenly between two entries, so the fullest window begins or ends at
            // one of them.
            let at = |moment: Duration| {
                let after = trace.partition_point(|e| e.0 < moment);
                let Some(b) = trace.get(after) else {
                    return trace.last().map(|e| (e.1, e.2)).unwrap();
                };
                let a = trace[after.saturating_sub(1)];
                let part = (moment.saturating_sub(a.0)).as_secs_f64()
                    / (b.0 - a.0).as_secs_f64().max(1e-9);
                let mix = |x: Duration, y: Duration| x + (y - x).mul_f64(part.clamp(0.0, 1.0));
                (mix(a.1, b.1), mix(a.2, b.2))
            };
            let mut most = (Duration::ZERO, Duration::ZERO);
            for (moment, _, _) in trace {
                for end in [*moment, *moment + window] {
                    let (from, to) = (at(end.saturating_sub(window)), at(end));
                    most.0 = most.0.max(to.0 - from.0);
                    most.1 = most.1.max(to.1 - from.1);
                }
            }
            most
        }
    }

    impl Clock for Hand {
        fn now(&self) -> Duration {
            lock(&self.0).now
        }
        fn app(&self) -> Duration {
            lock(&self.0).app
        }
        fn thread(&self) -> Duration {
            lock(&self.0).thread
        }
        fn wait<'a, T>(
            &self,
            _: &Condvar,
            guard: MutexGuard<'a, T>,
            most: Duration,
        ) -> MutexGuard<'a, T> {
            self.pass(most, Duration::ZERO, Duration::ZERO);
            lock(&self.0).waits.push(most);
            guard
        }
    }

    const NEVER: &dyn Fn() -> bool = &|| false;

    fn pacer(clock: &Hand) -> Pacer<Hand> {
        let pacer = Pacer::new(clock.clone(), Arc::default());
        pacer.opened();
        pacer
    }

    fn limit(scope: CpuScope, cpu: u32, window: u32) -> CpuLimit {
        CpuLimit {
            scope,
            cpu_ms: cpu * 1_000,
            window_ms: window * 1_000,
        }
    }

    /// Evaluates pieces of 128 tokens that cost `each`.
    fn pieces(call: &Call<'_, Hand>, clock: &Hand, count: usize, each: Duration) {
        for _ in 0..count {
            call.before(128).unwrap();
            clock.work(each);
            call.after(128);
        }
    }

    /// Numbers without a pattern, the same in every run.
    struct Chance(u64);

    impl Chance {
        /// A number from `from` up to and not `to`.
        fn pick(&mut self, from: u64, to: u64) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            from + (self.0 >> 33) % (to - from)
        }
    }

    #[test]
    fn a_gap_is_filled_evenly_and_only_as_far_back_as_is_remembered() {
        let mut uses = Use::default();
        let seen = |uses: &Use| -> Vec<_> {
            let look = |l: &Look| (l.when.as_secs(), l.used.as_secs(), l.idle);
            uses.looks.iter().map(look).collect()
        };
        uses.look(s(100), s(10), false);
        uses.look(s(103), s(11), false);
        uses.look(s(115), s(17), true);
        let filled = [
            (100, 10, false),
            (103, 11, false),
            (107, 13, true),
            (111, 15, true),
            (115, 17, true),
        ];
        assert_eq!(seen(&uses), filled);
        // The clock stands still, or runs back: nothing new.
        uses.look(s(115), s(18), true);
        uses.look(s(90), s(18), true);
        assert_eq!(seen(&uses), filled);

        // A day later, a tenth of a processor all the time.
        let now = s(115 + 86_400);
        uses.look(now, s(17 + 8_640), true);
        let looks = &uses.looks;
        assert!(looks.len() <= 123, "{}", looks.len());
        for (a, b) in looks.iter().zip(looks.iter().skip(1)) {
            let (time, used) = (b.when - a.when, b.used - a.used);
            assert!(time <= LOOK && b.idle);
            assert!((used.as_secs_f64() / time.as_secs_f64() - 0.1).abs() < 1e-3);
        }
        // One look is as old as the longest window or older, and only one.
        assert!(looks[0].when + LONGEST_WINDOW <= now);
        assert!(looks[1].when + LONGEST_WINDOW >= now);
    }

    /// A quick model looks thousands of times a second. What it used between two pauses is
    /// kept in few looks, and every pause in full, however short.
    #[test]
    fn many_looks_take_little_memory_and_no_pause_is_lost() {
        let mut uses = Use::default();
        let ms = Duration::from_millis;
        let (mut now, mut used) = (ms(0), ms(0));
        uses.look(now, used, false);
        for i in 0..40_000 {
            (now, used) = (now + ms(1), used + ms(2));
            uses.look(now, used, false);
            // Now and then 7 ms of rest, with a seventh of a processor used.
            if i % 100 == 0 {
                (now, used) = (now + ms(7), used + ms(1));
                uses.look(now, used, true);
            }
        }
        let looks = &uses.looks;
        // 400 pauses with a look at their beginning and one at their end, and for the 40
        // seconds between them two looks in every tenth of a second.
        assert!(looks.len() < 2 * 400 + 2 * 400, "{}", looks.len());
        assert_eq!(looks.iter().filter(|l| l.idle).count(), 400);
        let rest = uses.rest(s(60)).as_secs_f64();
        assert!((rest - 60.0 / 7.0).abs() < 0.01, "{rest}");
    }

    #[test]
    fn the_rest_of_the_apps_use_is_that_of_the_last_idle_minute() {
        let mut uses = Use::default();
        uses.look(s(0), s(0), false);
        // Less than a second says nothing, and what was used while the engine worked is not
        // the rest's.
        uses.look(s(10), s(20), false);
        uses.look(Duration::from_millis(10_999), s(21), true);
        assert_eq!(uses.rest(s(60)), Duration::ZERO);
        // A second in all, half of a processor.
        let mut uses = Use::default();
        uses.look(s(10), s(20), false);
        uses.look(s(11), Duration::from_millis(20_500), true);
        assert_eq!(uses.rest(s(60)), s(30));
        // Ten minutes of heavy use, some work, and then two minutes that used little: they are
        // all that counts.
        uses.look(s(611), s(620), true);
        uses.look(s(620), s(640), false);
        uses.look(s(740), s(652), true);
        let rest = uses.rest(s(60)).as_secs_f64();
        assert!((rest - 6.0).abs() < 1e-3, "{rest}");
    }

    #[test]
    fn work_may_fill_the_limit_to_the_last_millisecond() {
        let mut uses = Use::default();
        uses.look(s(0), s(0), false);
        uses.look(s(4), s(20), false);
        let (limit, now) = (limit(CpuScope::App, 30, 60), (s(4), s(20)));
        let from = |cost, since| uses.fits(&limit, cost, Duration::ZERO, now, since);
        assert_eq!(from(s(10), None), None);
        // With one more the first look has to leave the window. That is enough: nothing was
        // used after the second.
        let more = s(10) + Duration::from_millis(1);
        assert_eq!(from(more, None), Some(s(64)));
        // What was used before counting began does not matter.
        assert_eq!(from(more, Some(now)), None);
    }

    /// Calls of every kind, with pauses, work of the app's own and evaluations that never
    /// cost the same: no window of the trace, wherever it begins, holds more than the limit.
    #[test]
    fn no_window_holds_more_than_the_limit() {
        for seed in 0..60 {
            let mut chance = Chance(seed);
            let clock = Hand::default();
            let pacer = pacer(&clock);
            let (cpu, window) = [(30, 60), (7, 15), (20, 100)][seed as usize % 3];
            let scope = [CpuScope::App, CpuScope::Thread][seed as usize / 3 % 2];
            let limit = limit(scope, cpu, window);
            pacer.set_limits(&[limit]).unwrap();
            // Of a processor for the rest of the app, and a moment without a call to see it.
            lock(&clock.0).rest = chance.pick(0, 80) as u32;
            clock.pass(s(3), Duration::ZERO, Duration::ZERO);
            // The dearest piece costs a sixth of the limit, plus or minus a tenth.
            let token = Duration::from_millis(chance.pick(1, 1_000 * u64::from(cpu) / 6 / 136));
            let evaluate = |call: &Call<'_, Hand>, chance: &mut Chance, tokens: usize| {
                call.before(tokens).unwrap();
                let noise = chance.pick(90, 111) as u32;
                clock.work(token * units(tokens as u32) * noise / 100);
                call.after(tokens);
            };
            for _ in 0..12 {
                let call = pacer.call(NEVER);
                for _ in 0..chance.pick(0, 12) {
                    evaluate(&call, &mut chance, 128);
                }
                evaluate(&call, &mut chance, 41);
                for _ in 0..chance.pick(5, 60) {
                    evaluate(&call, &mut chance, 1);
                }
                drop(call);
                clock.pass(s(chance.pick(0, 90)), Duration::ZERO, Duration::ZERO);
            }
            let (app, thread) = clock.most(s(window.into()));
            let counted = match scope {
                CpuScope::App => app,
                CpuScope::Thread => thread,
            };
            assert!(
                counted <= s(cpu.into()),
                "seed {seed}: {counted:?}, {limit:?}"
            );
        }
    }

    /// The other side of it: what the limit allows is used.
    #[test]
    fn most_of_the_limit_is_used() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pieces(&pacer.call(NEVER), &clock, 200, s(2));
        let t = lock(&clock.0);
        let rate = t.app.as_secs_f64() / t.now.as_secs_f64();
        assert!(rate > 0.8 * 30.0 / 60.0, "{rate} of a processor");
        // Work and waiting come in long stretches: a wait is no longer than the longest time
        // between two looks, and there are few of them.
        assert!(t.waits.iter().all(|w| *w <= LOOK));
        assert!(t.waits.len() < 200, "{} waits", t.waits.len());
    }

    #[test]
    fn in_front_nothing_waits_and_nothing_counts_afterwards() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pacer.set_in_front(true);
        pieces(&pacer.call(NEVER), &clock, 100, s(2));
        assert_eq!(clock.waited(), Duration::ZERO);

        pacer.set_in_front(false);
        // The first 28 seconds are free, whatever was used in front.
        let call = pacer.call(NEVER);
        pieces(&call, &clock, 14, s(2));
        assert_eq!(clock.waited(), Duration::ZERO);
        pieces(&call, &clock, 2, s(2));
        assert!(clock.waited() > s(40), "{:?}", clock.waited());
        // Telling it again changes nothing.
        let waited = clock.waited();
        pacer.set_in_front(false);
        pieces(&call, &clock, 14, s(2));
        assert!(clock.waited() > waited);
    }

    /// iOS counts a thread's use whether or not the app was in front meanwhile.
    #[test]
    fn a_call_that_goes_on_into_the_background_takes_its_threads_use_along() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pacer.set_in_front(true);
        let call = pacer.call(NEVER);
        // 28 of the thread's own seconds.
        pieces(&call, &clock, 28, s(2));
        pacer.set_in_front(false);
        pieces(&call, &clock, 2, s(2));
        assert!(clock.waited() > s(30), "{:?}", clock.waited());
        let (_, thread) = clock.most(s(60));
        assert!(thread <= s(30), "{thread:?}");
    }

    #[test]
    fn what_one_call_used_the_next_lacks_and_so_does_another_model() {
        let clock = Hand::default();
        let uses = Arc::<Mutex<Uses>>::default();
        let first = Pacer::new(clock.clone(), Arc::clone(&uses));
        for _ in 0..2 {
            pieces(&first.call(NEVER), &clock, 7, s(2));
        }
        assert_eq!(clock.waited(), Duration::ZERO);
        drop(first);
        let second = Pacer::new(clock.clone(), uses);
        pieces(&second.call(NEVER), &clock, 3, s(2));
        assert!(clock.waited() > s(40), "{:?}", clock.waited());
        assert!(clock.most(s(60)).0 <= s(30));
    }

    /// A model that has not evaluated anything yet is taken to need a quarter of the limit.
    #[test]
    fn the_first_piece_of_a_model_needs_a_quarter_of_the_limit_free() {
        for (used, waits) in [(22, false), (23, true)] {
            let clock = Hand::default();
            let pacer = pacer(&clock);
            let first = pacer.call(NEVER);
            clock.work(s(used));
            drop(first);
            let call = pacer.call(NEVER);
            assert!(!call.cancelled());
            call.before(1).unwrap();
            assert_eq!(clock.waited() > Duration::ZERO, waits, "after {used} s");
        }
    }

    /// What an evaluation will cost is told from the last ones by the number of its tokens.
    #[test]
    fn a_token_fits_where_a_long_piece_does_not() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        let call = pacer.call(NEVER);
        // 28 of the 30 seconds, for 14 pieces: no other fits, but ten single tokens do.
        pieces(&call, &clock, 14, s(2));
        for _ in 0..10 {
            call.before(1).unwrap();
            clock.work(s(2) * units(1) / units(128));
            call.after(1);
        }
        assert_eq!(clock.waited(), Duration::ZERO);
        call.before(128).unwrap();
        assert!(clock.waited() > s(40), "{:?}", clock.waited());
    }

    /// Counted by thread, all calls count as if one thread computed them, and only that: two
    /// threads may then use twice the limit, and the rest of the app does not matter.
    #[test]
    fn counted_by_thread_only_the_computing_thread_counts_over_all_calls() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        lock(&clock.0).rest = 900;
        pacer
            .set_limits(&[limit(CpuScope::Thread, 30, 60)])
            .unwrap();
        // 28 seconds of the thread, 56 of both.
        for _ in 0..2 {
            pieces(&pacer.call(NEVER), &clock, 7, s(4));
        }
        assert_eq!(clock.waited(), Duration::ZERO);
        pieces(&pacer.call(NEVER), &clock, 20, s(4));
        let (app, thread) = clock.most(s(60));
        assert!(thread <= s(30) && app > s(90), "{thread:?} {app:?}");
    }

    #[test]
    fn several_limits_hold_at_once_and_none_means_no_waiting() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pacer
            .set_limits(&[limit(CpuScope::App, 30, 60), limit(CpuScope::Thread, 7, 15)])
            .unwrap();
        pieces(&pacer.call(NEVER), &clock, 60, s(1));
        assert!(clock.most(s(60)).0 <= s(30));
        assert!(clock.most(s(15)).1 <= s(7));

        pacer.set_limits(&[]).unwrap();
        let waited = clock.waited();
        pieces(&pacer.call(NEVER), &clock, 60, s(1));
        assert_eq!(clock.waited(), waited);
    }

    /// Work that can never fit must not wait for ever: the app always uses a little, and never
    /// the same.
    #[test]
    fn a_piece_larger_than_the_limit_runs_when_nothing_else_is_in_the_window() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pacer.set_limits(&[limit(CpuScope::App, 5, 60)]).unwrap();
        let chance = Cell::new(1);
        let uneven = || {
            // Asked at every look: the rest of the app uses 1 to 5 hundredths until the next.
            let mut numbers = Chance(chance.get());
            lock(&clock.0).rest = numbers.pick(10, 50) as u32;
            chance.set(numbers.0);
            false
        };
        pieces(&pacer.call(&uneven), &clock, 5, s(8));
        let t = lock(&clock.0);
        assert!(t.now > s(4 * 60) && t.now < s(5 * 80), "{:?}", t.now);
    }

    /// Work that takes most of the limit does fit, once the window is empty enough, and then
    /// the limit holds.
    #[test]
    fn a_large_piece_waits_until_all_of_it_fits() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        pieces(&pacer.call(NEVER), &clock, 6, s(20));
        let (most, _) = clock.most(s(60));
        assert!(most <= s(30), "{most:?}");
    }

    /// What the rest of the app uses is seen while the engine is idle, and left to it.
    #[test]
    fn the_rest_of_the_app_has_its_share() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        // Of every 30 seconds 12 are gone already.
        lock(&clock.0).rest = 200;
        clock.pass(s(5), Duration::ZERO, Duration::ZERO);
        pieces(&pacer.call(NEVER), &clock, 60, s(1));
        let (most, _) = clock.most(s(60));
        assert!(most > s(27) && most <= s(30), "{most:?}");
        // An app that leaves nothing gets no model on top, for as long as that lasts.
        lock(&clock.0).rest = 550;
        clock.pass(s(600), Duration::ZERO, Duration::ZERO);
        let given_up = clock.now() + s(1_800);
        let calms_down = clock.now() + s(900);
        let watch = || {
            if clock.now() > calms_down {
                lock(&clock.0).rest = 200;
            }
            clock.now() > given_up
        };
        let call = pacer.call(&watch);
        call.before(1).unwrap();
        assert!(clock.now() > calms_down);
        lock(&clock.0).rest = 550;
        clock.pass(s(600), Duration::ZERO, Duration::ZERO);
        let never = || clock.now() > given_up + s(1_800);
        assert_eq!(pacer.call(&never).before(1), Err(LlmError::Cancelled));
    }

    /// Until it has been seen, it comes on top.
    #[test]
    fn what_the_rest_uses_is_unknown_at_first() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        lock(&clock.0).rest = 100;
        pieces(&pacer.call(NEVER), &clock, 100, s(1));
        let first = clock.most(s(60)).0;
        assert!(first > s(30) && first <= s(30 + 6), "{first:?}");
        lock(&clock.0).trace.clear();
        pieces(&pacer.call(NEVER), &clock, 100, s(1));
        let later = clock.most(s(60)).0;
        assert!(later <= s(30), "{later:?}");
    }

    #[test]
    fn a_long_pause_is_taken_as_evenly_used() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        // A tenth of a processor for an hour: 6 seconds in the last minute, not 360.
        lock(&clock.0).rest = 100;
        clock.pass(s(3_600), Duration::ZERO, Duration::ZERO);
        let call = pacer.call(NEVER);
        pieces(&call, &clock, 9, s(2));
        assert_eq!(clock.waited(), Duration::ZERO);
        pieces(&call, &clock, 4, s(2));
        assert!(clock.waited() > s(30));
        // The hour left no more looks behind than the longest window needs.
        let looks = lock(&pacer.uses).app.looks.len() as u64;
        assert!(
            looks < 2 * LONGEST_WINDOW.as_secs() / LOOK.as_secs(),
            "{looks}"
        );
    }

    #[test]
    fn a_wait_tells_how_far_the_call_is_and_how_long_it_will_take() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        assert_eq!(pacer.progress(), Progress::default());
        let call = pacer.call(NEVER);
        call.begins(Phase::Prompt, 2_000, 80);
        pieces(&call, &clock, 14, s(2));
        let working = Progress {
            phase: Phase::Prompt,
            prompt_tokens: 2_000,
            prompt_tokens_done: 80 + 14 * 128,
            ..Progress::default()
        };
        assert_eq!(pacer.progress(), working);
        pieces(&call, &clock, 1, s(2));
        let after = pacer.progress();
        // Not longer than needed: 28 seconds were used in the first 14, and the next piece may
        // need 2.5. So the first piece has to leave the window, which ends with second 61.
        assert_eq!(after.waited_ms, 47_000);
        assert_eq!(after.waited_ms, millis(clock.waited()));
        assert_eq!(after.waiting_ms, None);
        assert_eq!(call.waited(), clock.waited());

        call.begins(Phase::Reply, 2_000, 2_000);
        call.before(1).unwrap();
        call.after(1);
        let reply = pacer.progress();
        assert_eq!((reply.phase, reply.reply_tokens), (Phase::Reply, 1));
        assert_eq!(reply.prompt_tokens_done, 2_000);
        assert!(reply.waited_ms >= after.waited_ms);
        drop(call);
        assert_eq!(pacer.progress(), Progress::default());
    }

    #[test]
    fn limits_that_cannot_be_kept_are_refused_and_change_nothing() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        for (cpu_ms, window_ms) in [(0, 60_000), (30_000, 0), (30_000, 600_001)] {
            let r = pacer.set_limits(&[
                CpuLimit::STRICT,
                CpuLimit {
                    scope: CpuScope::App,
                    cpu_ms,
                    window_ms,
                },
            ]);
            assert!(matches!(r, Err(LlmError::Unsupported { .. })), "{r:?}");
            assert_eq!(lock(&pacer.state).limits, [CpuLimit::STRICT]);
        }
        let longest = limit(CpuScope::App, 1, 600);
        pacer.set_limits(&[longest]).unwrap();
        assert_eq!(lock(&pacer.state).limits, [longest]);
    }

    /// A clock whose waits last until something wakes them, and that says when one begins.
    struct Stuck {
        waiting: mpsc::Sender<()>,
    }

    /// Reached only when something is wrong.
    const PATIENCE: Duration = Duration::from_secs(60);

    impl Clock for Stuck {
        fn now(&self) -> Duration {
            s(1)
        }
        fn app(&self) -> Duration {
            s(1_000)
        }
        fn thread(&self) -> Duration {
            Duration::ZERO
        }
        fn wait<'a, T>(
            &self,
            changed: &Condvar,
            guard: MutexGuard<'a, T>,
            _: Duration,
        ) -> MutexGuard<'a, T> {
            // Sent with the lock held: whoever hears it and then wants the lock gets it when
            // the wait has begun.
            self.waiting.send(()).unwrap();
            let (guard, timeout) = changed.wait_timeout(guard, PATIENCE).unwrap();
            assert!(!timeout.timed_out(), "nothing woke the wait");
            guard
        }
    }

    /// Runs a call that has to wait and `wake` as soon as it does; returns how it ended.
    fn woken(wake: impl FnOnce(&Pacer<Stuck>, &AtomicBool)) -> Result<(), LlmError> {
        let (waiting, is_waiting) = mpsc::channel();
        // Everything there is was used before the first look, a moment ago.
        let mut uses = Uses::default();
        uses.app.look(Duration::ZERO, Duration::ZERO, false);
        let pacer = Pacer::new(Stuck { waiting }, Arc::new(Mutex::new(uses)));
        let cancelled = AtomicBool::new(false);
        thread::scope(|scope| {
            let call = scope.spawn(|| {
                let asked = || cancelled.load(Ordering::SeqCst);
                let call = pacer.call(&asked);
                call.before(128)
            });
            is_waiting.recv_timeout(PATIENCE).unwrap();
            let told = pacer.progress();
            assert!(told.waiting_ms.is_some_and(|ms| ms > 0), "{told:?}");
            wake(&pacer, &cancelled);
            call.join().unwrap()
        })
    }

    #[test]
    fn a_cancelled_call_says_so_and_evaluates_nothing_more() {
        let clock = Hand::default();
        let pacer = pacer(&clock);
        let cancelled = Cell::new(false);
        let asked = || cancelled.get();
        let call = pacer.call(&asked);
        assert!(!call.cancelled());
        call.before(1).unwrap();
        cancelled.set(true);
        assert!(call.cancelled());
        assert_eq!(call.before(1), Err(LlmError::Cancelled));
    }

    #[test]
    fn cancelling_ends_a_wait_at_once() {
        let ended = woken(|pacer, cancelled| {
            cancelled.store(true, Ordering::SeqCst);
            pacer.wake();
        });
        assert_eq!(ended, Err(LlmError::Cancelled));
    }

    #[test]
    fn coming_to_the_front_or_a_wider_limit_ends_a_wait_at_once() {
        assert_eq!(woken(|pacer, _| pacer.set_in_front(true)), Ok(()));
        assert_eq!(woken(|pacer, _| pacer.set_limits(&[]).unwrap()), Ok(()));
    }
}
