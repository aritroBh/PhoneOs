//! Long tasks and stuck ones on the simulated phone. A task may do the same things many times as
//! long as something comes of it: three albums are three trips through the same menu. A task
//! that turns in circles ends, whatever ticks on the screen meanwhile.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{OutcomeStatus, RunnerCommand};
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::{Human, ObserveMode, RunReport, RunSetup, ScriptedModel, SimPhone};
use serde_json::{json, Value};

const APP: &str = "com.example.app";
const WAIT: &str = r#"{"thought":"t","action":"wait","ms":3000}"#;

/// Runs `script` on an app with this state, these screens (the first is `main`) and alerts.
fn run_app(state: Value, screens: Value, alerts: Value, script: &[String]) -> RunReport {
    run_for("Do what I asked for", state, screens, alerts, script)
}

/// The same for this request.
fn run_for(
    task: &str,
    state: Value,
    screens: Value,
    alerts: Value,
    script: &[String],
) -> RunReport {
    let app = serde_json::from_value(json!({
        "id": "app", "bundle_id": APP, "name": "Example", "start": "main",
        "state": state, "screens": screens, "alerts": alerts
    }))
    .unwrap();
    let mut setup = RunSetup {
        // Long enough that only a stuck rule ends a circle.
        max_steps: Some(150),
        max_duration_ms: Some(3_600_000),
        ..setup(ObserveMode::Structured)
    };
    setup.approved_apps.push(APP.to_owned());
    let mut apps = builtin_apps().unwrap();
    apps.push(app);
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.launch("app").unwrap();
    run_phone(
        &setup,
        &mut phone,
        task,
        &mut ScriptedModel::new(script.iter().cloned()),
        &mut Human::approve_all(),
        MemoryStore::new(),
    )
}

/// `round` this many times, then `done`.
fn rounds(times: usize, round: &[String]) -> Vec<String> {
    let mut all: Vec<String> = std::iter::repeat_n(round, times)
        .flatten()
        .cloned()
        .collect();
    all.push(done("Done"));
    all
}

/// Elements stacked from the top, full width.
fn stacked(elements: Value) -> Value {
    let mut y = 160.0;
    let mut out = Vec::new();
    for e in elements.as_array().unwrap() {
        let mut e = e.clone();
        let h = e["h"].as_f64().unwrap_or(40.0);
        e.as_object_mut().unwrap().remove("h");
        e["frame"] = json!([16.0, y, 361.0, h]);
        y += h + 8.0;
        out.push(e);
    }
    Value::Array(out)
}

fn text(label: &str) -> Value {
    json!({"role": "static_text", "label": label})
}

fn button(label: &str, on_tap: Value) -> Value {
    json!({"role": "button", "label": label, "on_tap": on_tap})
}

#[track_caller]
fn went_on(r: &RunReport) {
    assert_eq!(
        r.outcome.status,
        OutcomeStatus::Success,
        "{}\n{}",
        r.outcome.summary,
        r.transcript()
    );
}

/// The task ended as stuck after no more than this many steps.
#[track_caller]
fn stuck_within(r: &RunReport, steps: u32) {
    assert!(
        r.outcome.status == OutcomeStatus::Failed && r.outcome.summary.starts_with("Stuck: "),
        "{}\n{}",
        r.outcome.summary,
        r.transcript()
    );
    assert!(r.outcome.steps <= steps, "{} steps", r.outcome.steps);
}

fn warned(r: &RunReport) -> bool {
    r.requests
        .iter()
        .any(|q| q.user.contains("times in a row; since") || q.user.contains("times over: "))
}

// ---- Tasks that go on ------------------------------------------------------------------------

