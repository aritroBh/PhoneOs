//! The objects of the bridge the Swift shell holds on to: skills, workflows and a run of one,
//! the Live view, both sides of remote control and of the runner's channel, a backup, the wake
//! word.
//! They are called in any order with any text and any number, as a shell with a mistake or a
//! device with bad intentions would have them called.
//!
//! No call panics (as in `ffi`, the panic itself counts, not what the bridge makes of it);
//! what crosses the bridge and comes back is the same; what is stored is read again; a refused
//! event changes nothing; every number the shell draws with can be drawn; and a device that
//! watches sees what the phone's own view shows.

use std::collections::HashMap;
use std::fmt::Debug;
use std::sync::Arc;

use jarvis_core_ffi as f;
use jarvis_proto as p;
use jarvis_skills as sk;

use super::{ffi, remote, runner, screen, session, stored, viewer};
use crate::bytes::Src;
use crate::tally::count;
use crate::text::{opt_text, text};
use crate::tree;

/// `x` after it crossed the bridge and came back.
fn there_and_back<F: From<T>, T: From<F> + Clone + Debug>(x: &T) {
    let back = T::from(F::from(x.clone()));
    // As text: a frame may hold NaN, which equals nothing.
    assert_eq!(format!("{back:?}"), format!("{x:?}"), "lost on the bridge");
}

fn crossings(s: &mut Src<'_>) {
    match s.below(9) {
        0 => {
            let mut screen = tree::screen(s);
            // A tree deeper than the core reads is cut where it enters.
            screen.tree_cut |= p::cut_tree(&mut screen.root);
            there_and_back::<f::Screen, _>(&screen);
            there_and_back::<f::ScreenObservation, _>(&p::Observation::new(screen));
        }
        1 => there_and_back::<f::Policy, _>(&screen::policy(s)),
        2 => there_and_back::<f::SessionConfig, _>(&session::config(s)),
        3 | 4 => {
            let request = runner::request(s);
            there_and_back::<f::RunnerWireRequest, _>(&request);
            there_and_back::<f::RunnerWireReply, _>(&runner::reply(s, &request));
        }
        5 => there_and_back::<f::ConfirmRequest, _>(&question(s, "")),
        6 => {
            let json = stored::skills(s).to_string();
            for skill in sk::SkillStore::from_json(&json)
                .iter()
                .flat_map(|k| k.list())
            {
                there_and_back::<f::Skill, _>(skill);
            }
        }
        7 => {
            let json = stored::workflows(s).to_string();
            for w in (sk::WorkflowStore::from_json(&json).iter()).flat_map(|k| k.list()) {
                there_and_back::<f::Workflow, _>(w);
            }
        }
        _ => {
            there_and_back::<f::TaskSpec, _>(&p::TaskSpec::new(text(s), text(s)));
            there_and_back::<f::ModelRequest, _>(&asked(s));
        }
    }
}

fn asked(s: &mut Src<'_>) -> p::ModelRequest {
    p::ModelRequest {
        system: text(s),
        turns: (0..s.below(3))
            .map(|_| p::ChatTurn {
                user: text(s),
                reply: text(s),
            })
            .collect(),
        user: text(s),
        image: None,
        marks: (0..s.below(3))
            .map(|_| p::Mark {
                index: s.u32(),
                frame: p::Rect::new(1.0, 2.0, f64::from(s.u8()), 4.0),
            })
            .collect(),
        max_tokens: s.u32(),
        grammar: opt_text(s, 50),
        json_schema: opt_text(s, 50),
        kind: *s.pick(&[p::RequestKind::Text, p::RequestKind::Vision]),
    }
}

/// A question about the screen with `digest`, or about another one.
fn question(s: &mut Src<'_>, digest: &str) -> p::ConfirmRequest {
    let n = |s: &mut Src<'_>| f64::from(s.u16()) / 64.0;
    let target = s.chance(80).then(|| {
        Box::new(p::ConfirmTarget {
            element: s.chance(70).then(|| u32::from(s.u8())),
            row: s.chance(50).then(|| u32::from(s.u8())),
            node: s.chance(70).then(|| u32::from(s.u8())),
            frame: (s.chance(80)).then(|| p::Rect::new(n(s), n(s), n(s), n(s))),
            point: s.chance(80).then(|| p::Point::new(n(s), n(s))),
            digest: if s.chance(80) {
                digest.to_owned()
            } else {
                text(s)
            },
        })
    });
    p::ConfirmRequest {
        category: *s.pick(&p::RiskCategory::ALL),
        summary: text(s),
        app: s.pick(tree::APPS).0.to_owned(),
        phone_only: s.chance(30),
        target,
        flow_only: s.chance(10),
        ..p::ConfirmRequest::default()
    }
}

fn args(s: &mut Src<'_>) -> HashMap<String, String> {
    let names = ["minutes", "song", "value"];
    (0..s.below(3))
        .map(|_| {
            let name = if s.chance(80) {
                (*s.pick(&names)).to_owned()
            } else {
                text(s)
            };
            (name, text(s))
        })
        .collect()
}

/// One of `ids`, or anything.
fn id(s: &mut Src<'_>, ids: &[String]) -> String {
    if ids.is_empty() || s.chance(15) {
        text(s)
    } else {
        s.pick(ids).clone()
    }
}

