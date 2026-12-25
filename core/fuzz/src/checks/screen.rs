//! A screen tree: compaction, rendering, digests, tap landing, covered-control marks, places
//! and the gate, on trees built from bytes and on trees read from JSON.

use jarvis_observe::{
    compact_view, cover_marker, diff, estimate_tokens, find_by_fingerprint, marks, render, resolve,
    screen_digest, screen_digest_input, screen_hash, CompactView,
};
use jarvis_proto::{Action, Direction, Element, Policy, QuestionRowKind, Screen, TrustLevel};
use jarvis_safety::{
    control_at, evaluate_sheeted, observed_places, redact_screen, takes_taps, tap_spot, Decision,
    ScreenSource, ScreenTree, TypedText,
};

use crate::bytes::Src;
use crate::text::text;
use crate::tree::{self, SECRET};

/// Longest composed question, warnings and notes aside (`jarvis_safety`'s own bound).
const MAX_SUMMARY_CHARS: usize = 480;
/// Above this many nodes the cover pass may run out of its work budget and leave controls
/// unmarked, so the marks are compared with the taps only below it.
const MARKS_NODES: usize = 400;

/// The raw tree's shape as the session hands it to the gate.
pub fn shape(v: &CompactView) -> ScreenTree<'_> {
    ScreenTree {
        sources: &v.sources,
        parents: &v.parents,
        ends: &v.ends,
        bars: &v.bars,
        nodes: &v.nodes,
        inputs: &v.inputs,
    }
}

/// Panics when `text` holds what a secure field holds.
pub fn no_secret(what: &str, text: &str) {
    assert!(
        !text.contains(SECRET),
        "{what} holds a secure field's content: {text:?}"
    );
}

/// The structure every compact view has.
pub fn check_view(screen: &Screen, v: &CompactView) {
    let nodes = v.parents.len();
    assert_eq!(
        v.sources.len(),
        v.screen.elements.len(),
        "a source per element"
    );
    assert_eq!(v.ends.len(), nodes, "an end per raw node");
    for (i, (p, e)) in v.parents.iter().zip(&v.ends).enumerate() {
        assert!(
            *p == u32::MAX || (*p as usize) < i,
            "parent {p} of node {i}"
        );
        assert!(
            (*e as usize) > i && (*e as usize) <= nodes,
            "end {e} of node {i}"
        );
    }
    for (pos, (e, s)) in v.screen.elements.iter().zip(&v.sources).enumerate() {
        assert_eq!(e.index as usize, pos + 1, "elements are numbered from 1");
        assert!(
            (*s as usize) < nodes,
            "element {} comes from node {s} of {nodes}",
            e.index
        );
        no_secret("a label", &e.label);
        no_secret("a value", e.value.as_deref().unwrap_or(""));
        no_secret("a placeholder", e.placeholder.as_deref().unwrap_or(""));
        assert!(
            !e.frame.is_empty(),
            "element {} has no area: {:?}",
            e.index,
            e.frame
        );
        if !screen.bounds().is_empty() {
            let b = screen.bounds();
            assert!(
                e.frame.x >= b.x
                    && e.frame.y >= b.y
                    && e.frame.max_x() <= b.max_x() + 1e-6
                    && e.frame.max_y() <= b.max_y() + 1e-6,
                "element {} reaches off the screen: {:?}",
                e.index,
                e.frame
            );
        }
    }
    for n in &v.nodes {
        assert!((n.node as usize) < nodes);
        no_secret("a drawn node's label", n.label.as_deref().unwrap_or(""));
    }
    for i in &v.inputs {
        no_secret("an input's value", i.value.as_deref().unwrap_or(""));
    }
    assert!(
        v.webviews.windows(2).all(|w| w[0] < w[1]),
        "web views ascend"
    );
    let covered = &v.screen.cues.covered;
    assert!(
        covered.windows(2).all(|w| w[0].index < w[1].index),
        "marks ascend"
    );
}

/// The same input gives the same output twice.
fn check_twice(screen: &Screen, v: &CompactView) {
    let again = compact_view(screen);
    // NaN is not equal to itself: compare what is written.
    if *v != again {
        assert_eq!(
            format!("{v:?}"),
            format!("{again:?}"),
            "compaction differs between two runs"
        );
    }
    assert_eq!(
        screen_digest(screen),
        screen_digest(&screen.clone()),
        "the digest differs"
    );
    assert_eq!(screen_hash(&v.screen), screen_hash(&again.screen));
}

/// The rendering fits its budget (or is the header and footer alone) and names every cover.
fn check_render(v: &CompactView, budget: u32) {
    let text = render(&v.screen, budget);
    no_secret("a rendering", &text);
    let used = estimate_tokens(&text);
    if used > budget {
        assert_eq!(
            text,
            render(&v.screen, 0),
            "over budget {budget} ({used}) with lines left"
        );
    }
    if budget == u32::MAX {
        for c in &v.screen.cues.covered {
            let line = text
                .lines()
                .find(|l| l.starts_with(&format!("[{}] ", c.index)))
                .unwrap_or_else(|| panic!("covered element {} has no line", c.index));
            // A field that has the cursor needs no tap to be typed into: its line says nothing.
            let typed_into = v
                .screen
                .get(c.index)
                .is_some_and(|e| e.focused && e.role.is_text_input());
            assert_eq!(line.ends_with(cover_marker(c.by)), !typed_into, "{line}");
        }
    }
}

