// C8b2 WebKit gate: the ticker's scroll ON/OFF + seconds DECISION, where the text width comes from
// the T2 Measure seam instead of a DOM read, against two sanitized WebKitGTK 2.52.6 captures
// (tools/capture/capture_lists_ticker.sh: REAL app CSS — base/responsive/lite-dashboard/
// lists-dock — + REAL kiosk fonts, html.profile-lite, the dev device's en-GB locale archive; the
// capture asserts the real families loaded and navigator.language == 'en-GB').
//
// For every case the gate recomputes the MeasureTicker decision twice: WebKit's own (scrollWidth of
// `.listsdock-ticker-copy` + 48 vs the viewport clientWidth) and the native one (T2 measure(text)
// + the copy's computed padding, ceil, + 48 vs the SAME clientWidth).
//
// HONESTY CONTRACT (owner: no hidden tolerance in this gate):
//   (a) the ON/OFF decision must match on EVERY case at both viewports — no exception;
//   (b) the stamped SECONDS must match on every case except those named in KNOWN_OPEN below, and a
//       listed case is only allowed to be open if it provably sits inside the seam's own measured
//       residual at a 26-px seconds bin edge (both widths + the edge are printed). A listed case
//       that no longer drifts FAILS the gate, so the table cannot rot;
//   (c) the width delta |scrollWidth - (measure + padding)| is only REPORTED — max per size and per
//       case class. There is no per-case width assertion hiding the residual: this chunk proves the
//       decision, the width seam itself is a separate (open) seam.
//
// WIDTH SEAM (open, next T2 chunk): the ticker face is Libre Franklin 800 @15px/750. The capture's
// probe table (cap["probes"]) shows WebKit's pen positions for this FACE are HINTED and snapped to
// the 1/64 px grid, not to whole CSS px ('W' 17, 'WW' 33.765625 = 17 + 16.765625, 'WWWWWW'
// 84.046875 — a 16.765625 = 16+49/64 advance), i.e. Libre Franklin is NOT one of the whole-px
// faces (DM Mono / DejaVu Sans, see the parity skill). Neither existing seam is that measure: the
// raw T2 sum is the UNHINTED advance sum, and `cal_wrap::quantized_width` rounds every
// prefix-difference to a whole px. Both are printed for every case; the gate's native lane uses
// the quantized model (`USE_QUANTIZED`) because it is the closer of the two on this corpus
// (max |scrollWidth - seam| 26.00px vs 36.58px, per-class table below), and the KNOWN_OPEN set
// below is exactly the seconds bins the leftover residual mis-bins.
//
// MUTATION EVIDENCE: changing the `+ 48.0` in src/layout/lists_ticker.rs::measure_ticker to `+ 40.0`
// fails this gate twice over: the PAD_PROBE table below (sw/cw pairs chosen so the +48 vs +40 delta
// straddles both the move threshold and a 26-px seconds bin), and the real-capture decision table.
// The pure replay gate (tests/layout_lists_ticker.rs) fails on the same mutation.
use dashgo_kiosk::layout::calendar::cal_wrap::quantized_width;
use dashgo_kiosk::layout::lists_ticker::measure_ticker;
use dashgo_kiosk::render::{Replay, load_faces};
use serde_json::Value;
use std::collections::BTreeMap;

const SANS: &str = "\"Libre Franklin\", \"Libre Franklin Fallback\", Inter, \"Noto Sans\", \"DejaVu Sans\", -apple-system, system-ui, \"Segoe UI\", sans-serif";
/// lists-dock.js:300 on the WebKit side of the gate. The Rust side's +48 lives in
/// src/layout/lists_ticker.rs (that is the line the mutation flips).
const PAD_JS: f64 = 48.0;
/// The seam the native lane measures through (see the WIDTH SEAM note in the header).
const USE_QUANTIZED: bool = true;

/// Seconds the JS stamps: max(28, min(90, ceil(needed/26))).
fn seconds_wanted(needed: f64) -> f64 {
    (needed / 26.0).ceil().min(90.0).max(28.0)
}

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn css_px(s: &str) -> f64 {
    s.trim_end_matches("px").trim().parse::<f64>().unwrap_or(0.0)
}

