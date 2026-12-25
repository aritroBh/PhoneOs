#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
//! `JarvisWake` across the FFI: the microphone's bytes in, detections out.

use jarvis_core_ffi::{JarvisWake, WakeDetection};

/// 16 kHz mono 16-bit after a header of 44 bytes: the phrase three times.
const SAID: &[u8] = include_bytes!("../../jarvis-wake/tests/sound/said.wav");
const NOT_SAID: &[u8] = include_bytes!("../../jarvis-wake/tests/sound/not-said.wav");

fn hear(wake: &JarvisWake, bytes: &[u8], piece: usize) -> Vec<WakeDetection> {
    bytes
        .chunks(piece)
        .flat_map(|part| wake.feed(part.to_vec()).unwrap())
        .collect()
}

#[test]
fn it_hears_the_phrase_in_the_microphones_bytes_however_they_are_cut() {
    let wake = JarvisWake::new().unwrap();
    let found = hear(&wake, &SAID[44..], 3_200);
    assert_eq!(found.len(), 3, "{found:?}");
    for (found, end) in found.iter().zip([2.06, 6.21, 8.77]) {
        assert!(
            (found.at_seconds - end).abs() < 0.4,
            "{found:?}, said until {end}"
        );
        assert!(found.sure && found.score > 0.0 && found.score <= 1.0);
    }
    // Also through the middle of a sample.
    for piece in [1_001, 3_199, SAID.len()] {
        wake.reset().unwrap();
        assert_eq!(
            hear(&wake, &SAID[44..], piece),
            found,
            "pieces of {piece} bytes"
        );
    }
}

/// "Hey Travis" at the beginning may be reported, for the recogniser to look for the name.
#[test]
fn it_is_never_sure_of_what_only_sounds_like_it() {
    let wake = JarvisWake::new().unwrap();
    let found = hear(&wake, &NOT_SAID[44..], 3_200);
    assert!(
        found.iter().all(|d| !d.sure && d.at_seconds < 2.8),
        "{found:?}"
    );
}

#[test]
fn half_a_sample_is_not_kept_over_a_reset() {
    let wake = JarvisWake::new().unwrap();
    wake.feed(vec![7]).unwrap();
    wake.reset().unwrap();
    assert_eq!(hear(&wake, &SAID[44..], 3_200).len(), 3);
}

#[test]
fn it_says_how_much_it_heard_and_computed() {
    let wake = JarvisWake::new().unwrap();
    wake.feed(Vec::new()).unwrap();
    // A minute of silence: the network runs only while the gate learns how loud the room is.
    for _ in 0..600 {
        assert_eq!(wake.feed(vec![0; 3_200]).unwrap(), []);
    }
    let work = wake.work().unwrap();
    assert!((work.heard_seconds - 60.0).abs() < 0.02, "{work:?}");
    assert!(work.steps < 30, "{work:?}");
}