fn one_skill(s: &mut Src<'_>) -> f::Skill {
    f::Skill {
        id: format!("skill-{}", s.u8() % 4),
        name: text(s),
        summary: text(s),
        kind: *s.pick(&[
            f::SkillKind::Written,
            f::SkillKind::Learned,
            f::SkillKind::BuiltIn,
        ]),
        triggers: (0..s.below(3)).map(|_| stored::request(s)).collect(),
        instructions: text(s),
        apps: vec!["com.example.shop".to_owned()],
        confine_to_apps: s.chance(30),
        params: Vec::new(),
        flow_keys: (0..s.below(3)).map(|_| text(s)).collect(),
        enabled: !s.chance(20),
        created_ms: s.u64(),
        updated_ms: s.u64(),
        runs: s.u32(),
        last_run_ms: s.chance(50).then(|| s.u64()),
        tools: (0..s.below(3)).map(|_| text(s)).collect(),
        from_file: s.chance(20),
    }
}

fn skills(s: &mut Src<'_>) -> Option<Arc<f::JarvisSkills>> {
    let whole = stored::skills(s);
    let (json, _) = stored::damage(s, whole);
    let store = f::JarvisSkills::new(json).ok()?;
    store.has_load_issues().expect("an answer");
    store.load_issues().expect("a list");
    for _ in 0..12 {
        if s.done() {
            break;
        }
        let ids: Vec<String> = store
            .list()
            .expect("a list")
            .into_iter()
            .map(|k| k.id)
            .collect();
        let id = id(s, &ids);
        match s.below(9) {
            0 | 1 => {
                let skill = one_skill(s);
                if store.upsert(skill.clone()).is_ok() {
                    let kept = store.get(skill.id.clone()).expect("an answer");
                    assert!(kept.is_some(), "a skill that was taken is not there");
                }
            }
            2 => drop(store.set_kind(id, f::SkillKind::Written, s.u64())),
            3 => drop(store.record_run(id, s.u64())),
            4 => {
                let _ = store.remove(id.clone());
                assert_eq!(
                    store.get(id).expect("an answer"),
                    None,
                    "removed, and there"
                );
            }
            5 => {
                let found = store.match_task(stored::request(s)).expect("an answer");
                for m in found.matches {
                    let whole = m.missing.is_empty();
                    let context = store.context_for_match(m);
                    assert!(!whole || context.is_ok(), "a full match cannot be used");
                }
            }
            6 => {
                let _ = store.task_text(id.clone(), args(s));
                let _ = store.context(id, args(s));
            }
            7 => {
                let whole = stored::memory(s);
                let (memory, _) = stored::damage(s, whole);
                let read = jarvis_memory::MemoryStore::from_json(&memory).unwrap_or_default();
                let flows: Vec<String> = read.flows.flows().iter().map(|f| f.id.clone()).collect();
                let tasks = (0..2).map(|_| stored::request(s)).collect();
                let _ = f::learned_flows(memory.clone(), flows.clone(), tasks);
                for flow in flows {
                    let _ = store.promote_flow(memory.clone(), flow, text(s), s.u64());
                }
                let _ = store.promote_flow(memory, text(s), text(s), s.u64());
            }
            _ => {
                let _ = store.context_for_match(f::SkillMatch {
                    skill_id: id,
                    score: s.u32(),
                    args: args(s),
                    matched_trigger: text(s),
                    missing: vec![text(s)],
                    exact: s.chance(50),
                });
            }
        }
    }
    let json = store.to_json().expect("skills are written");
    let back = f::JarvisSkills::new(json).expect("what was written is read");
    assert_eq!(
        back.list().expect("a list"),
        store.list().expect("a list"),
        "skills change when they are stored"
    );
    Some(store)
}

fn weekday(s: &mut Src<'_>) -> f::Weekday {
    f::weekday_from_index(u32::from(s.u8() % 7)).expect("a day")
}

/// What a schedule says, held against going through the minutes of a week.
fn schedule(s: &mut Src<'_>) {
    let days: Vec<f::Weekday> = (0..7)
        .filter_map(|_| s.chance(30).then(|| weekday(s)))
        .collect();
    let at = f::Schedule {
        days: days.clone(),
        hour: s.u8() % 26,
        minute: s.u8() % 62,
    };
    let (today, minute) = (u32::from(s.u8() % 7), u32::from(s.u16()) % 1_460);
    let day = f::weekday_from_index(today).expect("a day");
    let next = f::schedule_minutes_until_next(at.clone(), day, minute);
    let last = f::schedule_minutes_since_last(at.clone(), day, minute);
    let window = u32::from(s.u16()) >> s.below(16);
    let due = f::schedule_is_due(at.clone(), day, minute, window);
    if days.is_empty() || at.hour > 23 || at.minute > 59 || minute > 1_439 {
        assert!(next.is_err() && last.is_err() && due.is_err());
        return;
    }
    let runs = |k: u32| {
        let k = k % 10_080;
        let day = f::weekday_from_index(k / 1_440).expect("a day");
        days.contains(&day) && k % 1_440 == u32::from(at.hour) * 60 + u32::from(at.minute)
    };
    let now = today * 1_440 + minute;
    let until = (0..10_080).find(|k| runs(now + k)).expect("a day has it");
    let since = (0..10_080)
        .find(|k| runs(now + 10_080 - k))
        .expect("a day has it");
    assert_eq!(next.ok(), Some(until), "{at:?} on day {today} at {minute}");
    assert_eq!(last.ok(), Some(since), "{at:?} on day {today} at {minute}");
    assert_eq!(due.ok(), Some(since < window));
}

fn one_workflow(s: &mut Src<'_>) -> Option<f::Workflow> {
    let json = stored::workflows(s).to_string();
    let store = sk::WorkflowStore::from_json(&json).ok()?;
    let mut one: f::Workflow = store.list().first()?.clone().into();
    if s.chance(30) {
        one.id = text(s);
    }
    if s.chance(30) {
        one.name = text(s);
    }
    Some(one)
}

