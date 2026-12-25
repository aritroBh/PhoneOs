//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the small parts
//! only this crate can call: what Jarvis remembers it typed, what a runner command expects,
//! what a step changed, days and tool arguments, and what a tap on the Home Screen opens.

use crate::act::TypedState;
use crate::changes::describe_change;
use crate::commands::{
    launcher_launch, launches, plan, resolve_app, AppTarget, HomeLaunch, PlanError,
};
use crate::dates;
use crate::history::describe;
use crate::owner::OwnerWords;
use crate::parser::{open_text, OpenText};
use crate::profile::substitute;
use crate::prompt;
use crate::rounds::{step_key, Rounds, Step};
use crate::schema::{action_gbnf_for, Numbers, Offer};
use crate::tools::{check_call, relevant, tells_today, ToolError};
use jarvis_memory::Profile;
use jarvis_proto::{
    Action, AppInfo, CompactScreen, Direction, Element, Key, ParamKind, RawNode, Rect,
    RiskCategory, Role, RunnerCommand, Size, Tier, ToolParam, ToolSpec,
};
use jarvis_safety::ScreenTree;
use serde_json::{json, Value};
use std::sync::Arc;

const HOME: &str = "com.apple.springboard";
const SPOTLIGHT: &str = "com.apple.Spotlight";
const SHOP: &str = "com.example.shop";

/// An element at a height, as wide as the screen but for its margins.
fn el(index: u32, role: Role, label: &str, y: f64) -> Element {
    Element {
        index,
        role,
        label: label.into(),
        value: None,
        placeholder: None,
        frame: Rect::new(16.0, y, 361.0, 40.0),
        enabled: true,
        focused: false,
        selected: false,
        secure: false,
        fingerprint: u64::from(index),
    }
}

fn screen(app: &str, elements: Vec<Element>) -> CompactScreen {
    CompactScreen {
        app_bundle_id: app.into(),
        app_name: Some("Shop".into()),
        size: Size::new(393.0, 852.0),
        keyboard_visible: false,
        elements,
        cues: Default::default(),
    }
}

// --- What leaves for the runner --------------------------------------------------------

/// A gesture and typing are meant for the app they were planned on, and the runner refuses
/// them in front of another. Home and an app's start work from anywhere; without a known app
/// nothing is expected.
#[test]
fn a_gesture_expects_its_app_and_home_does_not() {
    let sent = |cmd: RunnerCommand, front: &str| {
        let out = TypedState::default().emit(cmd, None, front);
        let sent = serde_json::to_value(out.into_effect()).unwrap_or_default();
        assert_eq!(sent["type"], "act");
        let app = sent["command"]["expect"]["bundle_id"].as_str();
        app.map(str::to_owned)
    };
    let key = |key| RunnerCommand::PressKey { key, expect: None };
    let tap = RunnerCommand::Tap {
        x: 1.0,
        y: 1.0,
        expect: None,
    };
    let typed = RunnerCommand::TypeText {
        text: "hi".into(),
        expect: None,
    };
    for cmd in [tap, typed, key(Key::Return), key(Key::Delete)] {
        assert_eq!(sent(cmd.clone(), SHOP).as_deref(), Some(SHOP), "{cmd:?}");
        assert_eq!(sent(cmd.clone(), " "), None, "{cmd:?}");
    }
    assert_eq!(sent(key(Key::Home), SHOP), None);
}

/// What Jarvis typed stays known from the moment it is sent, whatever happens after, for
/// the app in front: a second field and a second text are remembered beside the first, the
/// same once. Typed into an app nobody could name, it counts for every app.
#[test]
fn what_was_typed_is_known_when_it_is_sent() {
    let type_it = RunnerCommand::TypeText {
        text: "hi".into(),
        expect: None,
    };
    let mut state = TypedState::default();
    assert!(state.here(SHOP).is_empty());
    state.emit(type_it.clone(), None, SHOP);
    state.emit(type_it.clone(), None, "COM.example.Shop ");
    assert_eq!(state.here(SHOP).len(), 1);
    assert!(state.here("com.example.mail").is_empty());
    state.emit(type_it, None, "");
    assert_eq!(state.here("com.example.mail").len(), 1);
    assert_eq!(state.here(SHOP).len(), 2);
    assert_eq!(state.here("").len(), 1);
}

