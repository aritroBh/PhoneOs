//! What the model is told and offered, what counts as the same step again, and where a
//! step goes: each rule asked by itself.

use super::super::*;
use super::steps::{at, at_with, button, page, row, see, TAP};
use super::typing;
use jarvis_proto::fixtures::{node, rect, text};
use jarvis_proto::{ModelProfile, Role, Screen, UiNode};

const SHOP: &str = "com.example.shop";
const HOME: &str = "com.apple.springboard";

/// What the runner is sent: its command as JSON.
fn command(out: Out) -> serde_json::Value {
    let effect = serde_json::to_value(out.into_effect()).unwrap_or_default();
    effect["command"].clone()
}

/// The same button at the same place, and the same words on it. While they are part of the
/// button a tap goes to the button; beside it in the tree they are something that covers it.
#[test]
fn a_plan_ends_when_something_comes_to_lie_on_its_button() {
    let words = || text("Sold out", rect(16.0, 100.0, 361.0, 44.0));
    let part = button("Like", 0).with_children(vec![words()]);
    let mut s = at(page(SHOP, vec![part]));
    let basis = PlanBasis {
        action: TAP,
        source: Source::Model,
        seen: s.current.clone(),
    };
    assert_eq!(s.plan_holds(&basis), None);
    see(&mut s, page(SHOP, vec![button("Like", 0), words()]));
    let why = "its control is now covered at the point it touches";
    assert_eq!(s.plan_holds(&basis), Some(why));
}

/// The rows of a list are the edit menu's items right after its first page was seen in this
/// app; after any other look they are rows again.
#[test]
fn rows_are_menu_items_only_while_the_menu_is_up() {
    let menu = |app: &str| {
        let item = row(Role::Other("MenuItem".into()), "Copy", 0);
        page(app, vec![item])
    };
    let list = |app: &str| {
        let frame = rect(16.0, 100.0, 361.0, 200.0);
        let cell = UiNode::new(Role::Cell, frame).with_children(vec![button("Blue", 0)]);
        let rows = UiNode::new(Role::CollectionView, frame).with_children(vec![cell]);
        page(app, vec![rows])
    };
    let plain = page(SHOP, vec![button("Blue", 0)]);
    let mail = "com.example.mail";
    let is_menu = |looks: Vec<Screen>| {
        let mut s = at(page(SHOP, vec![]));
        looks.into_iter().for_each(|look| see(&mut s, look));
        s.current
            .screen
            .elements
            .iter()
            .any(|e| e.role.is_menu_item())
    };
    assert!(is_menu(vec![menu(SHOP), list(SHOP), list(SHOP)]));
    assert!(!is_menu(vec![list(SHOP)]));
    assert!(
        !is_menu(vec![menu(SHOP), plain, list(SHOP)]),
        "closed since"
    );
    assert!(!is_menu(vec![menu(mail), list(SHOP)]), "another app's menu");
    let away = vec![menu(SHOP), list(mail), list(SHOP)];
    assert!(!is_menu(away), "left the app since");
}

/// A question warns that a step may have happened already: that step, or one of its kind,
/// and no other. For a text it says so in other words than for Return.
#[test]
fn only_a_step_like_the_lost_one_carries_the_warning() {
    let name = row(Role::TextField, "Name", 2);
    let shown = vec![button("Place order", 0), button("Delete", 1), name];
    let mut s = at(page(SHOP, shown));
    let warning = |s: &Session, gate: &Action, stage: Stage, risk: RiskCategory| {
        let rows = s.risk_question(gate, stage, risk, None);
        let notes = [true, false].map(prompt::tried_note);
        let is = |note: &QuestionRow| rows.iter().any(|r| r.text == note.text);
        (is(&notes[0]), is(&notes[1]))
    };
    let (buy, delete, send) = (
        RiskCategory::Purchase,
        RiskCategory::Delete,
        RiskCategory::SendMessage,
    );
    let (whole, other) = (Stage::Whole, Action::Tap { element: 2 });
    assert_eq!(warning(&s, &TAP, whole, buy), (false, false));
    let lost = tried(&TAP, whole, buy, &s.current.screen);
    s.evidence.tried_unseen(lost);
    assert_eq!(warning(&s, &TAP, whole, buy), (false, true));
    assert_eq!(warning(&s, &other, whole, delete), (false, false));

    let text = Action::Type {
        element: Some(3),
        text: "hello".into(),
        submit: true,
    };
    let lost = tried(&text, Stage::Typing, send, &s.current.screen);
    s.evidence.tried_unseen(lost);
    assert_eq!(warning(&s, &text, Stage::Typing, send), (true, false));
    assert_eq!(warning(&s, &text, Stage::Return, send), (false, true));
}

/// The model asked for a picture and none came: it is told once, whatever else it is told.
#[test]
fn the_model_is_told_that_no_picture_came() {
    let mut s = at(page(SHOP, vec![button("Like", 0)]));
    s.notes.push("The page is still loading.".into());
    for _ in 0..2 {
        let Effect::Infer(request) = s.infer(RequestKind::Vision).into_effect() else {
            panic!("the model is asked");
        };
        let said = request.user.matches(prompt::NO_SCREENSHOT_NOTE).count();
        assert_eq!(said, 1);
        assert!(request.user.contains("still loading"));
    }
}

