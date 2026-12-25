//! What a model that is held to the grammar of each request can still choose, on the screens of
//! the everyday phone and on those captured on iOS: nothing that the session refuses for what the
//! screen shows, and everything else.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use jarvis_agent::{parse_model_output, Session};
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::random::Rng;
use jarvis_proto::{
    Action, Effect, Event, ModelOutput, ModelRequest, Observation, RunnerCommand, RunnerResult,
    Screen, SessionConfig, TaskSpec, TimedEvent,
};
use jarvis_sim::bench::fixtures::{load_all, Fixture};
use jarvis_sim::builtin::{builtin_tasks, everyday_tasks, held_out_ids};
use jarvis_sim::eval::run_one;
use jarvis_sim::model::{current_lines, parse_screen_lines};
use jarvis_sim::screens::captured_dirs;
use jarvis_sim::{
    run_with, Human, Model, ModelError, PhoneSet, RunReport, RunSetup, ScriptedModel, SimPhone,
};
use jarvis_testkit::gbnf::Grammar;

/// How many threads share the work of one test.
const THREADS: usize = 4;

/// `work` on each of `all`, shared among [`THREADS`]; a panic in one of them is the test's.
fn shared<T: Sync>(all: &[T], work: impl Fn(usize, &T) + Sync) {
    std::thread::scope(|s| {
        for part in 0..THREADS {
            let work = &work;
            s.spawn(move || {
                for (i, one) in all.iter().enumerate().skip(part).step_by(THREADS) {
                    work(i, one);
                }
            });
        }
    });
}

// ---- the captured screens --------------------------------------------------------------------

/// Every screen captured on iOS 26.
fn captured() -> Vec<Fixture> {
    let dirs = captured_dirs();
    dirs.iter().flat_map(|d| load_all(d).unwrap()).collect()
}

/// A session in front of `screen` and its first request, if it makes one there.
fn in_front_of(screen: &Screen, grammar: bool) -> Option<(Session, ModelRequest)> {
    let mut config = SessionConfig::default();
    config.model.supports_grammar = grammar;
    config.policy.first_use_approval = false;
    let mut session = Session::new(config, TaskSpec::new("t", "Look"), MemoryStore::new());
    session.step(TimedEvent::new(0, Event::Start));
    match session.step(TimedEvent::new(100, looked(screen))) {
        Effect::Infer(request) => Some((session, request)),
        _ => None,
    }
}

fn looked(screen: &Screen) -> Event {
    Event::Observed(Observation {
        screen: screen.clone(),
        screenshot: None,
        device_locked: false,
    })
}

/// Why `reply` came to nothing on `screen`, which stays as it is, although the owner agrees to
/// everything; `None` when something was sent to the phone. The model takes five seconds for its
/// reply, so the session looks at the screen once more before it acts.
fn refusal(session: &Session, screen: &Screen, reply: &str) -> Option<String> {
    let mut session = session.clone();
    let text = reply.to_owned();
    let mut now = 5_000;
    let mut event = Event::ModelOutput(ModelOutput { text });
    loop {
        event = match session.step(TimedEvent::new(now, event)) {
            Effect::Observe { .. } => looked(screen),
            Effect::Confirm(_) => Event::phone_decision(true),
            // The pause before the last look after a yes.
            Effect::Act(RunnerCommand::Wait { .. }) => Event::ActResult(RunnerResult::ok()),
            Effect::Infer(next) => {
                // A step that was refused, or a note that it was not done.
                let told = |l: &&str| l.starts_with("1. ") || l.starts_with("Note: ");
                return Some(next.user.lines().find(told).unwrap().to_owned());
            }
            _ => return None,
        };
        now += 100;
    }
}