/// A run that is told anything, awaited or not. A refused event changes nothing.
fn workflow_run(s: &mut Src<'_>, skills: &Arc<f::JarvisSkills>) {
    let Some(workflow) = one_workflow(s) else {
        return;
    };
    let limits = if s.chance(70) {
        f::default_run_limits().expect("limits")
    } else {
        f::RunLimits {
            max_steps: s.u32() >> s.below(32),
            max_total_ms: s.u64() >> s.below(64),
            max_wait_ms: s.u64() >> s.below(64),
        }
    };
    let Ok(run) = f::JarvisWorkflowRun::new(workflow, limits) else {
        return;
    };
    let state = || {
        (
            run.awaiting().expect("a state"),
            run.pending().expect("an effect"),
            run.outcome().expect("an outcome"),
            run.current_step().expect("a step"),
            run.is_finished().expect("an answer"),
        )
    };
    let mut now = u64::from(s.u16());
    for _ in 0..40 {
        if s.done() {
            break;
        }
        now = now.saturating_add(u64::from(s.u16()) * 40);
        let event = match s.below(9) {
            0 | 1 => f::WorkflowEvent::Start,
            2 | 3 => f::WorkflowEvent::SessionFinished {
                status: *s.pick(&[f::OutcomeStatus::Success, f::OutcomeStatus::Failed]),
                summary: text(s),
            },
            4 => f::WorkflowEvent::OwnerAnswered {
                yes: s.chance(60),
                text: text(s),
            },
            5 => f::WorkflowEvent::Notified,
            6 => f::WorkflowEvent::WaitElapsed,
            7 if s.chance(20) => f::WorkflowEvent::Cancel,
            _ => f::WorkflowEvent::NotAnswered,
        };
        let before = state();
        match run.step(now, event.clone(), skills.clone()) {
            Ok(_) => count("a workflow takes an event"),
            Err(_) => {
                count("a workflow refuses an event");
                let after = state();
                assert_eq!(after, before, "a refused {event:?} changes the run");
            }
        }
    }
    let _ = run.finish(now);
    assert!(run.is_finished().expect("an answer"));
    assert!(run.outcome().expect("an outcome").is_some());
}

fn workflows(s: &mut Src<'_>) {
    let Some(skills) = skills(s) else {
        return;
    };
    let whole = stored::workflows(s);
    let (json, _) = stored::damage(s, whole);
    let Ok(store) = f::JarvisWorkflows::new(json) else {
        return;
    };
    store.has_load_issues().expect("an answer");
    store.load_issues().expect("a list");
    for _ in 0..10 {
        if s.done() {
            break;
        }
        let ids: Vec<String> = store
            .list()
            .expect("a list")
            .into_iter()
            .map(|w| w.id)
            .collect();
        let id = id(s, &ids);
        match s.below(9) {
            0 | 1 => {
                let Some(w) = one_workflow(s) else {
                    continue;
                };
                if store.upsert(w.clone(), s.u64()).is_ok() {
                    let kept = store.get(w.id.clone()).expect("an answer");
                    assert!(kept.is_some(), "a workflow that was taken is not there");
                }
                store.warnings(w, skills.clone()).expect("a list");
            }
            2 => drop(store.set_enabled(id, s.chance(50), s.u64())),
            3 => drop(store.remove(id)),
            4 => {
                let said = stored::request(s);
                for w in store.match_phrase(said.clone()).expect("a list") {
                    assert!(w.enabled, "a disabled workflow is started by {said:?}");
                }
                for w in store.for_external(text(s)).expect("a list") {
                    assert!(w.enabled, "a disabled workflow is started from outside");
                }
                f::resolve_utterance(skills.clone(), store.clone(), said).expect("an answer");
            }
            5 | 6 => {
                let (day, minute) = (weekday(s), u32::from(s.u16()) % 1_460);
                let window = u32::from(s.u16()) >> s.below(16);
                let _ = store.due(day, minute, window);
                let _ = store.next_scheduled(day, minute);
            }
            _ => {
                let outcome = f::WorkflowOutcome {
                    status: *s
                        .pick(&[f::WorkflowStatus::Succeeded, f::WorkflowStatus::Interrupted]),
                    steps_run: s.u32(),
                    summary: text(s),
                    failed_step: s.chance(50).then(|| s.u32()),
                };
                let _ = store.record_run(id, s.u64(), outcome);
            }
        }
    }
    let json = store.to_json().expect("workflows are written");
    let back = f::JarvisWorkflows::new(json).expect("what was written is read");
    assert_eq!(
        back.list().expect("a list"),
        store.list().expect("a list"),
        "workflows change when they are stored"
    );
    workflow_run(s, &skills);
}

/// A number the shell or a clock could hand over.
fn number(s: &mut Src<'_>) -> f64 {
    match s.below(10) {
        0 => f64::from_bits(s.u64()),
        1 => f64::NAN,
        2 => 0.0,
        3 => -f64::from(s.u16()),
        _ => f64::from(s.u16()) / 16.0,
    }
}

fn drawable(what: &str, numbers: &[f64]) {
    assert!(
        numbers.iter().all(|n| n.is_finite()),
        "{what} cannot be drawn: {numbers:?}"
    );
}

