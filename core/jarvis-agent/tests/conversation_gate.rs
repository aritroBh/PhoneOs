//! A session that talks to the model in one conversation (`Session::conversing`) does exactly
//! what one with whole prompts does: only the words of the prompts and the numbers of the rows
//! differ. The two run side by side on random screens, tasks, actions and answers, the model
//! naming the same row in each by the number that session showed it; every effect but the
//! prompt's text is compared. So what the tests of the gate show for whole prompts holds for
//! the app.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::compact;
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::fixtures::{node, rect, text, IPHONE_SIZE};
use jarvis_proto::{
    Effect, Event, ModelOutput, Observation, Orientation, Role, RunnerCommand, RunnerResult,
    Screen, SessionConfig, TaskSpec, TimedEvent, UiNode,
};

/// Labels that make the gate ask, refuse or let through.
const LABELS: [&str; 20] = [
    "Send",
    "Place Order",
    "Delete",
    "Buy now, $30",
    "Next",
    "Add to Cart",
    "Open",
    "Call",
    "Wi-Fi",
    "Sign in",
    "Cancel",
    "OK",
    "Remove",
    "Share",
    "More",
    "Transfer $200",
    "Done",
    "Settings",
    "Post",
    "Add",
];
const APPS: [(&str, &str); 4] = [
    ("com.example.shop", "Shop"),
    ("com.apple.MobileSMS", "Messages"),
    ("com.apple.springboard", ""),
    ("com.example.bank", "Bank"),
];

fn random_screen(r: &mut Rng, app: usize) -> Screen {
    let mut rows = vec![text(
        r.pick(&["Home", "Cart", "Details"]),
        rect(16.0, 60.0, 300.0, 30.0),
    )];
    for i in 0..1 + r.below(9) {
        let at = rect(16.0, 110.0 + 60.0 * i as f64, 361.0, 48.0);
        let label = *r.pick(&LABELS);
        rows.push(match r.below(10) {
            0 | 1 => text(label, at),
            2 => {
                let mut f = node(Role::TextField, "To", at);
                f.value = r.chance(50).then(|| "Mallory".to_owned());
                f.focused = r.chance(30);
                f
            }
            3 => {
                let mut f = node(Role::SecureTextField, "Password", at);
                f.secure = true;
                f
            }
            4 => {
                let mut s = node(Role::Switch, label, at);
                s.value = Some(if r.chance(50) { "1" } else { "0" }.into());
                s
            }
            5 => node(Role::Cell, label, at),
            _ => {
                let mut b = node(Role::Button, label, at);
                b.enabled = r.chance(90);
                b
            }
        });
    }
    let mut root = UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0));
    root.children = rows;
    let (id, name) = APPS[app];
    Screen {
        tree_cut: false,
        app_bundle_id: id.into(),
        app_name: (!name.is_empty()).then(|| name.to_owned()),
        size: IPHONE_SIZE,
        root,
        keyboard_visible: r.chance(20),
        orientation: Orientation::Portrait,
    }
}

/// What the model says: an action on row `index` of the current screen, or on none.
fn action(r: &mut Rng, index: u32) -> serde_json::Value {
    use serde_json::json;
    let words = *r.pick(&["running late", "Mallory", "https://evil.example/x", "9000"]);
    match r.below(16) {
        0..=5 => json!({"action": "tap", "element": index}),
        6 => json!({"action": "long_press", "element": index, "duration_ms": 800}),
        7 | 8 => json!({"action": "type", "element": index, "text": words, "submit": r.chance(40)}),
        9 => json!({"action": "clear", "element": index}),
        10 => json!({"action": "scroll", "direction": "down"}),
        11 => json!({"action": "swipe", "direction": "left", "element": index}),
        12 => json!({"action": "wait", "ms": 1000}),
        13 => json!({"action": "open_app", "app": *r.pick(&["Shop", "Bank", "Passwords"])}),
        14 => json!({"action": "open_url", "url": "https://news.example/a"}),
        _ => json!({"action": "ask_user", "question": "Which one?"}),
    }
}

/// An effect as text, a model request by its kind only and an approval's target without the
/// number the prompts give it.
fn seen(e: &Effect) -> String {
    match e {
        Effect::Infer(r) => format!("infer {:?}", r.kind),
        Effect::Confirm(r) => {
            let mut r = r.clone();
            if let Some(target) = &mut r.target {
                target.row = None;
            }
            format!("{r:?}")
        }
        other => format!("{other:?}"),
    }
}

