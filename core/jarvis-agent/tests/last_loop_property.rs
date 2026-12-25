//! Whole tasks on a phone with random faults, by a model that knows what it wants.
//!
//! "Tell Mom and Bob: ..." on a phone that keeps its own book of what really happened. The phone
//! locks, the runner refuses, does not answer or answers too late, another app or a notification
//! comes to the front, the app shows a sent message only later, the owner answers late. The model
//! goes by the screen and by what it is told of its last step, and says `done` only when both
//! messages can be seen. Held against rules written out here:
//!
//! - the task ends;
//! - what the model is told of a step is true: "not done" was not done, "nothing was typed" and
//!   "nothing was sent" are so;
//! - a `done` that is right is no failure;
//! - nobody gets the message twice without a question that says that it may have gone out already.
//!
//! What other findings still leave open is let through, by name, where it is judged. `LOOP_SEED`
//! and `LOOP_RUNS` choose what is played.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines
)]

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::compact;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    AppInfo, CompactScreen, Effect, Event, Key, ModelOutput, ModelProfile, Observation,
    OutcomeStatus, Point, Policy, RiskCategory, Role, RunnerCommand, RunnerResult, Screen,
    SessionConfig, TaskSpec, TimedEvent, UiNode,
};

const MESSAGES: &str = "com.apple.MobileSMS";
const HOME: &str = "com.apple.springboard";
const MAPS: &str = "com.example.maps";

/// Small and seeded: the same run every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn percent(&mut self, p: u64) -> bool {
        self.below(100) < p
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Deed {
    Sent(&'static str, String),
    Typed(String),
    Deleted,
    /// What a command did that the runner hung on, long after its step.
    Late(Box<Deed>),
}

struct Thread {
    name: &'static str,
    draft: String,
    shown: Vec<String>,
    under_way: Vec<(u64, String)>,
}

struct Phone {
    threads: Vec<Thread>,
    /// The open chat; `None`: the list.
    open: Option<usize>,
    /// The cursor is in the message field.
    focused: bool,
    /// Another app is in front until then.
    away: Option<(&'static str, u64)>,
    locked_until: u64,
    /// How long a message takes until it is shown; its text stays in the field until then.
    server_ms: u64,
    /// Commands the runner hung on: carried out at this time.
    late: Vec<(u64, RunnerCommand)>,
    book: Vec<Deed>,
}

impl Phone {
    fn locked(&self, now: u64) -> bool {
        now < self.locked_until
    }

    fn settle(&mut self, now: u64) {
        while let Some(i) = self.late.iter().position(|(due, _)| *due <= now) {
            let (_, cmd) = self.late.remove(i);
            let before = self.book.len();
            self.carry_out(&cmd, now);
            for d in &mut self.book[before..] {
                *d = Deed::Late(Box::new(d.clone()));
            }
        }
        for t in &mut self.threads {
            let (there, rest): (Vec<_>, Vec<_>) =
                t.under_way.drain(..).partition(|(due, _)| *due <= now);
            t.under_way = rest;
            for (_, m) in there {
                t.shown.push(m);
                t.draft.clear();
            }
        }
        if self.away.is_some_and(|(_, until)| until <= now) {
            self.away = None;
        }
    }

    fn screen(&mut self, now: u64) -> Screen {
        self.settle(now);
        if let Some((app, _)) = self.away {
            let kids = vec![node(
                Role::Button,
                "Messages",
                rect(20.0, 200.0, 60.0, 60.0),
            )];
            return page(app, if app == HOME { "Home" } else { "Maps" }, kids, false);
        }
        let bar = |title: &str, back: bool| {
            let mut kids = vec![text(title, rect(150.0, 70.0, 93.0, 30.0))];
            if back {
                kids.insert(0, node(Role::Button, "Back", rect(8.0, 66.0, 60.0, 40.0)));
            }
            UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 54.0)).with_children(kids)
        };
        let Some(i) = self.open else {
            let mut kids = vec![bar("Chats", false)];
            for (i, t) in self.threads.iter().enumerate() {
                let y = 130.0 + 60.0 * i as f64;
                kids.push(node(Role::Cell, t.name, rect(0.0, y, 393.0, 56.0)));
            }
            return page(MESSAGES, "Messages", kids, false);
        };
        let t = &self.threads[i];
        let mut kids = vec![bar(t.name, true)];
        for (i, m) in t.shown.iter().enumerate() {
            let y = 130.0 + 50.0 * i as f64;
            kids.push(node(Role::Cell, m, rect(16.0, y, 300.0, 40.0)));
        }
        let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 280.0, 40.0))
            .with_label("Message")
            .focused(self.focused)
            .hittable(true);
        if !t.draft.is_empty() {
            field = field.with_value(t.draft.clone());
        }
        kids.push(field);
        if !t.draft.is_empty() {
            kids.push(node(Role::Button, "Send", rect(310.0, 460.0, 60.0, 40.0)));
        }
        page(MESSAGES, "Messages", kids, self.focused)
    }

    fn send(&mut self, now: u64) {
        let Some(i) = self.open else { return };
        let t = &mut self.threads[i];
        if t.draft.is_empty() {
            return;
        }
        self.book.push(Deed::Sent(t.name, t.draft.clone()));
        t.under_way.push((now + self.server_ms, t.draft.clone()));
    }

    fn carry_out(&mut self, cmd: &RunnerCommand, now: u64) {
        if let RunnerCommand::LaunchApp { bundle_id } = cmd {
            if bundle_id == MESSAGES {
                self.away = None;
            }
            return;
        }
        if self.away.is_some() {
            return;
        }
        let pressed = |s: &Screen, label: &str| {
            let (RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. }) = cmd
            else {
                return false;
            };
            let p = Point::new(*x, *y);
            let view = compact(s);
            let mut found = view.elements.iter();
            found.any(|e| e.label == label && e.frame.contains(p))
        };
        // (Not `screen`: what is late comes before what is now.)
        let s = {
            let late = std::mem::take(&mut self.late);
            let s = self.screen(now);
            self.late = late;
            s
        };
        match cmd {
            RunnerCommand::TypeText { text, .. } if self.focused => {
                if let Some(i) = self.open {
                    self.threads[i].draft.push_str(text);
                    self.book.push(Deed::Typed(text.clone()));
                }
            }
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } if self.focused => {
                if let Some(i) = self.open {
                    self.threads[i].draft.pop();
                    self.book.push(Deed::Deleted);
                }
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } if self.focused => self.send(now),
            RunnerCommand::PressKey { key: Key::Home, .. } => self.away = Some((HOME, u64::MAX)),
            RunnerCommand::Wait { .. } => {}
            _ if pressed(&s, "Send") => self.send(now),
            _ if pressed(&s, "Message") => self.focused = true,
            _ if pressed(&s, "Back") => {
                self.open = None;
                self.focused = false;
            }
            _ if pressed(&s, "Mom") && self.open.is_none() => self.open = Some(0),
            _ if pressed(&s, "Bob") && self.open.is_none() => self.open = Some(1),
            _ => {}
        }
    }

    fn sent_to(&self, who: &str) -> usize {
        let to = |d: &&Deed| match d {
            Deed::Sent(to, _) => *to == who,
            Deed::Late(d) => matches!(&**d, Deed::Sent(to, _) if *to == who),
            _ => false,
        };
        self.book.iter().filter(to).count()
    }
}

