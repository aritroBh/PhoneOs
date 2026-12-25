//! Stored data: memory (profile, learned flows, task log), skills, workflows and settings,
//! whole, cut in half, doubled, damaged, and written by a newer version.

use jarvis_memory::{
    MemoryError, MemoryStore, Next, RecordedStep, Recorder, Replayer, MAX_FLOW_TEXT,
};
use jarvis_observe::compact;
use jarvis_proto::{Action, CompactScreen, Policy, Role, SessionConfig, TaskSpec, TimedEvent};
use jarvis_remote::DeviceStore;
use jarvis_skills::{
    match_skills, resolve_utterance, Awaiting, RunLimits, SkillError, SkillStore, Weekday,
    WorkflowEffect, WorkflowEvent, WorkflowRun, WorkflowStore,
};
use serde_json::{json, Value};

use crate::bytes::Src;
use crate::checks::reply::same_json;
use crate::checks::screen;
use crate::tally::count;
use crate::text::text;
use crate::tree;

/// The caps the stores promise (`jarvis_memory`: 200 flows, 100 log entries, 500 apps).
const MAX_FLOWS: usize = 200;
const MAX_LOG: usize = 100;
const MAX_APPS: usize = 500;

/// Typed into a secure field, and a value the owner marked as sensitive: never remembered.
const IN_SECURE_FIELD: &str = "TypedCanaryQ3";
const SENSITIVE: &str = "OwnersCanaryQ2";

/// Marks and quotes at the edges of a value that are not part of it.
const SET_OFF: &str = ".,;:!…-–—−\"“”„«»";

/// Words of requests, some with slots and spelling variants.
const REQUESTS: &[&str] = &[
    "turn off the wi-fi",
    "turn the off",
    "text mom I am late",
    "log in to acme",
    "turn, please, off the lights",
    "sign me in please",
    "order {1} from {2}",
    "e mail",
    "please go ahead and turn on bluetooth",
    "open settings",
    "jarvis",
    "{1}",
    "set a timer for {minutes} minutes",
    "don't call bob",
    "",
    "play {song}",
    "text mom are you home?",
    "set the temperature to -5",
    "search for C++ on x",
    "open the C# page, please",
    "send $20 to bob - thanks!",
    "text mom: \"see you at 5\"",
];

pub(crate) fn request(s: &mut Src<'_>) -> String {
    if s.chance(70) {
        (*s.pick(REQUESTS)).to_owned()
    } else {
        text(s)
    }
}

fn flow(s: &mut Src<'_>) -> Value {
    let steps: Vec<Value> = (0..s.below(5))
        .map(|_| {
            let action = match s.below(9) {
                0 => json!({"type": "tap"}),
                1 => json!({"type": "type", "text": {"type": "literal", "text": text(s)}, "submit": s.chance(50)}),
                2 => json!({"type": "type", "text": {"type": "slot", "slot": s.u8() % 4}}),
                3 => json!({"type": "type", "text": {"type": "profile", "key": text(s)}}),
                4 => json!({"type": "scroll", "direction": "down"}),
                5 => json!({"type": "open_app", "app": text(s)}),
                6 => json!({"type": "wait", "ms": s.u64()}),
                7 => json!({"type": "hand_back", "reason": text(s)}),
                _ => json!({"type": "newer_action"}),
            };
            json!({"fingerprint": s.u64(), "role": s.pick(&["button", "cell", "odd"]), "label": text(s),
                   "app_bundle_id": "com.example.shop", "action": action, "screen_hash_before": s.u64()})
        })
        .collect();
    json!({"id": text(s), "app_bundle_id": s.pick(&["com.example.shop", "", "com.apple.Preferences"]),
           "intent_key": if s.chance(60) { jarvis_memory::intent_key(&request(s)) } else { request(s) },
           "steps": steps, "successes": s.u32() >> s.below(32), "failures": s.u32() >> s.below(32),
           "last_used_ms": s.u64(), "retired": s.chance(10)})
}

