//! Rules replay: drives `shuppatsu_engine::rules` from an oracle trace and compares the rule globals.
//!
//! Alignment (physics.md §8): a row is written at the end of `Task_Tick`, before that tick's
//! input poll. For the tick that produced row k the rules therefore saw
//! * the notches and buttons of row k (latched at the end of the previous tick);
//! * the speed, odometer and track position of row k−1 (the physics and camera of tick k run
//!   after the rules), so the distance to the stop is `row[k−1].units_to_stop × 10`.
//!
//! Row k holds the rule globals after the rules, the clock step and the HUD transfer.
//!
//! A replay *stretch* starts at the first row of a pre-departure wait (`0x855ff8 & 0x800`),
//! where the original has just built the segment's signals (0x40b970). The engine is set up from
//! that row's logged globals and stepped until it reaches the station (or game over). The
//! remaining-time transfer phase (HUD task counter, not logged) is inferred from the first
//! visible transfer in the stretch.
//!
//! Inputs the engine needs that a trace may lack (reported as gaps): `buttons_held` /
//! `buttons_pressed` (horn and ATS confirm; assumed released), `track_class_ahead` (tunnel test
//! for wet rails), `units_to_stop` (falls back to the previous row's `dist_to_stop`).

use anyhow::{Context, Result, bail};
use shuppatsu_engine::physics::TrainTables;
use shuppatsu_engine::rules::{Phase, RuleTables, Rules, TickInput, TrainReadout};
use shuppatsu_formats::exe::Exe;
use shuppatsu_formats::stages::{Stage, StageTables};
use std::path::Path;

use super::{NotchTiming, Trace};

const DRIVING: i64 = 0x200;
const PRE_DEPARTURE: i64 = 0x800;
/// Set by time over (0x4085b7) while the train coasts to a stop.
const COAST: i64 = 0x10;
/// Both coast flags (game over `0x10`, end-of-stage coast `0x400`).
const COAST_FLAGS: i64 = 0x410;
/// Active-low button bits (input.md §6).
const HORN: i64 = 0x100;
const CONFIRM: i64 = 0x10_0000;
/// Course / limit event list pointer tables (routes.md §8) and record size.
const COURSE_LISTS: u32 = 0x485800;
const LIMIT_LISTS: u32 = 0x485850;
const EVENT_SIZE: i64 = 12;

/// Mismatch bookkeeping for one compared field.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldReport {
    pub name: &'static str,
    pub compared: usize,
    pub mismatches: usize,
    pub first: Option<String>,
}

/// Result of a rules replay.
#[derive(Debug, Default)]
pub struct RulesReport {
    pub stretches: usize,
    pub ticks: usize,
    pub fields: Vec<FieldReport>,
    /// Inputs or fields the trace does not have.
    pub gaps: Vec<String>,
}

impl RulesReport {
    pub fn mismatches(&self) -> usize {
        self.fields.iter().map(|f| f.mismatches).sum()
    }

    fn note(&mut self, name: &'static str, ok: bool, detail: impl FnOnce() -> String) {
        let i = match self.fields.iter().position(|f| f.name == name) {
            Some(i) => i,
            None => {
                self.fields.push(FieldReport {
                    name,
                    compared: 0,
                    mismatches: 0,
                    first: None,
                });
                self.fields.len() - 1
            }
        };
        let f = &mut self.fields[i];
        f.compared += 1;
        if !ok {
            f.mismatches += 1;
            if f.first.is_none() {
                f.first = Some(detail());
            }
        }
    }

    fn gap(&mut self, what: &str) {
        if !self.gaps.iter().any(|g| g == what) {
            self.gaps.push(what.to_owned());
        }
    }
}

/// Engine value of a compared field.
#[derive(Debug, Clone, Copy)]
pub(super) enum Out {
    Int(i64),
    Float(f32),
}

/// Start addresses of each stage's course and limit lists, to turn logged cursors into indices.
pub type ListBases = Vec<(u32, u32)>;