/// (viewport, case id) pairs whose SECONDS drift, and only because the native width lands inside
/// the seam's own measured residual for that case class at a ceil(needed/26) bin edge. Each entry
/// is verified every run (see the KNOWN_OPEN checks in `gate`); an entry that stops drifting, or a
/// drift that is not listed, fails the gate.
const KNOWN_OPEN: &[(&str, &str)] = &[
    // webkit sw 1096 -> needed 1144 = 26*44 (44s) | seam width 1101 -> needed 1149 (45s): the seam
    // is 5px past the 1144 bin edge, the word-repeat class's measured residual is 26.00px
    ("1024x600", "t10"),
    // sw 1443 -> 1491 (58s) | seam 1469 -> 1517 (59s): 9px past the 1508 = 26*58 edge, resid 26.00px
    ("1024x600", "t12"),
    // sw 1436 -> 1484 (58s) | seam 1432 -> 1480 (57s): 2px short of the 1482 = 26*57 edge, resid 12.00px
    ("1024x600", "t20"),
    // sw 1984 -> 2032 (79s) | seam 1980 -> 2028 (78s): exactly ON the 2028 = 26*78 edge, resid 12.00px
    ("1024x600", "t25"),
    // sw 1566 -> 1614 (63s) | seam 1564 -> 1612 (62s): exactly ON the 1612 = 26*62 edge, resid 2.00px
    ("1024x600", "t80"),
    // the same t25 text at the wide viewport: sw 1984 -> 2032 (79s) | seam 1980 -> 2028 (78s)
    ("1920x1080", "t25"),
];

/// (scrollWidth, clientWidth, expected seconds) probes that pin the `+48` pad of measure_ticker on
/// its own. Not WebKit measurements — arithmetic probes over the same decision function the capture
/// cases ride. Each row is inside the band where +48 and +40 disagree: e.g. sw 2010/cw 2054 needs
/// 2058 (moving, 80s) where +40 would need 2050 (off, and 2050/2058 straddle the bin 2054 = 26*79).
const PAD_PROBE: &[(f64, f64, &str)] = &[(2010.0, 2054.0, "80s"), (2036.0, 2082.0, "81s"), (1999.0, 2046.0, "79s")];

struct Row {
    id: String,
    class: String,
    sw: f64,
    cw: f64,
    raw: f64,
    qz: f64,
    model: f64,
    wdiff: f64,
    needed_w: f64,
    needed_r: f64,
    moving_w: bool,
    moving_r: bool,
    secs_w: f64,
    secs_r: Option<f64>,
}

struct GateStat {
    total: usize,
    decision_ok: usize,
    seconds_ok: usize,
    moving: usize,
    known_open_used: usize,
    max_wdiff: f64,
    max_wdiff_qz: f64,
    per_class: BTreeMap<String, (f64, usize)>,
}

/// CSS collapses every whitespace run to one space (the capture records `whiteSpace: "nowrap"` on
/// the copy; the app's rule is `nowrap`, and both nowrap and normal collapse runs and trim leading
/// runs). The ticker text's "  \u{2022}  " separators therefore MEASURE with single spaces — the
/// native lane must collapse the same way before measuring (QUIRK, recorded for T5).
fn css_collapse(s: &str) -> String {
    let mut out = String::new();
    let mut ws = false;
    let mut started = false;
    for c in s.chars() {
        if c.is_whitespace() {
            ws = true;
        } else {
            if ws && started {
                out.push(' ');
            }
            ws = false;
            started = true;
            out.push(c);
        }
    }
    out
}

fn rust_secs(out: &Value) -> Option<f64> {
    out["seconds"].as_str().and_then(|s| s.strip_suffix('s')?.parse::<f64>().ok())
}

