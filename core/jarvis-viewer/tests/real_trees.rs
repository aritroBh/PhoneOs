//! The Live view on real iOS 26 and 27 trees (the captures of the probe runs, as the runner
//! sends them): it names and outlines what the core taps, and it draws no more of a screen
//! than the model is shown (review of 2026-12-24: VIEW-1, VIEW-2, VIEW-3, VIEW-6, VIEW-8,
//! VIEW-12).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;
#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use common::*;
use jarvis_observe::{compact_view, screen_digest, CompactView};
use jarvis_proto as p;
use jarvis_safety::{home_view, takes_taps, tap_spot, ScreenTree};
use jarvis_viewer::privacy::LabelCache;
use jarvis_viewer::{ApprovalMark, Reducer, ReducerConfig, Update, ViewerRect, ViewerTimeline};

/// What `ios` prints a compact screen with (unused here).
fn compact_text(c: &p::CompactScreen) -> String {
    format!("{c:?}")
}

/// Every capture in the repository: (name, screen).
fn captures() -> Vec<(String, p::Screen)> {
    let core = concat!(env!("CARGO_MANIFEST_DIR"), "/..");
    let mut out = Vec::new();
    for dir in [
        "jarvis-agent/tests/fixtures/ios26_probes",
        "jarvis-agent/tests/fixtures/ios26_probes3",
        "jarvis-agent/tests/fixtures/ios27",
        "jarvis-agent/tests/fixtures/ios27_probes",
        "jarvis-observe/tests/fixtures/ios26",
        "jarvis-observe/tests/fixtures/ios26_extra",
    ] {
        let mut names: Vec<_> = std::fs::read_dir(format!("{core}/{dir}"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "txt"))
            .collect();
        names.sort();
        for path in names {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(&path).unwrap();
            // The typed tree comes first; XCUITest's own dump of the same screen follows it.
            let typed = text.split("\n== raw XCUITest snapshot").next().unwrap();
            out.push((name, ios::parse_screen(typed).unwrap()));
        }
    }
    assert!(out.len() > 200, "only {} captures found", out.len());
    out
}

fn capture(name: &str) -> p::Screen {
    captures()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no capture {name}"))
        .1
}

fn look(screen: &p::Screen) -> p::Event {
    p::Event::Observed(p::Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

/// The screen the model is shown (`Session::ingest`).
fn shown(screen: &p::Screen) -> p::Screen {
    home_view(screen).unwrap_or_else(|| screen.clone())
}

fn tree(v: &CompactView) -> ScreenTree<'_> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    }
}

/// A run that looked at `screen` and then sent `commands`.
fn run_on(config: ReducerConfig, screen: &p::Screen, commands: &[p::RunnerCommand]) -> Reducer {
    let mut run = Run::new("t");
    run.observe(look(screen));
    for c in commands {
        run.act(c.clone());
    }
    let mut reducer = Reducer::new(config);
    for u in run.updates {
        reducer.apply(u);
    }
    reducer
}

fn labels(t: &ViewerTimeline) -> Vec<String> {
    t.screens
        .iter()
        .flat_map(|s| s.elements.iter().filter_map(|e| e.label.clone()))
        .collect()
}

fn same(a: ViewerRect, b: ViewerRect) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < 1e-6;
    near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
}

// ---- VIEW-1 ---------------------------------------------------------------------------

/// Whether the core named `e` by the identifier of its node, which it does when the control
/// has no words. That is nothing the owner sees (an open folder's holds the folder's name),
/// and the wireframe never shows one, so no caption does.
fn named_by_identifier(e: &p::Element, root: &p::UiNode) -> bool {
    let is = |t: &Option<String>| t.as_deref().is_some_and(|t| t.trim() == e.label);
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let here = n.role == e.role && same(n.frame.into(), e.frame.into());
        if here && is(&n.identifier) && !is(&n.label) && !is(&n.placeholder) {
            return true;
        }
        stack.extend(&n.children);
    }
    false
}

/// Whether `e` lies in a text field and says what the field holds: a recipient in the "To:"
/// field of a new message is a button there. What a field holds is not shown wherever the
/// tree repeats it.
fn says_what_a_field_holds(e: &p::Element, root: &p::UiNode) -> bool {
    let mut stack = vec![(root, "")];
    while let Some((n, held)) = stack.pop() {
        let here = n.role == e.role && same(n.frame.into(), e.frame.into());
        if here && !held.is_empty() && held.contains(e.label.trim()) {
            return true;
        }
        let holds = n.value.as_deref().filter(|_| n.role.is_text_input());
        stack.extend(n.children.iter().map(|c| (c, holds.unwrap_or(held))));
    }
    false
}

