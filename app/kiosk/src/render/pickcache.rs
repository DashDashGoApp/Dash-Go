// FX41 (R14): the face-pick memo.
//
// `Replay::pick` is asked once PER CHARACTER of every text run — on the first paint of a run, on
// every re-measure, on every form-value paint. `fontreg::pick` re-split the CSS stack, trimmed and
// lowercased each token into fresh `String`s and then scored every face in the registry, per
// character. On the target A53 that is a handful of allocations and a registry scan for a question
// whose answer changes only with (faces, stack, weight, char).
//
// Two levels, matching the two costs:
//  * the PARSED family list of the last stack used (the common case: consecutive characters of one
//    run) — no allocation, one string compare;
//  * the ANSWER per (stack hash, weight, char), so a repeated stack across items (every run in the
//    kiosk comes from a handful of preset stacks) costs one map probe.
//
// Purity: the answer is a function of (faces, stack, weight, char) alone, so a hit is byte-identical
// to a fresh resolve. A face swap clears it (`Replay::flush_face_caches`): the pick is a face INDEX
// into the registry, meaningless after the registry is replaced — the same rule as the glyph and
// shaped-run caches. Stacks are keyed by their 64-bit content hash, the convention `runs` already
// uses (equal hash ⇔ same stack).
use std::collections::HashMap;
use std::sync::Arc;

use super::fontreg::{parse_stack, pick_in};
use super::Face;

/// Upper bound on memoised answers. Reaching it means the scene drew thousands of distinct
/// stack/weight/char combinations; clearing is only a cost, never a look.
const MAX_PICKS: usize = 4096;

#[derive(Default)]
pub(crate) struct PickCache {
    /// the stack the last resolve had to parse: (its text, the parsed family list)
    last: Option<(String, Arc<[String]>)>,
    /// (stack hash, weight, char) → the pick
    picks: HashMap<(u64, u32, char), Option<(usize, bool)>, super::cache::FxBuild>, // FX100: Fx, not SipHash
}

impl PickCache {
    /// Forget every memoised answer (a face swap makes face indices stale).
    pub fn clear(&mut self) {
        self.last = None;
        self.picks.clear();
    }

    /// The face painting `ch` under `stack`/`weight` — exactly `fontreg::pick`, memoised.
    pub fn resolve(&mut self, faces: &[Face], stack: &str, weight: u32, ch: char) -> Option<(usize, bool)> {
        let h = super::scene::hash_str(stack);
        let k = (h, weight, ch);
        if let Some(v) = self.picks.get(&k) { return *v; }
        let fams: Arc<[String]> = match &self.last {
            // the same stack text as last time: no parse, no allocation (compared in full, so a
            // hash collision can never hand this stack another stack's family list)
            Some((s, f)) if s == stack => Arc::clone(f),
            _ => {
                let f: Arc<[String]> = parse_stack(stack).into();
                self.last = Some((stack.to_string(), Arc::clone(&f)));
                f
            }
        };
        let v = pick_in(faces, &fams, weight, ch);
        if self.picks.len() >= MAX_PICKS { self.picks.clear(); }
        self.picks.insert(k, v);
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fontreg::{self, load_faces_in};

    /// FX41 (R14): the memo must never answer differently from the resolver it stands in for —
    /// checked over the real face set for the stacks, weights and characters the kiosk asks about,
    /// in an order that exercises both the last-stack fast path and the per-answer map.
    #[test]
    fn memoised_picks_match_the_plain_resolver() {
        let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { return };
        let faces = load_faces_in(&dir, &[]);
        assert!(!faces.is_empty(), "the font dir must yield faces, or this test proves nothing");
        let stacks = [
            "\"DM Mono\", monospace", "DM Mono, monospace", "system-ui, sans-serif",
            "\"Libre Franklin\", sans-serif", "monospace", "serif", "Atkinson Hyperlegible, sans-serif",
            "\"Nunito\", sans-serif", "ui-monospace", "Libre Franklin Fallback, sans-serif", "  ",
        ];
        let mut memo = PickCache::default();
        for round in 0..2 {
            for stack in stacks {
                for weight in [100u32, 400, 500, 600, 700, 900] {
                    for ch in "Aa0 .…→é\u{1F600}\u{0}".chars() {
                        let want = fontreg::pick(&faces, stack, weight, ch);
                        let got = memo.resolve(&faces, stack, weight, ch);
                        assert_eq!(got, want, "round {round}: {stack:?} @{weight} {ch:?}");
                    }
                }
            }
        }
        // A face swap invalidates the memo (an index into the old registry means nothing).
        memo.clear();
        let before = memo.resolve(&faces, stacks[0], 400, 'A');
        assert_eq!(before, fontreg::pick(&faces, stacks[0], 400, 'A'));
    }
}