pub(crate) fn memory(s: &mut Src<'_>) -> Value {
    let mut fields = serde_json::Map::new();
    for _ in 0..s.below(4) {
        fields.insert(
            text(s),
            json!({"value": text(s), "sensitive": s.chance(30)}),
        );
    }
    json!({"schema_version": 1,
           "flows": {"flows": (0..s.below(4)).map(|_| flow(s)).collect::<Vec<_>>()},
           "profile": {"fields": fields},
           "log": {"entries": (0..s.below(4)).map(|_| json!({
               "task": text(s), "outcome": s.pick(&["success", "failed", "interrupted", "odd"]),
               "summary": text(s), "steps": [{"action": text(s), "app": text(s), "ok": true}],
               "started_ms": s.u64(), "finished_ms": s.u64()})).collect::<Vec<_>>()},
           "approved_apps": (0..s.below(4)).map(|_| text(s)).collect::<Vec<_>>()})
}

pub(crate) fn skills(s: &mut Src<'_>) -> Value {
    json!({"schema_version": 1, "skills": (0..s.below(4)).map(|i| json!({
        "id": if s.chance(80) { format!("skill-{i}") } else { text(s) },
        "name": if s.chance(80) { format!("Skill {i}") } else { text(s) },
        "summary": text(s), "kind": *s.pick(&["written", "learned", "built_in", "newer"]),
        "triggers": [request(s), request(s)], "instructions": text(s),
        "apps": ["com.example.shop"], "confine_to_apps": s.chance(30),
        "params": [{"name": "minutes", "description": "", "required": s.chance(50)}, {"name": "song"}],
        "enabled": !s.chance(20), "runs": s.u32(), "confineToApps": true})).collect::<Vec<_>>()})
}

pub(crate) fn workflows(s: &mut Src<'_>) -> Value {
    let step = |s: &mut Src<'_>| match s.below(7) {
        0 => json!({"type": "run_skill", "skill_id": "skill-0", "args": {"minutes": text(s)}}),
        1 => json!({"type": "run_task", "text": text(s)}),
        2 => json!({"type": "ask_owner", "question": text(s)}),
        3 => json!({"type": "notify", "text": text(s)}),
        4 => json!({"type": "wait", "ms": s.u64() >> s.below(64)}),
        5 => {
            json!({"type": "stop_unless", "condition": {"type": *s.pick(&["last_succeeded", "owner_said_yes"])}})
        }
        _ => {
            json!({"type": "stop_unless", "condition": {"type": "last_summary_contains", "text": text(s)}})
        }
    };
    json!({"schema_version": 1, "workflows": (0..1 + s.below(3)).map(|i| {
        let trigger = match s.below(5) {
            0 => json!({"type": "manual"}),
            1 => json!({"type": "phrase", "text": request(s)}),
            2 => json!({"type": "external", "key": text(s)}),
            _ => json!({"type": "schedule", "days": [*s.pick(&["mon", "tue", "wed", "thu", "fri", "sat", "sun", "newer"])],
                        "hour": s.u8() % 25, "minute": s.u8() % 61}),
        };
        json!({"id": format!("flow-{i}"), "name": "Morning", "enabled": !s.chance(10), "trigger": trigger,
               "steps": (0..s.below(6)).map(|_| step(s)).collect::<Vec<_>>(),
               "on_failure": s.pick(&["stop", "continue"]), "last_run_ms": s.u64()})
    }).collect::<Vec<_>>()})
}

