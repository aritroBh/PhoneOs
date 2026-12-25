//! The conversation with the model (`Session::conversing`): what its turns say, replayed as a
//! model reads them, on random pages whose controls have an identity the core does not see.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::collections::{BTreeMap, BTreeSet};

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::{compact, compact_view, estimate_tokens, render};
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::fixtures::{rect, IPHONE_SIZE};
use jarvis_proto::{
    ChatTurn, Effect, Event, ModelOutput, ModelRequest, Observation, Orientation, Role,
    RunnerCommand, RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, UiNode,
};

// ---- the reader: what a model knows of the screen from the conversation -------------------

/// The screen as the turns leave it.
#[derive(Debug, Default, Clone, PartialEq)]
struct Told {
    /// The lines above the rows.
    head: Vec<String>,
    /// Number and text of every row, top to bottom.
    rows: Vec<(u32, String)>,
    /// The lines below the rows.
    foot: Vec<String>,
}

fn numbered(line: &str) -> Option<(u32, String)> {
    let (n, text) = line.strip_prefix('[')?.split_once("] ")?;
    Some((n.parse().ok()?, text.to_owned()))
}

/// `[7]-[9] [12]` as 7, 8, 9, 12.
fn listed(ranges: &str) -> Vec<u32> {
    let number = |s: &str| s.trim_matches(['[', ']']).parse::<u32>().unwrap();
    ranges
        .split_whitespace()
        .flat_map(|part| match part.split_once('-') {
            Some((a, b)) => (number(a)..=number(b)).collect::<Vec<_>>(),
            None => vec![number(part)],
        })
        .collect()
}

impl Told {
    /// Reads one data block.
    fn read(&mut self, block: &[&str]) {
        if block.first().is_some_and(|l| l.starts_with("App: ")) {
            *self = Told::default();
            for line in block {
                match numbered(line) {
                    Some(row) => self.rows.push(row),
                    None if self.rows.is_empty() && !line.contains("scroll down") => {
                        self.head.push((*line).to_owned());
                    }
                    None => self.foot.push((*line).to_owned()),
                }
            }
            return;
        }
        // Where the next new row goes.
        let mut at = 0;
        for line in block {
            let after = |n: u32, rows: &[(u32, String)]| {
                rows.iter().position(|r| r.0 == n).expect("an unknown row") + 1
            };
            if let Some(rest) = line.strip_prefix("now ") {
                let (n, text) = numbered(rest).unwrap();
                let i = after(n, &self.rows) - 1;
                self.rows[i].1 = text;
            } else if let Some(rest) = line.strip_prefix("new after ") {
                at = after(listed(rest.trim_end_matches(':'))[0], &self.rows);
            } else if *line == "new at the top:" {
                at = 0;
            } else if let Some(rest) = line.strip_prefix("gone: ") {
                for n in listed(rest) {
                    let i = after(n, &self.rows) - 1;
                    self.rows.remove(i);
                }
            } else if let Some(row) = numbered(line) {
                self.rows.insert(at, row);
                at += 1;
            } else if *line == "Keyboard: hidden" {
                self.head.retain(|l| !l.starts_with("Keyboard: "));
            } else if line.starts_with("Keyboard: ") {
                self.head.retain(|l| !l.starts_with("Keyboard: "));
                self.head.insert(1, (*line).to_owned());
            } else if *line == "the top of the list" {
                self.head.retain(|l| !l.starts_with("… more above"));
            } else if line.starts_with("… more above") {
                self.head.push((*line).to_owned());
            } else if *line == "the end of the list" {
                self.foot.clear();
            } else if line.starts_with("… ") {
                self.foot = vec![(*line).to_owned()];
            } else {
                panic!("a line no reader knows: {line:?}");
            }
        }
    }
}

