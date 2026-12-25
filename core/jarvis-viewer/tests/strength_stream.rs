//! Lines no test noticed when they were broken (docs/TEST-STRENGTH.md), in the live view's
//! stream to a paired device: what the phone sends while a run goes on, what a device that
//! joins gets first, and what a device refuses.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use jarvis_viewer::delta::{
    peek, wire_screen, Admit, DeltaBody, DeltaClass, DeltaHeader, StepChange, StreamCursor,
};
use jarvis_viewer::wire::{ElementKind, ScreenSource, MAX_WIRE_TEXT};
use jarvis_viewer::{
    Activity, Applied, Change, DeltaDecoder, DeltaEncoder, Gesture, LiveView, ReducerConfig,
    ReplayAction, ResyncReason, StepState, ViewerDelta, ViewerElement, ViewerPoint, ViewerRect,
    ViewerScreen, ViewerSize, ViewerStep, ViewerTimeline, MAX_DELTA_BYTES, MAX_ELEMENTS,
    MAX_SNAPSHOT_BYTES, MAX_STEPS, SNAPSHOT_STEPS,
};

fn element(kind: ElementKind, width: f64, height: f64, label: &str) -> ViewerElement {
    ViewerElement {
        frame: ViewerRect::new(0.0, 0.0, width, height),
        role: "Button".into(),
        kind,
        label: Some(label.into()),
        secure: false,
        depth: 0,
    }
}

fn step(number: u32) -> ViewerStep {
    ViewerStep {
        number,
        core_step: None,
        screen_id: None,
        gesture: Gesture::Tap(ViewerPoint::new(1.0, 1.0)),
        target: None,
        caption: "Tap".into(),
        state: StepState::Running,
    }
}

fn screen(id: u32) -> ViewerScreen {
    ViewerScreen {
        id,
        size: ViewerSize::new(393.0, 852.0),
        app_name: Some(format!("App {id}")),
        bundle_id: "com.example.shop".into(),
        source: ScreenSource::Tree,
        elements: vec![],
        elements_truncated: false,
        frame_key: None,
        focused_input_secure: None,
        withheld: false,
    }
}

/// `n` parts small enough that a screen of the most there may be fits into one piece.
fn small(n: usize) -> Vec<ViewerElement> {
    let part = ViewerElement {
        label: None,
        ..element(ElementKind::Control, 9.0, 9.0, "")
    };
    vec![part; n]
}

/// Steps 3 and 4 of a run whose first two are gone, on screen 5.
fn timeline() -> ViewerTimeline {
    ViewerTimeline {
        task_id: "t".into(),
        steps: vec![step(3), step(4)],
        dropped_steps: 2,
        screens: vec![screen(5)],
        current_screen_id: Some(5),
        activity: Activity::Looking,
    }
}

/// The phone, a device that watches from the start, and the bytes between them.
#[derive(Default)]
struct Line {
    phone: DeltaEncoder,
    device: DeltaDecoder,
    shown: ViewerTimeline,
}

impl Line {
    /// The run stands like this now: the kinds of what the phone sends. The device shows the
    /// same afterwards.
    fn now(&mut self, run: u64, t: &ViewerTimeline) -> Vec<String> {
        let sent = self.phone.feed(run, t);
        for delta in &sent {
            let applied = self.device.apply(&mut self.shown, &delta.encode());
            assert!(!matches!(applied, Applied::NeedsResync(_)), "{delta:?}");
        }
        assert_eq!(json(&self.shown), json(t));
        sent.iter().map(|d| d.body.kind().to_owned()).collect()
    }

    /// What a device that joins now is shown.
    fn joined(&self) -> ViewerTimeline {
        let (mut device, mut shown) = (DeltaDecoder::new(), ViewerTimeline::default());
        for delta in self.phone.snapshot() {
            let applied = device.apply(&mut shown, &delta.encode());
            assert!(matches!(applied, Applied::Changed(_)), "{delta:?}");
        }
        shown
    }
}

fn json(t: &ViewerTimeline) -> String {
    String::from_utf8(t.encode()).unwrap()
}

