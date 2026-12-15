//! CHD images (MAME's "Compressed Hunks of Data", version 5, as `chdman createcd` writes them),
//! for importing from a CHD of the disc (docs/re/disc-import.md). Hand-written to stay within
//! the dependency allowlist, after MAME's `chd.cpp`, `chdcodec.cpp`, `huffman.cpp` and
//! `cdrom.cpp` (format behaviour only; the code is new).
//!
//! A CHD is the image's bytes cut into hunks of `hunk_bytes`, each stored with one of up to
//! four codecs named in the header, uncompressed, or as a copy of another hunk. [`Chd`] reads
//! it through [`ReadAt`] and is itself a [`ReadAt`] of the uncompressed image, decoding hunks on
//! demand (the last one is kept) and checking each against its stored CRC-16.
//!
//! A CD's image is its frames of 2448 bytes (2352 sector bytes, then 96 of subchannel), the
//! tracks one after another, each padded to a multiple of four frames; [`Chd::tracks`] lists
//! them from the metadata (`CHT2`, `CHTR`, and `CHGD` for a GD-ROM). The CD codecs (`cdlz`,
//! `cdzl`, `cdfl`) compress the sector bytes and the subchannel separately; `cdlz` and `cdzl`
//! also drop the sync pattern and ECC of Mode 1 sectors whose ECC was correct, which the
//! reader restores. Supported codecs: `cdlz`, `cdzl`, `cdfl`, `zlib`, `lzma`; not `zstd` /
//! `cdzs`, `huff`, or images that need a parent CHD.

use crate::disc::ReadAt;
use crate::error::{FormatError, Result};
use crate::{flac, inflate, lzma};
use std::cell::RefCell;

const WHAT: &str = "CHD image";

fn bad(detail: impl Into<String>) -> FormatError {
    FormatError::invalid(WHAT, detail)
}

/// The tag at byte 0.
pub const MAGIC: &[u8; 8] = b"MComprHD";
const HEADER_V5: usize = 124;

/// Bytes of one CD frame in the image: a raw sector and its subchannel.
pub const CD_FRAME: usize = 2448;
const CD_SECTOR: usize = 2352;
const CD_SUBCODE: usize = 96;
/// Tracks start on a multiple of this many frames.
const CD_TRACK_PADDING: u32 = 4;

const fn tag(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

const CODEC_ZLIB: u32 = tag(b"zlib");
const CODEC_LZMA: u32 = tag(b"lzma");
const CODEC_CDZL: u32 = tag(b"cdzl");
const CODEC_CDLZ: u32 = tag(b"cdlz");
const CODEC_CDFL: u32 = tag(b"cdfl");

/// How a hunk is stored (the v5 map's types after decoding).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// With the header's codec 0..3.
    Codec(u8),
    Uncompressed,
    /// The same as hunk `offset`.
    SameAs,
    /// Zero bytes (an uncompressed CHD's unwritten hunk).
    Zero,
}

#[derive(Debug, Clone, Copy)]
struct Hunk {
    kind: Kind,
    length: u32,
    offset: u64,
    crc: Option<u16>,
}

/// One track of a CD or GD-ROM CHD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdTrack {
    pub number: u32,
    /// The metadata's type: `MODE1_RAW`, `MODE1`, `MODE2_RAW`, `AUDIO`, …
    pub kind: String,
    pub frames: u32,
    /// Byte offset of the track's first frame in the image (after any stored pregap).
    pub start: u64,
    /// In a GD-ROM's high-density area (track 3 and later of a `CHGD` image), where the
    /// game's filesystem is; track 1 of the low-density area has a system area too.
    pub high_density: bool,
}

impl CdTrack {
    pub fn is_data(&self) -> bool {
        self.kind != "AUDIO"
    }
}

/// An open CHD image over its file.
pub struct Chd<R: ReadAt> {
    src: R,
    hunk_bytes: u32,
    logical: u64,
    codecs: [u32; 4],
    map: Vec<Hunk>,
    tracks: Vec<CdTrack>,
    cache: RefCell<Option<(u32, Vec<u8>)>>,
}

