#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Digest v7 (first UI tests on iOS 27, GitHub run 51668506539,
//! `SystemAppAgentTests.testSpringboardUnknownIconAsksOnce`): the owner said yes to a tap on
//! the Home Screen, the next look 0.6 s later had 328 nodes instead of 278, the yes was
//! thrown away and the same question came again. Nothing the owner could see had changed: the
//! insides of the widgets and the icons of the second page had arrived, the Today view had
//! gone, one more nest of empty containers had come.
//!
//! These tests hold the two recorded looks to be one screen, and hold everything that *does*
//! matter on a Home Screen to still count (`jarvis_safety::home_bound`).

mod common;

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use std::collections::VecDeque;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact_view, screen_digest, CompactView};
use jarvis_proto::{
    CompactScreen, ConfirmRequest, Effect, Event, ModelOutput, Observation, Rect, Role,
    RunnerCommand, RunnerResult, Screen, TaskSpec, TimedEvent, UiNode,
};
use jarvis_safety::{home_bound, home_view};

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

const SETTINGS: &str = include_str!("../../jarvis-observe/tests/fixtures/ios26/settings_root.txt");

fn look(n: u8) -> Screen {
    ios::capture(&format!("ios27_home_looks/look-{n}"))
}

/// The screen as the session works on it.
fn view(s: &Screen) -> CompactView {
    compact_view(&home_view(s).unwrap())
}

/// The first node `pick` accepts, in document order.
fn node_mut<'a>(n: &'a mut UiNode, pick: &dyn Fn(&UiNode) -> bool) -> Option<&'a mut UiNode> {
    if pick(n) {
        return Some(n);
    }
    n.children.iter_mut().find_map(|c| node_mut(c, pick))
}

/// `s` with `change` made to the first node `pick` accepts.
fn with(s: &Screen, pick: impl Fn(&UiNode) -> bool, change: impl FnOnce(&mut UiNode)) -> Screen {
    let mut s = s.clone();
    change(node_mut(&mut s.root, &pick).expect("the node to change"));
    s
}

fn id(name: &'static str) -> impl Fn(&UiNode) -> bool {
    move |n| n.identifier.as_deref() == Some(name)
}

fn is_widget(n: &UiNode) -> bool {
    n.value.as_deref().is_some_and(|v| v.starts_with("Widget"))
}

/// A shown icon of that name (the widgets carry names of apps too).
fn icon(name: &'static str) -> impl Fn(&UiNode) -> bool {
    move |n| {
        n.role == Role::Button && n.visible && n.label.as_deref() == Some(name) && !is_widget(n)
    }
}

/// A shown widget of that name (the hidden Today view has some of the same).
fn widget(name: &'static str) -> impl Fn(&UiNode) -> bool {
    move |n| n.visible && n.label.as_deref() == Some(name) && is_widget(n)
}

fn plain(frame: Rect) -> UiNode {
    UiNode::new(Role::Other("Other".into()), frame)
}

fn words(text: &str, frame: Rect) -> UiNode {
    UiNode::new(Role::StaticText, frame).with_label(text)
}

const ISLAND: &str = "jindo-container-view:1";

#[test]
fn two_looks_at_a_home_screen_nobody_touched_are_one_screen() {
    let (a, b) = (look(1), look(2));
    assert_eq!((a.root.count(), b.root.count()), (278, 328));
    // What an approval is checked against: the digest (A1) ...
    assert_eq!(screen_digest(&a), screen_digest(&b), "digest v7");
    // ... what is listed (A2), and the raw node each listed control comes from (A3).
    let (va, vb) = (view(&a), view(&b));
    assert_eq!(va.screen, vb.screen);
    assert_eq!(va.sources, vb.sources);
    // And what lies under any point, which the stale-screen guard compares.
    assert_eq!(va.nodes, vb.nodes);
    // The model still gets the icons, the dock and the page dots.
    for name in ["Settings", "Safari", "Messages"] {
        assert_eq!(
            va.screen
                .elements
                .iter()
                .filter(|e| e.label == name)
                .count(),
            1,
            "{name}"
        );
    }
    assert_eq!(va.screen.cues.page, Some((1, 2)));
}

