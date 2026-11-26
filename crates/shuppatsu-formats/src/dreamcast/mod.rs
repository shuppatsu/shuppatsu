//! The Dreamcast release (docs/re/dreamcast.md): its file formats, and their conversion into
//! the PC release's formats, which the rest of the port reads. The game's import converts a
//! Dreamcast disc once; nothing after it knows which disc the data came from.

pub mod adpcm;
pub mod audio;
pub mod cg;
pub mod exe;
pub mod map;
pub mod sprites;
pub mod tex;

use crate::error::{FormatError, Result};
use crate::exe::Exe;
use crate::sha256::sha256;
use map::Map;

/// The committed map between the releases (`data-manifest/dreamcast-map.txt`).
pub const MAP: &str = include_str!("../../../../data-manifest/dreamcast-map.txt");

/// A file of the PC's installed tree, from the PC manifest: path below the install folder
/// (`DATA/texR1.rom`), size and SHA-256.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PcFile {
    pub path: String,
    pub size: u64,
    pub sha256: [u8; 32],
}

/// The PC files a Dreamcast disc provides: the exe image and everything under `DATA/`.
pub fn provides(pc: &PcFile) -> bool {
    pc.path == "BIN/dengo3k.exe" || pc.path.starts_with("DATA/")
}

/// Converts a Dreamcast disc into the PC's installed tree.
///
/// `read` gives a file of the disc's high-density track by its name on the disc (already
/// checked against `data-manifest/dreamcast.toml` by the caller); `emit` receives each PC
/// file of `pc` that [`provides`] covers, in order. Routes and model parts, which the
/// Dreamcast keeps byte for byte, are checked against the PC's hashes.
pub fn convert_disc(
    pc: &[PcFile],
    read: &mut dyn FnMut(&str) -> Result<Vec<u8>>,
    emit: &mut dyn FnMut(&PcFile, Vec<u8>) -> Result<()>,
) -> Result<()> {
    let map = Map::parse(MAP)?;
    let dc_exe = read("DENGO3K.EXE")?;
    let (image, _) = exe::synthesize(&dc_exe, &map)?;
    let mut sprites_done = false;
    for f in pc.iter().filter(|f| provides(f)) {
        let name = f.path.rsplit('/').next().unwrap_or(&f.path);
        let lower = name.to_ascii_lowercase();
        if f.path == "BIN/dengo3k.exe" {
            emit(f, image.clone())?;
        } else if lower.ends_with(".com") || lower.starts_with("parts") {
            // The PC's file, padded with zeros to a multiple of 32 bytes.
            let mut data = read(&name.to_ascii_uppercase())?;
            let size = usize::try_from(f.size).unwrap_or(usize::MAX);
            if data.len() < size || data[size..].iter().any(|&b| b != 0) {
                return Err(mismatch(name));
            }
            data.truncate(size);
            if sha256(&data) != f.sha256 {
                return Err(mismatch(name));
            }
            emit(f, data)?;
        } else if lower.starts_with("tex") {
            emit(f, tex::convert(&read(&name.to_ascii_uppercase())?)?)?;
        } else if lower == "tbl.rom" || lower == "cg.rom" {
            if sprites_done {
                continue;
            }
            let image = Exe::parse(&image)?;
            let s = sprites::convert(
                &read("TBL.ROM")?,
                &read("CG1.ROM")?,
                &read("CG2.ROM")?,
                &map,
                &image,
            )?;
            for (want, data) in [("tbl.rom", s.tbl), ("cg.rom", s.cg)] {
                let file = pc
                    .iter()
                    .find(|p| p.path.eq_ignore_ascii_case(&format!("DATA/{want}")))
                    .ok_or_else(|| {
                        FormatError::invalid("PC manifest", format!("no DATA/{want}"))
                    })?;
                emit(file, data)?;
            }
            sprites_done = true;
        } else if lower == "komachi.dat" {
            // The same movie as a Sofdec stream (MPEG-1 video, ADX audio), which the port's
            // player reads as it is (docs/re/dreamcast.md §7).
            emit(f, read("LOVE_DC_F.SFD")?)?;
        } else if lower == "bgm.rom" {
            emit(f, audio::convert_bgm(&read("BGM.ROM")?)?)?;
        } else if lower == "effect.rom" {
            let exe = Exe::parse(&dc_exe)?;
            let table = exe.bytes_at(audio::EFFECT_TABLE_VA, audio::EFFECT_CODES * 2)?;
            emit(
                f,
                audio::convert_effects(&read("EFFECT1.ROM")?, &read("EFFECT2.ROM")?, table)?,
            )?;
        } else {
            return Err(FormatError::invalid(
                "Dreamcast conversion",
                format!("no rule for {}", f.path),
            ));
        }
    }
    Ok(())
}

fn mismatch(name: &str) -> FormatError {
    FormatError::invalid(
        "Dreamcast conversion",
        format!("{name} is not the PC's file padded to 32 bytes"),
    )
}
