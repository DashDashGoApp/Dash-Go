#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
// T2c measurement tests: `Measure(text, face, px)` validated against WebKit's OWN measurements.
//
// Every text item in the frame fixtures carries `g`: the per-character boxes WebKitGTK 2.52.6
// reported on the dev device (Range rects: [ch, x, y, w, h, source-char-index]). Those boxes are the
// measurement oracle for the caret model (plan T4 K1): our caret x at the boundary before character
// `idx` must land where WebKit put that character's pen position, and the run width must match the
// recorded pen end. Two properties of the data decide how the comparison may be used:
//
//  1. The committed fixtures are sanitized (tools/sanitize-dl.py): letters/digits were replaced by
//     random ones of the SAME CLASS, but the glyph boxes still come from the ORIGINAL string, so on
//     a proportional font the recorded advances belong to different characters than the ones we
//     measure and a mismatch proves nothing. Over the fixtures the comparison is therefore restricted
//     to width-neutral runs: every character resolves to ONE monospace face (equal advance for every
//     letter/digit — asserted by `mono_faces_are_width_neutral`), so the scrambling cannot change one.
//  2. Unsanitized captures exist locally, never committed, and nothing derived from their text is
//     written either: set DASHGO_KIOSK_SCENES=<dir of raw *.json display lists> to run the SAME
//     comparison over every run of every scene, proportional included; without it that test skips.
//
// The error is the distance to WebKit's *rendered* pen positions, and those are grid-quantized: every
// recorded position is an integer (or a constant fractional element origin plus integers), i.e.
// round(cumulative hinted advance + ls). So ~0.5 px of any measured error is the fixture's own
// quantization, and up to ~0.5 px/character more is WebKit's hinted (grid-fitted) advance versus our
// unhinted shaping — the native path places glyphs on sub-pixel pens on purpose, so that part is a
// policy difference, not a bug. Both sit inside the numbers below; neither is hidden.
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dashgo_kiosk::render::{CacheBudgets, Face, Replay, fontreg, grapheme_boundaries, hit_test, load_faces};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn scenes_dir() -> Option<PathBuf> { std::env::var("DASHGO_KIOSK_SCENES").ok().map(PathBuf::from).filter(|p| p.is_dir()) }
fn json_file(p: &Path) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap() }

// ---------------------------------------------------------------- the comparison

/// One same-baseline stretch of a text item: its source characters plus WebKit's boxes, x-relative to
/// the first glyph (`x`, recorded rect width `w`, source character index).
struct Run { stack: String, weight: u32, px: f32, ls: f32, chars: Vec<char>, i0: usize, boxes: Vec<(f32, f32, usize)> }

/// Split every text item of a display list into runs.
fn runs_of(dl: &Value, out: &mut Vec<Run>) {
    for it in dl["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        let (Some(s), Some(gs)) = (it["s"].as_str(), it["g"].as_array()) else { continue };
        if gs.is_empty() || gs.iter().any(|v| v.as_array().is_none_or(|a| a.len() < 6)) { continue; } // need a char index per box
        let chars: Vec<char> = s.chars().collect();
        let g: Vec<(f32, f32, f32, usize)> = gs.iter().filter_map(|v| {
            let a = v.as_array()?;
            let num = |i: usize| a.get(i).and_then(|n| n.as_f64()).map(|x| x as f32);
            Some((num(1)?, num(2)?, num(3)?, a.get(5).and_then(|n| n.as_u64()).unwrap_or(0) as usize))
        }).collect();
        if g.len() != gs.len() { continue; }
        let stack = it["ff"].as_str().unwrap_or("").to_string();
        let weight = it["fw"].as_str().and_then(|w| w.parse().ok()).unwrap_or(400);
        let (px, ls) = (it["fs"].as_f64().unwrap_or(0.0) as f32, it["ls"].as_f64().unwrap_or(0.0) as f32);
        // A source character between two boxes that got no box of its own is a collapsed space: it
        // still advances the pen, so it stays inside the run — unless it is a line break, which
        // starts a new line, and `measure` is single-line by design.
        let breaks = |a: usize, b: usize| (a + 1..=b.min(chars.len().saturating_sub(1))).any(|k| matches!(chars.get(k), Some('\n' | '\r')));
        let mut i = 0;
        while i < g.len() {
            let y0 = g[i].1;
            let mut j = i + 1;
            while j < g.len() && (g[j].1 - y0).abs() < 0.5 && g[j].2 > g[j - 1].2 && g[j].3 > g[j - 1].3 && !breaks(g[j - 1].3, g[j].3) { j += 1; }
            let (i0, i1) = (g[i].3, g[j - 1].3 + 1);
            if i1 <= chars.len() && i1 > i0 {
                let x0 = g[i].0;
                out.push(Run { stack: stack.clone(), weight, px, ls, chars: chars[i0..i1].to_vec(), i0,
                    boxes: g[i..j].iter().map(|b| (b.0 - x0, b.2, b.3)).collect() });
            }
            i = j;
        }
    }
}

