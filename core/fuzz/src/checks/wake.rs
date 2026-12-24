//! The wake-word engine: any sound, cut into any pieces, and model files that are broken in a
//! way their checksum does not show.
//!
//! It never panics, a score is a number from 0 to 1, and the same sound gives the same
//! detections however it is cut and after whatever came before a reset.

use std::sync::OnceLock;

use jarvis_wake::{Detection, Spotter};

use crate::bytes::Src;
use crate::tally::count;

const MODEL: &[u8] = include_bytes!("../../../jarvis-wake/model/hey-jarvis.wake");
/// Recorded speech with the phrase in it: 16 bits a sample after a header of 44 bytes.
const SAID: &[u8] = include_bytes!("../../../jarvis-wake/tests/sound/said.wav");
/// Where the numbers begin, after the magic, the version and the count.
const NUMBERS: usize = 16;
/// The first five numbers have four bytes, the weights two.
const WEIGHTS: usize = NUMBERS + 5 * 4;

/// The file's own checksum (FNV-1a over everything before it).
fn sealed(mut file: Vec<u8>) -> Vec<u8> {
    file.truncate(MODEL.len() - 4);
    let sum = file.iter().fold(0x811c_9dc5u32, |h, b| {
        (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
    });
    file.extend(sum.to_le_bytes());
    file
}

/// A sound of a few seconds: some shapes one after the other.
fn sound(s: &mut Src<'_>) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..1 + s.below(6) {
        if s.chance(35) {
            let speech = SAID[44..].as_chunks::<2>().0;
            let from = s.u32() as usize % speech.len();
            let part = speech[from..].iter().take(s.below(40_000));
            out.extend(part.map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0));
            continue;
        }
        let n = s.below(6_000);
        let shape = s.below(9);
        let level = f32::from(s.u8()) / 128.0;
        let mut state = s.u32() | 1;
        out.extend((0..n).map(|i| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (state >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            match shape {
                0 => 0.0,
                1 => noise * level,
                2 => (i as f32 * level).sin(),
                3 => f32::from_bits(state),
                4 => f32::NAN,
                5 if i % 2 == 0 => f32::INFINITY,
                5 => f32::NEG_INFINITY,
                6 => level,
                7 => noise * 1e-38,
                _ => noise * 1e30,
            }
        }));
    }
    out
}

/// What is heard in `sound`, cut into pieces.
fn hear(spotter: &mut Spotter, sound: &[f32], mut piece: impl FnMut() -> usize) -> Vec<Detection> {
    let (mut at, mut found) = (0, Vec::new());
    while at < sound.len() {
        let next = (at + piece().max(1)).min(sound.len());
        spotter.feed_scored(
            &sound[at..next],
            |_, score| assert!((0.0..=1.0).contains(&score), "a score of {score}"),
            |d| found.push(d),
        );
        at = next;
    }
    found
}

/// One sound, or one model.
pub fn check(data: &[u8]) {
    static FRESH: OnceLock<Spotter> = OnceLock::new();
    let mut s = Src::new(data);
    if s.chance(10) {
        let mut file = MODEL.to_vec();
        for _ in 0..1 + s.below(8) {
            let at = if s.chance(30) {
                NUMBERS + 4 * s.below(5)
            } else {
                WEIGHTS + 2 * (s.u32() as usize % ((MODEL.len() - 4 - WEIGHTS) / 2))
            };
            let odd = *s.pick(&[
                [0x00, 0x7e],
                [0x00, 0x7c],
                [0xff, 0x7b],
                [0, 0],
                [0x80, 0xff],
            ]);
            file[at..at + 2].copy_from_slice(&odd);
        }
        if let Ok(mut spotter) = Spotter::new(&sealed(file)) {
            count("a model with odd numbers opened");
            spotter.set_gate(false);
            let sound = sound(&mut s);
            spotter.feed(&sound, |_| {});
        }
        return;
    }
    let mut one = FRESH
        .get_or_init(|| Spotter::hey_jarvis().expect("the model it comes with"))
        .clone();
    let gate = s.chance(50);
    one.set_gate(gate);
    // Low enough that noise is heard as the phrase now and then.
    one.set_threshold(f32::from(s.u8()) / 255.0);
    let mut two = one.clone();
    let sound_before = sound(&mut s);
    let sound = sound(&mut s);
    let whole = hear(&mut one, &sound, || sound.len());
    if !whole.is_empty() {
        count("something heard");
    }
    hear(&mut two, &sound_before, || 1_600);
    two.reset();
    let again = hear(&mut two, &sound, || s.below(5_000));
    assert_eq!(whole, again, "cut in another way, or after another sound");
}