fn be(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, &x| (v << 8) | u64::from(x))
}

/// Whether `src` starts like a CHD.
pub fn is_chd<R: ReadAt + ?Sized>(src: &R) -> bool {
    let mut m = [0u8; 8];
    src.read_at(0, &mut m).is_ok() && &m == MAGIC
}

impl<R: ReadAt> Chd<R> {
    pub fn open(src: R) -> Result<Self> {
        let mut h = [0u8; HEADER_V5];
        src.read_at(0, &mut h[..16])?;
        if &h[..8] != MAGIC {
            return Err(FormatError::BadMagic {
                what: WHAT,
                found: h[..8].to_vec(),
            });
        }
        let version = be(&h[12..16]);
        if version != 5 {
            return Err(bad(format!(
                "version {version}; only version 5 is supported (convert it with a current \
                 chdman: `chdman copy -i old.chd -o new.chd`)"
            )));
        }
        src.read_at(0, &mut h)?;
        if be(&h[8..12]) != HEADER_V5 as u64 {
            return Err(bad("unexpected header length"));
        }
        let mut codecs = [0u32; 4];
        for (i, c) in codecs.iter_mut().enumerate() {
            *c = be(&h[16 + 4 * i..20 + 4 * i]) as u32;
        }
        let logical = be(&h[32..40]);
        let map_offset = be(&h[40..48]);
        let meta_offset = be(&h[48..56]);
        let hunk_bytes = be(&h[56..60]) as u32;
        let unit_bytes = be(&h[60..64]) as u32;
        if h[104..124].iter().any(|&b| b != 0) {
            return Err(bad(
                "this CHD needs its parent CHD; convert it to a standalone one with chdman",
            ));
        }
        if hunk_bytes == 0 || unit_bytes == 0 || !hunk_bytes.is_multiple_of(unit_bytes) {
            return Err(bad("bad hunk size"));
        }
        let hunks = logical.div_ceil(u64::from(hunk_bytes));
        let hunks = u32::try_from(hunks).map_err(|_| bad("too many hunks"))?;
        let map = if codecs[0] == 0 {
            read_raw_map(&src, map_offset, hunks, hunk_bytes)?
        } else {
            read_map(&src, map_offset, hunks, hunk_bytes)?
        };
        let tracks = read_tracks(&src, meta_offset)?;
        Ok(Self {
            src,
            hunk_bytes,
            logical,
            codecs,
            map,
            tracks,
            cache: RefCell::new(None),
        })
    }

    /// The CD tracks, empty for a CHD that is not a CD.
    pub fn tracks(&self) -> &[CdTrack] {
        &self.tracks
    }

    pub fn hunk_bytes(&self) -> u32 {
        self.hunk_bytes
    }

    /// The codec tags of the header (0 where none).
    pub fn codecs(&self) -> [u32; 4] {
        self.codecs
    }

    /// How hunk `n` is stored: its codec's tag, or `None` when it is uncompressed, a copy or
    /// empty. For statistics.
    pub fn hunk_codec(&self, n: u32) -> Option<u32> {
        match self.map.get(n as usize)?.kind {
            Kind::Codec(c) => Some(self.codecs[usize::from(c)]),
            _ => None,
        }
    }

    pub fn hunk_count(&self) -> u32 {
        self.map.len() as u32
    }

    /// Decodes hunk `n`.
    pub fn hunk(&self, n: u32) -> Result<Vec<u8>> {
        self.hunk_depth(n, 0)
    }

    fn hunk_depth(&self, n: u32, depth: u32) -> Result<Vec<u8>> {
        let size = self.hunk_bytes as usize;
        let h = *self
            .map
            .get(n as usize)
            .ok_or_else(|| bad(format!("hunk {n} past the end")))?;
        let data = match h.kind {
            Kind::Zero => vec![0; size],
            Kind::Uncompressed => {
                let mut d = vec![0; size];
                self.src.read_at(h.offset, &mut d)?;
                d
            }
            Kind::SameAs => {
                if depth > 8 || h.offset >= u64::from(n) {
                    return Err(bad(format!("hunk {n} copies an invalid hunk")));
                }
                return self.hunk_depth(h.offset as u32, depth + 1);
            }
            Kind::Codec(c) => {
                let mut src = vec![0; h.length as usize];
                self.src.read_at(h.offset, &mut src)?;
                decode(self.codecs[usize::from(c)], &src, size)
                    .map_err(|e| bad(format!("hunk {n}: {e}")))?
            }
        };
        if let Some(crc) = h.crc
            && crc16(&data) != crc
        {
            return Err(bad(format!(
                "hunk {n} fails its checksum: the image is damaged"
            )));
        }
        Ok(data)
    }
}

