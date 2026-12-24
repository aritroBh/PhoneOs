//! [`Spotter`]: sound in, "somebody said hey Jarvis" out.

use crate::gate::Gate;
use crate::mel::HOP;
use crate::model::{ModelError, Network, Thresholds};
use crate::net::{Net, STEP};

/// The network that hears "hey Jarvis" (`train/`, `model/NOTICE`).
const MODEL: &[u8] = include_bytes!("../model/hey-jarvis.wake");

/// Samples per second of everything this crate hears.
pub const SAMPLE_RATE: u32 = 16_000;
/// Pieces of 10 ms kept from before the gate opened (0.5 s): the breath and the "h" of "hey"
/// are far below the level that opens it.
const LEAD_IN: usize = 50;
/// After a detection nothing is reported for this many samples (2 s): one phrase, one
/// detection.
const REFRACTORY: u64 = 2 * SAMPLE_RATE as u64;

/// The score often goes on rising for a moment after it passed the threshold: this many steps
/// (0.24 s) are waited for the network to become sure before it is reported as unsure. On the
/// development half that is enough for 98 % of the phrases it is ever sure of.
const RISE: u32 = 3;

/// One detection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Detection {
    /// The highest score until it was reported, from the threshold to 1.
    pub score: f32,
    /// The score reached the strict threshold. The two are set so that a sure detection can be
    /// believed alone; any other wants a second witness ([`Thresholds`]).
    pub sure: bool,
    /// Samples heard since the start (or the last [`Spotter::reset`]) when the score passed the
    /// threshold: about the end of the phrase.
    pub at: u64,
}

/// A score that passed the threshold and is not reported yet.
#[derive(Debug, Clone, Copy)]
struct Rising {
    best: f32,
    at: u64,
    left: u32,
}

/// What a spotter has done, to measure it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Work {
    /// Samples heard.
    pub heard: u64,
    /// 80 ms steps the network computed.
    pub steps: u64,
}

/// Hears a microphone and reports the wake phrase.
///
/// Give it 16 kHz mono samples in pieces of any size, in order. It keeps about two and a half
/// seconds of sound-derived numbers in fixed buffers and nothing else; [`Self::reset`] clears
/// them. After [`Self::new`] nothing is allocated.
#[derive(Clone)]
pub struct Spotter {
    net: Net,
    threshold: f32,
    gate: Option<Gate>,
    /// The piece being filled.
    piece: [f32; HOP],
    filled: usize,
    /// The last [`LEAD_IN`] pieces heard while the gate was closed, a ring.
    before: Vec<[f32; HOP]>,
    oldest: usize,
    kept: usize,
    open: bool,
    /// The step being filled, in pieces.
    step: [f32; STEP],
    ready: usize,
    /// Where in the stream the end of the step being filled lies.
    at: u64,
    rising: Option<Rising>,
    silent_until: u64,
    work: Work,
}

impl std::fmt::Debug for Spotter {
    /// Never the sound it holds.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Spotter")
            .field("threshold", &self.threshold)
            .field("open", &self.open)
            .field("work", &self.work)
            .finish_non_exhaustive()
    }
}

impl Spotter {
    /// The spotter for "hey Jarvis", over the model that comes with this crate.
    pub fn hey_jarvis() -> Result<Self, ModelError> {
        Self::new(MODEL)
    }

    /// A spotter over the model in `file`, with the model's default threshold and the energy
    /// gate on.
    pub fn new(file: &[u8]) -> Result<Self, ModelError> {
        let network = Network::read(file)?;
        let threshold = network.thresholds.default;
        Ok(Self {
            net: Net::new(network),
            threshold,
            gate: Some(Gate::new()),
            piece: [0.0; HOP],
            filled: 0,
            before: vec![[0.0; HOP]; LEAD_IN],
            oldest: 0,
            kept: 0,
            open: false,
            step: [0.0; STEP],
            ready: 0,
            at: 0,
            rising: None,
            silent_until: 0,
            work: Work::default(),
        })
    }

    /// The thresholds that come with the model.
    pub fn thresholds(&self) -> Thresholds {
        self.net.network().thresholds
    }

    /// Reports scores from `threshold` on (between 0 and 1; anything else is read as the
    /// nearest of the two, and what is no number as the model's default).
    pub fn set_threshold(&mut self, threshold: f32) {
        self.threshold = if threshold.is_nan() {
            self.thresholds().default
        } else {
            threshold.clamp(0.0, 1.0)
        };
    }