/// Looks at a view as the shell does.
fn look(view: &f::JarvisViewer, s: &mut Src<'_>) {
    let query = f::CoreSceneQuery {
        now_ms: number(s),
        reduce_motion: s.chance(30),
        view_width: number(s),
        view_height: number(s),
        image_width: number(s),
        image_height: number(s),
    };
    let c = view.scene(query).expect("a scene");
    drawable(
        "progress and scale",
        &[c.progress, c.display_aspect, c.scale],
    );
    for p in [Some(c.cursor), Some(c.origin), Some(c.cursor_in_view)]
        .into_iter()
        .chain([c.trail_start, c.trail_end])
        .flatten()
    {
        drawable("a point", &[p.x, p.y]);
    }
    drawable("the screen", &[c.screen_size.width, c.screen_size.height]);
    for r in [Some(c.content), c.target_in_view, c.image_in_view]
        .into_iter()
        .flatten()
    {
        drawable("a frame", &[r.x, r.y, r.width, r.height]);
    }
    let status = view.replay_status().expect("a status");
    drawable("the scrubber", &[status.fraction]);
    let t = view.timeline().expect("a timeline");
    for info in &t.screens {
        let screen = view.screen(info.id).expect("an answer");
        let screen = screen.expect("a listed screen is there");
        drawable("a screen", &[info.size.width, info.size.height]);
        for e in &screen.elements {
            let r = e.frame;
            drawable("an element", &[r.x, r.y, r.width, r.height]);
        }
    }
    let _ = view.approval_target().expect("an answer");
}

fn view_config(s: &mut Src<'_>) -> f::CoreViewerConfig {
    f::CoreViewerConfig {
        max_steps: s.u32() >> s.below(32),
        frames_enabled: s.chance(50),
        known_apps: vec![p::AppInfo::new("com.example.shop", "Shop").into()],
        own_apps: vec!["dev.jarvis.app".to_owned()],
        rules: s.chance(30).then(|| screen::policy(s).into()),
    }
}

/// What the shell could tell a view, in any order. `digest`: of the last screen it was told.
fn update(s: &mut Src<'_>, digest: &mut String) -> f::CoreViewerUpdate {
    let effect = |s: &mut Src<'_>, digest: &str| -> f::Effect {
        match s.below(9) {
            0 | 1 => p::Effect::Observe { screenshot: false },
            2 => p::Effect::Infer(asked(s)),
            3..=5 => p::Effect::Act(runner::command(s)),
            6 => p::Effect::Confirm(question(s, digest)),
            7 => p::Effect::AskUser { question: text(s) },
            _ => p::Effect::CallTool(p::ToolCall {
                name: text(s),
                args: serde_json::json!({ "text": text(s) }),
            }),
        }
        .into()
    };
    match s.below(16) {
        0 => f::CoreViewerUpdate::Started {
            task_id: format!("task-{}", s.u8()),
        },
        1 => f::CoreViewerUpdate::Prompt { text: text(s) },
        2..=5 => f::CoreViewerUpdate::Effect {
            effect: effect(s, digest),
            number: u64::from(s.u8()),
        },
        6 => f::CoreViewerUpdate::Progress {
            progress: p::Progress {
                step: u32::from(s.u8()),
                app: opt_text(s, 50),
                waiting_for_unlock: s.chance(20),
                ..p::Progress::default()
            }
            .into(),
        },
        7 | 8 => f::CoreViewerUpdate::ConfirmationPending {
            request: question(s, digest).into(),
        },
        9 => f::CoreViewerUpdate::QuestionPending,
        10 => f::CoreViewerUpdate::AwaitingUnlock,
        11 | 12 => {
            let mut screen = tree::screen(s);
            p::cut_tree(&mut screen.root);
            *digest = jarvis_observe::screen_digest(&screen).to_hex();
            let observation = p::Observation::new(screen).into();
            f::CoreViewerUpdate::EffectCompleted {
                effect: p::Effect::Observe { screenshot: false }.into(),
                event: f::Event::Observed { observation },
            }
        }
        13 | 14 => f::CoreViewerUpdate::EffectCompleted {
            effect: effect(s, digest),
            event: ffi::event(s),
        },
        _ => f::CoreViewerUpdate::Finished {
            status: *s.pick(&[f::OutcomeStatus::Success, f::OutcomeStatus::Blocked]),
        },
    }
}

fn replay_action(s: &mut Src<'_>) -> f::CoreReplayAction {
    match s.below(9) {
        0 => f::CoreReplayAction::StepBack,
        1 => f::CoreReplayAction::StepForward,
        2 => f::CoreReplayAction::TogglePlay,
        3 => f::CoreReplayAction::ScrubTo { number: s.u32() },
        4 => f::CoreReplayAction::ScrubFraction {
            fraction: number(s),
        },
        5 => f::CoreReplayAction::SetSpeed {
            speed: f::CoreReplaySpeed::Double,
        },
        6 => f::CoreReplayAction::NextSpeed,
        7 => f::CoreReplayAction::Reset,
        _ => f::CoreReplayAction::GoLive,
    }
}

fn live_view(s: &mut Src<'_>) {
    let config = view_config(s);
    let view = f::JarvisViewer::new(config.clone()).expect("a view");
    let mut digest = String::new();
    let (mut gen, mut seq, mut next) = (1u64, 0u64, 1u32);
    for _ in 0..40 {
        if s.done() {
            break;
        }
        if s.chance(4) {
            // The deltas of another phone, to a view that has its own run.
            (gen, seq) = (gen + u64::from(s.chance(10)), seq + 1);
            let delta = viewer::delta(s, gen, seq, &mut next).to_string();
            view.apply_delta(delta.into_bytes()).expect("an answer");
            view.needs_resync().expect("an answer");
        } else {
            view.feed(update(s, &mut digest)).expect("a fed view");
        }
        if s.chance(25) {
            let status = view.replay(replay_action(s), number(s), s.chance(30));
            drawable("the scrubber", &[status.expect("a status").fraction]);
        }
        if s.chance(25) {
            look(&view, s);
        }
    }
    let bytes = view.encode().expect("a timeline is written");
    let back = f::JarvisViewer::decoded(bytes.clone(), config).expect("what was written is read");
    assert_eq!(
        back.encode().expect("a timeline is written"),
        bytes,
        "a timeline read back is another one"
    );
    look(&back, s);
}

