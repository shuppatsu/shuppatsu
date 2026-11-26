//! `TEX*.ROM` of the Dreamcast release → the PC layout ([`crate::tex`]).
//!
//! The Dreamcast file has the PC file's header and rectangle table byte for byte, then one
//! `PVRT` chunk per page instead of raw RGB565 (docs/re/dreamcast.md §4). Rows are stored in the
//! PC's order (bottom-up), so a page converts texel for texel:
//!
//! * RGB565 pages are copied as they are;
//! * ARGB1555 pages become RGB565 with alpha 0 as the PC's colour key `0x0000`, and an opaque
//!   texel that would come out as `0x0000` gets the nearest opaque value `0x0020`;
//! * a page larger than [`PC_MAX_PAGE`] (one 1024² page in `TEXR3.ROM`, 512² on the PC) is
//!   halved by a 2×2 box filter.
//!
//! Evidence: every page of all 15 files decodes to within VQ noise of the PC page (mean
//! absolute error under 10 per texel, summed over R, G and B), and the colour key agrees on
//! 99.9 % of 1555 texels (`shuppatsu-tools dreamcast compare-tex`). **confirmed**

use crate::error::{FormatError, Result};
use crate::pvr::{PixelFormat, Pvrt, rgba8};

const WHAT: &str = "Dreamcast TEX*.ROM";

/// The opaque colour closest to the colour key (the lowest green bit).
const OPAQUE_BLACK: u16 = 0x0020;

/// The largest page of the PC files.
pub const PC_MAX_PAGE: u16 = 512;

/// Converts a Dreamcast `TEX*.ROM` into the PC file format.
pub fn convert(dc: &[u8]) -> Result<Vec<u8>> {
    let header = dc
        .get(..4)
        .ok_or(FormatError::invalid(WHAT, "shorter than its header"))?;
    let rects = usize::from(u16::from_le_bytes([header[0], header[1]]));
    let pages = usize::from(u16::from_le_bytes([header[2], header[3]]));
    let table = 4 + rects * 8;
    let mut out = dc
        .get(..table)
        .ok_or(FormatError::invalid(
            WHAT,
            "shorter than its rectangle table",
        ))?
        .to_vec();
    let mut pos = table;
    for page in 0..pages {
        let chunk = dc
            .get(pos..)
            .ok_or(FormatError::invalid(WHAT, "ends before its last page"))?;
        let t = Pvrt::parse(chunk)?;
        pos += t.size;
        let texels = to_rgb565(&t);
        let (size, texels) = if t.width > PC_MAX_PAGE {
            if t.width != PC_MAX_PAGE * 2 {
                return Err(FormatError::invalid(
                    WHAT,
                    format!("page {page}: {}² is over twice the PC's largest", t.width),
                ));
            }
            (PC_MAX_PAGE, halve(&texels, usize::from(t.width)))
        } else {
            (t.width, texels)
        };
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        for p in texels {
            out.extend_from_slice(&p.to_le_bytes());
        }
    }
    // The Dreamcast files are padded to 32 bytes; anything else after the pages is an error.
    if dc[pos..].iter().any(|&b| b != 0) || dc.len() - pos >= 32 {
        return Err(FormatError::invalid(WHAT, "data after the last page"));
    }
    Ok(out)
}

/// A page's texels as the PC's RGB565 with colour key 0.
pub fn to_rgb565(t: &Pvrt) -> Vec<u16> {
    let texels = t.texels();
    match t.pixel {
        PixelFormat::Rgb565 => texels,
        PixelFormat::Argb1555 | PixelFormat::Argb4444 => texels
            .into_iter()
            .map(|p| {
                let [r, g, b, a] = rgba8(t.pixel, p);
                if a < 128 {
                    return 0;
                }
                let v = (u16::from(r >> 3) << 11) | (u16::from(g >> 2) << 5) | u16::from(b >> 3);
                if v == 0 { OPAQUE_BLACK } else { v }
            })
            .collect(),
    }
}

/// Halves an RGB565 page with a 2×2 box filter; a block with more keyed than opaque texels
/// stays keyed.
fn halve(texels: &[u16], size: usize) -> Vec<u16> {
    let half = size / 2;
    let mut out = Vec::with_capacity(half * half);
    for y in 0..half {
        for x in 0..half {
            let block = [
                texels[2 * y * size + 2 * x],
                texels[2 * y * size + 2 * x + 1],
                texels[(2 * y + 1) * size + 2 * x],
                texels[(2 * y + 1) * size + 2 * x + 1],
            ];
            let opaque: Vec<u16> = block.into_iter().filter(|&p| p != 0).collect();
            if opaque.len() < 2 {
                out.push(0);
                continue;
            }
            let n = opaque.len() as u32;
            let sum = |shift: u16, mask: u16| -> u16 {
                (opaque
                    .iter()
                    .map(|&p| u32::from((p >> shift) & mask))
                    .sum::<u32>()
                    / n) as u16
            };
            let v = (sum(11, 31) << 11) | (sum(5, 63) << 5) | sum(0, 31);
            out.push(if v == 0 { OPAQUE_BLACK } else { v });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pvr::twiddle;
    use crate::tex::TexFile;

    fn page(pixel: u8, size: u16, texels: impl Fn(usize, usize) -> u16) -> Vec<u8> {
        let n = usize::from(size);
        let mut data = vec![0u8; n * n * 2];
        for y in 0..n {
            for x in 0..n {
                data[twiddle(x, y) * 2..][..2].copy_from_slice(&texels(x, y).to_le_bytes());
            }
        }
        let mut c = b"PVRT".to_vec();
        c.extend_from_slice(&(8 + data.len() as u32).to_le_bytes());
        c.extend_from_slice(&[pixel, 1, 0, 0]);
        c.extend_from_slice(&size.to_le_bytes());
        c.extend_from_slice(&size.to_le_bytes());
        c.extend(data);
        c
    }

    #[test]
    fn converts_pages_and_keeps_the_table() {
        let mut dc = vec![1, 0, 2, 0, 7, 0, 1, 0, 0, 0, 7, 7];
        dc.extend(page(1, 8, |x, y| (y * 8 + x) as u16));
        // 1555: keyed, opaque black, opaque white.
        dc.extend(page(0, 8, |x, _| [0x0000, 0x8000, 0xffff][x % 3]));
        dc.extend([0u8; 4]); // padding
        let pc = convert(&dc).unwrap();
        assert_eq!(pc[..12], dc[..12]);
        let file = TexFile::parse(&pc).unwrap();
        assert_eq!(file.rects[0].page, 1);
        assert_eq!(file.pages[0].pixels, (0..64).collect::<Vec<u16>>());
        assert_eq!(file.pages[1].pixels[..3], [0, OPAQUE_BLACK, 0xffff]);
    }

    #[test]
    fn halves_oversized_pages() {
        let mut dc = vec![0, 0, 1, 0];
        // Left half white, right half keyed.
        dc.extend(page(0, 1024, |x, _| if x < 512 { 0xffff } else { 0 }));
        let pc = convert(&dc).unwrap();
        let file = TexFile::parse(&pc).unwrap();
        assert_eq!(file.pages[0].width, PC_MAX_PAGE);
        assert_eq!(file.pages[0].pixels[255..257], [0xffff, 0]);
    }

    #[test]
    fn rejects_trailing_data() {
        let mut dc = vec![0, 0, 1, 0];
        dc.extend(page(1, 8, |_, _| 0));
        dc.push(1);
        assert!(convert(&dc).is_err());
    }
}