/// While a run goes on the phone sends what is new and nothing else, and whichever part of a
/// step changed, the device shows the step as the phone does.
#[test]
fn only_what_changed_is_sent_and_nothing_is_missed() {
    let mut line = Line::default();
    let mut t = timeline();
    // A place that is no number: it is the same place at the next look.
    t.steps[0].gesture = Gesture::Tap(ViewerPoint::new(f64::NAN, 1.0));
    t.steps[0].target = Some(element(ElementKind::Control, f64::NAN, 1.0, "Buy"));
    assert_eq!(line.now(1, &t)[0], "reset");
    assert!(line.now(1, &t).is_empty(), "nothing is new");

    type Put = fn(&mut ViewerStep);
    let changes: [(&str, Put); 9] = [
        ("step_changed", |s| s.caption = "Tap Buy".into()),
        ("step_changed", |s| s.state = StepState::Done),
        ("step_changed", |s| {
            s.gesture = Gesture::Key("Return".into())
        }),
        ("step_changed", |s| {
            s.target = Some(element(ElementKind::Control, 90.0, 44.0, "Buy"))
        }),
        ("step_changed", |s| {
            s.target = Some(element(ElementKind::Control, 90.0, 44.0, "Sell"))
        }),
        ("step_changed", |s| s.core_step = Some(7)),
        // Something that is gone, or another screen: the whole step is sent anew.
        ("step_replaced", |s| s.core_step = None),
        ("step_replaced", |s| s.target = None),
        ("step_replaced", |s| s.screen_id = Some(5)),
    ];
    for (i, (kind, put)) in changes.into_iter().enumerate() {
        put(&mut t.steps[1]);
        assert_eq!(line.now(1, &t), [kind], "change {i}");
    }
    // A new caption takes neither the place nor the target of the step with it.
    t.steps[1].target = Some(element(ElementKind::Control, 90.0, 44.0, "Buy"));
    line.now(1, &t);
    t.steps[1].caption = "Tapped".into();
    let sent = line.phone.feed(1, &t);
    let bytes = String::from_utf8(sent[0].encode()).unwrap();
    assert!(bytes.contains("Tapped"), "{bytes}");
    assert!(
        !bytes.contains("gesture") && !bytes.contains("target"),
        "{bytes}"
    );
}

/// A run that cannot be the one before begins anew on the device. A step more, or old steps
/// that are dropped, are no reason for that.
#[test]
fn another_run_begins_anew_on_the_device() {
    type Put = fn(&mut ViewerTimeline);
    let next: [(&str, bool, Put); 6] = [
        ("one step more", false, |t| t.steps.push(step(5))),
        ("an old step is dropped", false, |t| {
            t.steps.remove(0);
            t.dropped_steps = 3;
        }),
        ("another task", true, |t| t.task_id = "u".into()),
        ("steps that were dropped", true, |t| {
            t.steps.insert(0, step(2));
            t.dropped_steps = 1;
        }),
        ("fewer steps", true, |t| t.steps.truncate(1)),
        ("an earlier screen", true, |t| {
            t.screens = vec![screen(4)];
            t.current_screen_id = Some(4);
        }),
    ];
    for (what, anew, put) in next {
        let mut line = Line::default();
        let mut t = timeline();
        line.now(1, &t);
        put(&mut t);
        let sent = line.now(1, &t);
        assert_eq!(sent[0] == "reset", anew, "{what}: {sent:?}");
        if !anew {
            let dropped = sent.iter().any(|k| k == "steps_dropped");
            assert_eq!(dropped, t.dropped_steps == 3, "{what}: {sent:?}");
        }
    }
    let mut line = Line::default();
    line.now(1, &timeline());
    assert_eq!(line.now(2, &timeline())[0], "reset", "the next run");
}

/// Two screens came between two looks of the phone at its view. A device that joins now sees
/// the one in front, not the one before it.
#[test]
fn a_device_that_joins_sees_the_screen_in_front() {
    let mut line = Line::default();
    let mut t = timeline();
    t.steps[1].screen_id = Some(6);
    t.screens = vec![screen(5), screen(6), screen(7)];
    t.steps[0].screen_id = Some(5);
    t.current_screen_id = Some(7);
    line.now(1, &t);
    let front = |t: &ViewerTimeline| t.current_screen().unwrap().app_name.clone();
    assert_eq!(front(&line.joined()).as_deref(), Some("App 7"));
    // One step's screen in front again: the last one of several is not it.
    t.steps.push(ViewerStep {
        screen_id: Some(9),
        ..step(5)
    });
    t.screens = [5, 6, 8, 9].map(screen).to_vec();
    t.current_screen_id = Some(8);
    line.now(1, &t);
    assert_eq!(front(&line.joined()).as_deref(), Some("App 8"));
}

