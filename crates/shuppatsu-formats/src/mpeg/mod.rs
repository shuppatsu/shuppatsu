//! MPEG-1 movie decoding: the program stream demultiplexer, the video decoder and the Layer II
//! audio decoder, written from ISO/IEC 11172-1/-2/-3. Used for `komachi.dat`
//! (docs/re/movie.md), and for the Dreamcast release's Sofdec movie, whose audio stream is ADX
//! ([`adx`], docs/re/dreamcast.md §7).

pub mod adx;
mod bits;
mod idct;
pub mod mp2;
pub mod ps;
pub mod video;
mod vlc;
mod vtables;

pub use adx::AdxStream;
pub use mp2::{AudioFrame, Mp2Decoder, Mp2Stream};
pub use ps::{ElementaryStream, ProgramStream};
pub use video::{Frame, PictureType, SequenceHeader, VideoDecoder};

use crate::{FormatError, Result};

/// The first video and audio streams of a program stream, ready to decode.
pub struct Movie {
    pub video: VideoDecoder,
    pub audio: Option<AudioStream>,
}

/// A movie's soundtrack: MPEG audio Layer II (`komachi.dat`) or ADX (a Sofdec movie).
pub enum AudioStream {
    Mp2(Box<Mp2Stream>),
    Adx(AdxStream),
}

impl AudioStream {
    /// The stream in `es`, ADX when it starts with an ADX header.
    pub fn new(es: ElementaryStream) -> Self {
        if adx::is_adx(&es.data) {
            let pts = es.pts.first().filter(|p| p.0 == 0).map(|p| p.1);
            Self::Adx(AdxStream::new(es.data, pts))
        } else {
            Self::Mp2(Box::new(Mp2Stream::new(es)))
        }
    }

    /// The sample rate, from the first frame's header or the ADX header.
    pub fn sample_rate(&self) -> Option<u32> {
        match self {
            Self::Mp2(s) => s.first_header().ok().map(|h| h.sample_rate),
            Self::Adx(s) => s.header().map(|h| h.sample_rate),
        }
    }

    pub fn first_pts(&self) -> Option<u64> {
        match self {
            Self::Mp2(s) => s.first_pts(),
            Self::Adx(s) => s.first_pts(),
        }
    }

    pub fn rewind(&mut self) {
        match self {
            Self::Mp2(s) => s.rewind(),
            Self::Adx(s) => s.rewind(),
        }
    }

    /// The next frame of samples; `Ok(None)` at the end.
    pub fn next_frame(&mut self) -> Result<Option<AudioFrame>> {
        match self {
            Self::Mp2(s) => s.next_frame(),
            Self::Adx(s) => s.next_frame(),
        }
    }
}

impl Movie {
    /// Demultiplexes the first MPEG video stream (0xe0..=0xef) and the first MPEG audio stream
    /// (0xc0..=0xdf) of a program stream.
    pub fn open(data: &[u8]) -> Result<Self> {
        let ids = ps::stream_ids(data)?;
        let video_id = ids
            .iter()
            .copied()
            .find(|id| (0xe0..=0xef).contains(id))
            .ok_or_else(|| FormatError::invalid("mpeg program stream", "no video stream"))?;
        let audio_id = ids.iter().copied().find(|id| (0xc0..=0xdf).contains(id));
        let mut wanted = vec![video_id];
        wanted.extend(audio_id);
        let mut es = ps::demux_many(data, &wanted)?;
        let audio = audio_id.map(|_| AudioStream::new(es.pop().unwrap_or_default()));
        let video = VideoDecoder::new(es.swap_remove(0));
        Ok(Self { video, audio })
    }
}