/// A run is comparable on sanitized data iff every character resolves to ONE monospace face: the
/// scrambler permutes letters/digits within their class and a monospace face gives every one of them
/// the same advance (`mono_faces_are_width_neutral`), so its advances are scramble-invariant.
fn width_neutral(faces: &[Face], r: &Run) -> bool {
    if r.chars.is_empty() || r.px <= 0.0 { return false; }
    let Some((pi, _)) = fontreg::pick(faces, &r.stack, r.weight, r.chars[0]) else { return false };
    if !faces[pi].font.metrics(&[]).is_monospace { return false; }
    r.chars.iter().all(|c| fontreg::pick(faces, &r.stack, r.weight, *c).map(|p| p.0) == Some(pi))
}

#[derive(Default)]
struct Agg {
    runs: usize, skipped: usize, positions: usize, pos_w5: usize, pos_w1: usize, pos_w2: usize,
    run_le1: usize, run_le2: usize, run_gt3: usize, ws: usize, w_le1: usize, w_le2: usize,
    max_run: f32, max_w: f32, worst: Vec<(f32, String, u32, f32, f32, usize)>,
}

/// Compare one run against WebKit's boxes. `dump` (DASHGO_MEASURE_DEBUG=1, sanitized corpora only)
/// prints the worst runs — the raw captures' strings must never be printed or written.
fn compare(r: &mut Replay, run: &Run, a: &mut Agg, dump: bool) {
    let text: String = run.chars.iter().collect();
    let m = r.measure(&text, &run.stack, run.weight, run.px, run.ls);
    let mut max_err = 0.0f32;
    for &(x, _w, ci) in &run.boxes {
        let err = (m.caret_x(m.boundary_at_char(ci - run.i0)) - x).abs();
        a.positions += 1;
        a.pos_w5 += (err <= 0.5) as usize; a.pos_w1 += (err <= 1.0) as usize; a.pos_w2 += (err <= 2.0) as usize;
        max_err = max_err.max(err);
    }
    let last = run.boxes.len() - 1;
    a.runs += 1;
    // Width is only comparable when the run's source range ends at its last box (WebKit records no box
    // for a collapsed space, and unmeasured trailing characters move the pen end by their advances
    // alone). The pen end is x(last) + advance(last glyph) + ls, with that advance read off the record
    // itself: the pen step in front of an identical character elsewhere in the run, else the glyph's
    // own rect width — both already carry the ls that follows the glyph (step = rect = advance + ls).
    if run.boxes[last].2 + 1 == run.i0 + run.chars.len() {
        let lastc = run.chars[run.boxes[last].2 - run.i0];
        let adv = (0..last).rev()
            .find(|&i| run.boxes[i + 1].2 == run.boxes[i].2 + 1 && run.chars[run.boxes[i].2 - run.i0] == lastc)
            .map(|i| run.boxes[i + 1].0 - run.boxes[i].0)
            .unwrap_or(run.boxes[last].1);
        let werr = (m.width - (run.boxes[last].0 + adv)).abs();
        a.ws += 1;
        a.w_le1 += (werr <= 1.0) as usize; a.w_le2 += (werr <= 2.0) as usize; a.max_w = a.max_w.max(werr);
    }
    a.run_le1 += (max_err <= 1.0) as usize; a.run_le2 += (max_err <= 2.0) as usize;
    a.run_gt3 += (max_err > 3.0) as usize; a.max_run = a.max_run.max(max_err);
    let fam = run.stack.split(',').next().unwrap_or("").trim_matches(['"', '\'']).to_string();
    // the worst 10 DISTINCT (face, weight, px, ls) configurations, each carrying its worst run
    let key = (&fam, run.weight, run.px, run.ls);
    if a.worst.iter().any(|w| (&w.1, w.2, w.3, w.4) == key) {
        for h in a.worst.iter_mut() {
            if (&h.1, h.2, h.3, h.4) == key && max_err > h.0 { *h = (max_err, fam.clone(), run.weight, run.px, run.ls, run.chars.len()); }
        }
    } else {
        a.worst.push((max_err, fam.clone(), run.weight, run.px, run.ls, run.chars.len()));
        a.worst.sort_by(|p, q| q.0.total_cmp(&p.0));
        a.worst.truncate(10);
    }
    if dump && max_err > 1.5 && a.worst.iter().filter(|w| w.0 > 1.5).count() < 6 {
        eprintln!("DUMP err={max_err:.2} px={} ls={} weight={} face={fam} chars={text:?}\n  webx={:?}",
            run.px, run.ls, run.weight, run.boxes.iter().map(|b| (b.2, b.0)).collect::<Vec<_>>());
    }
}

