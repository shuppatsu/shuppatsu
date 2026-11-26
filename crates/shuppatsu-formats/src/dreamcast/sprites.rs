//! The Dreamcast release's 2D sprites → the PC's `tbl.rom` and `cg.rom` ([`crate::cg`];
//! docs/re/dreamcast.md §3.1, §3.2, §5).
//!
//! The converted `tbl.rom` has the PC's sprite ids ([`Map::dc_sprite`]), then the
//! Dreamcast-only sprites. Its tiles are the Dreamcast `cg2.rom` tiles (palette indices, the
//! PC's format) followed by tiles made from the direct-colour `cg1.rom` cells:
//!
//! * a sprite the map lists under `quantise` is re-indexed into that PC palette (read from the
//!   image [`super::exe::synthesize`] builds), each pixel to the nearest colour;
//! * a sprite listed under `own-palette` gets a palette of its own, shared by a run of
//!   consecutive sprites (up to [`GROUP`]), made by median cut and stored in `cg.rom`'s
//!   [`ArtPalettes`] trailer;
//! * a PC sprite the Dreamcast lacks is an empty 0×0 tilemap.

use std::collections::HashMap;

use super::cg::{Cg1, DcTilemap, parse_tbl as parse_dc_tbl};
use super::map::Map;
use crate::cg::{
    ArtPalettes, CgFile, Palette, TILE_PIXELS, TILE_SIZE, Tilemap, write_cg, write_tbl,
};
use crate::error::{FormatError, Result};
use crate::exe::Exe;

/// Most sprites sharing one palette of their own.
pub const GROUP: usize = 8;
/// Palette indices available to art (0 is transparent).
const COLOURS: usize = 255;

/// The converted `tbl.rom` and `cg.rom`.
pub struct Converted {
    pub tbl: Vec<u8>,
    pub cg: Vec<u8>,
}

/// Converts the Dreamcast's `TBL.ROM`, `CG1.ROM` and `CG2.ROM`; `image` is the PC-layout exe
/// image (palettes of `quantise` sprites).
pub fn convert(
    tbl: &[u8],
    cg1: &[u8],
    cg2: &[u8],
    map: &Map,
    image: &Exe<'_>,
) -> Result<Converted> {
    let dc_maps = parse_dc_tbl(tbl)?;
    let cg2 = CgFile::parse(cg2)?;
    let cg1 = Cg1::parse(cg1)?;
    let textures: Vec<Vec<u8>> = (0..cg1.len())
        .map(|i| cg1.texture_rgba8(i).expect("in range"))
        .collect();
    let mut tiles: Vec<[u8; TILE_PIXELS]> =
        (0..cg2.len()).map(|i| cg2.tile(i)).collect::<Result<_>>()?;
    let mut known: HashMap<[u8; TILE_PIXELS], u16> = HashMap::new();

    // Palettes of their own, by groups of consecutive sprites.
    let mut own: Vec<Vec<u16>> = Vec::new();
    for &id in &map.own_palette {
        match own.last_mut() {
            Some(g) if g.len() < GROUP && g.last() == Some(&(id - 1)) => g.push(id),
            _ => own.push(vec![id]),
        }
    }
    let mut art = ArtPalettes::default();
    let mut own_palette: HashMap<u16, usize> = HashMap::new();
    for group in &own {
        let mut colours: HashMap<[u8; 3], u32> = HashMap::new();
        for &id in group {
            let dc = dc_of(map, &dc_maps, id)?;
            for px in render(dc, &textures)? {
                if px[3] >= 128 {
                    *colours.entry([px[0], px[1], px[2]]).or_default() += 1;
                }
            }
        }
        let k = art.palettes.len();
        art.palettes.push(median_cut(&colours));
        for &id in group {
            own_palette.insert(id, k);
            art.tilemaps
                .push((id, u8::try_from(k).map_err(|_| too_many())?));
        }
    }

    let mut out_maps = Vec::with_capacity(map.sprite_count());
    for id in 0..map.sprite_count() {
        let id = u16::try_from(id).map_err(|_| too_many())?;
        let Some(dc_id) = map.dc_sprite(id) else {
            out_maps.push(Tilemap {
                width: 0,
                height: 0,
                tiles: Vec::new(),
            });
            continue;
        };
        let dc = dc_maps.get(usize::from(dc_id)).ok_or_else(|| {
            FormatError::invalid("Dreamcast tbl.rom", format!("no sprite {dc_id:#x}"))
        })?;
        if dc.indexed {
            out_maps.push(Tilemap {
                width: dc.width,
                height: dc.height,
                tiles: dc.tiles.clone(),
            });
            continue;
        }
        let palette = if let Some(k) = own_palette.get(&id) {
            art.palettes[*k].clone()
        } else if let Some(&(_, va)) = map.quantise.iter().find(|q| q.0 == id) {
            Palette::parse(image.bytes_at(va, Palette::BYTES)?)?
        } else {
            return Err(FormatError::invalid(
                "dreamcast map",
                format!("direct-colour sprite {id:#x} has no palette"),
            ));
        };
        let indices = quantise(&render(dc, &textures)?, &palette);
        let w = usize::from(dc.width) * TILE_SIZE;
        let mut ids = Vec::with_capacity(dc.tiles.len());
        for t in 0..dc.tiles.len() {
            let (tx, ty) = (t % usize::from(dc.width), t / usize::from(dc.width));
            let mut tile = [0u8; TILE_PIXELS];
            for y in 0..TILE_SIZE {
                let at = (ty * TILE_SIZE + y) * w + tx * TILE_SIZE;
                tile[y * TILE_SIZE..][..TILE_SIZE].copy_from_slice(&indices[at..at + TILE_SIZE]);
            }
            if tile.iter().all(|&p| p == 0) {
                ids.push(0);
                continue;
            }
            let next = u16::try_from(tiles.len()).map_err(|_| too_many())?;
            let tid = *known.entry(tile).or_insert_with(|| {
                tiles.push(tile);
                next
            });
            ids.push(tid);
        }
        out_maps.push(Tilemap {
            width: dc.width,
            height: dc.height,
            tiles: ids,
        });
    }
    let art = (!art.tilemaps.is_empty()).then_some(&art);
    Ok(Converted {
        tbl: write_tbl(&out_maps),
        cg: write_cg(&tiles, art),
    })
}

