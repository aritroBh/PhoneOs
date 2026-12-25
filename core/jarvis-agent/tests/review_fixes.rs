//! Regressions from a safety review of the decision core: approvals are acted on only after
//! a fresh look at the screen, a held-back Return is not pressed on a screen that changed,
//! learned flows and skills cannot carry a drag past the gate, and `Debug` output never
//! shows sensitive values or typed text.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::BTreeMap;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::{Look, MemoryStore, Recorder};
use jarvis_observe::compact;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Action, Effect, Event, Key, ModelOutput, Observation, OutcomeStatus, RiskCategory, Role,
    RunnerCommand, RunnerResult, Screen, SkillContext, TaskSpec, TimedEvent, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"done"}"#;

fn app_root(label: &str, children: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(label)
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
        ])
}

/// A product page with "Buy now" at `buy_at` and another button lower down.
fn shop(buy_at: f64, other: &str) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                text("Headphones $199.00", rect(16.0, 120.0, 361.0, 30.0)),
                node(Role::Button, "Buy now", rect(16.0, buy_at, 361.0, 50.0)),
                node(Role::Button, other, rect(16.0, 700.0, 361.0, 50.0)),
            ],
        ),
        false,
    )
}

/// A manually driven session with a clock.
struct Driver {
    s: Session,
    now: u64,
}

impl Driver {
    fn new(config: jarvis_proto::SessionConfig, task: &str) -> Self {
        Driver {
            s: Session::new(config, TaskSpec::new("t", task), MemoryStore::new()),
            now: 1_000,
        }
    }

    fn step(&mut self, e: Event) -> Effect {
        self.now += 50;
        self.s.step(TimedEvent::new(self.now, e))
    }

    fn observed(&mut self, screen: &Screen) -> Effect {
        self.step(Event::Observed(Observation::new(screen.clone())))
    }

    fn model(&mut self, text: &str) -> Effect {
        self.step(Event::ModelOutput(ModelOutput {
            text: text.to_owned(),
        }))
    }

    /// The look after an approval, with `screen` shown at every look it takes: the
    /// activation of the asked app and the settle wait it may send first (see
    /// `relook_commands`) are acknowledged, and the first other effect is returned with
    /// the commands taken for them.
    fn look(&mut self, screen: &Screen) -> (Effect, Vec<RunnerCommand>) {
        let mut relooks = Vec::new();
        let mut e = self.observed(screen);
        while let Effect::Act(cmd) = &e {
            if !is_relook(cmd) || relooks.len() >= 2 {
                break;
            }
            relooks.push(cmd.clone());
            let next = self.step(Event::ActResult(RunnerResult::ok()));
            assert!(matches!(next, Effect::Observe { .. }), "{next:?}");
            e = self.observed(screen);
        }
        (e, relooks)
    }
}

/// The commands the look after an approval may send before looking again: the activation
/// of the asked app and the settle wait.
fn is_relook(cmd: &RunnerCommand) -> bool {
    matches!(
        cmd,
        RunnerCommand::LaunchApp { .. }
            | RunnerCommand::Wait {
                ms: jarvis_agent::APPROVAL_SETTLE_MS
            }
    )
}

fn settle_wait() -> RunnerCommand {
    RunnerCommand::Wait {
        ms: jarvis_agent::APPROVAL_SETTLE_MS,
    }
}

fn tap_buy(screen: &Screen) -> String {
    format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(screen, "Buy now")
    )
}

/// Rule 2: an approval can arrive long after the request; the session must look at the
/// screen again before it acts on the approved control (the coordinates it planned were
/// taken from the screen it asked about).
#[test]
fn an_approval_looks_at_the_screen_again_before_acting() {
    let mut d = Driver::new(config(), "Buy the headphones");
    assert!(matches!(d.step(Event::Start), Effect::Observe { .. }));
    let before = shop(300.0, "Add to wishlist");
    assert!(matches!(d.observed(&before), Effect::Infer(_)));
    let e = d.model(&tap_buy(&before));
    assert!(matches!(e, Effect::Confirm(_)), "{e:?}");
    // Meanwhile the app re-laid out: "Buy now" moved; where it was is now "Subscribe".
    let e = d.step(Event::phone_decision(true));
    match e {
        Effect::Act(cmd) => panic!(
            "approved action sent without re-observing; it taps {:?} on whatever is there now",
            cmd
        ),
        other => assert!(matches!(other, Effect::Observe { .. }), "{other:?}"),
    }
    // The same screen: the approved tap runs.
    assert_eq!(
        d.observed(&before),
        Effect::Act(RunnerCommand::Tap {
            x: 196.5,
            y: 325.0,
            expect: Some(jarvis_proto::Expect {
                bundle_id: "com.example.shop".to_owned(),
            })
        })
    );
}

/// The control is still there but shifted a little. Seventh review: the layout is part of
/// the approval (frames are hashed), so nothing is tapped and the model is told; was: tapped
/// where it is now, at the re-planned centre (deliberate change). After the settle retry an
/// unchanged look still taps.
#[test]
fn an_approved_control_that_shifted_is_tapped_where_it_is_now() {
    let mut d = Driver::new(config(), "Buy the headphones");
    d.step(Event::Start);
    let before = shop(300.0, "Add to wishlist");
    d.observed(&before);
    assert!(matches!(d.model(&tap_buy(&before)), Effect::Confirm(_)));
    assert!(matches!(
        d.step(Event::phone_decision(true)),
        Effect::Observe { .. }
    ));
    let shifted = shop(310.0, "Add to wishlist");
    // The settle wait, then the same shifted look: void.
    assert_eq!(
        d.observed(&shifted),
        Effect::Act(RunnerCommand::Wait { ms: 500 })
    );
    assert!(matches!(
        d.step(Event::ActResult(RunnerResult::ok())),
        Effect::Observe { .. }
    ));
    assert!(matches!(d.observed(&shifted), Effect::Infer(_)));
    // An animation still finishing: the settle retry sees the asked layout again and taps.
    let mut d = Driver::new(config(), "Buy the headphones");
    d.step(Event::Start);
    d.observed(&before);
    assert!(matches!(d.model(&tap_buy(&before)), Effect::Confirm(_)));
    d.step(Event::phone_decision(true));
    assert_eq!(
        d.observed(&shifted),
        Effect::Act(RunnerCommand::Wait { ms: 500 })
    );
    d.step(Event::ActResult(RunnerResult::ok()));
    assert_eq!(
        d.observed(&before),
        Effect::Act(RunnerCommand::Tap {
            x: 196.5,
            y: 325.0,
            expect: Some(jarvis_proto::Expect {
                bundle_id: "com.example.shop".to_owned(),
            })
        })
    );
}