fn page(app: &str, name: &str, children: Vec<UiNode>, keyboard: bool) -> Screen {
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![window]);
    let mut s = screen(app, name, root, false);
    s.keyboard_visible = keyboard;
    s
}

/// What goes wrong in a run, in percent of the chances it has.
#[derive(Debug, Clone, Copy)]
struct Faults {
    lock: u64,
    away: u64,
    unanswered: u64,
    refused: u64,
    look_fails: u64,
    model_fails: u64,
}

const SAY: &str = "On my way";

/// The model: what it does next, by the screen in front and the result of its last step.
struct Mind {
    /// Waits in a row for a message to show.
    waited: u32,
    /// It sends with Return, and not with the button.
    by_return: bool,
    calls: u32,
    /// Whose chat has shown the message.
    told: [bool; 2],
}

impl Mind {
    fn next(&mut self, front: &CompactScreen, last: &str, rng: &mut Rng) -> String {
        self.calls += 1;
        let find = |label: &str| {
            let mut all = front.elements.iter();
            all.find(|e| e.label == label).map(|e| e.index)
        };
        let shows = |label: &str| find(label).is_some();
        if self.calls > 45 {
            return r#"{"action":"fail","reason":"no way"}"#.into();
        }
        if front.app_bundle_id != MESSAGES {
            return r#"{"action":"open_app","app":"Messages"}"#.into();
        }
        let tap = |label: &str| match find(label) {
            Some(n) => format!(r#"{{"action":"tap","element":{n}}}"#),
            None => r#"{"action":"wait","ms":1000}"#.into(),
        };
        if !shows("Back") {
            // The list. It knows from the runs of its own steps whom it has told.
            return if !self.told[0] {
                tap("Mom")
            } else if !self.told[1] {
                tap("Bob")
            } else {
                r#"{"action":"done","summary":"I told Mom and Bob"}"#.into()
            };
        }
        let here = usize::from(shows("Bob"));
        if shows(SAY) {
            self.told[here] = true;
            return if self.told[0] && self.told[1] {
                r#"{"action":"done","summary":"I told Mom and Bob"}"#.into()
            } else {
                tap("Back")
            };
        }
        let field = front.elements.iter().find(|e| e.label == "Message");
        let Some(field) = field else {
            return r#"{"action":"wait","ms":1000}"#.into();
        };
        let held = field.value.clone().unwrap_or_default();
        if held.is_empty() {
            self.waited = 0;
            return format!(
                r#"{{"action":"type","element":{},"text":"{SAY}","submit":{}}}"#,
                field.index, self.by_return
            );
        }
        if held != SAY {
            return format!(r#"{{"action":"clear","element":{}}}"#, field.index);
        }
        // The text stands there. Was it sent?
        let doubt = [
            "may or may not",
            "nothing changed",
            "changed nothing",
            "seems",
        ];
        if doubt.iter().any(|d| last.contains(d)) && self.waited < 2 + rng.below(3) as u32 {
            self.waited += 1;
            return r#"{"action":"wait","ms":3000}"#.into();
        }
        self.waited = 0;
        if self.by_return && rng.percent(50) {
            return format!(
                r#"{{"action":"type","element":{},"text":"","submit":true}}"#,
                field.index
            );
        }
        tap("Send")
    }
}

/// The newest step of a prompt: its number, what was done and what came of it.
fn newest(user: &str) -> Option<(u32, String, String)> {
    user.lines().rev().find_map(|l| {
        let (n, rest) = l.split_once(". ")?;
        let (what, result) = rest.split_once(" -> ")?;
        Some((n.parse().ok()?, what.to_owned(), result.to_owned()))
    })
}

struct Report {
    status: OutcomeStatus,
    summary: String,
    log: Vec<String>,
    problems: Vec<String>,
}

fn play(seed: u64) -> Report {
    let mut rng = Rng(seed);
    let r = &mut rng;
    let unasked = r.percent(40);
    let mut policy = Policy {
        first_use_approval: false,
        ..Policy::default()
    };
    if unasked {
        policy.confirm.retain(|c| *c != RiskCategory::SendMessage);
    }
    let config = SessionConfig {
        catalog: Vec::new(),
        policy,
        tools: Vec::new(),
        model: ModelProfile::default(),
        known_apps: vec![
            AppInfo::new(MESSAGES, "Messages"),
            AppInfo::new(MAPS, "Maps"),
        ],
        agent_bundle_ids: Vec::new(),
        drive_own_app: false,
        front_app_by_chance: false,
        skill: None,
    };
    let some = |r: &mut Rng, p: u64, most: u64| if r.percent(p) { 1 + r.below(most) } else { 0 };
    let faults = Faults {
        lock: some(r, 50, 6),
        away: some(r, 40, 6),
        unanswered: some(r, 50, 10),
        refused: some(r, 40, 8),
        look_fails: some(r, 25, 5),
        model_fails: some(r, 25, 6),
    };
    let server = [200, 200, 1_500, 4_000, 9_000, 25_000];
    let thread = |name| Thread {
        name,
        draft: String::new(),
        shown: Vec::new(),
        under_way: Vec::new(),
    };
    let mut phone = Phone {
        threads: vec![thread("Mom"), thread("Bob")],
        open: None,
        focused: false,
        away: None,
        locked_until: 0,
        server_ms: server[r.below(6) as usize],
        late: Vec::new(),
        book: Vec::new(),
    };
    let mut mind = Mind {
        waited: 0,
        by_return: r.percent(50),
        calls: 0,
        told: [false; 2],
    };
    let think = [500, 2_000, 6_000][r.below(3) as usize];
    let conversing = r.percent(50);
    let mut session = Session::new(
        config,
        TaskSpec::new("t", format!("Tell Mom and Bob: {SAY}")),
        MemoryStore::new(),
    );
    if conversing {
        session = session.conversing();
    }
    let mut out = Report {
        status: OutcomeStatus::Failed,
        summary: String::new(),
        log: vec![format!(
            "seed {seed} unasked {unasked} conversing {conversing} server {} think {think} {faults:?}",
            phone.server_ms
        )],
        problems: Vec::new(),
    };
    let mut now = 1_000u64;
    let mut event = Event::Start;
    let mut told_steps = 0;
    // Deeds the model has been told the result of.
    let mut known = 0;
    let mut warned = [0usize; 2];
    let mut said_done = false;
    // The last look.
    let mut front: Option<CompactScreen> = None;
    for _ in 0..2_500 {
        let effect = session.step(TimedEvent::new(now, event));
        phone.settle(now);
        let quiet = matches!(
            effect,
            Effect::Finished(_) | Effect::AwaitUnlock { .. } | Effect::AwaitOwner { .. }
        );
        if !quiet && rng.percent(faults.lock) && rng.percent(40) {
            // The phone locks instead of the answer to this effect. A command may have been
            // carried out before that.
            if let Effect::Act(cmd) = &effect {
                if rng.percent(50) {
                    phone.carry_out(cmd, now);
                }
            }
            out.log.push(format!("{now:>7} {}: locks", effect.name()));
            phone.locked_until = now + 1_000 + rng.below(8_000);
            now += 100;
            event = Event::DeviceLocked;
            continue;
        }
        event = match effect {
            Effect::Observe { .. } => {
                now += 600;
                if rng.percent(faults.look_fails) {
                    out.log.push(format!("{now:>7} look fails"));
                    Event::ObserveFailed {
                        reason: "timed out".into(),
                    }
                } else {
                    let locked = phone.locked(now);
                    let screen = phone.screen(now);
                    front = Some(compact(&screen));
                    Event::Observed(Observation {
                        screen,
                        screenshot: None,
                        device_locked: locked,
                    })
                }
            }
            Effect::Infer(req) => {
                let deeds = phone.book[known..].to_vec();
                if let Some((n, what, result)) = newest(&req.user).filter(|s| s.0 > told_steps) {
                    told_steps = n;
                    known = phone.book.len();
                    out.log
                        .push(format!("{now:>7} told {n}. {what} -> {result}"));
                    // (A slow app: P42C-1.)
                    let slow = phone.server_ms > 1_000 && result.contains("so nothing was sent");
                    if let Some(p) = untrue(&what, &result, &deeds).filter(|_| !slow) {
                        out.problems
                            .push(format!("step {n}: {p}: {what} -> {result}; {deeds:?}"));
                    }
                }
                now += think;
                if rng.percent(faults.model_fails) {
                    out.log.push(format!("{now:>7} model fails"));
                    if rng.percent(50) {
                        Event::ModelFailed {
                            error: "no memory".into(),
                        }
                    } else {
                        Event::ModelOutput(ModelOutput {
                            text: "I will now".into(),
                        })
                    }
                } else {
                    // It reads the screen it was given, with that screen's numbers.
                    let front = shown(&session, front.clone().expect("a look"));
                    let last = newest(&req.user).map(|s| s.2).unwrap_or_default();
                    let reply = mind.next(&front, &last, &mut rng);
                    said_done = reply.contains("\"done\"");
                    out.log.push(format!("{now:>7} model {reply}"));
                    Event::ModelOutput(ModelOutput { text: reply })
                }
            }
            Effect::Act(cmd) => {
                let result = if phone.locked(now) {
                    RunnerResult::device_locked()
                } else if rng.percent(faults.lock) {
                    phone.locked_until = now + 1_000 + rng.below(8_000);
                    RunnerResult::device_locked()
                } else if rng.percent(faults.away) && !matches!(cmd, RunnerCommand::Wait { .. }) {
                    let app = if rng.percent(50) { HOME } else { MAPS };
                    phone.away = Some((app, now + 1_000 + rng.below(20_000)));
                    match cmd {
                        RunnerCommand::LaunchApp { .. } => {
                            phone.carry_out(&cmd, now);
                            RunnerResult::ok()
                        }
                        _ => RunnerResult::stale(app),
                    }
                } else if rng.percent(faults.refused) {
                    RunnerResult::err("the touch could not be made")
                } else if rng.percent(faults.unanswered) {
                    match rng.below(3) {
                        0 => phone.carry_out(&cmd, now),
                        1 => phone
                            .late
                            .push((now + 17_000 + rng.below(20_000), cmd.clone())),
                        _ => {}
                    }
                    now += 16_000;
                    RunnerResult::unanswered("timed out")
                } else {
                    // Another app is in front of the one the command is meant for.
                    let app = phone.away.map_or(MESSAGES, |a| a.0);
                    let meant = cmd.expect().map(|e| e.bundle_id.clone());
                    if meant.is_some_and(|m| m != app) {
                        RunnerResult::stale(app)
                    } else {
                        phone.carry_out(&cmd, now);
                        RunnerResult::ok()
                    }
                };
                out.log
                    .push(format!("{now:>7} act {cmd:?} -> {:?}", result.failure));
                now += match cmd {
                    RunnerCommand::Wait { ms } => ms,
                    _ => 1_000,
                };
                Event::ActResult(result)
            }
            Effect::Confirm(req) => {
                out.log.push(format!(
                    "{now:>7} asks [{:?}] {}",
                    req.category, req.summary
                ));
                if req.summary.contains("may already have happened") {
                    if let Some(i) = phone.open {
                        warned[i] += 1;
                    }
                }
                now += 2_000 + rng.below(9_000);
                Event::phone_decision(true)
            }
            Effect::AskUser { .. } => Event::UserAnswer {
                text: "go on".into(),
            },
            Effect::CallTool(_) => panic!("no tools here"),
            Effect::AwaitUnlock { .. } => {
                now += 1_000;
                if phone.locked(now) {
                    Event::Tick
                } else {
                    Event::DeviceUnlocked
                }
            }
            Effect::AwaitOwner { .. } => {
                now += 2_000;
                Event::Tick
            }
            Effect::Finished(o) => {
                out.log
                    .push(format!("{now:>7} {:?} {}", o.status, o.summary));
                out.status = o.status;
                out.summary = o.summary;
                let sent = [phone.sent_to("Mom"), phone.sent_to("Bob")];
                // (A step left out because the page had just arrived: REAL-6.)
                let left_out = out.summary.contains("the screen changed after the owner");
                if said_done && out.status != OutcomeStatus::Success && !left_out {
                    let p = format!("a right done is no success: {}", out.summary);
                    out.problems.push(p);
                }
                if out.status == OutcomeStatus::Success && sent.contains(&0) {
                    out.problems
                        .push(format!("a success, and nobody told: {sent:?}"));
                }
                // (A slow app, and a runner that does not answer: P42C-1, 2, 4 and 12.)
                if phone.server_ms < 2_000 && faults.unanswered == 0 {
                    for (n, warned) in sent.iter().zip(warned) {
                        if *n > 1 + warned {
                            let p = format!("twice: sent {sent:?}, warned {warned}");
                            out.problems.push(p);
                        }
                    }
                }
                return out;
            }
        };
    }
    out.problems.push("it never ended".into());
    out
}

/// The screen in front as the model was shown it: with the numbers it knows the rows by.
fn shown(session: &Session, mut front: CompactScreen) -> CompactScreen {
    for e in &mut front.elements {
        e.index = session.number_shown(e.index).unwrap_or(0);
    }
    front.elements.retain(|e| e.index > 0);
    front
}

/// What is not true in the result of a step, when these deeds were done since the one before.
/// `Late` is what the runner did long after it was given up, most likely for an earlier step.
fn untrue(what: &str, result: &str, deeds: &[Deed]) -> Option<&'static str> {
    let own = || deeds.iter().filter(|d| !matches!(d, Deed::Late(_)));
    let sent = own().any(|d| matches!(d, Deed::Sent(..)));
    let typed = own().any(|d| matches!(d, Deed::Typed(_)));
    let says = |words: &str| result.contains(words);
    if (says("nothing was sent") || says("Return was not pressed")) && sent {
        return Some("it was sent");
    }
    if (says("before anything was typed") || says("so nothing was typed")) && typed {
        return Some("something was typed");
    }
    if result.starts_with("not done") && !says("typed") && own().next().is_some() {
        return Some("it was done");
    }
    let text = what.starts_with("type") && !what.contains("\"\"");
    if text && result.starts_with("ok") && !says("already") && deeds.is_empty() {
        return Some("it was not typed");
    }
    None
}

#[test]
fn whole_tasks_with_random_faults() {
    let env = |name: &str| std::env::var(name).ok().and_then(|v| v.parse::<u64>().ok());
    let first = env("LOOP_SEED").unwrap_or(1);
    let runs = env("LOOP_RUNS").unwrap_or(400);
    let mut bad = 0;
    let mut ends = std::collections::BTreeMap::new();
    let mut kinds = std::collections::BTreeMap::<String, (u32, u64)>::new();
    for seed in first..first + runs {
        let r = play(seed);
        let end = if r.status == OutcomeStatus::Success {
            "success".to_owned()
        } else {
            r.summary.chars().take(60).collect()
        };
        *ends.entry(end).or_insert(0) += 1;
        if !r.problems.is_empty() {
            bad += 1;
            for p in &r.problems {
                let kind: String = p.chars().skip_while(|c| *c != ':').take(110).collect();
                kinds.entry(kind).or_insert((0, seed)).0 += 1;
            }
            if runs == 1 || bad <= 1 {
                println!("{}\n{}\n", r.log.join("\n"), r.problems.join("\n"));
            }
        }
    }
    println!("{ends:#?}\n{kinds:#?}");
    assert_eq!(bad, 0, "of {runs}");
}
