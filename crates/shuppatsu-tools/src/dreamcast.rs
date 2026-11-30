//! `shuppatsu-tools dreamcast …`: maintainer tools for the Dreamcast release (docs/re/dreamcast.md).
//!
//! `dreamcast map <pc-install-dir> <dc-disc-dir> [--out FILE]` derives the committed map
//! `data-manifest/dreamcast-map.txt` from both releases: which PC sprite each Dreamcast sprite
//! is, the PC palette each direct-colour sprite is quantised to, and where the PC exe's data
//! sits in the Dreamcast exe. The map holds ids and addresses only. A player needs only the
//! Dreamcast disc; this tool needs both.

use anyhow::{Context, Result, bail};
use shuppatsu_formats::cg::{CgFile, Palette, Tilemap, parse_tbl};
use shuppatsu_formats::dreamcast::cg::{Cg1, DcTilemap, parse_tbl as parse_dc_tbl};
use shuppatsu_formats::dreamcast::exe::synthesize;
use shuppatsu_formats::dreamcast::map::{Layout, LayoutRow, Map, Segment};

use shuppatsu_formats::dreamcast::MAP;
use shuppatsu_formats::exe::Exe;
use std::path::{Path, PathBuf};

pub const USAGE: &str = "\
usage: shuppatsu-tools dreamcast map <pc-install-dir> <dc-disc-dir> [--reads TRACE]
           [--functions <pc-decomp-dir>] [--out FILE]
       shuppatsu-tools dreamcast exe <DENGO3K.EXE> <out.exe>
                    the PC-layout data image the import builds from the Dreamcast exe
  <pc-install-dir>  the PC release's installed tree (BIN/ and DATA/ inside)
  <dc-disc-dir>     the files of the Dreamcast disc's high-density track
  --functions DIR   per-function decompiler output of the PC exe (scripts/ghidra-analyze.sh;
                    the Dreamcast's functions come from its .pdata): pairs functions by
                    shared data to find the tables only they share
  --reads TRACE     the exe reads of the port (feature `exe-trace` of shuppatsu-formats):
                    constants are taken only where the port reads, and a report is printed";

/// The ranges of a trace (`va len` hex lines, from the `exe-trace` feature), merged when they
/// touch or lie within 16 bytes of each other.
fn read_ranges(trace: &str) -> Result<Vec<(u32, u32)>> {
    let mut r: Vec<(u32, u32)> = Vec::new();
    for line in trace.lines() {
        let mut f = line.split_whitespace();
        let (Some(va), Some(len)) = (f.next(), f.next()) else {
            continue;
        };
        let hex = |s: &str| u32::from_str_radix(s.trim_start_matches("0x"), 16);
        let va = hex(va)?;
        r.push((va, va + hex(len)?));
    }
    r.sort_unstable();
    let mut out: Vec<(u32, u32)> = Vec::new();
    for (s, e) in r {
        match out.last_mut() {
            Some(last) if s <= last.1 + 16 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    Ok(out)
}

pub fn run(args: &[String]) -> Result<()> {
    match args.first().map(String::as_str) {
        Some("map") => {
            let pc = PathBuf::from(args.get(1).context(USAGE)?);
            let dc = PathBuf::from(args.get(2).context(USAGE)?);
            let opt = |name: &str| {
                args.iter()
                    .position(|a| a == name)
                    .and_then(|i| args.get(i + 1))
                    .map(PathBuf::from)
            };
            let reads = match opt("--reads") {
                Some(p) => read_ranges(&std::fs::read_to_string(&p)?)?,
                None => Vec::new(),
            };
            let functions = match opt("--functions") {
                Some(dir) => Some(function_starts(&dir)?),
                None => None,
            };
            map(
                &pc,
                &dc,
                &reads,
                functions.as_ref(),
                opt("--out").as_deref(),
            )
        }
        Some("exe") => {
            let dc = std::fs::read(args.get(1).context(USAGE)?)?;
            let out = PathBuf::from(args.get(2).context(USAGE)?);
            let map = Map::parse(MAP)?;
            let (img, report) = synthesize(&dc, &map)?;
            std::fs::write(&out, &img)?;
            println!(
                "wrote {} ({} bytes); {} pointers and {} sprite ids left as the Dreamcast's",
                out.display(),
                img.len(),
                report.pointers.len(),
                report.sprites.len()
            );
            Ok(())
        }
        _ => bail!("{USAGE}"),
    }
}

/// The PC's per-resolution-mode arrays (4 × i32, one per mode) the port reads, and why the
/// Dreamcast's single 640×480 value is the PC's mode-1 value (docs/re/dreamcast.md §3.5).
const MODE_ARRAYS: &[(u32, &str)] = &[
    (
        0x463d78,
        "origin x: 0 in the 640×480 mode, the Dreamcast's only one",
    ),
    (0x463d88, "origin y: 0 in the 640×480 mode"),
    (0x48c1e0, "screen width: 640"),
    (0x48c1f0, "screen height: 480"),
    (0x466ee8, "prompt x: 0x130 at DC 0x42d04, 0x42ef8, 0x43340"),
    (0x466ef8, "prompt y: 0x158 at DC 0x42d04, 0x42ef8, 0x43340"),
    (0x466f48, "chosen x: 0xf0 at DC 0x42e50, 0x42ef8"),
    (0x466f58, "chosen y: 200 at DC 0x42e50, 0x42ef8"),
    (0x467680, "girl x: 0x180 at DC 0x43340"),
    (0x467690, "girl y: 0x30 at DC 0x43340"),
    // docs/re/dreamcast.md §14: the attract screens.
    (0x457980, "GMQ logo x: 0xf at DC 0x27340"),
    (
        0x457990,
        "GMQ logo y: 0x198 at DC 0x27340 with the VGA flag DC 0x491920 (0x180 without)",
    ),
    (0x4579a0, "3000 badge x: 0x4b at DC 0x2722c"),
    (0x4579b0, "3000 badge y: 0x6a at DC 0x2722c"),
    (0x4579c0, "locomotive width: 0x80 in DC 0x276e8's offsets"),
    (0x4579e0, "logo width: 640 − 2 × 0xd8 at DC 0x276e8"),
    (0x457a00, "locomotive y: 318 in DC 0x276e8's pool (0x2790c)"),
    (0x457a10, "logo y: 0x66 at DC 0x276e8"),
    (0x458aac, "ending clock y: 0x30 at DC 0x292b4"),
    (0x458c60, "intro caption x: 0x18 at DC 0x33d78, 0x34070"),
    (0x458c70, "intro caption y: 0x198 at DC 0x33d78, 0x34070"),
    (0x47ca28, "digital speed x: 0x11 at DC 0x22490"),
    (
        0x47ca38,
        "digital speed y: 0x1e0 − the height of tbl 0x53 (48, the size table DC 0x4d3dc0) at DC 0x22490 with the VGA flag",
    ),
    (0x47ca48, "brake-lamp x: 0x50 at DC 0x22364"),
    (0x47c9e8, "speed dial x: 0x10 at DC 0x22490"),
    (
        0x47c9f8,
        "speed dial y: 345 in DC 0x22490's pool (0x2281a) with the VGA flag",
    ),
    (
        0x4676b4,
        "ending caption y: 0x10, the stack argument of DC 0x292b4's call of DC 0x44db8",
    ),
    (0x4696ac, "bonus needle x base: 0x40 at DC 0x4ce18"),
    (0x46968c, "bonus meter x: 0x50 at DC 0x4ce18"),
    (0x46966c, "bonus prize x: 0x50 at DC 0x4ce18"),
    (0x46967c, "bonus prize y: 0x78 at DC 0x4ce18"),
];

/// Per-mode arrays whose Dreamcast value differs from the PC's 640×480 one: `(va, value,
/// evidence)`.
const MODE_VALUES: &[(u32, i32, &str)] = &[
    (
        0x47ca58,
        0x91,
        "brake-lamp y: 0x91 at DC 0x22364, a pixel below the PC's 144",
    ),
    (
        0x4696bc,
        0x184,
        "bonus needle y: 0x184 at DC 0x4ce18 (the PC's mode 0, 32 px above its mode 1)",
    ),
    (
        0x46969c,
        0x144,
        "bonus meter y: 0x144 at DC 0x4ce18 (the PC's mode 0)",
    ),
    (
        0x466f28,
        0x6f,
        "bonus distance header x: 0x10 + 0x5f (DC 0x4d844 calls DC 0x43e18 with x 0x10)",
    ),
    (
        0x466f38,
        0x19,
        "bonus distance header y: 0x14 + 5 with the VGA flag (DC 0x43e18)",
    ),
];

/// The PC's per-mode `{x, y}` tables (4 × 8 bytes per entry, 0x20 apart) whose Dreamcast
/// counterpart is a call's immediates: `(first entry, entries, evidence)`. The image gets the
/// PC's 640×480 pair (`const` records), which the Dreamcast's immediates equal
/// (docs/re/dreamcast.md §14).
const PAIR_ARRAYS: &[(u32, u32, &str)] = &[
    (
        0x458fd0,
        14,
        "coupling HUD slots 0x3f..0x4b and the unit: DC 0x34424 (its second, VGA set of calls)",
    ),
    (
        0x459190,
        2,
        "coupling captions 0x2d8 / 0x2d9: (0xa0, 0xa4) and (0x88, 0xb4) at DC 0x34424",
    ),
];

/// PC tables whose Dreamcast counterpart holds the same values with other field widths (or
/// in its code): `(va, len, evidence)`. The search would align them wrongly, so they get no
/// segment; the image gets the PC's bytes (`const` records), checked field by field against
/// the Dreamcast's (docs/re/dreamcast.md §14).
const WIDENED: &[(u32, u32, &str)] = &[
    (
        0x47c33c,
        0xa4,
        "rain wipers (PC 0x424950..): DC 0xc5288..0xc5338 with every i16 an i32, the same values; the f64 π/180 and π/600 at 0x47c3d0 are DC pools 0x711e0, 0x70df8",
    ),
    (0x4697b0, 8, "the wipers' f64 π/2: DC pool 0x70bfc"),
];

/// Tables the PC builds on the stack (`code::stack_table`): `(function VA, code bytes, values,
/// evidence)`. The Dreamcast stores the same values from its own code (docs/re/dreamcast.md
/// §3.6), so the image carries the PC's, read here from the PC code.
const STACKS: &[(u32, usize, usize, &str)] = &[
    (
        0x408f40,
        0xa5,
        20,
        "intro chase offsets: DC 0x33d78 stores the same 20 values in order",
    ),
    (
        0x4124f0,
        0x1000,
        336,
        "star-mark offsets: DC 0x3f824 builds each stage's row from the same immediates (every value of all 21 rows occurs there)",
    ),
];

/// Function starts from a Windows CE image's `.pdata` section (8-byte entries, the start VA
/// first), ascending: every function the compiler emitted.
fn pdata_starts(exe: &Exe<'_>) -> Vec<u32> {
    let Some((_, va, len)) = exe.sections().find(|(n, ..)| *n == ".pdata") else {
        return Vec::new();
    };
    let mut v: Vec<u32> = exe
        .bytes_at(va, len as usize)
        .map(|b| {
            b.as_chunks::<8>()
                .0
                .iter()
                .map(|e| u32::from_le_bytes([e[0], e[1], e[2], e[3]]))
                .filter(|&s| s != 0)
                .collect()
        })
        .unwrap_or_default();
    v.sort_unstable();
    v.dedup();
    v
}

/// Function start addresses from a folder of per-function decompiler output named
/// `<hex address>_<name>.c` (scripts/ghidra-analyze.sh), ascending.
fn function_starts(dir: &Path) -> Result<Vec<u32>> {
    let mut v: Vec<u32> = std::fs::read_dir(dir)
        .with_context(|| format!("listing {}", dir.display()))?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            u32::from_str_radix(name.split('_').next()?, 16).ok()
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    Ok(v)
}

/// A file of a folder, matching its name without regard to case.
fn read_ci(dir: &Path, name: &str) -> Result<Vec<u8>> {
    let entry = std::fs::read_dir(dir)
        .with_context(|| format!("listing {}", dir.display()))?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .with_context(|| format!("{} has no {name}", dir.display()))?;
    Ok(std::fs::read(entry.path())?)
}

/// What the alignment compares of a sprite.
struct Art {
    width: u8,
    height: u8,
    /// Palette indices (PC, or a Dreamcast `cg2.rom` sprite).
    indices: Option<Vec<u8>>,
    /// RGBA8 (a Dreamcast `cg1.rom` sprite).
    rgba: Option<Vec<[u8; 4]>>,
}

impl Art {
    /// Whether pixel `i` is drawn.
    fn opaque(&self, i: usize) -> bool {
        match (&self.indices, &self.rgba) {
            (Some(ix), _) => ix[i] != 0,
            (_, Some(c)) => c[i][3] >= 128,
            _ => false,
        }
    }

    fn pixels(&self) -> usize {
        usize::from(self.width) * usize::from(self.height) * 256
    }
}

fn pc_art(maps: &[Tilemap], cg: &CgFile<'_>) -> Result<Vec<Art>> {
    maps.iter()
        .map(|m| {
            Ok(Art {
                width: m.width,
                height: m.height,
                indices: Some(m.render_indices(cg)?),
                rgba: None,
            })
        })
        .collect()
}

fn dc_art(maps: &[DcTilemap], cg2: &CgFile<'_>, cg1: &[Vec<u8>]) -> Result<Vec<Art>> {
    maps.iter()
        .map(|m| {
            let w = usize::from(m.width) * 16;
            let n = w * usize::from(m.height) * 16;
            if m.indexed {
                let pc = Tilemap {
                    width: m.width,
                    height: m.height,
                    tiles: m.tiles.clone(),
                };
                return Ok(Art {
                    width: m.width,
                    height: m.height,
                    indices: Some(pc.render_indices(cg2)?),
                    rgba: None,
                });
            }
            let mut px = vec![[0u8; 4]; n];
            for (i, &id) in m.tiles.iter().enumerate() {
                if id == 0 {
                    continue;
                }
                let cell = Cg1::cell(cg1, id).with_context(|| format!("cg1 cell {id:#x}"))?;
                let (tx, ty) = (i % usize::from(m.width), i / usize::from(m.width));
                for y in 0..16 {
                    for x in 0..16 {
                        px[(ty * 16 + y) * w + tx * 16 + x] = cell[y * 16 + x];
                    }
                }
            }
            Ok(Art {
                width: m.width,
                height: m.height,
                indices: None,
                rgba: Some(px),
            })
        })
        .collect()
}

/// How alike a PC and a Dreamcast sprite are, 0..=1; `None` when they can't be the same.
fn similarity(pc: &Art, dc: &Art) -> Option<f64> {
    if (pc.width, pc.height) != (dc.width, dc.height) {
        return None;
    }
    let n = pc.pixels();
    if n == 0 {
        return Some(1.0);
    }
    let same = match (&pc.indices, &dc.indices) {
        (Some(a), Some(b)) => a.iter().zip(b).filter(|(x, y)| x == y).count(),
        _ => (0..n).filter(|&i| pc.opaque(i) == dc.opaque(i)).count(),
    };
    Some(same as f64 / n as f64)
}

/// The sprite alignment: `pairs[pc] = Some((dc, similarity))`. A banded dynamic programme
/// over both sprite lists in order, maximising the summed similarity of matched pairs.
fn align_sprites(pc: &[Art], dc: &[Art]) -> Vec<Option<(usize, f64)>> {
    const BAND: isize = 160;
    const MIN: f64 = 0.6;
    let (n, m) = (pc.len(), dc.len());
    let sim = |i: usize, j: usize| -> Option<f64> {
        if (i as isize - j as isize).abs() > BAND {
            return None;
        }
        similarity(&pc[i], &dc[j]).filter(|&s| s >= MIN)
    };
    // score[i][j]: best total for pc[i..], dc[j..].
    let mut score = vec![vec![0f64; m + 1]; n + 1];
    let mut cache = vec![vec![None; m]; n];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let s = sim(i, j);
            cache[i][j] = s;
            let mut best = score[i + 1][j].max(score[i][j + 1]);
            if let Some(s) = s {
                best = best.max(score[i + 1][j + 1] + s);
            }
            score[i][j] = best;
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if let Some(s) = cache[i][j]
            && (score[i][j] - (score[i + 1][j + 1] + s)).abs() < 1e-9
        {
            out[i] = Some((j, s));
            i += 1;
            j += 1;
        } else if score[i][j] == score[i + 1][j] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// For a direct-colour Dreamcast sprite matched to PC sprite `pc`: per PC palette index, the
/// summed Dreamcast colour and the pixel count.
fn colours_by_index(pc: &Art, dc: &Art) -> Vec<(usize, [f64; 3])> {
    let mut acc = vec![(0usize, [0f64; 3]); 256];
    let (Some(ix), Some(c)) = (&pc.indices, &dc.rgba) else {
        return Vec::new();
    };
    for (i, &p) in ix.iter().enumerate() {
        if p == 0 || c[i][3] < 128 {
            continue;
        }
        let a = &mut acc[usize::from(p)];
        a.0 += 1;
        for k in 0..3 {
            a.1[k] += f64::from(c[i][k]);
        }
    }
    acc
}

/// Mean colour distance (per pixel, summed over R, G, B) of a palette against
/// [`colours_by_index`] — the error of quantising the sprite back to its PC indices.
fn palette_error(acc: &[(usize, [f64; 3])], palette: &Palette) -> f64 {
    let (mut err, mut n) = (0f64, 0usize);
    for (i, (count, sum)) in acc.iter().enumerate() {
        if *count == 0 {
            continue;
        }
        let [r, g, b, _] = palette.rgba(i as u8);
        let want = [f64::from(r), f64::from(g), f64::from(b)];
        for k in 0..3 {
            err += (sum[k] / *count as f64 - want[k]).abs() * *count as f64;
        }
        n += count;
    }
    if n == 0 { 0.0 } else { err / n as f64 }
}

/// Every 4-byte aligned window of the PC exe's data that reads as a palette (all 256 top
/// bytes 0, not all black).
fn candidate_palettes(exe: &Exe<'_>) -> Vec<(u32, Palette)> {
    let mut out = Vec::new();
    for (start, end) in [(0x44e000u32, 0x4837bau32), (0x484000, 0x48e000)] {
        let mut va = start;
        while va + Palette::BYTES as u32 <= end {
            if let Ok(b) = exe.bytes_at(va, Palette::BYTES)
                && b.iter().any(|&x| x != 0)
                && let Ok(p) = Palette::parse(b)
            {
                out.push((va, p));
            }
            va += 16;
        }
    }
    out
}

/// The initialised data of an exe as `(VA, bytes)` ranges (`.rdata` and `.data`).
fn data_ranges<'a>(exe: &Exe<'a>) -> Vec<(u32, &'a [u8])> {
    exe.sections()
        .filter(|(n, ..)| *n == ".rdata" || *n == ".data")
        .filter_map(|(_, va, len)| Some((va, exe.bytes_at(va, len as usize).ok()?)))
        .collect()
}

/// How a u16 half of a PC data word relates to the Dreamcast's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Half {
    Equal,
    /// Sprite ids that the sprite map relates.
    Sprite,
    Differs,
}

/// How a PC data word relates to the Dreamcast word it is mapped to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    /// Both point into their own exe's file-backed sections.
    Pointer,
    /// `(low, high)` halves.
    Halves(Half, Half),
}

impl Word {
    /// Fully accounted for.
    fn matches(self) -> bool {
        !matches!(
            self,
            Self::Halves(Half::Differs, _) | Self::Halves(_, Half::Differs)
        )
    }

    /// At least one half of PC value `pc` that isn't 0 is accounted for (a record whose
    /// positions changed but whose sprite or flags didn't).
    fn partly(self, pc: u32) -> bool {
        match self {
            Self::Pointer => true,
            Self::Halves(lo, hi) => {
                (lo != Half::Differs && pc as u16 != 0)
                    || (hi != Half::Differs && pc >> 16 != 0)
                    || self.matches()
            }
        }
    }
}

/// Classifies PC data words against Dreamcast ones.
struct Classifier<'s> {
    /// File-backed section ranges of each exe (pointer targets).
    pc_ranges: Vec<std::ops::Range<u32>>,
    dc_ranges: Vec<std::ops::Range<u32>>,
    sprite: &'s dyn Fn(u16) -> Option<u16>,
}