/// Jarvis's own Live Activity in the Home Screen's tree: iPhone 17 Pro Max simulator, iOS 26.5,
/// 24 December 2026, GitHub run 51686808243, at the second question of a run. At the first one
/// two lines were different: `"Test 1"`, and no words at `regular.view`. (The views were hidden
/// from accessibility. The words are those of the large island, which had been open meanwhile.)
const OWN_ISLAND: &str = r#"observation 1: com.apple.springboard
Application " " {{0, 0}, {440, 956}}
  Other(Other) id=jindo-container-view:1,client-identifier:com.apple.chrono.WidgetRenderer-Activities,element-identifier:activity:47177AAC:0x116df0000 {{126.3, 14.0}, {197.3, 36.7}}
    Other(Other) {{116.3, 10}, {217.3, 52}}
    Other(Other) {{126.3, 14.0}, {197.3, 36.7}}
      Other(Other) {{126.3, 14.0}, {197.3, 36.7}}
        Other(Other) {{126.3, 14.0}, {197.3, 36.7}}
          Other(Other) {{126.3, 14.0}, {197.3, 36.7}}
            Other(Other) "Waiting for your OK, Step 1 of at most 40, Stop Jarvis" id=regular.view {{126.3, 14.0}, {197.3, 36.7}}
              Other(Other) {{126.3, 14.0}, {197.3, 36.7}}
                Other(Other) {{19, 14.0}, {412, 160}}
                  Other(Other) {{19, 14.0}, {412, 160}}
                    Other(Other) {{0, 0}, {412, 160}}
                      Other(Other) {{0, 0}, {412, 160}}
                        Other(Other) {{107.3, 0}, {197.3, 36.7}}
                          Other(Other) {{107.3, 0}, {31, 36.7}}
                            Other(Other) {{107.3, 0}, {31, 36.7}}
                              Other(Other) {{107.3, 0}, {31, 36.7}}
                                Other(Other) {{107.3, -0.0}, {31, 36.7}}
                                  Image "Block" {{114.3, 6.3}, {24, 24}}
                          Other(Other) {{263.7, 0}, {41, 36.7}}
                            Other(Other) {{263.7, 0}, {41, 36.7}}
                              Other(Other) {{263.7, 0}, {41, 36.7}}
                                Other(Other) {{263.7, -0.0}, {41, 36.7}}
                                  StaticText "Test 2" {{263.7, 6.3}, {34, 24}}
              Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
                Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
                  Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
              Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
                Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
                  Other(Other) {{126.3, 14.0}, {31.0, 36.7}}
              Other(Other) {{282.7, 14.0}, {41, 36.7}}
                Other(Other) {{282.7, 14.0}, {41, 36.7}}
                  Other(Other) {{282.7, 14.0}, {41, 36.7}}
"#;

/// Its step counts on between a question and the look after the answer, on every Home Screen
/// Jarvis asks something on. Whoever approved something on the first look has approved it on the
/// second, and nothing of the island reaches the model.
#[test]
fn jarviss_own_island_that_counts_on_changes_nothing() {
    let home = |island: &str| {
        let parsed = ios::parse_screen(island).unwrap();
        let island = parsed.root.children.first().unwrap().clone();
        with(&look(2), id(ISLAND), |n| *n = island)
    };
    let second = home(OWN_ISLAND);
    let first = home(&OWN_ISLAND.replace("\"Test 2\"", "\"Test 1\"").replace(
        "\"Waiting for your OK, Step 1 of at most 40, Stop Jarvis\" ",
        "",
    ));
    assert_ne!(first, second);
    assert_eq!(screen_digest(&first), screen_digest(&second));
    assert_eq!(screen_digest(&look(2)), screen_digest(&second), "no island");
    let (a, b) = (view(&first), view(&second));
    assert_eq!(a.screen, b.screen);
    assert_eq!(a.sources, b.sources);
    assert_eq!(a.nodes, b.nodes);
    let shown = compact_text(&b.screen);
    for word in ["Test 2", "Waiting for your OK", "Stop Jarvis", "Block"] {
        assert!(!shown.contains(word), "{word}: {shown}");
    }
}

