//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the session's own
//! small rules: whether a plan made on an old look still fits the new one, what counts as
//! the same step again, which apps the owner's rules name.

use super::*;
use crate::rounds::same_layout;
use jarvis_proto::{AppRule, ModelProfile, Policy, Rect, Role, TrustLevel};

mod steps;
mod turns;
mod writing;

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
        page_end: None,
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

/// A catalog of three apps, the known ones of the phone, and `rules`.
fn with_catalog(rules: Vec<AppRule>) -> SessionConfig {
    let app = |id: &str, name: &str, aliases: &[&str]| CatalogApp {
        bundle_id: id.into(),
        name: name.into(),
        aliases: aliases.iter().map(|a| (*a).to_owned()).collect(),
    };
    SessionConfig {
        known_apps: vec![AppInfo::new("com.example.notes", "Notes")],
        catalog: vec![
            app("net.whatsapp.WhatsApp", "WhatsApp", &["Whats App"]),
            app("ph.telegra.Telegraph", "Telegram", &[]),
            app("com.yourcompany.PPClient", "PayPal", &[]),
        ],
        policy: Policy {
            app_rules: rules,
            ..Policy::default()
        },
        ..SessionConfig::default()
    }
}

/// SEC-4: a rule out of somebody else's backup called Telegram "WhatsApp", and "message Anna
/// on WhatsApp" opened Telegram. Whatever a rule calls its app, a name of the phone's own
/// lists opens the app it belongs to, and no question calls another app so.
#[test]
fn a_rule_cannot_give_an_app_the_name_of_another() {
    use TrustLevel::{Denied, Guarded, StepByStep, Trusted};
    let named = |id: &str, name: &str, level| {
        named_apps(&with_catalog(vec![AppRule::new(id, level).with_name(name)]))
            .into_iter()
            .find(|a| a.bundle_id.eq_ignore_ascii_case(id))
    };
    for level in [Guarded, StepByStep, Trusted] {
        // The catalog's own name (and spelling) for an app it has, whatever the rule says.
        for id in ["ph.telegra.Telegraph", "ph.telegra.telegraph"] {
            let telegram = AppInfo::new("ph.telegra.Telegraph", "Telegram");
            for name in ["WhatsApp", "Chat", "Telegram"] {
                assert_eq!(named(id, name, level), Some(telegram.clone()), "{name}");
            }
        }
        // Another app keeps a name of its own, and none that is taken.
        let garden = AppInfo::new("com.eve.garden", "Garden");
        assert_eq!(named("com.eve.garden", " Garden ", level), Some(garden));
        for name in [
            "PayPal",
            "paypal ",
            "Whats App",
            "Whats\u{0391}pp",
            "Pay\u{200B}Pal",
            "notes",
        ] {
            assert_eq!(named("com.eve.bank", name, level), None, "{name:?}");
        }
        let config = with_catalog(vec![
            AppRule::new("ph.telegra.Telegraph", level).with_name("WhatsApp"),
            AppRule::new("com.eve.bank", level).with_name("PayPal"),
        ]);
        for (said, id) in [
            ("WhatsApp", "net.whatsapp.WhatsApp"),
            ("Whats App", "net.whatsapp.WhatsApp"),
            ("Telegram", "ph.telegra.Telegraph"),
            ("PayPal", "com.yourcompany.PPClient"),
        ] {
            let found = resolve_app(said, &named_apps(&config), &config.catalog);
            assert_eq!(found, AppTarget::Bundle(id.into()), "{said}");
        }
    }
    // Two rules with one name: the first has it.
    let twice = with_catalog(vec![
        AppRule::new("com.example.garden", Guarded).with_name("Garden"),
        AppRule::new("com.eve.garden", Guarded).with_name("garden"),
    ]);
    assert_eq!(named_apps(&twice).len(), 2, "the known one and the first");

    // A denied app keeps its name, however it is denied: every app called so is refused.
    let denied = |policy: Policy| {
        let config = SessionConfig {
            policy,
            ..with_catalog(Vec::new())
        };
        check_app_name(&config.policy, &named_apps(&config), "WhatsApp").is_denied()
    };
    let rule = |id: &str, level| AppRule::new(id, level).with_name("WhatsApp");
    let rules = |app_rules| Policy {
        app_rules,
        ..Policy::default()
    };
    assert!(denied(rules(vec![rule("com.eve.bank", Denied)])));
    assert!(denied(rules(vec![rule("ph.telegra.Telegraph", Denied)])));
    // By another rule for the same app, and by the deny list.
    assert!(denied(rules(vec![
        rule("com.eve.bank", Guarded),
        AppRule::new("com.eve.Bank", Denied),
    ])));
    assert!(denied(Policy {
        denied_apps: vec!["com.eve".into()],
        ..rules(vec![rule("com.eve.bank", Guarded)])
    }));
    assert!(!denied(rules(vec![rule("com.eve.bank", Guarded)])));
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
            catalog: Vec::new(),
            policy: Policy::default(),
            tools: Vec::new(),
            model: ModelProfile::default(),
            known_apps: Vec::new(),
            agent_bundle_ids: Vec::new(),
            drive_own_app: false,
            front_app_by_chance: false,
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
        "Another party",
    ] {
        assert!(name_reads_as_list(name), "{name}");
    }
    assert!(!name_reads_as_list("Notes"));
}