/// A field that holds more than on the last look was filled by what Jarvis did, once it has
/// done something: also when a second field holds the same text.
#[test]
fn a_field_that_filled_itself_counts_as_typed() {
    let filled = |before: &[u64], after: &[u64], acted: bool| {
        let mut state = TypedState::default();
        state.observed(SHOP, before.to_vec());
        if acted {
            let ms = RunnerCommand::Tap {
                x: 1.0,
                y: 1.0,
                expect: None,
            };
            state.emit(ms, None, SHOP);
        }
        state.observed(SHOP, after.to_vec());
        !state.here(SHOP).is_empty()
    };
    for (before, after, is) in [
        (&[][..], &[7][..], true),
        (&[7], &[7], false),
        (&[9, 7], &[7], false),
        (&[7], &[7, 7], true),
        (&[5, 7, 9], &[9, 5], false),
        (&[5, 9], &[9, 7, 5], true),
        (&[5, 6, 7], &[8], true),
    ] {
        assert_eq!(filled(before, after, true), is, "{before:?} {after:?}");
        assert!(!filled(before, after, false), "{before:?} {after:?}");
    }
}

// --- What a step changed ---------------------------------------------------------------

/// The clock in the status bar is no change, a line below it is; a field that was emptied
/// says so; a page is named by its title unless that is the app's own name.
#[test]
fn a_change_is_told_without_the_clock() {
    let look = Action::Tap { element: 1 };
    let with = |clock: &str, line: &str| {
        let mut time = el(1, Role::StaticText, clock, 10.0);
        time.fingerprint = clock.len() as u64 + 90;
        let mut text = el(2, Role::StaticText, line, 400.0);
        text.fingerprint = line.len() as u64;
        screen(SHOP, vec![time, text])
    };
    let changed = |a: &CompactScreen, b: &CompactScreen| describe_change(&look, a, b);
    assert_eq!(
        changed(&with("9:41", "Two"), &with("10:41", "Two")),
        "screen unchanged"
    );
    let relabelled = "changed: StaticText \"Two\" -> \"Three\"";
    assert_eq!(
        changed(&with("9:41", "Two"), &with("9:41", "Three")),
        relabelled
    );

    let value = |v: Option<&str>| {
        let mut cell = el(1, Role::Cell, "Note", 400.0);
        cell.value = v.map(Into::into);
        screen(SHOP, vec![cell])
    };
    let emptied = "changed: Cell \"Note\" \"milk\" -> empty";
    assert_eq!(changed(&value(Some("milk")), &value(Some(""))), emptied);
    assert_eq!(changed(&value(Some("milk")), &value(None)), emptied);

    let titled = |app: &str, title: &str, y: f64| {
        let mut s = screen(app, vec![el(1, Role::StaticText, title, y)]);
        s.app_name = Some("Shop".into());
        s
    };
    let from = screen("com.example.mail", vec![]);
    for (title, y, told) in [
        ("Cart", 80.0, "now in Shop > Cart"),
        ("shop", 80.0, "now in Shop"),
        // Too far down for a title, and in the status bar.
        ("Cart", 300.0, "now in Shop"),
        ("Cart", 5.0, "now in Shop"),
    ] {
        assert_eq!(changed(&from, &titled(SHOP, title, y)), told, "{title} {y}");
    }
    // A bar without a name does not hide the title under it.
    let mut bar = titled(SHOP, "Cart", 100.0);
    bar.elements
        .insert(0, el(2, Role::NavigationBar, " ", 60.0));
    assert_eq!(changed(&from, &bar), "now in Shop > Cart");
}

