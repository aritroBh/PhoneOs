//! Writes what the repository holds of real inputs into the corpus of the targets that read
//! raw bytes: the captured iOS trees (as JSON, as runner messages, as live-view screens),
//! the replies of the simulator's scripted tasks, and the stores and messages the core
//! itself writes. The other targets build their inputs from the bytes and take the captured
//! trees in themselves.
//!
//! ```text
//! cargo run --release --no-default-features --features tools --bin seeds [DIRECTORY]
//! ```

use std::path::{Path, PathBuf};

use jarvis_fuzz::tree::real_screens;
use jarvis_proto::{Policy, Screen, SessionConfig, UiNode};
use jarvis_runner::message::{encode_reply, encode_request};
use jarvis_runner::{LockState, Reply, Request, Snapshot};
use jarvis_viewer::{Activity, ScreenSource, ViewerScreen, ViewerSize, ViewerTimeline};

/// Nodes kept of a captured tree: an input a fuzzer changes a few thousand times a second
/// has to be small, and every kind of node of these screens comes early.
const NODES: usize = 60;

/// The first `left` nodes of `n`, in document order.
fn first(n: &UiNode, left: &mut usize) -> UiNode {
    let mut out = UiNode {
        children: Vec::new(),
        ..n.clone()
    };
    *left -= 1;
    for c in &n.children {
        if *left == 0 {
            break;
        }
        out.children.push(first(c, left));
    }
    out
}

struct Out {
    dir: PathBuf,
    count: usize,
}

impl Out {
    /// `mode` is the byte that makes the target read the rest as it is.
    fn put(&mut self, target: &str, name: &str, mode: Option<u8>, bytes: &[u8]) {
        let dir = self.dir.join(target);
        let mut data: Vec<u8> = mode.into_iter().collect();
        data.extend_from_slice(bytes);
        let file = dir.join(format!("repository-{name}"));
        std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(&file, data))
            .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        self.count += 1;
    }
}

fn screens(out: &mut Out) {
    for (name, screen) in real_screens() {
        let root = first(&screen.root, &mut NODES.clone());
        let screen = Screen {
            root,
            ..screen.clone()
        };
        let json = serde_json::to_vec(&screen).expect("a screen is JSON");
        out.put("screen_json", name, None, &json);
        let snapshot = Snapshot {
            root: screen.root.clone(),
            app_bundle_id: screen.app_bundle_id.clone(),
            app_name: screen.app_name.clone(),
            screen_size: screen.size,
            keyboard_visible: screen.keyboard_visible,
            orientation: screen.orientation,
            device_locked: false,
            lock_state: LockState::Unlocked,
            notes: Vec::new(),
            screenshot: None,
            tree_cut: false,
        };
        let bytes =
            encode_reply(1, &Reply::Snapshot(Box::new(snapshot))).expect("a small tree fits");
        out.put("runner", name, Some(0), &bytes);
        let size = ViewerSize::new(screen.size.width, screen.size.height);
        let mut labels = jarvis_viewer::privacy::LabelCache::new();
        let (elements, elements_truncated) =
            jarvis_viewer::reducer::wireframe(&screen.root, size, &[], &mut labels);
        let timeline = ViewerTimeline {
            task_id: "t".to_owned(),
            screens: vec![ViewerScreen {
                id: 1,
                size,
                app_name: screen.app_name.clone(),
                bundle_id: screen.app_bundle_id.clone(),
                source: ScreenSource::Tree,
                elements,
                elements_truncated,
                frame_key: None,
                focused_input_secure: None,
                withheld: false,
            }],
            current_screen_id: Some(1),
            activity: Activity::Thinking,
            ..ViewerTimeline::default()
        };
        out.put("viewer", name, Some(0), &timeline.encode());
    }
    for (name, r) in [
        (
            "hello",
            Request::Hello {
                protocol_version: 1,
            },
        ),
        ("lock-state", Request::LockState),
        ("stay-awake", Request::StayAwake),
    ] {
        out.put(
            "runner",
            name,
            Some(0),
            &encode_request(1, 5, &r).expect("a request is written"),
        );
    }
}

/// Every string of the simulator's tasks that could be a reply.
fn replies(out: &mut Out) {
    let mut found = Vec::new();
    for t in jarvis_sim::builtin::builtin_tasks().expect("the simulator's own tasks load") {
        let mut stack = vec![serde_json::to_value(&t).expect("a task is JSON")];
        while let Some(v) = stack.pop() {
            match v {
                serde_json::Value::String(s) if s.contains('(') || s.contains('{') => found.push(s),
                serde_json::Value::Array(a) => stack.extend(a),
                serde_json::Value::Object(o) if o.contains_key("action") => {
                    found.push(serde_json::Value::Object(o).to_string());
                }
                serde_json::Value::Object(o) => stack.extend(o.into_iter().map(|(_, v)| v)),
                _ => {}
            }
        }
    }
    found.extend(
        jarvis_agent::action_examples()
            .iter()
            .map(|e| (*e).to_owned()),
    );
    found.sort();
    found.dedup();
    for (i, r) in found.iter().enumerate() {
        out.put("reply", &format!("{i}"), Some(7), r.as_bytes());
    }
}

fn stores(out: &mut Out) {
    let json = |v: serde_json::Value| v.to_string();
    let memory = serde_json::json!({"schema_version": 1, "flows": {"flows": [{
        "id": "1", "app_bundle_id": "com.example.shop", "intent_key": "disable wifi", "successes": 2,
        "failures": 0, "last_used_ms": 1, "retired": false, "steps": [{"fingerprint": 1, "role": "button",
        "label": "Wi-Fi", "app_bundle_id": "com.example.shop", "action": {"type": "tap"}, "screen_hash_before": 1}]}]},
        "profile": {"fields": {"email": {"value": "a@b.example", "sensitive": false}}},
        "log": {"entries": []}, "approved_apps": ["com.example.shop"]});
    let policy = serde_json::to_value(Policy::default()).expect("a policy is JSON");
    let config = serde_json::to_value(SessionConfig::default()).expect("a config is JSON");
    let skills = jarvis_skills::SkillStore::new()
        .to_json()
        .expect("a store is JSON");
    let workflows = jarvis_skills::WorkflowStore::new()
        .to_json()
        .expect("a store is JSON");
    for (name, text) in [
        ("memory", json(memory)),
        ("policy", json(policy)),
        ("config", json(config)),
        ("skills", skills),
        ("workflows", workflows),
    ] {
        out.put("stored", name, Some(0), text.as_bytes());
    }
    use jarvis_remote::message::ClientMessage;
    for m in [
        ClientMessage::Subscribe,
        ClientMessage::Decision {
            request_id: 1,
            approved: true,
        },
        ClientMessage::StartTask {
            text: "open settings".to_owned(),
        },
    ] {
        out.put(
            "remote",
            m.name(),
            Some(0),
            &m.to_bytes().expect("a message is written"),
        );
    }
}

fn main() {
    let dir = std::env::args().nth(1).map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join("corpus"),
        PathBuf::from,
    );
    let mut out = Out { dir, count: 0 };
    screens(&mut out);
    replies(&mut out);
    stores(&mut out);
    println!(
        "{} seeds from the repository in {}",
        out.count,
        out.dir.display()
    );
}