/// The words a caption may have for `e`. iOS 26 labels Spotlight's field with what is typed
/// into it (`spotlight_settings`), and what a field holds is not shown wherever the tree
/// repeats it: such a field goes by its placeholder ("Search"; before, by "Settings", the
/// words typed).
fn words_for(e: &p::Element) -> Option<&str> {
    let held = e.value.as_deref().map(str::trim);
    if e.role.is_text_input() && held == Some(e.label.trim()) {
        return e.placeholder.as_deref();
    }
    Some(&e.label)
}

/// What the finger lands on that the core sends to `e` at `at`: `e` itself, or the last thing
/// listed from inside `e` that lies there. Until the review of 2026-12-24 (OBS-22) nothing
/// was: the list stopped at the first element. It names a group beside what the group holds
/// now ("Photos" and the photos, a web page and its fields), and a tap on the group goes to
/// its middle, which opens the photo there. A control keeps clear of the controls inside it.
fn lands_on<'a>(view: &'a CompactView, e: &'a p::Element, at: p::Point) -> &'a p::Element {
    let node = |e: &p::Element| view.sources[usize::try_from(e.index).unwrap() - 1];
    let within = node(e)..view.ends[usize::try_from(node(e)).unwrap()];
    let there = |o: &&p::Element| within.contains(&node(o)) && o.frame.contains(at);
    view.screen.elements.iter().rfind(there).unwrap()
}

/// Every element the model could tap on every real screen, tapped where the core taps it:
/// the step names what the finger lands on, outlines it and says so in its caption. That is
/// the element itself, for every control and for all but a few groups.
#[test]
fn every_tap_on_a_real_screen_names_the_control_the_core_tapped() {
    let (mut taps, mut unnamed, mut inner) = (0, 0, 0);
    let mut wrong: Vec<String> = Vec::new();
    for (name, raw) in captures() {
        if jarvis_safety::home_screen_mode(&raw.root).is_some() {
            continue; // Not read by the model: nothing is tapped there.
        }
        let seen = shown(&raw);
        let view = compact_view(&seen);
        let bounds = ViewerRect::new(0.0, 0.0, raw.size.width, raw.size.height);
        let spots: Vec<(&p::Element, p::Point)> = view
            .screen
            .elements
            .iter()
            // Their place is not known (the rows of the share sheet): the core refuses the tap.
            .filter(|e| !view.screen.cues.is_unplaced(e.index))
            .filter_map(|e| Some((e, tap_spot(e, &view.screen, Some(&tree(&view)), None).ok()?)))
            .collect();
        let commands: Vec<_> = spots.iter().map(|(_, at)| tap(at.x, at.y)).collect();
        let reducer = run_on(config(200, false), &raw, &commands);
        let mut cache = LabelCache::new();
        for ((tapped, at), step) in spots.iter().zip(reducer.steps()) {
            taps += 1;
            let e = lands_on(&view, tapped, *at);
            if e.index != tapped.index {
                inner += 1;
                assert!(!takes_taps(&tapped.role), "{name}: {tapped:?} {e:?}");
            }
            let nameless =
                named_by_identifier(e, &seen.root) || says_what_a_field_holds(e, &seen.root);
            unnamed += usize::from(nameless);
            let want = cache.label(words_for(e)).filter(|_| !nameless);
            let frame = ViewerRect::from(e.frame).intersection(&bounds).unwrap();
            let got = step.target.as_ref();
            let right = got.is_some_and(|t| t.label == want && same(t.frame, frame));
            let caption = match &want {
                Some(l) => format!("Tap \u{201C}{l}\u{201D}"),
                None => "Tap".to_owned(),
            };
            if !right || step.caption != caption {
                wrong.push(format!(
                    "{name}: [{}] {:?} {want:?} at {at:?} -> {:?} {:?}",
                    e.index,
                    e.role,
                    step.caption,
                    got.map(|t| (t.role.clone(), t.frame))
                ));
            }
        }
    }
    println!(
        "{taps} taps, {} wrong, {unnamed} without words, {inner} on something in a group",
        wrong.len()
    );
    assert!(
        taps > 3_000 && unnamed < 20 && (1..30).contains(&inner),
        "{taps} taps, {unnamed} without words, {inner} on something in a group"
    );
    assert!(
        wrong.is_empty(),
        "{} of {taps} taps name or outline something else:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(25)].join("\n")
    );
}

