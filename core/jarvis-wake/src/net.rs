//! The network, one 80 ms step at a time: 1280 new samples in, one score out.
//!
//! ```text
//! 8 mel columns -> three convolutions, each halving bands and time -> 4 Conformer blocks,
//! each remembering its last 32 steps -> a 96-wide frame -> the last 16 frames through three
//! convolutions and one attention -> the score
//! ```
//!
//! Every buffer is made in [`Net::new`]; a step allocates nothing. Nothing in it looks ahead,
//! so stepping gives the same score as running the whole recording at once.

use crate::math::{add_product, affine, dot, normalise, relu, sigmoid, silu, softmax};
use crate::mel::{Mel, FFT, HOP, MELS};
use crate::model::{
    Block, Dense, FeedForward, Network, Norm, BANDS, BLOCKS, CHANNELS, FRAME, FRAMES, HEAD_WIDTH,
    INNER, KERNEL, LEFT, TAPS, TOP, TOP_HEAD_WIDTH, WIDTH,
};

/// Samples per step (80 ms).
pub(crate) const STEP: usize = 1280;
/// Mel columns per step.
const COLUMNS: usize = STEP / HOP;
/// Earlier samples the first column of a step still looks at.
const TAIL: usize = FFT - HOP;
/// Steps of silence every stream starts from, as in training (2 s).
const WARM_UP: usize = 25;
/// Pairs of numbers an attention head turns.
const PAIRS: usize = HEAD_WIDTH / 2;

/// Remembered values of one block.
#[derive(Clone)]
struct Memory {
    /// Of the last [`LEFT`] steps and the newest, oldest first.
    keys: [[f32; WIDTH]; LEFT + 1],
    values: [[f32; WIDTH]; LEFT + 1],
    /// Per channel, the depthwise convolution's last inputs, oldest first.
    inputs: [[f32; KERNEL]; WIDTH],
}

/// What a stream remembers.
#[derive(Clone)]
struct State {
    /// The last [`TAIL`] samples, then the newest step's.
    samples: [f32; TAIL + STEP],
    /// Per convolution: its input's last column in time, per channel and band.
    first: [f32; MELS],
    thin: ([f32; CHANNELS * MELS / 2], [f32; CHANNELS * MELS / 4]),
    blocks: [Memory; BLOCKS],
    /// The last encoder frames, oldest first.
    frames: [[f32; FRAME]; FRAMES],
    /// Steps heard, up to [`LEFT`]: what lies before the start is not attended to.
    heard: usize,
}

/// Room for what a step computes.
#[derive(Clone)]
struct Work {
    /// `[band][column]`.
    mel: [[f32; COLUMNS]; MELS],
    /// `[channel][band][column]` planes after each convolution.
    planes: (
        [f32; CHANNELS * MELS / 2 * COLUMNS / 2],
        [f32; CHANNELS * MELS / 4 * COLUMNS / 4],
        [f32; CHANNELS * BANDS],
    ),
    x: [f32; WIDTH],
    h: [f32; WIDTH],
    y: [f32; WIDTH],
    inner: [f32; INNER],
    top: ([[f32; TOP]; FRAMES], [[f32; TOP]; FRAMES]),
    top_qkv: [[[f32; TOP]; 3]; FRAMES],
}

/// A network and its stream.
#[derive(Clone)]
pub(crate) struct Net {
    network: Box<Network>,
    mel: Box<Mel>,
    /// Cosine and sine that turn a query against a key, oldest key first.
    turns: Box<[[(f32, f32); PAIRS]; LEFT + 1]>,
    state: Box<State>,
    warm: Box<State>,
    work: Box<Work>,
}

impl State {
    fn new() -> Self {
        let memory = Memory {
            keys: [[0.0; WIDTH]; LEFT + 1],
            values: [[0.0; WIDTH]; LEFT + 1],
            inputs: [[0.0; KERNEL]; WIDTH],
        };
        Self {
            samples: [0.0; TAIL + STEP],
            first: [0.0; MELS],
            thin: ([0.0; CHANNELS * MELS / 2], [0.0; CHANNELS * MELS / 4]),
            blocks: [memory.clone(), memory.clone(), memory.clone(), memory],
            frames: [[0.0; FRAME]; FRAMES],
            heard: 0,
        }
    }
}

