//! GAP-19: the owner answers in Jarvis, so Jarvis is in front afterwards. The app the task was in
//! comes back by itself, once, and the model goes on there without a step of its own.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen};
use jarvis_proto::{
    Effect, Event, ModelOutput, Observation, Role, RunnerCommand, RunnerResult, Screen,
    SessionConfig, SkillContext, TaskSpec, TimedEvent, ToolResult, ToolSpec,
};

const OWN: &str = "dev.jarvis.app";
const SHOP: &str = "com.example.shop";
const ASK: &str = r#"{"action":"ask_user","question":"Which colour?"}"#;

fn page(app: &str, name: &str, label: &str) -> Screen {
    let button = node(Role::Button, label, rect(16.0, 300.0, 200.0, 44.0));
    screen(app, name, app_root(name, vec![button]), false)
}

fn shop() -> Screen {
    page(SHOP, "Shop", "Black")
}

fn jarvis() -> Screen {
    page(OWN, "Jarvis", "Stop")
}

fn setup() -> SessionConfig {
    let mut c = config();
    c.agent_bundle_ids = vec![OWN.to_owned()];
    c
}

struct Drive {
    s: Session,
    now: u64,
}

impl Drive {
    /// A task whose first look shows `front`; the model is asked next.
    fn on(front: &Screen, c: SessionConfig) -> Self {
        let task = TaskSpec::new("t", "Buy the headphones");
        let mut d = Self {
            s: Session::new(c, task, MemoryStore::new()),
            now: 0,
        };
        assert!(matches!(d.at(Event::Start), Effect::Observe { .. }));
        assert!(matches!(d.sees(front), Effect::Infer(_)));
        d
    }

    fn at(&mut self, event: Event) -> Effect {
        self.now += 100;
        self.s.step(TimedEvent::new(self.now, event))
    }

    fn sees(&mut self, front: &Screen) -> Effect {
        self.at(Event::Observed(Observation::new(front.clone())))
    }

    fn says(&mut self, text: &str) -> Effect {
        self.at(Event::ModelOutput(ModelOutput { text: text.into() }))
    }

    fn answered(&mut self) -> Effect {
        assert!(matches!(self.says(ASK), Effect::AskUser { .. }));
        let text = "Black".to_owned();
        let look = self.at(Event::UserAnswer { text });
        assert!(matches!(look, Effect::Observe { .. }));
        look
    }

    fn ok(&mut self) -> Effect {
        self.at(Event::ActResult(RunnerResult::ok()))
    }
}

fn launches(e: &Effect, app: &str) -> bool {
    matches!(e, Effect::Act(RunnerCommand::LaunchApp { bundle_id }) if bundle_id == app)
}

/// After the answer Jarvis (or the Home Screen, on the way out of it) is in front: the shop comes
/// back, no step is counted, and the next prompt shows the shop and the answer.
#[test]
fn after_an_answer_the_app_comes_back_by_itself() {
    for between in [jarvis(), home_screen()] {
        let mut d = Drive::on(&shop(), setup());
        d.answered();
        let steps = d.s.progress().step;
        let back = d.sees(&between);
        assert!(launches(&back, SHOP), "{back:?}");
        assert!(matches!(d.ok(), Effect::Observe { .. }));
        let Effect::Infer(request) = d.sees(&shop()) else {
            panic!("the model goes on")
        };
        assert_eq!(d.s.progress().step, steps);
        assert!(request.user.contains("Black"), "{}", request.user);
        assert!(!request.user.contains("own app is in front"));
        // Once: when it does not come back the model decides.
        assert!(matches!(d.says(ASK), Effect::AskUser { .. }));
    }
}

/// It does not come back twice, and a launch that fails leaves the decision to the model.
#[test]
fn an_app_that_does_not_come_back_is_the_models_to_open() {
    for reply in [
        RunnerResult::ok(),
        RunnerResult::err("no"),
        RunnerResult::unanswered("late"),
    ] {
        let mut d = Drive::on(&shop(), setup());
        d.answered();
        assert!(launches(&d.sees(&jarvis()), SHOP));
        assert!(matches!(
            d.at(Event::ActResult(reply)),
            Effect::Observe { .. }
        ));
        let Effect::Infer(request) = d.sees(&jarvis()) else {
            panic!("the model decides")
        };
        assert!(request.user.contains("own app is in front"));
    }
}