/// RUN-5: eight rounds through the same menu, another album each time. (It was "Stuck" after
/// two: the counter of equal steps on equal screens ran over the whole task.)
#[test]
fn eight_rounds_through_the_same_menu_with_another_album_each_time() {
    let albums = [
        "Family", "Travel", "Summer", "Garden", "Work", "Friends", "Music", "Cats",
    ];
    let state = json!({"albums": albums, "added": []});
    let screens = json!({
        "main": {"title": "Photo", "elements": stacked(json!([
            text("A beach at sunset"),
            button("Options", json!([{"do": "goto", "screen": "menu"}])),
            button("Edit", json!([])),
        ]))},
        "menu": {"title": "Options", "elements": stacked(json!([
            button("Add to album", json!([{"do": "goto", "screen": "albums"}])),
            button("Copy", json!([])),
            button("Hide", json!([])),
        ]))},
        "albums": {"title": "Albums", "elements": [{
            "role": "table", "frame": [0, 150, 393, 600], "layout": "column", "children": [{
                "kind": "row", "for_each": "albums", "item": "a", "label": "{a}", "on_tap": [
                    {"do": "append", "to": "added", "value": "{a}"},
                    {"do": "goto", "screen": "main", "reset": true}
                ]
            }]
        }]}
    });
    let mut script: Vec<String> = albums
        .iter()
        .flat_map(|a| {
            [
                tap("Button:Options"),
                tap("Button:Add to album"),
                tap(&format!("Cell:{a}")),
            ]
        })
        .collect();
    script.push(done("Added to all eight albums"));
    let r = run_app(state, screens, json!({}), &script);
    went_on(&r);
    assert_eq!(state_of(&r)["added"], json!(albums));
    assert!(!warned(&r), "{}", r.transcript());
}

fn state_of(r: &RunReport) -> &Value {
    state(r, "app")
}

/// The same words to six people: the same field, the same buttons, another chat each time.
#[test]
fn the_same_message_to_six_people() {
    let people = ["Ada", "Ben", "Cem", "Dora", "Emil", "Fay"];
    let screens = json!({
        "main": {"title": "Chats", "elements": [{
            "role": "table", "frame": [0, 150, 393, 600], "layout": "column", "children": [{
                "kind": "row", "for_each": "people", "item": "p", "label": "{p}", "on_tap": [
                    {"do": "set", "var": "current", "value": "{p}"},
                    {"do": "goto", "screen": "chat"}
                ]
            }]
        }]},
        "chat": {"title": "{current}", "elements": stacked(json!([
            {"role": "text_view", "label": "Message", "bind": "draft"},
            button("Send", json!([
                {"do": "append", "to": "sent", "value": "{current}: {draft}"},
                {"do": "set", "var": "draft", "value": ""}
            ])),
        ]))}
    });
    let mut script: Vec<String> = people
        .iter()
        .flat_map(|p| {
            [
                tap(&format!("Cell:{p}")),
                type_into("TextView:Message", "Happy New Year"),
                tap("Button:Send"),
                tap("Button:Chats"),
            ]
        })
        .collect();
    script.push(done("Sent to all six"));
    let state = json!({"people": people, "current": "", "draft": "", "sent": []});
    let r = run_app(state, screens, json!({}), &script);
    went_on(&r);
    let wanted: Vec<String> = people
        .iter()
        .map(|p| format!("{p}: Happy New Year"))
        .collect();
    assert_eq!(state_of(&r)["sent"], json!(wanted), "{}", r.transcript());
    assert!(!warned(&r), "{}", r.transcript());
}

/// Fourteen alarms, more than the screen shows, told apart by numbers only, each with the same
/// button and the same question.
#[test]
fn fourteen_alarms_deleted_one_by_one() {
    let alarms: Vec<String> = (0..14)
        .map(|i| format!("{}:{:02}", 6 + i / 4, 15 * (i % 4)))
        .collect();
    let row = json!({
        "role": "other", "for_each": "alarms", "item": "a", "h": 90, "children": [
            {"role": "static_text", "label": "{a}", "frame": [16, 10, 100, 30]},
            {"role": "button", "label": "Remove", "frame": [200, 10, 100, 44], "on_tap": [
                {"do": "set", "var": "chosen", "value": "{index}"},
                {"do": "alert", "id": "sure"}
            ]}
        ]
    });
    let screens = json!({"main": {"title": "Alarms", "elements": [{
        "role": "table", "frame": [0, 150, 393, 600], "layout": "column", "scroll": true,
        "children": [row]
    }]}});
    let alerts = json!({"sure": {"title": "Remove this alarm?", "buttons": [
        {"label": "Delete", "then": [{"do": "remove", "from": "alarms", "index": "{chosen}"}]},
        {"label": "Cancel"}
    ]}});
    let r = run_app(
        json!({"alarms": alarms, "chosen": 0}),
        screens,
        alerts,
        &rounds(14, &[tap("Button:Remove"), tap("Button:Delete")]),
    );
    went_on(&r);
    assert_eq!(state_of(&r)["alarms"], json!([]));
}

