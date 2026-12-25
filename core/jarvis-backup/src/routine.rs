//! Learned routines in a backup: which are safe to keep in a file, and which are accepted from
//! one. What each does in the owner's words says `jarvis_memory::describe`.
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
use jarvis_proto::Role;
use jarvis_safety::{contains_secret, is_invisible, MAX_TYPE_CHARS, MAX_URL_LEN};

/// Longest words a routine is keyed on, in characters. The task log cuts a task at the same
/// length (`jarvis_memory::log::MAX_TEXT_CHARS`).
const MAX_KEY_CHARS: usize = 500;
/// Longest bundle id or app name, in characters (`jarvis_memory::MAX_BUNDLE_ID_LEN`).
const MAX_APP_CHARS: usize = jarvis_memory::MAX_BUNDLE_ID_LEN;
/// Longest name of a control or a profile field, longest reason for handing back, and
/// longest request as the owner's list shows it.
const MAX_SHORT_CHARS: usize = 200;

/// Every text of `flow` that came from a screen, the owner or the model. Its key only where the
/// request itself is not kept: in small letters twelve ordinary words read like the recovery
/// phrase of a wallet.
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
        [Some(step.called.as_str()), own].into_iter().flatten()
    });
    let request = if flow.request.is_empty() {
        &flow.intent_key
    } else {
        &flow.request
    };
    std::iter::once(request.as_str()).chain(steps)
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
        && within(&flow.request, 0, MAX_SHORT_CHARS)
        && flow
            .skill
            .as_ref()
            .is_none_or(|id| within(id, 1, MAX_SHORT_CHARS))
        && !flow
            .intent_key
            .chars()
            .any(|c| c.is_control() || is_invisible(c))
        && is_app(&flow.app_bundle_id)
        && (1..=MAX_STEPS).contains(&flow.steps.len()) && flow.steps.iter().all(|step| {
        within(&step.called, 0, MAX_SHORT_CHARS)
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