/// The hub of the phone, the devices connected to it, and what each of them shows.
struct Remote {
    hub: Arc<f::JarvisRemoteHub>,
    now: u64,
    links: Vec<Link>,
}

struct Link {
    conn: u64,
    client: Arc<f::JarvisRemoteClient>,
    view: Arc<f::JarvisViewer>,
}

impl Remote {
    /// Carries out what the hub wants done, and what that leads to.
    fn carry(&mut self, effects: Vec<f::HubEffect>) {
        let mut waiting = std::collections::VecDeque::from(effects);
        while let Some(effect) = waiting.pop_front() {
            match effect {
                f::HubEffect::Send { conn_id, bytes } => {
                    let size = bytes.len() as u64;
                    let written = self.hub.written(conn_id, size, self.now);
                    waiting.extend(written.expect("an answer"));
                    let Some(link) = self.links.iter().find(|l| l.conn == conn_id) else {
                        continue;
                    };
                    let got = link
                        .client
                        .receive_all(bytes)
                        .expect("the phone's own bytes");
                    let mut out: Vec<Vec<u8>> = Vec::new();
                    for e in got.events {
                        if let f::ClientEvent::Send { bytes } = e {
                            out.push(bytes);
                        }
                    }
                    for v in got.viewer {
                        let bytes = match v {
                            f::RemoteViewerEvent::Delta { bytes }
                            | f::RemoteViewerEvent::Snapshot { bytes, .. } => bytes,
                            _ => continue,
                        };
                        let applied = link.view.apply_delta(bytes).expect("an answer");
                        if matches!(applied, f::CoreDeltaApplied::NeedsResync { .. }) {
                            count("a device asks for the whole view");
                            out.extend(link.client.request_resync().ok().flatten());
                        }
                    }
                    for bytes in out {
                        let answer = self.hub.receive(conn_id, bytes, self.now);
                        waiting.extend(answer.expect("an answer"));
                    }
                }
                f::HubEffect::Close { conn_id, .. } => self.links.retain(|l| l.conn != conn_id),
                f::HubEffect::Decide {
                    approved, category, ..
                } if approved => assert!(
                    f::remotely_approvable(category).expect("an answer"),
                    "a device approves {category:?}"
                ),
                _ => {}
            }
        }
    }
}

/// A view's timeline without the names of the pictures, which stay on the phone.
fn sent(view: &f::JarvisViewer) -> serde_json::Value {
    let bytes = view.encode().expect("a timeline is written");
    let mut t: serde_json::Value = serde_json::from_slice(&bytes).expect("JSON");
    for screen in t["screens"].as_array_mut().into_iter().flatten() {
        screen.as_object_mut().map(|o| o.remove("frame_key"));
    }
    t
}

/// A device that may watch the layout alone gets nothing that stands on the screen.
fn nothing_to_read(timeline: &serde_json::Value) {
    for screen in screens(timeline) {
        assert_eq!(screen["bundle_id"], "", "an app is named: {screen}");
        assert!(
            screen.get("app_name").is_none(),
            "an app is named: {screen}"
        );
        for e in screen["elements"].as_array().into_iter().flatten() {
            assert!(e.get("label").is_none(), "words of the screen: {e}");
        }
    }
}

/// `v` without every text the layout alone does not have.
fn without_words(mut v: serde_json::Value) -> serde_json::Value {
    let mut open = vec![&mut v];
    while let Some(v) = open.pop() {
        match v {
            serde_json::Value::Object(o) => {
                for word in [
                    "label",
                    "app_name",
                    "bundle_id",
                    "caption",
                    "text",
                    "app",
                    "url",
                    "host",
                    "role",
                ] {
                    o.remove(word);
                }
                open.extend(o.values_mut());
            }
            serde_json::Value::Array(a) => open.extend(a),
            _ => {}
        }
    }
    v
}

fn screens(timeline: &serde_json::Value) -> &[serde_json::Value] {
    timeline["screens"].as_array().map_or(&[], Vec::as_slice)
}

/// Whether a device shows the phone's `screen` as `there`: the same, or with elements left out
/// where all of them do not fit one message, and then it says so.
fn is_shown_as(screen: &serde_json::Value, there: &serde_json::Value) -> bool {
    if screen == there {
        return true;
    }
    let elements = |v: &serde_json::Value| v["elements"].as_array().cloned().unwrap_or_default();
    let (all, some) = (elements(screen), elements(there));
    let mut cut = screen.clone();
    cut["elements"] = there["elements"].clone();
    cut["elements_truncated"] = serde_json::json!(true);
    cut == *there && some.len() < all.len() && some.iter().all(|e| all.contains(e))
}

fn device_message(s: &mut Src<'_>, pending: Option<u64>) -> f::ClientMessage {
    match s.below(9) {
        0 => f::ClientMessage::StartTask { text: text(s) },
        1 => f::ClientMessage::RunSkill {
            id: text(s),
            args: args(s),
        },
        2 => f::ClientMessage::RunWorkflow { id: text(s) },
        3 => f::ClientMessage::Cancel,
        4 | 5 => f::ClientMessage::Decision {
            request_id: pending.unwrap_or_else(|| s.u64()),
            approved: s.chance(70),
        },
        6 => f::ClientMessage::Subscribe,
        7 => f::ClientMessage::ListSkills,
        _ => f::ClientMessage::Ping,
    }
}

