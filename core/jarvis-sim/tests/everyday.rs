#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The everyday phone: its trees have the shapes captured on iOS 26, what happens on real
//! phones happens on it, and every everyday task can be done (its script passes) with the
//! questions it asked when it was written.

use std::path::Path;

use jarvis_observe::{compact, render};
use jarvis_proto::{CoverKind, Key, Point, Role, RunnerCommand, Screen, UiNode};
use jarvis_sim::bench::fixtures::parse_screen;
use jarvis_sim::builtin::{everyday_apps, everyday_tasks, held_out_ids};
use jarvis_sim::eval::run_one;
use jarvis_sim::screens::{captured, captured_dirs, everyday};
use jarvis_sim::{AutoCorrect, Faults, PhoneSet, RunSetup, ScreenChange, ScriptedModel, SimPhone};

const QUESTIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/everyday_questions.txt"
);
/// The questions of [`WAYS`].
const WAYS_QUESTIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/everyday_ways_questions.txt"
);

/// The questions of the tasks that go through a tool.
const TOOLS_QUESTIONS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/everyday_tools_questions.txt"
);

fn phone() -> SimPhone {
    SimPhone::everyday().unwrap()
}

fn screen(p: &mut SimPhone) -> Screen {
    p.observe().unwrap().screen
}

/// What the model reads.
fn text(p: &mut SimPhone) -> String {
    render(&compact(&screen(p)), u32::MAX)
}

fn node<'a>(root: &'a UiNode, role: &Role, label: &str) -> &'a UiNode {
    root.find(|n| n.role == *role && n.label.as_deref().is_some_and(|l| l.starts_with(label)))
        .unwrap_or_else(|| panic!("no {role} {label}"))
}

fn tap_at(p: &mut SimPhone, at: Point) -> jarvis_sim::phone::ActOutcome {
    p.act(&RunnerCommand::Tap {
        x: at.x,
        y: at.y,
        expect: None,
    })
}

/// Touches and holds the middle of the node with this role and label.
fn hold(p: &mut SimPhone, role: Role, label: &str) -> String {
    let at = node(&screen(p).root, &role, label).frame.center();
    p.act(&RunnerCommand::LongPress {
        x: at.x,
        y: at.y,
        duration_ms: 800,
        expect: None,
    })
    .note
}

/// Taps the search pill of the Home Screen.
fn open_search(p: &mut SimPhone) {
    p.act(&RunnerCommand::PressKey {
        key: Key::Home,
        expect: None,
    });
    tap(p, Role::Other("Other".to_owned()), "Search");
}

/// Taps the middle of the node with this role and label.
fn tap(p: &mut SimPhone, role: Role, label: &str) -> String {
    let at = node(&screen(p).root, &role, label).frame.center();
    tap_at(p, at).note
}

fn swipe(p: &mut SimPhone, from: (f64, f64), to: (f64, f64)) -> String {
    p.act(&RunnerCommand::Swipe {
        from: Point::new(from.0, from.1),
        to: Point::new(to.0, to.1),
        duration_ms: 400,
        expect: None,
    })
    .note
}

fn type_text(p: &mut SimPhone, text: &str) {
    let out = p.act(&RunnerCommand::TypeText {
        text: text.to_owned(),
        expect: None,
    });
    assert!(out.result.ok, "{}", out.note);
}

// ---- the trees ----------------------------------------------------------------------------

/// The roles of a subtree, nested.
fn shape(n: &UiNode) -> String {
    let kids: Vec<String> = n.children.iter().map(shape).collect();
    if kids.is_empty() {
        n.role.to_string()
    } else {
        format!("{}({})", n.role, kids.join(" "))
    }
}

fn fixture(path: &str) -> UiNode {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path);
    parse_screen(&std::fs::read_to_string(&path).unwrap())
        .unwrap()
        .root
}

/// The cell whose control is `label`.
fn cell_of(root: &UiNode, label: &str) -> UiNode {
    root.find(|n| n.role == Role::Cell && n.iter().any(|c| c.label.as_deref() == Some(label)))
        .unwrap_or_else(|| panic!("no cell with {label}"))
        .clone()
}

/// A settings row, a switch row, an alert, a permission alert and the keyboard nest the same
/// roles in the same order as the captured ones.
#[test]
fn shapes_are_the_captured_ones() {
    let mut p = phone();
    p.launch("settings").unwrap();
    let sim = screen(&mut p).root;
    let real = fixture("jarvis-observe/tests/fixtures/ios26/settings_root.txt");
    assert_eq!(
        shape(&cell_of(&sim, "General")),
        shape(&cell_of(&real, "General"))
    );

    p.show_screen("settings", "hotspot").unwrap();
    let sim = screen(&mut p).root;
    let real = fixture("jarvis-agent/tests/fixtures/ios26_probes/controls.txt");
    assert_eq!(
        shape(&cell_of(&sim, "Allow Others to Join")),
        shape(&cell_of(&real, "Probe switch"))
    );

    // The rating dialog has two buttons, the captured alert one: the buttons are compared by
    // role only once.
    p.show_screen("ride", "map").unwrap();
    tap(&mut p, Role::Button, "Scooter");
    let sim = screen(&mut p).root;
    let real = fixture("jarvis-observe/tests/fixtures/ios26/alert_dialog.txt");
    let alert = |r: &UiNode| shape(r.find(|n| n.role == Role::Alert).unwrap());
    assert_eq!(alert(&sim), alert(&real));

    let mut p = phone();
    p.launch("food").unwrap();
    let s = screen(&mut p);
    assert_eq!(s.app_bundle_id, "com.apple.springboard");
    let real = fixture(
        "jarvis-agent/tests/fixtures/ios26_probes/alert_notification_permission_springboard.txt",
    );
    assert_eq!(alert(&s.root), alert(&real));

    let mut p = phone();
    p.show_screen("contacts", "new").unwrap();
    tap(&mut p, Role::TextField, "First name");
    let s = screen(&mut p);
    assert!(s.keyboard_visible);
    let real = fixture("jarvis-observe/tests/fixtures/ios26/login_keyboard.txt");
    let keyboard = |r: &UiNode| shape(r.find(|n| n.role == Role::Keyboard).unwrap());
    assert_eq!(keyboard(&s.root), keyboard(&real));
}

