//! Last review before the release: the task loop.
//!
//! A real `Session` on a virtual clock against a phone that keeps its own book of what really
//! happened, apart from what it shows and from what its runner answers. A test is named after its
//! finding in `docs/reviews/2026-12-25/last-loop.md` (`last_1_...`).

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
    RunnerFailure, RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent, ToolCall, ToolResult,
    UiNode,
};
use jarvis_testkit::gbnf::Grammar;

// -------------------------------------------------------------------------------------------
// The driver.
// -------------------------------------------------------------------------------------------

/// A phone: what it shows, what a command does to it, and what its runner answers.
trait World {
    /// What a look shows now.
    fn screen(&mut self, now: u64) -> Screen;
    /// Carries `cmd` out (or not) and answers.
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
const LOOK: u64 = 600;
const ACT: u64 = 1_000;
const THINK: u64 = 2_000;
const OWNER: u64 = 5_000;

/// What came of a run.
struct Run {
    outcome: Outcome,
    confirms: Vec<ConfirmRequest>,
    questions: Vec<String>,
    requests: Vec<ModelRequest>,
    log: Vec<String>,
    memory: MemoryStore,
}

impl Run {
    /// Everything the model was told.
    fn told(&self) -> String {
        let users: Vec<&str> = self.requests.iter().map(|r| r.user.as_str()).collect();
        users.join("\n=====\n")
    }

    /// The questions, as the owner read them.
    fn asked(&self) -> Vec<&str> {
        self.confirms.iter().map(|c| c.summary.as_str()).collect()
    }

    fn transcript(&self) -> String {
        format!("{:?}\n{}", self.outcome, self.log.join("\n"))
    }
}

type Owner<'a, W> = Box<dyn FnMut(&ConfirmRequest, &mut W, u64) -> bool + 'a>;
type Fault<'a, W> = Box<dyn FnMut(&Effect, &mut W, u64) -> Option<Event> + 'a>;

struct Rig<'a, W: World> {
    world: W,
    model: VecDeque<String>,
    owner: Owner<'a, W>,
    /// Something that happens instead of the usual answer to an effect.
    fault: Fault<'a, W>,
    answers: VecDeque<String>,
    memory: MemoryStore,
    conversing: bool,
    now: u64,
}

