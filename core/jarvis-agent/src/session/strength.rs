//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the session's own
//! small rules: whether a plan made on an old look still fits the new one, what counts as
//! the same step again, which apps the owner's rules name.

use super::*;
use crate::rounds::same_layout;
use jarvis_proto::{AppRule, ModelProfile, Policy, Rect, Role, TrustLevel};

/// A change made to a screen, and its name.
type Change<'a, T> = (&'a str, &'a dyn Fn(&mut T));

/// A look at one switch, "Wi-Fi", at its place on the screen.
fn look() -> Current {
    let element = Element {
        index: 1,
        role: Role::Switch,
        label: "Wi-Fi".into(),
        value: Some("0".into()),
        placeholder: None,
        frame: Rect::new(16.0, 100.0, 361.0, 44.0),
        enabled: true,
        focused: false,
        selected: false,
        secure: false,
        fingerprint: 7,
    };
    let node = RawNode {
        node: 3,
        role: Role::Switch,
        frame: element.frame,
        label: Some("Wi-Fi".into()),
        text: true,
        keyboard: false,
        banner: false,
        grid_cell: false,
        symbol: None,
        in_cell: false,
        yields_to: None,
        whole: None,
    };
    let mut screen = CompactScreen {
        app_bundle_id: "com.apple.Preferences".into(),
        app_name: Some("Settings".into()),
        size: Size::new(393.0, 852.0),
        keyboard_visible: false,
        elements: vec![element],
        cues: Default::default(),
    };
    screen.app_name = Some("Settings".into());
    Current {
        screen: Arc::new(screen),
        sources: vec![3],
        nodes: vec![node],
        ..Current::default()
    }
}

/// The same look with its switch changed.
fn with_element(change: impl Fn(&mut Element)) -> Current {
    let mut c = look();
    change(&mut Arc::make_mut(&mut c.screen).elements[0]);
    c
}

/// The model decided on the switch it saw. If anything about the switch is different on the
/// fresh look, it is not that switch any more; the cursor and a point or two do not matter.
#[test]
fn a_plan_is_for_the_control_that_was_seen() {
    let same = |new: &Current| {
        let old = look();
        same_control(&old, &old.screen.elements[0], new, &new.screen.elements[0])
    };
    assert!(same(&look()));
    assert!(same(&with_element(|e| e.focused = true)));
    assert!(same(&with_element(|e| e.frame.y += 2.0)));

    let changes: [Change<Element>; 13] = [
        ("another number", &|e| e.index = 2),
        ("another identity", &|e| e.fingerprint = 8),
        ("another kind", &|e| e.role = Role::Button),
        ("another name", &|e| e.label = "Bluetooth".into()),
        ("already on", &|e| e.value = Some("1".into())),
        ("another hint", &|e| e.placeholder = Some("Name".into())),
        ("greyed out", &|e| e.enabled = false),
        ("selected", &|e| e.selected = true),
        ("a password field", &|e| e.secure = true),
        ("further right", &|e| e.frame.x += 3.0),
        ("lower", &|e| e.frame.y += 3.0),
        ("wider", &|e| e.frame.width += 3.0),
        ("higher", &|e| e.frame.height += 3.0),
    ];
    for (what, change) in changes {
        assert!(!same(&with_element(change)), "{what}");
    }
    let mut elsewhere = look();
    elsewhere.sources = vec![4];
    assert!(!same(&elsewhere), "another node of the tree");
}

/// What lies under the finger must be what lay there: nothing more, nothing less, nothing
/// else. What changes elsewhere on the screen does not matter.
#[test]
fn a_plan_is_for_what_lay_under_the_finger() {
    let p = Point::new(100.0, 120.0);
    let same = |change: &dyn Fn(&mut Vec<RawNode>)| {
        let mut new = look();
        change(&mut new.nodes);
        same_under(&look(), &new, p)
    };
    assert!(same(&|_| {}));
    let banner = |n: &mut Vec<RawNode>, y: f64| {
        let mut b = n[0].clone();
        b.node = 9;
        b.role = Role::Other("Banner".into());
        b.label = Some("New message".into());
        b.frame.y = y;
        n.push(b);
    };
    assert!(same(&|n| banner(n, 700.0)), "a banner elsewhere");
    assert!(same(&|n| n[0].frame.x += 2.0), "two points");
    let changes: [Change<Vec<RawNode>>; 8] = [
        ("a banner over it", &|n| banner(n, 100.0)),
        ("nothing there", &|n| n.clear()),
        ("another node", &|n| n[0].node = 4),
        ("another kind", &|n| n[0].role = Role::Button),
        ("another name", &|n| n[0].label = Some("Bluetooth".into())),
        ("its text gone", &|n| n[0].text = false),
        ("a key now", &|n| n[0].keyboard = true),
        ("moved", &|n| n[0].frame.y += 3.0),
    ];
    for (what, change) in changes {
        assert!(!same(change), "{what}");
    }
}