fn gate(file: &str, texts: &[Value], classes: &[String], drop: &[usize]) -> GateStat {
    let cap = load(file);
    assert_eq!(cap["engine"], "WebKitGTK 2.52.6");
    assert_eq!(cap["lang"], "en-GB", "{file}: must run with the dev device's en-GB locale state");
    assert_eq!(cap["profileLite"], true, "{file}: lite profile state");
    let faces: Vec<&str> = cap["fontFaces"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(faces.contains(&"libre franklin/400:loaded") && faces.contains(&"libre franklin/800:loaded"), "{file}: the real sans faces must be loaded: {faces:?}");

    let cw_all: Vec<f64> = cap["tickers"].as_array().unwrap().iter().map(|t| t["clientWidth"].as_f64().unwrap()).collect();
    assert!(cw_all.iter().all(|c| *c == cw_all[0]), "{file}: the ticker viewport clientWidth must be uniform across cases");
    println!("{file}: viewport {}x{} dpr {}, ticker viewport clientWidth {}, {} captured tickers", cap["viewport"]["w"], cap["viewport"]["h"], cap["viewport"]["dpr"], cw_all[0], cw_all.len());

    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")));
    let mut rows: Vec<Row> = Vec::new();
    for t in cap["tickers"].as_array().unwrap() {
        let id = t["id"].as_str().unwrap();
        let idx: usize = id[1..].parse().unwrap();
        let text = css_collapse(texts[idx].as_str().unwrap());
        // the recorded computed font IS the T2 seam input (assert the expected ticker cascade)
        assert_eq!(t["fontSize"], "15px", "{id}: ticker font size");
        assert_eq!(t["fontWeight"], "750", "{id}: ticker font weight");
        assert_eq!(t["fontFamily"], SANS, "{id}: ticker font stack");
        assert_eq!(t["whiteSpace"], "nowrap", "{id}: ticker white-space");
        assert_eq!(t["paddingLeft"], "14px", "{id}");
        assert_eq!(t["paddingRight"], "48px", "{id}");
        let ls = match t["letterSpacing"].as_str().unwrap() {
            "normal" => 0.0,
            other => css_px(other),
        };
        let (sw, cw) = (t["scrollWidth"].as_f64().unwrap(), t["clientWidth"].as_f64().unwrap());
        let pad_total = css_px(t["paddingLeft"].as_str().unwrap()) + css_px(t["paddingRight"].as_str().unwrap());
        // the two seam candidates for THIS face, both reported
        let raw = f64::from(rp.measure(&text, SANS, 750, 15.0f32, ls as f32).width) + pad_total;
        let mut mfn = |s: &str, st: &str, w: u32, p: f32, l: f32| -> f64 { f64::from(rp.measure(s, st, w, p, l).width) };
        let qz = quantized_width(&text, SANS, 750, 15.0f32, ls as f32, &mut mfn) + pad_total;
        let model = if USE_QUANTIZED { qz } else { raw };

        // WebKit's decision, straight from the real measurement
        let needed_w = sw + PAD_JS;
        let moving_w = needed_w > cw;
        // the native decision: the Measure seam + the computed padding replaces scrollWidth
        let out = measure_ticker(false, None, &serde_json::json!(true), false, true, &Value::from(model), &Value::from(cw));
        rows.push(Row {
            id: id.to_string(),
            class: classes[idx].clone(),
            sw,
            cw,
            raw,
            qz,
            model,
            wdiff: (sw - model).abs(),
            needed_w,
            needed_r: model.ceil() + PAD_JS,
            moving_w,
            moving_r: out["moving"].as_bool().unwrap(),
            secs_w: if moving_w { seconds_wanted(needed_w) } else { 0.0 },
            secs_r: rust_secs(&out),
        });
    }

    // --- report first, assert after: nothing is hidden behind an early panic -------------------
    let mut per_class: BTreeMap<String, (f64, usize)> = BTreeMap::new();
    let mut max_wdiff = 0.0f64;
    let mut max_wdiff_qz = 0.0f64;
    println!("== {file}: width seam (px; model = Measure seam + computed padding 62px) ==");
    for r in &rows {
        let dropped = drop.contains(&r.id[1..].parse::<usize>().unwrap());
        println!("{file} {} [{:<11}]{} sw {sw:>7.0} | rawT2 {rw:>8.2} d {d1:+6.2} | quantized {q:>8.2} d {d2:+6.2} | seam used {m:>8.2}", r.id, r.class, if dropped { " [DROPPED]" } else { "" }, sw = r.sw, rw = r.raw, q = r.qz, m = r.model, d1 = r.raw - r.sw, d2 = r.qz - r.sw);
        if dropped {
            continue;
        }
        max_wdiff = max_wdiff.max(r.wdiff);
        max_wdiff_qz = max_wdiff_qz.max((r.sw - r.qz).abs());
        let e = per_class.entry(r.class.clone()).or_insert((0.0, 0));
        e.0 = e.0.max(r.wdiff);
        e.1 += 1;
    }
    // measured per-class residual of the seam on THIS viewport — the only band KNOWN_OPEN may use
    println!("== {file}: measured per-class width residual |scrollWidth - seam| ==");
    for (c, (mx, n)) in &per_class {
        println!("{file}   class {c:<11} n {n:<3} max width diff {mx:.2}px");
    }
    println!("{file}: max width diff (all kept cases) {max_wdiff:.2}px | with the whole-px quantized seam {max_wdiff_qz:.2}px");

    // (a) ON/OFF decision: strict everywhere, no exceptions
    let kept: Vec<&Row> = rows.iter().filter(|r| !drop.contains(&r.id[1..].parse::<usize>().unwrap())).collect();
    let mut decision_ok = 0usize;
    let mut seconds_ok = 0usize;
    let mut known_open_used = 0usize;
    let mut fail: Vec<String> = Vec::new();
    println!("== {file}: decision + seconds ==");
    for r in &kept {
        if r.moving_w == r.moving_r {
            decision_ok += 1;
        } else {
            fail.push(format!("{} ON/OFF MISMATCH: webkit sw {:.0}+48={:.0} vs cw {:.0} -> {}; rust seam {:.2}+48={:.0} -> {}", r.id, r.sw, r.needed_w, r.cw, r.moving_w, r.model, r.needed_r, r.moving_r));
            continue;
        }
        if !r.moving_w {
            continue; // off: nothing to stamp
        }
        let listed = KNOWN_OPEN.iter().any(|(v, i)| *v == viewport_tag(file) && *i == r.id);
        let bin_w = (r.needed_w / 26.0).ceil();
        let bin_r = (r.needed_r / 26.0).ceil();
        let edge = 26.0 * bin_w.min(bin_r);
        let resid = per_class.get(&r.class).map(|e| e.0).unwrap_or(0.0);
        if r.secs_w == r.secs_r.unwrap_or(f64::NAN) {
            seconds_ok += 1;
            if listed {
                fail.push(format!("{} is in KNOWN_OPEN but its seconds now MATCH ({}s) — remove the entry", r.id, r.secs_w));
            }
        } else if listed {
            // an open case must be provably a bin-edge case inside the class's own measured residual
            let one_bin = (bin_w - bin_r).abs() == 1.0;
            let in_band = (r.needed_r - edge).abs() <= resid;
            if one_bin && in_band {
                known_open_used += 1;
                println!("{file} {} [{:<11}] KNOWN-OPEN seconds drift: webkit needed {:.0} -> {}s | rust needed {:.2} -> {:?}s | bin edge {:.0} ({}), rust width {:.2} is {:.2}px from it, class residual {resid:.2}px, webkit sw {:.0} vs rust seam {:.2}", r.id, r.class, r.needed_w, r.secs_w, r.needed_r, r.secs_r, edge, edge / 26.0, r.needed_r, (r.needed_r - edge).abs(), r.sw, r.model);
            } else {
                fail.push(format!("{} is in KNOWN_OPEN but is NOT a bin-edge case: bins {} vs {} (one_bin {one_bin}), rust needed {:.2} vs edge {:.0} (dist {:.2}) vs class residual {resid:.2}", r.id, bin_w, bin_r, r.needed_r, edge, (r.needed_r - edge).abs()));
            }
        } else {
            fail.push(format!("{} SECONDS MISMATCH (not in KNOWN_OPEN): webkit sw {:.0}+48={:.0} -> {}s; rust seam {:.2}+48={:.2} -> {:?}s; bins {} vs {} (stamps {}s vs {:?}s)", r.id, r.sw, r.needed_w, r.secs_w, r.model, r.needed_r, r.secs_r, bin_w, bin_r, r.secs_w, r.secs_r));
        }
    }
    let listed_here: Vec<&str> = KNOWN_OPEN.iter().filter(|(v, _)| *v == viewport_tag(file)).map(|(_, i)| *i).collect();
    if known_open_used != listed_here.len() {
        fail.push(format!("KNOWN_OPEN lists {listed_here:?} for this viewport but {known_open_used} of them actually drift — a listed case now matches (or the entry is wrong); every listed case must be verified open this run"));
    }
    let moving = kept.iter().filter(|r| r.moving_w).count();
    for f in &fail {
        println!("{file}: FAIL {f}");
    }
    assert_eq!(decision_ok, kept.len(), "{file}: every WebKit ON/OFF decision must match (no exceptions) — FAIL lines above");
    assert_eq!(seconds_ok + known_open_used, moving, "{file}: every moving case is either a seconds match or a verified KNOWN_OPEN drift (matches {seconds_ok} + open {known_open_used} vs moving {moving}) — FAIL lines above");
    assert!(fail.is_empty(), "{file}: {} decision/seconds assertion(s) failed — see the FAIL lines above", fail.len());
    println!("{file}: {} kept cases — ON/OFF matches {}/{}, seconds matches {}/{} (KNOWN_OPEN {}), max width diff {max_wdiff:.2}px", kept.len(), decision_ok, kept.len(), seconds_ok, moving, known_open_used);
    GateStat { total: kept.len(), decision_ok, seconds_ok, moving, known_open_used, max_wdiff, max_wdiff_qz, per_class }
}

fn viewport_tag(file: &str) -> &str {
    file.trim_start_matches("webkit_lists_ticker_").trim_end_matches(".json")
}

/// The +48 pad, pinned on its own through the same decision function (see PAD_PROBE).
#[test]
fn lists_ticker_webkit_pad_probe() {
    for (sw, cw, want) in PAD_PROBE {
        let out = measure_ticker(false, None, &serde_json::json!(true), false, true, &Value::from(*sw), &Value::from(*cw));
        println!("pad probe sw {sw} cw {cw}: needed {} -> moving {} seconds {:?}", sw.ceil() + PAD_JS, out["moving"], out["seconds"]);
        assert_eq!(out["moving"].as_bool().unwrap(), true, "pad probe sw {sw} cw {cw} must be moving with the +48 pad");
        assert_eq!(out["seconds"].as_str().unwrap(), *want, "pad probe sw {sw} cw {cw}: the +48 of lists-dock.js:300");
    }
}

#[test]
fn lists_ticker_webkit_decision_gate() {
    let cases = load("lists_ticker_webkit_cases.json");
    let texts = cases["texts"].as_array().unwrap();
    let classes: Vec<String> = cases["classes"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert_eq!(classes.len(), texts.len(), "every case must carry a class label");
    let drop: Vec<usize> = cases["unreachable"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as usize).collect();
    assert!(!drop.is_empty(), "the drop table must be explicit (see the cases fixture note)");
    for i in &drop {
        let run = texts[*i].as_str().unwrap().chars().collect::<Vec<char>>();
        assert!(run.len() > 96 && run.windows(2).all(|w| w[0] == w[1]), "dropped case t{i} must be a >96-glyph single run — the 96-unit truncation of dashboardListsDockText (lists-dock.js:53-57) is the reason it cannot occur");
        println!("DROPPED t{i} [{:<11}] {} consecutive identical glyphs: real ticker copy cannot contain a run longer than 96 UTF-16 units (dashboardListsDockText truncates every title/task to 96 units; build_ticker injects ' · ' and '  \\u2022  ' between fields)", cases["classes"][i].as_str().unwrap(), run.len());
    }
    let mut any_moving = 0usize;
    let mut any_off = 0usize;
    let mut totals = (0usize, 0usize, 0usize, 0usize);
    for file in ["webkit_lists_ticker_1920x1080.json", "webkit_lists_ticker_1024x600.json"] {
        let g = gate(file, texts, &classes, &drop);
        assert!(g.moving > 0 && g.total - g.moving > 0, "{file}: need both on and off cases for non-vacuity");
        any_moving += g.moving;
        any_off += g.total - g.moving;
        totals.0 += g.total;
        totals.1 += g.decision_ok;
        totals.2 += g.seconds_ok;
        totals.3 += g.known_open_used;
        println!("{file}: TOTAL cases {} over {} classes — ON/OFF {}/{} seconds {}/{} KNOWN_OPEN {} max width diff {:.2}px (whole-px quantized seam {:.2}px)", g.total, g.per_class.len(), g.decision_ok, g.total, g.seconds_ok, g.moving, g.known_open_used, g.max_wdiff, g.max_wdiff_qz);
    }
    println!("combined: {totals:?} (cases, on/off, seconds, known-open), moving {any_moving}, off {any_off}");
    assert!(any_moving >= 10 && any_off >= 6, "combined non-vacuity: need a real mix of moving and stopped tickers");
    let open: usize = KNOWN_OPEN.len();
    assert_eq!(totals.1, totals.0, "combined: ON/OFF must match everywhere");
    assert_eq!(totals.2 + totals.3, any_moving, "combined: seconds match everywhere except the verified KNOWN_OPEN set ({open} listed)");
}
