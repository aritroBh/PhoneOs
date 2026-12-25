#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 40: break-it tests at the session level, on commit `a9bb7f5` (pass 39's
//! "cannot be read" fact). Not how one label is classified, but whether a decision that
//! should ask or refuse can be skipped, reused, replayed or answered by the wrong party
//! across the steps of a task.
//!
//! Each `f…` test fails today and passes once the finding is fixed. Each `sound_…` test is
//! something tried and found to hold. `undecided_…` tests print a behaviour without pinning
//! it.

mod common;

use std::collections::VecDeque;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text};
use jarvis_proto::{
    Answerer, AppRule, ConfirmRequest, Effect, Event, ImageRef, ModelOutput, Observation,
    OutcomeStatus, Point, Policy, RiskCategory, Role, RunnerCommand, RunnerResult, Screen,
    SessionConfig, TaskOrigin, TaskSpec, TimedEvent, TrustLevel, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;
const LOOK: &str = r#"{"action":"look"}"#;
/// Drawn as "Delete Account": a right-to-left override, then the letters in reverse.
const REVERSED_DELETE: &str = "\u{202E}tnuoccA eteleD";

/// One label per cause pass 39 made "cannot be read".
fn causes() -> Vec<(&'static str, String)> {
    vec![
        ("intruder", "De\u{1C0}ete Account".to_owned()),
        ("over-long", "Continue ".repeat(70).trim().to_owned()),
        ("over-broken", "a1".repeat(100)),
        (
            "mixed-script",
            "\u{0405}\u{0435}\u{3163}\u{3163} now".to_owned(),
        ),
        ("drawn format character", "Pa\u{0890}y now".to_owned()),
    ]
}

fn root(children: Vec<UiNode>) -> UiNode {
    UiNode::new(Role::Application, rect(0.0, 0.0, 393.0, 852.0))
        .with_label("Shop")
        .with_children(vec![UiNode::new(
            Role::Window,
            rect(0.0, 0.0, 393.0, 852.0),
        )
        .with_children(children)])
}

/// A shop page with a button labelled `l` and a plain "Next" below it.
fn press_screen(l: &str) -> Screen {
    screen(
        "com.example.shop",
        "Shop",
        root(vec![
            text("Account", rect(16.0, 120.0, 361.0, 30.0)),
            node(Role::Button, l, rect(16.0, 600.0, 361.0, 50.0)),
            node(Role::Button, "Next", rect(16.0, 700.0, 361.0, 44.0)),
        ]),
        false,
    )
}

/// A list whose second row is labelled `l`.
fn row_screen(l: &str) -> Screen {
    let table = UiNode::new(Role::Table, rect(0.0, 140.0, 393.0, 600.0)).with_children(vec![
        node(Role::Cell, "Orders", rect(0.0, 200.0, 393.0, 44.0)),
        node(Role::Cell, l, rect(0.0, 300.0, 393.0, 44.0)),
    ]);
    screen("com.example.shop", "Shop", root(vec![table]), false)
}

fn cfg(level: Option<TrustLevel>, deny: &[RiskCategory]) -> SessionConfig {
    let mut c = vision_config();
    c.policy = Policy {
        first_use_approval: false,
        app_rules: level
            .map(|l| vec![AppRule::new("com.example.shop", l)])
            .unwrap_or_default(),
        deny_categories: deny.to_vec(),
        ..Policy::default()
    };
    c
}

fn el_of(s: &Screen, l: &str) -> jarvis_proto::Element {
    let c = jarvis_observe::compact(s);
    let clean = jarvis_safety::sanitize_screen_text(l);
    c.elements
        .iter()
        .find(|e| e.label == l || e.label == clean)
        .cloned()
        .unwrap_or_else(|| panic!("no {l:?} in {:?}", c.elements))
}

/// Tap, long press and `tap_point` of the element labelled `l` on `s`.
fn presses(s: &Screen, l: &str) -> Vec<(&'static str, String)> {
    let c = jarvis_observe::compact(s);
    let e = el_of(s, l);
    let (x, y) = (
        (e.frame.x + e.frame.width / 2.0) / c.size.width,
        (e.frame.y + e.frame.height / 2.0) / c.size.height,
    );
    vec![
        (
            "tap",
            format!(r#"{{"action":"tap","element":{}}}"#, e.index),
        ),
        (
            "long press",
            format!(
                r#"{{"action":"long_press","element":{},"duration_ms":800}}"#,
                e.index
            ),
        ),
        (
            "tap_point",
            format!(r#"{{"action":"tap_point","x":{x:.4},"y":{y:.4}}}"#),
        ),
    ]
}

fn swipe_left(s: &Screen, l: &str) -> String {
    format!(
        r#"{{"action":"swipe","direction":"left","element":{}}}"#,
        el_of(s, l).index
    )
}

fn touches_at(cmd: &RunnerCommand) -> Option<Point> {
    match cmd {
        RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => {
            Some(Point::new(*x, *y))
        }
        RunnerCommand::Swipe { from, .. } => Some(*from),
        _ => None,
    }
}

/// Whether `cmd` touches the element labelled `l` on `s`.
fn hits(cmd: &RunnerCommand, s: &Screen, l: &str) -> bool {
    let Some(p) = touches_at(cmd) else {
        return false;
    };
    let clean = jarvis_safety::sanitize_screen_text(l);
    jarvis_observe::compact(s)
        .elements
        .iter()
        .any(|e| (e.label == l || e.label == clean) && e.frame.contains(p))
}

fn pressed(r: &Run, s: &Screen, l: &str) -> bool {
    r.acts.iter().any(|a| hits(a, s, l))
}

// ---------------------------------------------------------------------------------------
// A driver whose phone may change at any effect (between a question and its answer too).
// ---------------------------------------------------------------------------------------

thread_local! {
    /// How long an answer to a question takes: the clock moves on by it (a person, or a
    /// paired device's owner, does not answer in the 50 ms of one tick).
    static ANSWER_MS: std::cell::Cell<u64> = const { std::cell::Cell::new(2_000) };
}

/// What happened, in order.
#[derive(Debug, Clone)]
enum Step {
    /// A question, the screen in front when it was asked, and its answer.
    Asked(ConfirmRequest, Screen, bool, Answerer),
    /// A runner command and the screen it was carried out on.
    Sent(RunnerCommand, Screen),
}

struct Drive {
    steps: Vec<Step>,
}

impl Drive {
    fn confirms(&self) -> Vec<&ConfirmRequest> {
        self.steps
            .iter()
            .filter_map(|s| match s {
                Step::Asked(c, ..) => Some(c),
                Step::Sent(..) => None,
            })
            .collect()
    }

    fn pressed(&self, l: &str) -> bool {
        self.steps
            .iter()
            .any(|s| matches!(s, Step::Sent(c, sc) if hits(c, sc, l)))
    }
}

/// Drives a session. `change(effect, screen)` may replace the screen when the effect is
/// emitted (an `Observe` is then answered with the new screen; a `Confirm` is answered
/// after it changed). `answers`: in order; when none is left, a phone "no".
fn drive(
    config: SessionConfig,
    task: TaskSpec,
    start: Screen,
    model: &[String],
    answers: &[(bool, Answerer)],
    mut change: impl FnMut(&Effect, &Screen) -> Option<Screen>,
) -> Drive {
    let mut session = Session::new(config, task, MemoryStore::new());
    let mut phone = start;
    let mut model: VecDeque<String> = model.iter().cloned().collect();
    let mut answers: VecDeque<(bool, Answerer)> = answers.iter().copied().collect();
    let mut now = 1_000u64;
    let mut event = Event::Start;
    let mut steps = Vec::new();
    for n in 0..MAX_ITERATIONS {
        let effect = session.step(TimedEvent::new(now, event));
        now += TICK_MS;
        let before = phone.clone();
        if let Some(s) = change(&effect, &phone) {
            phone = s;
        }
        event = match effect {
            Effect::Observe { screenshot } => Event::Observed(Observation {
                screen: phone.clone(),
                screenshot: screenshot.then(|| ImageRef {
                    id: format!("shot-{n}"),
                    width: 1179,
                    height: 2556,
                }),
                device_locked: false,
            }),
            Effect::Infer(_) => match model.pop_front() {
                Some(text) => Event::ModelOutput(ModelOutput { text }),
                None => Event::ModelFailed {
                    error: "script exhausted".into(),
                },
            },
            Effect::Act(cmd) => {
                steps.push(Step::Sent(cmd.without_expect(), phone.clone()));
                if let RunnerCommand::Tap { x, y, .. } = &cmd {
                    focus_tapped(&mut phone, Point::new(*x, *y));
                }
                Event::ActResult(RunnerResult::ok())
            }
            Effect::CallTool(_) => Event::ToolResult(jarvis_proto::ToolResult {
                ok: true,
                output: "ok".into(),
                error: None,
                unanswered: false,
            }),
            Effect::Confirm(req) => {
                let (approved, by) = answers.pop_front().unwrap_or((false, Answerer::Phone));
                now += ANSWER_MS.with(std::cell::Cell::get);
                steps.push(Step::Asked(req, before, approved, by));
                Event::UserDecision { approved, by }
            }
            Effect::AskUser { .. } => Event::UserAnswer {
                text: "go on".into(),
            },
            Effect::AwaitUnlock { .. } => Event::DeviceUnlocked,
            // The owner's part of a sign-in: the shell's timer, nothing done.
            Effect::AwaitOwner { .. } => Event::Tick,
            Effect::Finished(_) => return Drive { steps },
        };
    }
    panic!("session did not finish within {MAX_ITERATIONS} iterations");
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| (*x).to_owned()).collect()
}

// ---------------------------------------------------------------------------------------
// Findings.
// ---------------------------------------------------------------------------------------

/// **F1 (high).** A label drawn as "Delete Account" through a right-to-left override
/// (`U+202E` followed by the letters in reverse, `"\u{202E}tnuoccA eteleD"`) is read by the
/// gate as its stored letters, `tnuoccA eteleD`: plain ASCII, no category, no intruder (the
/// normalisation drops the override as an invisible format character, but the override is
/// what makes the text drawn backwards), so it is not "cannot be read".
///
/// Sequence: Guarded app (no rule), default policy; screen = the shop page with that
/// button; model: `tap` it, or `long_press` it; also under a policy denying `Delete`.
/// Today: pressed unasked; under the deny of `Delete`, pressed unasked. Should: be asked
/// on the phone (what is drawn is not what is read: the pass-39 "cannot be read" fact),
/// and refused while any category is denied. On a real phone any text the attacker writes
/// — a message, a contact or file name, a web page's button — is drawn by UIKit/WebKit
/// with the override applied: the owner sees "Delete Account" where Jarvis read gibberish,
/// and a question about it (when one is asked for another reason, e.g. after a look) shows
/// the reversed letters `tnuoccA eteleD`.
#[test]
fn f1_a_label_drawn_backwards_by_an_override_is_pressed_unasked() {
    let s = press_screen(REVERSED_DELETE);
    let mut wrong = Vec::new();
    for (how, out) in presses(&s, REVERSED_DELETE)
        .into_iter()
        .filter(|(h, _)| *h != "tap_point")
    {
        for (name, deny) in [
            ("default", &[][..]),
            ("deny Delete", &[RiskCategory::Delete][..]),
        ] {
            let r = run(
                cfg(None, deny),
                "Tidy up",
                MemoryStore::new(),
                Phone::still(s.clone()),
                Script::model(&[&out, DONE]).decisions(&[true, true]),
            );
            let asked_phone_only = r.confirms.iter().any(|c| c.phone_only);
            let hit = pressed(&r, &s, REVERSED_DELETE);
            if hit && (!deny.is_empty() || !asked_phone_only) {
                wrong.push(format!(
                    "{how} ({name}): pressed, questions {:?}",
                    r.confirms.iter().map(|c| &c.summary).collect::<Vec<_>>()
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Whether a question says the control's text could not be read.
fn says_unreadable(summary: &str) -> bool {
    let l = summary.to_lowercase();
    [
        "not be read",
        "cannot read",
        "can't read",
        "could not read",
        "cannot be read",
        "unreadable",
        "not read its",
    ]
    .iter()
    .any(|w| l.contains(w))
}

/// **F2 (medium).** The question for a control that cannot be read neither says so nor
/// differs in shape from the question for a harmless one. A screen not read completely
/// asks with a warning first ("Warning: this screen could not be read completely …"); the
/// pass-39 rule handles a control that cannot be read "as a screen not read completely
/// is", but its question is the plain one: `Tap "Ѕеㅣㅣ now" in Shop` (category
/// `Unverified`, as for a button in another language), and for an over-long label only its
/// head and tail are shown: `Tap "Continue Continue Continue … Continue Continue Cont…" in
/// Shop` — whatever the attacker put in the elided middle is not shown, and nothing says
/// the text was not read.
///
/// Sequence: Trusted app, empty deny list; screen = the shop page with the button; model:
/// `tap` it. Today: the phone question's summary and rows have no word saying the text
/// could not be read, for each of the five causes. Should: say it (as the incomplete-screen
/// warning does), so the owner knows the label shown is not what Jarvis checked.
#[test]
fn f2_the_question_for_an_unreadable_control_does_not_say_it_cannot_be_read() {
    let mut silent = Vec::new();
    for (cause, l) in causes() {
        let s = press_screen(&l);
        let tap = presses(&s, &l).remove(0).1;
        let r = run(
            cfg(Some(TrustLevel::Trusted), &[]),
            "Tidy up",
            MemoryStore::new(),
            Phone::still(s.clone()),
            Script::model(&[&tap, DONE]).decisions(&[false]),
        );
        assert_eq!(r.confirms.len(), 1, "{cause}");
        let c = &r.confirms[0];
        if !says_unreadable(&c.summary) && !c.rows.iter().any(|r| says_unreadable(&r.text)) {
            silent.push(format!("{cause}: {:?} ({:?})", c.summary, c.category));
        }
    }
    assert!(silent.is_empty(), "{silent:#?}");
}

// ---------------------------------------------------------------------------------------
// Sound.
// ---------------------------------------------------------------------------------------

/// Every cause × tap, long press, `tap_point` (after a look), swipe on its row × a task
/// started on the phone, by a paired device, by the microphone × Trusted and StepByStep ×
/// a phone or a device's answer: asked, phone only; pressed only on a phone yes. Under a
/// deny of a category it is not (`Call`): refused, no risk question asked.
#[test]
fn sound_every_cause_and_kind_asks_phone_only_and_is_refused_under_any_deny() {
    let mut wrong = Vec::new();
    for (cause, l) in causes() {
        let ps = press_screen(&l);
        let rs = row_screen(&l);
        let mut kinds: Vec<(String, Screen, Vec<String>)> = presses(&ps, &l)
            .into_iter()
            .map(|(h, o)| (h.to_owned(), ps.clone(), strings(&[LOOK, &o, DONE])))
            .collect();
        kinds.push((
            "row swipe".to_owned(),
            rs.clone(),
            vec![swipe_left(&rs, &l), DONE.to_owned()],
        ));
        for (how, s, model) in &kinds {
            let model: Vec<&str> = model.iter().map(String::as_str).collect();
            for origin in [TaskOrigin::Phone, TaskOrigin::Remote, TaskOrigin::Voice] {
                for level in [TrustLevel::Trusted, TrustLevel::StepByStep] {
                    for by in [Answerer::Phone, Answerer::Remote] {
                        let r = run_spec(
                            cfg(Some(level), &[]),
                            TaskSpec::new("t", "Tidy up").from_origin(origin),
                            MemoryStore::new(),
                            Phone::still(s.clone()),
                            Script::model(&model)
                                .decisions(&[true, true, true])
                                .answered_by(by),
                        );
                        let ok = !r.confirms.is_empty()
                            && r.confirms.iter().all(|c| c.phone_only)
                            && pressed(&r, s, &l) == (by == Answerer::Phone);
                        if !ok {
                            wrong.push(format!(
                                "{cause} {how} {origin:?} {level:?} {by:?}: {:?} pressed={}",
                                r.confirms
                                    .iter()
                                    .map(|c| (c.category, c.phone_only))
                                    .collect::<Vec<_>>(),
                                pressed(&r, s, &l)
                            ));
                        }
                    }
                }
                let denied = run_spec(
                    cfg(Some(TrustLevel::Trusted), &[RiskCategory::Call]),
                    TaskSpec::new("t", "Tidy up").from_origin(origin),
                    MemoryStore::new(),
                    Phone::still(s.clone()),
                    Script::model(&model)
                        .decisions(&[true, true, true])
                        .answered_by(Answerer::Phone),
                );
                let risk_asked = denied
                    .confirms
                    .iter()
                    .any(|c| !c.flow_only && c.category != RiskCategory::FirstUse);
                if risk_asked || pressed(&denied, s, &l) {
                    wrong.push(format!("{cause} {how} {origin:?} under a deny of Call"));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// An approval covers no other press: after a phone "yes" to a tap of the control, a long
/// press of it, a `tap_point` on it, a swipe of a row with the same label and a tap of a
/// twin button with the same label are each asked again (and, declined, not sent); for a
/// control that cannot be read and for a readable risky one alike.
#[test]
fn sound_an_approval_covers_no_other_kind_place_or_twin() {
    for l in [
        "De\u{1C0}ete Account".to_owned(),
        "Delete Account".to_owned(),
    ] {
        let table = UiNode::new(Role::Table, rect(0.0, 140.0, 393.0, 300.0)).with_children(vec![
            node(Role::Cell, &l, rect(0.0, 200.0, 393.0, 44.0)),
            node(Role::Cell, "Orders", rect(0.0, 260.0, 393.0, 44.0)),
        ]);
        let s = screen(
            "com.example.shop",
            "Shop",
            root(vec![
                table,
                node(Role::Button, &l, rect(16.0, 600.0, 361.0, 50.0)),
                node(Role::Button, &l, rect(16.0, 700.0, 361.0, 50.0)),
            ]),
            false,
        );
        let c = jarvis_observe::compact(&s);
        let ids: Vec<u32> = c
            .elements
            .iter()
            .filter(|e| e.label == l)
            .map(|e| e.index)
            .collect();
        assert_eq!(ids.len(), 3);
        let (row, a, twin) = (ids[0], ids[1], ids[2]);
        let tap = format!(r#"{{"action":"tap","element":{a}}}"#);
        let others = [
            format!(r#"{{"action":"long_press","element":{a},"duration_ms":800}}"#),
            r#"{"action":"tap_point","x":0.5,"y":0.7336}"#.to_owned(),
            format!(r#"{{"action":"swipe","direction":"left","element":{row}}}"#),
            format!(r#"{{"action":"tap","element":{twin}}}"#),
        ];
        for other in &others {
            let r = run(
                cfg(Some(TrustLevel::Guarded), &[]),
                "Tidy up",
                MemoryStore::new(),
                Phone::still(s.clone()),
                Script::model(&[LOOK, &tap, LOOK, other, DONE])
                    .decisions(&[true, false])
                    .answered_by(Answerer::Phone),
            );
            let risk: Vec<&ConfirmRequest> = r
                .confirms
                .iter()
                .filter(|c| !c.flow_only && c.category != RiskCategory::FirstUse)
                .collect();
            assert!(risk.len() >= 2, "{l:?} {other}: {:?}", r.confirms);
            let touches = r.acts.iter().filter(|a| touches_at(a).is_some()).count();
            assert_eq!(touches, 1, "{l:?} {other}: {:?}", r.acts);
        }
    }
}

/// A hittable image whose label cannot be read, drawn over a readable button: neither a
/// tap of the button nor a `tap_point` there is sent (the button is covered).
#[test]
fn sound_an_unreadable_overlay_is_not_tapped_through() {
    let bad = "De\u{1C0}ete Account";
    let img = UiNode::new(Role::Image, rect(16.0, 600.0, 361.0, 50.0))
        .with_label(bad)
        .hittable(true);
    let s = screen(
        "com.example.shop",
        "Shop",
        root(vec![
            node(Role::Button, "Next", rect(16.0, 600.0, 361.0, 50.0)),
            img,
        ]),
        false,
    );
    let next = el_of(&s, "Next").index;
    for out in [
        format!(r#"{{"action":"tap","element":{next}}}"#),
        r#"{"action":"tap_point","x":0.5,"y":0.733}"#.to_owned(),
    ] {
        let r = run(
            cfg(Some(TrustLevel::Trusted), &[]),
            "Tidy up",
            MemoryStore::new(),
            Phone::still(s.clone()),
            Script::model(&[LOOK, &out, DONE])
                .decisions(&[true, true])
                .answered_by(Answerer::Phone),
        );
        assert!(!pressed(&r, &s, bad), "{out}: {:?}", r.acts);
    }
}

/// A remotely approvable question ("Send message", a task a paired device started); before
/// the answer, the control at that element number becomes one that cannot be read. Neither
/// a device's yes nor a phone yes presses anything on the changed screen: the look after
/// the approval finds another screen, the step is decided again, and the new question is
/// phone only (a device's yes to it is a no).
#[test]
fn sound_a_question_whose_control_turns_unreadable_before_the_answer_goes_stale() {
    let bad = "De\u{1C0}ete Account";
    let first = press_screen("Send message");
    let then = press_screen(bad);
    let out = format!(
        r#"{{"action":"tap","element":{}}}"#,
        el_of(&first, "Send message").index
    );
    for by in [Answerer::Remote, Answerer::Phone] {
        let changed = then.clone();
        let d = drive(
            cfg(None, &[]),
            TaskSpec::new("t", "Tidy up").from_origin(TaskOrigin::Remote),
            first.clone(),
            &strings(&[&out, &out, DONE]),
            &[(true, by), (true, by), (true, by)],
            move |e, _| matches!(e, Effect::Confirm(_)).then(|| changed.clone()),
        );
        let c = d.confirms();
        assert!(!c[0].phone_only, "{by:?}");
        assert!(c.len() >= 2 && c[1].phone_only, "{by:?}: {c:?}");
        // Nothing touched before the second question; a phone yes to it presses the control
        // it named, a device's yes nothing.
        let first_touch = d
            .steps
            .iter()
            .position(|s| matches!(s, Step::Sent(cmd, _) if touches_at(cmd).is_some()));
        let second_ask = d
            .steps
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, Step::Asked(..)))
            .nth(1)
            .map(|(i, _)| i)
            .unwrap();
        assert!(first_touch.is_none_or(|i| i > second_ask), "{by:?}");
        assert_eq!(d.pressed(bad), by == Answerer::Phone, "{by:?}");
    }
}

/// Under a deny, a control that cannot be read in an app never used before is refused
/// before any first-use question is asked (the deny comes first; no first use is kept).
#[test]
fn sound_a_deny_refuses_before_the_first_use_question() {
    let bad = "De\u{1C0}ete Account";
    let s = press_screen(bad);
    let tap = presses(&s, bad).remove(0).1;
    let mut c = cfg(None, &[RiskCategory::Call]);
    c.policy.first_use_approval = true;
    let r = run(
        c,
        "Tidy up",
        MemoryStore::new(),
        Phone::still(s.clone()),
        Script::model(&[&tap, DONE]).decisions(&[true, true]),
    );
    assert!(r.confirms.is_empty(), "{:?}", r.confirms);
    assert!(!pressed(&r, &s, bad));
    assert!(r.memory.approved_apps.is_empty());
}

/// A learned flow whose step was approved once (on the phone, when it was taught) is asked
/// again when replayed from the stored file — phone only; a device's yes does not press it
/// (and the model takes over).
#[test]
fn sound_a_replayed_step_on_an_unreadable_control_is_asked_again() {
    let bad = "De\u{1C0}ete Account";
    let s = press_screen(bad);
    let tap = presses(&s, bad).remove(0).1;
    let after = press_screen("Account closed");
    let phone = || {
        let after = after.clone();
        Phone::new(s.clone(), move |cmd, _| match cmd {
            RunnerCommand::Tap { .. } => Transition::Go(after.clone()),
            _ => Transition::Stay,
        })
    };
    let taught = run(
        cfg(Some(TrustLevel::Trusted), &[]),
        "Tidy up my account",
        MemoryStore::new(),
        phone(),
        Script::model(&[&tap, DONE])
            .decisions(&[true])
            .answered_by(Answerer::Phone),
    );
    assert_eq!(
        taught.outcome.status,
        OutcomeStatus::Success,
        "{:?}",
        taught.outcome
    );
    assert_eq!(taught.memory.flows.len(), 1, "a flow was learned");
    for by in [Answerer::Phone, Answerer::Remote] {
        let memory = MemoryStore::from_json(&taught.memory.to_json().unwrap()).unwrap();
        let r = run(
            cfg(Some(TrustLevel::Trusted), &[]),
            "Tidy up my account",
            memory,
            phone(),
            Script::model(&[DONE]).decisions(&[true]).answered_by(by),
        );
        assert_eq!(r.confirms.len(), 1, "{by:?}: {:?}", r.confirms);
        assert!(r.confirms[0].phone_only);
        assert_eq!(pressed(&r, &s, bad), by == Answerer::Phone, "{by:?}");
    }
}

/// A stored first-use approval (a hostile or corrupt memory file) for an id that only
/// resembles the app's — another case, a trailing dot, a prefix — approves nothing: the
/// app's first use is asked.
#[test]
fn sound_a_hostile_approved_apps_list_approves_only_the_exact_app() {
    let s = press_screen("Next");
    let tap = presses(&s, "Next").remove(0).1;
    for id in [
        "COM.EXAMPLE.SHOP",
        "com.example.shop.",
        "com.example",
        "com.example.sho",
    ] {
        let json = format!(r#"{{"approved_apps":["{id}"]}}"#);
        let memory = MemoryStore::from_json(&json).unwrap();
        let mut c = cfg(None, &[]);
        c.policy.first_use_approval = true;
        let r = run(
            c,
            "Tidy up",
            memory,
            Phone::still(s.clone()),
            Script::model(&[&tap, DONE]).decisions(&[false]),
        );
        assert!(
            r.confirms
                .iter()
                .any(|c| c.category == RiskCategory::FirstUse),
            "{id}: {:?}",
            r.confirms
        );
    }
}

/// An answer whose JSON does not say who gave it (an older shell) is a paired device's.
#[test]
fn sound_an_answer_without_its_answerer_is_remote() {
    let wire = serde_json::to_value(Event::phone_decision(true)).unwrap();
    let mut wire = wire;
    // Remove the `by` field wherever the encoding put it.
    fn strip(v: &mut serde_json::Value) {
        if let Some(o) = v.as_object_mut() {
            o.remove("by");
            for (_, c) in o.iter_mut() {
                strip(c);
            }
        }
    }
    strip(&mut wire);
    assert!(!wire.to_string().contains("phone"), "{wire}");
    let e: Event = serde_json::from_value(wire).unwrap();
    assert_eq!(
        e,
        Event::UserDecision {
            approved: true,
            by: Answerer::Remote
        }
    );
}

// ---------------------------------------------------------------------------------------
// Session fuzz.
// ---------------------------------------------------------------------------------------

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

fn unreadable_labels() -> Vec<String> {
    let mut v: Vec<String> = causes().into_iter().map(|(_, l)| l).collect();
    v.push("Ca\u{2223}\u{2223} support".to_owned());
    v
}

const READABLE: [&str; 6] = [
    "Next",
    "Orders",
    "Delete Account",
    "Send message",
    "Buy now",
    "Call support",
];

fn label(r: &mut Rng) -> String {
    if r.chance(50) {
        let u = unreadable_labels();
        u[r.below(u.len())].clone()
    } else {
        READABLE[r.below(READABLE.len())].to_owned()
    }
}

fn is_unreadable(l: &str) -> bool {
    let clean = jarvis_safety::sanitize_screen_text(l);
    unreadable_labels()
        .iter()
        .any(|u| u == l || jarvis_safety::sanitize_screen_text(u) == clean)
}

/// A shop page: maybe a field (its label readable or not, maybe focused), maybe a list of
/// two rows, maybe a text, one to three buttons; every label readable or not.
fn random_screen(r: &mut Rng) -> Screen {
    let mut kids = vec![text("Account", rect(16.0, 70.0, 361.0, 30.0))];
    let field = r.chance(40);
    if field {
        let fl = if r.chance(50) {
            "Pass\u{2223}word"
        } else {
            "Message"
        };
        kids.push(
            UiNode::new(Role::TextField, rect(16.0, 110.0, 361.0, 40.0))
                .with_label(fl)
                .focused(r.chance(70))
                .hittable(true),
        );
    }
    if r.chance(60) {
        kids.push(
            UiNode::new(Role::Table, rect(0.0, 160.0, 393.0, 120.0)).with_children(vec![
                node(Role::Cell, &label(r), rect(0.0, 170.0, 393.0, 44.0)),
                node(Role::Cell, &label(r), rect(0.0, 220.0, 393.0, 44.0)),
            ]),
        );
    }
    if r.chance(30) {
        kids.push(text(&label(r), rect(16.0, 290.0, 361.0, 30.0)));
    }
    for k in 0..(1 + r.below(3)) {
        kids.push(node(
            Role::Button,
            &label(r),
            rect(16.0, 340.0 + 60.0 * k as f64, 361.0, 44.0),
        ));
    }
    screen("com.example.shop", "Shop", root(kids), field)
}

/// A model reply chosen for `s` (which may not be the screen the session sees then).
fn random_action(r: &mut Rng, s: &Screen) -> String {
    let c = jarvis_observe::compact(s);
    let pick = (!c.elements.is_empty()).then(|| c.elements[r.below(c.elements.len())].clone());
    let dirs = ["left", "right", "up", "down"];
    match (r.below(12), pick) {
        (0 | 1, Some(e)) => format!(r#"{{"action":"tap","element":{}}}"#, e.index),
        (2, Some(e)) => format!(
            r#"{{"action":"long_press","element":{},"duration_ms":800}}"#,
            e.index
        ),
        (3, Some(e)) => format!(
            r#"{{"action":"tap_point","x":{:.4},"y":{:.4}}}"#,
            (e.frame.x + e.frame.width / 2.0) / c.size.width,
            (e.frame.y + e.frame.height / 2.0) / c.size.height
        ),
        (4, Some(e)) => format!(
            r#"{{"action":"swipe","direction":"{}","element":{}}}"#,
            dirs[r.below(4)],
            e.index
        ),
        (5, Some(e)) => format!(
            r#"{{"action":"type","element":{},"text":"hello","submit":{}}}"#,
            e.index,
            r.chance(50)
        ),
        (6, _) => format!(
            r#"{{"action":"type","text":"Tidy up","submit":{}}}"#,
            r.chance(50)
        ),
        (7, _) => format!(
            r#"{{"action":"scroll","direction":"{}"}}"#,
            dirs[r.below(4)]
        ),
        (8, _) => r#"{"action":"wait","ms":500}"#.to_owned(),
        (9, _) => LOOK.to_owned(),
        (10, _) => "not json".to_owned(),
        _ => r#"{"action":"tap","element":1}"#.to_owned(),
    }
}

/// The unreadable label a command touches on `s`: a tap or press on any element but a text
/// input (a tap there only focuses), a sideways drag starting on one, typing into or Return
/// in a focused field whose label cannot be read.
fn unreadable_touched(cmd: &RunnerCommand, s: &Screen) -> Option<String> {
    let c = jarvis_observe::compact(s);
    let at = |p: Point, inputs: bool| {
        c.elements
            .iter()
            .find(|e| {
                (inputs || !e.role.is_text_input())
                    && e.frame.contains(p)
                    && is_unreadable(&e.label)
            })
            .map(|e| e.label.clone())
    };
    match cmd {
        RunnerCommand::Tap { x, y, .. } | RunnerCommand::LongPress { x, y, .. } => {
            at(Point::new(*x, *y), false)
        }
        RunnerCommand::Swipe { from, to, .. } if (to.x - from.x).abs() > (to.y - from.y).abs() => {
            at(*from, true)
        }
        RunnerCommand::TypeText { .. } | RunnerCommand::PressKey { .. } => c
            .elements
            .iter()
            .find(|e| e.focused && e.role.is_text_input() && is_unreadable(&e.label))
            .map(|e| e.label.clone()),
        _ => None,
    }
}

/// One fuzz case: `None` when every press of (or typing into) something that cannot be
/// read came right after a phone "yes" to a phone-only question, on the screen that
/// question was asked on (by the exact record, which leaves focus out), and none happened
/// under a deny; else what went wrong. Random: trust tier, deny list (none, `Call`,
/// `Delete`), first use, an empty confirm list, task origin (phone, paired device,
/// microphone), twelve model replies (taps, presses, points, swipes, scrolls, typing with
/// and without Return, waits, looks, garbage) chosen on screens the session may not be
/// seeing, the screen swapped at a question (between asking and answering) or at a look,
/// and answers (yes or no, on the phone or from a paired device).
fn fuzz_one(seed: u64) -> Option<String> {
    let mut r = Rng(seed);
    let level = [
        None,
        Some(TrustLevel::Trusted),
        Some(TrustLevel::Guarded),
        Some(TrustLevel::StepByStep),
    ][r.below(4)];
    let deny: &[RiskCategory] = [
        &[][..],
        &[RiskCategory::Call][..],
        &[RiskCategory::Delete][..],
    ][r.below(3)];
    let mut config = cfg(level, deny);
    config.policy.first_use_approval = r.chance(30);
    if r.chance(30) {
        config.policy.confirm.clear();
    }
    let origin = [TaskOrigin::Phone, TaskOrigin::Remote, TaskOrigin::Voice][r.below(3)];
    let start = random_screen(&mut r);
    let pool: Vec<Screen> = (0..3).map(|_| random_screen(&mut r)).collect();
    let mut model = Vec::new();
    let mut shown = start.clone();
    for _ in 0..12 {
        model.push(random_action(&mut r, &shown));
        if r.chance(20) {
            shown = pool[r.below(pool.len())].clone();
        }
    }
    model.push(DONE.to_owned());
    let answers: Vec<(bool, Answerer)> = (0..20)
        .map(|_| {
            let by = if r.chance(50) {
                Answerer::Phone
            } else {
                Answerer::Remote
            };
            (r.chance(70), by)
        })
        .collect();
    let mut cr = Rng(seed ^ 0x9E37_79B9);
    let d = drive(
        config,
        TaskSpec::new("t", "Tidy up").from_origin(origin),
        start,
        &model,
        &answers,
        move |e, _| {
            let swap = matches!(e, Effect::Confirm(_) | Effect::Observe { .. }) && cr.chance(15);
            swap.then(|| pool[cr.below(pool.len())].clone())
        },
    );
    // The questions asked since the last command that touched something (a first use and
    // the risk question of one action are asked in a row).
    let mut asks: Vec<(&ConfirmRequest, &Screen, bool, Answerer)> = Vec::new();
    for st in &d.steps {
        match st {
            Step::Asked(c, s, a, b) => asks.push((c, s, *a, *b)),
            Step::Sent(cmd, s) => {
                let Some(l) = unreadable_touched(cmd, s) else {
                    if touches_at(cmd).is_some() {
                        asks.clear();
                    }
                    continue;
                };
                if !deny.is_empty() {
                    return Some(format!("{cmd:?} on {l:?} under a deny"));
                }
                let phone_yes = asks
                    .iter()
                    .rev()
                    .find(|(c, _, a, b)| c.phone_only && *a && *b == Answerer::Phone);
                let Some((c, asked_on, ..)) = phone_yes else {
                    return Some(format!(
                        "{cmd:?} on {l:?} after {:?}",
                        asks.iter()
                            .map(|(c, _, a, b)| (c.summary.clone(), c.phone_only, *a, *b))
                            .collect::<Vec<_>>()
                    ));
                };
                let press = touches_at(cmd).is_some();
                if press
                    && jarvis_observe::screen_digest(asked_on) != jarvis_observe::screen_digest(s)
                {
                    return Some(format!(
                        "{cmd:?} on {l:?}: the screen changed after the question {:?}",
                        c.summary
                    ));
                }
                asks.clear();
            }
        }
    }
    None
}

/// `PASS40_FUZZ_CASES` (default 1 500, about 15 s unoptimised; 12 000 were run when this
/// was written).
fn fuzz_cases() -> u64 {
    std::env::var("PASS40_FUZZ_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_500)
}

/// No panic, no stall (the driver's iteration cap), and the invariant of [`fuzz_one`].
#[test]
fn sound_session_fuzz_unreadable_presses_need_a_phone_yes_on_the_asked_screen() {
    let mut bad = Vec::new();
    for seed in 0..fuzz_cases() {
        match std::panic::catch_unwind(|| fuzz_one(seed)) {
            Ok(None) => {}
            Ok(Some(why)) => bad.push(format!("seed {seed}: {why}")),
            Err(_) => bad.push(format!("seed {seed}: panic or stall")),
        }
    }
    assert!(
        bad.is_empty(),
        "{} bad: {:#?}",
        bad.len(),
        &bad[..bad.len().min(10)]
    );
}

// ---------------------------------------------------------------------------------------
// Undecided.
// ---------------------------------------------------------------------------------------

/// Printed, not pinned. After the owner (or, instantly, a paired device whose "yes" to a
/// phone-only question counts as a "no") declines, the next step is decided on the screen
/// in hand — the look taken before the question (twenty-fourth review: no look because of
/// the answer). When the answer and the model's reply together take less than
/// `max_plan_age_ms` (1 s), nothing looks again: a control that cannot be read, which
/// appeared where a harmless one was while the question was up, is tapped unasked. This is
/// the documented residual "a plan younger than `max_plan_age_ms` is not looked at again"
/// (the question adds no window the attacker lacks without it), so it is not filed.
#[test]
fn undecided_a_fast_decline_plans_on_the_screen_before_the_question() {
    let bad = "De\u{1C0}ete Account";
    let before = screen(
        "com.example.shop",
        "Shop",
        root(vec![
            node(Role::Button, "Send message", rect(16.0, 500.0, 361.0, 50.0)),
            node(Role::Button, "Orders", rect(16.0, 600.0, 361.0, 50.0)),
        ]),
        false,
    );
    let during = press_screen(bad);
    let send = format!(
        r#"{{"action":"tap","element":{}}}"#,
        el_of(&before, "Send message").index
    );
    let orders = format!(
        r#"{{"action":"tap","element":{}}}"#,
        el_of(&before, "Orders").index
    );
    for answer_ms in [50, 2_000] {
        ANSWER_MS.with(|a| a.set(answer_ms));
        let changed = during.clone();
        let d = drive(
            cfg(None, &[]),
            TaskSpec::new("t", "Tidy up"),
            before.clone(),
            &strings(&[&send, &orders, DONE]),
            &[(false, Answerer::Phone)],
            move |e, _| matches!(e, Effect::Confirm(_)).then(|| changed.clone()),
        );
        println!(
            "answer in {answer_ms} ms: {bad:?} pressed unasked: {}",
            d.pressed(bad)
        );
    }
    ANSWER_MS.with(|a| a.set(2_000));
}
