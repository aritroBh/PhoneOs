//! Choosing the next token from the scores.

use crate::backend::{Backend, Candidate, Grammar, Token};
use crate::types::LlmError;

/// How many of the best tokens are checked against the grammar before all of them are. The
/// best allowed token is nearly always among them, and checking a whole vocabulary (over
/// 200 000 tokens in the larger ones) takes milliseconds for every token of a reply.
const FIRST_TRY: usize = 64;

/// Picks tokens: the likeliest at temperature 0, else by chance in proportion to their
/// probabilities.
pub(crate) struct Sampler {
    temperature: f32,
    random: SplitMix64,
    /// The candidates of one step, kept between steps for their room.
    candidates: Vec<Candidate>,
}

impl Sampler {
    /// A sampler; the same seed makes the same choices.
    pub fn new(temperature: f32, seed: u64) -> Result<Self, LlmError> {
        // Also refuses a temperature that is not a number.
        if !(temperature >= 0.0 && temperature.is_finite()) {
            return Err(LlmError::Unsupported {
                reason: format!("a temperature of {temperature}"),
            });
        }
        Ok(Self {
            temperature,
            random: SplitMix64(seed),
            candidates: Vec::new(),
        })
    }

    /// The next token, from the scores of the last evaluation. A protocol token is never
    /// chosen, except one that ends the turn: `<|im_start|>` inside a JSON string would
    /// follow the grammar and still be nothing a reply may hold.
    pub fn pick<B: Backend>(
        &mut self,
        backend: &B,
        mut grammar: Option<&mut B::Grammar>,
    ) -> Result<Token, LlmError> {
        let scores = backend.scores()?;
        self.candidates.clear();
        // A damaged model gives scores that are not numbers; no comparison holds for them.
        self.candidates.extend(
            (0..)
                .zip(scores)
                .filter(|(_, score)| **score > f32::NEG_INFINITY)
                .map(|(token, &score)| Candidate { token, score }),
        );
        self.candidates
            .retain(|c| !backend.is_protocol(c.token) || backend.is_end(c.token));

        // The unconstrained choice first: it is usually one the grammar allows.
        let first = self.choose(self.candidates.len()).ok_or_else(no_token)?;
        let Some(grammar) = grammar.as_mut() else {
            return Ok(first.token);
        };
        let mut alone = [first];
        grammar.filter(&mut alone)?;
        if alone.iter().any(allowed) {
            return Ok(first.token);
        }

        // Refused. The likeliest allowed token is the best of the best few, if any of those
        // is allowed at all.
        let all = self.candidates.len();
        if self.temperature == 0.0 && all > FIRST_TRY {
            self.candidates
                .select_nth_unstable_by(FIRST_TRY, |a, b| b.score.total_cmp(&a.score));
            if let Some(best) = self.candidates.get_mut(..FIRST_TRY) {
                let mut few = best.to_vec();
                grammar.filter(&mut few)?;
                if let Some(c) = likeliest(&few) {
                    return Ok(c.token);
                }
            }
        }
        // By chance, a second draw among the allowed tokens only: together with the first
        // one each allowed token comes out in proportion to its probability.
        grammar.filter(&mut self.candidates)?;
        self.candidates.retain(allowed);
        self.choose(self.candidates.len())
            .map(|c| c.token)
            .ok_or_else(no_token)
    }

    /// One of the first `n` candidates.
    fn choose(&mut self, n: usize) -> Option<Candidate> {
        let from = self.candidates.get(..n)?;
        let best = likeliest(from)?;
        if self.temperature == 0.0 {
            return Some(best);
        }
        let weight = |c: &Candidate| f64::from((c.score - best.score) / self.temperature).exp();
        let total: f64 = from.iter().map(weight).sum();
        let mut left = self.random.next() * total;
        for c in from {
            left -= weight(c);
            if left < 0.0 {
                return Some(*c);
            }
        }
        // Rounding can leave a rest at the very end.
        Some(best)
    }
}

fn allowed(c: &Candidate) -> bool {
    c.score > f32::NEG_INFINITY
}

/// The candidate with the highest score; the first of several.
fn likeliest(candidates: &[Candidate]) -> Option<Candidate> {
    candidates
        .iter()
        .filter(|c| allowed(c))
        .copied()
        .reduce(|best, c| if c.score > best.score { c } else { best })
}

fn no_token() -> LlmError {
    LlmError::Failed {
        reason:
            "no token can follow: the model gave no usable score, or the grammar leaves nothing"
                .to_owned(),
    }
}

/// The text of a reply. A reply cut off inside a character loses that character.
pub(crate) fn text(mut bytes: Vec<u8>) -> String {
    if let Err(e) = std::str::from_utf8(&bytes) {
        if e.error_len().is_none() {
            bytes.truncate(e.valid_up_to());
        }
    }
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// SplitMix64: a small generator that takes any seed.
struct SplitMix64(u64);

impl SplitMix64 {
    /// A number from 0 up to but not including 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        // 53 bits are what an f64 holds exactly.
        #[allow(clippy::cast_precision_loss)]
        {
            (z >> 11) as f64 / (1u64 << 53) as f64
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_cut_off_inside_a_character_loses_only_that_character() {
        assert_eq!(text("héllo".as_bytes().to_vec()), "héllo");
        assert_eq!(text("h\u{e9}".as_bytes()[..2].to_vec()), "h");
        assert_eq!(text("a👍".as_bytes()[..4].to_vec()), "a");
        // Bytes that are wrong in the middle are shown as such.
        assert_eq!(text(vec![b'a', 0xFF, b'b']), "a\u{fffd}b");
    }

    #[test]
    fn a_temperature_that_means_nothing_is_refused() {
        for t in [-0.1, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(Sampler::new(t, 0).is_err(), "{t}");
        }
        assert!(Sampler::new(0.0, 0).is_ok());
        assert!(Sampler::new(1.5, u64::MAX).is_ok());
    }

    #[test]
    fn the_generator_covers_its_range_evenly_and_repeats_for_a_seed() {
        let draw = |seed| {
            let mut r = SplitMix64(seed);
            (0..10_000).map(|_| r.next()).collect::<Vec<_>>()
        };
        let a = draw(7);
        assert_eq!(a, draw(7));
        assert_ne!(a, draw(8));
        assert!(a.iter().all(|x| (0.0..1.0).contains(x)));
        for tenth in 0..10 {
            let from = f64::from(tenth) / 10.0;
            let n = a.iter().filter(|x| **x >= from && **x < from + 0.1).count();
            assert!((900..1_100).contains(&n), "{tenth}: {n}");
        }
    }
}
