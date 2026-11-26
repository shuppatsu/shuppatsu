//! The Dreamcast release (docs/re/dreamcast.md): its file formats, and their conversion into
//! the PC release's formats, which the rest of the port reads. The game's import converts a
//! Dreamcast disc once; nothing after it knows which disc the data came from.

pub mod adpcm;
pub mod audio;
pub mod cg;
pub mod exe;
pub mod map;
pub mod tex;
