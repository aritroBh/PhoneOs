//! How the simulated screens compare with captured ones: size, nesting, unlabelled nodes and
//! what is left of them in a prompt.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use jarvis_observe::{compact, estimate_tokens, render};
use jarvis_proto::{Role, RunnerCommand, Screen, UiNode};

use crate::bench::fixtures::load_all;
use crate::error::SimError;
use crate::phone::SimPhone;

/// Measurements of one screen.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenStats {
    /// Where it is from.
    pub name: String,
    /// Nodes of the tree.
    pub nodes: usize,
    /// Levels of the tree.
    pub depth: usize,
    /// Share of nodes without label, value, placeholder and identifier, in percent.
    pub unnamed: f64,
    /// Share of the controls (buttons, links, inputs, switches, cells) without a label, in
    /// percent.
    pub unlabelled_controls: f64,
    /// Elements the agent chooses from after compaction.
    pub elements: usize,
    /// Estimated tokens of the whole rendered screen.
    pub tokens: u32,
}

fn depth(n: &UiNode) -> usize {
    1 + n.children.iter().map(depth).max().unwrap_or(0)
}

fn has(text: &Option<String>) -> bool {
    text.as_deref().is_some_and(|t| !t.trim().is_empty())
}

fn percent(part: usize, of: usize) -> f64 {
    let f = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    if of == 0 {
        0.0
    } else {
        100.0 * f(part) / f(of)
    }
}

/// Measures `screen`.
pub fn measure(name: &str, screen: &Screen) -> ScreenStats {
    let (mut nodes, mut bare, mut controls, mut mute) = (0, 0, 0, 0);
    for n in screen.root.iter() {
        nodes += 1;
        if !has(&n.label) && !has(&n.value) && !has(&n.placeholder) && !has(&n.identifier) {
            bare += 1;
        }
        let control = matches!(
            n.role,
            Role::Button | Role::Link | Role::Switch | Role::Cell | Role::Tab
        ) || n.role.is_text_input();
        if control && !n.frame.is_empty() {
            controls += 1;
            if !has(&n.label) {
                mute += 1;
            }
        }
    }
    let c = compact(screen);
    ScreenStats {
        name: name.to_owned(),
        nodes,
        depth: depth(&screen.root),
        unnamed: percent(bare, nodes),
        unlabelled_controls: percent(mute, controls),
        elements: c.elements.len(),
        tokens: estimate_tokens(&render(&c, u32::MAX)),
    }
}

/// The directories of the captured iOS 26 trees in a checkout of the repository.
pub fn captured_dirs() -> Vec<PathBuf> {
    let core = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    [
        "jarvis-observe/tests/fixtures/ios26",
        "jarvis-observe/tests/fixtures/ios26_extra",
        "jarvis-agent/tests/fixtures/ios26_probes",
        "jarvis-agent/tests/fixtures/ios26_probes3",
        "jarvis-agent/tests/fixtures/safari_form",
    ]
    .iter()
    .map(|d| core.join(d))
    .collect()
}

/// Measures every captured tree in `dirs`.
pub fn captured(dirs: &[PathBuf]) -> Result<Vec<ScreenStats>, String> {
    let mut out = Vec::new();
    for d in dirs {
        for f in load_all(d)? {
            out.push(measure(&f.name, &f.screen));
        }
    }
    Ok(out)
}

/// Measures every screen of every app of the everyday phone, as it is with the app's initial
/// state, and once more with the keyboard up where it has a text input (as many of the
/// captured screens were taken).
pub fn everyday() -> Result<Vec<ScreenStats>, SimError> {
    let mut out = Vec::new();
    let phone = SimPhone::everyday()?;
    for id in phone.app_ids() {
        if id == crate::ios26::ELSEWHERE {
            continue;
        }
        let screens: Vec<String> = phone
            .app_def(&id)
            .map(|d| d.screens.keys().cloned().collect())
            .unwrap_or_default();
        for s in screens.iter().filter(|s| *s != "open_url") {
            let mut p = phone.clone();
            p.show_screen(&id, s)?;
            let obs = p.observe()?;
            out.push(measure(&format!("{id}/{s}"), &obs.screen));
            let input = obs
                .screen
                .root
                .find(|n| n.role.is_text_input() && n.hittable && n.visible)
                .map(|n| n.frame.center());
            if let Some(at) = input {
                p.act(&RunnerCommand::Tap {
                    x: at.x,
                    y: at.y,
                    expect: None,
                });
                let typing = p.observe()?;
                if typing.screen.keyboard_visible {
                    out.push(measure(&format!("{id}/{s} (typing)"), &typing.screen));
                }
            }
        }
    }
    Ok(out)
}