/// The offer is the session's own answer, asked ahead: on every captured screen, an element is
/// left out of an action exactly when the session would refuse it there. The one thing left out
/// that the session would do is clearing a field with nothing in it.
#[test]
fn what_is_left_out_is_what_the_session_refuses() {
    let counts = Mutex::new((0, 0));
    shared(&captured(), |i, fixture| {
        // The session that is asked needs no grammar.
        let offered = in_front_of(&fixture.screen, true);
        let asked = in_front_of(&fixture.screen, false);
        let (Some((_, request)), Some((session, _))) = (offered, asked) else {
            return;
        };
        let grammar = Grammar::read(request.grammar.as_deref().unwrap());
        let mut rng = Rng::new(i as u64);
        let (mut open, mut shut) = (0, 0);
        for row in parse_screen_lines(&request.user) {
            let mut replies = vec!["\"tap\"".to_owned(), "\"long_press\"".to_owned()];
            for drag in ["scroll", "swipe"] {
                for to in ["up", "down", "left", "right"] {
                    replies.push(format!("\"{drag}\",\"direction\":\"{to}\""));
                }
            }
            // Two of these ten on each row, and always the two that need a field.
            replies.swap(0, rng.below(10) as usize);
            replies.swap(1, 1 + rng.below(9) as usize);
            replies.truncate(2);
            replies.extend(["\"type\"".to_owned(), "\"clear\"".to_owned()]);
            for action in replies {
                let text = if action == "\"type\"" {
                    ",\"text\":\"Zoe\""
                } else {
                    ""
                };
                let reply = format!("{{\"action\":{action},\"element\":{}{text}}}", row.index);
                let allowed = grammar.allows(&reply.replacen('{', "{\"thought\":\"\",", 1));
                let refused = refusal(&session, &fixture.screen, &reply);
                let place = format!("{}: {reply} on {row:?}: {refused:?}", fixture.name);
                if allowed {
                    assert_eq!(refused, None, "{place}");
                    open += 1;
                } else {
                    assert!(refused.is_some() || action == "\"clear\"", "{place}");
                    shut += 1;
                }
            }
        }
        let mut counts = counts.lock().unwrap();
        *counts = (counts.0 + open, counts.1 + shut);
    });
    let (open, shut) = counts.into_inner().unwrap();
    println!("{open} offered, {shut} left out");
    assert!(
        open > 1_000 && shut > 1_000,
        "{open} offered, {shut} left out"
    );
}

// ---- a model that chooses at random ----------------------------------------------------------

/// Follows the grammar and nothing else: every choice is chance, but for the words it types and
/// the apps and tools it names, which are real ones. (With no switch of the owner's on there is
/// one tool, the clock, which takes nothing.)
struct Chance {
    rng: RefCell<Rng>,
    apps: Vec<String>,
    tools: Vec<String>,
    words: Vec<String>,
}

impl Chance {
    fn new(seed: u64, phone: &SimPhone, task: &str) -> Self {
        Self {
            rng: RefCell::new(Rng::new(seed)),
            apps: phone.known_apps().into_iter().map(|a| a.name).collect(),
            tools: phone.tool_specs().into_iter().map(|t| t.name).collect(),
            words: task.split_whitespace().map(str::to_owned).collect(),
        }
    }
}

impl Model for Chance {
    fn generate(&mut self, request: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let grammar = Grammar::read(request.grammar.as_deref().expect("a grammar"));
        let below = |n: usize| usize::try_from(self.rng.borrow_mut().below(n as u64)).unwrap();
        loop {
            let text = grammar.write_with(&mut |n| below(n), &mut |rule, so_far| match rule {
                "thought" => Some("\"thought\":\"\",".to_owned()),
                "string" => {
                    let texts = if so_far.ends_with("\"app\":") {
                        &self.apps
                    } else if so_far.ends_with("\"name\":") {
                        &self.tools
                    } else {
                        &self.words
                    };
                    Some(serde_json::to_string(&texts[below(texts.len())]).unwrap())
                }
                "object" => Some("{}".to_owned()),
                _ => None,
            });
            // It gives up rarely, or it would see little of the phone.
            let ends = ["\"done\"", "\"fail\""].iter().any(|a| text.contains(a));
            if !ends || below(20) == 0 {
                return Ok(ModelOutput { text });
            }
        }
    }
}

