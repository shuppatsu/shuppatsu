//! `trace-sound`: the port's stage sounds against an oracle trace's voices.
//!
//! The trace is replayed through the engine as `trace-replay --drive` does (exact on the
//! recorded traces), and the stage sounds are fed from it each tick as the game feeds them
//! (`shuppatsu_audio::stage::StageDriver`, the sequencer): the mixer commands of each row. The
//! original side is the trace's `voice0..9` columns: the code each of the sound thread's 10
//! voices holds after the tick (0x8169bc + 0x20·i).
//!
//! Starts are compared exactly: a code that appears in a voice of the original must have a play
//! command on the same row in the port, and every play command of the port must start a voice
//! in the original or restart a code that is already sounding (a restart in the same voice is
//! invisible in the trace). Ends are not compared: a voice frees itself when its sample ends or
//! its release tail has faded, on the sound thread's clock, not the game's. Sounds the game's
//! screens play (the pause dialog, the run-end jingle, result screens) are not part of the
//! stage sounds and show as missing.
//!
//! The AI cars' sounds (0x33) come from their draw step (traffic.md §5), which the original
//! skips for up to two ticks in a row when it runs late by the wall clock (`FramePacer_BeginFrame`
//! 0x436fd0, main-loop.md). Their starts depend on the host's speed during the capture, so they
//! are counted apart and not compared exactly.
//!
//! A play that the same row releases again counts as no play: the sound thread handles both
//! messages before the hook logs the voices, so the original's voices never show it.

use super::Trace;
use super::drive::{RowCommands, SoundSetup, Tables, print_report, replay_with_sound};
use super::rules::{paused, phase};
use anyhow::{Context, Result, bail};
use shuppatsu_audio::stage::StageTables;
use shuppatsu_audio::{Command, SoundTables};
use shuppatsu_formats::exe::Exe;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

const VOICES: usize = 10;
/// `0x855ff8 & 0x800`: a segment's pre-departure wait.
const PRE_DEPARTURE: i64 = 0x800;
/// `0x855ff8 & 0x40`: the station result screen.
const RESULT: i64 = 0x40;
/// How far (in ticks) a start may sit from the port's play command and still be reported as
/// that command's, displaced, rather than as one missing and one extra.
const NEAR: i64 = 3;

/// One row of the port: the codes it played.
#[derive(Debug, Default, Clone)]
struct PortTick {
    plays: Vec<u16>,
}

fn port_rows(rows: &RowCommands) -> BTreeMap<i64, PortTick> {
    let mut out: BTreeMap<i64, PortTick> = BTreeMap::new();
    for (r, cmds) in rows {
        let t = out.entry(*r as i64).or_default();
        for c in cmds {
            match *c {
                Command::Play(code) => t.plays.push(code),
                // A play released again in the same row is over before the hook logs the
                // voices (the bonus game's physics task cutting the main train's 0x14).
                Command::Release(code) => t.plays.retain(|&p| p != code),
                _ => {}
            }
        }
    }
    out
}

/// The row of the drive's first tick, as the drive replay finds it: two unpaused rows before
/// the first pre-departure row (`trace-replay --drive`).
fn drive_start(t: &Trace) -> Result<usize> {
    let s0 = (0..t.rows.len())
        .find(|&r| phase(t, r) & PRE_DEPARTURE != 0)
        .context("no pre-departure row")?;
    (0..s0)
        .rev()
        .filter(|&r| !paused(t, r))
        .nth(1)
        .context("no rows before the first setup")
}

/// The codes in the original's voices on each row from `start` on, by row.
fn oracle_voices(t: &Trace, start: usize) -> Result<BTreeMap<i64, [i64; VOICES]>> {
    let names: Vec<String> = (0..VOICES).map(|i| format!("voice{i}")).collect();
    if !names.iter().all(|n| t.has(n)) {
        bail!("the trace has no voice0..9 columns");
    }
    let mut out = BTreeMap::new();
    for r in start..t.rows.len() {
        let mut v = [0; VOICES];
        for (i, n) in names.iter().enumerate() {
            v[i] = t.get(r, n).int().unwrap_or(0);
        }
        out.insert(r as i64, v);
    }
    Ok(out)
}

fn sounding(v: &[i64; VOICES]) -> HashSet<u16> {
    v.iter().filter(|&&c| c > 0).map(|&c| c as u16).collect()
}

/// What the comparison found.
#[derive(Debug, Default)]
pub struct SoundReport {
    pub ticks: usize,
    pub starts: usize,
    pub matched: usize,
    pub restarts: usize,
    /// (row of the original's start, code, port's row − original's row).
    pub displaced: Vec<(i64, u16, i64)>,
    /// Starts in the original without a play command near them.
    pub missing: Vec<(i64, u16)>,
    /// Play commands of the port that start nothing in the original.
    pub extra: Vec<(i64, u16)>,
}

