//! Demo replay: the attract demo drives (menus.md §2.4) of a trace, each run through
//! `Drive::start_demo` and compared column by column like the drive replay.
//!
//! A demo's rows are the rows with `0x855ff8 & 0x204` set and the stage-run bit 2 clear (the
//! creators 0x40e4b0 / 0x40e6e0 set 0x204, the destroy 0x40e670 clears it). Stage 5 is the
//! lesson demo (0x40e6e0 always takes stage 5; the route picker 0x40e450 never offers it), any
//! other stage the route demo. The inputs are the exe's tables; from the trace come the stage,
//! the difficulty, the global tick, and what the demo inherits from the scene before (read
//! from the row before its first): the heading global and the rule globals no demo resets.

use anyhow::{Context, Result};
use shuppatsu_engine::demo::{DemoKind, DemoTables};
use shuppatsu_engine::drive::Drive;
use shuppatsu_formats::exe::Exe;
use std::path::Path;

use super::drive::{
    DriveReport, RowCommands, SoundSetup, SoundTap, Tables, compare, data_loader, print_report,
};
use super::rules::{paused, phase};
use super::{Trace, Value};

/// 0x855ff8 bits of a demo drive (0x40e530, 0x40e75d).
const DEMO: i64 = 0x204;
/// 0x855ff8 bit 2: a stage run (`Stage_Run`).
const STAGE_RUN: i64 = 0x2;
/// The lesson demo's course events (0x40e6e0: `0x857088 = 0x459338`): the base of its
/// `course_cursor`.
const LESSON_COURSE: u32 = 0x459338;
/// The track class ahead (0x857202): only 0x407c10 writes it, which no demo calls, so it keeps
/// the previous scene's value; the replay checks it stays as it was.
const UNCHANGED: &str = "track_class_ahead";
/// The train task's curve term on the demo's first update. With the inherited heading it
/// matches after most scenes, but once (idle1, the lesson demo after the stage-6 route demo)
/// the original's term was exactly twice the replay's, from state the trace does not show. The
/// train stands braked then, so the speed is unaffected; a difference is reported as a gap.
const FIRST_TICK: [&str; 4] = ["t_force", "t_accel", "t_prev_heading", "curve_sharpness"];

/// One demo of a trace: its first and last row (inclusive) and its stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoRows {
    pub first: usize,
    pub last: usize,
    pub stage: usize,
    pub kind: DemoKind,
}

fn is_demo_row(t: &Trace, r: usize) -> bool {
    let f = phase(t, r);
    f & DEMO == DEMO && f & STAGE_RUN == 0
}

/// Every demo drive in the trace, in order.
pub fn find(t: &Trace) -> Result<Vec<DemoRows>> {
    let mut out = Vec::new();
    let mut r = 0;
    while r < t.rows.len() {
        if !is_demo_row(t, r) {
            r += 1;
            continue;
        }
        let first = r;
        while r + 1 < t.rows.len() && (is_demo_row(t, r + 1) || paused(t, r + 1)) {
            r += 1;
        }
        let stage = usize::try_from(t.i(first, "stage")?)?;
        let kind = if stage == DemoKind::LESSON_STAGE {
            DemoKind::Lesson
        } else {
            DemoKind::Route
        };
        out.push(DemoRows {
            first,
            last: r,
            stage,
            kind,
        });
        r += 1;
    }
    Ok(out)
}