impl<'a, W: World> Rig<'a, W> {
    fn new<S: AsRef<str>>(world: W, model: &[S]) -> Self {
        Rig {
            world,
            model: model.iter().map(|s| s.as_ref().to_owned()).collect(),
            owner: Box::new(|_, _, _| true),
            fault: Box::new(|_, _, _| None),
            answers: VecDeque::new(),
            memory: MemoryStore::new(),
            conversing: false,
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

    fn memory(mut self, memory: MemoryStore) -> Self {
        self.memory = memory;
        self
    }

    fn run(mut self, config: SessionConfig, task: &str) -> (Run, W) {
        let mut session = Session::new(config, TaskSpec::new("t", task), self.memory);
        if self.conversing {
            session = session.conversing();
        }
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
            log: Vec::new(),
            memory: MemoryStore::new(),
        };
        let mut event = Event::Start;
        for _ in 0..3_000 {
            let effect = session.step(TimedEvent::new(self.now, event));
            if let Some(e) = (self.fault)(&effect, &mut self.world, self.now) {
                out.log
                    .push(format!("{:>7} {}: {}", self.now, effect.name(), e.name()));
                event = e;
                self.now += 50;
                continue;
            }
            event = match effect {
                Effect::Observe { .. } => {
                    self.now += LOOK;
                    Event::Observed(Observation {
                        screen: self.world.screen(self.now),
                        screenshot: None,
                        device_locked: self.world.locked(self.now),
                    })
                }
                Effect::Infer(req) => {
                    let front = self.world.screen(self.now);
                    out.requests.push(req);
                    self.now += THINK;
                    let reply = self
                        .model
                        .pop_front()
                        .unwrap_or_else(|| r#"{"action":"fail","reason":"script over"}"#.into());
                    out.log.push(format!("{:>7} model {reply}", self.now));
                    Event::ModelOutput(ModelOutput {
                        text: by_name(&reply, &front),
                    })
                }
                Effect::Act(cmd) => {
                    let result = self.world.act(&cmd, self.now);
                    out.log
                        .push(format!("{:>7} act {cmd:?} -> {result:?}", self.now));
                    self.now += match cmd {
                        RunnerCommand::Wait { ms } => ms,
                        _ => ACT,
                    };
                    Event::ActResult(result)
                }
                Effect::CallTool(call) => {
                    let result = self.world.tool(&call, self.now);
                    out.log
                        .push(format!("{:>7} tool {call:?} -> {result:?}", self.now));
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
                    self.now += OWNER;
                    Event::phone_decision(yes)
                }
                Effect::AskUser { question } => {
                    out.log.push(format!("{:>7} question {question}", self.now));
                    out.questions.push(question);
                    self.now += OWNER;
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
    let mut found = view.elements.iter().filter(|e| e.label == name);
    format!(
        "{head}{}{tail}",
        found.nth(nth - 1).map_or(999, |e| e.index)
    )
}

const MESSAGES: &str = "com.apple.MobileSMS";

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
            AppInfo::new(MESSAGES, "Messages"),
            AppInfo::new("com.example.shop", "Shop"),
        ],
        agent_bundle_ids: Vec::new(),
        drive_own_app: false,
        front_app_by_chance: false,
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
    let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![window]);
    let mut s = screen(app, name, root, false);
    s.keyboard_visible = keyboard;
    s
}

/// Whether `cmd` presses the control labelled `label` on `s`.
fn presses(cmd: &RunnerCommand, s: &Screen, label: &str) -> bool {
    let (RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. }) = cmd else {
        return false;
    };
    let p = Point::new(*x, *y);
    let view = compact(s);
    let mut found = view.elements.iter();
    found.any(|e| e.label == label && e.frame.contains(p))
}

const DONE: &str = r#"{"action":"done","summary":"Sent"}"#;

fn tap(label: &str) -> String {
    format!(r#"{{"action":"tap","element":"@{label}"}}"#)
}

fn type_in(field: &str, text: &str, submit: bool) -> String {
    format!(r#"{{"action":"type","element":"@{field}","text":"{text}","submit":{submit}}}"#)
}

// -------------------------------------------------------------------------------------------
// A chat.
// -------------------------------------------------------------------------------------------

/// A chat with one person. What is sent stands in the book (`sent`).
struct Chat {
    draft: String,
    /// The cursor is in the field, and the keyboard is up.
    focused: bool,
    sent: Vec<String>,
    /// How long the app takes to show a message, which stays in its field until then.
    server: u64,
    /// Sent, and shown from then on.
    under_way: Vec<(u64, String)>,
    shown: Vec<String>,
    /// The name stands a point lower: no row reads differently for that.
    nudged: bool,
    /// The runner's answers to the coming commands, by their place in the order, and whether
    /// the phone carries the command out.
    answers: Vec<(usize, RunnerResult, bool)>,
    /// Commands so far.
    commands: usize,
}

impl Chat {
    /// With `draft` in the field, and an app that shows a message at once.
    fn with(draft: &str) -> Self {
        Chat {
            draft: draft.into(),
            focused: true,
            sent: Vec::new(),
            server: 0,
            under_way: Vec::new(),
            shown: Vec::new(),
            nudged: false,
            answers: Vec::new(),
            commands: 0,
        }
    }

    /// The runner answers the command `n` so; `done`: it was carried out all the same.
    fn answer(mut self, n: usize, answer: RunnerResult, done: bool) -> Self {
        self.answers.push((n, answer, done));
        self
    }

    fn send(&mut self, now: u64) {
        if !self.draft.is_empty() {
            self.sent.push(self.draft.clone());
            self.under_way.push((now + self.server, self.draft.clone()));
        }
    }
}

impl World for Chat {
    fn screen(&mut self, now: u64) -> Screen {
        let (there, rest): (Vec<_>, Vec<_>) =
            self.under_way.drain(..).partition(|(due, _)| *due <= now);
        self.under_way = rest;
        for (_, m) in there {
            self.shown.push(m);
            self.draft.clear();
        }
        let top = if self.nudged { 71.0 } else { 70.0 };
        let mut kids = vec![text("Mom", rect(16.0, top, 200.0, 30.0))];
        for (i, m) in self.shown.iter().enumerate() {
            let y = 120.0 + 50.0 * i as f64;
            kids.push(node(Role::Cell, m, rect(16.0, y, 300.0, 40.0)));
        }
        let mut field = UiNode::new(Role::TextView, rect(16.0, 460.0, 280.0, 40.0))
            .with_label("Message")
            .focused(self.focused)
            .hittable(true);
        if !self.draft.is_empty() {
            field = field.with_value(self.draft.clone());
        }
        kids.push(field);
        if !self.draft.is_empty() {
            kids.push(node(Role::Button, "Send", rect(310.0, 460.0, 60.0, 40.0)));
        }
        page(MESSAGES, "Messages", kids, self.focused)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        let n = self.commands;
        self.commands += 1;
        let answer = self.answers.iter().find(|(at, ..)| *at == n).cloned();
        if answer.as_ref().is_some_and(|(_, _, done)| !done) {
            return answer.unwrap().1;
        }
        let s = self.screen(now);
        match cmd {
            RunnerCommand::TypeText { text, .. } => self.draft.push_str(text),
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } => {
                self.draft.pop();
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => self.send(now),
            c if presses(c, &s, "Send") => self.send(now),
            c if presses(c, &s, "Message") => self.focused = true,
            _ => {}
        }
        answer.map_or_else(RunnerResult::ok, |(_, a, _)| a)
    }
}

const SAY: &str = "On my way";
const TELL_MOM: &str = "Tell Mom: On my way";
const MAY_HAVE_HAPPENED: &str = "may already have happened";

/// Two hundred characters: they go out in two pieces.
const LONG: &str = "The train is late again, so please start without me and keep a plate warm, I will be there at about nine and bring the cake and the two folding chairs that you asked me for the other day, see you soon";

/// LAST-1: the phone locks between the two pieces of a long text. The first one is in the field.
#[test]
fn last_1_a_lock_between_two_pieces_does_not_say_that_nothing_was_typed() {
    assert!(LONG.chars().count() > 150);
    let chat = Chat::with("").answer(1, RunnerResult::device_locked(), false);
    let (r, w) = Rig::new(chat, &[type_in("Message", LONG, false), DONE.into()])
        .run(config(), &format!("Tell Mom: {LONG}"));
    assert!(LONG.starts_with(w.draft.trim_end()) && !w.draft.is_empty());
    let told = r.told();
    assert!(!told.contains("before anything was typed"), "{told}");
    assert!(
        told.contains("the first part of the text is in the field"),
        "{told}"
    );
    // "Sent" right after that is no success.
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
}

/// The control: nothing of a short text arrived.
#[test]
fn last_1_control_a_lock_before_the_text_says_so() {
    let chat = Chat::with("").answer(0, RunnerResult::device_locked(), false);
    let (r, w) =
        Rig::new(chat, &[type_in("Message", SAY, false), DONE.into()]).run(config(), TELL_MOM);
    assert!(w.draft.is_empty());
    assert!(
        r.told().contains("not done: the phone locked first"),
        "{}",
        r.told()
    );
}

/// LAST-2: the runner does not answer the typing, which never happened. The keyboard is up since
/// the tap before the text; that is no sign of the text.
#[test]
fn last_2_the_keyboard_is_no_sign_that_the_text_arrived() {
    let mut chat = Chat::with("").answer(1, RunnerResult::unanswered("timed out"), false);
    chat.focused = false;
    let (r, w) =
        Rig::new(chat, &[type_in("Message", SAY, false), DONE.into()]).run(config(), TELL_MOM);
    assert!(w.draft.is_empty());
    let told = r.told();
    assert!(!told.contains("seems done"), "{told}");
    assert!(told.contains("may or may not have happened"), "{told}");
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
}

/// LAST-3: nobody knows what became of the first message. The owner allows a second one, which
/// the phone refuses: nothing more is known of the first than before.
#[test]
fn last_3_a_refused_second_try_does_not_forget_the_first() {
    for refused in [
        RunnerResult::device_locked(),
        RunnerResult::stale("com.apple.springboard"),
    ] {
        // (The command between them is the wait before the second look.)
        let mut chat = Chat::with(SAY)
            .answer(0, RunnerResult::unanswered("timed out"), true)
            .answer(2, refused.clone(), false);
        chat.server = 300_000;
        let send = tap("Send");
        let (r, w) = Rig::new(chat, &[&send, &send, &send, DONE]).run(config(), TELL_MOM);
        let asked = r.asked();
        assert_eq!(asked.len(), 3, "{}", r.transcript());
        assert!(asked[1].contains(MAY_HAVE_HAPPENED), "{}", asked[1]);
        assert!(
            asked[2].contains(MAY_HAVE_HAPPENED),
            "{refused:?}: {}",
            asked[2]
        );
        assert_eq!(w.sent.len(), 2);
    }
}

/// The same for a tool: the second call says that it could not be done, and nobody knows of the
/// first.
#[test]
fn last_3_a_failed_second_call_does_not_forget_the_first() {
    struct Calendar(Vec<ToolResult>);
    impl World for Calendar {
        fn screen(&mut self, _now: u64) -> Screen {
            page(
                "com.example.shop",
                "Shop",
                vec![text("Hello", rect(16.0, 70.0, 200.0, 30.0))],
                false,
            )
        }
        fn act(&mut self, _cmd: &RunnerCommand, _now: u64) -> RunnerResult {
            RunnerResult::ok()
        }
        fn tool(&mut self, _call: &ToolCall, _now: u64) -> ToolResult {
            self.0.remove(0)
        }
    }
    let answer = |ok, unanswered| ToolResult {
        ok,
        unanswered,
        output: String::new(),
        error: (!ok).then(|| "no access".into()),
    };
    let mut config = config();
    let tool = serde_json::json!({
        "name": "calendar_add", "description": "Adds an event", "tier": "native",
        "app": "com.apple.mobilecal", "self_contained": true,
        "params": [{"name": "title", "description": "Its name", "required": true}],
    });
    config.tools = vec![serde_json::from_value(tool).unwrap()];
    let calendar = Calendar(vec![
        answer(false, true),
        answer(false, false),
        answer(true, false),
    ]);
    let call = r#"{"action":"call_tool","name":"calendar_add","args":{"title":"Dinner"}}"#;
    let (r, _) =
        Rig::new(calendar, &[call, call, call, DONE]).run(config, "Add Dinner to my calendar");
    let asked = r.asked();
    let warned = asked
        .iter()
        .filter(|q| q.contains(MAY_HAVE_HAPPENED))
        .count();
    assert_eq!(warned, 2, "{asked:#?}\n{}", r.transcript());
}

/// LAST-4: the first message shows late, and between it and that a second try was refused. The
/// chat shows the message: "done" is right.
#[test]
fn last_4_a_second_try_that_did_nothing_does_not_outlive_the_effect_of_the_first() {
    let mut chat =
        Chat::with(SAY).answer(2, RunnerResult::err("the touch could not be made"), false);
    chat.server = 20_000;
    let wait = r#"{"action":"wait","ms":10000}"#.to_owned();
    let (r, w) =
        Rig::new(chat, &[tap("Send"), tap("Send"), wait, DONE.into()]).run(config(), TELL_MOM);
    assert_eq!((w.sent.len(), w.shown.len()), (1, 1), "{}", r.transcript());
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.transcript()
    );
}

/// The control: as long as the chat does not show it, "done" is not confirmed.
#[test]
fn last_4_control_without_an_effect_it_is_not_confirmed() {
    let mut chat =
        Chat::with(SAY).answer(2, RunnerResult::err("the touch could not be made"), false);
    chat.server = 900_000;
    let (r, _) = Rig::new(chat, &[tap("Send"), tap("Send"), DONE.into()]).run(config(), TELL_MOM);
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
}

/// LAST-5: a wait the runner could not do changes nothing about the task.
#[test]
fn last_5_a_wait_that_failed_does_not_speak_against_done() {
    let chat = Chat::with(SAY).answer(1, RunnerResult::err("the runner was busy"), false);
    let wait = r#"{"action":"wait","ms":1000}"#.to_owned();
    let (r, w) = Rig::new(chat, &[tap("Send"), wait, DONE.into()]).run(config(), TELL_MOM);
    assert_eq!(w.shown.len(), 1);
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.transcript()
    );
}

/// LAST-6: the owner allows Return, and somebody writes meanwhile. The text is in the field.
#[test]
fn last_6_a_return_that_came_too_late_says_that_the_text_was_typed() {
    let (r, w) = Rig::new(
        Chat::with(""),
        &[type_in("Message", SAY, true), DONE.into()],
    )
    .owner(|_, w, _| {
        w.shown.push("Where are you?".into());
        true
    })
    .run(config(), TELL_MOM);
    assert_eq!(w.draft, SAY);
    let told = r.told();
    assert!(
        told.contains("not done: the screen changed after the owner approved it"),
        "{told}"
    );
    assert!(
        told.contains("so Return was not pressed; the text was typed"),
        "{told}"
    );
}

// -------------------------------------------------------------------------------------------
// A lamp behind a list.
// -------------------------------------------------------------------------------------------

struct Lamp {
    on: bool,
    open: bool,
    answers: Vec<(usize, RunnerResult)>,
    commands: usize,
}

impl World for Lamp {
    fn screen(&mut self, _now: u64) -> Screen {
        let title = if self.open { "Lamp" } else { "Rooms" };
        let mut bar = vec![text(title, rect(150.0, 70.0, 93.0, 30.0))];
        let mut kids = Vec::new();
        if self.open {
            bar.push(node(Role::Button, "Back", rect(8.0, 66.0, 60.0, 40.0)));
            let value = if self.on { "1" } else { "0" };
            kids.push(
                node(Role::Switch, "Power", rect(16.0, 200.0, 361.0, 44.0)).with_value(value),
            );
        } else {
            kids.push(node(Role::Cell, "Lamp", rect(0.0, 130.0, 393.0, 56.0)));
            kids.push(node(Role::Cell, "Heating", rect(0.0, 190.0, 393.0, 56.0)));
        }
        let bar = UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 54.0)).with_children(bar);
        kids.insert(0, bar);
        page("com.example.rooms", "Rooms", kids, false)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        let n = self.commands;
        self.commands += 1;
        if let Some((_, answer)) = self.answers.iter().find(|(at, _)| *at == n) {
            return answer.clone();
        }
        let s = self.screen(now);
        match cmd {
            c if presses(c, &s, "Power") => self.on = !self.on,
            c if presses(c, &s, "Back") => self.open = false,
            c if !self.open && presses(c, &s, "Lamp") => self.open = true,
            _ => {}
        }
        RunnerResult::ok()
    }
}

