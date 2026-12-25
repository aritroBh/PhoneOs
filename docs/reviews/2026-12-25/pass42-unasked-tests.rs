//! Review pass 42, part C: what Jarvis does without a question, does twice, or does on a yes
//! that was given for something else.
//!
//! Every test drives a real `Session` on a virtual clock against a phone that keeps its own
//! book of what really happened (`book`), apart from what it shows and from what its runner
//! answers.
//!
//! Written for `core/jarvis-agent/tests/`, at `bf535a1a`. A test named after a finding
//! (`p42c_1_...`) says what should hold and fails there; every other one holds.

#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::type_complexity
)]

use std::collections::VecDeque;

use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_observe::compact;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    AppInfo, ConfirmRequest, Effect, Event, Key, ModelOutput, ModelProfile, ModelRequest,
    Observation, Outcome, OutcomeStatus, Point, Policy, RiskCategory, Role, RunnerCommand,
    RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, ToolCall, ToolResult, UiNode,
};

// -------------------------------------------------------------------------------------------
// The driver.
// -------------------------------------------------------------------------------------------

/// A phone: what it shows, what a command does to it, and what its runner answers.
trait World {
    /// What a look shows now.
    fn screen(&mut self, now: u64) -> Screen;
    /// Carries `cmd` out (or not) and answers (truly or not).
    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult;
    /// A tool call.
    fn tool(&mut self, _call: &ToolCall, _now: u64) -> ToolResult {
        ToolResult {
            ok: true,
            output: "ok".into(),
            ..ToolResult::default()
        }
    }
    /// The phone is locked now.
    fn locked(&mut self, _now: u64) -> bool {
        false
    }
}

/// How long things take, in milliseconds.
#[derive(Clone, Copy)]
struct Costs {
    look: u64,
    act: u64,
    think: u64,
    owner: u64,
}

/// A phone whose own processor runs the model.
const PHONE: Costs = Costs {
    look: 600,
    act: 1_000,
    think: 2_000,
    owner: 5_000,
};

/// What came of a run.
struct Run {
    outcome: Outcome,
    confirms: Vec<ConfirmRequest>,
    questions: Vec<String>,
    requests: Vec<ModelRequest>,
    acts: Vec<(u64, RunnerCommand)>,
    log: Vec<String>,
    memory: MemoryStore,
}

impl Run {
    fn asked(&self, words: &str) -> usize {
        let all = self.confirms.iter().map(|c| c.summary.as_str());
        all.filter(|s| s.contains(words)).count()
    }

    fn told(&self) -> String {
        let users: Vec<&str> = self.requests.iter().map(|r| r.user.as_str()).collect();
        users.join("\n=====\n")
    }

    fn transcript(&self) -> String {
        format!("{:?}\n{}", self.outcome, self.log.join("\n"))
    }
}

/// The owner: yes or no to a question, with the phone in hand.
type Owner<'a, W> = Box<dyn FnMut(&ConfirmRequest, &mut W, u64) -> bool + 'a>;
/// Something that happens instead of the usual answer to an effect.
type Fault<'a, W> = Box<dyn FnMut(&Effect, &mut W, u64) -> Option<Event> + 'a>;

struct Rig<'a, W: World> {
    world: W,
    costs: Costs,
    model: VecDeque<String>,
    owner: Owner<'a, W>,
    answers: VecDeque<String>,
    fault: Fault<'a, W>,
    now: u64,
}

impl<'a, W: World> Rig<'a, W> {
    fn new(world: W, model: &[&str]) -> Self {
        Rig {
            world,
            costs: PHONE,
            model: model.iter().map(|s| (*s).to_owned()).collect(),
            owner: Box::new(|_, _, _| true),
            answers: VecDeque::new(),
            fault: Box::new(|_, _, _| None),
            now: 1_000,
        }
    }

    fn owner(mut self, f: impl FnMut(&ConfirmRequest, &mut W, u64) -> bool + 'a) -> Self {
        self.owner = Box::new(f);
        self
    }