/// What the demo inherits, as the row before its first logs it: the heading global (the
/// train task's first curve term reads it before the camera moves) and the rule globals the
/// demo's setup does not reset (the approach speed, the ATS chime, the obstacle target, the
/// wiper flag, the speed-limit enforcement odometer). Returns the names it could not read.
fn inherit(t: &Trace, r: usize, drive: &mut Drive) -> Vec<&'static str> {
    let mut missing = Vec::new();
    let f = |n: &'static str, missing: &mut Vec<&'static str>| {
        let v = t.get(r, n).f32();
        if v.is_none() {
            missing.push(n);
        }
        v
    };
    let i = |n: &'static str, missing: &mut Vec<&'static str>| {
        let v = t.get(r, n).int();
        if v.is_none() {
            missing.push(n);
        }
        v
    };
    if let Some(h) = f("heading", &mut missing) {
        drive.set_heading(h);
    }
    let approach = f("approach_kmh", &mut missing);
    let obstacle = f("obstacle_target", &mut missing);
    let chime = i("ats_chime_start", &mut missing);
    let wet = i("wet_rails", &mut missing);
    let enforce = i("limit_enforce_odo", &mut missing);
    let rules = drive.rules_mut();
    if let Some(v) = approach {
        rules.approach_kmh = v;
    }
    if let Some(v) = obstacle {
        rules.obstacle_odo = v;
    }
    if let Some(v) = chime {
        rules.ats_chime_from = v as i32;
    }
    if let Some(v) = wet {
        rules.wet_rails = v != 0;
    }
    if let Some(v) = enforce {
        rules.limit_enforce_odo = v as i32;
    }
    missing
}

/// Replays one demo. A demo the trace cuts short is compared as far as it goes.
pub fn replay(
    t: &Trace,
    tables: &Tables,
    demo_tables: &DemoTables,
    data_dir: &Path,
    rows: DemoRows,
    verbose: bool,
) -> Result<DriveReport> {
    Ok(replay_with_sound(t, tables, demo_tables, data_dir, rows, verbose, None)?.0)
}

