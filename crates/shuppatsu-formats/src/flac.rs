//! FLAC frame decoding, for the `cdfl` hunks of a CHD image ([`crate::chd`]). Hand-written to
//! stay within the dependency allowlist, after the FLAC format specification (RFC 9639).
//!
//! A CHD stores bare FLAC frames, with no `fLaC` signature or STREAMINFO; the caller knows
//! the channel count and how many samples to expect, and a frame header that refers to the
//! stream's values gets the CHD's (44.1 kHz, 16 bits, the given block size). Every subframe
//! type is decoded (constant, verbatim, fixed and LPC prediction, partitioned Rice residuals,
//! wasted bits, the three stereo decorrelations) for samples of up to 16 bits; the frames'
//! CRCs are not checked (the CHD checks each decoded hunk).

use crate::error::{FormatError, Result};

const WHAT: &str = "flac";

fn bad(detail: &str) -> FormatError {
    FormatError::invalid(WHAT, detail)
}

/// Bits most significant first.
struct Bits<'a> {
    input: &'a [u8],
    /// Position in bits.
    pos: usize,
}

impl<'a> Bits<'a> {
    fn take(&mut self, n: u32) -> Result<u32> {
        debug_assert!(n <= 32);
        let mut v = 0u64;
        let mut left = n;
        while left > 0 {
            let byte = *self
                .input
                .get(self.pos / 8)
                .ok_or_else(|| bad("frame runs past the input"))?;
            let avail = 8 - (self.pos % 8) as u32;
            let k = avail.min(left);
            let bits = (u32::from(byte) >> (avail - k)) & ((1 << k) - 1);
            v = (v << k) | u64::from(bits);
            self.pos += k as usize;
            left -= k;
        }
        Ok(v as u32)
    }

    fn signed(&mut self, n: u32) -> Result<i32> {
        if n == 0 {
            return Ok(0);
        }
        let v = self.take(n)?;
        Ok(((v << (32 - n)) as i32) >> (32 - n))
    }

    /// Zero bits before the next 1, which is consumed.
    fn unary(&mut self) -> Result<u32> {
        let mut count = 0u32;
        loop {
            let byte = *self
                .input
                .get(self.pos / 8)
                .ok_or_else(|| bad("frame runs past the input"))?;
            let rest = (byte << (self.pos % 8)) as u32 & 0xff;
            let avail = 8 - (self.pos % 8) as u32;
            if rest == 0 {
                count += avail;
                self.pos += avail as usize;
            } else {
                let zeros = rest.leading_zeros() - 24;
                count += zeros;
                self.pos += zeros as usize + 1;
                return Ok(count);
            }
        }
    }

    fn align(&mut self) {
        self.pos = self.pos.div_ceil(8) * 8;
    }
}

/// What the frames may leave to the stream's header.
#[derive(Debug, Clone, Copy)]
pub struct Stream {
    pub channels: usize,
    pub block_size: usize,
}

/// Decodes frames from the start of `input` until `samples` samples per channel have been
/// appended to `out` (interleaved). Returns the bytes the frames used.
pub fn decode(input: &[u8], stream: Stream, samples: usize, out: &mut Vec<i16>) -> Result<usize> {
    let mut bits = Bits { input, pos: 0 };
    let mut done = 0usize;
    let mut chans: Vec<Vec<i32>> = vec![Vec::new(); stream.channels];
    while done < samples {
        let block = frame(&mut bits, stream, &mut chans)?;
        if done + block > samples {
            return Err(bad("more samples than expected"));
        }
        for i in 0..block {
            for ch in &chans {
                let s = ch[i];
                out.push(i16::try_from(s).map_err(|_| bad("a sample beyond 16 bits"))?);
            }
        }
        done += block;
    }
    Ok(bits.pos / 8)
}

/// One frame into `chans`; returns its block size.
fn frame(bits: &mut Bits, stream: Stream, chans: &mut [Vec<i32>]) -> Result<usize> {
    if bits.take(15)? != 0x7ffc {
        return Err(bad("no frame sync"));
    }
    let _variable = bits.take(1)?;
    let bs_code = bits.take(4)?;
    let sr_code = bits.take(4)?;
    let assignment = bits.take(4)?;
    let size_code = bits.take(3)?;
    if bits.take(1)? != 0 {
        return Err(bad("reserved header bit set"));
    }
    // The coded frame or sample number (UTF-8 style); not needed.
    let first = bits.take(8)?;
    let extra = match first.leading_ones().saturating_sub(24) {
        0 => 0,
        n @ 2..=7 => n - 1,
        _ => return Err(bad("bad coded number")),
    };
    for _ in 0..extra {
        if bits.take(8)? >> 6 != 0b10 {
            return Err(bad("bad coded number"));
        }
    }
    let block = match bs_code {
        0 => stream.block_size,
        1 => 192,
        2..=5 => 576 << (bs_code - 2),
        6 => bits.take(8)? as usize + 1,
        7 => bits.take(16)? as usize + 1,
        _ => 256 << (bs_code - 8),
    };
    match sr_code {
        12 => {
            bits.take(8)?;
        }
        13 | 14 => {
            bits.take(16)?;
        }
        15 => return Err(bad("invalid sample rate")),
        _ => {}
    }
    let bps = match size_code {
        0 | 4 => 16,
        1 => 8,
        2 => 12,
        _ => return Err(bad("samples wider than 16 bits")),
    };
    bits.take(8)?; // header CRC-8
    let n = chans.len();
    let (count, kind) = match assignment {
        0..=7 => (assignment as usize + 1, 0),
        8..=10 => (2, assignment),
        _ => return Err(bad("reserved channel assignment")),
    };
    if count != n {
        return Err(bad("the channel count differs from the stream's"));
    }
    for (c, ch) in chans.iter_mut().enumerate() {
        let side = matches!((kind, c), (8, 1) | (9, 0) | (10, 1));
        subframe(bits, block, bps + u32::from(side), ch)?;
    }
    if kind != 0 {
        let (a, b) = chans.split_at_mut(1);
        let (a, b) = (&mut a[0], &mut b[0]);
        for i in 0..block {
            let (x, y) = (a[i], b[i]);
            (a[i], b[i]) = match kind {
                8 => (x, x - y),
                9 => (x + y, y),
                _ => {
                    let mid = (x << 1) | (y & 1);
                    ((mid + y) >> 1, (mid - y) >> 1)
                }
            };
        }
    }
    bits.align();
    bits.take(16)?; // frame CRC-16
    Ok(block)
}

