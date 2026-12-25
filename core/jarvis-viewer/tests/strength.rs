//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md): which single sign is
//! enough to hide typed text, what a controller accepts, and what each update is said to
//! have changed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_proto as p;
use jarvis_viewer::wire::{
    Activity, ElementKind, FrameKey, Gesture, ScreenSource, StepState, ViewerElement, ViewerScreen,
    ViewerStep, MAX_ELEMENTS, MAX_SCREENS, MAX_STEPS, MAX_WIRE_TEXT,
};
use jarvis_viewer::{Change, Update, ViewerPoint, ViewerRect, ViewerSize, ViewerTimeline};

// ---- typed text ---------------------------------------------------------------------------------

fn field(role: p::Role, label: &str, at: f64) -> N {
    node(role, Some(label), rect(16.0, at, 361.0, 44.0))
}

fn page(fields: Vec<N>) -> p::Event {
    let all = rect(0.0, 0.0, PHONE.width, PHONE.height);
    observed(
        node(p::Role::Application, Some("Shop"), all)
            .children(fields)
            .build(),
    )
}

/// "hello there" typed after `run`: what the view shows of it.
fn shown(mut run: Run) -> Option<String> {
    run.act_typed(type_text("hello there"), type_action(None, "hello there"));
    let t = run.timeline();
    let visible = json(&t).contains("hello there");
    match t.steps.last().map(|s| s.gesture.clone()) {
        Some(Gesture::Type(text)) => {
            assert_eq!(text.is_some(), visible);
            text
        }
        other => panic!("{other:?}"),
    }
}

/// Typed text is shown only when nothing says that its field is a secret one. Each of these
/// signs says so alone: the field's kind, its flag, its label, its hint, its identifier; the
/// field that was tapped just before; a second focused field; the prompt's line.
#[test]
fn one_sign_of_a_secret_field_hides_the_text() {
    use p::Role::{SecureTextField, TextField};
    let plain = || field(TextField, "Name", 200.0).focused(true);
    let after = |fields: Vec<N>, prompt: Option<&str>| {
        let mut run = Run::new("t");
        run.observe(page(fields));
        if let Some(line) = prompt {
            let around = |s: &str| format!("<<<{s}SCREEN_DATA>>>");
            let head = "App: Shop (com.example.shop)";
            run.prompt(&format!(
                "{}\n{head}\n{line}\n{}",
                around(""),
                around("END_")
            ));
        }
        shown(run)
    };
    let hello = Some("hello there".to_owned());
    assert_eq!(after(vec![plain()], None), hello);
    assert_eq!(
        after(vec![plain()], Some("[1] TextField \"Name\" (focused)")),
        hello
    );

    let secret = [
        ("its kind", field(SecureTextField, "Name", 200.0)),
        ("its flag", field(TextField, "Name", 200.0).secure(true)),
        ("its label", field(TextField, "Passcode", 200.0)),
        (
            "its hint",
            field(TextField, "Name", 200.0).placeholder("Password"),
        ),
        (
            "its identifier",
            field(TextField, "Name", 200.0).identifier("password"),
        ),
    ];
    for (what, f) in secret {
        let f = f.focused(true);
        assert_eq!(after(vec![f.clone()], None), None, "{what}");
        // Two fields that claim the focus: the secret one counts, whichever comes first.
        let below = |at: f64| {
            let mut g = f.clone();
            g.0.frame.y = at;
            g
        };
        assert_eq!(
            after(vec![plain(), below(300.0)], None),
            None,
            "{what}, second"
        );
        assert_eq!(
            after(vec![below(100.0), plain()], None),
            None,
            "{what}, first"
        );
        // Tapped just before, while the tree still shows the focus in the plain one.
        let mut tapped = Run::new("t");
        let mut unfocused = below(300.0);
        unfocused.0.focused = false;
        tapped.observe(page(vec![plain(), unfocused]));
        tapped.act(tap(100.0, 320.0));
        assert_eq!(shown(tapped), None, "{what}, tapped");
    }
    for line in [
        "[1] SecureTextField \"Name\" (focused)",
        "[1] TextField \"Passcode\" (focused)",
    ] {
        assert_eq!(after(vec![plain()], Some(line)), None, "{line}");
    }
}

/// The block with the element list that the model was shown, as the core writes it.
fn list(lines: &str) -> String {
    format!("<<<SCREEN_DATA>>>\nApp: Shop (com.example.shop)\n{lines}\n<<<END_SCREEN_DATA>>>")
}

