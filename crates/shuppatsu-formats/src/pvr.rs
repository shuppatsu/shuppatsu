//! PowerVR (Dreamcast) textures: the `PVRT` chunks in the Dreamcast release's `TEX*.ROM` and
//! 2D `CG*.ROM` files (docs/re/dreamcast.md §4).
//!
//! ```text
//! "PVRT", u32 length (bytes after this field),
//! u8 pixel format, u8 data format, u16 0, u16 width, u16 height, texel data
//! ```
//!
//! Pixel formats: 0 = ARGB1555, 1 = RGB565, 2 = ARGB4444. Data formats used by the disc:
//! 1 = twiddled, 3 = vector-quantised (VQ) twiddled. Neither carries mipmaps.
//!
//! *Twiddled* texels are stored in Morton order: the texel at (x, y) is at the index whose bits
//! interleave y (even bits) and x (odd bits). A VQ texture is a 256-entry codebook of 2×2 texel
//! blocks (4 × u16 each, in twiddled order: top-left, bottom-left, top-right, bottom-right)
//! followed by one byte per 2×2 block, the blocks in twiddled order.

use crate::error::{FormatError, Result};
use crate::reader::Bytes;

const WHAT: &str = "PVR texture";

/// Texel colour formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PixelFormat {
    Argb1555,
    Rgb565,
    Argb4444,
}

/// How texels are stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataFormat {
    Twiddled,
    Vq,
}

/// One parsed `PVRT` chunk, borrowing its texel data.
#[derive(Debug, Clone)]
pub struct Pvrt<'a> {
    pub pixel: PixelFormat,
    pub data: DataFormat,
    pub width: u16,
    pub height: u16,
    texels: &'a [u8],
    /// Bytes the chunk takes in its file (header included).
    pub size: usize,
}

impl<'a> Pvrt<'a> {
    /// Parses the chunk at the start of `data` (trailing bytes are ignored).
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let b = Bytes::new(data, WHAT);
        if b.array::<4>(0)? != *b"PVRT" {
            return Err(FormatError::BadMagic {
                what: WHAT,
                found: b.array::<4>(0)?.to_vec(),
            });
        }
        let length = b.usize32(4)?;
        let pixel = match b.u8(8)? {
            0 => PixelFormat::Argb1555,
            1 => PixelFormat::Rgb565,
            2 => PixelFormat::Argb4444,
            p => return Err(FormatError::invalid(WHAT, format!("pixel format {p}"))),
        };
        let format = b.u8(9)?;
        let data_format = match format {
            1 => DataFormat::Twiddled,
            3 => DataFormat::Vq,
            f => return Err(FormatError::invalid(WHAT, format!("data format {f}"))),
        };
        let width = b.u16(12)?;
        let height = b.u16(14)?;
        if width != height || !width.is_power_of_two() || width < 8 {
            return Err(FormatError::invalid(
                WHAT,
                format!("{width}×{height} is not a square power of two"),
            ));
        }
        let n = usize::from(width) * usize::from(height);
        let need = match data_format {
            DataFormat::Twiddled => n * 2,
            DataFormat::Vq => 256 * 8 + n / 4,
        };
        if length < 8 + need {
            return Err(FormatError::invalid(
                WHAT,
                format!(
                    "{width}×{height} needs {need} texel bytes, chunk has {}",
                    length - 8
                ),
            ));
        }
        Ok(Self {
            pixel,
            data: data_format,
            width,
            height,
            texels: b.slice(16, need)?,
            size: 8 + length,
        })
    }

    /// The raw u16 texels in row-major order, top row first, in [`Self::pixel`] format.
    pub fn texels(&self) -> Vec<u16> {
        let w = usize::from(self.width);
        let mut out = vec![0u16; w * w];
        let word = |b: &[u8], i: usize| u16::from_le_bytes([b[i * 2], b[i * 2 + 1]]);
        match self.data {
            DataFormat::Twiddled => {
                for y in 0..w {
                    for x in 0..w {
                        out[y * w + x] = word(self.texels, twiddle(x, y));
                    }
                }
            }
            DataFormat::Vq => {
                let (book, index) = self.texels.split_at(256 * 8);
                let half = w / 2;
                for by in 0..half {
                    for bx in 0..half {
                        let entry = usize::from(index[twiddle(bx, by)]);
                        for (i, (dx, dy)) in
                            [(0, 0), (0, 1), (1, 0), (1, 1)].into_iter().enumerate()
                        {
                            out[(by * 2 + dy) * w + bx * 2 + dx] = word(book, entry * 4 + i);
                        }
                    }
                }
            }
        }
        out
    }

    /// The texture as RGBA8, row-major, top row first.
    pub fn to_rgba8(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(usize::from(self.width).pow(2) * 4);
        for t in self.texels() {
            out.extend_from_slice(&rgba8(self.pixel, t));
        }
        out
    }
}

