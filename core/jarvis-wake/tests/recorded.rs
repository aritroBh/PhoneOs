//! The engine over recorded sound: what it hears, and that its arithmetic is that of the
//! network's own tools.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod support;

use jarvis_wake::Spotter;
use support::{hear, samples, seconds, NOT_SAID, SAID};

/// Where the three phrases of `said.wav` end (`tests/sound/scenes.json`).
const ENDS: [f64; 3] = [2.06, 6.21, 8.77];

#[test]
fn it_hears_the_phrase_near_far_and_in_noise() {
    let mut spotter = Spotter::hey_jarvis().unwrap();
    let found = hear(&mut spotter, &samples(SAID), 1_600);
    let at: Vec<f64> = found.iter().map(|d| seconds(d.at)).collect();
    assert_eq!(at.len(), ENDS.len(), "{at:?}");
    for (at, end) in at.iter().zip(ENDS) {
        // The recogniser is given what follows: a late report would cut the request.
        assert!((at - end).abs() < 0.4, "heard at {at}, said until {end}");
    }
    assert!(found
        .iter()
        .all(|d| d.score >= spotter.thresholds().default && d.score <= 1.0));
}

/// "Hey Travis", "the service", the name in a sentence, somebody reading. The first is so near
/// that the engine asks for a second witness: the recogniser, which has to write the name, and
/// "travis" is too far off for that (`LETTERS_OFF` in `jarvis-voice`). Nothing else is reported.
#[test]
fn it_is_never_sure_of_what_only_sounds_like_it() {
    let mut spotter = Spotter::hey_jarvis().unwrap();
    for threshold in [spotter.thresholds().default, 0.25] {
        spotter.reset();
        spotter.set_threshold(threshold);
        let found = hear(&mut spotter, &samples(NOT_SAID), 1_600);
        assert!(
            found
                .iter()
                .all(|d| !d.sure && (1.5..2.8).contains(&seconds(d.at))),
            "from {threshold} on: {found:?}"
        );
    }
}

#[test]
fn it_is_sure_from_the_strict_threshold_on() {
    let mut spotter = Spotter::hey_jarvis().unwrap();
    let t = spotter.thresholds();
    assert!(t.strict > t.default);
    // Every phrase of the recording is clear enough to be believed alone.
    let found = hear(&mut spotter, &samples(SAID), 1_600);
    assert!(
        found.iter().all(|d| d.sure && d.score >= t.strict),
        "{found:?}"
    );
}

/// The scores of `measure/reference.py`: the same weights run by the network's own exporter
/// and onnxruntime, one score per 80 ms.
#[test]
fn every_score_is_the_reference_s() {
    // The weights here are half precision, the reference's are not; that is nearly all of the
    // difference. Over the whole test set the largest was a little above this fixture's
    // (`measure/README.md`).
    const TOLERANCE: f32 = 0.004;
    for (name, sound, reference) in [
        ("said", SAID, include_str!("sound/said.txt")),
        ("not-said", NOT_SAID, include_str!("sound/not-said.txt")),
    ] {
        let mut spotter = Spotter::hey_jarvis().unwrap();
        spotter.set_gate(false);
        let mut scores = Vec::new();
        spotter.feed_scored(&samples(sound), |_, s| scores.push(s), |_| {});
        let reference: Vec<f32> = reference.lines().map(|l| l.parse().unwrap()).collect();
        assert_eq!(scores.len(), reference.len(), "{name}");
        for (step, (a, b)) in scores.iter().zip(&reference).enumerate() {
            assert!(
                (a - b).abs() <= TOLERANCE,
                "{name}, step {step}: {a} here, {b} there"
            );
        }
    }
}

/// What is quiet costs nothing, and the gate opens early enough for the first word.
#[test]
fn a_quiet_room_costs_nothing_and_the_phrase_after_it_is_heard() {
    let mut spotter = Spotter::hey_jarvis().unwrap();
    let sound = samples(SAID);
    // The first 1.4 s are the empty room: ten minutes of it.
    let room = &sound[..22_400];
    for _ in 0..430 {
        assert!(hear(&mut spotter, room, 1_600).is_empty());
    }
    let quiet = spotter.work();
    let share = quiet.steps as f64 * 1_280.0 / quiet.heard as f64;
    assert!(share < 0.02, "computed {share} of ten quiet minutes");
    assert_eq!(hear(&mut spotter, &sound, 1_600).len(), 3);
}
