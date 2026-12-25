//! The owner's list of learned routines: what it says of each one, forgetting some of them, and
//! an old memory file that holds what is not kept any more.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use std::collections::HashMap;

use common::*;
use jarvis_core_ffi::*;
use serde_json::{json, Value};

fn value(json: &str) -> Value {
    serde_json::from_str(json).unwrap()
}

/// The memory with one more routine for each of `words`: the learned one under another key.
fn with_more(memory: &str, words: &[&str]) -> String {
    let mut all = value(memory);
    let flows = all["flows"]["flows"].as_array_mut().unwrap();
    let first = flows[0].clone();
    for (i, words) in words.iter().enumerate() {
        let mut flow = first.clone();
        let key = jarvis_memory::intent_key(words);
        flow["id"] = json!(jarvis_memory::flow_id(&key, SETTINGS));
        flow["intent_key"] = json!(key);
        flow["request"] = json!(words);
        flow["last_used_ms"] = json!(100 + i);
        flows.push(flow);
    }
    all.to_string()
}

fn list(memory: &str) -> Vec<RoutineInfo> {
    learned_routines(memory.to_owned(), HashMap::new()).unwrap()
}

fn words(memory: &str) -> Vec<String> {
    list(memory).into_iter().map(|r| r.words).collect()
}

/// The words are the owner's, the steps name only their words and common ones ("HomeNet" is a
/// network's name on the screen), and the count is that of the tasks done.
#[test]
fn the_owner_sees_what_a_routine_starts_at_and_does() {
    let first = drive("");
    let names = HashMap::from([(SETTINGS.to_owned(), "Settings".to_owned())]);
    let all = learned_routines(first.memory_json.clone(), names).unwrap();
    let [routine] = <[_; 1]>::try_from(all).unwrap_or_else(|r| panic!("{r:?}"));
    assert_eq!(routine.words, "Turn off Wi-Fi");
    assert_eq!(routine.app, SETTINGS);
    assert_eq!((routine.uses, routine.retired), (1, false));
    assert_eq!(
        routine.steps,
        [
            "Tap \u{201C}Wi-Fi \u{2026}\u{201D} (in Settings)",
            "Tap \u{201C}Wi-Fi\u{201D}",
        ]
    );
    // An app nobody has a name for is shown as its id.
    let step = &list(&first.memory_json)[0].steps[0];
    assert!(step.ends_with(&format!("(in {SETTINGS})")), "{step}");

    let second = drive(&first.memory_json);
    assert_eq!(second.infers, 0);
    let again = list(&second.memory_json);
    assert_eq!((again.len(), again[0].uses), (1, 2));

    assert_eq!(list(""), []);
    assert!(matches!(
        learned_routines("{".into(), HashMap::new()),
        Err(JarvisError::InvalidMemory { .. })
    ));
}

/// The one used last stands first. What is forgotten is gone, everything else in the memory
/// stays, and the task is the model's again.
#[test]
fn a_forgotten_routine_is_gone_and_the_rest_stays() {
    let learned = drive("").memory_json;
    let memory = with_more(&learned, &["Turn on dark mode", "Turn on Bluetooth"]);
    assert_eq!(
        words(&memory),
        ["Turn on Bluetooth", "Turn on dark mode", "Turn off Wi-Fi"]
    );
    let all = list(&memory);
    let id = |words: &str| all.iter().find(|r| r.words == words).unwrap().id.clone();

    let gone = vec![id("Turn off Wi-Fi"), "never there".to_owned()];
    let after = memory_without_routines(memory.clone(), gone).unwrap();
    assert_eq!(words(&after), ["Turn on Bluetooth", "Turn on dark mode"]);
    let (mut was, mut is) = (value(&memory), value(&after));
    assert!(!is["approved_apps"].as_array().unwrap().is_empty());
    was["flows"].take();
    is["flows"].take();
    assert_eq!(was, is, "something else changed");

    // "Turn off Wi-Fi" is asked again.
    assert_eq!(drive(&memory).infers, 0);
    assert!(drive(&after).infers > 0);

    let every = all.into_iter().map(|r| r.id).collect();
    let none = memory_without_routines(memory, every).unwrap();
    assert_eq!(words(&none), Vec::<String>::new());
    // Nothing to forget in a memory that is not there.
    assert!(memory_without_routines(String::new(), vec!["x".into()]).is_ok());
}