/// LAST-7: the lock refused the tap that was to switch the lamp on, and the run went on without
/// it. The next time the same words must not end as "done" without the model.
#[test]
fn last_7_a_routine_without_the_step_that_was_given_back_does_not_say_done() {
    let lamp = |answers| Lamp {
        on: false,
        open: false,
        answers,
        commands: 0,
    };
    let done = r#"{"action":"done","summary":"The lamp is on"}"#;
    let task = "Turn on the lamp";
    let script = [tap("Lamp"), tap("Power"), tap("Back"), done.into()];
    let (first, w) =
        Rig::new(lamp(vec![(1, RunnerResult::device_locked())]), &script).run(config(), task);
    assert!(!w.on);
    let (second, w) = Rig::new(lamp(Vec::new()), &[tap("Lamp"), tap("Power"), done.into()])
        .memory(first.memory)
        .run(config(), task);
    assert!(w.on, "{}", second.transcript());
}

/// Whether `request` lets a model that is held to its grammar tap `label` on the screen `front`.
fn offers_tap(request: &ModelRequest, front: &Screen, label: &str) -> bool {
    let element = compact(front)
        .elements
        .iter()
        .find(|e| e.label == label)
        .unwrap()
        .index;
    let reply = format!(r#"{{"thought":"","action":"tap","element":{element}}}"#);
    Grammar::read(request.grammar.as_deref().unwrap()).allows(&reply)
}

/// LAST-8: Send was tried twice and never done, because another app or a notification was in
/// front, or because the screen moved after the owner's yes. It is no dead end.
#[test]
fn last_8_a_step_that_was_never_done_stays_on_offer() {
    let mut held = config();
    held.model.supports_grammar = true;
    let send = tap("Send");
    let banner = RunnerResult {
        failure: Some(RunnerFailure::BannerStays),
        ..RunnerResult::err("a notification is over the app")
    };
    let refused = [RunnerResult::stale("com.apple.springboard"), banner];
    let twice = refused.map(|r| {
        Chat::with(SAY)
            .answer(0, r.clone(), false)
            .answer(1, r, false)
    });
    let refused = twice.map(|chat| Rig::new(chat, &[&send, &send, DONE]));
    let moving = Rig::new(Chat::with(SAY), &[&send, &send, DONE]).owner(|_, w, _| {
        w.nudged = !w.nudged;
        true
    });
    for rig in refused.into_iter().chain([moving]) {
        let (r, mut w) = rig.run(held.clone(), TELL_MOM);
        assert_eq!(r.requests.len(), 3, "{}", r.transcript());
        assert!(w.sent.is_empty());
        let front = w.screen(0);
        for (i, request) in r.requests.iter().enumerate() {
            let offered = offers_tap(request, &front, "Send");
            assert!(offered, "request {i}: {}\n{}", request.user, r.transcript());
        }
    }
}

/// LAST-9: "three times" is as often as "3 times".
#[test]
fn last_9_a_light_blinks_as_often_as_was_asked() {
    let done = r#"{"action":"done","summary":"Blinked"}"#;
    for (often, times) in [
        ("3 times", 3),
        ("three times", 3),
        ("four times", 4),
        ("five times", 5),
    ] {
        let mut script = vec![tap("Power"); times * 2];
        script.push(done.into());
        let lamp = Lamp {
            on: false,
            open: true,
            answers: Vec::new(),
            commands: 0,
        };
        let task = format!("Blink the lamp {often}");
        let (r, w) = Rig::new(lamp, &script).run(config(), &task);
        let taps = r.log.iter().filter(|l| l.contains("act Tap")).count();
        assert_eq!(
            (taps, w.on),
            (times * 2, false),
            "{often}: {}",
            r.transcript()
        );
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{often}");
    }
}

// -------------------------------------------------------------------------------------------
// A list of alarms.
// -------------------------------------------------------------------------------------------

/// Alarms with a button each that deletes them.
struct Alarms {
    left: Vec<&'static str>,
    /// Questions so far.
    asked: u32,
    /// The line under the title.
    next: String,
}

impl World for Alarms {
    fn screen(&mut self, _now: u64) -> Screen {
        let mut kids = vec![
            text("Alarms", rect(150.0, 70.0, 93.0, 30.0)),
            text(&self.next, rect(16.0, 110.0, 361.0, 30.0)),
        ];
        for (i, name) in self.left.iter().enumerate() {
            let y = 160.0 + 60.0 * i as f64;
            kids.push(text(name, rect(16.0, y, 200.0, 44.0)));
            let delete = format!("Delete {name}");
            kids.push(node(Role::Button, &delete, rect(230.0, y, 147.0, 44.0)));
        }
        page("com.example.alarms", "Alarms", kids, false)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        let s = self.screen(now);
        self.left
            .retain(|name| !presses(cmd, &s, &format!("Delete {name}")));
        RunnerResult::ok()
    }
}

/// LAST-10: six alarms, each with a question. Three times in the whole task the line about the
/// next alarm changes while the owner reads. In between everything goes well.
#[test]
fn last_10_late_answers_far_apart_do_not_end_a_task_that_goes_well() {
    let names = ["Six", "Seven", "Eight", "Nine", "Ten", "Noon"];
    let alarms = Alarms {
        left: names.to_vec(),
        asked: 0,
        next: "Rings in 7 hours".into(),
    };
    // The second, the fourth and the sixth are asked twice.
    let mut script = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let times = 1 + i % 2;
        script.extend(vec![tap(&format!("Delete {name}")); times]);
    }
    script.push(r#"{"action":"done","summary":"All alarms are deleted"}"#.into());
    let (r, w) = Rig::new(alarms, &script)
        .owner(|_, w, _| {
            w.asked += 1;
            if w.asked % 3 == 2 {
                w.next = format!("Rings in {} minutes", 60 - w.asked);
            }
            true
        })
        .run(config(), "Delete all my alarms");
    assert!(w.left.is_empty(), "{}", r.transcript());
    assert_eq!(r.outcome.status, OutcomeStatus::Success);
}

/// The phone locks once, at the first effect for which `when` holds.
fn locks_once<'a>(
    when: impl Fn(&Effect, &Chat) -> bool + 'a,
) -> impl FnMut(&Effect, &mut Chat, u64) -> Option<Event> + 'a {
    let mut over = false;
    move |effect, chat, _| {
        let now = !over && when(effect, chat);
        over |= now;
        now.then_some(Event::DeviceLocked)
    }
}

