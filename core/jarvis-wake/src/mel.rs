//! What the network hears: 40 log-mel values every 10 ms, each from the last 25 ms of sound
//! (no look-ahead). The same numbers as the network was trained on: a 512-point spectrum of
//! a window that lies at its right end, the power summed by the model's own filter bank, then
//! `(ln(power + floor) + offset) / scale`.

use crate::model::MelScale;

/// Points of the spectrum.
pub(crate) const FFT: usize = 512;
/// Samples of the window that are not zero (25 ms).
const WINDOW: usize = 400;
/// Samples between two columns (10 ms).
pub(crate) const HOP: usize = 160;
/// Mel bands.
pub(crate) const MELS: usize = 40;
/// Bins of the power spectrum.
pub(crate) const BINS: usize = FFT / 2 + 1;
const HALF: usize = FFT / 2;

/// The window and the constants of a 512-point real transform done as a 256-point complex one.
#[derive(Clone)]
pub(crate) struct Mel {
    window: [f32; FFT],
    /// `exp(-2 pi i k / 512)` for k below 256.
    turn: [(f32, f32); HALF],
    work: [(f32, f32); HALF],
    power: [f32; BINS],
}

impl Mel {
    pub(crate) fn new() -> Self {
        let mut window = [0.0; FFT];
        for (i, w) in window.iter_mut().skip(FFT - WINDOW).enumerate() {
            // A Hann window without its two zero end points.
            let phase = 2.0 * std::f64::consts::PI * (i as f64 + 1.0) / (WINDOW as f64 + 1.0);
            *w = (0.5 - 0.5 * phase.cos()) as f32;
        }
        let mut turn = [(0.0, 0.0); HALF];
        for (k, t) in turn.iter_mut().enumerate() {
            let a = -2.0 * std::f64::consts::PI * k as f64 / FFT as f64;
            *t = (a.cos() as f32, a.sin() as f32);
        }
        Self {
            window,
            turn,
            work: [(0.0, 0.0); HALF],
            power: [0.0; BINS],
        }
    }

    /// One column from 512 samples. `bank` holds [`MELS`] weights per spectrum bin.
    pub(crate) fn column(
        &mut self,
        samples: &[f32; FFT],
        bank: &[f32],
        scale: MelScale,
        out: &mut [f32; MELS],
    ) {
        // The even samples as the real part, the odd ones as the imaginary part.
        for ((slot, &[a, b]), &[wa, wb]) in self
            .work
            .iter_mut()
            .zip(samples.as_chunks::<2>().0)
            .zip(self.window.as_chunks::<2>().0)
        {
            *slot = (a * wa, b * wb);
        }
        self.transform();
        self.spectrum();
        out.fill(0.0);
        crate::math::add_product(bank, &self.power, out);
        for v in out.iter_mut() {
            *v = ((v.max(0.0) + scale.floor).ln() + scale.offset) / scale.scale;
        }
    }

    /// An in-place 256-point complex transform (decimation in time).
    fn transform(&mut self) {
        let bits = HALF.trailing_zeros();
        for i in 0..HALF {
            let j = (i.reverse_bits() >> (usize::BITS - bits)) & (HALF - 1);
            if i < j {
                self.work.swap(i, j);
            }
        }
        let mut size = 2;
        while size <= HALF {
            // `turn` steps through 512ths of a circle; this stage needs `size`ths.
            let stride = FFT / size;
            for group in self.work.chunks_exact_mut(size) {
                let (low, high) = group.split_at_mut(size / 2);
                for ((a, b), t) in low
                    .iter_mut()
                    .zip(high)
                    .zip(self.turn.iter().step_by(stride))
                {
                    let r = (b.0 * t.0 - b.1 * t.1, b.0 * t.1 + b.1 * t.0);
                    *b = (a.0 - r.0, a.1 - r.1);
                    *a = (a.0 + r.0, a.1 + r.1);
                }
            }
            size *= 2;
        }
    }

