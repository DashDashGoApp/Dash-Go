// FX41 (R10) — the cache trim's O(n) rewrite, held against the O(n²) original.
//
// `BudgetCache::trim` runs on EVERY insert. The old form found one victim per full-map scan, so a
// trim that removed k entries walked the map k times. The rewrite collects the candidates once,
// sorts them by sequence and evicts until the total is under target. The decision — WHICH entries
// go and in which order — must not change: eviction order is the kiosk's bit of determinism (a
// global sequence clock, never hash order), and every cache gate depends on it. So this module
// keeps the old loop verbatim as the oracle and compares the full post-trim state over randomized
// insert/touch/remove sequences, budgets and protected keys.
use tiny_skia::Pixmap;

use super::BudgetCache;

/// The BASE `trim` (restart-the-scan), kept only as the oracle.
fn trim_reference(c: &mut BudgetCache<u32, Pixmap>, protect: Option<&u32>) {
    let target = c.budget - c.budget / 8;
    let protected = |k2: &u32| protect.is_some_and(|p| p == k2);
    while c.total > target {
        let victim = c.map.iter().filter(|(vk, _)| !protected(vk)).min_by_key(|(_, e)| e.seq).map(|(vk, _)| vk.clone());
        match victim {
            Some(vk) => { if let Some(e) = c.map.remove(&vk) { c.total -= e.cost; c.evictions += 1; } }
            None => break,
        }
    }
}

/// (bytes held, evictions so far, every surviving (key, sequence) sorted by key)
fn state(c: &BudgetCache<u32, Pixmap>) -> (usize, usize, Vec<(u32, u64)>) {
    let mut v: Vec<(u32, u64)> = c.map.iter().map(|(k, e)| (*k, e.seq)).collect();
    v.sort();
    (c.total, c.evictions, v)
}

/// A cache prepared by the SAME op sequence, with a budget set at the end so nothing evicts while it
/// is built (entries differ in size: 4·(w·h) bytes of raster).
fn prepared(ops: &[(u8, u32)], budget: usize) -> BudgetCache<u32, Pixmap> {
    let mut c = BudgetCache::new(64 << 20, "trim-test");
    for &(op, k) in ops {
        match op {
            0 => { let p = Pixmap::new(1 + k % 13, 1 + (k * 7) % 11).expect("tiny pixmap"); c.insert(k, p); }
            1 => { c.touch(&k); }
            _ => { c.remove(&k); }
        }
    }
    c.budget = budget;
    c
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; self.0 }
    fn below(&mut self, n: u32) -> u32 { (self.next() % n as u64) as u32 }
}

#[test]
fn one_pass_trim_evicts_exactly_the_reference_victims() {
    let mut rng = Rng(0x2545_f491_4f6c_dd1d);
    for case in 0..60 {
        let ops: Vec<(u8, u32)> = (0..80).map(|_| {
            let k = rng.below(40);
            let r = rng.below(10);
            (if r < 6 { 0 } else if r < 9 { 1 } else { 2 }, k)
        }).collect();
        // A budget sweep: below the working set (heavy eviction), around it (a few victims) and far
        // above it (no trim at all).
        for budget in [1usize, 64, 512, 1000, 2000, 4000, 8000, 32 << 20] {
            let mut a = prepared(&ops, budget);
            let mut b = prepared(&ops, budget);
            assert_eq!(state(&a), state(&b), "case {case}/{budget}: the setup itself diverged");
            let protect = (rng.below(2) == 0).then(|| rng.below(40));
            a.trim(protect.as_ref());
            trim_reference(&mut b, protect.as_ref());
            assert_eq!(state(&a), state(&b), "case {case}/{budget} protect={protect:?}: trim diverged");
            // And the invariant the shortcut must keep: under target (or nothing left to evict).
            let target = budget - budget / 8;
            assert!(a.bytes() <= target || a.map.len() <= 1, "case {case}/{budget}: trim left {} bytes", a.bytes());
        }
    }
}

/// A trim that must remove many entries walks them in sequence order: the survivors are exactly the
/// `n` newest, i.e. the same set the old victim-by-victim scan produced.
#[test]
fn heavy_trim_keeps_the_newest_entries_in_sequence_order() {
    let mut c = BudgetCache::<u32, Pixmap>::new(64 << 20, "trim-test");
    for k in 0..64u32 {
        c.insert(k, Pixmap::new(4, 4).expect("tiny pixmap")); // 64 bytes each = 4096 total
        c.touch(&k); // one distinct, increasing sequence per key
    }
    let mut b = BudgetCache::<u32, Pixmap>::new(64 << 20, "trim-test");
    for k in 0..64u32 { b.insert(k, Pixmap::new(4, 4).expect("tiny pixmap")); b.touch(&k); }
    // Budget 512: target 448 → 7 entries of 64 bytes survive (the last inserted/touched).
    c.budget = 512;
    b.budget = 512;
    c.trim(None);
    trim_reference(&mut b, None);
    assert_eq!(state(&c), state(&b), "heavy trim diverged from the reference");
    let mut keys: Vec<u32> = c.map.keys().copied().collect();
    keys.sort();
    assert_eq!(keys, vec![57, 58, 59, 60, 61, 62, 63], "the survivors must be the newest entries");
    assert_eq!(c.evictions, 57);
}


