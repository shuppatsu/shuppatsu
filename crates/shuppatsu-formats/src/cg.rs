//! 2D graphics: `cg.rom` tiles, `tbl.rom` tilemaps and the palettes kept in the exe
//! (docs/re/loaders.md §4b and §9, renderer.md §11).
//!
//! - `cg.rom`: u32 count, count × u32 offset, then tiles. A tile is one type byte and a stream
//!   giving 16×16 palette indices, row-major; index 0 is transparent.
//!   Type 1 is RLE, type 2 the game's LZ grammar applied to pixels.
//! - `tbl.rom`: a `ROM2` of tilemaps, each `u8 w, u8 h, w·h × u16 tile id` (0 = empty).
//! - Palettes: 256 × u32 colours each, copied from blobs in the exe into a 128-entry table
//!   (`0x436720` / `0x436770`). Colour byte order: B, R, G.

use crate::error::{FormatError, Result};
use crate::exe::Exe;
use crate::lz;
use crate::reader::Bytes;
use crate::rom2::Rom2;

pub const TILE_SIZE: usize = 16;
pub const TILE_PIXELS: usize = TILE_SIZE * TILE_SIZE;

/// `cg.rom`: offset table over compressed tiles.
#[derive(Debug, Clone)]
pub struct CgFile<'a> {
    data: &'a [u8],
    offsets: Vec<usize>,
}

impl<'a> CgFile<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self> {
        let b = Bytes::new(data, "cg.rom");
        let count = b.usize32(0)?;
        if count > data.len() / 4 {
            return Err(FormatError::invalid(
                "cg.rom",
                format!("count {count} too large"),
            ));
        }
        let offsets = (0..count)
            .map(|i| b.usize32(4 + i * 4))
            .collect::<Result<Vec<_>>>()?;
        if let Some(&bad) = offsets.iter().find(|&&o| o >= data.len()) {
            return Err(FormatError::invalid(
                "cg.rom",
                format!("tile offset {bad:#x} past EOF"),
            ));
        }
        Ok(Self { data, offsets })
    }

    pub fn len(&self) -> usize {
        self.offsets.len()
    }

    pub fn is_empty(&self) -> bool {
        self.offsets.is_empty()
    }

    /// Decodes tile `index` into 256 palette indices.
    pub fn tile(&self, index: usize) -> Result<[u8; TILE_PIXELS]> {
        let start = *self
            .offsets
            .get(index)
            .ok_or_else(|| FormatError::invalid("cg.rom", format!("no tile {index}")))?;
        decode_tile(&self.data[start..])
    }
}

/// Decodes one tile stream (type byte + data).
pub fn decode_tile(stream: &[u8]) -> Result<[u8; TILE_PIXELS]> {
    let kind = *stream.first().ok_or(FormatError::Truncated {
        what: "cg tile",
        offset: 0,
        need: 1,
        len: 0,
    })?;
    let pixels = match kind {
        1 => decode_rle(stream, 1)?,
        2 => lz::decode_tokens(stream, 1, TILE_PIXELS)?.0,
        _ => {
            return Err(FormatError::invalid(
                "cg tile",
                format!("unknown type {kind}"),
            ));
        }
    };
    let mut out = [0u8; TILE_PIXELS];
    out.copy_from_slice(&pixels);
    Ok(out)
}

/// Type 1: `b < 0x80` → run of `b + 1` copies of the next byte; `b >= 0x80` → `(b & 0x7f) + 1`
/// literal bytes.
fn decode_rle(stream: &[u8], mut pos: usize) -> Result<Vec<u8>> {
    let b = Bytes::new(stream, "cg RLE tile");
    let mut out = Vec::with_capacity(TILE_PIXELS);
    while out.len() < TILE_PIXELS {
        let token = b.u8(pos)?;
        pos += 1;
        if token < 0x80 {
            let value = b.u8(pos)?;
            pos += 1;
            out.extend(std::iter::repeat_n(value, token as usize + 1));
        } else {
            let len = (token & 0x7f) as usize + 1;
            out.extend_from_slice(b.slice(pos, len)?);
            pos += len;
        }
    }
    out.truncate(TILE_PIXELS);
    Ok(out)
}