impl<R: ReadAt> ReadAt for Chd<R> {
    fn size(&self) -> u64 {
        self.logical
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|&e| e <= self.logical)
            .ok_or(FormatError::Truncated {
                what: WHAT,
                offset: usize::try_from(offset).unwrap_or(usize::MAX),
                need: buf.len(),
                len: usize::try_from(self.logical).unwrap_or(usize::MAX),
            })?;
        let hb = u64::from(self.hunk_bytes);
        let mut pos = offset;
        let mut cache = self.cache.borrow_mut();
        while pos < end {
            let n = (pos / hb) as u32;
            if cache.as_ref().is_none_or(|(c, _)| *c != n) {
                *cache = Some((n, self.hunk(n)?));
            }
            let data = &cache.as_ref().expect("filled above").1;
            let within = (pos % hb) as usize;
            let k = ((end - pos) as usize).min(data.len() - within);
            let at = (pos - offset) as usize;
            buf[at..at + k].copy_from_slice(&data[within..within + k]);
            pos += k as u64;
        }
        Ok(())
    }
}

/// CRC-16/CCITT-FALSE (polynomial 0x1021, start 0xffff), the hunk and map checksum.
fn crc16(data: &[u8]) -> u16 {
    let mut crc = 0xffffu16;
    for &b in data {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// An uncompressed CHD's map: one big-endian u32 per hunk, its offset in hunks (0: none).
fn read_raw_map<R: ReadAt + ?Sized>(
    src: &R,
    at: u64,
    hunks: u32,
    hunk_bytes: u32,
) -> Result<Vec<Hunk>> {
    let mut raw = vec![0u8; hunks as usize * 4];
    src.read_at(at, &mut raw)?;
    Ok(raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|e| {
            let off = be(e);
            Hunk {
                kind: if off == 0 {
                    Kind::Zero
                } else {
                    Kind::Uncompressed
                },
                length: hunk_bytes,
                offset: off * u64::from(hunk_bytes),
                crc: None,
            }
        })
        .collect())
}

/// Bits most significant first; past the end they read as zeros (as MAME's reader).
struct BitsIn<'a> {
    data: &'a [u8],
    pos: usize,
}

impl BitsIn<'_> {
    fn read(&mut self, n: u32) -> u64 {
        let mut v = 0u64;
        for _ in 0..n {
            let byte = self.data.get(self.pos / 8).copied().unwrap_or(0);
            v = (v << 1) | u64::from((byte >> (7 - self.pos % 8)) & 1);
            self.pos += 1;
        }
        v
    }

    fn peek(&self, n: u32) -> u32 {
        let mut copy = BitsIn {
            data: self.data,
            pos: self.pos,
        };
        copy.read(n) as u32
    }
}

/// The map's Huffman code: 16 symbols of up to 8 bits, as MAME's `huffman_decoder<16, 8>`.
struct MapCode {
    /// For each 8-bit lookahead: (symbol, length).
    table: [(u8, u8); 256],
}

impl MapCode {
    const SYMBOLS: usize = 16;
    const MAX_BITS: u32 = 8;