/// The field that was tapped says where typed text goes only right after that tap and on the
/// same screen. Later, with no field that has the focus, nobody knows: the text is hidden.
#[test]
fn a_tapped_field_counts_only_right_after_the_tap() {
    use p::Role::{Button, Cell, TextField};
    let name = || field(TextField, "Name", 200.0);
    let after = |then: fn(&mut Run)| {
        let mut run = Run::new("t");
        run.observe(page(vec![name(), field(Button, "Help", 300.0)]));
        run.act(tap(100.0, 220.0));
        then(&mut run);
        shown(run)
    };
    assert_eq!(after(|_| {}).as_deref(), Some("hello there"));
    assert_eq!(after(|r| r.act(tap(100.0, 320.0))), None, "another tap");
    let another = |r: &mut Run| r.observe(page(vec![field(TextField, "City", 200.0)]));
    assert_eq!(after(another), None, "another screen");

    // A secret thing that is no text field, tapped while a plain field still has the focus.
    let mut run = Run::new("t");
    let code = field(Cell, "Code", 300.0).secure(true);
    run.observe(page(vec![name().focused(true), code]));
    run.act(tap(100.0, 320.0));
    assert_eq!(shown(run), None, "a secret cell");
}

/// The step names its field by a number of the list. Text for something that is no text field
/// is hidden, and so is a text that is not the one the phone was told to type.
#[test]
fn text_is_shown_only_for_a_named_text_field_and_as_it_was_typed() {
    use p::Role::{Cell, TextField};
    let typed = |action: p::Action| {
        let mut run = Run::new("t");
        let name = field(TextField, "Name", 200.0).focused(true);
        run.observe(page(vec![name, field(Cell, "Wi-Fi", 300.0)]));
        run.prompt(&list("[1] TextField \"Name\"\n[2] Cell \"Wi-Fi\""));
        run.act_typed(type_text("hello there"), action);
        match run.timeline().steps.last().map(|s| s.gesture.clone()) {
            Some(Gesture::Type(text)) => text,
            other => panic!("{other:?}"),
        }
    };
    let hello = |element: Option<u32>| typed(type_action(element, "hello there"));
    assert_eq!(hello(Some(1)).as_deref(), Some("hello there"));
    assert_eq!(hello(Some(2)), None, "a cell");
    assert_eq!(typed(type_action(Some(1), "hallo there")), None, "as long");
    assert_eq!(typed(type_action(Some(1), "hello")), None, "a part");
}

/// The screen says whether the field that has the focus is a secret one.
#[test]
fn a_screen_says_whether_its_focus_is_in_a_secret_field() {
    use p::Role::{Button, SecureTextField, TextField};
    let secret = |fields: Vec<N>| {
        let mut run = Run::new("t");
        run.observe(page(fields));
        run.timeline().screens[0].focused_input_secure
    };
    let at = |role: p::Role, y: f64, focus: bool| field(role, "Name", y).focused(focus);
    assert_eq!(secret(vec![at(TextField, 200.0, false)]), None);
    assert_eq!(secret(vec![at(Button, 200.0, true)]), None);
    assert_eq!(secret(vec![at(TextField, 200.0, true)]), Some(false));
    assert_eq!(secret(vec![at(SecureTextField, 200.0, true)]), Some(true));
    assert_eq!(
        secret(vec![at(TextField, 200.0, true).secure(true)]),
        Some(true)
    );
    for (first, second) in [(TextField, SecureTextField), (SecureTextField, TextField)] {
        let both = vec![at(first, 200.0, true), at(second, 300.0, true)];
        assert_eq!(secret(both), Some(true));
    }
}

/// "Open …" names the host an address really goes to, or nothing: an address that hides it is
/// not shown as another one, and only the kind of any other link is told.
#[test]
fn an_address_is_named_by_its_real_host_or_not_at_all() {
    use jarvis_viewer::privacy::link_of;
    let long = |n: usize| format!("{}://x", "a".repeat(n));
    for (url, named) in [
        (
            "https://bank.example@evil.example/login",
            Some("evil.example"),
        ),
        ("http://[2001:db8::1]:8080/a", Some("[2001:db8::1]")),
        // The first letter is a Cyrillic one.
        ("https://\u{430}pple.example/", None),
        ("https://ex%61mple.org/", None),
        ("https://example.org:80a/", None),
        ("https:///path", None),
        ("http:example.org", None),
        ("tel:+491234567", Some("tel:")),
        (&long(32), Some(&format!("{}:", "a".repeat(32)))),
        (&long(33), None),
        ("//example.org", None),
    ] {
        assert_eq!(link_of(url).as_deref(), named, "{url}");
    }
}