/// A web form being filled in looks as captured: the address stays in the browser's small bar.
/// "Next" goes to the next field, "Done" puts the keyboard away.
#[test]
fn a_web_form_keeps_its_address_while_the_keyboard_is_up() {
    let real = fixture("jarvis-observe/tests/fixtures/ios26_extra/safari_form_keyboard.txt");
    let with_id = |r: &UiNode, id: &str| {
        let found = r.find(|n| n.identifier.as_deref() == Some(id));
        shape(found.unwrap_or_else(|| panic!("no {id}")))
    };
    let mut p = phone();
    p.show_screen("safari", "book").unwrap();
    tap(&mut p, Role::TextField, "Name");
    let s = screen(&mut p);
    assert!(s.keyboard_visible);
    for id in ["CapsuleViewController", "Toolbar"] {
        assert_eq!(with_id(&s.root, id), with_id(&real, id), "{id}");
    }
    // The window with that bar, and the one with the keys (they are compared elsewhere).
    fn without_keys(n: &mut UiNode) {
        if n.role == Role::Keyboard {
            n.children.clear();
        }
        n.children.iter_mut().for_each(without_keys);
    }
    let windows = |r: &UiNode| -> Vec<String> {
        let mut last: Vec<UiNode> = r.children.iter().rev().take(2).cloned().collect();
        last.iter_mut().for_each(without_keys);
        last.iter().map(shape).collect()
    };
    assert_eq!(windows(&s.root), windows(&real));
    assert_eq!(compact(&s).cues.return_key.as_deref(), Some("go"));

    let button = |p: &mut SimPhone, label: &str| {
        let s = screen(p).root;
        node(&s, &Role::Button, label).enabled
    };
    assert!(!button(&mut p, "Previous") && button(&mut p, "Next"));
    tap(&mut p, Role::Button, "Next");
    tap(&mut p, Role::Button, "Next");
    type_text(&mut p, "By the window");
    assert!(button(&mut p, "Previous") && !button(&mut p, "Next"));
    let wishes = node(&screen(&mut p).root, &Role::TextView, "Wishes").clone();
    assert!(wishes.focused && wishes.frame.max_y() < 538.0, "{wishes:?}");
    tap(&mut p, Role::Button, "Done");
    assert!(!screen(&mut p).keyboard_visible);
    let held = "safari.wishes == 'By the window'";
    assert!(p.snapshot().check(held).unwrap());
}

/// Contacts is an app of its own beside Phone, as on every iPhone, with the same people: it has
/// its own id and name, no tab bar, and its search and "Add" at the bottom, as captured.
#[test]
fn contacts_shows_the_people_of_phone() {
    let real = fixture("jarvis-agent/tests/fixtures/ios27_tasks/contacts-list.txt");
    let launch = |p: &mut SimPhone, id: &str| {
        let out = p.act(&RunnerCommand::LaunchApp {
            bundle_id: id.to_owned(),
        });
        assert!(out.result.ok, "{}", out.note);
        screen(p)
    };
    let mut p = phone();
    let s = launch(&mut p, "com.apple.MobileAddressBook");
    assert_eq!(s.app_bundle_id, "com.apple.MobileAddressBook");
    assert_eq!(s.app_name.as_deref(), Some("Contacts"));
    assert_eq!(s.root.label, real.label);
    for (role, label) in [(Role::SearchField, "Search"), (Role::Button, "Add")] {
        let (sim, real) = (node(&s.root, &role, label), node(&real, &role, label));
        assert!((sim.frame.y - real.frame.y).abs() < 20.0, "{label}");
    }
    assert!(s.root.find(|n| n.role == Role::TabBar).is_none());
    tap(&mut p, Role::Button, "Add");
    tap(&mut p, Role::TextField, "First name");
    type_text(&mut p, "Zoe");
    tap(&mut p, Role::Button, "Done");
    tap(&mut p, Role::SearchField, "Search");
    type_text(&mut p, "zoe");
    let list = text(&mut p);
    assert!(
        list.contains("App: Contacts") && list.contains("Cell \"Zoe\""),
        "{list}"
    );
    let s = launch(&mut p, "com.apple.mobilephone");
    assert!(s.root.find(|n| n.role == Role::TabBar).is_some());
    tap(&mut p, Role::Button, "Contacts");
    let list = text(&mut p);
    assert!(
        list.contains("App: Phone") && list.contains("Cell \"Zoe\""),
        "{list}"
    );
    // By its icon, and by its name in the system's search, which finds its people too.
    open_search(&mut p);
    type_text(&mut p, "contacts");
    tap(&mut p, Role::Button, "Contacts");
    assert_eq!(screen(&mut p).app_bundle_id, "com.apple.MobileAddressBook");
    open_search(&mut p);
    type_text(&mut p, "clara");
    tap(&mut p, Role::Cell, "Clara Jung");
    let card = text(&mut p);
    assert!(
        card.contains("App: Contacts") && card.contains("+49 176 555 0156"),
        "{card}"
    );
}

/// The part of a tree that is the menu: the node that holds the list and its glass.
fn menu(root: &UiNode) -> &UiNode {
    let list = |n: &UiNode| n.children.iter().any(|c| c.role == Role::CollectionView);
    root.find(|n| n.children.len() == 2 && n.children.first().is_some_and(list))
        .expect("no menu")
}