/// One corpus, bucketed by whether the run's primary face is rendered with WebKit's synthetic bold
/// (`Replay.bold_adv` is the advance knob the caret model inherits from painting — see `parity`).
fn compare_corpus(r: &mut Replay, files: &[PathBuf], faces: &[Face], neutral_only: bool, dump: bool) -> [Agg; 3] {
    let mut a = [Agg::default(), Agg::default(), Agg::default()];
    for f in files {
        let mut runs = vec![];
        runs_of(&json_file(f), &mut runs);
        for run in &runs {
            if neutral_only && !width_neutral(faces, run) { a[0].skipped += 1; continue; }
            let non_ws = run.chars.iter().find(|c| !c.is_whitespace()).copied().unwrap_or('0');
            let synth = fontreg::pick(faces, &run.stack, run.weight, non_ws).is_some_and(|(_, synth)| synth);
            let bucket = if synth { 2 } else { 1 };
            compare(r, run, &mut a[0], dump);
            compare(r, run, &mut a[bucket], dump);
        }
    }
    a
}

fn pct(n: usize, d: usize) -> f64 { if d == 0 { 0.0 } else { 100.0 * n as f64 / d as f64 } }

fn report(label: &str, a: &Agg) {
    eprintln!("== {label}: {} runs, {} compared glyph positions{}", a.runs, a.positions,
        if a.skipped > 0 { format!(" ({} runs not comparable on sanitized data)", a.skipped) } else { String::new() });
    eprintln!("   caret |err| vs WebKit pen: <=0.5px {:.2}%  <=1px {:.2}%  <=2px {:.2}%   per-run max: <=1px {:.2}%  <=2px {:.2}%  >3px {}  worst {:.2}px",
        pct(a.pos_w5, a.positions), pct(a.pos_w1, a.positions), pct(a.pos_w2, a.positions), pct(a.run_le1, a.runs), pct(a.run_le2, a.runs), a.run_gt3, a.max_run);
    eprintln!("   run width vs WebKit pen end ({} of {} runs comparable): <=1px {:.2}%  <=2px {:.2}%  worst {:.2}px",
        a.ws, a.runs, pct(a.w_le1, a.ws), pct(a.w_le2, a.ws), a.max_w);
    for (e, fam, w, px, ls, n) in &a.worst { eprintln!("   worst {:>6.2}px  face={fam} weight={w} px={px} ls={ls} worst run {n} chars", e); }
}