/// An element without a name is called by its kind, in the history and beside a value.
#[test]
fn a_control_without_a_name_is_called_by_its_kind() {
    let s = screen(
        SHOP,
        vec![
            el(1, Role::Button, " ", 100.0),
            el(2, Role::Button, "Buy", 200.0),
        ],
    );
    let tap = |element| describe(&Action::Tap { element }, &s);
    assert_eq!(tap(1), format!("tap [1] {}", Role::Button.as_str()));
    assert_eq!(tap(2), "tap [2] \"Buy\"");
}

/// Typing without a named field is the same step as typing into the focused one.
#[test]
fn a_step_into_the_focused_field_is_known_again() {
    let mut focused = el(3, Role::TextField, "Street", 200.0);
    focused.focused = true;
    let mut chosen = el(1, Role::Button, "Home", 100.0);
    chosen.focused = true;
    let s = screen(
        SHOP,
        vec![chosen, el(2, Role::TextField, "Name", 150.0), focused],
    );
    let typing = |element| {
        let action = Action::Type {
            element,
            text: "x".into(),
            submit: false,
        };
        step_key(&action, &s)
    };
    assert!(typing(None).is_some());
    assert_eq!(typing(None), typing(Some(3)));
    assert_ne!(typing(None), typing(Some(2)));
}

// --- Days, lengths and tool arguments --------------------------------------------------

/// A length needs two digits in minutes and seconds, a number no sign; a time zone is named
/// as the reason only when there is one.
#[test]
fn a_time_is_read_only_in_its_one_shape() {
    for text in ["0:1:30", "00:10:5", "000:10:00", "+5:10:00", "05:+1:00"] {
        assert!(dates::duration(text).is_err(), "{text}");
    }
    for text in ["2026-+1-05", "20261-2-05", "2026-1-2-3", "2026-1-005"] {
        assert!(dates::date(text).is_err(), "{text}");
    }
    let zone = |text: &str| dates::date_time(text).unwrap_err().contains("time zone");
    assert!(zone("2026-12-25T19:00Z") && zone("2026-12-25T19:00:00+01:00"));
    assert!(!zone("2026-12-25T19:00:30") && !zone("2026-12-25T19:00 pm"));
}

fn tool(kind: ParamKind) -> ToolSpec {
    ToolSpec {
        name: "t".into(),
        description: String::new(),
        params: vec![ToolParam {
            name: "p".into(),
            description: String::new(),
            kind,
            required: true,
        }],
        tier: Tier::Native,
        risk: RiskCategory::None,
        app: None,
        self_contained: true,
        public_fact: false,
        always_ask: false,
        keywords: Vec::new(),
    }
}

/// An argument is taken as the kind the tool declares, and refused when it is another.
#[test]
fn an_argument_is_what_the_tool_declares() {
    let choice = || ParamKind::Choice(vec!["bell".into(), "sea".into()]);
    for (kind, given, taken) in [
        (ParamKind::Integer, json!(5), Some(json!(5))),
        (ParamKind::Integer, json!(u64::MAX), Some(json!(u64::MAX))),
        (ParamKind::Integer, json!(-5), Some(json!(-5))),
        (ParamKind::Integer, json!(5.0), Some(json!(5))),
        (ParamKind::Integer, json!(5.5), None),
        (ParamKind::Integer, json!(1e300), None),
        (ParamKind::Integer, json!("5.5"), None),
        (ParamKind::Integer, json!(true), None),
        (ParamKind::Number, json!(2.5), Some(json!(2.5))),
        (ParamKind::Number, json!(" 2.5 "), Some(json!(2.5))),
        (ParamKind::Number, json!("much"), None),
        (ParamKind::Number, json!("NaN"), None),
        (ParamKind::Boolean, json!(true), Some(json!(true))),
        (ParamKind::Boolean, json!("Yes"), Some(json!(true))),
        (ParamKind::Boolean, json!("no"), Some(json!(false))),
        (ParamKind::Boolean, json!("maybe"), None),
        (ParamKind::Boolean, json!(1), None),
        (
            ParamKind::Duration,
            json!("0:10:00"),
            Some(json!("00:10:00")),
        ),
        (ParamKind::Duration, json!("ten minutes"), None),
        (ParamKind::Duration, json!(600), None),
        (choice(), json!(" Bell "), Some(json!("bell"))),
        (choice(), json!("wind"), None),
        (choice(), json!(1), None),
    ] {
        let tools = [tool(kind.clone())];
        let got = check_call(&tools, "t", &json!({ "p": given }));
        let got = got.map(|(_, args)| args["p"].clone());
        assert_eq!(got.clone().ok(), taken, "{kind:?} {given}: {got:?}");
    }
    let tools = [tool(choice())];
    let refused = check_call(&tools, "t", &json!({ "p": 1 })).unwrap_err();
    assert!(matches!(refused, ToolError::NotAChoice(..)), "{refused:?}");
    // No arguments at all are an empty object.
    let mut none = tool(ParamKind::String);
    none.params.clear();
    let tools = [none];
    let (_, args) = check_call(&tools, "t", &Value::Null).unwrap();
    assert_eq!(args, json!({}));
    assert!(check_call(&tools, "t", &json!([])).is_err());
}

