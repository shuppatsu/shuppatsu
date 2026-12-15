//! Parsers for the original game's file formats. Pure: no I/O beyond `&[u8]`.
//!
//! Format specifications with evidence and confidence levels live in `docs/re/`.

pub mod audio;
pub mod cab_hud;
pub mod cg;
pub mod chd;
pub mod code;
pub mod disc;
pub mod dreamcast;
pub mod error;
pub mod exe;
pub mod flac;
pub mod hud;
pub mod icon;
pub mod inflate;
pub mod installshield;
pub mod lz;
pub mod lzma;
pub mod mpeg;
pub mod part;
pub mod pvr;
pub mod reader;
pub mod replay;
pub mod result_camera;
pub mod rom2;
pub mod route;
pub mod scene;
pub mod sha256;
pub mod stages;
pub mod strings;
pub mod tex;
pub mod texpack;
pub mod traffic;

pub use error::{FormatError, Result};
