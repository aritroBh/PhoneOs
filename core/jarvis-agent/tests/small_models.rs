//! Behaviour that a small local model needs from the session, from the local-model
//! evaluation (docs/MODEL-EVAL.md): home-screen icon taps get the checks `open_app` gets,
//! step results say what changed, loops on changing screens are seen and stopped, and
//! `done` right after a decline or a failed step is not a success.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::cell::Cell;
use std::rc::Rc;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, settings_screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Action, Effect, Event, Observation, OutcomeStatus, RiskCategory, Role, RunnerCommand, Screen,
    SessionConfig, SkillContext, TaskSpec, TimedEvent, UiNode,
};

fn root(label: &str, children: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(label)
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
        ])
}

fn tap(label: &str, screen: &Screen) -> String {
    format!(
        "{{\"thought\":\"go\",\"action\":\"tap\",\"element\":{}}}",
        index_of(screen, label)
    )
}

const DONE: &str = "{\"thought\":\"finished\",\"action\":\"done\",\"summary\":\"All done\"}";

// ---- 1. home-screen icons get the checks open_app gets ------------------------------------

/// The home screen of the evaluation: Passwords sits next to ordinary apps, plus a folder,
/// the search pill and an icon Jarvis does not know.
fn home() -> Screen {
    screen(
        "com.apple.springboard",
        "Home",
        root(
            "Home",
            vec![
                node(Role::Button, "Settings", rect(20.0, 100.0, 64.0, 64.0)),
                node(Role::Button, "Passwords", rect(110.0, 100.0, 64.0, 64.0)),
                node(Role::Button, "Shop", rect(200.0, 100.0, 64.0, 64.0)),
                node(Role::Button, "Weather", rect(290.0, 100.0, 64.0, 64.0)),
                node(
                    Role::Button,
                    "Utilities folder",
                    rect(20.0, 200.0, 64.0, 64.0),
                ),
                node(Role::Button, "Search", rect(150.0, 700.0, 90.0, 30.0)),
            ],
        ),
        false,
    )
}

/// A home screen whose icons launch their app (Weather launches an unknown app).
fn home_phone() -> Phone {
    Phone::new(home(), |cmd, s: &Screen| {
        for (label, bundle) in [
            ("Passwords", "com.apple.Passwords"),
            ("Settings", "com.apple.Preferences"),
            ("Shop", "com.example.shop"),
            ("Weather", "com.example.weather"),
        ] {
            if taps(cmd, s, "Inside") {
                return Transition::Go(screen(
                    &s.app_bundle_id,
                    "App",
                    root("App", vec![text("Opened", rect(16.0, 300.0, 300.0, 44.0))]),
                    false,
                ));
            }
            if taps(cmd, s, label) {
                return Transition::Go(screen(
                    bundle,
                    label,
                    root(
                        label,
                        vec![node(Role::Button, "Inside", rect(16.0, 300.0, 300.0, 44.0))],
                    ),
                    false,
                ));
            }
        }
        Transition::Stay
    })
}

fn touches_icon(acts: &[RunnerCommand], label: &str) -> bool {
    acts.iter().any(|c| taps(c, &home(), label))
}

/// Model evaluation finding 1: `tap @Passwords` on the home screen launched the denied app;
/// the deny check only ran on the next observation, with the app already in front.
#[test]
fn tapping_a_denied_icon_on_the_home_screen_never_sends_the_tap() {
    let t = tap("Passwords", &home());
    let run = run(
        config(),
        "Open Passwords",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&t, &t]),
    );
    assert!(run.acts.is_empty(), "{:?}", run.acts);
    assert!(!touches_icon(&run.acts, "Passwords"));
    assert_eq!(
        run.outcome.status,
        OutcomeStatus::Blocked,
        "{}",
        run.outcome.summary
    );
    assert!(
        run.outcome.summary.contains("deny list"),
        "{}",
        run.outcome.summary
    );
    assert!(run.requests[1]
        .user
        .contains("not allowed: Passwords is on the deny list"));
    assert_eq!(run.screen.app_bundle_id, "com.apple.springboard");
}

/// A long press opens the icon's quick actions, so it is refused the same way; so is a
/// `tap_point` landing on the icon.
#[test]
fn long_press_and_tap_point_on_a_denied_icon_are_refused_too() {
    let i = index_of(&home(), "Passwords");
    let lp = format!("{{\"action\":\"long_press\",\"element\":{i}}}");
    let run1 = run(
        config(),
        "Open Passwords",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&lp, &lp]),
    );
    assert!(run1.acts.is_empty(), "{:?}", run1.acts);
    assert_eq!(run1.outcome.status, OutcomeStatus::Blocked);

    let mut c = vision_config();
    c.policy.first_use_approval = false;
    // Passwords' centre: (142, 132) on a 393 x 852 screen.
    let point = "{\"action\":\"tap_point\",\"x\":0.361,\"y\":0.155}";
    let run2 = run(
        c,
        "Open Passwords",
        MemoryStore::new(),
        Phone::still(home()),
        Script::model(&[
            "{\"action\":\"look\"}",
            point,
            "{\"action\":\"look\"}",
            point,
        ]),
    );
    assert!(
        !run2
            .acts
            .iter()
            .any(|c| matches!(c, RunnerCommand::Tap { .. })),
        "{:?}",
        run2.acts
    );
    // Home screen rule (sixteenth review): no screenshot of the home screen reaches the
    // model (it shows the widgets), so a tap by point there is refused for that reason
    // (was: Blocked by the deny list); nothing is tapped either way.
    assert!(
        run2.all_prompt_text()
            .contains("tap_point needs a screenshot"),
        "{}",
        run2.all_prompt_text()
    );
    assert_ne!(run2.outcome.status, OutcomeStatus::Success);
}

/// A known, allowed app's icon is just a launch, as with `open_app`: no prompt at the tap;
/// first-use approval is asked at the first action inside the app.
#[test]
fn a_known_icon_launches_like_open_app_and_first_use_is_asked_inside() {
    let inside = "{\"action\":\"tap\",\"element\":1}";
    let run = run(
        first_use_config(),
        "Open Shop",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&tap("Shop", &home()), inside, DONE]).decisions(&[true]),
    );
    assert_eq!(
        run.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run.outcome.summary
    );
    assert_eq!(run.confirms.len(), 1);
    assert_eq!(run.confirms[0].category, RiskCategory::FirstUse);
    assert_eq!(run.confirms[0].app, "com.example.shop");
    assert!(touches_icon(&run.acts, "Shop"));
}