pub(super) fn engine_fields(r: &Rules, bases: (u32, u32)) -> Vec<(&'static str, Out)> {
    use Out::{Float as F, Int as I};
    let b = |v: bool| I(i64::from(v));
    let (course, limits) = r.event_cursors();
    let mut fields = vec![
        ("remaining_time", I(r.remaining_s.into())),
        ("pending_time", I(r.pending_s.into())),
        ("stage_clock", I(r.clock.into())),
        ("sched_arrival", I(r.scheduled.into())),
        ("clock_skew", I(r.clock_skew.into())),
        ("station_index", I(r.station as i64)),
        ("dist_to_stop_r", I(r.dist_round_m.into())),
        (
            "course_cursor",
            I(i64::from(bases.0) + course as i64 * EVENT_SIZE),
        ),
        (
            "limit_cursor",
            I(i64::from(bases.1) + limits as i64 * EVENT_SIZE),
        ),
        ("block_index", I(r.block as i64)),
        ("block_initial", I(r.block_count as i64)),
        ("aspect", I(r.aspect.into())),
        ("signal_limit", F(r.signal_limit_mps)),
        ("signal_enforce", I(r.signal_state.into())),
        ("signal_enforce_odo", I(r.signal_enforce_odo.into())),
        ("restricted_left", I(r.restricted_blocks.into())),
        ("repeater_offset", I(r.repeater_m.into())),
        ("signal_display", I(r.signal_variant.into())),
        ("speed_limit", F(r.limit_mps)),
        ("limit_state", I(r.limit_state.into())),
        ("limit_enforce_odo", I(r.limit_enforce_odo.into())),
        ("ats_state", I(r.ats.into())),
        ("ats_ticks", I(r.ats_ticks.into())),
        ("ats_chime_start", I(r.ats_chime_from.into())),
        ("horn_state", I(r.horn_state.into())),
        ("horn_deadline", I(r.horn_deadline.into())),
        ("no_power_state", I(r.coasting.into())),
        ("early_acc", I(r.early_ticks.into())),
        ("target_stops", b(r.target_stops)),
        ("final_station", b(r.final_station)),
        ("approach_state", I(r.approach.into())),
        ("approach_kmh", F(r.approach_kmh)),
        ("eb_ticks", I(r.eb_ticks.into())),
        ("eb_count", I(r.eb_count.into())),
        ("eb_ticks_approach", I(r.eb_approach_ticks.into())),
        ("repower", I(r.repowered.into())),
        ("excuse", I(r.repower_excused.into())),
        ("stopped_ticks", I(r.stopped_ticks.into())),
        ("forced_stop", b(r.forced_stop)),
        ("obstacle_state", I(r.obstacle.into())),
        ("obstacle_armed", b(r.obstacle_armed)),
        ("obstacle_used", b(r.obstacle_used)),
        ("obstacle_target", F(r.obstacle_odo)),
        ("derail_kmh", F(r.derail_kmh)),
        ("weather_on", I(r.weather_flag.into())),
        ("weather_level", I(r.weather_level.into())),
        ("weather_ticks", I(r.weather_ticks.into())),
        ("wet_rails", b(r.wet_rails)),
        ("last_lateness", I(r.late_s.into())),
        ("stop_streak", I(r.stop_streak.into())),
        ("pass_streak", I(r.pass_streak.into())),
        ("stop_error_sum", F(r.stop_error_sum)),
        ("stop_count", I(r.stops.into())),
        ("continues", I(r.continues.into())),
        ("stat0", I(r.stats_total[0].into())),
        ("stat1", I(r.stats_total[1].into())),
        ("stat2", I(r.stats_total[2].into())),
        ("stat3", I(r.stats_total[3].into())),
        ("stat4", I(r.stats_total[4].into())),
        ("stat5", I(r.stats_total[5].into())),
        ("stat6", I(r.stats_total[6].into())),
        ("stat7", I(r.stats_total[7].into())),
        ("stat8", I(r.stats_total[8].into())),
        ("stat9", I(r.stats_total[9].into())),
        ("stat10", I(r.stats_total[10].into())),
        ("stat11", I(r.stats_total[11].into())),
    ];
    // The departure task (0x413370, list 3): compared while it counts down the wait. After the
    // wait the original's task counts on until the train moves; the engine's stops.
    if r.phase == Phase::PreDeparture && !r.departure_done {
        fields.extend([
            ("dep_counter", I(r.departure_counter.into())),
            ("dep_freeze", I(r.departure_freeze.into())),
            ("dep_released", I(r.departure_released.into())),
        ]);
    }
    fields
}

/// Columns a trace must have for a rules replay.
const REQUIRED: [&str; 7] = [
    "phase_flags",
    "stage",
    "difficulty",
    "station_index",
    "remaining_time",
    "pending_time",
    "stage_clock",
];

/// Whether a trace carries the rules schema.
pub fn has_rules_columns(t: &Trace) -> bool {
    REQUIRED.iter().all(|c| t.has(c))
}

/// Reads the per-stage list bases from the exe.
pub fn list_bases(exe: &Exe<'_>, stages: usize) -> Result<ListBases> {
    (0..stages as u32)
        .map(|s| {
            Ok((
                exe.u32_at(COURSE_LISTS + 4 * s)?,
                exe.u32_at(LIMIT_LISTS + 4 * s)?,
            ))
        })
        .collect()
}

/// CLI entry: replays the rules over a trace file and prints the report.
pub fn replay_rules(trace_path: &Path, exe_path: &Path, verbose: bool) -> Result<bool> {
    let t = Trace::load(trace_path)?;
    if !has_rules_columns(&t) {
        bail!("trace has no rules columns (needs oracle/rules.schema or full.schema)");
    }
    let bytes = std::fs::read(exe_path)?;
    let exe = Exe::parse(&bytes)?;
    let tables = RuleTables::read(&exe)?;
    let stages = StageTables::read(&exe)?;
    let bases = list_bases(&exe, stages.stages.len())?;
    let train = TrainTables::read(&exe)?;
    let report = replay(&t, &tables, Some(&train), &stages.stages, &bases, verbose)?;
    print_report(&report);
    Ok(report.mismatches() == 0)
}