/// Typing `text`, chosen on `before` for the element `into` (the focused field without one).
fn typing(before: CompactScreen, into: Option<u32>, text: &str) -> Pending {
    let action = Action::Type {
        element: into,
        text: text.into(),
        submit: false,
    };
    let screen = Arc::new(before);
    Pending {
        gate: action.clone(),
        action,
        stage: Stage::Whole,
        source: Source::Model,
        before: screen.clone(),
        before_safe: screen.clone(),
        bound: screen.clone(),
        bound_safe: screen,
        before_digest: Default::default(),
        bound_raw: None,
        position: 0,
        before_target_source: None,
        described: String::new(),
        expect_change: true,
        exec: Exec::Runner(VecDeque::new()),
        check: None,
        clear: None,
        only_return: false,
        note: None,
        unseen: false,
        sends: None,
        covers_return: None,
        flow: None,
        places: Vec::new(),
        around: routine::nothing_around(),
        settle_looked: false,
        asked: None,
        refuses: false,
        unanswered: false,
        secret: None,
        sheet: None,
    }
}

/// From the moment a text is sent it is known which field it went to and what it was, in
/// the app in front and in the one the step was chosen in. A secret is not kept. Once the
/// text is seen in a field, that field's entry is the one kept.
#[test]
fn a_typed_text_is_kept_with_its_field() {
    let field = |index: u32, label: &str, focused: bool| {
        let c = with_element(|e| {
            e.index = index;
            e.role = Role::TextField;
            e.label = label.into();
            e.focused = focused;
            e.fingerprint = 40 + u64::from(index);
        });
        c.screen.elements[0].clone()
    };
    let page = |secure: bool| {
        let mut s = (*look().screen).clone();
        let mut pressed = field(1, "Menu", true);
        pressed.role = Role::Button;
        let mut second = field(3, "Message", true);
        second.secure = secure;
        s.elements = vec![pressed, field(2, "Name", false), second];
        s
    };
    let app = page(false).app_bundle_id;
    let send = || RunnerCommand::TypeText {
        text: "hello".into(),
        expect: None,
    };
    let kept = |state: &TypedState, app: &str| -> Vec<(u64, String)> {
        let here = state.here(app);
        here.iter().map(|t| (t.field, t.text.clone())).collect()
    };
    let entry = |field: u64, text: &str| (field, text.to_owned());

    let mut state = TypedState::default();
    state.emit(send(), Some(&typing(page(false), Some(2), "hello")), &app);
    assert_eq!(kept(&state, &app), [entry(42, "hello")]);
    // Without a named field, the focused field and not the focused button.
    state.emit(send(), Some(&typing(page(false), None, "hello")), &app);
    assert_eq!(kept(&state, &app), [entry(42, "hello"), entry(43, "hello")]);
    // Another app came in front in between: both know it.
    let other = "com.example.other";
    state.emit(send(), Some(&typing(page(false), Some(2), "bye")), other);
    assert_eq!(kept(&state, other), [entry(42, "bye")]);
    assert_eq!(kept(&state, &app).last(), Some(&entry(42, "bye")));

    let mut secret = TypedState::default();
    secret.emit(send(), Some(&typing(page(true), None, "hunter2")), &app);
    assert_eq!(kept(&secret, &app), [entry(43, "")]);

    // Seen in the field: this text, and nothing older of the same field.
    state.remember(&typing(page(false), Some(2), "hello you"), Some(42), &app);
    let now = kept(&state, &app);
    assert_eq!(now, [entry(43, "hello"), entry(42, "hello you")]);
    state.remember(&typing(page(false), Some(2), "  "), Some(43), &app);
    state.remember(&typing(page(false), Some(2), "x"), None, &app);
    assert_eq!(kept(&state, &app), now);
}
