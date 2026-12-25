//! The entry points the Swift shell calls, with arbitrary strings, numbers and orders of
//! events. The bridge turns a panic into an error or a poisoned session; here every panic
//! counts (libFuzzer's hook ends the process at the panic, before the bridge catches it;
//! `soak` installs a hook of its own).

use jarvis_ffi_types as f;
use jarvis_proto as p;

use crate::bytes::Src;
use crate::text::{opt_text, text};
use crate::tree;

/// The bridge crate under a short name.
mod jarvis_ffi_types {
    pub use jarvis_core_ffi::*;
}

fn snapshot(s: &mut Src<'_>) -> f::RunnerSnapshot {
    let mut source = String::new();
    if s.chance(20) {
        source = text(s);
    } else {
        // Lines of the runner's text format, some of them broken.
        for _ in 0..s.below(24) {
            source.push_str(&"  ".repeat(s.below(9)));
            source.push_str(s.pick(&[
                "Button",
                "Window",
                "TextField",
                "Type<12>",
                "Cell",
                "Keyboard",
                "x y",
                "",
            ]));
            for k in ["label", "value", "id"] {
                if s.chance(50) {
                    let t = text(s);
                    source.push_str(&format!(", {k}: '{t}'"));
                }
            }
            match s.below(6) {
                0 => source.push_str(", {{nan, inf}, {-1, 1e999}}"),
                1 => source.push_str(", {{1, 2}, {3"),
                _ => source.push_str(&format!(
                    ", {{{{{}, {}}}, {{{}, {}}}}}",
                    s.u8(),
                    s.u16() % 900,
                    s.u16() % 400,
                    s.u8()
                )),
            }
            source.push_str(s.pick(&["\n", "\n", "\r\n", "\n\n", " "]));
        }
    }
    f::RunnerSnapshot {
        source,
        app_bundle_id: s.pick(tree::APPS).0.to_owned(),
        app_name: opt_text(s, 70),
        size: f::Size {
            width: 393.0,
            height: 852.0,
        },
        keyboard_visible: s.chance(20),
        orientation: f::Orientation::Portrait,
        screenshot: None,
        device_locked: s.chance(5),
    }
}

/// Any event at all, whatever the session waits for.
pub(super) fn event(s: &mut Src<'_>) -> f::Event {
    match s.below(18) {
        0..=3 => f::Event::Observed {
            observation: p::Observation::new(tree::screen(s)).into(),
        },
        4 => f::Event::ObservedRunnerText {
            snapshot: snapshot(s),
        },
        5..=7 => f::Event::ModelOutput {
            output: f::ModelOutput { text: text(s) },
        },
        8 => f::Event::ModelFailed { error: text(s) },
        9 => f::Event::ActResult {
            result: p::RunnerResult::ok().into(),
        },
        10 => f::Event::ActResult {
            result: p::RunnerResult::err(text(s)).into(),
        },
        11 => f::Event::ToolResult {
            result: f::ToolResult {
                ok: s.chance(50),
                output: text(s),
                error: opt_text(s, 40),
                unanswered: s.chance(20),
            },
        },
        12 | 13 => f::Event::UserDecision {
            approved: s.chance(60),
            by_phone: s.chance(50),
        },
        14 => f::Event::UserAnswer { text: text(s) },
        15 => f::Event::DeviceLocked,
        16 => f::Event::DeviceUnlocked,
        _ => *s_pick(
            s,
            vec![
                f::Event::Tick,
                f::Event::Start,
                f::Event::Cancel,
                f::Event::ObserveFailed { reason: "x".into() },
            ],
        ),
    }
}

fn s_pick<T>(s: &mut Src<'_>, mut xs: Vec<T>) -> Box<T> {
    let i = s.below(xs.len());
    Box::new(xs.swap_remove(i))
}