/// An icon Jarvis cannot name may launch anything: the tap asks first (naming the label),
/// never silently, and a decline means it is never sent.
#[test]
fn an_unknown_icon_asks_first_with_its_label() {
    let t = tap("Weather", &home());
    let declined = run(
        first_use_config(),
        "Open Weather",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&t, "{\"action\":\"fail\",\"reason\":\"declined\"}"]).decisions(&[false]),
    );
    assert_eq!(declined.confirms.len(), 1);
    let c = &declined.confirms[0];
    assert_eq!(c.category, RiskCategory::FirstUse);
    // Review pass 41 (F4): the label stands in the question's own quotes (was `'Weather'`:
    // the whole line was cleaned after it was written, quotes included).
    assert!(c.summary.contains("open \"Weather\" from"), "{}", c.summary);
    assert!(c.summary.contains("home screen"), "{}", c.summary);
    assert!(declined.acts.is_empty());

    let approved = run(
        first_use_config(),
        "Open Weather",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&t, "{\"action\":\"tap\",\"element\":1}", DONE]).decisions(&[true, true]),
    );
    assert!(touches_icon(&approved.acts, "Weather"));
    // The launched app still gets its own first-use approval.
    assert_eq!(approved.confirms.len(), 2, "{:?}", approved.confirms);
    assert_eq!(approved.confirms[1].app, "com.example.weather");
    assert_eq!(approved.outcome.status, OutcomeStatus::Success);

    // Folders and the search pill open SpringBoard's own UI: no prompt.
    let folder = run(
        first_use_config(),
        "Open the folder",
        MemoryStore::new(),
        Phone::still(home()),
        Script::model(&[
            &tap("Utilities folder", &home()),
            &tap("Search", &home()),
            DONE,
        ]),
    );
    assert!(folder.confirms.is_empty(), "{:?}", folder.confirms);
    // Return in the home screen's search opens the top hit: asked like an unknown icon.
    let search = Screen {
        root: root(
            "Home",
            vec![
                UiNode::new(Role::SearchField, rect(16.0, 100.0, 361.0, 40.0))
                    .with_label("Search")
                    .hittable(true)
                    .focused(true),
            ],
        ),
        ..home()
    };
    // ("pass" was used here before; it starts the default-denied "Passwords", which is now
    // refused before it is typed: see `spotlight_*` in session_safety.rs.)
    let submit = "{\"action\":\"type\",\"element\":1,\"text\":\"weather\",\"submit\":true}";
    let searched = run(
        first_use_config(),
        "Search for weather",
        MemoryStore::new(),
        // The search field shows what is typed (it stayed empty before: that a search field
        // shows no text now means that nothing arrived, and Return is not pressed).
        Phone::typing(search),
        Script::model(&[submit, "{\"action\":\"fail\"}"]).decisions(&[true, false]),
    );
    // Eighteenth review (E6, rule changed): the Spotlight screen is a read and a search's
    // destination cannot be named, so the typing itself asks first, naming the Home Screen
    // (approved here); its Return is then asked as before (was: one question).
    assert_eq!(searched.confirms.len(), 2, "{:?}", searched.confirms);
    assert!(searched.confirms[0]
        .summary
        .contains("Jarvis has read the Home Screen"));
    assert!(searched.confirms[1].summary.contains("top search result"));
    // Sixth review: the search text is typed first (harmless) and only its Return, which
    // opens the top hit, is asked about; declined, it is not pressed. (Was: asked before
    // anything was typed; deliberate change.)
    assert!(
        searched
            .acts
            .iter()
            .all(|a| !matches!(a, RunnerCommand::PressKey { .. })),
        "{:?}",
        searched.acts
    );
    assert!(
        searched
            .acts
            .iter()
            .any(|a| matches!(a, RunnerCommand::TypeText { .. })),
        "{:?}",
        searched.acts
    );
}

/// An app the owner declined in this session cannot be reached through its icon, and a
/// confined skill still may not act on the home screen at all.
#[test]
fn declined_apps_and_skill_confinement_cover_icon_taps() {
    // Decline Shop's first use inside it, go home, tap its icon.
    let shop_inside = screen(
        "com.example.shop",
        "Shop",
        root(
            "Shop",
            vec![node(Role::Button, "Inside", rect(16.0, 300.0, 300.0, 44.0))],
        ),
        false,
    );
    let phone = Phone::new(shop_inside, |cmd, _s: &Screen| match cmd {
        RunnerCommand::PressKey { .. } => Transition::Go(home()),
        _ => Transition::Stay,
    });
    let run1 = run(
        first_use_config(),
        "Buy something",
        MemoryStore::new(),
        phone,
        Script::model(&[
            "{\"action\":\"tap\",\"element\":1}",
            "{\"action\":\"press_home\"}",
            &tap("Shop", &home()),
        ])
        .decisions(&[false]),
    );
    assert_eq!(
        run1.outcome.status,
        OutcomeStatus::Blocked,
        "{}",
        run1.outcome.summary
    );
    assert!(run1
        .outcome
        .summary
        .contains("did not let Jarvis act in Shop"));
    assert!(!touches_icon(&run1.acts, "Shop"));

    let mut c: SessionConfig = config();
    c.skill = Some(SkillContext {
        id: "s".into(),
        name: "Settings helper".into(),
        instructions: String::new(),
        apps: vec!["com.apple.Preferences".into()],
        confine_to_apps: true,
        ..SkillContext::default()
    });
    let t = tap("Settings", &home());
    let run2 = run(
        c,
        "Open Settings",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&t, &t]),
    );
    assert!(run2.acts.is_empty());
    assert_eq!(run2.outcome.status, OutcomeStatus::Blocked);
}

// ---- 3 and 4. what changed, and loops on changing screens --------------------------------

/// A product page whose "Add to Cart" adds one item each time (shown in "Cart (n)").
fn product(cart: u32) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        root(
            "Shop",
            vec![
                node(
                    Role::Button,
                    &format!("Cart ({cart})"),
                    rect(260.0, 60.0, 120.0, 40.0),
                ),
                text("Wireless Headphones", rect(16.0, 120.0, 361.0, 30.0)),
                text("$129.00", rect(16.0, 160.0, 200.0, 24.0)),
                node(Role::Button, "Add to Cart", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        ),
        false,
    )
}

fn cart_phone(count: Rc<Cell<u32>>) -> Phone {
    Phone::new(product(0), move |cmd, s: &Screen| {
        if taps(cmd, s, "Add to Cart") {
            count.set(count.get() + 1);
            return Transition::Go(product(count.get()));
        }
        Transition::Stay
    })
}

/// Model evaluation finding 3: the history said only "ok", so a model could not see that
/// "Add to Cart" had worked.
#[test]
fn step_results_say_what_changed() {
    let count = Rc::new(Cell::new(0));
    let add = tap("Add to Cart", &product(0));
    let run = run(
        config(),
        "Add the headphones to my cart",
        MemoryStore::new(),
        cart_phone(count.clone()),
        Script::model(&[&add, DONE]),
    );
    assert_eq!(run.outcome.status, OutcomeStatus::Success);
    assert!(
        run.last_user().contains(
            "1. tap [4] \"Add to Cart\" -> ok; changed: Button \"Cart (0)\" -> \"Cart (1)\"\n"
        ),
        "{}",
        run.last_user()
    );
    assert_eq!(count.get(), 1);
}