/// What a model that reads the whole request knows.
fn told(request: &ModelRequest) -> Told {
    let mut out = Told::default();
    let texts = request.turns.iter().map(|t| &t.user).chain([&request.user]);
    for text in texts {
        let mut block: Option<Vec<&str>> = None;
        for line in text.lines() {
            match line {
                "<<<SCREEN_DATA>>>" => block = Some(Vec::new()),
                "<<<END_SCREEN_DATA>>>" => out.read(&block.take().unwrap()),
                _ => {
                    if let Some(b) = &mut block {
                        b.push(line);
                    }
                }
            }
        }
    }
    out
}

// ---- the phone: pages whose nodes have an identity ----------------------------------------

/// One entry of a list: a card with its own texts and controls.
#[derive(Debug, Clone)]
struct Card {
    /// Never used twice: the ground truth.
    id: u64,
    name: String,
    price: Option<&'static str>,
    note: Option<&'static str>,
    switch: Option<bool>,
    controls: Vec<&'static str>,
}

#[derive(Debug, Clone)]
struct Page {
    id: u64,
    title: String,
    count: u32,
    cards: Vec<Card>,
    /// The first card shown.
    top: usize,
    /// The cards are groups in the tree (else their nodes lie side by side).
    grouped: bool,
    field: String,
    keyboard: bool,
}

const NAMES: [&str; 12] = [
    "Milk", "Eggs", "Bread", "Butter", "Rice", "Honey", "Apples", "Pasta", "Tea", "Salt", "Soap",
    "Cheese",
];
/// Cards shown at once, and their height.
const SHOWN: usize = 5;
const CARD: f64 = 110.0;

fn card(r: &mut Rng, next: &mut u64) -> Card {
    *next += 1;
    let sets: [&[&str]; 5] = [
        &["Add"],
        &["Add", "Remove"],
        &["Minus", "Plus"],
        &[],
        &["Add"],
    ];
    Card {
        id: *next,
        name: format!("{} {}", r.pick(&NAMES), next),
        price: r.chance(60).then(|| *r.pick(&["$3", "$3", "$5"])),
        note: r.chance(40).then(|| *r.pick(&["In stock", "New"])),
        switch: r.chance(20).then_some(true),
        controls: r.pick(&sets).to_vec(),
    }
}

fn page(r: &mut Rng, next: &mut u64) -> Page {
    *next += 1;
    let id = *next;
    Page {
        id,
        title: format!("Shelf {id}"),
        count: 0,
        cards: (0..2 + r.below(10)).map(|_| card(r, next)).collect(),
        top: 0,
        grouped: r.chance(50),
        field: String::new(),
        keyboard: false,
    }
}