/// LAST-11: the runner does not answer the tap on Send, and before the next look the phone locks
/// itself. Nobody knows whether the message left; here it did not.
#[test]
fn last_11_a_lock_after_a_command_without_an_answer_does_not_say_done() {
    let looks = |e: &Effect, c: &Chat| matches!(e, Effect::Observe { .. }) && c.commands == 1;
    let (r, w) = Rig::new(silent(), &[tap("Send"), DONE.into()])
        .fault(locks_once(looks))
        .run(config(), TELL_MOM);
    assert!(w.sent.is_empty());
    let told = r.told();
    assert!(!told.contains("-> done, but"), "{told}");
    assert!(told.contains("it may or may not have happened"), "{told}");
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
    // The same when it locks during the wait before a second look.
    let waits = |e: &Effect, c: &Chat| {
        matches!(e, Effect::Act(RunnerCommand::Wait { .. })) && c.commands == 1
    };
    let (r, _) = Rig::new(silent(), &[tap("Send"), DONE.into()])
        .fault(locks_once(waits))
        .run(config(), TELL_MOM);
    let told = r.told();
    assert!(!told.contains("-> done, but"), "{told}");
    assert!(told.contains("it may or may not have happened"), "{told}");
    // And for a text the runner did not answer for.
    let chat = Chat::with("").answer(0, RunnerResult::unanswered("no answer"), false);
    let (r, w) = Rig::new(chat, &[type_in("Message", SAY, false), DONE.into()])
        .fault(locks_once(looks))
        .run(config(), TELL_MOM);
    assert!(w.draft.is_empty());
    let told = r.told();
    assert!(!told.contains("-> done, but"), "{told}");
    assert!(told.contains("it may or may not have happened"), "{told}");
}