    /// `import_tree_rle`: the code lengths, run-length coded in 4-bit fields.
    fn read(bits: &mut BitsIn) -> Result<Self> {
        let mut lengths = [0u8; Self::SYMBOLS];
        let mut n = 0;
        while n < Self::SYMBOLS {
            let v = bits.read(4) as u8;
            if v != 1 {
                lengths[n] = v;
                n += 1;
                continue;
            }
            let v = bits.read(4) as u8;
            if v == 1 {
                lengths[n] = 1;
                n += 1;
                continue;
            }
            let rep = bits.read(4) as usize + 3;
            if n + rep > Self::SYMBOLS {
                return Err(bad("map code lengths overrun"));
            }
            lengths[n..n + rep].fill(v);
            n += rep;
        }
        // Canonical codes as MAME assigns them: from the longest length down, each length's
        // codes starting where the longer ones' end, halved.
        let mut histo = [0u32; 33];
        for &l in &lengths {
            if u32::from(l) > Self::MAX_BITS {
                return Err(bad("map code longer than 8 bits"));
            }
            histo[usize::from(l)] += 1;
        }
        let mut start = 0u32;
        for len in (1..=32).rev() {
            let next = (start + histo[len]) >> 1;
            if len != 1 && next * 2 != start + histo[len] {
                return Err(bad("map code is not a complete code"));
            }
            histo[len] = start;
            start = next;
        }
        let mut table = [(0u8, 0u8); 256];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let code = histo[usize::from(l)];
            histo[usize::from(l)] += 1;
            let shift = Self::MAX_BITS - u32::from(l);
            let first = (code << shift) as usize;
            for e in &mut table[first..first + (1 << shift)] {
                *e = (sym as u8, l);
            }
        }
        Ok(Self { table })
    }

    fn decode(&self, bits: &mut BitsIn) -> u8 {
        let (sym, len) = self.table[bits.peek(Self::MAX_BITS) as usize];
        bits.pos += usize::from(len.max(1));
        sym
    }
}

// The v5 map's compression types.
const TYPE_NONE: u8 = 4;
const TYPE_SELF: u8 = 5;
const TYPE_PARENT: u8 = 6;
const TYPE_RLE_SMALL: u8 = 7;
const TYPE_RLE_LARGE: u8 = 8;
const TYPE_SELF_0: u8 = 9;
const TYPE_SELF_1: u8 = 10;
const TYPE_PARENT_SELF: u8 = 11;
const TYPE_PARENT_0: u8 = 12;
const TYPE_PARENT_1: u8 = 13;

/// A compressed CHD's map (MAME `decompress_v5_map`), checked against its CRC-16.
fn read_map<R: ReadAt + ?Sized>(
    src: &R,
    at: u64,
    hunks: u32,
    hunk_bytes: u32,
) -> Result<Vec<Hunk>> {
    let mut head = [0u8; 16];
    src.read_at(at, &mut head)?;
    let map_bytes = be(&head[0..4]) as usize;
    let first_offset = be(&head[4..10]);
    let map_crc = be(&head[10..12]) as u16;
    let length_bits = u32::from(head[12]);
    let self_bits = u32::from(head[13]);
    if length_bits > 32 || self_bits > 32 {
        return Err(bad("bad map field widths"));
    }
    let mut data = vec![0u8; map_bytes];
    src.read_at(at + 16, &mut data)?;
    let mut bits = BitsIn {
        data: &data,
        pos: 0,
    };
    let code = MapCode::read(&mut bits)?;

    let mut types = Vec::with_capacity(hunks as usize);
    let mut last = 0u8;
    let mut repeat = 0u32;
    for _ in 0..hunks {
        if repeat > 0 {
            types.push(last);
            repeat -= 1;
            continue;
        }
        match code.decode(&mut bits) {
            TYPE_RLE_SMALL => {
                types.push(last);
                repeat = 2 + u32::from(code.decode(&mut bits));
            }
            TYPE_RLE_LARGE => {
                types.push(last);
                repeat = 2 + 16 + (u32::from(code.decode(&mut bits)) << 4);
                repeat += u32::from(code.decode(&mut bits));
            }
            t => {
                types.push(t);
                last = t;
            }
        }
    }

    let mut map = Vec::with_capacity(hunks as usize);
    // The raw map as MAME builds it (12 bytes a hunk), for the CRC.
    let mut raw = Vec::with_capacity(hunks as usize * 12);
    let mut offset_next = first_offset;
    let mut last_self = 0u64;
    for (n, t) in types.into_iter().enumerate() {
        let (stored, hunk) = match t {
            0..=3 => {
                let length = bits.read(length_bits) as u32;
                let offset = offset_next;
                offset_next += u64::from(length);
                let crc = bits.read(16) as u16;
                (
                    t,
                    Hunk {
                        kind: Kind::Codec(t),
                        length,
                        offset,
                        crc: Some(crc),
                    },
                )
            }
            TYPE_NONE => {
                let offset = offset_next;
                offset_next += u64::from(hunk_bytes);
                let crc = bits.read(16) as u16;
                (
                    t,
                    Hunk {
                        kind: Kind::Uncompressed,
                        length: hunk_bytes,
                        offset,
                        crc: Some(crc),
                    },
                )
            }
            TYPE_SELF | TYPE_SELF_0 | TYPE_SELF_1 => {
                if t == TYPE_SELF {
                    last_self = bits.read(self_bits);
                } else if t == TYPE_SELF_1 {
                    last_self += 1;
                }
                (
                    TYPE_SELF,
                    Hunk {
                        kind: Kind::SameAs,
                        length: 0,
                        offset: last_self,
                        crc: None,
                    },
                )
            }
            TYPE_PARENT | TYPE_PARENT_SELF | TYPE_PARENT_0 | TYPE_PARENT_1 => {
                return Err(bad(format!("hunk {n} is in a parent CHD")));
            }
            _ => return Err(bad(format!("hunk {n}: unknown map type {t}"))),
        };
        raw.push(stored);
        raw.extend_from_slice(&hunk.length.to_be_bytes()[1..]);
        raw.extend_from_slice(&hunk.offset.to_be_bytes()[2..]);
        raw.extend_from_slice(&hunk.crc.unwrap_or(0).to_be_bytes());
        map.push(hunk);
    }
    if crc16(&raw) != map_crc {
        return Err(bad("the hunk map fails its checksum"));
    }
    Ok(map)
}