impl<'s> Classifier<'s> {
    fn new(pc: &Exe<'_>, dc: &Exe<'_>, sprite: &'s dyn Fn(u16) -> Option<u16>) -> Self {
        let ranges = |e: &Exe<'_>| e.sections().map(|(_, va, len)| va..va + len).collect();
        Self {
            pc_ranges: ranges(pc),
            dc_ranges: ranges(dc),
            sprite,
        }
    }

    fn classify(&self, pc: u32, dc: u32) -> Word {
        if pc != dc
            && self.pc_ranges.iter().any(|r| r.contains(&pc))
            && self.dc_ranges.iter().any(|r| r.contains(&dc))
        {
            return Word::Pointer;
        }
        let half = |p: u16, d: u16| {
            if p == d {
                Half::Equal
            } else if (self.sprite)(p) == Some(d) {
                Half::Sprite
            } else {
                Half::Differs
            }
        };
        Word::Halves(
            half(pc as u16, dc as u16),
            half((pc >> 16) as u16, (dc >> 16) as u16),
        )
    }
}

/// Unique 12-byte windows of the PC data found once in the Dreamcast data: `(pc_va, dc_va)`.
fn anchors(pc: &[(u32, &[u8])], dc: &[(u32, &[u8])]) -> Vec<(u32, u32)> {
    use std::collections::HashMap;
    const K: usize = 12;
    let windows = |ranges: &[(u32, &[u8])]| {
        let mut m: HashMap<[u8; K], Vec<u32>> = HashMap::new();
        for &(va, bytes) in ranges {
            for o in (0..bytes.len().saturating_sub(K - 1)).step_by(4) {
                let w: [u8; K] = bytes[o..o + K].try_into().expect("K bytes");
                let mut distinct = w;
                distinct.sort_unstable();
                if distinct.windows(2).filter(|p| p[0] != p[1]).count() >= 4 {
                    m.entry(w).or_default().push(va + o as u32);
                }
            }
        }
        m
    };
    let (wp, wd) = (windows(pc), windows(dc));
    let mut pairs: Vec<(u32, u32)> = wp
        .iter()
        .filter(|(_, v)| v.len() == 1)
        .filter_map(|(w, v)| match wd.get(w).map(Vec::as_slice) {
            Some([d]) => Some((v[0], *d)),
            _ => None,
        })
        .collect();
    pairs.sort_unstable();
    pairs
}