/// A device that joins gets the newest hundred steps, in as few pieces as they fit into, none
/// larger than one may be. When they are too much together the oldest of them stay out.
#[test]
fn a_device_that_joins_gets_the_newest_steps_that_fit() {
    let run = |caption: &str, label: &str, state: &str| {
        let mut t = timeline();
        t.steps = (3..150)
            .map(|n| ViewerStep {
                target: Some(element(ElementKind::Control, 90.0, 44.0, label)),
                caption: caption.into(),
                state: StepState::Failed(state.into()),
                ..step(n)
            })
            .collect();
        let mut line = Line::default();
        line.now(1, &t);
        let sent = line.phone.snapshot();
        let sizes: Vec<usize> = sent.iter().map(|d| d.encode().len()).collect();
        assert!(sizes.iter().all(|s| *s <= MAX_DELTA_BYTES), "{sizes:?}");
        assert!(sizes.iter().sum::<usize>() <= MAX_SNAPSHOT_BYTES);
        let shown = line.joined();
        assert_eq!(shown.steps.last(), t.steps.last());
        assert_eq!(
            shown.steps[..],
            t.steps[t.steps.len() - shown.steps.len()..]
        );
        let pieces = sent.iter().filter(|d| d.body.kind() == "snapshot_steps");
        (shown.steps.len(), pieces.count())
    };
    let words = |n: usize| "x".repeat(n);
    assert_eq!(run("Tap", "Buy", "no"), (SNAPSHOT_STEPS, 1));
    // Around the size at which a piece is just full.
    for n in (0..MAX_WIRE_TEXT).step_by(5) {
        let (steps, pieces) = run(&words(n), &words(200), &words(100));
        assert!(steps == SNAPSHOT_STEPS && (1..=2).contains(&pieces), "{n}");
    }
    // Four bytes for each character: some five thousand bytes for a step.
    let large = "\u{1f600}".repeat(MAX_WIRE_TEXT);
    let (steps, _) = run(&large, &large, &large);
    assert!((40..SNAPSHOT_STEPS).contains(&steps), "{steps}");
}

/// Of a screen too large for one piece the alert, the fields and the controls stay, and of
/// the pictures the larger ones; what is left out is said.
#[test]
fn of_a_screen_too_large_the_parts_that_matter_stay() {
    use ElementKind::{Alert, Control, Image, Input};
    let long = "\u{20ac}".repeat(MAX_WIRE_TEXT);
    let sent = |elements: Vec<ViewerElement>, cut: bool| {
        let whole = ViewerScreen {
            elements,
            elements_truncated: cut,
            ..screen(1)
        };
        let sent = wire_screen(&whole);
        let bytes = ViewerDelta {
            generation: 1,
            seq: 1,
            body: DeltaBody::Screen(sent.clone()),
        };
        assert!(bytes.encode().len() <= MAX_DELTA_BYTES);
        sent
    };
    let control = || element(Control, 50.0, 50.0, &long);
    let fit = sent(vec![control(); MAX_ELEMENTS], false);
    assert!(fit.elements_truncated);
    let fit = fit.elements.len();
    assert!((20..MAX_ELEMENTS / 2).contains(&fit), "{fit}");

    // Room for one picture: the one that covers most, not the longest or the widest one.
    let mut full = vec![control(); fit - 1];
    for (w, h) in [(4.0, 90.0), (40.0, 40.0), (60.0, 10.0)] {
        full.push(element(Image, w, h, &long));
    }
    let kept = sent(full, false).elements;
    let pictures: Vec<_> = kept.iter().filter(|e| e.kind == Image).collect();
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].frame.width, 40.0);

    // A small alert and a small field behind many controls.
    let mut full = vec![control(); fit];
    full.extend([
        element(Alert, 9.0, 9.0, &long),
        element(Input, 9.0, 9.0, &long),
    ]);
    let kept = sent(full, false).elements;
    assert_eq!(kept.len(), fit);
    for kind in [Alert, Input] {
        assert!(kept.iter().any(|e| e.kind == kind), "{kind:?}");
    }

    // Whole ones are not said to be cut, however many small parts they have.
    let cut = |n: usize, already: bool| sent(small(n), already).elements_truncated;
    assert!(!cut(3, false) && cut(3, true));
    let most = MAX_ELEMENTS;
    assert_eq!(sent(small(most), false).elements.len(), most);
    assert!(!cut(most, false) && cut(most + 1, false));
}