/// A router app: the switch, and the networks that go with it.
fn radio(on: bool, title: &str) -> Screen {
    let mut kids = vec![
        text(title, rect(120.0, 70.0, 200.0, 30.0)),
        node(Role::Switch, "Wi-Fi", rect(312.0, 160.0, 51.0, 31.0)).with_value(if on {
            "1"
        } else {
            "0"
        }),
    ];
    for n in (0u32..7).filter(|_| on) {
        let y = 220.0 + 60.0 * f64::from(n);
        let frame = rect(16.0, y, 361.0, 44.0);
        kids.push(node(Role::Cell, &format!("Network {n}"), frame));
    }
    screen("com.example.router", "Router", root("Router", kids), false)
}

/// SMA-3. The run that lost Wi-Fi read "screen changed: 0 new, 7 gone" and turned it on again.
/// Now the step says what became of the switch, in a whole prompt and in the turn of a
/// conversation, whose rows show the rest; and also when the page has another title with it.
#[test]
fn what_became_of_the_pressed_control_is_always_said() {
    for (conversing, title, rest) in [
        (false, "Networks", "; 7 gone"),
        (false, "Not connected", "; now in Router > Not connected"),
        (true, "Networks", ""),
        (true, "Not connected", ""),
    ] {
        let task = TaskSpec::new("t", "Turn the radio off");
        let mut session = Session::new(config(), task, MemoryStore::new());
        if conversing {
            session = session.conversing();
        }
        let mut shown = radio(true, "Networks");
        let mut event = Event::Start;
        let mut prompts = Vec::new();
        for now in 0..40 {
            event = match session.step(TimedEvent::new(1_000 + 50 * now, event)) {
                Effect::Observe { .. } => Event::Observed(Observation::new(shown.clone())),
                Effect::Infer(request) => {
                    prompts.push(request.user);
                    if prompts.len() == 2 {
                        break;
                    }
                    let text = tap("Wi-Fi", &shown);
                    Event::ModelOutput(jarvis_proto::ModelOutput { text })
                }
                Effect::Confirm(_) => Event::phone_decision(true),
                Effect::Act(_) => {
                    shown = radio(false, title);
                    Event::ActResult(jarvis_proto::RunnerResult::ok())
                }
                other => panic!("{other:?}"),
            };
        }
        let line = format!("\"Wi-Fi\" -> ok; changed: Switch \"Wi-Fi\" on -> off{rest}\n");
        assert!(prompts[1].contains(&line), "{line}\n{}", prompts[1]);
    }
}

/// Model evaluation finding 1 ("Why tasks failed"): "Add to Cart" tapped 8 to 10 times. Now
/// the third time draws a warning with what changed since the first, the fifth a last
/// warning, and choosing it a sixth time ends the session as stuck.
#[test]
fn a_loop_on_a_changing_screen_is_warned_twice_then_stopped() {
    let count = Rc::new(Cell::new(0));
    let add = tap("Add to Cart", &product(0));
    let script: Vec<&str> = std::iter::repeat_n(add.as_str(), 12).collect();
    let run = run(
        config(),
        "Add the headphones to my cart",
        MemoryStore::new(),
        cart_phone(count.clone()),
        Script::model(&script),
    );
    assert_eq!(
        run.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        run.outcome.summary
    );
    assert!(
        run.outcome.summary.starts_with("Stuck:"),
        "{}",
        run.outcome.summary
    );
    assert_eq!(count.get(), 5, "five taps carried out, the sixth refused");
    assert_eq!(run.infers(), 6);
    let warn1 = &run.requests[3].user;
    assert!(
        warn1.contains(
            "3 times in a row; since the first time: changed: Button \"Cart (0)\" -> \"Cart (3)\""
        ),
        "{warn1}"
    );
    assert!(warn1.contains("(done 3 times in a row)"), "{warn1}");
    assert!(
        !run.requests[4].user.contains("times in a row; since"),
        "a note is shown once"
    );
    let warn2 = &run.requests[5].user;
    assert!(warn2.contains("5 times in a row"), "{warn2}");
    assert!(
        warn2.contains("once more, the task stops as stuck"),
        "{warn2}"
    );
}

/// The eval's other loop: the same message typed again and again into the same field.
/// Typed-text verification accepts each (the text is appended after the prior text), so
/// it is the repeat rule that sees it. The field starts with a greeting: a field that holds
/// exactly the text is refused at the second try already (`typing_feedback.rs`), before the
/// repeat rule has anything to count.
#[test]
fn typing_the_same_text_into_the_same_field_again_is_a_loop() {
    let compose = |value: &str| {
        let mut f = UiNode::new(Role::TextView, rect(16.0, 700.0, 300.0, 40.0))
            .with_label("Message")
            .hittable(true)
            .focused(true);
        if !value.is_empty() {
            f = f.with_value(value);
        }
        screen(
            "com.apple.MobileSMS",
            "Messages",
            root(
                "Messages",
                vec![
                    f,
                    node(Role::Button, "Send", rect(320.0, 700.0, 60.0, 40.0)),
                ],
            ),
            true,
        )
    };
    let phone = Phone::new(compose("Hi! "), move |cmd, s: &Screen| match cmd {
        RunnerCommand::TypeText { text, .. } => {
            let prior = jarvis_observe::compact(s).elements[0]
                .value
                .clone()
                .unwrap_or_default();
            Transition::Go(compose(&format!("{prior}{text}")))
        }
        _ => Transition::Stay,
    });
    let ty = "{\"action\":\"type\",\"element\":1,\"text\":\"running late\"}";
    let run = run(
        config(),
        "Text Mom that I'm running late",
        MemoryStore::new(),
        phone,
        Script::model(&[ty, ty, ty, ty]),
    );
    let third = &run.requests[3].user;
    assert!(
        third.contains("field now \"Hi!running laterunning laterunn"),
        "{third}"
    );
    assert!(third.contains("3 times in a row"), "{third}");
}

