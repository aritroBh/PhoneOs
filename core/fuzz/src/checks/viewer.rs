//! The Live view: timelines and deltas as raw bytes from the other side, and the replay
//! and drawing code on whatever was accepted.

use jarvis_viewer::delta::{peek, DeltaClass};
use jarvis_viewer::{
    Applied, DeltaDecoder, LiveView, ReducerConfig, ReplayAction, Speed, ViewerSize,
    ViewerTimeline, MAX_ELEMENTS, MAX_SCREENS, MAX_STEPS, MAX_WIRE_TEXT,
};
use serde_json::{json, Value};

use crate::bytes::Src;
use crate::text::text;

/// What every accepted timeline keeps to.
fn bounds(t: &ViewerTimeline) {
    assert!(t.steps.len() <= MAX_STEPS, "{} steps", t.steps.len());
    assert!(
        t.screens.len() <= MAX_SCREENS,
        "{} screens",
        t.screens.len()
    );
    for s in &t.screens {
        assert!(s.elements.len() <= MAX_ELEMENTS);
        for e in &s.elements {
            assert!(e
                .label
                .as_ref()
                .is_none_or(|l| l.chars().count() <= MAX_WIRE_TEXT));
        }
    }
    for s in &t.steps {
        assert!(s.caption.chars().count() <= MAX_WIRE_TEXT);
    }
}

/// Plays, scrubs and draws `live` at odd times and sizes.
fn play(s: &mut Src<'_>, live: &mut LiveView) {
    let mut now = 0.0f64;
    for _ in 0..12 {
        let a = match s.below(9) {
            0 => ReplayAction::StepBack,
            1 => ReplayAction::StepForward,
            2 => ReplayAction::ScrubTo(s.u32()),
            3 => ReplayAction::ScrubFraction(f64::from_bits(s.u64())),
            4 => ReplayAction::ScrubFraction(f64::from(s.u8()) / 200.0),
            5 => *s.pick(&[
                ReplayAction::TogglePlay,
                ReplayAction::NextSpeed,
                ReplayAction::Reset,
            ]),
            6 => ReplayAction::SetSpeed(*s.pick(&[Speed::Normal, Speed::Double])),
            _ => ReplayAction::GoLive,
        };
        live.control(a, now, s.chance(30));
        now += match s.below(5) {
            0 => -1e6,
            1 => 1e300,
            2 => f64::NAN,
            _ => f64::from(s.u16()),
        };
        let view = ViewerSize::new(f64::from(s.u16()), f64::from(s.u16()));
        let frame = live.frame(now, s.chance(30));
        let geometry = frame.in_view(view);
        let _ = format!("{geometry:?}");
        let _ = frame.scene.accessibility_value();
        let _ = live.position_text();
    }
}

/// An activity, known or not.
fn activity(s: &mut Src<'_>) -> Value {
    let kind = *s.pick(&[
        "idle",
        "looking",
        "thinking",
        "acting",
        "using_tool",
        "waiting_for_approval",
        "waiting_for_answer",
        "locked",
        "finished",
        "newer",
    ]);
    json!({"kind": kind, "text": text(s), "outcome": *s.pick(&[
        "success", "failed", "cancelled", "blocked", "interrupted", "newer",
    ])})
}

/// A place or a size as a peer may send it: mostly on the screen.
fn number(s: &mut Src<'_>) -> f64 {
    match s.below(12) {
        0 => -f64::from(s.u16()),
        1 => 1e300,
        2 => f64::MIN_POSITIVE,
        _ => f64::from(s.u16()) / 100.0,
    }
}

fn rect(s: &mut Src<'_>) -> Value {
    json!({"x": number(s), "y": number(s), "width": number(s), "height": number(s)})
}

fn element(s: &mut Src<'_>) -> Value {
    json!({"frame": rect(s), "role": *s.pick(&["Button", "SecureTextField", "x"]),
           "kind": *s.pick(&["control", "input", "text", "image", "container", "alert", "keyboard", "newer"]),
           "label": s.chance(80).then(|| text(s)), "secure": s.chance(20), "depth": s.u8()})
}

fn screen(s: &mut Src<'_>, id: u32) -> Value {
    let elements: Vec<Value> = (0..s.below(6)).map(|_| element(s)).collect();
    json!({"id": id, "size": {"width": number(s), "height": number(s)}, "app_name": text(s),
           "bundle_id": text(s), "source": *s.pick(&["tree", "tree", "runner_text", "locked", "newer"]),
           "elements": elements, "elements_truncated": s.chance(20),
           "frame_key": s.chance(20).then(|| json!({"task_id": text(s), "observation": s.u8()})),
           "focused_input_secure": s.chance(20).then(|| s.chance(50))})
}