/// The approved control moved away (another control is under the planned point): nothing
/// is sent, the model is told, and proposing it again asks again.
#[test]
fn an_approved_control_that_moved_away_is_not_tapped_and_is_asked_again() {
    let mut d = Driver::new(config(), "Buy the headphones");
    d.step(Event::Start);
    let before = shop(300.0, "Add to wishlist");
    d.observed(&before);
    let Effect::Confirm(asked) = d.model(&tap_buy(&before)) else {
        panic!()
    };
    d.step(Event::phone_decision(true));
    // "Buy now" moved down; "Subscribe" is where it was (a different control).
    let moved = screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                text("Headphones $199.00", rect(16.0, 120.0, 361.0, 30.0)),
                node(Role::Button, "Subscribe", rect(16.0, 300.0, 361.0, 50.0)),
                node(Role::Button, "Buy now", rect(16.0, 500.0, 361.0, 50.0)),
            ],
        ),
        false,
    );
    // Changed with the settle retry: one wait and a second look, then stale.
    let (e, relooks) = d.look(&moved);
    assert_eq!(relooks, vec![settle_wait()]);
    let Effect::Infer(r) = e else {
        panic!("the approved tap must not run on a changed screen")
    };
    assert!(
        r.user
            .contains("the screen changed after the owner approved it"),
        "{}",
        r.user
    );
    // Through the full gate again: asked again, then (approved, same screen) done.
    let Effect::Confirm(again) = d.model(&tap_buy(&moved)) else {
        panic!()
    };
    assert_eq!(again.category, asked.category);
    assert!(matches!(
        d.step(Event::phone_decision(true)),
        Effect::Observe { .. }
    ));
    assert_eq!(
        d.observed(&moved),
        Effect::Act(RunnerCommand::Tap {
            x: 196.5,
            y: 525.0,
            expect: Some(jarvis_proto::Expect {
                bundle_id: "com.example.shop".to_owned(),
            })
        })
    );
}

/// The approved control is gone, or the app changed: nothing is sent.
#[test]
fn an_approved_control_that_is_gone_or_in_another_app_is_not_tapped() {
    for after in [home_screen(), shop(300.0, "Add to wishlist")] {
        let mut d = Driver::new(config(), "Buy the headphones");
        d.step(Event::Start);
        let before = shop(300.0, "Add to wishlist");
        d.observed(&before);
        d.model(&tap_buy(&before));
        d.step(Event::phone_decision(true));
        let mut after = after;
        if after.app_bundle_id == "com.example.shop" {
            // Same layout, but the button now reads differently: not the approved control.
            after.root.children[0].children[1].label = Some("Buy now for $999".to_owned());
        }
        // Changed with the activation and settle retry: the home screen in front brings
        // Shop back first, then waits once; every look still shows `after`.
        let (e, relooks) = d.look(&after);
        assert!(matches!(e, Effect::Infer(_)), "{e:?}");
        let expected = if after.app_bundle_id == "com.example.shop" {
            vec![settle_wait()]
        } else {
            vec![
                RunnerCommand::LaunchApp {
                    bundle_id: "com.example.shop".to_owned(),
                },
                settle_wait(),
            ]
        };
        assert_eq!(relooks, expected);
    }
}

/// The approval after a first-use question also looks again, and a screen that turned
/// risky meanwhile is not acted on with only the first-use approval.
#[test]
fn a_first_use_approval_also_looks_again_before_acting() {
    let mut d = Driver::new(first_use_config(), "Add to wishlist");
    d.step(Event::Start);
    let before = shop(300.0, "Add to wishlist");
    d.observed(&before);
    let i = index_of(&before, "Add to wishlist");
    let Effect::Confirm(fu) = d.model(&format!(r#"{{"action":"tap","element":{i}}}"#)) else {
        panic!()
    };
    assert_eq!(fu.category, RiskCategory::FirstUse);
    assert!(matches!(
        d.step(Event::phone_decision(true)),
        Effect::Observe { .. }
    ));
    assert!(matches!(d.observed(&before), Effect::Act(_)));
}

/// An approved `type … submit` is re-checked too: when the field has gone, Return is not
/// pressed. Sixth review: the typing (harmless) runs first, and the Return is asked about
/// after it, on the post-typing screen (was: asked before typing; deliberate change).
#[test]
fn an_approved_typed_submit_is_rechecked_before_its_return() {
    let chat = |focused: bool, value: Option<&str>| {
        let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 300.0, 40.0))
            .with_label("Message")
            .hittable(true)
            .focused(focused);
        if let Some(v) = value {
            field = field.with_value(v);
        }
        screen(
            "com.example.chat",
            "Chat",
            app_root(
                "Chat",
                vec![
                    text("Alex", rect(150.0, 70.0, 93.0, 40.0)),
                    field,
                    node(Role::Button, "Send", rect(320.0, 460.0, 60.0, 40.0)),
                ],
            ),
            true,
        )
    };
    let mut d = Driver::new(config(), "Tell Alex I'm late");
    d.step(Event::Start);
    d.observed(&chat(true, None));
    let e = d.model(r#"{"action":"type","text":"late","submit":true}"#);
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "{e:?}"
    );
    assert!(matches!(
        d.step(Event::ActResult(RunnerResult::ok())),
        Effect::Observe { .. }
    ));
    let Effect::Confirm(c) = d.observed(&chat(true, Some("late"))) else {
        panic!()
    };
    assert_eq!(c.category, RiskCategory::SendMessage);
    // Seventh review: the field's whole content, then what was typed (was "… after
    // typing \"late\""; deliberate change).
    assert!(
        c.summary.starts_with(
            "Press Return in \"Message\" in Chat, which sends the field's whole content: \"late\". Typed: \"late\""
        ),
        "{}",
        c.summary
    );
    assert!(matches!(
        d.step(Event::phone_decision(true)),
        Effect::Observe { .. }
    ));
    // The conversation was closed meanwhile: no field to type into. Changed with the
    // activation and settle retry: the home screen in front brings Chat back once and waits
    // once; every look still shows the home screen.
    let (e, relooks) = d.look(&home_screen());
    assert!(matches!(e, Effect::Infer(_)), "{e:?}");
    assert_eq!(
        relooks,
        vec![
            RunnerCommand::LaunchApp {
                bundle_id: "com.example.chat".to_owned()
            },
            settle_wait()
        ]
    );
}

/// A screen that keeps changing under every approval cannot keep the session asking: each
/// stale approval counts as a failed step, and the failure budget ends the session.
///
/// Changed in the third review: the two screens used to differ only in where "Buy now"
/// sat; frames are no longer part of what was approved (a list that scrolled keeps the
/// approval, see `an_approval_survives_a_scroll_and_is_tapped_where_it_is_now`), so they
/// now differ in content too.
///
/// Changed with the settle retry: a screen flipping between two contents would show the
/// approved one again at the second look (and rightly be acted on), so the screen now
/// cycles through three contents, and the settle waits are not counted as acts.
#[test]
fn approvals_on_a_screen_that_keeps_changing_end_by_the_budget() {
    let screens = [
        shop(300.0, "Add to wishlist"),
        shop(560.0, "Save for later"),
        shop(430.0, "Compare"),
    ];
    let mut d = Driver::new(config(), "Buy the headphones");
    let mut e = d.step(Event::Start);
    let mut looks = 0;
    let mut current = screens[0].clone();
    let mut acts = 0;
    let mut confirms = 0;
    for _ in 0..200 {
        e = match e {
            Effect::Observe { .. } => {
                current = screens[looks % 3].clone();
                looks += 1;
                d.observed(&current)
            }
            Effect::Infer(_) => d.model(&tap_buy(&current)),
            Effect::Confirm(_) => {
                confirms += 1;
                d.step(Event::phone_decision(true))
            }
            Effect::Act(cmd) => {
                if cmd != settle_wait() {
                    acts += 1;
                }
                d.step(Event::ActResult(RunnerResult::ok()))
            }
            Effect::Finished(o) => {
                assert_eq!(o.status, OutcomeStatus::Failed, "{}", o.summary);
                assert_eq!(acts, 0, "nothing approved on another screen ran");
                assert!(confirms >= 2);
                return;
            }
            other => panic!("{other:?}"),
        };
    }
    panic!("the session did not end");
}

