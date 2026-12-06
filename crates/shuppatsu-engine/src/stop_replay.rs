//! The stop-approach record behind the station-result replay (docs/re/scene.md §8).
//!
//! Every driving tick, 0x409fc0 writes the distance to the stop into a 400-entry ring
//! (`0x850300`, index `0x850a80`, wrapped flag `0x850a78`) while the train is within 50 m of a
//! stopping station or approaching an obstacle stop, and rewinds the ring otherwise. The
//! result camera (0x419730) replays the last 120 samples, and the obstacle scene (0x41a7b0)
//! plays the obstacle approach, whose length and verdict the rules use ([`StopRecord::obstacle_scene`]).

/// Ring length (`0x850300..0x850940`, f32).
pub const RING_LEN: usize = 400;
/// Samples the result replays: the last 120 ticks, 4 s (0x419730: `0x78`).
pub const REPLAY_LEN: usize = 120;
/// Recording starts at 50 m to a stopping station (f64 at 0x4594c8).
const STATION_ZONE_M: f32 = 50.0;
/// An obstacle approach is recorded from 200 m (f64 at 0x4594b8).
const OBSTACLE_ZONE_M: f32 = 200.0;
/// 0x419730 replaces the record with a made-up approach when the last sample is at or past
/// −10 m (f64 at 0x459538).
const OVERRUN_REPLACE_M: f32 = -10.0;
/// The made-up approach starts 20 m out (f32 at 0x459558; f64 20.0 at 0x4594d0).
const MADE_UP_START_M: f32 = 20.0;
/// Its step starts at `2(|d| + 20)/120` (f64 1/120 at 0x469768) and shrinks each sample by
/// `2(|d| + 20)/14400` (f64 −1/14400 at 0x469760).
const MADE_UP_STEP: f64 = 1.0 / 120.0;
const MADE_UP_DECAY: f64 = -1.0 / 14400.0;

/// Obstacle scene (0x41a7b0): the last sample 0.16 m or more past the one before is a fast hit
/// (f64 at 0x469790).
const SLIDE_FAST_M: f32 = 0.16;
/// The slide extending a hit record shrinks by 0.015 m a sample (f32 0x3c75c28f, 0x4196c0).
const SLIDE_DECAY: f32 = 0.015;
/// A stop short of the obstacle is scaled by `last × 0.02`, at least 1 (f64 at 0x458bd0,
/// 0x457718).
const SCALE_PER_M: f64 = 0.02;
/// The scene skips the samples before the first at or under 70 m (f64 at 0x469788).
const SCENE_FROM_M: f32 = 70.0;
/// 0x4196c0 leaves values within 1e-5 of 0 at 0 (f64 at 0x469720).
const NEAR_ZERO: f32 = 1e-5;

/// 0x4196c0: `v` moved `step` toward 0, clamped at 0.
pub(crate) fn toward_zero(v: f32, step: f32) -> f32 {
    if v.abs() <= NEAR_ZERO {
        0.0
    } else if v > 0.0 {
        let r = v - step;
        if r > 0.0 { r } else { 0.0 }
    } else {
        let r = v + step;
        if r < 0.0 { r } else { 0.0 }
    }
}

/// How an obstacle approach ended (task +0x3c of 0x41a7b0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObstacleOutcome {
    /// 0: stopped before it (a time bonus).
    StoppedShort,
    /// 1: ran into it slowly.
    Hit,
    /// 2: ran into it 0.16 m a tick or faster.
    HitFast,
}

/// The obstacle scene's set-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObstacleScene {
    pub outcome: ObstacleOutcome,
    /// Samples it plays (task +0x34): it runs `samples + 122` ticks, the time message on the
    /// one where the count reaches 0.
    pub samples: i32,
    /// The first sample it plays (task +0x30): the first at or under 70 m.
    pub start: usize,
}

/// The ring and its write position.
#[derive(Debug, Clone, PartialEq)]
pub struct StopRecord {
    samples: Box<[f32; RING_LEN]>,
    /// Next write index (`0x850a80`).
    head: usize,
    /// The ring has wrapped since the last rewind (`0x850a78`).
    wrapped: bool,
}

impl Default for StopRecord {
    fn default() -> Self {
        Self {
            samples: Box::new([0.0; RING_LEN]),
            head: 0,
            wrapped: false,
        }
    }
}

/// What 0x409fc0 sees on a driving tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RecordInput {
    /// Distance to the stop, m (`0x85708c`, positive = short).
    pub dist_m: f32,
    /// The target station is a stop (`0x856d74 == 1`).
    pub target_stops: bool,
    /// Obstacle-stop state (`0x856d80`).
    pub obstacle: i16,
    /// Obstacle stop odometer (`0x856dac`) and the odometer (`0x857004`), m.
    pub obstacle_odo: f32,
    pub odometer_m: f32,
}