fn gesture(s: &mut Src<'_>) -> Value {
    let point = |s: &mut Src<'_>| json!({"x": number(s), "y": number(s)});
    match s.below(9) {
        0 | 1 => json!({"kind": "tap", "point": point(s)}),
        2 => json!({"kind": "long_press", "point": point(s), "duration_ms": s.u16()}),
        3 => json!({"kind": "swipe", "from": point(s), "to": point(s), "duration_ms": s.u16()}),
        4 => json!({"kind": "type", "text": s.chance(80).then(|| text(s))}),
        5 => json!({"kind": "key", "key": text(s)}),
        6 => json!({"kind": "launch", "app": text(s)}),
        7 => json!({"kind": "wait", "ms": s.u32()}),
        _ => json!({"kind": text(s)}),
    }
}

fn step(s: &mut Src<'_>, number: u32) -> Value {
    json!({"number": number, "core_step": s.chance(50).then(|| s.u8()),
           "screen_id": s.chance(90).then(|| s.u8() % 4 + 1), "gesture": gesture(s),
           "target": s.chance(40).then(|| element(s)), "caption": text(s),
           "state": {"kind": *s.pick(&["running", "done", "failed", "stopped", "newer"]), "error": text(s)}})
}

/// A delta of a known kind with values from the bytes. `next` is the number the next step
/// of an honest phone has.
pub(super) fn delta(s: &mut Src<'_>, gen: u64, seq: u64, next: &mut u32) -> Value {
    let id = |s: &mut Src<'_>| u32::from(s.u8() % 4) + 1;
    // The number of a step the stream has already sent, or of one it has not.
    let old = |s: &mut Src<'_>, next: u32| next.saturating_sub(u32::from(s.u8() % 4));
    let mut d = match s.below(12) {
        0 => {
            *next = 1 + u32::from(s.u8() % 3);
            json!({"kind": "reset", "task_id": text(s), "dropped_steps": *next - 1,
                   "current_screen_id": s.chance(60).then(|| id(s)), "activity": activity(s)})
        }
        1 => {
            let steps: Vec<Value> = (0..s.below(4))
                .map(|_| {
                    *next = next.saturating_add(1);
                    step(s, *next - 1)
                })
                .collect();
            json!({"kind": "snapshot_steps", "steps": steps})
        }
        2..=5 => {
            let n = if s.chance(90) { *next } else { s.u32() };
            *next = n.saturating_add(1);
            json!({"kind": "step_added", "step": step(s, n)})
        }
        6 => json!({"kind": "step_changed", "number": old(s, *next),
                    "state": {"kind": *s.pick(&["done", "failed", "stopped"]), "error": text(s)},
                    "caption": text(s), "gesture": gesture(s)}),
        7 => json!({"kind": "steps_dropped", "dropped_steps": old(s, *next)}),
        8 => json!({"kind": "current_screen", "screen_id": id(s)}),
        9 | 10 => {
            let id = id(s);
            json!({"kind": "screen", "screen": screen(s, id)})
        }
        _ => json!({"kind": "activity", "activity": activity(s)}),
    };
    d["v"] = json!(if s.chance(2) { 9 } else { 1 });
    d["gen"] = json!(gen);
    d["seq"] = json!(seq);
    d
}

/// A timeline and a stream of deltas from the other side.
pub fn check(data: &[u8]) {
    let mut s = Src::new(data);
    if s.u8() & 3 == 0 {
        let bytes = s.rest();
        if let Ok(t) = ViewerTimeline::decode(bytes) {
            bounds(&t);
            let once = t.encode();
            let back = ViewerTimeline::decode(&once).expect("what was encoded decodes");
            assert_eq!(back.encode(), once, "a timeline's encoding is stable");
            let mut live = LiveView::from_timeline(t, ReducerConfig::default());
            play(&mut Src::new(&bytes[bytes.len() / 2..]), &mut live);
        }
        return;
    }
    let mut live = LiveView::default();
    let mut decoder = DeltaDecoder::new();
    let mut timeline = ViewerTimeline::default();
    let (mut gen, mut seq) = (1u64, 0u64);
    let mut next = 1u32;
    // A snapshot was asked for and has not begun yet.
    let mut asked = false;
    for _ in 0..24 {
        if s.done() {
            break;
        }
        match s.below(12) {
            0 => gen = gen.wrapping_add(u64::from(s.u8() & 3)),
            1 => seq = s.u64(),
            2 | 3 => {}
            _ => seq = seq.wrapping_add(1),
        }
        let mut bytes = delta(&mut s, gen, seq, &mut next).to_string().into_bytes();
        if s.chance(8) && !bytes.is_empty() {
            let i = usize::from(s.u16()) % bytes.len();
            bytes[i] = s.u8();
        }
        // A reset begins the snapshot that was asked for, even one that then cannot be used.
        if peek(&bytes).is_ok_and(|h| h.class == DeltaClass::Reset) {
            asked = false;
        }
        let a = decoder.apply(&mut timeline, &bytes);
        if matches!(a, Applied::NeedsResync(_)) {
            assert!(!asked, "a resync is asked for once");
            asked = true;
        }
        bounds(&timeline);
        live.apply_delta(&bytes);
        bounds(live.timeline());
        assert_eq!(
            live.timeline().encode(),
            timeline.encode(),
            "two decoders of one stream differ"
        );
    }
    play(&mut s, &mut live);
}