/// The same on iOS 27.2, as whole Home Screens: 20 seconds lie between the two, the island counts
/// on, the clock beside it too, and SpringBoard lists the apps of a closed folder in another order.
#[test]
fn jarviss_own_island_on_ios_27() {
    let own = |n: &str| ios::capture(&format!("ios27/own-island-{n}"));
    let (first, second, large) = (own("01-home"), own("02-home"), own("03-large"));
    assert_ne!(first, second);
    assert_eq!(screen_digest(&first), screen_digest(&second));
    let (a, b) = (view(&first), view(&second));
    assert_eq!(a.screen, b.screen);
    assert_eq!(a.sources, b.sources);
    assert_eq!(a.nodes, b.nodes);
    let shown = compact_text(&b.screen);
    for word in ["Test 1", "Test 2", "Block"] {
        assert!(!shown.contains(word), "{word}: {shown}");
    }
    // Held open it lies over the icons and has a button: then it counts like any other.
    assert_ne!(screen_digest(&second), screen_digest(&large));
}

/// Each of the four differences on its own, and others of the same kind: no other screen.
#[test]
fn what_changes_by_itself_does_not_count() {
    let s = look(2);
    let asked = screen_digest(&s);
    let same = |what: &str, t: Screen| {
        assert_ne!(s, t, "{what}: nothing was changed");
        assert_eq!(asked, screen_digest(&t), "{what}");
        assert_eq!(view(&s).sources, view(&t).sources, "{what}: raw numbers");
        assert_eq!(view(&s).nodes, view(&t).nodes, "{what}: under a point");
    };
    same(
        "a widget's words",
        with(&s, widget("Calendar"), |w| {
            let w = node_mut(w, &|n| n.label.as_deref() == Some("Christmas Day")).unwrap();
            w.label = Some("Dentist".into());
        }),
    );
    same(
        "a widget's inside",
        with(&s, widget("Maps"), |w| w.children.clear()),
    );
    same(
        "a stack that turned to its next widget",
        with(&s, widget("Calendar"), |w| {
            w.label = Some("News".into());
            w.value = Some("Widget, Stack".into());
        }),
    );
    same(
        "an app of the next page",
        with(&s, id("Fitness"), |n| {
            n.label = Some("Loading…".into());
            n.children.clear();
            n.frame = Rect::default();
        }),
    );
    same(
        "one more nest of empty containers",
        with(&s, id("Home screen icons"), |n| {
            let full = Rect::new(0.0, 0.0, 440.0, 956.0);
            n.children
                .push(plain(full).with_children(vec![plain(full), plain(full)]));
        }),
    );
    same(
        "a badge",
        with(&s, icon("Messages"), |n| {
            n.value = Some("3 new items".into());
        }),
    );
    // Jarvis's own Live Activity: a clock that runs beside the camera.
    let clock = |t: &str| {
        with(&s, id(ISLAND), |n| {
            n.frame = Rect::new(120.0, 14.0, 200.0, 36.7);
            n.children = vec![
                UiNode::new(Role::Button, Rect::new(130.0, 20.0, 24.0, 24.0))
                    .with_label(format!("Jarvis, {t}")),
                words(t, Rect::new(280.0, 22.0, 30.0, 20.0)),
            ];
        })
    };
    same("the island's clock", clock("0:41"));
    same("the island's clock, one second later", clock("0:42"));
}

