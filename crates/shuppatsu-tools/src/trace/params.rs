//! The pitch and volume parameters of the sounding voices against an oracle trace's
//! `vpitch0..9` / `vvol0..9` columns (the last value `voice_set_pitch` 0x430960 and
//! `voice_set_volume` 0x4309b0 gave each voice; `voice_play` 0x430720 resets them to 0 and
//! 0x7f).
//!
//! The port's side follows its mixer commands row by row the same way: a play sets (0, 0x7f),
//! a pitch or volume command changes a code that is sounding, a stop-all forgets everything.
//! On each row every code in one of the original's voices that the port also holds is
//! compared. The sound thread handles the game's messages on its own clock, so a value that
//! the port has one row earlier or later counts as late, not wrong.

use super::Trace;
use super::drive::RowCommands;
use shuppatsu_audio::Command;
use std::collections::{BTreeMap, HashMap};

const VOICES: usize = 10;
/// `voice_play`'s reset (0x4307a1, 0x4307bd).
const AT_START: Params = (0, 0x7f);

/// A voice's (pitch, volume) parameters.
pub type Params = (i64, i64);

/// One code's comparison.
#[derive(Debug, Default, Clone)]
pub struct CodeParams {
    pub rows: usize,
    pub exact: usize,
    pub late: usize,
    /// Largest difference on a row that matched neither on the row nor next to it.
    pub max_pitch: i64,
    pub max_volume: i64,
    /// The first such rows (at most [`LISTED`]): (row, the original's (pitch, volume), the
    /// port's).
    pub wrong_rows: Vec<(usize, Params, Params)>,
}

/// How many wrong rows a code keeps for `-v`.
const LISTED: usize = 40;

/// The whole comparison, by code.
#[derive(Debug, Default)]
pub struct ParamReport {
    pub codes: BTreeMap<u16, CodeParams>,
}

impl ParamReport {
    pub fn rows(&self) -> usize {
        self.codes.values().map(|c| c.rows).sum()
    }

    pub fn wrong(&self) -> usize {
        self.codes.values().map(|c| c.rows - c.exact - c.late).sum()
    }
}

/// Whether the trace logs the voices' parameters.
pub fn has_params(t: &Trace) -> bool {
    (0..VOICES).all(|i| t.has(&format!("vpitch{i}")) && t.has(&format!("vvol{i}")))
}

/// The port's parameters of every sounding code after each row's commands.
fn port_params(rows: &RowCommands) -> BTreeMap<usize, HashMap<u16, Params>> {
    let mut now: HashMap<u16, Params> = HashMap::new();
    let mut out = BTreeMap::new();
    for (r, cmds) in rows {
        for c in cmds {
            match *c {
                Command::Play(k) => {
                    now.insert(k, AT_START);
                }
                Command::SetPitch(k, p) => {
                    if let Some(v) = now.get_mut(&k) {
                        v.0 = i64::from(p);
                    }
                }
                Command::SetVolume(k, v) => {
                    if let Some(x) = now.get_mut(&k) {
                        x.1 = i64::from(v);
                    }
                }
                Command::StopAll => now.clear(),
                _ => {}
            }
        }
        out.insert(*r, now.clone());
    }
    out
}

/// Compares the port's commands `rows` with the trace's voice parameters; `None` without the
/// columns.
pub fn compare(t: &Trace, rows: &RowCommands) -> Option<ParamReport> {
    if !has_params(t) {
        return None;
    }
    let port = port_params(rows);
    let int = |r: usize, n: &str| t.get(r, n).int().unwrap_or(0);
    let mut report = ParamReport::default();
    for (&r, held) in &port {
        if r >= t.rows.len() {
            continue;
        }
        for i in 0..VOICES {
            let code = int(r, &format!("voice{i}"));
            if code <= 0 {
                continue;
            }
            let code = code as u16;
            let Some(&mine) = held.get(&code) else {
                continue;
            };
            let theirs = (int(r, &format!("vpitch{i}")), int(r, &format!("vvol{i}")));
            let s = report.codes.entry(code).or_default();
            s.rows += 1;
            if mine == theirs {
                s.exact += 1;
                continue;
            }
            let near = [r.wrapping_sub(1), r + 1]
                .iter()
                .any(|n| port.get(n).and_then(|h| h.get(&code)) == Some(&theirs));
            if near {
                s.late += 1;
                continue;
            }
            s.max_pitch = s.max_pitch.max((mine.0 - theirs.0).abs());
            s.max_volume = s.max_volume.max((mine.1 - theirs.1).abs());
            if s.wrong_rows.len() < LISTED {
                s.wrong_rows.push((r, theirs, mine));
            }
        }
    }
    Some(report)
}

/// Prints the report (with `verbose`, each code's first wrong rows); whether every compared
/// row matched (on the row or next to it).
pub fn print(report: &ParamReport, verbose: bool) -> bool {
    println!(
        "parameters: {} voice rows compared, {} wrong",
        report.rows(),
        report.wrong()
    );
    for (code, c) in &report.codes {
        let wrong = c.rows - c.exact - c.late;
        print!(
            "  {code:#x}: {} rows, {} exact, {} a row off, {wrong} wrong",
            c.rows, c.exact, c.late
        );
        if let Some(&(r, theirs, mine)) = c.wrong_rows.first() {
            print!(
                " (max |Δpitch| {}, |Δvolume| {}; first row {r}: original {theirs:?}, port {mine:?})",
                c.max_pitch, c.max_volume
            );
        }
        println!();
        if verbose {
            for (r, theirs, mine) in &c.wrong_rows {
                println!("    row {r}: original {theirs:?}, port {mine:?}");
            }
        }
    }
    report.wrong() == 0
}
