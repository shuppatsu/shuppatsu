//! The PC exe's data, rebuilt from the Dreamcast exe (docs/re/dreamcast.md §3.3).
//!
//! The port reads its tables from the PC exe by PC address ([`crate::exe::Exe`]). For a
//! Dreamcast disc, [`synthesize`] writes a PE image that has the PC exe's data sections at the
//! PC's addresses, filled from the Dreamcast exe through the committed [`Map`]:
//!
//! * each segment's bytes are copied from where the Dreamcast keeps them;
//! * pointer fields are translated from Dreamcast to PC addresses;
//! * sprite-id fields are translated from Dreamcast to PC sprite ids.
//!
//! Bytes the map does not cover stay 0. The image also holds the Dreamcast exe's own data
//! sections at their Dreamcast addresses (below 0x100000, apart from the PC's from 0x400000),
//! named `dc.rdata` and `dc.data`: a pointer the map can't translate (to data the PC doesn't
//! have, such as the Dreamcast's own strings) still leads to its data, and so do the pointers
//! inside it. The image has no code: the machine field says SH-4
//! (0x1a6) and a section named [`MARKER_SECTION`] marks it, so nothing mistakes it for a
//! program.

use super::map::{LayoutRow, Map};
use crate::error::{FormatError, Result};
use crate::exe::Exe;

/// The empty section that marks an image made by [`synthesize`].
pub const MARKER_SECTION: &str = ".shpdc";

/// A slot-layout row: one placement `{x, y, layer, palette, slot}` (i16 each) on the Dreamcast,
/// one per resolution mode (4) on the PC (`hud::parse_slot_layout`).
const LAYOUT_DC_ROW: usize = 10;
const LAYOUT_PC_ROW: usize = 40;
/// Where a PC-only layout row is placed: far off the 640×480 canvas, so it is never seen.
const OFF_CANVAS: i16 = -4096;
const IMAGE_BASE: u32 = 0x40_0000;
const FILE_ALIGN: u32 = 0x200;
const HEADERS: u32 = 0x400;

/// What [`synthesize`] could not translate (kept as the Dreamcast's values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Pointer fields whose Dreamcast target the map doesn't cover.
    pub pointers: Vec<u32>,
    /// Sprite-id fields holding an id the map doesn't know.
    pub sprites: Vec<u32>,
}