/// The screen and the identity of each of its nodes, in tree order.
fn screen(p: &Page) -> (Screen, Vec<u64>) {
    let mut ids = Vec::new();
    let leaf = |ids: &mut Vec<u64>, id: u64, role: Role, label: &str, frame| {
        ids.push(id);
        let mut n = UiNode::new(role, frame);
        n.label = Some(label.to_owned());
        n
    };
    let own = |k: u64| p.id * 1_000 + k;
    let mut root = UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0));
    root.label = Some("Shop".to_owned());
    ids.push(own(0));
    let title = leaf(
        &mut ids,
        own(1),
        Role::StaticText,
        &p.title,
        rect(16.0, 60.0, 200.0, 30.0),
    );
    // A label that counts: the same control in the app, another one for who reads it.
    let basket = leaf(
        &mut ids,
        own(100 + u64::from(p.count)),
        Role::Button,
        &format!("Basket ({})", p.count),
        rect(260.0, 60.0, 120.0, 30.0),
    );
    let mut field = leaf(
        &mut ids,
        own(2),
        Role::TextField,
        "Note",
        rect(16.0, 100.0, 361.0, 34.0),
    );
    field.value = (!p.field.is_empty()).then(|| p.field.clone());
    field.focused = p.keyboard;
    root.children = vec![title, basket, field];
    for (slot, c) in p.cards.iter().skip(p.top).take(SHOWN).enumerate() {
        let y = 150.0 + slot as f64 * CARD;
        let of = |k: u64| c.id * 1_000 + k;
        if p.grouped {
            ids.push(of(0));
        }
        let mut parts = vec![leaf(
            &mut ids,
            of(1),
            Role::StaticText,
            &c.name,
            rect(16.0, y, 200.0, 20.0),
        )];
        for (k, text) in [(2, c.price), (3, c.note)] {
            if let Some(text) = text {
                let line = rect(16.0, y + 24.0 * (k - 1) as f64, 200.0, 20.0);
                parts.push(leaf(&mut ids, of(k), Role::StaticText, text, line));
            }
        }
        if let Some(on) = c.switch {
            let mut s = leaf(
                &mut ids,
                of(4),
                Role::Switch,
                "Remind me",
                rect(16.0, y + 76.0, 100.0, 28.0),
            );
            s.value = Some(if on { "1" } else { "0" }.to_owned());
            parts.push(s);
        }
        for (k, label) in c.controls.iter().enumerate() {
            let at = rect(150.0 + 90.0 * k as f64, y + 76.0, 80.0, 28.0);
            parts.push(leaf(&mut ids, of(5 + k as u64), Role::Button, label, at));
        }
        if p.grouped {
            let mut group = UiNode::new(Role::Other("Other".into()), rect(0.0, y, 393.0, 106.0));
            group.children = parts;
            root.children.push(group);
        } else {
            root.children.extend(parts);
        }
    }
    let screen = Screen {
        tree_cut: false,
        app_bundle_id: "com.example.shop".into(),
        app_name: Some("Shop".into()),
        size: IPHONE_SIZE,
        root,
        keyboard_visible: p.keyboard,
        orientation: Orientation::Portrait,
    };
    (screen, ids)
}

/// Something happens on the page. True when Jarvis's own scroll did it.
fn change(p: &mut Page, r: &mut Rng, next: &mut u64) -> bool {
    let shown = p.cards.len().saturating_sub(p.top).min(SHOWN) as u64;
    let some = |r: &mut Rng| p.top + usize::try_from(r.below(shown.max(1))).unwrap();
    match r.below(12) {
        // Nothing.
        0 => {}
        // A value or a counter.
        1 | 2 => p.count += 1,
        3 => {
            let i = some(r);
            if let Some(Some(on)) = p.cards.get_mut(i).map(|c| c.switch.as_mut()) {
                *on = !*on;
            }
        }
        4 => p.field.push_str("so"),
        5 => p.keyboard = !p.keyboard,
        // An entry goes: the ones below move up, into its place.
        6 => {
            let i = some(r);
            if i < p.cards.len() {
                p.cards.remove(i);
            }
        }
        // One comes: the ones below move down.
        7 => {
            let i = some(r).min(p.cards.len());
            let c = card(r, next);
            p.cards.insert(i, c);
        }
        // Another takes its place, alike but for its name.
        8 => {
            let i = some(r);
            if let Some(c) = p.cards.get_mut(i) {
                *next += 1;
                c.id = *next;
                c.name = format!("{} {}", r.pick(&NAMES), next);
            }
        }
        // Two trade places.
        9 => {
            let (a, b) = (some(r), some(r));
            if a.max(b) < p.cards.len() {
                p.cards.swap(a, b);
            }
        }
        // Jarvis scrolls: other entries stand where these stood.
        10 => {
            let by = 1 + usize::try_from(r.below(3)).unwrap();
            p.top = (p.top + by).min(p.cards.len().saturating_sub(1));
            return true;
        }
        _ => *p = page(r, next),
    }
    false
}

// ---- driving a session --------------------------------------------------------------------

/// The most tokens a template puts around a turn and its reply (Qwen3.5).
const MARKS: u32 = 14;