pub fn print_report(report: &RulesReport) {
    println!(
        "rules: {} stretches, {} ticks, {} mismatching values",
        report.stretches,
        report.ticks,
        report.mismatches()
    );
    for f in &report.fields {
        if f.mismatches > 0 {
            println!(
                "  {:<20} {:>7} / {:<7} differ; first: {}",
                f.name,
                f.mismatches,
                f.compared,
                f.first.as_deref().unwrap_or("")
            );
        }
    }
    let exact: Vec<_> = report
        .fields
        .iter()
        .filter(|f| f.mismatches == 0)
        .map(|f| {
            if f.name.starts_with("result.") {
                format!("{}({})", f.name, f.compared)
            } else {
                f.name.to_owned()
            }
        })
        .collect();
    println!("  exact: {}", exact.join(" "));
    for g in &report.gaps {
        println!("  gap: {g}");
    }
}

/// Paused rows repeat the global tick (only the render list runs); the rules don't step.
///
/// Traces with `game_flags` (0x855ffc) come from the hook that writes one row per unpaused
/// `Task_Tick`; there a repeated tick is replay playback winding the counter back (input.md
/// §7), and a pause is bit 4.
pub(super) fn paused(t: &Trace, r: usize) -> bool {
    if t.has("game_flags") {
        return t.get(r, "game_flags").int().is_some_and(|f| f & 4 != 0);
    }
    r > 0 && t.has("global_tick") && t.get(r, "global_tick") == t.get(r - 1, "global_tick")
}

/// `0x84c494` as the tick of row `r` sees it: one less than the row's. That is the previous
/// row's, except where replay playback (自動運転) wrote a stored tick: at a segment start, a
/// passed station or an event out of step (input.md §7).
pub(super) fn tick_before(t: &Trace, r: usize) -> Option<u32> {
    t.get(r, "global_tick")
        .int()
        .map(|g| (g as u32).wrapping_sub(1))
}

pub(super) fn phase(t: &Trace, r: usize) -> i64 {
    t.get(r, "phase_flags").int().unwrap_or(0)
}

fn int_or(t: &Trace, r: usize, name: &str, default: i64) -> i64 {
    t.get(r, name).int().unwrap_or(default)
}

/// Replays every stretch of `t`.
pub fn replay(
    t: &Trace,
    tables: &RuleTables,
    train: Option<&TrainTables>,
    stages: &[Stage],
    bases: &[(u32, u32)],
    verbose: bool,
) -> Result<RulesReport> {
    let mut report = RulesReport::default();
    for (col, gap) in [
        (
            "buttons_held",
            "buttons_held not logged: horn assumed released",
        ),
        (
            "buttons_pressed",
            "buttons_pressed not logged: horn/ATS confirm presses assumed absent",
        ),
        (
            "track_class_ahead",
            "track_class_ahead not logged: never in a tunnel",
        ),
        (
            "units_to_stop",
            "units_to_stop not logged: distance input from the previous row's dist_to_stop",
        ),
    ] {
        if !t.has(col) {
            report.gap(gap);
        }
    }
    // HUD counter of the last stretch start (row, value), carried to stretches without a transfer.
    let mut hud_carry = None;
    // Marks of the stations before the stretch (stage, marks): stage 10's ending reads them.
    let mut marks_carry: Option<(usize, Vec<u8>)> = None;
    let mut r = 0;
    while r < t.rows.len() {
        let starts =
            phase(t, r) & PRE_DEPARTURE != 0 && (r == 0 || phase(t, r - 1) & PRE_DEPARTURE == 0);
        if !starts {
            r += 1;
            continue;
        }
        let cx = Ctx {
            tables,
            train,
            stages,
            bases,
            verbose,
        };
        let (next, arrived) =
            replay_stretch(t, &cx, r, &mut hud_carry, &mut marks_carry, &mut report)?;
        r = next;
        if let Some(mut done) = arrived {
            check_result(t, r, &mut done, &mut report);
        }
    }
    for f in &report.fields {
        if !t.has(f.name) && f.name != "phase" && !f.name.starts_with("result.") {
            report.gaps.push(format!("{} not logged", f.name));
        }
    }
    report
        .fields
        .retain(|f| t.has(f.name) || f.name == "phase" || f.name.starts_with("result."));
    Ok(report)
}

/// Sets up the engine from row `s` (first pre-departure row) and steps it. Returns the next row.
/// Read-only inputs of a replay.
struct Ctx<'a> {
    tables: &'a RuleTables,
    train: Option<&'a TrainTables>,
    stages: &'a [Stage],
    bases: &'a [(u32, u32)],
    verbose: bool,
}

