//! Scripted inputs for the oracle: `tick notch brake` lines, piecewise constant.
//!
//! `tick` counts driving ticks from the first tick of a leg (one station to the next) the hook
//! sees; the count starts again at 0 when the next leg starts driving. From each line's tick on,
//! power notch and brake notch are held at the given values until the next line.
//!
//! A line `leg` ends the current leg's lines: the lines after it drive the next leg. A script
//! without `leg` lines drives every leg the same way. A leg after the script's last section
//! has no inputs (the levers stay as they are).
//!
//! A line `from wait` (anywhere) counts each leg's ticks from the first tick of its
//! pre-departure wait (`0x855ff8 & 0x800`) instead, and sets the levers through the whole stage
//! loop: the wait, so power can be applied while the doors close (false start, rules.md §8), and
//! the holds (an obstacle scene, a recovery, the stop wait), as the port records its inputs on
//! every tick. The count runs on through the setup tick between the wait and driving.
//!
//! A line `key <tick> space|enter` holds that key down for the one leg tick (horn, ATS or
//! continue confirm); the hook sets it in the keyboard state the game polls.

/// The horn key (Space).
pub const KEY_HORN: u8 = 1;
/// The confirm key (Enter): the ATS acknowledgement and the dialogs.
pub const KEY_CONFIRM: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Step {
    pub tick: u32,
    pub notch: i32,
    pub brake: i32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Script {
    /// The steps of each leg, in leg order.
    legs: Vec<Vec<Step>>,
    /// No `leg` line: the one section drives every leg.
    every_leg: bool,
    /// `from wait`: leg ticks start with the pre-departure wait.
    from_wait: bool,
    /// Keys of each leg: `(tick, key bits)`, sorted.
    keys: Vec<Vec<(u32, u8)>>,
}

impl Script {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut legs = vec![Vec::new()];
        let mut keys: Vec<Vec<(u32, u8)>> = vec![Vec::new()];
        let mut from_wait = false;
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            if line == "leg" {
                legs.push(Vec::new());
                keys.push(Vec::new());
                continue;
            }
            if line == "from wait" {
                from_wait = true;
                continue;
            }
            let v: Vec<&str> = line.split_whitespace().collect();
            if let ["key", tick, name] = v[..] {
                let tick = tick
                    .parse::<u32>()
                    .map_err(|e| format!("line {}: {tick}: {e}", n + 1))?;
                let bit = match name {
                    "space" => KEY_HORN,
                    "enter" => KEY_CONFIRM,
                    _ => return Err(format!("line {}: key space or enter", n + 1)),
                };
                keys.last_mut().expect("at least one leg").push((tick, bit));
                continue;
            }
            let [tick, notch, brake] = v[..] else {
                return Err(format!(
                    "line {}: expected `tick notch brake` or `leg`",
                    n + 1
                ));
            };
            let num = |s: &str| {
                s.parse::<i64>()
                    .map_err(|e| format!("line {}: {s}: {e}", n + 1))
            };
            let step = Step {
                tick: u32::try_from(num(tick)?).map_err(|e| format!("line {}: {e}", n + 1))?,
                notch: num(notch)? as i32,
                brake: num(brake)? as i32,
            };
            if !(0..=5).contains(&step.notch) || !(0..=10).contains(&step.brake) {
                return Err(format!("line {}: notch 0..=5, brake 0..=10", n + 1));
            }
            let steps = legs.last_mut().expect("at least one leg");
            if steps.last().is_some_and(|p: &Step| p.tick > step.tick) {
                return Err(format!("line {}: ticks must not decrease", n + 1));
            }
            steps.push(step);
        }
        let every_leg = legs.len() == 1;
        for k in &mut keys {
            k.sort_unstable();
        }
        Ok(Self {
            legs,
            every_leg,
            from_wait,
            keys,
        })
    }

    /// Whether leg ticks count from the pre-departure wait (`from wait`).
    pub fn from_wait(&self) -> bool {
        self.from_wait
    }

    /// The keys down at leg tick `tick` of leg `leg` ([`KEY_HORN`] and [`KEY_CONFIRM`] bits).
    pub fn keys_at(&self, leg: usize, tick: u32) -> u8 {
        let Some(k) = self.keys.get(if self.every_leg { 0 } else { leg }) else {
            return 0;
        };
        let i = k.partition_point(|&(t, _)| t < tick);
        k[i..]
            .iter()
            .take_while(|&&(t, _)| t == tick)
            .fold(0, |a, &(_, b)| a | b)
    }

    /// The inputs held at driving tick `tick` of leg `leg` (0 = the first leg the hook sees),
    /// if the script has started.
    pub fn at(&self, leg: usize, tick: u32) -> Option<(i32, i32)> {
        let steps = self.legs.get(if self.every_leg { 0 } else { leg })?;
        let i = steps.partition_point(|s| s.tick <= tick);
        let s = steps.get(i.checked_sub(1)?)?;
        Some((s.notch, s.brake))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn piecewise_constant() {
        let s = Script::parse("0 0 8\n30 5 0 # full power\n300 0 9\n").unwrap();
        assert_eq!(s.at(0, 0), Some((0, 8)));
        assert_eq!(s.at(0, 29), Some((0, 8)));
        assert_eq!(s.at(0, 30), Some((5, 0)));
        assert_eq!(s.at(0, 1000), Some((0, 9)));
        assert_eq!(s.at(3, 30), Some((5, 0)), "one section drives every leg");
        assert_eq!(Script::parse("5 0 0").unwrap().at(0, 4), None);
        assert!(Script::parse("0 6 0").is_err());
        assert!(Script::parse("10 0 0\n5 0 0").is_err());
    }

    #[test]
    fn keys_per_leg_tick() {
        let s = Script::parse(
            "0 0 8\nkey 5 space\nkey 5 enter\nkey 9 space\nleg\n0 0 9\nkey 2 enter\n",
        )
        .unwrap();
        assert_eq!(s.keys_at(0, 5), KEY_HORN | KEY_CONFIRM);
        assert_eq!(s.keys_at(0, 6), 0);
        assert_eq!(s.keys_at(0, 9), KEY_HORN);
        assert_eq!(s.keys_at(1, 2), KEY_CONFIRM);
        assert_eq!(s.keys_at(2, 2), 0);
        assert!(Script::parse("key 1 shift").is_err());
    }

    #[test]
    fn legs_restart_the_ticks() {
        let s = Script::parse("0 0 8\n100 5 0\nleg\n0 0 9\n50 3 0\n").unwrap();
        assert_eq!(s.at(0, 120), Some((5, 0)));
        assert_eq!(s.at(1, 10), Some((0, 9)));
        assert_eq!(s.at(1, 60), Some((3, 0)));
        assert_eq!(s.at(2, 60), None, "no inputs after the last leg");
        assert!(!s.from_wait());
        assert!(Script::parse("from wait\n0 0 9\n").unwrap().from_wait());
    }
}