    /// Whether the energy gate is used (it is, unless switched off to measure it).
    pub fn set_gate(&mut self, on: bool) {
        self.gate = on.then(Gate::new);
    }

    /// What it has done since it was made.
    pub fn work(&self) -> Work {
        self.work
    }

    /// Forgets everything it heard.
    pub fn reset(&mut self) {
        self.net.reset();
        if let Some(gate) = &mut self.gate {
            *gate = Gate::new();
        }
        self.piece.fill(0.0);
        for piece in &mut self.before {
            piece.fill(0.0);
        }
        self.step.fill(0.0);
        (self.filled, self.oldest, self.kept, self.ready) = (0, 0, 0, 0);
        self.open = false;
        (self.at, self.silent_until) = (0, 0);
        self.rising = None;
        self.work.heard = 0;
    }

    /// Hears the next samples (full scale is 1) and calls `found` for every detection.
    pub fn feed(&mut self, samples: &[f32], mut found: impl FnMut(Detection)) {
        self.feed_scored(samples, |_, _| {}, &mut found);
    }

    /// Like [`Self::feed`], and calls `scored` with the place and the score of every step
    /// the network computed (to measure it over thresholds).
    pub fn feed_scored(
        &mut self,
        samples: &[f32],
        mut scored: impl FnMut(u64, f32),
        mut found: impl FnMut(Detection),
    ) {
        for &sample in samples {
            // What is no number is silence; what is beyond full scale is clipped.
            let sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            if let Some(slot) = self.piece.get_mut(self.filled) {
                *slot = sample;
            }
            self.filled += 1;
            if self.filled >= HOP {
                self.filled = 0;
                self.hear(&mut scored, &mut found);
            }
        }
    }

    /// A whole piece of 10 ms is there.
    fn hear(&mut self, scored: &mut impl FnMut(u64, f32), found: &mut impl FnMut(Detection)) {
        self.work.heard = self.work.heard.saturating_add(HOP as u64);
        let open = self.gate.as_mut().is_none_or(|g| g.hear(&self.piece));
        if open {
            if !self.open {
                // It was quiet. The network goes on from the room it heard last, with what came
                // just before. (Started afresh it missed more: 2.4 % of the phrases said near
                // in quiet, and 1.2 % without a gate.)
                self.at = self
                    .work
                    .heard
                    .saturating_sub(((self.kept + 1) * HOP) as u64);
                let start = self.oldest + LEAD_IN - self.kept;
                for i in 0..self.kept {
                    if let Some(piece) = self.before.get((start + i) % LEAD_IN).copied() {
                        self.push(&piece, scored, found);
                    }
                }
                self.kept = 0;
            }
            let piece = self.piece;
            self.push(&piece, scored, found);
        } else {
            // No step follows: what waited for a higher score is told now, not at the next sound.
            if let Some(r) = self.rising.take() {
                self.tell(r, found);
            }
            if let Some(slot) = self.before.get_mut(self.oldest) {
                *slot = self.piece;
            }
            self.oldest = (self.oldest + 1) % LEAD_IN;
            self.kept = (self.kept + 1).min(LEAD_IN);
        }
        self.open = open;
    }

    /// Gives the network 10 ms.
    fn push(
        &mut self,
        piece: &[f32; HOP],
        scored: &mut impl FnMut(u64, f32),
        found: &mut impl FnMut(Detection),
    ) {
        if let Some(slot) = self.step.get_mut(self.ready..self.ready + HOP) {
            slot.copy_from_slice(piece);
        }
        self.ready += HOP;
        self.at = self.at.saturating_add(HOP as u64);
        if self.ready < STEP {
            return;
        }
        self.ready = 0;
        self.work.steps = self.work.steps.saturating_add(1);
        let score = self.net.step(&self.step);
        scored(self.at, score);
        self.rising = match self.rising {
            Some(r) => Some(Rising {
                best: r.best.max(score),
                left: r.left.saturating_sub(1),
                ..r
            }),
            None if score >= self.threshold && self.at >= self.silent_until => Some(Rising {
                best: score,
                at: self.at,
                left: RISE,
            }),
            None => None,
        };
        let strict = self.thresholds().strict;
        if let Some(r) = self.rising.take_if(|r| r.left == 0 || r.best >= strict) {
            self.tell(r, found);
        }
    }

    fn tell(&mut self, r: Rising, found: &mut impl FnMut(Detection)) {
        self.silent_until = self.at.saturating_add(REFRACTORY);
        found(Detection {
            score: r.best,
            sure: r.best >= self.thresholds().strict,
            at: r.at,
        });
    }
}