fn too_many() -> FormatError {
    FormatError::invalid("Dreamcast sprites", "more than 65535 tiles or 255 palettes")
}

fn dc_of<'m>(map: &Map, maps: &'m [DcTilemap], id: u16) -> Result<&'m DcTilemap> {
    map.dc_sprite(id)
        .and_then(|d| maps.get(usize::from(d)))
        .ok_or_else(|| {
            FormatError::invalid(
                "dreamcast map",
                format!("sprite {id:#x} has no Dreamcast art"),
            )
        })
}

/// A direct-colour tilemap as RGBA8 pixels (`w·16 × h·16`, row-major).
fn render(m: &DcTilemap, textures: &[Vec<u8>]) -> Result<Vec<[u8; 4]>> {
    let w = usize::from(m.width) * TILE_SIZE;
    let mut px = vec![[0u8; 4]; w * usize::from(m.height) * TILE_SIZE];
    for (i, &id) in m.tiles.iter().enumerate() {
        if id == 0 {
            continue;
        }
        let cell = Cg1::cell(textures, id)
            .ok_or_else(|| FormatError::invalid("Dreamcast cg1.rom", format!("no cell {id:#x}")))?;
        let (tx, ty) = (i % usize::from(m.width), i / usize::from(m.width));
        for y in 0..TILE_SIZE {
            for x in 0..TILE_SIZE {
                px[(ty * TILE_SIZE + y) * w + tx * TILE_SIZE + x] = cell[y * TILE_SIZE + x];
            }
        }
    }
    Ok(px)
}

/// Each pixel to the index of the nearest colour of `palette` (1..=255; transparent → 0).
fn quantise(px: &[[u8; 4]], palette: &Palette) -> Vec<u8> {
    let colours: Vec<[i32; 3]> = (0..=255u8)
        .map(|i| {
            let [r, g, b, _] = palette.rgba(i);
            [i32::from(r), i32::from(g), i32::from(b)]
        })
        .collect();
    let mut memo: HashMap<[u8; 3], u8> = HashMap::new();
    px.iter()
        .map(|p| {
            if p[3] < 128 {
                return 0;
            }
            *memo.entry([p[0], p[1], p[2]]).or_insert_with(|| {
                let c = [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])];
                (1..=255u8)
                    .min_by_key(|&i| {
                        let q = colours[usize::from(i)];
                        (0..3).map(|k| (q[k] - c[k]).pow(2)).sum::<i32>()
                    })
                    .expect("255 candidates")
            })
        })
        .collect()
}

