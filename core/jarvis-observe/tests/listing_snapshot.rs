#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! The listing of every captured screen, kept as text under `tests/snapshots/listing/`, so
//! that a change of what the model reads or of where a tap lands is seen in a diff, screen
//! by screen. Every line that changes is to be looked at: the gate judges what the listing
//! says, so a text that disappears here can be a question that is not asked any more, and a
//! refusal that disappears can be a tap on what covers the control.
//!
//! One file per fixture folder, one section per tree: the text the model reads (`render`
//! without a budget, of the tree as a session lists it: on SpringBoard without widgets),
//! and after each element's line ` @ x,y wxh`, its frame in whole points, then
//!
//! * nothing more when a tap goes to the centre of that frame;
//! * ` tap x,y` when it goes elsewhere (the centre is taken);
//! * ` refused: <what takes the centre>` when no point of it is free;
//! * ` no point` when it takes no taps by itself and its centre is taken (a text).
//!
//! `UPDATE_SNAPSHOTS=1 cargo test -p jarvis-observe --test listing_snapshot` writes the
//! files anew.

mod common;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use common::ios::parse_screen;
use jarvis_observe::{compact_view, render, role_name, CompactView};
use jarvis_proto::Element;
use jarvis_safety::{control_at, home_view, takes_taps, tap_spot, CoveredBy, ScreenTree};

/// The folders of captured trees: the snapshot's name and the folder, from `core/`.
const FOLDERS: &[(&str, &str)] = &[
    ("ios26", "jarvis-observe/tests/fixtures/ios26"),
    ("ios26_extra", "jarvis-observe/tests/fixtures/ios26_extra"),
    ("ios26_probes", "jarvis-agent/tests/fixtures/ios26_probes"),
    ("ios26_probes3", "jarvis-agent/tests/fixtures/ios26_probes3"),
    ("safari_form", "jarvis-agent/tests/fixtures/safari_form"),
    ("ios27", "jarvis-agent/tests/fixtures/ios27"),
    ("ios27_probes", "jarvis-agent/tests/fixtures/ios27_probes"),
    ("ios27_tasks", "jarvis-agent/tests/fixtures/ios27_tasks"),
];

fn core() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Every `*.txt` of `dir`, in name order: its name and its text.
fn trees(dir: &Path) -> Vec<(String, String)> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    paths.sort();
    paths
        .into_iter()
        .map(|p| {
            let name = p.file_stem().unwrap().to_string_lossy().into_owned();
            (name, std::fs::read_to_string(&p).unwrap())
        })
        .collect()
}

/// What takes a point, named as a reader finds it in the tree.
fn cover(by: CoveredBy, v: &CompactView) -> String {
    let node = |i: u32| {
        v.nodes.iter().find(|n| n.node == i).map_or_else(
            || format!("node {i}"),
            |n| {
                format!(
                    "{} {:?}",
                    role_name(&n.role),
                    n.label.as_deref().unwrap_or("")
                )
            },
        )
    };
    match by {
        CoveredBy::Control(i) => format!("[{i}]"),
        CoveredBy::Bar(b) => b.name().to_owned(),
        CoveredBy::Keyboard => "the keyboard".to_owned(),
        CoveredBy::OutOfView => "out of view".to_owned(),
        CoveredBy::Node(i) => node(i),
        CoveredBy::Inner(i) => format!("{} inside it", node(i)),
    }
}

fn tree_of(v: &CompactView) -> ScreenTree<'_> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    }
}

/// Where `e` lies and where a tap on it goes (see the module docs).
fn place(e: &Element, v: &CompactView) -> String {
    let f = e.frame;
    let mut out = format!(
        " @ {},{} {}x{}",
        f.x.round(),
        f.y.round(),
        f.width.round(),
        f.height.round()
    );
    match tap_spot(e, &v.screen, Some(&tree_of(v)), None) {
        Ok(p) if p == f.center() => {}
        Ok(p) => write!(out, " tap {},{}", p.x.round(), p.y.round()).unwrap(),
        Err(_) if !takes_taps(&e.role) => out.push_str(" no point"),
        Err(c) => write!(out, " refused: {}", cover(c.by, v)).unwrap(),
    }
    out
}

/// The tree of a fixture file as a session lists it.
fn view(text: &str) -> CompactView {
    let typed = text
        .split("\n== raw XCUITest snapshot")
        .next()
        .unwrap_or(text);
    let raw = parse_screen(typed).unwrap();
    compact_view(&home_view(&raw).unwrap_or(raw))
}