/// Scrolling through sixty invoices whose names are numbers.
#[test]
fn a_long_list_of_numbers_is_scrolled_to_its_end() {
    let numbers: Vec<u32> = (1001..1061).collect();
    let screens = json!({"main": {"title": "Invoices", "elements": [{
        "role": "table", "frame": [0, 150, 393, 600], "layout": "column", "scroll": true,
        "children": [{"kind": "row", "for_each": "numbers", "item": "n", "h": 80,
            "label": "Invoice {n}", "detail": "{open == n ? 'open' : ''}",
            "on_tap": [{"do": "set", "var": "open", "value": "{n}"}]}]
    }]}});
    let mut script = vec![scroll_down(); 11];
    script.push(tap("Cell:Invoice 1060"));
    script.push(done("Opened"));
    let state = json!({"numbers": numbers, "open": 0});
    let r = run_app(state, screens, json!({}), &script);
    went_on(&r);
    assert_eq!(state_of(&r)["open"].to_string().trim_matches('"'), "1060");
    assert!(!warned(&r), "{}", r.transcript());
}

/// A download that takes twelve waits: only the percentage moves.
#[test]
fn a_slow_download_is_waited_for() {
    let later = (1..=12).rev().fold(json!([]), |then, n| {
        let mut now = vec![json!({"do": "set", "var": "percent", "value": n * 8})];
        now.extend(then.as_array().unwrap().iter().cloned());
        json!([{"do": "after", "ms": 5000, "then": now}])
    });
    let mut start = vec![json!({"do": "set", "var": "percent", "value": 1})];
    start.extend(later.as_array().unwrap().iter().cloned());
    let screens = json!({"main": {"title": "Downloads", "elements": stacked(json!([
        text("Offline map of Berlin"),
        text("{percent} % loaded"),
        button("Download", Value::Array(start)),
        button("Pause", json!([])),
        button("Settings", json!([])),
    ]))}});
    let mut script = vec![tap("Button:Download")];
    script.extend(vec![WAIT.to_owned(); 14]);
    script.push(done("It is loading"));
    let r = run_app(json!({"percent": 0}), screens, json!({}), &script);
    went_on(&r);
    assert!(!warned(&r), "{}", r.transcript());
}

/// A form of eight pages that say how far one has come, and nothing else that is new.
#[test]
fn pages_that_only_count_up_are_gone_through() {
    let screens = json!({
        "main": {"title": "Survey", "elements": stacked(json!([
            text("Step {n} of 8"),
            text("How happy are you with this?"),
            button("Very", json!([{"do": "set", "var": "answer", "value": "very"}])),
            button("A little", json!([])),
            button("Not at all", json!([])),
            button("Continue", json!([{"do": "if", "cond": "n == 8",
                "then": [{"do": "goto", "screen": "end"}],
                "else": [{"do": "add", "var": "n", "by": 1}]}])),
        ]))},
        "end": {"title": "Survey", "elements": stacked(json!([text("Thank you")]))}
    });
    let r = run_app(
        json!({"n": 1, "answer": ""}),
        screens,
        json!({}),
        &rounds(8, &[tap("Button:Continue")]),
    );
    went_on(&r);
    assert_eq!(r.final_state.screen, "end");
    assert!(!warned(&r), "{}", r.transcript());
}

/// 0800 555 5555 on a keypad: the same key seven times.
#[test]
fn a_keypad_key_is_pressed_as_often_as_the_number_needs() {
    let mut elements = vec![text("{number}")];
    for d in 0..10 {
        elements.push(
            json!({"role": "button", "label": d.to_string(), "h": 30, "on_tap": [
                {"do": "set", "var": "number", "value": format!("{{number}}{d}")}
            ]}),
        );
    }
    let screens = json!({"main": {"title": "Keypad", "elements": stacked(Value::Array(elements))}});
    let r = run_app(
        json!({"number": "0"}),
        screens,
        json!({}),
        &rounds(7, &[tap("Button:5")]),
    );
    went_on(&r);
    assert_eq!(state_of(&r)["number"], json!("05555555"));
    assert!(!warned(&r), "{}", r.transcript());
}