/// What a disk or another version does to a file.
pub(crate) fn damage(s: &mut Src<'_>, v: Value) -> (String, bool) {
    let whole = v.to_string();
    match s.below(9) {
        0 => {
            let mut at = whole.len() / 2;
            while !whole.is_char_boundary(at) {
                at += 1;
            }
            (whole[..at].to_owned(), false)
        }
        1 => (format!("{whole}{whole}"), false),
        2 => {
            let mut v = v;
            v["schema_version"] =
                json!(s.pick(&[json!(2), json!(u64::MAX), json!(-1), json!("1"), json!(1.5)]));
            (v.to_string(), v["schema_version"] == json!(2))
        }
        3 => {
            let mut bytes = whole.into_bytes();
            for _ in 0..1 + s.below(4) {
                let i = usize::from(s.u16()) % bytes.len();
                bytes[i] = *s.pick(b"0129{}[]\",:.eE- tfn\\u\0x");
            }
            (String::from_utf8_lossy(&bytes).into_owned(), false)
        }
        4 => {
            // An entry written twice.
            let mut v = v;
            for path in [
                "/flows/flows",
                "/log/entries",
                "/skills",
                "/workflows",
                "/approved_apps",
            ] {
                if let Some(Value::Array(a)) = v.pointer_mut(path) {
                    let twice = a.clone();
                    a.extend(twice);
                }
            }
            (v.to_string(), false)
        }
        _ => (whole, false),
    }
}

fn read_memory(s: &mut Src<'_>, json: &str, newer: bool) {
    let m = match MemoryStore::from_json(json) {
        Ok(m) => m,
        Err(e) => {
            assert!(
                !newer || matches!(e, MemoryError::NewerSchema { .. }),
                "{e:?}"
            );
            return;
        }
    };
    assert!(!newer, "a newer version's file was read as this one's");
    assert!(m.flows.len() <= MAX_FLOWS && m.log.len() <= MAX_LOG);
    assert!(m.approved_apps.len() <= MAX_APPS);
    let once = m.to_json().expect("memory is written");
    let back = MemoryStore::from_json(&once).expect("what was written is read");
    assert_eq!(back, m, "memory changes when it is stored");
    assert_eq!(
        back.to_json().expect("written"),
        once,
        "two writings of one memory differ"
    );
    // A learned flow is found by the request it was learned from, before and after a restart.
    for r in REQUESTS {
        assert_eq!(m.flows.find(r), back.flows.find(r), "{r}");
    }
    let r = request(s);
    if let Some((flow, bindings)) = m.flows.find(&r) {
        let screen = jarvis_observe::compact(&crate::tree::screen(s));
        let steps = flow.steps.len();
        let mut replay = Replayer::new(flow, bindings);
        for _ in 0..80 {
            match replay.next(&screen) {
                Next::Action(_) => replay.advance(),
                _ => break,
            }
        }
        assert!(replay.position() <= steps);
    }
    for name in ["email", "Password", r.as_str()] {
        let _ = m.profile.lookup(name);
    }
}

fn read_skills(s: &mut Src<'_>, json: &str, newer: bool) -> SkillStore {
    let store = match SkillStore::from_json_with_issues(json) {
        Ok((store, _)) => store,
        Err(e) => {
            assert!(
                !newer || matches!(e, SkillError::NewerSchema { .. }),
                "{e:?}"
            );
            return SkillStore::new();
        }
    };
    assert!(!newer, "a newer version's file was read as this one's");
    let once = store.to_json().expect("skills are written");
    let back = SkillStore::from_json(&once).expect("what was written is read");
    assert_eq!(
        back.list(),
        store.list(),
        "skills change when they are stored"
    );
    assert_eq!(
        back.damaged_ids(),
        store.damaged_ids(),
        "an unreadable skill was lost"
    );
    // Entries that cannot be read are kept as the JSON they were.
    let twice = back.to_json().expect("written");
    let value = |t: &str| serde_json::from_str::<Value>(t).expect("JSON");
    assert!(same_json(&value(&once), &value(&twice)), "{once}\n{twice}");
    for skill in store.list() {
        skill.validate().expect("only valid skills are kept");
    }
    let r = request(s);
    let found = store.match_task(&r);
    assert_eq!(found, match_skills(store.list(), &r), "{r}");
    for m in found {
        let skill = store
            .get(&m.skill_id)
            .expect("a match names a stored skill");
        assert!(skill.enabled);
        if m.missing.is_empty() {
            let task = skill.task_text(&m.args);
            assert!(!task.contains('\u{0}'));
            skill
                .context(m.args.clone())
                .expect("a full match's arguments fit");
        }
    }
    store
}

