//! CRI ADX audio, the soundtrack of the Dreamcast release's Sofdec movie (`LOVE_DC_F.SFD`,
//! docs/re/dreamcast.md §7): an MPEG-1 program stream whose audio stream carries ADX instead of
//! Layer II.
//!
//! ```text
//! u16be 0x8000, u16be copyright offset (data at offset + 4), u8 encoding (3), u8 block size
//! (18), u8 bits (4), u8 channels, u32be rate, u32be samples, u16be high-pass cutoff (Hz),
//! u8 version, u8 flags, …, "(c)CRI" ending at the data
//! ```
//!
//! Then one block per channel in turn: `u16be scale`, 32 signed 4-bit samples, high nibble
//! first. Each sample is `nibble × scale + (c1 · s₋₁ + c2 · s₋₂) >> 12`, with the predictor
//! coefficients derived from the cutoff and the rate (a second-order high-pass).

use super::mp2::AudioFrame;
use crate::error::{FormatError, Result};

const WHAT: &str = "ADX";
/// Samples per channel decoded per [`AdxStream::next_frame`].
const FRAME: usize = 1024;

/// Whether `data` starts with an ADX header.
pub fn is_adx(data: &[u8]) -> bool {
    let Some(&[0x80, 0x00, hi, lo]) = data.first_chunk::<4>() else {
        return false;
    };
    let copyright = usize::from(u16::from_be_bytes([hi, lo]));
    copyright >= 2 && data.get(copyright - 2..copyright + 4) == Some(b"(c)CRI")
}

/// The parsed header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub channels: usize,
    pub sample_rate: u32,
    pub samples: u32,
    pub block: usize,
    /// Where the blocks start.
    pub data: usize,
    coef: [i32; 2],
}

impl Header {
    pub fn parse(d: &[u8]) -> Result<Self> {
        if !is_adx(d) {
            return Err(FormatError::invalid(WHAT, "no ADX header"));
        }
        let be16 = |o: usize| u16::from_be_bytes([d[o], d[o + 1]]);
        let be32 = |o: usize| u32::from_be_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
        if d.len() < 20 {
            return Err(FormatError::invalid(WHAT, "header shorter than 20 bytes"));
        }
        let (encoding, block, bits, channels) = (d[4], usize::from(d[5]), d[6], usize::from(d[7]));
        if encoding != 3 || bits != 4 || block < 3 || channels == 0 {
            return Err(FormatError::invalid(
                WHAT,
                format!("encoding {encoding}, {bits}-bit, block {block}, {channels} channels"),
            ));
        }
        let sample_rate = be32(8);
        let cutoff = f64::from(be16(16));
        // The predictor of a second-order high-pass at the cutoff.
        let a = std::f64::consts::SQRT_2
            - (2.0 * std::f64::consts::PI * cutoff / f64::from(sample_rate.max(1))).cos();
        let b = std::f64::consts::SQRT_2 - 1.0;
        let c = (a - ((a + b) * (a - b)).sqrt()) / b;
        Ok(Self {
            channels,
            sample_rate,
            samples: be32(12),
            block,
            data: usize::from(be16(2)) + 4,
            coef: [
                (c * 8192.0).floor() as i32,
                (-c * c * 4096.0).floor() as i32,
            ],
        })
    }
}

/// An ADX stream decoded in frames of [`FRAME`] samples per channel.
#[derive(Debug, Clone)]
pub struct AdxStream {
    data: Vec<u8>,
    first_pts: Option<u64>,
    header: Option<Header>,
    /// Next block group's byte offset, and samples per channel decoded so far.
    pos: usize,
    done: u32,
    history: Vec<[i32; 2]>,
}

impl AdxStream {
    pub fn new(data: Vec<u8>, first_pts: Option<u64>) -> Self {
        let header = Header::parse(&data).ok();
        let mut s = Self {
            data,
            first_pts,
            header,
            pos: 0,
            done: 0,
            history: Vec::new(),
        };
        s.rewind();
        s
    }

    pub fn header(&self) -> Option<Header> {
        self.header
    }

    pub fn first_pts(&self) -> Option<u64> {
        self.first_pts
    }

    pub fn rewind(&mut self) {
        self.pos = self.header.map_or(self.data.len(), |h| h.data);
        self.done = 0;
        self.history = vec![[0; 2]; self.header.map_or(0, |h| h.channels)];
    }