/// A drag moves what it stays on. The core scrolls a page from wherever there is room, and
/// starts many of its drags beside the thing they move, so what lies under the start is not
/// the target (VIEW-12). Every drag the model could ask for on every real screen. For an
/// element that element is outlined, or nothing; for the page, nothing. The one exception is a
/// control that holds the whole drag, which then moves that control: a row as wide as the
/// screen under a sideways drag of the page, or one that lies over the element.
#[test]
fn a_drag_outlines_the_control_it_stays_on_or_nothing() {
    use jarvis_safety::gestures::GestureKind;
    use p::Direction::{Down, Left, Right, Up};
    let (mut pages, mut drags, mut outlined, mut others) = (0, 0, 0, 0);
    let mut wrong: Vec<String> = Vec::new();
    for (name, raw) in captures() {
        if jarvis_safety::home_screen_mode(&raw.root).is_some() {
            continue;
        }
        let seen = shown(&raw);
        let view = compact_view(&seen);
        let bounds = ViewerRect::new(0.0, 0.0, raw.size.width, raw.size.height);
        let targets = std::iter::once(None).chain(view.screen.elements.iter().map(Some));
        let mut planned: Vec<(Option<&p::Element>, p::RunnerCommand)> = Vec::new();
        for target in targets {
            for direction in [Up, Down, Left, Right] {
                let frame = target.map(|e| e.frame);
                let kind = GestureKind::Scroll;
                let drag = jarvis_safety::planned_drag(
                    kind,
                    direction,
                    frame,
                    &view.screen,
                    Some(&tree(&view)),
                );
                let Ok(g) = drag else { continue };
                planned.push((
                    target,
                    p::RunnerCommand::Swipe {
                        from: g.from,
                        to: g.to,
                        duration_ms: g.duration_ms,
                        expect: None,
                    },
                ));
            }
        }
        for some in planned.chunks(200) {
            let commands: Vec<_> = some.iter().map(|(_, c)| c.clone()).collect();
            let reducer = run_on(config(200, false), &raw, &commands);
            for ((target, command), step) in some.iter().zip(reducer.steps()) {
                let got = step.target.as_ref().map(|t| t.frame);
                let right = match target {
                    None => {
                        pages += 1;
                        got.is_none_or(|g| holds(g, command))
                    }
                    Some(e) => {
                        drags += 1;
                        outlined += usize::from(got.is_some());
                        let own = ViewerRect::from(e.frame).intersection(&bounds).unwrap();
                        got.is_none_or(|g| {
                            let itself = same(g, own);
                            others += usize::from(!itself);
                            itself || (holds(g, command) && !touches(&view, e, command))
                        })
                    }
                };
                if !right {
                    let what = target.map(|e| (e.index, e.role.clone(), e.frame));
                    wrong.push(format!("{name}: {what:?} {command:?} -> {:?}", step.target));
                }
            }
        }
    }
    println!(
        "{pages} drags of a page, {drags} of an element ({outlined} outlined, {others} of them \
         a control over it), {} wrong",
        wrong.len()
    );
    assert!(
        pages > 300 && drags > 3_000 && outlined > 100,
        "{pages} {drags} {outlined}"
    );
    assert!(
        wrong.is_empty(),
        "{} drags outline something else:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(25)].join("\n")
    );
}

/// A finger that starts `drag` touches `element`, as the core judges it.
fn touches(view: &CompactView, element: &p::Element, drag: &p::RunnerCommand) -> bool {
    let p::RunnerCommand::Swipe { from, .. } = drag else {
        return false;
    };
    let at = jarvis_safety::control_at(*from, &view.screen, Some(&tree(view)));
    matches!(at, Ok(Some(control)) if control.index == element.index)
}

/// Both ends of `drag` lie in `frame`.
fn holds(frame: ViewerRect, drag: &p::RunnerCommand) -> bool {
    let p::RunnerCommand::Swipe { from, to, .. } = drag else {
        return false;
    };
    let inside = |v: f64, start: f64, length: f64| v >= start && v <= start + length;
    [from, to]
        .iter()
        .all(|q| inside(q.x, frame.x, frame.width) && inside(q.y, frame.y, frame.height))
}

