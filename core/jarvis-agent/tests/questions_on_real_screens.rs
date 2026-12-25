#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! What Jarvis asks on real screens. Every control the model can choose on every recorded
//! screen (iPhone simulator, iOS 26.5 and iOS 27) is tapped once, by a whole session with the
//! owner's default rules, and the snapshot says which of these taps ask, and which are refused.
//!
//! A question nobody needed is a fault like one that is missing: the owner stops reading them.
//! On Apple's own Settings > General screen every row asked "Send message", even Back, because
//! the page's text names AirDrop; a new owner's first task goes through it.
//!
//! A change here is reviewed like code: `UPDATE_SNAPSHOTS=1 cargo test -p jarvis-agent
//! --test questions_on_real_screens`, then read the diff.

mod common;

#[path = "../../jarvis-observe/tests/common/ios.rs"]
mod ios;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use common::*;
use jarvis_memory::MemoryStore;
use jarvis_proto::{CompactScreen, Role, RunnerCommand, Screen};
use jarvis_safety::home_view;

/// What `ios` (the observe tests' parser) uses to print a compact screen.
fn compact_text(c: &CompactScreen) -> String {
    format!("{c:?}")
}

fn folders() -> Vec<(&'static str, PathBuf)> {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    vec![
        ("ios26", here.join("../jarvis-observe/tests/fixtures/ios26")),
        ("ios26_probes", here.join("tests/fixtures/ios26_probes")),
        ("ios26_probes3", here.join("tests/fixtures/ios26_probes3")),
        ("ios27", here.join("tests/fixtures/ios27")),
        ("ios27_tasks", here.join("tests/fixtures/ios27_tasks")),
    ]
}

fn read(path: &Path) -> Screen {
    let text = std::fs::read_to_string(path).unwrap();
    let typed = text.split("\n== raw XCUITest snapshot").next().unwrap();
    ios::parse_screen(typed).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// What becomes of a tap.
enum Tap {
    Done,
    /// Asked only because something was read elsewhere (Rule T): in Safari that is the first
    /// touch of every page, whatever is touched, so it is counted and not listed.
    AskedAboutTheFlow,
    Other(String),
}

fn tapped(screen: &Screen, element: u32) -> Tap {
    let r = run(
        config(),
        "help me with this screen",
        MemoryStore::new(),
        Phone::still(screen.clone()),
        Script::model(&[&format!(r#"{{"action":"tap","element":{element}}}"#)]),
    );
    if let Some(c) = r.confirms.first() {
        if c.flow_only {
            return Tap::AskedAboutTheFlow;
        }
        let who = if c.phone_only {
            ", only on the phone"
        } else {
            ""
        };
        return Tap::Other(format!("asks {:?}{who}", c.category));
    }
    let done = r
        .acts
        .iter()
        .any(|a| matches!(a, RunnerCommand::Tap { .. }));
    if done {
        Tap::Done
    } else {
        Tap::Other("refused".to_owned())
    }
}

fn short(s: &str) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(70) {
        Some((i, _)) => format!("{}…", &one[..i]),
        None => one,
    }
}

fn report(name: &str, path: &Path) -> String {
    let screen = read(path);
    let seen = home_view(&screen).unwrap_or_else(|| screen.clone());
    let list = jarvis_observe::compact(&seen);
    let (mut all, mut flow, mut lines) = (0, 0, String::new());
    for e in list
        .elements
        .iter()
        .filter(|e| e.role != Role::Key && e.enabled)
    {
        all += 1;
        match tapped(&screen, e.index) {
            Tap::Done => {}
            Tap::AskedAboutTheFlow => flow += 1,
            Tap::Other(what) => {
                writeln!(lines, "  {what}: {:?} {:?}", e.role, short(&e.label)).unwrap();
            }
        }
    }
    let read = match flow {
        0 => String::new(),
        n => format!(", {n} ask about what was read elsewhere"),
    };
    format!(
        "{name} ({}): {all} controls{read}\n{lines}",
        list.app_bundle_id
    )
}

#[test]
fn the_questions_on_every_recorded_screen_are_the_reviewed_ones() {
    let mut files: Vec<(String, PathBuf)> = Vec::new();
    for (folder, path) in folders() {
        let mut names: Vec<PathBuf> = std::fs::read_dir(&path)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "txt"))
            .collect();
        names.sort();
        files.extend(names.into_iter().map(|p| {
            let stem = p.file_stem().unwrap().to_string_lossy().into_owned();
            (format!("{folder}/{}", stem.trim_end_matches("-tree")), p)
        }));
    }
    // Side by side: some 7,000 sessions.
    let workers = std::thread::available_parallelism().map_or(1, usize::from);
    let mut parts: Vec<(usize, String)> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                let files = &files;
                s.spawn(move || {
                    files
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| i % workers == w)
                        .map(|(i, (name, path))| (i, report(name, path)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect()
    });
    parts.sort();
    let actual: String = parts.into_iter().map(|(_, text)| text).collect();

    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/snapshots/questions_on_real_screens.txt"
    );
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path, &actual).unwrap();
        return;
    }
    let expected =
        std::fs::read_to_string(path).expect("snapshot missing; run with UPDATE_SNAPSHOTS=1");
    let changed: Vec<String> = diff(&expected, &actual);
    assert!(
        changed.is_empty(),
        "the questions on real screens changed; review them and rerun with \
         UPDATE_SNAPSHOTS=1\n{}",
        changed.join("\n")
    );
}

/// The screens whose part differs, both ways (all of them: a short list is a wrong one).
fn diff(expected: &str, actual: &str) -> Vec<String> {
    let parts = |t: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for line in t.lines() {
            match out.last_mut() {
                Some(last) if line.starts_with(' ') => {
                    last.push('\n');
                    last.push_str(line);
                }
                _ => out.push(line.to_owned()),
            }
        }
        out
    };
    let (a, b) = (parts(expected), parts(actual));
    let mut out: Vec<String> = Vec::new();
    out.extend(
        a.iter()
            .filter(|p| !b.contains(p))
            .map(|p| format!("- {p}")),
    );
    out.extend(
        b.iter()
            .filter(|p| !a.contains(p))
            .map(|p| format!("+ {p}")),
    );
    out
}
