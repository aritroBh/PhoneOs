//! Learned routines in a backup: which are safe to keep in a file, which are accepted from
//! one, and what each does in the owner's words.
//!
//! A routine runs without the model when the owner asks for a task in the words it was
//! learned from. One that somebody else wrote would do something else on the owner's own
//! words. So the shell takes routines over only when the owner switches them on after seeing
//! the list, and here a routine loses the one thing that would let it do more than the model
//! may: the place each of its inputs was recorded in (`FlowStep::place`), which excuses a
//! step from the question about carrying what was read in one app into another. Without it
//! every step is asked about like a step of a routine from before places were stored. Every
//! other question of the safety gate is asked for a routine's steps anyway.

use jarvis_memory::flow::MAX_STEPS;
use jarvis_memory::{Flow, FlowAction, FlowText};
use jarvis_proto::{Direction, Role};
use jarvis_safety::{
    contains_secret, is_invisible, sanitize_screen_text_with_limit, MAX_TYPE_CHARS, MAX_URL_LEN,
};

/// Longest words a routine is keyed on, in characters. The task log cuts a task at the same
/// length (`jarvis_memory::log::MAX_TEXT_CHARS`).
const MAX_KEY_CHARS: usize = 500;
/// Longest bundle id or app name, in characters (`jarvis_memory::MAX_BUNDLE_ID_LEN`).
const MAX_APP_CHARS: usize = jarvis_memory::MAX_BUNDLE_ID_LEN;
/// Longest label of a control. A list row on a real screen can hold a whole message preview.
const MAX_LABEL_CHARS: usize = 2_000;
/// Longest name of a profile field and longest reason for handing back.
const MAX_SHORT_CHARS: usize = 200;
/// Longest quoted text in a line that describes a step.
const SHOWN_CHARS: usize = 80;

/// Every text of `flow` that came from a screen, the owner or the model.
fn texts(flow: &Flow) -> impl Iterator<Item = &str> {
    let steps = flow.steps.iter().flat_map(|step| {
        let own = match &step.action {
            FlowAction::Type {
                text: FlowText::Literal { text },
                ..
            } => Some(text.as_str()),
            FlowAction::OpenApp { app } => Some(app.as_str()),
            FlowAction::OpenUrl { url } => Some(url.as_str()),
            _ => None,
        };
        [Some(step.label.as_str()), own].into_iter().flatten()
    });
    std::iter::once(flow.intent_key.as_str()).chain(steps)
}

/// Whether something in `flow` looks like a password, a code, a card or account number or a
/// key: it then stays out of the file. (Cutting only that text out would leave a routine that
/// types the wrong thing.)
pub(crate) fn holds_secret(flow: &Flow) -> bool {
    texts(flow).any(contains_secret)
}

/// `flow` as a file holds it: without its statistics and without the places and screens it
/// was recorded on.
pub(crate) fn stripped(flow: &Flow) -> Flow {
    let mut flow = flow.clone();
    flow.successes = 1;
    flow.failures = 0;
    flow.last_used_ms = 0;
    flow.retired = false;
    for step in &mut flow.steps {
        step.place = None;
        step.screen_hash_before = 0;
    }
    flow
}

/// Whether `text` is `least` to `most` characters long.
fn within(text: &str, least: usize, most: usize) -> bool {
    (least..=most).contains(&text.chars().count())
}

fn is_app(id: &str) -> bool {
    within(id, 1, MAX_APP_CHARS)
        && !id
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || is_invisible(c))
}

/// Whether a routine from a file has the shape of one Jarvis recorded. What its steps may do
/// is decided when they run, by the safety gate.
pub(crate) fn is_sound(flow: &Flow) -> bool {
    within(&flow.intent_key, 1, MAX_KEY_CHARS)
        && !flow
            .intent_key
            .chars()
            .any(|c| c.is_control() || is_invisible(c))
        && is_app(&flow.app_bundle_id)
        && (1..=MAX_STEPS).contains(&flow.steps.len()) && flow.steps.iter().all(|step| {
        within(&step.label, 0, MAX_LABEL_CHARS)
            && within(&step.app_bundle_id, 0, MAX_APP_CHARS)
            && !matches!(&step.role, Some(Role::Other(name)) if !within(name, 0, MAX_SHORT_CHARS))
            && match &step.action {
                FlowAction::Type { text, .. } => match text {
                    FlowText::Literal { text } => within(text, 1, MAX_TYPE_CHARS),
                    FlowText::Slot { .. } => true,
                    FlowText::Profile { key } => within(key, 1, MAX_SHORT_CHARS),
                },
                FlowAction::OpenApp { app } => within(app, 1, MAX_APP_CHARS),
                FlowAction::OpenUrl { url } => (1..=MAX_URL_LEN).contains(&url.len()),
                FlowAction::HandBack { reason } => within(reason, 0, MAX_SHORT_CHARS),
                _ => true,
            }
    })
}

/// Text from a file as a line may show it: one line, nothing invisible, not long.
fn shown(text: &str) -> String {
    sanitize_screen_text_with_limit(text, SHOWN_CHARS)
}

/// The words that start the routine, with `…` where the owner's own values go.
pub(crate) fn words(flow: &Flow) -> String {
    let words: Vec<&str> = flow
        .intent_key
        .split(' ')
        .map(|w| if w.starts_with('{') { "…" } else { w })
        .collect();
    shown(&words.join(" "))
}

/// What the routine does, one line per step, for the owner to read before it is taken over.
/// Quoted texts are the file's; the words around them are not.
pub(crate) fn describe(flow: &Flow) -> Vec<String> {
    let mut lines = Vec::with_capacity(flow.steps.len());
    let mut app = "";
    for step in &flow.steps {
        let target = || match shown(&step.label) {
            label if label.is_empty() => "a control without a name".to_owned(),
            label => format!("\u{201C}{label}\u{201D}"),
        };
        let what = match &step.action {
            FlowAction::Tap => format!("Tap {}", target()),
            FlowAction::LongPress { .. } => format!("Press and hold {}", target()),
            FlowAction::Type { text, submit } => {
                let typed = match text {
                    FlowText::Literal { text } => format!("\u{201C}{}\u{201D}", shown(text)),
                    FlowText::Slot { .. } => "what you said at \u{201C}…\u{201D}".to_owned(),
                    FlowText::Profile { key } => format!("your {}", shown(key)),
                };
                let then = if *submit { ", then Return" } else { "" };
                format!("Type {typed}{then}")
            }
            FlowAction::Clear => format!("Clear {}", target()),
            FlowAction::Scroll { direction } => format!("Scroll {}", way(*direction)),
            FlowAction::Swipe { direction } => format!("Swipe {}", way(*direction)),
            FlowAction::PressHome => "Go to the Home Screen".to_owned(),
            FlowAction::OpenApp { app } => format!("Open the app {}", shown(app)),
            FlowAction::OpenUrl { url } => format!("Open the link {}", shown(url)),
            FlowAction::Wait { .. } => "Wait".to_owned(),
            FlowAction::HandBack { .. } => "Let the model go on".to_owned(),
        };
        // Which app a step works in, said once until it changes.
        if step.action.acts_on_screen() && step.app_bundle_id != app {
            app = &step.app_bundle_id;
            lines.push(format!("{what} (in {})", shown(app)));
        } else {
            lines.push(what);
        }
    }
    lines
}

fn way(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    }
}