/// The control: the runner said that it was done.
#[test]
fn last_11_control_an_answered_command_is_told_as_done() {
    let looks = |e: &Effect, c: &Chat| matches!(e, Effect::Observe { .. }) && c.commands == 1;
    let (r, w) = Rig::new(Chat::with(SAY), &[tap("Send"), DONE.into()])
        .fault(locks_once(looks))
        .run(config(), TELL_MOM);
    assert_eq!(w.sent.len(), 1);
    assert!(
        r.told().contains("-> done, but the phone locked"),
        "{}",
        r.told()
    );
}

/// LAST-12: Jarvis pressed Send, the runner said so, and the phone locked before the next look.
/// The question before a second try says why nobody knows, and it was not a missing answer.
#[test]
fn last_12_a_question_after_a_lock_does_not_say_that_the_phone_did_not_answer() {
    // The message is on its way and does not show yet.
    let mut chat = Chat::with(SAY);
    chat.server = 900_000;
    let looks = |e: &Effect, c: &Chat| matches!(e, Effect::Observe { .. }) && c.commands == 1;
    let (r, w) = Rig::new(chat, &[tap("Send"), tap("Send"), DONE.into()])
        .fault(locks_once(looks))
        .owner(|q, _, _| !q.summary.contains(MAY_HAVE_HAPPENED))
        .run(config(), TELL_MOM);
    assert_eq!(w.sent.len(), 1, "{}", r.transcript());
    let asked = r.asked();
    let second = asked.last().unwrap();
    assert!(second.contains(MAY_HAVE_HAPPENED), "{asked:#?}");
    assert!(!second.contains("did not answer"), "{second}");
    assert!(second.contains("the phone locked"), "{second}");
}