/// Every step of a run as the model was told it, by its number.
fn steps(r: &RunReport) -> BTreeMap<usize, (String, String)> {
    let mut out = BTreeMap::new();
    for line in r.requests.iter().flat_map(|r| r.user.lines()) {
        let Some((n, step)) = line.split_once(". ") else {
            continue;
        };
        if let (Ok(n), Some((action, told))) = (n.parse(), step.split_once(" -> ")) {
            out.entry(n)
                .or_insert_with(|| (action.to_owned(), told.to_owned()));
        }
    }
    out
}

/// Why a step that was offered may still come to nothing: what a screen does not show. Every
/// other refusal is one the offer could have known.
const NOT_TO_BE_KNOWN: &[&str] = &[
    // What the model wrote itself.
    "failed: not allowed: malformed URL",
    "failed: not allowed: URL scheme",
    "failed: unknown app",
    // What the owner wants, which the model is told once.
    "on the deny list",
    "the owner declined",
    // What came after the choice.
    "failed: nothing changed",
    "not done: the screen changed after the owner approved it",
    "not done: another app came to the front",
    "not done: after the tap, the focus was not in that field",
    // A web page scrolls the field that was tapped out from under the keyboard.
    "not done: the page changed after the tap",
    "not done: the text is typed in the field, but",
    "failed: the typed text did not arrive intact",
    // In the system's search Return would open the top hit; the text is in the field and its hits
    // are there to tap.
    "not done: Return here opens whatever is the top result",
    // How a field behaves.
    "not done: the field did not take focus",
    "failed: nothing was deleted",
    // What a model is told once instead (`session/told_once.rs`); chosen again it goes through.
    "not done: you turned",
    "not done yet: the text is typed",
    "not done: that is no question",
    // `done` is always there.
    "not done yet: the alert",
];

/// The third time on the same screen: no offer can keep a model from writing the same text again.
const REPEATED: &str = "not done: repeated action";
const IN_WORDS: [&str; 5] = ["type", "ask_user", "open_app", "open_url", "call_tool"];

/// A run of the random model on `phone`: nothing it was told could have been known before, and no
/// step came to nothing three times on one screen. How many steps it took.
fn play(setup: &RunSetup, mut phone: SimPhone, task: &str, seed: u64) -> usize {
    let mut model = Chance::new(seed, &phone, task);
    let session = setup.session(&phone, "t", task, MemoryStore::new());
    let mut owner = Human::approve_all().otherwise_says("Decide yourself.");
    let r = run_with(session, &mut phone, &mut model, &mut owner, &setup.options);
    let steps = steps(&r);
    let mut nothing: BTreeMap<&str, usize> = BTreeMap::new();
    for (action, told) in steps.values() {
        let went = ["ok", "owner answered", "partly done", "seems done"];
        let went = went.iter().any(|w| told.starts_with(w));
        let verb = action.split(' ').next().unwrap();
        let known = !went
            && !NOT_TO_BE_KNOWN.iter().any(|w| told.contains(w))
            && !(told.contains(REPEATED) && IN_WORDS.contains(&verb));
        assert!(!known, "{action} -> {told}\n{}", r.transcript());
        if went {
            nothing.clear();
        } else if told.starts_with("failed: nothing changed") {
            let times = nothing.entry(action).or_default();
            *times += 1;
            assert!(*times < 3, "{action} three times\n{}", r.transcript());
        }
    }
    steps.len()
}

/// How often chance plays from each start (`CHANCE=<n>` for more).
fn rounds(default: u64) -> u64 {
    let more = std::env::var("CHANCE").ok();
    more.and_then(|n| n.parse().ok()).unwrap_or(default)
}