/// The shape behind most of them, by hand: a tab bar's button drawn over a list whose rows
/// are nested deeper in the tree.
#[test]
fn a_tab_bar_button_over_a_list_is_named_not_the_row_under_it() {
    let full = rect(0.0, 0.0, PHONE.width, PHONE.height);
    let row = rect(20.0, 780.0, 353.0, 52.0);
    let button = rect(290.0, 770.0, 90.0, 54.0);
    let root = node(p::Role::Application, Some("App"), full)
        .children(vec![node(p::Role::Window, None, full).children(vec![
            node(p::Role::CollectionView, None, full).children(vec![node(
                p::Role::Cell,
                None,
                row,
            )
            .children(vec![node(p::Role::Other("Other".into()), None, row)
                .children(vec![node(p::Role::StaticText, Some("Row 14"), row)])])]),
            node(
                p::Role::TabBar,
                Some("Tab Bar"),
                rect(0.0, 769.0, 393.0, 83.0),
            )
            .children(vec![node(p::Role::Button, Some("Control"), button)]),
        ])])
        .build();
    let mut run = Run::new("t");
    run.observe(observed(root));
    run.act(tap(335.0, 797.0));
    run.act(p::RunnerCommand::LongPress {
        x: 335.0,
        y: 797.0,
        duration_ms: 800,
        expect: None,
    });
    let t = run.timeline();
    for (step, caption) in t.steps.iter().zip([
        "Tap \u{201C}Control\u{201D}",
        "Press and hold \u{201C}Control\u{201D}",
    ]) {
        assert_eq!(step.caption, caption);
        let target = step.target.as_ref().unwrap();
        assert_eq!(target.role, "Button");
        assert!(same(target.frame, ViewerRect::from(button)));
    }
}

/// What floats over a list is what the finger meets: a field as Spotlight has it over its
/// results, and a text ("3 new posts"), which is no control while the row behind it is one.
#[test]
fn what_floats_over_a_list_is_named_not_the_row_behind_it() {
    let full = rect(0.0, 0.0, PHONE.width, PHONE.height);
    let row = rect(20.0, 610.0, 353.0, 30.0);
    let over = rect(8.0, 600.0, 377.0, 50.0);
    for (role, label) in [
        (p::Role::TextField, "Search"),
        (p::Role::StaticText, "3 new posts"),
    ] {
        let page = node(p::Role::CollectionView, None, full).children(vec![node(
            p::Role::Cell,
            Some("Row 14"),
            row,
        )]);
        let floats = node(role.clone(), Some(label), over);
        let window = node(p::Role::Window, None, full).children(vec![page, floats]);
        let root = node(p::Role::Application, Some("App"), full).children(vec![window]);
        let mut run = Run::new("t");
        run.observe(observed(root.build()));
        run.act(tap(196.0, 625.0));
        let t = run.timeline();
        assert_eq!(t.steps[0].caption, format!("Tap \u{201C}{label}\u{201D}"));
        let target = t.steps[0].target.as_ref().unwrap();
        assert!(same(target.frame, ViewerRect::from(over)), "{role:?}");
    }
}

/// The model's list names a row by the words in it; where the only words are a value, the
/// Live view keeps its rule (values are never kept) and names nothing.
#[test]
fn a_row_whose_only_words_are_a_value_is_outlined_without_a_name() {
    let full = rect(0.0, 0.0, PHONE.width, PHONE.height);
    let row = |y: f64| rect(16.0, y, 361.0, 44.0);
    let root = node(p::Role::Application, Some("Bank"), full)
        .children(vec![
            node(p::Role::Cell, None, row(200.0)).children(vec![node(
                p::Role::StaticText,
                None,
                row(200.0),
            )
            .value("Balance 4210")]),
            node(p::Role::Cell, None, row(260.0)).children(vec![
                node(p::Role::StaticText, Some("Savings"), row(260.0)),
                node(p::Role::StaticText, None, rect(200.0, 260.0, 100.0, 44.0)).value("4210"),
            ]),
        ])
        .build();
    let mut run = Run::new("t");
    run.observe(observed(root));
    run.act(tap(100.0, 222.0));
    run.act(tap(100.0, 282.0));
    let t = run.timeline();
    assert_eq!(t.steps[0].caption, "Tap");
    let outlined = t.steps[0].target.as_ref().unwrap();
    assert!(same(outlined.frame, ViewerRect::from(row(200.0))));
    assert_eq!(t.steps[1].caption, "Tap \u{201C}Savings\u{201D}");
    assert!(!json(&t).contains("4210"));
}

