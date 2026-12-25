//! A step whose effect shows only seconds later, on the simulated phone: an app that talks to a
//! slow server and shows no sign of it. The runner said that it was done, and the two looks
//! after it still show the old page. That is not known to have failed: the step is looked at
//! again before it is done a second time, a task that is done ends as a success, and slow pages
//! do not add up to a task that "gave up" (`docs/ARCHITECTURE.md`, *What became of a command*).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{ModelOutput, ModelRequest, OutcomeStatus};
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::model::current_lines;
use jarvis_sim::{
    run_with, ClockCosts, Human, Model, ModelError, ObserveMode, RunReport, RunSetup,
    ScriptedModel, SimPhone,
};
use serde_json::{json, Value};

const APP: &str = "com.example.slow";
/// The words of a question about a step that was done once already.
const MAY_HAVE_HAPPENED: &str = "This may already have happened: Jarvis did it once";

/// The times of a phone whose own processor runs the model: a look 0.6 s, a command 1 s, a
/// reply `reply_ms`, an answer of the owner 5 s.
fn on_a_phone(reply_ms: u64) -> RunSetup {
    let mut setup = RunSetup {
        costs: ClockCosts {
            observe_ms: 600,
            infer_ms: reply_ms,
            act_ms: 1_000,
            tool_ms: 300,
            user_ms: 5_000,
        },
        ..setup(ObserveMode::Structured)
    };
    setup.approved_apps.push(APP.to_owned());
    setup
}

/// A phone with this app in front.
fn phone(setup: &RunSetup, state: &Value, screens: &Value) -> SimPhone {
    let mut apps = builtin_apps().unwrap();
    apps.push(
        serde_json::from_value(json!({
            "id": "slow", "bundle_id": APP, "name": "Example", "start": "main",
            "state": state, "screens": screens
        }))
        .unwrap(),
    );
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.set_costs(setup.costs);
    phone.launch("slow").unwrap();
    phone
}

fn run(
    setup: &RunSetup,
    (state, screens): &(Value, Value),
    task: &str,
    model: &mut dyn Model,
    human: &mut Human,
) -> RunReport {
    let mut phone = phone(setup, state, screens);
    let session = setup.session(&phone, "t", task, MemoryStore::new());
    run_with(session, &mut phone, model, human, &setup.options)
}

fn scripted(outputs: &[String]) -> ScriptedModel {
    ScriptedModel::new(outputs.iter().cloned())
}

fn at(y: f64) -> Value {
    json!([16.0, y, 361.0, 40.0])
}

/// A button that counts its taps in `taps` and does the rest `after_ms` later.
fn slow_button(label: &str, y: f64, after_ms: u64, then: Value) -> Value {
    json!({"role": "button", "label": label, "frame": at(y), "on_tap": [
        {"do": "add", "var": "taps", "by": 1},
        {"do": "after", "ms": after_ms, "then": then}
    ]})
}

fn wait(ms: u64) -> String {
    json!({"thought": "t", "action": "wait", "ms": ms}).to_string()
}

fn status(r: &RunReport) -> (OutcomeStatus, &str) {
    (r.outcome.status, r.outcome.summary.as_str())
}

#[track_caller]
fn succeeded(r: &RunReport) {
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}\n{}",
        r.outcome.summary,
        r.transcript()
    );
}

/// How often the owner was asked with these words.
fn asked(r: &RunReport, words: &str) -> usize {
    let summaries = r.confirmations.iter().map(|c| &c.request.summary);
    summaries.filter(|s| s.contains(words)).count()
}

/// "Clock in" of a time sheet whose server answers after so long.
fn time_sheet(after_ms: u64) -> (Value, Value) {
    let set = json!([{"do": "set", "var": "working", "value": true}]);
    (
        json!({"taps": 0, "working": false}),
        json!({"main": {"title": "Time sheet", "elements": [
            slow_button("Clock in", 170.0, after_ms, set),
            {"role": "static_text", "label": "{working ? 'Working since 9:00' : 'Not working'}",
                "frame": at(240.0)},
        ]}}),
    )
}

/// The effect came after both looks: the fresh look before the second tap shows it.
#[test]
fn a_task_whose_effect_came_late_is_a_success() {
    for reply_ms in [2_000, 5_000, 11_000] {
        let r = run(
            &on_a_phone(reply_ms),
            &time_sheet(5_000),
            "Clock me in",
            &mut scripted(&[tap("Clock in"), tap("Clock in"), done("You are clocked in")]),
            &mut Human::approve_all(),
        );
        assert_eq!(state(&r, "slow")["taps"], json!(1), "{}", r.transcript());
        succeeded(&r);
    }
}

/// The page came while the model waited for it.
#[test]
fn a_page_that_came_during_a_wait_makes_done_a_success() {
    let r = run(
        &on_a_phone(1_000),
        &time_sheet(5_000),
        "Clock me in",
        &mut scripted(&[tap("Clock in"), wait(5_000), done("You are clocked in")]),
        &mut Human::approve_all(),
    );
    succeeded(&r);
    assert_eq!(state(&r, "slow")["taps"], json!(1));
}