const HOME: &str = "com.apple.springboard";

/// A chat that is not always in front: the app crashed, or the owner pressed Home.
struct Leaves {
    chat: Chat,
    /// The Home Screen is in front, or an alert of the system.
    home: bool,
    alert: bool,
}

impl Leaves {
    fn of(chat: Chat) -> Self {
        Leaves {
            chat,
            home: false,
            alert: false,
        }
    }
}

impl World for Leaves {
    fn screen(&mut self, now: u64) -> Screen {
        if self.alert {
            let ok = node(Role::Button, "Allow", rect(60.0, 460.0, 280.0, 44.0));
            let alert = node(Role::Alert, "Allow?", rect(60.0, 300.0, 280.0, 220.0));
            return page(
                HOME,
                "SpringBoard",
                vec![alert.with_children(vec![ok])],
                false,
            );
        }
        if self.home {
            let icon = node(Role::Button, "Messages", rect(30.0, 90.0, 64.0, 64.0));
            return page(HOME, "SpringBoard", vec![icon], false);
        }
        self.chat.screen(now)
    }

    fn act(&mut self, cmd: &RunnerCommand, now: u64) -> RunnerResult {
        match cmd {
            RunnerCommand::LaunchApp { .. } => {
                self.home = false;
                RunnerResult::ok()
            }
            RunnerCommand::PressKey { key: Key::Home, .. } => {
                self.home = true;
                RunnerResult::unanswered("no answer")
            }
            _ if self.home => RunnerResult::ok(),
            _ => self.chat.act(cmd, now),
        }
    }
}