/// Returns the next row and, if the engine reached the station, the engine (for the result check).
fn replay_stretch(
    t: &Trace,
    cx: &Ctx<'_>,
    s: usize,
    hud_carry: &mut Option<(usize, u32)>,
    marks_carry: &mut Option<(usize, Vec<u8>)>,
    report: &mut RulesReport,
) -> Result<(usize, Option<Rules>)> {
    let Ctx {
        tables,
        train,
        stages,
        bases,
        verbose,
    } = *cx;
    let stage = usize::try_from(t.i(s, "stage")?).context("stage")?;
    let difficulty = usize::try_from(t.i(s, "difficulty")?).context("difficulty")?;
    let station = usize::try_from(t.i(s, "station_index")?).context("station")?;
    let data = stages.get(stage).context("stage out of range")?;
    let base = bases.get(stage).copied().unwrap_or((0, 0));
    let Ok(mut e) = Rules::new(tables, data, stage, difficulty, station) else {
        return Ok((s + 1, None)); // e.g. the final station: nothing to drive
    };
    sync_from_row(&mut e, t, s, base);
    if let Some((st, m)) = marks_carry.as_ref()
        && *st == stage
    {
        for (i, &v) in m.iter().enumerate().take(station) {
            if let Some(x) = e.marks.get_mut(i) {
                *x = v;
            }
        }
    }
    // The HUD counter steps once per unpaused row since the stage load, across stretches.
    let hud = hud_phase(t, s)
        .or_else(|| {
            hud_carry.map(|(row, c)| {
                let rows = (row + 1..=s).filter(|&k| !paused(t, k)).count();
                (c + (rows % 3) as u32) % 3
            })
        })
        .unwrap_or(0);
    *hud_carry = Some((s, hud));
    e.hud_counter = hud;
    report.stretches += 1;
    compare(t, s, &e, base, report, verbose);

    let lag = t.notch_timing() == NotchTiming::NextRow;
    let mut prev = s;
    let mut r = s + 1;
    while r < t.rows.len() {
        if paused(t, r) {
            r += 1;
            continue;
        }
        if matches!(e.phase, Phase::Arrived | Phase::GameOver | Phase::Cleared) {
            *marks_carry = Some((stage, e.marks.clone()));
            let arrived = (e.phase == Phase::Arrived).then_some(e);
            return Ok((r, arrived));
        }
        let input = tick_input(t, prev, r, lag, report);
        let flags = phase(t, r);
        // `0x84c494` as the loop body sees it (the station-based weather starts test it).
        e.global_tick = tick_before(t, r);
        let mut out = e.step(&input);
        let readout = train_readout(t, r, train);
        if readout.is_none() {
            report.gap("physics readout columns missing: ride-comfort statistics skipped");
        }
        // `input_force_notches(0, 9)` in this tick's rules: the train task reads N / EB.
        if out.force_notches {
            e.force_input_notches();
        }
        e.end_tick(&mut out, readout.as_ref());
        report.ticks += 1;
        let engine_waiting = e.phase == Phase::PreDeparture && !e.departure_done;
        if engine_waiting != (flags & PRE_DEPARTURE != 0) {
            report.note("phase", false, || {
                format!("row {r}: pre-departure wait engine {engine_waiting}, original {flags:#x}")
            });
        }
        // The arrival and recovery sequences clear 0x200 inside the same iteration, and time
        // over sets 0x10 (phase 0x210 while the train coasts); a still-driving engine against
        // such a row is a divergence.
        if e.phase == Phase::Driving && (flags & DRIVING == 0 || flags & COAST != 0) {
            report.note("phase", false, || {
                format!(
                    "row {r}: original left the driving loop ({flags:#x}), engine still driving"
                )
            });
            return Ok((r, None));
        }
        compare(t, r, &e, base, report, verbose);
        prev = r;
        r += 1;
    }
    Ok((r, None))
}

/// The train task's outputs for row `r` (physics columns of the same row).
fn train_readout(t: &Trace, r: usize, train: Option<&TrainTables>) -> Option<TrainReadout> {
    let spec = train?
        .specs
        .get(usize::try_from(t.get(r, "train_type").int()?).ok()?)?;
    Some(TrainReadout {
        speed_after: t.get(r, "speed").f32()?,
        decel_prev_tick: t.get(r, "speed_lost").f32()?,
        brake_decel: t.get(r, "brake_decel").f32()?,
        brake_delta: i32::try_from(t.get(r, "brake_delta").int()?).ok()?,
        brake_applied: i32::try_from(t.get(r, "t_last_brake").int()?).ok()?,
        jolt_limit: spec.jolt_limit,
        top_speed_kmh: spec.max_speed_kmh(),
        coasting: t.get(r, "phase_flags").int()? & COAST_FLAGS != 0,
    })
}

/// Station result screen (0x413d90 + task 0x413f30): the engine's `finish_station` against the
/// first row after the result screen (`0x855ff8 & 0x40` set, then clear again), i.e. after the
/// deductions and before 0x40d340 moves on.
fn check_result(t: &Trace, from: usize, e: &mut Rules, report: &mut RulesReport) {
    const RESULT: i64 = 0x40;
    let Some(shown) = (from..t.rows.len()).find(|&r| phase(t, r) & RESULT != 0) else {
        return;
    };
    let Some(s) = (shown..t.rows.len()).find(|&r| phase(t, r) & RESULT == 0) else {
        return;
    };
    e.finish_station();
    const STATS: [&str; 12] = [
        "stat0", "stat1", "stat2", "stat3", "stat4", "stat5", "stat6", "stat7", "stat8", "stat9",
        "stat10", "stat11",
    ];
    const NAMES: [&str; 12] = [
        "result.stat0",
        "result.stat1",
        "result.stat2",
        "result.stat3",
        "result.stat4",
        "result.stat5",
        "result.stat6",
        "result.stat7",
        "result.stat8",
        "result.stat9",
        "result.stat10",
        "result.stat11",
    ];
    let mut ints: Vec<(&'static str, &str, i64)> = vec![
        (
            "result.remaining_time",
            "remaining_time",
            e.remaining_s.into(),
        ),
        ("result.stop_streak", "stop_streak", e.stop_streak.into()),
        ("result.stop_count", "stop_count", e.stops.into()),
        ("result.continues", "continues", e.continues.into()),
    ];
    for k in 0..12 {
        ints.push((NAMES[k], STATS[k], e.stats_total[k].into()));
    }
    for (name, col, mine) in ints {
        if let Some(theirs) = t.get(s, col).int() {
            report.note(name, mine == theirs, || {
                format!("row {s}: engine {mine} vs original {theirs}")
            });
        }
    }
    if let Some(theirs) = t.get(s, "stop_error_sum").f32() {
        let mine = e.stop_error_sum;
        report.note(
            "result.stop_error_sum",
            mine.to_bits() == theirs.to_bits(),
            || format!("row {s}: engine {mine} vs original {theirs}"),
        );
    }
}