/// The other side: as long as nothing shows, `done` is not taken for a success, whatever was
/// waited for.
#[test]
fn while_nothing_shows_done_is_not_confirmed() {
    for between in [vec![], vec![wait(5_000)]] {
        let mut script = vec![tap("Clock in")];
        script.extend(between);
        script.push(done("You are clocked in"));
        let r = run(
            &on_a_phone(1_000),
            &time_sheet(900_000),
            "Clock me in",
            &mut scripted(&script),
            &mut Human::approve_all(),
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Failed,
            "{}",
            r.transcript()
        );
        assert!(
            r.outcome.summary.starts_with("Not confirmed: "),
            "{}",
            r.outcome.summary
        );
    }
}

/// A shop whose order goes through after so long, without a sign before.
fn shop(after_ms: u64) -> (Value, Value) {
    let bought = json!([
        {"do": "add", "var": "bought", "by": 1},
        {"do": "goto", "screen": "thanks", "replace": true}
    ]);
    (
        json!({"taps": 0, "bought": 0}),
        json!({
            "main": {"title": "Shop", "elements": [
                {"role": "static_text", "label": "Wireless Headphones", "frame": at(170.0)},
                {"role": "static_text", "label": "$129.00", "frame": at(220.0)},
                slow_button("Buy now", 270.0, after_ms, bought),
            ]},
            "thanks": {"title": "Shop", "elements": [
                {"role": "static_text", "label": "Thank you for your order", "frame": at(170.0)},
            ]}
        }),
    )
}

/// The order went through while the model thought: nobody is asked about buying it again.
#[test]
fn a_purchase_that_went_through_is_not_asked_about_again() {
    let r = run(
        &on_a_phone(11_000),
        &shop(5_000),
        "Buy the headphones",
        &mut scripted(&[
            tap("Buy now"),
            tap("Buy now"),
            done("The headphones are bought"),
        ]),
        &mut Human::approve_all(),
    );
    assert_eq!(asked(&r, "Buy now"), 1, "{}", r.transcript());
    assert_eq!(state(&r, "slow")["bought"], json!(1));
    succeeded(&r);
}

/// A shop that needs longer than the model: the second question says that the first tap may
/// have done it, and the owner's "no" to a second purchase does not deny the first.
#[test]
fn a_second_purchase_is_asked_with_the_first_one_in_mind() {
    let r = run(
        &on_a_phone(11_000),
        &shop(35_000),
        "Buy the headphones",
        &mut scripted(&[
            tap("Buy now"),
            tap("Buy now"),
            wait(10_000),
            done("The headphones are bought"),
        ]),
        &mut Human::scripted(&[true, false]),
    );
    assert_eq!(asked(&r, "Buy now"), 2, "{}", r.transcript());
    assert_eq!(asked(&r, MAY_HAVE_HAPPENED), 1, "{}", r.transcript());
    assert_eq!(state(&r, "slow")["bought"], json!(1));
    succeeded(&r);
}

/// The order goes through while the owner reads the second question: their yes is not carried
/// out on another page, and the task is done all the same.
#[test]
fn a_purchase_that_goes_through_during_the_second_question_is_a_success() {
    let r = run(
        &on_a_phone(11_000),
        &shop(18_000),
        "Buy the headphones",
        &mut scripted(&[
            tap("Buy now"),
            tap("Buy now"),
            done("The headphones are bought"),
        ]),
        &mut Human::approve_all(),
    );
    assert_eq!(asked(&r, "Buy now"), 2, "{}", r.transcript());
    assert_eq!(state(&r, "slow")["bought"], json!(1), "{}", r.transcript());
    succeeded(&r);
}

/// The number at the cart changes late, and the button stays the same: it is not pressed twice.
#[test]
fn an_item_is_not_put_into_the_cart_twice() {
    let cart = (
        json!({"taps": 0, "cart": 0}),
        json!({"main": {"title": "Shop", "elements": [
            {"role": "static_text", "label": "Wireless Headphones", "frame": at(170.0)},
            slow_button("Add to cart", 220.0, 5_000, json!([{"do": "add", "var": "cart", "by": 1}])),
            {"role": "button", "label": "Cart, {cart} items", "frame": at(700.0), "on_tap": []},
        ]}}),
    );
    let r = run(
        &on_a_phone(11_000),
        &cart,
        "Put the headphones into the cart",
        &mut scripted(&[
            tap("Add to cart"),
            tap("Add to cart"),
            done("They are in the cart"),
        ]),
        &mut Human::approve_all(),
    );
    assert_eq!(state(&r, "slow")["cart"], json!(1), "{}", r.transcript());
    succeeded(&r);
}