fn phone_event(s: &mut Src<'_>, ids: &[String]) -> f::LocalEvent {
    match s.below(8) {
        0 => f::LocalEvent::SessionStarted {
            task_id: s.chance(50).then(|| s.u64() & 7),
            device_id: s.chance(50).then(|| id(s, ids)),
        },
        1 | 2 => f::LocalEvent::Progress {
            progress: p::Progress {
                step: u32::from(s.u8()),
                app: opt_text(s, 50),
                ..p::Progress::default()
            }
            .into(),
            screen: s.chance(60).then(|| {
                let mut screen = tree::screen(s);
                p::cut_tree(&mut screen.root);
                screen.into()
            }),
        },
        3 | 4 => f::LocalEvent::ConfirmRequested {
            request: question(s, "").into(),
        },
        5 => f::LocalEvent::ConfirmResolved {
            request_id: s.u64(),
            approved: s.chance(50),
        },
        6 => f::LocalEvent::SessionFinished {
            task_id: s.chance(50).then(|| s.u64() & 7),
            outcome: p::Outcome {
                status: p::OutcomeStatus::Success,
                summary: text(s),
                steps: s.u32(),
                duration_ms: s.u64(),
            }
            .into(),
        },
        _ => f::LocalEvent::CatalogChanged {
            skills: vec![f::CatalogEntry {
                id: text(s),
                name: text(s),
                summary: text(s),
            }],
            workflows: Vec::new(),
        },
    }
}

fn remote_control(s: &mut Src<'_>) {
    let (store, credentials) = remote::paired();
    let hub = f::JarvisRemoteHub::new(store.clone(), text(s)).expect("a stored hub is read");
    let ids: Vec<String> = hub
        .devices()
        .expect("a list")
        .into_iter()
        .map(|d| d.id)
        .collect();
    let config = view_config(s);
    let phone = f::JarvisViewer::new(config).expect("a view");
    let mut w = Remote {
        hub: hub.clone(),
        now: 10_000,
        links: Vec::new(),
    };
    let mut digest = String::new();
    let mut conn = 100;
    if s.chance(80) {
        for id in &ids {
            let may = f::RemotePermissions {
                start_tasks: true,
                see_progress: true,
                see_screen_text: s.chance(60),
                approve: s.chance(70),
            };
            let fx = hub.set_permissions(w.now, id.clone(), may);
            w.carry(fx.expect("a paired device"));
            let fx = hub.set_watch_screen(w.now, id.clone(), true);
            w.carry(fx.expect("a paired device"));
        }
    }
    for round in 0..50 {
        if s.done() {
            break;
        }
        w.now += u64::from(s.u8()) * 8;
        let link = (!w.links.is_empty()).then(|| s.below(w.links.len()));
        let who = id(s, &ids);
        // The devices connect first, most of the time.
        let effects = match if round < 2 { 0 } else { s.below(20) } {
            0 | 1 => {
                let k = s.below(credentials.len());
                let json = credentials[k].to_json().to_string();
                let client =
                    f::JarvisRemoteClient::connect(json, remote::entropy(s.u8() | 1).into());
                let client = client.expect("stored credentials");
                conn += 1;
                let (view, seed) = (f::JarvisViewer::new(view_config(s)), s.u8());
                w.links.push(Link {
                    conn,
                    client: client.clone(),
                    view: view.expect("a view"),
                });
                let entropy = remote::entropy(seed.wrapping_add(90)).to_vec();
                let fx = hub.connection_opened(conn, w.now, entropy);
                w.carry(fx.unwrap_or_default());
                // It watches from the start.
                match client.start_watching() {
                    Ok(bytes) => hub.receive(conn, bytes, w.now),
                    Err(_) => continue,
                }
            }
            2..=4 => {
                let Some(link) = link.map(|k| &w.links[k]) else {
                    continue;
                };
                let pending = hub.pending_request_id().expect("an answer");
                match link.client.send(device_message(s, pending)) {
                    Ok(bytes) => hub.receive(link.conn, bytes, w.now),
                    Err(_) => continue,
                }
            }
            5 => {
                let Some(link) = link.map(|k| &w.links[k]) else {
                    continue;
                };
                let asked = match s.below(3) {
                    0 => link.client.stop_watching(),
                    1 => link.client.start_watching(),
                    _ => link.client.request_resync().map(Option::unwrap_or_default),
                };
                hub.receive(link.conn, asked.unwrap_or_default(), w.now)
            }
            6 | 7 => hub.local_event(w.now, phone_event(s, &ids)),
            8 => hub.set_permissions(
                w.now,
                who,
                f::RemotePermissions {
                    start_tasks: s.chance(70),
                    see_progress: s.chance(70),
                    see_screen_text: s.chance(50),
                    approve: s.chance(70),
                },
            ),
            9 => hub.set_watch_screen(w.now, who, s.chance(60)),
            10 if s.chance(30) => hub.revoke_device(w.now, who),
            10 => hub.tick(w.now),
            11 => {
                let _ = hub.rename_device(w.now, who, text(s));
                hub.store_write_failed()
            }
            12 => {
                let entropy = remote::entropy(s.u8()).to_vec();
                let _ = hub.open_pairing(w.now, entropy.clone());
                let _ = hub.announcement(entropy);
                let _ = hub.pending_devices().expect("a list");
                if s.chance(50) {
                    let _ = hub.cancel_pairing();
                }
                continue;
            }
            13 => {
                // Bytes nobody made, to a connection of their own.
                conn += 1;
                let _ = hub.connection_opened(conn, w.now, remote::entropy(7).to_vec());
                hub.receive(conn, s.bytes(80).to_vec(), w.now)
            }
            14 if link.is_some() && s.chance(20) => {
                let gone = w.links.remove(link.unwrap_or(0));
                hub.connection_closed(gone.conn, w.now)
            }
            _ => {
                let fed = phone.feed_and_stream(update(s, &mut digest), hub.clone(), w.now);
                let fed = fed.expect("a fed view");
                assert_eq!(fed.hub_error, None);
                Ok(fed.effects)
            }
        };
        w.carry(effects.unwrap_or_default());
        let _ = hub.is_authenticated(s.u64()).expect("an answer");
        let _ = hub.watch_screen(id(s, &ids));
        let _ = hub.device_locked_until_ms(id(s, &ids));
    }
    // A screen may wait a moment (`MIN_SCREEN_INTERVAL_MS`); after that whoever still watches
    // shows what the phone's own view shows.
    for _ in 0..4 {
        w.now += 300;
        let fx = hub.tick(w.now);
        w.carry(fx.expect("a tick"));
    }
    let whole = sent(&phone);
    let devices = hub.devices().expect("a list");
    for link in &w.links {
        let watching = hub.is_watching(link.conn).expect("an answer");
        if !watching || link.view.needs_resync().expect("an answer") {
            continue;
        }
        let id = link.client.device_id().expect("an answer");
        let device = devices.iter().find(|d| Some(&d.id) == id.as_ref());
        let (mut here, mut there) = (whole.clone(), sent(&link.view));
        if device.is_some_and(|d| d.permissions.see_screen_text) {
            count("a device watches to the end");
        } else {
            count("a device watches the layout alone to the end");
            nothing_to_read(&there);
            (here, there) = (without_words(here), without_words(there));
        }
        for part in [
            "task_id",
            "steps",
            "dropped_steps",
            "current_screen_id",
            "activity",
        ] {
            assert_eq!(there[part], here[part], "a device shows another {part}");
        }
        // Screens replaced while they waited never come; the one in front does.
        let id = &here["current_screen_id"];
        let front = |v: &serde_json::Value| screens(v).iter().any(|s| s["id"] == *id);
        assert_eq!(front(&there), front(&here), "the front screen never comes");
        for screen in screens(&there) {
            assert!(
                screens(&here).iter().any(|s| is_shown_as(s, screen)),
                "a device shows a screen of its own: {screen}"
            );
        }
        look(&link.view, s);
    }
    let json = hub.to_json().expect("the devices are written");
    let back = f::JarvisRemoteHub::new(json, String::new()).expect("what was written is read");
    assert_eq!(
        back.devices().expect("a list"),
        hub.devices().expect("a list"),
        "the devices change when they are stored"
    );
}