impl Net {
    pub(crate) fn new(network: Network) -> Self {
        let mut turns = Box::new([[(0.0, 0.0); PAIRS]; LEFT + 1]);
        for (age, turn) in turns.iter_mut().rev().enumerate() {
            for (pair, t) in turn.iter_mut().enumerate() {
                let rate = 1.0 / 10_000f64.powf(pair as f64 / PAIRS as f64);
                let angle = age as f64 * rate;
                *t = (angle.cos() as f32, angle.sin() as f32);
            }
        }
        let mut net = Self {
            network: Box::new(network),
            mel: Box::new(Mel::new()),
            turns,
            state: Box::new(State::new()),
            warm: Box::new(State::new()),
            work: Box::new(Work {
                mel: [[0.0; COLUMNS]; MELS],
                planes: (
                    [0.0; CHANNELS * MELS / 2 * COLUMNS / 2],
                    [0.0; CHANNELS * MELS / 4 * COLUMNS / 4],
                    [0.0; CHANNELS * BANDS],
                ),
                x: [0.0; WIDTH],
                h: [0.0; WIDTH],
                y: [0.0; WIDTH],
                inner: [0.0; INNER],
                top: ([[0.0; TOP]; FRAMES], [[0.0; TOP]; FRAMES]),
                top_qkv: [[[0.0; TOP]; 3]; FRAMES],
            }),
        };
        for _ in 0..WARM_UP {
            net.step(&[0.0; STEP]);
        }
        net.warm = net.state.clone();
        net
    }

    pub(crate) fn network(&self) -> &Network {
        &self.network
    }

    /// Forgets the stream: as after two seconds of silence.
    pub(crate) fn reset(&mut self) {
        self.state.as_mut().clone_from(&self.warm);
    }

    /// Hears the next 80 ms and says how much the last second and a bit sounds like the wake
    /// phrase, from 0 to 1.
    pub(crate) fn step(&mut self, samples: &[f32; STEP]) -> f32 {
        self.columns(samples);
        self.thin_out();
        for (block, memory) in self.network.blocks.iter().zip(&mut self.state.blocks) {
            let w = &mut *self.work;
            feed_forward(&block.ff1, w);
            attend(block, memory, &self.turns, self.state.heard, w);
            convolve(block, memory, w);
            feed_forward(&block.ff2, w);
            normalise(&mut w.x, &block.out_norm.scale, &block.out_norm.shift);
        }
        self.state.heard = (self.state.heard + 1).min(LEFT);
        let (n, frames) = (&self.network, &mut self.state.frames);
        frames.rotate_left(1);
        if let Some(newest) = frames.last_mut() {
            affine(&n.out_of_blocks.w, &n.out_of_blocks.b, &self.work.x, newest);
            normalise(newest, &n.frame_norm.scale, &n.frame_norm.shift);
        }
        self.score()
    }

    fn columns(&mut self, samples: &[f32; STEP]) {
        let all = &mut self.state.samples;
        all.copy_within(STEP.., 0);
        for (slot, &s) in all.iter_mut().skip(TAIL).zip(samples) {
            *slot = s;
        }
        let mut column = [0.0; MELS];
        for (t, window) in all.array_windows::<FFT>().step_by(HOP).enumerate() {
            self.mel
                .column(window, &self.network.bank, self.network.mel, &mut column);
            for (band, v) in self.work.mel.iter_mut().zip(column) {
                if let Some(slot) = band.get_mut(t) {
                    *slot = v;
                }
            }
        }
    }

    /// Three convolutions with a 3 x 3 kernel that move two bands and two columns at a time,
    /// then the way into the blocks.
    fn thin_out(&mut self) {
        let (n, w, s) = (&self.network, &mut *self.work, &mut *self.state);
        let (a, b, c) = &mut w.planes;
        let mel = w.mel.as_flattened();
        for ((out, kernel), &bias) in a
            .as_chunks_mut::<{ MELS / 2 * COLUMNS / 2 }>()
            .0
            .iter_mut()
            .zip(n.first.w.as_chunks::<9>().0)
            .zip(&n.first.b)
        {
            halve::<COLUMNS>(mel, &s.first, kernel, bias, out);
        }
        keep_last::<COLUMNS>(mel, &mut s.first);
        relu(a);
        thin::<{ COLUMNS / 2 }>(a, &mut s.thin.0, &n.thin[0], MELS / 2, b);
        thin::<{ COLUMNS / 4 }>(b, &mut s.thin.1, &n.thin[1], MELS / 4, c);
        affine(&n.into_blocks.w, &n.into_blocks.b, c, &mut w.x);
    }