// ---- VIEW-2 ---------------------------------------------------------------------------

#[test]
fn what_a_home_screen_widget_shows_is_not_in_the_live_view() {
    for (name, private, kept) in [
        (
            "p15-springboard-02-home-runner-tree",
            &["No Events Today"][..],
            "Settings",
        ),
        (
            "p15-springboard-01-home-tree",
            &["No Events Today"],
            "Settings",
        ),
    ] {
        let raw = capture(name);
        let everything = format!("{raw:?}");
        for words in private {
            assert!(everything.contains(words), "{name} has no {words:?}");
        }
        let reducer = run_on(config(200, false), &raw, &[]);
        let drawn = labels(reducer.timeline());
        for words in private {
            assert!(
                !drawn.iter().any(|l| l.contains(words)),
                "{name}: {drawn:?}"
            );
        }
        assert!(drawn.iter().any(|l| l == kept), "{name}: {drawn:?}");
        assert!(!json(reducer.timeline()).contains(private[0]));
    }
}

/// On every capture: a text the model is not shown is not drawn either.
#[test]
fn the_live_view_draws_no_word_of_the_home_screen_that_the_model_is_not_shown() {
    fn words(n: &p::UiNode, out: &mut Vec<String>) {
        out.extend(n.label.clone());
        out.extend(n.placeholder.clone());
        n.children.iter().for_each(|c| words(c, out));
    }
    let mut checked = 0;
    for (name, raw) in captures() {
        if !raw.app_bundle_id.contains("springboard") {
            continue;
        }
        let mut allowed = Vec::new();
        // A Home Screen the model cannot read (edit mode, App Library, an open folder) is
        // shown to it as one node without words.
        if jarvis_safety::home_screen_mode(&raw.root).is_none() {
            words(&shown(&raw).root, &mut allowed);
        }
        let mut cache = LabelCache::new();
        let allowed: Vec<String> = allowed
            .iter()
            .filter_map(|w| cache.label(Some(w)))
            .collect();
        for l in labels(run_on(config(200, false), &raw, &[]).timeline()) {
            assert!(allowed.contains(&l), "{name}: {l:?} is drawn");
        }
        checked += 1;
    }
    assert!(checked >= 10, "{checked}");
}

// ---- VIEW-3 ---------------------------------------------------------------------------

const JARVIS: &str = "dev.jarvis.app";
const TASK: &str = "Text my sister that I am pregnant";

/// Jarvis's run screen: the task in the owner's words and the steps so far.
fn own_screen() -> p::UiNode {
    let full = rect(0.0, 0.0, PHONE.width, PHONE.height);
    let line = |y: f64| rect(20.0, y, 350.0, 30.0);
    node(p::Role::Application, Some("Jarvis"), full)
        .children(vec![node(p::Role::Window, None, full).children(vec![
            node(p::Role::StaticText, Some(TASK), line(100.0)),
            node(p::Role::TextField, Some("Reply to Jarvis"), line(200.0)).focused(true),
            node(p::Role::Button, Some("Stop"), line(700.0)),
        ])])
        .build()
}

fn own_look(typed: bool) -> p::Event {
    let e = observed_full(own_screen(), PHONE, false, Some("Jarvis"), JARVIS);
    match e {
        p::Event::Observed(o) if !typed => p::Event::ObservedRunnerText(o),
        e => e,
    }
}

#[test]
fn nothing_of_jarvis_own_screen_is_in_the_live_view() {
    for typed in [true, false] {
        let mut run = Run::new("t");
        run.observe(own_look(typed));
        run.act(tap(100.0, 710.0));
        run.observe(observed(login_tree(None)));
        let own = ReducerConfig {
            own_apps: vec![JARVIS.into(), "dev.jarvis.app.runner".into()],
            ..config(200, false)
        };
        let t = run.reducer(own).timeline().clone();
        let wire = json(&t);
        assert!(
            !wire.contains("sister") && !wire.contains("Reply"),
            "{wire}"
        );
        assert_eq!(t.steps[0].caption, "Tap");
        assert!(t.steps[0].target.is_none());
        let screen = &t.screens[0];
        assert!(screen.elements.is_empty() && !screen.elements_truncated);
        assert_eq!(screen.focused_input_secure, None);
        assert_eq!(
            screen.app_name.as_deref(),
            Some("Jarvis"),
            "which app is not a secret"
        );
        // The next screen is drawn as ever.
        assert!(t.screens[1]
            .elements
            .iter()
            .any(|e| e.label.as_deref() == Some("Send")));
    }
}