/// The engine state at a segment start, from the logged globals.
fn sync_from_row(e: &mut Rules, t: &Trace, r: usize, base: (u32, u32)) {
    let i = |n: &str| t.get(r, n).int();
    let f = |n: &str| t.get(r, n).f32();
    if let Some(v) = i("stage_clock") {
        e.clock = v as i32;
    }
    if let Some(v) = i("sched_arrival") {
        e.scheduled = v as i32;
    }
    if let Some(v) = i("remaining_time") {
        e.remaining_s = v as i32;
    }
    if let Some(v) = i("pending_time") {
        e.pending_s = v as i32;
    }
    if let Some(v) = i("clock_skew") {
        e.clock_skew = v as i32;
    }
    if let Some(v) = i("early_acc") {
        e.early_ticks = v as i32;
    }
    if let Some(v) = f("speed_limit") {
        e.limit_mps = v;
    }
    if let Some(v) = i("limit_state") {
        e.limit_state = v as i32;
    }
    if let Some(v) = i("limit_enforce_odo") {
        e.limit_enforce_odo = v as i32;
    }
    if let Some(v) = i("signal_display") {
        e.signal_variant = v as i16;
    }
    if let Some(v) = i("weather_ticks") {
        e.weather_ticks = v as i16;
    }
    if let Some(v) = i("weather_level") {
        e.weather_level = v as i32;
    }
    if let Some(v) = i("weather_on") {
        e.sync_weather(v as i16);
    }
    if let Some(v) = i("wet_rails") {
        e.wet_rails = v != 0;
    }
    if let Some(v) = i("stop_streak") {
        e.stop_streak = v as i32;
    }
    if let Some(v) = i("pass_streak") {
        e.pass_streak = v as i32;
    }
    if let Some(v) = f("stop_error_sum") {
        e.stop_error_sum = v;
    }
    if let Some(v) = i("stop_count") {
        e.stops = v as i32;
    }
    if let Some(v) = i("continues") {
        e.continues = v as i32;
    }
    // Decided at the last stop, not by the timetable alone (stage 10's run past station 7
    // depends on the marks).
    if let Some(v) = i("final_station") {
        e.final_station = v != 0;
    }
    if let Some(v) = i("obstacle_used") {
        e.obstacle_used = v != 0;
    }
    // Armed by the segment's signal build (0x40b970), which ran before this row's early time.
    if let Some(v) = i("obstacle_armed") {
        e.obstacle_armed = v != 0;
    }
    // `0x856dac` keeps the last obstacle's target for the rest of the stage.
    if let Some(v) = f("obstacle_target") {
        e.obstacle_odo = v;
    }
    if let Some(v) = f("odometer") {
        e.odometer_m = v;
    }
    if let Some(v) = i("t_last_power") {
        e.prev_power = v as i32;
    }
    if let Some(v) = i("t_last_brake") {
        e.prev_brake = v as i32;
    }
    for (k, total) in e.stats_total.iter_mut().enumerate() {
        if let Some(v) = t.get(r, &format!("stat{k}")).int() {
            *total = v as i32;
        }
    }
    let idx = |ptr: Option<i64>, base: u32| {
        ptr.and_then(|p| usize::try_from((p - i64::from(base)) / EVENT_SIZE).ok())
    };
    let (c, l) = e.event_cursors();
    let course = idx(i("course_cursor"), base.0).unwrap_or(c);
    let limits = idx(i("limit_cursor"), base.1).unwrap_or(l);
    e.set_event_cursors(course, limits);
    // 0x40cf40 cleared the aspect before 0x40b970 built this segment's signals.
    e.aspect = 0;
    e.rebuild_signals();
    e.phase = Phase::PreDeparture;
    // State the setup tick (row r itself: 0x40dad0 priming, one `Task_Tick`) already changed.
    let set_i32 = |v: &mut i32, n: &str| {
        if let Some(x) = i(n) {
            *v = x as i32;
        }
    };
    set_i32(&mut e.dist_round_m, "dist_to_stop_r");
    set_i32(&mut e.eb_count, "eb_count");
    set_i32(&mut e.eb_ticks, "eb_ticks");
    set_i32(&mut e.eb_approach_ticks, "eb_ticks_approach");
    set_i32(&mut e.ats_chime_from, "ats_chime_start");
    set_i32(&mut e.ats_ticks, "ats_ticks");
    set_i32(&mut e.stopped_ticks, "stopped_ticks");
    set_i32(&mut e.late_s, "last_lateness");
    if let Some(v) = f("dist_to_stop") {
        e.dist_m = v;
    }
    // 0x856d8c is never reset (0x40cf40 clears 0x856d88): it carries the last approach speed.
    if let Some(v) = f("approach_kmh") {
        e.approach_kmh = v;
    }
    if let Some(v) = i("ats_state") {
        e.ats = v as i16;
    }
    // The departure task ran once (counter 0) in the setup tick.
    e.departure_counter = 1;
}