/// The gate (plan T2c): >= 95 % of runs within 1 px of WebKit's own pen positions, none beyond 3 px.
fn gate(label: &str, a: &Agg) {
    assert!(a.runs > 50, "{label}: too few comparable runs ({})", a.runs);
    let p = pct(a.run_le1, a.runs);
    assert!(p >= 95.0, "{label}: only {p:.2}% of runs have max caret error <= 1px (gate 95%) over {} runs, worst {:.2}px", a.runs, a.max_run);
    assert!(a.run_gt3 == 0, "{label}: {} runs with caret error > 3px (worst {:.2}px)", a.run_gt3, a.max_run);
}

fn corpus_files(which: &str) -> Vec<PathBuf> {
    if which != "fixtures" {
        let dir = std::env::var("DASHGO_KIOSK_SCENES").map(PathBuf::from).unwrap_or_default();
        let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().and_then(|x| x.to_str()) == Some("json")).collect();
        assert!(!v.is_empty(), "no .json scenes in {}", dir.display());
        v.sort();
        return v;
    }
    ["main", "menu", "osk", "day", "chores"].iter().map(|s| root().join("fixtures").join(format!("{s}.json")))
        .inspect(|p| assert_eq!(json_file(p)["sanitized"], true, "{}: fixture is not sanitized", p.display())).collect()
}

/// Measure a corpus with the configured engine and again with the synthetic-bold advance knob at
/// +1.0 (the superseded R0b value), report every bucket, and assert the gate on every bucket.
fn parity(which: &str, label: &str, neutral_only: bool) {
    let files = corpus_files(which);
    let dump = std::env::var("DASHGO_MEASURE_DEBUG").is_ok() && which == "fixtures";
    let faces = load_faces(&fonts());
    let mut r = Replay::new(faces.clone());
    let cur = compare_corpus(&mut r, &files, &faces, neutral_only, dump);
    for (i, name) in [(0, "ALL RUNS"), (1, "real-bold runs (no synthesis)"), (2, "synthetic-bold runs (WebKit fake bold)")] { report(&format!("{label} — {name}"), &cur[i]); }
    // counterfactual: the superseded bold_adv = +1.0 (R0b) — kept on record; the T2d pixel evidence
    // (tests/inkparity.rs, reflow snap off) chose 0 over it on every bold scene (main MAD 2.735 vs 3.253)
    r.bold_adv = 1.0;
    let ctr = compare_corpus(&mut r, &files, &faces, neutral_only, false);
    r.bold_adv = 0.0;
    report(&format!("{label} — ALL RUNS, bold_adv = +1.0 (superseded R0b counterfactual)"), &ctr[0]);

    // T2d: bold_adv defaults to 0, so every bucket — synthetic-bold included — is now gated:
    // no caret past 3 px, >= 99 % of runs within 2 px, >= 95 % of comparable widths within 2 px
    // of WebKit's pen end, and the gate itself (>= 95 % of runs within 1 px, none past 3 px).
    for (i, name) in [(0, "all runs"), (1, "real-bold runs"), (2, "synthetic-bold runs")] {
        let a = &cur[i];
        if a.runs > 0 {
            assert!(a.run_gt3 == 0, "{label} {name}: {} runs with caret error > 3px (worst {:.2}px)", a.run_gt3, a.max_run);
            assert!(pct(a.run_le2, a.runs) >= 99.0, "{label} {name}: only {:.2}% of runs within 2px", pct(a.run_le2, a.runs));
            gate(&format!("{label} — {name}"), a);
        }
        if a.ws >= 50 { assert!(pct(a.w_le2, a.ws) >= 95.0, "{label} {name}: only {:.2}% of widths within 2px of WebKit's pen end", pct(a.w_le2, a.ws)); }
    }
    // the superseded knob must still measurably skew the synthetic bucket (the counterfactual is
    // real evidence, not a no-op): +1.0 px per character cannot beat the chosen default
    if cur[2].runs > 50 {
        assert!(pct(cur[2].run_le1, cur[2].runs) >= pct(ctr[2].run_le1, ctr[2].runs),
            "{label}: bold_adv = 0 no longer beats bold_adv = +1.0 on the synthetic bucket ({}% vs {}% within 1px)",
            pct(cur[2].run_le1, cur[2].runs), pct(ctr[2].run_le1, ctr[2].runs));
        assert!(ctr[2].max_run > cur[2].max_run + 0.5, "{label}: the +1.0 counterfactual no longer skews (worst {:.2} vs {:.2})", ctr[2].max_run, cur[2].max_run);
    }
}