/// Nothing is brought back when nothing was left: the answer came from another device, the owner
/// went somewhere else, or the question was asked at home or in Jarvis itself.
#[test]
fn an_app_comes_back_only_from_jarvis_or_home() {
    let mail = page("com.apple.mobilemail", "Mail", "Inbox");
    for (asked, seen) in [
        (shop(), shop()),
        (shop(), mail),
        (home_screen(), jarvis()),
        (jarvis(), jarvis()),
    ] {
        let mut d = Drive::on(&asked, setup());
        d.answered();
        let next = d.sees(&seen);
        assert!(matches!(next, Effect::Infer(_)), "{next:?}");
    }
}

/// The owner approves a tool in Jarvis: the tool runs, and the app comes back after it. A "no"
/// brings nothing back.
#[test]
fn after_an_approved_tool_the_app_comes_back() {
    let tool: ToolSpec = serde_json::from_value(serde_json::json!({
        "name": "send_report", "description": "Sends the report", "tier": "native",
        "risk": "send_message", "self_contained": true
    }))
    .unwrap();
    let call = r#"{"action":"call_tool","name":"send_report","args":{}}"#;
    for approved in [true, false] {
        let mut c = setup();
        c.tools = vec![tool.clone()];
        let mut d = Drive::on(&shop(), c);
        assert!(matches!(d.says(call), Effect::Confirm(_)));
        let next = d.at(Event::phone_decision(approved));
        if !approved {
            assert!(matches!(next, Effect::Infer(_)), "{next:?}");
            continue;
        }
        assert!(matches!(next, Effect::CallTool(_)), "{next:?}");
        let look = d.at(Event::ToolResult(ToolResult {
            ok: true,
            output: "sent".into(),
            error: None,
            unanswered: false,
        }));
        assert!(matches!(look, Effect::Observe { .. }));
        assert!(launches(&d.sees(&jarvis()), SHOP));
    }
}

/// The owner says yes and goes to Mail, so nothing is done. When they are on the Home Screen
/// later, they left the shop themselves: it does not come back.
#[test]
fn a_yes_that_came_to_nothing_brings_nothing_back_later() {
    let buy = page(SHOP, "Shop", "Buy now");
    let mail = page("com.apple.mobilemail", "Mail", "Inbox");
    let mut d = Drive::on(&buy, setup());
    let tap = format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(&buy, "Buy now")
    );
    let asked = d.says(&tap);
    assert!(matches!(asked, Effect::Confirm(_)), "{asked:?}");
    let look = d.at(Event::phone_decision(true));
    assert!(matches!(look, Effect::Observe { .. }), "{look:?}");
    let next = d.sees(&mail);
    assert!(matches!(next, Effect::Infer(_)), "{next:?}");
    // The owner locks the phone and unlocks it while the model computes.
    let wait = d.at(Event::DeviceLocked);
    assert!(matches!(wait, Effect::AwaitUnlock { .. }), "{wait:?}");
    let look = d.at(Event::DeviceUnlocked);
    assert!(matches!(look, Effect::Observe { .. }), "{look:?}");
    let next = d.sees(&home_screen());
    assert!(matches!(next, Effect::Infer(_)), "{next:?}");
}

/// A skill that works only in its own apps is not taken to another one.
#[test]
fn a_confined_skill_comes_back_only_to_its_own_apps() {
    for (apps, back) in [(vec![SHOP], true), (vec!["com.apple.mobilenotes"], false)] {
        let mut c = setup();
        c.skill = Some(SkillContext {
            id: "colours".into(),
            name: "Colours".into(),
            instructions: String::new(),
            apps: apps.into_iter().map(str::to_owned).collect(),
            confine_to_apps: true,
            ..SkillContext::default()
        });
        let mut d = Drive::on(&shop(), c);
        d.answered();
        let next = d.sees(&jarvis());
        assert_eq!(launches(&next, SHOP), back, "{next:?}");
    }
}

/// The phone locks while the app is brought back: after the unlock the model goes on with what is
/// there.
#[test]
fn a_lock_while_the_app_comes_back() {
    let mut d = Drive::on(&shop(), setup());
    d.answered();
    assert!(launches(&d.sees(&jarvis()), SHOP));
    let wait = d.at(Event::ActResult(RunnerResult::device_locked()));
    assert!(matches!(wait, Effect::AwaitUnlock { .. }), "{wait:?}");
    assert!(matches!(
        d.at(Event::DeviceUnlocked),
        Effect::Observe { .. }
    ));
    assert!(matches!(d.sees(&shop()), Effect::Infer(_)));
}