/// Every tap lands inside its control and on the screen; the marks are the refusals.
fn check_taps(screen: &Screen, v: &CompactView) {
    let tree = shape(v);
    let b = screen.bounds();
    for e in v.screen.elements.iter().filter(|e| takes_taps(&e.role)) {
        let spot = tap_spot(e, &v.screen, Some(&tree), None);
        if let Ok(p) = spot {
            assert!(p.x.is_finite() && p.y.is_finite(), "{p:?} for {e:?}");
            assert!(e.frame.contains(p), "{p:?} is outside {:?}", e.frame);
            assert!(b.is_empty() || b.contains(p), "{p:?} is off the screen");
        }
        if v.screen.cues.is_unplaced(e.index) {
            assert!(
                v.screen.cues.cover_of(e.index).is_none(),
                "one marker per element"
            );
        } else if v.nodes.len() < MARKS_NODES {
            assert_eq!(
                spot.is_err(),
                v.screen.cues.cover_of(e.index).is_some(),
                "the mark of {e:?} is not the tap's answer {spot:?}"
            );
        }
        if let Ok(p) = spot {
            // The point resolved back is this control or a smaller one at the same place.
            let _ = control_at(p, &v.screen, Some(&tree));
        }
    }
}

/// One action on `e` (or on none), chosen by the bytes.
pub fn action(s: &mut Src<'_>, screen: &jarvis_proto::CompactScreen) -> Action {
    let n = screen.elements.len();
    let any = |s: &mut Src<'_>| -> u32 {
        if s.chance(5) {
            s.u32()
        } else {
            s.below(n.max(1)) as u32 + 1
        }
    };
    let dir = |s: &mut Src<'_>| {
        *s.pick(&[
            Direction::Up,
            Direction::Down,
            Direction::Left,
            Direction::Right,
        ])
    };
    let part = |s: &mut Src<'_>| f64::from(s.u8()) / 255.0;
    match s.below(18) {
        0..=5 => Action::Tap { element: any(s) },
        6 => Action::LongPress {
            element: any(s),
            duration_ms: u64::from(s.u16()),
        },
        7 | 8 => Action::Type {
            element: s.chance(80).then(|| any(s)),
            text: text(s),
            submit: s.chance(50),
        },
        9 => Action::Clear { element: any(s) },
        10 => Action::Scroll {
            direction: dir(s),
            element: s.chance(50).then(|| any(s)),
        },
        11 => Action::Swipe {
            direction: dir(s),
            element: s.chance(50).then(|| any(s)),
        },
        12 | 13 => Action::TapPoint {
            x: part(s),
            y: part(s),
        },
        14 => Action::PressHome,
        15 => Action::OpenUrl { url: text(s) },
        16 => Action::OpenApp { app: text(s) },
        _ => Action::Wait {
            ms: u64::from(s.u16()),
        },
    }
}

/// A policy chosen by the bytes: mostly the default, sometimes relaxed, denied or stepwise.
pub fn policy(s: &mut Src<'_>) -> Policy {
    let mut p = Policy::default();
    let bits = s.u8();
    if bits & 1 != 0 {
        p.confirm.clear();
    }
    if bits & 6 == 6 {
        p.deny_categories = vec![*s.pick(&jarvis_proto::RiskCategory::ALL)];
    }
    if bits & 8 != 0 {
        let level = *s.pick(&[
            TrustLevel::Trusted,
            TrustLevel::Guarded,
            TrustLevel::StepByStep,
        ]);
        p.app_rules.push(jarvis_proto::AppRule::new("com", level));
    }
    if bits & 0x30 == 0x30 {
        p.mode = jarvis_proto::PolicyMode::StepByStep;
    }
    p
}

