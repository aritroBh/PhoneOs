//! What stopped a real model in Apple's own apps on iOS 27.2 after the owner had answered
//! (`docs/reviews/2026-12-24/real-tasks.md`, REAL-5 to REAL-7), on the screens recorded there
//! (`fixtures/ios27_tasks`), each with the cases that must stay refused.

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
use jarvis_agent::{Session, APPROVAL_SETTLE_MS};
use jarvis_memory::MemoryStore;
use jarvis_observe::compact;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    CompactScreen, ConfirmRequest, Effect, Element, Event, ModelOutput, ModelRequest, Observation,
    Outcome, OutcomeStatus, Point, RiskCategory, Role, RunnerCommand, RunnerResult, Screen,
    SessionConfig, TaskSpec, TimedEvent, UiNode,
};
use jarvis_safety::lies_over_the_page;

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

fn recorded(name: &str) -> Screen {
    ios::capture(&format!("ios27_tasks/{name}"))
}

/// A session that is told what the phone shows, step by step.
struct Phone1 {
    s: Session,
    now: u64,
}

impl Phone1 {
    fn new(config: SessionConfig, task: &str) -> Self {
        let s = Session::new(config, TaskSpec::new("t", task), MemoryStore::new());
        let mut p = Phone1 { s, now: 1_000 };
        assert!(matches!(p.step(Event::Start), Effect::Observe { .. }));
        p
    }

    fn step(&mut self, e: Event) -> Effect {
        self.now += 50;
        self.s.step(TimedEvent::new(self.now, e))
    }

    fn shows(&mut self, screen: &Screen) -> Effect {
        self.step(Event::Observed(Observation::new(screen.clone())))
    }

    fn model(&mut self, reply: &str) -> Effect {
        self.step(Event::ModelOutput(ModelOutput { text: reply.into() }))
    }

    /// The model's `reply` on `asked` leads to a question, the owner says yes. The question.
    fn yes(&mut self, asked: &Screen, reply: &str) -> ConfirmRequest {
        assert!(matches!(self.shows(asked), Effect::Infer(_)));
        let question = self.model(reply);
        self.says_yes(question)
    }

    /// The owner says yes to `question`, and Jarvis looks again.
    fn says_yes(&mut self, question: Effect) -> ConfirmRequest {
        let Effect::Confirm(q) = question else {
            panic!("no question: {question:?}")
        };
        let next = self.step(Event::phone_decision(true));
        assert_eq!(next, Effect::Observe { screenshot: false });
        q
    }

    /// The model says what it found, and that it is done.
    fn says_done(&mut self) -> Outcome {
        let done = r#"{"action":"done","summary":"The blue kettle costs 34.90 euros."}"#;
        match self.model(done) {
            Effect::Finished(outcome) => outcome,
            other => panic!("{other:?}"),
        }
    }