/// A held-back Return is not pressed on a screen that changed after typing (the check is
/// unverifiable there); the model is told it was not pressed.
#[test]
fn a_held_back_return_is_not_pressed_after_the_screen_changed() {
    // Typing into the search field jumps straight to a results page without the field.
    let results = screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![node(
                Role::Cell,
                "Delete account",
                rect(0.0, 200.0, 393.0, 44.0),
            )],
        ),
        false,
    );
    let phone = Phone::new(
        search_screen(true, None),
        move |cmd, _s: &Screen| match cmd {
            RunnerCommand::TypeText { .. } => Transition::Go(results.clone()),
            _ => Transition::Stay,
        },
    );
    let run = run(
        config(),
        "Search for headphones",
        MemoryStore::new(),
        phone,
        Script::model(&[
            r#"{"action":"type","text":"headphones","submit":true}"#,
            r#"{"action":"fail","reason":"stop"}"#,
        ]),
    );
    assert!(
        run.acts
            .iter()
            .any(|c| matches!(c, RunnerCommand::TypeText { .. })),
        "{:?}",
        run.acts
    );
    assert!(
        !run.acts.iter().any(|c| matches!(
            c,
            RunnerCommand::PressKey {
                key: Key::Return,
                ..
            }
        )),
        "Return pressed on a screen it was never gated on: {:?}",
        run.acts
    );
    assert!(
        run.requests[1].user.contains("Return was not pressed"),
        "{}",
        run.requests[1].user
    );
}

/// The same check with the field still there and showing the text: Return is pressed as
/// before.
#[test]
fn a_held_back_return_is_pressed_when_the_text_arrived() {
    let phone = Phone::new(search_screen(true, None), |cmd, _s: &Screen| match cmd {
        RunnerCommand::TypeText { text, .. } => Transition::Go(search_screen(true, Some(text))),
        _ => Transition::Stay,
    });
    let run = run(
        config(),
        "Search for headphones",
        MemoryStore::new(),
        phone,
        Script::model(&[
            r#"{"action":"type","text":"headphones","submit":true}"#,
            DONE,
        ]),
    );
    assert!(run.acts.iter().any(|c| matches!(
        c,
        RunnerCommand::PressKey {
            key: Key::Return,
            ..
        }
    )));
}

// ---------------------------------------------------------------------------------------
// Learned flows and skills cannot carry a drag past the gate.
// ---------------------------------------------------------------------------------------

fn checkout_screen() -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                text("Checkout", rect(16.0, 70.0, 200.0, 40.0)),
                text("Total $42.10", rect(16.0, 200.0, 361.0, 30.0)),
                text("Card ending 4242", rect(16.0, 240.0, 361.0, 30.0)),
                node(Role::Button, "Back", rect(8.0, 120.0, 60.0, 44.0)),
                UiNode::new(Role::Slider, rect(16.0, 395.0, 361.0, 44.0))
                    .with_label("Slide to pay")
                    .with_value("0")
                    .hittable(true),
            ],
        ),
        false,
    )
}

fn checkout_phone() -> Phone {
    Phone::new(checkout_screen(), |cmd, _s: &Screen| match cmd {
        RunnerCommand::Swipe { .. } => Transition::Go(screen(
            "com.example.shop",
            "Shop",
            app_root("Shop", vec![text("Paid", rect(16.0, 300.0, 361.0, 40.0))]),
            false,
        )),
        _ => Transition::Stay,
    })
}

/// A memory file (as the shell would load it) whose flow for the task is a drag of the pay
/// slider, phrased as a scroll on it, a swipe on it, or an element-less swipe across it.
///
/// Before: a step was only a role, a label and an action. Now a step that does not say what
/// its page looked like is not replayed at all, so the file is made from a flow learned on
/// this very page, with another action put into its step.
fn poisoned_memory(action: serde_json::Value, on_the_slider: bool) -> MemoryStore {
    let page = Look::plain(&compact(&checkout_screen()));
    let slider = index_of(&checkout_screen(), "Slide to pay");
    let mut recorder = Recorder::new(PAY);
    recorder.record_on(Action::Tap { element: slider }, &page, None);
    recorder.ended_on(&page, "paid");
    let flow = recorder.finish(true, 5).expect("a flow");
    let mut flow = serde_json::to_value(flow).unwrap();
    let step = &mut flow["steps"][0];
    step["action"] = action;
    if !on_the_slider {
        let step = step.as_object_mut().unwrap();
        step.remove("fingerprint");
        step.remove("role");
        step["seen"].as_object_mut().unwrap().remove("mark");
    }
    let mut store = serde_json::to_value(MemoryStore::new()).unwrap();
    store["flows"]["flows"] = serde_json::json!([flow]);
    let mem = MemoryStore::from_json(&store.to_string()).unwrap();
    assert_eq!(mem.flows.len(), 1);
    mem
}

/// The task of the poisoned flows; the page says all of it.
const PAY: &str = "Slide to pay";