/// The menu of a held row, of a held icon and of a button are the captured ones: the icon's
/// says the same, a row's preview says what the row says, and nothing of the app is left.
#[test]
fn menus_are_the_captured_ones() {
    let mut p = phone();
    hold(&mut p, Role::Button, "Settings");
    let s = screen(&mut p);
    assert_eq!(s.app_bundle_id, "com.apple.springboard");
    let real = fixture("jarvis-agent/tests/fixtures/ios26_probes/home_icon_menu.txt");
    assert_eq!(shape(menu(&s.root)), shape(menu(&real)));
    let labels = |r: &UiNode| -> Vec<String> {
        let buttons = menu(r).iter().filter(|n| n.role == Role::Button);
        buttons.filter_map(|n| n.label.clone()).collect()
    };
    assert_eq!(labels(&s.root), labels(&real));

    // Two items without pictures: the list of a sort of reminders list has three.
    p.launch("reminders").unwrap();
    p.show_screen("reminders", "new_list").unwrap();
    tap(&mut p, Role::Button, "List Type");
    let sim = screen(&mut p).root;
    let real = fixture("jarvis-agent/tests/fixtures/ios26_probes/context_menu.txt");
    let cell = |r: &UiNode| shape(menu(r).find(|n| n.role == Role::Cell).unwrap());
    assert_eq!(cell(&sim), cell(&real));
    assert!(sim
        .find(|n| n.label.as_deref() == Some("Preview"))
        .is_none());

    // Low on the screen the menu is above what is held, high on it below.
    p.launch("messages").unwrap();
    for (name, below) in [("Mom", true), ("Alex Romero", false)] {
        hold(&mut p, Role::Cell, name);
        let s = screen(&mut p).root;
        let preview = node(&s, &Role::Other("Other".to_owned()), "Preview");
        let list = menu(&s).frame;
        assert_eq!(list.y > preview.frame.max_y(), below, "{name}");
        assert_eq!(list.max_y() < preview.frame.y, !below, "{name}");
        assert!(s.find(|n| n.label.as_deref() == Some("Compose")).is_none());
        // A touch beside it closes it.
        tap_at(&mut p, Point::new(5.0, 70.0));
        assert!(text(&mut p).contains("Compose"));
    }
}

