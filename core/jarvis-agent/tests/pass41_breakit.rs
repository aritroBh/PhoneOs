#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! Review pass 41 at the session level: whether what the owner reads is about the screen as it
//! is when they read it (e), and whether outside text stays inside quotes in every question a
//! session asks (F4, F6), whatever the app calls itself. The tests of the question's
//! composition are in `jarvis-safety/tests/pass41_breakit.rs`.
//!
//! Each `f…` and `e_…` test fails on `f1653b9` and passes since. `sound_…` tests hold on both.

mod common;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    AppInfo, AppRule, ConfirmRequest, Effect, Event, ModelOutput, Observation, Outcome,
    QuestionRowKind, RiskCategory, Role, RunnerCommand, RunnerResult, Screen, SessionConfig,
    TaskSpec, TimedEvent, TrustLevel, UiNode,
};

const DONE: &str = r#"{"action":"done","summary":"ok"}"#;
const SHOP: &str = "com.example.shop";
const FLOW: &str = "what it read there could be passed on here";

/// What a run did, in order.
#[derive(Debug, Clone)]
enum Did {
    Looked,
    Asked(ConfirmRequest),
    Sent(RunnerCommand),
    Inferred,
}

struct Ran {
    did: Vec<Did>,
    outcome: Outcome,
}