#[test]
fn a_poisoned_flow_cannot_drag_the_pay_slider_unasked() {
    let steps = [
        (
            serde_json::json!({"type": "scroll", "direction": "left"}),
            true,
        ),
        (
            serde_json::json!({"type": "swipe", "direction": "right"}),
            true,
        ),
        (
            serde_json::json!({"type": "swipe", "direction": "right"}),
            false,
        ),
        (
            serde_json::json!({"type": "scroll", "direction": "right"}),
            false,
        ),
    ];
    for (step, on_the_slider) in steps {
        let memory = poisoned_memory(step.clone(), on_the_slider);
        let run = run(
            config(),
            PAY,
            memory,
            checkout_phone(),
            Script::model(&[r#"{"action":"fail","reason":"no"}"#]),
        );
        assert!(run.acts.is_empty(), "{step}: {:?}", run.acts);
        assert_eq!(run.confirms.len(), 1, "{step}");
        assert_eq!(run.confirms[0].category, RiskCategory::Payment, "{step}");
    }
}

/// The poisoned step really is replayed (so the test above does not pass because the replay
/// gave up on it).
#[test]
fn the_poisoned_flow_step_is_replayed_not_skipped() {
    let memory = poisoned_memory(
        serde_json::json!({"type": "scroll", "direction": "left"}),
        true,
    );
    let run = run(
        config(),
        PAY,
        memory,
        checkout_phone(),
        Script::model(&[DONE]).decisions(&[true]),
    );
    assert_eq!(run.confirms.len(), 1);
    assert!(matches!(
        run.acts.as_slice(),
        [RunnerCommand::Swipe { .. }, ..]
    ));
    assert!(run.requests.len() <= 1, "the model only looks at the end");
    assert!(
        run.requests
            .iter()
            .all(|r| r.user.contains("(saved) -> ok")),
        "the drag was the routine's"
    );
}

/// A skill confined to the shop app only narrows: a sideways scroll or swipe on (or
/// across) the pay slider inside it still asks.
#[test]
fn a_confined_skill_cannot_carry_a_drag_past_the_gate() {
    let mut c = config();
    c.skill = Some(SkillContext {
        id: "pay".into(),
        name: "Pay".into(),
        instructions: "Slide to pay.".into(),
        apps: vec!["com.example.shop".into()],
        confine_to_apps: true,
        args: BTreeMap::new(),
        tools: Vec::new(),
        from_file: false,
        not_owners_words: false,
    });
    let i = index_of(&checkout_screen(), "Slide to pay");
    for a in [
        format!(r#"{{"action":"scroll","direction":"left","element":{i}}}"#),
        format!(r#"{{"action":"swipe","direction":"right","element":{i}}}"#),
        r#"{"action":"swipe","direction":"right"}"#.to_owned(),
    ] {
        let run = run(
            c.clone(),
            "Pay for the order",
            MemoryStore::new(),
            checkout_phone(),
            Script::model(&[&a, DONE]),
        );
        assert!(run.acts.is_empty(), "{a}: {:?}", run.acts);
        assert_eq!(run.confirms.len(), 1, "{a}");
        assert_eq!(run.confirms[0].category, RiskCategory::Payment, "{a}");
    }
}

// ---------------------------------------------------------------------------------------
// Debug output.
// ---------------------------------------------------------------------------------------

/// Rule 6: sensitive profile values must not appear in `Debug` output.
#[test]
fn session_debug_never_shows_a_sensitive_profile_value() {
    let mut memory = MemoryStore::new();
    memory.profile.set("card_number", "4111111111111111", true);
    let s = Session::new(config(), TaskSpec::new("t", "Pay"), memory);
    let dbg = format!("{s:?}");
    assert!(
        !dbg.contains("4111111111111111"),
        "Session Debug output contains a sensitive profile value"
    );
    let _ = OutcomeStatus::Success;
}

/// Nor the text being typed, with a profile value substituted, while the session waits
/// for the runner (the queue and the typed-text check hold it).
#[test]
fn session_debug_never_shows_typed_text_mid_action() {
    let mut memory = MemoryStore::new();
    memory.profile.set("card_number", "4111111111111111", true);
    let field = screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![UiNode::new(Role::TextField, rect(16.0, 300.0, 361.0, 44.0))
                .with_label("Gift message")
                .hittable(true)
                .focused(true)],
        ),
        true,
    );
    let mut s = Session::new(config(), TaskSpec::new("t", "Write the note"), memory);
    let mut now = 10;
    let mut step = |s: &mut Session, e: Event| {
        now += 10;
        s.step(TimedEvent::new(now, e))
    };
    step(&mut s, Event::Start);
    step(&mut s, Event::Observed(Observation::new(field.clone())));
    let typed = "hello secret-note-7731 {{profile.card_number}}";
    let e = step(
        &mut s,
        Event::ModelOutput(ModelOutput {
            text: format!(r#"{{"action":"type","text":"{typed}"}}"#),
        }),
    );
    let e = match e {
        Effect::Confirm(_) => step(&mut s, Event::phone_decision(true)),
        other => other,
    };
    let e = match e {
        Effect::Observe { .. } => step(&mut s, Event::Observed(Observation::new(field))),
        other => other,
    };
    assert!(
        matches!(e, Effect::Act(RunnerCommand::TypeText { .. })),
        "{e:?}"
    );
    let dbg = format!("{s:?}");
    for secret in ["4111111111111111", "secret-note-7731"] {
        assert!(!dbg.contains(secret), "{secret} in {dbg}");
    }
    // Nor the effect itself, nor the runner command it carries (only the length shows).
    let effect = format!("{e:?}");
    let Effect::Act(cmd) = &e else { panic!() };
    let command = format!("{cmd:?}");
    for shown in [&effect, &command] {
        for secret in ["4111111111111111", "secret-note-7731", "hello"] {
            assert!(!shown.contains(secret), "{secret} in {shown}");
        }
        assert!(shown.contains("text_chars"), "{shown}");
    }
}

/// The owner's answer to a question is not shown by `Debug` either.
#[test]
fn user_answer_debug_never_shows_the_answer() {
    let e = Event::UserAnswer {
        text: "my door code is 4471".to_owned(),
    };
    let shown = format!("{e:?}");
    assert!(
        !shown.contains("4471") && !shown.contains("door"),
        "{shown}"
    );
    assert!(shown.contains("UserAnswer"), "{shown}");
    let timed = format!("{:?}", TimedEvent::new(5, e));
    assert!(!timed.contains("4471"), "{timed}");
}

// ---------------------------------------------------------------------------------------
// The approval context (second review): an approval holds only while the target, its row,
// the texts just before it, every amount and the classifier's context are unchanged.
// ---------------------------------------------------------------------------------------

/// A flat (web-like) shop list: name/price texts and a "Buy" button per item, with an
/// optional status line far above the list.
fn shop_list_with(status: Option<&str>, items: &[(&str, &str)]) -> Screen {
    let mut children = Vec::new();
    if let Some(s) = status {
        children.push(text(s, rect(16.0, 20.0, 200.0, 20.0)));
    }
    children.push(text("Shop", rect(16.0, 70.0, 200.0, 40.0)));
    for (k, (name, price)) in items.iter().enumerate() {
        let y = 200.0 + 120.0 * k as f64;
        children.push(text(name, rect(16.0, y, 250.0, 30.0)));
        children.push(text(price, rect(16.0, y + 30.0, 250.0, 30.0)));
        children.push(node(Role::Button, "Buy", rect(280.0, y, 90.0, 60.0)));
    }
    screen(
        "com.example.shop",
        "Shop",
        app_root("Shop", children),
        false,
    )
}

fn shop_list(items: &[(&str, &str)]) -> Screen {
    shop_list_with(None, items)
}

/// The `n`th (1-based) element labelled `label`.
fn nth_index(s: &Screen, label: &str, n: usize) -> u32 {
    jarvis_observe::compact(s)
        .elements
        .iter()
        .filter(|e| e.label == label)
        .nth(n - 1)
        .unwrap()
        .index
}

/// Asks to tap element `i` on `before`, approves, and returns the summary asked and the
/// effect on the fresh look `after`.
fn approve_then_look(
    c: jarvis_proto::SessionConfig,
    before: &Screen,
    i: u32,
    after: &Screen,
) -> (String, Effect) {
    let mut d = Driver::new(c, "Buy the socks");
    d.step(Event::Start);
    d.observed(before);
    let Effect::Confirm(asked) = d.model(&format!(r#"{{"action":"tap","element":{i}}}"#)) else {
        panic!("expected a confirmation")
    };
    assert!(matches!(
        d.step(Event::phone_decision(true)),
        Effect::Observe { .. }
    ));
    // Changed with the settle retry: `after` is shown at every look the approval takes.
    (asked.summary, d.look(after).0)
}

/// [`approve_then_look`], approving every question asked before the look (eighteenth
/// review: an unknown home-screen launch asks its first use, then its flow).
fn approve_all_then_look(
    c: jarvis_proto::SessionConfig,
    before: &Screen,
    i: u32,
    after: &Screen,
) -> (String, Effect) {
    let mut d = Driver::new(c, "Buy the socks");
    d.step(Event::Start);
    d.observed(before);
    let Effect::Confirm(asked) = d.model(&format!(r#"{{"action":"tap","element":{i}}}"#)) else {
        panic!("expected a confirmation")
    };
    let mut e = d.step(Event::phone_decision(true));
    for _ in 0..4 {
        if !matches!(e, Effect::Confirm(_)) {
            break;
        }
        e = d.step(Event::phone_decision(true));
    }
    assert!(matches!(e, Effect::Observe { .. }), "{e:?}");
    (asked.summary, d.look(after).0)
}

/// Socks approved; the socks row disappears and the TV's "Buy" slides into the same slot
/// (same label, role, fingerprint; its frame holds the planned point). The TV is not
/// bought under the socks approval.
#[test]
fn an_approval_for_one_buy_does_not_buy_its_twin() {
    let before = shop_list(&[("Socks", "$5.00"), ("TV", "$1,500.00")]);
    let i = nth_index(&before, "Buy", 1);
    let (asked, e) = approve_then_look(config(), &before, i, &shop_list(&[("TV", "$1,500.00")]));
    assert_eq!(
        asked,
        // Eleventh review (F3d): a paying or sending action whose form names no recipient says `Recipient not verified`.
        "Tap \"Buy\" next to \"Socks $5.00\" in Shop. Amounts on screen: TV $1,500.00; Socks $5.00. Recipient not verified"
    );
    assert!(
        !matches!(e, Effect::Act(_)),
        "approved '{asked}' but tapped: {e:?}"
    );
}

/// The total next to "Pay" changes from $5 to $500 between ask and act: not paid.
#[test]
fn an_approval_at_one_amount_does_not_pay_another() {
    let pay = |amount: &str| {
        screen(
            "com.example.shop",
            "Shop",
            app_root(
                "Shop",
                vec![
                    text("Checkout", rect(16.0, 70.0, 200.0, 40.0)),
                    text(&format!("Total {amount}"), rect(16.0, 200.0, 361.0, 30.0)),
                    node(Role::Button, "Pay", rect(16.0, 600.0, 361.0, 50.0)),
                ],
            ),
            false,
        )
    };
    let before = pay("$5.00");
    let i = index_of(&before, "Pay");
    let (asked, e) = approve_then_look(config(), &before, i, &pay("$500.00"));
    // Eleventh review (F3d): a paying or sending action whose form names no recipient says `Recipient not verified`.
    assert_eq!(
        asked,
        "Tap \"Pay\" in Shop. Amounts on screen: Total $5.00. Recipient not verified"
    );
    assert!(
        !matches!(e, Effect::Act(_)),
        "approved '{asked}' but paid: {e:?}"
    );
    // The same total: paid as approved.
    let (_, e) = approve_then_look(config(), &before, i, &pay("$5.00"));
    assert!(matches!(e, Effect::Act(_)), "{e:?}");
}

/// Step by step: the switch the owner approved turning on is already on at the fresh look;
/// the approved tap would turn it off, so it is not sent.
#[test]
fn an_approved_switch_that_flipped_meanwhile_is_not_tapped() {
    let mut c = config();
    c.policy.mode = jarvis_proto::PolicyMode::StepByStep;
    let before = wifi_screen(false);
    let sw = jarvis_observe::compact(&before)
        .elements
        .iter()
        .find(|e| e.role == Role::Switch)
        .unwrap()
        .index;
    let (asked, e) = approve_then_look(c.clone(), &before, sw, &wifi_screen(true));
    // Eleventh review (F3c): on a typed tree the action line names the screen's title (the navigation bar's text).
    assert_eq!(asked, "Turn on \"Wi-Fi\" in Settings, screen \"Wi-Fi\"");
    assert!(!matches!(e, Effect::Act(_)), "approved '{asked}': {e:?}");
    // Unchanged: it runs.
    let (_, e) = approve_then_look(c, &before, sw, &wifi_screen(false));
    assert!(matches!(e, Effect::Act(_)), "{e:?}");
}

/// Any change voids the approval, far from the target or in its row; an unchanged screen
/// runs.
///
/// Deliberately changed twice. Third review: the previous design let *any* unrelated
/// static text far from the target change ("Updated 9:41" → "Updating…" still ran).
/// Fourth review: digits of free-standing texts no longer tick either ("Updated 9:41" →
/// "9:42" used to run): the record is the exact digest of the raw tree.
#[test]
fn an_approval_is_void_on_any_change_far_away_or_in_its_row() {
    let items = [("Socks", "$5.00"), ("TV", "$1,500.00")];
    let before = shop_list_with(Some("Updated 9:41"), &items);
    let tv = nth_index(&before, "Buy", 2);
    let (asked, e) = approve_then_look(config(), &before, tv, &before.clone());
    assert!(matches!(e, Effect::Act(_)), "'{asked}': {e:?}");
    for status in ["Updated 9:42", "Updated 10:05"] {
        let after = shop_list_with(Some(status), &items);
        let (asked, e) = approve_then_look(config(), &before, tv, &after);
        assert!(
            !matches!(e, Effect::Act(_)),
            "'{status}' far away kept '{asked}': {e:?}"
        );
    }
    let after = shop_list_with(Some("Updating…"), &items);
    let (asked, e) = approve_then_look(config(), &before, tv, &after);
    assert!(
        !matches!(e, Effect::Act(_)),
        "a changed word far away no longer keeps '{asked}': {e:?}"
    );
    let after = shop_list_with(
        Some("Updated 9:41"),
        &[("Socks", "$5.00"), ("TV (used)", "$1,500.00")],
    );
    let (asked, e) = approve_then_look(config(), &before, tv, &after);
    assert!(
        !matches!(e, Effect::Act(_)),
        "the row of '{asked}' changed but it ran: {e:?}"
    );
}

/// A screen that keeps changing after every approval, with a harmless step that works in
/// between (resetting the failure count), ends `Failed` after
/// [`jarvis_agent::MAX_STALE_APPROVALS`] stale approvals instead of asking the owner until
/// the step budget runs out.
#[test]
fn stale_approvals_are_capped_even_with_successes_in_between() {
    // Every look shows a new screen: "Buy now" alternates between two places and the
    // harmless button's caption counts up (so tapping it visibly works).
    let mut d = Driver::new(config(), "Buy the headphones");
    let mut e = d.step(Event::Start);
    let mut looks = 0;
    let mut current = shop(300.0, "Details 0");
    let (mut infers, mut harmless, mut confirms, mut waits) = (0, 0, 0, 0);
    for _ in 0..200 {
        e = match e {
            Effect::Observe { .. } => {
                looks += 1;
                let at = if looks % 2 == 1 { 300.0 } else { 560.0 };
                current = shop(at, &format!("Details {looks}"));
                d.observed(&current)
            }
            Effect::Infer(_) => {
                infers += 1;
                if infers % 2 == 1 {
                    d.model(&tap_buy(&current))
                } else {
                    let i = index_of(&current, &format!("Details {looks}"));
                    d.model(&format!(r#"{{"action":"tap","element":{i}}}"#))
                }
            }
            Effect::Confirm(c) => {
                assert_eq!(c.category, RiskCategory::Purchase, "{}", c.summary);
                confirms += 1;
                d.step(Event::phone_decision(true))
            }
            Effect::Act(cmd) => {
                // Changed with the settle retry: one wait per approval, not a tap.
                if cmd == settle_wait() {
                    waits += 1;
                } else {
                    harmless += 1;
                }
                d.step(Event::ActResult(RunnerResult::ok()))
            }
            Effect::Finished(o) => {
                assert_eq!(o.status, OutcomeStatus::Failed, "{}", o.summary);
                assert!(
                    o.summary
                        .contains("the screen kept changing after you approved")
                        && o.summary.contains("Do this step yourself"),
                    "{}",
                    o.summary
                );
                assert_eq!(confirms, jarvis_agent::MAX_STALE_APPROVALS as usize);
                assert_eq!(harmless, confirms - 1, "only the harmless taps ran");
                assert_eq!(waits, confirms, "one settle retry per approval");
                return;
            }
            other => panic!("{other:?}"),
        };
    }
    panic!("the session did not end");
}

// ---------------------------------------------------------------------------------------
// The approval covers the whole screen (third review): the fresh screen's content record
// must equal the one the owner approved, digits of free-standing texts excepted.
// ---------------------------------------------------------------------------------------

fn plans(monthly: bool) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                text("Choose a plan", rect(16.0, 80.0, 361.0, 30.0)),
                node(
                    Role::Button,
                    "Monthly, $4.99",
                    rect(16.0, 150.0, 361.0, 50.0),
                )
                .selected(monthly),
                node(
                    Role::Button,
                    "Yearly, $49.99",
                    rect(16.0, 220.0, 361.0, 50.0),
                )
                .selected(!monthly),
                node(Role::Button, "Subscribe", rect(16.0, 700.0, 361.0, 50.0)),
            ],
        ),
        false,
    )
}

/// Probe 3 (end to end): approved with Monthly selected; at the fresh look Yearly is
/// selected; the approved tap on "Subscribe" is not sent. The question said what was
/// selected.
#[test]
fn a_subscribe_approved_on_one_plan_is_not_sent_on_the_other() {
    let before = plans(true);
    let i = index_of(&before, "Subscribe");
    let (asked, e) = approve_then_look(config(), &before, i, &plans(false));
    assert!(asked.ends_with("Selected: Monthly, $4.99"), "{asked}");
    assert!(
        !matches!(e, Effect::Act(_)),
        "approved '{asked}'; sent {e:?}"
    );
    let (_, e) = approve_then_look(config(), &before, i, &plans(true));
    assert!(matches!(e, Effect::Act(_)), "{e:?}");
}

/// The list scrolled between ask and act (the same content, every frame moved). Seventh
/// review: the layout is part of the approval, so it voids and the model is told; was:
/// tapped where it is now (deliberate change).
#[test]
fn an_approval_survives_a_scroll_and_is_tapped_where_it_is_now() {
    let before = shop(300.0, "Add to wishlist");
    let i = index_of(&before, "Buy now");
    let scrolled = screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                text("Headphones $199.00", rect(16.0, 20.0, 361.0, 30.0)),
                node(Role::Button, "Buy now", rect(16.0, 200.0, 361.0, 50.0)),
                node(
                    Role::Button,
                    "Add to wishlist",
                    rect(16.0, 600.0, 361.0, 50.0),
                ),
            ],
        ),
        false,
    );
    let (_, e) = approve_then_look(config(), &before, i, &scrolled);
    assert!(matches!(e, Effect::Infer(_)), "{e:?}");
}

