//! Runs the engine over recordings and prints what it heard, for the scripts in `measure/`.
//!
//! ```text
//! cargo run --release -p jarvis-wake --example measure -- MODEL [--scores] [--no-gate]
//!     [--threshold T] [--piece SAMPLES] FILE.wav ...
//! ```
//!
//! One line of JSON per file: how long it is, how much was computed, how long that took, and
//! the detections (seconds, score) or, with `--scores`, every score. The files are 16 kHz
//! mono 16-bit WAV.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::fmt::Write as _;
use std::time::Instant;

use jarvis_wake::{Spotter, SAMPLE_RATE};

/// The samples of a 16 kHz mono 16-bit WAV file.
fn read_wav(path: &str) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let half = |at: usize| u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap());
    assert_eq!(&bytes[..4], b"RIFF", "{path}: not a WAV file");
    let mut at = 12;
    loop {
        let size = word(at + 4) as usize;
        match &bytes[at..at + 4] {
            b"fmt " => assert_eq!(
                (half(at + 10), word(at + 12), half(at + 22)),
                (1, SAMPLE_RATE, 16),
                "{path}: not 16 kHz mono 16-bit"
            ),
            b"data" => {
                let end = (at + 8 + size).min(bytes.len());
                let (samples, _) = bytes[at + 8..end].as_chunks::<2>();
                return samples
                    .iter()
                    .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
                    .collect();
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let model = std::fs::read(args.next().expect("the model file")).expect("the model file");
    let mut spotter = Spotter::new(&model).expect("a wake-word model");
    let (mut scores, mut piece, mut gate, mut files) = (false, 1_024, true, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--scores" => scores = true,
            "--no-gate" => gate = false,
            "--piece" => piece = args.next().unwrap().parse().unwrap(),
            "--threshold" => spotter.set_threshold(args.next().unwrap().parse().unwrap()),
            _ => files.push(arg),
        }
    }
    for path in files {
        let samples = read_wav(&path);
        spotter.reset();
        spotter.set_gate(gate);
        let before = spotter.work().steps;
        let mut out = String::new();
        let seconds = |at: u64| at as f64 / f64::from(SAMPLE_RATE);
        let start = Instant::now();
        let mut slowest = 0.0f64;
        for part in samples.chunks(piece) {
            let began = Instant::now();
            if scores {
                let each = |at, s| write!(out, "[{:.2},{s:.5}],", seconds(at)).unwrap();
                spotter.feed_scored(part, each, |_| {});
            } else {
                spotter.feed(part, |d| {
                    write!(out, "[{:.2},{:.5}],", seconds(d.at), d.score).unwrap();
                });
            }
            slowest = slowest.max(began.elapsed().as_secs_f64());
        }
        println!(
            "{{\"file\":{path:?},\"seconds\":{:.2},\"steps\":{},\"cpu_seconds\":{:.4},\"slowest_piece_ms\":{:.2},\"heard\":[{}]}}",
            samples.len() as f64 / f64::from(SAMPLE_RATE),
            spotter.work().steps - before,
            start.elapsed().as_secs_f64(),
            slowest * 1e3,
            out.trim_end_matches(',')
        );
    }
}