/// The app leaves the front before the first look after the model's reply `n` (from 1).
fn leaves_after<'a>(n: usize) -> impl FnMut(&Effect, &mut Leaves, u64) -> Option<Event> + 'a {
    let (mut replies, mut left) = (0, false);
    move |effect, phone, _| {
        replies += usize::from(matches!(effect, Effect::Infer(_)));
        if replies == n && !left && matches!(effect, Effect::Observe { .. }) {
            left = true;
            phone.home = true;
        }
        None
    }
}

/// The tap on Send gets no answer and never happens.
fn silent() -> Chat {
    Chat::with(SAY).answer(0, RunnerResult::unanswered("no answer"), false)
}

/// LAST-13: the tap on Send gets no answer and never happens. While the model thinks, the app
/// goes to the background. That is no sign that the message left.
#[test]
fn last_13_the_home_screen_is_no_sign_that_a_step_in_an_app_worked() {
    let silent = || Chat::with(SAY).answer(0, RunnerResult::unanswered("no answer"), false);
    let (r, w) = Rig::new(
        Leaves::of(silent()),
        &[tap("Send"), tap("Send"), DONE.into()],
    )
    .fault(leaves_after(2))
    .run(config(), TELL_MOM);
    assert!(w.chat.sent.is_empty());
    let told = r.told();
    assert!(!told.contains("seems to have worked"), "{told}");
    assert!(told.contains("another app is in front"), "{told}");
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
}

/// The same when the look right after the command finds the Home Screen.
#[test]
fn last_13_nor_right_after_the_command() {
    let phone = Leaves::of(silent());
    let gone = |e: &Effect, w: &mut Leaves, _: u64| {
        w.home |= matches!(e, Effect::Observe { .. }) && w.chat.commands == 1;
        None
    };
    let (r, w) = Rig::new(phone, &[tap("Send"), DONE.into()])
        .fault(gone)
        .run(config(), TELL_MOM);
    assert!(w.chat.sent.is_empty());
    let told = r.told();
    assert!(!told.contains("seems done"), "{told}");
    assert!(told.contains("may or may not have happened"), "{told}");
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
}