/// The metadata's CD tracks, with their places in the image.
fn read_tracks<R: ReadAt + ?Sized>(src: &R, mut at: u64) -> Result<Vec<CdTrack>> {
    let mut tracks = Vec::new();
    let mut frame = 0u64;
    let mut guard = 0;
    while at != 0 {
        guard += 1;
        if guard > 1000 {
            return Err(bad("metadata chain does not end"));
        }
        let mut head = [0u8; 16];
        src.read_at(at, &mut head)?;
        let tag_ = be(&head[0..4]) as u32;
        let len = (be(&head[4..8]) & 0xff_ffff) as usize;
        let next = be(&head[8..16]);
        let gd = [tag(b"CHGD"), tag(b"CHGT")].contains(&tag_);
        if gd || [tag(b"CHT2"), tag(b"CHTR")].contains(&tag_) {
            let mut text = vec![0u8; len];
            src.read_at(at + 16, &mut text)?;
            let text = String::from_utf8_lossy(&text);
            let field = |key: &str| {
                text.split_whitespace()
                    .find_map(|w| w.strip_prefix(key)?.strip_prefix(':'))
                    .map(|v| v.trim_end_matches('\0').to_owned())
            };
            let num = |key: &str| field(key).and_then(|v| v.parse::<u32>().ok());
            let number = num("TRACK").ok_or_else(|| bad("a track without a number"))?;
            let kind = field("TYPE").ok_or_else(|| bad("a track without a type"))?;
            let frames = num("FRAMES").ok_or_else(|| bad("a track without a length"))?;
            // A pregap stored in the image ("V" types) comes before the track's own frames
            // and is counted in FRAMES.
            let pregap = num("PREGAP").unwrap_or(0);
            let stored_pregap = field("PGTYPE").is_some_and(|t| t.starts_with('V'));
            let skip = if stored_pregap { pregap } else { 0 };
            tracks.push(CdTrack {
                number,
                kind,
                frames: frames - skip.min(frames),
                start: (frame + u64::from(skip)) * CD_FRAME as u64,
                high_density: gd && number >= 3,
            });
            frame += u64::from(frames.div_ceil(CD_TRACK_PADDING) * CD_TRACK_PADDING);
        }
        at = next;
    }
    Ok(tracks)
}