    /// The last stage over the last [`FRAMES`] frames.
    fn score(&mut self) -> f32 {
        let (n, w) = (&self.network, &mut *self.work);
        let [first, second, third] = &n.top;
        let (a, b) = &mut w.top;
        across(&self.state.frames, first, a);
        across(a, second, b);
        across(b, third, a);
        for (row, qkv) in a.iter().zip(&mut w.top_qkv) {
            affine(&n.top_qkv.w, &n.top_qkv.b, row, qkv.as_flattened_mut());
        }
        let size = (TOP_HEAD_WIDTH as f32).sqrt();
        let mut mean = [0.0f32; TOP];
        for (row, [queries, _, _]) in a.iter_mut().zip(&w.top_qkv) {
            let mut attended = [0.0f32; TOP];
            for (head, (query, out)) in heads::<TOP_HEAD_WIDTH>(queries)
                .iter()
                .zip(attended.as_chunks_mut::<TOP_HEAD_WIDTH>().0)
                .enumerate()
            {
                let mut weights = [0.0f32; FRAMES];
                for (slot, [_, keys, _]) in weights.iter_mut().zip(&w.top_qkv) {
                    *slot = heads::<TOP_HEAD_WIDTH>(keys)
                        .get(head)
                        .map_or(0.0, |key| dot(query, key) / size);
                }
                softmax(&mut weights);
                for (&share, [_, _, values]) in weights.iter().zip(&w.top_qkv) {
                    if let Some(value) = heads::<TOP_HEAD_WIDTH>(values).get(head) {
                        add_product(value, &[share], out);
                    }
                }
            }
            add_affine(&n.top_attention_out, &attended, row);
            normalise(row, &n.top_norm.scale, &n.top_norm.shift);
            for (m, r) in mean.iter_mut().zip(row) {
                *m += *r / FRAMES as f32;
            }
        }
        let bias = n.score.b.first().copied().unwrap_or(0.0);
        sigmoid(dot(&mean, &n.score.w) + bias)
    }
}

/// A row cut into its attention heads.
fn heads<const N: usize>(row: &[f32]) -> &[[f32; N]] {
    row.as_chunks::<N>().0
}

/// `out += w * x + bias`.
fn add_affine(d: &Dense, x: &[f32], out: &mut [f32]) {
    add_product(&d.w, x, out);
    for (o, b) in out.iter_mut().zip(&d.b) {
        *o += b;
    }
}

/// `x += half of (normalise, widen, bend, narrow)(x)`.
fn feed_forward(f: &FeedForward, w: &mut Work) {
    w.h = w.x;
    normalise(&mut w.h, &f.norm.scale, &f.norm.shift);
    affine(&f.up.w, &f.up.b, &w.h, &mut w.inner);
    silu(&mut w.inner);
    affine(&f.down.w, &f.down.b, &w.inner, &mut w.y);
    for (x, y) in w.x.iter_mut().zip(&w.y) {
        *x += 0.5 * y;
    }
}

/// Attention of the newest step to itself and the steps before it. How far back a step lies
/// is told by turning the query (rotary positions), so nothing counts up over a day.
fn attend(
    b: &Block,
    memory: &mut Memory,
    turns: &[[(f32, f32); PAIRS]; LEFT + 1],
    heard: usize,
    w: &mut Work,
) {
    w.h = w.x;
    normalise(&mut w.h, &b.attention_norm.scale, &b.attention_norm.shift);
    let mut qkv = [[0.0f32; WIDTH]; 3];
    affine(&b.qkv.w, &b.qkv.b, &w.h, qkv.as_flattened_mut());
    let [queries, key, value] = qkv;
    for (rows, newest) in [(&mut memory.keys, key), (&mut memory.values, value)] {
        rows.rotate_left(1);
        if let Some(last) = rows.last_mut() {
            *last = newest;
        }
    }
    let size = (HEAD_WIDTH as f32).sqrt();
    let masked = LEFT.saturating_sub(heard);
    w.y.fill(0.0);
    for (head, (query, out)) in heads::<HEAD_WIDTH>(&queries)
        .iter()
        .zip(w.y.as_chunks_mut::<HEAD_WIDTH>().0)
        .enumerate()
    {
        let mut weights = [f32::NEG_INFINITY; LEFT + 1];
        for ((slot, row), turn) in weights.iter_mut().zip(&memory.keys).zip(turns).skip(masked) {
            let mut turned = [0.0f32; HEAD_WIDTH];
            for (([p, q], &[a, b]), &(cos, sin)) in turned
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(query.as_chunks::<2>().0)
                .zip(turn)
            {
                *p = a * cos - b * sin;
                *q = a * sin + b * cos;
            }
            *slot = heads::<HEAD_WIDTH>(row)
                .get(head)
                .map_or(0.0, |key| dot(&turned, key) / size);
        }
        softmax(&mut weights);
        for (&share, row) in weights.iter().zip(&memory.values).skip(masked) {
            if let Some(value) = heads::<HEAD_WIDTH>(row).get(head) {
                add_product(value, &[share], out);
            }
        }
    }
    add_affine(&b.attention_out, &w.y, &mut w.x);
}

