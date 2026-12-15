//! `wrap_tables` — T3(C5d3b): the machinery the wrap cache stores.
//!
//! Two pieces, both pure cost (they never choose a layout number the reference would not):
//!
//! * [`PenTable`] — the quantized advance table of one string, built by exactly the arithmetic of
//!   [`super::cal_wrap::quantized_width`] (see there for the model and why pen positions are the
//!   running sum of `round` of the T2 measures of string PREFIXES), extended one character at a
//!   time so a candidate line is a lookup instead of a re-walk. [`super::cal_wrap_cache`] keys
//!   tables by the string they were grown on, which is what keeps a line-start's own prefix
//!   measures (the model is pair-local: `measure("a b")` does not contain `measure(" ")`) from
//!   ever being read out of another string's table.
//! * [`KeyBuilder`] — a four-lane FNV-1a stream that produces the 256-bit keys of that cache's
//!   height memo. Four independent lanes make a collision between two real chip inputs a
//!   1-in-2^256 event rather than the 1-in-2^64 a single lane would give.
use super::cal_wrap::Measure;

/// FNV-1a over the key material (no dependency; same identity assumption the frame oracle and
/// `measure_key` already make — see [`super::cal_wrap_cache`] for what a collision costs).
fn fnv(s: &str) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x1000_0000_01b3);
    }
    h
}

/// The pen-table key: content identity of the string plus everything that can change its shaping.
pub(crate) fn key_of(text: &str, stack: &str, weight: u32, px: f32, ls: f32) -> [u64; 4] {
    [fnv(text), fnv(stack), (weight as u64) << 32 | f32::to_bits(px) as u64, f32::to_bits(ls) as u64]
}

/// Streaming key builder for the [`WrapCache`] height memo (C5d3b). Four FNV-1a lanes, each with
/// its own multiplier, so the 256-bit key of a real input cannot collide with another one by
/// accident; [`crate::layout::calendar::cal_clamp`] builds keys by destructuring its inputs
/// exhaustively, so a new field cannot silently stay out of a key.
#[derive(Clone, Debug, Default)]
pub struct KeyBuilder {
    k: [u64; 4],
}

const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

impl KeyBuilder {
    pub fn new() -> Self {
        KeyBuilder { k: [0xcbf2_9ce4_8422_2325; 4] }
    }

    pub fn byte(&mut self, b: u8) {
        for i in 0..4 {
            self.k[i] ^= b as u64;
            self.k[i] = self.k[i].wrapping_mul(FNV_PRIME + 2 * i as u64);
        }
    }

    pub fn bytes(&mut self, s: &[u8]) {
        for &b in s {
            self.byte(b);
        }
    }

    /// Tagged byte, so `("a","bc")` and `("ab","c")` key apart.
    pub fn sep(&mut self) {
        self.byte(0xff);
    }

    pub fn u64(&mut self, v: u64) {
        let mut x = v;
        for _ in 0..8 {
            self.byte(x as u8);
            x >>= 8;
        }
    }

    pub fn u32(&mut self, v: u32) {
        self.u64(u64::from(v));
    }

    /// f64 identity: -0.0 and +0.0 key apart (they are different inputs, and NaN keys are stable).
    pub fn f64(&mut self, v: f64) {
        self.u64(v.to_bits());
    }

    pub fn f32(&mut self, v: f32) {
        self.u64(u64::from(v.to_bits()));
    }

    pub fn bool(&mut self, v: bool) {
        self.byte(u8::from(v));
    }

    pub fn finish(&self) -> [u64; 4] {
        self.k
    }
}

/// The quantized pen table of ONE piece: `table[j]` = the WebKit-quantized width of the first `j`
/// characters of the string it was grown on, built by the reference arithmetic (module header).
/// Grows lazily to the furthest probe of the line.
#[derive(Clone, Debug)]
pub struct PenTable {
    table: Vec<f64>,
    /// raw T2 width of `piece[..grown]` (the telescoping base for the next difference).
    raw_last: f64,
    grown: usize,
    /// byte offset in the piece of character `grown` (prefix slices are subslices: no per-probe
    /// String allocation).
    next_byte: usize,
}

impl PenTable {
    pub fn new() -> Self {
        PenTable { table: vec![0.0], raw_last: 0.0, grown: 0, next_byte: 0 }
    }

    /// Reset for a new piece, keeping the allocation (the breaker builds one table per line).
    pub fn reset(&mut self) {
        self.table.truncate(1);
        self.raw_last = 0.0;
        self.grown = 0;
        self.next_byte = 0;
    }

    /// The quantized width of `piece[..want]` (characters), extending the table if needed.
    /// `want` <= the piece's character count. A table belongs to the piece it was grown on: call
    /// [`PenTable::reset`] before switching pieces ([`WrapCache`] keys by piece, so its entries
    /// never mix).
    pub fn pen(&mut self, piece: &str, stack: &str, weight: u32, px: f32, ls: f32, want: usize, measure: Measure) -> f64 {
        let ls64 = f64::from(ls);
        let mut bo = self.next_byte;
        while self.grown < want {
            let ch = piece[bo..].chars().next().expect("pen table: 'want' past the end of the piece");
            bo += ch.len_utf8();
            let raw = measure(&piece[..bo], stack, weight, px, ls);
            let d = if self.grown == 0 { raw } else { raw - self.raw_last };
            let next = self.table[self.grown] + d.round() + ls64;
            self.table.push(next);
            self.raw_last = raw;
            self.grown += 1;
            self.next_byte = bo;
        }
        self.table[want]
    }

    /// Grow the WHOLE table in one step from the piece's raw prefix widths
    /// (`raws[j-1]` = the T2 width of `piece[..j]`, e.g. from `Replay::prefix_widths`, C5d3c).
    /// The loop below is `pen()`'s arithmetic statement for statement with `raw` read from the
    /// array instead of from a per-prefix measure, so a table grown this way is bit-identical to
    /// one grown character by character from the same seam (the equivalence gate holds it against
    /// `quantized_width`). Caller guarantees a reset table.
    pub(crate) fn grow_with(&mut self, piece: &str, raws: &[f32], ls: f32) {
        let ls64 = f64::from(ls);
        for &r in raws {
            let raw = f64::from(r);
            let d = if self.grown == 0 { raw } else { raw - self.raw_last };
            let next = self.table[self.grown] + d.round() + ls64;
            self.table.push(next);
            self.raw_last = raw;
            self.grown += 1;
        }
        self.next_byte = piece.len();
    }

    /// Characters measured so far (gate diagnostic).
    pub fn grown(&self) -> usize { self.grown }

    pub(crate) fn bytes(&self) -> usize { self.table.capacity() * std::mem::size_of::<f64>() + 3 * std::mem::size_of::<usize>() }
}

impl Default for PenTable {
    fn default() -> Self {
        PenTable::new()
    }
}
