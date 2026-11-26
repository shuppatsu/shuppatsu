//! The committed map between the Dreamcast and PC releases (`data-manifest/dreamcast-map.txt`,
//! docs/re/dreamcast.md §3): ids and addresses only, derived from both discs by
//! `shuppatsu-tools dreamcast map`. The import uses it to turn a Dreamcast disc into the PC
//! layout the port reads.
//!
//! One record per line, `#` starts a comment, numbers in hex:
//!
//! ```text
//! section <name> <va> <len>          a file-backed section of the PC exe
//! pc-sprites <count>                 sprites of the PC tbl.rom
//! sprite <pc> <dc> <count>           PC sprites pc.. are Dreamcast sprites dc..
//! extra <dc>                         a Dreamcast-only sprite, appended after the PC's
//! quantise <pc> <palette-va>         a direct-colour sprite, re-indexed into a PC palette
//! own-palette <pc>                   a direct-colour sprite with a palette of its own
//! seg <pc-va> <len> <dc-va>          the PC exe's bytes pc-va.. are the Dreamcast exe's dc-va..
//! ptr <pc-va>                        a u32 there is a pointer (translated to the PC's VAs)
//! spr <pc-va>                        a u16 there is a sprite id (translated to the PC's ids)
//! layout <pc-va> <dc-va> <rows>      a slot-layout table: the PC's rows of four resolution modes
//!                                    (40 bytes) built from the Dreamcast's single-mode rows
//!                                    (10 bytes, 640×480), then a row with x = −1; <rows> lists
//!                                    the Dreamcast row of each PC row, or `x<slot>` for a
//!                                    PC-only row (placed off the canvas), comma-separated
//! code <dc-va> <pc-va>               a Dreamcast function that is a PC function: code pointers in
//!                                    tables translate through these (the port knows some table
//!                                    entries by their PC function, e.g. the attract items)
//! mode <pc-va> <value>              a per-resolution-mode array of the PC (4 × i32): the Dreamcast
//!                                    has one mode, 640×480, and this value for it
//! stack <pc-va> <values>             a table the PC builds on the stack in the function at pc-va
//!                                    (i32, comma-separated) and the Dreamcast in its own code:
//!                                    the image holds them there as plain i32
//! const <pc-va> <hex bytes>         a small constant the Dreamcast keeps in its code's literal
//!                                    pools instead of its data (rule 4 of CLAUDE.md: a small
//!                                    verified constant with its source address)
//! ```

use crate::error::{FormatError, Result};

const WHAT: &str = "dreamcast map";

/// A slot-layout table (`layout` record).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub pc_va: u32,
    pub dc_va: u32,
    /// Per PC row: where it comes from.
    pub rows: Vec<LayoutRow>,
}

/// Where a PC layout row comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayoutRow {
    /// That row of the Dreamcast table.
    Dc(u16),
    /// No Dreamcast row: the PC's slot, placed off the canvas.
    PcOnly(i16),
}

/// A run of the PC exe's data found in the Dreamcast exe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub pc_va: u32,
    pub len: u32,
    pub dc_va: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Map {
    /// The PC exe's file-backed sections the image recreates: `(name, va, len)`.
    pub sections: Vec<(String, u32, u32)>,
    pub pc_sprites: u16,
    /// `(pc, dc, count)` runs, ascending.
    pub sprites: Vec<(u16, u16, u16)>,
    /// Dreamcast-only sprites; the n-th gets PC id `pc_sprites + n`.
    pub extra: Vec<u16>,
    /// Direct-colour sprites and the PC palette (VA) they are re-indexed into.
    pub quantise: Vec<(u16, u32)>,
    /// Direct-colour sprites that get a palette of their own.
    pub own_palette: Vec<u16>,
    /// Ascending by `pc_va`, not overlapping.
    pub segments: Vec<Segment>,
    /// PC VAs of pointer fields, ascending.
    pub pointers: Vec<u32>,
    /// PC VAs of u16 sprite-id fields, ascending.
    pub sprite_fields: Vec<u32>,
    /// Slot-layout tables.
    pub layouts: Vec<Layout>,
    /// Dreamcast functions and the PC functions they are: `(dc_va, pc_va)`, ascending.
    pub code: Vec<(u32, u32)>,
    /// Stack tables: `(pc function VA, values)`.
    pub stacks: Vec<(u32, Vec<i32>)>,
    /// Per-mode arrays (4 × i32 at the PC VA) and their 640×480 value.
    pub modes: Vec<(u32, i32)>,
    /// Constants at PC VAs that no segment covers: `(va, bytes)`, ascending.
    pub consts: Vec<(u32, Vec<u8>)>,
}