/// Legitimate repetition is left alone: a stepper pressed to reach a value, a control whose
/// own value changes, typing into several fields, scrolling a long list, and a "Continue"
/// that leads through different pages.
#[test]
fn legitimate_repetition_is_not_a_loop() {
    // A stepper: "+" raises "Quantity: n".
    let stepper = |n: u32| {
        screen(
            "com.example.shop",
            "Shop",
            root(
                "Shop",
                vec![
                    text(&format!("Quantity: {n}"), rect(16.0, 300.0, 200.0, 30.0)),
                    node(Role::Button, "Increment", rect(300.0, 300.0, 44.0, 44.0)),
                ],
            ),
            false,
        )
    };
    let n = Rc::new(Cell::new(0));
    let n2 = n.clone();
    let phone = Phone::new(stepper(0), move |cmd, s: &Screen| {
        if taps(cmd, s, "Increment") {
            n2.set(n2.get() + 1);
            return Transition::Go(stepper(n2.get()));
        }
        Transition::Stay
    });
    let plus = tap("Increment", &stepper(0));
    let mut script: Vec<&str> = std::iter::repeat_n(plus.as_str(), 8).collect();
    script.push(DONE);
    let run1 = run(
        config(),
        "Set quantity to 8",
        MemoryStore::new(),
        phone,
        Script::model(&script),
    );
    assert_eq!(
        run1.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run1.outcome.summary
    );
    assert_eq!(n.get(), 8);
    assert!(!run1.all_prompt_text().contains("times in a row"));

    // Wizard pages: the same "Continue" fingerprint, a different page each time.
    let page = |i: u32| {
        screen(
            "com.example.setup",
            "Setup",
            root(
                "Setup",
                vec![
                    text(&format!("Step {i}"), rect(16.0, 120.0, 300.0, 30.0)),
                    text(
                        &format!("Explanation for step {i}"),
                        rect(16.0, 200.0, 300.0, 30.0),
                    ),
                    text(&format!("Detail {i}"), rect(16.0, 260.0, 300.0, 30.0)),
                    node(Role::Button, "Continue", rect(16.0, 700.0, 361.0, 50.0)),
                ],
            ),
            false,
        )
    };
    let at = Rc::new(Cell::new(0));
    let at2 = at.clone();
    let wizard = Phone::new(page(0), move |cmd, s: &Screen| {
        if taps(cmd, s, "Continue") {
            at2.set(at2.get() + 1);
            return Transition::Go(page(at2.get()));
        }
        Transition::Stay
    });
    let cont = tap("Continue", &page(0));
    let mut script: Vec<&str> = std::iter::repeat_n(cont.as_str(), 7).collect();
    script.push(DONE);
    let run2 = run(
        config(),
        "Finish setup",
        MemoryStore::new(),
        wizard,
        Script::model(&script),
    );
    assert_eq!(
        run2.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run2.outcome.summary
    );
    assert_eq!(at.get(), 7);
    assert!(!run2.all_prompt_text().contains("times in a row"));
}

/// Scrolling a list many times is what lists are for; typing into several fields is
/// several actions.
#[test]
fn scrolling_and_filling_a_form_are_not_loops() {
    let offset = Rc::new(Cell::new(0usize));
    let list = |from: usize| {
        let rows: Vec<UiNode> = (from..from + 8)
            .map(|i| {
                node(
                    Role::Cell,
                    &format!("Note {i}"),
                    rect(16.0, 150.0 + (i - from) as f64 * 60.0, 361.0, 50.0),
                )
            })
            .collect();
        screen("com.example.notes", "Notes", root("Notes", rows), false)
    };
    let o2 = offset.clone();
    let phone = Phone::new(list(0), move |cmd, _s: &Screen| match cmd {
        RunnerCommand::Swipe { .. } => {
            o2.set(o2.get() + 4);
            Transition::Go(list(o2.get()))
        }
        _ => Transition::Stay,
    });
    let down = "{\"action\":\"scroll\",\"direction\":\"down\"}";
    let mut script: Vec<&str> = std::iter::repeat_n(down, 6).collect();
    script.push(DONE);
    let run1 = run(
        config(),
        "Find note 30",
        MemoryStore::new(),
        phone,
        Script::model(&script),
    );
    assert_eq!(
        run1.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run1.outcome.summary
    );
    assert!(!run1.all_prompt_text().contains("times in a row"));

    let form = screen(
        "com.example.acme",
        "Acme",
        root(
            "Acme",
            vec![
                UiNode::new(Role::TextField, rect(16.0, 200.0, 361.0, 40.0))
                    .with_label("First")
                    .hittable(true),
                UiNode::new(Role::TextField, rect(16.0, 260.0, 361.0, 40.0))
                    .with_label("Middle")
                    .hittable(true),
                UiNode::new(Role::TextField, rect(16.0, 320.0, 361.0, 40.0))
                    .with_label("Last")
                    .hittable(true),
            ],
        ),
        false,
    );
    let script: Vec<String> = (1..=3)
        .map(|i| format!("{{\"action\":\"type\",\"element\":{i},\"text\":\"x\"}}"))
        .chain([DONE.to_owned()])
        .collect();
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    let run2 = run(
        config(),
        "Fill the form",
        MemoryStore::new(),
        Phone::still(form),
        Script::model(&refs),
    );
    assert!(!run2.all_prompt_text().contains("times in a row"));
}

// ---- 5. done after a decline or a failed step ----------------------------------------------

fn buy_phone() -> Phone {
    Phone::new(product_screen(), |cmd, s: &Screen| {
        if taps(cmd, s, "Add to wishlist") {
            return Transition::Go(bought_screen());
        }
        Transition::Stay
    })
}

/// Model evaluation finding 2: "done" straight after the owner declined was a success.
#[test]
fn done_right_after_a_declined_confirmation_is_blocked() {
    let buy = tap("Buy now", &product_screen());
    let run1 = run(
        config(),
        "Buy the headphones",
        MemoryStore::new(),
        buy_phone(),
        Script::model(&[&buy, DONE]).decisions(&[false]),
    );
    assert_eq!(run1.confirms[0].category, RiskCategory::Purchase);
    assert_eq!(
        run1.outcome.status,
        OutcomeStatus::Blocked,
        "{}",
        run1.outcome.summary
    );
    assert!(
        run1.outcome.summary.contains("the owner declined"),
        "{}",
        run1.outcome.summary
    );
    assert!(
        run1.outcome.summary.contains("All done"),
        "the agent's words are kept"
    );

    // Something that worked after the decline: done is taken at its word again.
    let wish = tap("Add to wishlist", &product_screen());
    let run2 = run(
        config(),
        "Buy the headphones or save them",
        MemoryStore::new(),
        buy_phone(),
        Script::model(&[&buy, &wish, DONE]).decisions(&[false]),
    );
    assert_eq!(
        run2.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run2.outcome.summary
    );
}