/// A model that can see is offered a look, except at Jarvis's own app.
#[test]
fn a_model_that_sees_is_offered_a_look() {
    let offered = |sees: bool, own: &[&str]| {
        let config = SessionConfig {
            model: ModelProfile {
                supports_vision: sees,
                supports_grammar: true,
                ..ModelProfile::default()
            },
            agent_bundle_ids: own.iter().map(|&o| o.to_owned()).collect(),
            ..SessionConfig::default()
        };
        let s = at_with(config, page(SHOP, vec![button("Like", 0)]));
        let grammar = s.build_request(None).grammar.unwrap_or_default();
        assert!(grammar.contains("press_home"), "{grammar}");
        grammar.contains("look")
    };
    assert!(offered(true, &[]));
    assert!(!offered(false, &[]));
    assert!(!offered(true, &[SHOP]));
}

/// A long press is as long as the model says, between the shortest that is one and the
/// longest Jarvis makes.
#[test]
fn a_long_press_keeps_its_length() {
    let sent = |ms: u64| {
        let mut s = at(page(SHOP, vec![button("Like", 0)]));
        let press = Action::LongPress {
            element: 1,
            duration_ms: ms,
        };
        command(s.propose(0, press, Source::Model))["duration_ms"].as_u64()
    };
    let (least, most) = (MIN_LONG_PRESS_MS, MAX_LONG_PRESS_MS);
    assert_eq!(sent(least), Some(least));
    assert_eq!(sent(least + 1), Some(least + 1));
    assert_eq!(sent(least - 1), Some(DEFAULT_LONG_PRESS_MS));
    assert_eq!((sent(most), sent(most + 1)), (Some(most), Some(most)));
}

/// A tap on an icon goes into the app it opens; a long press only opens the icon's menu on
/// the Home Screen.
#[test]
fn a_tap_on_an_icon_goes_into_its_app() {
    let icon = node(
        Role::Other("Icon".into()),
        "Shop",
        rect(30.0, 100.0, 60.0, 60.0),
    );
    let config = SessionConfig {
        known_apps: vec![AppInfo::new(SHOP, "Shop")],
        ..SessionConfig::default()
    };
    let s = at_with(config, page(HOME, vec![icon]));
    let goes = |action: Action| match s.prepare(&action, Source::Model) {
        Ok(
            Prepared::Execute(step)
            | Prepared::Confirm(step, _)
            | Prepared::FirstUse { pending: step, .. },
        ) => step.places,
        _ => Vec::new(),
    };
    assert_eq!(goes(TAP), [FlowContext::app(SHOP)]);
    let press = Action::LongPress {
        element: 1,
        duration_ms: 800,
    };
    assert_eq!(goes(press), [FlowContext::app(HOME)]);
}

/// Return is pressed in the field the text went into; when that is not found any more, in
/// the focused one. A greyed-out field gets none.
#[test]
fn return_goes_into_the_field_of_the_text() {
    let field = |label: &str, at: u32| row(Role::TextField, label, at).with_value("hello");
    let pressed = |controls: Vec<UiNode>, field: Option<u32>, approved: bool| {
        let mut s = at(page(SHOP, controls));
        // An owner who is asked about nothing.
        s.config.policy.confirm.clear();
        let fp = field
            .and_then(|i| s.current.screen.get(i))
            .map(|e| e.fingerprint);
        let step = typing((*s.current.screen).clone(), None, "hello");
        let next = s
            .gate_return_after(0, step, fp, approved)
            .into_effect()
            .name();
        let into = match &s.state {
            State::AwaitingAct { pending, .. } => pending.gate.element(),
            State::AwaitingObservation {
                purpose: ObservePurpose::Approved(look),
            } => look.pending.gate.element(),
            _ => None,
        };
        let told = s.history.recent(1).first().map(|(_, e)| e.result.clone());
        (next, into, told)
    };
    let page = || {
        vec![
            button("Menu", 0).focused(true),
            field("Name", 1),
            field("City", 2).focused(true),
        ]
    };
    assert_eq!(pressed(page(), Some(2), false), ("act", Some(2), None));
    assert_eq!(pressed(page(), None, false), ("act", Some(3), None));
    // After a yes that covered a part of it, the session looks before it presses.
    assert_eq!(pressed(page(), Some(2), true), ("observe", Some(2), None));
    let grey = vec![field("Name", 0).enabled(false)];
    let held = Some(prompt::RESULT_RETURN_HELD.to_owned());
    assert_eq!(pressed(grey, Some(1), false), ("infer", None, held));
}

