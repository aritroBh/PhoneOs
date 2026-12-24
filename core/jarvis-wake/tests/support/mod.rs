//! What the tests share: the recordings of `tests/sound` (`measure/make_fixture.py`) and a
//! small random number generator.

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use jarvis_wake::{Detection, Spotter};

pub const SAID: &[u8] = include_bytes!("../sound/said.wav");
pub const NOT_SAID: &[u8] = include_bytes!("../sound/not-said.wav");

/// The samples of a WAV file as `measure/build_set.py` writes them (16 kHz mono 16-bit, a
/// header of 44 bytes).
pub fn samples(wav: &[u8]) -> Vec<f32> {
    let (head, body) = wav.split_at(44);
    assert_eq!(head.get(..4), Some(&b"RIFF"[..]));
    assert_eq!(head.get(36..40), Some(&b"data"[..]));
    let (samples, _) = body.as_chunks::<2>();
    samples
        .iter()
        .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
        .collect()
}

/// Every detection in `samples`, given in pieces of `piece`.
pub fn hear(spotter: &mut Spotter, samples: &[f32], piece: usize) -> Vec<Detection> {
    let mut found = Vec::new();
    for part in samples.chunks(piece) {
        spotter.feed(part, |d| found.push(d));
    }
    found
}

pub fn seconds(at: u64) -> f64 {
    at as f64 / f64::from(jarvis_wake::SAMPLE_RATE)
}

/// SplitMix64: the same numbers in every run.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// Between -1 and 1.
    pub fn sample(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u32 << 23) as f32 - 1.0
    }
}
