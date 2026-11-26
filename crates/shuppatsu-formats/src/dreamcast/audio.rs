//! The Dreamcast release's sound files → the PC layout ([`crate::audio`]; docs/re/dreamcast.md
//! §6).
//!
//! * `BGM.ROM`: the PC's ROM2 of 18 tracks, each stereo 44.1 kHz in 4-bit Yamaha ADPCM
//!   ([`super::adpcm`]) with the channels in alternating blocks of [`BGM_BLOCK`] bytes (left,
//!   right, left, …), each channel one continuous stream. The PC stores 16-bit PCM, left and
//!   right interleaved per frame.
//! * Effects: the PC's `effect.rom` (one entry per sound code, code n at entry n − 1) is split
//!   into two banks. `EFFECT1.ROM` (184 entries: u32 sample rate, then mono 4-bit Yamaha ADPCM;
//!   always one-shot) is loaded into DirectSound buffers; `EFFECT2.ROM` (223 entries in the PC's
//!   own entry format) is mixed by the game. A table of 408 i16 in the Dreamcast exe gives each
//!   sound code its bank entry: −1 = none, bit 15 set = `EFFECT2.ROM` (DC 0x1b5e0, 0x1bbe0).

use crate::error::{FormatError, Result};
use crate::rom2::Rom2;

use super::adpcm::Decoder;

/// Bytes per channel block of a Dreamcast BGM track.
pub const BGM_BLOCK: usize = 0x2000;

/// The sound-code table in the Dreamcast exe: DC VA 0x9830c (`.rdata`), read by the loader
/// DC 0x1b5e0 and the player DC 0x1bbe0. 408 codes (the leftover `EFFECT.LST` on the disc lists
/// the same table: `EFFECT_COUNT 408`).
pub const EFFECT_TABLE_VA: u32 = 0x9830c;
pub const EFFECT_CODES: usize = 408;
/// Bit 15 of a table entry: the entry is in `EFFECT2.ROM`.
const BANK2: u16 = 0x8000;

/// Writes a ROM2 container of `entries`.
fn rom2(entries: &[Vec<u8>]) -> Vec<u8> {
    let header = 8 + entries.len() * 8;
    let mut out = Vec::with_capacity(header + entries.iter().map(Vec::len).sum::<usize>());
    out.extend_from_slice(b"ROM2");
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    let mut at = header;
    for e in entries {
        out.extend_from_slice(&(at as u32).to_le_bytes());
        out.extend_from_slice(&(e.len() as u32).to_le_bytes());
        at += e.len();
    }
    for e in entries {
        out.extend_from_slice(e);
    }
    out
}

/// One BGM track: channel blocks → interleaved 16-bit stereo PCM.
pub fn decode_bgm_track(track: &[u8]) -> Vec<u8> {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let (mut dl, mut dr) = (Decoder::default(), Decoder::default());
    for (i, block) in track.chunks(BGM_BLOCK).enumerate() {
        if i % 2 == 0 {
            dl.decode(block, &mut left);
        } else {
            dr.decode(block, &mut right);
        }
    }
    let frames = left.len().min(right.len());
    let mut out = Vec::with_capacity(frames * 4);
    for (l, r) in left.iter().zip(&right) {
        out.extend_from_slice(&l.to_le_bytes());
        out.extend_from_slice(&r.to_le_bytes());
    }
    out
}

/// `BGM.ROM` → the PC's `bgm.rom`.
pub fn convert_bgm(dc: &[u8]) -> Result<Vec<u8>> {
    let tracks: Vec<Vec<u8>> = Rom2::parse(dc)?.iter().map(decode_bgm_track).collect();
    Ok(rom2(&tracks))
}