fn reserved(countdown: &str, stepper: &str, banner: Option<&str>) -> Screen {
    let mut children = vec![
        text("Concert tickets", rect(16.0, 80.0, 361.0, 30.0)),
        text("Total $90.00", rect(16.0, 200.0, 361.0, 30.0)),
        UiNode::new(
            Role::Other("Stepper".into()),
            rect(16.0, 300.0, 200.0, 40.0),
        )
        .with_label("Quantity")
        .with_value(stepper)
        .hittable(true),
        text(countdown, rect(16.0, 640.0, 361.0, 30.0)),
        node(Role::Button, "Pay", rect(16.0, 700.0, 361.0, 50.0)),
    ];
    if let Some(b) = banner {
        children.insert(1, text(b, rect(16.0, 130.0, 361.0, 30.0)));
    }
    screen(
        "com.example.shop",
        "Shop",
        app_root("Shop", children),
        false,
    )
}

/// A countdown right above the target ticking ("Reserved for 9:58" → "9:41"), a stepper's
/// quantity that changed, or a banner that appeared or disappeared, voids the approval.
/// (Changed expectation, fourth review: the ticking countdown used to keep it; a screen
/// with live-updating text cannot be confirmed now, fail closed.)
#[test]
fn countdowns_quantities_and_banners_void_the_approval() {
    let before = reserved("Reserved for 9:58", "1", None);
    let pay = index_of(&before, "Pay");
    let (_, e) = approve_then_look(config(), &before, pay, &before.clone());
    assert!(matches!(e, Effect::Act(_)), "{e:?}");
    let (_, e) = approve_then_look(
        config(),
        &before,
        pay,
        &reserved("Reserved for 9:41", "1", None),
    );
    assert!(!matches!(e, Effect::Act(_)), "the countdown ticked: {e:?}");
    let (_, e) = approve_then_look(
        config(),
        &before,
        pay,
        &reserved("Reserved for 9:58", "2", None),
    );
    assert!(!matches!(e, Effect::Act(_)), "quantity changed: {e:?}");
    let with_banner = reserved("Reserved for 9:58", "1", Some("Prices changed"));
    let (_, e) = approve_then_look(config(), &before, pay, &with_banner);
    assert!(!matches!(e, Effect::Act(_)), "a banner appeared: {e:?}");
    let pay_b = index_of(&with_banner, "Pay");
    let (_, e) = approve_then_look(config(), &with_banner, pay_b, &before);
    assert!(!matches!(e, Effect::Act(_)), "a banner disappeared: {e:?}");
}