/// What [`exe_map`] found.
struct ExeMap {
    segments: Vec<Segment>,
    pointers: Vec<u32>,
    sprite_fields: Vec<u32>,
    /// PC words mapped with a different Dreamcast value (kept: the Dreamcast's data).
    differs: Vec<u32>,
    /// PC words left out (no Dreamcast counterpart found).
    unmapped: Vec<u32>,
}

/// A table found by reading both exes' code rather than by the search: PC bytes `pc_va..+len`
/// are the Dreamcast's at `dc_va`; `sprites` are offsets of u16 sprite-id fields (Dreamcast ids,
/// translated), which the search can't tell when the two sprites aren't related by the sprite
/// map (the Dreamcast's own sheets for the PC's).
#[derive(Clone, Copy)]
struct Hint {
    pc_va: u32,
    len: u32,
    dc_va: u32,
    sprites: &'static [u32],
}

/// docs/re/dreamcast.md §3.5: the dialog and title-menu tables (PC 0x42b530..0x42bb90, DC
/// 0x982a8..0x98310, both in the same formats; the Dreamcast's sheets 0x4b1 (title items), 0x4d1
/// / 0x4d2 (frames) and 0x4d4 (dialog texts) for the PC's 0x513, 0x541 / 0x542 and 0x544).
const HINTS: &[Hint] = &[
    // Title items: 5 × {u16 sheet, u8 col, u8 row, u8 w, u8 h}.
    Hint {
        pc_va: 0x47c778,
        len: 32,
        dc_va: 0x982a8,
        sprites: &[0, 6, 12, 18, 24],
    },
    // The pause menu's item list (the Dreamcast's has a fourth item, 画面位置調整).
    Hint {
        pc_va: 0x47c808,
        len: 4,
        dc_va: 0x982c8,
        sprites: &[],
    },
    // Pause main, quit and retry dialogs with their item lists: {u16 frame, i8 title, i8 title
    // y, i8 cursor x, i8 items y, i8 spacing, i8 count, u32 → items}.
    Hint {
        pc_va: 0x47c810,
        len: 0x2c,
        dc_va: 0x982cc,
        sprites: &[0, 0x10, 0x20],
    },
    // Route-select group lists, 6 × i32 (−1 padded) per group: the Dreamcast has four (DC
    // 0x22e90 sets the line count to 4), its group 1 with stage 2 where the PC has 18; the
    // PC's fifth list (stage 2 four times) has no counterpart.
    Hint {
        pc_va: 0x47cb74,
        len: 0x60,
        dc_va: 0x99768,
        sprites: &[],
    },
    // Menu header (PC 0x42a820, DC 0x195c8; docs/re/dreamcast.md §13): 11 page titles
    // {u16 sheet, u8 col, u8 row, u8 w, u8 h} then 11 bar tilemaps (i16) and a pad.
    Hint {
        pc_va: 0x47c4c8,
        len: 0x5c,
        dc_va: 0x98018,
        sprites: &[
            0, 6, 12, 18, 24, 30, 36, 42, 48, 54, 60, 0x44, 0x46, 0x48, 0x4a, 0x4c, 0x4e, 0x50,
            0x52, 0x54, 0x56, 0x58,
        ],
    },
    // Its key / pad picture (slot 0x84 on the Dreamcast): two variants where the PC has three
    // (keys, pad, lever); the lever one stays unmapped.
    Hint {
        pc_va: 0x47c524,
        len: 12,
        dc_va: 0x98074,
        sprites: &[0, 6],
    },
    // Its labels 選択 / キャンセル / 決定 and a fourth (the PC's five: おわり, モード切替).
    Hint {
        pc_va: 0x47c538,
        len: 0x18,
        dc_va: 0x98080,
        sprites: &[0, 6, 12, 18],
    },
    // Its upper / lower button pictures, keys then pad, as the PC's 0x47c558..0x47c570.
    Hint {
        pc_va: 0x47c558,
        len: 0x18,
        dc_va: 0x98098,
        sprites: &[0, 6, 12, 18],
    },
    // The route-select header (PC 0x436210, DC 0x22cf8), the same three tables: key / pad
    // picture, labels, button pictures (PC 0x47cab0, 0x47cac4, 0x47cae4).
    Hint {
        pc_va: 0x47cab0,
        len: 12,
        dc_va: 0x996dc,
        sprites: &[0, 6],
    },
    Hint {
        pc_va: 0x47cac4,
        len: 0x18,
        dc_va: 0x996e8,
        sprites: &[0, 6, 12, 18],
    },
    Hint {
        pc_va: 0x47cae4,
        len: 0x18,
        dc_va: 0x99700,
        sprites: &[0, 6, 12, 18],
    },
    // Its page titles 路線選択 / 電車選択 on the header sheet (PC 0x48c584, DC 0xcd1ec).
    Hint {
        pc_va: 0x48c584,
        len: 12,
        dc_va: 0xcd1ec,
        sprites: &[0, 6],
    },
    // The intro's picture frames, 15 × i32 sprite ids in sets of five (PC 0x457a20, read by
    // 0x402fb0; DC 0xa2be0, literal pools 0x27c68, 0x27e50, 0x27f80 and 0xa2bf4 / 0xa2c08 for
    // the later sets), right before the credits tables on both.
    Hint {
        pc_va: 0x457a20,
        len: 0x3c,
        dc_va: 0xa2be0,
        sprites: &[0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 44, 48, 52, 56],
    },
    // The attract title's fade target for palette 0x17. The PC fades to palette 25 (0x48b290,
    // 0x4037f0), which the Dreamcast does not have (its GAME_INIT DC 0x3b848 sets no 0x19 /
    // 0x1a); its title (DC 0x286c8, 0x276e8) fades to its palette block + 0x2400 (DC 0xcabcc,
    // the PC's palette 14 place), which this puts where the port's fade reads.
    Hint {
        pc_va: 0x48b290,
        len: 0x400,
        dc_va: 0xcabcc,
        sprites: &[],
    },
    // The end of the route select's train-row placements (PC 0x463e6c, 16 × 10 bytes; DC
    // 0xae09c, 15 and the end mark): the slot of record 14 and what follows, where the PC has
    // its 16th record (the replay mark) and the Dreamcast x = −1.
    Hint {
        pc_va: 0x463f00,
        len: 12,
        dc_va: 0xae130,
        sprites: &[],
    },
    // The controls page's mode diagrams, 6 × i16 sprite ids and a 0 (PC 0x487684, read by
    // 0x42ad10; DC 0xc87c0, read by DC 0x19bdc): mapped by the search, but its ids need
    // translating.
    Hint {
        pc_va: 0x487684,
        len: 12,
        dc_va: 0xc87c0,
        sprites: &[0, 2, 4, 6, 8, 10],
    },
    // Name-entry legends, keyboard and lever: 2 × {u16 sheet, u8 col, u8 row, u8 w, u8 h}
    // (PC 0x486184 / 0x48618a on sheet 0x53f; DC 0xd09d8 on its own sheet 0x4cf, pad and lever).
    Hint {
        pc_va: 0x486184,
        len: 12,
        dc_va: 0xd09d8,
        sprites: &[0, 6],
    },
    // Attract items: 13 function pointers then 0 (PC 0x484e30 for Attract_Run 0x402700, DC
    // 0xce0e8: the same sequence, four photo items in a row).
    Hint {
        pc_va: 0x484e30,
        len: 0x38,
        dc_va: 0xce0e8,
        sprites: &[],
    },
    // Dialog texts: {u16 sheet, u8 col, u8 row, u8 w, u8 h} × 29 (PC 0x48bbb0, DC 0xcc3cc).
    Hint {
        pc_va: 0x48bbb0,
        len: 0xb0,
        dc_va: 0xcc3cc,
        sprites: &[
            0, 6, 12, 18, 24, 30, 36, 42, 48, 54, 60, 66, 72, 78, 84, 90, 96, 102, 108, 114, 120,
            126, 132, 138, 144, 150, 156, 162, 168,
        ],
    },
];