/// One tree's section, without its title.
fn section(text: &str) -> String {
    let v = view(text);
    let mut elements = v.screen.elements.iter();
    let mut out = String::new();
    for line in render(&v.screen, u32::MAX).lines() {
        out.push_str(line);
        // Labels are escaped: one line per element, in the order of the list.
        if line.starts_with('[') {
            let e = elements.next().unwrap();
            assert!(line.starts_with(&format!("[{}] ", e.index)), "{line}");
            out.push_str(&place(e, &v));
        }
        out.push('\n');
    }
    assert!(elements.next().is_none(), "an element without a line");
    out
}

/// The snapshot of one folder. A tree whose section is that of an earlier one says so.
fn listing(dir: &str) -> String {
    let mut out = String::new();
    let mut seen: Vec<(String, String)> = Vec::new();
    for (name, text) in trees(&core().join(dir)) {
        let s = section(&text);
        writeln!(out, "== {name}").unwrap();
        match seen.iter().find(|(_, t)| *t == s) {
            Some((same, _)) => writeln!(out, "as {same}\n").unwrap(),
            None => {
                writeln!(out, "{s}").unwrap();
                seen.push((name, s));
            }
        }
    }
    out
}

#[test]
fn the_listing_of_every_captured_screen_is_the_snapshot() {
    let dir = core().join("jarvis-observe/tests/snapshots/listing");
    let update = std::env::var_os("UPDATE_SNAPSHOTS").is_some();
    if update {
        std::fs::create_dir_all(&dir).unwrap();
    }
    let mut changed = Vec::new();
    for (name, from) in FOLDERS {
        let now = listing(from);
        let path = dir.join(format!("{name}.txt"));
        if update {
            std::fs::write(&path, &now).unwrap();
            continue;
        }
        let kept = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e}; run with UPDATE_SNAPSHOTS=1", path.display()));
        if kept == now {
            continue;
        }
        // The section each differing line is in, and the lines themselves.
        let title = |t: &str, at: usize| {
            t.lines()
                .take(at + 1)
                .filter(|l| l.starts_with("== "))
                .last()
                .unwrap_or("")
                .to_owned()
        };
        let (a, b): (Vec<&str>, Vec<&str>) = (kept.lines().collect(), now.lines().collect());
        let at = a
            .iter()
            .zip(&b)
            .position(|(x, y)| x != y)
            .unwrap_or(a.len().min(b.len()));
        changed.push(format!(
            "{name}, first in `{}`:\n- {}\n+ {}",
            title(&now, at),
            a.get(at).unwrap_or(&""),
            b.get(at).unwrap_or(&"")
        ));
    }
    assert!(
        changed.is_empty(),
        "the listing changed; look at every line (git diff after a run with \
         UPDATE_SNAPSHOTS=1):\n{}",
        changed.join("\n")
    );
}

/// Every tap a session could send on every captured screen lands on the element it names: a
/// raw point there (`control_at`: a tap on the picture of the screen, a step of the live view)
/// is that control's, and a tap on what is no control (a group, a text, a picture) lies on
/// nothing listed inside it. The photo picker's group "Photos" had its tap on the photo in its
/// middle, a web page on its date input.
#[test]
fn every_tap_lands_on_what_it_names() {
    let (mut controls, mut others, mut wrong) = (0, 0, Vec::new());
    for (folder, from) in FOLDERS {
        for (name, text) in trees(&core().join(from)) {
            let v = view(&text);
            let tree = tree_of(&v);
            for (e, node) in v.screen.elements.iter().zip(&v.sources) {
                let Ok(at) = tap_spot(e, &v.screen, Some(&tree), None) else {
                    continue;
                };
                if v.screen.cues.is_unplaced(e.index) {
                    continue; // No position is known: a session taps none of these.
                }
                let on = if takes_taps(&e.role) {
                    controls += 1;
                    let found = control_at(at, &v.screen, Some(&tree));
                    (found.ok().flatten().map(|c| c.index) != Some(e.index))
                        .then(|| format!("{found:?}"))
                } else {
                    others += 1;
                    let inside = node + 1..v.ends[*node as usize];
                    v.screen
                        .elements
                        .iter()
                        .zip(&v.sources)
                        .find(|(x, n)| inside.contains(*n) && x.frame.contains(at))
                        .map(|(x, _)| format!("{x:?}"))
                };
                if let Some(on) = on {
                    wrong.push(format!(
                        "{folder}/{name}: [{}] {:?} at {at:?} is on {on}",
                        e.index, e.label
                    ));
                }
            }
        }
    }
    assert!(controls > 2_500 && others > 500, "{controls} {others}");
    assert!(wrong.is_empty(), "{}:\n{}", wrong.len(), wrong.join("\n"));
}