/// A palette of at most 255 colours (indices 1..) for `colours` (with pixel counts), by median
/// cut: the box with the widest channel range is split at its weighted median until there
/// are enough boxes; each index gets its box's weighted mean.
fn median_cut(colours: &HashMap<[u8; 3], u32>) -> Palette {
    let mut boxes: Vec<Vec<([u8; 3], u32)>> = vec![colours.iter().map(|(c, n)| (*c, *n)).collect()];
    boxes[0].sort_unstable();
    loop {
        if boxes.len() >= COLOURS {
            break;
        }
        let range = |b: &[([u8; 3], u32)], k: usize| {
            let (lo, hi) = b.iter().fold((255u8, 0u8), |(lo, hi), (c, _)| {
                (lo.min(c[k]), hi.max(c[k]))
            });
            hi.saturating_sub(lo)
        };
        let Some((i, k, _)) = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .flat_map(|(i, b)| (0..3).map(move |k| (i, k, range(b, k))))
            .max_by_key(|&(_, _, r)| r)
        else {
            break;
        };
        let mut b = boxes.swap_remove(i);
        b.sort_unstable_by_key(|(c, _)| c[k]);
        let total: u64 = b.iter().map(|(_, n)| u64::from(*n)).sum();
        let mut acc = 0u64;
        let mut split = 1;
        for (j, (_, n)) in b.iter().enumerate() {
            acc += u64::from(*n);
            if acc * 2 >= total {
                split = (j + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(split);
        boxes.push(b);
        boxes.push(rest);
    }
    let mut p = [0u32; 256];
    for (i, b) in boxes.iter().enumerate().take(COLOURS) {
        let n: u64 = b.iter().map(|(_, n)| u64::from(*n)).sum::<u64>().max(1);
        let mean = |k: usize| {
            (b.iter()
                .map(|(c, m)| u64::from(c[k]) * u64::from(*m))
                .sum::<u64>()
                / n) as u8
        };
        // The exe's colour layout: bytes B, R, G.
        p[i + 1] = u32::from_le_bytes([mean(2), mean(0), mean(1), 0]);
    }
    Palette(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn median_cut_keeps_few_colours_exact() {
        let colours: HashMap<[u8; 3], u32> =
            [([255, 0, 0], 10), ([0, 255, 0], 5), ([10, 20, 30], 1)]
                .into_iter()
                .collect();
        let p = median_cut(&colours);
        let have: Vec<[u8; 4]> = (1..=3).map(|i| p.rgba(i)).collect();
        for c in colours.keys() {
            assert!(have.contains(&[c[0], c[1], c[2], 255]), "{c:?} in {have:?}");
        }
    }

    #[test]
    fn median_cut_reduces_to_255() {
        let colours: HashMap<[u8; 3], u32> = (0..2000u32)
            .map(|i| {
                (
                    [(i % 256) as u8, (i / 8) as u8, (i * 7 % 256) as u8],
                    1 + i % 3,
                )
            })
            .collect();
        let p = median_cut(&colours);
        let distinct: std::collections::HashSet<u32> = p.0[1..].iter().copied().collect();
        assert!(distinct.len() > 200);
        assert_eq!(p.0[0], 0);
    }

    #[test]
    fn quantise_picks_nearest_and_keys_transparent() {
        let mut c = [0u32; 256];
        c[5] = u32::from_le_bytes([0, 200, 0, 0]); // red 200
        c[9] = u32::from_le_bytes([200, 0, 0, 0]); // blue 200
        let p = Palette(c);
        let px = [[190, 10, 0, 255], [0, 0, 210, 255], [255, 255, 255, 0]];
        assert_eq!(quantise(&px, &p)[..2], [5, 9]);
        assert_eq!(quantise(&px, &p)[2], 0);
    }
}