/// Sanitized fixtures, width-neutral (monospace) runs only — the committed gate.
#[test]
fn webkit_caret_parity_on_fixture_monospace_runs() { parity("fixtures", "fixtures (monospace runs only)", true); }

/// The same comparison over the unsanitized local captures: every run, proportional included.
/// DASHGO_KIOSK_SCENES unset → skipped (those captures are never committed).
#[test]
fn webkit_caret_parity_on_unsanitized_scenes() {
    if scenes_dir().is_none() { eprintln!("SKIP: DASHGO_KIOSK_SCENES is not set (raw captures are never committed)"); return; }
    parity("scenes", "unsanitized scenes (every run)", false);
}

/// Why the fixture methodology restricts itself to monospace: every letter/digit of a monospace face
/// has the same advance, so the sanitizer's same-class letter swap is width-neutral. Proportional
/// faces are the opposite (that is why they are excluded).
#[test]
fn mono_faces_are_width_neutral() {
    let faces = load_faces(&fonts());
    let probe = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut checked = 0;
    for stack in ["\"DM Mono\", \"DM Mono Fallback\", \"DejaVu Sans Mono\", ui-monospace, monospace", "\"DejaVu Sans Mono\""] {
        for weight in [400u32, 600, 700, 900] {
            for px in [12.5f32, 16.0, 18.0, 21.0, 23.0, 30.0] {
                let Some((pi, _)) = fontreg::pick(&faces, stack, weight, 'A') else { continue };
                assert!(faces[pi].font.metrics(&[]).is_monospace, "{stack} @{weight} picked a proportional face");
                let span = probe.chars().fold((f32::MAX, f32::MIN), |(lo, hi), c| {
                    assert_eq!(fontreg::pick(&faces, stack, weight, c).map(|p| p.0), Some(pi), "{c} fell back for {stack} @{weight}");
                    let a = faces[pi].font.glyph_metrics(&[]).scale(px).advance_width(faces[pi].font.charmap().map(c));
                    (lo.min(a), hi.max(a))
                });
                assert!(span.1 - span.0 < 1e-4, "{stack} @{weight} @{px}px advance span {} (not monospace)", span.1 - span.0);
                checked += 1;
            }
        }
    }
    assert!(checked >= 24, "expected the mono stacks to resolve, checked {checked} combos");
    // and a proportional face is NOT width neutral (so the exclusion is not vacuous)
    let stack = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, sans-serif";
    let fi = fontreg::pick(&faces, stack, 700, 'M').expect("Libre Franklin resolves").0;
    assert_eq!((faces[fi].name, faces[fi].weight), ("libre franklin", 700), "stack must resolve to the real 700 face");
    assert!(!faces[fi].font.metrics(&[]).is_monospace, "Libre Franklin must not look monospace");
    let f = &faces[fi];
    let w = |c: char| f.font.glyph_metrics(&[]).scale(19.0).advance_width(f.font.charmap().map(c));
    assert!(w('i') + 4.0 < w('M'), "Libre Franklin looks monospace: {} vs {}", w('i'), w('M'));
}

// ---------------------------------------------------------------- caret metrics (K0 fields)

