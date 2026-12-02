//! `REPLAY.DAT`, the PC version's stored replays (docs/re/loaders.md §10, input.md §7).
//!
//! A text line `RPLY1.3\r\n` (the version 0x48bc60 and the line end 0x48c1b0, written by
//! `CReplayMgr::Save` 0x42e2c0), then an MFC `CArchive` of nested lists, each list prefixed by
//! a `WriteCount` (u16, or 0xffff and a u32):
//!
//! * the manager (0x42e010): `u32 ready`, the ranks (one per difficulty);
//! * a rank (0x42d940): `u32 index, u32 ready`, the rounds (one per select stage);
//! * a round (0x42d150): `u32 index, u32 ready`, the stations;
//! * a station (0x42c9a0): `u32 index, u32 ready, i32 counter` (the global tick when the
//!   station was set up), the events;
//! * an event (0x42c020), 35 bytes: `u32 index` (its place in the station's list, written by the
//!   base class 0x42f100), then `u8 ready, f32 distance, i32 counter, i32 time, f32 speed, i8
//!   notch, i8 brake, u32 push, u32 pull, u32 held`. Checked against a file the original wrote
//!   (2026-12-03, stage 0).
//!
//! All little-endian.

use crate::error::{FormatError, Result};
use crate::reader::Bytes;

const WHAT: &str = "REPLAY.DAT";
/// The version line (0x48bc60 + 0x48c1b0).
pub const HEADER: &[u8] = b"RPLY1.3\r\n";
/// One event's bytes.
pub const EVENT_LEN: usize = 35;

/// One input change (`CReplayEvent`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Event {
    /// Its place in the station's event list.
    pub index: i32,
    pub ready: bool,
    /// The distance to the stop (`0x85708c`) when recorded; informative.
    pub distance: f32,
    /// The segment's tick the event applies from (the first is 0).
    pub counter: i32,
    /// The global tick counter (`0x84c494`) when recorded; playback restores it from a
    /// segment's first event.
    pub time: i32,
    /// The speed (`0x857234`); informative.
    pub speed: f32,
    pub notch: i8,
    pub brake: i8,
    /// The three button words, active low, every bit but 0x100100 set.
    pub push: u32,
    pub pull: u32,
    pub held: u32,
}

/// One station's segment (`CReplayStation`); index 0xff is the coupling bonus segment.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Station {
    pub index: i32,
    pub ready: bool,
    /// The global tick when the station was set up, −1 when none was stored.
    pub counter: i32,
    pub events: Vec<Event>,
}

/// One select stage's run (`CReplayRound`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Round {
    pub index: i32,
    pub ready: bool,
    pub stations: Vec<Station>,
}

/// One difficulty (`CReplayRank`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Rank {
    pub index: i32,
    pub ready: bool,
    pub rounds: Vec<Round>,
}

/// The whole file (`CReplayMgr`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ReplayFile {
    pub ready: bool,
    pub ranks: Vec<Rank>,
}

struct Cursor<'a> {
    b: Bytes<'a>,
    at: usize,
}

impl Cursor<'_> {
    fn u8(&mut self) -> Result<u8> {
        let v = self.b.u8(self.at)?;
        self.at += 1;
        Ok(v)
    }
    fn u16(&mut self) -> Result<u16> {
        let v = self.b.u16(self.at)?;
        self.at += 2;
        Ok(v)
    }
    fn u32(&mut self) -> Result<u32> {
        let v = self.b.u32(self.at)?;
        self.at += 4;
        Ok(v)
    }
    fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }
    fn f32(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.u32()?))
    }
    /// MFC `CArchive::ReadCount`.
    fn count(&mut self) -> Result<usize> {
        let n = self.u16()?;
        let n = if n == 0xffff {
            self.u32()? as usize
        } else {
            usize::from(n)
        };
        // Every element takes at least 4 bytes: a count past the end is corrupt.
        if n > (self.b.len() - self.at.min(self.b.len())) / 4 + 1 {
            return Err(FormatError::invalid(
                WHAT,
                format!("count {n} at {:#x}", self.at),
            ));
        }
        Ok(n)
    }
    fn ready(&mut self) -> Result<bool> {
        Ok(self.u32()? != 0)
    }
}

