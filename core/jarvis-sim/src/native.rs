//! The native tools on the everyday phone: they read and change what its apps show, and answer
//! word for word what the app's own tools answer (`Shell/Sources/JarvisKit/Tools/Native`), so a
//! task goes there as it would on the owner's iPhone.
//!
//! What a tool is called and takes stands in `tools/native.json`, as for the small phone.
//! `tools/everyday-answers.json` holds calls and their answers: a test here and one of the shell
//! (`NativeToolTests.swift`) make the same calls on the same calendar, lists and contacts.
//!
//! Where an answer of the app depends on something this phone never has, it is left out here:
//! invitations, calendars that cannot be changed, reminders that repeat, a night on which the
//! clocks change.

mod alarms;
mod calendar;
mod contacts;
mod reminders;
mod words;

use jarvis_proto::{ToolCall, ToolResult, ToolSpec};
use serde_json::Value;

use crate::dates::When;
use crate::tools::failed;

/// When it is on the everyday phone, as its screens say: a Tuesday, 9:41.
pub const NOW: &str = "2026-03-10T09:41";

/// The next days `clock_now` names.
const NEXT_DAYS: i64 = 7;

/// What a call says, or why it did nothing.
type Answer = Result<String, String>;

/// Carries out `call` of the tool `spec` on `state`, the state of the tool's app; `None` for a
/// tool the everyday phone does not have.
pub(crate) fn call(spec: &ToolSpec, call: &ToolCall, state: &mut Value) -> Option<ToolResult> {
    let args = Args(&call.args);
    let given = |name: &str| args.0.get(name).is_some_and(|v| !v.is_null());
    let missing: Vec<&str> = spec
        .params
        .iter()
        .filter(|p| p.required && !given(&p.name))
        .map(|p| p.name.as_str())
        .collect();
    let answer = if missing.is_empty() {
        let now = When::parse(NOW)?;
        run(&spec.name, args, state, now)?
    } else {
        let names = missing.join(", ");
        Err(invalid(format!("missing required parameter(s): {names}")))
    };
    Some(match answer {
        Ok(output) => ToolResult {
            ok: true,
            output,
            error: None,
            unanswered: false,
        },
        Err(why) => failed(why),
    })
}

fn run(name: &str, args: Args<'_>, state: &mut Value, now: When) -> Option<Answer> {
    Some(match name {
        "clock_now" => Ok(clock_now(now)),
        "calendar_find" => calendar::find(args, state),
        "calendar_add" => calendar::add(args, state, now),
        "calendar_delete" => calendar::delete(args, state),
        "reminders_find" => reminders::find(args, state),
        "reminders_add" => reminders::add(args, state, now),
        "reminders_done" => reminders::done(args, state),
        "contacts_find" => contacts::find(args, state),
        "alarm_set" => alarms::set(args, state, now),
        "timer_set" => alarms::start_timer(args, state, now),
        "alarms_list" => Ok(alarms::list(state, now)),
        "alarm_cancel" => alarms::cancel(args, state, now),
        // At work, where the owner is on a Tuesday morning.
        "location_now" => Ok(if args.flag("coordinates") {
            "Lindenallee 41, Hamburg, Germany; 53.55716, 9.93282 (within 12 m)."
        } else {
            "Lindenallee 41, Hamburg, Germany (within 12 m)."
        }
        .to_owned()),
        "device_status" => {
            Ok("Battery 82 %, not charging; Low Power Mode off; 61 GB of 256 GB free.".to_owned())
        }
        _ => return None,
    })
}

fn clock_now(now: When) -> String {
    let next: Vec<String> = (1..=NEXT_DAYS)
        .map(|n| When::of_number(now.number() + n).stamp())
        .collect();
    format!(
        "{}:00+01:00 (Europe/Berlin), {}. Next days: {}.",
        now.iso(),
        now.weekday_name(),
        next.join(", ")
    )
}

/// How the app begins the reason when what the call says cannot be used.
fn invalid(why: impl std::fmt::Display) -> String {
    format!("invalid arguments: {why}")
}

/// The arguments of a call, read as strictly as the app reads them. (The kinds were checked
/// before the call was made.)
#[derive(Clone, Copy)]
struct Args<'a>(&'a Value);

impl Args<'_> {
    /// Longest title, name or place, and longest notes.
    const MAX_TEXT: usize = 200;
    const MAX_NOTES: usize = 2_000;

    /// One line of text without spaces around it; `None` when it is left out or empty.
    fn text(self, name: &str) -> Result<Option<String>, String> {
        self.text_up_to(name, Self::MAX_TEXT)
    }

    fn text_up_to(self, name: &str, max: usize) -> Result<Option<String>, String> {
        let lines = self.notes_up_to(name, max)?;
        Ok(lines.map(|t| t.lines().collect::<Vec<_>>().join(" ")))
    }

    /// Text that keeps its line breaks.
    fn notes(self, name: &str) -> Result<Option<String>, String> {
        self.notes_up_to(name, Self::MAX_NOTES)
    }

    fn notes_up_to(self, name: &str, max: usize) -> Result<Option<String>, String> {
        let text = match self.0.get(name) {
            None | Some(Value::Null) => return Ok(None),
            Some(Value::String(s)) => s.trim(),
            Some(_) => return Err(invalid(format!("{name} must be text"))),
        };
        if text.chars().count() > max {
            return Err(invalid(format!("{name} is longer than {max} characters")));
        }
        Ok((!text.is_empty()).then(|| text.to_owned()))
    }

    fn required(self, name: &str) -> Result<String, String> {
        self.text(name)?
            .ok_or_else(|| invalid(format!("{name} is empty")))
    }

    fn day(self, name: &str) -> Result<Option<When>, String> {
        self.when(name, "day", "YYYY-MM-DD", |w| w.time.is_none())
    }

    fn moment(self, name: &str) -> Result<Option<When>, String> {
        self.when(name, "time", "YYYY-MM-DDTHH:MM", |w| w.time.is_some())
    }

    fn when(
        self,
        name: &str,
        what: &str,
        shape: &str,
        fits: impl Fn(&When) -> bool,
    ) -> Result<Option<When>, String> {
        let Some(text) = self.text(name)? else {
            return Ok(None);
        };
        match When::parse(&text).filter(fits) {
            Some(when) => Ok(Some(when)),
            None => {
                let given = words::line(&text, 40);
                Err(invalid(format!(
                    "\u{201c}{given}\u{201d} is no {what}: write {shape}"
                )))
            }
        }
    }

    /// One of `words`, in small letters.
    fn choice(self, name: &str, words: &[&str]) -> Result<Option<String>, String> {
        let given = self.text(name)?.map(|t| t.to_lowercase());
        if given.as_ref().is_some_and(|g| !words.contains(&g.as_str())) {
            let all = words.join(", ");
            return Err(invalid(format!("{name} must be one of: {all}")));
        }
        Ok(given)
    }

    /// Off when left out.
    fn flag(self, name: &str) -> bool {
        self.0.get(name).and_then(Value::as_bool).unwrap_or(false)
    }
}

/// The text at `key` of an item, empty when there is none.
fn text_of(item: &Value, key: &str) -> String {
    item.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The list at `key` of an app's state.
fn list_of<'a>(state: &'a Value, key: &str) -> &'a [Value] {
    state
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The same, to change it.
fn list_mut<'a>(state: &'a mut Value, key: &str) -> Option<&'a mut Vec<Value>> {
    state.get_mut(key).and_then(Value::as_array_mut)
}
