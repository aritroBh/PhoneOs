//! Whatever it is given, the engine neither panics nor changes its mind.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod support;

use jarvis_wake::{ModelError, Spotter};
use support::{hear, samples, Rng, NOT_SAID, SAID};

const MODEL: &[u8] = include_bytes!("../model/hey-jarvis.wake");

#[test]
fn the_same_sound_gives_the_same_detections_however_it_is_cut() {
    let sound = samples(SAID);
    let mut spotter = Spotter::hey_jarvis().unwrap();
    let whole = hear(&mut spotter, &sound, sound.len());
    assert_eq!(whole.len(), 3);
    for piece in [1, 7, 159, 160, 161, 1_024, 1_279, 1_281, 4_800, 16_000] {
        spotter.reset();
        assert_eq!(
            hear(&mut spotter, &sound, piece),
            whole,
            "pieces of {piece}"
        );
    }
    let mut rng = Rng(3);
    for _ in 0..5 {
        spotter.reset();
        let (mut at, mut found) = (0, Vec::new());
        while at < sound.len() {
            let next = (at + rng.below(3_000) as usize).min(sound.len());
            spotter.feed(&sound[at..next], |d| found.push(d));
            at = next;
        }
        assert_eq!(found, whole);
    }
}

#[test]
fn a_reset_forgets_everything() {
    let (said, other) = (samples(SAID), samples(NOT_SAID));
    let mut fresh = Spotter::hey_jarvis().unwrap();
    let whole = hear(&mut fresh, &said, 1_600);
    let mut used = Spotter::hey_jarvis().unwrap();
    hear(&mut used, &other[..100_123], 1_600);
    // In the middle of the phrase, a piece half filled, just after a detection.
    hear(&mut used, &said[..33_333], 1_600);
    used.reset();
    assert_eq!(hear(&mut used, &said, 1_600), whole);
}

/// What is heard is told at once, also when the gate closes while the engine waits to see
/// whether the score goes on rising.
#[test]
fn a_detection_is_never_told_late() {
    // Three steps it waits, the step that is being filled, and the half second before a sound
    // that it hears again when the gate opens.
    const LATE: u64 = 4 * 1_280 + 8_000;
    let said = samples(SAID);
    let quiet = [0.0; 48_000];
    let mut spotter = Spotter::hey_jarvis().unwrap();
    // Everything counts as the phrase, so that one is often on its way when the gate closes.
    spotter.set_threshold(0.0);
    let (mut heard, mut told) = (0, 0);
    for round in 0..20 {
        for sound in [&said[..16_000 + round * 1_600], &quiet[..]] {
            for part in sound.chunks(160) {
                heard += part.len() as u64;
                spotter.feed(part, |d| {
                    told += 1;
                    assert!(heard - d.at <= LATE, "round {round}: {} late", heard - d.at);
                });
            }
        }
    }
    assert!(told >= 20, "{told}");
}

#[test]
fn sound_that_is_no_sound_is_survived_and_forgotten() {
    let said = samples(SAID);
    let mut rng = Rng(11);
    type Bad = fn(&mut Rng, usize) -> f32;
    let bad: [(&str, Bad); 9] = [
        ("silence", |_, _| 0.0),
        ("not a number", |_, _| f32::NAN),
        ("infinite", |_, i| {
            if i % 2 == 0 {
                f32::INFINITY
            } else {
                f32::NEG_INFINITY
            }
        }),
        ("far beyond full scale", |r, _| r.sample() * 1e30),
        ("clipped", |_, i| if i / 40 % 2 == 0 { 1.0 } else { -1.0 }),
        ("noise", |r, _| r.sample()),
        ("one level", |_, _| 0.9),
        ("tiny", |r, _| r.sample() * 1e-38),
        ("clicks", |r, _| if r.below(4_000) == 0 { 1.0 } else { 0.0 }),
    ];
    for gate in [true, false] {
        for (name, make) in bad {
            let mut spotter = Spotter::hey_jarvis().unwrap();
            spotter.set_gate(gate);
            for part in 0..12 {
                let sound: Vec<f32> = (0..8_000)
                    .map(|i| make(&mut rng, part * 8_000 + i))
                    .collect();
                spotter.feed_scored(
                    &sound,
                    |_, s| assert!((0.0..=1.0).contains(&s), "{name}: a score of {s}"),
                    |d| panic!("{name}: heard {d:?}"),
                );
            }
            // Nothing of it stays in the way: ten quiet seconds later it hears the phrase.
            hear(&mut spotter, &[0.0; 160_000], 1_600);
            let found = hear(&mut spotter, &said, 1_600);
            assert_eq!(found.len(), 3, "after {name}, gate {gate}: {found:?}");
        }
    }
}

#[test]
fn mixed_up_sound_and_settings_never_panic() {
    let (said, other) = (samples(SAID), samples(NOT_SAID));
    let mut rng = Rng(29);
    let mut spotter = Spotter::hey_jarvis().unwrap();
    for _ in 0..400 {
        match rng.below(12) {
            0 => spotter.reset(),
            1 => spotter.set_gate(rng.below(2) == 0),
            2 => {
                let odd = [f32::NAN, f32::INFINITY, -3.0, 0.0, 0.5, 1.0, 7.0];
                spotter.set_threshold(odd[rng.below(odd.len() as u64) as usize]);
            }
            3 => {
                let sound: Vec<f32> = (0..rng.below(5_000))
                    .map(|_| f32::from_bits(rng.next() as u32))
                    .collect();
                spotter.feed(&sound, |_| {});
            }
            n => {
                let from = if n % 2 == 0 { &said } else { &other };
                let at = rng.below(from.len() as u64) as usize;
                let end = (at + rng.below(20_000) as usize).min(from.len());
                spotter.feed(&from[at..end], |d| {
                    assert!((0.0..=1.0).contains(&d.score));
                });
            }
        }
    }
}

#[test]
fn a_damaged_model_is_refused() {
    assert!(Spotter::new(MODEL).is_ok());
    let mut rng = Rng(5);
    for _ in 0..60 {
        let mut bytes = MODEL.to_vec();
        let at = rng.below(bytes.len() as u64) as usize;
        match rng.below(4) {
            0 => bytes.truncate(at),
            1 => bytes.push(0),
            2 => {
                bytes.remove(at);
            }
            _ => bytes[at] ^= 1 << rng.below(8),
        }
        let error = Spotter::new(&bytes).err();
        assert!(
            matches!(error, Some(ModelError::Format | ModelError::Damaged)),
            "{error:?}"
        );
    }
}