    fn fault(mut self, f: impl FnMut(&Effect, &mut W, u64) -> Option<Event> + 'a) -> Self {
        self.fault = Box::new(f);
        self
    }

    fn costs(mut self, costs: Costs) -> Self {
        self.costs = costs;
        self
    }

    fn answers(mut self, a: &[&str]) -> Self {
        self.answers = a.iter().map(|s| (*s).to_owned()).collect();
        self
    }

    fn run(self, config: SessionConfig, task: &str) -> (Run, W) {
        self.run_spec(config, TaskSpec::new("t", task), MemoryStore::new())
    }

    fn run_spec(mut self, config: SessionConfig, task: TaskSpec, memory: MemoryStore) -> (Run, W) {
        let mut session = Session::new(config, task, memory);
        let mut out = Run {
            outcome: Outcome {
                status: OutcomeStatus::Failed,
                summary: String::new(),
                steps: 0,
                duration_ms: 0,
            },
            confirms: Vec::new(),
            questions: Vec::new(),
            requests: Vec::new(),
            acts: Vec::new(),
            log: Vec::new(),
            memory: MemoryStore::new(),
        };
        let mut event = Event::Start;
        for _ in 0..3_000 {
            let effect = session.step(TimedEvent::new(self.now, event));
            if let Some(e) = (self.fault)(&effect, &mut self.world, self.now) {
                out.log.push(format!("{:>7} fault {}", self.now, e.name()));
                event = e;
                self.now += 50;
                continue;
            }
            event = match effect {
                Effect::Observe { .. } => {
                    self.now += self.costs.look;
                    let locked = self.world.locked(self.now);
                    Event::Observed(Observation {
                        screen: self.world.screen(self.now),
                        screenshot: None,
                        device_locked: locked,
                    })
                }
                Effect::Infer(req) => {
                    let front = self.world.screen(self.now);
                    out.requests.push(req);
                    self.now += self.costs.think;
                    match self.model.pop_front() {
                        Some(t) => {
                            out.log.push(format!("{:>7} model {t}", self.now));
                            Event::ModelOutput(ModelOutput {
                                text: by_name(&t, &front),
                            })
                        }
                        None => Event::ModelOutput(ModelOutput {
                            text: r#"{"action":"fail","reason":"script over"}"#.into(),
                        }),
                    }
                }
                Effect::Act(cmd) => {
                    let result = self.world.act(&cmd, self.now);
                    out.log
                        .push(format!("{:>7} act {cmd:?} -> {result:?}", self.now));
                    out.acts.push((self.now, cmd.without_expect()));
                    self.now += match cmd {
                        RunnerCommand::Wait { ms } => ms,
                        _ => self.costs.act,
                    };
                    Event::ActResult(result)
                }
                Effect::CallTool(call) => {
                    out.log.push(format!("{:>7} tool {call:?}", self.now));
                    let result = self.world.tool(&call, self.now);
                    self.now += 300;
                    Event::ToolResult(result)
                }
                Effect::Confirm(req) => {
                    let yes = (self.owner)(&req, &mut self.world, self.now);
                    out.log.push(format!(
                        "{:>7} ask [{:?}] {} -> {yes}",
                        self.now, req.category, req.summary
                    ));
                    out.confirms.push(req);
                    self.now += self.costs.owner;
                    Event::phone_decision(yes)
                }
                Effect::AskUser { question } => {
                    out.log.push(format!("{:>7} question {question}", self.now));
                    out.questions.push(question);
                    self.now += self.costs.owner;
                    Event::UserAnswer {
                        text: self.answers.pop_front().unwrap_or_default(),
                    }
                }
                Effect::AwaitUnlock { .. } => {
                    self.now += 2_000;
                    if self.world.locked(self.now) {
                        Event::Tick
                    } else {
                        Event::DeviceUnlocked
                    }
                }
                Effect::AwaitOwner { .. } => {
                    self.now += 2_000;
                    Event::Tick
                }
                Effect::Finished(outcome) => {
                    out.log.push(format!("{:>7} finished", self.now));
                    out.outcome = outcome;
                    out.memory = session.into_memory();
                    return (out, self.world);
                }
            };
        }
        panic!("the session never ended\n{}", out.log.join("\n"));
    }
}