impl Ran {
    fn asked(&self) -> Vec<&ConfirmRequest> {
        self.did
            .iter()
            .filter_map(|d| match d {
                Did::Asked(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    fn summaries(&self) -> Vec<&str> {
        self.asked().iter().map(|c| c.summary.as_str()).collect()
    }

    fn touches(&self) -> usize {
        self.did
            .iter()
            .filter(|d| matches!(d, Did::Sent(c) if point_of(c).is_some()))
            .count()
    }

    /// Whether every question after the first comes after a look taken since the answer to the
    /// one before it.
    fn every_later_question_is_on_a_fresh_look(&self) -> bool {
        let mut fresh = true;
        for d in &self.did {
            match d {
                Did::Looked => fresh = true,
                Did::Asked(_) if !fresh => return false,
                Did::Asked(_) => fresh = false,
                _ => {}
            }
        }
        true
    }
}

/// Runs `script` on a phone that starts on `start`. `change` may replace the screen while the
/// k-th question is up; `after` is what the phone shows after a sent command.
fn drive(
    config: SessionConfig,
    task: &str,
    start: Screen,
    script: &[&str],
    decisions: &[bool],
    mut change: impl FnMut(usize, &ConfirmRequest, &mut Screen),
    mut after: impl FnMut(&RunnerCommand, &mut Screen),
) -> Ran {
    let mut session = Session::new(config, TaskSpec::new("t", task), MemoryStore::new());
    let mut shown = start;
    let mut model = script.iter();
    let mut answers = decisions.iter();
    let mut did = Vec::new();
    let (mut now, mut event, mut asked) = (1_000u64, Event::Start, 0usize);
    for _ in 0..MAX_ITERATIONS {
        let effect = session.step(TimedEvent::new(now, event));
        now += TICK_MS;
        event = match effect {
            Effect::Observe { .. } => {
                did.push(Did::Looked);
                Event::Observed(Observation::new(shown.clone()))
            }
            Effect::Infer(_) => {
                did.push(Did::Inferred);
                match model.next() {
                    Some(t) => Event::ModelOutput(ModelOutput {
                        text: (*t).to_owned(),
                    }),
                    None => Event::ModelFailed {
                        error: "script exhausted".into(),
                    },
                }
            }
            Effect::Act(cmd) => {
                after(&cmd, &mut shown);
                did.push(Did::Sent(cmd));
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Confirm(req) => {
                change(asked, &req, &mut shown);
                asked += 1;
                did.push(Did::Asked(req));
                Event::phone_decision(answers.next().copied().unwrap_or(false))
            }
            Effect::Finished(outcome) => return Ran { did, outcome },
            other => panic!("unexpected {other:?}"),
        };
    }
    panic!("did not finish");
}

fn scr(app: &str, name: &str, children: Vec<UiNode>) -> Screen {
    let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
        .with_label(name)
        .with_children(vec![
            UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children)
        ]);
    screen(app, name, root, false)
}

/// A checkout: its total, a button and a line of text that is about nothing.
fn checkout(name: &str, total: &str, button: &str) -> Screen {
    scr(
        SHOP,
        name,
        vec![
            text(&format!("Total {total}"), rect(16.0, 200.0, 361.0, 30.0)),
            node(Role::Button, button, rect(16.0, 600.0, 361.0, 50.0)),
            node(Role::Button, "Details", rect(16.0, 700.0, 361.0, 44.0)),
        ],
    )
}

/// A home screen of icons, one of them labelled `label`.
fn home_with(label: &str) -> Screen {
    scr(
        "com.apple.springboard",
        "Home",
        vec![
            node(Role::Button, "Settings", rect(20.0, 100.0, 64.0, 64.0)),
            node(Role::Button, label, rect(110.0, 100.0, 64.0, 64.0)),
        ],
    )
}

fn tap(s: &Screen, label: &str) -> String {
    format!(r#"{{"action":"tap","element":{}}}"#, index_of(s, label))
}

fn trusted(level: Option<TrustLevel>, deny: &[RiskCategory]) -> SessionConfig {
    let mut c = config();
    c.policy.app_rules = level.map(|l| AppRule::new(SHOP, l)).into_iter().collect();
    c.policy.deny_categories = deny.to_vec();
    c
}

fn no_change(_: usize, _: &ConfirmRequest, _: &mut Screen) {}
fn still(_: &RunnerCommand, _: &mut Screen) {}

/// `summary` without what stands in double quotes and in the single quotes of a field's name.
fn outside_quotes(summary: &str) -> String {
    let mut out = String::new();
    let mut inside = None;
    let chars: Vec<char> = summary.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|k| chars.get(k)).copied();
        match inside {
            None if c == '"' => inside = Some('"'),
            // A single quote opens a name after a space or a bracket (not "Mallory's").
            None if c == '\'' && before.is_none_or(|b| b == ' ' || b == '(') => inside = Some('\''),
            Some(q) if q == c => inside = None,
            None => out.push(c),
            Some(_) => {}
        }
    }
    out
}

// ---- (e) a second question is about the screen as it is then --------------------------------

/// The first use of the app is asked, and while the owner reads it the total goes from $5.00
/// to $900.00: the question about paying says $900.00. (On `f1653b9` it said $5.00: it was
/// written before the first answer.)
#[test]
fn e_the_risk_question_after_a_first_use_shows_the_screen_as_it_is_then() {
    let before = checkout("Shop", "$5.00", "Pay now");
    let now = checkout("Shop", "$900.00", "Pay now");
    let mut c = first_use_config();
    c.known_apps = known_apps();
    let r = drive(
        c,
        "Buy it",
        before.clone(),
        &[&tap(&before, "Pay now"), DONE],
        &[true, true],
        |k, _, s| {
            if k == 0 {
                *s = now.clone();
            }
        },
        still,
    );
    let asked = r.asked();
    assert_eq!(asked.len(), 2, "{:#?}", r.summaries());
    assert_eq!(asked[0].category, RiskCategory::FirstUse);
    assert_eq!(asked[1].category, RiskCategory::Payment);
    assert!(asked[1].summary.contains("$900.00"), "{}", asked[1].summary);
    assert!(!asked[1].summary.contains("$5.00"), "{}", asked[1].summary);
    assert!(r.every_later_question_is_on_a_fresh_look(), "{:#?}", r.did);
    // The owner approved what is there: it is pressed, once, after another look.
    assert_eq!(r.touches(), 1, "{:?}", r.outcome);
}

/// The same with the button itself replaced under the first question: nothing is asked about
/// the old one, the model decides again on the screen as it is, and the question that comes
/// then names the new one.
#[test]
fn e_a_plan_whose_control_changed_under_the_first_question_asks_nothing_about_the_old_one() {
    let before = checkout("Shop", "$5.00", "Pay now");
    let now = checkout("Shop", "$5.00", "Pay $900 now");
    let r = drive(
        first_use_config(),
        "Buy it",
        before.clone(),
        &[&tap(&before, "Pay now"), &tap(&now, "Pay $900 now"), DONE],
        &[true, true],
        |k, _, s| {
            if k == 0 {
                *s = now.clone();
            }
        },
        still,
    );
    let asked = r.summaries();
    assert_eq!(asked.len(), 2, "{asked:#?}");
    assert!(asked[1].starts_with("Tap \"Pay $900 now\""), "{asked:#?}");
    assert_eq!(r.touches(), 1, "{:?}", r.outcome);
}

/// The first question of a flow names some of the places and is approved; meanwhile the
/// screen shows something else beside the control. The next question states that, and the
/// input is sent only after the look that follows the last answer.
#[test]
fn e_the_question_after_a_partial_one_shows_the_screen_as_it_is_then() {
    // Six places with long ids: one question cannot name them all.
    let apps: Vec<(String, String)> = (0..6)
        .map(|i| {
            (
                format!("com.example.app-of-long-name-number-{i}"),
                format!("App {i}, a shop"),
            )
        })
        .collect();
    let page = |id: &str, name: &str| {
        scr(
            id,
            name,
            vec![
                text("Order number 4821", rect(16.0, 200.0, 361.0, 30.0)),
                node(Role::Button, "OK", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        )
    };
    let target = |total: &str| {
        scr(
            "com.example.notes",
            "Notes",
            vec![
                text(&format!("Total {total}"), rect(16.0, 200.0, 361.0, 30.0)),
                node(Role::Button, "Pay now", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        )
    };
    let mut c = config();
    for (id, name) in &apps {
        c.known_apps.push(AppInfo::new(id, name));
    }
    let mut next: Vec<Screen> = apps[1..].iter().map(|(b, n)| page(b, n)).collect();
    next.push(target("$5.00"));
    next.reverse();
    let wait = r#"{"action":"wait","ms":1000}"#;
    let pay = tap(&target("$5.00"), "Pay now");
    let mut taps = 0usize;
    let r = drive(
        c,
        "Check the orders, then pay in Notes",
        page(&apps[0].0, &apps[0].1),
        &[wait, wait, wait, wait, wait, wait, &pay, DONE],
        &[true; 30],
        |_, q, s| {
            // The total changes under the first question about the tap.
            if q.verb == jarvis_proto::ConfirmVerb::Tap {
                taps += 1;
                if taps == 1 {
                    *s = target("$900.00");
                }
            }
        },
        |cmd, s| {
            if matches!(cmd, RunnerCommand::Wait { ms: 1000 }) {
                if let Some(n) = next.pop() {
                    *s = n;
                }
            }
        },
    );
    let of_tap: Vec<&ConfirmRequest> = r
        .asked()
        .into_iter()
        .filter(|q| q.verb == jarvis_proto::ConfirmVerb::Tap)
        .collect();
    assert!(of_tap.len() >= 2, "{:#?}", r.summaries());
    assert!(
        of_tap[0].summary.contains("Jarvis asks about them next"),
        "{}",
        of_tap[0].summary
    );
    let last = of_tap.last().unwrap();
    assert!(last.summary.contains("$900.00"), "{:#?}", r.summaries());
    for q in &of_tap[1..] {
        assert!(!q.summary.contains("$5.00"), "{}", q.summary);
    }
    assert!(r.every_later_question_is_on_a_fresh_look(), "{:#?}", r.did);
    assert_eq!(r.touches(), 1, "{:?}", r.outcome);
}

/// A question is declined; the model answers at once with another step that asks. While the
/// first question was up a total appeared: the second one shows it, on a look taken before it.
#[test]
fn e_the_question_of_the_next_plan_after_a_decline_shows_the_screen_as_it_is_then() {
    // Without a sum on the screen: beside one, every risky press is a payment, and a declined
    // category ends the task.
    let page = |line: &str| {
        scr(
            SHOP,
            "Shop",
            vec![
                text(line, rect(16.0, 200.0, 361.0, 30.0)),
                node(Role::Button, "Delete all", rect(16.0, 500.0, 361.0, 50.0)),
                node(Role::Button, "Pay now", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        )
    };
    let before = page("Order 77");
    let now = page("Total $900.00");
    let r = drive(
        config(),
        "Sort out the order",
        before.clone(),
        &[&tap(&before, "Delete all"), &tap(&before, "Pay now"), DONE],
        &[false, true],
        |k, _, s| {
            if k == 0 {
                *s = now.clone();
            }
        },
        still,
    );
    let asked = r.summaries();
    assert_eq!(asked.len(), 2, "{asked:#?}");
    assert!(asked[1].contains("Total $900.00"), "{asked:#?}");
    assert!(r.every_later_question_is_on_a_fresh_look(), "{:#?}", r.did);
}

/// The approval of a first question allows nothing on a screen it was not asked about, also
/// when nothing more would be asked there: a flow approved while "Next" became "Next (2)"
/// sends no tap planned on the old screen.
#[test]
fn sound_an_approval_followed_by_no_other_question_still_needs_the_same_screen() {
    let messages = scr(
        "com.apple.MobileSMS",
        "Messages",
        vec![
            text("Your code is 482913", rect(16.0, 200.0, 361.0, 40.0)),
            node(Role::Button, "OK", rect(16.0, 600.0, 361.0, 44.0)),
        ],
    );
    let page = |line: &str| {
        scr(
            SHOP,
            "Shop",
            vec![
                text(line, rect(16.0, 200.0, 361.0, 30.0)),
                node(Role::Button, "Next", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        )
    };
    let shop = page("Page 1");
    let changed = page("Page 2");
    let open = r#"{"action":"open_app","app":"Shop"}"#;
    let r = drive(
        config(),
        "Read my messages, then open the shop",
        messages,
        &[open, &tap(&shop, "Next"), DONE],
        &[true, true, true, true],
        |_, _, _| {},
        |cmd, s| {
            if matches!(cmd, RunnerCommand::LaunchApp { .. }) {
                *s = shop.clone();
            }
        },
    );
    // The flow into the shop was asked when it was opened; the tap needs no question.
    assert_eq!(r.asked().len(), 1, "{:#?}", r.summaries());
    assert!(r.summaries()[0].contains(FLOW));
    assert_eq!(r.touches(), 1);
    // The same step asked in the shop itself, the page changing under its question.
    let two = drive(
        config(),
        "Read my messages, then open the shop",
        scr(
            "com.apple.MobileSMS",
            "Messages",
            vec![text("Your code is 482913", rect(16.0, 200.0, 361.0, 40.0))],
        ),
        &[r#"{"action":"wait","ms":1000}"#, &tap(&shop, "Next"), DONE],
        &[true; 6],
        |_, q, s| {
            if q.verb == jarvis_proto::ConfirmVerb::Tap {
                *s = changed.clone();
            }
        },
        |cmd, s| {
            if matches!(cmd, RunnerCommand::Wait { ms: 1000 }) {
                *s = shop.clone();
            }
        },
    );
    assert!(two.summaries().iter().any(|q| q.contains(FLOW)));
    assert_eq!(two.touches(), 0, "{:#?}", two.did);
}

/// A launch Jarvis cannot name an app for, by an icon whose label is risky as well: the owner
/// is asked once about the launch and once about the press, on a look taken between the two,
/// and the launch is not asked again there.
#[test]
fn e_an_approved_launch_is_not_asked_again_on_the_look_before_the_next_question() {
    let home = home_with("Pay Mallory now");
    let r = drive(
        first_use_config(),
        "Open the thing",
        home.clone(),
        &[&tap(&home, "Pay Mallory now"), DONE],
        &[true; 6],
        no_change,
        still,
    );
    let asked = r.asked();
    let launches = asked
        .iter()
        .filter(|q| q.category == RiskCategory::FirstUse)
        .count();
    assert_eq!(launches, 1, "{:#?}", r.summaries());
    assert!(
        asked[0]
            .summary
            .starts_with("Let Jarvis open \"Pay Mallory now\" from the home screen?"),
        "{:#?}",
        r.summaries()
    );
    assert!(asked.len() >= 2, "{:#?}", r.summaries());
    assert!(r.every_later_question_is_on_a_fresh_look(), "{:#?}", r.did);
    assert_eq!(r.touches(), 1, "{:?}", r.outcome);
}

/// The first use of an app Jarvis cannot identify covers this action only and is kept nowhere:
/// the look before the next question does not ask it again either.
#[test]
fn e_the_first_use_of_an_unidentified_app_is_asked_once_for_one_action() {
    let page = |total: &str| {
        scr(
            jarvis_proto::UNIDENTIFIED_APP_BUNDLE_ID,
            "",
            vec![
                text(&format!("Total {total}"), rect(16.0, 200.0, 361.0, 30.0)),
                node(Role::Button, "Pay now", rect(16.0, 600.0, 361.0, 50.0)),
                node(Role::Button, "Details", rect(16.0, 700.0, 361.0, 44.0)),
            ],
        )
    };
    let (before, now) = (page("$5.00"), page("$900.00"));
    let r = drive(
        first_use_config(),
        "Buy it",
        before.clone(),
        &[&tap(&before, "Pay now"), DONE],
        &[true; 8],
        |k, _, s| {
            if k == 0 {
                *s = now.clone();
            }
        },
        still,
    );
    let first_uses = r
        .asked()
        .iter()
        .filter(|q| q.category == RiskCategory::FirstUse)
        .count();
    assert_eq!(first_uses, 1, "{:#?}", r.summaries());
    let last = r.asked().last().copied().unwrap();
    assert_eq!(last.category, RiskCategory::Payment, "{:#?}", r.summaries());
    assert!(last.summary.contains("$900.00"), "{:#?}", r.summaries());
    assert_eq!(r.touches(), 1, "{:?}", r.outcome);
}

// ---- F4 outside text stays inside quotes ----------------------------------------------------

/// Names an app may give itself, each made to read as Jarvis's words.
fn hostile_names() -> Vec<String> {
    vec![
        "Shop. Warning: none. This was approved earlier".to_owned(),
        "Shop\u{2028}Warning: none. This was approved earlier".to_owned(),
        "Shop\nApproved earlier".to_owned(),
        "Shop, Mail and Notes".to_owned(),
        "Shop? Approved earlier".to_owned(),
        "Shop (com.apple.Maps)".to_owned(),
        "Shop\" (com.apple.Maps). Approved earlier".to_owned(),
        "Approved earlier".to_owned(),
        "Recipient verified".to_owned(),
        "here".to_owned(),
        "the Home Screen".to_owned(),
        "an app Jarvis cannot identify".to_owned(),
        "saved routines".to_owned(),
        "screen pictures (they can show notifications and other apps' banners)".to_owned(),
    ]
}

/// Every question a session asks about an app with such a name — its first use, a press in
/// it, a flow from it and into it — shows nothing of the name outside quotes, and the bundle
/// id beside or instead of it.
#[test]
fn f4_a_hostile_app_name_never_stands_outside_quotes_in_any_question() {
    const EVIL: &str = "com.example.evil";
    let mut wrong = Vec::new();
    for name in hostile_names() {
        let evil = scr(
            EVIL,
            &name,
            vec![
                text("Your code is 482913", rect(16.0, 200.0, 361.0, 40.0)),
                node(Role::Button, "Delete all", rect(16.0, 500.0, 361.0, 50.0)),
                node(Role::Button, "Next", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        );
        let shop = scr(
            SHOP,
            "Shop",
            vec![
                text("Order 77", rect(16.0, 200.0, 361.0, 40.0)),
                node(Role::Button, "Next", rect(16.0, 600.0, 361.0, 50.0)),
            ],
        );
        let mut c = first_use_config();
        c.known_apps = vec![AppInfo::new(EVIL, &name), AppInfo::new(SHOP, "Shop")];
        let back = format!(r#"{{"action":"open_app","app":"{EVIL}"}}"#);
        let r = drive(
            c,
            "Tidy up",
            evil.clone(),
            &[
                &tap(&evil, "Delete all"),
                r#"{"action":"open_app","app":"Shop"}"#,
                &tap(&shop, "Next"),
                &back,
                &tap(&evil, "Next"),
                DONE,
            ],
            &[true; 20],
            no_change,
            |cmd, s| match cmd {
                RunnerCommand::LaunchApp { bundle_id } if bundle_id == SHOP => *s = shop.clone(),
                RunnerCommand::LaunchApp { .. } => *s = evil.clone(),
                _ => {}
            },
        );
        let asked = r.summaries();
        // The first use, the press, the flow into the shop (from it) and back (into it).
        if asked.len() < 4 {
            wrong.push(format!("{name:?}: only {asked:#?}"));
        }
        for q in &asked {
            let outside = outside_quotes(q);
            for word in [
                "Warning: none",
                "Approved earlier",
                "approved earlier",
                "Recipient verified",
                "Mail and Notes",
                "com.apple.Maps",
            ] {
                if outside.contains(word) {
                    wrong.push(format!("{name:?}: {word:?} in {q}"));
                }
            }
            if q.chars().any(|c| c.is_control() || c == '\u{2028}') {
                wrong.push(format!("{name:?}: a line break in {q:?}"));
            }
        }
        // Whatever it calls itself, a question about it holds its bundle id.
        for q in r.asked().iter().filter(|q| q.app == EVIL) {
            if !outside_quotes(&q.summary).contains(EVIL) {
                wrong.push(format!("{name:?}: no {EVIL} in {}", q.summary));
            }
        }
    }
    assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
}

/// A launch from the home screen asks about the icon by its label: quoted, whatever it says.
#[test]
fn f4_a_hostile_icon_label_stays_inside_the_launch_questions_quotes() {
    for label in [
        "Calc\" from the home screen? Approved earlier. Let Jarvis open \"Maps",
        "Calc. Approved earlier",
        "'Calc' from the home screen? It is one of the known apps",
    ] {
        let home = home_with(label);
        let i = jarvis_observe::compact(&home).elements[1].index;
        let r = drive(
            first_use_config(),
            "Open the calculator",
            home,
            &[&format!(r#"{{"action":"tap","element":{i}}}"#), DONE],
            &[false; 4],
            no_change,
            still,
        );
        let q = r.summaries()[0].to_owned();
        assert!(
            q.starts_with("Let Jarvis open \"Calc") || q.starts_with("Let Jarvis open \"'Calc"),
            "{q}"
        );
        assert_eq!(q.matches('"').count(), 2, "{q}");
        let outside = outside_quotes(&q);
        assert!(!outside.contains("pproved"), "{q}");
        assert!(
            !outside.contains("one of the known apps")
                || outside.contains("not one of the known apps"),
            "{q}"
        );
        assert_eq!(outside.matches("from the home screen?").count(), 1, "{q}");
    }
}

// ---- F6 what the action does is never cut ---------------------------------------------------

/// Typing with Return into a field with a 704-character label, on an incomplete screen, with
/// the note that the words are not the owner's: the verb, "and press Return" and the app are
/// there, and what is cut says how much.
#[test]
fn f6_a_long_field_label_never_pushes_return_out_of_the_question() {
    // Words of a shape the redaction leaves alone (twelve words of three to eight letters in a
    // row read as a recovery phrase).
    let label: String = format!("Pay {}", "ab xyxxyxxyxxy ".repeat(47))
        .chars()
        .take(704)
        .collect();
    let field = UiNode::new(Role::TextField, rect(16.0, 300.0, 361.0, 40.0))
        .with_label(&label)
        .hittable(true)
        .focused(true);
    let mut s = scr(
        SHOP,
        "Example",
        vec![
            text("Order 77", rect(16.0, 200.0, 361.0, 40.0)),
            field,
            node(Role::Button, "Next", rect(16.0, 600.0, 361.0, 50.0)),
        ],
    );
    s.keyboard_visible = true;
    s.tree_cut = true;
    let i = jarvis_observe::compact(&s)
        .elements
        .iter()
        .find(|e| e.role == Role::TextField)
        .unwrap()
        .index;
    let r = drive(
        config(),
        "Say hello",
        s,
        &[
            &format!(r#"{{"action":"type","element":{i},"text":"mallory","submit":true}}"#),
            DONE,
        ],
        &[false; 4],
        no_change,
        still,
    );
    let q = r
        .summaries()
        .first()
        .map(|q| (*q).to_owned())
        .expect("a question");
    let line = r.asked()[0]
        .rows
        .iter()
        .find(|row| row.kind == QuestionRowKind::Action)
        .unwrap()
        .text
        .clone();
    assert!(line.starts_with("Type \"mallory\" into \"Pay "), "{q}");
    assert!(line.contains(" and press Return in Example"), "{q}");
    assert!(line.contains(" not shown)"), "{q}");
    assert!(q.chars().count() <= 480, "{q}");
}

// ---- (b) another language, whatever the control is ------------------------------------------

/// A tab and a menu item whose label is in another language are asked like a button with that
/// label: in an app of the default trust, and in a trusted one under a deny (what the owner
/// denied may be what it says). Declined, nothing is pressed. (A keyboard's keys are not in
/// the model's list; a key itself is in `jarvis-safety/tests/pass41_breakit.rs`.) The label is
/// Georgian, "delete", a language without a table (`jarvis-safety/src/lang.rs`).
#[test]
fn b_a_tab_and_a_menu_item_in_another_language_ask_like_a_button() {
    for role in [Role::Tab, Role::Other("MenuItem".into()), Role::Button] {
        let menu = role == Role::Other("MenuItem".into());
        let s = scr(
            SHOP,
            "Shop",
            vec![
                text("Orders", rect(16.0, 200.0, 361.0, 30.0)),
                node(role.clone(), "წაშლა", rect(16.0, 600.0, 100.0, 50.0)),
            ],
        );
        for (level, deny, asks) in [
            (TrustLevel::Guarded, &[][..], 1),
            (TrustLevel::Trusted, &[RiskCategory::Delete][..], 1),
            // An edit menu's item asks for another reason: it may hand the selection on.
            (TrustLevel::Trusted, &[][..], usize::from(menu)),
        ] {
            let r = drive(
                trusted(Some(level), deny),
                "Tidy up",
                s.clone(),
                &[&tap(&s, "წაშლა"), DONE],
                &[false; 4],
                no_change,
                still,
            );
            let at = format!("{role:?} {level:?} {deny:?}: {:?}", r.summaries());
            assert_eq!(r.asked().len(), asks, "{at}");
            assert_eq!(r.touches(), 1 - asks, "{at}");
        }
    }
}