/// Probe 3 (timing): a 5,000-element screen goes through observe, gate and ask, and the
/// look after the approval, in well under a few seconds in a debug build (each part was
/// up to ~0.6 s before; the record is linear).
#[test]
fn a_huge_screen_is_gated_and_rechecked_quickly() {
    use jarvis_testkit::CpuTimer;
    use std::time::Duration;
    let mut children = Vec::new();
    for i in 0..5000u32 {
        let y = 100.0 + f64::from(i % 15) * 40.0;
        if i % 3 == 0 {
            children.push(node(
                Role::Button,
                &format!("Option {i}"),
                rect(16.0, y, 361.0, 36.0),
            ));
        } else {
            children.push(text(
                &format!("Item {i} costs ${i}.00 total"),
                rect(16.0, y, 361.0, 36.0),
            ));
        }
    }
    children.push(node(Role::Button, "Pay", rect(16.0, 760.0, 361.0, 50.0)));
    let s = screen(
        "com.example.shop",
        "Shop",
        app_root("Shop", children),
        false,
    );
    let i = index_of(&s, "Pay");
    let mut d = Driver::new(config(), "Pay");
    d.step(Event::Start);
    let t = CpuTimer::now();
    d.observed(&s);
    let observe = t.elapsed();
    let t = CpuTimer::now();
    let asked = d.model(&format!(r#"{{"action":"tap","element":{i}}}"#));
    let ask = t.elapsed();
    assert!(matches!(asked, Effect::Confirm(_)), "{asked:?}");
    d.step(Event::phone_decision(true));
    let t = CpuTimer::now();
    let acted = d.observed(&s);
    let recheck = t.elapsed();
    assert!(matches!(acted, Effect::Act(_)), "{acted:?}");
    println!("5,000 elements: observe {observe:?}, gate+ask {ask:?}, recheck+act {recheck:?}");
    assert!(ask < Duration::from_millis(1500), "{ask:?}");
    assert!(recheck < Duration::from_millis(3000), "{recheck:?}");
}

// ---------------------------------------------------------------------------------------
// Fourth review: the record is the exact digest of the raw tree, taken before compaction.
// ---------------------------------------------------------------------------------------

/// Order cards: title and date stacked above a "Delete order" button.
fn order_cards(first: u32) -> Screen {
    let mut kids = Vec::new();
    for k in 0..3u32 {
        let y = 100.0 + 200.0 * f64::from(k);
        kids.push(text(
            &format!("Order #{}", first + k),
            rect(16.0, y, 361.0, 22.0),
        ));
        kids.push(text("Placed Nov 20", rect(16.0, y + 26.0, 361.0, 20.0)));
        kids.push(node(
            Role::Button,
            "Delete order",
            rect(16.0, y + 56.0, 361.0, 44.0),
        ));
    }
    screen("com.example.shop", "Shop", app_root("Shop", kids), false)
}

/// End to end: approved "Delete order" under Order #1001; at the look #1001 is gone and
/// #1002 sits in its slots. The digit tolerance tapped it; now nothing is tapped, the model
/// is told what changed, and the question named the order.
#[test]
fn a_list_shifted_by_one_card_is_not_acted_on() {
    let before = order_cards(1001);
    let i = index_of(&before, "Delete order");
    let (asked, e) = approve_then_look(config(), &before, i, &order_cards(1002));
    assert_eq!(
        asked,
        // Eleventh review (F3d): a paying or sending action whose form names no recipient says `Recipient not verified`.
        "Tap \"Delete order\" under \"Order #1001, Placed Nov 20\" in Shop. Recipient not verified"
    );
    assert!(!matches!(e, Effect::Act(_)), "deleted Order #1002: {e:?}");
    let Effect::Infer(req) = e else {
        panic!("{e:?}")
    };
    assert!(
        req.user.contains(
            "not done: the screen changed after the owner approved it (the text \"Order #1001\" is now \"Order #1002\")"
        ),
        "{}",
        req.user
    );
    let (_, e) = approve_then_look(config(), &before, i, &order_cards(1001));
    assert!(matches!(e, Effect::Act(RunnerCommand::Tap { .. })), "{e:?}");
}

/// A row with no controls merges at most 12 child texts into its label; the 13th is not on
/// the compact screen, but it is in the digest.
fn review_order(ship_to: &str) -> Screen {
    let mut parts: Vec<UiNode> = (0..12)
        .map(|k| {
            text(
                &format!("Line {k} detail"),
                rect(16.0, 100.0 + 20.0 * f64::from(k), 300.0, 18.0),
            )
        })
        .collect();
    parts.push(text(ship_to, rect(16.0, 340.0, 300.0, 18.0)));
    let cell = UiNode::new(Role::Cell, rect(0.0, 90.0, 393.0, 280.0)).with_children(parts);
    screen(
        "com.example.shop",
        "Shop",
        app_root(
            "Shop",
            vec![
                cell,
                text("Total $80.00", rect(16.0, 600.0, 361.0, 22.0)),
                node(Role::Button, "Place order", rect(16.0, 700.0, 361.0, 50.0)),
            ],
        ),
        false,
    )
}

#[test]
fn text_past_the_merged_part_cap_voids_the_approval() {
    let before = review_order("Ship to Alex Home");
    let after = review_order("Ship to Mallory Depot");
    assert_eq!(
        jarvis_observe::compact(&before),
        jarvis_observe::compact(&after)
    );
    let i = index_of(&before, "Place order");
    let (_, e) = approve_then_look(config(), &before, i, &after);
    assert!(!matches!(e, Effect::Act(_)), "shipped elsewhere: {e:?}");
    // Only the raw tree differs: the model is told something changed.
    let Effect::Infer(req) = e else {
        panic!("{e:?}")
    };
    assert!(
        req.user
            .contains("approved it (something on the screen changed)"),
        "{}",
        req.user
    );
}

/// An unlabeled image's identifier (the card brand) is not on the compact screen; it is in
/// the digest.
#[test]
fn an_unlabeled_images_identifier_changing_voids_the_approval() {
    let pay = |card: &str| {
        screen(
            "com.example.shop",
            "Shop",
            app_root(
                "Shop",
                vec![
                    UiNode::new(Role::Image, rect(16.0, 300.0, 40.0, 24.0)).with_identifier(card),
                    text("Total $80.00", rect(16.0, 600.0, 361.0, 22.0)),
                    node(Role::Button, "Pay", rect(16.0, 700.0, 361.0, 50.0)),
                ],
            ),
            false,
        )
    };
    let before = pay("card.visa");
    let i = index_of(&before, "Pay");
    let (_, e) = approve_then_look(config(), &before, i, &pay("card.amex"));
    assert!(!matches!(e, Effect::Act(_)), "{e:?}");
    let (_, e) = approve_then_look(config(), &before, i, &pay("card.visa"));
    assert!(matches!(e, Effect::Act(_)), "{e:?}");
}

/// A screen with the real status bar: its clock ticking (left out by role) keeps the
/// approval; a password field's value and the keyboard's keys and predictions changing do
/// too.
fn checkout_with_chrome(clock: &str, password: &str, prediction: &str) -> Screen {
    let status_bar = UiNode::new(Role::Other("StatusBar".into()), rect(0.0, 0.0, 393.0, 54.0))
        .with_children(vec![
            text(clock, rect(40.0, 16.0, 60.0, 20.0)),
            UiNode::new(Role::Other("Other".into()), rect(330.0, 18.0, 30.0, 14.0))
                .with_label("100% battery power"),
        ]);
    // Seventh review: every node of the keyboard's window covers what is under it, and a
    // later window covers the app; these windows take their content's area (they were
    // full-screen; the test is about the digest, not where taps land).
    let keyboard_window =
        UiNode::new(Role::Window, rect(0.0, 470.0, 393.0, 382.0)).with_children(vec![
            UiNode::new(Role::Other("Other".into()), rect(0.0, 470.0, 393.0, 44.0))
                .with_identifier("SystemInputAssistantView")
                .with_children(vec![node(
                    Role::Button,
                    prediction,
                    rect(0.0, 470.0, 393.0, 44.0),
                )]),
            UiNode::new(Role::Keyboard, rect(0.0, 516.0, 393.0, 336.0)).with_children(vec![
                UiNode::new(Role::Key, rect(3.0, 527.0, 37.0, 46.0)).with_label(prediction),
                UiNode::new(Role::Button, rect(300.0, 800.0, 90.0, 46.0))
                    .with_label("go")
                    .with_identifier("Return"),
            ]),
        ]);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Shop")
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(vec![
                text("Checkout", rect(16.0, 70.0, 200.0, 40.0)),
                UiNode::new(Role::SecureTextField, rect(16.0, 200.0, 361.0, 44.0))
                    .with_label("Card PIN")
                    .with_value(password),
                text("Total $42.10", rect(16.0, 300.0, 361.0, 30.0)),
                node(Role::Button, "Pay", rect(16.0, 400.0, 361.0, 50.0)),
            ]),
            keyboard_window,
            UiNode::new(Role::Window, rect(0.0, 0.0, 393.0, 54.0)).with_children(vec![status_bar]),
        ]);
    screen("com.example.shop", "Shop", root, true)
}

