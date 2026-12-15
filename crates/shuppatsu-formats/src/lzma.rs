//! Raw LZMA decompression (the LZMA1 stream without an `.lzma` or `.xz` header), for the `cdlz`
//! hunks of a CHD image ([`crate::chd`]). Hand-written to stay within the dependency allowlist,
//! after the LZMA specification in the LZMA SDK (`lzma-specification.txt`).
//!
//! The caller gives the literal and position properties and the exact output size, as a CHD
//! does; the stream needs no end marker, and one that comes ends it. The output buffer is the
//! dictionary, so the dictionary size never matters.

use crate::error::{FormatError, Result};

const WHAT: &str = "lzma";

fn bad(detail: &str) -> FormatError {
    FormatError::invalid(WHAT, detail)
}

/// The literal context, literal position and position bits (`lc`, `lp`, `pb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Props {
    pub lc: u32,
    pub lp: u32,
    pub pb: u32,
}

impl Props {
    /// The encoder's defaults, which a CHD's LZMA codec uses: lc 3, lp 0, pb 2.
    pub const DEFAULT: Self = Self {
        lc: 3,
        lp: 0,
        pb: 2,
    };
}

const PROB_INIT: u16 = 1 << 10;
const STATES: usize = 12;
const POS_STATES_MAX: usize = 1 << 4;
const END_POS_MODEL: u32 = 14;
const FULL_DISTANCES: usize = 128;
const ALIGN_BITS: u32 = 4;
const MATCH_MIN: usize = 2;

/// The range decoder.
struct Range<'a> {
    input: &'a [u8],
    pos: usize,
    range: u32,
    code: u32,
    overrun: bool,
}

impl<'a> Range<'a> {
    fn new(input: &'a [u8]) -> Result<Self> {
        if input.len() < 5 {
            return Err(bad("stream shorter than its 5-byte start"));
        }
        if input[0] != 0 {
            return Err(bad("the stream's first byte is not 0"));
        }
        let code = u32::from_be_bytes([input[1], input[2], input[3], input[4]]);
        Ok(Self {
            input,
            pos: 5,
            range: u32::MAX,
            code,
            overrun: false,
        })
    }

    fn next_byte(&mut self) -> u8 {
        match self.input.get(self.pos) {
            Some(&b) => {
                self.pos += 1;
                b
            }
            None => {
                self.overrun = true;
                0
            }
        }
    }

    fn normalize(&mut self) {
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = (self.code << 8) | u32::from(self.next_byte());
        }
    }

    fn bit(&mut self, prob: &mut u16) -> u32 {
        let bound = (self.range >> 11) * u32::from(*prob);
        let bit = if self.code < bound {
            self.range = bound;
            *prob += ((1 << 11) - *prob) >> 5;
            0
        } else {
            self.range -= bound;
            self.code -= bound;
            *prob -= *prob >> 5;
            1
        };
        self.normalize();
        bit
    }

    fn direct(&mut self, count: u32) -> u32 {
        let mut res = 0u32;
        for _ in 0..count {
            self.range >>= 1;
            self.code = self.code.wrapping_sub(self.range);
            let t = 0u32.wrapping_sub(self.code >> 31);
            self.code = self.code.wrapping_add(self.range & t);
            self.normalize();
            res = (res << 1).wrapping_add(t.wrapping_add(1));
        }
        res
    }

    /// A `count`-bit symbol, most significant bit first; `probs` has `1 << count` entries.
    fn tree(&mut self, probs: &mut [u16], count: u32) -> u32 {
        let mut m = 1usize;
        for _ in 0..count {
            m = (m << 1) + self.bit(&mut probs[m]) as usize;
        }
        (m - (1 << count)) as u32
    }

    /// A `count`-bit symbol, least significant bit first.
    fn tree_reverse(&mut self, probs: &mut [u16], count: u32) -> u32 {
        let mut m = 1usize;
        let mut sym = 0u32;
        for i in 0..count {
            let bit = self.bit(&mut probs[m]);
            m = (m << 1) + bit as usize;
            sym |= bit << i;
        }
        sym
    }
}

/// Match-length probabilities.
struct Len {
    choice: u16,
    choice2: u16,
    low: [[u16; 8]; POS_STATES_MAX],
    mid: [[u16; 8]; POS_STATES_MAX],
    high: [u16; 256],
}

impl Len {
    fn new() -> Self {
        Self {
            choice: PROB_INIT,
            choice2: PROB_INIT,
            low: [[PROB_INIT; 8]; POS_STATES_MAX],
            mid: [[PROB_INIT; 8]; POS_STATES_MAX],
            high: [PROB_INIT; 256],
        }
    }

    fn decode(&mut self, rc: &mut Range, pos_state: usize) -> usize {
        if rc.bit(&mut self.choice) == 0 {
            return rc.tree(&mut self.low[pos_state], 3) as usize;
        }
        if rc.bit(&mut self.choice2) == 0 {
            return 8 + rc.tree(&mut self.mid[pos_state], 3) as usize;
        }
        16 + rc.tree(&mut self.high, 8) as usize
    }
}

/// The byte `dist + 1` back from the end of `out`.
fn back(out: &[u8], dist: usize) -> Result<u8> {
    out.len()
        .checked_sub(dist + 1)
        .map(|i| out[i])
        .ok_or_else(|| bad("a match reaches before the output's start"))
}

