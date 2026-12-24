//! Recognising a step when it comes again.

use jarvis_proto::{Action, CompactScreen};

/// What `action`, chosen on `screen`, does to which control: the same step gives the same
/// key whatever number its control has on another look (the control's fingerprint stands for
/// it). `None` when there is nothing to recognise it by, and for `done` and `fail`.
pub(crate) fn step_key(action: &Action, screen: &CompactScreen) -> Option<String> {
    let on = |i: u32| screen.get(i).map(|e| e.fingerprint);
    let name = action.name();
    Some(match action {
        Action::Tap { element } | Action::LongPress { element, .. } | Action::Clear { element } => {
            format!("{name}#{}", on(*element)?)
        }
        Action::Type {
            element,
            text,
            submit,
        } => {
            let field = match element {
                Some(i) => on(*i)?,
                None => {
                    screen
                        .elements
                        .iter()
                        .find(|e| e.focused && e.role.is_text_input())?
                        .fingerprint
                }
            };
            format!("{name}#{field}#{submit}#{text}")
        }
        Action::Scroll { direction, element } | Action::Swipe { direction, element } => {
            let at = match element {
                Some(i) => on(*i)?.to_string(),
                None => String::new(),
            };
            format!("{name}#{direction:?}#{at}")
        }
        Action::TapPoint { x, y } => format!("{name}#{x:.3}#{y:.3}"),
        Action::OpenApp { app } => format!("{name}#{}", app.trim().to_lowercase()),
        Action::OpenUrl { url } => format!("{name}#{}", url.trim()),
        Action::CallTool { name: tool, args } => format!("{name}#{tool}#{args}"),
        Action::AskUser { question } => {
            let words: Vec<&str> = question.split_whitespace().collect();
            format!("{name}#{}", words.join(" ").to_lowercase())
        }
        Action::PressHome | Action::Wait { .. } | Action::Look => name.to_owned(),
        Action::Done { .. } | Action::Fail { .. } => return None,
    })
}
