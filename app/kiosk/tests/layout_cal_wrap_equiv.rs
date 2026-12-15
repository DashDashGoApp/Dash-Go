// T3(C5d3b) EQUIVALENCE GATE: the table-backed chip line breaker (`cal_wrap::wrap_title`,
// C5d3b) must return EXACTLY what the C5d3a breaker it replaced returns —
// `cal_wrap_reference::wrap_title_reference` — plus what `cal_wrap_cache`'s quantized advance
// tables must return exactly what `cal_wrap::quantized_width` returns. Nothing here is a
// tolerance test: every comparison is `==` on `f64` / `Vec<usize>` / `ChipClamp`.
//
// Coverage (all of it real fonts, the same T2 seam the gates ride on):
//  * every title of the C5d2 generator (all 160, `tests/cal_wrap_generator.rs`), both title
//    sizes (base 19px, compact 15px — Q1's narrow −2px) and both captured budgets (base/compact column evlist
//    widths), as an all-day chip ([title]) and a wide timed chip ([.t, title]);
//  * every candidate chip of the C5d3a autofit scene (both viewports, all chip kinds incl.
//    group rows) through `chip_clamp_reference` / `chip_clamp` / `chip_clamp_cached`;
//  * adversarial strings the corpus does not cover: leading/double/trailing spaces, a lone '-',
//    hyphen at both ends, a 200-char word, the empty title, combining marks (U+0301/U+0303),
//    ZWJ, a regional-indicator flag, non-zero letter-spacing, and budgets of 0 / negative / huge;
//  * the warm path: the same call twice on one shared WrapCache (full table hits) must equal the
//    cold call, and a starved cache must equal a roomy one;
//  * the chip-height memo (`WrapCache::height`): every scene chip asked a second time from a
//    memo-warm cache, plus `height_memo_key_reads_every_input` — 22 cases that each change ONE
//    input field (kind, title, time, tier, viewport, size offset, budget, stack, weight, and each
//    `ChipFaces`/`FaceAt` number), each of which must produce a distinct `height_key` and be
//    answered with its own reference clamp, never with the base case's memoised one.
//
// Why this is the right proof: the fast path's only freedom vs the reference is *how* it obtains
// a candidate line's quantized pen (advance table + width bracket instead of re-walking string
// prefixes), so pinning the pen of every slice the breaker can ask for, at every line start the
// reference actually produced, pins the walk.
mod cal_wrap_generator;
#[path = "cal_autofit_shared/mod.rs"]
mod shared;

use cal_wrap_generator as generator;
use dashgo_kiosk::layout::calendar::cal_chip::{ChipFaces, ChipKind, chip_content_w};
use dashgo_kiosk::layout::calendar::cal_clamp::{Chip, ChipClamp, ClampCtx, chip_clamp, chip_clamp_cached, chip_clamp_reference, height_key};
use dashgo_kiosk::layout::calendar::cal_geom::tier_tokens;
use dashgo_kiosk::layout::calendar::cal_plan::build_calendar_plan;
use dashgo_kiosk::layout::calendar::cal_wrap::{MONO_VAR_STACK, Run, break_after, quantized_width, wrap_title, wrap_title_cached, wrap_title_reference};
use dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache;
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::time::tz::Zone;
use std::cell::RefCell;

/// The captured per-column evlist widths (same numbers the bench and the C5d3a gate use).
const VIEW: [(&str, f64, f64); 2] = [("base", 1920.0, 210.5625), ("compact", 1024.0, 88.28125)];