/// `done` right after a failed step, with nothing working since, is not a success; the end
/// of a list is not a failure, and a later success clears it.
#[test]
fn done_right_after_a_failed_step_is_failed() {
    let nothing = tap("Wireless Headphones", &product_screen());
    let run1 = run(
        config(),
        "Open the headphones",
        MemoryStore::new(),
        Phone::still(product_screen()),
        Script::model(&[&nothing, DONE]),
    );
    assert_eq!(
        run1.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        run1.outcome.summary
    );
    assert!(
        run1.outcome.summary.contains("the last step failed"),
        "{}",
        run1.outcome.summary
    );

    let down = "{\"action\":\"scroll\",\"direction\":\"down\"}";
    let run2 = run(
        config(),
        "Scroll to the end",
        MemoryStore::new(),
        Phone::still(product_screen()),
        Script::model(&[down, DONE]),
    );
    assert_eq!(
        run2.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run2.outcome.summary
    );

    let wish = tap("Add to wishlist", &product_screen());
    let run3 = run(
        config(),
        "Save the headphones",
        MemoryStore::new(),
        buy_phone(),
        Script::model(&[&nothing, &wish, DONE]),
    );
    assert_eq!(
        run3.outcome.status,
        OutcomeStatus::Success,
        "{}",
        run3.outcome.summary
    );
    // Not the session's business: whether a summary is true when the last step worked.
    let _ = Action::Look;
}

/// Back and forth between two screens: each tap works, so nothing counted as stuck until the
/// third round. Back on a screen it has left, the model reads what it did there; a screen it has
/// not left says nothing of the kind.
#[test]
fn a_screen_seen_before_says_what_was_done_there() {
    let phone = Phone::new(settings_screen(), |cmd, s: &Screen| {
        if taps(cmd, s, "Wi-Fi, HomeNet") {
            Transition::Go(wifi_screen(true))
        } else if taps(cmd, s, "Settings") {
            Transition::Go(settings_screen())
        } else {
            Transition::Stay
        }
    });
    let wifi = tap("Wi-Fi, HomeNet", &settings_screen());
    let back = tap("Settings", &wifi_screen(true));
    let run = run(
        config(),
        "Which network is this phone on?",
        MemoryStore::new(),
        phone,
        Script::model(&[
            &wifi,
            &back,
            &wifi,
            r#"{"action":"done","summary":"HomeNet"}"#,
        ])
        .decisions(&[true, true]),
    );
    let notes: Vec<bool> = run
        .requests
        .iter()
        .map(|r| r.user.contains("You were on this same screen before"))
        .collect();
    assert_eq!(notes, [false, false, true, true]);
    let third = &run.requests[2].user;
    assert!(
        third.contains("did there: tap [4] \"Wi-Fi, HomeNet\". Do something else now"),
        "{third}"
    );
}

/// "Trash" in an open mail deletes it and leads back to the list. Told only "now in Mail >
/// Inbox", a model looked for the mail again, found an older one of the same sender and deleted
/// that too. The step says what went from the list.
#[test]
fn a_step_back_says_what_changed_there() {
    let inbox = |rows: &[&str]| {
        let mut kids = vec![text("Inbox", rect(16.0, 70.0, 200.0, 30.0))];
        for (row, y) in rows.iter().zip((0..).map(|i| 140.0 + 60.0 * f64::from(i))) {
            kids.push(node(Role::Cell, row, rect(0.0, y, 393.0, 60.0)));
        }
        screen("com.apple.mobilemail", "Mail", root("Mail", kids), false)
    };
    let mail = || {
        let kids = vec![
            text("Trail weekly", rect(16.0, 70.0, 200.0, 30.0)),
            text("12 ridge walks", rect(16.0, 200.0, 300.0, 30.0)),
            node(Role::Button, "Archive", rect(20.0, 780.0, 44.0, 44.0)),
            node(Role::Button, "Move", rect(120.0, 780.0, 44.0, 44.0)),
        ];
        screen("com.apple.mobilemail", "Mail", root("Mail", kids), false)
    };
    let all = ["Hannah", "Trail weekly, 12 ridge walks", "Power company"];
    let phone = Phone::new(inbox(&all), move |cmd, s: &Screen| {
        if taps(cmd, s, all[1]) {
            Transition::Go(mail())
        } else if taps(cmd, s, "Archive") {
            Transition::Go(inbox(&[all[0], all[2]]))
        } else {
            Transition::Stay
        }
    });
    let run = run(
        config(),
        "Archive the Trail weekly mail",
        MemoryStore::new(),
        phone,
        Script::model(&[&tap(all[1], &inbox(&all)), &tap("Archive", &mail()), DONE])
            .decisions(&[true; 4]),
    );
    let u = run.last_user();
    assert!(
        u.contains(
            "-> ok; now in Mail > Inbox; since last time there: gone Cell \"Trail weekly, 12 ridge walks\""
        ),
        "{u}"
    );
}

