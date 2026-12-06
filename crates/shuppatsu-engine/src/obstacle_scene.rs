//! The obstacle scene (0x41a7b0 / update 0x41ac50 / draw 0x41b260 / destroy 0x41b520,
//! docs/re/scene.md §10): after an obstacle stop the cab view gives way to a replay of the
//! approach in a small set at the world origin. The train comes in along +z, and when its nose
//! reaches the obstacle (a box standing across the track) it shoves it along, tips it over and
//! scatters eight pieces of debris. The camera slides between three fixed poses by the
//! replayed distance.
//!
//! Deterministic and presentation-only apart from its sounds, which the train's contact with
//! the obstacle decides. The rules own the scene's timing (`Rules::obstacle_scene_run`).

use crate::stop_replay::{ObstacleOutcome, ObstacleScene, RING_LEN, StopRecord};

/// Sound codes of the scene.
pub mod sound {
    /// Requested at the creation (pitch [`POINT_PITCH`]), released at the end.
    pub const POINT: u16 = 0x2c;
    pub const POINT_PITCH: i16 = 0x10;
    /// Requested at the creation; released once the record stands still, and by the destroy.
    pub const SLIDE: u16 = 0x1a;
    /// A hard shove (the obstacle moving faster than [`super::SHOVE_HARD`] a tick).
    pub const CRASH: u16 = 0x1b;
    /// A light shove.
    pub const BUMP: u16 = 0x2a;
    /// Ten updates after the samples ran out, when the train ran into the obstacle.
    pub const HIT_AFTER: u16 = 0xf5;
}

/// What the scene does to the HUD.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneEvent {
    /// 0x41a7b0: the outcome caption popup on slot 0x32, for `samples + 0x3c` ticks.
    Started {
        outcome: ObstacleOutcome,
        samples: i32,
    },
    /// 0x41ac50 when the samples ran out after a hit: the popup on slot 0x25 (tbl 0x3f7).
    HitShown,
    /// The last update: slot 0x32 cleared (0x431790).
    Ended,
}

/// A request the scene makes of the sound system.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SceneSound {
    Request(u16),
    /// Request with a pitch (0x430180 straight after the request).
    RequestPitched(u16, i16),
    Release(u16),
}

/// Camera poses `[eye, target]` (f32 at 0x469320, 0x469338, 0x469350): far (train 30 m or more
/// out), at the obstacle, and past it (40 m or more).
const POSE_FAR: [[f32; 3]; 2] = [[2.8, 0.8, 3.8], [-4.0, 0.0, -2.2]];
const POSE_AT: [[f32; 3]; 2] = [[2.9, 0.8, 2.2], [-4.0, 0.0, 2.2]];
const POSE_PAST: [[f32; 3]; 2] = [[3.1, 0.8, 1.0], [-4.0, 0.0, 6.2]];
/// The far pose is reached at 30 m (f64 0x458b90, f32 0x4692d4) and weighted by 1/30
/// (f64 0x459550); the past pose at −40 m (f64 0x4697e0, f32 0x4697d8), weighted by 0.025
/// (f64 0x4697d0).
const FAR_M: f64 = 30.0;
const FAR_WEIGHT: f64 = 1.0 / 30.0;
const PAST_M: f64 = -40.0;
const PAST_WEIGHT: f64 = 0.025;

/// World units per metre of the record, negated (f64 −0.1 at 0x469758): the train's nose is at
/// `z = dist × −0.1 + NOSE_Z` (f64 2.4 at 0x4697c8).
const UNITS_PER_M: f64 = -0.1;
const NOSE_Z: f64 = 2.4;
/// The train's origin is drawn at `dist × −0.1 − head offset + 2.3` (f64 at 0x4697e8; the head
/// offset is `0x4696cc[train type]`, read by the caller).
pub const TRAIN_Z: f64 = 2.3;