/// `EFFECT1.ROM` + `EFFECT2.ROM` + the sound-code table → the PC's `effect.rom`: entry n − 1
/// is code n's sound, an empty one-shot (rate 0, no samples) where the table has none.
pub fn convert_effects(bank1: &[u8], bank2: &[u8], table: &[u8]) -> Result<Vec<u8>> {
    let (b1, b2) = (Rom2::parse(bank1)?, Rom2::parse(bank2)?);
    let codes = table
        .get(..EFFECT_CODES * 2)
        .ok_or_else(|| FormatError::invalid("Dreamcast sound table", "shorter than 408 codes"))?;
    let codes: Vec<u16> = codes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    if codes[0] != 0xffff {
        return Err(FormatError::invalid(
            "Dreamcast sound table",
            "code 0 is not empty: not the table",
        ));
    }
    let empty = || {
        [0u32; 4]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<u8>>()
    };
    let mut entries = Vec::with_capacity(EFFECT_CODES - 1);
    for (code, &e) in codes.iter().enumerate().skip(1) {
        let bad = |what: &str| {
            FormatError::invalid(
                "Dreamcast sound table",
                format!("code {code:#x}: {what} entry {:#x} missing", e & !BANK2),
            )
        };
        let entry = if e == 0xffff {
            empty()
        } else if e & BANK2 != 0 {
            b2.get(usize::from(e & !BANK2))
                .ok_or_else(|| bad("EFFECT2"))?
                .to_vec()
        } else {
            let raw = b1.get(usize::from(e)).ok_or_else(|| bad("EFFECT1"))?;
            let (rate, pcm) = raw
                .split_first_chunk::<4>()
                .ok_or_else(|| bad("EFFECT1 (short)"))?;
            // The PC's unsigned 8-bit samples from the decoded 16-bit ones.
            let pcm: Vec<u8> = super::adpcm::decode(pcm)
                .into_iter()
                .map(|s| ((s >> 8) + 128) as u8)
                .collect();
            let mut out = Vec::with_capacity(16 + pcm.len());
            out.extend_from_slice(rate);
            out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
            out.extend_from_slice(&[0u8; 8]); // one-shot
            out.extend_from_slice(&pcm);
            out
        };
        entries.push(entry);
    }
    Ok(rom2(&entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::{parse_bgm, parse_effects};

    #[test]
    fn bgm_channels_from_blocks() {
        // Left blocks hold nibble 1 (rising), right blocks nibble 9 (falling).
        let mut track = vec![0x11u8; BGM_BLOCK];
        track.extend(vec![0x99u8; BGM_BLOCK]);
        let pc = convert_bgm(&rom2(&[track])).unwrap();
        let tracks = parse_bgm(&pc).unwrap();
        let pcm = tracks[0].pcm_s16le;
        assert_eq!(pcm.len(), BGM_BLOCK * 2 * 4);
        let l = i16::from_le_bytes([pcm[4], pcm[5]]);
        let r = i16::from_le_bytes([pcm[6], pcm[7]]);
        assert!(l > 0 && r < 0, "{l} {r}");
    }

    #[test]
    fn effects_follow_the_code_table() {
        let mut one = 22050u32.to_le_bytes().to_vec();
        one.push(0x08); // ADPCM, low nibble first: −15 (127 as u8), then +15 (back to 0)
        let mut two = Vec::new();
        for v in [11025u32, 3, 1, 3] {
            two.extend_from_slice(&v.to_le_bytes());
        }
        two.extend_from_slice(&[1, 2, 3]);
        let mut table = vec![0xffffu16; EFFECT_CODES];
        table[1] = 0;
        table[2] = BANK2;
        let table: Vec<u8> = table.iter().flat_map(|v| v.to_le_bytes()).collect();
        let pc = convert_effects(&rom2(&[one]), &rom2(&[two]), &table).unwrap();
        let fx = parse_effects(&pc).unwrap();
        assert_eq!(fx.len(), EFFECT_CODES - 1);
        assert_eq!((fx[0].sample_rate, fx[0].pcm_u8), (22050, &[127, 128][..]));
        assert_eq!((fx[1].sample_rate, fx[1].loop_range), (11025, Some((1, 3))));
        assert!(fx[2].pcm_u8.is_empty());
        // Not the table: code 0 must be empty.
        assert!(convert_effects(&rom2(&[]), &rom2(&[]), &[0; EFFECT_CODES * 2]).is_err());
    }
}