/// Decodes one hunk with codec `codec` into `size` bytes.
fn decode(codec: u32, src: &[u8], size: usize) -> Result<Vec<u8>> {
    match codec {
        CODEC_ZLIB => {
            let mut out = Vec::with_capacity(size);
            inflate::inflate(src, &mut out)?;
            sized(out, size)
        }
        CODEC_LZMA => {
            let mut out = Vec::new();
            lzma::decompress(src, lzma::Props::DEFAULT, size, &mut out)?;
            Ok(out)
        }
        CODEC_CDZL | CODEC_CDLZ => cd_lz_or_zl(codec == CODEC_CDLZ, src, size),
        CODEC_CDFL => cd_flac(src, size),
        other => Err(bad(format!(
            "compressed with {:?}, which is not supported; recompress it with \
             `chdman createcd` defaults (cdlz, cdzl, cdfl)",
            String::from_utf8_lossy(&other.to_be_bytes())
        ))),
    }
}

fn sized(out: Vec<u8>, size: usize) -> Result<Vec<u8>> {
    if out.len() != size {
        return Err(bad(format!("decoded {} bytes, not {size}", out.len())));
    }
    Ok(out)
}

fn frames_of(size: usize) -> Result<usize> {
    if !size.is_multiple_of(CD_FRAME) {
        return Err(bad("a CD hunk that is not whole frames"));
    }
    Ok(size / CD_FRAME)
}

/// `cdlz` / `cdzl`: a bitmap of sectors whose sync and ECC were dropped, the length of the
/// sector data's stream, that stream (LZMA or deflate), then the subchannel's (deflate).
fn cd_lz_or_zl(lzma_base: bool, src: &[u8], size: usize) -> Result<Vec<u8>> {
    let frames = frames_of(size)?;
    let len_bytes = if size < 65536 { 2 } else { 3 };
    let ecc_bytes = frames.div_ceil(8);
    let head = ecc_bytes + len_bytes;
    if src.len() < head {
        return Err(bad("CD hunk shorter than its header"));
    }
    let base_len = be(&src[ecc_bytes..head]) as usize;
    let base_end = head
        .checked_add(base_len)
        .filter(|&e| e <= src.len())
        .ok_or_else(|| bad("CD hunk's sector stream runs past it"))?;
    let base = &src[head..base_end];
    let sectors = if lzma_base {
        let mut out = Vec::new();
        lzma::decompress(base, lzma::Props::DEFAULT, frames * CD_SECTOR, &mut out)?;
        out
    } else {
        let mut out = Vec::with_capacity(frames * CD_SECTOR);
        inflate::inflate(base, &mut out)?;
        sized(out, frames * CD_SECTOR)?
    };
    let sub = subcode(&src[base_end..], frames)?;
    let mut out = interleave(&sectors, &sub, frames);
    for f in 0..frames {
        if src[f / 8] & (1 << (f % 8)) != 0 {
            let sector = &mut out[f * CD_FRAME..f * CD_FRAME + CD_SECTOR];
            sector[..12].copy_from_slice(&SYNC);
            ecc_generate(sector);
        }
    }
    Ok(out)
}

/// `cdfl`: the sector bytes as 16-bit big-endian stereo samples in bare FLAC frames, then the
/// subchannel (deflate).
fn cd_flac(src: &[u8], size: usize) -> Result<Vec<u8>> {
    let frames = frames_of(size)?;
    let bytes = frames * CD_SECTOR;
    // MAME's block size for `bytes`: a quarter, halved until at most one sector.
    let mut block = bytes / 4;
    while block > CD_SECTOR {
        block /= 2;
    }
    let mut samples = Vec::with_capacity(bytes / 2);
    let used = flac::decode(
        src,
        flac::Stream {
            channels: 2,
            block_size: block,
        },
        bytes / 4,
        &mut samples,
    )?;
    let sectors: Vec<u8> = samples.iter().flat_map(|s| s.to_be_bytes()).collect();
    let sub = subcode(&src[used..], frames)?;
    Ok(interleave(&sectors, &sub, frames))
}