/// Where the owner's stored values go, dots are shown and the words around them stay.
#[test]
fn a_stored_value_is_shown_as_dots_among_the_words() {
    use jarvis_viewer::privacy::typed_text;
    let shown = |text: &str| typed_text(text, false).unwrap();
    let dots = "\u{2022}\u{2022}\u{2022}\u{2022}";
    assert_eq!(
        shown("Call my wife at {{profile.a}} or {{profile.b}}"),
        format!("Call my wife at {dots} or {dots}")
    );
    assert_eq!(shown("Dear {{profile.name"), format!("Dear {dots}"));
}

/// A tap outlines what it hit, a password field as one: by its kind or by its flag.
#[test]
fn a_tapped_password_field_is_drawn_as_one() {
    use p::Role::{SecureTextField, TextField};
    let secure = |f: N| {
        let mut run = Run::new("t");
        run.observe(page(vec![f]));
        run.act(tap(100.0, 220.0));
        let t = run.timeline();
        let target = t.steps[0].target.clone().expect("a target");
        assert_eq!(t.screens[0].elements[0].secure, target.secure);
        target.secure
    };
    assert!(!secure(field(TextField, "Name", 200.0)));
    assert!(secure(field(TextField, "Name", 200.0).secure(true)));
    assert!(secure(field(SecureTextField, "Name", 200.0)));
}

// ---- what a controller accepts --------------------------------------------------------------------

fn element(role: &str, label: Option<String>) -> ViewerElement {
    ViewerElement {
        frame: ViewerRect::new(0.0, 0.0, 10.0, 10.0),
        role: role.into(),
        kind: ElementKind::Control,
        label,
        secure: false,
        depth: 0,
    }
}

fn step(number: u32) -> ViewerStep {
    ViewerStep {
        number,
        core_step: None,
        screen_id: None,
        gesture: Gesture::Tap(ViewerPoint::new(1.0, 1.0)),
        target: None,
        caption: "Tap".into(),
        state: StepState::Done,
    }
}

fn screen(id: u32) -> ViewerScreen {
    ViewerScreen {
        id,
        size: ViewerSize::new(393.0, 852.0),
        app_name: None,
        bundle_id: "com.example.shop".into(),
        source: ScreenSource::Tree,
        elements: vec![],
        elements_truncated: false,
        frame_key: None,
        focused_input_secure: None,
        withheld: false,
    }
}

fn timeline() -> ViewerTimeline {
    ViewerTimeline {
        task_id: "t".into(),
        steps: vec![step(1)],
        dropped_steps: 0,
        screens: vec![screen(1)],
        current_screen_id: Some(1),
        activity: Activity::Looking,
    }
}

/// Every text of a run that arrives from a phone may have 256 characters, and no more; so
/// may its lists have their number of entries. What is longer is refused as a whole.
#[test]
fn a_controller_takes_no_more_than_the_bounds() {
    type Put = fn(&mut ViewerTimeline, String);
    let texts: [(&str, Put); 16] = [
        ("the task", |t, s| t.task_id = s),
        ("a tool", |t, s| t.activity = Activity::UsingTool(s)),
        ("a question", |t, s| {
            t.activity = Activity::WaitingForApproval(s)
        }),
        ("a new activity", |t, s| t.activity = Activity::Unknown(s)),
        ("typed text", |t, s| {
            t.steps[0].gesture = Gesture::Type(Some(s))
        }),
        ("a key", |t, s| t.steps[0].gesture = Gesture::Key(s)),
        ("an app", |t, s| t.steps[0].gesture = Gesture::Launch(s)),
        ("a link", |t, s| t.steps[0].gesture = Gesture::OpenUrl(s)),
        ("a caption", |t, s| t.steps[0].caption = s),
        ("a failure", |t, s| t.steps[0].state = StepState::Failed(s)),
        ("a new state", |t, s| {
            t.steps[0].state = StepState::Unknown(s)
        }),
        ("a target", |t, s| {
            t.steps[0].target = Some(element("Button", Some(s)))
        }),
        ("a target's role", |t, s| {
            t.steps[0].target = Some(element(&s, None))
        }),
        ("an app's name", |t, s| t.screens[0].app_name = Some(s)),
        ("an app's id", |t, s| t.screens[0].bundle_id = s),
        ("a label", |t, s| {
            t.screens[0].elements = vec![element("Button", Some(s))]
        }),
    ];
    for (what, put) in texts {
        let taken = |chars: usize| {
            let mut t = timeline();
            // Three bytes each: the bound is on characters.
            put(&mut t, "\u{20ac}".repeat(chars));
            let read = ViewerTimeline::decode(&t.encode());
            assert_eq!(read.is_ok(), t.check_bounds().is_ok(), "{what}");
            read.is_ok()
        };
        assert!(taken(MAX_WIRE_TEXT), "{what}");
        assert!(!taken(MAX_WIRE_TEXT + 1), "{what}");
    }
    let mut keyed = timeline();
    let long = "x".repeat(MAX_WIRE_TEXT + 1);
    keyed.screens[0].frame_key = Some(FrameKey {
        task_id: long.clone(),
        observation: 1,
    });
    assert!(keyed.check_bounds().is_err(), "a picture's task");
    let mut from = timeline();
    from.screens[0].source = ScreenSource::Unknown(long);
    assert!(from.check_bounds().is_err(), "a screen's source");

    let sized = |steps: usize, screens: usize, elements: usize| {
        let mut t = timeline();
        let ids = |n: usize| 1..=u32::try_from(n).unwrap();
        t.steps = ids(steps).map(step).collect();
        t.screens = ids(screens).map(screen).collect();
        t.screens[0].elements = vec![element("Button", None); elements];
        t.check_bounds().is_ok()
    };
    assert!(sized(MAX_STEPS, MAX_SCREENS, MAX_ELEMENTS));
    assert!(!sized(MAX_STEPS + 1, 1, 0));
    assert!(!sized(1, MAX_SCREENS + 1, 0));
    assert!(!sized(1, 1, MAX_ELEMENTS + 1));
}