/// Fifth review: a `StatusBar` node is excluded only on SpringBoard, so inside an app a
/// ticking status-bar clock voids the approval (it was kept before: an app can give any
/// node that role). The secure value still does not count (sixth review: the keyboard is hashed).
#[test]
fn a_status_bar_clock_that_ticks_keeps_the_approval() {
    let before = checkout_with_chrome("9:41", "••••", "Hello");
    let i = index_of(&before, "Pay");
    let after = checkout_with_chrome("9:42", "•••••", "Thanks");
    assert_ne!(
        jarvis_observe::compact(&before),
        jarvis_observe::compact(&after),
        "the clock is on the compact screen"
    );
    let (asked, e) = approve_then_look(config(), &before, i, &after);
    assert!(!matches!(e, Effect::Act(_)), "'{asked}': {e:?}");
    // The clock unchanged: only the secure value changed. (Sixth review: the keyboard's
    // window is hashed now, so a changed prediction voids too; was: kept. Deliberate.)
    let after = checkout_with_chrome("9:41", "•••••", "Hello");
    let (asked, e) = approve_then_look(config(), &before, i, &after);
    assert!(
        matches!(e, Effect::Act(RunnerCommand::Tap { .. })),
        "'{asked}': {e:?}"
    );
    // Seventh review: the prediction's text is not hashed (its geometry is), so a changed
    // prediction keeps the approval (sixth review: voided; deliberate change).
    let after = checkout_with_chrome("9:41", "••••", "Thanks");
    let (asked, e) = approve_then_look(config(), &before, i, &after);
    assert!(
        matches!(e, Effect::Act(RunnerCommand::Tap { .. })),
        "'{asked}': {e:?}"
    );
    // The same clock text in the app's own window (no status-bar role) voids it.
    let in_app = |clock: &str| {
        screen(
            "com.example.shop",
            "Shop",
            app_root(
                "Shop",
                vec![
                    text(clock, rect(40.0, 16.0, 60.0, 20.0)),
                    text("Total $42.10", rect(16.0, 300.0, 361.0, 30.0)),
                    node(Role::Button, "Pay", rect(16.0, 400.0, 361.0, 50.0)),
                ],
            ),
            false,
        )
    };
    let before = in_app("9:41");
    let i = index_of(&before, "Pay");
    let (_, e) = approve_then_look(config(), &before, i, &in_app("9:42"));
    assert!(!matches!(e, Effect::Act(_)), "{e:?}");
}

