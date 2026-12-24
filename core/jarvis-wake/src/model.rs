//! The model file: the network's weights and the thresholds measured for it.
//!
//! ```text
//! "JARVWAKE"  version: u32  count: u32
//! mel floor, offset, scale: 3 x f32
//! threshold "default", threshold "strict": 2 x f32
//! count x f16          the weights, in the order Network::read takes them
//! checksum: u32        FNV-1a over every byte before it
//! ```
//!
//! All little endian. `train/export.py` writes it. The shape of the network is fixed here,
//! so a file either has exactly the weights it needs or is refused; no length in a file is
//! ever used to index anything.

use crate::mel::{BINS, MELS};

/// Channels of the convolutions that thin the mel columns out.
pub(crate) const CHANNELS: usize = 64;
/// Mel bands left after three halvings (40, 20, 10, 5).
pub(crate) const BANDS: usize = 5;
/// Width of a Conformer block.
pub(crate) const WIDTH: usize = 144;
/// Width inside its feed-forward parts.
pub(crate) const INNER: usize = 288;
/// Width of one of a block's four attention heads.
pub(crate) const HEAD_WIDTH: usize = WIDTH / 4;
/// Steps the depthwise convolution looks at.
pub(crate) const KERNEL: usize = 15;
/// Earlier steps a block attends to (2.56 s).
pub(crate) const LEFT: usize = 32;
/// Conformer blocks.
pub(crate) const BLOCKS: usize = 4;
/// Width of an encoder frame.
pub(crate) const FRAME: usize = 96;
/// Encoder frames the last stage looks at (1.28 s).
pub(crate) const FRAMES: usize = 16;
/// Width of the last stage, and of one of its four attention heads.
pub(crate) const TOP: usize = 128;
pub(crate) const TOP_HEAD_WIDTH: usize = TOP / 4;
/// Taps of the last stage's convolutions.
pub(crate) const TAPS: usize = 3;

const MAGIC: &[u8; 8] = b"JARVWAKE";
const VERSION: u32 = 1;

/// Why a model file was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ModelError {
    /// Not a wake-word model, or one of another version.
    #[error("this is not a wake-word model this version can read")]
    Format,
    /// The file is cut short, too long or changed.
    #[error("the wake-word model file is damaged")]
    Damaged,
}

/// How a mel value is compressed: `(ln(power + floor) + offset) / scale`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MelScale {
    pub(crate) floor: f32,
    pub(crate) offset: f32,
    pub(crate) scale: f32,
}

/// The thresholds measured for the model's scores.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thresholds {
    /// From here on the phrase is reported.
    pub default: f32,
    /// From here on the network is sure: fewer false alarms, more misses.
    pub strict: f32,
}

/// A matrix (all weights of input 0 first) and a bias.
#[derive(Debug, Clone)]
pub(crate) struct Dense {
    pub(crate) w: Vec<f32>,
    pub(crate) b: Vec<f32>,
}

/// A layer normalisation's scale and shift.
#[derive(Debug, Clone)]
pub(crate) struct Norm {
    pub(crate) scale: Vec<f32>,
    pub(crate) shift: Vec<f32>,
}

/// Normalise, widen, bend, narrow.
#[derive(Debug, Clone)]
pub(crate) struct FeedForward {
    pub(crate) norm: Norm,
    pub(crate) up: Dense,
    pub(crate) down: Dense,
}

/// One Conformer block.
#[derive(Debug, Clone)]
pub(crate) struct Block {
    pub(crate) ff1: FeedForward,
    pub(crate) attention_norm: Norm,
    pub(crate) qkv: Dense,
    pub(crate) attention_out: Dense,
    pub(crate) conv_norm: Norm,
    pub(crate) gate: Dense,
    pub(crate) depthwise: Dense,
    pub(crate) depthwise_norm: Norm,
    pub(crate) conv_out: Dense,
    pub(crate) ff2: FeedForward,
    pub(crate) out_norm: Norm,
}