// ---- what an update changed ------------------------------------------------------------------------

/// The shell redraws, and a paired device is sent, only what an update is said to have
/// changed: so each of them says it.
#[test]
fn each_update_says_what_it_changed() {
    let change = |steps: bool, screens: bool, activity: bool| Change {
        steps,
        screens,
        activity,
        approval: false,
    };
    let mut r = Run::new("t").reducer(config(200, false));
    let look = p::Effect::Observe { screenshot: false };
    let command = p::Effect::Act(tap(100.0, 220.0));
    let done = |effect: &p::Effect, event: p::Event| Update::EffectCompleted {
        effect: effect.clone(),
        event,
    };
    let sent = |effect: &p::Effect| Update::Effect {
        effect: effect.clone(),
        number: 1,
    };
    let home = || page(vec![field(p::Role::Button, "Buy", 200.0)]);
    let said = |r: &mut jarvis_viewer::Reducer, u: Update| r.apply(u);

    assert_eq!(said(&mut r, sent(&look)), change(false, false, true));
    assert_eq!(
        said(&mut r, done(&look, home())),
        change(false, true, false)
    );
    assert_eq!(
        said(&mut r, done(&look, home())),
        change(false, true, false)
    );
    // Something else than the answer to a command: no step is touched.
    assert_eq!(
        said(&mut r, done(&look, p::Event::Cancel)),
        Change::default()
    );
    assert_eq!(said(&mut r, sent(&command)), change(true, false, true));
    let counted = Update::Progress(progress(1, None));
    assert_eq!(said(&mut r, counted), change(true, false, false));
    let ok = p::Event::ActResult(p::RunnerResult::ok());
    assert_eq!(said(&mut r, done(&command, ok)), change(true, false, false));
    assert_eq!(r.steps()[0].state, StepState::Done);
    assert_eq!(said(&mut r, Update::Ignored), Change::default());

    // Stopped while the command was under way: nothing is claimed about it.
    assert_eq!(said(&mut r, sent(&command)), change(true, false, false));
    let stopped = done(&command, p::Event::Cancel);
    assert_eq!(said(&mut r, stopped), change(true, false, false));
    assert_eq!(r.steps()[1].state, StepState::Stopped);
    let over = Update::Finished(p::OutcomeStatus::Cancelled);
    assert_eq!(said(&mut r, over), change(false, false, true));
}

/// A tree with more nodes than are looked at is drawn up to there and says that something is
/// missing; one with exactly as many is whole.
#[test]
fn a_huge_tree_is_drawn_in_part_and_says_so() {
    let size = ViewerSize::new(PHONE.width, PHONE.height);
    let all = rect(0.0, 0.0, PHONE.width, PHONE.height);
    let cut = |nodes: usize| {
        // Nothing of these is on the screen, so only their number counts.
        let away = node(p::Role::Cell, None, rect(0.0, 2_000.0, 10.0, 10.0));
        let root = node(p::Role::Application, None, all).children(vec![away; nodes - 1]);
        let mut labels = jarvis_viewer::privacy::LabelCache::new();
        jarvis_viewer::reducer::wireframe(&root.build(), size, &[], &mut labels).1
    };
    let most = jarvis_viewer::reducer::MAX_VISITED_NODES;
    assert!(!cut(most));
    assert!(cut(most + 1));
}