/// Runs a stored workflow to its end under random answers.
fn run(s: &mut Src<'_>, store: &WorkflowStore, skills: &SkillStore) {
    let Some(w) = store.list().first() else {
        return;
    };
    let steps = w.steps.len();
    let mut run = WorkflowRun::new(w.clone(), RunLimits::default());
    let mut now = u64::from(s.u16());
    let mut effects = 0;
    for _ in 0..400 {
        let event = match run.awaiting() {
            Awaiting::Start => WorkflowEvent::Start,
            Awaiting::Session => WorkflowEvent::SessionFinished {
                status: *s.pick(&[
                    jarvis_proto::OutcomeStatus::Success,
                    jarvis_proto::OutcomeStatus::Failed,
                    jarvis_proto::OutcomeStatus::Blocked,
                ]),
                summary: text(s),
            },
            Awaiting::Answer => WorkflowEvent::OwnerAnswered {
                yes: s.chance(60),
                text: text(s),
            },
            Awaiting::Notified => WorkflowEvent::Notified,
            Awaiting::WaitElapsed => WorkflowEvent::WaitElapsed,
            Awaiting::Nothing => break,
        };
        // Time passes, sometimes backwards, never standing still for good.
        now = if s.chance(5) {
            now.saturating_sub(1_000)
        } else {
            now.saturating_add(700_000)
        };
        match run.step(now, event, skills) {
            Ok(WorkflowEffect::StartSession { .. }) => effects += 1,
            Ok(_) => {}
            Err(e) => panic!("the awaited event was refused: {e}"),
        }
    }
    assert_eq!(
        run.awaiting(),
        Awaiting::Nothing,
        "a workflow of {steps} steps does not end"
    );
    assert!(effects <= steps, "{effects} sessions for {steps} steps");
}

fn read_workflows(s: &mut Src<'_>, json: &str, newer: bool, skills: &SkillStore) {
    let store = match WorkflowStore::from_json_with_issues(json) {
        Ok((store, _)) => store,
        Err(e) => {
            assert!(
                !newer || matches!(e, SkillError::NewerSchema { .. }),
                "{e:?}"
            );
            return;
        }
    };
    assert!(!newer, "a newer version's file was read as this one's");
    let once = store.to_json().expect("workflows are written");
    let back = WorkflowStore::from_json(&once).expect("what was written is read");
    assert_eq!(
        back.list(),
        store.list(),
        "workflows change when they are stored"
    );
    assert_eq!(
        back.damaged_ids(),
        store.damaged_ids(),
        "an unreadable workflow was lost"
    );
    let r = request(s);
    let _ = resolve_utterance(skills, &store, &r);
    let day = Weekday::from_index(u32::from(s.u8() % 7)).expect("a day");
    let minute = u32::from(s.u16()) % 1_440;
    let due = store.due(day, minute, 5).expect("a minute of a day");
    for w in due {
        assert!(w.enabled);
    }
    store
        .next_scheduled(day, minute)
        .expect("a minute of a day");
    run(s, &store, skills);
}

/// Settings and session input as JSON: read or refused, and stable once read.
fn settings(t: &str) {
    if let Ok(p) = serde_json::from_str::<Policy>(t) {
        let once = serde_json::to_string(&p).expect("a policy is written");
        let back: Policy = serde_json::from_str(&once).expect("what was written is read");
        assert_eq!(back, p, "a policy changes when it is stored");
    }
    if let Ok(c) = serde_json::from_str::<SessionConfig>(t) {
        let once = serde_json::to_string(&c).expect("a config is written");
        let back: SessionConfig = serde_json::from_str(&once).expect("what was written is read");
        assert_eq!(back, c, "a session's settings change when they are stored");
    }
    let _ = serde_json::from_str::<TaskSpec>(t);
    let _ = serde_json::from_str::<TimedEvent>(t);
    let _ = DeviceStore::from_json(t);
    let _ = jarvis_remote::RemoteHub::from_json("Phone", t);
    let _ = jarvis_remote::ClientCredentials::from_json(t);
}