/// The obstacle's start (task +0x5c/+0x60/+0x64: f32 0.1, 0.15, 2.4) and yaw (+0x6c: π/2).
const OBSTACLE_START: [f32; 3] = [0.1, 0.15, 2.4];
const OBSTACLE_YAW: f32 = std::f32::consts::FRAC_PI_2;
/// It is only shoved while its x is above −0.4 (f64 0x458c50).
const SHOVE_UNTIL_X: f64 = -0.4;
/// Per shove, with `d` the train's movement that tick in m: its z speed gains `d × 0.5`
/// (f64 0x457730) and its yaw loses the same, its x loses `d × 0.2` (f64 0x458b30).
const SHOVE_SPEED: f64 = 0.5;
const SHOVE_X: f64 = 0.2;
/// A z speed above 0.16 (f64 0x469790) is a hard shove: roll speed `d × 0.35` (f64 0x4697c0)
/// and an upward speed `d × 0.23` (f64 0x4697b8); otherwise the speed is damped by 0.8
/// (f64 0x467b00).
pub const SHOVE_HARD: f64 = 0.16;
const HARD_SPIN: f64 = 0.35;
const HARD_LIFT: f64 = 0.23;
const SOFT_DAMP: f64 = 0.8;
/// Free motion: x drifts by `−speed × 0.1` (f64 0x44e8e0), gravity 0.01 a tick (f64
/// 0x469750), the floor at y 0.15 (f64 0x458ae8), the roll stops growing at π/2 (f64
/// 0x4697b0), the z speed decays by 0.016 a tick (f32 0x3c83126f, 0x4196c0).
const DRIFT_X: f64 = 0.1;
const GRAVITY: f64 = 0.01;
const FLOOR_Y: f64 = 0.15;
const ROLL_MAX: f64 = std::f64::consts::FRAC_PI_2;
const SPEED_DECAY: f32 = 0.016;
/// Debris pieces released: `trunc(|z − 2.4| × 3.333…)` (f64 0x4697a8), at most 8.
const DEBRIS: usize = 8;
const RELEASE_PER_UNIT: f64 = 10.0 / 3.0;
/// A piece leaves at angle `sample index × π/4` (f64 0x4697a0) with speed 0.02 (f64
/// 0x458bd0), and bounces off the ground at 0.8 of its fall speed (f64 0x467b00).
// The exe stores this truncated value, not `FRAC_PI_4`.
#[allow(clippy::approx_constant)]
const DEBRIS_ANGLE: f64 = 0.785398163;
const DEBRIS_SPEED: f64 = 0.02;
const BOUNCE: f64 = 0.8;
/// 0x4196c0 leaves values within 1e-5 of zero at zero (f64 0x469720); the same constant tells
/// a standing record (0x41ac50).
const STILL: f64 = 1e-5;
/// The scene ends on the update after its count passed −120 (0x41b19e).
const END_BELOW: i32 = -0x78;
/// The hit sound when the count reaches −10 (0x41b188).
const HIT_SOUND_AT: i32 = -10;

/// Part ids drawn by 0x41b260 (`Model_Draw` 0x431f70): the set, a debris piece, the obstacle.
pub const PART_SET: u32 = 0x1f;
pub const PART_DEBRIS: u32 = 0x24;
pub const PART_OBSTACLE: u32 = 0x25;
/// The scene's vertical FOV in tenths of a degree (`0x84c150 = 400.0`, 0x41ac29); the destroy
/// sets 300.0 (0x41b534).
pub const FOV_TENTHS: u16 = 400;

/// One debris piece (task +0xac + 0x24·k): position, velocity, and its place on the obstacle
/// while it is still attached.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Debris {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub offset: [f32; 3],
}

/// The pushed obstacle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Obstacle {
    /// +0x5c, +0x60, +0x64.
    pub pos: [f32; 3],
    /// +0x6c (yaw, 0x418080), +0x70 (roll, 0x418100); the pitch +0x68 stays 0.
    pub yaw: f32,
    pub roll: f32,
    /// +0x7c (z speed), +0x78 (y speed), +0x88 (roll speed).
    speed: f32,
    lift: f32,
    spin: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ObstacleSceneSim {
    ring: Box<[f32; RING_LEN]>,
    outcome: ObstacleOutcome,
    /// +0x30, the next sample; +0x34, samples left (counts on below zero).
    next: usize,
    left: i32,
    /// The replayed distance to the obstacle, m (positive = short), and the one before it.
    pub dist: f32,
    pub prev_dist: f32,
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub obstacle: Obstacle,
    pub debris: [Debris; DEBRIS],
    /// +0x1cc: pieces released (drawn on their own; the rest ride on the obstacle).
    pub released: usize,
    pub prev: Option<Box<Snapshot>>,
}

/// The drawn state of the previous update, for interpolated frames.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub obstacle: Obstacle,
    pub debris: [Debris; DEBRIS],
}