/// Tables of the PC's per-resolution-mode records whose 640×480 entry the Dreamcast keeps
/// alone: `count` entries of `len` bytes, every `pc_stride` bytes from `pc_va` (the mode-1
/// entry of the first record) and back to back from `dc_va`; `sprites` as in [`Hint`], per
/// entry.
struct Strided {
    pc_va: u32,
    pc_stride: u32,
    dc_va: u32,
    len: u32,
    count: u32,
    sprites: &'static [u32],
}

/// docs/re/dreamcast.md §14: the ending credits, 0x30-byte records of four 12-byte placements
/// `{tbl, x, y, fade kind, n, duration}`, 36 with the end mark (PC 0x4040a0 / 0x404920; DC
/// literal pools 0x29238, 0x29240, 0x2a090).
const STRIDED: &[Strided] = &[
    // The plain ending's (PC 0x457a5c, DC 0xa2c1c).
    Strided {
        pc_va: 0x457a68,
        pc_stride: 0x30,
        dc_va: 0xa2c1c,
        len: 12,
        count: 36,
        sprites: &[0],
    },
    // The full ending's (PC 0x45811c, DC 0xa2dcc).
    Strided {
        pc_va: 0x458128,
        pc_stride: 0x30,
        dc_va: 0xa2dcc,
        len: 12,
        count: 36,
        sprites: &[0],
    },
];

/// [`HINTS`] and the entries of [`STRIDED`] as hints of their own.
fn hints() -> Vec<Hint> {
    let strided = STRIDED.iter().flat_map(|s| {
        (0..s.count).map(move |k| Hint {
            pc_va: s.pc_va + k * s.pc_stride,
            len: s.len,
            dc_va: s.dc_va + k * s.len,
            sprites: s.sprites,
        })
    });
    HINTS.iter().copied().chain(strided).collect()
}

