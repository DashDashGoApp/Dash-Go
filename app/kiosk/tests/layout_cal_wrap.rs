// C5d2 WebKit line-breaker gate: the event-title LINE BREAKER from `cal_wrap` (T2 Measure seam)
// vs sanitized WebKitGTK 2.52.6 captures of 160 SYNTHETIC generated titles per viewport
// (tools/capture/capture_cal_wrap.sh + cal_wrap_page.html — the titles come from the committed
// deterministic generator in the page, never real calendar text; the fixtures carry case ids,
// title LENGTHS and integer line START offsets only, no text, no urls).
//
// The capture page removes the 2-line clamp (test-only style on a copy of the chip) so every
// NATURAL line is laid out. For each chip the gate re-wraps the title with cal_wrap::wrap_title
// over the T2 Measure seam and compares, per viewport (1920x1080 base, 1024x600 compact):
//   * the natural line count, and
//   * every line start character offset.
// Targets (C4b discipline, NOT loosened): >= 98% exact line counts AND exact break offsets, and
// EVERY disagreement must be explained by a deciding width within 2px of the fractional-LU
// budget (the known WebKit-vs-T2 advance quantization, ~1% at boundaries) — printed as
// "T2 width vs budget" for the deciding line. Any unexplained disagreement fails.
//
// Fixture hygiene asserts: sanitized, engine pin, and the REAL faces loaded
// ('dm mono/500:loaded' + 'libre franklin/700:loaded') — a 404'd face silently falls back and
// shifts every break position (C5b finding). The `.t` Range text width (fixture `tt`) is also
// checked against T2 (<=1px): it feeds the line-1 budget of the inline-time chips.
mod cal_wrap_generator;
use cal_wrap_generator as generator;

use dashgo_kiosk::layout::calendar::cal_chip::{chip_content_w, chip_sizes, media_narrow};
use dashgo_kiosk::layout::calendar::cal_wrap::{self as cw, quantized_width, Run};
use dashgo_kiosk::layout::calendar::cal_wx_geom::R;
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;

const VIEWPORTS: [&str; 2] = ["1920x1080", "1024x600"];

/// Q1 (owner D52, DELIBERATE DELTA): `(viewport, 1.5.26 .etitle px, new .etitle px)`. The captured
/// page renders 1.5.26's shadowed `calc(--event-title-size + offset)` (17 px at 1024, the compact
/// token); the native chip subtracts the narrow-media −2px (`calendar.css:21`), so the breaker is
/// driven at 15 px there. The breaker itself is unchanged, so it is compared at the CAPTURE's size
/// (the only size WebKit ever laid out) and the size delta is asserted separately below.
const ETITLE_DELTAS: &[(&str, f64, f64)] = &[("1024x600", 17.0, 15.0)];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

struct Agree {
    n: usize,
    lines_exact: usize,
    offsets_exact: usize,
    explained: Vec<String>,
    unexplained: Vec<String>,
    tt_checked: usize,
}

