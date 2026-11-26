//! Yamaha 4-bit ADPCM, the format of the Dreamcast sound chip (AICA), used by the Dreamcast
//! release's `BGM.ROM` (docs/re/dreamcast.md §6).
//!
//! Each byte holds two samples, the low nibble first. A nibble's bit 3 is the sign and bits
//! 0–2 the magnitude: the sample moves by `step × (2·magnitude + 1) / 8`, and the step is then
//! scaled by a factor that depends on the magnitude, within 127..=24576. The predictor starts at
//! 0 with step 127.

/// Step scale (×256) per magnitude.
const SCALE: [i32; 8] = [230, 230, 230, 230, 307, 409, 512, 614];
const STEP_MIN: i32 = 127;
const STEP_MAX: i32 = 24576;

/// The decoder's state, carried from one block to the next of the same stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Decoder {
    sample: i32,
    step: i32,
}

impl Default for Decoder {
    fn default() -> Self {
        Self {
            sample: 0,
            step: STEP_MIN,
        }
    }
}

impl Decoder {
    /// Decodes one nibble.
    pub fn nibble(&mut self, n: u8) -> i16 {
        let magnitude = i32::from(n & 7);
        let delta = self.step * (2 * magnitude + 1) / 8;
        self.sample = if n & 8 != 0 {
            self.sample - delta
        } else {
            self.sample + delta
        }
        .clamp(i32::from(i16::MIN), i32::from(i16::MAX));
        self.step = ((self.step * SCALE[magnitude as usize]) >> 8).clamp(STEP_MIN, STEP_MAX);
        self.sample as i16
    }

    /// Decodes `bytes` (two samples each, low nibble first) onto `out`.
    pub fn decode(&mut self, bytes: &[u8], out: &mut Vec<i16>) {
        out.reserve(bytes.len() * 2);
        for &b in bytes {
            out.push(self.nibble(b & 0x0f));
            out.push(self.nibble(b >> 4));
        }
    }
}

/// Decodes a whole mono stream.
pub fn decode(bytes: &[u8]) -> Vec<i16> {
    let mut out = Vec::new();
    Decoder::default().decode(bytes, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_signs() {
        let mut d = Decoder::default();
        // Magnitude 7 grows the step; the sign flips the direction.
        assert_eq!(d.nibble(7), (127 * 15 / 8) as i16);
        let step = (127 * 614) >> 8;
        assert_eq!(d.nibble(0xf), (127 * 15 / 8 - step * 15 / 8) as i16);
        // Small magnitudes shrink the step back to its floor.
        for _ in 0..20 {
            d.nibble(0);
        }
        assert_eq!(d.step, STEP_MIN);
    }

    #[test]
    fn clamps() {
        let mut d = Decoder::default();
        let s: Vec<i16> = (0..64).map(|_| d.nibble(7)).collect();
        assert_eq!(*s.last().unwrap(), i16::MAX);
        assert_eq!(d.step, STEP_MAX);
        // 0 (+15, the step stays at its floor), then 7 (+127·15/8).
        assert_eq!(decode(&[0x70]), vec![15, 15 + 238]);
    }
}