/// The K0 input fields (T2 font matrix §7): `font: 700 17px/1.2 var(--sans)` for the OSK/list/
/// maintenance/routines/board/chore fields (18px for `.todo-client-id` and the lists prompt), the
/// mono PIN display (`850`/`900` on the mono stack, i.e. synthetic bold on DM Mono-500) and the
/// control PIN dots (`--mono 30px`, letter-spacing 8px). For each: the caret x of every boundary of
/// a sample string is strictly increasing, hit_test maps every boundary back to itself and every
/// glyph half to the right boundary, and the baseline metrics are the field face's own scaled to px.
#[test]
fn caret_metrics_for_the_k0_input_fields() {
    let sans = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"Noto Sans\", \"DejaVu Sans\", sans-serif";
    let mono = "\"DM Mono\", \"DM Mono Fallback\", \"DejaVu Sans Mono\", ui-monospace, monospace";
    let faces = load_faces(&fonts());
    let mut r = Replay::new(faces.clone());
    let sample = "Passw0rd · 2026-11-20 07:30"; // letters, digits, punctuation, spaces
    let cases = [(sans, 700u32, 17.0f32, 0.0f32), (sans, 700, 18.0, 0.0), (mono, 850, 30.0, 8.0), (mono, 900, 24.0, 0.0),
        (mono, 850, 21.0, 0.0), (sans, 700, 17.0, 0.85), (mono, 600, 12.5, 0.375)];
    for (stack, weight, px, ls) in cases {
        let m = r.measure(sample, stack, weight, px, ls);
        let n = m.graphemes();
        assert_eq!(n, sample.chars().count(), "ASCII sample: one boundary per char");
        assert_eq!(m.caret[0], 0.0);
        assert!((m.caret[n] - m.width).abs() < 1e-4, "last caret must sit at the run end");
        for i in 1..=n { assert!(m.caret[i] > m.caret[i - 1], "caret must be strictly increasing (px={px} ls={ls})"); }
        assert!(m.width > 0.0);
        for b in 0..=n {
            assert_eq!(hit_test(&m, m.caret[b]), b, "exact boundary px={px} ls={ls}");
            if b < n {
                let mid = (m.caret[b] + m.caret[b + 1]) / 2.0;
                assert_eq!(hit_test(&m, m.caret[b] + 0.01), b, "left half of glyph {b}");
                assert_eq!(hit_test(&m, mid + 0.01), b + 1, "right half of glyph {b}");
            }
        }
        assert_eq!((hit_test(&m, -50.0), hit_test(&m, m.width + 50.0)), (0, n));
        let mid = (m.caret[0] + m.caret[1]) / 2.0;
        assert_eq!(hit_test(&m, mid), 1, "ties go right");
        let fi = fontreg::pick(&faces, stack, weight, '0').unwrap().0;
        let fm = faces[fi].font.metrics(&[]).scale(px);
        assert_eq!((m.ascent, m.descent, m.line_gap), (fm.ascent, fm.descent, fm.leading), "field metrics");
        assert!(m.ascent > 0.55 * px && m.ascent < 1.3 * px, "ascent {}/{}", m.ascent, px);
        assert!(m.descent > 0.1 * px && m.descent < 0.5 * px, "descent {}/{}", m.descent, px);
        assert!(m.content_height() > px && m.content_height() < 1.5 * px, "caret height {}", m.content_height());
    }
    // letter-spacing is in the caret too: +8px ls moves every caret by 8px per preceding character
    let a = r.measure("000000", mono, 850, 30.0, 0.0);
    let b = r.measure("000000", mono, 850, 30.0, 8.0);
    assert!((b.caret[1] - a.caret[1] - 8.0).abs() < 1e-4);
    assert!((b.width - a.width - 48.0).abs() < 1e-3, "6 chars x 8px ls");
}

// ---------------------------------------------------------------- graphemes, purity, cache

/// Character-level granularity plus the merges the caret model needs (ZWJ, marks, RI pairs, CRLF).
#[test]
fn grapheme_boundaries_merge_marks_zwj_ri_and_crlf() {
    let b = |s: &str| grapheme_boundaries(&s.chars().collect::<Vec<char>>());
    assert_eq!(b(""), vec![0]);
    assert_eq!(b("abc"), vec![0, 1, 2, 3]);
    assert_eq!(b("e\u{0301}x"), vec![0, 2, 3], "combining accent joins its base");
    assert_eq!(b("\u{1F1E6}\u{1F1E9}A"), vec![0, 2, 3], "regional indicator pair is one grapheme");
    assert_eq!(b("\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}"), vec![0, 5], "ZWJ family sequence is one grapheme");
    assert_eq!((b("a\r\nb"), b("a\nb")), (vec![0, 1, 3, 4], vec![0, 1, 2, 3]), "CRLF and LF are one grapheme each");
    assert_eq!(b("\u{1F3F4}\u{FE0F}"), vec![0, 2], "variation selector joins its base");
}