fn subcode(src: &[u8], frames: usize) -> Result<Vec<u8>> {
    let mut sub = Vec::with_capacity(frames * CD_SUBCODE);
    inflate::inflate(src, &mut sub)?;
    sized(sub, frames * CD_SUBCODE)
}

fn interleave(sectors: &[u8], sub: &[u8], frames: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(frames * CD_FRAME);
    for f in 0..frames {
        out.extend_from_slice(&sectors[f * CD_SECTOR..(f + 1) * CD_SECTOR]);
        out.extend_from_slice(&sub[f * CD_SUBCODE..(f + 1) * CD_SUBCODE]);
    }
    out
}

const SYNC: [u8; 12] = [
    0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0,
];

/// Recomputes a Mode 1 sector's ECC (the P and Q Reed–Solomon parity over bytes 0xc..), as
/// the compressor dropped it. Other sectors are left alone.
fn ecc_generate(sector: &mut [u8]) {
    if sector[0x0f] != 1 {
        return;
    }
    let (f, b) = ecc_tables();
    // P: 86 columns of 24 bytes, parity at 0x81c; Q: 52 diagonals of 43, parity at 0x8c8.
    ecc_block(sector, 86, 24, 2, 86, 0x81c, &f, &b);
    ecc_block(sector, 52, 43, 86, 88, 0x8c8, &f, &b);
}

#[allow(clippy::too_many_arguments)]
fn ecc_block(
    sector: &mut [u8],
    major_count: usize,
    minor_count: usize,
    major_mult: usize,
    minor_inc: usize,
    dest: usize,
    f: &[u8; 256],
    b: &[u8; 256],
) {
    let size = major_count * minor_count;
    for major in 0..major_count {
        let mut index = (major >> 1) * major_mult + (major & 1);
        let (mut ea, mut eb) = (0u8, 0u8);
        for _ in 0..minor_count {
            let t = sector[0xc + index];
            index += minor_inc;
            if index >= size {
                index -= size;
            }
            ea ^= t;
            eb ^= t;
            ea = f[usize::from(ea)];
        }
        ea = b[usize::from(f[usize::from(ea)] ^ eb)];
        sector[dest + major] = ea;
        sector[dest + major + major_count] = ea ^ eb;
    }
}

