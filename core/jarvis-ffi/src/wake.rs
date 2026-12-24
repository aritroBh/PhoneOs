//! `JarvisWake`: the wake-word engine (`jarvis_wake::Spotter`) for Swift.
//!
//! The shell gives it the microphone's sound, 16 kHz mono 16-bit, in pieces of any size and in
//! order; it returns where the wake phrase was heard. A detection is only a hint: what follows
//! from it is `JarvisVoice`'s decision. The model is part of the library.
//!
//! The sound stays in the engine's fixed buffers (about two and a half seconds of numbers
//! derived from it, half a second of samples) and is never written, logged or returned.
//! Every call runs inside [`guarded`]; after a caught panic every call throws
//! `JarvisError.poisoned` and the shell falls back to the recogniser.

use std::sync::{Arc, Mutex, MutexGuard};

use jarvis_wake::{Spotter, SAMPLE_RATE};

use crate::error::JarvisError;
use crate::guard::guarded;

/// The wake phrase was heard.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct WakeDetection {
    /// The engine's score, up to 1.
    pub score: f32,
    /// The engine can be believed alone. Otherwise the phrase counts only when the recogniser
    /// finds it in the same sound (`VoiceEvent.wakeDetected`).
    pub sure: bool,
    /// Seconds of sound heard since the start or the last `reset()` until about the end of the
    /// phrase.
    pub at_seconds: f64,
}

/// What the engine has done since it was made.
#[derive(Debug, Clone, Copy, PartialEq, uniffi::Record)]
pub struct WakeWork {
    /// Seconds of sound heard since the start or the last `reset()`.
    pub heard_seconds: f64,
    /// 80 ms steps of the network computed (the rest was quiet).
    pub steps: u64,
}

struct Inner {
    spotter: Spotter,
    /// Half a sample left over from a piece with an odd number of bytes.
    odd: Option<u8>,
    samples: Vec<f32>,
    poisoned: Option<String>,
}

/// The wake-word engine. Swift: `JarvisWake`.
#[derive(uniffi::Object)]
pub struct JarvisWake {
    inner: Mutex<Inner>,
}

impl JarvisWake {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        match self.inner.lock() {
            Ok(g) => g,
            Err(poison) => {
                self.inner.clear_poison();
                let mut g = poison.into_inner();
                g.poisoned
                    .get_or_insert_with(|| "a call panicked while holding the lock".to_owned());
                g
            }
        }
    }

    fn with<T>(&self, what: &str, f: impl FnOnce(&mut Inner) -> T) -> Result<T, JarvisError> {
        let result = guarded(what, || {
            let mut inner = self.lock();
            if let Some(message) = &inner.poisoned {
                return Err(JarvisError::Poisoned {
                    message: message.clone(),
                });
            }
            Ok(f(&mut inner))
        });
        if let Err(JarvisError::Internal { message }) = &result {
            self.lock().poisoned = Some(message.clone());
        }
        result
    }
}

fn seconds(samples: u64) -> f64 {
    samples as f64 / f64::from(SAMPLE_RATE)
}

#[uniffi::export]
impl JarvisWake {
    /// The engine for "Hey Jarvis".
    #[uniffi::constructor]
    pub fn new() -> Result<Arc<Self>, JarvisError> {
        guarded("JarvisWake.new", || {
            let spotter = Spotter::hey_jarvis().map_err(|e| JarvisError::Internal {
                message: e.to_string(),
            })?;
            Ok(Arc::new(Self {
                inner: Mutex::new(Inner {
                    spotter,
                    odd: None,
                    samples: Vec::new(),
                    poisoned: None,
                }),
            }))
        })
    }

    /// Hears the next sound (16 kHz mono, 16-bit little endian, any length) and returns every
    /// detection in it, in order.
    pub fn feed(&self, pcm: Vec<u8>) -> Result<Vec<WakeDetection>, JarvisError> {
        self.with("JarvisWake.feed", |inner| {
            let Inner {
                spotter,
                odd,
                samples,
                ..
            } = inner;
            samples.clear();
            let mut bytes = pcm.as_slice();
            let sample = |low: u8, high: u8| f32::from(i16::from_le_bytes([low, high])) / 32_768.0;
            if let (Some(low), Some((&high, rest))) = (*odd, bytes.split_first()) {
                samples.push(sample(low, high));
                *odd = None;
                bytes = rest;
            }
            let (pairs, rest) = bytes.as_chunks::<2>();
            samples.extend(pairs.iter().map(|&[low, high]| sample(low, high)));
            if let [low] = rest {
                *odd = Some(*low);
            }
            let mut found = Vec::new();
            spotter.feed(samples, |d| {
                found.push(WakeDetection {
                    score: d.score,
                    sure: d.sure,
                    at_seconds: seconds(d.at),
                });
            });
            found
        })
    }

    /// Forgets everything it heard.
    pub fn reset(&self) -> Result<(), JarvisError> {
        self.with("JarvisWake.reset", |inner| {
            inner.spotter.reset();
            inner.odd = None;
            inner.samples.fill(0.0);
            inner.samples.clear();
        })
    }

    /// What it has done: how much of the sound needed the network.
    pub fn work(&self) -> Result<WakeWork, JarvisError> {
        self.with("JarvisWake.work", |inner| {
            let work = inner.spotter.work();
            WakeWork {
                heard_seconds: seconds(work.heard),
                steps: work.steps,
            }
        })
    }
}