#[test]
fn cal_wrap_matches_webkit_gtk_natural_lines() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default"); // .ev's --dash-calendar-event-font (default preset)
    let mut rows: Vec<(String, Agree)> = vec![];

    for vp in VIEWPORTS {
        let fx = load(&format!("webkit_cal_wrap_{vp}.json"));
        assert_eq!(fx["sanitized"], Value::Bool(true), "{vp}: fixture must be sanitized");
        assert_eq!(fx["clampRemoved"], Value::Bool(true), "{vp}: probe must capture NATURAL lines");
        assert_eq!(fx["engine"].as_str().unwrap(), "WebKitGTK 2.52.6", "{vp}: engine pin");
        for need in ["dm mono/500:loaded", "libre franklin/700:loaded"] {
            assert!(
                fx["fontFaces"].as_array().unwrap().iter().any(|f| f.as_str().unwrap() == need),
                "{vp}: {need} missing — silent fallback would shift every break position"
            );
        }
        let w = fx["viewport"]["w"].as_f64().unwrap();
        let _h = fx["viewport"]["h"].as_f64().unwrap();
        let tier = fx["fit"].as_str().unwrap().to_string();
        let evl: R = {
            let b = fx["evlist"].as_array().unwrap();
            R { x: b[0].as_f64().unwrap(), y: b[1].as_f64().unwrap(), w: b[2].as_f64().unwrap(), h: b[3].as_f64().unwrap() }
        };
        let budget = chip_content_w(evl.w);
        let narrow = media_narrow(w);
        // computed sizes echo (the capture page pins calendarTextSize 0 / weight 700)
        let sizes = chip_sizes(&tier, w, 0.0);
        let cap_etitle: f64 = fx["probe"]["etitle"]["fontSize"].as_str().unwrap().trim_end_matches("px").parse().unwrap();
        match ETITLE_DELTAS.iter().find(|(v, _, _)| *v == vp) {
            Some((_, old, new)) => {
                assert_eq!(cap_etitle, *old, "{vp}: ETITLE_DELTAS must list the capture's own size");
                assert_eq!(sizes.etitle, *new, "{vp}: Q1 narrow −2px must move .etitle to {new}px");
                assert_ne!(sizes.etitle, cap_etitle, "{vp}: listed as a Q1 delta but still 1.5.26's size");
            }
            None => assert_eq!(cap_etitle, sizes.etitle, "{vp}: etitle size"),
        }
        assert_eq!(fx["probe"]["t"]["fontSize"].as_str().unwrap(), &format!("{}px", sizes.time), "{vp}: .t size");
        assert_eq!(fx["probe"]["t"]["display"].as_str().unwrap(), if narrow { "block" } else { "inline" }, "{vp}: .t display");

        let mut rp = Replay::new(faces.clone());
        let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 {
            rp.measure(text, stack, weight, px, ls).width as f64
        };
        let mut ag = Agree { n: 0, lines_exact: 0, offsets_exact: 0, explained: vec![], unexplained: vec![], tt_checked: 0 };
        for c in fx["chips"].as_array().unwrap() {
            let id = c["id"].as_str().unwrap();
            let len = c["len"].as_u64().unwrap() as usize;
            let wk: Vec<usize> = c["starts"].as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as usize).collect();
            assert_eq!(wk.len(), c["lines"].as_u64().unwrap() as usize, "{id}: lines vs starts");
            // The fixture is sanitized (no text): re-wrap the same deterministic title the page
            // generated, ported byte-identically into this test crate (tests/cal_wrap_generator.rs)
            // and length-checked against the captured `len` for every chip (generator drift fails).
            let text = generator::title(id[1..].parse::<usize>().unwrap());
            assert_eq!(text.chars().count(), len, "{id}: regenerated title length != captured (generator drift)");
            // The breaker runs at the CAPTURED size: Q1 moved the size, not the breaker.
            let title_run = Run::title(&text, sans, cap_etitle, 700);
            let inline_time = c["v"].as_str().unwrap() == "time" && !narrow;
            let ours = if inline_time {
                // line-1 prefix: mono time at --event-time-size, margin-right 5 (C5d1).
                let t_run = Run::time("09:00", sizes.time);
                cw::wrap_title(&[t_run.clone(), title_run], budget, &mut measure)
            } else {
                cw::wrap_title(&[title_run], budget, &mut measure)
            };
            // `.t` text width cross-check (Range width in the fixture): feeds the line-1 budget.
            if let Some(tt) = c.get("tt") {
                // WebKit-visible mono width: whole-px advance rounding (C5b), NOT the raw T2 sum.
                let tw = Run::time("09:00", sizes.time).width(&mut measure);
                assert_eq!(tw, tt.as_f64().unwrap(), "{id}: .t text width T2 {tw} vs webkit {tt} (line-1 budget input)");
                ag.tt_checked += 1;
            }
            ag.n += 1;
            if ours.len() == wk.len() {
                ag.lines_exact += 1;
            }
            if ours == wk {
                ag.offsets_exact += 1;
                continue;
            }
            // Deciding-line analysis: the first offset that differs. Whichever engine ended the
            // line LATER believed a wider line; that candidate width is the deciding width —
            // accepted iff it lands within 2px of the budget (advance quantization seam).
            let d = (0..ours.len().max(wk.len())).find(|&k| ours.get(k) != wk.get(k)).unwrap();
            let s = ours[d - 1].max(wk[d - 1]); // shared prefix start of the deciding line
            let e_ours = ours.get(d).copied().unwrap_or(len);
            let e_wk = wk.get(d).copied().unwrap_or(len);
            let (later, e_dec) = if e_ours > e_wk { ("ours", e_ours) } else { ("webkit", e_wk) };
            let chars: Vec<char> = text.chars().collect();
            let mut t2 = e_dec;
            while t2 > s && chars[t2 - 1] == ' ' {
                t2 -= 1; // trailing spaces hang; they are not what overflowed
            }
            let piece: String = chars[s..t2].iter().collect();
            // the deciding width is measured the SAME way the breaker measures lines (the
            // WebKit-quantized advance model), not the raw T2 string sum — otherwise the
            // explanation would be computed against a number the breaker never used.
            let wdec = quantized_width(&piece, sans, 700, cap_etitle as f32, 0.0, &mut measure);
            let line1_extra = if d == 1 && inline_time { Run::time("09:00", sizes.time).width(&mut measure) + cw::T_MARGIN_R } else { 0.0 };
            let over = wdec - (budget - line1_extra);
            let budget1 = budget - line1_extra;
            let msg = format!(
                "{id} line{}: wk {wk:?} vs t2 {ours:?}; deciding line [{s}..{e_dec}) carried by {later}: {piece:?} wdec {wdec:.4} vs budget {budget1:.4} -> over {over:+.4}px | title {text:?}",
                d + 1,
            );
            if over <= 2.0 {
                ag.explained.push(msg);
            } else {
                ag.unexplained.push(msg);
            }
        }
        rows.push((vp.to_string(), ag));
    }

    println!("cal_wrap vs WebKitGTK 2.52.6 (natural lines, clamp removed):");
    let mut bad: Vec<String> = vec![];
    for (vp, a) in &rows {
        println!(
            "  {vp}: chips {} | line counts exact {:.1}% | break offsets exact {:.1}% | disagreements explained {} unexplained {} (.t widths checked {})",
            a.n,
            100.0 * a.lines_exact as f64 / a.n as f64,
            100.0 * a.offsets_exact as f64 / a.n as f64,
            a.explained.len(),
            a.unexplained.len(),
            a.tt_checked
        );
        for m in a.explained.iter().take(30) {
            println!("    explained: {m}");
        }
        assert!(a.unexplained.is_empty(), "unexplained disagreements ({vp}:{}):\n{}", a.unexplained.len(), a.unexplained.join("\n"));
        if (a.lines_exact as f64) / (a.n as f64) < 0.98 {
            bad.push(format!("{vp}: line-count agreement {:.1}% below 98%", 100.0 * a.lines_exact as f64 / a.n as f64));
        }
        if (a.offsets_exact as f64) / (a.n as f64) < 0.98 {
            bad.push(format!("{vp}: break-offset agreement {:.1}% below 98%", 100.0 * a.offsets_exact as f64 / a.n as f64));
        }
    }
    assert!(bad.is_empty(), "agreement targets missed: {}", bad.join("; "));
}
