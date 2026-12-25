#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! REAL-11: once Jarvis had opened Safari from the Home Screen, every link of a page without
//! fields was asked about as "Sends: Address …". The first look at an app that Jarvis brought up
//! counts whatever its fields hold as newly entered, the browser's own address bar too; and the
//! form of a link was the nearest part of the tree with a field in it, the whole window with the
//! bar at its end.
//!
//! Now the address bar of a browser (outside every page, on a tree no page can write) is no field
//! of a page: a control of the page sends nothing of it, and what it says while nobody edits it
//! was entered by nobody. Everything else is as it was, also for a page's own field that looks
//! like an address bar.

mod common;

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact_view, compact_view_unverified, CompactView};
use jarvis_proto::{
    Action, AppInfo, CompactScreen, Direction, Element, OutcomeStatus, Policy, RawInput,
    RiskCategory, Role, RunnerCommand, Screen, SessionConfig, UiNode,
};
use jarvis_safety::{evaluate_with, Decision, ScreenSource, ScreenTree, TypedText};

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

const SAFARI: &str = "com.apple.mobilesafari";
/// The probe page with two links, upright, on iOS 26.5 and 27.2.
const UPRIGHT: [&str; 2] = [
    "ios26_probes3/p6a-safari-page-01-page-tree",
    "ios27/p6a-safari-page-01-page",
];
/// The same page on the side, where Safari shows a bar of tabs: every tab has a field "Address".
const WITH_TABS: &str = "ios27/p7-landscape-02-landscape";
/// Every captured screen with Safari in front that shows its address bar as a field.
const CAPTURED: [&str; 27] = [
    "ios26_probes3/p6a-safari-page-01-page-tree",
    "ios26_probes3/p6a-safari-page-07-js-confirm-tree",
    "ios26_probes3/p6a-safari-page-10-js-prompt-tree",
    "ios26_probes3/p6b-safari-inputs-13-basic-auth-tree",
    "ios26_probes3/p7-landscape-04-landscape-after-tree",
    "ios26_probes3/run147-safari-form-05-tree",
    "ios26_probes3/run147-safari-form-07-tree",
    "safari_form/06",
    "ios27/fact-e-safari-landscape-01",
    "ios27/fact-e-safari-landscape-02",
    "ios27/fact-e-safari-landscape-03",
    "ios27/p6a-safari-page-01-page",
    "ios27/p6a-safari-page-04-js-alert",
    "ios27/p6a-safari-page-07-js-confirm",
    "ios27/p6a-safari-page-10-js-prompt",
    "ios27/p6a-safari-page-13-html-dialog",
    "ios27/p6b-safari-inputs-12-after-return",
    "ios27/p6b-safari-inputs-13-basic-auth",
    "ios27/p7-landscape-02-landscape",
    "ios27/p7-landscape-04-landscape-after",
    "ios27_tasks/safari-page-kettles",
    "ios27_tasks/safari-page-failed",
    "ios27_tasks/safari-page-loading",
    "ios27_tasks/safari-address-focused",
    "ios27_tasks/safari-address-focused-later",
    "ios27_tasks/safari-address-edit-menu",
    "ios27_tasks/safari-address-caret-menu",
];

/// Applies `f` to every node of the tree, with whether it lies in a web view.
fn edit(n: &mut UiNode, in_page: bool, f: &mut impl FnMut(&mut UiNode, bool)) {
    f(n, in_page);
    let in_page = in_page || n.role == Role::WebView;
    for c in &mut n.children {
        edit(c, in_page, f);
    }
}

/// The captured page without its own fields: text, buttons and links are left.
fn links_only(name: &str) -> Screen {
    let mut s = ios::capture(name);
    edit(&mut s.root, false, &mut |n, in_page| {
        if in_page || n.role == Role::WebView {
            n.children.retain(|c| !c.role.is_text_input());
        }
    });
    s
}