/// A task in another script than the Latin one, where a character can be a token of its own:
/// more than the estimate has for it. (Without spaces, so that every character is one.)
const IN_HINDI: &str = "सामानटोकरीमेंडालोऔरसूचीदेखो";

/// The model's window, and what the estimate lacks for every copy of the task (tokens).
struct Room {
    window: u32,
    lacking: u32,
}

/// A session, and the room it has.
fn session(r: &mut Rng) -> (Session, Room) {
    let mut config = SessionConfig::default();
    config.policy.first_use_approval = false;
    config.policy.max_steps = 1_000;
    config.policy.max_consecutive_failures = 1_000;
    config.policy.max_duration_ms = u64::MAX;
    // From a window that holds a few turns to one that holds them all.
    let window = *r.pick(&[2_600, 4_096, 16_384]);
    config.model.context_tokens = window;
    // A long text to type gets a longer reply, and leaves the conversation less room.
    let (text, lacking) = if r.chance(20) {
        let characters = u32::try_from(IN_HINDI.chars().count()).unwrap();
        let lacking = characters - estimate_tokens(IN_HINDI);
        (IN_HINDI.to_owned(), lacking)
    } else {
        let times = *r.pick(&[1, 1, 30, 55]);
        ("Put the groceries in the basket. ".repeat(times), 0)
    };
    let task = TaskSpec::new("t", text);
    let session = Session::new(config, task, MemoryStore::new()).conversing();
    (session, Room { window, lacking })
}