const FIXED: [&[i64]; 5] = [&[], &[1], &[2, -1], &[3, -3, 1], &[4, -6, 4, -1]];

fn subframe(bits: &mut Bits, block: usize, bps: u32, out: &mut Vec<i32>) -> Result<()> {
    out.clear();
    if bits.take(1)? != 0 {
        return Err(bad("subframe padding bit set"));
    }
    let kind = bits.take(6)?;
    let wasted = if bits.take(1)? == 1 {
        bits.unary()? + 1
    } else {
        0
    };
    let bps = bps
        .checked_sub(wasted)
        .ok_or_else(|| bad("more wasted bits than bits"))?;
    match kind {
        0 => {
            let v = bits.signed(bps)?;
            out.resize(block, v);
        }
        1 => {
            for _ in 0..block {
                out.push(bits.signed(bps)?);
            }
        }
        8..=12 => {
            let order = (kind - 8) as usize;
            predicted(bits, block, bps, order, FIXED[order], 0, out)?;
        }
        32..=63 => {
            let order = (kind - 31) as usize;
            let mut warm = Vec::with_capacity(order);
            for _ in 0..order {
                warm.push(bits.signed(bps)?);
            }
            let precision = bits.take(4)? + 1;
            if precision == 16 {
                return Err(bad("invalid coefficient precision"));
            }
            let shift = bits.signed(5)?;
            if shift < 0 {
                return Err(bad("negative prediction shift"));
            }
            let mut coefs = Vec::with_capacity(order);
            for _ in 0..order {
                coefs.push(i64::from(bits.signed(precision)?));
            }
            out.extend_from_slice(&warm);
            residual_predict(bits, block, order, &coefs, shift as u32, out)?;
        }
        _ => return Err(bad("reserved subframe type")),
    }
    if wasted > 0 {
        for s in out.iter_mut() {
            *s <<= wasted;
        }
    }
    Ok(())
}

/// A fixed predictor: the warm-up samples, then the residual.
fn predicted(
    bits: &mut Bits,
    block: usize,
    bps: u32,
    order: usize,
    coefs: &[i64],
    shift: u32,
    out: &mut Vec<i32>,
) -> Result<()> {
    for _ in 0..order {
        out.push(bits.signed(bps)?);
    }
    residual_predict(bits, block, order, coefs, shift, out)
}

/// Decodes the residual and adds the prediction from `coefs` (newest sample first).
fn residual_predict(
    bits: &mut Bits,
    block: usize,
    order: usize,
    coefs: &[i64],
    shift: u32,
    out: &mut Vec<i32>,
) -> Result<()> {
    if order > block {
        return Err(bad("predictor order above the block size"));
    }
    let method = bits.take(2)?;
    let (param_bits, escape) = match method {
        0 => (4, 15),
        1 => (5, 31),
        _ => return Err(bad("reserved residual coding")),
    };
    let partition_order = bits.take(4)?;
    let partitions = 1usize << partition_order;
    if !block.is_multiple_of(partitions) || block / partitions < order {
        return Err(bad("bad residual partitioning"));
    }
    for p in 0..partitions {
        let n = block / partitions - if p == 0 { order } else { 0 };
        let param = bits.take(param_bits)?;
        if param == escape {
            let width = bits.take(5)?;
            for _ in 0..n {
                let r = bits.signed(width)?;
                push_predicted(out, coefs, shift, r);
            }
        } else {
            for _ in 0..n {
                let q = bits.unary()?;
                let low = bits.take(param)?;
                let u = q
                    .checked_shl(param)
                    .filter(|v| v >> param == q)
                    .ok_or_else(|| bad("a residual beyond 32 bits"))?
                    | low;
                let r = ((u >> 1) as i32) ^ -((u & 1) as i32);
                push_predicted(out, coefs, shift, r);
            }
        }
    }
    Ok(())
}

fn push_predicted(out: &mut Vec<i32>, coefs: &[i64], shift: u32, residual: i32) {
    let len = out.len();
    let mut sum = 0i64;
    for (j, &c) in coefs.iter().enumerate() {
        sum += c * i64::from(out[len - 1 - j]);
    }
    out.push((i64::from(residual) + (sum >> shift)) as i32);
}