/// Two looks are one only when their time, their hash and their digest are the same.
#[test]
fn two_looks_are_the_same_only_when_all_says_so() {
    let mut a = look();
    a.at_ms = 5;
    a.hash = 6;
    assert!(a.same_observation(&a.clone()));
    let mut later = a.clone();
    later.at_ms = 9;
    let mut other = a.clone();
    other.hash = 9;
    assert!(!a.same_observation(&later) && !a.same_observation(&other));
    let mut digest = a.clone();
    let screen = jarvis_proto::Screen {
        app_bundle_id: "com.example.app".into(),
        app_name: None,
        size: Size::new(393.0, 852.0),
        root: jarvis_proto::UiNode::default(),
        keyboard_visible: false,
        orientation: Default::default(),
        tree_cut: false,
    };
    digest.digest = jarvis_observe::screen_digest(&screen);
    assert!(!a.same_observation(&digest));
}

/// The place a plan touches first: a tap's point, a press's, the start of a drag.
#[test]
fn a_plan_touches_first_where_its_first_gesture_starts() {
    let at = Point::new(10.0, 20.0);
    let wait = RunnerCommand::Wait { ms: 100 };
    let drag = RunnerCommand::Swipe {
        from: at,
        to: Point::new(300.0, 20.0),
        duration_ms: 200,
        expect: None,
    };
    let (x, y, expect) = (at.x, at.y, None);
    let tap = RunnerCommand::Tap { x, y, expect: None };
    let press = RunnerCommand::LongPress {
        x,
        y,
        duration_ms: 800,
        expect,
    };
    let first = |c: Vec<RunnerCommand>| planned_point(&Exec::Runner(c.into()));
    for gesture in [tap, press, drag] {
        assert_eq!(first(vec![wait.clone(), gesture]), Some(at));
    }
    assert_eq!(first(vec![wait]), None);
}

/// Pressing the same button again counts as the same step again; "next page" and a volume
/// slider are pressed again on purpose. (The rule moved to `crate::rounds`: such a control
/// counts too now, but goes on as long as it leads to a new screen.)
#[test]
fn a_step_repeats_when_the_same_control_is_used_the_same_way() {
    let screen = |label: &str, role: Role| {
        let mut c = with_element(|e| {
            e.label = label.into();
            e.role = role.clone();
        });
        Arc::make_mut(&mut c.screen).clone()
    };
    let tap = Action::Tap { element: 1 };
    let again = |label: &str, role: Role| {
        let on = screen(label, role);
        assert_eq!(step_key(&tap, &on).as_deref(), Some("tap#7"));
        Step::of(&tap, &on, &[]).unwrap().again
    };
    assert!(!again("Buy", Role::Button));
    assert!(again("Volume  Up", Role::Button));
    assert!(again("Brightness", Role::Slider));
    assert!(again("Year", Role::Picker));

    let at = |x: f64| {
        let a = Action::TapPoint { x, y: 0.5 };
        step_key(&a, &screen("Buy", Role::Button))
    };
    assert_eq!(at(0.25), at(0.25));
    assert!(at(0.25).is_some());
    assert_ne!(at(0.25), at(0.75));
}

/// Two screens without anything in common are not the same page, not even when one of them
/// lists nothing.
#[test]
fn an_empty_page_is_only_like_an_empty_page() {
    let (none, some): (BTreeSet<u64>, BTreeSet<u64>) = (BTreeSet::new(), [1, 2].into());
    assert!(same_layout(&none, &none));
    assert!(!same_layout(&none, &some) && !same_layout(&some, &none));
    assert!(same_layout(&some, &some));
}

/// Each risk has a name of its own in the notes for the model.
#[test]
fn every_risk_has_its_own_name() {
    let names: BTreeSet<&str> = RiskCategory::ALL
        .iter()
        .map(|c| category_name(*c))
        .collect();
    assert_eq!(names.len(), RiskCategory::ALL.len());
    assert!(names.contains("payment") && !names.contains(""));
}

