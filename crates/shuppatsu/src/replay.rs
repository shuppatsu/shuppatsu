//! Replays, the PC version's 自動運転 (`CReplayMgr` at 0x8168a0; docs/re/input.md §7).
//!
//! A cleared run without a continue is kept as its decoded inputs, station by station: the
//! notches and the two driving buttons (horn and A) whenever they change, with the global tick
//! counter, which playback restores. One replay per select stage, at the difficulty it was
//! driven at; keeping a new one replaces the stage's old one at any difficulty. The file is
//! the original's `REPLAY.DAT` ([`shuppatsu_formats::replay`]) in the port's save folder.
//!
//! [`Recorder`] and [`Player`] follow the run's segments: a station's set-up (0x407b80, in
//! 0x40d340 / 0x40d620) stores or restores the global tick; a segment's start (0x407a00)
//! writes or applies its first event; then every unpaused tick (0x407ac0) records a change or
//! applies the next event once its tick is reached; the segment ends after the station result
//! or when a station is passed (0x407ab0).

use crate::input::bits;
use anyhow::{Context, Result};
use shuppatsu_formats::replay::{Event, Rank, ReplayFile, Round, Station};
use std::path::{Path, PathBuf};

/// The button bits a replay keeps (0x407a00 / 0x407ac0: `~(~word & 0x100100)`): horn and A.
pub const KEPT_BITS: u32 = bits::HORN | bits::A;
/// The station index of the coupling bonus game's segment (0x407a00(1): 0xff).
pub const BONUS_STATION: i32 = 0xff;
/// Difficulties searched for a stage's replay (0x42e450: ranks 0..4).
const DIFFICULTIES: usize = 4;
/// The file's name, next to the save (`..\BIN\REPLAY.DAT`, 0x487558).
pub const FILE_NAME: &str = "REPLAY.DAT";

/// One tick's recorded input: the notches and the kept button bits, active high.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Input {
    pub notch: u8,
    pub brake: u8,
    pub held: u32,
    pub pressed: u32,
    pub released: u32,
}

impl Input {
    /// The input with only [`KEPT_BITS`].
    pub fn masked(notch: u8, brake: u8, held: u32, pressed: u32, released: u32) -> Self {
        Self {
            notch,
            brake,
            held: held & KEPT_BITS,
            pressed: pressed & KEPT_BITS,
            released: released & KEPT_BITS,
        }
    }

    fn event(&self, index: usize, counter: i32, time: u32, distance: f32, speed: f32) -> Event {
        // The words are stored active low, every other bit released (set).
        Event {
            index: index as i32,
            ready: true,
            distance,
            counter,
            time: time as i32,
            speed,
            notch: self.notch as i8,
            brake: self.brake as i8,
            push: !self.pressed,
            pull: !self.released,
            held: !self.held,
        }
    }

    fn of(e: &Event) -> Self {
        Self::masked(
            e.notch.max(0) as u8,
            e.brake.max(0) as u8,
            !e.held,
            !e.push,
            !e.pull,
        )
    }

    fn same(&self, e: &Event) -> bool {
        *self == Self::of(e)
    }
}

/// The stored replays (`REPLAY.DAT`).
#[derive(Debug, Clone, Default)]
pub struct Replays {
    file: ReplayFile,
    /// Where [`Replays::write`] puts it; `None` keeps them in memory.
    path: Option<PathBuf>,
}

impl Replays {
    /// Loads `path`. A missing file is none stored; a file that does not read is reported and
    /// ignored, as the original's load (0x42e180) does after its message box.
    pub fn open(path: Option<PathBuf>) -> Self {
        let file = match path.as_deref().map(std::fs::read) {
            Some(Ok(b)) => ReplayFile::parse(&b).unwrap_or_else(|e| {
                eprintln!(
                    "warning: {}: {e}; replays start empty",
                    show(path.as_deref())
                );
                ReplayFile::default()
            }),
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => {
                eprintln!(
                    "warning: {}: {e}; replays start empty",
                    show(path.as_deref())
                );
                ReplayFile::default()
            }
            _ => ReplayFile::default(),
        };
        Self { file, path }
    }

    /// In memory only (headless runs, a check aid's `--save`).
    #[cfg(test)]
    pub fn in_memory(file: ReplayFile) -> Self {
        Self { file, path: None }
    }

    #[cfg(test)]
    pub fn file(&self) -> &ReplayFile {
        &self.file
    }

