//! The energy gate: while a room is quiet, or full of a steady noise, nothing is computed.
//!
//! It opens when the level rises clearly above the lowest level of the last seconds, and
//! closes when it has been back near that for a while. What was heard just before it opened
//! is kept ([`crate::Spotter`]), so the first sound of a word is not lost.
//!
//! All numbers here were set on the development half of the test set. On the other half, with
//! the gate and without, the same share of the phrases is found (`measure/README.md`).

use crate::mel::HOP;

/// Energy of a 10 ms piece is averaged over about three of them.
const SMOOTHING: f32 = 0.3;
/// The lowest level is looked for in this many stretches of [`STRETCH`] pieces (8 s).
const STRETCHES: usize = 10;
const STRETCH: u32 = 80;
/// Opens this much above the lowest level (power ratio; 5 dB).
const OPEN: f32 = 3.2;
/// Counts as back near it below this (3 dB).
const CLOSE: f32 = 2.0;
/// Stays open this many pieces after the last loud one (1.2 s): longer than the pause
/// between "hey" and "Jarvis", and the network needs a moment after the phrase to fire.
const HOLD: u32 = 120;
/// Below this power nothing opens it: -75 dB of full scale, the hiss of a microphone.
const FAINT: f32 = 3.2e-8;
/// Rumble below about 80 Hz (steps, wind, a table touched) does not count.
const RUMBLE: f32 = 0.97;

#[derive(Debug, Clone)]
pub(crate) struct Gate {
    before: f32,
    filtered: f32,
    level: f32,
    lowest: [f32; STRETCHES],
    pieces: u32,
    /// Pieces it still stays open.
    left: u32,
}

impl Gate {
    /// Open for its first [`HOLD`], while it learns how loud the room is.
    pub(crate) fn new() -> Self {
        Self {
            before: 0.0,
            filtered: 0.0,
            level: 0.0,
            lowest: [f32::INFINITY; STRETCHES],
            pieces: 0,
            left: HOLD,
        }
    }

    /// Hears 10 ms; whether the network should.
    pub(crate) fn hear(&mut self, piece: &[f32; HOP]) -> bool {
        let mut power = 0.0f32;
        for &x in piece {
            self.filtered = x - self.before + RUMBLE * self.filtered;
            self.before = x;
            power += self.filtered * self.filtered;
        }
        power /= HOP as f32;
        self.level += (power - self.level) * if self.pieces == 0 { 1.0 } else { SMOOTHING };
        if self.pieces.is_multiple_of(STRETCH) {
            self.lowest.rotate_right(1);
            self.lowest[0] = f32::INFINITY;
        }
        // Wraps after more than a year.
        self.pieces = self.pieces.wrapping_add(1).max(1);
        self.lowest[0] = self.lowest[0].min(self.level);
        let floor = self.lowest.iter().copied().fold(f32::INFINITY, f32::min);
        let loud = |ratio: f32| self.level > (floor * ratio).max(FAINT);
        if loud(OPEN) || (self.left > 0 && loud(CLOSE)) {
            self.left = HOLD;
        } else {
            self.left = self.left.saturating_sub(1);
        }
        self.left > 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of `amplitude`, `pieces` long, starting at piece `at`.
    fn tone(gate: &mut Gate, amplitude: f32, at: usize, pieces: usize) -> Vec<bool> {
        (at..at + pieces)
            .map(|p| {
                let mut piece = [0.0f32; HOP];
                for (i, s) in piece.iter_mut().enumerate() {
                    *s = amplitude * (0.4 * (p * HOP + i) as f32).sin();
                }
                gate.hear(&piece)
            })
            .collect()
    }

    #[test]
    fn a_quiet_room_closes_it_and_a_voice_opens_it_at_once() {
        let mut gate = Gate::new();
        let quiet = tone(&mut gate, 1e-3, 0, 400);
        assert!(
            quiet[..HOLD as usize - 1].iter().all(|o| *o),
            "open while it learns the room"
        );
        assert!(quiet[HOLD as usize..].iter().all(|o| !o), "then closed");
        let voice = tone(&mut gate, 1e-2, 400, 30);
        assert!(voice[..3].contains(&true), "opens within 30 ms");
        let after = tone(&mut gate, 1e-3, 430, 300);
        assert!(
            after[..HOLD as usize - 10].iter().all(|o| *o),
            "stays open for the hold"
        );
        assert!(!after[299], "then closes");
    }

    #[test]
    fn a_steady_noise_closes_it_however_loud() {
        let mut gate = Gate::new();
        tone(&mut gate, 1e-3, 0, 300);
        let fan = tone(&mut gate, 0.1, 300, 2_000);
        assert!(fan[10], "a new noise opens it");
        assert!(!fan[1_999], "and is the room after a while");
        assert!(
            tone(&mut gate, 0.3, 2_300, 10).contains(&true),
            "a voice over it opens it"
        );
    }

    #[test]
    fn digital_silence_and_hiss_never_open_it() {
        let mut gate = Gate::new();
        tone(&mut gate, 0.0, 0, 200);
        assert!(tone(&mut gate, 1e-4, 200, 500).iter().all(|o| !o));
    }
}