/// Every weight.
#[derive(Debug, Clone)]
pub(crate) struct Network {
    pub(crate) mel: MelScale,
    pub(crate) thresholds: Thresholds,
    /// [`MELS`] weights per spectrum bin.
    pub(crate) bank: Vec<f32>,
    /// 3 x 3 (band, time) weights per channel.
    pub(crate) first: Dense,
    /// Twice: one 3 x 3 filter per channel, then a mix of the channels.
    pub(crate) thin: [(Dense, Dense); 2],
    pub(crate) into_blocks: Dense,
    pub(crate) blocks: [Block; BLOCKS],
    pub(crate) out_of_blocks: Dense,
    pub(crate) frame_norm: Norm,
    /// Convolutions over the frames: inputs are tap by tap, channel by channel.
    pub(crate) top: [(Dense, Norm); 3],
    pub(crate) top_qkv: Dense,
    pub(crate) top_attention_out: Dense,
    pub(crate) top_norm: Norm,
    pub(crate) score: Dense,
}

impl Network {
    /// The network in `file`.
    pub(crate) fn read(file: &[u8]) -> Result<Self, ModelError> {
        let mut head = Bytes(file);
        if head.take(8)? != MAGIC || head.u32()? != VERSION {
            return Err(ModelError::Format);
        }
        let body = file
            .len()
            .checked_sub(4)
            .and_then(|n| file.split_at_checked(n));
        let (body, sum) = body.ok_or(ModelError::Damaged)?;
        if Bytes(sum).u32()? != checksum(body) {
            return Err(ModelError::Damaged);
        }
        let count = head.u32()?;
        let mel = MelScale {
            floor: head.f32()?,
            offset: head.f32()?,
            scale: head.f32()?,
        };
        let thresholds = Thresholds {
            default: head.f32()?,
            strict: head.f32()?,
        };
        let sane = mel.floor > 0.0
            && mel.offset.is_finite()
            && mel.scale > 0.0
            && (0.0..=1.0).contains(&thresholds.default)
            && (0.0..=1.0).contains(&thresholds.strict);
        let left = head.0.len().checked_sub(4).ok_or(ModelError::Damaged)?;
        if !sane || usize::try_from(count).ok().and_then(|n| n.checked_mul(2)) != Some(left) {
            return Err(ModelError::Damaged);
        }
        let mut w = Weights(Bytes(head.take(left)?));
        let network = Self {
            mel,
            thresholds,
            bank: w.floats(BINS * MELS)?,
            first: w.dense(CHANNELS * 9, CHANNELS)?,
            thin: [w.thin()?, w.thin()?],
            into_blocks: w.dense(CHANNELS * BANDS * WIDTH, WIDTH)?,
            blocks: [w.block()?, w.block()?, w.block()?, w.block()?],
            out_of_blocks: w.dense(WIDTH * FRAME, FRAME)?,
            frame_norm: w.norm(FRAME)?,
            top: [w.top(FRAME)?, w.top(TOP)?, w.top(TOP)?],
            top_qkv: w.dense(TOP * 3 * TOP, 3 * TOP)?,
            top_attention_out: w.dense(TOP * TOP, TOP)?,
            top_norm: w.norm(TOP)?,
            score: w.dense(TOP, 1)?,
        };
        if w.0 .0.is_empty() {
            Ok(network)
        } else {
            Err(ModelError::Damaged)
        }
    }
}

/// FNV-1a, 32 bits: finds a damaged file, not a forged one (the file ships in the app).
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, b| {
        (h ^ u32::from(*b)).wrapping_mul(0x0100_0193)
    })
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ModelError> {
        let (head, rest) = self.0.split_at_checked(n).ok_or(ModelError::Damaged)?;
        self.0 = rest;
        Ok(head)
    }

    fn u32(&mut self) -> Result<u32, ModelError> {
        let bytes = self.take(4)?.try_into().map_err(|_| ModelError::Damaged)?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn f32(&mut self) -> Result<f32, ModelError> {
        self.u32().map(f32::from_bits)
    }
}

struct Weights<'a>(Bytes<'a>);

