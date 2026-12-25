//! The step history shown to the model: one short line per step with its result.
//!
//! Lines are built from prompt-safe data only: element labels come from the sanitised
//! screen, typed text is the model's own text (placeholders, not profile values) redacted and
//! sanitised, tool output and user answers are sanitised.

use jarvis_proto::{Action, CompactScreen};
use jarvis_safety::{redact_lines, sanitize_screen_text_with_limit};

/// Characters of a label or text quoted in a history line.
const QUOTE_CHARS: usize = 32;
/// How the line of a step that opened a link begins ([`describe`]).
pub(crate) const OPEN_URL: &str = "open_url ";
/// How the line of a question of the model to the owner begins ([`describe`]).
pub(crate) const ASK_USER: &str = "ask_user ";
/// Steps shown in a prompt at most.
pub(crate) const MAX_SHOWN: usize = 8;

/// One finished step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    /// What was done, e.g. `tap [3] "Wi-Fi"`.
    pub action: String,
    /// How it went, e.g. `ok` or `failed: no visible change`.
    pub result: String,
    /// What visibly changed (see `crate::changes`), when the step worked.
    pub change: Option<String>,
    /// Of it, what became of the control the step was on: told also where a turn leaves the
    /// other changes to the rows it shows.
    pub own_change: Option<String>,
    /// What else there is to say, after the change (`(done 3 times in a row)`).
    pub remark: String,
    /// It typed a text that waits to be sent or submitted (told while it is the newest step).
    pub unsent: bool,
    /// What the form it typed into still waits for (`crate::greyed`; told as long).
    pub form_waits: Option<String>,
    /// The step came from a learned flow, not the model.
    pub replayed: bool,
}

impl Entry {
    /// Whether the step scrolled or swiped, as [`describe`] words it.
    pub(crate) fn moves_content(&self) -> bool {
        ["scroll ", "swipe "]
            .iter()
            .any(|verb| self.action.starts_with(verb))
    }

    /// How it went, as the model is told. `changes`: with all that changed on the screen; a
    /// turn that shows the changed rows themselves says only what became of the control.
    pub(crate) fn outcome(&self, changes: bool) -> String {
        let mut out = self.result.clone();
        let told = if changes {
            &self.change
        } else {
            &self.own_change
        };
        if let Some(change) = told {
            out.push_str("; ");
            out.push_str(change);
        }
        out.push_str(&self.remark);
        out
    }
}

/// Steps so far, oldest first.
#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    entries: Vec<Entry>,
}

impl History {
    /// Appends a step.
    pub(crate) fn push(&mut self, action: String, result: impl Into<String>, replayed: bool) {
        self.add(Entry {
            action,
            result: result.into(),
            change: None,
            own_change: None,
            remark: String::new(),
            unsent: false,
            form_waits: None,
            replayed,
        });
    }

    /// Appends a step with all that is known of it.
    pub(crate) fn add(&mut self, step: Entry) {
        self.entries.push(step);
    }

    /// Says of the newest step what became of the control it was on ([`Entry::own_change`]).
    pub(crate) fn mark_own_change(&mut self, own_change: Option<String>) {
        if let Some(step) = self.entries.last_mut() {
            step.own_change = own_change;
        }
    }

    /// Marks the newest step ([`Entry::unsent`], [`Entry::form_waits`]).
    pub(crate) fn mark_unsent(&mut self, unsent: bool, form_waits: Option<String>) {
        if let Some(step) = self.entries.last_mut() {
            step.unsent = unsent;
            step.form_waits = form_waits;
        }
    }

    /// Every step, oldest first.
    pub(crate) fn all(&self) -> &[Entry] {
        &self.entries
    }

    /// The most recent `n` steps with their 1-based step numbers.
    pub(crate) fn recent(&self, n: usize) -> Vec<(usize, &Entry)> {
        let skip = self.entries.len().saturating_sub(n);
        self.entries
            .iter()
            .enumerate()
            .skip(skip)
            .map(|(i, e)| (i + 1, e))
            .collect()
    }
}

/// Prompt-safe short text: redacted, sanitised, quotes turned into `'`, capped.
pub(crate) fn clean(text: &str, max_chars: usize) -> String {
    sanitize_screen_text_with_limit(&redact_lines(text), max_chars).replace('"', "'")
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", clean(text, QUOTE_CHARS))
}

/// `[3] "Wi-Fi"` using the (sanitised) screen the action was chosen on, with the name of its row
/// when another control there reads the same (`[5] "Mark as completed" for "Pay rent"`).
fn element_ref(index: u32, screen: &CompactScreen) -> String {
    let row = screen.cues.row_name_of(index).and_then(|i| screen.get(i));
    let row = row.map_or_else(String::new, |r| format!(" for {}", quoted(&r.label)));
    format!("{}{row}", element_words(index, screen))
}

fn element_words(index: u32, screen: &CompactScreen) -> String {
    match screen.get(index) {
        Some(e) if !e.label.trim().is_empty() => format!("[{index}] {}", quoted(&e.label)),
        Some(e) => format!("[{index}] {}", e.role.as_str()),
        None => format!("[{index}]"),
    }
}

/// A one-line description of an action for the history, e.g. `type [4] "{{profile.email}}"`.
pub(crate) fn describe(action: &Action, screen: &CompactScreen) -> String {
    let dir = |d: &jarvis_proto::Direction| format!("{d:?}").to_lowercase();
    match action {
        Action::Tap { element } => format!("tap {}", element_ref(*element, screen)),
        Action::LongPress { element, .. } => {
            format!("long_press {}", element_ref(*element, screen))
        }
        Action::Type {
            element,
            text,
            submit,
        } => {
            let target = element.map(|e| format!(" {}", element_ref(e, screen)));
            format!(
                "type{} {}{}",
                target.unwrap_or_default(),
                quoted(text),
                if *submit { " +return" } else { "" }
            )
        }
        Action::Clear { element } => format!("clear {}", element_ref(*element, screen)),
        Action::Scroll { direction, element } => match element {
            Some(e) => format!("scroll {} in {}", dir(direction), element_ref(*e, screen)),
            None => format!("scroll {}", dir(direction)),
        },
        Action::Swipe { direction, element } => match element {
            Some(e) => format!("swipe {} on {}", dir(direction), element_ref(*e, screen)),
            None => format!("swipe {}", dir(direction)),
        },
        Action::TapPoint { x, y } => format!("tap_point ({x:.2}, {y:.2})"),
        Action::PressHome => "press_home".to_owned(),
        Action::OpenApp { app } => format!("open_app {}", quoted(app)),
        Action::OpenUrl { url } => format!("{OPEN_URL}{}", quoted(url)),
        Action::Wait { ms } => format!("wait {ms}ms"),
        Action::CallTool { name, args } => {
            format!(
                "call_tool {} {}",
                clean(name, QUOTE_CHARS),
                clean(&args.to_string(), 60)
            )
        }
        Action::AskUser { question } => format!("{ASK_USER}{}", quoted(question)),
        Action::Look => "look".to_owned(),
        Action::Done { summary } => format!("done {}", quoted(summary)),
        Action::Fail { reason } => format!("fail {}", quoted(reason)),
    }
}
