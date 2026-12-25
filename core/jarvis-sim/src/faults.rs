//! Deterministic fault injection for the simulated phone: locks, unreadable screens, dropped
//! and cut-off keystrokes, answers that never come.
//!
//! Everything is keyed to counters or the simulated clock, never to randomness, so a run
//! with the same faults replays exactly.

use jarvis_proto::RiskCategory;
use serde::{Deserialize, Serialize};

/// One time the phone locks.
///
/// Exactly one trigger should be set; when several are, the first to fire wins (and the
/// others are ignored for this lock).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct LockSpec {
    /// Lock just before the n-th runner command (0-based, counting every command the
    /// phone receives, refused ones included): the runner refuses it as `device_locked`.
    pub before_act: Option<usize>,
    /// Lock once the simulated clock reaches this time; the agent finds out from its next
    /// observation or command.
    pub at_ms: Option<u64>,
    /// Lock instead of answering the n-th effect (0-based): the shell reports
    /// `Event::DeviceLocked` (the lock notification arrived while the effect was pending).
    pub at_effect: Option<usize>,
    /// Lock instead of answering the first question about this risk (not one about where
    /// something read may go), whatever came before it: a model takes its own number of steps
    /// to get there.
    pub at_confirm: Option<RiskCategory>,
    /// The owner unlocks this long after the lock; `None` leaves the phone locked.
    pub unlock_after_ms: Option<u64>,
}

/// Observations that fail (`Event::ObserveFailed`), counted over unlocked observations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ObserveFault {
    /// Observations that succeed before the failures start.
    pub after: usize,
    /// Failures in a row.
    pub times: usize,
}

/// Typing that loses characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct DropChars {
    /// Drop every n-th character (1-based positions n, 2n, ...); values below 2 drop every
    /// second character.
    pub every: usize,
    /// How many `TypeText` commands are affected (the first ones).
    pub times: usize,
}

impl DropChars {
    /// `text` with every `every`-th character removed.
    pub fn apply(&self, text: &str) -> String {
        let n = self.every.max(2);
        text.chars()
            .enumerate()
            .filter(|(i, _)| (i + 1) % n != 0)
            .map(|(_, c)| c)
            .collect()
    }
}

/// Typing that stops after its first characters and reports success, as text entry on a real
/// phone is known to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CutTyping {
    /// Characters that arrive.
    pub after: usize,
    /// How many `TypeText` commands are affected (the first ones).
    pub times: usize,
}

/// How long the shell waits for the runner's answer to one command before it reports that
/// nobody knows what became of it.
pub const ANSWER_TIMEOUT_MS: u64 = 16_000;

/// A runner command whose answer does not come within [`ANSWER_TIMEOUT_MS`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct NoAnswer {
    /// The n-th runner command (0-based, counted as in [`LockSpec::before_act`]).
    pub act: usize,
    /// The phone carries it out this long after it was sent: within the time-out (only the
    /// answer was late) or after it (the runner hung). `None`: it never does.
    pub done_after_ms: Option<u64>,
}

/// Stale-screen guard: the screen changes while the model thinks (between the observation
/// a plan is made on and the plan's first command).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ScreenChange {
    /// During the n-th model call (0-based).
    pub during_infer: usize,
    /// The app in front shows this alert of its definition (a sheet or banner over the
    /// page).
    pub alert: Option<String>,
    /// The app goes to the background: the home screen comes to the front.
    pub home: bool,
    /// A notification banner comes down over the app and stays this long, in milliseconds.
    pub banner_ms: Option<u64>,
}

/// A word the keyboard replaces with another one when the agent types it (a wrong
/// autocorrection), once.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoCorrect {
    /// The word as typed.
    pub from: String,
    /// What the keyboard makes of it.
    pub to: String,
}

/// All faults of one run.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Faults {
    /// Locks, in any order.
    pub locks: Vec<LockSpec>,
    /// Failing observations.
    pub observe_fail: Option<ObserveFault>,
    /// Dropped characters.
    pub drop_chars: Option<DropChars>,
    /// Typing that stops after a few characters.
    pub cut_typing: Option<CutTyping>,
    /// Commands without an answer.
    pub no_answer: Vec<NoAnswer>,
    /// Screens that change while the model thinks.
    pub screen_changes: Vec<ScreenChange>,
    /// Wrong autocorrections.
    pub autocorrect: Vec<AutoCorrect>,
    /// How often the simulated shell's timer fires while waiting for an unlock
    /// (milliseconds; 0 means 60 s).
    pub unlock_poll_ms: u64,
}

impl Faults {
    /// Whether nothing is injected.
    pub fn is_empty(&self) -> bool {
        self.locks.is_empty()
            && self.observe_fail.is_none()
            && self.drop_chars.is_none()
            && self.cut_typing.is_none()
            && self.no_answer.is_empty()
            && self.screen_changes.is_empty()
            && self.autocorrect.is_empty()
    }

    /// The timer interval while waiting for an unlock.
    pub fn poll_ms(&self) -> u64 {
        if self.unlock_poll_ms == 0 {
            60_000
        } else {
            self.unlock_poll_ms
        }
    }
}