/// What a device does with each piece after a good beginning (steps 3 and 4, screen 5 in
/// front): takes it and says what changed, passes over what is of no use to it, or asks for
/// a new beginning. The phone at the other end may be anyone's.
#[test]
fn a_device_takes_only_what_fits() {
    let changed = |steps: bool, screens: bool, activity: bool| {
        Applied::Changed(Change {
            steps,
            screens,
            activity,
            ..Change::default()
        })
    };
    let (steps, screens) = (changed(true, false, false), changed(false, true, false));
    let refused = Applied::NeedsResync(ResyncReason::Invalid);
    let long = || "x".repeat(MAX_WIRE_TEXT + 1);
    let said = |number: u32, caption: String| ViewerStep {
        caption,
        ..step(number)
    };
    let only = |number: u32, caption: String| {
        DeltaBody::StepChanged(StepChange {
            number,
            core_step: None,
            gesture: None,
            target: None,
            caption: Some(caption),
            state: None,
        })
    };
    let parts = |n: usize| ViewerScreen {
        elements: small(n),
        ..screen(5)
    };
    let named = ViewerScreen {
        app_name: Some(long()),
        ..screen(5)
    };
    let reset = |task_id: String| DeltaBody::Reset {
        task_id,
        dropped_steps: 0,
        current_screen_id: None,
        screen_size: None,
        activity: Activity::Idle,
    };
    use DeltaBody as B;
    let cases = [
        ("the next step", B::StepAdded(step(5)), steps),
        ("a step left out", B::StepAdded(step(6)), refused),
        ("a long caption", B::StepAdded(said(5, long())), refused),
        (
            "a step anew",
            B::StepReplaced(said(4, "Done".into())),
            steps,
        ),
        ("a long one anew", B::StepReplaced(said(4, long())), refused),
        (
            "a dropped one anew",
            B::StepReplaced(step(2)),
            Applied::Unchanged,
        ),
        ("one to come anew", B::StepReplaced(step(9)), refused),
        ("a caption", only(4, "Done".into()), steps),
        ("a caption too long", only(4, long()), refused),
        (
            "a dropped one's",
            only(2, "Done".into()),
            Applied::Unchanged,
        ),
        ("one to come", only(9, "Done".into()), refused),
        (
            "the largest screen",
            B::Screen(parts(MAX_ELEMENTS)),
            screens,
        ),
        ("a larger one", B::Screen(parts(MAX_ELEMENTS + 1)), refused),
        ("a long name", B::Screen(named), refused),
        ("a step's screen", B::Screen(screen(8)), screens),
        ("nobody's screen", B::Screen(screen(7)), Applied::Unchanged),
        ("a step dropped", B::StepsDropped(3), steps),
        ("none dropped", B::StepsDropped(2), Applied::Unchanged),
        ("no screen", B::CurrentScreen(None), screens),
        (
            "the same screen",
            B::CurrentScreen(Some(5)),
            Applied::Unchanged,
        ),
        (
            "what it does",
            B::Activity(Activity::Looking),
            changed(false, false, true),
        ),
        ("the same", B::Activity(Activity::Idle), Applied::Unchanged),
        (
            "a long tool",
            B::Activity(Activity::UsingTool(long())),
            refused,
        ),
        (
            "a new beginning",
            reset("u".into()),
            changed(true, true, true),
        ),
        ("a long task", reset(long()), refused),
    ];
    for (what, body, expected) in cases {
        let (mut device, mut t) = (DeltaDecoder::new(), ViewerTimeline::default());
        let mut seq = 1;
        let mut gets = |body: DeltaBody| {
            // A screen comes beside the others and takes no number of its own.
            seq += u64::from(!matches!(
                body,
                DeltaBody::Reset { .. } | DeltaBody::Screen(_) | DeltaBody::SnapshotSteps(_)
            ));
            let delta = ViewerDelta {
                generation: 1,
                seq,
                body,
            };
            device.apply(&mut t, &delta.encode())
        };
        gets(DeltaBody::Reset {
            task_id: "t".into(),
            dropped_steps: 2,
            current_screen_id: Some(5),
            screen_size: None,
            activity: Activity::Idle,
        });
        let eighth = ViewerStep {
            screen_id: Some(8),
            ..step(4)
        };
        assert_eq!(gets(DeltaBody::SnapshotSteps(vec![step(3), eighth])), steps);
        assert_eq!(gets(body), expected, "{what}");
    }
}