impl SoundReport {
    pub fn exact(&self) -> bool {
        self.displaced.is_empty() && self.missing.is_empty() && self.extra.is_empty()
    }
}

/// Compares over the global ticks both sides have, up to `until` if given.
fn compare(
    oracle: &BTreeMap<i64, [i64; VOICES]>,
    port: &BTreeMap<i64, PortTick>,
    until: Option<i64>,
) -> SoundReport {
    let mut rep = SoundReport::default();
    let in_range = |gt: i64| {
        until.is_none_or(|u| gt <= u) && oracle.contains_key(&gt) && port.contains_key(&gt)
    };
    // Starts: a voice whose code changed to a sounding one.
    let mut starts: Vec<(i64, u16)> = Vec::new();
    let mut prev: Option<&[i64; VOICES]> = None;
    for (&gt, v) in oracle {
        if let Some(p) = prev
            && in_range(gt)
        {
            for i in 0..VOICES {
                if v[i] > 0 && v[i] != p[i] {
                    starts.push((gt, v[i] as u16));
                }
            }
        }
        prev = Some(v);
    }
    rep.starts = starts.len();
    rep.ticks = oracle.keys().filter(|&&gt| in_range(gt)).count();

    // Each port play is used by at most one start.
    let mut used: HashSet<(i64, usize)> = HashSet::new();
    let take = |gt: i64, code: u16, used: &mut HashSet<(i64, usize)>| -> bool {
        let Some(t) = port.get(&gt) else { return false };
        for (k, &c) in t.plays.iter().enumerate() {
            if c == code && used.insert((gt, k)) {
                return true;
            }
        }
        false
    };
    for &(gt, code) in &starts {
        if take(gt, code, &mut used) {
            rep.matched += 1;
            continue;
        }
        let near = (1..=NEAR)
            .flat_map(|d| [d, -d])
            .find(|&d| in_range(gt + d) && take(gt + d, code, &mut used));
        match near {
            Some(d) => rep.displaced.push((gt, code, d)),
            None => rep.missing.push((gt, code)),
        }
    }
    // Port plays not used: a restart of a code already sounding, or extra.
    for (&gt, t) in port {
        if !in_range(gt) {
            continue;
        }
        let before = oracle.get(&(gt - 1)).map(sounding).unwrap_or_default();
        let after = oracle.get(&gt).map(sounding).unwrap_or_default();
        for (k, &c) in t.plays.iter().enumerate() {
            if used.contains(&(gt, k)) {
                continue;
            }
            if before.contains(&c) || after.contains(&c) {
                rep.restarts += 1;
            } else {
                rep.extra.push((gt, c));
            }
        }
    }
    rep.extra.sort();
    rep
}