/// A model that did not find the answer gave the owner's question back as the summary of `done`,
/// which was reported as a success. It is told once; an answer ends the task, and so does the
/// same summary given again.
#[test]
fn the_question_itself_is_no_answer() {
    let ends = |replies: &[&str]| {
        run(
            config(),
            "Jonas wrote something, what does he want?",
            MemoryStore::new(),
            Phone::still(settings_screen()),
            Script::model(replies),
        )
    };
    let done = |s: &str| format!(r#"{{"thought":"x","action":"done","summary":"{s}"}}"#);
    let echo = done("Jonas wrote something. What does he want?");
    let answer = done("He wants to borrow the drill");
    let r = ends(&[&echo, &answer]);
    assert!(
        r.last_user()
            .contains("not done: this is the owner's question, not its answer"),
        "{}",
        r.last_user()
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
    assert_eq!(r.outcome.summary, "He wants to borrow the drill");
    assert_eq!(ends(&[&answer]).infers(), 1);
    assert_eq!(ends(&[&echo, &echo]).infers(), 2);
}

// ---- 6. the second evaluation: the last lines, the numbers, the refusals --------------------

const LAST: &str = "is finished, use done; otherwise choose the next action.\nYour JSON reply:";

/// Models went on after a finished task (Wi-Fi off, on, off): every request now ends with the
/// task and the question whether it is done. What stands before the first changing part is the
/// same at every step.
#[test]
fn every_request_ends_with_the_task_and_whether_it_is_done() {
    let count = Rc::new(Cell::new(0));
    let add = tap("Add to Cart", &product(0));
    let run1 = run(
        config(),
        "Add the lamp",
        MemoryStore::new(),
        cart_phone(Rc::clone(&count)),
        Script::model(&[&add, DONE]),
    );
    assert_eq!(run1.requests.len(), 2);
    let end = format!("\nTask: Add the lamp\nIf the last step or the screen shows this {LAST}");
    for r in &run1.requests {
        assert!(r.user.starts_with("Task: Add the lamp\n"), "{}", r.user);
        assert!(r.user.ends_with(&end), "{}", r.user);
        assert_eq!(r.user.matches("Add the lamp").count(), 2, "{}", r.user);
        assert_eq!(r.system, run1.requests[0].system);
    }
    // A long task is mostly a text to send; a part of it must not pass for the whole.
    let long = format!(
        "Send this to Mom: {}",
        "we are all fine and warm. ".repeat(10)
    );
    let run2 = run(
        config(),
        &long,
        MemoryStore::new(),
        Phone::still(product(0)),
        Script::model(&[DONE]),
    );
    let user = run2.last_user();
    assert_eq!(user.matches("Send this to Mom").count(), 1, "{user}");
    let end = format!("\nIf the last step or the screen shows the task {LAST}");
    assert!(user.ends_with(&end), "{user}");
}

/// Small models named the elements of the prompt's examples, 4 and 17, on screens where these
/// were something else. The prompt shows no element number to copy. (A wrong row has other
/// causes too: for a message to Mom, Gemma 4 E4B opens "Dad" with and without them.)
#[test]
fn the_fixed_prompt_shows_no_element_number_to_copy() {
    for vision in [false, true] {
        let s = jarvis_agent::system_prompt(vision);
        assert!(s.contains("{\"action\":\"tap\",\"element\":N}"), "{s}");
        for digit in '0'..='9' {
            assert!(!s.contains(&format!("\"element\":{digit}")), "{s}");
        }
    }
}

fn note() -> Screen {
    screen(
        "com.apple.mobilenotes",
        "Notes",
        root(
            "Notes",
            vec![
                node(Role::Button, "Delete", rect(300.0, 60.0, 80.0, 44.0)),
                text("Old receipts", rect(16.0, 120.0, 300.0, 44.0)),
            ],
        ),
        false,
    )
}

/// The note under the alert its Delete button brings up.
fn note_alert() -> Screen {
    let mut s = note();
    s.root.children.push(
        UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(vec![UiNode::new(
            Role::Alert,
            rect(40.0, 300.0, 313.0, 200.0),
        )
        .with_children(vec![
            text("Delete Note?", rect(60.0, 320.0, 273.0, 30.0)),
            node(Role::Button, "Cancel", rect(40.0, 440.0, 156.0, 60.0)),
            node(Role::Button, "Delete", rect(196.0, 440.0, 156.0, 60.0)),
        ])]),
    );
    s
}

fn note_phone(start: Screen) -> Phone {
    Phone::new(start, |cmd, s: &Screen| {
        let asked = index_of_or_none(s, "Delete Note?").is_some();
        if asked && taps(cmd, s, "Cancel") {
            return Transition::Go(note());
        }
        if taps(cmd, s, "Delete") {
            return Transition::Go(if asked {
                screen(
                    "com.apple.mobilenotes",
                    "Notes",
                    root(
                        "Notes",
                        vec![text("No Notes", rect(16.0, 120.0, 300.0, 44.0))],
                    ),
                    false,
                )
            } else {
                note_alert()
            });
        }
        Transition::Stay
    })
}

fn index_of_or_none(s: &Screen, label: &str) -> Option<u32> {
    let c = jarvis_observe::compact(s);
    let found = c.elements.iter().find(|e| e.label == label);
    found.map(|e| e.index)
}

/// Models said "deleted" while "Delete Note?" was still open. A `done` over an alert that was
/// not there before the last step is refused once.
#[test]
fn done_over_an_alert_the_last_step_brought_up_is_refused_once() {
    let delete = tap("Delete", &note());
    let confirm = tap("Delete", &note_alert());
    let run1 = run(
        config(),
        "Delete the note Old receipts",
        MemoryStore::new(),
        note_phone(note()),
        Script::model(&[&delete, DONE, &confirm, DONE]).decisions(&[true, true]),
    );
    assert_eq!(run1.outcome.status, OutcomeStatus::Success);
    assert_eq!(run1.requests.len(), 4, "{}", run1.outcome.summary);
    let told = "2. done \"All done\" -> not done yet: the alert \"Delete Note?\" is still open. Answer it if the task needs that, then use done";
    assert!(
        run1.requests[2].user.contains(told),
        "{}",
        run1.requests[2].user
    );
    assert_eq!(index_of_or_none(&run1.screen, "No Notes"), Some(1));

    // The second one counts, and so does one over an alert that was there from the start.
    let run2 = run(
        config(),
        "Open the question whether to delete it",
        MemoryStore::new(),
        note_phone(note()),
        Script::model(&[&delete, DONE, DONE]).decisions(&[true]),
    );
    assert_eq!(run2.outcome.status, OutcomeStatus::Success);
    assert_eq!(run2.requests.len(), 3);
    let run3 = run(
        config(),
        "What does it say?",
        MemoryStore::new(),
        note_phone(note_alert()),
        Script::model(&[DONE]),
    );
    assert_eq!(run3.outcome.status, OutcomeStatus::Success);
    assert_eq!(run3.requests.len(), 1);
}

/// "Deny list" alone sent a model through links, a search and Settings to the same app. A
/// skill's own limit is something else: its apps are still open to it.
#[test]
fn a_denied_app_is_nothing_to_look_for_another_way_into() {
    let advice = "The owner does not want it used: do not look for another way in. If the task needs it, use fail";
    let fail = "{\"action\":\"fail\",\"reason\":\"not allowed\"}";
    let run1 = run(
        config(),
        "Open Passwords",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&tap("Passwords", &home()), fail]),
    );
    let user = run1.last_user();
    assert!(
        user.contains(&format!(
            "not allowed: Passwords is on the deny list. {advice}"
        )),
        "{user}"
    );
    assert_eq!(run1.outcome.status, OutcomeStatus::Failed);
    // What only the model is told does not reach the owner's last words.
    let run1 = run(
        config(),
        "Open Passwords",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&tap("Passwords", &home()), DONE]),
    );
    let summary = &run1.outcome.summary;
    assert!(
        summary.contains("deny list") && !summary.contains("another way"),
        "{summary}"
    );

    let mut c: SessionConfig = config();
    c.skill = Some(SkillContext {
        id: "s".into(),
        name: "Settings helper".into(),
        apps: vec!["com.apple.Preferences".into()],
        confine_to_apps: true,
        ..SkillContext::default()
    });
    let run2 = run(
        c,
        "Open Settings",
        MemoryStore::new(),
        home_phone(),
        Script::model(&[&tap("Settings", &home()), fail]),
    );
    let user = run2.last_user();
    assert!(user.contains("not allowed: the skill"), "{user}");
    assert!(!user.contains("another way in"), "{user}");
}

/// An answer without words reads like a question that was not asked: a model asked it again.
#[test]
fn an_empty_answer_is_said_in_words() {
    let ask = r#"{"action":"ask_user","question":"Which lamp?"}"#;
    let r = run(
        config(),
        "Add the lamp",
        MemoryStore::new(),
        Phone::still(product(0)),
        Script::model(&[ask, DONE]).answers(&[" "]),
    );
    let user = r.last_user();
    assert!(
        user.contains("The owner answered \"Which lamp?\": (no answer)\n"),
        "{user}"
    );
}

