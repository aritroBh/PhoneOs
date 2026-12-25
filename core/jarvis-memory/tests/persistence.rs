#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod common;
use common::*;
use jarvis_memory::*;
use jarvis_proto::{OutcomeStatus, TaskOrigin};

fn populated() -> MemoryStore {
    let mut m = MemoryStore::new();
    m.flows
        .upsert(record_text_flow("text mom running late", "running late").unwrap());
    m.flows.upsert(record_tap_flow("text dad hello").unwrap());
    m.profile.set("email", "a@b.c", false);
    m.profile.set("dob", "1990-01-01", true);
    m.log.push(LogEntry {
        task: "t".into(),
        steps: vec![LogStep {
            action: "tap".into(),
            app: "a".into(),
            ok: false,
        }],
        outcome: OutcomeStatus::Failed,
        summary: "s".into(),
        started_ms: 1,
        finished_ms: 9,
        lock_waits: 1,
        locked_ms: 60_000,
        origin: Some(TaskOrigin::Phone),
        plain: true,
    });
    m
}

#[test]
fn json_round_trip_is_lossless_and_deterministic() {
    let m = populated();
    let json = m.to_json().unwrap();
    assert_eq!(json, m.to_json().unwrap());
    let back = MemoryStore::from_json(&json).unwrap();
    assert_eq!(back, m);
    assert_eq!(back.to_json().unwrap(), json);
    assert!(json.contains(r#""schema_version":1"#));
}

#[test]
fn unknown_fields_are_ignored_everywhere() {
    let m = populated();
    let mut v: serde_json::Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    v["future_section"] = serde_json::json!({"a": 1});
    v["flows"]["flows"][0]["new_field"] = serde_json::json!(true);
    v["flows"]["flows"][0]["steps"][0]["extra"] = serde_json::json!([1, 2]);
    v["profile"]["fields"]["email"]["note"] = serde_json::json!("x");
    v["log"]["entries"][0]["extra"] = serde_json::json!(null);
    let back = MemoryStore::from_json(&v.to_string()).unwrap();
    assert_eq!(back, m);
}

#[test]
fn missing_sections_default() {
    let empty = MemoryStore::from_json("{}").unwrap();
    assert_eq!(empty, MemoryStore::new());
    let only_profile =
        MemoryStore::from_json(r#"{"profile":{"fields":{"city":{"value":"Oslo"}}}}"#).unwrap();
    assert_eq!(only_profile.profile.lookup("city").unwrap().value, "Oslo");
    assert!(only_profile.flows.is_empty() && only_profile.log.is_empty());
    assert!(MemoryStore::from_json(r#"{"flows":null,"log":null,"profile":null}"#).is_ok());
}

#[test]
fn newer_schema_is_rejected_clearly() {
    let err = MemoryStore::from_json(r#"{"schema_version":2,"flows":{}}"#).unwrap_err();
    assert!(matches!(
        err,
        MemoryError::NewerSchema {
            found: 2,
            supported: 1
        }
    ));
    assert!(err.to_string().contains("newer"));
    assert!(MemoryStore::from_json(r#"{"schema_version":0}"#).is_ok());
    assert!(matches!(
        MemoryStore::from_json(r#"{"schema_version":"1"}"#),
        Err(MemoryError::Invalid(_))
    ));
}

#[test]
fn garbage_never_panics() {
    let inputs = [
        "",
        " ",
        "null",
        "42",
        "[]",
        "\"x\"",
        "{",
        "}",
        "{\"flows\":1}",
        "{\"flows\":{\"flows\":3}}",
        "{\"profile\":{\"fields\":[]}}",
        "{\"log\":{\"entries\":{}}}",
        "\u{0}\u{1}\u{2}",
        "{\"schema_version\":-1}",
        "{\"schema_version\":1e99}",
        "{\"flows\":{\"flows\":[null,1,\"x\",{},{\"id\":5}]}}",
    ];
    for i in inputs {
        let _ = MemoryStore::from_json(i);
    }
    let deep = "[".repeat(100_000);
    assert!(MemoryStore::from_json(&deep).is_err());
    let deep_obj = format!("{}1{}", "{\"a\":".repeat(5000), "}".repeat(5000));
    assert!(MemoryStore::from_json(&deep_obj).is_err());
    for bytes in 0u8..=255 {
        let s = String::from_utf8_lossy(&[bytes, b'{', bytes]).into_owned();
        let _ = MemoryStore::from_json(&s);
    }
}

#[test]
fn unreadable_items_are_skipped_not_fatal() {
    let m = populated();
    let mut v: serde_json::Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    // A step type from a newer minor version, and a nonsense entry.
    v["flows"]["flows"][0]["steps"][0]["action"] = serde_json::json!({"type": "teleport"});
    v["flows"]["flows"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!("junk"));
    v["profile"]["fields"]["bad"] = serde_json::json!(7);
    let back = MemoryStore::from_json(&v.to_string()).unwrap();
    assert_eq!(back.flows.len(), 1);
    assert!(back.profile.lookup("bad").is_none() && back.profile.lookup("email").is_some());
}

#[test]
fn oversized_flow_list_is_trimmed_on_load() {
    let f = record_tap_flow("text mom hi").unwrap();
    let flows: Vec<String> = (0..MAX_FLOWS_TEST + 5)
        .map(|i| {
            let mut g = f.clone();
            g.intent_key = format!("task {i:04}");
            g.last_used_ms = i as u64;
            serde_json::to_string(&g).unwrap()
        })
        .collect();
    let json = format!(r#"{{"flows":{{"flows":[{}]}}}}"#, flows.join(","));
    let store = MemoryStore::from_json(&json).unwrap();
    assert_eq!(store.flows.len(), 200);
    assert!(store.flows.find("task 0000").is_none(), "oldest evicted");
}
const MAX_FLOWS_TEST: usize = 200;

#[test]
fn fifty_thousand_flows_load_quickly_and_are_bounded() {
    let f = record_tap_flow("text mom hi").unwrap();
    let one = serde_json::to_string(&f).unwrap();
    let json = format!(
        r#"{{"flows":{{"flows":[{}]}}}}"#,
        vec![one; 50_000].join(",")
    );
    let t = jarvis_testkit::CpuTimer::now();
    let store = MemoryStore::from_json(&json).unwrap();
    assert!(t.elapsed().as_secs() < 5);
    assert!(store.flows.len() <= 200);
}

#[test]
fn loaded_flows_are_revalidated() {
    let f = record_tap_flow("text mom hi").unwrap();
    let mut bad_id = f.clone();
    bad_id.id = "forged".into();
    bad_id.failures = 5; // should be retired
    let mut empty = f.clone();
    empty.intent_key = "other".into();
    empty.steps.clear();
    let mut long = f.clone();
    long.intent_key = "long".into();
    long.steps = vec![f.steps[0].clone(); 65];
    // A key of spaces is no key: such a flow used to be kept by the first load and dropped
    // by the next one.
    let mut blank = f.clone();
    blank.intent_key = " ".into();
    let json = serde_json::json!({"flows":{"flows":[bad_id, empty, long, blank]}}).to_string();
    let store = MemoryStore::from_json(&json).unwrap();
    assert_eq!(store.flows.len(), 1);
    let again = MemoryStore::from_json(&store.to_json().unwrap()).unwrap();
    assert_eq!(again, store);
    let loaded = &store.flows.flows()[0];
    assert_eq!(
        loaded.id,
        flow_id(&loaded.intent_key, &loaded.app_bundle_id)
    );
    assert!(loaded.retired);
}

/// Found by the request it was learned from, before and after a restart.
#[test]
fn a_flow_learned_with_a_filler_word_inside_a_phrase_survives_a_restart() {
    let task = "Turn, please, on the porch light";
    let mut flow = record_tap_flow("text mom hi").unwrap();
    flow.intent_key = intent_key(task);
    let mut store = MemoryStore::new();
    store.flows.upsert(flow);
    assert!(store.flows.find(task).is_some());
    let store = MemoryStore::from_json(&store.to_json().unwrap()).unwrap();
    assert!(store.flows.find(task).is_some());
    assert!(store.flows.find("switch on the porch light").is_some());
}

#[test]
fn approved_apps_round_trip_and_are_bounded() {
    let mut m = populated();
    assert!(m.approve_app("com.example.shop"));
    assert!(m.approve_app(" com.apple.Preferences "));
    assert!(!m.approve_app("   "));
    assert!(!m.approve_app(&"x".repeat(MAX_BUNDLE_ID_LEN + 1)));
    assert!(m.is_app_approved("com.example.shop"));
    assert!(!m.is_app_approved("com.example"));
    let json = m.to_json().unwrap();
    assert!(json.contains(r#""approved_apps":["com.apple.Preferences","com.example.shop"]"#));
    assert_eq!(MemoryStore::from_json(&json).unwrap(), m);
    // Malformed entries are skipped; a malformed list is ignored.
    let back =
        MemoryStore::from_json(r#"{"approved_apps":["com.a", 7, null, "", "com.b"]}"#).unwrap();
    assert_eq!(
        back.approved_apps.iter().cloned().collect::<Vec<_>>(),
        vec!["com.a".to_owned(), "com.b".to_owned()]
    );
    assert!(MemoryStore::from_json(r#"{"approved_apps":"com.a"}"#)
        .unwrap()
        .approved_apps
        .is_empty());
    let mut full = MemoryStore::new();
    for i in 0..MAX_APPROVED_APPS + 5 {
        full.approve_app(&format!("com.app{i}"));
    }
    assert_eq!(full.approved_apps.len(), MAX_APPROVED_APPS);
}

/// Approved sites and tools: kept beside the apps, bounded like them, hosts lower-cased, left
/// out of the JSON while there are none (data from before loads with none).
#[test]
fn approved_sites_and_tools_round_trip_and_are_bounded() {
    let empty = MemoryStore::new().to_json().unwrap();
    assert!(!empty.contains("approved_sites") && !empty.contains("approved_tools"));
    let mut m = MemoryStore::new();
    assert!(m.approve_site(" News.Example "));
    assert!(m.approve_tool("lights_on"));
    assert!(!m.approve_site(" ") && !m.approve_tool(&"x".repeat(300)));
    assert!(m.is_site_approved("news.example") && m.is_site_approved("NEWS.example"));
    assert!(!m.is_site_approved("www.news.example") && !m.is_app_approved("news.example"));
    assert!(m.is_tool_approved("lights_on") && !m.is_tool_approved("Lights_on"));
    let back = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
    assert_eq!(back, m);
    let odd = r#"{"approved_sites":["a.example", 7, null, ""],"approved_tools":"x"}"#;
    let back = MemoryStore::from_json(odd).unwrap();
    assert_eq!(back.approved_sites.len(), 1);
    assert!(back.approved_tools.is_empty());
    for i in 0..MAX_APPROVED_APPS + 5 {
        m.approve_site(&format!("s{i}.example"));
    }
    assert_eq!(m.approved_sites.len(), MAX_APPROVED_APPS);
}

/// A snapshot exactly as written before first-use approval and the spelling-variant table
/// existed: no `approved_apps`, a flow keyed with the old spelling.
#[test]
fn snapshot_from_before_first_use_approval_loads() {
    let old = r#"{
      "schema_version": 1,
      "flows": {"flows": [{
        "id": "0000000000000000",
        "app_bundle_id": "com.apple.Preferences",
        "intent_key": "turn off wi fi",
        "steps": [{
          "fingerprint": 42, "role": "switch", "label": "Wi-Fi",
          "app_bundle_id": "com.apple.Preferences",
          "action": {"type": "tap"}, "screen_hash_before": 7
        }],
        "successes": 2, "failures": 0, "last_used_ms": 5, "retired": false
      }]},
      "profile": {"fields": {"email": {"value": "a@b.c", "sensitive": false}}},
      "log": {"entries": [{
        "task": "Turn off Wi-Fi", "steps": [{"action": "tap", "app": "com.apple.Preferences", "ok": true}],
        "outcome": "success", "summary": "Done.", "started_ms": 1, "finished_ms": 4
      }]}
    }"#;
    let m = MemoryStore::from_json(old).unwrap();
    assert!(m.approved_apps.is_empty());
    assert_eq!(m.profile.lookup("email").unwrap().value, "a@b.c");
    assert_eq!(m.log.len(), 1);
    assert_eq!(m.flows.len(), 1);
    // The old key is re-normalised, so today's spellings find it.
    for task in ["Turn off Wi-Fi", "disable wifi", "switch off wi fi"] {
        let (flow, _) = m.flows.find(task).unwrap();
        assert_eq!(flow.intent_key, "disable wifi");
        assert_eq!(flow.id, flow_id("disable wifi", "com.apple.Preferences"));
    }
    // And it saves in the current shape.
    let again = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
    assert_eq!(again, m);
}

/// A file an earlier version let grow: the flow with a name of megabytes is left out, the
/// others stay, and the next save is small again. (The file is made by hand: names of controls
/// are not written any more, which this test relied on before.)
#[test]
fn a_flow_with_too_much_text_is_left_out_when_the_file_is_read() {
    let m = populated();
    let small = m.to_json().unwrap().len();
    let mut file: serde_json::Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    let mut huge = file["flows"]["flows"][0].clone();
    huge["intent_key"] = serde_json::json!("text mom the news");
    huge["steps"][1]["label"] = serde_json::json!("x".repeat(20_000_000));
    let flows = file["flows"]["flows"].as_array_mut().unwrap();
    flows.push(huge);
    let json = file.to_string();
    assert!(json.len() > 20_000_000);
    let back = MemoryStore::from_json(&json).unwrap();
    assert_eq!(back, populated());
    assert_eq!(back.to_json().unwrap().len(), small);
}

/// A routine that was learned is still there after a restart. Its key is the request in small
/// letters, and there twelve short words read like the recovery phrase of a wallet.
#[test]
fn a_request_of_twelve_words_keeps_its_routine() {
    let task = "Open camera, switch video mode, record ten second clip, save album holiday";
    let key = intent_key(task);
    assert!(jarvis_safety::contains_secret(&key) && !jarvis_safety::contains_secret(task));
    let mut m = MemoryStore::new();
    m.flows.upsert(record_tap_flow(task).unwrap());
    assert!(m.flows.find(task).is_some());
    let back = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
    assert_eq!(back, m);
    // One from before the request was kept is still judged by its key.
    let mut old: serde_json::Value = serde_json::from_str(&m.to_json().unwrap()).unwrap();
    old["flows"]["flows"][0]
        .as_object_mut()
        .unwrap()
        .remove("request");
    let back = MemoryStore::from_json(&old.to_string()).unwrap();
    assert!(back.flows.is_empty());
}

/// The mark of a slot is no value of the owner's: with a private "1" (a floor, a number of
/// children) every routine that takes a value was gone at the next start, its key has a `{1}`.
#[test]
fn a_private_number_is_not_found_in_the_mark_of_a_slot() {
    let task = "text mom running late";
    let flow = record_text_flow(task, "running late").unwrap();
    assert_eq!(flow.intent_key, "text mom {1}");
    let old_version = Flow {
        request: String::new(),
        ..flow.clone()
    };
    for flow in [flow, old_version] {
        let mut m = MemoryStore::new();
        m.profile.set("floor", "1", true);
        m.flows.upsert(flow);
        let back = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
        assert!(back.flows.find(task).is_some());
    }
    // A number that stands in the request is one.
    let mut m = MemoryStore::new();
    m.profile.set("floor", "1", true);
    m.flows.upsert(record_tap_flow("open gate 1").unwrap());
    let back = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
    assert!(back.flows.is_empty());
}

/// Reading a memory drops nothing the recorder took: a typed word that the key leaves out
/// ("please") stands in the request, and of a long request only the start is kept, where the
/// cut is no part of a word.
#[test]
fn what_the_recorder_takes_is_not_dropped_when_it_is_read() {
    let long = format!("Play the PIN song {}", "PIN ".repeat(80));
    for (task, typed) in [
        ("please go ahead and turn on bluetooth", "please"),
        (long.as_str(), "song"),
    ] {
        let mut m = MemoryStore::new();
        m.flows.upsert(record_text_flow(task, typed).unwrap());
        assert!(m.flows.find(task).is_some(), "{task}");
        let back = MemoryStore::from_json(&m.to_json().unwrap()).unwrap();
        assert_eq!(back.flows, m.flows, "{task}");
    }
    // Twelve lines of a word each are one line when they are stored, and that is taken for a
    // recovery phrase: nothing is learned that would be gone the next time.
    assert_eq!(record_text_flow(&"trash\n".repeat(12), "zzz"), None);
}