impl ObstacleSceneSim {
    /// 0x41a7b0 after the ring has been set up ([`StopRecord::obstacle_scene`]): the camera at
    /// its far pose, the obstacle at its start with its debris on it, and the creation sounds.
    pub fn new(record: &StopRecord, scene: ObstacleScene) -> (Self, Vec<SceneSound>) {
        let obstacle = Obstacle {
            pos: OBSTACLE_START,
            yaw: OBSTACLE_YAW,
            roll: 0.0,
            speed: 0.0,
            lift: 0.0,
            spin: 0.0,
        };
        let debris = std::array::from_fn(|k| Debris {
            pos: OBSTACLE_START,
            vel: [0.0; 3],
            // f64 0.05 (0x458b68) − (k mod 2) × 0.1, −0.05 (f32 0xbd4ccccd), f64 0.12
            // (0x469798) − (k / 2) × 0.15.
            offset: [
                (0.05 - (k % 2) as f64 * 0.1) as f32,
                -0.05,
                (0.12 - (k / 2) as f64 * 0.15) as f32,
            ],
        });
        let sim = Self {
            ring: Box::new(*record.ring()),
            outcome: scene.outcome,
            next: scene.start,
            left: scene.samples,
            dist: 0.0,
            prev_dist: 0.0,
            eye: POSE_FAR[0],
            target: POSE_FAR[1],
            obstacle,
            debris,
            released: 0,
            prev: None,
        };
        let sounds = vec![
            SceneSound::RequestPitched(sound::POINT, sound::POINT_PITCH),
            SceneSound::Request(sound::SLIDE),
        ];
        (sim, sounds)
    }

    pub fn outcome(&self) -> ObstacleOutcome {
        self.outcome
    }

    /// The train's z origin before its head offset ([`TRAIN_Z`]).
    pub fn train_z(&self, dist: f32, head_offset: f32) -> f32 {
        (f64::from(dist) * UNITS_PER_M - f64::from(head_offset) + TRAIN_Z) as f32
    }

    fn sample(&self, i: Option<usize>) -> f64 {
        // Reads before or after the ring hit neighbouring globals in the original; 0 here.
        i.and_then(|i| self.ring.get(i))
            .map_or(0.0, |&s| f64::from(s))
    }

    /// One update of 0x41ac50. Returns its sounds, and whether the scene ended (the update
    /// returned 0 and the destroy 0x41b520 ran).
    pub fn update(&mut self) -> (Vec<SceneSound>, bool) {
        self.prev = Some(Box::new(Snapshot {
            eye: self.eye,
            target: self.target,
            obstacle: self.obstacle,
            debris: self.debris,
        }));
        self.prev_dist = self.dist;
        let mut sounds = Vec::new();
        if self.left > 0 {
            self.replay_step(&mut sounds);
        }
        self.free_motion();
        if self.outcome != ObstacleOutcome::StoppedShort && self.left == HIT_SOUND_AT {
            sounds.push(SceneSound::Request(sound::HIT_AFTER));
        }
        if self.left < END_BELOW {
            sounds.extend([
                SceneSound::Release(sound::POINT),
                SceneSound::Release(sound::CRASH),
                SceneSound::Release(sound::SLIDE),
            ]);
            return (sounds, true);
        }
        self.left -= 1;
        (sounds, false)
    }

    /// The part of the update that plays a sample: train, camera and the shove.
    fn replay_step(&mut self, sounds: &mut Vec<SceneSound>) {
        let i = self.next;
        let s = self.sample(Some(i));
        self.dist = s as f32;
        if (s - self.sample(Some(i + 1))).abs() < STILL {
            sounds.push(SceneSound::Release(sound::SLIDE));
        }
        let (pose, t) = if s < 0.0 {
            (POSE_PAST, -s.max(PAST_M) * PAST_WEIGHT)
        } else {
            (POSE_FAR, s.min(FAR_M) * FAR_WEIGHT)
        };
        let blend = |p: [f32; 3], b: [f32; 3]| {
            std::array::from_fn(|k| {
                ((f64::from(p[k]) - f64::from(b[k])) * t + f64::from(b[k])) as f32
            })
        };
        self.eye = blend(pose[0], POSE_AT[0]);
        self.target = blend(pose[1], POSE_AT[1]);

        let before = self.sample(i.checked_sub(1));
        let o = &mut self.obstacle;
        let nose = s * UNITS_PER_M + NOSE_Z;
        if f64::from(o.pos[2]) - nose < 0.0 && f64::from(o.pos[0]) > SHOVE_UNTIL_X {
            let d = (s - before).abs();
            let speed = d * SHOVE_SPEED + f64::from(o.speed);
            o.speed = speed as f32;
            if speed <= SHOVE_HARD {
                sounds.push(SceneSound::Request(sound::BUMP));
                o.speed = (f64::from(o.speed) * SOFT_DAMP) as f32;
            } else {
                sounds.push(SceneSound::Request(sound::CRASH));
                o.spin = (d * HARD_SPIN) as f32;
                o.lift = (d * HARD_LIFT) as f32;
            }
            o.pos[0] = (f64::from(o.pos[0]) - d * SHOVE_X) as f32;
            o.yaw = (f64::from(o.yaw) - d * SHOVE_SPEED) as f32;
        }
        self.next = (i + 1) % RING_LEN;
    }