/// FX102: the lazy-heap trim against a plain model of the pre-FX102 cache over LONG interleaved
/// sequences of every public operation — insert, touch, get_touched, touch_or_build +
/// trim_after_use, remove, clear, set_budget — with the automatic trims they trigger. The model is
/// the original semantics verbatim (victim = lowest sequence by full scan, protect the fresh key);
/// the full state (bytes, evictions, every surviving key and sequence) must agree after EVERY op.
#[test]
fn lazy_heap_trim_matches_the_scan_model_over_long_sequences() {
    use std::collections::HashMap;
    #[derive(Default)]
    struct Model { m: HashMap<u32, (usize, u64)>, total: usize, seq: u64, ev: usize, budget: usize }
    impl Model {
        fn trim(&mut self, protect: Option<u32>) {
            let target = self.budget - self.budget / 8;
            while self.total > target {
                let v = self.m.iter().filter(|(k, _)| Some(**k) != protect).min_by_key(|(_, e)| e.1).map(|(k, _)| *k);
                let Some(v) = v else { break };
                let (c, _) = self.m.remove(&v).unwrap();
                self.total -= c;
                self.ev += 1;
            }
        }
        fn insert(&mut self, k: u32, cost: usize) {
            if let Some((c, _)) = self.m.remove(&k) { self.total -= c; }
            self.seq += 1;
            self.total += cost;
            self.m.insert(k, (cost, self.seq));
            self.trim(Some(k));
        }
        fn touch(&mut self, k: u32) -> bool {
            match self.m.get_mut(&k) { Some(e) => { self.seq += 1; e.1 = self.seq; true } None => false }
        }
        fn build(&mut self, k: u32, cost: usize) -> bool {
            self.seq += 1;
            let hit = match self.m.get_mut(&k) { Some(e) => { e.1 = self.seq; true } None => false };
            if !hit { self.total += cost; self.m.insert(k, (cost, self.seq)); self.trim(Some(k)); }
            hit
        }
        fn state(&self) -> (usize, usize, Vec<(u32, u64)>) {
            let mut v: Vec<(u32, u64)> = self.m.iter().map(|(k, e)| (*k, e.1)).collect();
            v.sort();
            (self.total, self.ev, v)
        }
    }
    let px = |k: u32| Pixmap::new(1 + k % 9, 1 + (k * 5) % 7).expect("tiny pixmap");
    let cost = |k: u32| (4 * (1 + k % 9) * (1 + (k * 5) % 7)) as usize;
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut ops = 0;
    for case in 0..40 {
        let budget = [300usize, 900, 2500, 6000][case % 4];
        let mut c = BudgetCache::<u32, Pixmap>::new(budget, "lru-test");
        let mut m = Model { budget, ..Default::default() };
        let keys = 20 + rng.below(120);
        for step in 0..3000 {
            let k = rng.below(keys);
            match rng.below(100) {
                0..=34 => { c.insert(k, px(k)); m.insert(k, cost(k)); }
                35..=54 => { assert_eq!(c.touch(&k), m.touch(k)); }
                55..=69 => { assert_eq!(c.get_touched(&k).is_some(), m.touch(k)); }
                70..=89 => {
                    let (_, hit) = c.touch_or_build(k, || px(k));
                    c.trim_after_use();
                    // the model trims inside `build` (same protect, same point in the sequence)
                    assert_eq!(hit, m.build(k, cost(k)));
                }
                90..=96 => { c.remove(&k); if let Some((cc, _)) = m.m.remove(&k) { m.total -= cc; } }
                97 => {
                    let b = [200usize, 700, 2500, 9000][rng.below(4) as usize];
                    c.set_budget(b);
                    m.budget = b;
                    m.trim(None);
                }
                _ => { if rng.below(10) == 0 { c.clear(); m.m.clear(); m.total = 0; } }
            }
            assert_eq!(state(&c), m.state(), "case {case} step {step}: diverged");
            assert!(c.lru.len() <= 2 * c.map.len() + 65, "case {case} step {step}: the heap must stay compact");
            ops += 1;
        }
        assert!(c.evictions > 0 || budget > 5000, "case {case}: the sequence must actually evict");
    }
    assert_eq!(ops, 120_000);
}