/// Decompresses the LZMA stream at the start of `input` until `out` holds `out_len` bytes
/// (or an end marker), appending to `out`, which must be empty: it is the dictionary.
pub fn decompress(input: &[u8], props: Props, out_len: usize, out: &mut Vec<u8>) -> Result<()> {
    if props.lc > 8 || props.lp > 4 || props.pb > 4 {
        return Err(bad("properties out of range"));
    }
    if !out.is_empty() {
        return Err(bad("the output must start empty"));
    }
    out.reserve(out_len);
    let mut rc = Range::new(input)?;
    let pb_mask = (1usize << props.pb) - 1;
    let lp_mask = (1usize << props.lp) - 1;
    let mut literal = vec![PROB_INIT; 0x300 << (props.lc + props.lp)];
    let mut is_match = [PROB_INIT; STATES * POS_STATES_MAX];
    let mut is_rep = [PROB_INIT; STATES];
    let mut is_rep_g0 = [PROB_INIT; STATES];
    let mut is_rep_g1 = [PROB_INIT; STATES];
    let mut is_rep_g2 = [PROB_INIT; STATES];
    let mut is_rep0_long = [PROB_INIT; STATES * POS_STATES_MAX];
    let mut pos_slot = [[PROB_INIT; 64]; 4];
    let mut pos_special = [PROB_INIT; 1 + FULL_DISTANCES - END_POS_MODEL as usize];
    let mut align = [PROB_INIT; 1 << ALIGN_BITS];
    let mut len_dec = Len::new();
    let mut rep_len_dec = Len::new();
    let mut state = 0usize;
    let mut reps = [0usize; 4];

    while out.len() < out_len {
        let pos = out.len();
        let pos_state = pos & pb_mask;
        if rc.bit(&mut is_match[(state << 4) + pos_state]) == 0 {
            let prev = out.last().copied().unwrap_or(0);
            let lit_state = ((pos & lp_mask) << props.lc) + (usize::from(prev) >> (8 - props.lc));
            let probs = &mut literal[0x300 * lit_state..0x300 * (lit_state + 1)];
            let mut symbol = 1usize;
            if state >= 7 {
                let mut match_byte = usize::from(back(out, reps[0])?);
                while symbol < 0x100 {
                    let match_bit = (match_byte >> 7) & 1;
                    match_byte <<= 1;
                    let bit = rc.bit(&mut probs[((1 + match_bit) << 8) + symbol]) as usize;
                    symbol = (symbol << 1) | bit;
                    if match_bit != bit {
                        break;
                    }
                }
            }
            while symbol < 0x100 {
                symbol = (symbol << 1) | rc.bit(&mut probs[symbol]) as usize;
            }
            out.push((symbol - 0x100) as u8);
            state = match state {
                0..=3 => 0,
                4..=9 => state - 3,
                _ => state - 6,
            };
            continue;
        }
        let len;
        if rc.bit(&mut is_rep[state]) != 0 {
            if pos == 0 {
                return Err(bad("a repeated match before any output"));
            }
            if rc.bit(&mut is_rep_g0[state]) == 0 {
                if rc.bit(&mut is_rep0_long[(state << 4) + pos_state]) == 0 {
                    state = if state < 7 { 9 } else { 11 };
                    out.push(back(out, reps[0])?);
                    continue;
                }
            } else {
                let dist;
                if rc.bit(&mut is_rep_g1[state]) == 0 {
                    dist = reps[1];
                } else {
                    if rc.bit(&mut is_rep_g2[state]) == 0 {
                        dist = reps[2];
                    } else {
                        dist = reps[3];
                        reps[3] = reps[2];
                    }
                    reps[2] = reps[1];
                }
                reps[1] = reps[0];
                reps[0] = dist;
            }
            len = rep_len_dec.decode(&mut rc, pos_state);
            state = if state < 7 { 8 } else { 11 };
        } else {
            reps[3] = reps[2];
            reps[2] = reps[1];
            reps[1] = reps[0];
            len = len_dec.decode(&mut rc, pos_state);
            state = if state < 7 { 7 } else { 10 };
            let len_state = len.min(3);
            let slot = rc.tree(&mut pos_slot[len_state], 6);
            let dist = if slot < 4 {
                slot
            } else {
                let direct = (slot >> 1) - 1;
                let base = (2 | (slot & 1)) << direct;
                if slot < END_POS_MODEL {
                    base + rc.tree_reverse(&mut pos_special[(base - slot) as usize..], direct)
                } else {
                    let high = rc.direct(direct - ALIGN_BITS) << ALIGN_BITS;
                    base.wrapping_add(high)
                        .wrapping_add(rc.tree_reverse(&mut align, ALIGN_BITS))
                }
            };
            if dist == u32::MAX {
                break; // the end marker
            }
            reps[0] = dist as usize;
            if reps[0] >= pos {
                return Err(bad("a match reaches before the output's start"));
            }
        }
        let len = len + MATCH_MIN;
        if out.len() + len > out_len {
            return Err(bad("a match runs past the expected size"));
        }
        let from = pos
            .checked_sub(reps[0] + 1)
            .ok_or_else(|| bad("a match reaches before the output's start"))?;
        for i in 0..len {
            out.push(out[from + i]);
        }
    }
    if rc.overrun {
        return Err(bad("the stream ends early"));
    }
    if out.len() != out_len {
        return Err(bad("an end marker before the expected size"));
    }
    Ok(())
}
