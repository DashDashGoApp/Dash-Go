//! `cal_wrap_cache` — T3(C5d3b): the quantized ADVANCE TABLE the chip line-breaker runs on.
//!
//! The breaker needs the WebKit-quantized pen of every candidate line `chars[s..e]` (the C5d2
//! model in [`super::cal_wrap::quantized_width`]: pen = running sum of `round` of the T2 measures
//! of the string PREFIXES of the piece). Measuring that piece by piece re-walked those prefixes
//! for every probe, i.e. one full shaping pass per character per probe and O(len²) per title; the
//! whole-calendar chip pass was ~20 s (base) / ~40 s (compact) on the dev device. A table turns that
//! into one shaping pass per character of the line, once: `table[j] = quantized_width(tail[..j])`,
//! so a candidate line is a lookup (`table[e-s]`) and repeated renders reuse the table instead of
//! re-shaping. On top of the tables, [`WrapCache`] also memoises the clamp's answer per chip, which
//! is what makes a steady-state calendar render shape nothing (1.1 ms p95 for 460 chips on
//! the dev device, from 20-41 s on the same box).
//!
//! Why the numbers cannot move: the table is BUILT by exactly the same arithmetic the reference
//! does — raw measures of `tail[..1..=j]` in that order, pen = pen[j-1] + `round(raw_j - raw_{j-1})`
//! (the first character's raw advance is rounded too) + `letter-spacing` per character, so a table
//! entry is bit-for-bit the value `quantized_width(tail[..j])` returns
//! (`tests/layout_cal_wrap_equiv.rs` asserts it over the whole C5d2 corpus and the C5d3a scene).
//! The table is per piece START: a slice measured from `s` has its own prefix measures (that is
//! what makes the model pair-local), so a line-start's tail is keyed by its own string, not
//! indexed out of one whole-title pass.
//!
//! [`WrapCache`] memoises those tables (and the whole-piece raw widths the width bracket needs)
//! across calls, exactly like `Replay::measure_cached`: eviction and hash collisions are
//! cost-only — a missing or colliding entry rebuilds the same numbers, so the cache is never a
//! look. Keys are content (text + stack + weight + px + ls); a key collision falls back to the
//! uncached computation instead of trusting the hash.
use std::collections::HashMap;

use super::cal_clamp::ChipClamp;
use super::cal_wrap::{trim_trailing_spaces, Measure, Run};
use super::wrap_tables::{key_of, PenTable};

/// Slack that keeps the [`line_fits`] bracket conservative: accumulating `round` over a title's
/// characters drifts by < 1e-10 px, so 1e-6 can never flip a decision the exact table would.
const BOUND_SLACK: f64 = 1e-6;

/// How far past the table a probe must reach before bracketing it (one cached full-piece raw
/// measure) beats extending the table (one prefix measure per missing character).
const BRACKET_AHEAD: usize = 6;

/// Does `chars[s..e]` (trailing spaces hanging, so the trimmed piece is what overflows) fit
/// `budget`? Exact: the table pen it consults is the value the reference compares, and the bracket
/// it shortcuts on provably contains that pen — consecutive prefix-measure differences telescope
/// to the piece's raw width and `round` moves a term by ±1/2, so for `m` characters
/// `raw + m·(ls − 1/2) <= pen <= raw + m·(ls + 1/2)`. Bracketed only for a probe more than
/// [`BRACKET_AHEAD`] characters past the table, where that one (memoised) measure is cheaper than
/// growing the table that far. `grown` is how far the caller's table for this line start reaches.
pub(crate) fn line_fits(
    title: &Run,
    chars: &[char],
    bytes: &[u32],
    s: usize,
    e: usize,
    budget: f64,
    grown: &mut usize,
    cache: &mut WrapCache,
    measure: Measure,
) -> bool {
    let t = trim_trailing_spaces(chars, s, e);
    if t == s {
        return 0.0 <= budget; // the reference measures an empty piece as pen 0
    }
    let tail = &title.text[bytes[s] as usize..];
    let want = t - s;
    if want > *grown + BRACKET_AHEAD {
        let m = want as f64;
        let lsf = f64::from(title.ls);
        let raw = cache.raw(&tail[..(bytes[t] - bytes[s]) as usize], title.stack, title.weight, title.px, title.ls, measure);
        if raw + m * (lsf + 0.5) + BOUND_SLACK <= budget {
            return true;
        }
        if raw + m * (lsf - 0.5) - BOUND_SLACK > budget {
            return false;
        }
    }
    *grown = (*grown).max(want);
    cache.pen(tail, title.stack, title.weight, title.px, title.ls, want, measure) <= budget
}

/// Default table budget. The 13-week scene's tails at both viewports (every line start of every
/// title, under 1 k tables of ~40 chars) fit in well under this, so a warm pass evicts nothing;
/// the budget only bounds pathological title sets (each evicted table just gets rebuilt).
pub const DEFAULT_WRAP_BUDGET: usize = 4 << 20;