/// The gated convolution over the last [`KERNEL`] steps.
fn convolve(b: &Block, memory: &mut Memory, w: &mut Work) {
    w.h = w.x;
    normalise(&mut w.h, &b.conv_norm.scale, &b.conv_norm.shift);
    affine(&b.gate.w, &b.gate.b, &w.h, &mut w.inner);
    let (value, gate) = w.inner.split_at(WIDTH);
    for (((((slot, past), kernel), bias), v), g) in
        w.y.iter_mut()
            .zip(&mut memory.inputs)
            .zip(b.depthwise.w.as_chunks::<KERNEL>().0)
            .zip(&b.depthwise.b)
            .zip(value)
            .zip(gate)
    {
        past.rotate_left(1);
        if let Some(last) = past.last_mut() {
            *last = v * sigmoid(*g);
        }
        *slot = dot(past, kernel) + bias;
    }
    normalise(&mut w.y, &b.depthwise_norm.scale, &b.depthwise_norm.shift);
    silu(&mut w.y);
    add_affine(&b.conv_out, &w.y, &mut w.x);
}

/// One 3 x 3 filter over a plane `[band][column]`, two bands and two columns at a time.
/// `past` is the column before the plane's first; below the lowest and above the highest band
/// there is nothing.
fn halve<const COLUMNS: usize>(
    plane: &[f32],
    past: &[f32],
    kernel: &[f32; 9],
    bias: f32,
    out: &mut [f32],
) {
    let bands = plane.as_chunks::<COLUMNS>().0;
    let taps = kernel.as_chunks::<3>().0;
    for (at, row) in out.chunks_exact_mut((COLUMNS / 2).max(1)).enumerate() {
        row.fill(bias);
        for (i, tap) in taps.iter().enumerate() {
            // The three bands around band 2 * at.
            let band = (2 * at + i).checked_sub(1);
            let Some((band, &before)) = band.and_then(|b| Some((bands.get(b)?, past.get(b)?)))
            else {
                continue;
            };
            let [a, b, c] = *tap;
            let mut last = before;
            for (slot, pair) in row.iter_mut().zip(band.as_chunks::<2>().0) {
                *slot += a * last + b * pair[0] + c * pair[1];
                last = pair[1];
            }
        }
    }
}

/// Remembers the last column of a plane.
fn keep_last<const COLUMNS: usize>(plane: &[f32], past: &mut [f32]) {
    for (slot, row) in past.iter_mut().zip(plane.as_chunks::<COLUMNS>().0) {
        *slot = row.last().copied().unwrap_or(0.0);
    }
}

/// A filter per channel, then a mix of the channels at every place, then no negatives.
fn thin<const COLUMNS: usize>(
    input: &[f32],
    past: &mut [f32],
    (filter, mix): &(Dense, Dense),
    bands: usize,
    out: &mut [f32],
) {
    let small = (bands / 2) * (COLUMNS / 2);
    for ((((plane, before), kernel), &bias), out) in input
        .chunks_exact(bands * COLUMNS)
        .zip(past.chunks_exact_mut(bands))
        .zip(filter.w.as_chunks::<9>().0)
        .zip(&filter.b)
        .zip(out.chunks_exact_mut(small))
    {
        halve::<COLUMNS>(plane, before, kernel, bias, out);
        keep_last::<COLUMNS>(plane, before);
    }
    let (mut place_in, mut place_out) = ([0.0f32; CHANNELS], [0.0f32; CHANNELS]);
    for place in 0..small {
        for (slot, v) in place_in
            .iter_mut()
            .zip(out.iter().skip(place).step_by(small))
        {
            *slot = *v;
        }
        affine(&mix.w, &mix.b, &place_in, &mut place_out);
        for (slot, v) in out.iter_mut().skip(place).step_by(small).zip(place_out) {
            *slot = v.max(0.0);
        }
    }
}

/// A convolution over the frames ([`TAPS`] taps, nothing beyond the ends), normalised over
/// all of them at once, then no negatives.
fn across<const IN: usize>(
    rows: &[[f32; IN]; FRAMES],
    (dense, norm): &(Dense, Norm),
    out: &mut [[f32; TOP]; FRAMES],
) {
    for (t, out) in out.iter_mut().enumerate() {
        out.copy_from_slice(&dense.b);
        for (tap, weights) in dense.w.chunks_exact(IN * TOP).take(TAPS).enumerate() {
            // Taps are the frames before, at and after `t`.
            if let Some(row) = (t + tap).checked_sub(1).and_then(|r| rows.get(r)) {
                add_product(weights, row, out);
            }
        }
    }
    normalise(out.as_flattened_mut(), &norm.scale, &norm.shift);
    relu(out.as_flattened_mut());
}
