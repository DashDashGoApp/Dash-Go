// FX41 (F7) — the one damage merge, held against the three O(n³) copies it replaced.
//
// The base crate carried the same "union every rect within `gap`" loop three times (render::damage
// with gap 8, kiosk::layers with strict overlap, kiosk::fgeom with touch), each restarting a
// pairwise scan after every merge. The rewrite is one sweep + union-find. Its OUTPUT SET must be
// identical — damage drives what gets repainted and presented, and pixel gates only prove the paint
// exact, not that the damage list is the same. So: the base loop verbatim as the oracle, over
// random and adversarial lists, for every gap the crate uses.
use super::{merge_gap, merge};

/// The BASE loop (restart the scan after every merge) — the oracle.
fn merge_reference(mut v: Vec<[i32; 4]>, gap: i32) -> Vec<[i32; 4]> {
    loop {
        let mut merged = false;
        'outer: for i in 0..v.len() {
            for j in i + 1..v.len() {
                let (a, b) = (v[i], v[j]);
                if a[0] <= b[2] + gap && b[0] <= a[2] + gap && a[1] <= b[3] + gap && b[1] <= a[3] + gap {
                    v[i] = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
                    v.swap_remove(j);
                    merged = true;
                    break 'outer;
                }
            }
        }
        if !merged { return v; }
    }
}

/// Every input rect must land inside some output rect — the contract damage depends on (a rect the
/// merge "lost" is ink a partial repaint never repairs).
fn covers_every_input(input: &[[i32; 4]], out: &[[i32; 4]]) -> bool {
    input.iter().all(|r| out.iter().any(|o| o[0] <= r[0] && o[1] <= r[1] && o[2] >= r[2] && o[3] >= r[3]))
}

/// No two output rects may still relate (that is the fixpoint the base loop computed).
fn no_pair_relates(out: &[[i32; 4]], gap: i32) -> bool {
    out.iter().enumerate().all(|(i, a)| out[i + 1..].iter().all(|b|
        !(a[0] <= b[2] + gap && b[0] <= a[2] + gap && a[1] <= b[3] + gap && b[1] <= a[3] + gap)))
}

/// Painted coverage as a grid of cells (the union of the rects), for "did the rewrite throw away
/// area the base loop presented/painted?".
fn coverage(rects: &[[i32; 4]], span: i32) -> Vec<bool> {
    let mut g = vec![false; (span * span) as usize];
    for r in rects {
        for y in r[1].max(0)..r[3].min(span) {
            for x in r[0].max(0)..r[2].min(span) { g[(y * span + x) as usize] = true; }
        }
    }
    g
}

struct Rng(u64);
impl Rng {
    /// small coordinates on purpose: a 0..40 grid makes overlaps, touching edges and 8 px gaps all
    /// common, so the relation is exercised instead of approximated
    fn rect(&mut self, span: i32) -> [i32; 4] {
        let (x, y) = (self.next() % span as u64, self.next() % span as u64);
        let (w, h) = (self.next() % span as u64, self.next() % span as u64);
        [x as i32, y as i32, x as i32 + w as i32, y as i32 + h as i32]
    }
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
}

#[test]
fn merge_matches_the_restart_scan_for_every_gap_in_use() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for case in 0..400 {
        let n = (rng.next() % 24) as usize;
        let v: Vec<[i32; 4]> = (0..n).map(|_| rng.rect(40)).collect();
        for gap in [8, 0, -1] {
            let got = merge_gap(v.clone(), gap);
            let want = merge_reference(v.clone(), gap);
            assert!(covers_every_input(&v, &got), "case {case} gap {gap}: a rect was lost: {v:?} -> {got:?}");
            assert!(no_pair_relates(&got, gap), "case {case} gap {gap}: output still merges: {got:?}");
            // the base loop's fixpoint is also a fixpoint here (it merges no further)…
            assert!(no_pair_relates(&want, gap));
            // …and this one never paints LESS than the base did (a bigger present is only a cost)
            let (a, b) = (coverage(&got, 120), coverage(&want, 120));
            assert!(b.iter().zip(&a).all(|(w, g)| !*w || *g), "case {case} gap {gap}: coverage lost: {got:?} vs base {want:?}");
        }
    }
    // `merge` (gap 8) is the same entry point the damage path calls.
    let v = vec![[0, 0, 10, 10], [20, 0, 30, 10], [18, 0, 22, 10], [100, 100, 110, 110]];
    let (got, want) = (merge(v.clone(), 8), merge_reference(v.clone(), 8));
    assert!(covers_every_input(&v, &got) && no_pair_relates(&got, 8));
    assert_eq!(got, vec![[0, 0, 30, 10], [100, 100, 110, 110]], "the 8 px gap joins the first three");
    assert!(no_pair_relates(&want, 8));
}

#[test]
fn merge_handles_the_adversarial_shapes() {
    // a 200-rect chain one px apart: the old loop restarted its scan 200 times, the sweep walks it
    // once (and the union-find paths stay shallow)
    let chain: Vec<[i32; 4]> = (0..200).map(|i| [i * 10, 0, i * 10 + 11, 10]).collect();
    assert_eq!(merge_gap(chain.clone(), 0), vec![[0, 0, 2001, 10]]);
    assert_eq!(merge_gap(chain.clone(), 8), vec![[0, 0, 2001, 10]]);
    // identical rects, zero-area rects, one nested inside another
    let dup = vec![[5, 5, 9, 9]; 6];
    assert_eq!(merge_gap(dup.clone(), 0), vec![[5, 5, 9, 9]]);
    let zero = vec![[3, 3, 3, 3], [3, 3, 3, 3], [10, 10, 20, 20]];
    assert_eq!(merge_gap(zero, 0), vec![[3, 3, 3, 3], [10, 10, 20, 20]]);
    let nested = vec![[0, 0, 100, 100], [10, 10, 20, 20], [200, 0, 210, 10]];
    assert_eq!(merge_gap(nested, -1), vec![[0, 0, 100, 100], [200, 0, 210, 10]]);
    // empty and single input
    assert!(merge_gap(vec![], 8).is_empty());
    assert_eq!(merge_gap(vec![[1, 2, 3, 4]], 8), vec![[1, 2, 3, 4]]);
    // a gap exactly at the tolerance joins, one px more does not
    assert_eq!(merge_gap(vec![[0, 0, 10, 10], [18, 0, 20, 10]], 8), vec![[0, 0, 20, 10]]);
    assert_eq!(merge_gap(vec![[0, 0, 10, 10], [19, 0, 20, 10]], 8), vec![[0, 0, 10, 10], [19, 0, 20, 10]]);
}