#[derive(Debug)]
struct Entry {
    /// The keyed string, kept so a hash collision cannot hand back another piece's table.
    text: String,
    pen: PenTable,
    /// T2 width of the WHOLE keyed string (unrounded), measured on demand: the width bracket's
    /// input, so the whole-remainder question at the head of every line costs one shaping pass
    /// cold and nothing warm.
    raw_full: f64,
    raw_known: bool,
    stamp: u64,
}

/// Byte-budgeted LRU of quantized pen tables + whole-piece raw widths, keyed by
/// (text, stack, weight, px, ls).
#[derive(Debug)]
pub struct WrapCache {
    map: HashMap<[u64; 4], Entry>,
    /// Chip-height memo (C5d3b): the clamp's result keyed by EVERY input it reads (see
    /// `ChipCtx::height_key`). The calendar's titles and budgets are identical between renders, so
    /// a warm pass does one key build + one lookup per chip and walks no line at all. Evicting an
    /// entry only recomputes it, and the equivalence test proves a memoised height is the height
    /// the uncached path returns.
    heights: HashMap<[u64; 4], (ChipClamp, u64)>,
    height_bytes: usize,
    budget: usize,
    bytes: usize,
    stamp: u64,
    evictions: usize,
    /// C5d3c prefix-width source, installed by the owner of the cache (see [`WrapCache::with_prefix_source`]).
    pfx: Option<PrefixSource>,
    pfx_pieces: u64,
    pfx_fallbacks: u64,
}

/// Boxed so the derived `Debug` on [`WrapCache`] keeps working (a bare `dyn FnMut` is not `Debug`).
struct PrefixSource(Box<dyn FnMut(&str, &str, u32, f32, f32) -> Option<(Vec<f32>, u32)>>);
impl std::fmt::Debug for PrefixSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("prefix-source")
    }
}

impl Default for WrapCache {
    fn default() -> Self {
        WrapCache::new()
    }
}

impl WrapCache {
    pub fn new() -> Self {
        WrapCache::with_budget(DEFAULT_WRAP_BUDGET)
    }

    pub fn with_budget(budget: usize) -> Self {
        WrapCache { map: HashMap::new(), heights: HashMap::new(), height_bytes: 0, budget, bytes: 0, stamp: 0, evictions: 0, pfx: None, pfx_pieces: 0, pfx_fallbacks: 0 }
    }

    /// C5d3c: attach a prefix-width source — `f(piece, ..) = Some((w, fallbacks))` where `w[j]`
    /// is the seam's T2 width of `piece[..j]` (`w[0] == 0.0`, length = chars + 1), e.g.
    /// `Replay::prefix_widths` (ONE shaping pass per piece instead of one per prefix; `None`
    /// bails to per-prefix measuring). It must measure with the SAME font state as the `Measure`
    /// seam the cache is used with — a mismatch is a wrong number, not a cost-only cache miss.
    pub fn with_prefix_source(budget: usize, f: impl FnMut(&str, &str, u32, f32, f32) -> Option<(Vec<f32>, u32)> + 'static) -> Self {
        let mut c = Self::with_budget(budget);
        c.pfx = Some(PrefixSource(Box::new(f)));
        c
    }

    /// (pieces primed, prefix widths answered by a direct measure) — C5d3c gate/bench diagnostic.
    pub fn prefix_stats(&self) -> (u64, u64) {
        (self.pfx_pieces, self.pfx_fallbacks)
    }

    /// Fill a fresh entry in ONE step from the prefix source: the whole quantized pen table via
    /// [`PenTable::grow_with`] (bit-identical to `pen()`'s loop) plus `w[n]` as the entry's raw
    /// full-piece width. False = bailed; `pen()`/`raw()` then walk per-prefix as before.
    fn prime(&mut self, key: [u64; 4], piece: &str, stack: &str, weight: u32, px: f32, ls: f32) -> bool {
        let Some(f) = self.pfx.as_mut().map(|s| s.0.as_mut()) else { return false };
        let Some((widths, fb)) = f(piece, stack, weight, px, ls) else { return false };
        if widths[0] != 0.0 || widths.len() - 1 != piece.chars().count() {
            return false; // not the contract: fall back to the seam, never guess
        }
        self.pfx_pieces += 1;
        self.pfx_fallbacks += fb as u64;
        let e = self.map.get_mut(&key).unwrap();
        e.pen.grow_with(piece, &widths[1..], ls);
        e.raw_full = f64::from(widths[widths.len() - 1]);
        e.raw_known = true;
        true
    }