/// Measurement never paints: no pixels, no glyph cache growth, no placement state.
#[test]
fn measure_never_touches_the_frame_or_the_caches() {
    let faces = load_faces(&fonts());
    let mut r = Replay::new(faces.clone());
    let sc = dashgo_kiosk::render::Scene::from_json(&json_file(&root().join("fixtures").join("main.json")));
    r.paint(&sc);
    let before = r.pm.data().to_vec();
    let (glyphs, counts) = (r.cache_usage()[0].1, r.counts());
    assert!(counts.painted() > 0, "the paint produced no per-kind counts: the frame is empty");
    for i in 0..200 { r.measure(&format!("the quick brown fox {i}"), "\"DM Mono\", monospace", 700, 21.0, 0.5); }
    assert_eq!(before, r.pm.data().to_vec(), "measure changed the frame");
    assert_eq!(glyphs, r.cache_usage()[0].1, "measure grew the glyph cache");
    assert_eq!(counts, r.counts(), "measure painted something");
}

/// The measurement cache: hits are memoised, the byte budget holds, and a `bold_adv` change
/// invalidates everything (advances depend on it).
#[test]
fn measurement_cache_is_bounded_and_deterministic() {
    let faces = load_faces(&fonts());
    let stack = "\"Libre Franklin\", system-ui, sans-serif";
    // a deliberately tiny measurement budget: the eviction path must work for this cache too
    let b = CacheBudgets { measure_bytes: 4 << 10, ..CacheBudgets::default() };
    let mut r = Replay::with_budgets(faces.clone(), b);
    for i in 0..200 { let t = format!("message line number {i} with some length to it"); r.measure_cached(&t, stack, 800, 46.0, -1.15); }
    let (name, bytes, entries, ev) = r.measure_cache_usage();
    assert_eq!(name, "measure");
    assert_eq!(entries + ev, 200, "every insert is either held or evicted");
    assert!(ev > 0, "200 strings over a 4 KiB budget must evict (bytes {bytes}, entries {entries})");
    assert!(bytes <= 4 << 10, "cache holds {bytes} bytes over its 4 KiB budget");
    // the default budget holds a whole dashboard's worth of strings without evicting
    let mut d = Replay::new(faces.clone());
    for i in 0..400 { let t = format!("message line number {i} with some length to it"); d.measure_cached(&t, stack, 800, 46.0, -1.15); }
    let (dn, dbytes, dentries, dev) = d.measure_cache_usage();
    assert_eq!((dn, dentries, dev), ("measure", 400, 0), "default budget evicted at {dbytes} bytes");
    assert!(dbytes <= CacheBudgets::default().measure_bytes, "default cache {dbytes} over budget");
    // hit path: the same key returns the same entry, and the entry equals a cold measurement
    let a = r.measure_cached("budget probe", stack, 700, 17.0, 0.0);
    assert!(Arc::ptr_eq(&a, &r.measure_cached("budget probe", stack, 700, 17.0, 0.0)), "cache hit must hand back the same entry");
    assert_eq!(*a, r.measure("budget probe", stack, 700, 17.0, 0.0), "cache must not change results");
    assert!(!Arc::ptr_eq(&a, &r.measure_cached("budget probe", stack, 700, 17.0, 0.5)), "ls is part of the key");
    assert!(!Arc::ptr_eq(&a, &r.measure_cached("budget probe", "\"DejaVu Sans\", sans-serif", 700, 17.0, 0.0)), "stack is part of the key");
    // bold_adv is part of the identity
    r.bold_adv = 2.0;
    assert!(!Arc::ptr_eq(&a, &r.measure_cached("budget probe", stack, 700, 17.0, 0.0)), "bold_adv change must invalidate");
    r.bold_adv = 0.0;
    r.drop_measurements();
    assert_eq!((r.measure_cache_usage().1, r.measure_cache_usage().2), (0, 0), "drop_measurements must flush");
}