impl Weights<'_> {
    fn floats(&mut self, n: usize) -> Result<Vec<f32>, ModelError> {
        let bytes = self.0.take(n * 2)?;
        let mut out = Vec::with_capacity(n);
        for &pair in bytes.as_chunks::<2>().0 {
            let value = from_half(u16::from_le_bytes(pair));
            if !value.is_finite() {
                return Err(ModelError::Damaged);
            }
            out.push(value);
        }
        Ok(out)
    }

    fn dense(&mut self, weights: usize, biases: usize) -> Result<Dense, ModelError> {
        Ok(Dense {
            w: self.floats(weights)?,
            b: self.floats(biases)?,
        })
    }

    fn norm(&mut self, n: usize) -> Result<Norm, ModelError> {
        Ok(Norm {
            scale: self.floats(n)?,
            shift: self.floats(n)?,
        })
    }

    fn thin(&mut self) -> Result<(Dense, Dense), ModelError> {
        Ok((
            self.dense(CHANNELS * 9, CHANNELS)?,
            self.dense(CHANNELS * CHANNELS, CHANNELS)?,
        ))
    }

    fn feed_forward(&mut self) -> Result<FeedForward, ModelError> {
        Ok(FeedForward {
            norm: self.norm(WIDTH)?,
            up: self.dense(WIDTH * INNER, INNER)?,
            down: self.dense(INNER * WIDTH, WIDTH)?,
        })
    }

    fn block(&mut self) -> Result<Block, ModelError> {
        Ok(Block {
            ff1: self.feed_forward()?,
            attention_norm: self.norm(WIDTH)?,
            qkv: self.dense(WIDTH * 3 * WIDTH, 3 * WIDTH)?,
            attention_out: self.dense(WIDTH * WIDTH, WIDTH)?,
            conv_norm: self.norm(WIDTH)?,
            gate: self.dense(WIDTH * 2 * WIDTH, 2 * WIDTH)?,
            depthwise: self.dense(WIDTH * KERNEL, WIDTH)?,
            depthwise_norm: self.norm(WIDTH)?,
            conv_out: self.dense(WIDTH * WIDTH, WIDTH)?,
            ff2: self.feed_forward()?,
            out_norm: self.norm(WIDTH)?,
        })
    }

    fn top(&mut self, inputs: usize) -> Result<(Dense, Norm), ModelError> {
        Ok((
            self.dense(TAPS * inputs * TOP, TOP)?,
            self.norm(FRAMES * TOP)?,
        ))
    }
}

/// A half-precision number (1 sign, 5 exponent, 10 fraction bits) as an `f32`; exact.
fn from_half(h: u16) -> f32 {
    let sign = u32::from(h >> 15) << 31;
    let exponent = u32::from(h >> 10) & 0x1f;
    let fraction = u32::from(h) & 0x3ff;
    match exponent {
        // Zero and the numbers below the smallest normal one: fraction * 2^-24.
        0 => {
            let magnitude = fraction as f32 * f32::from_bits(0x3380_0000);
            f32::from_bits(sign | magnitude.to_bits())
        }
        31 => f32::from_bits(sign | 0x7f80_0000 | (fraction << 13)),
        e => f32::from_bits(sign | ((e + 112) << 23) | (fraction << 13)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_precision_numbers_read_exactly() {
        for (half, want) in [
            (0x0000u16, 0.0f32),
            (0x3c00, 1.0),
            (0xc000, -2.0),
            (0x3555, 0.333_251_95),
            (0x7bff, 65504.0),
            (0x0001, 5.960_464_5e-8),
            (0x03ff, 6.097_555e-5),
            (0x0400, 6.103_515_6e-5),
        ] {
            assert_eq!(from_half(half), want, "{half:#06x}");
        }
        assert!(from_half(0x7c00).is_infinite());
        assert!(from_half(0x7e00).is_nan());
        assert!(from_half(0x8000).is_sign_negative());
    }

    #[test]
    fn what_is_not_a_model_is_refused() {
        assert_eq!(Network::read(b"").err(), Some(ModelError::Damaged));
        assert_eq!(
            Network::read(b"RIFF....WAVEfmt ....").err(),
            Some(ModelError::Format)
        );
        let mut other = b"JARVWAKE".to_vec();
        other.extend_from_slice(&9u32.to_le_bytes());
        other.extend_from_slice(&[0; 64]);
        assert_eq!(Network::read(&other).err(), Some(ModelError::Format));
    }
}
