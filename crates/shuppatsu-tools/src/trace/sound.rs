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
                // Likewise every play before a stop-all of the same row.
                Command::StopAll => t.plays.clear(),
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

/// The codes in the original's voices on each row of `rows`, by row.
fn oracle_voices(t: &Trace, rows: std::ops::Range<usize>) -> Result<BTreeMap<i64, [i64; VOICES]>> {
    let names: Vec<String> = (0..VOICES).map(|i| format!("voice{i}")).collect();
    if !names.iter().all(|n| t.has(n)) {
        bail!("the trace has no voice0..9 columns");
    }
    let mut out = BTreeMap::new();
    for r in rows {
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
    let oracle = oracle_voices(t, start..t.rows.len())?;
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
    Ok(classify(t, oracle, rows))
}

/// The demo drives' sounds: each demo of `t` replayed with the stage sounds
/// (`trace-replay --demo`) and compared over its rows.
pub fn compare_demos(
    t: &Trace,
    exe: &Exe<'_>,
    data_dir: &Path,
) -> Result<Vec<(super::demo::DemoRows, TraceSounds)>> {
    use shuppatsu_engine::demo::DemoTables;
    let tables = Tables::read(exe)?;
    let demo_tables = DemoTables::read(exe)?;
    let sound_tables = Arc::new(SoundTables::from_exe(exe)?);
    let mut out = Vec::new();
    for d in super::demo::find(t)? {
        let setup = SoundSetup {
            tables: sound_tables.clone(),
            stage: StageTables::read(exe, d.stage)?,
        };
        let (drive, rows) = super::demo::replay_with_sound(
            t,
            &tables,
            &demo_tables,
            data_dir,
            d,
            false,
            Some(&setup),
        )?;
        if drive.mismatches() != 0 {
            print_report(&drive);
            bail!(
                "the demo at rows {}..={} does not replay; its sounds cannot be compared",
                d.first,
                d.last
            );
        }
        // The row before the demo gives the voices its first row starts from.
        let oracle = oracle_voices(t, d.first - 1..d.last + 1)?;
        out.push((d, classify(t, oracle, rows)));
    }
    Ok(out)
}

/// The game's own sound log of the same run (`SHUPPATSU_SOUND_LOG`, `Sound::log_tick`: the
/// global tick, the drive's tick count, the commands, `q` before the sequencer's): drive tick
/// k is the trace's k-th unpaused row from the drive's start, and the sequencer's commands
/// belong to the next row (as [`super::drive::SoundTap`] carries them). Everything the game
/// plays is compared, the screens' sounds too.
/// One line of the game's sound log: its global tick, its drive tick and the play, release,
/// stop-all, pitch and volume commands, each with whether the sequencer's step sent it.
struct LogLine {
    global: usize,
    drive: usize,
    commands: Vec<(bool, shuppatsu_audio::Command)>,
}

fn parse_log(log: &str) -> Result<Vec<LogLine>> {
    use shuppatsu_audio::Command as C;
    let mut out = Vec::new();
    for (n, line) in log.lines().enumerate() {
        let mut f = line.split_whitespace();
        let (Some(global), Some(drive)) = (f.next(), f.next()) else {
            bail!("log line {}: no tick numbers", n + 1);
        };
        let tick = |s: &str| {
            s.parse::<usize>()
                .with_context(|| format!("log line {}", n + 1))
        };
        let mut commands = Vec::new();
        for w in f {
            let (seq, w) = match w.strip_prefix('q') {
                Some(rest) => (true, rest),
                None => (false, w),
            };
            let hex = |s: &str| u16::from_str_radix(s, 16);
            let cmd = match w.as_bytes().first() {
                Some(b'P') => C::Play(hex(&w[1..])?),
                Some(b'R') => C::Release(hex(&w[1..])?),
                Some(b'X') => C::StopAll,
                Some(&b @ (b'S' | b'V')) => {
                    let (k, v) = w[1..]
                        .split_once('=')
                        .with_context(|| format!("log line {}: {w}", n + 1))?;
                    let (k, v) = (hex(k)?, v.parse::<i16>()?);
                    if b == b'S' {
                        C::SetPitch(k, v)
                    } else {
                        C::SetVolume(k, v)
                    }
                }
                _ => continue,
            };
            commands.push((seq, cmd));
        }
        out.push(LogLine {
            global: tick(global)?,
            drive: tick(drive)?,
            commands,
        });
    }
    Ok(out)
}

/// A whole headless run's log (`shuppatsu --shot` from boot) against a capture from boot, by
/// global tick: the port's boot is shorter, so the offset comes from the first start of the
/// capture (outside the draw-step sounds) and the port's first play of that code.
pub fn compare_log_global(t: &Trace, log: &str) -> Result<TraceSounds> {
    use shuppatsu_audio::Command as C;
    let lines = parse_log(log)?;
    let all = oracle_voices(t, 0..t.rows.len())?;
    let first = all
        .iter()
        .zip(all.iter().skip(1))
        .find_map(|((_, a), (&r, b))| {
            b.iter()
                .zip(a)
                .find(|&(&n, &o)| n > 0 && n != o && !DRAW_STEP_SOUNDS.contains(&(n as u16)))
                .map(|(&n, _)| (r as usize, n as u16))
        })
        .context("the capture starts no sound")?;
    let port = lines
        .iter()
        .find_map(|l| {
            l.commands
                .iter()
                .find(|&&(_, c)| c == C::Play(first.1))
                .map(|&(seq, _)| l.global + usize::from(seq))
        })
        .with_context(|| format!("the log never plays {:#x}", first.1))?;
    let gt = |r: usize| t.get(r, "global_tick").int().map(|g| g as usize);
    let offset = gt(first.0)
        .context("the trace has no global_tick")?
        .checked_sub(port)
        .context("the port's first start is later than the capture's")?;
    let row_of: HashMap<usize, usize> = (0..t.rows.len())
        .filter_map(|r| gt(r).map(|g| (g, r)))
        .collect();
    let mut by_row: BTreeMap<usize, (Vec<C>, Vec<C>)> = BTreeMap::new();
    let mut last = 0;
    for l in &lines {
        let Some(&row) = row_of.get(&(l.global + offset)) else {
            continue;
        };
        last = last.max(row);
        for &(seq, cmd) in &l.commands {
            let e = by_row.entry(row + usize::from(seq)).or_default();
            if seq { e.0.push(cmd) } else { e.1.push(cmd) }
        }
    }
    println!("boot offset: port app tick + {offset} = the capture's global tick");
    let rows: RowCommands = (1..=last)
        .map(|r| {
            let (q, d) = by_row.remove(&r).unwrap_or_default();
            (r, q.into_iter().chain(d).collect())
        })
        .collect();
    let oracle = oracle_voices(t, 0..last + 1)?;
    Ok(classify_with(t, oracle, rows, false))
}

pub fn compare_log(t: &Trace, log: &str) -> Result<TraceSounds> {
    use shuppatsu_audio::Command as C;
    let start = drive_start(t)?;
    let unpaused: Vec<usize> = (start..t.rows.len()).filter(|&r| !paused(t, r)).collect();
    let mut by_row: BTreeMap<usize, (Vec<C>, Vec<C>)> = BTreeMap::new();
    for l in parse_log(log)? {
        let Some(&row) = l.drive.checked_sub(1).and_then(|k| unpaused.get(k)) else {
            continue;
        };
        for (seq, cmd) in l.commands {
            let at = if seq {
                unpaused
                    .get(unpaused.partition_point(|&r| r <= row))
                    .copied()
            } else {
                Some(row)
            };
            if let Some(at) = at {
                let e = by_row.entry(at).or_default();
                if seq { e.0.push(cmd) } else { e.1.push(cmd) }
            }
        }
    }
    // Each row: the carried sequencer step first, then the tick's own commands.
    let rows: RowCommands = unpaused
        .iter()
        .map(|&r| {
            let (q, d) = by_row.remove(&r).unwrap_or_default();
            (r, q.into_iter().chain(d).collect())
        })
        .collect();
    let last = rows
        .iter()
        .rev()
        .find(|(_, c)| !c.is_empty())
        .map_or(start, |&(r, _)| r);
    let oracle = oracle_voices(t, start..last + 1)?;
    Ok(classify_with(t, oracle, rows, false))
}

/// Compares the port's commands with the oracle's voices and sorts out what is not compared.
fn classify(t: &Trace, oracle: BTreeMap<i64, [i64; VOICES]>, rows: RowCommands) -> TraceSounds {
    classify_with(t, oracle, rows, true)
}

/// [`classify`]; `skip_screens`: starts on result-screen rows are not compared.
fn classify_with(
    t: &Trace,
    oracle: BTreeMap<i64, [i64; VOICES]>,
    rows: RowCommands,
    skip_screens: bool,
) -> TraceSounds {
    let mut report = compare(&oracle, &port_rows(&rows), None);
    let (screen, missing): (Vec<_>, Vec<_>) = report
        .missing
        .iter()
        .partition(|&&(r, _)| skip_screens && phase(t, r as usize) & RESULT != 0);
    report.missing = missing;
    let draw = |c: u16| DRAW_STEP_SOUNDS.contains(&c);
    let before = report.missing.len() + report.displaced.len() + report.extra.len();
    report.missing.retain(|d| !draw(d.1));
    report.displaced.retain(|d| !draw(d.1));
    report.extra.retain(|d| !draw(d.1));
    let draw_step = before - report.missing.len() - report.displaced.len() - report.extra.len();
    // Busy on the row before, or filled by the original's other starts on the row itself (a
    // start the port requested earlier in the same tick took the last free voice).
    let full = |r: i64, c: u16| {
        let range = if c < 0x197 { 0..8 } else { 8..VOICES };
        let Some((_, before)) = oracle.range(..r).next_back() else {
            return false;
        };
        let free = before[range.clone()].iter().filter(|&&x| x == 0).count();
        let taken = oracle.get(&r).map_or(0, |now| {
            range
                .clone()
                .filter(|&i| before[i] == 0 && now[i] != 0 && now[i] != i64::from(c))
                .count()
        });
        free <= taken
    };
    let (no_voice, extra): (Vec<_>, Vec<_>) = report.extra.iter().partition(|&&(r, c)| full(r, c));
    report.extra = extra;
    TraceSounds {
        report,
        screen,
        draw_step,
        no_voice,
        oracle,
        rows,
    }
}

/// `rows_shown`: also print both sides of every row in the range.
pub fn run(
    trace_path: &Path,
    exe_path: &Path,
    data_dir: &Path,
    rows_shown: Option<(usize, usize)>,
    verbose: bool,
    demos: bool,
    // The game's sound log, and whether to compare it by global tick (`--global`).
    log: Option<(&Path, bool)>,
) -> Result<bool> {
    let t = Trace::load(trace_path)?;
    if let Some((log, global)) = log {
        let text = std::fs::read_to_string(log)?;
        let sounds = if global {
            compare_log_global(&t, &text)?
        } else {
            compare_log(&t, &text)?
        };
        return Ok(print_sounds(&t, sounds, rows_shown, verbose));
    }
    let bytes = std::fs::read(exe_path)?;
    let exe = Exe::parse(&bytes)?;
    if demos {
        let all = compare_demos(&t, &exe, data_dir)?;
        if all.is_empty() {
            println!("no demo drive in the trace");
            return Ok(false);
        }
        let mut ok = true;
        for (d, sounds) in all {
            println!(
                "{:?} demo, stage {}, rows {}..={}:",
                d.kind, d.stage, d.first, d.last
            );
            ok &= print_sounds(&t, sounds, rows_shown, verbose);
        }
        return Ok(ok);
    }
    let sounds = compare_trace(&t, &exe, data_dir)?;
    Ok(print_sounds(&t, sounds, rows_shown, verbose))
}

/// Prints a comparison; whether it is exact.
fn print_sounds(
    t: &Trace,
    sounds: TraceSounds,
    rows_shown: Option<(usize, usize)>,
    verbose: bool,
) -> bool {
    let TraceSounds {
        report: rep,
        screen,
        draw_step,
        no_voice,
        oracle,
        rows,
    } = sounds;
    // Informational until every traced stage matches (docs/re/audio-text.md §10.11).
    if let Some(p) = super::params::compare(t, &rows) {
        super::params::print(&p, verbose);
    }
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
                phase(t, r)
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
    rep.exact()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Differences still open (docs/re/audio-text.md §10.11): (kind, code, at most per trace).
    /// Anything else, or more of these, fails.
    ///
    /// * One +1 s click 0x26 a row late in the original: 0x40ff20 requests it on the transfer
    ///   (0x41011d), but the sound thread started it a row later, the row after it began the
    ///   0x198 jingle (stage4-fault-voices row 18880; the trace's 14 other transfers click on
    ///   their own row). Sound-thread latency, not game logic.
    const KNOWN: &[(&str, u16, usize)] = &[("displaced", 0x26, 1)];

    /// Every stage trace with voice columns in `SHUPPATSU_TRACE_DIR`: the stage sounds start on
    /// the original's rows, apart from [`KNOWN`], and where the trace logs the voices' pitch and
    /// volume, every sounding code's parameters match (on the row or next to it). Needs
    /// `SHUPPATSU_DATA_DIR`; skips without.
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
            if let Some(p) = super::super::params::compare(&t, &s.rows) {
                eprintln!("  parameters: {} voice rows", p.rows());
                assert_eq!(
                    p.wrong(),
                    0,
                    "{}: voice pitch/volume differ; run trace-sound -v on it",
                    path.display()
                );
            }
            checked += 1;
        }
        eprintln!("{checked} traces with voices");
    }

    /// Every attract demo in a `demo-*.csv` trace with voice columns: its sounds start on the
    /// original's rows. Needs `SHUPPATSU_DATA_DIR`; skips without.
    #[test]
    fn oracle_demo_sounds_start_on_the_original_rows() {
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
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("demo-") && n.ends_with(".csv"))
            })
            .collect();
        paths.sort();
        let mut checked = 0;
        for path in paths {
            let t = Trace::load(&path).unwrap();
            if !has_voices(&t) {
                continue;
            }
            for (d, s) in compare_demos(&t, &exe, &install.join("DATA")).unwrap() {
                let r = &s.report;
                eprintln!(
                    "{}: {:?} demo, stage {}: {} of {} starts on the original's row",
                    path.display(),
                    d.kind,
                    d.stage,
                    r.matched,
                    r.starts
                );
                assert!(
                    r.missing.is_empty() && r.extra.is_empty() && r.displaced.is_empty(),
                    "{} rows {}..: run trace-sound --demo on it",
                    path.display(),
                    d.first
                );
                checked += 1;
            }
        }
        eprintln!("{checked} demos with voices");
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