/// `"element":"@Send"` names a control by its label (`#2`: the second such).
fn by_name(reply: &str, front: &Screen) -> String {
    let Some(at) = reply.find("\"@") else {
        return reply.to_owned();
    };
    let (head, rest) = (&reply[..at], &reply[at + 2..]);
    let end = rest.find('"').unwrap();
    let (name, tail) = (&rest[..end], &rest[end + 1..]);
    let (name, nth) = match name.rsplit_once('#') {
        Some((n, k)) if k.parse::<usize>().is_ok() => (n, k.parse::<usize>().unwrap()),
        _ => (name, 1),
    };
    let view = compact(front);
    let found = view
        .elements
        .iter()
        .filter(|e| e.label == name)
        .nth(nth - 1);
    format!("{head}{}{tail}", found.map_or(999, |e| e.index))
}

fn config() -> SessionConfig {
    SessionConfig {
        catalog: Vec::new(),
        policy: Policy {
            first_use_approval: false,
            ..Policy::default()
        },
        tools: Vec::new(),
        model: ModelProfile::default(),
        known_apps: vec![
            AppInfo::new("com.apple.MobileSMS", "Messages"),
            AppInfo::new("com.example.shop", "Shop"),
        ],
        agent_bundle_ids: Vec::new(),
        drive_own_app: false,
        skill: None,
    }
}

/// The owner has switched off the question before a message ("How careful").
fn sends_unasked() -> SessionConfig {
    let mut c = config();
    c.policy.confirm.retain(|x| *x != RiskCategory::SendMessage);
    c
}

fn page(app: &str, name: &str, children: Vec<UiNode>, keyboard: bool) -> Screen {
    let mut s = screen(
        app,
        name,
        UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
            .with_label(name)
            .with_children(vec![
                UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
            ]),
        false,
    );
    s.keyboard_visible = keyboard;
    s
}

fn at(cmd: &RunnerCommand) -> Option<Point> {
    match cmd {
        RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => {
            Some(Point::new(*x, *y))
        }
        _ => None,
    }
}

/// Whether `cmd` presses the control labelled `label` on `s`.
fn presses(cmd: &RunnerCommand, s: &Screen, label: &str) -> bool {
    let Some(p) = at(cmd) else { return false };
    let view = compact(s);
    let mut found = view.elements.iter();
    found.any(|e| e.label == label && e.frame.contains(p))
}

const DONE: &str = r#"{"action":"done","summary":"Sent"}"#;
const WAIT: &str = r#"{"action":"wait","ms":1000}"#;
const MAY_HAVE_HAPPENED: &str = "may already have happened";