fn look(screen: &Screen) -> Event {
    Event::Observed(Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

fn say(json: String) -> Event {
    Event::ModelOutput(ModelOutput { text: json })
}

/// How many cases a property tries (`CONVERSATIONS=<n>` for more).
fn cases(default: u64) -> u64 {
    std::env::var("CONVERSATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The rows, the lines above and below them, as a whole prompt shows this screen.
fn whole(screen: &Screen) -> Told {
    let text = render(&compact(screen), u32::MAX);
    let mut out = Told::default();
    out.read(&text.lines().collect::<Vec<_>>());
    out
}

/// On random pages where entries come, go, trade places, are replaced by ones that read alike,
/// scroll and count:
///
/// * the turns add up to exactly the screen in front (every row, its state and its place);
/// * a number never means another control than the one it was given to, from the first prompt
///   to the last, also after the conversation started afresh;
/// * the fixed prompt is the same in every request of a task, what was said is said again word
///   for word, and all of it fits the window together with the reply;
/// * a tap on a number lands on that control, and a number that is gone sends nothing;
/// * the progress names the row of the last action by that number;
/// * each request goes on from the one before, or starts afresh;
/// * a request whose reply never came (the phone locked, iOS suspended Jarvis) showed the model
///   nothing: the next one starts afresh.
#[test]
fn a_number_never_means_another_control_and_the_turns_add_up_to_the_screen() {
    let (mut said_again, mut kept_a_number, mut taps, mut refused, mut afresh) = (0, 0, 0, 0, 0);
    let mut unanswered = 0;
    for seed in 0..cases(150) {
        let mut r = Rng::new(seed);
        let mut next = 0u64;
        let mut p = page(&mut r, &mut next);
        let (mut s, room) = session(&mut r);
        let mut fixed: Option<String> = None;
        // The control each number was given to.
        let mut meant: BTreeMap<u32, u64> = BTreeMap::new();
        let mut last: Option<(ModelRequest, String)> = None;
        let mut now = 0u64;
        let mut effect = s.step(TimedEvent::new(now, Event::Start));
        let mut aimed: Option<jarvis_proto::Rect> = None;
        let mut wrong: Option<u32> = None;
        // The row the reply just given names.
        let mut named: Option<u32> = None;
        // The last request got no reply.
        let mut given_up = false;
        // What the session looked at last, and the identity of its nodes.
        let (mut tree, mut ids) = screen(&p);
        for _ in 0..120 {
            now += 10;
            let event = match effect {
                Effect::Observe { .. } => {
                    (tree, ids) = screen(&p);
                    look(&tree)
                }
                Effect::Act(command) => {
                    if let RunnerCommand::Tap { x, y, .. } = command {
                        let at = aimed.take().expect("a tap nobody asked for");
                        assert!(
                            at.contains(jarvis_proto::Point::new(x, y)),
                            "seed {seed}: the tap at ({x}, {y}) is not on {at:?}"
                        );
                        taps += 1;
                    }
                    assert_eq!(
                        wrong, None,
                        "seed {seed}: a number that is gone was acted on"
                    );
                    Event::ActResult(RunnerResult::ok())
                }
                Effect::Confirm(_) => Event::phone_decision(true),
                Effect::Infer(request) => {
                    let system = fixed.get_or_insert_with(|| request.system.clone());
                    assert_eq!(request.system, *system, "seed {seed}");
                    // The template puts its marks around every turn. A short task stands
                    // at the end of every turn, and at the start of the first.
                    let mut used = estimate_tokens(&request.system) + room.lacking;
                    for t in &request.turns {
                        used += estimate_tokens(&t.user) + estimate_tokens(&t.reply);
                        used += MARKS + room.lacking;
                    }
                    used += estimate_tokens(&request.user) + MARKS + room.lacking;
                    used += request.max_tokens;
                    assert!(
                        used <= room.window,
                        "seed {seed}: {used} tokens with the reply, for a window of {}",
                        room.window
                    );
                    let view = compact_view(&tree);
                    let known = told(&request);
                    let expected = whole(&tree);
                    let texts = |t: &Told| t.rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>();
                    assert_eq!(
                        texts(&known),
                        texts(&expected),
                        "seed {seed}: {}",
                        request.user
                    );
                    assert_eq!(known.head, expected.head, "seed {seed}: {}", request.user);
                    assert_eq!(known.foot, expected.foot, "seed {seed}: {}", request.user);
                    // The rows are the listed elements in order.
                    let mut numbers = BTreeSet::new();
                    for ((number, _), (e, source)) in known
                        .rows
                        .iter()
                        .zip(view.screen.elements.iter().zip(&view.sources))
                    {
                        let id = ids[usize::try_from(*source).unwrap()];
                        assert!(numbers.insert(*number), "seed {seed}: [{number}] twice");
                        let was = *meant.entry(*number).or_insert(id);
                        assert_eq!(
                            was, id,
                            "seed {seed}: [{number}] was another control\n{}",
                            request.user
                        );
                        assert_eq!(s.number_shown(e.index), Some(*number), "seed {seed}");
                    }
                    if let Some(n) = wrong.take() {
                        let all: String = request.user.clone();
                        assert!(
                            all.contains(&format!("there is no row [{n}] on the screen now")),
                            "seed {seed}: {all}"
                        );
                        refused += 1;
                    }
                    if let Some((before, reply)) = last.take() {
                        if request.turns.is_empty() {
                            afresh += 1;
                            assert!(request.user.starts_with("Task: "), "{}", request.user);
                        } else {
                            let mut goes_on = before.turns;
                            goes_on.push(ChatTurn {
                                user: before.user,
                                reply,
                            });
                            assert_eq!(request.turns, goes_on, "seed {seed}");
                            said_again += usize::from(request.user.contains("App: Shop"));
                            kept_a_number += usize::from(!request.user.contains("App: Shop"));
                        }
                    }
                    if std::mem::take(&mut given_up) {
                        assert!(request.turns.is_empty(), "seed {seed}: {}", request.user);
                        unanswered += 1;
                    }
                    let gone: Vec<u32> = meant
                        .keys()
                        .copied()
                        .filter(|n| !numbers.contains(n))
                        .collect();
                    if r.chance(6) {
                        given_up = true;
                        if r.chance(50) {
                            change(&mut p, &mut r, &mut next);
                        }
                        effect = s.step(TimedEvent::new(now, Event::DeviceUnlocked));
                        continue;
                    }
                    let reply = if r.chance(8) && !gone.is_empty() {
                        let n = *r.pick(&gone);
                        wrong = Some(n);
                        named = Some(n);
                        format!(r#"{{"action":"tap","element":{n}}}"#)
                    } else if r.chance(25) {
                        // A tap on a control that asks nothing and may be tapped.
                        let button = known.rows.iter().zip(&view.screen.elements).find(|(_, e)| {
                            matches!(e.label.as_str(), "Plus" | "Minus" | "Remind me")
                        });
                        match button {
                            Some(((n, _), e)) => {
                                aimed = Some(e.frame);
                                named = Some(*n);
                                change(&mut p, &mut r, &mut next);
                                format!(r#"{{"action":"tap","element":{n}}}"#)
                            }
                            None => r#"{"action":"wait","ms":1000}"#.to_owned(),
                        }
                    } else if change(&mut p, &mut r, &mut next) {
                        r#"{"action":"scroll","direction":"down"}"#.to_owned()
                    } else {
                        r#"{"action":"wait","ms":1000}"#.to_owned()
                    };
                    last = Some((request, reply.clone()));
                    say(reply)
                }
                Effect::Finished(_) => break,
                other => panic!("seed {seed}: {other:?}"),
            };
            effect = s.step(TimedEvent::new(now, event));
            if let Some(n) = named.take() {
                let action = s.progress().last_action.unwrap();
                assert_eq!(action.element(), Some(n), "seed {seed}: {action:?}");
            }
        }
    }
    println!(
        "whole screens again {said_again}, only what is new {kept_a_number}, taps {taps}, refused {refused}, afresh {afresh}, unanswered {unanswered}"
    );
    assert!(said_again > 100 && kept_a_number > 100 && taps > 20 && refused > 20 && afresh > 20);
    assert!(unanswered > 100);
}

/// A model that failed is asked the very same thing once more (it may still have been loading,
/// and what it evaluated already costs nothing). The last try is a whole prompt: a conversation
/// that is too long for the model is no reason to give the task up.
#[test]
fn the_last_try_of_a_model_that_fails_is_a_whole_prompt() {
    let mut r = Rng::new(1);
    let mut next = 0;
    let p = page(&mut r, &mut next);
    let (tree, _) = screen(&p);
    let (mut s, _) = session(&mut r);
    let mut now = 0;
    let mut step = |e: Event| {
        now += 10;
        s.step(TimedEvent::new(now, e))
    };
    let failed = || Event::ModelFailed {
        error: "the prompt is too long".into(),
    };
    let request = |e: Effect| match e {
        Effect::Infer(request) => request,
        other => panic!("{other:?}"),
    };
    step(Event::Start);
    let first = request(step(look(&tree)));
    assert!(first.turns.is_empty());
    let acted = step(say(r#"{"action":"wait","ms":1000}"#.to_owned()));
    assert!(matches!(acted, Effect::Act(_)), "{acted:?}");
    step(Event::ActResult(RunnerResult::ok()));
    let second = request(step(look(&tree)));
    assert_eq!(second.turns.len(), 1);
    assert_eq!(request(step(failed())), second, "the same once more");
    let last = request(step(failed()));
    assert!(last.turns.is_empty(), "{last:?}");
    assert!(last.user.starts_with("Task: "), "{}", last.user);
    // The numbers count on: none of the ones given before means anything now.
    let (before, after) = (told(&first), told(&last));
    let numbers = |t: &Told| t.rows.iter().map(|r| r.0).collect::<Vec<_>>();
    assert_eq!(before.rows.len(), after.rows.len());
    assert!(numbers(&before).iter().max() < numbers(&after).iter().min());
    assert!(matches!(step(failed()), Effect::Finished(_)));
}

/// A prompt whose reply never came (the phone was locked, or Jarvis suspended, while the model
/// computed) is not among the turns: the next one does not go on from what it showed. It said
/// "The screen is the same." of a page that no turn has, and every tap went to a row of the page
/// before.
#[test]
fn a_prompt_whose_reply_was_lost_is_not_gone_on_from() {
    for lost in [
        vec![Event::DeviceUnlocked],
        vec![Event::DeviceLocked, Event::DeviceUnlocked],
    ] {
        let mut r = Rng::new(1);
        let mut next = 0;
        let (first_page, _) = screen(&page(&mut r, &mut next));
        let (second_page, _) = screen(&page(&mut r, &mut next));
        let texts = |t: &Told| t.rows.iter().map(|r| r.1.clone()).collect::<Vec<_>>();
        assert_ne!(texts(&whole(&first_page)), texts(&whole(&second_page)));
        let (mut s, _) = session(&mut r);
        let mut now = 0;
        // The next request; whatever stands between is looks at `tree` and commands that work.
        let mut request = |first: Event, tree: &Screen| {
            let mut event = first;
            loop {
                now += 10;
                event = match s.step(TimedEvent::new(now, event)) {
                    Effect::Infer(request) => return Some(request),
                    Effect::Observe { .. } => look(tree),
                    Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
                    Effect::AwaitUnlock { .. } => return None,
                    other => panic!("{other:?}"),
                };
            }
        };
        request(Event::Start, &first_page).unwrap();
        let wait = say(r#"{"action":"wait","ms":1000}"#.to_owned());
        let asked = request(wait, &second_page).unwrap();
        assert_eq!(texts(&told(&asked)), texts(&whole(&second_page)));
        let mut again = None;
        for event in lost {
            again = request(event, &second_page);
        }
        let again = again.unwrap();
        assert_eq!(
            texts(&told(&again)),
            texts(&whole(&second_page)),
            "{again:?}"
        );
    }
}

/// What the owner answers is told in the turn after it, once. A prompt that starts afresh has
/// it beside the task, like every whole prompt: the model never has to do without it.
#[test]
fn an_answer_is_told_once_and_a_fresh_prompt_has_it_beside_the_task() {
    let mut r = Rng::new(1);
    let mut next = 0;
    let p = page(&mut r, &mut next);
    let (tree, _) = screen(&p);
    let (mut s, _) = session(&mut r);
    let mut now = 0;
    // The next request; whatever stands between is looks and commands that work.
    let mut request = |first: Event| {
        let mut event = first;
        loop {
            now += 10;
            event = match s.step(TimedEvent::new(now, event)) {
                Effect::Infer(request) => return request,
                Effect::Observe { .. } => look(&tree),
                Effect::Act(_) => Event::ActResult(RunnerResult::ok()),
                Effect::AskUser { .. } => Event::UserAnswer {
                    text: "the red one, please".into(),
                },
                other => panic!("{other:?}"),
            };
        }
    };
    let said = "The owner answered \"Which lamp?\": the red one, please\n";
    request(Event::Start);
    let told = request(say(
        r#"{"action":"ask_user","question":"Which lamp?"}"#.to_owned()
    ));
    assert_eq!(told.turns.len(), 1);
    assert!(told.user.starts_with(said), "{}", told.user);
    let later = request(say(r#"{"action":"wait","ms":1000}"#.to_owned()));
    assert_eq!(later.turns.len(), 2);
    assert!(!later.user.contains("the red one"), "{}", later.user);
    // A reply that cannot be used: the next prompt is a whole one.
    let fresh = request(say("I would tap the lamp.".to_owned()));
    assert!(fresh.turns.is_empty());
    let task = fresh.user.lines().next().unwrap();
    assert!(
        task.starts_with("Task: ") && fresh.user.contains(&format!("{task}\n{said}")),
        "{}",
        fresh.user
    );
}