/// Only the clock tells what day it is, not every tool about today.
#[test]
fn only_the_clock_tells_the_day() {
    let mut clock = tool(ParamKind::String);
    clock.params.clear();
    clock.public_fact = true;
    clock.keywords = vec!["Today".into()];
    assert!(tells_today(&clock));
    let mut calendar = tool(ParamKind::String);
    calendar.keywords = vec!["today".into()];
    assert!(!tells_today(&calendar));
    clock.keywords = vec!["time".into()];
    assert!(!tells_today(&clock));
}

/// The tools offered first are those that share words with the task that say something:
/// "the", "for" and "with" do not.
#[test]
fn small_words_do_not_rank_a_tool() {
    let named = |name: &str, description: &str| {
        let mut t = tool(ParamKind::String);
        t.name = name.into();
        t.description = description.into();
        t
    };
    let tools = [
        named("a_radio", "Plays the radio for you with the lights on"),
        named("b_timer", "Starts a timer"),
    ];
    let first = |task: &str| relevant(&tools, "", task, "", 1)[0].name.clone();
    assert_eq!(
        first("Start a timer for the eggs with the alarm on"),
        "b_timer"
    );
    assert_eq!(first("Turn the radio on for me"), "a_radio");
}

/// A screen without elements offers no element: the grammar has no empty rule for one.
#[test]
fn an_empty_screen_offers_no_element() {
    let rules = |elements: u32| {
        action_gbnf_for(&Offer {
            elements: Numbers::up_to(elements),
            ..Offer::any()
        })
    };
    assert!(!rules(0).contains("element ::="));
    assert!(rules(1).contains("element ::="));
}

/// Braces of an app's own text are no placeholder of the profile.
#[test]
fn only_the_profiles_placeholders_are_filled_in() {
    let mut profile = Profile::default();
    profile.set("email", "a@b.example", false);
    for (text, typed) in [
        ("Mail {{profile.email}}", "Mail a@b.example"),
        ("Set {{settings.wifi}} on", "Set {{settings.wifi}} on"),
        ("{{ {{profile.email}}", "{{ a@b.example"),
        ("{{profile.}}", "{{profile.}}"),
    ] {
        assert_eq!(substitute(text, &profile).as_deref(), Ok(typed), "{text}");
    }
    assert!(substitute("{{profile.phone}}", &profile).is_err());
}