/// A `tbl.rom` tilemap: `width × height` tiles of 16×16 pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tilemap {
    pub width: u8,
    pub height: u8,
    /// Row-major cg tile ids; 0 = empty cell.
    pub tiles: Vec<u16>,
}

impl Tilemap {
    pub fn parse(entry: &[u8]) -> Result<Self> {
        let b = Bytes::new(entry, "tbl.rom tilemap");
        let width = b.u8(0)?;
        let height = b.u8(1)?;
        let n = width as usize * height as usize;
        let raw = b.slice(2, n * 2)?;
        if entry.len() != 2 + n * 2 {
            return Err(FormatError::invalid(
                "tbl.rom tilemap",
                format!("size {} for {width}x{height}", entry.len()),
            ));
        }
        let tiles = raw
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| u16::from_le_bytes(c))
            .collect();
        Ok(Self {
            width,
            height,
            tiles,
        })
    }

    /// Renders to palette indices (`width·16 × height·16`, row-major).
    pub fn render_indices(&self, cg: &CgFile<'_>) -> Result<Vec<u8>> {
        let w = self.width as usize * TILE_SIZE;
        let mut out = vec![0u8; w * self.height as usize * TILE_SIZE];
        for (i, &id) in self.tiles.iter().enumerate() {
            if id == 0 {
                continue;
            }
            let tile = cg.tile(id as usize)?;
            let (tx, ty) = (i % self.width as usize, i / self.width as usize);
            for row in 0..TILE_SIZE {
                let dst = (ty * TILE_SIZE + row) * w + tx * TILE_SIZE;
                out[dst..dst + TILE_SIZE]
                    .copy_from_slice(&tile[row * TILE_SIZE..(row + 1) * TILE_SIZE]);
            }
        }
        Ok(out)
    }
}

/// All tilemaps of `tbl.rom`.
pub fn parse_tbl(data: &[u8]) -> Result<Vec<Tilemap>> {
    Rom2::parse(data)?.iter().map(Tilemap::parse).collect()
}

/// A 256-colour palette as stored in the exe: u32 per colour, bytes B, R, G, (unused).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Palette(pub [u32; 256]);

impl Palette {
    pub const BYTES: usize = 256 * 4;

    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let b = Bytes::new(bytes, "palette");
        let mut colours = [0u32; 256];
        for (i, c) in colours.iter_mut().enumerate() {
            *c = b.u32(i * 4)?;
        }
        Ok(Self(colours))
    }

    /// RGBA8 for palette index `i`; index 0 is transparent (sprite colour key).
    pub fn rgba(&self, i: u8) -> [u8; 4] {
        if i == 0 {
            return [0, 0, 0, 0];
        }
        let [b, r, g, _] = self.0[i as usize].to_le_bytes();
        [r, g, b, 255]
    }

    pub fn indices_to_rgba8(&self, indices: &[u8]) -> Vec<u8> {
        indices.iter().flat_map(|&i| self.rgba(i)).collect()
    }
}

/// Palette blobs set by GAME_INIT (0x40e910): (palette slot, source VA). Small verified
/// constants; the colours themselves are read from the user's exe.
const INIT_PALETTES: &[(u8, u32)] = &[
    (1, 0x4636c0),
    (4, 0x488290),
    (5, 0x489e90),
    (6, 0x48a290),
    (7, 0x489290),
    (8, 0x487e90),
    (9, 0x487a90),
    (10, 0x48aa90),
    (11, 0x488e90),
    (12, 0x487690),
    (13, 0x489690),
    (14, 0x489a90),
    (15, 0x488690),
    (16, 0x488a90),
    (17, 0x48a690),
    (18, 0x463740),
    (24, 0x48ae90),
    (25, 0x48b290),
    (26, 0x48b690),
];