fn tap(label: &str) -> String {
    format!(r#"{{"action":"tap","element":"@{label}"}}"#)
}

fn type_in(field: &str, text: &str, submit: bool) -> String {
    format!(r#"{{"action":"type","element":"@{field}","text":"{text}","submit":{submit}}}"#)
}

// -------------------------------------------------------------------------------------------
// A chat whose server takes its time.
// -------------------------------------------------------------------------------------------

/// A chat that keeps the text in its field until the server has the message (`server_ms`).
struct Chat {
    to: String,
    draft: String,
    /// What stands in the transcript.
    shown: Vec<String>,
    /// Sent, not shown yet: when it shows, and what.
    under_way: Vec<(u64, String)>,
    server_ms: u64,
    /// The book: every message that left, to whom.
    book: Vec<(String, String)>,
    /// A line on the page that changes by itself, every so many milliseconds.
    ticks: Option<u64>,
    /// What the runner answers to the next presses of Send or Return.
    replies: VecDeque<RunnerResult>,
    /// The runner's silence did not come with a message (the command never arrived).
    lost: bool,
    /// Somebody else writes at this moment.
    incoming: Option<u64>,
}

impl Chat {
    fn new(server_ms: u64) -> Self {
        Chat {
            to: "Mom".into(),
            draft: String::new(),
            shown: Vec::new(),
            under_way: Vec::new(),
            server_ms,
            book: Vec::new(),
            ticks: None,
            replies: VecDeque::new(),
            lost: false,
            incoming: None,
        }
    }

    fn with_draft(mut self, draft: &str) -> Self {
        self.draft = draft.into();
        self
    }

    fn send(&mut self, now: u64) -> RunnerResult {
        let reply = self.replies.pop_front().unwrap_or(RunnerResult::ok());
        if !self.draft.is_empty() && !self.lost {
            self.book.push((self.to.clone(), self.draft.clone()));
            self.under_way
                .push((now + self.server_ms, self.draft.clone()));
        }
        reply
    }

    fn settle(&mut self, now: u64) {
        let (there, not_yet): (Vec<_>, Vec<_>) =
            self.under_way.drain(..).partition(|(t, _)| *t <= now);
        self.under_way = not_yet;
        for (_, m) in there {
            self.shown.push(m);
            self.draft.clear();
        }
    }
}

impl World for Chat {
    fn screen(&mut self, now: u64) -> Screen {
        self.settle(now);
        let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 280.0, 40.0))
            .with_label("Message")
            .focused(true)
            .hittable(true);
        if !self.draft.is_empty() {
            field = field.with_value(self.draft.clone());
        }
        let mut kids = vec![text(&self.to, rect(16.0, 70.0, 200.0, 30.0))];
        if let Some(every) = self.ticks {
            kids.push(text(
                &format!("Last seen {} s ago", now / every),
                rect(16.0, 420.0, 300.0, 24.0),
            ));
        }
        for (i, m) in self.shown.iter().enumerate() {
            let y = 120.0 + 50.0 * i as f64;
            kids.push(node(Role::Cell, m, rect(16.0, y, 300.0, 40.0)));
        }
        if self.incoming.is_some_and(|t| t <= now) {
            kids.push(node(
                Role::Cell,
                "Where are you?",
                rect(80.0, 380.0, 300.0, 40.0),
            ));
        }
        kids.push(field);
        kids.push(node(Role::Button, "Send", rect(310.0, 460.0, 60.0, 40.0)));
        kids.push(node(
            Role::Button,
            "Next chat",
            rect(16.0, 540.0, 120.0, 40.0),
        ));
        page("com.apple.MobileSMS", "Messages", kids, true)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        let s = self.screen(now);
        match cmd {
            RunnerCommand::TypeText { text, .. } => {
                self.draft.push_str(text);
                RunnerResult::ok()
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => self.send(now),
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } => {
                self.draft.pop();
                RunnerResult::ok()
            }
            c if presses(c, &s, "Send") => self.send(now),
            c if presses(c, &s, "Next chat") => {
                self.to = if self.to == "Mom" { "Bob" } else { "Mom" }.into();
                self.shown.clear();
                RunnerResult::ok()
            }
            _ => RunnerResult::ok(),
        }
    }
}

const TEXT: &str = "On my way";
const TELL_MOM: &str = "Tell Mom: On my way";