fn event(c: &mut Cursor<'_>) -> Result<Event> {
    Ok(Event {
        index: c.i32()?,
        ready: c.u8()? != 0,
        distance: c.f32()?,
        counter: c.i32()?,
        time: c.i32()?,
        speed: c.f32()?,
        notch: c.u8()? as i8,
        brake: c.u8()? as i8,
        push: c.u32()?,
        pull: c.u32()?,
        held: c.u32()?,
    })
}

fn list<T>(
    c: &mut Cursor<'_>,
    mut item: impl FnMut(&mut Cursor<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let n = c.count()?;
    (0..n).map(|_| item(c)).collect()
}

impl ReplayFile {
    /// Parses a file. A file with another version line is an error (the original ignores it
    /// and starts empty, `CReplayMgr::Load` 0x42e180).
    pub fn parse(data: &[u8]) -> Result<Self> {
        let line = data
            .iter()
            .position(|&b| b == b'\n')
            .map_or(data.len(), |i| i + 1);
        let version = data[..line].trim_ascii_end();
        if version != HEADER.trim_ascii_end() {
            return Err(FormatError::BadMagic {
                what: WHAT,
                found: data[..line.min(16)].to_vec(),
            });
        }
        let mut c = Cursor {
            b: Bytes::new(data, WHAT),
            at: line,
        };
        let ready = c.ready()?;
        let ranks = list(&mut c, |c| {
            Ok(Rank {
                index: c.i32()?,
                ready: c.ready()?,
                rounds: list(c, |c| {
                    Ok(Round {
                        index: c.i32()?,
                        ready: c.ready()?,
                        stations: list(c, |c| {
                            Ok(Station {
                                index: c.i32()?,
                                ready: c.ready()?,
                                counter: c.i32()?,
                                events: list(c, event)?,
                            })
                        })?,
                    })
                })?,
            })
        })?;
        Ok(Self { ready, ranks })
    }

    /// The file as `CReplayMgr::Save` writes it.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = HEADER.to_vec();
        let u32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
        let count = |o: &mut Vec<u8>, n: usize| {
            if n < 0xffff {
                o.extend_from_slice(&(n as u16).to_le_bytes());
            } else {
                o.extend_from_slice(&0xffffu16.to_le_bytes());
                o.extend_from_slice(&(n as u32).to_le_bytes());
            }
        };
        u32(&mut o, u32::from(self.ready));
        count(&mut o, self.ranks.len());
        for rank in &self.ranks {
            u32(&mut o, rank.index as u32);
            u32(&mut o, u32::from(rank.ready));
            count(&mut o, rank.rounds.len());
            for round in &rank.rounds {
                u32(&mut o, round.index as u32);
                u32(&mut o, u32::from(round.ready));
                count(&mut o, round.stations.len());
                for st in &round.stations {
                    u32(&mut o, st.index as u32);
                    u32(&mut o, u32::from(st.ready));
                    u32(&mut o, st.counter as u32);
                    count(&mut o, st.events.len());
                    for e in &st.events {
                        o.extend_from_slice(&e.index.to_le_bytes());
                        o.push(u8::from(e.ready));
                        o.extend_from_slice(&e.distance.to_le_bytes());
                        o.extend_from_slice(&e.counter.to_le_bytes());
                        o.extend_from_slice(&e.time.to_le_bytes());
                        o.extend_from_slice(&e.speed.to_le_bytes());
                        o.push(e.notch as u8);
                        o.push(e.brake as u8);
                        u32(&mut o, e.push);
                        u32(&mut o, e.pull);
                        u32(&mut o, e.held);
                    }
                }
            }
        }
        o
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> ReplayFile {
        let ev = |counter, notch| Event {
            index: counter / 37,
            ready: true,
            distance: 1234.5,
            counter,
            time: 9000 + counter,
            speed: 0.0,
            notch,
            brake: 0,
            push: !0x100100,
            pull: !0,
            held: !0x100000,
        };
        ReplayFile {
            ready: true,
            ranks: vec![Rank {
                index: 1,
                ready: true,
                rounds: vec![Round {
                    index: 5,
                    ready: true,
                    stations: vec![Station {
                        index: 0,
                        ready: true,
                        counter: 812,
                        events: vec![ev(0, 0), ev(37, 3)],
                    }],
                }],
            }],
        }
    }

    #[test]
    fn round_trips_and_has_the_documented_layout() {
        let f = sample();
        let b = f.to_bytes();
        // Header, mgr (4 + 2), rank (8 + 2), round (8 + 2), station (12 + 2), 2 events.
        assert_eq!(b.len(), HEADER.len() + 6 + 10 + 10 + 14 + 2 * EVENT_LEN);
        assert!(b.starts_with(b"RPLY1.3\r\n"));
        // The second event's counter sits after its index (4), ready (1) and distance (4).
        let e1 = HEADER.len() + 6 + 10 + 10 + 14 + EVENT_LEN;
        assert_eq!(&b[e1..e1 + 4], &1i32.to_le_bytes());
        assert_eq!(b[e1 + 4], 1);
        assert_eq!(&b[e1 + 9..e1 + 13], &37i32.to_le_bytes());
        assert_eq!(&b[e1 + 13..e1 + 17], &9037i32.to_le_bytes());
        assert_eq!(ReplayFile::parse(&b).unwrap(), f);
    }

    #[test]
    fn rejects_other_versions_and_truncation() {
        assert!(matches!(
            ReplayFile::parse(b"RPLY1.2\r\n\x01\0\0\0\0\0"),
            Err(FormatError::BadMagic { .. })
        ));
        let b = sample().to_bytes();
        assert!(ReplayFile::parse(&b[..b.len() - 1]).is_err());
        // A plain `\n` line end reads too (`CArchive::ReadString`).
        let mut lf = b"RPLY1.3\n".to_vec();
        lf.extend_from_slice(&b[HEADER.len()..]);
        assert_eq!(ReplayFile::parse(&lf).unwrap(), sample());
    }

    /// A `REPLAY.DAT` the original wrote (`SHUPPATSU_ORIGINAL_REPLAY`; game-derived, so not in
    /// the repo): it parses, and writing it back gives the same bytes.
    #[test]
    fn an_original_file_reads_and_writes_back_identically() {
        let Some(path) = std::env::var_os("SHUPPATSU_ORIGINAL_REPLAY") else {
            eprintln!("skipped: SHUPPATSU_ORIGINAL_REPLAY not set");
            return;
        };
        let bytes = std::fs::read(path).unwrap();
        let f = ReplayFile::parse(&bytes).unwrap();
        let round = f
            .ranks
            .iter()
            .flat_map(|r| &r.rounds)
            .find(|r| r.ready)
            .expect("a stored round");
        for st in &round.stations {
            eprintln!(
                "station {} ready {} counter {} events {} first {:?}",
                st.index,
                st.ready,
                st.counter,
                st.events.len(),
                st.events
                    .first()
                    .map(|e| (e.counter, e.time, e.notch, e.brake))
            );
        }
        // Every recorded segment's events are numbered in order and start at counter 0; a
        // passed station's set-up tick is its first event's. The set-up after the last stop
        // leaves an entry without a segment (not ready, no events).
        for st in &round.stations {
            for (i, e) in st.events.iter().enumerate() {
                assert_eq!(e.index, i as i32);
            }
            match st.events.first() {
                Some(e) => {
                    assert!(st.ready);
                    assert_eq!(e.counter, 0);
                    assert!(
                        st.counter == -1 || st.counter == e.time,
                        "station {}",
                        st.index
                    );
                }
                None => assert!(!st.ready),
            }
        }
        assert_eq!(f.to_bytes(), bytes);
    }
}