/// "Add" beside each of eight products: eight different buttons that look the same.
#[test]
fn the_same_button_beside_every_row_is_another_one() {
    let goods = ["Milk", "Bread", "Jam", "Rice", "Oil", "Salt", "Tea", "Soap"];
    let screens = json!({"main": {"title": "Shop", "elements": [{
        "role": "table", "frame": [0, 150, 393, 690], "layout": "column", "children": [{
            "role": "other", "for_each": "goods", "item": "g", "h": 70, "children": [
                {"role": "static_text", "label": "{g}", "frame": [16, 10, 100, 30]},
                {"role": "button", "label": "Add", "frame": [200, 10, 100, 44], "on_tap": [
                    {"do": "append", "to": "list", "value": "{g}"}
                ]}
            ]
        }, {"role": "static_text", "label": "{list.len} on the list", "h": 30}]
    }]}});
    let mut script: Vec<String> = (1..=8).map(|n| tap(&format!("Button:Add#{n}"))).collect();
    script.push(done("All eight are on the list"));
    let r = run_app(
        json!({"goods": goods, "list": []}),
        screens,
        json!({}),
        &script,
    );
    went_on(&r);
    assert_eq!(state_of(&r)["list"], json!(goods));
    assert!(!warned(&r), "{}", r.transcript());
}

/// What the owner asked for that often is no circle at the sixth time: eight pieces, one tap
/// each, and only the number in the cart moves. A ninth is one too many.
#[test]
fn as_often_as_the_request_says() {
    let add = [tap("Button:Add to Cart")];
    let buy = |times: usize| {
        let mut script = vec![tap("Button:Headphones")];
        script.extend(rounds(times, &add));
        let task = "Put 8 headphones into the cart";
        run_for(task, json!({"cart": 0}), shop(), json!({}), &script)
    };
    let r = buy(8);
    went_on(&r);
    assert_eq!(state_of(&r)["cart"], json!(8));
    let r = buy(20);
    stuck_within(&r, 10);
    assert_eq!(state_of(&r)["cart"], json!(8));

    // The same between exactly equal screens: on, off, on, off.
    let screens = json!({"main": {"title": "Lamp", "elements": stacked(json!([
        {"role": "switch", "label": "Lamp", "value": "{on ? '1' : '0'}",
            "on_tap": [{"do": "toggle", "var": "on"}, {"do": "add", "var": "toggled", "by": 1}]},
        text("Kitchen"),
    ]))}});
    let r = run_for(
        "Blink the lamp six times",
        json!({"on": false, "toggled": 0}),
        screens,
        json!({}),
        &rounds(6, &[tap("Switch:Lamp"), tap("Switch:Lamp")]),
    );
    assert_eq!(state_of(&r)["toggled"], json!(12), "{}", r.transcript());
}

// ---- Circles ---------------------------------------------------------------------------------

/// A shop with a product page: into the cart, back to the list, open the product.
fn shop() -> Value {
    json!({
        "main": {"title": "Shop", "elements": stacked(json!([
            text("Cart: {cart}"),
            button("Headphones", json!([{"do": "goto", "screen": "product"}])),
            button("Filter", json!([])),
            button("Sort", json!([])),
        ]))},
        "product": {"title": "Headphones", "elements": stacked(json!([
            text("Cart: {cart}"),
            text("Wireless, black"),
            button("Add to Cart", json!([{"do": "add", "var": "cart", "by": 1}])),
            button("Reviews", json!([])),
        ]))}
    })
}

/// Every round changes something, the number in the cart: that is no progress. The model is
/// told what it repeats and what came of it, warned, and stopped.
#[test]
fn into_the_cart_and_back_again_ends() {
    let round = [
        tap("Button:Headphones"),
        tap("Button:Add to Cart"),
        tap("Button:Shop"),
    ];
    let r = run_app(json!({"cart": 0}), shop(), json!({}), &rounds(20, &round));
    stuck_within(&r, 16);
    assert_eq!(state_of(&r)["cart"], json!(5));
    assert!(
        r.outcome
            .summary
            .contains("the same 3 steps were chosen again after 5 rounds and two warnings"),
        "{}",
        r.outcome.summary
    );
    let first = &r.requests[9].user;
    assert!(
        first.contains("You did the same 3 steps 3 times over: tap "),
        "{first}"
    );
    assert!(
        first.contains("\"Cart: 0\" -> \"Cart: 3\""),
        "what came of it: {first}"
    );
    assert!(first.contains("(round 3 of the same 3 steps)"), "{first}");
    let last = &r.requests[15].user;
    assert!(
        last.contains("If you choose one of them once more, the task stops as stuck."),
        "{last}"
    );
}