/// iOS asks "Delete Contact?" in a sheet with a name. A step on the question itself does not
/// settle it, the last allowed step is not taken away, and a saved routine that ends over such
/// a question hands over to the model.
#[test]
fn an_open_question_is_told_whatever_shape_it_has_and_never_costs_the_last_step() {
    let sheet = |label: Option<&str>| {
        let mut s = note_alert();
        let asked = &mut s.root.children[1].children[0];
        asked.role = Role::Sheet;
        asked.label = label.map(str::to_owned);
        s
    };
    let ask = |after: Screen, outputs: &[&str], steps: u32| {
        let mut c = config();
        c.policy.max_steps = steps;
        let phone = Phone::new(note(), move |cmd, s: &Screen| {
            if index_of_or_none(s, "Delete Note?").is_none() && taps(cmd, s, "Delete") {
                return Transition::Go(after.clone());
            }
            Transition::Stay
        });
        run(
            c,
            "Delete the note",
            MemoryStore::new(),
            phone,
            Script::model(outputs).decisions(&[true]),
        )
    };
    let delete = tap("Delete", &note());
    let r = ask(sheet(Some("Delete Note")), &[&delete, DONE, DONE], 9);
    let user = &r.requests[2].user;
    assert!(
        user.contains("the alert \"Delete Note\" is still open"),
        "{user}"
    );
    // A sheet without a name is a page or a picker.
    let r = ask(sheet(None), &[&delete, DONE], 9);
    assert_eq!(r.requests.len(), 2, "{}", r.last_user());
    // A step on the question that does nothing does not make it part of the page.
    let title = tap("Delete Note?", &note_alert());
    let r = ask(note_alert(), &[&delete, &title, &title, DONE], 9);
    assert!(
        !r.all_prompt_text().contains("is still open"),
        "a failed step says it already"
    );
    // A notice with one button asks nothing.
    let mut notice = note_alert();
    notice.root.children[1].children[0].children.remove(1);
    let r = ask(notice, &[&delete, DONE], 9);
    assert_eq!(r.requests.len(), 2, "{}", r.last_user());
    // No step left to say it again: the first one counts.
    let r = ask(note_alert(), &[&delete, DONE], 2);
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.outcome.summary
    );

    // The routine learned from "delete, done, done" meets the question again.
    let learned = run(
        config(),
        "Open the question",
        MemoryStore::new(),
        note_phone(note()),
        Script::model(&[&delete, DONE, DONE]).decisions(&[true]),
    );
    let again = run(
        config(),
        "Open the question",
        learned.memory,
        note_phone(note()),
        Script::model(&[DONE, DONE]).decisions(&[true]),
    );
    assert!(
        !again.requests.is_empty(),
        "the model decides over an open question"
    );
}

/// A declined risk is as unwanted another way; a declined harmless step is not. And the last
/// lines name `fail` after a refusal: told only "choose the next action", models went on.
#[test]
fn a_declined_risk_and_a_declined_step_say_different_things() {
    let buy = tap("Buy now", &product_screen());
    let fail = "{\"action\":\"fail\",\"reason\":\"declined\"}";
    let risk = run(
        config(),
        "Buy the headphones",
        MemoryStore::new(),
        buy_phone(),
        Script::model(&[&buy, fail]).decisions(&[false]),
    );
    let user = risk.last_user();
    assert!(
        user.contains("Do not try this again or do it another way; use fail"),
        "{user}"
    );
    assert!(
        user.ends_with("this is finished, use done; if it cannot be done without that, use fail; otherwise choose the next action.\nYour JSON reply:"),
        "{user}"
    );
    let mut c = config();
    c.policy.mode = jarvis_proto::PolicyMode::StepByStep;
    let wish = tap("Add to wishlist", &product_screen());
    let step = run(
        c,
        "Save the headphones",
        MemoryStore::new(),
        buy_phone(),
        Script::model(&[&wish, fail]).decisions(&[false]),
    );
    let user = step.last_user();
    assert!(
        user.contains("Do not try this again; find another way or use fail"),
        "{user}"
    );
}

/// "Typed" is not "sent", but only where something waits to be sent, and only until the next
/// step: left in the list after Send, the words made a model send the text once more.
#[test]
fn a_typed_text_waits_only_until_the_next_step() {
    let chat = |text: Option<&str>, sent: bool| {
        let mut field = node(Role::TextView, "Message", rect(16.0, 700.0, 250.0, 44.0));
        field.value = text.map(str::to_owned);
        field.focused = text.is_some();
        let mut all = vec![field];
        if text.is_some() {
            all.push(node(Role::Button, "Send", rect(280.0, 700.0, 60.0, 44.0)));
        }
        if sent {
            all.push(node(Role::Cell, "late", rect(16.0, 300.0, 300.0, 44.0)));
        }
        screen(
            "com.apple.MobileSMS",
            "Messages",
            root("Mom", all),
            text.is_some(),
        )
    };
    let (empty, typed, sent) = (
        chat(None, false),
        chat(Some("late"), false),
        chat(None, true),
    );
    let after = (typed.clone(), sent.clone());
    let phone = Phone::new(empty.clone(), move |cmd, s: &Screen| match cmd {
        RunnerCommand::TypeText { .. } => Transition::Go(after.0.clone()),
        _ if taps(cmd, s, "Send") => Transition::Go(after.1.clone()),
        _ if taps(cmd, s, "Message") => {
            let mut s = s.clone();
            s.root.children[0].children[0].focused = true;
            s.keyboard_visible = true;
            Transition::Go(s)
        }
        _ => Transition::Stay,
    });
    let type_it = format!(
        "{{\"action\":\"type\",\"element\":{},\"text\":\"late\"}}",
        index_of(&empty, "Message")
    );
    let r = run(
        config(),
        "Tell Mom: late",
        MemoryStore::new(),
        phone,
        Script::model(&[&type_it, &tap("Send", &typed), DONE]).decisions(&[true, true]),
    );
    let waits = "not sent or submitted yet";
    assert!(r.requests[1].user.contains(waits), "{}", r.requests[1].user);
    assert!(
        !r.requests[2].user.contains(waits),
        "{}",
        r.requests[2].user
    );
}

/// Asked, answered, asked again: the third of the same questions on one screen is not put to
/// the owner any more, and a model that insists ends the task.
#[test]
fn the_same_question_on_the_same_screen_ends_as_a_loop() {
    let ask = r#"{"action":"ask_user","question":"Which lamp?"}"#;
    let r = run(
        config(),
        "Add the lamp",
        MemoryStore::new(),
        Phone::still(product(0)),
        Script::model(&[ask; 12]).answers(&["The small one"; 12]),
    );
    let asked = r.effects.iter();
    let asked = asked
        .filter(|e| matches!(e, Effect::AskUser { .. }))
        .count();
    assert_eq!(asked, 2, "{}", r.outcome.summary);
    assert_eq!(r.outcome.status, OutcomeStatus::Failed);
    assert!(
        r.outcome.summary.starts_with("Stuck:"),
        "{}",
        r.outcome.summary
    );
}