    /// Writes the file (0x42e2c0), through a temporary file.
    pub fn write(&self) -> Result<()> {
        match &self.path {
            Some(p) => crate::save::write_atomic(p, &self.file.to_bytes()).context("replays"),
            None => Ok(()),
        }
    }

    /// `0x42e450(stage)`: the difficulty of the stage's stored replay, the lowest when there
    /// were several.
    pub fn difficulty_of(&self, stage: usize) -> Option<usize> {
        (0..DIFFICULTIES).find(|&d| self.round(d, stage).is_some())
    }

    /// The stage's replay at `difficulty`, if one is stored (`m_bReady`).
    pub fn round(&self, difficulty: usize, stage: usize) -> Option<&Round> {
        self.file
            .ranks
            .iter()
            .find(|r| r.index == difficulty as i32)?
            .rounds
            .iter()
            .find(|r| r.index == stage as i32 && r.ready)
    }

    /// Keeps a recorded run (0x42e590 with "keep"): the stage's replay at another difficulty
    /// is removed (0x42d740), the new one replaces any at this difficulty.
    pub fn keep(&mut self, difficulty: usize, round: Round) {
        let stage = round.index;
        for rank in &mut self.file.ranks {
            if rank.index != difficulty as i32 {
                rank.rounds.retain(|r| r.index != stage);
            }
        }
        let rank = match self
            .file
            .ranks
            .iter_mut()
            .position(|r| r.index == difficulty as i32)
        {
            Some(i) => &mut self.file.ranks[i],
            None => {
                self.file.ranks.push(Rank {
                    index: difficulty as i32,
                    ready: true,
                    rounds: Vec::new(),
                });
                self.file.ranks.last_mut().expect("pushed")
            }
        };
        rank.ready = true;
        rank.rounds.retain(|r| r.index != stage);
        rank.rounds.push(round);
        self.file.ready = true;
    }
}

fn show(p: Option<&Path>) -> String {
    p.map_or_else(|| FILE_NAME.to_owned(), |p| p.display().to_string())
}

/// A run being recorded.
#[derive(Debug, Clone)]
pub struct Recorder {
    round: Round,
    /// The station whose segment is recording (an index into `round.stations`).
    active: Option<usize>,
    /// Ticks since the segment started (`0x816970`).
    counter: i32,
}

impl Recorder {
    /// 0x407900 → 0x42e520(difficulty, stage, 0): a new, empty run of select stage `stage`.
    pub fn new(stage: usize) -> Self {
        Self {
            round: Round {
                index: stage as i32,
                ready: false,
                stations: Vec::new(),
            },
            active: None,
            counter: 0,
        }
    }

    fn station(&mut self, index: i32) -> usize {
        match self.round.stations.iter().position(|s| s.index == index) {
            Some(i) => i,
            None => {
                self.round.stations.push(Station {
                    index,
                    ready: false,
                    counter: -1,
                    events: Vec::new(),
                });
                self.round.stations.len() - 1
            }
        }
    }

    /// 0x407b80 at a station's set-up: the global tick, which playback restores.
    pub fn station_setup(&mut self, index: i32, global_tick: u32) {
        let i = self.station(index);
        self.round.stations[i].counter = global_tick as i32;
    }

    /// 0x407a00 → 0x42e670(index, 0) + 0x42ea10: the segment starts with its first event.
    pub fn begin(&mut self, index: i32, input: Input, global_tick: u32, distance: f32, speed: f32) {
        let i = self.station(index);
        let st = &mut self.round.stations[i];
        st.ready = true;
        st.events.clear();
        st.events
            .push(input.event(0, 0, global_tick, distance, speed));
        self.active = Some(i);
        self.counter = 0;
    }

    /// 0x42e740, every unpaused tick: an event when the input changed.
    pub fn tick(&mut self, input: Input, global_tick: u32, distance: f32, speed: f32) {
        let Some(i) = self.active else {
            return;
        };
        self.counter += 1;
        let events = &mut self.round.stations[i].events;
        if events.last().is_some_and(|e| input.same(e)) {
            return;
        }
        events.push(input.event(events.len(), self.counter, global_tick, distance, speed));
    }

    /// 0x407ab0: the segment ends (recording pauses until the next one).
    pub fn end(&mut self) {
        self.active = None;
    }

    /// The finished run, to keep.
    pub fn finish(mut self) -> Round {
        self.active = None;
        self.round.ready = true;
        self.round
    }

    pub fn stage(&self) -> usize {
        self.round.index as usize
    }
}

