//! Safari's address field on a phone where every tap in it opens, changes or closes iOS's edit
//! menu, as iOS 27.2 does (REAL-3). The menu stands before the field in the tree, so after the
//! focusing tap of a `clear` or a `type` the field is at another place of the tree and under
//! another number. A real model's `clear` was refused there four times in a row.
//!
//! The recorded trees of that run are in `jarvis-agent/tests/safari_address.rs`; here the phone
//! itself is the judge: what the field holds at the end, and which page is open (REAL-4).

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
use jarvis_sim::app::AppDef;
use jarvis_sim::builtin::builtin_apps;
use jarvis_sim::{Human, ObserveMode, RunReport, ScriptedModel, SimPhone};
use serde_json::{json, Value};

const SAFARI: &str = "com.apple.mobilesafari";
/// What the address field holds at first.
const HELD: &str = "127.0.0.1:60182/kettles";

/// A row of the edit menu with these items, shown while the state variable `menu` is `state`.
fn menu(state: &str, items: &[&str]) -> Value {
    let items: Vec<Value> = items
        .iter()
        .zip(0i32..)
        .map(|(label, i)| {
            json!({"role": "MenuItem", "label": label, "frame": [f64::from(i) * 80.0, 0, 80, 44]})
        })
        .collect();
    json!({
        "role": "other", "when": format!("menu == '{state}'"), "from_bottom": true,
        "frame": [20, 90, 320, 44], "children": items
    })
}

/// Safari with its address field over the keyboard. A tap in the field marks the text ("Cut,
/// Copy"), the next one sets the caret ("Select, Select All"), the third closes the menu.
fn safari() -> AppDef {
    let next = "{menu == '' ? 'marked' : (menu == 'marked' ? 'caret' : '')}";
    serde_json::from_value(json!({
        "id": "browser", "bundle_id": SAFARI, "name": "Safari", "look": "ios26",
        "url_prefixes": ["http://", "https://"],
        "start": "entry", "state": {"address": HELD, "menu": "", "went_to": ""},
        "screens": {
            "entry": {
                "title": "Start Page", "inline_title": true,
                "elements": [{"role": "static_text", "label": "Favorites", "h": 30}],
                "overlays": [
                    menu("marked", &["Cut", "Copy", "AutoFill", "Translate"]),
                    menu("caret", &["Select", "Select All", "AutoFill"]),
                    {
                        "id": "URL", "role": "text_field", "label": "Address",
                        "placeholder": "Search or enter website name", "bind": "address",
                        "return_key": "go", "from_bottom": true, "frame": [20, 30, 312, 48],
                        "on_tap": [{"do": "set", "var": "menu", "value": next}],
                        "on_submit": [
                            {"do": "set", "var": "went_to", "value": "{address}"},
                            {"do": "goto", "screen": "results"}
                        ]
                    }
                ]
            },
            "open_url": {"title": "Page", "elements": [
                {"role": "static_text", "label": "This is {address}", "h": 30}
            ]},
            "results": {"title": "Results", "elements": [
                {"role": "static_text", "label": "Results for {went_to}", "h": 30}
            ]}
        }
    }))
    .unwrap()
}

/// Every state the address field can be in when a step in it is chosen: the edit menu's, and
/// whether the field has the focus.
const STATES: [(&str, bool); 4] = [("", false), ("", true), ("marked", true), ("caret", true)];

/// Runs `script` for `task` in that Safari, the menu in the state `menu` and the field focused or
/// not. The owner says yes to every question.
fn go(menu: &str, focused: bool, task: &str, script: &[String]) -> RunReport {
    let mut setup = setup(ObserveMode::Structured);
    setup.approved_apps.push(SAFARI.to_owned());
    let mut apps = builtin_apps().unwrap();
    apps.push(safari());
    let mut phone = SimPhone::from_apps(apps).unwrap();
    phone.launch("browser").unwrap();
    if focused {
        let field = phone.observe().unwrap().screen.root;
        let field = field.find(|n| n.identifier.as_deref() == Some("URL"));
        let at = field.unwrap().frame.center();
        let tap = RunnerCommand::Tap {
            x: at.x,
            y: at.y,
            expect: None,
        };
        phone.act(&tap);
    }
    phone.set_state("browser", "menu", json!(menu)).unwrap();
    run_phone(
        &setup,
        &mut phone,
        task,
        &mut ScriptedModel::new(script.iter().cloned()),
        &mut Human::approve_all(),
        MemoryStore::new(),
    )
}

fn clear() -> String {
    r#"{"thought":"t","action":"clear","element":"@Address"}"#.to_owned()
}

fn field(r: &RunReport) -> &str {
    state(r, "browser")["address"].as_str().unwrap()
}

/// Whatever the field's state is when `clear` is chosen: one step empties it, and the model is
/// asked twice, to clear and to end.
#[test]
fn clear_works_in_every_state_of_the_edit_menu() {
    for (menu, focused) in STATES {
        let r = go(
            menu,
            focused,
            "Empty the address field",
            &[clear(), done("cleared")],
        );
        let told = &r.requests.last().unwrap().user;
        assert_eq!(field(&r), "", "{menu:?}, focused {focused}: {told}");
        assert_eq!(r.requests.len(), 2, "{menu:?}, focused {focused}: {told}");
        assert_eq!(r.outcome.status, OutcomeStatus::Success, "{told}");
    }
}

/// The step a real model needed: clear, then type the words and press Return.
#[test]
fn an_old_address_is_cleared_and_words_are_searched_for() {
    let words = r#"{"thought":"t","action":"type","element":"@Address","text":"blue kettles","submit":true}"#;
    let r = go(
        "",
        false,
        "Search for blue kettles",
        &[clear(), words.to_owned(), done("searched")],
    );
    assert_eq!(state(&r, "browser")["went_to"], "blue kettles");
    assert_eq!(r.requests.len(), 3, "{}", r.requests.last().unwrap().user);
}

/// An address typed into that field is opened as a link, in one step (REAL-4): what the field
/// held, the menu and the keyboard do not matter. Before, the new address was typed behind the
/// old one.
#[test]
fn an_address_typed_into_the_field_opens_its_page() {
    let typed = r#"{"thought":"t","action":"type","element":"@Address","text":"news.example/today","submit":true}"#;
    for (menu, focused) in STATES {
        let task = "What is new on news.example/today?";
        let r = go(menu, focused, task, &[typed.to_owned(), done("read")]);
        let opened = RunnerCommand::OpenUrl {
            url: "https://news.example/today".to_owned(),
        };
        assert_eq!(r.commands, [opened], "{menu:?}, focused {focused}");
        let shown = &r.requests.last().unwrap().user;
        assert!(shown.contains("This is news.example/today"), "{shown}");
        assert_eq!(r.outcome.status, OutcomeStatus::Success);
    }
}