pub fn init_palettes(exe: &Exe<'_>) -> Result<Vec<(u8, Palette)>> {
    INIT_PALETTES
        .iter()
        .map(|&(slot, va)| Ok((slot, Palette::parse(exe.bytes_at(va, Palette::BYTES)?)?)))
        .collect()
}

/// Palettes that belong to the art rather than to the game's 128 palette slots: written by the
/// port's import into a converted `cg.rom` for sprites that come in direct colour (the
/// Dreamcast release, docs/re/dreamcast.md §3.2). A tilemap listed here is drawn with its own
/// palette whatever palette its slot names. Not in any original file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtPalettes {
    pub palettes: Vec<Palette>,
    /// `(tilemap id, index into palettes)`.
    pub tilemaps: Vec<(u16, u8)>,
}

/// Ends a `cg.rom` that carries [`ArtPalettes`]: `… tiles, [art palettes], u32 trailer length,
/// magic`. The trailer: `u32 n, n × 256 × u32 colour, u32 m, m × (u16 tilemap, u8 palette, u8 0)`.
pub const ART_PALETTE_MAGIC: &[u8; 8] = b"SHPARTPL";

impl CgFile<'_> {
    /// The art palettes of a converted `cg.rom`; `None` for an original one.
    pub fn art_palettes(&self) -> Result<Option<ArtPalettes>> {
        let d = self.data;
        if !d.ends_with(ART_PALETTE_MAGIC) || d.len() < 12 {
            return Ok(None);
        }
        let end = d.len() - 12;
        let b = Bytes::new(d, "cg.rom art palettes");
        let len = b.usize32(end)?;
        let start = end
            .checked_sub(len)
            .ok_or_else(|| FormatError::invalid("cg.rom", "art palette trailer past the start"))?;
        let t = Bytes::new(&d[start..end], "cg.rom art palettes");
        let n = t.usize32(0)?;
        let palettes = (0..n)
            .map(|i| Palette::parse(t.slice(4 + i * Palette::BYTES, Palette::BYTES)?))
            .collect::<Result<Vec<_>>>()?;
        let at = 4 + n * Palette::BYTES;
        let m = t.usize32(at)?;
        let tilemaps = (0..m)
            .map(|i| Ok((t.u16(at + 4 + i * 4)?, t.u8(at + 6 + i * 4)?)))
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(ArtPalettes { palettes, tilemaps }))
    }
}

/// Encodes a tile as type 1 (runs and literals; see [`decode_tile`]).
pub fn encode_tile(pixels: &[u8; TILE_PIXELS]) -> Vec<u8> {
    let mut out = vec![1u8];
    let mut i = 0;
    let run_at = |i: usize| {
        let v = pixels[i];
        pixels[i..]
            .iter()
            .take(128)
            .take_while(|&&p| p == v)
            .count()
    };
    while i < TILE_PIXELS {
        let run = run_at(i);
        if run >= 3 {
            out.extend_from_slice(&[(run - 1) as u8, pixels[i]]);
            i += run;
            continue;
        }
        let start = i;
        while i < TILE_PIXELS && i - start < 128 && run_at(i) < 3 {
            i += 1;
        }
        out.push(0x80 | (i - start - 1) as u8);
        out.extend_from_slice(&pixels[start..i]);
    }
    out
}

/// Writes a `cg.rom` of `tiles` (tile 0 included, as in the originals), with `art` palettes
/// in a trailer when given.
pub fn write_cg(tiles: &[[u8; TILE_PIXELS]], art: Option<&ArtPalettes>) -> Vec<u8> {
    let encoded: Vec<Vec<u8>> = tiles.iter().map(encode_tile).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&(tiles.len() as u32).to_le_bytes());
    let mut at = 4 + 4 * tiles.len();
    for e in &encoded {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        at += e.len();
    }
    for e in &encoded {
        out.extend_from_slice(e);
    }
    if let Some(art) = art {
        let mut t = Vec::new();
        t.extend_from_slice(&(art.palettes.len() as u32).to_le_bytes());
        for p in &art.palettes {
            for c in p.0 {
                t.extend_from_slice(&c.to_le_bytes());
            }
        }
        t.extend_from_slice(&(art.tilemaps.len() as u32).to_le_bytes());
        for &(map, pal) in &art.tilemaps {
            t.extend_from_slice(&map.to_le_bytes());
            t.extend_from_slice(&[pal, 0]);
        }
        out.extend_from_slice(&t);
        out.extend_from_slice(&(t.len() as u32).to_le_bytes());
        out.extend_from_slice(ART_PALETTE_MAGIC);
    }
    out
}

