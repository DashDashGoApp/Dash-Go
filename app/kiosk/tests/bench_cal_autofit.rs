// C5d3b the dev device timing bench: the WHOLE-CALENDAR chip-layout pass (every candidate chip of
// the 13-week autofit scene: cal_wrap line counts + cal_clamp heights, on the T2 Measure seam)
// — the exact work the native renderer does per calendar render. Built as a release TEST
// BINARY (`cargo test --release --test bench_cal_autofit --target aarch64-unknown-linux-musl`)
// and copied to the dev device; it is a no-op inside the normal rig suite unless DASHGO_BENCH=1.
//
// C5d3b measures BOTH breakers so one run gives the before/after table: `ref` = the C5d3a
// reference (every candidate line measured by re-walking its string prefixes), `fast` = the
// table-backed path, in cold (fresh Replay + fresh tables per run) and warm (one Replay and one
// WrapCache reused, which is the production shape: the calendar's titles repeat between renders).
// The pass asserts all four modes return the identical height sum, so a timing run is also an
// equivalence run (the exhaustive proof is tests/layout_cal_wrap_equiv.rs).
//
// C5d3c adds the PREFIX cold column: the production cold shape — one fresh WrapCache per render
// with `Replay::prefix_widths` as its prefix source, so every piece's quantized table costs ONE
// shaping pass instead of one per prefix (`plain` keeps the C5d3b cold shape for continuity).
//
// Modes (runs: DASHGO_BENCH_RUNS, default 20): COLD = fresh Replay per run (glyph/metrics caches
// cold), WARM = one reused Replay. Prints p50/p95 in ms for both viewports (budgets = the captured
// per-column evlist widths of the same scene). No fixtures, no network, read-only.
//
// the dev device, 20 runs, `nice -n 19` with the kiosk left running (2026-11-21):
//   base    REF cold 20149/20211  REF warm 19975/19979  | FAST cold 2644/2728  FAST warm 1.14/1.16
//   compact REF cold 40285/40321  REF warm 41366/41420  | FAST cold 3286/3348  FAST warm 1.17/1.20
// (p50/p95 ms; the reference pass costs 20-41 s per chip pass there, so `DASHGO_BENCH_REF=0` times
// it once per viewport for agreement and runs only the fast path.)
mod cal_autofit_shared;
mod cal_wrap_generator;

use cal_autofit_shared as shared;
use dashgo_kiosk::layout::calendar::cal_chip::{ChipFaces, ChipKind, chip_content_w};
use dashgo_kiosk::layout::calendar::cal_clamp::{Chip, ClampCtx, chip_clamp, chip_clamp_cached, chip_clamp_reference};
use dashgo_kiosk::layout::calendar::cal_geom::tier_tokens;
use dashgo_kiosk::layout::calendar::cal_plan::build_calendar_plan;
use dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK;
use dashgo_kiosk::layout::calendar::cal_wrap_cache::{DEFAULT_WRAP_BUDGET, WrapCache};
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::time::tz::Zone;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

// Per-column evlist widths, captured (fixtures/layout/webkit_cal_autofit_*.json "ew") — the
// chips' wrap budgets depend on the fractional fr distribution, so the bench reuses the
// capture-proven numbers instead of recomputing the grid.
const BUDGETS: [(&str, f64, [f64; 7]); 2] = [
    ("1920x1080 base", 1920.0, [210.5625, 210.578125, 210.5625, 210.578125, 210.5625, 210.578125, 211.578125]),
    ("1024x600 compact", 1024.0, [88.28125, 88.28125, 88.28125, 88.296875, 88.28125, 88.28125, 89.296875]),
];