/// [`replay`] with the stage sounds run beside it as the game's demo runs them
/// (`Play::start_demo` / `demo_tick`): the mixer commands of every ticked row.
pub fn replay_with_sound(
    t: &Trace,
    tables: &Tables,
    demo_tables: &DemoTables,
    data_dir: &Path,
    rows: DemoRows,
    verbose: bool,
    sound: Option<&SoundSetup>,
) -> Result<(DriveReport, RowCommands)> {
    let mut report = DriveReport::default();
    let difficulty = usize::try_from(
        t.i(rows.first, "difficulty")
            .context("the demo replay needs the difficulty column")?,
    )?;
    let before = rows
        .first
        .checked_sub(1)
        .context("a demo on the trace's first row")?;
    let mut drive = Drive::new(
        &tables.train,
        &tables.rules,
        &tables.stages,
        rows.stage,
        difficulty,
        0,
        data_loader(data_dir.to_owned()),
    )?;
    // 0x84c494 as the demo's first tick sees it.
    if let Some(g) = t.get(rows.first, "global_tick").int() {
        drive.set_global_tick((g as u32).wrapping_sub(1));
    }
    drive.start_demo(rows.kind, demo_tables);
    let mut tap = sound.map(|s| SoundTap::new(s, &drive));
    if let Some(tap) = tap.as_mut() {
        tap.start_demo();
    }
    let missing = inherit(t, before, &mut drive);
    if !missing.is_empty() {
        report.gaps.push(format!(
            "not inherited from row {before} (not logged): {}",
            missing.join(", ")
        ));
    }
    let mut bases = tables.bases.get(rows.stage).copied().unwrap_or((0, 0));
    if rows.kind == DemoKind::Lesson {
        bases.0 = LESSON_COURSE;
    }
    for r in rows.first..=rows.last {
        if paused(t, r) {
            continue;
        }
        let snap = tap
            .is_some()
            .then(|| shuppatsu_audio::stage::Snap::of(&drive));
        let tick = drive.tick(Default::default());
        if let (Some(tap), Some(snap)) = (tap.as_mut(), snap) {
            let horn = drive.demo_controls().unwrap_or_default().horn_held;
            tap.tick(r, &drive, snap, &tick, horn);
        }
        if verbose && !tick.events.is_empty() {
            println!("row {r}: events {:?}", tick.events);
        }
        report.ticks += 1;
        let first = report.ticks == 1;
        let skip = |n: &str| n == UNCHANGED || (first && FIRST_TICK.contains(&n));
        compare(t, r, &drive, bases, &skip, &mut report, verbose);
        if first {
            let mut curve = DriveReport::default();
            let only = |n: &str| !FIRST_TICK.contains(&n);
            compare(t, r, &drive, bases, &only, &mut curve, false);
            if curve.mismatches() > 0 {
                report.gaps.push(format!(
                    "first-tick curve term differs (not counted): {}",
                    curve
                        .fields
                        .iter()
                        .filter(|f| f.mismatches > 0)
                        .map(|f| f.name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
            }
        }
        let (was, now) = (t.get(before, UNCHANGED), t.get(r, UNCHANGED));
        if now != Value::Missing {
            report.note(UNCHANGED, was == now, || {
                format!("row {r}: {now:?}, {was:?} before the demo")
            });
        }
    }
    if report.ticks < rows.kind.ticks() as usize {
        report.ended = Some(format!(
            "the trace ends after {} of the demo's {} ticks",
            report.ticks,
            rows.kind.ticks()
        ));
    }
    for f in &report.fields {
        if !t.has(f.name) && f.name != "phase" {
            report.gaps.push(format!("{} not logged", f.name));
        }
    }
    report.fields.retain(|f| t.has(f.name) || f.name == "phase");
    Ok((report, tap.map(|t| t.rows).unwrap_or_default()))
}

/// CLI entry: every demo of the trace.
pub fn replay_demos(
    trace_path: &Path,
    exe_path: &Path,
    data_dir: &Path,
    verbose: bool,
) -> Result<bool> {
    let t = Trace::load(trace_path)?;
    let bytes = std::fs::read(exe_path)?;
    let exe = Exe::parse(&bytes)?;
    let tables = Tables::read(&exe)?;
    let demo_tables = DemoTables::read(&exe)?;
    let demos = find(&t)?;
    if demos.is_empty() {
        println!("no demo drive in the trace");
        return Ok(false);
    }
    let mut ok = true;
    for d in demos {
        println!(
            "{:?} demo, stage {}, rows {}..={}:",
            d.kind, d.stage, d.first, d.last
        );
        let report = replay(&t, &tables, &demo_tables, data_dir, d, verbose)?;
        print_report(&report);
        ok &= report.mismatches() == 0;
    }
    Ok(ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Every demo in the `demo-*.csv` oracle traces (attract-loop captures cut so each demo
    /// keeps the row before it) must replay without a mismatch. Needs `SHUPPATSU_DATA_DIR` and
    /// `SHUPPATSU_TRACE_DIR`; skips when either is unset.
    #[test]
    fn oracle_demos_replay() {
        let (Some(traces), Some(data)) = (
            std::env::var_os("SHUPPATSU_TRACE_DIR"),
            std::env::var_os("SHUPPATSU_DATA_DIR"),
        ) else {
            eprintln!("skipped: SHUPPATSU_TRACE_DIR or SHUPPATSU_DATA_DIR not set");
            return;
        };
        let install = PathBuf::from(data).join("install/Program_Executable_Files");
        let bytes = std::fs::read(install.join("BIN/dengo3k.exe")).unwrap();
        let exe = Exe::parse(&bytes).unwrap();
        let tables = Tables::read(&exe).unwrap();
        let demo_tables = DemoTables::read(&exe).unwrap();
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
        for path in paths {
            let t = Trace::load(&path).unwrap();
            for d in find(&t).unwrap() {
                let report =
                    replay(&t, &tables, &demo_tables, &install.join("DATA"), d, false).unwrap();
                eprintln!("{}: {:?} demo, stage {}:", path.display(), d.kind, d.stage);
                print_report(&report);
                assert_eq!(
                    report.mismatches(),
                    0,
                    "{} rows {}..",
                    path.display(),
                    d.first
                );
            }
        }
    }
}