/// On the home screen an app icon's badge may change between the question and the look.
/// Fifth review: only the icon role gets the badge cut (the icons here are `Icon`s; on a
/// button the same change voids, see the end).
#[test]
fn a_home_screen_badge_that_changes_keeps_the_approval() {
    let home_with = |role: Role, mail: &str| {
        screen(
            "com.apple.springboard",
            "Home",
            app_root(
                "Home",
                vec![
                    node(role.clone(), mail, rect(20.0, 100.0, 64.0, 64.0)),
                    node(role, "Gadgetry", rect(110.0, 100.0, 64.0, 64.0)),
                ],
            ),
            false,
        )
    };
    let home = |mail: &str| home_with(Role::Other("Icon".into()), mail);
    let before = home("Mail, 3 unread");
    let i = index_of(&before, "Gadgetry");
    // SETUP (eighteenth review, E6): "Gadgetry" is not a known app, so the home screen
    // (read: its icons carry badges) stays a source for the launch, and a flow question
    // follows the first-use question; both are approved before the look this test is about.
    let approve_then_look =
        |c, before: &Screen, i, after: &Screen| approve_all_then_look(c, before, i, after);
    let (asked, e) = approve_then_look(first_use_config(), &before, i, &home("Mail, 4 unread"));
    assert!(asked.contains("Gadgetry"), "{asked}");
    assert!(
        matches!(e, Effect::Act(RunnerCommand::Tap { .. })),
        "'{asked}': {e:?}"
    );
    let (_, e) = approve_then_look(first_use_config(), &before, i, &home("Mall, 3 unread"));
    assert!(!matches!(e, Effect::Act(_)), "{e:?}");
    let buttons = |mail: &str| home_with(Role::Button, mail);
    let before = buttons("Mail, 3 unread");
    let i = index_of(&before, "Gadgetry");
    let (_, e) = approve_then_look(first_use_config(), &before, i, &buttons("Mail, 4 unread"));
    assert!(!matches!(e, Effect::Act(_)), "{e:?}");
}

/// A live ETA keeps changing: every approval is void, and after three the session ends
/// telling the owner to do the step themselves (the deliberate fail-closed consequence).
#[test]
fn a_live_eta_ends_the_session_with_advice_for_the_owner() {
    let ride = |eta: u32| {
        screen(
            "com.example.ride",
            "Ride",
            app_root(
                "Ride",
                vec![
                    text("Comfort $23.45", rect(16.0, 560.0, 361.0, 30.0)),
                    text(
                        &format!("Pickup in {eta} min"),
                        rect(16.0, 600.0, 361.0, 30.0),
                    ),
                    node(
                        Role::Button,
                        "Request Comfort",
                        rect(16.0, 700.0, 361.0, 50.0),
                    ),
                ],
            ),
            false,
        )
    };
    let mut d = Driver::new(config(), "Get me a ride");
    d.step(Event::Start);
    let mut eta = 9;
    let mut e = d.observed(&ride(eta));
    for _ in 0..jarvis_agent::MAX_STALE_APPROVALS {
        let i = index_of(&ride(eta), "Request Comfort");
        assert!(matches!(e, Effect::Infer(_)), "{e:?}");
        let c = d.model(&format!(r#"{{"action":"tap","element":{i}}}"#));
        assert!(matches!(c, Effect::Confirm(_)), "{c:?}");
        assert!(matches!(
            d.step(Event::phone_decision(true)),
            Effect::Observe { .. }
        ));
        eta -= 1;
        e = d.look(&ride(eta)).0;
    }
    let Effect::Finished(o) = e else {
        panic!("{e:?}")
    };
    assert_eq!(o.status, OutcomeStatus::Failed);
    assert!(o.summary.contains("live-updating text"), "{}", o.summary);
    assert!(
        o.summary
            .contains("Jarvis did not do it. Do this step yourself."),
        "{}",
        o.summary
    );
    assert!(
        o.summary
            .contains("the text 'Pickup in 7 min' is now 'Pickup in 6 min'"),
        "{}",
        o.summary
    );
}