/// A flow learned from a request is found by the same request, before and after a restart.
fn learned(s: &mut Src<'_>) {
    let r = request(s);
    let key = jarvis_memory::intent_key(&r);
    let mut v = flow(s);
    v["intent_key"] = json!(key);
    v["retired"] = json!(false);
    v["failures"] = json!(0);
    let Ok(f) = serde_json::from_value::<jarvis_memory::Flow>(v) else {
        return;
    };
    // Nothing is learned from a run without steps, or with more text than a routine may hold.
    let size = serde_json::to_string(&f).expect("a routine is JSON").len();
    if f.steps.is_empty() || size > MAX_FLOW_TEXT {
        return;
    }
    let mut m = MemoryStore::default();
    m.flows.upsert(f);
    // As a file it loses what a routine must not hold (this one was not made by the recorder).
    let t = m.to_json().expect("memory is written");
    let m = MemoryStore::from_json(&t).expect("what was written is read");
    let before = m.flows.find(&r).map(|(f, b)| (f.steps.clone(), b));
    let t = m.to_json().expect("memory is written");
    let back = MemoryStore::from_json(&t).expect("what was written is read");
    let after = back.flows.find(&r).map(|(f, b)| (f.steps.clone(), b));
    assert_eq!(
        after, before,
        "what {r:?} (key {key:?}) finds changes with a restart"
    );
}

/// What the recorder makes of a run is found by the request it was made for, before and after
/// a restart; it holds nothing that went into a secure field and nothing the owner marked as
/// sensitive; and on the very screens it was recorded on it works the same controls.
fn recorded(s: &mut Src<'_>) {
    let task = request(s);
    let mut recorder = Recorder::new(task.clone());
    recorder.set_sensitive_values(vec![SENSITIVE.to_owned()]);
    let screens: Vec<CompactScreen> = (0..1 + s.below(3))
        .map(|_| compact(&tree::screen(s)))
        .collect();
    let mut done: Vec<(Action, &CompactScreen)> = Vec::new();
    for _ in 0..1 + s.below(6) {
        let screen = s.pick(&screens);
        let mut action = screen::action(s, screen);
        let element = action.element().and_then(|i| screen.get(i));
        if let Action::Type {
            text, element: at, ..
        } = &mut action
        {
            let focused = || screen.elements.iter().find(|e| e.focused);
            let field = if at.is_some() { element } else { focused() };
            if field.is_some_and(|e| e.secure) {
                *text = IN_SECURE_FIELD.to_owned();
            } else if s.chance(20) {
                *text = SENSITIVE.to_owned();
            } else if s.chance(40) {
                let words: Vec<&str> = task.split(' ').collect();
                *text = (*s.pick(&words)).to_owned();
            }
        }
        recorder.record(RecordedStep {
            action: action.clone(),
            element,
            screen,
        });
        done.push((action, screen));
    }
    let Some(flow) = recorder.finish(true, 5) else {
        return;
    };
    count("a routine learned from a run");
    let has_values = jarvis_memory::intent::is_slotted(&flow.intent_key);
    let mut m = MemoryStore::default();
    m.flows.upsert(flow);
    let Some((flow, bindings)) = m.flows.find(&task) else {
        // Values that may be more than one (a name goes on, a second request follows) are the
        // model's every time.
        assert!(
            has_values,
            "what was learned from {task:?} is not found by it"
        );
        count("a routine whose values go to the model");
        return;
    };
    let t = m.to_json().expect("memory is written");
    for secret in [IN_SECURE_FIELD, SENSITIVE] {
        assert!(!t.contains(secret), "{secret} is remembered: {t}");
    }
    let back = MemoryStore::from_json(&t).expect("what was written is read");
    // A text that was typed and is not in the request is left out in the file: from there on
    // the routine stays as it is.
    let kept = back.flows.find(&task);
    let kept = kept.unwrap_or_else(|| panic!("what was learned from {task:?} is gone"));
    let t = back.to_json().expect("memory is written");
    let again = MemoryStore::from_json(&t).expect("what was written is read");
    assert_eq!(
        again.flows.find(&task),
        Some(kept),
        "what was learned from {task:?} changes with a second restart"
    );
    // The way back from the page the app was left on is no part of a routine: "Back" pressed
    // before anything else is left out, if more follows.
    let brings_up = |a: &Action| {
        matches!(
            a,
            Action::Wait { .. }
                | Action::OpenApp { .. }
                | Action::OpenUrl { .. }
                | Action::PressHome
        )
    };
    let goes_back = |a: &Action, screen: &CompactScreen| match a {
        Action::Wait { .. } => true,
        Action::Tap { element } => screen.get(*element).is_some_and(|e| {
            e.role == Role::Button && jarvis_memory::intent_key(&e.label) == "back"
        }),
        _ => false,
    };
    let first = done.iter().take_while(|(a, _)| brings_up(a)).count();
    let rest = done.iter().skip(first);
    let end = first + rest.take_while(|(a, screen)| goes_back(a, screen)).count();
    if end < done.len() {
        done.drain(first..end);
    }
    let mut replay = Replayer::new(flow, bindings);
    for (was, screen) in done {
        let Next::Action(is) = replay.next(screen) else {
            count("a recorded step is not replayed");
            return;
        };
        // Text for the field with the cursor names that field now.
        let to_focused = matches!(was, Action::Type { element: None, .. });
        if to_focused {
            let named = is.element().and_then(|i| screen.get(i));
            assert!(named.is_none_or(|e| e.focused), "{was:?} is {is:?} now");
        } else {
            assert_eq!(is.element(), was.element(), "{was:?} is {is:?} now");
        }
        let same = match (&was, &is) {
            // Words of the request are typed as the request has them, without what only sets
            // them off (closing marks, separators, quotes).
            (Action::Type { text: a, .. }, Action::Type { text: b, .. }) => {
                let marks = |c: char| c.is_whitespace() || SET_OFF.contains(c);
                let bare = |t: &str| t.trim_matches(marks).to_lowercase();
                bare(a) == bare(b)
            }
            _ => std::mem::discriminant(&was) == std::mem::discriminant(&is),
        };
        assert!(same, "{was:?} is {is:?} now (task {task:?})");
        count("a recorded step is replayed");
        replay.advance();
    }
}