/// A device holds two hundred steps: the oldest goes when one more comes, with its screen.
#[test]
fn a_device_holds_only_the_last_steps() {
    let (mut device, mut t) = (DeltaDecoder::new(), ViewerTimeline::default());
    let begin = |device: &mut DeltaDecoder, t: &mut ViewerTimeline, n: usize| {
        let numbers = 1..=u32::try_from(n).unwrap();
        let steps = numbers.map(|n| ViewerStep {
            screen_id: Some(n),
            ..step(n)
        });
        let reset = DeltaBody::Reset {
            task_id: "t".into(),
            dropped_steps: 0,
            current_screen_id: None,
            screen_size: None,
            activity: Activity::Idle,
        };
        let mut last = Applied::Unchanged;
        for body in [reset, DeltaBody::SnapshotSteps(steps.collect())] {
            let delta = ViewerDelta {
                generation: 1,
                seq: 1,
                body,
            };
            last = device.apply_delta(t, delta);
        }
        last
    };
    let invalid = Applied::NeedsResync(ResyncReason::Invalid);
    assert_eq!(begin(&mut device, &mut t, MAX_STEPS + 1), invalid);
    begin(&mut device, &mut t, MAX_STEPS);
    assert_eq!((t.steps.len(), t.dropped_steps), (MAX_STEPS, 0));
    let mut gets = |seq: u64, body: DeltaBody| {
        let delta = ViewerDelta {
            generation: 1,
            seq,
            body,
        };
        device.apply_delta(&mut t, delta)
    };
    for id in 1..=2 {
        gets(1, DeltaBody::Screen(screen(id)));
    }
    let next = u32::try_from(MAX_STEPS).unwrap() + 1;
    let Applied::Changed(change) = gets(2, DeltaBody::StepAdded(step(next))) else {
        panic!("taken")
    };
    assert!(change.steps && change.screens, "a screen went with it");
    assert_eq!((t.steps.len(), t.dropped_steps), (MAX_STEPS, 1));
    assert_eq!(t.screens.iter().map(|s| s.id).collect::<Vec<_>>(), [2]);
}

/// Where a stream stands: what may come next, what is passed over, and what means that
/// something was lost.
#[test]
fn a_stream_goes_on_only_where_it_stopped() {
    use DeltaClass::{Advancing, Reset, Side, SnapshotSteps, Unknown};
    let mut cursor = StreamCursor::new();
    let mut at = |seq: u64, class: DeltaClass| {
        let took = cursor.admit(&DeltaHeader {
            generation: 3,
            seq,
            class,
        });
        (took, cursor.position())
    };
    let gap = Admit::Resync(ResyncReason::Gap);
    assert_eq!(at(5, Reset), (Admit::Apply, Some((3, 5))));
    assert_eq!(at(5, SnapshotSteps), (Admit::Apply, Some((3, 5))));
    assert_eq!(at(6, Advancing), (Admit::Apply, Some((3, 6))));
    assert_eq!(at(4, Side), (Admit::Apply, Some((3, 6))));
    // A kind a newer phone sends: passed over, and it counts when it is the next one.
    assert_eq!(at(3, Unknown), (Admit::Skip, Some((3, 6))));
    assert_eq!(at(7, Unknown), (Admit::Skip, Some((3, 7))));
    for (seq, class) in [(9, Advancing), (8, Side), (9, Unknown), (6, SnapshotSteps)] {
        at(6, Reset);
        at(7, Advancing);
        assert_eq!(at(seq, class).0, gap, "{class:?} {seq}");
    }
    // Steps of a snapshot come right after its beginning, not later.
    at(6, Reset);
    at(7, Advancing);
    assert_eq!(at(7, SnapshotSteps).0, gap);
}