    /// The power of each bin of the real signal, from the transform of its even and odd
    /// samples packed as one complex signal.
    fn spectrum(&mut self) {
        let first = self.work.first().copied().unwrap_or_default();
        for (k, p) in self.power.iter_mut().enumerate() {
            let at = |i: usize| self.work.get(i & (HALF - 1)).copied().unwrap_or(first);
            let (a, b) = (at(k), at(HALF - (k & (HALF - 1))));
            let even = ((a.0 + b.0) * 0.5, (a.1 - b.1) * 0.5);
            let odd = ((a.1 + b.1) * 0.5, (b.0 - a.0) * 0.5);
            // The last bin turns by half a circle: -1.
            let t = self.turn.get(k).copied().unwrap_or((-1.0, 0.0));
            let re = even.0 + odd.0 * t.0 - odd.1 * t.1;
            let im = even.1 + odd.0 * t.1 + odd.1 * t.0;
            *p = re * re + im * im;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The spectrum written out as the sum it is, in f64.
    fn slow_power(samples: &[f32; FFT], window: &[f32; FFT]) -> Vec<f64> {
        (0..BINS)
            .map(|k| {
                let (mut re, mut im) = (0.0f64, 0.0f64);
                for (n, (&x, &w)) in samples.iter().zip(window).enumerate() {
                    let a = -2.0 * std::f64::consts::PI * (k * n) as f64 / FFT as f64;
                    re += f64::from(x * w) * a.cos();
                    im += f64::from(x * w) * a.sin();
                }
                re * re + im * im
            })
            .collect()
    }

    #[test]
    fn the_transform_is_the_written_out_sum() {
        let mut mel = Mel::new();
        let mut samples = [0.0f32; FFT];
        for (i, s) in samples.iter_mut().enumerate() {
            let t = i as f32;
            *s = 0.4 * (t * 0.31).sin() + 0.2 * (t * 1.7).cos() + 0.05 * ((t * t) * 0.01).sin();
        }
        let want = slow_power(&samples, &mel.window);
        let bank = vec![0.0f32; BINS * MELS];
        let scale = MelScale {
            floor: 1e-9,
            offset: 9.0,
            scale: 6.0,
        };
        mel.column(&samples, &bank, scale, &mut [0.0; MELS]);
        let top = want.iter().copied().fold(0.0, f64::max);
        for (k, (&got, want)) in mel.power.iter().zip(&want).enumerate() {
            assert!(
                (f64::from(got) - want).abs() < 1e-5 * top,
                "bin {k}: {got} {want}"
            );
        }
    }

    /// Every 25th column of a recording, as the network's own front end computes it
    /// (`measure/reference.py --features`).
    #[test]
    fn every_column_is_the_reference_s() {
        // The values lie between -1.5 and 1.8. The filter bank has 16-bit weights here.
        const TOLERANCE: f32 = 5e-4;
        let network =
            crate::model::Network::read(include_bytes!("../model/hey-jarvis.wake")).unwrap();
        let (sound, _) = include_bytes!("../tests/sound/said.wav")[44..].as_chunks::<2>();
        let (mut mel, mut largest, mut columns) = (Mel::new(), 0.0f32, 0);
        for line in include_str!("../tests/sound/said-mel.txt").lines() {
            let mut numbers = line.split(' ');
            // Column k ends with sample 160 (k + 1); before the first sample there is silence.
            let end = (numbers.next().unwrap().parse::<usize>().unwrap() + 1) * HOP;
            let mut samples = [0.0; FFT];
            for (slot, at) in samples.iter_mut().rev().zip((0..end).rev()) {
                *slot = f32::from(i16::from_le_bytes(sound[at])) / 32_768.0;
            }
            let mut out = [0.0; MELS];
            mel.column(&samples, &network.bank, network.mel, &mut out);
            let want: Vec<f32> = numbers.map(|n| n.parse().unwrap()).collect();
            assert_eq!(want.len(), MELS);
            for (got, want) in out.iter().zip(want) {
                largest = largest.max((got - want).abs());
            }
            columns += 1;
        }
        assert_eq!(columns, 48);
        assert!(largest <= TOLERANCE, "{largest}");
    }

    #[test]
    fn silence_is_the_floor() {
        let mut out = [0.0; MELS];
        let bank = vec![0.01f32; BINS * MELS];
        let scale = MelScale {
            floor: 1e-9,
            offset: 9.0,
            scale: 6.0,
        };
        Mel::new().column(&[0.0; FFT], &bank, scale, &mut out);
        let want = ((1e-9f32).ln() + 9.0) / 6.0;
        assert!(out.iter().all(|v| (v - want).abs() < 1e-5));
    }
}