/// The value a share `q` of the sorted `v` lies below.
fn quantile(v: &mut [f64], q: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    let last = v.len().saturating_sub(1);
    let at = f64::from(u32::try_from(last).unwrap_or(0)) * q;
    // A small non-negative position.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let i = at.round() as usize;
    v.get(i).copied().unwrap_or(0.0)
}

fn row(what: &str, stats: &[ScreenStats], f: impl Fn(&ScreenStats) -> f64) -> String {
    let mut v: Vec<f64> = stats.iter().map(f).collect();
    format!(
        "{what} {:>5.0} {:>5.0} {:>5.0} {:>5.0} {:>5.0}",
        quantile(&mut v, 0.0),
        quantile(&mut v, 0.25),
        quantile(&mut v, 0.5),
        quantile(&mut v, 0.75),
        quantile(&mut v, 1.0)
    )
}

/// The comparison as text: smallest, quartiles and largest of each measure, for the captured
/// and the simulated screens; with `list`, every simulated screen too.
pub fn report(real: &[ScreenStats], sim: &[ScreenStats], list: bool) -> String {
    let int = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    let mut s = String::new();
    let _ = writeln!(
        s,
        "{} captured screens, {} simulated\n{:<34}   min   25%   50%   75%   max",
        real.len(),
        sim.len(),
        ""
    );
    type Measure = (&'static str, fn(&ScreenStats) -> f64);
    let measures: [Measure; 6] = [
        ("nodes", |x| f64::from(u32::try_from(x.nodes).unwrap_or(0))),
        ("levels", |x| f64::from(u32::try_from(x.depth).unwrap_or(0))),
        ("nodes without a name, %", |x| x.unnamed),
        ("controls without a label, %", |x| x.unlabelled_controls),
        ("elements after compaction", |x| {
            f64::from(u32::try_from(x.elements).unwrap_or(0))
        }),
        ("prompt tokens after compaction", |x| f64::from(x.tokens)),
    ];
    for (name, f) in measures {
        let _ = writeln!(s, "{}", row(&format!("{name:<31} real"), real, f));
        let _ = writeln!(s, "{}", row(&format!("{:<31}  sim", ""), sim, f));
    }
    if list {
        let _ = writeln!(
            s,
            "\n{:<28} nodes levels unnamed% mute% elements tokens",
            "screen"
        );
        for x in sim {
            let _ = writeln!(
                s,
                "{:<28} {:>5} {:>6} {:>8.0} {:>5.0} {:>8} {:>6}",
                x.name,
                int(x.nodes),
                int(x.depth),
                x.unnamed,
                x.unlabelled_controls,
                int(x.elements),
                x.tokens
            );
        }
    }
    s
}

/// A tree as indented text, one node per line, as the runner's dumps write it.
pub fn tree_text(root: &UiNode) -> String {
    fn go(n: &UiNode, level: usize, out: &mut String) {
        let role = match &n.role {
            Role::Other(name) => format!("Other({name})"),
            r => jarvis_observe::role_name(r).to_owned(),
        };
        let _ = write!(out, "{}{role}", "  ".repeat(level));
        for (key, v) in [("", &n.label), ("value=", &n.value)] {
            if let Some(v) = v {
                let _ = write!(out, " {key}{v:?}");
            }
        }
        if let Some(i) = &n.identifier {
            let _ = write!(out, " id={i}");
        }
        let f = n.frame;
        let _ = writeln!(
            out,
            " {{{{{:.1}, {:.1}}}, {{{:.1}, {:.1}}}}}{}",
            f.x,
            f.y,
            f.width,
            f.height,
            if n.visible { "" } else { " [hidden]" }
        );
        for c in &n.children {
            go(c, level + 1, out);
        }
    }
    let mut s = String::new();
    go(root, 0, &mut s);
    s
}