/// The runner's channel through the bridge: what one side says is what the other side hears.
fn runner_channel(s: &mut Src<'_>) {
    let key = |n: u8| -> Vec<u8> {
        (0..32)
            .map(|i| n.wrapping_mul(31).wrapping_add(i))
            .collect()
    };
    let client = f::JarvisRunnerClientChannel::with_keys(Some(key(1)), None, key(2));
    let server = f::JarvisRunnerServerChannel::with_keys(Some(key(1)), None, key(3));
    let (client, server) = (client.expect("a key"), server.expect("a key"));
    let mut to_server = client.start().expect("a hello");
    for _ in 0..3 {
        let mut to_client = Vec::new();
        for e in server
            .receive(std::mem::take(&mut to_server), 0)
            .expect("an honest app")
        {
            if let f::RunnerServerEvent::Send { bytes } = e {
                to_client.extend(bytes);
            }
        }
        for e in client.receive(to_client).expect("an honest runner") {
            if let f::RunnerClientEvent::Send { bytes } = e {
                to_server.extend(bytes);
            }
        }
    }
    assert!(client.is_open().expect("an answer") && server.is_open().expect("an answer"));
    for _ in 0..6 {
        if s.done() {
            break;
        }
        let request = runner::request(s);
        let said = f::RunnerWireRequest::from(request.clone());
        let Ok(out) = client.request(said.clone(), u64::MAX) else {
            count("a request the runner's protocol does not take");
            return;
        };
        let heard = server.receive(out.bytes, 0).expect("an honest app");
        let [f::RunnerServerEvent::Request { request, .. }] = heard.as_slice() else {
            panic!("one request was sent, {heard:?} came");
        };
        assert_eq!(
            format!("{request:?}"),
            format!("{said:?}"),
            "another request"
        );
        let reply = runner::reply(s, &runner_request(request));
        let said = f::RunnerWireReply::from(reply);
        let bytes = server.reply(out.request_id, said.clone()).expect("a reply");
        let heard = client.receive(bytes).expect("an honest runner");
        let [f::RunnerClientEvent::Reply { reply, .. }] = heard.as_slice() else {
            panic!("one reply was sent, {heard:?} came");
        };
        let cut = |r: &f::RunnerWireReply| matches!(r, f::RunnerWireReply::Snapshot { snapshot } if snapshot.tree_cut);
        if !cut(reply) || cut(&said) {
            assert_eq!(format!("{reply:?}"), format!("{said:?}"), "another reply");
        }
        count("a request and its reply through the bridge");
    }
}

fn runner_request(r: &f::RunnerWireRequest) -> jarvis_runner::Request {
    r.clone().into()
}

fn wake(s: &mut Src<'_>) {
    let engine = f::JarvisWake::new().expect("the engine");
    for _ in 0..4 {
        for d in engine.feed(s.bytes(3_000).to_vec()).expect("an answer") {
            drawable("a detection", &[f64::from(d.score), d.at_seconds]);
        }
        if s.chance(20) {
            engine.reset().expect("an answer");
        }
    }
    engine.work().expect("an answer");
}