/// Builds the PC-layout image from the Dreamcast exe `dc`.
pub fn synthesize(dc: &[u8], map: &Map) -> Result<(Vec<u8>, Report)> {
    let dc = Exe::parse(dc)?;
    let mut sections: Vec<(String, u32, Vec<u8>)> = map
        .sections
        .iter()
        .map(|(name, va, len)| (name.clone(), *va, vec![0u8; *len as usize]))
        .collect();
    for g in &map.segments {
        let src = dc.bytes_at(g.dc_va, g.len as usize)?;
        let dst = bytes_at(&mut sections, g.pc_va, g.len as usize).ok_or_else(|| {
            FormatError::invalid(
                "dreamcast map",
                format!("segment at {:#x} outside the PC sections", g.pc_va),
            )
        })?;
        dst.copy_from_slice(src);
    }
    for (va, bytes) in &map.consts {
        let dst = bytes_at(&mut sections, *va, bytes.len()).ok_or_else(|| {
            FormatError::invalid(
                "dreamcast map",
                format!("const at {va:#x} outside the PC sections"),
            )
        })?;
        dst.copy_from_slice(bytes);
    }
    for &(va, v) in &map.modes {
        let dst = bytes_at(&mut sections, va, 16).ok_or_else(|| {
            FormatError::invalid("dreamcast map", format!("mode array at {va:#x}"))
        })?;
        for c in dst.as_chunks_mut::<4>().0 {
            c.copy_from_slice(&v.to_le_bytes());
        }
    }
    for l in &map.layouts {
        let rows = l.rows.len();
        let dst =
            bytes_at(&mut sections, l.pc_va, (rows + 1) * LAYOUT_PC_ROW).ok_or_else(|| {
                FormatError::invalid("dreamcast map", format!("layout at {:#x}", l.pc_va))
            })?;
        dst.fill(0);
        for (r, from) in l.rows.iter().enumerate() {
            let row: [u8; LAYOUT_DC_ROW] = match *from {
                LayoutRow::Dc(n) => dc
                    .bytes_at(l.dc_va + u32::from(n) * LAYOUT_DC_ROW as u32, LAYOUT_DC_ROW)?
                    .try_into()
                    .expect("10 bytes"),
                LayoutRow::PcOnly(slot) => {
                    let mut row = [0u8; LAYOUT_DC_ROW];
                    for (i, v) in [OFF_CANVAS, OFF_CANVAS, 0, 0, slot].into_iter().enumerate() {
                        row[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
                    }
                    row
                }
            };
            for mode in 0..LAYOUT_PC_ROW / LAYOUT_DC_ROW {
                let at = r * LAYOUT_PC_ROW + mode * LAYOUT_DC_ROW;
                dst[at..at + LAYOUT_DC_ROW].copy_from_slice(&row);
            }
        }
        let end = rows * LAYOUT_PC_ROW;
        dst[end..end + 2].copy_from_slice(&(-1i16).to_le_bytes());
    }
    let mut report = Report::default();
    for &va in &map.pointers {
        let Some(field) = bytes_at(&mut sections, va, 4) else {
            continue;
        };
        let value = u32::from_le_bytes(field[..4].try_into().expect("4 bytes"));
        match map.pc_va(value) {
            Some(pc) => field.copy_from_slice(&pc.to_le_bytes()),
            None => report.pointers.push(va),
        }
    }
    for &va in &map.sprite_fields {
        let Some(field) = bytes_at(&mut sections, va, 2) else {
            continue;
        };
        let value = u16::from_le_bytes([field[0], field[1]]);
        match map.pc_sprite(value) {
            Some(pc) => field.copy_from_slice(&pc.to_le_bytes()),
            None => report.sprites.push(va),
        }
    }
    for (va, values) in &map.stacks {
        let bytes = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        sections.push((".stack".to_owned(), *va, bytes));
    }
    for (name, va, len) in dc.sections() {
        if name == ".rdata" || name == ".data" {
            let bytes = dc.bytes_at(va, len as usize)?.to_vec();
            sections.push((format!("dc{name}"), va, bytes));
        }
    }
    sections.push((MARKER_SECTION.to_owned(), next_va(&sections), Vec::new()));
    Ok((pe(&sections), report))
}

/// `len` bytes at PC VA `va` of the image being built.
fn bytes_at(sections: &mut [(String, u32, Vec<u8>)], va: u32, len: usize) -> Option<&mut [u8]> {
    sections.iter_mut().find_map(|(_, base, data)| {
        let o = va.checked_sub(*base)? as usize;
        data.get_mut(o..o + len)
    })
}

/// A section VA after the others (page aligned).
fn next_va(sections: &[(String, u32, Vec<u8>)]) -> u32 {
    sections
        .iter()
        .map(|(_, va, d)| (va + d.len() as u32).next_multiple_of(0x1000))
        .max()
        .unwrap_or(IMAGE_BASE + 0x1000)
}

/// A minimal PE32 image holding `sections` (name, VA, bytes).
fn pe(sections: &[(String, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0u8; HEADERS as usize];
    out[..2].copy_from_slice(b"MZ");
    out[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    let pe = 0x40;
    out[pe..pe + 4].copy_from_slice(b"PE\0\0");
    let coff = pe + 4;
    out[coff..coff + 2].copy_from_slice(&0x1a6u16.to_le_bytes()); // SH-4
    out[coff + 2..coff + 4].copy_from_slice(&(sections.len() as u16).to_le_bytes());
    out[coff + 16..coff + 18].copy_from_slice(&0xe0u16.to_le_bytes());
    out[coff + 18..coff + 20].copy_from_slice(&0x0102u16.to_le_bytes()); // exe, 32-bit
    let opt = coff + 20;
    out[opt..opt + 2].copy_from_slice(&0x10bu16.to_le_bytes());
    out[opt + 28..opt + 32].copy_from_slice(&IMAGE_BASE.to_le_bytes());
    out[opt + 32..opt + 36].copy_from_slice(&0x1000u32.to_le_bytes());
    out[opt + 36..opt + 40].copy_from_slice(&FILE_ALIGN.to_le_bytes());
    out[opt + 56..opt + 60]
        .copy_from_slice(&next_va(sections).wrapping_sub(IMAGE_BASE).to_le_bytes());
    out[opt + 60..opt + 64].copy_from_slice(&HEADERS.to_le_bytes());
    out[opt + 92..opt + 96].copy_from_slice(&16u32.to_le_bytes());
    let table = opt + 0xe0;
    let mut raw = HEADERS;
    for (i, (name, va, data)) in sections.iter().enumerate() {
        let s = table + i * 40;
        let n = name.as_bytes();
        out[s..s + n.len().min(8)].copy_from_slice(&n[..n.len().min(8)]);
        out[s + 8..s + 12].copy_from_slice(&(data.len() as u32).to_le_bytes());
        out[s + 12..s + 16].copy_from_slice(&va.wrapping_sub(IMAGE_BASE).to_le_bytes());
        let size = (data.len() as u32).next_multiple_of(FILE_ALIGN);
        out[s + 16..s + 20].copy_from_slice(&size.to_le_bytes());
        out[s + 20..s + 24].copy_from_slice(&(if size == 0 { 0 } else { raw }).to_le_bytes());
        raw += size;
    }
    for (_, _, data) in sections {
        out.extend_from_slice(data);
        out.resize(out.len().next_multiple_of(FILE_ALIGN as usize), 0);
    }
    out
}

/// Whether `exe` is an image made by [`synthesize`].
pub fn is_synthesized(exe: &Exe<'_>) -> bool {
    exe.section_names().any(|n| n == MARKER_SECTION)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dreamcast::map::Segment;

    /// A Dreamcast-like PE: `.data` at 0x11000 holding `data`.
    fn dc_exe(data: &[u8]) -> Vec<u8> {
        pe(&[(".data".into(), 0x11000 + IMAGE_BASE, data.to_vec())])
            .into_iter()
            .collect()
    }

    #[test]
    fn rebuilds_pc_data() {
        // DC .data (at 0x411000 in this test image): a word, a pointer to the word, a
        // sprite id 7 in the low half.
        let mut d = Vec::new();
        d.extend_from_slice(&0xdead_beefu32.to_le_bytes());
        d.extend_from_slice(&0x0041_1000u32.to_le_bytes());
        d.extend_from_slice(&0x0001_0007u32.to_le_bytes());
        let dc = dc_exe(&d);
        let map = Map {
            sections: vec![(".data".into(), 0x48_4000, 0x20)],
            pc_sprites: 20,
            sprites: vec![(0, 0, 5), (10, 5, 5)],
            segments: vec![Segment {
                pc_va: 0x48_4010,
                len: 12,
                dc_va: 0x41_1000,
            }],
            pointers: vec![0x48_4014],
            sprite_fields: vec![0x48_4018],
            ..Map::default()
        };
        let (img, report) = synthesize(&dc, &map).unwrap();
        assert_eq!(report, Report::default());
        let exe = Exe::parse(&img).unwrap();
        assert!(is_synthesized(&exe));
        assert_eq!(exe.u32_at(0x48_4000).unwrap(), 0);
        assert_eq!(exe.u32_at(0x48_4010).unwrap(), 0xdead_beef);
        assert_eq!(exe.u32_at(0x48_4014).unwrap(), 0x48_4010);
        assert_eq!(exe.u32_at(0x48_4018).unwrap(), 0x0001_000c);
        // The Dreamcast's own data stays readable at its own address.
        assert_eq!(exe.u32_at(0x41_1000).unwrap(), 0xdead_beef);
    }

    #[test]
    fn widens_layout_rows_to_every_mode() {
        // Two Dreamcast rows {x, y, layer, palette, slot}.
        let rows: Vec<u8> = [[10i16, 20, 2, 4, 7], [30, 40, 3, 5, 8]]
            .iter()
            .flatten()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        let dc = dc_exe(&rows);
        let map = Map {
            sections: vec![(".data".into(), 0x48_4000, 0x100)],
            layouts: vec![super::super::map::Layout {
                pc_va: 0x48_4000,
                dc_va: 0x41_1000,
                rows: vec![LayoutRow::Dc(0), LayoutRow::PcOnly(9), LayoutRow::Dc(1)],
            }],
            ..Map::default()
        };
        let (img, _) = synthesize(&dc, &map).unwrap();
        let exe = Exe::parse(&img).unwrap();
        let layout =
            crate::hud::parse_slot_layout(exe.bytes_at(0x48_4000, 0x100).unwrap()).unwrap();
        assert_eq!(layout.len(), 3);
        assert_eq!((layout[1].0[1].x, layout[1].0[1].slot), (OFF_CANVAS, 9));
        for p in layout[2].0 {
            assert_eq!((p.x, p.slot), (30, 8));
        }
    }
}