/// The Morton index of (x, y): y's bits at the even positions, x's at the odd ones.
pub fn twiddle(x: usize, y: usize) -> usize {
    let spread = |mut v: usize| {
        let mut out = 0;
        let mut bit = 0;
        while v != 0 {
            out |= (v & 1) << (2 * bit);
            v >>= 1;
            bit += 1;
        }
        out
    };
    spread(y) | (spread(x) << 1)
}

/// One texel as RGBA8 (5- and 6-bit channels widened by repeating their top bits).
pub fn rgba8(format: PixelFormat, t: u16) -> [u8; 4] {
    let widen5 = |v: u16| ((v << 3) | (v >> 2)) as u8;
    let widen6 = |v: u16| ((v << 2) | (v >> 4)) as u8;
    let widen4 = |v: u16| (v * 17) as u8;
    match format {
        PixelFormat::Argb1555 => [
            widen5((t >> 10) & 31),
            widen5((t >> 5) & 31),
            widen5(t & 31),
            if t & 0x8000 != 0 { 255 } else { 0 },
        ],
        PixelFormat::Rgb565 => [widen5(t >> 11), widen6((t >> 5) & 63), widen5(t & 31), 255],
        PixelFormat::Argb4444 => [
            widen4((t >> 8) & 15),
            widen4((t >> 4) & 15),
            widen4(t & 15),
            widen4(t >> 12),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(pixel: u8, format: u8, size: u16, texels: &[u8]) -> Vec<u8> {
        let mut c = b"PVRT".to_vec();
        c.extend_from_slice(&(8 + texels.len() as u32).to_le_bytes());
        c.extend_from_slice(&[pixel, format, 0, 0]);
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(texels);
        c
    }

    #[test]
    fn twiddle_order() {
        assert_eq!(twiddle(0, 0), 0);
        assert_eq!(twiddle(0, 1), 1);
        assert_eq!(twiddle(1, 0), 2);
        assert_eq!(twiddle(1, 1), 3);
        assert_eq!(twiddle(2, 0), 8);
        assert_eq!(twiddle(3, 3), 15);
    }

    #[test]
    fn decodes_twiddled_texels() {
        // Each texel holds its own (x, y) so the order is visible.
        let mut texels = vec![0u8; 8 * 8 * 2];
        for y in 0..8 {
            for x in 0..8 {
                let v = (y * 8 + x) as u16;
                texels[twiddle(x, y) * 2..][..2].copy_from_slice(&v.to_le_bytes());
            }
        }
        let data = chunk(1, 1, 8, &texels);
        let t = Pvrt::parse(&data).unwrap();
        assert_eq!(t.size, data.len());
        assert_eq!(t.texels(), (0..64).collect::<Vec<u16>>());
    }

    #[test]
    fn decodes_vq_blocks() {
        let mut book = vec![0u8; 256 * 8];
        // Entry 1: TL=1, BL=2, TR=3, BR=4.
        for (i, v) in [1u16, 2, 3, 4].into_iter().enumerate() {
            book[8 + i * 2..][..2].copy_from_slice(&v.to_le_bytes());
        }
        let mut index = vec![0u8; 16]; // 8×8 → 4×4 blocks
        index[twiddle(1, 0)] = 1; // the block at (1, 0): texels (2..4, 0..2)
        let data = chunk(1, 3, 8, &[book, index].concat());
        let t = Pvrt::parse(&data).unwrap().texels();
        assert_eq!([t[2], t[3], t[8 + 2], t[8 + 3]], [1, 3, 2, 4]);
        assert_eq!(t[0], 0);
    }

    #[test]
    fn colours() {
        assert_eq!(rgba8(PixelFormat::Argb1555, 0xffff), [255, 255, 255, 255]);
        assert_eq!(rgba8(PixelFormat::Argb1555, 0x7c00), [255, 0, 0, 0]);
        assert_eq!(rgba8(PixelFormat::Rgb565, 0x07e0), [0, 255, 0, 255]);
        assert_eq!(rgba8(PixelFormat::Argb4444, 0xf00f), [0, 0, 255, 255]);
    }

    #[test]
    fn rejects_bad_chunks() {
        assert!(Pvrt::parse(b"PVRX\0\0\0\0").is_err());
        assert!(Pvrt::parse(&chunk(7, 1, 8, &[0; 128])).is_err());
        assert!(Pvrt::parse(&chunk(1, 1, 8, &[0; 100])).is_err());
    }
}