/// Codes counted per kind of finding, for the summary.
fn tally(items: impl Iterator<Item = u16>) -> String {
    let mut n: HashMap<u16, usize> = HashMap::new();
    for c in items {
        *n.entry(c).or_default() += 1;
    }
    let mut v: Vec<_> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.iter()
        .map(|(c, k)| format!("{c:#x}×{k}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sounds of the AI cars' draw step (module docs).
const DRAW_STEP_SOUNDS: [u16; 1] = [0x33];

/// A trace's sounds compared ([`compare_trace`]).
pub struct TraceSounds {
    pub report: SoundReport,
    /// Starts on result-screen rows: the game's screens play them (screens/result.rs), not the
    /// stage sounds, so they are not compared.
    pub screen: Vec<(i64, u16)>,
    /// Differences in the draw-step sounds (missing, displaced or extra; module docs).
    pub draw_step: usize,
    /// Port plays the original could not have started: every voice of the code's range was
    /// busy on the row before (`voice_alloc` 0x430820: codes below 0x197 take voices 0–7, the
    /// rest 8–9; only 0 is free). The port's mixer drops them the same way.
    pub no_voice: Vec<(i64, u16)>,
    oracle: BTreeMap<i64, [i64; VOICES]>,
    rows: RowCommands,
}

/// Whether the trace logs the voices (`voice0..9`).
#[cfg(test)]
fn has_voices(t: &Trace) -> bool {
    (0..VOICES).all(|i| t.has(&format!("voice{i}")))
}

/// Replays `t` with the stage sounds and compares their starts with the trace's voices.
pub fn compare_trace(t: &Trace, exe: &Exe<'_>, data_dir: &Path) -> Result<TraceSounds> {
    let start = drive_start(t)?;
    let oracle = oracle_voices(t, start)?;
    let s0 = (start..t.rows.len())
        .find(|&r| phase(t, r) & PRE_DEPARTURE != 0)
        .context("no pre-departure row")?;
    let stage = usize::try_from(t.i(s0, "stage")?)?;
    let setup = SoundSetup {
        tables: Arc::new(SoundTables::from_exe(exe)?),
        stage: StageTables::read(exe, stage)?,
    };
    let tables = Tables::read(exe)?;
    let (drive, rows) = replay_with_sound(t, &tables, data_dir, &setup)?;
    if drive.mismatches() != 0 || drive.stopped.is_some() {
        print_report(&drive);
        bail!("the drive replay does not match the trace; its sounds cannot be compared");
    }
    let mut report = compare(&oracle, &port_rows(&rows), None);
    let (screen, missing): (Vec<_>, Vec<_>) = report
        .missing
        .iter()
        .partition(|&&(r, _)| phase(t, r as usize) & RESULT != 0);
    report.missing = missing;
    let draw = |c: u16| DRAW_STEP_SOUNDS.contains(&c);
    let before = report.missing.len() + report.displaced.len() + report.extra.len();
    report.missing.retain(|d| !draw(d.1));
    report.displaced.retain(|d| !draw(d.1));
    report.extra.retain(|d| !draw(d.1));
    let draw_step = before - report.missing.len() - report.displaced.len() - report.extra.len();
    let full = |r: i64, c: u16| {
        let range = if c < 0x197 { 0..8 } else { 8..VOICES };
        oracle
            .range(..r)
            .next_back()
            .is_some_and(|(_, v)| v[range].iter().all(|&x| x != 0))
    };
    let (no_voice, extra): (Vec<_>, Vec<_>) = report.extra.iter().partition(|&&(r, c)| full(r, c));
    report.extra = extra;
    Ok(TraceSounds {
        report,
        screen,
        draw_step,
        no_voice,
        oracle,
        rows,
    })
}

/// `rows_shown`: also print both sides of every row in the range.
pub fn run(
    trace_path: &Path,
    exe_path: &Path,
    data_dir: &Path,
    rows_shown: Option<(usize, usize)>,
    verbose: bool,
) -> Result<bool> {
    let t = Trace::load(trace_path)?;
    let bytes = std::fs::read(exe_path)?;
    let exe = Exe::parse(&bytes)?;
    let TraceSounds {
        report: rep,
        screen,
        draw_step,
        no_voice,
        oracle,
        rows,
    } = compare_trace(&t, &exe, data_dir)?;
    let commands: HashMap<usize, &Vec<Command>> = rows.iter().map(|(r, c)| (*r, c)).collect();
    if let Some((a, b)) = rows_shown {
        for r in a..=b {
            let o = oracle
                .get(&(r as i64))
                .map(|v| format!("{:x?}", v.iter().filter(|&&c| c > 0).collect::<Vec<_>>()))
                .unwrap_or_default();
            let cmds = commands
                .get(&r)
                .map(|c| format!("{c:x?}"))
                .unwrap_or_else(|| "-".into());
            println!(
                "  row {r} flags {:#x}: original {o}  port {cmds}",
                phase(&t, r)
            );
        }
    }
    println!(
        "sound: {} rows, {} starts in the original: {} on the port's row, {} displaced, {} missing; \
         {} port restarts of sounding codes, {} extra plays",
        rep.ticks,
        rep.starts,
        rep.matched,
        rep.displaced.len(),
        rep.missing.len(),
        rep.restarts,
        rep.extra.len()
    );
    if !screen.is_empty() {
        println!(
            "  not compared: {} starts on result-screen rows (the game's screens play them): {}",
            screen.len(),
            tally(screen.iter().map(|d| d.1))
        );
    }
    if !no_voice.is_empty() {
        println!(
            "  not compared: {} port plays with every voice busy in the original (0x430820): {}",
            no_voice.len(),
            tally(no_voice.iter().map(|d| d.1))
        );
    }
    if draw_step > 0 {
        println!(
            "  not compared: {draw_step} differences in the AI cars' draw-step sounds (0x33; the \
             original skips late frames)"
        );
    }
    if !rep.displaced.is_empty() {
        println!("  displaced: {}", tally(rep.displaced.iter().map(|d| d.1)));
    }
    if !rep.missing.is_empty() {
        println!("  missing: {}", tally(rep.missing.iter().map(|d| d.1)));
    }
    if !rep.extra.is_empty() {
        println!("  extra: {}", tally(rep.extra.iter().map(|d| d.1)));
    }
    let limit = if verbose { usize::MAX } else { 8 };
    let gt = |r: i64| t.get(r as usize, "global_tick").int().unwrap_or(-1);
    for &(r, c, d) in rep.displaced.iter().take(limit) {
        println!(
            "  row {r} (gt {}): {c:#x} started by the port {d:+} rows away",
            gt(r)
        );
    }
    for &(r, c) in rep.missing.iter().take(limit) {
        println!(
            "  row {r} (gt {}): {c:#x} started in the original, not by the port",
            gt(r)
        );
    }
    for &(r, c) in rep.extra.iter().take(limit) {
        println!(
            "  row {r} (gt {}): {c:#x} played by the port, starts nothing in the original",
            gt(r)
        );
    }
    Ok(rep.exact())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Differences still open (docs/re/audio-text.md §10.11): (kind, code, at most per trace).
    /// Anything else, or more of these, fails.
    const KNOWN: &[(&str, u16, usize)] = &[];

    /// Every stage trace with voice columns in `SHUPPATSU_TRACE_DIR`: the stage sounds start on
    /// the original's rows, apart from [`KNOWN`]. Needs `SHUPPATSU_DATA_DIR`; skips without.
    #[test]
    fn oracle_sounds_start_on_the_original_rows() {
        let (Some(traces), Some(data)) = (
            std::env::var_os("SHUPPATSU_TRACE_DIR"),
            std::env::var_os("SHUPPATSU_DATA_DIR"),
        ) else {
            eprintln!("skipped: SHUPPATSU_TRACE_DIR or SHUPPATSU_DATA_DIR not set");
            return;
        };
        let install = std::path::PathBuf::from(data).join("install/Program_Executable_Files");
        let bytes = std::fs::read(install.join("BIN/dengo3k.exe")).unwrap();
        let exe = Exe::parse(&bytes).unwrap();
        let mut paths: Vec<_> = std::fs::read_dir(traces)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| super::super::is_stage_trace(p))
            .collect();
        paths.sort();
        let mut checked = 0;
        for path in paths {
            let t = Trace::load(&path).unwrap();
            if !has_voices(&t) {
                continue;
            }
            let s = compare_trace(&t, &exe, &install.join("DATA")).unwrap();
            let r = &s.report;
            eprintln!(
                "{}: {} of {} starts on the original's row ({} draw-step differences, {} plays \
                 without a free voice not compared)",
                path.display(),
                r.matched,
                r.starts - s.screen.len(),
                s.draw_step,
                s.no_voice.len()
            );
            let found = r
                .missing
                .iter()
                .map(|&(_, c)| ("missing", c))
                .chain(r.extra.iter().map(|&(_, c)| ("extra", c)))
                .chain(r.displaced.iter().map(|&(_, c, _)| ("displaced", c)));
            let mut counts: HashMap<(&str, u16), usize> = HashMap::new();
            for k in found {
                *counts.entry(k).or_default() += 1;
            }
            for ((kind, code), n) in counts {
                let allowed = KNOWN
                    .iter()
                    .find(|k| (k.0, k.1) == (kind, code))
                    .map_or(0, |k| k.2);
                assert!(
                    n <= allowed,
                    "{}: {n} × {kind} {code:#x} (allowed {allowed}); run trace-sound on it",
                    path.display()
                );
            }
            checked += 1;
        }
        eprintln!("{checked} traces with voices");
    }

    fn voices(codes: &[i64]) -> [i64; VOICES] {
        let mut v = [0; VOICES];
        v[..codes.len()].copy_from_slice(codes);
        v
    }

    #[test]
    fn starts_restarts_and_extras() {
        let oracle = BTreeMap::from([
            (10, voices(&[0x9])),
            (11, voices(&[0x9, 0x2c])),
            (12, voices(&[0x9, 0x2c, 0x1a])),
            (13, voices(&[0x9, 0x2c, 0x1a])),
        ]);
        let rows: RowCommands = [
            (10, vec![0x9]),
            (11, vec![0x2c, 0x9]),
            (12, vec![]),
            (13, vec![0x1a, 0x31]),
        ]
        .into_iter()
        .map(|(r, codes)| (r, codes.into_iter().map(Command::Play).collect()))
        .collect();
        let port = port_rows(&rows);
        let rep = compare(&oracle, &port, None);
        assert_eq!(rep.starts, 2);
        assert_eq!(rep.matched, 1);
        assert_eq!(rep.displaced, vec![(12, 0x1a, 1)]);
        assert!(rep.missing.is_empty());
        assert_eq!(rep.restarts, 2, "9 at 10 and 11, already sounding");
        assert_eq!(rep.extra, vec![(13, 0x31)]);
        assert!(!rep.exact());
    }
}