/// A session fed what it asks for most of the time and anything else the rest.
fn session(s: &mut Src<'_>) {
    let config = p::SessionConfig {
        known_apps: vec![p::AppInfo::new("com.example.shop", text(s))],
        ..p::SessionConfig::default()
    };
    let memory = if s.chance(10) { text(s) } else { String::new() };
    let task = p::TaskSpec::new(text(s), text(s));
    let Ok(session) = f::JarvisSession::new(config.into(), task.into(), memory) else {
        return;
    };
    let mut now = u64::from(s.u16());
    let mut effect = session.step(now, f::Event::Start);
    for _ in 0..60 {
        if s.done() {
            break;
        }
        now = now.wrapping_add(u64::from(s.u16()));
        let next = if s.chance(12) {
            event(s)
        } else {
            match &effect {
                f::Effect::Observe { .. } => f::Event::Observed {
                    observation: p::Observation::new(tree::screen(s)).into(),
                },
                f::Effect::Infer { .. } => f::Event::ModelOutput {
                    output: f::ModelOutput {
                        text: match s.below(4) {
                            0 => text(s),
                            1 => format!("tap({})", s.u8() % 12),
                            2 => format!(
                                "type({}, \"{}\", true)",
                                s.u8() % 12,
                                text(s).replace('"', "")
                            ),
                            _ => (*s.pick(&[
                                "scroll(\"down\")",
                                "press_home()",
                                "wait(500)",
                                "done(\"ok\")",
                                "look()",
                                "ask_user(\"?\")",
                                "open_app(\"Shop\")",
                            ]))
                            .to_owned(),
                        },
                    },
                },
                f::Effect::Act { .. } => f::Event::ActResult {
                    result: p::RunnerResult::ok().into(),
                },
                f::Effect::CallTool { .. } => f::Event::ToolResult {
                    result: f::ToolResult {
                        ok: true,
                        output: text(s),
                        error: None,
                        unanswered: false,
                    },
                },
                f::Effect::Confirm { .. } => f::Event::UserDecision {
                    approved: s.chance(70),
                    by_phone: true,
                },
                f::Effect::AskUser { .. } => f::Event::UserAnswer { text: text(s) },
                f::Effect::AwaitUnlock { .. } => f::Event::DeviceUnlocked,
                f::Effect::AwaitOwner { .. } => f::Event::Tick,
                f::Effect::Finished { .. } => break,
            }
        };
        effect = session.step(now, next);
        session.progress().expect("progress is always readable");
    }
    let _ = session.last_observation_issue();
    let memory = session
        .finish()
        .expect("a session that did not panic gives its memory back");
    f::JarvisSession::new(
        p::SessionConfig::default().into(),
        p::TaskSpec::new("a", "b").into(),
        memory,
    )
    .expect("the memory a session gives back is read by the next one");
}

/// The free functions and small objects.
fn functions(s: &mut Src<'_>) {
    let _ = f::api::parse_runner_text_to_screen(snapshot(s)).map(|screen| {
        f::api::screen_digest_hex(screen).expect("a digest");
    });
    let t = text(s);
    f::api::redact_screen_text(t.clone()).expect("redaction never fails");
    f::api::field_value_is_hidden(
        f::Role::TextField,
        Some(t.clone()),
        opt_text(s, 50),
        opt_text(s, 50),
        s.chance(50),
    )
    .expect("an answer");
    let _ = f::JarvisSkills::new(t.clone());
    let _ = f::JarvisWorkflows::new(t.clone());
    if let Ok(k) = f::JarvisSkills::new(String::new()) {
        k.match_task(t.clone()).expect("an answer");
        let _ = k.context(t.clone(), [(t.clone(), t.clone())].into());
        let _ = k.remove(t.clone());
        if let Ok(w) = f::JarvisWorkflows::new(String::new()) {
            f::resolve_utterance(k, w, t.clone()).expect("an answer");
        }
    }
    let _ = f::weekday_from_index(s.u32());
    let schedule = f::Schedule {
        days: vec![f::Weekday::Mon],
        hour: s.u8(),
        minute: s.u8(),
    };
    let _ = f::schedule_minutes_until_next(schedule.clone(), f::Weekday::Sun, s.u32());
    let _ = f::schedule_minutes_since_last(schedule.clone(), f::Weekday::Sun, s.u32());
    let _ = f::schedule_is_due(schedule, f::Weekday::Sun, s.u32(), s.u32());
    let n = s.below(70);
    let key = s.bytes(n).to_vec();
    if let Ok(c) = f::JarvisRunnerClientChannel::new(key.clone(), key.clone()) {
        let _ = c.start();
        let _ = c.receive(s.bytes(80).to_vec());
    }
    if let Ok(c) = f::JarvisRunnerServerChannel::new(key.clone(), key.clone()) {
        let _ = c.receive(s.bytes(80).to_vec(), s.u64());
    }
    let _ = f::JarvisRemoteClient::pair(t.clone(), t.clone(), key.clone());
    let _ = f::JarvisRemoteClient::connect(t.clone(), key.clone());
    if let Ok(h) = f::JarvisRemoteHub::new(String::new(), t.clone()) {
        let _ = h.open_pairing(s.u64(), key.clone());
        let _ = h.connection_opened(s.u64(), s.u64(), key);
        let _ = h.receive(1, s.bytes(80).to_vec(), s.u64());
        let _ = h.confirm_device(s.u64(), t.clone());
        let _ = h.rename_device(s.u64(), t.clone(), t);
        h.tick(s.u64()).expect("a tick");
    }
}

/// Sessions and functions.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    if s.u8() & 3 == 0 {
        functions(&mut s);
    } else {
        session(&mut s);
    }
}