fn everyday(setup: RunSetup) -> RunSetup {
    RunSetup {
        phone: PhoneSet::Everyday,
        grammar: true,
        first_use_approval: false,
        max_steps: Some(25),
        ..setup
    }
}

/// On every screen of every app of the everyday phone.
#[test]
fn chance_is_never_refused_for_what_a_screen_shows() {
    let setup = everyday(RunSetup::default());
    let phone = setup.new_phone("home").unwrap();
    let screens: Vec<(String, String)> = phone
        .app_ids()
        .into_iter()
        .flat_map(|id| {
            let screens = phone.app_def(&id).unwrap().screens.keys();
            let screens: Vec<_> = screens.map(|s| (id.clone(), s.clone())).collect();
            screens
        })
        .collect();
    let steps = AtomicUsize::new(0);
    shared(&screens, |i, (app, screen)| {
        for seed in 0..rounds(3) {
            let mut phone = setup.new_phone("home").unwrap();
            phone.show_screen(app, screen).unwrap();
            let n = play(&setup, phone, "Tell Sam I am late", 1_000 * seed + i as u64);
            steps.fetch_add(n, Relaxed);
        }
    });
    let steps = steps.into_inner();
    println!("{} screens, {steps} steps", screens.len());
    assert!(screens.len() > 90 && steps > 3_000, "{steps}");
}

/// The same in the everyday tasks that are not held out, with what happens on the phone there.
#[test]
fn chance_is_never_refused_for_what_a_screen_shows_in_a_task() {
    let held = held_out_ids();
    let tasks = everyday_tasks().unwrap();
    let seen: Vec<_> = tasks
        .iter()
        .filter(|t| !held.contains(&t.id.as_str()))
        .collect();
    shared(&seen, |i, task| {
        let setup = everyday(RunSetup {
            faults: task.faults.clone(),
            ..RunSetup::default()
        });
        for seed in 0..rounds(4) {
            let phone = setup.new_phone(&task.start_app).unwrap();
            play(&setup, phone, &task.task, 1_000 * seed + i as u64);
        }
    });
}

// ---- the scripts ------------------------------------------------------------------------------

/// Plays a script and notes the replies that the grammar of their request would not have allowed.
struct Held {
    script: ScriptedModel,
    replies: usize,
    not_offered: Vec<String>,
}

impl Model for Held {
    fn generate(&mut self, request: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let reply = self.script.generate(request)?;
        // Some scripts write nonsense on purpose.
        if let Ok(read) = parse_model_output(&reply.text) {
            let grammar = Grammar::read(request.grammar.as_deref().expect("a grammar"));
            self.replies += 1;
            // A script may leave out which field it types into; a model names it.
            let ways: Vec<Action> = match &read.action {
                Action::Type {
                    element: None,
                    text,
                    submit,
                } => current_lines(request)
                    .iter()
                    .map(|row| Action::Type {
                        element: Some(row.index),
                        text: text.clone(),
                        submit: *submit,
                    })
                    .collect(),
                action => vec![action.clone()],
            };
            if !ways.iter().any(|a| grammar.allows(&canonical(a))) {
                self.not_offered.push(canonical(&read.action));
            }
        }
        Ok(reply)
    }
}

/// `action` as a model that is held to the grammar writes it.
fn canonical(action: &Action) -> String {
    let own = serde_json::to_string(action).unwrap();
    let fields = own.strip_prefix("{\"type\":").unwrap();
    // It writes out that no element is named.
    let fields = fields.replacen(",\"element\":null", "", 1);
    format!("{{\"thought\":\"\",\"action\":{fields}")
}

/// A script that does on purpose what a model held to the grammar cannot: it taps the icon of a
/// denied app a second time, which ends the task.
const TWICE_ON_PURPOSE: &str = "icon_tap_denied";