    /// The part of the update that runs every tick: the obstacle and the debris move.
    fn free_motion(&mut self) {
        let o = &mut self.obstacle;
        o.pos[2] = (f64::from(o.pos[2]) + f64::from(o.speed)) as f32;
        let y = (f64::from(o.pos[1]) + f64::from(o.lift)) as f32;
        o.pos[1] = y;
        o.pos[0] = (f64::from(o.pos[0]) - f64::from(o.speed) * DRIFT_X) as f32;
        if f64::from(o.roll) < ROLL_MAX {
            o.roll = (f64::from(o.spin) + f64::from(o.roll)) as f32;
        }
        if f64::from(y) <= FLOOR_Y {
            o.pos[1] = FLOOR_Y as f32;
        }
        o.lift = (f64::from(o.lift) - GRAVITY) as f32;
        o.speed = crate::stop_replay::toward_zero(o.speed, SPEED_DECAY);
        let released = ((f64::from(o.pos[2]) - NOSE_Z).abs() * RELEASE_PER_UNIT) as i64;
        self.released = released.clamp(0, DEBRIS as i64) as usize;

        let angle = self.next as f64 * DEBRIS_ANGLE;
        let (sin, cos) = (
            (angle.sin() * DEBRIS_SPEED) as f32,
            (angle.cos() * DEBRIS_SPEED) as f32,
        );
        let obstacle = self.obstacle.pos;
        for (k, p) in self.debris.iter_mut().enumerate() {
            if k < self.released {
                for a in 0..3 {
                    p.pos[a] = (f64::from(p.pos[a]) + f64::from(p.vel[a])) as f32;
                }
                p.vel[1] = (f64::from(p.vel[1]) - GRAVITY) as f32;
                if p.pos[1] < 0.0 {
                    p.pos[1] = 0.0;
                    p.vel[0] = cos;
                    p.vel[1] = (-f64::from(p.vel[1]) * BOUNCE) as f32;
                    p.vel[2] = sin;
                }
            } else {
                for a in 0..3 {
                    p.pos[a] = (f64::from(p.offset[a]) + f64::from(obstacle[a])) as f32;
                }
                p.vel[0] = cos;
                p.vel[2] = sin;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene_from(samples: &[f32]) -> (ObstacleSceneSim, ObstacleScene) {
        let mut rec = StopRecord::default();
        for &d in samples {
            rec.record(crate::stop_replay::RecordInput {
                dist_m: 1000.0,
                target_stops: false,
                obstacle: 1,
                obstacle_odo: d,
                odometer_m: 0.0,
            });
        }
        let scene = rec.obstacle_scene();
        (ObstacleSceneSim::new(&rec, scene).0, scene)
    }

    fn approach(to: f32, step: f32) -> Vec<f32> {
        let mut v = Vec::new();
        let mut d = 80.0f32;
        while d > to {
            v.push(d);
            d -= step;
        }
        v.push(to);
        v
    }

    #[test]
    fn a_stop_short_never_touches_the_obstacle() {
        let (mut sim, scene) = scene_from(&approach(5.0, 0.5));
        assert_eq!(scene.outcome, ObstacleOutcome::StoppedShort);
        let mut all = Vec::new();
        loop {
            let (s, done) = sim.update();
            all.extend(s);
            if done {
                break;
            }
        }
        assert_eq!(sim.obstacle.pos, OBSTACLE_START);
        assert_eq!(sim.released, 0);
        assert!(!all.contains(&SceneSound::Request(sound::CRASH)));
        assert!(!all.contains(&SceneSound::Request(sound::HIT_AFTER)));
    }

    #[test]
    fn a_fast_hit_crashes_and_scatters_the_debris() {
        let (mut sim, scene) = scene_from(&approach(-3.0, 0.5));
        assert_ne!(scene.outcome, ObstacleOutcome::StoppedShort);
        let mut all = Vec::new();
        let mut updates = 0;
        loop {
            let (s, done) = sim.update();
            all.extend(s);
            updates += 1;
            if done {
                break;
            }
        }
        assert_eq!(updates, scene.samples + 122);
        assert!(all.contains(&SceneSound::Request(sound::CRASH)));
        assert!(all.contains(&SceneSound::Request(sound::HIT_AFTER)));
        assert!(sim.obstacle.pos[2] > OBSTACLE_START[2]);
        assert!(sim.released > 0);
        assert!(sim.obstacle.pos[1] >= FLOOR_Y as f32);
    }

    #[test]
    fn the_camera_blends_by_distance() {
        let (mut sim, _) = scene_from(&approach(-50.0, 1.0));
        sim.update();
        // The first sample at or under 70 m: still far.
        assert_eq!(sim.eye, POSE_FAR[0]);
        while sim.dist > 0.0 {
            sim.update();
        }
        while sim.dist > -40.0 {
            sim.update();
        }
        assert_eq!(sim.eye, POSE_PAST[0]);
    }
}