/// Everything else on a Home Screen counts as before.
#[test]
fn what_the_owner_would_see_or_touch_still_counts() {
    let s = look(1);
    let asked = screen_digest(&s);
    let other = |what: &str, t: Screen| {
        assert_ne!(asked, screen_digest(&t), "{what}");
    };
    other(
        "an icon has another name",
        with(&s, icon("Settings"), |n| n.label = Some("Bank".into())),
    );
    other(
        "an icon has another identifier",
        with(&s, icon("Settings"), |n| n.identifier = Some("Bank".into())),
    );
    other(
        "an icon moved",
        with(&s, icon("Settings"), |n| n.frame.x -= 102.0),
    );
    other(
        "a dock icon is another app",
        with(&s, icon("Safari"), |n| n.label = Some("Bank".into())),
    );
    other(
        "a widget moved over the icons",
        with(&s, widget("Maps"), |n| n.frame.y += 300.0),
    );
    other(
        "a widget grew",
        with(&s, widget("Maps"), |n| n.frame.height += 200.0),
    );
    other(
        "a widget came",
        with(&s, id("Home screen icons"), |n| {
            n.children.push(
                UiNode::new(Role::Button, Rect::new(29.0, 400.0, 180.0, 180.0))
                    .with_label("Weather")
                    .with_value("Widget"),
            );
        }),
    );
    other(
        "another page",
        with(&s, id("Page control"), |n| {
            n.value = Some("Page 2 of 2".into());
        }),
    );
    // Things nobody classified: their words are not shown to the model, but they count.
    other(
        "a panel with words",
        with(&s, id("Home screen icons"), |n| {
            n.children.push(words(
                "Delete all apps?",
                Rect::new(40.0, 400.0, 300.0, 40.0),
            ));
        }),
    );
    other(
        "a control",
        with(&s, id("Home screen icons"), |n| {
            n.children.push(UiNode::new(
                Role::Button,
                Rect::new(40.0, 400.0, 300.0, 40.0),
            ));
        }),
    );
    other(
        "a window",
        with(
            &s,
            |n| n.role == Role::Application,
            |n| {
                n.children
                    .push(UiNode::new(Role::Window, Rect::new(0.0, 0.0, 440.0, 956.0)));
            },
        ),
    );
    // A banner sits where SpringBoard puts it, inside a node the model view would stub.
    let banner = |text: &str| {
        with(
            &s,
            |n| n.role == Role::Application,
            |n| {
                let mut b = plain(Rect::new(8.0, 60.0, 424.0, 80.0))
                    .with_label("Notification")
                    .with_children(vec![words(text, Rect::new(60.0, 70.0, 300.0, 20.0))]);
                b.identifier = Some("NotificationShortLookView".into());
                n.children.push(b);
            },
        )
    };
    other("a banner", banner("Mum: call me"));
    assert_ne!(
        screen_digest(&banner("Mum: call me")),
        screen_digest(&banner("Mum: never mind")),
        "a banner's words"
    );
    other(
        "an alert",
        with(
            &s,
            |n| n.role == Role::Application,
            |n| {
                n.children.push(
                    UiNode::new(Role::Alert, Rect::new(60.0, 380.0, 320.0, 180.0))
                        .with_label("Low Battery"),
                );
            },
        ),
    );
    // The island when it has grown (a call): it lies over the icons and has controls.
    let call = |label: &str| {
        with(&s, id(ISLAND), |n| {
            n.frame = Rect::new(11.0, 14.0, 418.0, 84.0);
            n.children = vec![
                UiNode::new(Role::Button, Rect::new(350.0, 30.0, 52.0, 52.0)).with_label(label),
            ];
        })
    };
    other("a call in the island", call("Accept"));
    assert_ne!(
        screen_digest(&call("Accept")),
        screen_digest(&call("Decline"))
    );
}