/// Strings the corpus does not reach (never household text: these are layout stress cases).
fn extra_titles() -> Vec<String> {
    [
        "", "a", " ", "   ", "  leading", "trailing   ", "a  b  c", "-", "-a", "a-",
        "e\u{301}x\u{301} \u{00f1}o\u{0303} cafe\u{0301}",
        "a\u{200D}b \u{1f1f5}\u{1f1f9} x-\u{00ad}y",
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(std::iter::once("u".repeat(200)))
    .collect()
}

/// End index with trailing hanging spaces removed (the same trim the breaker applies).
fn trim_sp(chars: &[char], s: usize, e: usize) -> usize {
    let mut e2 = e;
    while e2 > s && chars[e2 - 1] == ' ' {
        e2 -= 1;
    }
    e2
}

struct Cmp {
    wraps: usize,
    widths: usize,
    clamps: usize,
    max_pen_diff: f64,
}

/// Every quantized width of `text` that the breaker can ask for, table vs `quantized_width`,
/// at every line start the reference produced (the starts themselves are compared too).
fn compare_title(rp: &RefCell<Replay>, c: &mut Cmp, stack: &str, weight: u32, px: f64, budget: f64, runs: &[Run], label: &str) {
    let text = runs[runs.len() - 1].text;
    let ls = runs[runs.len() - 1].ls;
    {
        // Run::width_cached must be Run::width (the `.t` prefix and the group hint ride on it).
        let mut w1 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
        let mut w2 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
        let mut wc = WrapCache::new();
        for r in runs {
            let a = r.width(&mut w1);
            let b = r.width_cached(&mut w2, &mut wc);
            assert_eq!(a, b, "{label}: Run::width_cached != Run::width for {:?}", r.text);
            assert_eq!(b, r.width_cached(&mut w2, &mut wc), "{label}: cached width not stable");
            c.widths += 1;
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut mref = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let ref_starts = wrap_title_reference(runs, budget, &mut mref);
    let mut mfast = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let fast = wrap_title(runs, budget, &mut mfast);
    assert_eq!(ref_starts, fast, "{label}: line starts differ (fast vs reference) text {text:?}");
    // cold cache, then the same call twice on ONE cache (warm: every table is a hit).
    let mut cold = WrapCache::new();
    let mut mc1 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let c1 = wrap_title_cached(runs, budget, &mut mc1, &mut cold);
    assert_eq!(ref_starts, c1, "{label}: line starts differ (cached-cold vs reference) text {text:?}");
    let mut warm = WrapCache::new();
    let mut mw0 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let w0 = wrap_title_cached(runs, budget, &mut mw0, &mut warm);
    let mut mw1 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let w1 = wrap_title_cached(runs, budget, &mut mw1, &mut warm);
    assert_eq!(ref_starts, w0, "{label}: line starts differ (cached-warm vs reference) text {text:?}");
    assert_eq!(w0, w1, "{label}: a warm cache changed the line starts text {text:?}");
    // A starved cache (evict on every insert) must still produce the same walk.
    let mut tiny = WrapCache::with_budget(1);
    let mut mt = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let t0 = wrap_title_cached(runs, budget, &mut mt, &mut tiny);
    let mut mt2 = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
    let t1 = wrap_title_cached(runs, budget, &mut mt2, &mut tiny);
    assert_eq!(ref_starts, t0, "{label}: starved cache changed the line starts text {text:?}");
    assert_eq!(t0, t1, "{label}: starved cache is not deterministic text {text:?}");
    c.wraps += 6;

    // The pen of every slice the walk can reach, at every reference line start.
    for &s in &ref_starts {
        if s >= n {
            continue;
        }
        let tail = &text[text.char_indices().nth(s).unwrap().0..];
        let tl = n - s;
        let mut ends: Vec<usize> = (s..n).filter(|&i| break_after(&chars, i)).map(|i| i + 1 - s).collect();
        ends.push(tl);
        for j in 1..=tl.min(4) {
            ends.push(j); // the break-word probe steps character by character
        }
        for j0 in ends {
            for j in [j0, trim_sp(&chars, s, s + j0) - s] {
                let piece = &tail[..tail.char_indices().nth(j).map_or(tail.len(), |(o, _)| o).min(tail.len())];
                let mut mq = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
                let want = quantized_width(piece, stack, weight, px as f32, ls, &mut mq);
                let mut mp = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
                let got = warm.pen(tail, stack, weight, px as f32, ls, j, &mut mp);
                assert_eq!(want, got, "{label}: quantized width differs at [{s}..{}), text {text:?}", s + j);
                c.max_pen_diff = c.max_pen_diff.max((want - got).abs());
                c.widths += 1;
            }
        }
    }
}

#[test]
fn c5d3b_fast_breaker_is_bit_identical_to_the_reference() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default");
    let mut c = Cmp { wraps: 0, widths: 0, clamps: 0, max_pen_diff: 0.0 };

    // 1. the corpus + the stress strings, both sizes and both budgets, both run shapes.
    for (tier, vw, ew) in VIEW {
        let budget = chip_content_w(ew);
        let sizes = dashgo_kiosk::layout::calendar::cal_chip::chip_sizes(tier, vw, 0.0);
        // Q1 (owner D52): the compact title is the 17px tier token −2px = 15px; the breaker is
        // size-agnostic, so the equivalence is proven at whatever `chip_sizes` resolves.
        let want_px = if tier == "base" { 19.0 } else { 15.0 };
        assert!((sizes.etitle - want_px).abs() < 1e-9, "{tier}: expected the gate's {want_px}px title size, got {}", sizes.etitle);
        for i in 0..160 {
            let text = generator::title(i);
            let rp = RefCell::new(Replay::new(faces.clone()));
            compare_title(&rp, &mut c, sans, 700, sizes.etitle, budget, &[Run::title(&text, sans, sizes.etitle, 700)], &format!("{tier}/allday#{i}"));
            let rp = RefCell::new(Replay::new(faces.clone()));
            compare_title(&rp, &mut c, sans, 700, sizes.etitle, budget, &[Run::time("09:00", sizes.time), Run::title(&text, sans, sizes.etitle, 700)], &format!("{tier}/timed#{i}"));
        }
        for (k, text) in extra_titles().iter().enumerate() {
            for (b, bs) in [("captured", budget), ("zero", 0.0), ("neg", -5.0), ("huge", 5000.0)] {
                let rp = RefCell::new(Replay::new(faces.clone()));
                compare_title(&rp, &mut c, sans, 700, sizes.etitle, bs, &[Run::title(text, sans, sizes.etitle, 700)], &format!("{tier}/extra#{k}/{b}"));
                // non-zero letter-spacing goes through the same table (ls is added after the round).
                let rp = RefCell::new(Replay::new(faces.clone()));
                let mut run = Run::title(text, sans, sizes.etitle, 700);
                run.ls = 0.5;
                compare_title(&rp, &mut c, sans, 700, sizes.etitle, bs, &[run], &format!("{tier}/extra-ls#{k}/{b}"));
            }
        }
    }

    // 2. the C5d3a scene: every candidate chip of both viewports, all three clamp entry points.
    let z = Zone::load_named("America/Chicago");
    let events = shared::scene(&z);
    for (tier, vw, _) in VIEW {
        let tok = tier_tokens(tier);
        let plan = build_calendar_plan(&z, shared::today_ms(&z), &shared::plan_cfg(tok.cell_head as i64, tok.lane_step as i64), &events);
        let ew: Vec<f64> = if tier == "base" { vec![210.5625, 210.578125, 210.5625, 210.578125, 210.5625, 210.578125, 211.578125] } else { vec![88.28125, 88.28125, 88.28125, 88.296875, 88.28125, 88.28125, 89.296875] };
        let rp = RefCell::new(Replay::new(faces.clone()));
        let m16 = rp.borrow_mut().measure("0", MONO_VAR_STACK, 500, 16.0, 0.0);
        let faces16 = ChipFaces { dm16: FaceAt { adv: m16.width, ascent: m16.ascent, descent: m16.descent, line_gap: m16.line_gap } };
        let mut cache = WrapCache::new();
        let mut chips = 0usize;
        let mut seen: Vec<(String, String, ChipKind, usize, ChipClamp)> = Vec::new();
        for row in plan["rows"].as_array().unwrap() {
            for (ci, cell) in row["cells"].as_array().unwrap().iter().enumerate() {
                let budget = chip_content_w(ew[ci]);
                let ctx = ClampCtx { tier, viewport_w: vw, size_offset: 0.0, budget, title_stack: sans, weight: 700, faces: &faces16, title_minus: dashgo_kiosk::layout::calendar::cal_chip::media_shrink(vw) };
                for ev in cell["evs"].as_array().unwrap() {
                    let kids: Vec<&str> = ev["kids"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                    let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| k[7..].to_string()).unwrap();
                    let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| k[2..].to_string()).unwrap_or_default();
                    let kind = if ev["cls"].as_str().unwrap().contains("appcalgroup") { ChipKind::Group } else if time.is_empty() { ChipKind::AllDay } else { ChipKind::TimeTitle };
                    let chip = Chip { kind, title: title.as_str(), time: time.as_str() };
                    let mut mr = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
                    let r = chip_clamp_reference(&chip, &ctx, &mut mr);
                    let mut mf = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
                    let f = chip_clamp(&chip, &ctx, &mut mf);
                    let mut mc = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
                    let w = chip_clamp_cached(&chip, &ctx, &mut mc, &mut cache);
                    assert_eq!(r, f, "{tier} w?c{ci} {kind:?} {title:?}: clamp fast != reference");
                    assert_eq!(r, w, "{tier} w?c{ci} {kind:?} {title:?}: clamp cached != reference");
                    seen.push((title, time, kind, ci, r));
                    chips += 1;
                }
            }
        }
        // Pass 2: the SAME chips again on the now-warm cache. This is the render-to-render case:
        // the height memo answers them, and each answer must still be the reference's.
        let held_before = cache.heights_held();
        for (title, time, kind, ci, want) in &seen {
            let chip = Chip { kind: *kind, title: title.as_str(), time: time.as_str() };
            let ctx = ClampCtx { tier, viewport_w: vw, size_offset: 0.0, budget: chip_content_w(ew[*ci]), title_stack: sans, weight: 700, faces: &faces16, title_minus: dashgo_kiosk::layout::calendar::cal_chip::media_shrink(vw) };
            let mut mm = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.borrow_mut().measure(t, st, w, p, l).width as f64 };
            assert_eq!(chip_clamp_cached(&chip, &ctx, &mut mm, &mut cache), *want, "{tier} memo pass: stale height for {kind:?} {title:?}");
        }
        assert!(held_before > 0 && cache.heights_held() == held_before, "the warm pass grew the height memo: {} -> {}", held_before, cache.heights_held());
        c.clamps += chips * 2;
        println!("{tier}: scene chips {chips} (x2 passes) | cache {} entries, {} bytes, evictions {}", cache.usage().2, cache.usage().1, cache.usage().3);
    }
    println!(
        "C5d3b equivalence: {} wrap comparisons, {} quantized widths, {} scene chip clamps — all identical (max |pen diff| {})",
        c.wraps,
        c.widths,
        c.clamps,
        c.max_pen_diff
    );
    assert!(c.wraps >= 1280 && c.widths >= 10000 && c.clamps >= 900, "coverage shrank: {:?}", (c.wraps, c.widths, c.clamps));
    assert_eq!(c.max_pen_diff, 0.0);
}