/// The PC data as words, and lookups into the Dreamcast data.
struct Words<'a> {
    /// `(va, value)` of every PC data word, ascending.
    pc: Vec<(u32, u32)>,
    dc: Vec<(u32, &'a [u8])>,
}

impl Words<'_> {
    fn dc_word(&self, va: u32) -> Option<u32> {
        self.dc.iter().find_map(|&(base, b)| {
            let o = va.checked_sub(base)? as usize;
            Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
        })
    }

    fn index(&self, va: u32) -> Option<usize> {
        self.pc.binary_search_by_key(&va, |w| w.0).ok()
    }
}

/// Grows a seed (PC word `i` ↔ Dreamcast `dva`) both ways while the words keep matching,
/// tolerating up to two differing words in a row (changed values). Returns the matched index
/// range and the number of matching words.
fn extend(w: &Words<'_>, i: usize, dva: u32, c: &Classifier<'_>) -> (usize, usize, usize) {
    const GAP: usize = 2;
    let delta = i64::from(dva) - i64::from(w.pc[i].0);
    let ok = |k: usize| -> Option<bool> {
        let (va, value) = w.pc[k];
        let d = w.dc_word(u32::try_from(i64::from(va) + delta).ok()?)?;
        Some(c.classify(value, d).partly(value))
    };
    let walk = |step: isize| -> (usize, usize) {
        let (mut last, mut good, mut gap) = (i, 0, 0);
        let mut k = i as isize;
        loop {
            k += step;
            // Stop at a gap between sections (non-adjacent VAs).
            let prev = (k - step) as usize;
            if k < 0 || k as usize >= w.pc.len() || w.pc[k as usize].0.abs_diff(w.pc[prev].0) != 4 {
                break;
            }
            match ok(k as usize) {
                Some(true) => {
                    last = k as usize;
                    good += 1;
                    gap = 0;
                }
                Some(false) if gap < GAP => gap += 1,
                _ => break,
            }
        }
        (last, good)
    };
    let (lo, a) = walk(-1);
    let (hi, b) = walk(1);
    (lo, hi, a + b + usize::from(ok(i) == Some(true)))
}

/// Data VAs each function's bytes mention: every u32 at any offset (x86 immediates and
/// displacements) or at 4-byte steps (SH-4 literal pools), within `data`.
fn function_refs(
    exe: &Exe<'_>,
    starts: &[u32],
    data: &[std::ops::Range<u32>],
    step: usize,
) -> Vec<(u32, Vec<u32>)> {
    starts
        .windows(2)
        .filter_map(|w| {
            let (s, e) = (w[0], w[1].min(w[0] + 0x4000));
            let b = exe.bytes_at(s, (e - s) as usize).ok()?;
            let mut refs: Vec<u32> = (0..b.len().saturating_sub(3))
                .step_by(step)
                .map(|o| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]))
                .filter(|v| data.iter().any(|r| r.contains(v)))
                .collect();
            refs.sort_unstable();
            refs.dedup();
            Some((s, refs))
        })
        .collect()
}

/// Tables found through function pairs: a PC function and the Dreamcast function that shares
/// the most mapped data references are the same code, so an unmapped table one of them
/// reads is among the unmapped tables the other reads. Each such PC reference is tried as a
/// seed against each such Dreamcast one and kept where it grows into a segment of at least
/// three matching words. Returns how many were kept.
fn function_pair_seeds(
    pc: &Exe<'_>,
    dc: &Exe<'_>,
    w: &Words<'_>,
    c: &Classifier<'_>,
    best: &mut [(usize, i64)],
    pc_fns: &[u32],
    dc_fns: &[u32],
) -> usize {
    let pc_data: Vec<_> = data_ranges(pc)
        .iter()
        .map(|&(v, b)| v..v + b.len() as u32)
        .collect();
    let dc_data: Vec<_> = data_ranges(dc)
        .iter()
        .map(|&(v, b)| v..v + b.len() as u32)
        .collect();
    let pc_refs = function_refs(pc, pc_fns, &pc_data, 1);
    let dc_refs = function_refs(dc, dc_fns, &dc_data, 4);
    let dc_of = |pva: u32, best: &[(usize, i64)]| {
        let i = w.index(pva & !3)?;
        (best[i].0 > 0).then(|| u32::try_from(i64::from(pva) + best[i].1).ok())?
    };
    // Which Dreamcast data words some segment already covers.
    let covered = |best: &[(usize, i64)]| -> std::collections::HashSet<u32> {
        (0..w.pc.len())
            .filter(|&i| best[i].0 > 0)
            .filter_map(|i| u32::try_from(i64::from(w.pc[i].0) + best[i].1).ok())
            .collect()
    };
    let mut by_dc: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
    for (k, (_, refs)) in dc_refs.iter().enumerate() {
        for r in refs {
            by_dc.entry(*r).or_default().push(k);
        }
    }
    let mut kept = 0;
    for (_, refs) in &pc_refs {
        let mut votes: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for &r in refs {
            if let Some(d) = dc_of(r, best) {
                for &k in by_dc.get(&d).into_iter().flatten() {
                    *votes.entry(k).or_default() += 1;
                }
            }
        }
        let Some((&g, &n)) = votes
            .iter()
            .max_by_key(|(k, n)| (**n, std::cmp::Reverse(**k)))
        else {
            continue;
        };
        if n < 2 {
            continue;
        }
        let cov = covered(best);
        let dc_open: Vec<u32> = dc_refs[g]
            .1
            .iter()
            .copied()
            .filter(|d| !cov.contains(&(d & !3)))
            .collect();
        let open: Vec<u32> = refs
            .iter()
            .copied()
            .filter(|&r| r % 4 == 0 && dc_of(r, best).is_none())
            .collect();
        for r in open {
            let Some(i) = w.index(r) else { continue };
            let found = dc_open
                .iter()
                .filter(|d| *d % 4 == 0)
                .map(|&d| (extend(w, i, d, c), d))
                .filter(|((_, _, score), _)| *score >= 3)
                .max_by_key(|((_, _, score), _)| *score);
            if let Some(((lo, hi, score), d)) = found {
                let delta = i64::from(d) - i64::from(r);
                for b in &mut best[lo..=hi] {
                    if score > b.0 {
                        *b = (score, delta);
                    }
                }
                kept += 1;
            }
        }
    }
    kept
}

