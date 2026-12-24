//! The wake phrase "hey Jarvis", heard on the phone.
//!
//! [`Spotter`] takes 16 kHz mono samples in pieces of any size and reports when somebody has
//! said "hey Jarvis", with a score. Like the rest of the core it is sans-IO: no file, no
//! clock, no thread, no randomness; the shell gives it the model's bytes and the microphone's
//! samples. The same samples give the same detections, however they are cut.
//!
//! - **What it runs.** A small causal Conformer (1.6 million weights, 3 MB) that hears 40
//!   log-mel values every 10 ms and scores the last 1.3 s every 80 ms. The arithmetic is
//!   written out here in plain Rust (`mel`, `net`), checked against the same network run
//!   by its training framework. Where the model comes from and why this one:
//!   `measure/README.md` and `model/NOTICE`.
//! - **Cheap.** In a quiet room, or over a steady noise, nothing is computed (`gate`); the
//!   half second before a sound is kept so that no word is cut. After [`Spotter::new`]
//!   nothing is allocated.
//! - **Total.** No input panics: silence, clipping, NaN, odd pieces, a damaged model file.
//! - **Private.** The sound lives in fixed buffers of about two and a half seconds and goes
//!   nowhere; [`Spotter::reset`] clears them.
//!
//! A detection is only a hint that somebody spoke to Jarvis. Anything in the room can say the
//! phrase. What a detection may lead to is decided in `jarvis-voice`: the words that follow
//! are recognised on the phone, are never the owner's own words, and approve nothing.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )
)]

mod gate;
mod math;
mod mel;
mod model;
mod net;
mod spotter;

pub use model::{ModelError, Thresholds};
pub use spotter::{Detection, Spotter, Work, SAMPLE_RATE};