/// HUD transfer phase: the first tick in the stretch whose row shows a ±1 s transfer had the HUD
/// counter at 2 (mod 3); the counter steps once per unpaused row. `None` without a transfer.
fn hud_phase(t: &Trace, s: usize) -> Option<u32> {
    let mut n = 0u32;
    let mut prev = s;
    for r in s + 1..t.rows.len() {
        if paused(t, r) {
            continue;
        }
        if phase(t, r) & PRE_DEPARTURE != 0 && phase(t, r - 1) & PRE_DEPARTURE == 0 {
            break; // next segment
        }
        n += 1;
        let rem = |k| t.get(k, "remaining_time").int();
        let pend = t.get(prev, "pending_time").int().unwrap_or(0);
        if let (Some(a), Some(b)) = (rem(prev), rem(r)) {
            let d = b - a;
            if (d == 1 && pend > 0) || (d == -1 && pend < 0) {
                // Counter before this (n-th) tick ≡ 2: start = 2 − (n − 1).
                return Some((2 + 3 * 1000 - (n - 1) % 3) % 3);
            }
        }
        prev = r;
    }
    None
}

/// The inputs of the tick logged in row `r` (`prev`: the previous unpaused row). With `lag`
/// ([`NotchTiming::NextRow`]) the notches come from `prev`.
fn tick_input(t: &Trace, prev: usize, r: usize, lag: bool, report: &mut RulesReport) -> TickInput {
    let notches = if lag { prev } else { r };
    let f = |k: usize, n: &str| t.get(k, n).f32().unwrap_or(0.0);
    let dist = match t.get(prev, "units_to_stop").f32() {
        // 0x40dad0: fld units; fmul 10.0 (double); fiadd 0; fst.
        Some(u) => (f64::from(u) * 10.0) as f32,
        None => f(prev, "dist_to_stop"),
    };
    let held = t.get(r, "buttons_held").int();
    let pressed = t.get(r, "buttons_pressed").int();
    let mut input = TickInput {
        speed_mps: f(prev, "speed"),
        dist_to_stop_m: dist,
        dist_to_following_stop_m: f(r, "dist_to_stop"),
        odometer_m: f(prev, "odometer"),
        power: int_or(t, notches, "power_notch", 0) as i32,
        brake: int_or(t, notches, "brake_notch", 0) as i32,
        in_tunnel: int_or(t, r, "track_class_ahead", 0) == 3,
        ..TickInput::default()
    };
    // Active-low words: a clear bit means pressed.
    input.buttons.horn_held = held.is_some_and(|w| w & HORN == 0);
    input.buttons.horn_pressed = pressed.is_some_and(|w| w & HORN == 0);
    input.buttons.confirm_pressed = pressed.is_some_and(|w| w & CONFIRM == 0);
    if !t.has("speed") {
        report.gap("speed not logged");
    }
    input
}