/// Between two screens that are exactly the same each time the end comes sooner, and the model
/// is not told that "nothing changed".
#[test]
fn back_and_forth_between_the_same_two_screens_ends() {
    // Whatever the model is told, it takes the same way again.
    let either = json!({
        "if_prompt": "Wireless, black", "then": tap("Button:Shop"), "else": tap("Button:Headphones")
    });
    let r = run_app(
        json!({"cart": 0}),
        shop(),
        json!({}),
        &vec![either.to_string(); 20],
    );
    stuck_within(&r, 7);
    let hint = &r.requests[5].user;
    assert!(hint.contains("you come back here each time"), "{hint}");
    assert!(!hint.contains("nothing changed"), "{hint}");
}

/// The same with a clock on both screens: no two screens are equal.
#[test]
fn a_ticking_clock_hides_no_circle() {
    let tick = json!({"do": "add", "var": "seconds", "by": 7});
    let page = |title: &str, to: &str| {
        json!({"title": title, "elements": stacked(json!([
            text("Updated {seconds} seconds ago"),
            text("Everything is up to date"),
            button(to, json!([tick, {"do": "goto", "screen": if to == "Details" {"details"} else {"main"}, "reset": true}])),
            button("Help", json!([])),
            button("Share", json!([])),
        ]))})
    };
    let screens =
        json!({"main": page("Status", "Details"), "details": page("Details page", "Overview")});
    let round = [tap("Button:Details"), tap("Button:Overview")];
    let r = run_app(
        json!({"seconds": 1}),
        screens,
        json!({}),
        &rounds(20, &round),
    );
    stuck_within(&r, 11);
}

/// Down and up the same list, over and over.
#[test]
fn scrolling_down_and_up_again_ends() {
    let names: Vec<String> = ('A'..='Z').map(|c| format!("Song {c}")).collect();
    let screens = json!({"main": {"title": "Songs", "elements": [{
        "role": "table", "frame": [0, 150, 393, 600], "layout": "column", "scroll": true,
        "children": [{"kind": "row", "for_each": "names", "item": "n", "h": 60, "label": "{n}"}]
    }]}});
    let up = r#"{"thought":"t","action":"scroll","direction":"up"}"#.to_owned();
    let r = run_app(
        json!({"names": names}),
        screens,
        json!({}),
        &rounds(20, &[scroll_down(), up]),
    );
    stuck_within(&r, 11);
}

/// Typing a word, clearing the field, typing it again.
#[test]
fn typing_and_clearing_the_same_text_ends() {
    let screens = json!({"main": {"title": "Search", "elements": stacked(json!([
        {"role": "search_field", "label": "Search", "bind": "query"},
        text("No results"),
    ]))}});
    let clear = r#"{"thought":"t","action":"clear","element":"@SearchField:Search"}"#.to_owned();
    let round = [type_into("SearchField:Search", "lamps"), clear];
    let r = run_app(
        json!({"query": ""}),
        screens,
        json!({}),
        &rounds(20, &round),
    );
    stuck_within(&r, 11);
}

/// Not the same order each time, but nothing else than what was done before.
#[test]
fn wandering_between_known_screens_ends() {
    let tab = |label: &str| {
        button(
            label,
            json!([{"do": "add", "var": "seconds", "by": 3}, {"do": "goto", "screen": label, "reset": true}]),
        )
    };
    let page = |title: &str| {
        json!({"title": title, "elements": stacked(json!([
            text("Seen {seconds} seconds ago"),
            tab("one"), tab("two"), tab("three"),
        ]))})
    };
    let screens = json!({
        "main": page("Start"), "one": page("First"), "two": page("Second"), "three": page("Third")
    });
    let order = [
        "one", "two", "three", "two", "one", "three", "one", "two", "one", "three", "two", "three",
    ];
    let script: Vec<String> = order
        .iter()
        .cycle()
        .take(60)
        .map(|l| tap(&format!("Button:{l}")))
        .collect();
    let r = run_app(json!({"seconds": 1}), screens, json!({}), &script);
    stuck_within(&r, 40);
}