/// A reply that was cut off in the text to type, with quotes around the keys or without.
#[test]
fn a_text_that_was_cut_off_is_known_by_its_key() {
    for reply in [
        r#"{"action":"type","text":"hello wor"#,
        r#"{ action: "type", text: "hello wor"#,
        r#"{ "action": "type", , text : "hello wor"#,
    ] {
        assert_eq!(open_text(reply), OpenText::Typed, "{reply}");
    }
    for reply in [
        r#"{"thought":"I will typ"#,
        r#"{ ?: "type", text: "hello wor"#,
        "hello wor",
    ] {
        assert_eq!(open_text(reply), OpenText::Other, "{reply}");
    }
    let said = open_text(r#"{ action: "done", summary: "I hav"#);
    assert_eq!(said, OpenText::Said("summary"));
}

// --- Apps and the Home Screen ----------------------------------------------------------

/// A name with dots is a bundle id only when each part is a word of one.
#[test]
fn a_bundle_id_is_known_by_its_shape() {
    let bundle = |id: &str| resolve_app(id, &[], &[]) == AppTarget::Bundle(id.into());
    for id in ["com.example.app", "com.my-shop.app_2", "a.b"] {
        assert!(bundle(id), "{id}");
    }
    for name in [
        "Mail",
        "com..example",
        ".com",
        "Dr. Smith",
        "com.exa mple",
        "com.caf\u{e9}",
    ] {
        assert_eq!(resolve_app(name, &[], &[]), AppTarget::Unknown, "{name}");
    }
}

/// The Home Screen with two icons and a widget, and the same names in Spotlight.
fn icons(app: &str) -> CompactScreen {
    let mut maps = el(1, Role::Button, "Maps", 100.0);
    let mut below = el(2, Role::Button, "Mail", 600.0);
    let mut inside = el(3, Role::Button, "Rain", 620.0);
    maps.frame = Rect::new(20.0, 100.0, 60.0, 60.0);
    below.frame = Rect::new(20.0, 600.0, 200.0, 100.0);
    // A smaller one drawn over it.
    inside.frame = Rect::new(120.0, 620.0, 60.0, 60.0);
    screen(app, vec![maps, below, inside])
}

fn known() -> Vec<AppInfo> {
    vec![
        AppInfo::new("com.apple.Maps", "Maps"),
        AppInfo::new("com.apple.mobilemail", "Mail"),
    ]
}

fn at(x: f64, y: f64) -> Action {
    Action::TapPoint {
        x: x / 393.0,
        y: y / 852.0,
    }
}

/// A point on the Home Screen or in Spotlight opens what lies under it: the smallest thing.
/// Beside everything, or on the keyboard, nobody knows what it opens. Return in the search
/// opens what it finds.
#[test]
fn a_point_opens_what_lies_under_it() {
    for app in [HOME, SPOTLIGHT] {
        let opened = |action: &Action, keyboard: bool| {
            let mut s = icons(app);
            s.keyboard_visible = keyboard;
            launcher_launch(action, &s, None, &known()).unwrap()
        };
        let label = |l: HomeLaunch| match l {
            HomeLaunch::App { label, .. } | HomeLaunch::Unknown { label, .. } => label,
            HomeLaunch::Unresolved { keyboard, .. } => format!("? keyboard: {keyboard}"),
            HomeLaunch::Search { text } => format!("search {text}"),
        };
        let shown = |action: &Action, keyboard: bool| label(opened(action, keyboard));
        assert_eq!(shown(&at(50.0, 130.0), false), "Maps", "{app}");
        assert_eq!(shown(&at(50.0, 650.0), false), "Mail", "{app}");
        assert_eq!(shown(&at(150.0, 650.0), false), "Rain", "{app}");
        assert_eq!(
            shown(&at(300.0, 130.0), false),
            "? keyboard: false",
            "{app}"
        );
        // With the keyboard up, the lower half of the screen is the keyboard's.
        assert_eq!(shown(&at(50.0, 130.0), true), "Maps", "{app}");
        assert_eq!(shown(&at(50.0, 650.0), true), "? keyboard: true", "{app}");
        assert_eq!(shown(&at(300.0, 130.0), true), "? keyboard: false", "{app}");
        let search = Action::Type {
            element: None,
            text: "rain".into(),
            submit: true,
        };
        assert_eq!(shown(&search, true), "search rain", "{app}");
    }
    // Only on these two screens.
    let elsewhere = icons(SHOP);
    assert_eq!(
        launcher_launch(&at(50.0, 130.0), &elsewhere, None, &known()),
        None
    );
    assert!(launches(&at(50.0, 130.0)));
    let hold = Action::LongPress {
        element: 1,
        duration_ms: 800,
    };
    assert!(!launches(&hold));
}

/// A widget is known by the value the Home Screen gives it, or by its name.
#[test]
fn a_widget_is_no_icon() {
    let kind = |label: &str, value: Option<&str>| {
        let mut e = el(1, Role::Button, label, 100.0);
        e.value = value.map(Into::into);
        let s = screen(HOME, vec![e]);
        match launcher_launch(&Action::Tap { element: 1 }, &s, None, &known()) {
            Some(HomeLaunch::App { widget, .. }) => format!("app, widget: {widget}"),
            Some(HomeLaunch::Unknown { widget, .. }) => format!("unknown, widget: {widget}"),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(kind("Maps", Some("Widget")), "app, widget: true");
    assert_eq!(kind("Maps", Some("Widget, Stack")), "app, widget: true");
    assert_eq!(kind("Batteries widget", None), "unknown, widget: true");
    assert_eq!(kind("Maps", Some("3 new")), "app, widget: false");
    assert_eq!(kind("Rain", None), "unknown, widget: false");
}

// --- Drags and the keyboard ------------------------------------------------------------

/// No drag starts or ends on the keyboard: where it is drawn when the tree shows it, else on
/// the lower half of the screen while one is up.
#[test]
fn no_drag_touches_the_keyboard() {
    let mut s = screen(SHOP, vec![el(1, Role::Cell, "Row", 200.0)]);
    s.elements[0].frame = Rect::new(16.0, 200.0, 361.0, 400.0);
    let keyboard = |y: f64, height: f64| RawNode {
        node: 1,
        role: Role::Keyboard,
        frame: Rect::new(0.0, y, 393.0, height),
        text: false,
        label: None,
        keyboard: true,
        banner: false,
        grid_cell: false,
        symbol: None,
        in_cell: false,
        yields_to: None,
        page_end: None,
        whole: None,
    };
    let drag = |s: &CompactScreen, direction, drawn: Option<RawNode>| {
        let nodes: Vec<RawNode> = drawn.into_iter().collect();
        let tree = ScreenTree {
            sources: &[],
            parents: &[u32::MAX, 0],
            ends: &[2, 2],
            bars: &[],
            nodes: &nodes,
            inputs: &[],
        };
        let action = Action::Swipe {
            direction,
            element: Some(1),
        };
        match plan(&action, s, Some(&tree)) {
            Ok(q) => match q.front() {
                Some(RunnerCommand::Swipe { from, to, .. }) => Some((from.y, to.y)),
                other => panic!("{other:?}"),
            },
            Err(PlanError::Gesture(_)) => None,
            Err(other) => panic!("{other:?}"),
        }
    };
    let (from, to) = drag(&s, Direction::Down, None).unwrap();
    assert!(
        from < 426.0 && to > 450.0,
        "crosses the middle: {from} to {to}"
    );
    s.keyboard_visible = true;
    assert_eq!(drag(&s, Direction::Down, None), None, "ends on it");
    assert_eq!(drag(&s, Direction::Up, None), None, "starts on it");
    let sideways = drag(&s, Direction::Left, None).unwrap();
    assert!(sideways.0 < 426.0);
    // Drawn below the drag's end, and across it.
    assert!(drag(&s, Direction::Down, Some(keyboard(to + 10.0, 300.0))).is_some());
    assert_eq!(
        drag(&s, Direction::Down, Some(keyboard(to - 10.0, 300.0))),
        None
    );
    // One without a place is not drawn.
    assert_eq!(
        drag(&s, Direction::Down, Some(keyboard(to + 10.0, 0.0))),
        None
    );
}

/// The caret goes behind the text also in a very narrow field.
#[test]
fn a_narrow_field_is_tapped_inside_its_edge() {
    let tapped = |width: f64| {
        let mut e = el(1, Role::TextField, "Qty", 200.0);
        e.frame = Rect::new(100.0, 200.0, width, 40.0);
        e.value = Some("12".into());
        let s = screen(SHOP, vec![e]);
        match plan(&Action::Clear { element: 1 }, &s, None)
            .unwrap()
            .front()
        {
            Some(RunnerCommand::Tap { x, .. }) => *x,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(tapped(200.0), 292.0);
    assert_eq!(tapped(20.0), 115.0);
}

// --- The owner's words, steps that come again ---------------------------------------------

/// A copy is the owner's only as whole words; the next part of a long text is what follows
/// there, without a space the owner did not write, and only the first letter may differ.
#[test]
fn a_copy_is_whole_words_and_the_next_part_follows() {
    let words = |text: &str| OwnerWords::new([text]);
    let note = words("[17] applesauce");
    assert_eq!(note.as_written("(17) applesauce", None), "[17] applesauce");
    assert_eq!(note.as_written("(17) apples", None), "(17) apples");

    let phone = words("Say that my number is 0170-1234567 now");
    let held = Some("Say that my number is 0170-");
    assert_eq!(phone.as_written("1234567", held), "1234567");
    let call = words("Write: The main valve is worn out. He can order a new one.");
    let held = Some("The main valve is worn out.");
    let next = |copy: &str| call.as_written(copy, held);
    assert_eq!(next("he can order a new one."), " He can order a new one.");
    assert_eq!(next("he can order a new ONE."), "he can order a new ONE.");
    assert_eq!(next("we can order a new one."), "we can order a new one.");
}

/// A control as it stands on two looks, with this number of its own.
fn button(index: u32, label: &str, fingerprint: u64) -> Element {
    Element {
        fingerprint,
        ..el(index, Role::Button, label, 60.0 * f64::from(index))
    }
}

/// Two controls nothing tells apart are two steps by their place; the same one again is the
/// same step.
#[test]
fn equal_controls_are_told_apart_by_their_place() {
    let list = [
        button(1, "Add", 7),
        button(2, "Add", 7),
        button(3, "Add", 7),
    ];
    let page = screen(SHOP, list.to_vec());
    let step = |element: u32| Step::of(&Action::Tap { element }, &page, &[]);
    for first in 1..=3 {
        let mut rounds = Rounds::default();
        let Some(taken) = step(first) else {
            panic!("a tap is a step");
        };
        assert!(!rounds.knows(&taken));
        rounds.took(taken, "tap".into(), Arc::new(page.clone()), &page);
        for next in 1..=3 {
            let known = step(next).is_some_and(|s| rounds.knows(&s));
            assert_eq!(known, next == first, "{first} then {next}");
        }
    }
}

/// Which controls are there to be pressed again: a keypad's keys and steppers, not every
/// button with a number on it.
#[test]
fn a_keypads_keys_are_pressed_again_on_purpose() {
    let again = |label: &str| {
        let page = screen(SHOP, vec![button(1, label, 7)]);
        Step::of(&Action::Tap { element: 1 }, &page, &[]).is_some_and(|s| s.again)
    };
    for label in ["5", "#", "*", "+", "Next month", "Volume up"] {
        assert!(again(label), "{label}");
    }
    for label in ["25", "A", "Buy", "2024", "Text"] {
        assert!(!again(label), "{label}");
    }
}

/// "Next song", said four times, is four songs: a call that hands over nothing but choices
/// is no step that repeats. One with a text of its own is.
#[test]
fn a_call_that_only_chooses_may_come_again() {
    let param = |name: &str, kind: ParamKind| ToolParam {
        name: name.into(),
        description: String::new(),
        kind,
        required: false,
    };
    let does = ParamKind::Choice(vec!["next".into(), "pause".into()]);
    let mut music = tool(ParamKind::String);
    music.name = "music".into();
    music.params = vec![param("do", does), param("title", ParamKind::String)];
    let mut clock = tool(ParamKind::String);
    clock.name = "clock".into();
    clock.params.clear();
    let tools = [clock, music];
    let page = screen(SHOP, vec![]);
    let counts = |name: &str, args: Value| {
        let call = Action::CallTool {
            name: name.into(),
            args,
        };
        Step::of(&call, &page, &tools).is_some()
    };
    assert!(!counts("music", json!({"do": "next"})));
    assert!(counts("music", json!({"do": "next", "title": "Help"})));
    assert!(counts("music", json!({"title": "Help"})));
    assert!(counts("music", json!({"what": "next"})));
    assert!(counts("music", json!({})) && counts("clock", json!({})));
    assert!(counts("lamp", json!({"do": "next"})), "a tool nobody knows");
}

/// How far something has come is news ("3 of 10", "4 of 10"); a number by itself is not.
#[test]
fn how_far_something_has_come_is_news() {
    let news = |before: &str, after: &str| {
        let look = |text: &str| {
            let button = button(1, "Again", 7);
            screen(SHOP, vec![button, el(2, Role::StaticText, text, 200.0)])
        };
        let tap = Action::Tap { element: 1 };
        let mut rounds = Rounds::default();
        let mut went_on = false;
        for (hash, (from, to)) in [(before, before), (before, after)].into_iter().enumerate() {
            let (from, to) = (look(from), look(to));
            let hash = u64::try_from(hash).unwrap_or(0);
            rounds.saw(&from, 1);
            let Some(step) = Step::of(&tap, &from, &[]) else {
                panic!("a tap is a step");
            };
            rounds.saw(&to, 1 + hash);
            went_on = rounds.took(step, "tap".into(), Arc::new(from), &to);
        }
        went_on
    };
    assert!(news("3 of 10", "4 of 10") && news("Page 3 of 10", "Page 4 of 10"));
    assert!(news("3/10", "4/10") && news("3 of 10", "3 of 12"));
    assert!(!news("3 minutes", "4 minutes") && !news("10 of 3", "11 of 3"));
    assert!(news("Wait", "Done"));
}

/// The tap before a clear lands in the text view, behind its text, also when something lies
/// over its lower edge.
#[test]
fn a_clear_taps_inside_the_field_when_its_end_is_covered() {
    let field = |height: f64| Element {
        value: Some("two lines\nof text".into()),
        frame: Rect::new(16.0, 100.0, 361.0, height),
        focused: true,
        ..el(1, Role::TextView, "Notes", 100.0)
    };
    let tapped = |bar: Option<Rect>| {
        let mut shown = vec![field(200.0)];
        shown.extend(bar.map(|frame| Element {
            frame,
            ..button(2, "Bold", 9)
        }));
        let page = screen(SHOP, shown);
        let queue = plan(&Action::Clear { element: 1 }, &page, None).ok()?;
        queue.iter().find_map(|c| match c {
            RunnerCommand::Tap { x, y, .. } => Some((*x, *y)),
            _ => None,
        })
    };
    let inside = |(x, y): (f64, f64)| (16.0..377.0).contains(&x) && (100.0..300.0).contains(&y);
    let Some(free) = tapped(None) else {
        panic!("a tap comes first");
    };
    assert!(inside(free) && free.1 > 250.0, "{free:?}");
    let bar = Rect::new(0.0, 270.0, 393.0, 40.0);
    let Some(beside) = tapped(Some(bar)) else {
        panic!("a tap comes first");
    };
    assert!(
        inside(beside) && beside.1 < 270.0 && beside.1 > 200.0,
        "not at the middle of the text: {beside:?}"
    );
}

/// What the model is told of a step that did not work names what is left or what happened.
#[test]
fn a_failed_step_is_told_with_its_reason() {
    assert!(
        prompt::clear_failed(5).contains('5'),
        "{}",
        prompt::clear_failed(5)
    );
    assert!(prompt::clear_unanswered(7).contains('7'));
    let why = "another app is in front";
    assert!(prompt::screen_changed_failed(why).contains(why));
    // Return alone typed nothing, so nothing is said about a text.
    for told in [prompt::RESULT_RETURN_HELD, prompt::RESULT_RETURN_LOCKED] {
        let alone = prompt::of_return_alone(told);
        let ok = alone.contains("Return") && !alone.contains("the text");
        assert!(ok, "{alone}");
    }
}