/// An app the owner's rule names is known by that name: only when the rule is for one whole
/// app, and the phone does not list it already.
#[test]
fn a_rule_for_one_app_tells_its_name() {
    let known = |id: &str, name: &str| {
        let config = SessionConfig {
            known_apps: vec![AppInfo::new("com.example.notes", "Notes")],
            policy: Policy {
                app_rules: vec![AppRule::new(id, TrustLevel::Guarded).with_name(name)],
                ..Policy::default()
            },
            ..SessionConfig::default()
        };
        named_apps(&config).iter().any(|a| a.name == name)
    };
    assert!(known("com.example.shop", "Shop"));
    for (id, name) in [
        ("com", "Shop"),
        ("com.example.", "Shop"),
        ("com.example.*", "Shop"),
        ("com.example.shop", " "),
        ("COM.example.Notes", "My notes"),
    ] {
        assert!(!known(id, name), "{id:?} {name:?}");
    }
}

/// The second command of a plan types into the field the first one tapped only for typing
/// and clearing, and only when it is typing.
#[test]
fn typing_follows_a_tap_only_in_a_field() {
    let typing = Action::Type {
        element: Some(1),
        text: "hello".into(),
        submit: false,
    };
    let here = Action::Type {
        element: None,
        text: "hello".into(),
        submit: false,
    };
    let clear = Action::Clear { element: 1 };
    let tap = Action::Tap { element: 1 };
    let text = RunnerCommand::TypeText {
        text: "hello".into(),
        expect: None,
    };
    let key = |key| RunnerCommand::PressKey { key, expect: None };
    let (delete, home) = (key(Key::Delete), key(Key::Home));
    assert!(types_after_focus_tap(&typing, &text) && types_after_focus_tap(&clear, &delete));
    for (action, next) in [
        (&typing, &home),
        (&here, &text),
        (&tap, &text),
        (&clear, &home),
    ] {
        assert!(!types_after_focus_tap(action, next), "{action:?} {next:?}");
    }
}

/// Whether typed text arrived is looked up afterwards, for text in a field that shows it: a
/// password field shows nothing, and without text there is nothing to look for.
#[test]
fn only_typed_text_that_can_be_seen_is_checked() {
    let mut session = Session::new(
        SessionConfig {
            policy: Policy::default(),
            tools: Vec::new(),
            model: ModelProfile::default(),
            known_apps: Vec::new(),
            agent_bundle_ids: Vec::new(),
            drive_own_app: false,
            skill: None,
        },
        TaskSpec::new("t", "Type hello"),
        MemoryStore::new(),
    );
    let mut checked = |text: &str, secure: bool, types: bool| {
        session.current = with_element(|e| {
            e.role = Role::TextField;
            e.secure = secure;
            e.focused = true;
        });
        let action = Action::Type {
            element: None,
            text: text.into(),
            submit: false,
        };
        let queue = if types {
            vec![RunnerCommand::TypeText {
                text: text.into(),
                expect: None,
            }]
        } else {
            vec![RunnerCommand::Wait { ms: 100 }]
        };
        session.read_back(&action, queue.into()).1
    };
    let check = checked("hello", false, true).expect("checked");
    assert_eq!((check.typed.as_str(), check.field), ("hello", Some(7)));
    assert!(checked("hello", true, true).is_none());
    assert!(checked("", false, true).is_none());
    assert!(checked("hello", false, false).is_none());
}

/// Return is pressed after the typed text has been checked: the typing itself carries it
/// only when it is not the typing part of a two-part step.
#[test]
fn the_typing_part_never_presses_return() {
    let whole = Action::Type {
        element: Some(1),
        text: "hello".into(),
        submit: true,
    };
    let submits = |stage| {
        matches!(
            typing_part(&whole, stage),
            Action::Type { submit: true, .. }
        )
    };
    assert!(!submits(Stage::Typing));
    assert!(submits(Stage::Whole));
}

/// An app may not call itself by words Jarvis uses in a question.
#[test]
fn an_app_name_that_reads_like_the_question_is_seen() {
    for name in [
        "Mail, Notes",
        "Mail and Notes",
        "Mail; Notes",
        "Jarvis cannot tell its parts apart",
        "All web content",
    ] {
        assert!(name_reads_as_list(name), "{name}");
    }
    assert!(!name_reads_as_list("Notes"));
}