/// Writes a `tbl.rom` of `maps`.
pub fn write_tbl(maps: &[Tilemap]) -> Vec<u8> {
    let entries: Vec<Vec<u8>> = maps
        .iter()
        .map(|m| {
            let mut e = vec![m.width, m.height];
            for t in &m.tiles {
                e.extend_from_slice(&t.to_le_bytes());
            }
            e
        })
        .collect();
    crate::rom2::write(&entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle_tile() {
        // 128 pixels of 5, then 128 of 0, as four 64-pixel runs (token 63 = run of 64).
        let mut s = vec![1];
        for v in [5u8, 5, 0, 0] {
            s.extend_from_slice(&[63, v]);
        }
        let t = decode_tile(&s).unwrap();
        assert!(t[..128].iter().all(|&p| p == 5));
        assert!(t[128..].iter().all(|&p| p == 0));
    }

    #[test]
    fn lz_tile() {
        // literal 1, then copy 255 at distance 1 (two tokens: 127+1 and 126+1)
        let s = [2, 0x80, 9, 0x7f, 0, 0x7e, 0];
        assert_eq!(decode_tile(&s).unwrap(), [9u8; 256]);
    }

    #[test]
    fn encoded_tiles_decode_back() {
        let mut t = [0u8; TILE_PIXELS];
        for (i, p) in t.iter_mut().enumerate() {
            *p = match i {
                0..40 => 0,
                40..43 => 7,
                43..100 => (i % 5) as u8,
                _ => 9,
            };
        }
        for tile in [
            t,
            [0; TILE_PIXELS],
            [5; TILE_PIXELS],
            std::array::from_fn(|i| i as u8),
        ] {
            assert_eq!(decode_tile(&encode_tile(&tile)).unwrap(), tile);
        }
    }

    #[test]
    fn written_files_read_back_with_art_palettes() {
        let tiles = [[0u8; TILE_PIXELS], [3; TILE_PIXELS]];
        let art = ArtPalettes {
            palettes: vec![Palette(std::array::from_fn(|i| i as u32))],
            tilemaps: vec![(4, 0)],
        };
        let data = write_cg(&tiles, Some(&art));
        let cg = CgFile::parse(&data).unwrap();
        assert_eq!(cg.tile(1).unwrap(), tiles[1]);
        assert_eq!(cg.art_palettes().unwrap(), Some(art));
        let plain = write_cg(&tiles, None);
        assert_eq!(CgFile::parse(&plain).unwrap().art_palettes().unwrap(), None);
        let maps = vec![Tilemap {
            width: 1,
            height: 1,
            tiles: vec![1],
        }];
        assert_eq!(parse_tbl(&write_tbl(&maps)).unwrap(), maps);
    }

    #[test]
    fn tilemap_size_check() {
        assert!(Tilemap::parse(&[1, 1, 3, 0]).is_ok());
        assert!(Tilemap::parse(&[1, 1, 3, 0, 0]).is_err());
    }

    #[test]
    fn palette_byte_order() {
        let mut bytes = vec![0u8; Palette::BYTES];
        bytes[4..8].copy_from_slice(&[0x10, 0x20, 0x30, 0]); // index 1: B=0x10 R=0x20 G=0x30
        let p = Palette::parse(&bytes).unwrap();
        assert_eq!(p.rgba(1), [0x20, 0x30, 0x10, 255]);
        assert_eq!(p.rgba(0), [0, 0, 0, 0]);
    }
}