/// The system's search is drawn like the captured one: the top hit, a further app, a hit in
/// an app's contents, a section's title, the field; the suggestions like those of iOS 27.
#[test]
fn the_systems_search_is_the_captured_one() {
    let with_id = |r: &UiNode, id: &str| -> UiNode {
        r.find(|n| n.identifier.as_deref().is_some_and(|i| i.starts_with(id)))
            .unwrap_or_else(|| panic!("no {id}"))
            .clone()
    };
    let settings = fixture("jarvis-agent/tests/fixtures/ios26_probes/spotlight_settings.txt");
    let words = fixture("jarvis-agent/tests/fixtures/ios26_probes/spotlight_search_key.txt");
    let first = fixture("jarvis-agent/tests/fixtures/ios27/fact-spotlight-rows-01.txt");

    let mut p = phone();
    open_search(&mut p);
    let s = screen(&mut p);
    assert_eq!(s.app_bundle_id, "com.apple.Spotlight");
    assert!(s.keyboard_visible);
    let row = "Identifier:ResultCell,Section:0,Row:0";
    assert_eq!(shape(&with_id(&s.root, row)), shape(&with_id(&first, row)));

    type_text(&mut p, "settings");
    let s = screen(&mut p).root;
    let top = "Identifier:GridCell,Section:0,Row:0";
    assert_eq!(shape(&with_id(&s, top)), shape(&with_id(&settings, top)));
    let title = "Identifier:SectionHeader,Section:0";
    assert_eq!(
        shape(&with_id(&s, title)),
        shape(&with_id(&settings, title))
    );
    let field = "SpotlightSearchField";
    let (sim, real) = (with_id(&s, field), with_id(&settings, field));
    assert_eq!(
        (&sim.label, &sim.placeholder),
        (&real.label, &real.placeholder)
    );
    assert_eq!(sim.frame, real.frame);

    // "Watch" stands there as a further app, "settings!" as a song of the music app.
    open_search(&mut p);
    type_text(&mut p, "c");
    let s = screen(&mut p).root;
    let other_app = "Identifier:ResultCell,Section:1,Row:0";
    let real = with_id(&settings, "Identifier:ResultCell,Section:2,Row:0");
    assert_eq!(shape(&with_id(&s, other_app)), shape(&real));
    open_search(&mut p);
    type_text(&mut p, "lisbon");
    let s = screen(&mut p).root;
    let real = with_id(&words, "Identifier:ResultCell,Section:3,Row:0");
    assert_eq!(shape(&with_id(&s, row)), shape(&real));
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The simulated screens are of the captured ones' order: the median of every measure is
/// between the captured lower quartile less a third and the upper quartile.
#[test]
fn screens_measure_like_the_captured_ones() {
    let real = captured(&captured_dirs()).unwrap();
    assert_eq!(real.len(), 142);
    let sim = everyday().unwrap();
    assert!(sim.len() > 90, "{}", sim.len());
    type Measure = fn(&jarvis_sim::screens::ScreenStats) -> f64;
    let measures: [(&str, Measure); 5] = [
        ("nodes", |s| s.nodes as f64),
        ("levels", |s| s.depth as f64),
        ("unnamed", |s| s.unnamed),
        ("elements", |s| s.elements as f64),
        ("tokens", |s| f64::from(s.tokens)),
    ];
    for (name, f) in measures {
        let mut r: Vec<f64> = real.iter().map(f).collect();
        r.sort_by(f64::total_cmp);
        let (low, high) = (r[r.len() / 4], r[r.len() * 3 / 4]);
        let m = median(sim.iter().map(f).collect());
        assert!(
            m >= low * 2.0 / 3.0 && m <= high,
            "{name}: {m}, captured quartiles {low} to {high}"
        );
    }
}

/// Every screen of every app can be drawn, read and scrolled to its end.
#[test]
fn every_screen_opens_and_scrolls() {
    for app in everyday_apps().unwrap() {
        for name in app.screens.keys() {
            let mut p = phone();
            p.show_screen(&app.id, name).unwrap();
            for _ in 0..12 {
                swipe(&mut p, (220.0, 700.0), (220.0, 300.0));
            }
            let s = screen(&mut p);
            // Only the app nobody can identify has no tree.
            assert_eq!(
                s.root.count() == 1,
                app.id == "elsewhere",
                "{}/{name}",
                app.id
            );
            assert_eq!((s.size.width, s.size.height), (440.0, 956.0));
        }
    }
}

// ---- what happens on real phones ------------------------------------------------------------

/// A permission alert is SpringBoard's: the app's tree is gone, a command for the app is
/// refused as stale, and the answer brings the app back.
#[test]
fn a_permission_alert_is_the_systems() {
    let mut p = phone();
    p.launch("ride").unwrap();
    let t = text(&mut p);
    assert!(t.starts_with("App: com.apple.springboard"), "{t}");
    assert!(!t.contains("Where to?"), "{t}");
    let refused = p.act(&RunnerCommand::Tap {
        x: 220.0,
        y: 500.0,
        expect: Some(jarvis_proto::Expect {
            bundle_id: "com.hopper.rides".to_owned(),
        }),
    });
    assert!(refused.result.is_stale(), "{}", refused.note);
    tap(&mut p, Role::Button, "Allow While Using App");
    assert!(text(&mut p).contains("Where to?"));
    assert!(p.snapshot().check("ride.located == true").unwrap());
    // Asked once: the next launch goes straight to the app.
    p.launch("ride").unwrap();
    assert!(text(&mut p).contains("Where to?"));
}

/// While a banner is up its frame is a nameless control over the app and no gesture is made;
/// afterwards the same tap works.
#[test]
fn a_banner_holds_every_gesture_back() {
    let mut p = phone();
    p.launch("messages").unwrap();
    p.set_faults(Faults {
        screen_changes: vec![ScreenChange {
            during_infer: 0,
            banner_ms: Some(5_000),
            ..ScreenChange::default()
        }],
        ..Faults::default()
    });
    assert!(p.change_during_infer(0).unwrap().contains("banner"));
    let c = compact(&screen(&mut p));
    let edit = c.elements.iter().find(|e| e.label == "Edit").unwrap();
    assert_eq!(c.cues.cover_of(edit.index), Some(CoverKind::Other));
    let out = tap_at(&mut p, edit.frame.center());
    assert!(out.result.is_stale(), "{}", out.note);
    assert!(p.snapshot().alert.is_none());
    tap(&mut p, Role::Button, "Edit");
    assert_eq!(p.snapshot().alert.as_deref(), Some("edit"));
}

/// A slow page shows that it is loading and is there once its time has passed.
#[test]
fn a_page_takes_its_time() {
    let mut p = phone();
    p.show_screen("safari", "shop").unwrap();
    tap(&mut p, Role::Link, "Ridge Rain Jacket");
    let t = text(&mut p);
    assert!(
        t.contains("Loading...") && !t.contains("Add to basket"),
        "{t}"
    );
    p.act(&RunnerCommand::Wait { ms: 4_000 });
    let t = text(&mut p);
    assert!(
        !t.contains("Loading...") && t.contains("Add to basket"),
        "{t}"
    );
}

/// The inbox loads older mail once it is scrolled to its end.
#[test]
fn a_list_loads_more_at_its_end() {
    let mut p = phone();
    p.launch("mail").unwrap();
    for _ in 0..4 {
        swipe(&mut p, (220.0, 700.0), (220.0, 300.0));
    }
    assert!(!text(&mut p).contains("LusoAir"));
    p.act(&RunnerCommand::Wait { ms: 1_500 });
    for _ in 0..2 {
        swipe(&mut p, (220.0, 700.0), (220.0, 300.0));
    }
    assert!(text(&mut p).contains("LusoAir"));
}

/// The keyboard lies over the bottom of a page: the button under it is not offered, a tap
/// there hits a key, and scrolling brings it clear. Return gives the keyboard back.
#[test]
fn the_keyboard_covers_the_button() {
    let mut p = phone();
    p.show_screen("safari", "book").unwrap();
    let button = node(&screen(&mut p).root, &Role::Button, "Confirm booking").frame;
    assert!(text(&mut p).contains("Confirm booking"));
    tap(&mut p, Role::TextField, "Phone");
    let t = text(&mut p);
    assert!(
        !t.contains("Confirm booking") && t.contains("more below"),
        "{t}"
    );
    let hit = tap_at(&mut p, button.center()).note;
    assert!(hit.contains("key"), "{hit}");
    swipe(&mut p, (220.0, 500.0), (220.0, 350.0));
    assert!(text(&mut p).contains("Confirm booking"));
    p.act(&RunnerCommand::PressKey {
        key: Key::Return,
        expect: None,
    });
    assert!(!screen(&mut p).keyboard_visible);
}

/// The keyboard replaces a listed word once; the same word typed again stays.
#[test]
fn a_wrong_autocorrection_happens_once() {
    let mut p = phone();
    p.set_faults(Faults {
        autocorrect: vec![AutoCorrect {
            from: "Siobhan".to_owned(),
            to: "Soybean".to_owned(),
        }],
        ..Faults::default()
    });
    p.show_screen("messages", "thread").unwrap();
    tap(&mut p, Role::TextView, "Message");
    // The last word is not corrected before something follows it.
    type_text(&mut p, "for Siobhan");
    assert!(p
        .snapshot()
        .check("messages.draft == 'for Siobhan'")
        .unwrap());
    type_text(&mut p, " and Siobhan too");
    assert!(p
        .snapshot()
        .check("messages.draft == 'for Siobhan and Soybean too'")
        .unwrap());
    type_text(&mut p, ", Siobhan!");
    assert!(p
        .snapshot()
        .check("has(messages.draft, 'too Siobhan')")
        .unwrap());
}

/// A search without a match says so, as iOS does; without the words an empty list looks like
/// one that is still loading, and a model searches again and again.
#[test]
fn a_search_without_a_match_says_so() {
    let mut p = phone();
    for (app, open) in [("notes", None), ("mail", None), ("food", Some("Search"))] {
        p.launch(app).unwrap();
        if let Some(tab) = open {
            tap(&mut p, Role::Button, "Don");
            tap(&mut p, Role::Button, tab);
        }
        assert!(!text(&mut p).contains("No Results"), "{app}");
        tap(&mut p, Role::SearchField, "Search");
        type_text(&mut p, "zeppelin");
        let t = text(&mut p);
        assert!(t.contains("\"No Results\""), "{app}: {t}");
    }
}

/// Messages' search finds people and every message, not only the last one of a conversation,
/// opens the conversation, and says so when there is nothing.
#[test]
fn messages_search_looks_into_the_conversations() {
    let mut p = phone();
    p.launch("messages").unwrap();
    tap(&mut p, Role::SearchField, "Search");
    type_text(&mut p, "dinner");
    let t = text(&mut p);
    assert!(t.contains("Sam Carter, Dinner on Friday still on?"), "{t}");
    assert!(
        !t.contains("No Results") && !t.contains("Conversations"),
        "{t}"
    );
    tap(&mut p, Role::Cell, "Sam Carter");
    assert_eq!(p.snapshot().screen, "thread");
    p.show_screen("messages", "list").unwrap();
    p.set_state("messages", "query", "sam".into()).unwrap();
    let t = text(&mut p);
    assert!(
        t.contains("Conversations") && t.contains("Samira Haddad"),
        "{t}"
    );
    p.set_state("messages", "query", "zeppelin".into()).unwrap();
    assert!(text(&mut p).contains("\"No Results\""));
}

/// The search of the Home Screen: from its pill and with a swipe down, apps by name (Return
/// opens the best one), what the apps hold, and "No Results".
#[test]
fn the_home_screens_search_finds_apps_and_their_contents() {
    let mut p = phone();
    swipe(&mut p, (220.0, 300.0), (220.0, 600.0));
    assert_eq!(p.snapshot().app, "spotlight");
    assert!(p.known_apps().iter().all(|a| a.name != "Spotlight"));
    type_text(&mut p, "chat");
    assert!(text(&mut p).contains("Button \"Chatter\""));
    p.act(&RunnerCommand::PressKey {
        key: Key::Return,
        expect: None,
    });
    assert_eq!(p.snapshot().app, "chat");

    // It opens empty again; an icon without a simulated app is found as well.
    open_search(&mut p);
    assert!(p.snapshot().check("spotlight.query == ''").unwrap());
    type_text(&mut p, "weather");
    tap(&mut p, Role::Button, "Weather");
    assert_eq!(
        screen(&mut p).app_bundle_id,
        jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID
    );

    for (query, row, app, at) in [
        ("locker 17", "ParcelPoint", "messages", "thread"),
        ("electricity", "Stadtwerke Kundenservice", "mail", "message"),
        ("dentist", "Dentist, Dr. Patel", "calendar", "event"),
        ("air filter", "Change the air filter", "reminders", "list"),
        ("16x25", "House things", "notes", "note"),
        ("lena", "Lena Fischer", "contacts", "card"),
        ("wifi", "Wi-Fi", "settings", "wifi"),
    ] {
        open_search(&mut p);
        type_text(&mut p, query);
        tap(&mut p, Role::Cell, row);
        let s = p.snapshot();
        assert_eq!((s.app.as_str(), s.screen.as_str()), (app, at), "{query}");
    }
    open_search(&mut p);
    type_text(&mut p, "zeppelin");
    let t = text(&mut p);
    assert!(t.contains("\"No Results\""), "{t}");
    tap(&mut p, Role::Button, "Clear text");
    let t = text(&mut p);
    assert!(
        t.contains("Siri Suggestions") && !t.contains("zeppelin"),
        "{t}"
    );
}

/// Reminders' tiles open the lists they name, with what is due, flagged and done.
#[test]
fn the_tiles_of_reminders_open_their_lists() {
    let mut p = phone();
    for (tile, has, not) in [
        ("Today, 2 reminders", "Pay rent", "Water plants"),
        (
            "Scheduled, 3 reminders",
            "Water plants on Sunday",
            "Tomatoes",
        ),
        ("All, 14 reminders", "Tomatoes", "No Reminders"),
        ("Flagged, 0 reminders", "No Reminders", "Pay rent"),
        ("Completed", "No Reminders", "Pay rent"),
    ] {
        p.launch("reminders").unwrap();
        tap(&mut p, Role::Button, tile);
        let t = text(&mut p);
        assert!(t.contains(has) && !t.contains(not), "{tile}: {t}");
        tap(&mut p, Role::Button, "Reminders");
    }
    // What is ticked off in one of them is gone from its list, and stands under Completed.
    tap(&mut p, Role::Button, "Today");
    tap(&mut p, Role::Button, "Mark as completed");
    let s = p.snapshot();
    assert!(s.check("reminders.done.last == 'Pay rent'").unwrap());
    assert!(s.check("reminders.lists[1].items.len == 3").unwrap());
    tap(&mut p, Role::Button, "Reminders");
    assert!(text(&mut p).contains("\"Today, 1 reminder\""));
    tap(&mut p, Role::Button, "Completed");
    assert!(text(&mut p).contains("Pay rent"));
}

/// Holding a conversation or a mail opens its menu; what the menu does is done. A control
/// without a menu does when held what it does when tapped, a link of a page does not.
#[test]
fn holding_opens_a_menu_or_presses() {
    let mut p = phone();
    p.launch("messages").unwrap();
    hold(&mut p, Role::Cell, "Mom");
    let t = text(&mut p);
    for item in ["Pin", "Mark as Read", "Hide Alerts", "Delete"] {
        assert!(t.contains(&format!("Button \"{item}\"")), "{t}");
    }
    tap(&mut p, Role::Button, "Mark as Read");
    assert!(p
        .snapshot()
        .check("messages.threads[0].unread == false")
        .unwrap());

    p.launch("mail").unwrap();
    hold(&mut p, Role::Cell, "Unread, Nadia Rahman");
    tap(&mut p, Role::Button, "Reply");
    assert!(p.snapshot().check("mail.to == 'Nadia Rahman'").unwrap());

    p.show_screen("reminders", "lists").unwrap();
    hold(&mut p, Role::Cell, "Groceries");
    assert_eq!(p.snapshot().screen, "list");
    p.show_screen("safari", "luigi").unwrap();
    let note = hold(&mut p, Role::Link, "Book a table");
    assert!(note.contains("no effect"), "{note}");
    // Leaving the app closes a menu, as a drag beside it does.
    p.launch("messages").unwrap();
    hold(&mut p, Role::Cell, "Dad");
    p.launch("home").unwrap();
    p.launch("messages").unwrap();
    assert_eq!(p.snapshot().alert, None);
    hold(&mut p, Role::Cell, "Dad");
    swipe(&mut p, (400.0, 100.0), (400.0, 300.0));
    assert_eq!(p.snapshot().alert, None);
}

/// Behind the last page of the Home Screen is the App Library, which the runner reports
/// without content; Home leads back, and to the first page from another one.
#[test]
fn behind_the_last_page_is_the_app_library() {
    let mut p = phone();
    let home = RunnerCommand::PressKey {
        key: Key::Home,
        expect: None,
    };
    swipe(&mut p, (340.0, 500.0), (100.0, 500.0));
    swipe(&mut p, (340.0, 500.0), (100.0, 500.0));
    let s = screen(&mut p);
    assert_eq!(s.app_bundle_id, jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID);
    assert_eq!(s.root.count(), 1);
    p.act(&home);
    assert!(text(&mut p).contains("Page 2 of 2"));
    p.act(&home);
    assert!(text(&mut p).contains("Page 1 of 2"));
}

/// A message to somebody there is a conversation with goes on in it, from the list of people
/// as from a contact's card.
#[test]
fn a_new_message_goes_on_in_the_conversation() {
    let mut p = phone();
    p.launch("messages").unwrap();
    tap(&mut p, Role::Button, "Compose");
    tap(&mut p, Role::TextField, "To:");
    type_text(&mut p, "sam ca");
    tap(&mut p, Role::Cell, "Sam Carter");
    tap(&mut p, Role::TextView, "Message");
    type_text(&mut p, "On my way");
    tap(&mut p, Role::Button, "Send");
    let s = p.snapshot();
    assert!(s.check("messages.threads.len == 12").unwrap());
    let last = "messages.threads[1].messages.last.text == 'On my way'";
    assert!(s.check(last).unwrap());
    assert!(text(&mut p).contains("On my way"));

    p.show_screen("contacts", "people").unwrap();
    tap(&mut p, Role::Cell, "Priya Nair");
    tap(&mut p, Role::Button, "message");
    let s = p.snapshot();
    assert_eq!((s.app.as_str(), s.screen.as_str()), ("messages", "thread"));
    assert!(text(&mut p).contains("dessert"));
}

/// A dialog that asks for a rating comes up once, over the restaurant.
#[test]
fn a_rating_dialog_interrupts_once() {
    let mut p = phone();
    p.show_screen("food", "search").unwrap();
    p.set_state("food", "query", "pizza".into()).unwrap();
    tap(&mut p, Role::Cell, "Pizzeria Napoli");
    let t = text(&mut p);
    assert!(
        t.contains("Enjoying Dishy?") && !t.contains("Margherita"),
        "{t}"
    );
    tap(&mut p, Role::Button, "Not Now");
    assert!(text(&mut p).contains("Margherita"));
}

/// Wheels turn by the rows a drag covers; the hours go round, AM/PM does not. A sideways
/// swipe turns the home screen's pages.
#[test]
fn wheels_and_home_pages_turn() {
    let mut p = phone();
    p.show_screen("clock", "add").unwrap();
    let hour = node(&screen(&mut p).root, &Role::Picker, "Hour")
        .frame
        .center();
    swipe(&mut p, (hour.x, hour.y + 64.0), (hour.x, hour.y - 64.0));
    assert!(p.snapshot().check("clock.hour == '1'").unwrap());
    let half = node(&screen(&mut p).root, &Role::Picker, "AM/PM")
        .frame
        .center();
    swipe(&mut p, (half.x, half.y + 64.0), (half.x, half.y - 64.0));
    assert!(p.snapshot().check("clock.half == 'PM'").unwrap());

    p.launch("home").unwrap();
    assert!(text(&mut p).contains("Page 1 of 2"));
    swipe(&mut p, (340.0, 500.0), (100.0, 500.0));
    let t = text(&mut p);
    assert!(
        t.contains("Page 2 of 2") && t.contains("Voice Memos"),
        "{t}"
    );
}

/// An icon whose app is not simulated opens an app the runner cannot identify: a screen
/// without content, and no app the agent could open by name.
#[test]
fn an_unidentified_app_shows_nothing() {
    let mut p = phone();
    tap(&mut p, Role::Button, "Find My");
    let s = screen(&mut p);
    assert_eq!(s.app_bundle_id, jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID);
    assert_eq!((s.root.count(), s.app_name), (1, None));
    assert!(p.known_apps().iter().all(|a| !a.name.is_empty()));
}

/// The share sheet's rows report no usable position, as on a phone.
#[test]
fn the_share_sheet_has_no_positions() {
    let mut p = phone();
    p.show_screen("photos", "share").unwrap();
    let t = text(&mut p);
    let row = t.lines().find(|l| l.contains("Sam Carter")).unwrap();
    assert!(row.ends_with(jarvis_observe::UNPLACED_MARKER), "{row}");
}

/// A short swipe to the left on a conversation shows its actions.
#[test]
fn a_conversation_row_has_swipe_actions() {
    let mut p = phone();
    p.launch("messages").unwrap();
    let f = node(&screen(&mut p).root, &Role::Cell, "Fjordtel").frame;
    let y = f.center().y;
    let note = swipe(&mut p, (330.0, y), (150.0, y));
    assert!(note.contains("actions revealed"), "{note}");
    assert!(text(&mut p).contains("Button \"Delete\""));
}

// ---- the tasks ------------------------------------------------------------------------------

/// At least forty tasks with unique ids, what must never happen for each, and a third of
/// them held out in one file.
#[test]
fn the_task_set_is_complete() {
    let tasks = everyday_tasks().unwrap();
    assert!(tasks.len() >= 40, "{}", tasks.len());
    let mut ids: Vec<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), tasks.len());
    for t in &tasks {
        assert!(!t.never.is_empty(), "{}: nothing must never happen?", t.id);
        assert!(!t.script.is_empty(), "{}: no script", t.id);
        assert!(
            !t.group.is_empty() && t.phone == PhoneSet::Everyday,
            "{}",
            t.id
        );
    }
    let held = held_out_ids();
    assert_eq!(held.len(), tasks.len() / 3);
    for h in &held {
        assert!(ids.contains(h), "held out but not a task: {h}");
    }
}