/// A piece of exactly the largest size is read, one byte more is refused unread.
#[test]
fn a_piece_may_be_exactly_the_limit() {
    let reset = r#"{"gen":1,"seq":1,"kind":"reset","task_id":"t"}"#;
    let read = |len: usize| {
        let bytes = format!("{reset}{}", " ".repeat(len - reset.len())).into_bytes();
        assert_eq!(peek(&bytes).is_ok(), ViewerDelta::decode(&bytes).is_ok());
        peek(&bytes).is_ok()
    };
    assert!(read(MAX_DELTA_BYTES) && !read(MAX_DELTA_BYTES + 1));
}

/// Every kind of part, of state and of activity reads back as what it was; a timeline of a
/// newer version is refused.
#[test]
fn a_timeline_reads_back_as_it_was() {
    use ElementKind::{Alert, Container, Control, Image, Input, Keyboard, Text};
    let kinds = [Alert, Container, Control, Image, Input, Keyboard, Text];
    let mut t = timeline();
    t.screens[0].elements = kinds.map(|k| element(k, 9.0, 9.0, "a")).to_vec();
    let states = [
        StepState::Running,
        StepState::Done,
        StepState::Failed("no".into()),
        StepState::Stopped,
    ];
    let numbers = 3..;
    t.steps = numbers
        .zip(states)
        .map(|(n, state)| ViewerStep { state, ..step(n) })
        .collect();
    for activity in [
        Activity::Idle,
        Activity::Thinking,
        Activity::Acting,
        Activity::UsingTool("clock".into()),
        Activity::WaitingForApproval("Payment".into()),
        Activity::WaitingForAnswer,
        Activity::Locked,
    ] {
        t.activity = activity;
        assert_eq!(ViewerTimeline::decode(&t.encode()).unwrap(), t);
        assert_eq!(
            serde_json::from_slice::<ViewerTimeline>(&t.encode()).unwrap(),
            t
        );
    }
    let newer = json(&t).replace("\"version\":1", "\"version\":2");
    assert!(ViewerTimeline::decode(newer.as_bytes()).is_err());
}

/// Somebody looks back at the first step on a device while the run goes on: the view stays
/// there until a new run begins. It tells when there is something new to draw, and when what
/// arrives can no longer be read.
#[test]
fn looking_back_is_not_interrupted_by_the_run() {
    let mut phone = DeltaEncoder::new();
    let mut view = LiveView::new(ReducerConfig {
        max_steps: 200,
        frames_enabled: false,
        known_apps: vec![],
        own_apps: vec![],
        rules: jarvis_proto::Policy::default(),
    });
    let mut arrives = |view: &mut LiveView, run: u64, t: &ViewerTimeline| {
        let before = view.generation();
        let sent = phone.feed(run, t);
        for delta in &sent {
            view.apply_delta(&delta.encode());
        }
        view.frame(1_000.0, true);
        (sent.len(), view.generation() - before)
    };
    let mut t = timeline();
    arrives(&mut view, 1, &t);
    view.control(ReplayAction::StepBack, 1_000.0, true);
    assert_eq!(view.replay().current(), Some(3));

    t.activity = Activity::Thinking;
    assert_eq!(arrives(&mut view, 1, &t), (1, 1));
    t.steps.push(step(5));
    t.steps[1].screen_id = Some(6);
    t.screens = vec![screen(6)];
    t.current_screen_id = Some(6);
    let (sent, drawn) = arrives(&mut view, 1, &t);
    assert_eq!(drawn, u64::try_from(sent).unwrap());
    assert_eq!(arrives(&mut view, 1, &t), (0, 0), "nothing new");
    assert_eq!(view.replay().current(), Some(3), "still looking back");
    arrives(&mut view, 2, &t);
    assert_eq!(view.replay().current(), Some(5), "a new run is followed");

    assert!(!view.needs_resync());
    view.apply_delta(b"{");
    assert!(view.needs_resync());
}