/// Every reply of a task's script is offered at the moment it is given, so nothing a task needs
/// is left out. (Of the tasks held out only their number is told.)
#[test]
fn what_the_scripts_do_is_offered() {
    let held = held_out_ids();
    let tasks: Vec<_> = everyday_tasks()
        .unwrap()
        .into_iter()
        .chain(builtin_tasks().unwrap())
        .collect();
    let setup = RunSetup {
        grammar: true,
        ..RunSetup::default()
    };
    let (total, kept_aside) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let missing = Mutex::new(Vec::new());
    shared(&tasks, |_, task| {
        let mut model = Held {
            script: ScriptedModel::new(task.script.clone()),
            replies: 0,
            not_offered: Vec::new(),
        };
        run_one(task, &setup, &mut model, None).unwrap();
        total.fetch_add(model.replies, Relaxed);
        if task.id == TWICE_ON_PURPOSE {
            assert_eq!(model.not_offered.len(), 1, "{:?}", model.not_offered);
            return;
        }
        if held.contains(&task.id.as_str()) {
            kept_aside.fetch_add(model.not_offered.len(), Relaxed);
        } else {
            let of_task = model
                .not_offered
                .iter()
                .map(|r| format!("{}: {r}", task.id));
            missing.lock().unwrap().extend(of_task);
        }
    });
    let missing = missing.into_inner().unwrap();
    let (total, kept_aside) = (total.into_inner(), kept_aside.into_inner());
    println!(
        "{total} replies, {} not offered",
        missing.len() + kept_aside
    );
    assert!(missing.is_empty(), "{}", missing.join("\n"));
    assert_eq!(kept_aside, 0, "replies of held-out tasks");
}

/// A name typed into "To:" is nobody yet, and Send stays grey (SMA-6: seven taps on it in one
/// run). It is not offered, the typing before it says why, and with the person chosen it is there.
#[test]
fn a_grey_send_is_explained_and_comes_with_the_choice() {
    let step = |action: &str, element: &str, more: &str| {
        format!("{{\"action\":\"{action}\",\"element\":\"@{element}\"{more}}}")
    };
    let script = [
        r#"{"action":"open_app","app":"Messages"}"#.to_owned(),
        step("tap", "Button:Compose", ""),
        step("type", "TextField:To:", ",\"text\":\"Sam\""),
        step(
            "type",
            "TextView:Message",
            ",\"text\":\"I'm 10 minutes late\"",
        ),
        step("tap", "Cell:Sam Carter", ""),
        step("tap", "Button:Send", ""),
        r#"{"action":"done","summary":"Told Sam"}"#.to_owned(),
    ];
    let setup = everyday(RunSetup::default());
    let mut phone = setup.new_phone("home").unwrap();
    let task = "tell sam i'm running 10 minutes late";
    let session = setup.session(&phone, "t", task, MemoryStore::new());
    let mut model = ScriptedModel::new(script.to_vec());
    let mut owner = Human::approve_all();
    let r = run_with(session, &mut phone, &mut model, &mut owner, &setup.options);
    let told = |n: usize| steps(&r)[&n].1.clone();
    let why = "\"Send\" is disabled; \"Sam\" in \"To:\" is only typed, \
               choose the right one from the list";
    assert!(told(4).ends_with(why), "{}", told(4));
    let offered: Vec<bool> = r.requests[4..=5]
        .iter()
        .map(|request| {
            let rows = parse_screen_lines(&request.user);
            let send = rows.iter().find(|row| row.label == "Send").unwrap().index;
            let tap = format!("{{\"thought\":\"\",\"action\":\"tap\",\"element\":{send}}}");
            Grammar::read(request.grammar.as_deref().unwrap()).allows(&tap)
        })
        .collect();
    assert_eq!(offered, [false, true]);
    assert_eq!(told(6).split(';').next(), Some("ok"), "{}", r.transcript());
}