/// Hidden *and* off the screen: either alone does not make a node nothing.
#[test]
fn a_node_must_be_hidden_and_off_the_screen_to_be_left_out() {
    let s = look(1);
    let asked = screen_digest(&s);
    let add = |n: UiNode| with(&s, id("Home screen icons"), |home| home.children.push(n));
    let off = Rect::new(500.0, 300.0, 72.0, 95.0);
    let on = Rect::new(29.0, 500.0, 72.0, 95.0);
    let app = |f: Rect, visible: bool| {
        UiNode::new(Role::Button, f)
            .with_label("Bank")
            .visible(visible)
    };
    assert_eq!(
        asked,
        screen_digest(&add(app(off, false))),
        "hidden and off"
    );
    assert_eq!(
        asked,
        screen_digest(&add(app(Rect::default(), false))),
        "hidden and without an area"
    );
    assert_ne!(asked, screen_digest(&add(app(on, false))), "hidden, on");
    assert_ne!(
        asked,
        screen_digest(&add(app(off, true))),
        "off, not hidden"
    );
    assert_ne!(
        asked,
        screen_digest(&add(app(Rect::new(f64::NAN, 0.0, 72.0, 95.0), false))),
        "a frame that is no number"
    );
    // Hidden and off itself, but something below it is not: SpringBoard's wrappers of the
    // first page are such nodes (iOS 26.5).
    let wrapper = |kid: UiNode| app(Rect::default(), false).with_children(vec![kid]);
    assert_ne!(asked, screen_digest(&add(wrapper(app(on, true)))));
    let kept = home_view(&add(wrapper(app(on, true)))).unwrap();
    assert_eq!(kept.root.count(), home_view(&s).unwrap().root.count() + 2);
    // An alert below it stays whole, hidden or not.
    let alert = UiNode::new(Role::Alert, off)
        .with_label("Delete “Bank”?")
        .visible(false);
    assert_ne!(asked, screen_digest(&add(wrapper(alert))));
}

/// The model still gets no word of what nobody classified, and the digest is bound to it.
#[test]
fn unclassified_words_are_bound_but_not_shown() {
    let s = with(&look(1), id("Home screen icons"), |n| {
        n.children
            .push(words("SECRETWORDS", Rect::new(40.0, 400.0, 300.0, 40.0)));
    });
    fn says(n: &UiNode, t: &str) -> bool {
        n.label.as_deref() == Some(t) || n.children.iter().any(|c| says(c, t))
    }
    assert!(says(&home_bound(&s).unwrap().root, "SECRETWORDS"));
    assert!(!says(&home_view(&s).unwrap().root, "SECRETWORDS"));
    // Neither holds a word of a widget.
    let s = look(2);
    for t in ["Christmas Day", "THURSDAY", "FRIDAY, DECEMBER 25"] {
        assert!(says(&s.root, t), "{t}");
        assert!(!says(&home_bound(&s).unwrap().root, t), "{t}");
        assert!(!says(&home_view(&s).unwrap().root, t), "{t}");
    }
    // Another app's screen is not touched at all.
    let mut app = look(1);
    app.app_bundle_id = "com.example.shop".into();
    assert!(home_bound(&app).is_none() && home_view(&app).is_none());
    let mut later = look(2);
    later.app_bundle_id = "com.example.shop".into();
    assert_ne!(screen_digest(&app), screen_digest(&later));
}

/// Every recorded SpringBoard screen (iOS 26.5 and 27.2: Home Screens, the lock screen,
/// Notification Centre, menus, banners, Control Centre): the model is offered nothing it was
/// not offered from the raw tree, and on a Home Screen every icon it was. (Without its empty
/// containers a scroll bar was a leaf, and leaves are listed.)
#[test]
fn the_reduced_tree_offers_the_same_controls_on_every_recorded_springboard_screen() {
    fn icons(n: &UiNode, out: &mut Vec<String>) {
        if is_widget(n) {
            return;
        }
        match &n.label {
            Some(name) if n.role == Role::Button && n.visible && !n.frame.is_empty() => {
                out.push(name.clone());
            }
            _ => n.children.iter().for_each(|c| icons(c, out)),
        }
    }
    let list = |s: &Screen| -> Vec<(String, String, Rect)> {
        let elements = compact_view(s).screen.elements;
        elements
            .into_iter()
            .filter(|e| !e.label.is_empty())
            .map(|e| (format!("{:?}", e.role), e.label, e.frame))
            .collect()
    };
    let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let (mut screens, mut seen) = (0, 0);
    for folder in ["ios26_probes", "ios26_probes3", "ios27", "ios27_home_looks"] {
        for file in std::fs::read_dir(fixtures.join(folder)).unwrap() {
            let file = file.unwrap().path();
            if file.extension().is_none_or(|x| x != "txt") {
                continue;
            }
            let name = format!("{folder}/{}", file.file_stem().unwrap().to_string_lossy());
            let raw = ios::capture(&name);
            let Some(view) = home_view(&raw) else {
                continue;
            };
            screens += 1;
            let (before, now) = (list(&raw), list(&view));
            for e in &now {
                assert!(before.contains(e), "{name}: {e:?} is new");
            }
            if !name.contains("home") || name.contains("menu") {
                continue;
            }
            let mut want = Vec::new();
            icons(&raw.root, &mut want);
            want.retain(|l| before.iter().any(|(_, b, _)| b == l));
            for l in &want {
                let there = now.iter().any(|(_, n, _)| n == l);
                assert!(there, "{name}: the icon {l:?} is gone");
            }
            seen += want.len();
        }
    }
    assert!(
        screens >= 25 && seen >= 100,
        "{screens} screens, {seen} icons"
    );
}