impl StopRecord {
    /// The record step of 0x409fc0 (driving ticks only).
    pub fn record(&mut self, i: RecordInput) {
        if i.dist_m <= STATION_ZONE_M && i.target_stops {
            self.samples[self.head] = i.dist_m;
        } else if i.obstacle < 1 {
            self.head = 0;
            self.wrapped = false;
            return;
        } else {
            let d = i.obstacle_odo - i.odometer_m;
            self.samples[self.head] = d;
            if d > OBSTACLE_ZONE_M {
                return;
            }
        }
        self.head = (self.head + 1) % RING_LEN;
        if self.head == 0 {
            self.wrapped = true;
        }
    }

    /// The samples the result camera plays, one per tick, as 0x419730 picks them: the last
    /// [`REPLAY_LEN`] written (fewer when the ring has not wrapped), or a made-up 121-sample
    /// approach from 20 m when the last sample is at or past −10 m (the replay then plays the
    /// first 120). `shift_m` is added to the whole ring first (40 m at the coupling stations).
    ///
    /// Empty when nothing was recorded; the camera then keeps its creation pose, which the
    /// original computes from the stale sample at index 0 ([`StopRecord::stale_first`]).
    pub fn replay(&mut self, shift_m: f32) -> Vec<f32> {
        if shift_m != 0.0 {
            for s in self.samples.iter_mut() {
                *s += shift_m;
            }
        }
        let (mut start, mut count) = if self.wrapped {
            ((self.head + RING_LEN - REPLAY_LEN) % RING_LEN, REPLAY_LEN)
        } else if self.head >= REPLAY_LEN {
            (self.head - REPLAY_LEN, REPLAY_LEN)
        } else {
            (0, self.head)
        };
        let last = self.samples[(self.head + RING_LEN - 1) % RING_LEN];
        if last <= OVERRUN_REPLACE_M {
            self.make_up(last);
            (start, count) = (0, REPLAY_LEN);
        }
        (0..count)
            .map(|k| self.samples[(start + k) % RING_LEN])
            .collect()
    }

    /// The obstacle scene's set-up (0x41a7b0): how the approach ended and how many samples
    /// the scene plays. Changes the ring as the original does: an unwrapped record that ended
    /// past the obstacle is extended by the slide (at most to the ring's end), a wrapped one is
    /// put in order, and a stop short of it is scaled down when it ended more than 50 m out.
    pub fn obstacle_scene(&mut self) -> ObstacleScene {
        let last_two = |s: &[f32; RING_LEN], end: usize| {
            // The original reads one before the ring (0x8502fc) when nothing was written.
            let at = |i: usize| if i < RING_LEN { s[i] } else { 0.0 };
            (at(end.wrapping_sub(2)), at(end.wrapping_sub(1)))
        };
        let mut scale = 1.0f32;
        let mut count = RING_LEN;
        let outcome = if self.wrapped {
            self.samples.rotate_left(self.head);
            let (prev, last) = last_two(&self.samples, RING_LEN);
            self.classify(prev, last, &mut scale).0
        } else {
            let (prev, last) = last_two(&self.samples, self.head);
            let (outcome, mut slide) = self.classify(prev, last, &mut scale);
            while self.head < RING_LEN && slide > 0.0 {
                self.samples[self.head] = self.samples[self.head - 1] - slide;
                slide = toward_zero(slide, SLIDE_DECAY);
                self.head += 1;
            }
            count = self.head;
            outcome
        };
        if outcome == ObstacleOutcome::StoppedShort {
            for s in self.samples.iter_mut().take(count) {
                *s /= scale;
            }
        }
        let skip = self
            .samples
            .iter()
            .position(|&s| s <= SCENE_FROM_M)
            .unwrap_or(RING_LEN);
        ObstacleScene {
            outcome,
            samples: count as i32 - skip as i32,
            start: skip % RING_LEN,
        }
    }

    /// 0x41a7b0's verdict on the last two samples, and the slide past the obstacle to extend
    /// the record by (unwrapped rings only).
    fn classify(&self, prev: f32, last: f32, scale: &mut f32) -> (ObstacleOutcome, f32) {
        if last < 0.0 {
            let slide = prev - last;
            let o = if slide >= SLIDE_FAST_M {
                ObstacleOutcome::HitFast
            } else {
                ObstacleOutcome::Hit
            };
            (o, slide)
        } else {
            let s = (f64::from(last) * SCALE_PER_M) as f32;
            *scale = if s < 1.0 { 1.0 } else { s };
            (ObstacleOutcome::StoppedShort, 0.0)
        }
    }

