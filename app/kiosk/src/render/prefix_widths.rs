// C5d3c: every string-PREFIX width of a piece, from TWO shaping passes (not one per prefix).
//
// `Replay::measure(text)` is `acc[n]` where `acc[k+1] = (acc[k] + adv[k]) + ls` over the
// per-character `measured` advances of shaping `text` itself (measure.rs). The calendar wrap
// tables (cal_wrap_cache) read that once per prefix — O(len^2) shaping per piece, ~2.6 s of the
// cold chip-layout pass on the dev device. Here the same numbers come out of TWO passes over the
// piece, because the prefix recursion only needs one extra number per step: the advance the
// piece's LAST character takes when the run ENDS there (T_i); every earlier character k of the
// prefix takes exactly what the full piece gives it (M_k), since its own cluster and the glyph
// after it are unchanged by dropping characters to its right. Hence
// `w_j = (A_{j-1} + T_{j-1}) + ls`, A_k the identical running sum over M — same f32 add order,
// so bit-identical, gate `tests/layout_cal_prefix_widths.rs` (`to_bits()` per prefix).
//
// Pass A shapes like `measure` does (kerning on) and gives the M's via the very same
// `advances_from`. Pass B is the same piece with the `kern` feature off (textrun.rs
// `shape_plan_kern`): swash forms every shaped advance as `(GPOS pair offset + unscaled hmtx) *
// (px/upem)` in one f32 chain, so a pass-B cluster advance is exactly the run-end value — the
// pass-B cluster and the prefix's last cluster share glyphs, span, and scale, so the values are
// bit-equal, and T_i is the same `advances_from` split attribution of the pass-B cluster.
//
// Two branches stay exact without any measure call:
// * leading-whitespace prefixes (`j <= first non-space`): the primary pick skips spaces, so such
//   a prefix has NO primary face and every measured advance is 0 — its width is the identical
//   running `(acc + 0.0) + ls`, no shaping;
// * a char no cluster covers (unmapped/fallback): measured is always the paint-face standalone
//   `base[i]`, position-independent by construction (textrun.rs `advances_from` fallback rule).
// Everything else falls back to one real `measure` for THAT prefix only, counted:
// * a boundary cutting INTO a cluster (ligature/mark run truncated by the prefix);
// * a boundary whose cluster's span differs between pass A and pass B (contextual GSUB).
use super::Replay;

impl Replay {
    /// The widths of every string prefix of `text`: `w[j] == self.measure(&text[..j], ..).width`
    /// for `j` in `0..=len` (module header for the proof and the fallback classes).
    /// Returns `(widths, direct_measure_fallbacks)` — the fallback count is diagnostic only.
    pub fn prefix_widths(&mut self, text: &str, stack: &str, weight: u32, px: f32, ls: f32) -> (Vec<f32>, u32) {
        let chars: Vec<char> = text.chars().collect();
        let n = chars.len();
        let mut out: Vec<f32> = Vec::with_capacity(n + 1);
        out.push(0.0f32);
        if n == 0 {
            return (out, 0);
        }
        let plan = self.shape_plan(&chars, stack, weight, px);
        let m = self.advances_from(&plan).measured;
        let planb = self.shape_plan_kern(&chars, stack, weight, px, true);
        let mb = self.advances_from(&planb).measured;
        let bold = if plan.synth { self.bold_adv } else { 0.0f32 };
        // Which cluster shapes each char in each pass (None = fallback advance `base`).
        let mut cov: Vec<Option<usize>> = vec![None; n];
        for (ci, c) in plan.cl.iter().enumerate() {
            for k in c.lo..c.hi.min(n) {
                cov[k] = Some(ci);
            }
        }
        let mut covb: Vec<Option<usize>> = vec![None; n];
        for (ci, c) in planb.cl.iter().enumerate() {
            for k in c.lo..c.hi.min(n) {
                covb[k] = Some(ci);
            }
        }
        // Identical running sums over the pass-A attributions: `asnap[k]` = the measure acc of a
        // run that holds chars `..k` with every right context intact (i.e. `asnap[n] == measure(text)`).
        let mut asnap: Vec<f32> = Vec::with_capacity(n + 1);
        asnap.push(0.0f32);
        for k in 0..n {
            let prev = asnap[k];
            asnap.push((prev + m[k]) + ls);
        }
        let ws = chars.iter().position(|c| !c.is_whitespace()).unwrap_or(n);
        let mut acc_ws = 0.0f32; // the all-space-prefix running sum (advances are all 0.0 there)
        let mut fallbacks = 0u32;
        let mut bo = 0usize; // byte offset after char i (for the fallback prefix slices)
        for j in 1..=n {
            let i = j - 1;
            bo += chars[i].len_utf8();
            let w = if j <= ws {
                acc_ws = (acc_ws + 0.0f32) + ls; // exactly what measure accumulates with adv = 0.0
                acc_ws
            } else if j == n {
                // The prefix IS the piece: every char keeps its full right context.
                asnap[n]
            } else if let Some(ci) = cov[i] {
                let c = &plan.cl[ci];
                if c.hi < j {
                    unreachable!("cluster coverage"); // cov[i] implies c.hi > i
                } else if c.hi > j {
                    // Boundary cuts INTO the cluster: the truncated cluster may shape as a
                    // different one — answer this prefix directly.
                    fallbacks += 1;
                    self.measure(&text[..bo], stack, weight, px, ls).width
                } else {
                    // Boundary at a cluster END: the prefix's last cluster is exactly `c`
                    // without its right context, so chars `lo..j` take the kern-free pass-B
                    // attributions and everything before keeps the pass-A ones (their right
                    // contexts are intact). Require pass B to have shaped the same span.
                    let span_ok = covb[i].is_some_and(|bi| planb.cl[bi].lo == c.lo && planb.cl[bi].hi == c.hi);
                    if !span_ok {
                        fallbacks += 1;
                        self.measure(&text[..bo], stack, weight, px, ls).width
                    } else {
                        let mut x = asnap[c.lo];
                        for k in c.lo..j {
                            x = (x + mb[k]) + ls;
                        }
                        x
                    }
                }
            } else if covb[i].is_some() || plan.sk.iter().any(|&(lo, hi)| lo <= i && hi > j) {
                // No pass-A cluster, but pass B shaped a cluster here, or a cluster the primary
                // face could not shape (fallback spans) runs past the boundary — the truncated
                // cluster could shape as a kept one. Answer this prefix directly.
                fallbacks += 1;
                self.measure(&text[..bo], stack, weight, px, ls).width
            } else {
                // A char no cluster covers (unmapped/fallback/skipped-and-ended): its measured
                // value is always the paint-face standalone advance (advances_from fallback rule).
                let adv = plan.base[i] + bold; // the one f32 value `measured[i]` holds
                (asnap[i] + adv) + ls
            };
            out.push(w);
        }
        (out, fallbacks)
    }
}
