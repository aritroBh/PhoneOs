//! The step after the owner's yes on random pages that change meanwhile (REAL-5 of
//! `docs/reviews/2026-12-24/real-tasks.md`). Every entry of a page has an identity the core
//! does not see. Entries come, go, trade places, are replaced, lose or get their button;
//! headings change their letter case, a counter counts, the list scrolls, a sheet comes up.
//!
//! - Whatever was asked: what is pressed is the button of the entry the owner was asked about.
//! - Asked about what the step does, it is pressed only on the screen it was asked on, letter
//!   case outside its own words aside.
//! - Asked about the first use of the app, the step still goes on often enough to be of use:
//!   in a list of buttons, such as Settings, when a row came or went, and on any page when
//!   nothing next to the button is different.
//!
//! `AFTER_YES_CASES` sets the number of pages, from `AFTER_YES_FIRST` on; `AFTER_YES_SEED` runs
//! one.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::compact;
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Effect, Event, ModelOutput, Observation, Rect, Role, RunnerCommand, RunnerResult, Screen,
    SessionConfig, TaskSpec, TimedEvent, UiNode,
};

/// One entry of the list.
#[derive(Debug, Clone)]
struct Card {
    /// Never used twice: which entry it really is.
    id: usize,
    name: String,
    /// What else it says, a line each.
    more: Vec<&'static str>,
    /// It has the button.
    button: bool,
}

/// How a page draws its entries.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Drawn {
    /// Each a cell with its texts and its button in it.
    Cells,
    /// Each a group without a name.
    Groups,
    /// Its name in a cell, the rest in another one.
    Halves,
    /// Every line of an entry a cell of its own.
    Lines,
    /// The same, and the name is a button too.
    Names,
    /// The same as `Lines`, and the button is a cell with a text.
    Words,
    /// All texts and buttons side by side.
    Flat,
    /// Settings: an entry is a button with its name, which fills a cell, and has an identifier
    /// of its own.
    Menu,
}

const DRAWN: [Drawn; 8] = [
    Drawn::Cells,
    Drawn::Groups,
    Drawn::Halves,
    Drawn::Lines,
    Drawn::Names,
    Drawn::Words,
    Drawn::Flat,
    Drawn::Menu,
];

#[derive(Debug, Clone)]
struct Page {
    title: String,
    heading: String,
    count: u32,
    cards: Vec<Card>,
    /// The first line that is shown.
    top: usize,
    drawn: Drawn,
    sheet: bool,
}

const NAMES: [&str; 6] = ["Milk", "Eggs", "Bread", "Rice", "Honey", "Tea"];
const MORE: [&str; 5] = ["$3", "$5", "Fresh", "New", "In stock"];
const LINE: f64 = 40.0;
/// Lines that fit on the screen.
const SHOWN: usize = 17;

fn some(r: &mut Rng, n: usize) -> usize {
    usize::try_from(r.below(n.max(1) as u64)).unwrap()
}

fn named(r: &mut Rng, next: &mut usize) -> (usize, String) {
    *next += 1;
    (*next, format!("{} {next}", r.pick(&NAMES)))
}

fn card(r: &mut Rng, next: &mut usize) -> Card {
    let (id, name) = named(r, next);
    Card {
        id,
        name,
        more: (0..r.below(4)).map(|_| *r.pick(&MORE)).collect(),
        button: r.chance(35),
    }
}

/// The name of an entry's button on `p`.
fn button_of(p: &Page, c: &Card, label: &str) -> Option<String> {
    match p.drawn {
        Drawn::Menu => Some(c.name.clone()),
        _ => c.button.then(|| label.to_owned()),
    }
}