    /// The ring as the obstacle scene left it ([`StopRecord::obstacle_scene`]).
    pub fn ring(&self) -> &[f32; RING_LEN] {
        &self.samples
    }

    /// The sample the creation pose reads when [`StopRecord::replay`] came back empty.
    pub fn stale_first(&self) -> f32 {
        self.samples[0]
    }

    /// 0x419730's replacement for an overrun record: a decelerating approach from 20 m that
    /// ends about `|last|` metres past the stop, written over samples 0..=120.
    fn make_up(&mut self, last: f32) {
        let over = f64::from(last.abs());
        let span = over + 20.0 + over + 20.0;
        let mut step = span * MADE_UP_STEP;
        let mut d = MADE_UP_START_M;
        for s in self.samples.iter_mut().take(REPLAY_LEN + 1) {
            *s = d;
            d = (f64::from(d) - step) as f32;
            step += span * MADE_UP_DECAY;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(d: f32) -> RecordInput {
        RecordInput {
            dist_m: d,
            target_stops: true,
            obstacle: 0,
            obstacle_odo: 0.0,
            odometer_m: 0.0,
        }
    }

    fn obstacle_at(left_m: f32) -> RecordInput {
        RecordInput {
            dist_m: 500.0,
            target_stops: false,
            obstacle: 1,
            obstacle_odo: 1000.0,
            odometer_m: 1000.0 - left_m,
        }
    }

    /// A stop 5 m short: a bonus, and the scene plays the samples from 70 m on.
    #[test]
    fn obstacle_stopped_short() {
        let mut r = StopRecord::default();
        for k in 0..100 {
            r.record(obstacle_at(104.0 - k as f32));
        }
        let s = r.obstacle_scene();
        assert_eq!(s.outcome, ObstacleOutcome::StoppedShort);
        // 104 .. 5 m: the first at or under 70 m is the 35th sample.
        assert_eq!(s.samples, 100 - 34);
    }

    /// Running into it at 0.2 m a tick: a fast hit, the record extended by the slide (0.2, then
    /// 0.015 m less a sample: 14 more samples).
    #[test]
    fn obstacle_hit_extends_the_slide() {
        let mut r = StopRecord::default();
        for k in 0..60 {
            r.record(obstacle_at(10.0 - k as f32 * 0.2));
        }
        let s = r.obstacle_scene();
        assert_eq!(s.outcome, ObstacleOutcome::HitFast);
        assert_eq!(s.samples, 60 + 14);
    }

    #[test]
    fn records_only_inside_50_m() {
        let mut r = StopRecord::default();
        for d in [80.0, 60.0, 50.0, 30.0, 10.0, 0.5] {
            r.record(at(d));
        }
        assert_eq!(r.replay(0.0), vec![50.0, 30.0, 10.0, 0.5]);
    }

    #[test]
    fn leaving_the_zone_rewinds() {
        let mut r = StopRecord::default();
        r.record(at(20.0));
        r.record(at(70.0));
        r.record(at(10.0));
        assert_eq!(r.replay(0.0), vec![10.0]);
    }

    #[test]
    fn keeps_the_last_120_across_the_wrap() {
        let mut r = StopRecord::default();
        for k in 0..450 {
            r.record(at(50.0 - k as f32 * 0.1));
        }
        let s = r.replay(0.0);
        assert_eq!(s.len(), REPLAY_LEN);
        assert_eq!(s[REPLAY_LEN - 1], 50.0 - 449.0 * 0.1);
        assert_eq!(s[0], 50.0 - 330.0 * 0.1);
    }

    #[test]
    fn an_overrun_gets_a_made_up_approach() {
        let mut r = StopRecord::default();
        for k in 0..60 {
            r.record(at(30.0 - k as f32));
        }
        let s = r.replay(0.0);
        assert_eq!(s.len(), REPLAY_LEN);
        assert_eq!(s[0], 20.0);
        assert!(s.windows(2).all(|w| w[1] < w[0]));
        // 120 steps cover about |d| + 20 m: the replay ends near the real overrun (−29 m).
        assert!(
            (s[REPLAY_LEN - 1] + 29.0).abs() < 1.0,
            "{}",
            s[REPLAY_LEN - 1]
        );
    }

    #[test]
    fn obstacle_approach_from_200_m() {
        let mut r = StopRecord::default();
        let obstacle = |odo: f32| RecordInput {
            dist_m: 900.0,
            target_stops: true,
            obstacle: 1,
            obstacle_odo: 1000.0,
            odometer_m: odo,
        };
        r.record(obstacle(700.0));
        r.record(obstacle(850.0));
        r.record(obstacle(900.0));
        assert_eq!(r.replay(0.0), vec![150.0, 100.0]);
    }
}