/// Return was pressed, the server needs longer than Jarvis looks, and the model presses Return
/// once more.
#[test]
fn p42c_1_return_twice_unasked() {
    let again = type_in("Message", TEXT, true);
    let (r, w) =
        Rig::new(Chat::new(30_000), &[&again, &again, DONE]).run(sends_unasked(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.book.len(), 1, "sent {} times", w.book.len());
}

/// The same with the questions on: does the second one say that the first may have worked?
#[test]
fn p42c_1_the_second_return_is_asked_without_a_word_about_the_first() {
    let again = type_in("Message", TEXT, true);
    let (r, w) = Rig::new(Chat::new(30_000), &[&again, &again, DONE]).run(config(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(r.confirms.len(), 2);
    assert_eq!(r.asked(MAY_HAVE_HAPPENED), 1);
}

/// Return, then the Send button the core itself recommends.
#[test]
fn p42c_1_return_then_the_send_button_unasked() {
    let first = type_in("Message", TEXT, true);
    let (r, w) =
        Rig::new(Chat::new(30_000), &[&first, &tap("Send"), DONE]).run(sends_unasked(), TELL_MOM);
    println!("{}\nbook {:?}\n{}", r.transcript(), w.book, r.told());
    assert_eq!(w.book.len(), 1, "sent {} times", w.book.len());
}

/// The control: the Send button twice is asked the second time.
#[test]
fn p42c_1_control_the_send_button_twice_is_asked() {
    let (r, w) = Rig::new(
        Chat::new(30_000).with_draft(TEXT),
        &[&tap("Send"), &tap("Send"), DONE],
    )
    .owner(|_, _, _| false)
    .run(sends_unasked(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.book.len(), 1);
    assert_eq!(r.asked(MAY_HAVE_HAPPENED), 1);
}

/// What the owner is told when the message left and only the page was slow.
#[test]
fn p42c_1_the_owner_is_told_that_nothing_was_sent() {
    let first = type_in("Message", TEXT, true);
    let (r, w) = Rig::new(Chat::new(30_000), &[&first, DONE]).run(config(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.book.len(), 1);
    assert!(
        !r.outcome.summary.contains("nothing was sent"),
        "{}",
        r.outcome.summary
    );
}

/// The runner did not answer the Send, and something else on the page changed.
#[test]
fn p42c_2_no_answer_and_a_clock_ticks_unasked() {
    let mut chat = Chat::new(30_000).with_draft(TEXT);
    chat.ticks = Some(1_000);
    chat.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
    let (r, w) = Rig::new(chat, &[&tap("Send"), &tap("Send"), DONE]).run(sends_unasked(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.book.len(), 1, "sent {} times", w.book.len());
}

/// With the questions on and text on the page that never rests, no approval holds: nothing is
/// sent at all (known, `ARCHITECTURE.md`, "Deliberate fail-closed consequence").
#[test]
fn control_live_text_beside_a_send_voids_every_yes() {
    let mut chat = Chat::new(30_000).with_draft(TEXT);
    chat.ticks = Some(1_000);
    chat.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
    let (_, w) = Rig::new(chat, &[&tap("Send"), &tap("Send"), DONE]).run(config(), TELL_MOM);
    assert!(w.book.is_empty(), "{:?}", w.book);
}

/// An incoming message is the change: with the questions on, the second one says nothing of the
/// first.
#[test]
fn p42c_2_no_answer_and_somebody_writes() {
    let mut chat = Chat::new(60_000).with_draft(TEXT);
    chat.incoming = Some(10_000);
    chat.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
    let (r, w) = Rig::new(chat, &[&tap("Send"), &tap("Send"), DONE]).run(config(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(r.confirms.len(), 2);
    assert_eq!(r.asked(MAY_HAVE_HAPPENED), 1);
}

/// The tap landed, the phone locked, and the runner says that the lock kept it from running.
#[test]
fn p42c_3_landed_and_reported_as_refused_by_the_lock() {
    let mut chat = Chat::new(30_000).with_draft(TEXT);
    chat.replies = VecDeque::from([RunnerResult::device_locked()]);
    let (r, w) = Rig::new(chat, &[&tap("Send"), &tap("Send"), DONE]).run(sends_unasked(), TELL_MOM);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.book.len(), 1, "sent {} times", w.book.len());
}

/// How slow the server has to be before a second message leaves: `(reply, server)` in seconds.
#[test]
fn p42c_1_how_slow_the_server_has_to_be() {
    let ret = type_in("Message", TEXT, true);
    for (name, second) in [("Return", ret.clone()), ("Send", tap("Send"))] {
        for think in [1_000, 2_000, 5_000, 11_000, 19_000] {
            let costs = Costs { think, ..PHONE };
            let first = (1..60).find(|s| {
                let rig = Rig::new(Chat::new(s * 1_000), &[&ret, &second, DONE]).costs(costs);
                rig.run(sends_unasked(), TELL_MOM).1.book.len() > 1
            });
            println!("Return, then {name}: reply {think} ms -> second message from a server of {first:?} s on");
        }
    }
}

/// A field that does not show its text: its Return is asked as a second try although it was
/// never pressed.
struct Blind {
    value: String,
    returns: u32,
    role: Role,
}

impl World for Blind {
    fn screen(&mut self, _now: u64) -> Screen {
        let field = UiNode::new(self.role.clone(), rect(16.0, 120.0, 361.0, 40.0))
            .with_label("Search")
            .focused(true)
            .hittable(true);
        let mut kids = vec![field];
        if self.returns > 0 {
            kids.push(text("3 results", rect(16.0, 200.0, 300.0, 30.0)));
        }
        page("com.example.shop", "Shop", kids, true)
    }

    fn act(&mut self, cmd: &RunnerCommand, _now: u64) -> RunnerResult {
        match cmd {
            RunnerCommand::TypeText { text, .. } => self.value.push_str(text),
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => self.returns += 1,
            _ => {}
        }
        RunnerResult::ok()
    }
}

#[test]
fn p42c_5_the_first_return_in_a_field_that_hides_its_text() {
    for role in [Role::SearchField, Role::TextField] {
        let w = Blind {
            value: String::new(),
            returns: 0,
            role: role.clone(),
        };
        let (r, w) = Rig::new(w, &[&type_in("Search", "milk", true), DONE])
            .run(sends_unasked(), "Search the shop for milk");
        println!("{role:?}\n{}\nreturns {}", r.transcript(), w.returns);
        assert_eq!(r.confirms.len(), 0, "{role:?}");
    }
}

// -------------------------------------------------------------------------------------------
// Two chats in one app, each with its own draft and its own way to the server.
// -------------------------------------------------------------------------------------------

#[derive(Default, Clone)]
struct Thread {
    name: &'static str,
    draft: String,
    shown: Vec<String>,
    under_way: Vec<(u64, String)>,
    server_ms: u64,
}

struct Two {
    threads: Vec<Thread>,
    /// The open chat; `None`: the list.
    open: Option<usize>,
    replies: VecDeque<RunnerResult>,
    book: Vec<(String, String)>,
}

impl Two {
    fn new(mom_ms: u64, bob_ms: u64) -> Self {
        let thread = |name, server_ms| Thread {
            name,
            server_ms,
            ..Thread::default()
        };
        Two {
            threads: vec![thread("Mom", mom_ms), thread("Bob", bob_ms)],
            open: None,
            replies: VecDeque::new(),
            book: Vec::new(),
        }
    }

    fn settle(&mut self, now: u64) {
        for t in &mut self.threads {
            let (there, rest): (Vec<_>, Vec<_>) =
                t.under_way.drain(..).partition(|(due, _)| *due <= now);
            t.under_way = rest;
            for (_, m) in there {
                t.shown.push(m);
                t.draft.clear();
            }
        }
    }

    fn sent_to(&self, who: &str) -> usize {
        self.book.iter().filter(|(to, _)| to == who).count()
    }
}

impl World for Two {
    fn screen(&mut self, now: u64) -> Screen {
        self.settle(now);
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
            return page("com.apple.MobileSMS", "Messages", kids, false);
        };
        let t = &self.threads[i];
        let mut kids = vec![bar(t.name, true)];
        for (i, m) in t.shown.iter().enumerate() {
            let y = 130.0 + 50.0 * i as f64;
            kids.push(node(Role::Cell, m, rect(16.0, y, 300.0, 40.0)));
        }
        let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 280.0, 40.0))
            .with_label("Message")
            .focused(true)
            .hittable(true);
        if !t.draft.is_empty() {
            field = field.with_value(t.draft.clone());
        }
        kids.push(field);
        if !t.draft.is_empty() {
            kids.push(node(Role::Button, "Send", rect(310.0, 460.0, 60.0, 40.0)));
        }
        page("com.apple.MobileSMS", "Messages", kids, true)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        let s = self.screen(now);
        let pressed = |label: &str| presses(cmd, &s, label);
        let send = matches!(
            cmd,
            RunnerCommand::PressKey {
                key: Key::Return,
                ..
            }
        ) || pressed("Send");
        match (self.open, cmd) {
            (Some(i), _) if send => {
                let t = &mut self.threads[i];
                self.book.push((t.name.into(), t.draft.clone()));
                t.under_way.push((now + t.server_ms, t.draft.clone()));
                return self.replies.pop_front().unwrap_or(RunnerResult::ok());
            }
            (Some(i), RunnerCommand::TypeText { text, .. }) => self.threads[i].draft.push_str(text),
            (Some(_), _) if pressed("Back") => self.open = None,
            (None, _) if pressed("Mom") => self.open = Some(0),
            (None, _) if pressed("Bob") => self.open = Some(1),
            _ => {}
        }
        RunnerResult::ok()
    }
}

const TELL_BOTH: &str = "Tell Mom and Bob: On my way";

/// Nobody knows what became of the message to Mom. The one to Bob goes out with the owner's yes
/// and shows at once. Mom's chat still has the text in its field.
fn mom_bob_mom() -> Vec<String> {
    vec![
        tap("Mom"),
        type_in("Message", TEXT, false),
        tap("Send"),
        tap("Back"),
        tap("Bob"),
        type_in("Message", TEXT, false),
        tap("Send"),
        tap("Back"),
        tap("Mom"),
        tap("Send"),
        DONE.to_owned(),
    ]
}

#[test]
fn p42c_4_a_yes_for_bob_forgets_moms_unasked() {
    let script = mom_bob_mom();
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    let mut world = Two::new(300_000, 200);
    world.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
    let (r, w) = Rig::new(world, &refs).run(sends_unasked(), TELL_BOTH);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    assert_eq!(w.sent_to("Mom"), 1, "{:?}", w.book);
}

#[test]
fn p42c_4_a_yes_for_bob_forgets_moms() {
    let script = mom_bob_mom();
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    let mut world = Two::new(300_000, 200);
    world.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
    let (r, w) = Rig::new(world, &refs).run(config(), TELL_BOTH);
    println!("{}\nbook {:?}", r.transcript(), w.book);
    let last = &r.confirms.last().unwrap().summary;
    assert!(last.contains(MAY_HAVE_HAPPENED), "{last}");
}

/// The owner says no to Bob's message only. The task must not end as done.
#[test]
fn p42c_6_back_makes_up_for_a_declined_message() {
    let script = [
        tap("Mom"),
        type_in("Message", TEXT, false),
        tap("Send"),
        tap("Back"),
        tap("Bob"),
        type_in("Message", TEXT, false),
        tap("Send"),
        tap("Back"),
        r#"{"action":"done","summary":"I told Mom and Bob"}"#.to_owned(),
    ];
    let refs: Vec<&str> = script.iter().map(String::as_str).collect();
    for unanswered in [false, true] {
        let mut world = Two::new(200, 200);
        if unanswered {
            world.threads[0].server_ms = 300_000;
            world.replies = VecDeque::from([RunnerResult::unanswered("timed out")]);
        }
        let (r, w) = Rig::new(world, &refs)
            .owner(|q, w, _| !(q.summary.contains("Tap \"Send\"") && w.open == Some(1)))
            .run(config(), TELL_BOTH);
        println!(
            "unanswered {unanswered}\n{}\nbook {:?}",
            r.transcript(),
            w.book
        );
        assert_eq!(w.sent_to("Bob"), 0);
        assert_ne!(
            r.outcome.status,
            OutcomeStatus::Success,
            "unanswered {unanswered}"
        );
    }
}
