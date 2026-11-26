//! The Dreamcast release's 2D sprite files (docs/re/dreamcast.md §5), loaded by 0x1d644:
//!
//! * `tbl.rom`: the PC's ROM2 of tilemaps ([`crate::cg::Tilemap`]), except that bit 7 of the
//!   width byte selects the tile source. Set: the ids are `cg2.rom` tiles, 8-bit palette indices
//!   like the PC's. Clear: the ids are cells of the `cg1.rom` textures, in direct colour.
//! * `cg2.rom`: the PC `cg.rom` format ([`crate::cg::CgFile`]), 17396 tiles.
//! * `cg1.rom`: a ROM2 of [`Pvrt`] textures of 256×256 texels; cell id `n` is the 16×16 block
//!   `n & 0xff` (row-major, 16 per row) of texture `n >> 8`.

use crate::cg::{TILE_PIXELS, TILE_SIZE};
use crate::error::{FormatError, Result};
use crate::pvr::Pvrt;
use crate::rom2::Rom2;

const WHAT: &str = "Dreamcast tbl.rom";

/// Bit 7 of a Dreamcast tilemap's width byte: the tiles are `cg2.rom` tiles.
pub const INDEXED_FLAG: u8 = 0x80;

/// Texels per side of a `cg1.rom` texture.
pub const CG1_SIZE: usize = 256;
/// Cells per side of a `cg1.rom` texture.
const CELLS_PER_ROW: usize = CG1_SIZE / TILE_SIZE;

/// One Dreamcast tilemap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DcTilemap {
    pub width: u8,
    pub height: u8,
    /// `cg2.rom` tiles (palette indices) when true, else `cg1.rom` cells (direct colour).
    pub indexed: bool,
    /// Row-major tile or cell ids; 0 = empty.
    pub tiles: Vec<u16>,
}

impl DcTilemap {
    pub fn parse(entry: &[u8]) -> Result<Self> {
        let [w, h, ..] = *entry else {
            return Err(FormatError::invalid(WHAT, "entry shorter than 2 bytes"));
        };
        let width = w & !INDEXED_FLAG;
        let n = usize::from(width) * usize::from(h);
        if entry.len() != 2 + n * 2 {
            return Err(FormatError::invalid(
                WHAT,
                format!("size {} for {width}x{h}", entry.len()),
            ));
        }
        let tiles = entry[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        Ok(Self {
            width,
            height: h,
            indexed: w & INDEXED_FLAG != 0,
            tiles,
        })
    }
}

/// Every tilemap of a Dreamcast `tbl.rom`.
pub fn parse_tbl(data: &[u8]) -> Result<Vec<DcTilemap>> {
    Rom2::parse(data)?.iter().map(DcTilemap::parse).collect()
}

/// The `cg1.rom` textures, decoded to RGBA8 on demand.
pub struct Cg1<'a> {
    textures: Vec<Pvrt<'a>>,
}

impl<'a> Cg1<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let textures = Rom2::parse(data)?
            .iter()
            .map(Pvrt::parse)
            .collect::<Result<Vec<_>>>()?;
        if let Some(t) = textures.iter().find(|t| usize::from(t.width) != CG1_SIZE) {
            return Err(FormatError::invalid(
                "Dreamcast cg1.rom",
                format!("a {}² texture", t.width),
            ));
        }
        Ok(Self { textures })
    }

    pub fn len(&self) -> usize {
        self.textures.len()
    }

    pub fn is_empty(&self) -> bool {
        self.textures.is_empty()
    }

    /// Decodes texture `index` to RGBA8 (row-major, the file's row order).
    pub fn texture_rgba8(&self, index: usize) -> Option<Vec<u8>> {
        self.textures.get(index).map(Pvrt::to_rgba8)
    }

    /// Cell `id` of decoded textures (`textures[n]` = [`Self::texture_rgba8`]`(n)`) as 16×16
    /// RGBA8 pixels.
    pub fn cell(textures: &[Vec<u8>], id: u16) -> Option<[[u8; 4]; TILE_PIXELS]> {
        let tex = textures.get(usize::from(id >> 8))?;
        let cell = usize::from(id & 0xff);
        let (cx, cy) = (cell % CELLS_PER_ROW, cell / CELLS_PER_ROW);
        let mut out = [[0u8; 4]; TILE_PIXELS];
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                let at = ((cy * TILE_SIZE + y) * CG1_SIZE + cx * TILE_SIZE + x) * 4;
                out[y * TILE_SIZE + x] = tex.get(at..at + 4)?.try_into().ok()?;
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilemap_flag() {
        let t = DcTilemap::parse(&[0x81, 1, 5, 0]).unwrap();
        assert!(t.indexed);
        assert_eq!((t.width, t.height, t.tiles.as_slice()), (1, 1, &[5][..]));
        assert!(!DcTilemap::parse(&[1, 1, 5, 0]).unwrap().indexed);
        assert!(DcTilemap::parse(&[0x81, 2, 5, 0]).is_err());
    }

    #[test]
    fn cells_address_blocks() {
        // One texture whose pixel (x, y) has red = x, green = y.
        let mut tex = vec![0u8; CG1_SIZE * CG1_SIZE * 4];
        for y in 0..CG1_SIZE {
            for x in 0..CG1_SIZE {
                tex[(y * CG1_SIZE + x) * 4..][..2].copy_from_slice(&[x as u8, y as u8]);
            }
        }
        let c = Cg1::cell(&[tex], 0x0012).unwrap(); // cell 18: column 2, row 1
        assert_eq!(c[0][..2], [32, 16]);
        assert_eq!(c[TILE_PIXELS - 1][..2], [47, 31]);
        assert!(Cg1::cell(&[], 0x0100).is_none());
    }
}
