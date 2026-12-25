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