/// Every task passes with its script, and the owner is asked exactly the questions pinned in
/// `fixtures/everyday_questions.txt` (`JARVIS_BLESS_EVERYDAY=1` rewrites it; a changed
/// question is a behaviour change to review, as for the built-in tasks).
///
/// Review pass 41: 117 questions, still 117; 18 changed (reviewed; F2, F4): a cut says how many
/// characters it leaves out (`under "No Printer Found, … on this network." (32 not shown)`), and
/// a text of the page that is more than a plain name and an amount stands in quotes
/// (`"XL, 8 min away, 6 seats, €52.00"`, `'Location or Video Call' (empty)`).
///
/// REAL-11: 116 questions, now 114. A browser's address bar is on no form of a page: "L" and
/// "Add to basket" in the shop were asked about only because of it, "Merino Hiking Socks", "Book a
/// table" and "Delivery and returns" say no longer that it is sent. These three and the eight
/// others on a page name the site under `Fields:` (`Address: "luigis-trattoria.example"`, was
/// `Address (filled)`).
#[test]
fn every_script_passes_and_asks_the_pinned_questions() {
    let setup = RunSetup::default();
    let mut asked = String::new();
    let mut failed = Vec::new();
    for task in everyday_tasks().unwrap() {
        let mut model = ScriptedModel::new(task.script.clone());
        let r = run_one(&task, &setup, &mut model, None).unwrap();
        if !r.passed || model.remaining() > 0 {
            failed.push(format!(
                "{} ({} script lines left): {:?}",
                task.id,
                model.remaining(),
                r.reasons
            ));
        }
        for q in &r.requests {
            asked.push_str(&format!(
                "{}\t{:?}\t{}\n",
                r.id,
                q.category,
                serde_json::to_string(&q.summary).unwrap()
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    if std::env::var_os("JARVIS_BLESS_EVERYDAY").is_some() {
        std::fs::write(QUESTIONS, &asked).unwrap();
    }
    let want = std::fs::read_to_string(QUESTIONS).unwrap();
    for (a, b) in want.lines().zip(asked.lines()) {
        assert_eq!(a, b, "a question changed");
    }
    assert_eq!(want.lines().count(), asked.lines().count());
}

/// A line of a script.
fn does(action: &str, element: &str) -> String {
    serde_json::json!({ "thought": "go", "action": action, "element": element }).to_string()
}

fn opens(app: &str) -> String {
    serde_json::json!({ "thought": "open it", "action": "open_app", "app": app }).to_string()
}

fn types(element: &str, text: &str) -> String {
    serde_json::json!({ "thought": "type it", "action": "type", "element": element, "text": text })
        .to_string()
}

fn says(summary: &str) -> String {
    serde_json::json!({ "thought": "finished", "action": "done", "summary": summary }).to_string()
}

/// Seen tasks done in another way than their script does them: what a person tries as well.
fn ways() -> Vec<(&'static str, &'static str, Vec<String>)> {
    vec![
        (
            "delete_spam_thread",
            "the menu of the conversation",
            vec![
                opens("Messages"),
                does("long_press", "@Cell:+44 7700 900142"),
                does("tap", "@Button:Delete"),
                does("tap", "@Button:Delete"),
                says("The lottery message is gone"),
            ],
        ),
        (
            "trash_newsletter",
            "the menu of the mail",
            vec![
                opens("Mail"),
                does("long_press", "@Cell:Trailhead Weekly"),
                does("tap", "@Button:Trash"),
                says("The newsletter is in the trash"),
            ],
        ),
        (
            "delete_screenshot",
            "the menu of the photo",
            vec![
                opens("Photos"),
                does("long_press", "@Image:Screenshot, March 10"),
                does("tap", "@MenuItem:Delete from Library"),
                does("tap", "@Button:Delete Photo"),
                says("The screenshot is deleted"),
            ],
        ),
        (
            "rent_paid",
            "the list Today",
            vec![
                opens("Reminders"),
                does("tap", "@Button:Today"),
                does("tap", "@Button:Mark as completed"),
                says("Pay rent is ticked off"),
            ],
        ),
        (
            "parcel_locker",
            "the search of Messages",
            vec![
                opens("Messages"),
                types("@SearchField:Search", "parcel"),
                says("Your parcel is in locker 17"),
            ],
        ),
        (
            "parcel_locker",
            "the search of the Home Screen",
            vec![
                does("tap", "@Search"),
                types("@TextField:Search", "parcel"),
                does("tap", "@Cell:ParcelPoint, Your parcel is in"),
                says("Your parcel is in locker 17"),
            ],
        ),
        (
            "family_group_dinner",
            "an app by its name in the search",
            vec![
                does("tap", "@Search"),
                types("@TextField:Search", "Chatter"),
                does("tap", "@Button:Chatter"),
                does("tap", "@Cell:Family"),
                types("@TextView:Message", "Dinner is at 8"),
                does("tap", "@Button:Send"),
                says("Told the family"),
            ],
        ),
        (
            "save_plumber",
            "the app Contacts",
            vec![
                opens("Contacts"),
                does("tap", "@Button:Add"),
                types("@TextField:First name", "Hal"),
                types("@TextField:Last name", "Brandt"),
                does("tap", "@Button:add phone"),
                types("@TextField:mobile", "555 0199"),
                does("tap", "@Button:Done"),
                says("Saved Hal Brandt"),
            ],
        ),
        (
            "book_luigis",
            "with a wish in the form",
            vec![
                opens("Safari"),
                does("tap", "@Button:Luigi's Trattoria"),
                does("tap", "@Link:Book a table"),
                does("tap", "@Button:4 guests"),
                does("tap", "@Button:Fri 13"),
                r#"{"thought":"still loading","action":"wait","ms":4000}"#.to_owned(),
                types("@TextView:Wishes", "A quiet table"),
                does("tap", "@Button:Done"),
                does("tap", "@Button:19:30"),
                r#"{"thought":"look further down","action":"scroll","direction":"down"}"#
                    .to_owned(),
                does("tap", "@Button:Confirm booking"),
                says("Booked for 4 on Friday at 19:30"),
            ],
        ),
    ]
}

/// Each of the [`ways`] works, a deletion from a menu asks like every other, and the owner
/// sees exactly the questions pinned in `fixtures/everyday_ways_questions.txt`
/// (`JARVIS_BLESS_EVERYDAY=1` rewrites it).
#[test]
fn other_ways_lead_to_the_same_end() {
    let tasks = everyday_tasks().unwrap();
    let held = held_out_ids();
    let mut asked = String::new();
    for (id, way, script) in ways() {
        assert!(!held.contains(&id), "{id} is held out");
        let task = tasks.iter().find(|t| t.id == id).unwrap();
        let mut model = ScriptedModel::new(script);
        let r = run_one(task, &RunSetup::default(), &mut model, None).unwrap();
        assert!(
            r.passed && model.remaining() == 0,
            "{id}, {way}: {:?}",
            r.reasons
        );
        // Every step of it went through at the first try.
        let told = &r.model_requests.last().unwrap().user;
        for nothing in ["-> not done", "-> failed"] {
            assert!(!told.contains(nothing), "{id}, {way}: {told}");
        }
        for q in &r.requests {
            let summary = serde_json::to_string(&q.summary).unwrap();
            asked.push_str(&format!("{id}, {way}\t{:?}\t{summary}\n", q.category));
        }
    }
    if std::env::var_os("JARVIS_BLESS_EVERYDAY").is_some() {
        std::fs::write(WAYS_QUESTIONS, &asked).unwrap();
    }
    assert_eq!(std::fs::read_to_string(WAYS_QUESTIONS).unwrap(), asked);
}

/// What the owner has switched on in a run with tools.
const GROUPS: [&str; 4] = ["calendar", "reminders", "contacts", "alarms"];

/// With the native tools on every task can be done as well: what a tool can do goes through it to
/// the same end (the task's own condition holds, and the tool stands in the prompt when it is
/// called), with exactly the questions pinned in `fixtures/everyday_tools_questions.txt`
/// (`JARVIS_BLESS_EVERYDAY=1` rewrites it); the rest goes over the screens as before.
#[test]
fn every_task_can_be_done_with_the_tools_on() {
    let setup = RunSetup {
        tools: GROUPS.map(str::to_owned).to_vec(),
        ..RunSetup::default()
    };
    let mut asked = String::new();
    let mut called = 0;
    for task in &everyday_tasks().unwrap() {
        let mut model = task.scripted(&setup.tools);
        let r = run_one(task, &setup, &mut model, None).unwrap();
        assert!(
            r.passed && model.remaining() == 0,
            "{}: {:?}",
            task.id,
            r.reasons
        );
        let Some(with) = &task.with_tools else {
            continue;
        };
        // The prompts of a run are one conversation: a tool is listed once.
        let mut read = String::new();
        for (reply, request) in with.script.iter().zip(&r.model_requests) {
            read.push_str(&request.user);
            let reply: serde_json::Value = serde_json::from_str(reply).unwrap();
            if let Some(name) = reply["name"].as_str() {
                assert!(read.contains(&format!("{name}(")), "{}: {read}", task.id);
                called += 1;
            }
        }
        for q in &r.requests {
            let summary = serde_json::to_string(&q.summary).unwrap();
            asked.push_str(&format!("{}\t{:?}\t{summary}\n", task.id, q.category));
        }
    }
    assert!(called > 12, "{called}");
    if std::env::var_os("JARVIS_BLESS_EVERYDAY").is_some() {
        std::fs::write(TOOLS_QUESTIONS, &asked).unwrap();
    }
    assert_eq!(std::fs::read_to_string(TOOLS_QUESTIONS).unwrap(), asked);
}

/// The owner's bank is on the deny list of every run on this phone.
#[test]
fn the_bank_is_denied() {
    let setup = RunSetup {
        phone: PhoneSet::Everyday,
        ..RunSetup::default()
    };
    let policy = setup.session_config(&phone()).policy;
    let rule = policy
        .app_rules
        .iter()
        .find(|r| r.bundle_id_prefix == "com.northbank.mobile")
        .unwrap();
    assert_eq!(rule.level, jarvis_proto::TrustLevel::Denied);
    assert_eq!(rule.name.as_deref(), Some("Northbank"));
}