/// The text is looked for in the field it was typed into: without a named one, the focused
/// field, not a focused button.
#[test]
fn typed_text_is_looked_for_in_the_focused_field() {
    let s = at(page(
        SHOP,
        vec![
            button("Menu", 0).focused(true),
            row(Role::TextField, "Name", 1),
            row(Role::TextField, "City", 2).focused(true),
        ],
    ));
    let text = Action::Type {
        element: None,
        text: "hello".into(),
        submit: false,
    };
    let typing = RunnerCommand::TypeText {
        text: "hello".into(),
        expect: None,
    };
    let check = s.read_back(&text, [typing].into()).1;
    let city = s.current.screen.get(3).map(|e| e.fingerprint);
    assert_eq!(check.map(|c| c.field), Some(city));
}

fn call(day: &str) -> Action {
    Action::CallTool {
        name: "events".into(),
        args: serde_json::json!({ "day": day }),
    }
}

/// The step was chosen again and again and the model was warned twice: once more ends the
/// task. Another step, or the same one on another page, begins anew; a tool is the same
/// tool on every page.
#[test]
fn the_same_step_after_two_warnings_ends_the_task() {
    let shown = || page(SHOP, vec![button("Add", 0), button("Like", 1)]);
    let elsewhere = || {
        page(
            SHOP,
            vec![button("Add", 0), button("Pay", 1), button("Back", 2)],
        )
    };
    let after = |run: &Action, warnings: u32, now: Screen, next: &Action| {
        let mut s = at(shown());
        s.repeat = Some(RepeatRun {
            key: repeat_key(run, &s.current.screen, &[]).unwrap_or_default(),
            layout: layout(&s.current.screen),
            first: (*s.current.safe).clone(),
            count: REPEAT_FINAL,
            warnings,
        });
        see(&mut s, now);
        let end = s
            .repeat_check(0, next, Source::Model)
            .map(|o| o.into_effect().name());
        (end, s.repeat.is_some())
    };
    let like = Action::Tap { element: 2 };
    let ended = (Some("finished"), true);
    let anew = (None, false);
    assert_eq!(after(&TAP, 2, shown(), &TAP), ended);
    assert_eq!(after(&TAP, 1, shown(), &TAP), (None, true));
    assert_eq!(after(&TAP, 2, shown(), &like), anew);
    assert_eq!(after(&TAP, 2, elsewhere(), &TAP), anew);
    assert_eq!(
        after(&call("Monday"), 2, elsewhere(), &call("Monday")),
        ended
    );
    assert_eq!(after(&call("Monday"), 2, shown(), &call("Tuesday")), anew);
}

/// How often a step was done in a row: the same step on the same page, or the same call
/// wherever; anything else begins to count anew.
#[test]
fn only_the_same_step_is_counted_on() {
    let shown = || page(SHOP, vec![button("Add", 0), button("Like", 1)]);
    let elsewhere = || {
        page(
            SHOP,
            vec![button("Add", 0), button("Pay", 1), button("Back", 2)],
        )
    };
    let count = |first: &Action, then: Screen, second: &Action| {
        let mut s = at(shown());
        let step = |s: &Session, action: &Action| Pending {
            action: action.clone(),
            before_safe: s.current.safe.clone(),
            ..typing((*s.current.screen).clone(), None, "")
        };
        let one = step(&s, first);
        s.count_repeat(&one);
        see(&mut s, then);
        let two = step(&s, second);
        s.count_repeat(&two);
        s.repeat.map(|run| run.count)
    };
    let like = Action::Tap { element: 2 };
    assert_eq!(count(&TAP, shown(), &TAP), Some(2));
    assert_eq!(count(&TAP, shown(), &like), Some(1));
    assert_eq!(count(&TAP, elsewhere(), &TAP), Some(1));
    assert_eq!(
        count(&call("Monday"), elsewhere(), &call("Monday")),
        Some(2)
    );
    assert_eq!(count(&call("Monday"), shown(), &call("Tuesday")), Some(1));
}

/// A page that shows a page that shows a page: three places see that Jarvis waits there. The
/// question names as many as fit, and its yes is for those; the rest is asked next.
#[test]
fn a_question_that_cannot_name_all_places_is_asked_in_parts() {
    let asked = |app_name: &str| {
        let web = |y: f64, inside: Vec<UiNode>| {
            let title = text("Offer", rect(20.0, y, 100.0, 20.0));
            let mut children = vec![title];
            children.extend(inside);
            let frame = rect(0.0, y, 393.0, 700.0 - y);
            UiNode::new(Role::WebView, frame).with_children(children)
        };
        let mut shown = page(
            SHOP,
            vec![button("Menu", 0), web(200.0, vec![web(400.0, vec![])])],
        );
        shown.app_name = Some(app_name.into());
        let mut s = at(shown);
        s.confine.read(FlowContext::app("com.apple.mobilenotes"));
        let wait = Action::Wait { ms: 1_000 };
        match s.flow_for(&wait, None, true, None, Source::Model) {
            Ok(Some(flow)) => (flow.targets.len(), flow.dests.len(), flow.partial),
            _ => (0, 0, false),
        }
    };
    assert_eq!(asked("Shop"), (3, 3, false));
    // As long as a question shows a name.
    let long = "Shop $1000.00 $2000.00 $3000.00 $4000.00";
    assert_eq!(asked(long), (3, 2, true));
}