/// A backup made, opened and taken over: what the phone wrote opens, and what the preview says
/// is what happens. (`backup` has the files a stranger makes and the encrypted ones.)
fn backups(s: &mut Src<'_>) {
    let stores = |s: &mut Src<'_>| f::BackupStores {
        skills_json: stored::skills(s).to_string(),
        workflows_json: stored::workflows(s).to_string(),
        memory_json: if s.chance(5) {
            text(s)
        } else {
            stored::memory(s).to_string()
        },
    };
    let (from, now) = (stores(s), s.u64());
    let (settings, history) = (opt_text(s, 50), opt_text(s, 50));
    let summary = f::backup_summary(from.clone());
    let weak = opt_text(s, 20).filter(|t| f::backup_passphrase_problem(t.clone()).is_some());
    let made = f::make_backup(
        from,
        settings.clone(),
        history.clone(),
        text(s),
        now,
        weak.clone(),
        Vec::new(),
    );
    let (summary, file) = match (summary, made) {
        (Ok(summary), Ok(file)) => (summary, file),
        (Err(why), Err(also)) => return assert_eq!(why, also),
        // More values or depth in what the shell gave than a file may hold.
        (Ok(_), Err(f::BackupFileError::PartTooLarge { .. })) => return,
        (Ok(_), Err(why)) => {
            assert!(weak.is_some(), "no file: {why}");
            assert!(matches!(why, f::BackupFileError::WeakPassphrase { .. }));
            return;
        }
        (Err(why), Ok(_)) => panic!("a file of a phone that cannot be read: {why}"),
    };
    assert_eq!(weak, None, "a file with a passphrase that is easy to guess");
    assert_eq!(f::backup_needs_passphrase(file.clone()), Ok(false));
    let backup = f::JarvisBackup::open(file, opt_text(s, 30)).expect("what was written is read");
    let info = backup.info();
    assert_eq!(info.made_ms, now);
    assert_eq!((info.settings_json, info.history_json), (settings, history));
    assert_eq!((info.newer, info.unknown_parts), (Vec::new(), 0));
    assert_eq!(info.refused, [], "something it wrote is refused");

    let to = stores(s);
    let Ok(plan) = backup.plan(to.clone(), now) else {
        return;
    };
    let lines = (plan.skills.len(), plan.workflows.len(), plan.routines.len());
    let counted = [summary.skills, summary.workflows, summary.routines].map(|n| n as usize);
    assert_eq!(lines, counted.into(), "another number than the summary's");
    let take = f::BackupTake {
        skills: s.chance(70),
        workflows: s.chance(70),
        routines: s.chance(70),
    };
    let merge = |stores: &f::BackupStores| {
        let merged = backup.merge(stores.clone(), take, now);
        merged.expect("the plan could read this phone")
    };
    let merged = merge(&to);
    let added = |fate: f::BackupFate| fate == f::BackupFate::Added;
    // What the owner left out stays out, and a store without anything new stays as it is.
    assert_eq!(
        merged.skills_json.is_some(),
        take.skills && plan.skills.iter().any(|l| added(l.fate))
    );
    assert_eq!(
        merged.workflows_json.is_some(),
        take.workflows && plan.workflows.iter().any(|l| added(l.fate))
    );
    assert_eq!(
        merged.memory_json.is_some(),
        take.routines && plan.routines.iter().any(|l| added(l.fate))
    );
    if merged.memory_json.is_some() || merged.skills_json.is_some() {
        count("a backup taken over through the bridge");
    }
    let after = f::BackupStores {
        skills_json: merged.skills_json.unwrap_or(to.skills_json),
        workflows_json: merged.workflows_json.unwrap_or(to.workflows_json),
        memory_json: merged.memory_json.unwrap_or(to.memory_json),
    };
    let again = merge(&after);
    assert_eq!((again.skills_json, again.workflows_json), (None, None));
    // The app's own objects read what it saves now.
    f::JarvisSkills::new(after.skills_json).expect("the skills are read");
    f::JarvisWorkflows::new(after.workflows_json).expect("the workflows are read");
    let task = p::TaskSpec::new("a", "b").into();
    f::JarvisSession::new(p::SessionConfig::default().into(), task, after.memory_json)
        .expect("the memory is read");
}

/// The levels a backup's settings are compared by are the ones the gate goes by.
fn app_levels(s: &mut Src<'_>) {
    let policy = screen::policy(s);
    let apps: Vec<String> = (0..5)
        .map(|_| {
            if s.chance(70) {
                s.pick(tree::APPS).0.to_owned()
            } else {
                text(s)
            }
        })
        .collect();
    let levels = f::backup_app_levels(policy.clone().into(), apps.clone()).expect("an answer");
    assert_eq!(levels.len(), apps.len());
    for (app, found) in apps.iter().zip(levels) {
        let level = jarvis_safety::app_level(&policy, app);
        assert_eq!(found.level, level.into(), "{app:?}");
        assert!(
            found.by_rule || level == jarvis_safety::mode_level(&policy),
            "{app:?}: no rule, and not the mode's level"
        );
    }
}

/// One object, called in any way.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    match s.below(16) {
        0 | 1 => crossings(&mut s),
        2 | 3 => drop(skills(&mut s)),
        4..=6 => workflows(&mut s),
        7 => schedule(&mut s),
        8..=10 => live_view(&mut s),
        11 | 12 => remote_control(&mut s),
        13 | 14 => runner_channel(&mut s),
        _ if s.chance(5) => wake(&mut s),
        _ if s.chance(80) => backups(&mut s),
        _ if s.chance(50) => app_levels(&mut s),
        _ => {
            let t = text(&mut s);
            let _ = f::remote_task_problem(t.clone()).expect("an answer");
            f::remote_phone_recognised(t.clone(), t);
        }
    }
}