/// The page, and where each entry's button is.
fn drawn(p: &Page, label: &str) -> (Screen, Vec<(usize, Rect)>) {
    let line = |y: f64| rect(16.0, y, 361.0, 30.0);
    let cell = |inside: Vec<UiNode>, y: f64| {
        let height = LINE * inside.len() as f64;
        UiNode::new(Role::Cell, rect(0.0, y, 393.0, height)).with_children(inside)
    };
    let mut list: Vec<UiNode> = Vec::new();
    let mut buttons = Vec::new();
    let mut at = 0usize;
    // Where the next `lines` go, if they can be seen.
    let mut place = |lines: usize| {
        let y = at.checked_sub(p.top).filter(|l| l + lines <= SHOWN);
        at += lines;
        y.map(|l| 150.0 + LINE * l as f64)
    };
    if let Some(y) = place(1) {
        let heading = text(&p.heading, line(y));
        list.push(match p.drawn {
            Drawn::Groups | Drawn::Flat => heading,
            _ => cell(vec![heading], y),
        });
    }
    for c in &p.cards {
        // The parts of the entry: each is seen as a whole or not at all.
        let mut lines: Vec<(bool, &str)> = Vec::new();
        if p.drawn != Drawn::Menu {
            lines.push((false, &c.name));
            lines.extend(c.more.iter().map(|m| (false, *m)));
        }
        let button = button_of(p, c, label);
        lines.extend(button.as_deref().map(|b| (true, b)));
        let whole = lines.len();
        let parts: Vec<Vec<(bool, &str)>> = match p.drawn {
            Drawn::Cells | Drawn::Groups => vec![lines],
            Drawn::Halves if whole > 1 => {
                let rest = lines.split_off(1);
                vec![lines, rest]
            }
            _ => lines.into_iter().map(|l| vec![l]).collect(),
        };
        for (i, part) in parts.into_iter().enumerate() {
            let Some(y) = place(part.len()) else { continue };
            let nodes: Vec<UiNode> = part
                .iter()
                .enumerate()
                .map(|(i, (is_button, words))| {
                    let frame = line(y + LINE * i as f64);
                    if *is_button {
                        buttons.push((c.id, frame));
                    }
                    let own = match p.drawn {
                        Drawn::Menu => format!("row.{}", c.id),
                        _ if *is_button => "add".to_owned(),
                        _ => "name".to_owned(),
                    };
                    match (is_button, p.drawn) {
                        (true, Drawn::Words) => text(words, frame),
                        (true, _) => node(Role::Button, words, frame).with_identifier(&own),
                        _ => text(words, frame),
                    }
                })
                .map(|n| match (i, p.drawn) {
                    (0, Drawn::Names) => {
                        node(Role::Button, &c.name, line(y)).with_identifier("name")
                    }
                    _ => n,
                })
                .collect();
            match p.drawn {
                Drawn::Flat => list.extend(nodes),
                Drawn::Groups => list.push(
                    UiNode::new(
                        Role::Other("Other".into()),
                        rect(0.0, y, 393.0, LINE * nodes.len() as f64),
                    )
                    .with_children(nodes),
                ),
                _ => list.push(cell(nodes, y)),
            }
        }
    }
    let counter = format!("Basket ({})", p.count);
    let bar = UiNode::new(Role::NavigationBar, rect(0.0, 50.0, 393.0, 50.0)).with_children(vec![
        text(&p.title, rect(16.0, 60.0, 200.0, 30.0)),
        node(Role::Button, &counter, rect(260.0, 60.0, 120.0, 30.0)),
    ]);
    let mut views = vec![
        UiNode::new(Role::CollectionView, rect(0.0, 100.0, 393.0, 752.0)).with_children(list),
        bar,
    ];
    if p.sheet {
        let close = node(Role::Button, "Close", rect(70.0, 110.0, 253.0, 30.0));
        let popover = Role::Other("Popover".into());
        views.push(UiNode::new(popover, rect(60.0, 105.0, 273.0, 40.0)).with_children(vec![close]));
    }
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(views);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label("Shop")
        .with_children(vec![window]);
    (screen("com.example.shop", "Shop", root, false), buttons)
}