/// And after a step that was carried out and showed nothing.
#[test]
fn last_13_nor_after_a_step_that_showed_nothing() {
    let mut chat = Chat::with(SAY);
    chat.server = 900_000;
    let wait = r#"{"action":"wait","ms":1000}"#.to_owned();
    let (r, _) = Rig::new(Leaves::of(chat), &[tap("Send"), wait, DONE.into()])
        .fault(leaves_after(2))
        .run(config(), TELL_MOM);
    let told = r.told();
    assert!(!told.contains("seems to have worked"), "{told}");
}

/// The controls: an alert of the system may well be what the step brought up, and Home leads to
/// the Home Screen.
#[test]
fn last_13_control_an_alert_and_home_itself_are_signs() {
    let alert = |e: &Effect, w: &mut Leaves, _: u64| {
        w.alert |= matches!(e, Effect::Observe { .. }) && w.chat.commands == 1;
        None
    };
    let (r, _) = Rig::new(Leaves::of(silent()), &[tap("Send"), DONE.into()])
        .fault(alert)
        .run(config(), TELL_MOM);
    assert!(r.told().contains("seems done"), "{}", r.told());
    let home = r#"{"action":"press_home"}"#.to_owned();
    let done = r#"{"action":"done","summary":"Home"}"#.to_owned();
    let (r, _) = Rig::new(Leaves::of(Chat::with("")), &[home, done]).run(config(), "Go home");
    assert!(r.told().contains("seems done"), "{}", r.told());
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}",
        r.transcript()
    );
}

/// Before the first look after the model's reply `n` (from 1) the phone does `late`.
fn late_after<'a>(
    n: usize,
    late: impl Fn(&mut Chat) + 'a,
) -> impl FnMut(&Effect, &mut Chat, u64) -> Option<Event> + 'a {
    let (mut replies, mut done) = (0, false);
    move |effect, chat, _| {
        replies += usize::from(matches!(effect, Effect::Infer(_)));
        if replies == n && !done && matches!(effect, Effect::Observe { .. }) {
            done = true;
            late(chat);
        }
        None
    }
}

const CLEAR: &str = r#"{"action":"clear","element":"@Message"}"#;
const WORKED_LATE: &str = "seems to have worked, only late";

/// LAST-14: the runner does not answer the first Delete of a `clear`, and carries out that one
/// only later. The field still holds the rest: the step did not work.
#[test]
fn last_14_a_text_that_is_half_deleted_is_not_told_as_cleared() {
    // (The caret tap, then the Deletes.)
    let half = || Chat::with(SAY).answer(1, RunnerResult::unanswered("no answer"), false);
    let one_less = |c: &mut Chat| {
        c.draft.pop();
    };
    let hi = type_in("Message", "Hi", false);
    let model = [CLEAR, CLEAR, CLEAR, &hi, DONE];
    let (r, w) = Rig::new(half(), &model)
        .fault(late_after(2, one_less))
        .run(config(), "Write Hi to Mom");
    let told = r.told();
    assert!(!told.contains(WORKED_LATE), "{told}");
    assert_eq!(w.draft, "Hi", "{}", r.transcript());
    // The control: all of it is gone.
    let (r, w) = Rig::new(half(), &[CLEAR, CLEAR, &hi, DONE])
        .fault(late_after(2, |c| c.draft.clear()))
        .run(config(), "Write Hi to Mom");
    assert!(r.told().contains(WORKED_LATE), "{}", r.told());
    assert_eq!(w.draft, "Hi", "{}", r.transcript());
}

/// The same for a text of which a part arrives late.
#[test]
fn last_14_a_text_that_is_half_there_is_not_told_as_typed() {
    let half = || Chat::with("").answer(0, RunnerResult::unanswered("no answer"), false);
    let say = type_in("Message", SAY, false);
    let (r, _) = Rig::new(half(), &[say.as_str(), &say, DONE])
        .fault(late_after(2, |c| c.draft.push_str("On my")))
        .run(config(), TELL_MOM);
    let told = r.told();
    assert!(!told.contains(WORKED_LATE), "{told}");
    // Nor is "Sent" a success over half a text.
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Failed,
        "{}",
        r.transcript()
    );
    let (r, _) = Rig::new(half(), &[say.as_str(), &say, DONE])
        .fault(late_after(2, |c| c.draft.push_str(SAY)))
        .run(config(), TELL_MOM);
    assert!(r.told().contains(WORKED_LATE), "{}", r.told());
}