/// Pages that appear so long after their tap. `same`: every page has a "Next", else each has a
/// button of its own ("Step 1", "Step 2", ...). `pressed` notes the page each tap landed on.
fn pages(count: usize, after_ms: u64, same: bool) -> (Value, Value) {
    let label = if same { "Next" } else { "Step {page}" };
    (
        json!({"page": 1, "pressed": []}),
        json!({"main": {"title": "Form", "elements": [
            {"role": "static_text", "label": "Page {page}", "frame": at(170.0)},
            {"role": "button", "label": label, "frame": at(220.0),
                "when": format!("page <= {count}"),
                "on_tap": [
                    {"do": "append", "to": "pressed", "value": "{page}"},
                    {"do": "after", "ms": after_ms, "then": [{"do": "add", "var": "page", "by": 1}]}
                ]},
            {"role": "static_text", "label": "All done", "frame": at(300.0),
                "when": format!("page > {count}")},
        ]}}),
    )
}

/// A model that does the right thing for the page it sees: presses its button, and says so when
/// there is none left. `waits`: after every press it waits a while first.
struct Reader {
    waits: bool,
    pressed: bool,
    /// The page it saw each time it pressed.
    saw: Vec<String>,
}

impl Reader {
    fn new(waits: bool) -> Self {
        Self {
            waits,
            pressed: false,
            saw: Vec::new(),
        }
    }
}

impl Model for Reader {
    fn generate(&mut self, request: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let lines = current_lines(request);
        let page = lines.iter().find(|l| l.label.starts_with("Page "));
        let button = lines
            .iter()
            .find(|l| l.role == "Button" && (l.label == "Next" || l.label.starts_with("Step ")));
        let text = match button {
            Some(_) if self.waits && self.pressed => {
                self.pressed = false;
                wait(5_000)
            }
            Some(button) => {
                self.pressed = true;
                let seen = page.map(|p| p.label.replace("Page ", ""));
                self.saw.push(seen.unwrap_or_default());
                json!({"thought": "t", "action": "tap", "element": button.index}).to_string()
            }
            None => done("The form is filled in"),
        };
        Ok(ModelOutput { text })
    }
}

/// Six pages that each need five seconds: every step works, so the task ends as done, however
/// fast the model is.
#[test]
fn slow_pages_do_not_add_up_to_a_failed_task() {
    for reply_ms in [2_000, 5_000, 11_000, 19_000] {
        for waits in [false, true] {
            let r = run(
                &on_a_phone(reply_ms),
                &pages(6, 5_000, false),
                "Fill in the form",
                &mut Reader::new(waits),
                &mut Human::approve_all(),
            );
            let what = format!("reply {reply_ms}, waits {waits}: {:?}", status(&r));
            assert_eq!(
                r.outcome.status,
                OutcomeStatus::Success,
                "{what}\n{}",
                r.transcript()
            );
        }
    }
}

/// "Next" on every page: a tap never lands on a page the model has not seen.
#[test]
fn no_page_is_gone_past_unseen() {
    for reply_ms in [5_000, 11_000] {
        let mut model = Reader::new(false);
        let r = run(
            &on_a_phone(reply_ms),
            &pages(4, 5_000, true),
            "Read me every page of the form",
            &mut model,
            &mut Human::approve_all(),
        );
        let landed: Vec<String> = state(&r, "slow")["pressed"]
            .as_array()
            .unwrap()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(landed, ["1", "2", "3", "4"], "{}", r.transcript());
        succeeded(&r);
    }
}

/// The controls: buttons that do nothing still end the task, also when a clock on the page goes
/// on once a minute.
#[test]
fn dead_buttons_still_end_the_task() {
    let dead = |label: &str, y: f64| json!({"role": "button", "label": label, "frame": at(y), "on_tap": [{"do": "add", "var": "taps", "by": 1}]});
    for minutes in [0_u64, 4] {
        let ticks: Vec<Value> = (1..=minutes)
            .map(|m| json!({"do": "after", "ms": m * 60_000, "then": [{"do": "add", "var": "minute", "by": 1}]}))
            .collect();
        let app = (
            json!({"taps": 0, "minute": 0}),
            json!({"main": {"title": "Menu", "on_enter": ticks, "elements": [
                {"role": "static_text", "label": "{minute} min", "frame": at(120.0)},
                dead("One", 170.0), dead("Two", 220.0), dead("Three", 270.0),
                dead("Four", 320.0), dead("Five", 370.0), dead("Six", 420.0),
                dead("Seven", 470.0), dead("Eight", 520.0),
            ]}}),
        );
        let labels = [
            "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight",
        ];
        let mut script: Vec<String> = labels.iter().map(|l| tap(l)).collect();
        script.push(done("Done"));
        let r = run(
            &on_a_phone(11_000),
            &app,
            "Open the menu",
            &mut scripted(&script),
            &mut Human::approve_all(),
        );
        assert_eq!(
            r.outcome.status,
            OutcomeStatus::Failed,
            "{}",
            r.transcript()
        );
        assert!(
            r.outcome.summary.starts_with("Gave up after"),
            "{}",
            r.outcome.summary
        );
    }
}