/// Whether `words` stand somewhere on `screen`.
fn shows(screen: &Screen, words: &str) -> bool {
    compact(screen)
        .elements
        .iter()
        .any(|e| e.label.contains(words))
}

/// What happened on a page between the question and the look after the yes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    Case,
    Came,
    Went,
    Replaced,
    Swapped,
    Button,
    Counted,
    Scrolled,
    Sheet,
    Left,
}

const CHANGES: [Change; 13] = [
    Change::Case,
    Change::Case,
    Change::Came,
    Change::Came,
    Change::Came,
    Change::Went,
    Change::Replaced,
    Change::Swapped,
    Change::Button,
    Change::Button,
    Change::Counted,
    Change::Scrolled,
    Change::Sheet,
];

fn change(p: &mut Page, r: &mut Rng, next: &mut usize) -> Change {
    let what = match r.chance(3) {
        true => Change::Left,
        false => *r.pick(&CHANGES),
    };
    let i = some(r, p.cards.len());
    let one = p.cards.get_mut(i);
    match (what, one) {
        (Change::Case, _) => {
            p.heading = match p.heading.starts_with(char::is_uppercase) {
                true => p.heading.to_lowercase(),
                false => p.heading.to_uppercase(),
            }
        }
        (Change::Came, _) => {
            let c = card(r, next);
            p.cards.insert(some(r, p.cards.len() + 1), c);
        }
        (Change::Went, Some(_)) => {
            p.cards.remove(i);
        }
        // Another entry that says the same but for its name.
        (Change::Replaced, Some(c)) => (c.id, c.name) = named(r, next),
        (Change::Swapped, Some(_)) => {
            let j = some(r, p.cards.len());
            p.cards.swap(i, j);
        }
        (Change::Button, Some(c)) => c.button = !c.button,
        (Change::Scrolled, _) => p.top = some(r, 6),
        (Change::Sheet, _) => p.sheet = true,
        (Change::Left, _) => p.title = format!("Shelf {}", some(r, 100)),
        _ => p.count += 1,
    }
    what
}

struct Seen {
    drawn: Drawn,
    pressed: bool,
    changes: Vec<Change>,
    /// The two screens are the same but for letter case.
    same: bool,
}