/// What a playback tick applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub input: Input,
    /// The global tick to restore (an event reached this tick), else `None`.
    pub global_tick: Option<u32>,
}

/// A stored run being played back.
#[derive(Debug, Clone)]
pub struct Player {
    round: Round,
    active: Option<usize>,
    /// The next event of the active segment.
    next: usize,
    counter: i32,
    current: Input,
}

impl Player {
    /// 0x407900 → 0x42e520(difficulty, stage, 1): play back `round`.
    pub fn new(round: Round) -> Self {
        Self {
            round,
            active: None,
            next: 0,
            counter: 0,
            current: Input::default(),
        }
    }

    fn station(&self, index: i32) -> Option<&Station> {
        self.round
            .stations
            .iter()
            .find(|s| s.index == index && s.ready)
    }

    /// 0x42e920: the station's segment was recorded.
    pub fn has(&self, index: i32) -> bool {
        self.station(index).is_some()
    }

    /// 0x407b80 at a station's set-up: the global tick to restore, if one was stored.
    pub fn station_setup(&self, index: i32) -> Option<u32> {
        self.round
            .stations
            .iter()
            .find(|s| s.index == index)
            .map(|s| s.counter)
            .filter(|&c| c != -1)
            .map(|c| c as u32)
    }

    /// 0x407a00 → 0x42e670(index, 1) + 0x42ea50: the segment's first event, applied with its
    /// global tick. `None` when the station was not recorded (the segment then runs on the
    /// player's own input).
    pub fn begin(&mut self, index: i32) -> Option<Applied> {
        let i = self
            .round
            .stations
            .iter()
            .position(|s| s.index == index && s.ready)?;
        let first = *self.round.stations[i].events.first()?;
        self.active = Some(i);
        self.next = 1;
        self.counter = 0;
        self.current = Input::of(&first);
        Some(Applied {
            input: self.current,
            global_tick: Some(first.time as u32),
        })
    }

    /// 0x42e7d0, every unpaused tick of an active segment: the next event once its tick is
    /// reached (with its global tick), else the current input again.
    pub fn tick(&mut self) -> Option<Applied> {
        let i = self.active?;
        self.counter += 1;
        let events = &self.round.stations[i].events;
        match events.get(self.next) {
            Some(e) if e.ready && e.counter <= self.counter => {
                self.current = Input::of(e);
                self.next += 1;
                Some(Applied {
                    input: self.current,
                    global_tick: Some(e.time as u32),
                })
            }
            _ => Some(Applied {
                input: self.current,
                global_tick: None,
            }),
        }
    }

    /// 0x407ab0.
    pub fn end(&mut self) {
        self.active = None;
    }
}

/// A run's replay: recording it, or playing a stored one back.
#[derive(Debug, Clone)]
pub enum Session {
    Record(Recorder),
    Play(Player),
}

impl Session {
    pub fn playing(&self) -> bool {
        matches!(self, Self::Play(_))
    }

    pub fn end(&mut self) {
        match self {
            Self::Record(r) => r.end(),
            Self::Play(p) => p.end(),
        }
    }
}

/// The 自動運転 mark: tilemap 0x50b's cell at column 6, 6×2 tiles (the route select's rows
/// and the HUD's slot 0x86, 0x40f7e0).
pub const MARK_TBL: i16 = 0x50b;
pub const MARK_CELL: (i8, i8, i8, i8) = (6, 0, 6, 2);
/// The art's red and black in palette 4 (0x39 #f80800, 1 #000000; measured in 0x50b's cell),
/// the same on both releases.
const MARK_RED: u8 = 0x39;
const MARK_BLACK: u8 = 1;
/// The art's frame in its cell: 80 × 29 at (8, 1), a 2-px red line between 1-px black ones;
/// the lettering inside it.
const MARK_FRAME: [f32; 4] = [8.0, 1.0, 80.0, 29.0];
const MARK_TEXT: [f32; 4] = [12.0, 1.0, 72.0, 29.0];
/// The `[ui]` string the port-drawn mark shows.
pub const UI_IDS: &[&str] = &["replay_mark"];

/// Whether the data has the mark's art (the Dreamcast release has no replays, and no art).
pub fn mark_has_art(bank: &shuppatsu_render::sprites::SpriteBank) -> bool {
    u16::try_from(MARK_TBL)
        .ok()
        .and_then(|t| bank.art(t))
        .is_some_and(|(w, h, _)| w >= 96 * 2 && h >= 32)
}