/// Checks a decision: same answer twice, a question that fits, and nothing secret or
/// invisible in it.
pub fn check_decision(
    policy: &Policy,
    action: &Action,
    v: &CompactView,
    source: ScreenSource,
    typed: &[TypedText],
    owner: &[&str],
) -> Decision {
    let tree = shape(v);
    let decide = || {
        evaluate_sheeted(
            policy,
            action,
            &v.screen,
            None,
            source,
            Some(&tree),
            typed,
            owner,
            false,
            false,
            None,
        )
    };
    let d = decide();
    assert_eq!(
        format!("{d:?}"),
        format!("{:?}", decide()),
        "two answers for {action:?}"
    );
    if let Decision::Confirm(r) = &d {
        no_secret("a question", &r.summary);
        // Warnings and notes come on top (documented: past the bound only with notes).
        let n: usize = r
            .rows
            .iter()
            .filter(|r| {
                !matches!(
                    r.kind,
                    QuestionRowKind::Warning
                        | QuestionRowKind::Note
                        | QuestionRowKind::Insert
                        | QuestionRowKind::Flow
                )
            })
            .map(|r| r.text.chars().count())
            .sum();
        assert!(
            n <= MAX_SUMMARY_CHARS,
            "a question of {n} characters for {action:?}: {:#?}",
            r.rows
        );
        assert!(r.summary.chars().count() < 1_200, "{:#?}", r.rows);
        assert_eq!(
            r.summary,
            jarvis_proto::render_rows(&r.rows),
            "the rows are the question"
        );
        assert!(
            !r.summary
                .chars()
                .any(|c| jarvis_safety::is_invisible(c) || c == '\n'),
            "an invisible character in {:?}",
            r.summary
        );
    }
    d
}

/// Everything above on one screen.
pub fn run(screen: &Screen, s: &mut Src<'_>) {
    let v = compact_view(screen);
    check_view(screen, &v);
    check_twice(screen, &v);
    assert!(
        !screen_digest_input(screen)
            .windows(SECRET.len())
            .any(|w| w == SECRET.as_bytes()),
        "the digest's input holds a secure field's content"
    );
    let full = estimate_tokens(&render(&v.screen, u32::MAX));
    for budget in [0, 1, 40, full / 2, full, u32::MAX, u32::from(s.u16())] {
        check_render(&v, budget);
    }
    check_render(
        &CompactView {
            screen: redact_screen(&v.screen),
            ..v.clone()
        },
        full / 3,
    );
    check_taps(screen, &v);
    for e in &v.screen.elements {
        assert!(resolve(&v.screen, e.index).is_ok());
        assert!(find_by_fingerprint(&v.screen, e.fingerprint).is_some());
    }
    let _ = marks(&v.screen);
    let _ = diff(&v.screen, &v.screen);
    for source in [ScreenSource::Typed, ScreenSource::RunnerText] {
        let places = observed_places(
            screen,
            &v.screen,
            source,
            Some((&v.webviews, &v.ends, &v.sources)),
        );
        let _ = format!("{places:?}");
    }
    let _ = jarvis_safety::home_view(screen).map(|h| compact_view(&h));
    let _ = compact_view(&jarvis_safety::edit_menu_view(screen));
    let policy = policy(s);
    for _ in 0..3 {
        let a = action(s, &v.screen);
        let source = *s.pick(&[
            ScreenSource::Typed,
            ScreenSource::Typed,
            ScreenSource::RunnerText,
            ScreenSource::Incomplete,
        ]);
        let typed: Vec<TypedText> = v
            .screen
            .elements
            .iter()
            .filter(|e: &&Element| e.role.is_text_input())
            .take(usize::from(s.u8() & 3))
            .map(|e| TypedText {
                field: e.fingerprint,
                text: e.value.clone().unwrap_or_default(),
            })
            .collect();
        check_decision(&policy, &a, &v, source, &typed, &["hello"]);
    }
}

/// A tree built from the bytes.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    let screen = tree::screen(&mut s);
    run(&screen, &mut s);
}

/// Rounds every frame, so two readings of one JSON text compare equal.
fn whole_points(screen: &mut Screen) {
    let mut stack = vec![&mut screen.root];
    while let Some(n) = stack.pop() {
        let f = &mut n.frame;
        for v in [&mut f.x, &mut f.y, &mut f.width, &mut f.height] {
            // As text with nine digits: the same for doubles a unit apart, at any size, save
            // where the ninth digit turns; those few inputs are not worth a finer rule.
            *v = format!("{v:.8e}").parse().unwrap_or(0.0);
        }
        stack.extend(n.children.iter_mut());
    }
    screen.size.width = screen.size.width.round();
    screen.size.height = screen.size.height.round();
}

/// A tree as JSON text, as the recordings and the tools read one.
pub fn check_json(data: &[u8]) {
    let Ok(mut screen) = serde_json::from_slice::<Screen>(data) else {
        return;
    };
    // The core's own round trip: what it writes it reads back the same.
    let json = serde_json::to_string(&screen).expect("a screen that was read can be written");
    let mut back: Screen = serde_json::from_str(&json).expect("what was written can be read");
    // `serde_json` may read a double a unit in the last place off: whole points are compared.
    let mut before = screen.clone();
    whole_points(&mut before);
    whole_points(&mut back);
    assert_eq!(before, back, "a screen changes when it is stored");
    jarvis_proto::cut_tree(&mut screen.root);
    tree::hide_secrets(&mut screen.root);
    let named = [Some(&screen.app_bundle_id), screen.app_name.as_ref()];
    if named.into_iter().flatten().any(|t| t.contains(SECRET)) {
        return;
    }
    run(&screen, &mut Src::new(&data[data.len() / 2..]));
}