    /// The quantized width of `piece[..want]` (chars), memoised. Deterministic: a rebuilt or
    /// uncached-on-collision entry computes the same numbers a cached one holds.
    pub fn pen(&mut self, piece: &str, stack: &str, weight: u32, px: f32, ls: f32, want: usize, measure: Measure) -> f64 {
        let key = key_of(piece, stack, weight, px, ls);
        let Some(before) = self.touch(key, piece) else {
            // Hash collision (1e-19-scale, never observed): compute without caching. The same
            // arithmetic, so the caller cannot tell the difference.
            let mut t = PenTable::new();
            return t.pen(piece, stack, weight, px, ls, want, measure);
        };
        if self.map.get(&key).unwrap().pen.grown() == 0 {
            self.prime(key, piece, stack, weight, px, ls); // C5d3c: one pass, whole table
        }
        let v = self.map.get_mut(&key).unwrap().pen.pen(piece, stack, weight, px, ls, want, measure);
        self.settle(key, before);
        v
    }

    /// The unrounded T2 width of the whole keyed string, memoised in the same entry as its table
    /// (the width bracket's input, see [`line_fits`]).
    pub fn raw(&mut self, piece: &str, stack: &str, weight: u32, px: f32, ls: f32, measure: Measure) -> f64 {
        let key = key_of(piece, stack, weight, px, ls);
        let Some(before) = self.touch(key, piece) else { return measure(piece, stack, weight, px, ls) };
        if self.map.get(&key).unwrap().pen.grown() == 0 && !self.map.get(&key).unwrap().raw_known {
            self.prime(key, piece, stack, weight, px, ls); // fills raw_full too, when possible
        }
        let e = self.map.get_mut(&key).unwrap();
        if e.raw_known {
            let v = e.raw_full;
            self.settle(key, before);
            return v;
        }
        e.raw_full = measure(piece, stack, weight, px, ls);
        e.raw_known = true;
        let v = e.raw_full;
        self.settle(key, before);
        v
    }

    /// Look the entry up (creating it) and stamp it most-recently-used. Returns the entry's byte
    /// cost BEFORE the caller's work (0 for a fresh entry), or `None` when the slot is already
    /// held by a different string (key collision).
    fn touch(&mut self, key: [u64; 4], piece: &str) -> Option<usize> {
        self.stamp += 1;
        let stamp = self.stamp;
        let before = match self.map.entry(key) {
            std::collections::hash_map::Entry::Occupied(o) => {
                let e = o.into_mut();
                if e.text != piece {
                    return None;
                }
                let b = entry_bytes(e);
                e.stamp = stamp;
                b
            }
            std::collections::hash_map::Entry::Vacant(v) => {
                v.insert(Entry { text: piece.to_string(), pen: PenTable::new(), raw_full: 0.0, raw_known: false, stamp });
                0
            }
        };
        Some(before)
    }

    /// Account the entry's growth against the budget, then evict if it overflowed.
    fn settle(&mut self, key: [u64; 4], before: usize) {
        if let Some(e) = self.map.get(&key) {
            self.bytes += entry_bytes(e).saturating_sub(before);
        }
        self.evict();
    }

    /// Least-recently-used eviction down to the budget (cost-only, see the module header).
    fn evict(&mut self) {
        while self.bytes > self.budget && self.map.len() > 1 {
            let victim = self.map.iter().min_by(|a, b| a.1.stamp.cmp(&b.1.stamp)).map(|(k, _)| *k);
            match victim {
                Some(k) => {
                    if let Some(e) = self.map.remove(&k) {
                        self.bytes = self.bytes.saturating_sub(entry_bytes(&e));
                        self.evictions += 1;
                    }
                }
                None => break,
            }
        }
    }

    /// The held chip height for `key`, stamped as most recently used.
    pub fn height(&mut self, key: &[u64; 4]) -> Option<ChipClamp> {
        self.stamp += 1;
        let stamp = self.stamp;
        self.heights.get_mut(key).map(|(h, s)| {
            *s = stamp;
            *h
        })
    }

    /// Memoise a chip height computed by the caller for `key` (see [`WrapCache::height`]).
    pub fn record_height(&mut self, key: [u64; 4], h: ChipClamp) {
        self.stamp += 1;
        let stamp = self.stamp;
        if self.heights.insert(key, (h, stamp)).is_none() {
            self.height_bytes += HEIGHT_ENTRY_BYTES;
        }
        self.evict_heights();
    }