fn hex(s: &str) -> Result<u32> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16)
        .map_err(|_| FormatError::invalid(WHAT, format!("{s:?} is not a hex number")))
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    s.len()
        .is_multiple_of(2)
        .then(|| {
            (0..s.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok())
                .collect()
        })
        .flatten()
}

fn hex16(s: &str) -> Result<u16> {
    u16::try_from(hex(s)?).map_err(|_| FormatError::invalid(WHAT, format!("{s} over 16 bits")))
}

impl Map {
    pub fn parse(text: &str) -> Result<Self> {
        let mut m = Self::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            let bad = || FormatError::invalid(WHAT, format!("line {}: {line:?}", n + 1));
            match f.as_slice() {
                ["section", name, va, len] => {
                    m.sections.push(((*name).to_owned(), hex(va)?, hex(len)?))
                }
                ["pc-sprites", c] => m.pc_sprites = hex16(c)?,
                ["sprite", p, d, c] => m.sprites.push((hex16(p)?, hex16(d)?, hex16(c)?)),
                ["extra", d] => m.extra.push(hex16(d)?),
                ["quantise", p, va] => m.quantise.push((hex16(p)?, hex(va)?)),
                ["own-palette", p] => m.own_palette.push(hex16(p)?),
                ["seg", p, l, d] => m.segments.push(Segment {
                    pc_va: hex(p)?,
                    len: hex(l)?,
                    dc_va: hex(d)?,
                }),
                ["ptr", p] => m.pointers.push(hex(p)?),
                ["spr", p] => m.sprite_fields.push(hex(p)?),
                ["layout", p, d, rows] => m.layouts.push(Layout {
                    pc_va: hex(p)?,
                    dc_va: hex(d)?,
                    rows: rows
                        .split(',')
                        .map(|r| match r.strip_prefix('x') {
                            Some(slot) => slot.parse().ok().map(LayoutRow::PcOnly),
                            None => r.parse().ok().map(LayoutRow::Dc),
                        })
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(bad)?,
                }),
                ["code", d, p] => m.code.push((hex(d)?, hex(p)?)),
                ["stack", p, v] => m.stacks.push((
                    hex(p)?,
                    v.split(',')
                        .map(|x| x.parse().ok())
                        .collect::<Option<_>>()
                        .ok_or_else(bad)?,
                )),
                ["mode", p, v] => m.modes.push((hex(p)?, v.parse().map_err(|_| bad())?)),
                ["const", p, bytes] => m.consts.push((hex(p)?, unhex(bytes).ok_or_else(bad)?)),
                _ => return Err(bad()),
            }
        }
        m.check()?;
        Ok(m)
    }

    fn check(&self) -> Result<()> {
        let ascending = self
            .segments
            .windows(2)
            .all(|w| w[0].pc_va + w[0].len <= w[1].pc_va);
        if !ascending {
            return Err(FormatError::invalid(
                WHAT,
                "segments overlap or are out of order",
            ));
        }
        if !self.pointers.is_sorted() || !self.sprite_fields.is_sorted() {
            return Err(FormatError::invalid(WHAT, "fields out of order"));
        }
        Ok(())
    }

    pub fn to_text(&self, header: &str) -> String {
        let mut s = String::new();
        for line in header.lines() {
            s.push_str(&format!("# {line}\n"));
        }
        for (name, va, len) in &self.sections {
            s.push_str(&format!("section {name} {va:#x} {len:#x}\n"));
        }
        s.push_str(&format!("pc-sprites {:#x}\n", self.pc_sprites));
        for (p, d, c) in &self.sprites {
            s.push_str(&format!("sprite {p:#x} {d:#x} {c:#x}\n"));
        }
        for d in &self.extra {
            s.push_str(&format!("extra {d:#x}\n"));
        }
        for (p, va) in &self.quantise {
            s.push_str(&format!("quantise {p:#x} {va:#x}\n"));
        }
        for p in &self.own_palette {
            s.push_str(&format!("own-palette {p:#x}\n"));
        }
        for g in &self.segments {
            s.push_str(&format!("seg {:#x} {:#x} {:#x}\n", g.pc_va, g.len, g.dc_va));
        }
        for p in &self.pointers {
            s.push_str(&format!("ptr {p:#x}\n"));
        }
        for p in &self.sprite_fields {
            s.push_str(&format!("spr {p:#x}\n"));
        }
        for l in &self.layouts {
            let rows: Vec<String> = l
                .rows
                .iter()
                .map(|r| match r {
                    LayoutRow::Dc(n) => n.to_string(),
                    LayoutRow::PcOnly(slot) => format!("x{slot}"),
                })
                .collect();
            s.push_str(&format!(
                "layout {:#x} {:#x} {}\n",
                l.pc_va,
                l.dc_va,
                rows.join(",")
            ));
        }
        for (d, p) in &self.code {
            s.push_str(&format!("code {d:#x} {p:#x}\n"));
        }
        for (va, v) in &self.stacks {
            let v: Vec<String> = v.iter().map(i32::to_string).collect();
            s.push_str(&format!("stack {va:#x} {}\n", v.join(",")));
        }
        for (va, v) in &self.modes {
            s.push_str(&format!("mode {va:#x} {v}\n"));
        }
        for (va, bytes) in &self.consts {
            let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            s.push_str(&format!("const {va:#x} {hex}\n"));
        }
        s
    }

    /// The Dreamcast sprite that is PC sprite `pc`, if the Dreamcast has it.
    pub fn dc_sprite(&self, pc: u16) -> Option<u16> {
        if pc >= self.pc_sprites {
            return self.extra.get(usize::from(pc - self.pc_sprites)).copied();
        }
        self.sprites
            .iter()
            .find(|&&(p, _, c)| (p..p + c).contains(&pc))
            .map(|&(p, d, _)| d + (pc - p))
    }

    /// The PC id of Dreamcast sprite `dc` (an extra id after the PC's own for a Dreamcast-only
    /// sprite).
    pub fn pc_sprite(&self, dc: u16) -> Option<u16> {
        if let Some(&(p, d, _)) = self
            .sprites
            .iter()
            .find(|&&(_, d, c)| (d..d + c).contains(&dc))
        {
            return Some(p + (dc - d));
        }
        let n = self.extra.iter().position(|&d| d == dc)?;
        Some(self.pc_sprites + n as u16)
    }

    /// Sprites of the converted `tbl.rom`: the PC's plus the extras.
    pub fn sprite_count(&self) -> usize {
        usize::from(self.pc_sprites) + self.extra.len()
    }

    /// The Dreamcast VA holding PC VA `pc_va`.
    pub fn dc_va(&self, pc_va: u32) -> Option<u32> {
        let i = self.segments.partition_point(|g| g.pc_va + g.len <= pc_va);
        let g = self.segments.get(i).filter(|g| g.pc_va <= pc_va)?;
        Some(g.dc_va + (pc_va - g.pc_va))
    }

    /// The PC VA whose bytes are at Dreamcast VA `dc_va` (segments may be found in any order
    /// in the Dreamcast exe, so this searches them all).
    pub fn pc_va(&self, dc_va: u32) -> Option<u32> {
        self.segments
            .iter()
            .find(|g| (g.dc_va..g.dc_va + g.len).contains(&dc_va))
            .map(|g| g.pc_va + (dc_va - g.dc_va))
            .or_else(|| {
                self.code
                    .binary_search_by_key(&dc_va, |c| c.0)
                    .ok()
                    .map(|i| self.code[i].1)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_lookups() {
        let m = Map {
            sections: vec![(".data".into(), 0x1000, 0x40)],
            pc_sprites: 10,
            sprites: vec![(0, 0, 4), (6, 4, 4)],
            extra: vec![8],
            quantise: vec![(1, 0x4636c0)],
            own_palette: vec![2],
            segments: vec![
                Segment {
                    pc_va: 0x1000,
                    len: 0x10,
                    dc_va: 0x500,
                },
                Segment {
                    pc_va: 0x1020,
                    len: 8,
                    dc_va: 0x400,
                },
            ],
            pointers: vec![0x1004],
            sprite_fields: vec![0x1008],
            consts: vec![(0x1030, vec![0, 0, 0xc8, 0x41])],
            modes: vec![(0x1050, -3)],
            stacks: vec![(0x40_8f40, vec![85, -2])],
            code: vec![(0x2000, 0x40_1000)],
            layouts: vec![Layout {
                pc_va: 0x1040,
                dc_va: 0x600,
                rows: vec![LayoutRow::Dc(0), LayoutRow::PcOnly(134), LayoutRow::Dc(1)],
            }],
        };
        let back = Map::parse(&m.to_text("test\nmap")).unwrap();
        assert_eq!(back, m);
        assert_eq!(m.dc_sprite(7), Some(5));
        assert_eq!(m.dc_sprite(4), None);
        assert_eq!(m.dc_sprite(10), Some(8));
        assert_eq!(m.pc_sprite(5), Some(7));
        assert_eq!(m.pc_sprite(8), Some(10));
        assert_eq!(m.pc_sprite(9), None);
        assert_eq!(m.dc_va(0x100f), Some(0x50f));
        assert_eq!(m.dc_va(0x1010), None);
        assert_eq!(m.dc_va(0x1024), Some(0x404));
        assert_eq!(m.pc_va(0x404), Some(0x1024));
        assert_eq!(m.pc_va(0x2000), Some(0x40_1000));
        assert!(Map::parse("seg 1 10 0\nseg 8 1 0\n").is_err());
        assert!(Map::parse("bogus 1\n").is_err());
    }
}