    /// The next [`FRAME`] samples per channel (interleaved, −1.0..1.0); `Ok(None)` at the end.
    pub fn next_frame(&mut self) -> Result<Option<AudioFrame>> {
        let Some(h) = self.header else {
            return Err(FormatError::invalid(WHAT, "no ADX header"));
        };
        let per_block = (h.block - 2) * 2;
        let mut out: Vec<f32> = Vec::with_capacity(FRAME * h.channels);
        let offset = self.pos;
        while out.len() < FRAME * h.channels && self.done < h.samples {
            let group = h.block * h.channels;
            let Some(blocks) = self.data.get(self.pos..self.pos + group) else {
                break;
            };
            // The end marker: a scale with bit 15 set.
            if blocks[0] & 0x80 != 0 {
                break;
            }
            let take = per_block.min((h.samples - self.done) as usize);
            let mut decoded = vec![[0i16; 64]; h.channels];
            for (ch, dec) in decoded.iter_mut().enumerate() {
                let b = &blocks[ch * h.block..(ch + 1) * h.block];
                let scale = i32::from(i16::from_be_bytes([b[0], b[1]]));
                let [mut s1, mut s2] = self.history[ch];
                for (i, out) in dec.iter_mut().take(per_block).enumerate() {
                    let byte = b[2 + i / 2];
                    let nibble = if i % 2 == 0 { byte >> 4 } else { byte & 0x0f };
                    let n = i32::from((nibble << 4) as i8 >> 4);
                    let predicted = (h.coef[0] * s1 + h.coef[1] * s2) >> 12;
                    let s = (n * scale + predicted).clamp(i32::from(i16::MIN), i32::from(i16::MAX));
                    s2 = s1;
                    s1 = s;
                    *out = s as i16;
                }
                self.history[ch] = [s1, s2];
            }
            for i in 0..take {
                for d in &decoded {
                    out.push(f32::from(d[i]) / 32768.0);
                }
            }
            self.pos += group;
            self.done += take as u32;
        }
        if out.is_empty() {
            return Ok(None);
        }
        Ok(Some(AudioFrame {
            sample_rate: h.sample_rate,
            channels: h.channels,
            samples: out,
            pts: None,
            offset,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mono ADX stream of `blocks` blocks of 32 samples, all nibbles `n` and scale `scale`.
    fn stream(blocks: usize, n: u8, scale: i16) -> Vec<u8> {
        let mut d = vec![0x80, 0x00, 0x00, 0x1c, 3, 18, 4, 1];
        d.extend_from_slice(&22050u32.to_be_bytes());
        d.extend_from_slice(&((blocks * 32) as u32).to_be_bytes());
        d.extend_from_slice(&500u16.to_be_bytes());
        d.extend_from_slice(&[3, 0]);
        d.resize(0x1a, 0);
        d.extend_from_slice(b"(c)CRI");
        for _ in 0..blocks {
            d.extend_from_slice(&scale.to_be_bytes());
            d.extend(std::iter::repeat_n(n << 4 | n, 16));
        }
        d
    }

    #[test]
    fn header_and_silence() {
        let d = stream(40, 0, 100);
        assert!(is_adx(&d));
        assert!(!is_adx(b"\xff\xfd\x90\x00"));
        let mut s = AdxStream::new(d, Some(7));
        let h = s.header().unwrap();
        assert_eq!(
            (h.channels, h.sample_rate, h.samples, h.data),
            (1, 22050, 1280, 0x20)
        );
        let f = s.next_frame().unwrap().unwrap();
        assert_eq!(f.samples.len(), FRAME);
        assert!(f.samples.iter().all(|&x| x == 0.0));
        assert_eq!(s.next_frame().unwrap().unwrap().samples.len(), 1280 - FRAME);
        assert!(s.next_frame().unwrap().is_none());
        s.rewind();
        assert!(s.next_frame().unwrap().is_some());
    }

    #[test]
    fn nibbles_are_signed_and_predicted() {
        // Nibble 0xf = −1: the first sample is −scale, later ones add the prediction.
        let mut s = AdxStream::new(stream(1, 0xf, 1000), None);
        let f = s.next_frame().unwrap().unwrap();
        assert_eq!(f.samples[0], -1000.0 / 32768.0);
        assert!(
            f.samples[1] < f.samples[0],
            "prediction continues the slope"
        );
    }
}