/// A circle that is broken in time is forgotten: the task goes on to its end.
#[test]
fn a_warned_model_that_finds_something_new_is_let_go_on() {
    let round = [
        tap("Button:Headphones"),
        tap("Button:Add to Cart"),
        tap("Button:Shop"),
    ];
    let mut screens = shop();
    let news = button("Offers", json!([{"do": "goto", "screen": "offers"}]));
    let mut main = vec![news];
    main.extend(screens["main"]["elements"].as_array().unwrap().clone());
    screens["main"]["elements"] = stacked(Value::Array(main));
    screens["offers"] = json!({"title": "Offers", "elements": stacked(json!([
        text("Today: free shipping"),
        button("Back to the shop", json!([{"do": "goto", "screen": "main", "reset": true}])),
    ]))});
    let mut script: Vec<String> = std::iter::repeat_n(&round, 5).flatten().cloned().collect();
    script.push(tap("Button:Offers"));
    script.push(tap("Button:Back to the shop"));
    script.extend(rounds(2, &round));
    let r = run_app(json!({"cart": 0}), screens, json!({}), &script);
    went_on(&r);
    assert_eq!(state_of(&r)["cart"], json!(7));
}

/// A question is no answer to itself: the owner is asked the same thing five times at most,
/// also while something ticks on the screen.
#[test]
fn the_same_question_is_not_asked_for_ever_on_a_ticking_screen() {
    let ticks = (1..=60).rev().fold(json!([]), |then, n| {
        let mut now = vec![json!({"do": "set", "var": "seconds", "value": n * 3})];
        now.extend(then.as_array().unwrap().iter().cloned());
        json!([{"do": "after", "ms": 3000, "then": now}])
    });
    let mut start = vec![json!({"do": "set", "var": "running", "value": true})];
    start.extend(ticks.as_array().unwrap().iter().cloned());
    let screens = json!({"main": {"title": "Timer", "elements": stacked(json!([
        text("{seconds} seconds"),
        text("{running ? 'Running' : 'Ready'}"),
        button("Start", Value::Array(start)),
        button("Reset", json!([])),
        button("Sound", json!([])),
    ]))}});
    let ask = r#"{"thought":"t","action":"ask_user","question":"How long should it run?"}"#;
    let mut script = vec![tap("Button:Start")];
    script.extend(vec![ask.to_owned(); 20]);
    let r = run_app(
        json!({"seconds": 0, "running": false}),
        screens,
        json!({}),
        &script,
    );
    stuck_within(&r, 7);
    assert_eq!(r.questions.len(), 5, "{}", r.transcript());
    assert!(r.requests[4].user.contains("3 times in a row"));
}

/// What did nothing on this screen will do nothing again, however far the task has come
/// meanwhile: the third try is not sent, and the model is told why.
#[test]
fn a_dead_button_stays_dead_in_a_task_that_goes_on() {
    let page = |t: &str| json!({"title": t, "elements": stacked(json!([text(&format!("All about {t}"))]))});
    let to = |s: &str| button(s, json!([{"do": "goto", "screen": s}]));
    let screens = json!({
        "main": {"title": "Form", "elements": stacked(json!([
            button("Refresh", json!([])), to("terms"), to("prices"), to("contact"),
        ]))},
        "terms": page("terms"), "prices": page("prices"), "contact": page("contact")
    });
    let mut script = Vec::new();
    for page in ["terms", "prices", "contact"] {
        script.push(tap("Button:Refresh"));
        script.push(tap(&format!("Button:{page}")));
        script.push(tap("Button:Form"));
    }
    script.push(done("Read everything"));
    let r = run_app(json!({}), screens, json!({}), &script);
    went_on(&r);
    let after_third = &r.requests[7].user;
    assert!(
        after_third.contains("the same action on the same screen 3 times and nothing changed"),
        "{after_third}"
    );
    // The first element of the page: the only thing ever tapped at this height.
    let pressed = r
        .commands
        .iter()
        .filter(|c| matches!(c, RunnerCommand::Tap { y, .. } if *y == 180.0))
        .count();
    assert_eq!(pressed, 2, "{}", r.transcript());
}
