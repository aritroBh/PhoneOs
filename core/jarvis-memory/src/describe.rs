//! A learned routine in plain words: for the owner's list of routines, and for the list of a
//! backup file before anything of it is taken over.
//!
//! What stands here is true of what a replay does: a routine starts at the words of its key,
//! and a step uses only a control whose name holds the words shown ([`FlowStep::called`]).
//! Texts may come from a file, so they are shown as one short line without hidden characters.

use jarvis_proto::{Direction, Role};
use jarvis_safety::sanitize_screen_text_with_limit;

use crate::flow::{Flow, FlowAction, FlowStep, FlowText};
use crate::intent::{intent_key, is_slotted};

/// Longest quoted text in a line, in characters.
const SHOWN_CHARS: usize = 80;
/// Stands for what changes from run to run.
const VALUE: &str = "\u{2026}";

fn shown(text: &str) -> String {
    sanitize_screen_text_with_limit(text, SHOWN_CHARS)
}

/// `text` with every slot as an ellipsis.
fn without_slots(text: &str) -> String {
    let words: Vec<&str> = text
        .split_whitespace()
        .map(|w| if is_slotted(w) { VALUE } else { w })
        .collect();
    words.join(" ")
}

/// The words that start the routine, `\u{2026}` where the owner's own values go: as the owner
/// wrote them, when that is what starts it.
pub fn words_of(flow: &Flow) -> String {
    let parts: Vec<String> = flow.request.split(VALUE).map(intent_key).collect();
    let as_written = !flow.request.is_empty()
        && parts.join(&format!(" {VALUE} ")).trim() == without_slots(&flow.intent_key);
    shown(&if as_written {
        flow.request.clone()
    } else {
        without_slots(&flow.intent_key)
    })
}

/// What the routine does, one line per step, and what it leaves to the model at the end.
/// `name_of`: what the owner calls an app, by its id; an app without a name is shown as its id.
pub fn steps_of(flow: &Flow, name_of: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let called = |app: &str| shown(name_of(app).as_deref().unwrap_or(app));
    let mut lines = Vec::with_capacity(flow.steps.len());
    let mut app = "";
    for step in &flow.steps {
        let what = line(step, &called);
        // Which app a step works in, said once until it changes.
        if step.action.acts_on_screen() && step.app_bundle_id != app {
            app = &step.app_bundle_id;
            lines.push(format!("{what} (in {})", called(app)));
        } else {
            lines.push(what);
        }
    }
    let hands_back = matches!(
        flow.steps.last(),
        Some(FlowStep {
            action: FlowAction::HandBack { .. },
            ..
        })
    );
    if !hands_back && flow.asks {
        lines.push("Let the model read the answer".to_owned());
    } else if !hands_back && flow.end.is_none() {
        lines.push("Let the model look whether it is done".to_owned());
    }
    lines
}

fn line(step: &FlowStep, called: &dyn Fn(&str) -> String) -> String {
    match &step.action {
        FlowAction::Tap => format!("Tap {}", target(step)),
        FlowAction::LongPress { .. } => format!("Press and hold {}", target(step)),
        FlowAction::Type { text, submit } => {
            let typed = match text {
                FlowText::Literal { text } => format!("\u{201C}{}\u{201D}", shown(text)),
                FlowText::Slot { .. } => "what you said at \u{201C}\u{2026}\u{201D}".to_owned(),
                FlowText::Profile { key } => format!("your {}", shown(key)),
            };
            let then = if *submit { ", then Return" } else { "" };
            format!("Type {typed}{then}")
        }
        FlowAction::Clear => format!("Clear {}", target(step)),
        FlowAction::Scroll { direction } => format!("Scroll {}", way(*direction)),
        FlowAction::Swipe { direction } => format!("Swipe {}", way(*direction)),
        FlowAction::PressHome => "Go to the Home Screen".to_owned(),
        FlowAction::OpenApp { app } => format!("Open the app {}", called(app)),
        FlowAction::OpenUrl { url } => format!("Open the link {}", shown(url)),
        FlowAction::Wait { .. } => "Wait".to_owned(),
        FlowAction::HandBack { .. } => "Let the model go on".to_owned(),
    }
}

/// The step's control by what may be said of its name, else by its kind.
fn target(step: &FlowStep) -> String {
    let name = shown(&without_slots(&step.called));
    if !name.is_empty() {
        return format!("\u{201C}{name}\u{201D}");
    }
    let kind = match &step.role {
        Some(Role::Button) => "a button",
        Some(Role::Cell) => "a row",
        Some(Role::Switch) => "a switch",
        Some(Role::Link) => "a link",
        Some(Role::Tab) => "a tab",
        Some(Role::Image) => "a picture",
        Some(r) if r.is_text_input() => "a field",
        _ => "a control",
    };
    format!("{kind} whose name is not kept")
}

fn way(direction: Direction) -> &'static str {
    match direction {
        Direction::Up => "up",
        Direction::Down => "down",
        Direction::Left => "left",
        Direction::Right => "right",
    }
}
