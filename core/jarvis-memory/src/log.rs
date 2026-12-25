//! Bounded task log: text only, redacted by the caller before it is stored here.

use jarvis_proto::{OutcomeStatus, TaskOrigin};
use jarvis_safety::SECRET_MASK;
use serde::{Deserialize, Serialize};

use crate::private::{is_private, kept_task};

/// Default number of entries kept.
pub const MAX_ENTRIES: usize = 100;
/// Steps kept per entry (the most recent ones).
pub const MAX_STEPS_PER_ENTRY: usize = 100;
/// Character cap for task text and summary.
pub const MAX_TEXT_CHARS: usize = 500;
/// Character cap for action and app names.
pub const MAX_NAME_CHARS: usize = 100;
/// How long after the end of a task the owner's next words may still mean it ("No, the other
/// Anna"): long enough to read what happened and change one's mind, too short to have started
/// something else.
pub const JUST_BEFORE_MS: u64 = 10 * 60 * 1_000;

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

/// A text without what is private in it. The caller has masked what can be told by its shape;
/// that "swordfish" is a password only the word before it says, so such a text goes as a whole.
fn kept(s: &str) -> String {
    if is_private(s) {
        SECRET_MASK.to_owned()
    } else {
        clip(s, MAX_TEXT_CHARS)
    }
}

/// One executed step as shown in the task log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogStep {
    /// Action name (`tap`, `type`, ...), never its arguments.
    pub action: String,
    /// App the step ran in.
    #[serde(default)]
    pub app: String,
    /// Whether the step succeeded.
    #[serde(default)]
    pub ok: bool,
}

/// One finished task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// The task text (already redacted; [`TaskLog::push`] hides a private one as a whole).
    pub task: String,
    /// Steps taken.
    #[serde(default)]
    pub steps: Vec<LogStep>,
    /// How the task ended.
    pub outcome: OutcomeStatus,
    /// Outcome summary (already redacted).
    #[serde(default)]
    pub summary: String,
    /// When it started, by the phone's calendar clock when the shell told it
    /// (`TaskSpec::asked_ms`), else by the clock of the events, which says nothing about
    /// another run.
    #[serde(default)]
    pub started_ms: u64,
    /// When it ended, by the same clock.
    #[serde(default)]
    pub finished_ms: u64,
    /// Times the phone locked during the task (each one a wait for the owner to unlock).
    #[serde(default)]
    pub lock_waits: u32,
    /// Total time spent waiting for the owner to unlock, in milliseconds.
    #[serde(default)]
    pub locked_ms: u64,
    /// Where the request came from; `None` when not known (an entry from before this was kept).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<TaskOrigin>,
    /// The next request may point back at this one: somebody asked for it at a known time, it
    /// holds nothing private, and it was no run of a skill and no step of a workflow. What is
    /// not known is `false`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
}

impl LogEntry {
    fn clamp(&mut self) {
        self.task = kept(&self.task);
        self.summary = kept(&self.summary);
        if self.steps.len() > MAX_STEPS_PER_ENTRY {
            let excess = self.steps.len() - MAX_STEPS_PER_ENTRY;
            self.steps.drain(..excess);
        }
        for s in &mut self.steps {
            s.action = clip(&s.action, MAX_NAME_CHARS);
            s.app = clip(&s.app, MAX_NAME_CHARS);
        }
    }
}

/// A bounded ring of [`LogEntry`], oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLog {
    #[serde(default)]
    entries: Vec<LogEntry>,
    #[serde(skip, default = "default_cap")]
    max_entries: usize,
}

fn default_cap() -> usize {
    MAX_ENTRIES
}

impl Default for TaskLog {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            max_entries: MAX_ENTRIES,
        }
    }
}

impl TaskLog {
    /// An empty log with the default capacity.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty log keeping at most `max_entries` (at least 1) entries.
    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            entries: Vec::new(),
            max_entries: max_entries.max(1),
        }
    }

    /// Appends an entry, hiding private texts, clipping long ones and dropping the oldest
    /// entries over the cap.
    pub fn push(&mut self, mut entry: LogEntry) {
        entry.clamp();
        self.entries.push(entry);
        if self.entries.len() > self.max_entries {
            let excess = self.entries.len() - self.max_entries;
            self.entries.drain(..excess);
        }
    }

    /// Takes out what is said of `tasks` (their words as [`kept_task`] gives them), or of
    /// every task. How many entries went.
    ///
    /// Where the words have a mask, the log has hidden them as a whole, so every such entry
    /// goes: they cannot be told from each other.
    pub fn forget(&mut self, tasks: Option<&[String]>) -> usize {
        let before = self.entries.len();
        match tasks {
            None => self.entries.clear(),
            Some(tasks) => self.entries.retain(|e| {
                !tasks.iter().any(|t| {
                    e.task == kept(t) || (kept_task(t, &[]).hides && e.task == SECRET_MASK)
                })
            }),
        }
        before - self.entries.len()
    }

    /// Entries, oldest first.
    pub fn entries(&self) -> &[LogEntry] {
        &self.entries
    }

    /// The owner's own request that ended at most [`JUST_BEFORE_MS`] before `asked_ms`
    /// (`TaskSpec::asked_ms`), with nothing asked in between: what "No, the other Anna" points
    /// back at.
    ///
    /// `None` when that is not certain: the times are not known, the clock was set back
    /// meanwhile, the request came from another device or from the microphone, it is not
    /// [`LogEntry::plain`], or it was too long to be kept whole.
    pub fn just_before(&self, asked_ms: u64) -> Option<&LogEntry> {
        let last = self.entries.last()?;
        let ago = asked_ms.checked_sub(last.finished_ms)?;
        let whole = last.task.chars().count() < MAX_TEXT_CHARS;
        (last.origin == Some(TaskOrigin::Phone) && last.plain && whole && ago <= JUST_BEFORE_MS)
            .then_some(last)
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the log has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Re-applies the caps to everything (used after loading from disk).
    pub(crate) fn from_entries(entries: Vec<LogEntry>) -> Self {
        let mut log = Self::default();
        for e in entries {
            log.push(e);
        }
        log
    }
}