/// What one scripted run did.
struct Ran {
    confirms: Vec<ConfirmRequest>,
    acts: Vec<RunnerCommand>,
    /// How it ended, for the message of a failed check.
    end: String,
}

/// A first-use run on the recorded looks, every question answered with yes; after the tap
/// another screen is there.
fn drive(looks: Vec<Screen>, model: &[&str]) -> Ran {
    let mut s = Session::new(
        first_use_config(),
        TaskSpec::new("t", "Open News from the home screen"),
        MemoryStore::new(),
    );
    let mut looks: VecDeque<Screen> = looks.into();
    let mut model: VecDeque<String> = model.iter().map(|m| (*m).to_owned()).collect();
    let mut out = Ran {
        confirms: Vec::new(),
        acts: Vec::new(),
        end: String::new(),
    };
    let mut tapped = false;
    let mut event = Event::Start;
    for now in 0..200u64 {
        event = match s.step(TimedEvent::new(1_000 + now * 600, event)) {
            Effect::Observe { .. } => {
                let shown = if tapped {
                    ios::parse_screen(SETTINGS).unwrap()
                } else if looks.len() > 1 {
                    looks.pop_front().unwrap()
                } else {
                    looks.front().unwrap().clone()
                };
                Event::Observed(Observation::new(shown))
            }
            Effect::Infer(_) => match model.pop_front() {
                Some(text) => Event::ModelOutput(ModelOutput { text }),
                None => Event::ModelFailed {
                    error: "script exhausted".into(),
                },
            },
            Effect::Act(cmd) => {
                tapped |= matches!(cmd, RunnerCommand::Tap { .. });
                out.acts.push(cmd);
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Confirm(req) => {
                out.confirms.push(req);
                Event::phone_decision(true)
            }
            Effect::AskUser { .. } => Event::UserAnswer {
                text: String::new(),
            },
            Effect::AwaitUnlock { .. } => Event::DeviceUnlocked,
            Effect::AwaitOwner { .. } => panic!("nothing here is the owner's"),
            Effect::CallTool(_) => panic!("no tools here"),
            Effect::Finished(end) => {
                out.end = format!("{end:?}");
                return out;
            }
        };
    }
    panic!("the session did not finish");
}

/// The recorded case itself: the question on the first look, yes, the second look. The tap
/// runs, and the owner is asked once.
#[test]
fn a_yes_on_the_first_look_counts_on_the_second() {
    let (a, b) = (look(1), look(2));
    let news = view(&a)
        .screen
        .elements
        .iter()
        .find(|e| e.label == "News")
        .unwrap()
        .clone();
    let tap = format!(r#"{{"action":"tap","element":{}}}"#, news.index);
    let done = r#"{"action":"done","summary":"News is open"}"#;
    let r = drive(vec![a, b], &[&tap, done]);
    assert_eq!(r.confirms.len(), 1, "{:#?}\n{}", r.confirms, r.end);
    assert_eq!(r.confirms[0].category, jarvis_proto::RiskCategory::FirstUse);
    // It ran at once: no pause for the screen to settle came first.
    let Some(RunnerCommand::Tap { x, y, .. }) = r.acts.first() else {
        panic!("{:?}", r.acts)
    };
    assert!(news.frame.contains(jarvis_proto::Point::new(*x, *y)));
}