#[test]
fn bench_whole_calendar_chip_layout() {
    if std::env::var("DASHGO_BENCH").is_err() {
        println!("bench skipped (set DASHGO_BENCH=1 to run; this is the dev device timing binary)");
        return;
    }
    let runs: usize = std::env::var("DASHGO_BENCH_RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    // DASHGO_BENCH_REF=0 times only the fast path (the reference still runs ONCE per viewport, so
    // the run still proves the two agree on this machine). On the A53 a reference pass is ~20-40 s,
    // so 20 fast runs need this switch to fit in a session.
    let bench_ref = std::env::var("DASHGO_BENCH_REF").ok().map_or(true, |v| v != "0");
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default");
    let z = Zone::load_named("America/Chicago");
    let events = shared::scene(&z);

    for (label, vw, ew) in BUDGETS {
        let tier = if vw <= 1500.0 { "compact" } else { "base" };
        let tok = tier_tokens(tier);
        let plan = build_calendar_plan(&z, shared::today_ms(&z), &shared::plan_cfg(tok.cell_head as i64, tok.lane_step as i64), &events);
        // Flatten the render tree into (kind, title, time, budget) once — the timed unit is
        // the clamp/line-count pass over this list (what the pipeline measures per render).
        let mut chips: Vec<(ChipKind, String, String, f64)> = Vec::new();
        for row in plan["rows"].as_array().unwrap() {
            for (ci, cell) in row["cells"].as_array().unwrap().iter().enumerate() {
                let budget = chip_content_w(ew[ci]);
                for ev in cell["evs"].as_array().unwrap() {
                    let kids: Vec<&str> = ev["kids"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                    let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| k[7..].to_string()).unwrap();
                    let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| k[2..].to_string()).unwrap_or_default();
                    let kind = if ev["cls"].as_str().unwrap().contains("appcalgroup") { ChipKind::Group } else if time.is_empty() { ChipKind::AllDay } else { ChipKind::TimeTitle };
                    chips.push((kind, title, time, budget));
                }
            }
        }
        let dm16face = {
            let mut rp = Replay::new(faces.clone());
            let m = rp.measure("0", MONO_VAR_STACK, 500, 16.0, 0.0);
            FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
        };

        // COLD: a fresh Replay (all font-metrics caches empty) for every run; `fast` also gets
        // fresh tables, which is the honest worst case (first render after a font change).
        let mut ref_cold: Vec<f64> = Vec::new();
        let mut fast_plain_cold: Vec<f64> = Vec::new();
        let mut fast_cold: Vec<f64> = Vec::new();
        let mut sum_ref = 0.0f64;
        for i in 0..runs {
            if i == 0 || bench_ref {
                let rp = RefCell::new(Replay::new(faces.clone()));
                let (ms, h) = layout_pass(&rp, &chips, tier, vw, sans, &dm16face, 0, None);
                ref_cold.push(ms);
                if i == 0 {
                    sum_ref = h;
                } else {
                    assert_eq!(h, sum_ref, "reference pass is not deterministic");
                }
            }
            // Cold C5d3b shape: fresh Replay, per-chip WrapCache with the prefix-walk table fills.
            let rp = RefCell::new(Replay::new(faces.clone()));
            let (ms, h) = layout_pass(&rp, &chips, tier, vw, sans, &dm16face, 1, None);
            assert_eq!(h, sum_ref, "C5d3b fast path changed a chip height (cold)");
            fast_plain_cold.push(ms);
            // Cold C5d3c shape: one fresh WrapCache per RENDER with `Replay::prefix_widths`
            // answering the table fills — one shaping pass per piece, not one per prefix.
            let rp = Rc::new(RefCell::new(Replay::new(faces.clone())));
            let src = rp.clone();
            let mut wc = WrapCache::with_prefix_source(DEFAULT_WRAP_BUDGET, move |t, s, w, p, l| Some(src.borrow_mut().prefix_widths(t, s, w, p, l)));
            let (ms, h) = layout_pass(&rp, &chips, tier, vw, sans, &dm16face, 1, Some(&mut wc));
            assert_eq!(h, sum_ref, "prefix-sourced cold changed a chip height");
            fast_cold.push(ms);
            if i == 0 {
                let (pieces, fb) = wc.prefix_stats();
                assert!(pieces > 0, "prefix source unused on cold");
                println!("  {label} cold: {pieces} pieces primed by one-pass prefix source, {fb} direct-measure fallbacks");
            }
        }
        // C5d3c attribution (opt-in): one more cold pass whose prefix source times `prefix_widths`
        // inside the closure, splitting the cold pass into ONE-PASS shaping vs everything else
        // (clamp/probe/hash work). Rig-only diagnostic; the numbers go in the chunk report.
        if std::env::var("DASHGO_BENCH_ATTR").is_ok() {
            let acc = Rc::new(std::cell::Cell::new(0.0f64));
            let n = Rc::new(std::cell::Cell::new(0u32));
            let rp = Rc::new(RefCell::new(Replay::new(faces.clone())));
            let src = rp.clone();
            let acc2 = acc.clone();
            let n2 = n.clone();
            let mut wc = WrapCache::with_prefix_source(DEFAULT_WRAP_BUDGET, move |t, s, w, p, l| {
                let t0 = Instant::now();
                let r = src.borrow_mut().prefix_widths(t, s, w, p, l);
                acc2.set(acc2.get() + t0.elapsed().as_secs_f64() * 1000.0);
                n2.set(n2.get() + 1);
                Some(r)
            });
            let (ms, h) = layout_pass(&rp, &chips, tier, vw, sans, &dm16face, 1, Some(&mut wc));
            assert_eq!(h, sum_ref, "attr pass drift");
            println!("  ATTR {label}: cold pass {ms:.2}ms = one-pass shaping {:.1}ms ({} pieces) + non-shaping {:.1}ms", acc.get(), n.get(), ms - acc.get());
        }
        // WARM: one reused Replay, 20 runs (`fast` additionally reuses the WrapCache — the
        // production shape, where the calendar is re-laid out with unchanged titles).
        let warm_rp = Rc::new(RefCell::new(Replay::new(faces.clone())));
        let warm_src = warm_rp.clone();
        let mut warm_cache = WrapCache::with_prefix_source(DEFAULT_WRAP_BUDGET, move |t, s, w, p, l| Some(warm_src.borrow_mut().prefix_widths(t, s, w, p, l)));
        layout_pass(&warm_rp, &chips, tier, vw, sans, &dm16face, 1, Some(&mut warm_cache)); // warm the caches once
        let mut ref_warm: Vec<f64> = Vec::new();
        let mut fast_warm: Vec<f64> = Vec::new();
        for i in 0..runs {
            if i == 0 || bench_ref {
                let (ms, h) = layout_pass(&warm_rp, &chips, tier, vw, sans, &dm16face, 0, None);
                assert_eq!(h, sum_ref, "reference breaker and C5d3b disagree (warm ref)");
                ref_warm.push(ms);
            }
            let (ms, h) = layout_pass(&warm_rp, &chips, tier, vw, sans, &dm16face, 1, Some(&mut warm_cache));
            assert_eq!(h, sum_ref, "C5d3b fast path changed a chip height (warm)");
            fast_warm.push(ms);
        }
        let p = |xs: &Vec<f64>| -> String {
            if xs.is_empty() {
                return "not timed".to_string();
            }
            let (a, b) = pct(xs);
            format!("p50 {a:.2}ms p95 {b:.2}ms (n={})", xs.len())
        };
        let (cname, cbytes, centries, cevict) = warm_cache.usage();
        println!(
            "BENCH {label}: chips {} runs {} | REF cold {} | REF warm {} | FAST cold plain {} | FAST cold prefix {} | FAST warm {} | tables {cname} {centries} entries {cbytes}B evictions {cevict}",
            chips.len(),
            runs,
            p(&ref_cold),
            p(&ref_warm),
            p(&fast_plain_cold),
            p(&fast_cold),
            p(&fast_warm)
        );
    }
}