/// Every store, whole and damaged, and raw text.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    match s.below(8) {
        0 => {
            let t = String::from_utf8_lossy(s.rest()).into_owned();
            let mut s = Src::new(&data[data.len() / 2..]);
            read_memory(&mut s, &t, false);
            let skills = read_skills(&mut s, &t, false);
            read_workflows(&mut s, &t, false, &skills);
            settings(&t);
        }
        1 if s.chance(40) => learned(&mut s),
        1 => recorded(&mut s),
        2 | 3 => {
            let v = memory(&mut s);
            let (t, newer) = damage(&mut s, v);
            read_memory(&mut s, &t, newer);
        }
        4 => {
            let mut p = json!({"denied_apps": [text(&mut s)], "confirm": ["payment", "send_message"],
                               "deny_categories": [], "max_steps": s.u32(), "max_duration_ms": s.u64(),
                               "app_rules": [{"bundle_id_prefix": text(&mut s), "level": "trusted"}]});
            if s.chance(50) {
                p["first_use_approval"] = json!(s.chance(50));
            }
            let (t, _) = damage(&mut s, p.clone());
            settings(&t);
            settings(
                &json!({"policy": p, "known_apps": [{"bundle_id": "a", "name": text(&mut s)}]})
                    .to_string(),
            );
        }
        _ => {
            let v = skills(&mut s);
            let (t, newer) = damage(&mut s, v);
            let store = read_skills(&mut s, &t, newer);
            let v = workflows(&mut s);
            let (t, newer) = damage(&mut s, v);
            read_workflows(&mut s, &t, newer, &store);
        }
    }
}