/// The height memo (C5d3b) may only answer a chip whose every input matches. Each case here
/// changes exactly one field of [`base_case`] — the key must change with it, and the warm cache
/// must serve the reference's height for the mutated input, never the height it learned for the
/// base one. `height_key` is public precisely so this gate can look at keys directly.
#[test]
fn height_memo_key_reads_every_input() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, other_stack) = preset_stacks("default");
    let mut rp = Replay::new(faces.clone());
    let m16 = rp.measure("0", MONO_VAR_STACK, 500, 16.0, 0.0);
    let at = |adv: f32, asc: f32, dsc: f32, gap: f32| ChipFaces { dm16: FaceAt { adv, ascent: asc, descent: dsc, line_gap: gap } };
    let f0 = at(m16.width, m16.ascent, m16.descent, m16.line_gap);
    let f_adv = at(m16.width + 0.5, m16.ascent, m16.descent, m16.line_gap);
    let f_asc = at(m16.width, m16.ascent + 0.5, m16.descent, m16.line_gap);
    let f_dsc = at(m16.width, m16.ascent, m16.descent + 0.5, m16.line_gap);
    let f_gap = at(m16.width, m16.ascent, m16.descent, m16.line_gap + 0.5);
    let faces_v: Vec<ChipFaces> = vec![f0, f_adv, f_asc, f_dsc, f_gap];
    let f = |i: usize| &faces_v[i];
    let ch = |kind: ChipKind, title: &'static str, time: &'static str| Chip { kind, title, time };
    // (label, chip, tier, viewport, size_offset, budget, stack, weight, face index)
    let cases: Vec<(&str, Chip<'static>, &str, f64, f64, f64, &str, u32, usize)> = vec![
        ("base", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("kind AllDay", ch(ChipKind::AllDay, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("kind Group", ch(ChipKind::Group, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("kind More", ch(ChipKind::More, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("kind Spanbar", ch(ChipKind::Spanbar, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("kind TimeOnly", ch(ChipKind::TimeOnly, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("title +1 char", ch(ChipKind::TimeTitle, "Dentist appointment!", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("title 1 char diff", ch(ChipKind::TimeTitle, "Dentist appointment?", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("title empty", ch(ChipKind::TimeTitle, "", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("time 10:00", ch(ChipKind::TimeTitle, "Dentist appointment", "10:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("time empty", ch(ChipKind::TimeTitle, "Dentist appointment", ""), "base", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("tier compact", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "compact", 1920.0, 0.0, 195.5625, sans, 700, 0),
        ("viewport 1919", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1919.0, 0.0, 195.5625, sans, 700, 0),
        ("size offset 1", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 1.0, 195.5625, sans, 700, 0),
        ("budget +0.0001", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5626, sans, 700, 0),
        ("other stack", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, other_stack, 700, 0),
        ("weight 500", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 500, 0),
        ("face adv +0.5", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 1),
        ("face ascent +0.5", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 2),
        ("face descent +0.5", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 3),
        ("face line_gap +0.5", ch(ChipKind::TimeTitle, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 4),
        // a different chip kind is where the fixed faces actually move the height
        ("More face adv +0.5", ch(ChipKind::More, "Dentist appointment", "9:00 AM"), "base", 1920.0, 0.0, 195.5625, sans, 700, 1),
    ];

    // 1. every case has its own key (one changed field may never reuse another's memo slot).
    let mut keys: Vec<([u64; 4], &str)> = Vec::new();
    let mut seen: std::collections::HashMap<[u64; 4], &str> = std::collections::HashMap::new();
    for (label, chip, tier, vw, off, budget, stack, weight, fi) in &cases {
        let ctx = ClampCtx { tier, viewport_w: *vw, size_offset: *off, budget: *budget, title_stack: stack, weight: *weight, faces: f(*fi), title_minus: dashgo_kiosk::layout::calendar::cal_chip::media_shrink(*vw) };
        let k = height_key(chip, &ctx);
        if let Some(other) = seen.insert(k, *label) {
            panic!("height key collision: {other} and {label} share a key");
        }
        keys.push((k, *label));
    }
    assert_eq!(keys.len(), cases.len());
    assert_eq!(seen.len(), cases.len(), "cases share a key");
    // Q1 (owner D52): the resolved narrow title shrink is its own key dimension — a 15px chip may
    // never be answered with a 17px chip's memoised height.
    {
        let mk = |minus: f64| ClampCtx { tier: "compact", viewport_w: 1024.0, size_offset: 0.0, budget: 73.28125, title_stack: sans, weight: 700, faces: f(0), title_minus: minus };
        let c = ch(ChipKind::AllDay, "Dentist appointment", "");
        assert_ne!(height_key(&c, &mk(0.0)), height_key(&c, &mk(2.0)), "title_minus must move the height key");
    }

    // 2. filled one case at a time, the memo must serve each case the reference's own clamp.
    let mut cache = WrapCache::new();
    for (label, chip, tier, vw, off, budget, stack, weight, fi) in &cases {
        let ctx = ClampCtx { tier, viewport_w: *vw, size_offset: *off, budget: *budget, title_stack: stack, weight: *weight, faces: f(*fi), title_minus: dashgo_kiosk::layout::calendar::cal_chip::media_shrink(*vw) };
        let mut mr = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.measure(t, st, w, p, l).width as f64 };
        let want = chip_clamp_reference(chip, &ctx, &mut mr);
        let mut mm = |t: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { rp.measure(t, st, w, p, l).width as f64 };
        let got = chip_clamp_cached(chip, &ctx, &mut mm, &mut cache);
        assert_eq!(got, want, "{label}: the warm memo served another input's height");
    }
    assert_eq!(cache.heights_held(), cases.len(), "every case should hold exactly one memo entry");
    println!("C5d3b height memo: {} single-field cases, all keys distinct, all answers exact", cases.len());
}