/// Maps every word of the PC exe's data into the Dreamcast exe: seeds (unique anchors, then
/// the pointer pairs the mapping reveals) grown into segments; each word takes the delta of
/// the best-matching segment that covers it. Objects may sit in another order on the
/// Dreamcast, so segments need not ascend.
fn exe_map(
    pc: &Exe<'_>,
    dc: &Exe<'_>,
    sprite: &dyn Fn(u16) -> Option<u16>,
    functions: Option<&(Vec<u32>, Vec<u32>)>,
) -> ExeMap {
    let c = Classifier::new(pc, dc, sprite);
    let pcr = data_ranges(pc);
    let w = Words {
        pc: pcr
            .iter()
            .flat_map(|&(base, b)| {
                b.as_chunks::<4>()
                    .0
                    .iter()
                    .enumerate()
                    .map(move |(k, c)| (base + 4 * k as u32, u32::from_le_bytes(*c)))
            })
            .collect(),
        dc: data_ranges(dc),
    };
    let n = w.pc.len();
    // Per word: (score of the covering segment, delta).
    let mut best: Vec<(usize, i64)> = vec![(0, 0); n];
    let mut dc_by_value: std::collections::HashMap<u32, Vec<u32>> =
        std::collections::HashMap::new();
    for &(base, b) in &w.dc {
        for (k, c) in b.as_chunks::<4>().0.iter().enumerate() {
            let v = u32::from_le_bytes(*c);
            dc_by_value.entry(v).or_default().push(base + 4 * k as u32);
        }
    }
    let mut seeds = anchors(&pcr, &w.dc);
    println!("exe: {} anchors", seeds.len());
    for round in 0..8 {
        let mut grown = 0;
        for &(pva, dva) in &seeds {
            let Some(i) = w.index(pva) else { continue };
            let delta = i64::from(dva) - i64::from(pva);
            if best[i].1 == delta && best[i].0 > 0 {
                continue; // already inside a segment with this delta
            }
            let (lo, hi, score) = extend(&w, i, dva, &c);
            grown += 1;
            for b in &mut best[lo..=hi] {
                if score > b.0 {
                    *b = (score, delta);
                }
            }
        }
        // Pointer pairs as new seeds: a PC pointer P whose Dreamcast word is Q says P ↔ Q.
        seeds = (0..n)
            .filter(|&i| best[i].0 > 0)
            .filter_map(|i| {
                let (va, p) = w.pc[i];
                let q = w.dc_word(u32::try_from(i64::from(va) + best[i].1).ok()?)?;
                (c.classify(p, q) == Word::Pointer && w.index(p).is_some()).then_some((p, q))
            })
            .filter(|&(p, q)| {
                let i = w.index(p).expect("checked");
                best[i].0 == 0 || i64::from(q) - i64::from(p) != best[i].1
            })
            .collect();
        // And the other way: an unmapped PC pointer to P, where P is mapped to Q, sits where
        // the Dreamcast holds Q, if it holds Q once (pointer tables carry no anchors).
        let mut reverse = 0;
        for i in 0..n {
            if best[i].0 > 0 {
                continue;
            }
            let (va, p) = w.pc[i];
            let Some(j) = w.index(p).filter(|&j| best[j].0 > 0) else {
                continue;
            };
            let Ok(q) = u32::try_from(i64::from(p) + best[j].1) else {
                continue;
            };
            if let Some([at]) = dc_by_value.get(&q).map(Vec::as_slice) {
                seeds.push((va, *at));
                reverse += 1;
            }
        }
        seeds.sort_unstable();
        seeds.dedup();
        println!(
            "exe: round {round}: grew {grown} seeds, {} new pointer seeds ({reverse} by target)",
            seeds.len()
        );
        if seeds.is_empty() {
            break;
        }
    }
    if let Some((pc_fns, dc_fns)) = functions {
        for round in 0..3 {
            let n_new = function_pair_seeds(pc, dc, &w, &c, &mut best, pc_fns, dc_fns);
            println!("exe: function pairs round {round}: {n_new} tables found");
            if n_new == 0 {
                break;
            }
        }
    }
    // Tables found by reading the code (HINTS) override whatever the search chose.
    let hints = hints();
    for h in &hints {
        let delta = i64::from(h.dc_va) - i64::from(h.pc_va);
        for va in (h.pc_va..h.pc_va + h.len).step_by(4) {
            if let Some(i) = w.index(va) {
                best[i] = (usize::MAX, delta);
            }
        }
    }
    // An unmapped run between two segments with the same delta is the same layout with
    // changed contents (a different palette, retuned values): map it with that delta.
    let mut i = 0;
    while i < n {
        if best[i].0 > 0 {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && best[i].0 == 0 {
            i += 1;
        }
        let contiguous = |a: usize, b: usize| w.pc[b].0 - w.pc[a].0 == 4 * (b - a) as u32;
        if start > 0 && i < n && contiguous(start - 1, i) && best[start - 1].1 == best[i].1 {
            let fill = (1, best[i].1);
            for b in &mut best[start..i] {
                *b = fill;
            }
        }
    }
    // Tables the Dreamcast keeps with other field widths ([`WIDENED`]): no segment.
    for &(va, len, _) in WIDENED {
        for v in (va..va + len).step_by(4) {
            if let Some(i) = w.index(v) {
                best[i] = (0, 0);
            }
        }
    }
    let mut map = ExeMap {
        segments: Vec::new(),
        pointers: Vec::new(),
        sprite_fields: Vec::new(),
        differs: Vec::new(),
        unmapped: Vec::new(),
    };
    for h in &hints {
        map.sprite_fields
            .extend(h.sprites.iter().map(|o| h.pc_va + o));
    }
    for (i, &(va, value)) in w.pc.iter().enumerate() {
        let dva = (best[i].0 > 0)
            .then(|| u32::try_from(i64::from(va) + best[i].1).ok())
            .flatten();
        let Some((dva, d)) = dva.and_then(|d| Some((d, w.dc_word(d)?))) else {
            map.unmapped.push(va);
            continue;
        };
        match map.segments.last_mut() {
            Some(g) if g.pc_va + g.len == va && g.dc_va + g.len == dva => g.len += 4,
            _ => map.segments.push(Segment {
                pc_va: va,
                len: 4,
                dc_va: dva,
            }),
        }
        let word = c.classify(value, d);
        if let Word::Halves(lo, hi) = word {
            if lo == Half::Sprite {
                map.sprite_fields.push(va);
            }
            if hi == Half::Sprite {
                map.sprite_fields.push(va + 2);
            }
        }
        if word == Word::Pointer {
            map.pointers.push(va);
        } else if !word.matches() {
            map.differs.push(va);
        }
    }
    map.sprite_fields.sort_unstable();
    map.sprite_fields.dedup();
    map
}

/// Short runs of unmapped PC data (up to [`CONST_WORDS`] words, in `.rdata`) whose every
/// non-zero word occurs in the Dreamcast's code: compiler constants (floats, doubles) that the
/// SH-4 compiler keeps in each function's literal pool rather than in shared data.
fn code_constants(
    pc: &Exe<'_>,
    dc: &Exe<'_>,
    unmapped: &[u32],
    reads: &[(u32, u32)],
) -> Vec<(u32, Vec<u8>)> {
    let read = |va: u32| reads.iter().any(|&(s, e)| (s..e).contains(&va));
    const CONST_WORDS: usize = 4;
    let rdata = pc
        .sections()
        .find(|(n, ..)| *n == ".rdata")
        .map(|(_, va, len)| va..va + len);
    let Some((_, text_va, text_len)) = dc.sections().find(|(n, ..)| *n == ".text") else {
        return Vec::new();
    };
    let text = dc.bytes_at(text_va, text_len as usize).unwrap_or(&[]);
    let in_code: std::collections::HashSet<u32> = text
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < unmapped.len() {
        let start = i;
        while i + 1 < unmapped.len() && unmapped[i + 1] == unmapped[i] + 4 {
            i += 1;
        }
        i += 1;
        let run = &unmapped[start..i];
        if !rdata.as_ref().is_some_and(|r| r.contains(&run[0])) {
            continue;
        }
        // The words of the run that occur in the code, in groups of up to CONST_WORDS.
        let mut k = 0;
        while k < run.len() {
            let word = |k: usize| pc.u32_at(run[k]).ok();
            if !read(run[k]) || !word(k).is_some_and(|w| w != 0 && in_code.contains(&w)) {
                k += 1;
                continue;
            }
            let s = k;
            while k < run.len()
                && k - s < CONST_WORDS
                && read(run[k])
                && word(k).is_some_and(|w| in_code.contains(&w))
            {
                k += 1;
            }
            if let Ok(bytes) = pc.bytes_at(run[s], (k - s) * 4) {
                out.push((run[s], bytes.to_vec()));
            }
        }
    }
    out
}

/// One placement `{x, y, layer, palette, slot}`.
type Place = [i16; 5];

fn place(b: &[u8], o: usize) -> Option<Place> {
    const SLOTS: i16 = 207;
    let v: Place = std::array::from_fn(|i| i16::from_le_bytes([b[o + 2 * i], b[o + 2 * i + 1]]));
    ((-64..1100).contains(&v[0])
        && (-64..800).contains(&v[1])
        && (0..=3).contains(&v[2])
        && (0..128).contains(&v[3])
        && (0..SLOTS).contains(&v[4]))
    .then_some(v)
}

/// Tables of placement rows ended by a row whose x is −1, `stride` bytes per row, the
/// placement for 640×480 at `at` within a row (PC: four modes, the 640 one at 10; Dreamcast:
/// one): `(va, rows)`. A PC row counts only if its four modes share layer, palette and slot.
fn placement_tables(exe: &Exe<'_>, stride: usize, at: usize) -> Vec<(u32, Vec<Place>)> {
    let mut out = Vec::new();
    for (base, b) in data_ranges(exe) {
        let row = |o: usize| -> Option<Place> {
            if o + stride > b.len() {
                return None;
            }
            let p = place(b, o + at)?;
            (0..stride / 10)
                .all(|m| place(b, o + 10 * m).is_some_and(|q| q[2..] == p[2..]))
                .then_some(p)
        };
        let mut o = 0;
        while o + stride <= b.len() {
            let mut rows = Vec::new();
            while let Some(p) = row(o + stride * rows.len()) {
                rows.push(p);
            }
            let end = o + stride * rows.len();
            let ended = end + 2 <= b.len() && i16::from_le_bytes([b[end], b[end + 1]]) == -1;
            if rows.len() >= 2 && ended {
                out.push((base + o as u32, rows));
                o = end + stride;
            } else {
                o += 2;
            }
        }
    }
    out
}

/// The longest common subsequence of two placement lists by (layer, palette, slot): the
/// matched index pairs.
fn align_places(a: &[Place], b: &[Place]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    let mut t = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            t[i][j] = if a[i][2..] == b[j][2..] {
                t[i + 1][j + 1] + 1
            } else {
                t[i + 1][j].max(t[i][j + 1])
            };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < n && j < m {
        if a[i][2..] == b[j][2..] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if t[i + 1][j] >= t[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

/// The PC's slot-layout tables and the Dreamcast's counterparts, matched by their (layer,
/// palette, slot) sequence (the longest alignment, then the most equal 640×480 coordinates);
/// PC rows the Dreamcast table lacks become PC-only rows.
fn layout_tables(pc: &Exe<'_>, dc: &Exe<'_>) -> (Vec<Layout>, Vec<String>) {
    let dc_tables = placement_tables(dc, 10, 0);
    let mut found = Vec::new();
    let mut problems = Vec::new();
    for (pc_va, rows) in placement_tables(pc, 40, 10) {
        let best = dc_tables
            .iter()
            .map(|(dva, d)| {
                let pairs = align_places(&rows, d);
                let exact = pairs
                    .iter()
                    .filter(|&&(i, j)| rows[i][..2] == d[j][..2])
                    .count();
                (pairs.len(), exact, *dva, pairs)
            })
            .max_by_key(|c| (c.0, c.1));
        match best {
            Some((n, exact, dc_va, pairs)) if n * 5 >= rows.len() * 3 && n >= 2 => {
                let mut map: Vec<LayoutRow> =
                    rows.iter().map(|r| LayoutRow::PcOnly(r[4])).collect();
                for (i, j) in pairs {
                    map[i] = LayoutRow::Dc(u16::try_from(j).unwrap_or(u16::MAX));
                }
                println!(
                    "  layout {pc_va:#x} ({} rows) ← {dc_va:#x}: {n} rows matched, {exact} at the PC's place",
                    rows.len()
                );
                found.push(Layout {
                    pc_va,
                    dc_va,
                    rows: map,
                });
            }
            other => problems.push(format!(
                "layout {pc_va:#x} ({} rows): best match {} rows",
                rows.len(),
                other.map_or(0, |o| o.0)
            )),
        }
    }
    (found, problems)
}

fn map(
    pc_dir: &Path,
    dc_dir: &Path,
    reads: &[(u32, u32)],
    functions: Option<&Vec<u32>>,
    out: Option<&Path>,
) -> Result<()> {
    let pc_data = pc_dir.join("DATA");
    let pc_cg_bytes = read_ci(&pc_data, "cg.rom")?;
    let pc_cg = CgFile::parse(&pc_cg_bytes)?;
    let pc_maps = parse_tbl(&read_ci(&pc_data, "tbl.rom")?)?;
    let cg2_bytes = read_ci(dc_dir, "cg2.rom")?;
    let cg2 = CgFile::parse(&cg2_bytes)?;
    let cg1_bytes = read_ci(dc_dir, "cg1.rom")?;
    let cg1 = Cg1::parse(&cg1_bytes)?;
    let cg1_tex: Vec<Vec<u8>> = (0..cg1.len())
        .map(|i| cg1.texture_rgba8(i).expect("in range"))
        .collect();
    let dc_maps = parse_dc_tbl(&read_ci(dc_dir, "tbl.rom")?)?;

    let pc = pc_art(&pc_maps, &pc_cg)?;
    let dc = dc_art(&dc_maps, &cg2, &cg1_tex)?;
    let pairs = align_sprites(&pc, &dc);
    let matched = pairs.iter().flatten().count();
    let exact = pairs
        .iter()
        .flatten()
        .filter(|(j, s)| dc_maps[*j].indexed && *s == 1.0)
        .count();
    println!(
        "sprites: {} PC, {} Dreamcast, {matched} matched ({exact} indexed and identical)",
        pc.len(),
        dc.len()
    );
    for (i, p) in pairs.iter().enumerate() {
        match p {
            Some((j, s)) if *s < 0.999 => println!(
                "  pc {i:#05x} ~ dc {j:#05x} {}x{} {} similarity {s:.3}",
                pc[i].width,
                pc[i].height,
                if dc_maps[*j].indexed {
                    "indexed"
                } else {
                    "direct"
                }
            ),
            None => println!(
                "  pc {i:#05x} {}x{}: no Dreamcast sprite",
                pc[i].width, pc[i].height
            ),
            _ => {}
        }
    }
    let pc_exe_bytes = read_ci(&pc_dir.join("BIN"), "dengo3k.exe")?;
    let pc_exe = Exe::parse(&pc_exe_bytes)?;
    let palettes = candidate_palettes(&pc_exe);
    println!("{} candidate palettes", palettes.len());
    let mut fits = Vec::new();
    for (i, p) in pairs.iter().enumerate() {
        let Some((j, _)) = p else { continue };
        if dc_maps[*j].indexed {
            continue;
        }
        let acc = colours_by_index(&pc[i], &dc[*j]);
        let mut scored: Vec<(f64, u32)> = palettes
            .iter()
            .map(|(va, pal)| (palette_error(&acc, pal), *va))
            .collect();
        scored.sort_by(|a, b| a.0.total_cmp(&b.0));
        fits.push((i, scored[0], scored.get(1).copied()));
    }
    let mut by_err: Vec<_> = fits.iter().collect();
    by_err.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    let bucket = |lo: f64, hi: f64| fits.iter().filter(|f| f.1.0 >= lo && f.1.0 < hi).count();
    println!(
        "palette fit error: <5 {}, 5-15 {}, 15-40 {}, 40-100 {}, >=100 {}",
        bucket(0.0, 5.0),
        bucket(5.0, 15.0),
        bucket(15.0, 40.0),
        bucket(40.0, 100.0),
        bucket(100.0, f64::MAX)
    );
    println!("palette fits, worst first:");
    for (i, best, second) in by_err.iter().take(30) {
        println!(
            "  pc {i:#05x}: {:#x} err {:.1} (next {:x?})",
            best.1, best.0, second
        );
    }
    if let Ok(list) = std::env::var("DC_DUMP") {
        std::fs::create_dir_all("out/dreamcast")?;
        for id in list
            .split(',')
            .filter_map(|s| usize::from_str_radix(s.trim_start_matches("0x"), 16).ok())
        {
            let Some((j, _)) = pairs[id] else { continue };
            let (w, h) = (
                usize::from(pc[id].width) * 16,
                usize::from(pc[id].height) * 16,
            );
            let pal = fits.iter().find(|f| f.0 == id).map(|f| f.1.1);
            let pal = pal
                .and_then(|va| palettes.iter().find(|p| p.0 == va))
                .map(|p| p.1.clone());
            let mut img = image::RgbaImage::new((w * 2) as u32, h as u32);
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let a = match (&pal, &pc[id].indices) {
                        (Some(p), Some(ix)) => p.rgba(ix[i]),
                        (None, Some(ix)) => [ix[i], ix[i], ix[i], 255],
                        _ => [0; 4],
                    };
                    let b = dc[j]
                        .rgba
                        .as_ref()
                        .map(|c| c[i])
                        .or_else(|| dc[j].indices.as_ref().map(|ix| [ix[i], ix[i], ix[i], 255]))
                        .unwrap_or([0; 4]);
                    img.put_pixel(x as u32, y as u32, image::Rgba(a));
                    img.put_pixel((w + x) as u32, y as u32, image::Rgba(b));
                }
            }
            img.save(format!("out/dreamcast/sprite-{id:03x}.png"))?;
        }
    }

    // The map's sprite part.
    let mut m = Map {
        pc_sprites: u16::try_from(pc.len())?,
        ..Map::default()
    };
    for (i, p) in pairs.iter().enumerate() {
        let Some((j, _)) = *p else { continue };
        let (i, j) = (u16::try_from(i)?, u16::try_from(j)?);
        match m.sprites.last_mut() {
            Some((p0, d0, c)) if *p0 + *c == i && *d0 + *c == j => *c += 1,
            _ => m.sprites.push((i, j, 1)),
        }
    }
    let matched_dc: std::collections::HashSet<usize> =
        pairs.iter().flatten().map(|&(j, _)| j).collect();
    m.extra = (0..dc.len())
        .filter(|j| !matched_dc.contains(j))
        .map(u16::try_from)
        .collect::<std::result::Result<_, _>>()?;

    // The exe.
    let dc_exe_bytes = read_ci(dc_dir, "dengo3k.exe")?;
    let dc_exe = Exe::parse(&dc_exe_bytes)?;
    let sprite = |p: u16| m.dc_sprite(p);
    let dc_functions = pdata_starts(&dc_exe);
    println!("exe: {} Dreamcast functions in .pdata", dc_functions.len());
    let pairs_of = functions.map(|pc| (pc.clone(), dc_functions));
    let em = exe_map(&pc_exe, &dc_exe, &sprite, pairs_of.as_ref());
    m.sections = pc_exe
        .sections()
        .filter(|(n, ..)| *n == ".rdata" || *n == ".data")
        .map(|(n, va, len)| (n.to_owned(), va, len))
        .collect();
    m.segments = em.segments;
    m.pointers = em.pointers;
    m.sprite_fields = em.sprite_fields;
    // Functions: a pointer field that points into code on both sides pairs the two functions.
    let in_text = |e: &Exe<'_>, v: u32| {
        e.sections()
            .any(|(n, va, len)| n == ".text" && (va..va + len).contains(&v))
    };
    let mut code: std::collections::BTreeMap<u32, Option<u32>> = std::collections::BTreeMap::new();
    for &va in &m.pointers {
        let (Ok(pv), Some(dv)) = (
            pc_exe.u32_at(va),
            m.dc_va(va).and_then(|d| dc_exe.u32_at(d).ok()),
        ) else {
            continue;
        };
        if in_text(&pc_exe, pv) && in_text(&dc_exe, dv) {
            let e = code.entry(dv).or_insert(Some(pv));
            if *e != Some(pv) {
                *e = None; // conflicting pairs: not the same function
            }
        }
    }
    m.code = code
        .into_iter()
        .filter_map(|(d, p)| Some((d, p?)))
        .collect();
    println!(
        "exe: {} functions paired through code pointers",
        m.code.len()
    );
    let (layouts, problems) = layout_tables(&pc_exe, &dc_exe);
    println!("exe: {} slot-layout tables", layouts.len());
    for p in &problems {
        println!("  {p}");
    }
    m.layouts = layouts;
    m.modes = MODE_ARRAYS
        .iter()
        .map(|&(va, _)| Ok((va, pc_exe.u32_at(va + 4)? as i32)))
        .chain(MODE_VALUES.iter().map(|&(va, v, _)| Ok((va, v))))
        .collect::<Result<_>>()?;
    m.modes.sort_by_key(|m| m.0);
    m.stacks = STACKS
        .iter()
        .map(|&(va, code, n, _)| {
            Ok((
                va,
                shuppatsu_formats::code::stack_table(pc_exe.bytes_at(va, code)?, n)?,
            ))
        })
        .collect::<Result<_>>()?;
    m.consts = code_constants(&pc_exe, &dc_exe, &em.unmapped, reads);
    // In the pair tables the 640×480 pairs replace words found by value alone.
    m.consts.retain(|&(c, _)| {
        !PAIR_ARRAYS
            .iter()
            .any(|&(va, count, _)| (va..va + count * 0x20).contains(&c))
            && !WIDENED
                .iter()
                .any(|&(va, len, _)| (va..va + len).contains(&c))
    });
    for &(va, len, _) in WIDENED {
        m.consts
            .push((va, pc_exe.bytes_at(va, len as usize)?.to_vec()));
    }
    for &(va, count, _) in PAIR_ARRAYS {
        for k in 0..count {
            let pair = va + 8 + k * 0x20;
            m.consts.push((pair, pc_exe.bytes_at(pair, 8)?.to_vec()));
        }
    }
    m.consts.sort_by_key(|c| c.0);
    println!(
        "exe: {} constants ({} bytes) found in the Dreamcast's code instead of its data",
        m.consts.len(),
        m.consts.iter().map(|c| c.1.len()).sum::<usize>()
    );
    let mapped: u32 = m.segments.iter().map(|g| g.len).sum();
    println!(
        "exe: {} segments, {mapped:#x} bytes mapped, {} pointers, {} sprite fields, {} differing \
         words kept, {} words unmapped",
        m.segments.len(),
        m.pointers.len(),
        m.sprite_fields.len(),
        em.differs.len(),
        em.unmapped.len()
    );
    // Pointers must land where the PC's do once translated back.
    let bad_ptr: Vec<String> = m
        .pointers
        .iter()
        .filter_map(|&va| {
            let pc_value = pc_exe.u32_at(va).ok()?;
            let dc_value = dc_exe.u32_at(m.dc_va(va)?).ok()?;
            (m.pc_va(dc_value) != Some(pc_value)).then(|| {
                format!(
                    "{va:#x}: pc {pc_value:#x}, dc {dc_value:#x} → {:x?}",
                    m.pc_va(dc_value)
                )
            })
        })
        .collect();
    println!(
        "exe: {} pointers that don't translate to the PC's target",
        bad_ptr.len()
    );
    for b in bad_ptr.iter().take(12) {
        println!("  {b}");
    }

    // Direct-colour sprites: re-index into a PC palette when one fits and the Dreamcast exe
    // holds the same colours there, else a palette of their own.
    const GOOD_FIT: f64 = 20.0;
    for (i, best, _) in &fits {
        let same_in_dc = m
            .dc_va(best.1)
            .and_then(|dva| dc_exe.bytes_at(dva, Palette::BYTES).ok())
            .is_some_and(|d| pc_exe.bytes_at(best.1, Palette::BYTES).ok() == Some(d))
            && m.dc_va(best.1 + Palette::BYTES as u32 - 4)
                == m.dc_va(best.1).map(|d| d + Palette::BYTES as u32 - 4);
        if best.0 < GOOD_FIT && same_in_dc {
            m.quantise.push((u16::try_from(*i)?, best.1));
        } else {
            m.own_palette.push(u16::try_from(*i)?);
        }
    }
    // Dreamcast-only sprites in direct colour have no PC palette to fit.
    for (n, &d) in m.extra.iter().enumerate() {
        if !dc_maps[usize::from(d)].indexed {
            m.own_palette.push(m.pc_sprites + u16::try_from(n)?);
        }
    }
    m.own_palette.sort_unstable();
    println!(
        "palettes: {} sprites re-indexed into PC palettes, {} with their own",
        m.quantise.len(),
        m.own_palette.len()
    );

    // How the engine's reads fare.
    if !reads.is_empty() {
        let (mut total, mut bad) = (0, 0);
        for &(s, e) in reads {
            if !(0x44e000..0x859000).contains(&s) {
                println!("  trace {s:#x}..{e:#x}: not data (code or resources)");
                continue;
            }
            let words = ((s & !3)..e).step_by(4);
            let unmapped = words.clone().filter(|v| m.dc_va(*v).is_none()).count();
            let differs = words
                .clone()
                .filter(|v| em.differs.binary_search(v).is_ok())
                .count();
            total += 1;
            if unmapped + differs > 0 {
                bad += 1;
                println!(
                    "  trace {s:#x}..{e:#x} ({} words): {unmapped} unmapped, {differs} differ",
                    words.count()
                );
            }
        }
        println!("trace: {bad} of {total} data ranges not fully equal");
    }

    let text = m.to_text(
        "Generated by `shuppatsu-tools dreamcast map` from the PC (3000-bandai) and Dreamcast\n\
         releases. Ids and addresses only, no game data (docs/re/dreamcast.md §3).",
    );
    match out {
        Some(p) => {
            std::fs::write(p, &text)?;
            println!("wrote {}", p.display());
        }
        None => println!("(no --out: map not written)"),
    }
    Ok(())
}