/// The captured page with `f` applied to its last field, "Probe name".
fn with_field(name: &str, f: impl Fn(&mut UiNode)) -> Screen {
    let mut s = ios::capture(name);
    let mut found = 0;
    edit(&mut s.root, false, &mut |n, in_page| {
        if in_page && n.label.as_deref() == Some("Probe name") && n.role.is_text_input() {
            f(n);
            found += 1;
        }
    });
    assert_eq!(found, 1, "{name}");
    s
}

fn cfg() -> SessionConfig {
    let mut c = config();
    c.known_apps.push(AppInfo::new(SAFARI, "Safari"));
    c
}

/// Opens Safari from the Home Screen, where it shows `page`, and taps these; each tap changes a
/// counter on the page. The owner allows everything.
fn tapped(page: Screen, controls: &[&str]) -> Run {
    let mut taps = 0;
    let phone = Phone::new(home_screen(), move |cmd, s| match cmd {
        RunnerCommand::LaunchApp { .. } => Transition::Go(page.clone()),
        RunnerCommand::Tap { .. } => {
            taps += 1;
            let mut after = s.clone();
            edit(&mut after.root, false, &mut |n, _| {
                if n.label.as_deref().is_some_and(|l| l.starts_with("taps:")) {
                    n.label = Some(format!("taps:{taps}"));
                    n.value.clone_from(&n.label);
                }
            });
            Transition::Go(after)
        }
        _ => Transition::Stay,
    });
    let mut script = vec![r#"{"action":"open_app","app":"Safari"}"#.to_owned()];
    script.extend(
        controls
            .iter()
            .map(|c| format!(r#"{{"action":"tap","element":"@{c}"}}"#)),
    );
    script.push(r#"{"action":"done"}"#.to_owned());
    let script: Vec<&str> = script.iter().map(String::as_str).collect();
    let r = run(
        cfg(),
        "Look through the probe page in Safari",
        MemoryStore::new(),
        phone,
        Script::model(&script).decisions(&[true; 9]),
    );
    assert_eq!(r.outcome.status, OutcomeStatus::Success, "{:?}", r.outcome);
    let taps = r.acts.iter();
    let taps = taps.filter(|a| matches!(a, RunnerCommand::Tap { .. }));
    assert_eq!(taps.count(), controls.len());
    r
}

/// The questions of a run.
fn asked(r: &Run) -> Vec<&str> {
    r.confirms.iter().map(|c| c.summary.as_str()).collect()
}

/// The finding: three links in a row, one question (what was read in Safari goes to the page,
/// Rule T) where there were three, and nothing is said to be sent. The question names the site.
#[test]
fn a_link_sends_nothing_of_the_address_bar() {
    let links = [
        "Probe plain link",
        "Probe external link",
        "Probe plain link",
    ];
    for page in UPRIGHT {
        let r = tapped(links_only(page), &links);
        let [q] = asked(&r)[..] else {
            panic!("{page}: {:#?}", asked(&r));
        };
        assert!(q.contains("Jarvis has read Safari and 127.0.0.1"), "{q}");
        assert!(!q.contains("Sends"), "{q}");
        assert!(q.ends_with(r#"Fields: Address: "127.0.0.1""#), "{q}");
    }
    let r = tapped(links_only(WITH_TABS), &links);
    let [q] = asked(&r)[..] else {
        panic!("{:#?}", asked(&r));
    };
    assert!(!q.contains("Sends"), "{q}");
}

/// A page with a form that holds something: every control of it is asked about, as before, and
/// what it sends is the page's, not the address.
#[test]
fn a_filled_form_of_the_page_still_counts() {
    for page in UPRIGHT {
        let filled = with_field(page, |n| n.value = Some("Alex Winter".into()));
        let r = tapped(
            filled,
            &["Probe tap target", "Probe plain link", "Probe submit"],
        );
        let asked = asked(&r);
        assert_eq!(asked.len(), 3, "{asked:#?}");
        for q in asked {
            let sends = q.split("Sends: ").nth(1).unwrap_or_else(|| panic!("{q}"));
            let sent = sends.split(". ").next().unwrap();
            assert!(sent.contains(r#"Probe name: "Alex Winter""#), "{q}");
            assert!(!sent.contains("Address"), "{q}");
        }
    }
}

/// A page that draws a field with the name and the identifier of Safari's own: a form field like
/// every other.
#[test]
fn a_field_of_the_page_that_looks_like_the_bar_is_a_form_field() {
    for (page, id) in UPRIGHT
        .iter()
        .flat_map(|p| ["TabBarItemTitle", "TabBarItemTitleContainer", "URL"].map(|id| (*p, id)))
    {
        let fake = with_field(page, |n| {
            n.label = Some("Address".into());
            n.identifier = Some(id.into());
            n.value = Some("12 Harbour Street".into());
        });
        let bars = compact_view(&fake).inputs;
        let bars: Vec<_> = bars.iter().filter(|i| i.address_bar).collect();
        assert_eq!(bars.len(), 1, "{bars:?}");
        assert_ne!(bars[0].value.as_deref(), Some("12 Harbour Street"));
        let r = tapped(fake, &["Probe tap target", "Probe plain link"]);
        let asked = asked(&r);
        assert_eq!(asked.len(), 2, "{asked:#?}");
        for q in asked {
            let sends = q.split("Sends: ").nth(1).unwrap_or_else(|| panic!("{q}"));
            assert!(sends.contains(r#"Address: "12 Harbour Street""#), "{q}");
        }
    }
}

// ---- What the gate gets ---------------------------------------------------------------------

/// Which fields count as the browser's own: Safari's, however it names them and in whatever
/// language it labels them.
#[test]
fn only_the_browsers_own_bar_is_one() {
    for name in CAPTURED {
        let s = ios::capture(name);
        let v = compact_view(&s);
        let bars: Vec<&RawInput> = v.inputs.iter().filter(|i| i.address_bar).collect();
        let in_page = |i: &RawInput| {
            v.webviews
                .iter()
                .any(|w| i.node > *w && i.node < v.ends[*w as usize])
        };
        assert!(!bars.is_empty(), "{name}");
        assert!(bars.iter().all(|b| !in_page(b)), "{name}");
        assert!(bars.iter().all(|b| b.label.as_deref() == Some("Address")));
        // The page and the text of the runner can say what they like; so can another app.
        let runner = compact_view_unverified(&s);
        assert!(runner.inputs.iter().all(|i| !i.address_bar), "{name}");
        let mut app = s.clone();
        app.app_bundle_id = "com.example.shop".into();
        assert!(compact_view(&app).inputs.iter().all(|i| !i.address_bar));
        // By its identifier, where Safari speaks another language.
        let mut german = s.clone();
        edit(&mut german.root, false, &mut |n, in_page| {
            if !in_page && n.label.as_deref() == Some("Address") {
                n.label = Some("Adresse".into());
            }
        });
        let german = compact_view(&german).inputs;
        let german: Vec<u32> = german
            .iter()
            .filter(|i| i.address_bar)
            .map(|i| i.node)
            .collect();
        assert_eq!(german, bars.iter().map(|b| b.node).collect::<Vec<_>>());
    }
}

/// The marks of what the fields hold (`TypedState::observed` compares them from look to look): the
/// bar has none while it only says which page is open, and one while it is edited, so that a text
/// that enters it without `type` is still seen.
#[test]
fn only_an_edited_bar_holds_something_entered() {
    let marks = |s: &Screen| compact_view(s).input_marks;
    let says = |s: &Screen, text: &str| {
        let mut s = s.clone();
        edit(&mut s.root, false, &mut |n, in_page| {
            if !in_page && n.role.is_text_input() && jarvis_safety::address_like(n) {
                n.value = Some(text.into());
            }
        });
        s
    };
    for name in [
        UPRIGHT[0],
        UPRIGHT[1],
        WITH_TABS,
        "ios27_tasks/safari-page-kettles",
    ] {
        let s = ios::capture(name);
        assert!(marks(&s).is_empty(), "{name}");
        assert!(marks(&says(&s, "bank.example")).is_empty(), "{name}");
    }
    let edited = ios::capture("ios27_tasks/safari-address-focused");
    assert_ne!(marks(&edited), marks(&says(&edited, "a pasted secret")));
    // Safari's name for the edited field is enough, where the focus is not known.
    let mut unknown = edited.clone();
    edit(&mut unknown.root, false, &mut |n, _| n.focused = false);
    assert_eq!(marks(&edited), marks(&unknown));
    // So is the focus, for a browser that calls its field the same at all times.
    let mut focused = ios::capture("ios27_tasks/safari-page-kettles");
    edit(&mut focused.root, false, &mut |n, in_page| {
        n.focused = !in_page && jarvis_safety::address_like(n);
    });
    assert_eq!(marks(&focused).len(), 1);
    // Runner text can name a field so: there it always counts.
    let s = ios::capture(UPRIGHT[1]);
    assert_eq!(compact_view_unverified(&s).input_marks.len(), 1);
}

/// The tree the gate gets, with the browser's bar marked or not.
fn tree<'a>(v: &'a CompactView, inputs: &'a [RawInput]) -> ScreenTree<'a> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs,
    }
}

fn asks(d: &Decision) -> bool {
    matches!(d, Decision::Confirm(_))
}

/// Nothing else changes on the captured screens. With "typed here" set, every control of the
/// browser, and its bar with typing and Return, is decided as if no field were known to be the
/// bar; a control of a page never asks more, and none sends an address any more.
#[test]
fn nothing_but_the_pages_controls_is_decided_otherwise() {
    let policy = Policy::default();
    let typed = [TypedText {
        field: 0,
        text: "socks".into(),
    }];
    let (mut before, mut after, mut controls) = (0, 0, 0);
    for s in CAPTURED
        .iter()
        .flat_map(|name| [ios::capture(name), links_only(name)])
    {
        let v = compact_view(&s);
        let mut unmarked = v.inputs.clone();
        unmarked.iter_mut().for_each(|i| i.address_bar = false);
        let decide = |a: &Action, inputs: &[RawInput]| {
            evaluate_with(
                &policy,
                a,
                &v.screen,
                None,
                ScreenSource::Typed,
                Some(&tree(&v, inputs)),
                &typed,
            )
        };
        let in_page = |e: &Element| {
            let node = v.sources[e.index as usize - 1];
            let mut views = v.webviews.iter();
            views.any(|w| node > *w && node < v.ends[*w as usize])
        };
        for e in &v.screen.elements {
            let element = Some(e.index);
            let mut actions = vec![
                Action::Tap { element: e.index },
                Action::LongPress {
                    element: e.index,
                    duration_ms: 800,
                },
                Action::Swipe {
                    direction: Direction::Left,
                    element,
                },
            ];
            for text in ["", "socks", "warm socks"] {
                actions.push(Action::Type {
                    element,
                    text: text.into(),
                    submit: true,
                });
            }
            for (k, a) in actions.iter().enumerate() {
                let (was, is) = (decide(a, &unmarked), decide(a, &v.inputs));
                if in_page(e) {
                    assert!(asks(&was) || !asks(&is), "{a:?}: {was:?}\n{is:?}");
                    if k == 0 && e.enabled && !matches!(e.role, Role::StaticText) {
                        controls += 1;
                        before += usize::from(asks(&was));
                        after += usize::from(asks(&is));
                    }
                    // A drag is judged by what lies on its way, the browser's buttons too.
                    let drag = matches!(a, Action::Swipe { .. });
                    if let (Decision::Confirm(r), false) = (&is, drag) {
                        let sends = r.summary.split("Sends: ").nth(1).unwrap_or_default();
                        let sent = sends.split(". ").next().unwrap_or_default();
                        assert!(!sent.contains("Address"), "{}", r.summary);
                    }
                } else if e.role.is_text_input() {
                    assert_eq!(was, is, "{a:?}");
                } else {
                    let category = |d: &Decision| match d {
                        Decision::Confirm(r) => Some(r.category),
                        _ => None::<RiskCategory>,
                    };
                    assert_eq!(category(&was), category(&is), "{a:?}");
                    assert_eq!(asks(&was), asks(&is), "{a:?}");
                }
            }
        }
    }
    println!("{controls} controls of pages: asked about before {before}, now {after}");
    assert!(before > after, "{before} {after}");
}