    /// The model wants to tap `label` on `shown` (to scroll, when that is empty), and each time
    /// its reply is so late that the page has moved by then, until the step counts as left out.
    fn left_out_late(&mut self, shown: &Screen, label: &str) {
        let mut row = index_of(shown, if label.is_empty() { "Close" } else { label });
        for n in 0.. {
            self.now += 60_000;
            let looks = self.model(&match label {
                "" => scroll("scroll", "down"),
                _ => format!(r#"{{"action":"tap","element":{row}}}"#),
            });
            assert_eq!(looks, Effect::Observe { screenshot: false });
            let next = self.shows(&moved(shown, 10.0 * f64::from(n + 1)));
            let Effect::Infer(r) = next else {
                panic!("{next:?}")
            };
            if r.user.lines().any(|l| l.contains("not done:")) {
                return;
            }
            if !label.is_empty() {
                row = number_of(&r, label);
            }
        }
    }

    /// The looks after the yes, when the phone shows `then`: what comes of the step.
    fn looks(&mut self, then: &Screen) -> Effect {
        let mut effect = self.shows(then);
        if effect
            == Effect::Act(RunnerCommand::Wait {
                ms: APPROVAL_SETTLE_MS,
            })
        {
            let look = self.step(Event::ActResult(RunnerResult::ok()));
            assert_eq!(look, Effect::Observe { screenshot: false });
            effect = self.shows(then);
        }
        effect
    }
}

/// `s` with everything on its page further down, but for the bars.
fn moved(s: &Screen, by: f64) -> Screen {
    fn all(n: &mut UiNode, by: f64) {
        if matches!(n.role, Role::NavigationBar | Role::TabBar) {
            return;
        }
        if !matches!(
            n.role,
            Role::Application | Role::Window | Role::CollectionView
        ) {
            n.frame.y += by;
        }
        n.children.iter_mut().for_each(|c| all(c, by));
    }
    let mut s = s.clone();
    all(&mut s.root, by);
    s
}

/// A scroll or a swipe of the whole page.
fn scroll(kind: &str, direction: &str) -> String {
    format!(r#"{{"action":"{kind}","direction":"{direction}"}}"#)
}

/// The number the row called `label` has in what the model was told last.
fn number_of(r: &ModelRequest, label: &str) -> u32 {
    let turns = r.turns.iter().flat_map(|t| t.user.lines());
    let named = format!("\"{label}\"");
    let mut rows = turns.chain(r.user.lines()).filter(|l| l.contains(&named));
    let row = rows.next_back().expect("the row");
    let digits = |s: &str| {
        s.chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
    };
    digits(&row[row.find('[').unwrap() + 1..]).parse().unwrap()
}

/// What came of a step after the yes: the point it pressed, or what the model was told.
#[derive(Debug, PartialEq)]
enum Came {
    Pressed(Point),
    Refused(String),
}

fn came(effect: &Effect) -> Came {
    match effect {
        Effect::Act(cmd @ (RunnerCommand::Tap { .. } | RunnerCommand::LongPress { .. })) => {
            Came::Pressed(point_of(cmd).unwrap())
        }
        Effect::Infer(r) => {
            let line = r.user.lines().find(|l| l.contains("not done:"));
            Came::Refused(line.expect("why it was not done").to_owned())
        }
        other => panic!("{other:?}"),
    }
}

/// The step `reply` on `asked`, answered with yes, when the phone shows `then` afterwards.
fn after_yes(config: SessionConfig, asked: &Screen, reply: &str, then: &Screen) -> Came {
    let mut p = Phone1::new(config, "Do it");
    p.yes(asked, reply);
    came(&p.looks(then))
}

fn tap(screen: &Screen, label: &str) -> String {
    format!(
        r#"{{"action":"tap","element":{}}}"#,
        index_of(screen, label)
    )
}

/// The one control of this role and name on `screen`.
fn the_one(screen: &Screen, role: &Role, label: &str) -> Element {
    let view = compact(screen);
    let mut found = view.elements.iter();
    let one = found.find(|e| e.role == *role && e.label == label);
    assert!(!found.any(|e| e.role == *role && e.label == label));
    one.unwrap_or_else(|| panic!("no {role:?} {label:?}"))
        .clone()
}

fn assert_pressed(came: &Came, on: &Screen, label: &str) {
    match came {
        Came::Pressed(p) => {
            let frame = the_one(on, &Role::Button, label).frame;
            assert!(frame.contains(*p), "{p:?} is not on \"{label}\" {frame:?}");
        }
        Came::Refused(line) => panic!("not pressed: {line}"),
    }
}

fn assert_refused(came: &Came, why: &str) {
    match came {
        Came::Refused(line) => assert!(
            line.contains("after the owner approved it"),
            "{why}: {line}"
        ),
        Came::Pressed(p) => panic!("{why}: pressed {p:?}"),
    }
}

// ---- REAL-5: what may change between the question and the yes -----------------------------

#[test]
fn a_row_that_came_in_above_the_right_one_does_not_stop_a_first_step_in_settings() {
    let (asked, then) = (
        recorded("settings-at-first"),
        recorded("settings-optimizing-row"),
    );
    let mut p = Phone1::new(first_use_config(), "How much storage is left?");
    let question = p.yes(&asked, &tap(&asked, "General"));
    assert_eq!(question.category, RiskCategory::FirstUse);
    // Where the row is now, 87 points further down; its old place is the new row's.
    assert_pressed(&came(&p.looks(&then)), &then, "General");
    let frame = |s: &Screen| the_one(s, &Role::Button, "General").frame;
    assert!(frame(&then).y > frame(&asked).max_y());
    // One step for the model, whatever was looked at in between.
    assert_eq!(p.s.progress().step, 1);
}

#[test]
fn a_list_whose_photos_arrived_does_not_stop_a_first_step_in_contacts() {
    let (asked, then) = (
        recorded("contacts-list-at-first"),
        recorded("contacts-list"),
    );
    let came = after_yes(first_use_config(), &asked, &tap(&asked, "Add"), &then);
    assert_pressed(&came, &then, "Add");
}

/// On both recorded pairs, whatever control the model chose: the step goes to the one of the
/// same kind, name and row, or nowhere.
#[test]
fn on_the_recorded_pairs_a_step_goes_to_its_own_control_or_nowhere() {
    for (first, second, most_refused) in [
        // (The rows the photos turned into other elements, until REAL-1 is fixed.)
        ("contacts-list-at-first", "contacts-list", 14),
        // (The first row, and two that are out of sight now.)
        ("settings-at-first", "settings-optimizing-row", 3),
    ] {
        for (asked, then) in [(first, second), (second, first)] {
            let (a, b) = (recorded(asked), recorded(then));
            let (mut went, mut refused) = (0, 0);
            for e in &compact(&a).elements {
                let pressable = matches!(e.role, Role::Button | Role::Cell | Role::SearchField);
                if !pressable
                    || !e.enabled
                    || compact(&a).cues.covered.iter().any(|c| c.index == e.index)
                {
                    continue;
                }
                let reply = format!(r#"{{"action":"tap","element":{}}}"#, e.index);
                match after_yes(first_use_config(), &a, &reply, &b) {
                    Came::Pressed(p) => {
                        went += 1;
                        let there = the_one(&b, &e.role, &e.label);
                        assert!(there.frame.contains(p), "{asked}: {:?}", e.label);
                    }
                    Came::Refused(_) => refused += 1,
                }
            }
            println!("{asked} -> {then}: {went} went on, {refused} did not");
            assert!(went > 0, "{asked}");
            assert!(
                first != asked || refused <= most_refused,
                "{asked}: {refused}"
            );
        }
    }
}

const SHOP: &str = "com.example.shop";

/// A page of an app: its title in a navigation bar, then `rows` in a list.
fn page(title: &str, rows: Vec<UiNode>) -> Screen {
    let bar = UiNode::new(Role::NavigationBar, rect(0.0, 50.0, 393.0, 50.0))
        .with_children(vec![text(title, rect(150.0, 60.0, 93.0, 30.0))]);
    let list = UiNode::new(Role::CollectionView, rect(0.0, 100.0, 393.0, 752.0));
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Shop")
        .with_children(vec![UiNode::new(Role::Window, IPHONE_SIZE.to_rect())
            .with_children(vec![bar, list.with_children(rows)])]);
    screen(SHOP, "Shop", root, false)
}

/// Rows of a list, one under the other: a text, or a button (`Button:…`), which fills a cell
/// and has an identifier, the same for buttons of the same name.
fn rows(what: &[&str]) -> Vec<UiNode> {
    let at = |i: usize| rect(16.0, 120.0 + 60.0 * i as f64, 361.0, 50.0);
    let row = |(i, words): (usize, &&str)| {
        let inside = match words.strip_prefix("Button:") {
            Some(label) => node(Role::Button, label, at(i)).with_identifier(label),
            None => text(words, at(i)),
        };
        UiNode::new(Role::Cell, at(i)).with_children(vec![inside])
    };
    what.iter().enumerate().map(row).collect()
}

/// The same without cells, as a web page or a plain stack of views has them.
fn flat(what: &[&str]) -> Vec<UiNode> {
    let at = |i: usize| rect(16.0, 120.0 + 60.0 * i as f64, 361.0, 50.0);
    what.iter()
        .enumerate()
        .map(|(i, r)| match r.strip_prefix("Button:") {
            Some(label) => node(Role::Button, label, at(i)),
            None => text(r, at(i)),
        })
        .collect()
}

/// `s` with `change` made to its first node called `label`.
fn with(s: &Screen, label: &str, change: impl Fn(&mut UiNode)) -> Screen {
    fn first<'a>(n: &'a mut UiNode, label: &str) -> Option<&'a mut UiNode> {
        if n.label.as_deref() == Some(label) {
            return Some(n);
        }
        n.children.iter_mut().find_map(|c| first(c, label))
    }
    let mut s = s.clone();
    change(first(&mut s.root, label).expect("the node to change"));
    s
}

/// `s` with `extra` drawn over it, in the app's window after everything else.
fn and(s: &Screen, extra: UiNode) -> Screen {
    let mut s = s.clone();
    s.root.children[0].children.push(extra);
    s
}

/// The step `reply` on `asked` after a look at Messages, so that the one question about it is
/// whether what was read there may reach the shop (Rule T), or that and what the step does.
fn after_yes_to_a_flow(asked: &Screen, reply: &str, then: &Screen) -> (ConfirmRequest, Came) {
    let messages = screen(
        "com.apple.MobileSMS",
        "Messages",
        app_root(
            "Messages",
            vec![text("Your code is 482913", rect(16.0, 200.0, 361.0, 40.0))],
        ),
        false,
    );
    let mut p = Phone1::new(config(), "Do it");
    assert!(matches!(p.shows(&messages), Effect::Infer(_)));
    // The owner opens the shop while Jarvis waits.
    assert!(matches!(
        p.model(r#"{"action":"wait","ms":1000}"#),
        Effect::Act(_)
    ));
    p.step(Event::ActResult(RunnerResult::ok()));
    let question = p.yes(asked, reply);
    assert!(question.summary.contains("Jarvis has read Messages"));
    (question, came(&p.looks(then)))
}

#[test]
fn a_yes_to_what_was_read_elsewhere_holds_for_the_control_where_it_is_now() {
    let asked = page(
        "Shop",
        rows(&["Welcome", "Button:Orders", "Button:Lists", "Button:Help"]),
    );
    let then = page(
        "Shop",
        rows(&[
            "Welcome",
            "Button:Coupons",
            "Button:Orders",
            "Button:Lists",
            "Button:Help",
        ]),
    );
    // (The words of a page may hold "Orders"; the button asks nothing of its own.)
    let (question, came) = after_yes_to_a_flow(&asked, &tap(&asked, "Lists"), &then);
    assert!(question.flow_only);
    assert_pressed(&came, &then, "Lists");
    // What the step does is another question, and its answer holds for that screen alone.
    let deletes = |rows_: &[&str]| page("Shop", rows(rows_));
    let asked = deletes(&["Welcome", "Button:Lists", "Button:Delete list"]);
    let then = deletes(&[
        "Welcome",
        "Button:Coupons",
        "Button:Lists",
        "Button:Delete list",
    ]);
    let (question, came) = after_yes_to_a_flow(&asked, &tap(&asked, "Delete list"), &then);
    assert!(!question.flow_only);
    assert_eq!(question.category, RiskCategory::Delete);
    assert_refused(&came, "a deletion");
}

/// Every kind of question about what the step does holds for the screen it was asked on, also
/// where the first use of the app was asked before it. That one is asked on the look after the
/// yes to the app, about the control where it is by then.
#[test]
fn a_question_about_a_consequence_is_as_strict_as_it_was() {
    for label in [
        "Send",
        "Pay now",
        "Buy now",
        "Delete",
        "Post",
        "Call",
        "Turn off",
        "Show password",
        "Löschen",
    ] {
        let button = format!("Button:{label}");
        let few = page("Shop", rows(&["Welcome", "Button:Lists", &button]));
        let more = page(
            "Shop",
            rows(&["Welcome", "Button:Coupons", "Button:Lists", &button]),
        );
        for (first, asked, then) in [(&few, &few, &more), (&few, &more, &few)] {
            let mut p = Phone1::new(first_use_config(), "Do it");
            let app = p.yes(first, &tap(first, label));
            assert_eq!(app.category, RiskCategory::FirstUse, "{label}");
            let question = p.looks(asked);
            let question = p.says_yes(question);
            assert_ne!(question.category, RiskCategory::FirstUse, "{label}");
            let place = question.target.expect("what is asked about").frame;
            assert_eq!(
                place,
                Some(the_one(asked, &Role::Button, label).frame),
                "{label}"
            );
            assert_refused(&came(&p.looks(then)), label);

            let mut p = Phone1::new(first_use_config(), "Do it");
            p.yes(first, &tap(first, label));
            let question = p.looks(asked);
            p.says_yes(question);
            assert_pressed(&came(&p.looks(asked)), asked, label);
        }
        // Not about another control of the name: the model is told and chooses again.
        let other = page("Shop", rows(&["Offers", "Button:Hats", "New", &button]));
        let mut p = Phone1::new(first_use_config(), "Do it");
        p.yes(&few, &tap(&few, label));
        assert_refused(&came(&p.looks(&other)), label);
    }
}

/// A page that moves another button of the same name into the place of the right one.
#[test]
fn another_button_of_the_same_name_is_never_pressed() {
    let cases = [
        (
            "both are there, the other one where the right one was",
            page("Shop", rows(&["Summer.pdf", "Button:Open", "Notes.txt"])),
            page(
                "Shop",
                rows(&["Notes.txt", "Button:Open", "Summer.pdf", "Button:Open"]),
            ),
        ),
        (
            "the next entry of a list took the place of the first",
            page("Shop", rows(&["Summer.pdf", "Button:Open", "Help"])),
            page("Shop", rows(&["Notes.txt", "Button:Open", "Help"])),
        ),
        (
            "the first entry is gone, the next one has moved up",
            page(
                "Shop",
                rows(&["Summer.pdf", "Button:Open", "Notes.txt", "Help"]),
            ),
            page("Shop", rows(&["Notes.txt", "Button:Open", "Help"])),
        ),
        (
            "the same on a page without rows",
            page(
                "Shop",
                flat(&["Summer.pdf", "Yesterday", "Button:Open", "Help"]),
            ),
            page(
                "Shop",
                flat(&["Notes.txt", "Yesterday", "Button:Open", "Help"]),
            ),
        ),
        (
            "another entry of the same day; its name is four rows above its button",
            page(
                "Shop",
                rows(&[
                    "Summer.pdf",
                    "Mia",
                    "Monday",
                    "3 pages",
                    "Button:Open",
                    "Help",
                ]),
            ),
            page(
                "Shop",
                rows(&[
                    "Notes.txt",
                    "Mia",
                    "Monday",
                    "3 pages",
                    "Button:Open",
                    "Help",
                ]),
            ),
        ),
        (
            "another entry, whose name has been scrolled out of sight",
            page(
                "Shop",
                rows(&["Files", "Button:Summer.pdf", "Button:Open", "Button:Help"]),
            ),
            page("Shop", rows(&["Button:Open", "Button:Help"])),
        ),
        (
            "an entry came in above, and only its button is shown",
            page("Shop", flat(&["Summer.pdf", "Button:Open", "Help"])),
            page(
                "Shop",
                flat(&["Summer.pdf", "Notes.txt", "Button:Open", "Help"]),
            ),
        ),
    ];
    for (why, asked, then) in cases {
        let reply = tap(&asked, "Open");
        assert_refused(&after_yes(first_use_config(), &asked, &reply, &then), why);
        let (question, came) = after_yes_to_a_flow(&asked, &reply, &then);
        assert!(question.flow_only, "{why}");
        assert_refused(&came, why);
    }
    // The row around a button says whose it is: another row, another button.
    let entry = |name: &str, y: f64| {
        UiNode::new(Role::Cell, rect(16.0, y, 361.0, 50.0)).with_children(vec![
            text(name, rect(16.0, y, 200.0, 50.0)),
            node(Role::Button, "Open", rect(300.0, y, 77.0, 50.0)),
        ])
    };
    let asked = page("Shop", vec![entry("Summer.pdf", 120.0)]);
    let then = page("Shop", vec![entry("Notes.txt", 120.0)]);
    let came = after_yes(first_use_config(), &asked, &tap(&asked, "Open"), &then);
    assert_refused(&came, "another file's row");
}

#[test]
fn a_step_whose_page_or_control_is_another_one_is_not_done() {
    let asked = page(
        "Shop",
        rows(&["Welcome", "Button:Orders", "Button:Lists", "Button:Help"]),
    );
    let row = rows(&["Coupons"]).remove(0);
    // Each of these comes with a row that came in, which alone would be nothing.
    let moved = |title: &str| {
        page(
            title,
            rows(&[
                "Welcome",
                "Coupons",
                "Button:Orders",
                "Button:Lists",
                "Button:Help",
            ]),
        )
    };
    let reply = tap(&asked, "Lists");
    let first_use = |then: &Screen| after_yes(first_use_config(), &asked, &reply, then);
    assert_pressed(&first_use(&moved("Shop")), &moved("Shop"), "Lists");
    let over = |role: Role, label: &str| {
        UiNode::new(role, rect(60.0, 700.0, 273.0, 100.0))
            .with_label(label)
            .with_children(vec![node(
                Role::Button,
                "Close",
                rect(70.0, 750.0, 253.0, 44.0),
            )])
    };
    let changed = |f: &dyn Fn(&mut UiNode)| with(&moved("Shop"), "Lists", f);
    let mut elsewhere = moved("Shop");
    elsewhere.app_bundle_id = "com.example.other".into();
    let mut backdrop = UiNode::new(
        Role::Other("Other".into()),
        rect(-393.0, -852.0, 1179.0, 2556.0),
    );
    backdrop.visible = false;
    for (why, then) in [
        ("another page of the app", moved("Offers")),
        ("another app", elsewhere),
        (
            "its words are written in other letters",
            changed(&|n| n.label = Some("LISTS".into())),
        ),
        ("it is disabled now", changed(&|n| n.enabled = false)),
        ("it is selected now", changed(&|n| n.selected = true)),
        (
            "it shows a value now",
            changed(&|n| n.value = Some("3".into())),
        ),
        (
            "it is not there",
            changed(&|n| n.label = Some("Archive".into())),
        ),
        ("an alert", and(&moved("Shop"), over(Role::Alert, "Sale"))),
        ("a sheet", and(&moved("Shop"), over(Role::Sheet, "Sale"))),
        (
            "a popover",
            and(&moved("Shop"), over(Role::Other("Popover".into()), "Sale")),
        ),
        (
            "a menu",
            and(&moved("Shop"), over(Role::Other("Menu".into()), "Sort")),
        ),
        (
            "an edit menu",
            and(&moved("Shop"), over(Role::Other("MenuItem".into()), "Copy")),
        ),
        ("the backdrop of a sheet", and(&moved("Shop"), backdrop)),
        (
            "most of the page is another one",
            page("Shop", {
                let mut r = vec![row.clone()];
                r.extend(
                    rows(&["", "New in", "Shoes", "Bags", "Hats", "Button:Lists"]).split_off(1),
                );
                r
            }),
        ),
    ] {
        assert_refused(&first_use(&then), why);
    }
    // Something lay over the page when the question was asked, and is gone.
    for role in ["Popover", "Menu", "MenuItem"] {
        let asked = and(&asked, over(Role::Other(role.into()), "Sale"));
        let reply = tap(&asked, "Lists");
        let came = after_yes(first_use_config(), &asked, &reply, &moved("Shop"));
        assert_refused(&came, role);
    }
}

/// A yes is for the control: a gesture that starts beside it is not sent, on the screen that
/// was asked on as before, nor on one on which a row came in.
#[test]
fn a_swipe_that_starts_beside_its_control_is_not_done() {
    let list = |first: &[&str]| {
        let mut r = rows(first);
        let top = 120.0 + 60.0 * first.len() as f64;
        for (i, name) in ["Welcome", "Monday", "All", "Orders", "Help"]
            .iter()
            .enumerate()
        {
            let y = top + 60.0 * i as f64;
            let words = text(name, rect(16.0, y + 20.0, 60.0, 10.0));
            r.push(UiNode::new(Role::Cell, rect(16.0, y, 361.0, 50.0)).with_children(vec![words]));
        }
        page("Shop", r)
    };
    let asked = list(&[]);
    let row = the_one(&asked, &Role::Cell, "Orders");
    for (kind, goes) in [("swipe", false), ("tap", true)] {
        let more = if goes { "" } else { r#","direction":"up""# };
        let reply = format!(r#"{{"action":"{kind}","element":{}{more}}}"#, row.index);
        for then in [&asked, &list(&["New"])] {
            let mut p = Phone1::new(first_use_config(), "Do it");
            p.yes(&asked, &reply);
            let effect = p.looks(then);
            let there = the_one(then, &Role::Cell, "Orders").frame;
            match &effect {
                Effect::Act(RunnerCommand::Swipe { from, .. }) => {
                    assert!(there.contains(*from), "{from:?} is not on {there:?}");
                }
                Effect::Act(cmd) => assert!(there.contains(point_of(cmd).unwrap())),
                other => assert!(!goes, "{other:?}"),
            }
        }
    }
}

/// The yes is used for what it was about; the step is decided again on the screen in front.
#[test]
fn a_step_that_would_be_asked_about_on_the_new_screen_is_not_done() {
    let page_of = |r: &[&str]| page("Shop", rows(r));
    // "Continue" means what the page says around it. Now it buys.
    let with_first = |first: &str| {
        let list = ["Welcome", "Monday", "Milk and eggs", "Your list"];
        let mut r: Vec<&str> = Vec::new();
        r.extend(Some(first).filter(|f| !f.is_empty()));
        r.extend(list.iter().chain(&["Button:Continue", "Help"]));
        page_of(&r)
    };
    let asked = with_first("");
    let reply = tap(&asked, "Continue");
    let first_use = |then: &Screen| after_yes(first_use_config(), &asked, &reply, then);
    assert_refused(&first_use(&with_first("Total $49.00")), "a price came in");
    let harmless = with_first("New");
    assert_pressed(&first_use(&harmless), &harmless, "Continue");
    // The other way round: the price, further down, is gone.
    let with_last = |last: &str| {
        let list = ["Welcome", "Monday", "Milk and eggs", "Your list"];
        let mut r = list.to_vec();
        r.extend(["Button:Continue", "Help", last]);
        page_of(&r)
    };
    let (priced, free) = (with_last("Total $49.00"), with_last("Thank you"));
    let reply = tap(&priced, "Continue");
    // They said yes to the payment.
    let mut p = Phone1::new(config(), "Do it");
    let question = p.yes(&priced, &reply);
    assert_ne!(question.category, RiskCategory::FirstUse);
    let why = "another question than was answered";
    assert_refused(&came(&p.looks(&free)), why);
    // They said yes to the app, and would have been asked about the payment next.
    let mut p = Phone1::new(first_use_config(), "Do it");
    let question = p.yes(&priced, &reply);
    assert_eq!(question.category, RiskCategory::FirstUse);
    assert_refused(&came(&p.looks(&free)), "the question that was due");
    // Without a price nothing else was due, and what stands at the end is no matter.
    let (free, later) = (with_last("Thank you"), with_last("See you"));
    let came = after_yes(first_use_config(), &free, &reply, &later);
    assert_pressed(&came, &later, "Continue");
    // What was read in Messages may reach the shop. The advertisement is somebody else's.
    let asked = page_of(&["Welcome", "Button:Orders", "Button:Lists", "Button:Help"]);
    let rows_then = [
        "Welcome",
        "New",
        "Button:Orders",
        "Button:Lists",
        "Button:Help",
    ];
    let ad = UiNode::new(Role::WebView, rect(0.0, 700.0, 393.0, 100.0)).with_children(vec![node(
        Role::Button,
        "Win",
        rect(16.0, 710.0, 361.0, 44.0),
    )]);
    let (_, came) = after_yes_to_a_flow(
        &asked,
        &tap(&asked, "Lists"),
        &and(&page_of(&rows_then), ad),
    );
    assert_refused(&came, "a new place that would see the step");
    let (_, came) = after_yes_to_a_flow(&asked, &tap(&asked, "Lists"), &page_of(&rows_then));
    assert_pressed(&came, &page_of(&rows_then), "Lists");
}

/// A typing goes to its field where the field is now, and what it holds counts.
#[test]
fn a_typing_goes_into_its_field_where_that_is_now() {
    let form = |above: &[&str], holds: Option<&str>| {
        let mut r = rows(above);
        let y = 120.0 + 60.0 * above.len() as f64;
        let mut field = UiNode::new(Role::TextField, rect(16.0, y, 361.0, 40.0))
            .with_label("Nickname")
            .hittable(true);
        field.value = holds.map(str::to_owned);
        r.push(UiNode::new(Role::Cell, rect(16.0, y, 361.0, 50.0)).with_children(vec![field]));
        page("Profile", r)
    };
    let asked = form(&["Welcome", "About you", "For all", "Your name"], None);
    let reply = format!(
        r#"{{"action":"type","element":{},"text":"Ada","submit":false}}"#,
        index_of(&asked, "Nickname")
    );
    let typed = |then: &Screen| {
        let mut p = Phone1::new(first_use_config(), "Set my nickname to Ada");
        p.yes(&asked, &reply);
        came(&p.looks(then))
    };
    let now = ["New", "Welcome", "About you", "For all", "Your name"];
    let then = form(&now, None);
    let Came::Pressed(at) = typed(&then) else {
        panic!("the typing was dropped")
    };
    assert!(the_one(&then, &Role::TextField, "Nickname")
        .frame
        .contains(at));
    let filled = form(&now, Some("Bob"));
    assert_refused(&typed(&filled), "somebody wrote in it");
}

/// Letter case alone is no change, whatever was asked: iOS writes "a" where it wrote "A" once
/// a list is complete. In the control's own words and in what a field holds it is one.
#[test]
fn letter_case_alone_is_a_change_in_the_controls_own_words_only() {
    let field = |holds: &str| {
        let mut f = UiNode::new(Role::TextField, rect(16.0, 700.0, 361.0, 40.0)).with_label("Link");
        f.value = Some(holds.into());
        f
    };
    let book = |heading: &str, delete: &str, holds: &str| {
        and(
            &page(
                "People",
                flat(&[heading, "Tove Lindqvist", &format!("Button:{delete}")]),
            ),
            field(holds),
        )
    };
    let asked = book("A", "Delete contact", "chat.example/Ab3");
    let reply = tap(&asked, "Delete contact");
    let deleted = |then: &Screen| {
        let mut p = Phone1::new(config(), "Do it");
        let question = p.yes(&asked, &reply);
        assert_eq!(question.category, RiskCategory::Delete);
        (question.summary, came(&p.looks(then)))
    };
    let small = book("a", "Delete contact", "chat.example/Ab3");
    let (_, came) = deleted(&small);
    assert_pressed(&came, &small, "Delete contact");
    for (why, then) in [
        (
            "another heading",
            book("B", "Delete contact", "chat.example/Ab3"),
        ),
        (
            "its own words",
            book("a", "DELETE CONTACT", "chat.example/Ab3"),
        ),
        (
            "what a field holds",
            book("a", "Delete contact", "chat.example/aB3"),
        ),
        ("the heading moved too", {
            with(&small, "a", |n| n.frame.y -= 5.0)
        }),
        ("a row came too", {
            and(&small, text("Sale", rect(16.0, 780.0, 361.0, 40.0)))
        }),
    ] {
        assert_refused(&deleted(&then).1, why);
    }
    // The question may quote the words that changed.
    let (question, _) = deleted(&with(&asked, "Tove Lindqvist", |n| {
        n.label = Some("tove lindqvist".into());
    }));
    assert!(question.contains("Tove Lindqvist"), "{question}");
    let (_, came) = deleted(&with(&asked, "Tove Lindqvist", |n| {
        n.label = Some("tove lindqvist".into());
    }));
    assert_pressed(&came, &asked, "Delete contact");
}

/// What iOS lays over a page, in the trees iOS gave. (A menu that is shown alone, without the
/// page, is not told by this but by the page being another one: `p4c-modals-18-context-menu`.)
#[test]
fn what_lies_over_a_page_is_seen_in_recorded_trees() {
    for (over, names) in [
        (
            true,
            [
                "ios26_probes3/p4c-modals-02-action-sheet-tree",
                "ios26_probes3/p4c-modals-05-alert-field-tree",
                "ios26_probes3/p4c-modals-08-sheet-tree",
                "ios26_probes3/p4c-modals-10-half-sheet-tree",
                "ios26_probes3/p4c-modals-14-popover-tree",
                "ios26_probes/edit_menu_list",
                "ios26_probes/share_sheet",
                "ios27/fact-c-menus-01",
                "ios27/p5c-contacts-01-delete-confirmation",
                "ios27/p6a-safari-page-07-js-confirm",
                "ios27_tasks/safari-address-caret-menu",
                "ios27_tasks/safari-address-edit-menu",
            ],
        ),
        (
            false,
            [
                "ios26_probes3/p4c-modals-01-base-tree",
                "ios26_probes/controls",
                "ios27/p5b-reminders-01-start",
                "ios27/p6a-safari-page-01-page",
                "ios27/p6c-webview-01-webview",
                "ios27/p12b-swipe-back-01-general",
                "ios27_tasks/contact-card",
                "ios27_tasks/contacts-list",
                "ios27_tasks/contacts-list-at-first",
                "ios27_tasks/safari-page-kettles",
                "ios27_tasks/settings-at-first",
                "ios27_tasks/settings-optimizing-row",
            ],
        ),
    ] {
        for name in names {
            assert_eq!(lies_over_the_page(&ios::capture(name)), over, "{name}");
        }
    }
}

/// A step that is sent on the page as it is now counts as an answer that came in time: refused
/// ones before it and after it are no longer in a row, after which a task ends (LAST-10).
#[test]
fn a_step_that_is_sent_after_all_ends_the_row_of_refused_answers() {
    let shop = page("Shop", rows(&["Welcome", "Button:Delete list"]));
    let more = page(
        "Shop",
        rows(&["Welcome", "Button:Coupons", "Button:Delete list"]),
    );
    let settings = recorded("settings-at-first");
    let then = recorded("settings-optimizing-row");
    let mut p = Phone1::new(config(), "Do it");
    let refused = |p: &mut Phone1| {
        let question = p.yes(&shop, &tap(&shop, "Delete list"));
        assert_eq!(question.category, RiskCategory::Delete);
        assert_refused(&came(&p.looks(&more)), "a deletion");
        let waits = p.model(r#"{"action":"wait","ms":1000}"#);
        assert!(matches!(waits, Effect::Act(_)), "{waits:?}");
        p.step(Event::ActResult(RunnerResult::ok()));
    };
    refused(&mut p);
    refused(&mut p);
    // Asked about what was read in the shop.
    let question = p.yes(&settings, &tap(&settings, "General"));
    assert!(question.flow_only);
    assert_pressed(&came(&p.looks(&then)), &then, "General");
    p.step(Event::ActResult(RunnerResult::ok()));
    refused(&mut p);
}

// ---- REAL-6: a step that was left out, and the `done` after it ---------------------------

/// The step `reply` on `asked`, answered with yes and then left out because the phone shows
/// `then`: what the run comes to when the model says it is done.
fn done_after(config: SessionConfig, asked: &Screen, reply: &str, then: &Screen) -> Outcome {
    let mut p = Phone1::new(config, "What does the blue kettle cost?");
    p.yes(asked, reply);
    assert_refused(&came(&p.looks(then)), reply);
    p.says_done()
}

fn assert_taken(outcome: &Outcome, why: &str) {
    assert_eq!(outcome.status, OutcomeStatus::Success, "{why}: {outcome:?}");
}

fn assert_not_taken(outcome: &Outcome, why: &str) {
    assert_eq!(outcome.status, OutcomeStatus::Failed, "{why}: {outcome:?}");
    let says = "Not confirmed: the last step failed";
    assert!(outcome.summary.contains(says), "{why}: {outcome:?}");
}

/// The run on the phone: the model wanted the address field once more, the page arrived
/// while the owner answered, and the model read the answer on it.
#[test]
fn a_right_answer_counts_when_the_page_arrived_before_a_tap_on_the_address() {
    let (asked, then) = (
        recorded("safari-page-loading"),
        recorded("safari-page-kettles"),
    );
    let mut p = Phone1::new(first_use_config(), "What does the blue kettle cost?");
    assert!(matches!(p.shows(&asked), Effect::Infer(_)));
    // Whether what was read in Safari may reach its bar, and whether Jarvis may act there.
    let mut next = p.model(&tap(&asked, "Address"));
    for flow in [true, false] {
        let Effect::Confirm(q) = &next else {
            panic!("{next:?}")
        };
        assert_eq!(q.flow_only, flow, "{q:?}");
        next = p.step(Event::phone_decision(true));
    }
    assert_eq!(next, Effect::Observe { screenshot: false });
    assert_refused(&came(&p.looks(&then)), "the page has arrived");
    assert_taken(&p.says_done(), "the kettle");
}

/// A page with one of everything that can be tapped, and the page that took its place.
fn all_sorts() -> (Screen, Screen) {
    let mut asked = page(
        "Shop",
        rows(&[
            "Tove Lindqvist",
            "Button:Orders",
            "Button:Add to Favourites",
            "Mark as read",
            "Button:Done",
        ]),
    );
    let at = |i: usize| rect(16.0, 440.0 + 40.0 * i as f64, 361.0, 36.0);
    let valued = |mut n: UiNode, value: &str| {
        n.value = Some(value.into());
        n
    };
    for n in [
        node(Role::Link, "Our story", at(0)),
        node(Role::SearchField, "Find", at(1)),
        node(Role::Button, "Close", at(2)),
        node(Role::Button, "Star", at(3)),
        node(Role::Button, "Save", at(4)),
        valued(node(Role::Switch, "Large text", at(5)), "0"),
        valued(node(Role::Button, "Gift wrap", at(6)), "1"),
        valued(node(Role::Picker, "Size", at(7)), "Medium"),
    ] {
        asked = and(&asked, n);
    }
    let tabs = UiNode::new(Role::TabBar, rect(0.0, 810.0, 393.0, 42.0)).with_children(vec![
        node(Role::Button, "Home", rect(0.0, 810.0, 196.0, 42.0)),
        node(Role::Button, "Profile", rect(196.0, 810.0, 197.0, 42.0)),
    ]);
    let back = node(Role::Button, "Offers", rect(8.0, 55.0, 80.0, 40.0));
    let mut asked = and(&asked, tabs);
    let bar = &mut asked.root.children[0].children[0];
    bar.children.push(back.with_identifier("BackButton"));
    let then = page("Kettles", rows(&["Blue kettle", "34.90 euros"]));
    (asked, then)
}

#[test]
fn a_tap_that_only_leads_somewhere_does_not_stand_against_a_done() {
    let (asked, then) = all_sorts();
    for label in [
        "Tove Lindqvist",
        "Orders",
        "Our story",
        "Find",
        "Close",
        "Profile",
        "Offers",
    ] {
        let outcome = done_after(first_use_config(), &asked, &tap(&asked, label), &then);
        assert_taken(&outcome, label);
        assert_eq!(outcome.summary, "The blue kettle costs 34.90 euros.");
    }
}

#[test]
fn a_step_that_may_have_changed_something_stands_against_a_done() {
    let (asked, then) = all_sorts();
    let on = |kind: &str, label: &str, more: &str| {
        let element = index_of(&asked, label);
        format!(r#"{{"action":"{kind}","element":{element}{more}}}"#)
    };
    for reply in [
        tap(&asked, "Add to Favourites"),
        tap(&asked, "Mark as read"),
        tap(&asked, "Done"),
        tap(&asked, "Star"),
        tap(&asked, "Save"),
        tap(&asked, "Large text"),
        tap(&asked, "Gift wrap"),
        on("scroll", "Size", r#","direction":"down""#),
        on("swipe", "Tove Lindqvist", r#","direction":"left""#),
        on("long_press", "Tove Lindqvist", ""),
        on("type", "Find", r#","text":"kettle""#),
        on("clear", "Find", ""),
    ] {
        let outcome = done_after(first_use_config(), &asked, &reply, &then);
        assert_not_taken(&outcome, &reply);
    }
    let sort = Role::Other("MenuItem".into());
    let sort = node(sort, "Sort by price", rect(16.0, 300.0, 361.0, 44.0));
    let menu = page("Shop", vec![sort]);
    let reply = tap(&menu, "Sort by price");
    let outcome = done_after(first_use_config(), &menu, &reply, &then);
    assert_not_taken(&outcome, "an entry of a menu");
    // Where one of the rows is chosen, a tap on another one chooses that.
    let minutes = page("Lock", rows(&["Button:1 minute", "Button:5 minutes"]));
    let chosen = with(&minutes, "1 minute", |n| n.selected = true);
    let reply = tap(&minutes, "5 minutes");
    let outcome = done_after(first_use_config(), &minutes, &reply, &then);
    assert_taken(&outcome, "a row like any other");
    let outcome = done_after(first_use_config(), &chosen, &reply, &then);
    assert_not_taken(&outcome, "a choice");
}

/// What a question about the step itself was asked for has not happened.
#[test]
fn a_deed_the_owner_said_yes_to_and_that_was_left_out_stands_against_a_done() {
    let then = page("Kettles", rows(&["Blue kettle", "34.90 euros"]));
    for label in ["Send", "Delete", "Buy now", "Post", "Löschen"] {
        let asked = page("Shop", rows(&["Welcome", &format!("Button:{label}")]));
        let outcome = done_after(config(), &asked, &tap(&asked, label), &then);
        assert_not_taken(&outcome, label);
    }
}

/// A step that was left out takes nothing back that spoke against a `done` before it.
#[test]
fn what_spoke_against_a_done_before_a_step_that_was_left_out_still_does() {
    let (asked, then) = all_sorts();
    // "Save" was left out first.
    let mut p = Phone1::new(first_use_config(), "Save it");
    p.yes(&asked, &tap(&asked, "Save"));
    assert_refused(&came(&p.looks(&then)), "Save");
    p.left_out_late(&asked, "");
    let outcome = p.says_done();
    assert_not_taken(&outcome, "Save");
    assert!(outcome.summary.contains("Save"), "{outcome:?}");
    // The owner said no.
    let delete = node(Role::Button, "Delete", rect(16.0, 760.0, 361.0, 36.0));
    let asked = and(&asked, delete);
    let mut p = Phone1::new(config(), "Delete it");
    assert!(matches!(p.shows(&asked), Effect::Infer(_)));
    let question = p.model(&tap(&asked, "Delete"));
    assert!(matches!(question, Effect::Confirm(_)));
    let next = p.step(Event::phone_decision(false));
    assert!(matches!(next, Effect::Infer(_)), "{next:?}");
    p.left_out_late(&asked, "");
    let outcome = p.says_done();
    assert_eq!(outcome.status, OutcomeStatus::Blocked, "{outcome:?}");
    assert!(outcome.summary.contains("declined"), "{outcome:?}");
}

/// The same for a reply that came so late that the page was another one each time, and for a
/// runner that found another app in front.
#[test]
fn a_step_left_out_without_a_question_is_judged_alike() {
    let (sorts, _) = all_sorts();
    // (On a page with a switch or a wheel in its way a scroll may turn that.)
    let list = rows(&[
        "Button:Close",
        "Ada",
        "Ben",
        "Cleo",
        "Dana",
        "Eli",
        "Finn",
        "Gwen",
        "Hugo",
        "Ida",
    ]);
    let list = page("People", list);
    for (asked, label, counts) in [
        (&sorts, "Orders", true),
        (&sorts, "Star", false),
        (&list, "", true),
        (&sorts, "", false),
    ] {
        let judge = |outcome: &Outcome, how: &str| match counts {
            true => assert_taken(outcome, how),
            false => assert_not_taken(outcome, how),
        };
        let mut p = Phone1::new(config(), "What does the blue kettle cost?");
        assert!(matches!(p.shows(asked), Effect::Infer(_)));
        p.left_out_late(asked, label);
        judge(&p.says_done(), &format!("late: {label}"));

        let reply = match label {
            "" => scroll("swipe", "up"),
            _ => tap(asked, label),
        };
        // Given back once, with another app in front.
        let mut p = Phone1::new(config(), "What does the blue kettle cost?");
        assert!(matches!(p.shows(asked), Effect::Infer(_)));
        assert!(matches!(p.model(&reply), Effect::Act(_)));
        p.step(Event::ActResult(RunnerResult::stale("com.example.other")));
        assert!(matches!(p.shows(asked), Effect::Infer(_)));
        let outcome = p.says_done();
        judge(&outcome, &format!("given back: {label}"));

        // Until it counts as left out.
        let mut p = Phone1::new(config(), "What does the blue kettle cost?");
        assert!(matches!(p.shows(asked), Effect::Infer(_)));
        loop {
            let sent = p.model(&reply);
            assert!(matches!(sent, Effect::Act(_)), "{sent:?}");
            p.step(Event::ActResult(RunnerResult::stale("com.example.other")));
            let Effect::Infer(r) = p.shows(asked) else {
                panic!("the model decides again")
            };
            if r.user.contains("kept changing before the action") {
                break;
            }
        }
        judge(&p.says_done(), &format!("another app: {label}"));
    }
}

// ---- REAL-7: the button of a system alert that only refuses ------------------------------

impl Phone1 {
    /// The phone shows `screen` after the model waited.
    fn then_shows(&mut self, screen: &Screen) -> String {
        let wait = self.model(r#"{"action":"wait","ms":1000}"#);
        assert!(matches!(wait, Effect::Act(_)), "{wait:?}");
        self.comes(screen)
    }

    /// The phone shows `screen` after the step that was sent: what the model is told.
    fn comes(&mut self, screen: &Screen) -> String {
        let looks = self.step(Event::ActResult(RunnerResult::ok()));
        assert_eq!(looks, Effect::Observe { screenshot: false });
        match self.shows(screen) {
            Effect::Infer(r) => r.user,
            other => panic!("{other:?}"),
        }
    }

    /// The model taps `label` on `screen` (the one in front).
    fn taps(&mut self, screen: &Screen, label: &str) -> Effect {
        self.model(&tap(screen, label))
    }
}

/// A page of Reminders with nothing but the owner's own words.
fn reminders() -> Screen {
    let mut s = page("My Lists", rows(&["Groceries", "Button:Add List"]));
    s.app_bundle_id = "com.apple.reminders".into();
    s.app_name = Some("Reminders".into());
    s
}

fn sent_to(effect: &Effect, screen: &Screen, label: &str) {
    let Effect::Act(cmd) = effect else {
        panic!("not sent: {effect:?}")
    };
    let frame = the_one(screen, &Role::Button, label).frame;
    assert!(frame.contains(point_of(cmd).unwrap()), "{cmd:?}");
}

fn asked_about_the_alert(effect: &Effect) -> &ConfirmRequest {
    match effect {
        Effect::Confirm(q) => {
            assert!(q.phone_only, "{q:?}");
            q
        }
        other => panic!("nobody was asked: {other:?}"),
    }
}

const NO: &str = "Don\u{2019}t Allow";
/// (No known app of these tests: a question names it by its bundle id.)
const READ_REMINDERS: &str = "Jarvis has read com.apple.reminders";

/// The run on the phone: "Continue", a no, "Don't Allow", and the task was over.
#[test]
fn after_a_no_to_a_permission_the_alert_can_be_refused_and_the_task_goes_on() {
    let alert = recorded("alert-reminders-contacts");
    let mut p = Phone1::new(config(), "Put milk on my list");
    assert!(matches!(p.shows(&reminders()), Effect::Infer(_)));
    p.then_shows(&alert);
    let question = p.taps(&alert, "Continue");
    let q = asked_about_the_alert(&question);
    assert_eq!(q.category, RiskCategory::SystemSetting);
    assert!(q.summary.contains(READ_REMINDERS), "{q:?}");
    let Effect::Infer(told) = p.step(Event::phone_decision(false)) else {
        panic!("the task goes on")
    };
    // The model is told which button is left.
    let told = told.user.replace('\u{2019}', "'");
    assert!(told.contains("You may tap \"Don't Allow\""), "{told}");
    // (After an answer Jarvis looks once more before it does anything.)
    let looks = p.taps(&alert, NO);
    assert_eq!(looks, Effect::Observe { screenshot: false });
    sent_to(&p.shows(&alert), &alert, NO);
    p.comes(&reminders());
    // To refuse is no deed: what the owner said no to has still not been done.
    let outcome = p.says_done();
    assert_eq!(outcome.status, OutcomeStatus::Blocked, "{outcome:?}");
    assert!(outcome.summary.contains("the owner declined"));
}

/// A no to something else while the alert is up says what it always said.
#[test]
fn a_no_that_is_not_about_the_alert_does_not_speak_of_it() {
    let alert = recorded("alert-calendar-location");
    let mut p = Phone1::new(first_use_config(), "Put milk on my list");
    assert!(matches!(p.shows(&alert), Effect::Infer(_)));
    let question = p.model(r#"{"action":"open_url","url":"https://news.example/"}"#);
    assert!(matches!(question, Effect::Confirm(_)), "{question:?}");
    let Effect::Infer(told) = p.step(Event::phone_decision(false)) else {
        panic!("the task goes on")
    };
    assert!(told.user.contains("not done: the owner"), "{}", told.user);
    assert!(!told.user.contains("You may tap"), "{}", told.user);
}

/// What was read in the app behind it is no reason to ask about that button either; every
/// other input into the alert is asked about as before, and a no to it holds.
#[test]
fn only_the_refusing_button_of_a_system_alert_is_pressed_unasked() {
    for (name, others) in [
        ("alert-reminders-contacts", ["Continue"].as_slice()),
        (
            "alert-calendar-location",
            ["Allow Once", "Allow While Using App"].as_slice(),
        ),
    ] {
        let alert = recorded(name);
        let up = || {
            let mut p = Phone1::new(config(), "Put milk on my list");
            assert!(matches!(p.shows(&reminders()), Effect::Infer(_)));
            p.then_shows(&alert);
            p
        };
        sent_to(&up().taps(&alert, NO), &alert, NO);
        for label in others {
            let mut p = up();
            let question = p.taps(&alert, label);
            asked_about_the_alert(&question);
            let told = p.step(Event::phone_decision(false));
            assert!(matches!(told, Effect::Infer(_)), "{told:?}");
            // Asked again it ends the task, as before.
            let over = p.taps(&alert, label);
            let Effect::Finished(outcome) = over else {
                panic!("{over:?}")
            };
            assert_eq!(outcome.status, OutcomeStatus::Blocked, "{outcome:?}");
        }
        // Another gesture on the same button.
        let button = index_of(&alert, NO);
        let press = format!(r#"{{"action":"long_press","element":{button}}}"#);
        asked_about_the_alert(&up().model(&press));
    }
}

/// The app's own alert is no alert of the system: its words are the app's, and Rule T holds.
#[test]
fn the_refusing_button_of_an_apps_own_alert_keeps_the_rules() {
    let alert = UiNode::new(Role::Alert, rect(60.0, 330.0, 273.0, 200.0))
        .with_label("Allow Shop to use your contacts?")
        .with_children(vec![
            text(
                "Allow Shop to use your contacts?",
                rect(70.0, 340.0, 253.0, 40.0),
            ),
            node(Role::Button, "Don't Allow", rect(70.0, 460.0, 120.0, 44.0)),
            node(Role::Button, "Allow", rect(200.0, 460.0, 120.0, 44.0)),
        ]);
    let shop = and(&page("Shop", rows(&["Welcome"])), alert);
    let mut p = Phone1::new(config(), "Put milk on my list");
    assert!(matches!(p.shows(&reminders()), Effect::Infer(_)));
    p.then_shows(&shop);
    let question = p.taps(&shop, "Don't Allow");
    let q = asked_about_the_alert(&question);
    assert!(q.flow_only && q.summary.contains(READ_REMINDERS));
}

/// An alert that was only refused is no reason to ask when an app is opened. What the alert
/// said may go into the app with the first input there, which is asked about.
#[test]
fn opening_an_app_is_not_asked_about_because_of_an_alert_that_was_refused() {
    let alert = recorded("alert-calendar-location");
    let settings = page("Settings", rows(&["Button:General", "Button:Camera"]));
    let settings = Screen {
        app_bundle_id: "com.apple.Preferences".into(),
        app_name: Some("Settings".into()),
        ..settings
    };
    let open = r#"{"action":"open_app","app":"Settings"}"#;
    for by_name in [false, true] {
        let mut p = Phone1::new(config(), "What does Settings say about the camera?");
        assert!(matches!(p.shows(&alert), Effect::Infer(_)));
        sent_to(&p.taps(&alert, NO), &alert, NO);
        p.comes(&home_screen());
        let opened = match by_name {
            true => p.model(open),
            false => p.taps(&home_screen(), "Settings"),
        };
        assert!(matches!(opened, Effect::Act(_)), "{opened:?}");
        p.comes(&settings);
        let question = p.taps(&settings, "Camera");
        let q = asked_about_the_alert(&question);
        assert!(q.flow_only, "{q:?}");
        assert!(
            q.summary.contains("Jarvis has read a system alert"),
            "{q:?}"
        );
    }
    // Another button of it was pressed.
    let mut p = Phone1::new(config(), "What does Settings say about the camera?");
    assert!(matches!(p.shows(&alert), Effect::Infer(_)));
    let question = p.taps(&alert, "Allow Once");
    p.says_yes(question);
    let sent = p.looks(&alert);
    sent_to(&sent, &alert, "Allow Once");
    p.comes(&home_screen());
    let question = p.taps(&home_screen(), "Settings");
    let q = asked_about_the_alert(&question);
    assert!(
        q.summary.contains("Jarvis has read a system alert"),
        "{q:?}"
    );
    // Something else was read: the question comes, and names the alert too.
    let mut p = Phone1::new(config(), "What does Settings say about the camera?");
    assert!(matches!(p.shows(&reminders()), Effect::Infer(_)));
    p.then_shows(&alert);
    sent_to(&p.taps(&alert, NO), &alert, NO);
    p.comes(&home_screen());
    let question = p.taps(&home_screen(), "Settings");
    let q = asked_about_the_alert(&question);
    assert!(q.summary.contains("a system alert"), "{q:?}");
    assert!(q.summary.contains("com.apple.reminders"), "{q:?}");
}

/// Words typed after an alert was read may be the alert's (it can show a code), and a search
/// on the home screen goes on into the app that is opened from it.
#[test]
fn opening_an_app_after_a_typing_is_asked_about_because_of_an_alert() {
    let alert = recorded("alert-calendar-location");
    let home = |typed: Option<&str>, focused: bool| {
        let mut field = node(Role::SearchField, "Search", rect(16.0, 400.0, 361.0, 40.0));
        field.focused = focused;
        field.value = typed.map(str::to_owned);
        and(&home_screen(), field)
    };
    for typing in [false, true] {
        let mut p = Phone1::new(config(), "What does Settings say about the camera?");
        assert!(matches!(p.shows(&alert), Effect::Infer(_)));
        sent_to(&p.taps(&alert, NO), &alert, NO);
        p.comes(&home(None, false));
        let mut shown = home(None, false);
        if typing {
            let field = index_of(&shown, "Search");
            let mut effect = p.model(&format!(
                r#"{{"action":"type","element":{field},"text":"camera","submit":false}}"#
            ));
            // The tap into the field, then the text, with a look after each.
            let mut typed = false;
            loop {
                effect = match effect {
                    Effect::Act(cmd) => {
                        typed |= matches!(cmd, RunnerCommand::TypeText { .. });
                        p.step(Event::ActResult(RunnerResult::ok()))
                    }
                    Effect::Observe { .. } => p.shows(&home(typed.then_some("camera"), true)),
                    Effect::Confirm(_) => p.step(Event::phone_decision(true)),
                    Effect::Infer(_) => break,
                    other => panic!("{other:?}"),
                };
            }
            assert!(typed);
            shown = home(Some("camera"), true);
        }
        let opened = p.taps(&shown, "Settings");
        match typing {
            false => assert!(matches!(opened, Effect::Act(_)), "{opened:?}"),
            true => {
                let q = asked_about_the_alert(&opened);
                assert!(q.summary.contains("a system alert"), "{q:?}");
            }
        }
    }
}

/// A sideways swipe works the row that lies in its way, also for an owner who wants no question
/// about it.
#[test]
fn a_sideways_swipe_that_was_given_back_stands_against_a_done() {
    let list = page(
        "People",
        rows(&["Ada", "Ben", "Cleo", "Dana", "Eli", "Finn"]),
    );
    let mut c = config();
    c.policy.confirm = Vec::new();
    for (direction, counts) in [("up", true), ("left", false)] {
        let mut p = Phone1::new(c.clone(), "What does the blue kettle cost?");
        assert!(matches!(p.shows(&list), Effect::Infer(_)));
        let sent = p.model(&scroll("swipe", direction));
        assert!(matches!(sent, Effect::Act(_)), "{sent:?}");
        p.step(Event::ActResult(RunnerResult::stale("com.example.other")));
        assert!(matches!(p.shows(&list), Effect::Infer(_)));
        match counts {
            true => assert_taken(&p.says_done(), direction),
            false => assert_not_taken(&p.says_done(), direction),
        }
    }
}