/// The mark drawn by the port where the data has no art for it: a red frame with a black
/// edge on both sides and `text` in red outlined in black, like the PC's art, its top left
/// at (`x`, `y`).
pub fn draw_port_mark(
    layer: &mut shuppatsu_render::sprites::SpriteLayer,
    l: u8,
    (x, y): (f32, f32),
    text: &str,
) {
    use shuppatsu_render::sprites::{Paint, TextStyle, WidgetKind};
    let paint = |index| Paint { palette: 4, index };
    // Each side: a black band 4 px wide with the 2-px red line inside it.
    let [fx, fy, fw, fh] = MARK_FRAME;
    let (x0, y0, w0, h0) = (x + fx, y + fy, fw, fh);
    for (index, inset) in [(MARK_BLACK, 0.0), (MARK_RED, 1.0)] {
        let band = 4.0 - 2.0 * inset;
        let (bx, by, bw, bh) = (x0 + inset, y0 + inset, w0 - 2.0 * inset, h0 - 2.0 * inset);
        for r in [
            [bx, by, bw, band],
            [bx, by + bh - band, bw, band],
            [bx, by, band, bh],
            [bx + bw - band, by, band, bh],
        ] {
            layer.add_widget(l, r, WidgetKind::Fill(paint(index)));
        }
    }
    let mut style = TextStyle::plain(paint(MARK_RED), Some(15.0));
    style.outline = Some(paint(MARK_BLACK));
    let [tx, ty, tw, th] = MARK_TEXT;
    layer.add_styled_text(l, [x + tx, y + ty, tw, th], text, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(notch: u8, horn: bool) -> Input {
        let h = if horn { bits::HORN } else { 0 };
        Input::masked(notch, 0, h | bits::UP, h, 0)
    }

    #[test]
    fn records_changes_and_plays_them_back_at_their_ticks() {
        let mut r = Recorder::new(5);
        r.station_setup(0, 100);
        r.begin(0, input(0, false), 120, 900.0, 0.0);
        for t in 1..=10u32 {
            let i = input(u8::from(t >= 4) * 3, t == 7);
            r.tick(i, 120 + t, 900.0, 0.0);
        }
        r.end();
        // Ignored between segments.
        r.tick(input(5, false), 200, 0.0, 0.0);
        let round = r.finish();
        let ev = &round.stations[0].events;
        // The start, notch 3 at 4, the horn on at 7 and off at 8.
        assert_eq!(
            ev.iter().map(|e| e.counter).collect::<Vec<_>>(),
            [0, 4, 7, 8]
        );
        // UP is not kept; words are active low.
        assert_eq!(ev[2].held, !bits::HORN);
        assert_eq!(ev[2].time, 127);

        let mut p = Player::new(round);
        assert_eq!(p.station_setup(0), Some(100));
        assert!(!p.has(1));
        assert_eq!(p.begin(0).unwrap().global_tick, Some(120));
        let mut seen = Vec::new();
        for _ in 1..=10 {
            let a = p.tick().unwrap();
            seen.push((a.input.notch, a.input.held != 0, a.global_tick));
        }
        assert_eq!(seen[2], (0, false, None));
        assert_eq!(seen[3], (3, false, Some(124)));
        assert_eq!(seen[6], (3, true, Some(127)));
        assert_eq!(seen[7], (3, false, Some(128)));
        assert_eq!(seen[9], (3, false, None));
    }

    #[test]
    fn one_replay_per_stage_across_difficulties() {
        let run = |stage| {
            let mut r = Recorder::new(stage);
            r.begin(0, Input::default(), 1, 0.0, 0.0);
            r.finish()
        };
        let mut s = Replays::default();
        assert_eq!(s.difficulty_of(3), None);
        s.keep(2, run(3));
        s.keep(1, run(4));
        assert_eq!(s.difficulty_of(3), Some(2));
        // Kept again at difficulty 0: the difficulty-2 one goes.
        s.keep(0, run(3));
        assert_eq!(s.difficulty_of(3), Some(0));
        assert!(s.round(2, 3).is_none());
        assert_eq!(s.difficulty_of(4), Some(1));
        // Through the file and back.
        let b = s.file().to_bytes();
        let back = Replays::in_memory(ReplayFile::parse(&b).unwrap());
        assert_eq!(back.difficulty_of(3), Some(0));
        assert_eq!(back.difficulty_of(4), Some(1));
    }
}