/// One page: the button of one entry is approved, the page changes, the look after the yes.
fn one(seed: u64, label: &str, first_use: bool) -> Option<Seen> {
    let mut r = Rng::new(seed);
    let mut next = 0usize;
    let mut p = Page {
        title: "Shelf".into(),
        heading: "A".into(),
        count: 0,
        cards: (0..1 + r.below(5))
            .map(|_| card(&mut r, &mut next))
            .collect(),
        top: some(&mut r, 3),
        drawn: *r.pick(&DRAWN),
        sheet: false,
    };
    let (asked, mut buttons) = drawn(&p, label);
    // Whose button it is has to be there to be read, or nobody could tell it from another's.
    let named = |id: &usize| {
        p.cards
            .iter()
            .any(|c| c.id == *id && shows(&asked, &c.name))
    };
    buttons.retain(|(id, _)| named(id));
    if buttons.is_empty() {
        return None;
    }
    let (id, frame) = *r.pick(&buttons);
    let view = compact(&asked);
    let target = view
        .elements
        .iter()
        .find(|e| e.frame.contains(frame.center()) && e.label != p.title)
        .expect("the button is listed");

    let mut config = SessionConfig::default();
    config.policy.first_use_approval = first_use;
    let mut s = Session::new(config, TaskSpec::new("t", "Do it"), MemoryStore::new());
    let mut now = 1_000u64;
    let mut step = |e: Event| {
        now += 50;
        s.step(TimedEvent::new(now, e))
    };
    let look = |s: &Screen| Event::Observed(Observation::new(s.clone()));
    step(Event::Start);
    assert!(matches!(step(look(&asked)), Effect::Infer(_)));
    let reply = format!(r#"{{"action":"tap","element":{}}}"#, target.index);
    let mut effect = step(Event::ModelOutput(ModelOutput { text: reply }));
    let mut questions = 0;
    while let Effect::Confirm(_) = effect {
        questions += 1;
        effect = step(Event::phone_decision(true));
    }
    if questions == 0 {
        // (An entry of a menu deletes nothing.)
        assert!(!first_use && p.drawn == Drawn::Menu, "seed {seed}");
        return None;
    }
    assert_eq!(questions, 1, "seed {seed}");

    let before = p.clone();
    let changes: Vec<Change> = (0..1 + r.below(3))
        .map(|_| change(&mut p, &mut r, &mut next))
        .collect();
    let (then, buttons) = drawn(&p, label);
    // (Two changes may cancel each other out.)
    let small = |p: &Page| {
        let mut p = p.clone();
        p.heading.make_ascii_lowercase();
        drawn(&p, label).0
    };
    let same = small(&before) == small(&p);
    effect = step(look(&then));
    if let Effect::Act(RunnerCommand::Wait { .. }) = effect {
        step(Event::ActResult(RunnerResult::ok()));
        effect = step(look(&then));
    }
    let pressed = match effect {
        Effect::Act(RunnerCommand::Tap { x, y, .. }) => {
            let hit = buttons
                .iter()
                .find(|(_, at)| (at.center().y - y).abs() < LINE / 2.0);
            assert_eq!(
                hit.map(|h| h.0),
                Some(id),
                "seed {seed}: pressed at {x}, {y}, {changes:?}\n{before:?}\n{p:?}"
            );
            true
        }
        Effect::Infer(_) => false,
        other => panic!("seed {seed}: {other:?}"),
    };
    Some(Seen {
        drawn: p.drawn,
        pressed,
        changes,
        same,
    })
}

fn seeds() -> std::ops::RangeInclusive<u64> {
    let env = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u64>().ok());
    match env("AFTER_YES_SEED") {
        Some(one) => one..=one,
        None => {
            let first = env("AFTER_YES_FIRST").unwrap_or(1);
            first..=first + env("AFTER_YES_CASES").unwrap_or(6_000)
        }
    }
}

#[test]
fn after_a_yes_to_the_app_the_same_control_is_pressed_or_none() {
    let mut pages = 0u32;
    // Per way of drawing: pages where one entry came or went, or where the counter in the bar
    // counted, and how many of the steps went on.
    let mut went_on = DRAWN.map(|d| (d, [0u32; 2], [0u32; 2]));
    for seed in seeds() {
        let Some(seen) = one(seed, "Add", true) else {
            continue;
        };
        pages += 1;
        let (_, entry, counter) = went_on.iter_mut().find(|w| w.0 == seen.drawn).unwrap();
        let count = match seen.changes.as_slice() {
            [Change::Came | Change::Went] => entry,
            [Change::Counted] => counter,
            _ => continue,
        };
        count[0] += 1;
        count[1] += u32::from(seen.pressed);
    }
    println!("{pages} pages");
    for (d, entry, counter) in went_on {
        println!("{d:?}: an entry came or went {entry:?}, the counter {counter:?}");
        if pages > 3_000 {
            assert!(counter[1] * 3 > counter[0], "{d:?}");
            assert!(d != Drawn::Menu || entry[1] * 3 > entry[0], "{d:?}");
        }
    }
}

#[test]
fn after_a_yes_to_what_a_step_does_only_letter_case_may_be_another() {
    let (mut pages, mut same) = (0u32, 0u32);
    for seed in seeds() {
        let Some(seen) = one(seed, "Delete", false) else {
            continue;
        };
        pages += 1;
        same += u32::from(seen.same);
        assert_eq!(seen.pressed, seen.same, "seed {seed}: {:?}", seen.changes);
    }
    println!("{pages} pages, {same} the same but for letter case");
    assert!(pages < 500 || same > 50, "{same}");
}