    /// Height entries are fixed-size, so the bookkeeping is a constant (no `String` in the key
    /// payload; the key itself carries the identity).
    fn evict_heights(&mut self) {
        while self.bytes + self.height_bytes > self.budget && self.heights.len() > 1 {
            let victim = self.heights.iter().min_by(|a, b| a.1 .1.cmp(&b.1 .1)).map(|(k, _)| *k);
            match victim {
                Some(k) => {
                    if self.heights.remove(&k).is_some() {
                        self.height_bytes = self.height_bytes.saturating_sub(HEIGHT_ENTRY_BYTES);
                        self.evictions += 1;
                    }
                }
                None => break,
            }
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
        self.heights.clear();
        self.bytes = 0;
        self.height_bytes = 0;
    }

    /// (name, bytes held, entries, evictions so far) — mirrors `measure_cache_usage`. Bytes cover
    /// both the tables and the height memo.
    pub fn usage(&self) -> (&'static str, usize, usize, usize) {
        ("wrap-tables", self.bytes + self.height_bytes, self.map.len() + self.heights.len(), self.evictions)
    }

    /// Height-memo entries held (gate/bench diagnostic).
    pub fn heights_held(&self) -> usize {
        self.heights.len()
    }
}

/// Height-memo entry cost: the 256-bit key, the ChipClamp, an LRU stamp and map overhead.
const HEIGHT_ENTRY_BYTES: usize = 128;

fn entry_bytes(e: &Entry) -> usize {
    e.text.capacity() + e.pen.bytes() + 8 + 4 * std::mem::size_of::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monotone synthetic measure: 7.3 px per char (never whole, so the rounding is visible).
    fn m(t: &str, _s: &str, _w: u32, _p: f32, _l: f32) -> f64 {
        t.chars().count() as f64 * 7.3
    }

    /// The table IS `quantized_width`'s arithmetic: pen[j] = pen[j-1] + `round` of the prefix
    /// difference (the first raw advance is rounded too) + `letter-spacing` after every character.
    #[test]
    fn table_is_the_running_round_of_prefix_differences() {
        let mut c = WrapCache::new();
        let mut mv = m;
        let piece = "alpha-bravo 12";
        for ls in [0.0f32, 0.5] {
            let mut pen = 0.0f64;
            let mut raw_prev = 0.0f64;
            for j in 0..piece.chars().count() {
                let upto: String = piece.chars().take(j + 1).collect();
                let raw = m(&upto, "s", 700, 19.0, ls);
                pen += (if j == 0 { raw } else { raw - raw_prev }).round() + f64::from(ls);
                raw_prev = raw;
                assert_eq!(c.pen(piece, "s", 700, 19.0, ls, j + 1, &mut mv), pen, "ls {ls} j {j}");
            }
        }
        // The raw memo is the seam width of the whole string, measured once per key.
        let mut n = 0usize;
        let mut cnt = |t: &str, s: &str, w: u32, p: f32, l: f32| -> f64 {
            n += 1;
            m(t, s, w, p, l)
        };
        assert_eq!(c.raw(piece, "s", 700, 19.0, 0.0, &mut cnt), m(piece, "s", 700, 19.0, 0.0));
        assert_eq!(c.raw(piece, "s", 700, 19.0, 0.0, &mut cnt), m(piece, "s", 700, 19.0, 0.0));
        assert_eq!(n, 1, "the raw memo re-measured the same key");
    }

    /// A starved budget is cost-only: every width is the number the roomy cache computes (rebuilt
    /// entries are identical), and the default budget must evict nothing in a normal lifecycle.
    #[test]
    fn starved_budget_stays_identical_and_evicts() {
        let mut tiny = WrapCache::with_budget(96);
        let mut big = WrapCache::new();
        let mut mv = m;
        for i in 0..40 {
            let piece = format!("token{i} alpha bravo");
            for w in [1usize, 3, 7, 12] {
                let a = tiny.pen(&piece, "s", 700, 19.0, 0.0, w, &mut mv);
                let b = big.pen(&piece, "s", 700, 19.0, 0.0, w, &mut mv);
                assert_eq!(a, b, "starved budget changed a width");
                let ra = tiny.raw(&piece, "s", 700, 19.0, 0.0, &mut mv);
                let rb = big.raw(&piece, "s", 700, 19.0, 0.0, &mut mv);
                assert_eq!(ra, rb, "starved budget changed a raw width");
            }
        }
        assert!(tiny.usage().3 > 0, "expected evictions under a 96-byte budget");
        assert_eq!(big.usage().3, 0, "the default budget evicted during a normal lifecycle");
    }

    /// `PenTable::reset` reuses the allocation and must not carry state into the next piece.
    #[test]
    fn pen_table_reset_rebuilds() {
        let mut mv = m;
        let mut t = PenTable::new();
        let a = t.pen("alpha bravo", "s", 700, 19.0, 0.0, 11, &mut mv);
        t.reset();
        assert_eq!(t.grown(), 0);
        assert_eq!(t.pen("bravo alpha", "s", 700, 19.0, 0.0, 11, &mut mv), a, "same length, same synthetic width");
        t.reset();
        assert_eq!(t.pen("x", "s", 700, 19.0, 0.0, 1, &mut mv), 7.0, "grown from a reset table");
    }
}