fn compare(
    t: &Trace,
    r: usize,
    e: &Rules,
    base: (u32, u32),
    report: &mut RulesReport,
    verbose: bool,
) {
    for (name, mine) in engine_fields(e, base) {
        let mut theirs = t.get(r, name);
        // 0x857094 and 0x856fa8 are i16s; the next shorts (0x857096, turnout flag of 0x407c10;
        // 0x856faa) share the dword when a schema logs them as i32.
        if matches!(name, "pass_streak" | "weather_ticks")
            && let super::Value::Int(v) = theirs
        {
            theirs = super::Value::Int(i64::from(v as u16 as i16));
        }
        let (ok, shown) = match (mine, theirs) {
            (_, super::Value::Missing) => continue,
            (Out::Int(m), v) => match v.int() {
                Some(o) => (m == o, format!("engine {m} vs original {o}")),
                None => continue,
            },
            (Out::Float(m), v) => match v.f32() {
                Some(o) => (
                    m.to_bits() == o.to_bits(),
                    format!(
                        "engine {m} ({:08x}) vs original {o} ({:08x})",
                        m.to_bits(),
                        o.to_bits()
                    ),
                ),
                None => continue,
            },
        };
        if !ok && verbose {
            println!("row {r}: {name} {shown}");
        }
        report.note(name, ok, || format!("row {r}: {shown}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shuppatsu_engine::rules::{DiffTable, ScriptedSignal};
    use shuppatsu_formats::stages::{
        CourseEvent, DIFFICULTY_COUNT, STAGE_COUNT, StageSegment, TimetableRow,
    };
    use std::fmt::Write as _;

    fn diff(v: i16) -> DiffTable {
        DiffTable([[v; DIFFICULTY_COUNT]; STAGE_COUNT])
    }

    fn tables() -> RuleTables {
        RuleTables {
            limit_margin_kmh: diff(5),
            stop_tolerance_m: diff(2),
            start_time_s: diff(150),
            late_drain_s: diff(1),
            limit_overspeed_s: diff(10),
            emergency_brake_s: diff(5),
            obstacle_clear_s: diff(10),
            obstacle_hit_s: diff(10),
            signal_overspeed_min_s: diff(-1),
            signal_overspeed_cap_s: diff(15),
            false_start_s: diff(2),
            stopped_between_s: diff(5),
            horn_missed_s: diff(5),
            repower_s: diff(10),
            overrun_factor: diff(1),
            horn_bonus_s: diff(3),
            exact_stop_bonus_s: diff(10),
            on_time_stop_bonus_s: diff(5),
            clean_stop_bonus_s: diff(3),
            on_time_pass_bonus_s: diff(5),
            coasting_bonus_s: diff(5),
            limit_notice_m: diff(300),
            weather_min_time_s: diff(0),
            early_ticks: std::array::from_fn(|i| diff(240 + 60 * i as i16)),
            block_length_m: [330; STAGE_COUNT],
            weather_station: [99; STAGE_COUNT],
            bonus: shuppatsu_engine::bonus::BonusTables {
                stations: vec![99; STAGE_COUNT],
                keys: [[0.0; 7]; 5],
            },
            weather_ticks: [9000; STAGE_COUNT],
            stage_kind: [3; STAGE_COUNT],
            aspect_patterns: [[1, 2, 4, 4, 4]; 8],
            scripted_patterns: [[1, 4, 4, 4, 4]; 2],
            scripted_signals: Vec::<ScriptedSignal>::new(),
            signal_speed_kmh: [70.0, 45.0, 25.0],
            signal_sets: [[0, 1]; STAGE_COUNT],
            advice_kmh: [[0; 10]; STAGE_COUNT],
        }
    }

    fn stage() -> Stage {
        let row = |time_ticks, position_m, to_next_m| TimetableRow {
            time_ticks,
            position_m,
            to_next_m,
            stops: 1,
            params: [0, 300, 150, 0, -999],
        };
        // Scheduled tightly so the run is late and the lateness drain moves time.
        let tt = vec![
            row(1_000_000, 0, 1500),
            row(1_000_000 + 0x2b2 + 1800, 1500, 0),
        ];
        Stage {
            area: 1,
            train_sets: Vec::new(),
            segments: vec![StageSegment {
                com: 1,
                first_station: 0,
            }],
            track_sounds: [0; 32],
            timetables: std::array::from_fn(|_| tt.clone()),
            station_names: vec!["A".into(), "B".into()],
            course_events: Vec::new(),
            limit_events: vec![CourseEvent {
                station: 0,
                distance_m: 1200,
                kind: 4,
                args: [40, 0, -1],
            }],
            traffic_events: Vec::new(),
        }
    }

    const COLUMNS: &str = "global_tick,phase_flags,stage,difficulty,station_index,remaining_time,\
pending_time,stage_clock,sched_arrival,speed,odometer,units_to_stop,dist_to_stop,power_notch,\
brake_notch,buttons_held,buttons_pressed,aspect,speed_limit,limit_state,limit_cursor,ats_state,\
approach_state,stop_count,stop_error_sum,block_index,stat5";

    fn float(v: f32) -> String {
        format!("{v}:{:08x}", v.to_bits())
    }

    /// Writes a trace the way the hook would, from the engine itself plus a toy train: the
    /// rules of tick k see row k−1's speed/position and row k's notches.
    fn synthetic_trace() -> String {
        let mut e = Rules::new(&tables(), &stage(), 3, 1, 0).unwrap();
        // The segment setup builds the signals (0x40b970).
        e.rebuild_signals();
        let mut out = String::from(COLUMNS);
        out.push('\n');
        let (mut speed, mut odo, mut units) = (0.0f32, 0.0f32, 150.0f32);
        let mut tick = 0u32;
        let mut row = |e: &Rules,
                       flags: i64,
                       speed: f32,
                       odo: f32,
                       units: f32,
                       power: i32,
                       brake: i32| {
            tick += 1;
            let (_, limits) = e.event_cursors();
            writeln!(
                out,
                "{tick},{flags},3,1,{},{},{},{},{},{},{},{},{},{power},{brake},{},{},{},{},{},{},{},{},{},{},{},{}",
                e.station,
                e.remaining_s,
                e.pending_s,
                e.clock,
                e.scheduled,
                float(speed),
                float(odo),
                float(units),
                float(e.dist_m),
                0xffff_ffff_u32,
                0xffff_ffff_u32,
                e.aspect,
                float(e.limit_mps),
                e.limit_state,
                limits as i64 * 12,
                e.ats,
                e.approach,
                e.stops,
                float(e.stop_error_sum),
                e.block,
                e.stats_total[5],
            )
            .unwrap();
        };
        // The setup tick: one `Task_Tick` (train task, departure task, HUD) before the wait.
        let mut setup = shuppatsu_engine::rules::TickOutput::default();
        e.end_tick(&mut setup, None);
        row(&e, PRE_DEPARTURE, speed, odo, units, 0, 4);
        // The departure countdown (brake held, so no brake-release statistic).
        while !e.departure_done {
            let input = TickInput {
                brake: 4,
                ..TickInput::default()
            };
            e.pre_departure_tick(&input);
            let flags = if e.departure_done { 0 } else { PRE_DEPARTURE };
            row(&e, flags, speed, odo, units, 0, 4);
        }
        for _ in 0..20_000 {
            let dist = (f64::from(units) * 10.0) as f32;
            let power = i32::from(speed < 15.0 && dist > 400.0);
            let brake = if dist < 400.0 { 4 } else { 0 };
            let input = TickInput {
                speed_mps: speed,
                dist_to_stop_m: dist,
                dist_to_following_stop_m: dist,
                odometer_m: odo,
                power,
                brake,
                ..TickInput::default()
            };
            let o = e.tick(&input);
            // Toy physics: accelerate to 15 m/s (over the 45 km/h limit), brake to a stop at 0.
            if o.force_stop || e.phase != Phase::Driving {
                speed = 0.0;
            } else if dist < 400.0 {
                let want = (2.0 * 0.3 * dist.max(0.0)).sqrt();
                speed = if dist <= 0.05 {
                    0.0
                } else {
                    want.min(speed).max(0.2)
                };
            } else if speed < 15.0 {
                speed += 0.03;
            }
            let step = (speed / 30.0).min(dist.max(0.0));
            odo += step;
            units -= step / 10.0;
            let flags = if e.phase == Phase::Driving {
                DRIVING
            } else {
                0
            };
            row(&e, flags, speed, odo, units, power, brake);
            if e.phase == Phase::Arrived {
                break;
            }
        }
        assert_eq!(e.phase, Phase::Arrived, "toy run must reach the station");
        out
    }

    fn run(text: &str) -> RulesReport {
        let t = Trace::parse(text).unwrap();
        assert!(has_rules_columns(&t));
        replay(
            &t,
            &tables(),
            None,
            &[stage(), stage(), stage(), stage()],
            &[(0, 0); 4],
            false,
        )
        .unwrap()
    }

    #[test]
    fn self_generated_trace_replays_exactly() {
        let text = synthetic_trace();
        // The toy run must exercise the overspeed penalty and the HUD transfer.
        let t = Trace::parse(&text).unwrap();
        let last = t.rows.len() - 1;
        assert_eq!(t.get(last, "stat5").int(), Some(5));
        assert!((0..t.rows.len()).any(|r| t.get(r, "pending_time").int().is_some_and(|p| p < -1)));
        let report = run(&text);
        assert_eq!(report.stretches, 1);
        assert!(report.ticks > 1000, "{}", report.ticks);
        let bad: Vec<_> = report.fields.iter().filter(|f| f.mismatches > 0).collect();
        assert!(bad.is_empty(), "{bad:?}");
        let names: Vec<_> = report.fields.iter().map(|f| f.name).collect();
        for n in [
            "remaining_time",
            "pending_time",
            "speed_limit",
            "limit_state",
            "stat5",
        ] {
            assert!(names.contains(&n), "{n} compared");
        }
        assert!(report.gaps.iter().any(|g| g.contains("track_class_ahead")));
    }

    #[test]
    fn a_wrong_value_is_reported_once_per_field() {
        let text = synthetic_trace();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        // Corrupt remaining_time (column 5) in a driving row.
        let k = lines.len() / 2;
        let mut cells: Vec<String> = lines[k].split(',').map(str::to_owned).collect();
        let v: i64 = cells[5].parse().unwrap();
        cells[5] = (v + 7).to_string();
        lines[k] = cells.join(",");
        let report = run(&(lines.join("\n") + "\n"));
        let f = report
            .fields
            .iter()
            .find(|f| f.name == "remaining_time")
            .unwrap();
        assert_eq!(f.mismatches, 1);
        assert!(
            f.first
                .as_deref()
                .unwrap()
                .starts_with(&format!("row {}", k - 1))
        );
    }

    /// Every rules trace in `SHUPPATSU_TRACE_DIR` must replay without a single mismatch. Needs
    /// `SHUPPATSU_DATA_DIR`; skips traces without rule columns.
    #[test]
    fn oracle_traces_replay_rules() {
        let (Some(traces), Some(data)) = (
            std::env::var_os("SHUPPATSU_TRACE_DIR"),
            std::env::var_os("SHUPPATSU_DATA_DIR"),
        ) else {
            eprintln!("skipped: SHUPPATSU_TRACE_DIR or SHUPPATSU_DATA_DIR not set");
            return;
        };
        let exe =
            std::path::PathBuf::from(data).join("install/Program_Executable_Files/BIN/dengo3k.exe");
        let bytes = std::fs::read(&exe).unwrap();
        let exe = Exe::parse(&bytes).unwrap();
        let tables = RuleTables::read(&exe).unwrap();
        let stages = StageTables::read(&exe).unwrap();
        let bases = list_bases(&exe, stages.stages.len()).unwrap();
        let mut paths: Vec<_> = std::fs::read_dir(traces)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "csv"))
            .collect();
        paths.sort();
        for path in paths {
            let t = Trace::load(&path).unwrap();
            if !has_rules_columns(&t) {
                continue;
            }
            let train = TrainTables::read(&exe).unwrap();
            let report = replay(&t, &tables, Some(&train), &stages.stages, &bases, false).unwrap();
            eprintln!("{}:", path.display());
            print_report(&report);
            assert!(
                report.stretches > 0,
                "{}: no stretch replayed",
                path.display()
            );
            assert_eq!(report.mismatches(), 0, "{}", path.display());
        }
    }
}