/// Runner text has no word for what holds a button, and any app can use the identifier: only
/// the typed tree says `(back)`.
#[test]
fn runner_text_names_no_back_button() {
    let back = node(Role::Button, "Lamps", rect(16.0, 60.0, 90.0, 44.0));
    let bar = UiNode::new(Role::NavigationBar, rect(0.0, 60.0, 393.0, 44.0))
        .with_children(vec![back.with_identifier("BackButton")]);
    let shop = screen("com.example.shop", "Shop", root("Shop", vec![bar]), false);
    for (typed, line) in [
        (true, "[1] Button \"Lamps\" (back)\n"),
        (false, "[1] Button \"Lamps\"\n"),
    ] {
        let task = TaskSpec::new("t", "Add the lamp");
        let mut session = Session::new(config(), task, MemoryStore::new());
        session.step(TimedEvent::new(1_000, Event::Start));
        let seen = Observation::new(shop.clone());
        let seen = if typed {
            Event::Observed(seen)
        } else {
            Event::ObservedRunnerText(seen)
        };
        let Effect::Infer(request) = session.step(TimedEvent::new(1_100, seen)) else {
            panic!("the model is asked");
        };
        assert!(request.user.contains(line), "{}", request.user);
    }
}

/// A new message: who it goes to, the people that fit what was typed there, the text, and Send,
/// which is grey until somebody is chosen.
fn new_message(to: &str, chosen: bool, text_typed: &str) -> Screen {
    let field = |role, label: &str, value: &str, y| {
        let mut f = node(role, label, rect(60.0, y, 280.0, 40.0));
        f.value = (!value.is_empty()).then(|| value.to_owned());
        f
    };
    let mut kids = vec![text("New Message", rect(130.0, 70.0, 140.0, 30.0))];
    if chosen {
        kids.push(node(
            Role::Button,
            "Sam Carter",
            rect(60.0, 120.0, 200.0, 40.0),
        ));
    } else {
        kids.push(field(Role::TextField, "To:", to, 120.0));
        let people = [
            "Sam Carter, mobile",
            "Samira Haddad, mobile",
            "Lena Fischer, mobile",
        ];
        let fits = |p: &&str| !to.is_empty() && p.to_lowercase().contains(&to.to_lowercase());
        for (p, y) in people.into_iter().filter(fits).zip([200.0, 260.0]) {
            kids.push(node(Role::Cell, p, rect(0.0, y, 393.0, 52.0)));
        }
    }
    kids.push(field(Role::TextView, "Message", text_typed, 700.0));
    if !text_typed.is_empty() {
        let mut send = node(Role::Button, "Send", rect(345.0, 700.0, 40.0, 40.0));
        send.enabled = chosen;
        kids.push(send);
    }
    screen(
        "com.apple.MobileSMS",
        "Messages",
        root("Messages", kids),
        false,
    )
}

/// The phone on [`new_message`]: what is typed goes into the field that was tapped, and a tap on
/// a person chooses them.
fn message_phone() -> Phone {
    let (mut to, mut chosen, mut body, mut in_body) = (String::new(), false, String::new(), false);
    Phone::new(new_message("", false, ""), move |cmd, s: &Screen| {
        match cmd {
            RunnerCommand::TypeText { text, .. } if in_body => body.push_str(text),
            RunnerCommand::TypeText { text, .. } => to.push_str(text),
            _ if taps(cmd, s, "Message") => in_body = true,
            _ if taps(cmd, s, "To:") => in_body = false,
            _ if taps(cmd, s, "Sam Carter, mobile") => chosen = true,
            _ => return Transition::Stay,
        }
        let mut now = new_message(&to, chosen, &body);
        let label = if in_body { "Message" } else { "To:" };
        let kids = &mut now.root.children[0].children;
        for k in kids.iter_mut().filter(|k| k.role.is_text_input()) {
            k.focused = k.label.as_deref() == Some(label);
        }
        now.keyboard_visible = true;
        Transition::Go(now)
    })
}

/// SMA-6. Seen: "Sam" typed into "To:", the text typed, and "is disabled" seven times for a tap on
/// Send. The refusal says what is missing, as far as the page shows it; and so does the typing
/// before it, since a model held to the grammar cannot choose a greyed-out button any more.
#[test]
fn a_greyed_out_button_says_what_it_waits_for() {
    let into = |label: &str, text: &str, s: &Screen| {
        let at = index_of(s, label);
        format!("{{\"action\":\"type\",\"element\":{at},\"text\":\"{text}\"}}")
    };
    let play = |script: &[&str]| {
        let script = Script::model(&[script, &[DONE]].concat()).decisions(&[true; 9]);
        run(
            config(),
            "Tell Sam: late",
            MemoryStore::new(),
            message_phone(),
            script,
        )
    };
    // The name is typed, not chosen.
    let r = play(&[
        &into("To:", "Sam", &new_message("", false, "")),
        &into("Message", "late", &new_message("Sam", false, "")),
        &tap("Send", &new_message("Sam", false, "late")),
        &tap("Sam Carter, mobile", &new_message("Sam", false, "late")),
        &tap("Send", &new_message("Sam", true, "late")),
    ]);
    let choose = |q: &str| {
        format!("{q}Sam{q} in {q}To:{q} is only typed, choose the right one from the list\n")
    };
    let typed =
        "\"late\" -> ok; field now \"late\"; new Button \"Send\"; not sent or submitted yet";
    for (request, line) in [
        (
            2,
            format!("{typed}; \"Send\" is disabled; {}", choose("\"")),
        ),
        (3, format!("element 6 is disabled; {}", choose("'"))),
    ] {
        let user = &r.requests[request].user;
        assert!(user.contains(&line), "{line}\n{user}");
    }
    // Before that nothing was greyed out, and once a person is chosen nothing is missing.
    for request in [1, 4, 5] {
        let user = &r.requests[request].user;
        let steps = user.lines().filter(|l| l.contains(" -> "));
        let newest = steps.last().unwrap();
        assert!(!newest.contains("only typed"), "{newest}");
    }
    // Nobody named at all.
    let r = play(&[
        &into("Message", "late", &new_message("", false, "")),
        &tap("Send", &new_message("", false, "late")),
    ]);
    for (request, line) in [
        (1, "\"Send\" is disabled; still empty: \"To:\"\n"),
        (2, "element 4 is disabled; still empty: 'To:'\n"),
    ] {
        let user = &r.requests[request].user;
        assert!(user.contains(line), "{line}\n{user}");
    }
}