/// A skill's routines: those for the words it was made from, in every app, and those learned
/// under it. Not those of another skill, nor a routine for other words.
#[test]
fn the_routines_of_a_skill_are_known() {
    let learned = drive("").memory_json;
    let mut memory = value(&with_more(
        &learned,
        &["Order my usual", "Order lunch", "Turn on dark mode"],
    ));
    let flows = memory["flows"]["flows"].as_array_mut().unwrap();
    // The same words in another app, and under another skill whose instructions decide.
    let mut elsewhere = flows[0].clone();
    elsewhere["app_bundle_id"] = json!("com.example.net");
    let mut other_skill = flows[0].clone();
    other_skill["skill"] = json!("other");
    other_skill["context"] = json!(7);
    flows[1]["skill"] = json!("usual-order");
    flows[2]["skill"] = json!("lunch");
    flows[2]["context"] = json!(8);
    flows.extend([elsewhere, other_skill]);
    let memory = memory.to_string();
    assert_eq!(list(&memory).len(), 6);

    let of = |skill: &str, keys: &[&str]| {
        let keys = keys.iter().map(|k| (*k).to_owned()).collect();
        let ids = routines_of_skill(memory.clone(), skill.to_owned(), keys).unwrap();
        let mut said: Vec<(String, String)> = list(&memory)
            .into_iter()
            .filter(|r| ids.contains(&r.id))
            .map(|r| (r.words, r.app))
            .collect();
        said.sort();
        said
    };
    let own = |words: &str, app: &str| (words.to_owned(), app.to_owned());
    // The key as it is in the file, and as an older version wrote it.
    for key in ["disable wifi", "turn off wifi"] {
        let wifi = [
            own("Turn off Wi-Fi", SETTINGS),
            own("Turn off Wi-Fi", "com.example.net"),
        ];
        assert_eq!(of("turn-off-wi-fi", &[key]), wifi, "{key}");
    }
    assert_eq!(of("usual-order", &[]), [own("Order my usual", SETTINGS)]);
    assert_eq!(of("lunch", &[]), [own("Order lunch", SETTINGS)]);
    assert_eq!(of("no-such-skill", &[]), []);
    assert!(routines_of_skill(String::new(), "x".into(), vec![]).is_ok());
}

/// FLOW-28: a routine of an old memory whose words hold a password cannot be made a skill, which
/// would have kept them in its phrase and its name.
#[test]
fn a_private_routine_of_an_old_memory_is_not_made_a_skill() {
    let memory = with_more(&drive("").memory_json, &["Turn on dark mode"]);
    let mut old = value(&memory);
    let flow = &mut old["flows"]["flows"][1];
    flow["intent_key"] = json!("connect cafenet password swordfish");
    flow["request"] = json!("Connect to CafeNet, password swordfish");
    let id = flow["id"].as_str().unwrap().to_owned();
    let skills = JarvisSkills::new(String::new()).unwrap();
    assert!(skills
        .promote_flow(old.to_string(), id.clone(), String::new(), 1)
        .is_err());
    assert!(skills.promote_flow(memory, id, String::new(), 1).is_ok());
}

/// What an older version stored is taken out of the file once; a memory this version wrote is
/// left as it is.
#[test]
fn an_old_memory_file_is_cleaned_once() {
    let memory = drive("").memory_json;
    assert_eq!(cleaned_memory(memory.clone()).unwrap(), None);
    assert_eq!(cleaned_memory(String::new()).unwrap(), None);

    let mut old = value(&memory);
    let flow = old["flows"]["flows"][0].clone();
    let flows = old["flows"]["flows"].as_array_mut().unwrap();
    // A step kept the whole label of a control, and a routine a password.
    let mut labelled = flow.clone();
    labelled["steps"][0]["label"] = json!("Wi-Fi, HomeNet");
    labelled["steps"][0]
        .as_object_mut()
        .unwrap()
        .remove("called");
    flows[0] = labelled;
    let mut private = flow;
    private["id"] = json!("private");
    private["intent_key"] = json!("connect cafenet password swordfish");
    private["request"] = json!("");
    flows.push(private);
    let entry = &mut old["log"]["entries"][0];
    entry["task"] = json!("Connect to CafeNet, the password is swordfish");

    let old = old.to_string();
    let cleaned = cleaned_memory(old.clone()).unwrap().expect("it was dirty");
    for word in ["HomeNet", "swordfish"] {
        assert!(old.contains(word) && !cleaned.contains(word), "{word}");
    }
    assert_eq!(words(&cleaned), ["Turn off Wi-Fi"]);
    assert_eq!(cleaned_memory(cleaned).unwrap(), None, "cleaned twice");
}