/// A run that drives Jarvis (the simulator's own tests) shows it like any app; and only the
/// exact ids are Jarvis's own.
#[test]
fn an_app_is_jarvis_own_by_its_exact_id_only() {
    for own in [vec![], vec![format!("{JARVIS}.evil")], vec![String::new()]] {
        let mut run = Run::new("t");
        run.observe(own_look(true));
        let config = ReducerConfig {
            own_apps: own.clone(),
            ..config(200, false)
        };
        let drawn = labels(run.reducer(config).timeline());
        assert!(drawn.iter().any(|l| l == TASK), "{own:?}: {drawn:?}");
    }
}

// ---- VIEW-8 ---------------------------------------------------------------------------

/// A session ends at the first look at an app the owner's rules deny, but that look has been
/// taken: what a password manager shows must not be drawn from it, nor streamed.
#[test]
fn nothing_of_an_app_the_owner_denies_is_in_the_live_view() {
    const SECRET: &str = "mybank.example, anna.mueller";
    let look = |app: &str, typed: bool| {
        let full = rect(0.0, 0.0, PHONE.width, PHONE.height);
        let row = node(p::Role::Cell, Some(SECRET), rect(20.0, 100.0, 350.0, 50.0));
        let root = node(p::Role::Application, Some("App"), full)
            .children(vec![row])
            .build();
        let seen = p::Observation {
            screen: p::Screen {
                app_bundle_id: app.into(),
                app_name: Some("App".into()),
                size: PHONE,
                root,
                keyboard_visible: false,
                orientation: p::Orientation::Portrait,
                tree_cut: false,
            },
            screenshot: None,
            device_locked: false,
        };
        if typed {
            p::Event::Observed(seen)
        } else {
            p::Event::ObservedRunnerText(seen)
        }
    };
    let bank = p::Policy {
        app_rules: vec![p::AppRule {
            bundle_id_prefix: "com.example.bank".into(),
            level: p::TrustLevel::Denied,
            name: None,
        }],
        ..p::Policy::default()
    };
    for (app, rules, drawn) in [
        // Denied by the core's own list.
        ("com.apple.Passwords", p::Policy::default(), false),
        ("com.example.bank", bank.clone(), false),
        ("com.example.bank", p::Policy::default(), true),
        ("com.example.shop", bank, true),
    ] {
        for typed in [true, false] {
            let mut run = Run::new("t");
            run.observe(look(app, typed));
            run.act(tap(100.0, 120.0));
            let t = run
                .reducer(ReducerConfig {
                    rules: rules.clone(),
                    ..config(200, false)
                })
                .timeline()
                .clone();
            assert_eq!(
                json(&t).contains("mybank"),
                drawn,
                "{app} typed {typed}: {}",
                json(&t)
            );
        }
    }
}

// ---- VIEW-6 ---------------------------------------------------------------------------

/// A question about a notification banner on the Home Screen: the element number counts the
/// elements of the screen the model was shown (no widgets), so the outline has to as well.
#[test]
fn a_question_about_a_banner_on_the_home_screen_outlines_it() {
    let raw = capture("banner_springboard");
    let list = jarvis_observe::compact(&shown(&raw));
    let banner = list
        .elements
        .iter()
        .find(|e| e.label.contains("Probe banner"))
        .unwrap();
    let request = p::ConfirmRequest {
        category: p::RiskCategory::Unverified,
        summary: "Tap the banner".into(),
        app: raw.app_bundle_id.clone(),
        verb: p::ConfirmVerb::Tap,
        target: Some(Box::new(p::ConfirmTarget {
            element: Some(banner.index),
            frame: Some(banner.frame),
            digest: screen_digest(&raw).to_hex(),
            ..p::ConfirmTarget::default()
        })),
        ..p::ConfirmRequest::default()
    };
    let mut reducer = run_on(config(200, false), &raw, &[]);
    reducer.apply(Update::ConfirmationPending(request));
    let picture = reducer.approval().unwrap();
    let ApprovalMark::Outline { frame, .. } = &picture.mark else {
        panic!("{}", picture.caption);
    };
    assert!(same(*frame, ViewerRect::from(banner.frame)));
}