use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;

/// The timed unit: clamp-height layout of every chip of the scene (wrap line counts + clamp).
/// `mode` 0 = C5d3a reference breaker, 1 = C5d3b table-backed path (`cache` = Some reuses the
/// quantized advance tables across the pass, as a warm renderer does).
fn layout_pass(rp: &RefCell<Replay>, chips: &[(ChipKind, String, String, f64)], tier: &str, vw: f64, sans: &str, dm16: &FaceAt, mode: u8, mut cache: Option<&mut WrapCache>) -> (f64, f64) {
    let faces = ChipFaces { dm16: *dm16 };
    let t0 = Instant::now();
    let mut sum = 0.0f64;
    for (kind, title, time, budget) in chips {
        let ctx = ClampCtx { tier, viewport_w: vw, size_offset: 0.0, budget: *budget, title_stack: sans, weight: 700, faces: &faces, title_minus: dashgo_kiosk::layout::calendar::cal_chip::media_shrink(vw) };
        let chip = Chip { kind: *kind, title: title.as_str(), time: time.as_str() };
        let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
        sum += match (mode, cache.as_deref_mut()) {
            (0, _) => chip_clamp_reference(&chip, &ctx, &mut measure).height,
            (_, Some(c)) => chip_clamp_cached(&chip, &ctx, &mut measure, c).height,
            _ => chip_clamp(&chip, &ctx, &mut measure).height,
        };
    }
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert!(sum > 1000.0, "layout pass produced no work? sum {sum}");
    (ms, sum)
}

/// p50 / p95 of a duration sample (nearest-rank).
fn pct(xs: &[f64]) -> (f64, f64) {
    let mut v = xs.to_vec();
    v.sort_by(|a, b| a.total_cmp(b));
    let pick = |q: f64| v[((v.len() as f64 - 1.0) * q).round() as usize];
    (pick(0.5), pick(0.95))
}