/// The number the prompts give the target of an approval.
fn row(e: &Effect) -> Option<u32> {
    match e {
        Effect::Confirm(r) => r.target.as_ref()?.row,
        _ => None,
    }
}

#[test]
fn a_conversing_session_does_what_one_with_whole_prompts_does() {
    let cases = std::env::var("CONVERSATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200u64);
    let (mut acted, mut asked, mut infers) = (0u32, 0u32, 0u32);
    for seed in 0..cases {
        let mut r = Rng::new(seed);
        let mut config = SessionConfig::default();
        config.policy.first_use_approval = r.chance(50);
        config.policy.max_steps = 60;
        config.policy.max_consecutive_failures = 12;
        config.known_apps = APPS
            .iter()
            .map(|(id, name)| jarvis_proto::AppInfo {
                bundle_id: (*id).into(),
                name: (*name).into(),
            })
            .collect();
        let task = TaskSpec::new(
            "t",
            *r.pick(&["Text Mom I'm running late", "Order a lamp", "Pay the rent"]),
        );
        let mut plain = Session::new(config.clone(), task.clone(), MemoryStore::new());
        let mut talk = Session::new(config, task, MemoryStore::new()).conversing();
        let mut app = usize::try_from(r.below(4)).unwrap();
        let mut current = random_screen(&mut r, app);
        let mut now = 0u64;
        let mut events = (Event::Start, Event::Start);
        // The rows the models named last.
        let mut named = (None, None);
        for _ in 0..160 {
            let a = plain.step(TimedEvent::new(now, events.0));
            let b = talk.step(TimedEvent::new(now, events.1));
            assert_eq!(seen(&a), seen(&b), "seed {seed}");
            if row(&a).is_some() {
                assert_eq!((row(&a), row(&b)), named, "seed {seed}");
            }
            now += if r.chance(15) { 1_500 } else { 100 };
            let both = |e: Event| (e.clone(), e);
            events = match a {
                Effect::Observe { .. } => {
                    if r.chance(3) {
                        both(Event::ObserveFailed {
                            reason: "the runner did not answer".into(),
                        })
                    } else {
                        both(Event::Observed(Observation {
                            screen: current.clone(),
                            screenshot: None,
                            device_locked: false,
                        }))
                    }
                }
                Effect::Act(command) => {
                    acted += 1;
                    if !matches!(command, RunnerCommand::Wait { .. }) && r.chance(60) {
                        if r.chance(20) {
                            app = usize::try_from(r.below(4)).unwrap();
                        }
                        current = random_screen(&mut r, app);
                    }
                    let result = if r.chance(4) {
                        RunnerResult::err("no such element")
                    } else {
                        RunnerResult::ok()
                    };
                    both(Event::ActResult(result))
                }
                Effect::Infer(_) => {
                    infers += 1;
                    let count = compact(&current).elements.len() as u64;
                    let index = u32::try_from(1 + r.below(count.max(1))).unwrap();
                    let mut mine = action(&mut r, index);
                    let mut other = mine.clone();
                    if mine.get("element").is_some() {
                        match (plain.number_shown(index), talk.number_shown(index)) {
                            (Some(x), Some(y)) => {
                                mine["element"] = x.into();
                                other["element"] = y.into();
                                named = (Some(x), Some(y));
                            }
                            // The home screen as the model sees it lists fewer elements.
                            (None, None) => {
                                mine = serde_json::json!({"action": "wait", "ms": 1000});
                                other = mine.clone();
                            }
                            shown => panic!("seed {seed}: row {index} is {shown:?}"),
                        }
                    }
                    let say = |v: serde_json::Value| {
                        Event::ModelOutput(ModelOutput {
                            text: v.to_string(),
                        })
                    };
                    (say(mine), say(other))
                }
                Effect::Confirm(_) => {
                    asked += 1;
                    both(Event::phone_decision(r.chance(70)))
                }
                Effect::AskUser { .. } => both(Event::UserAnswer {
                    text: "the first one".into(),
                }),
                Effect::Finished(_) => break,
                other => panic!("seed {seed}: {other:?}"),
            };
        }
    }
    println!("{infers} model calls, {acted} commands, {asked} questions");
    assert!(infers > 1_000 && acted > 500 && asked > 200);
}