/// Multiplication by 2 in GF(2^8) (polynomial 0x11d), and division by 3.
fn ecc_tables() -> ([u8; 256], [u8; 256]) {
    let mut f = [0u8; 256];
    let mut b = [0u8; 256];
    for i in 0..256usize {
        let j = (i << 1) ^ if i & 0x80 != 0 { 0x11d } else { 0 };
        f[i] = j as u8;
        b[i ^ j] = i as u8;
    }
    (f, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::disc::{Iso, Layout, Track};

    /// A two-track CD made from generated content (`scripts/make-chd-fixture.sh`).
    const TINY: &[u8] = include_bytes!("../tests/fixtures/tiny.chd");
    /// Its data track alone, every hunk `cdzl` (`chdman createcd -c cdzl`).
    const TINY_CDZL: &[u8] = include_bytes!("../tests/fixtures/tiny-cdzl.chd");

    fn hello() -> String {
        (0..2000)
            .map(|i: u32| format!("Shuppatsu CHD fixture line {i}: {}\n", i * i % 9973))
            .collect()
    }

    #[test]
    fn tiny_lists_its_tracks() {
        let chd = Chd::open(TINY.to_vec()).unwrap();
        let t = chd.tracks();
        assert_eq!(t.len(), 2);
        assert_eq!(
            (t[0].number, t[0].kind.as_str(), t[0].frames),
            (1, "MODE1", 220)
        );
        assert_eq!(
            (t[1].number, t[1].kind.as_str(), t[1].frames),
            (2, "AUDIO", 75)
        );
        assert_eq!(t[0].start, 0);
        // 220 frames, padded to a multiple of 4.
        assert_eq!(t[1].start, 220 * CD_FRAME as u64);
        assert!(!t[0].high_density && t[0].is_data() && !t[1].is_data());
    }

    /// Decodes every hunk; returns the codecs used.
    fn all_hunks(chd: &Chd<Vec<u8>>) -> std::collections::BTreeSet<u32> {
        let mut seen = std::collections::BTreeSet::new();
        for n in 0..chd.hunk_count() {
            chd.hunk(n).unwrap_or_else(|e| panic!("hunk {n}: {e}"));
            if let Some(c) = chd.hunk_codec(n) {
                seen.insert(c);
            }
        }
        seen
    }

    fn assert_filesystem(chd: &Chd<Vec<u8>>) {
        let track = Track::detect(chd, chd.tracks()[0].start).expect("a data track");
        assert_eq!(track.layout(), Layout::CHD_COOKED);
        let iso = Iso::new(track).unwrap();
        assert_eq!(iso.volume.trim_end(), "SHUPPATSU_TEST");
        let e = iso.find("HELLO.TXT").unwrap().expect("the file");
        assert_eq!(iso.read(&e).unwrap(), hello().into_bytes());
    }

    #[test]
    fn tiny_decodes_lzma_and_flac_hunks() {
        let chd = Chd::open(TINY.to_vec()).unwrap();
        assert_eq!(all_hunks(&chd), [CODEC_CDLZ, CODEC_CDFL].into());
        assert_filesystem(&chd);
    }

    #[test]
    fn tiny_cdzl_decodes_deflate_hunks() {
        let chd = Chd::open(TINY_CDZL.to_vec()).unwrap();
        assert_eq!(all_hunks(&chd), [CODEC_CDZL].into());
        assert_filesystem(&chd);
    }

    #[test]
    fn damage_is_reported() {
        let chd = Chd::open(TINY.to_vec()).unwrap();
        // Flip a byte inside the LZMA data of the first `cdlz` hunk. (A flip can also land in
        // a field the decoded data does not depend on, such as a FLAC frame's own CRC; the
        // hunk then still decodes right and passes.)
        let n = (0..chd.hunk_count())
            .find(|&n| chd.hunk_codec(n) == Some(CODEC_CDLZ))
            .unwrap();
        let h = chd.map[n as usize];
        let mut bytes = TINY.to_vec();
        bytes[(h.offset + u64::from(h.length) / 2) as usize] ^= 0x55;
        let damaged = Chd::open(bytes).unwrap();
        assert!(damaged.hunk(n).is_err());
        // A damaged map fails its checksum.
        let mut bytes = TINY.to_vec();
        let map_at = be(&TINY[40..48]) as usize;
        bytes[map_at + 20] ^= 0x10;
        assert!(Chd::open(bytes).is_err());
        assert!(Chd::open(TINY[..100].to_vec()).is_err());
    }

    /// Damage anywhere in a compressed hunk gives an error or the right data, never a panic.
    #[test]
    fn damaged_hunks_never_panic() {
        let chd = Chd::open(TINY.to_vec()).unwrap();
        for codec in [CODEC_CDLZ, CODEC_CDFL] {
            // The largest hunk of each codec: the most varied stream.
            let n = (0..chd.hunk_count())
                .filter(|&n| chd.hunk_codec(n) == Some(codec))
                .max_by_key(|&n| chd.map[n as usize].length)
                .unwrap();
            let h = chd.map[n as usize];
            let good = chd.hunk(n).unwrap();
            let src = &TINY[h.offset as usize..(h.offset + u64::from(h.length)) as usize];
            for i in 0..src.len() {
                let mut bad = src.to_vec();
                bad[i] ^= 0x55;
                if let Ok(d) = decode(codec, &bad, good.len()) {
                    assert_eq!(d.len(), good.len());
                }
            }
            // Cut short.
            for len in (0..src.len()).step_by(7) {
                let _ = decode(codec, &src[..len], good.len());
            }
        }
    }

    #[test]
    fn crc16_is_ccitt_false() {
        assert_eq!(crc16(b"123456789"), 0x29b1);
    }

    #[test]
    fn ecc_tables_invert() {
        let (f, b) = ecc_tables();
        for i in 0..256usize {
            assert_eq!(usize::from(b[i ^ usize::from(f[i])]), i);
        }
    }
}
