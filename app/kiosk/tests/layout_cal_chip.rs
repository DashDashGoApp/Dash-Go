// C5d1 WebKit box gate: the calendar event-chip BOX MODEL + SINGLE-LINE heights from
// `cal_chip`, against four sanitized WebKitGTK 2.52.6 captures of the synthetic single-line
// chip page (tools/capture/capture_cal_chip.sh, REAL app CSS + REAL fonts — the harness
// curl-asserts every /ui/fonts/*.ttf serves 200, and this gate asserts the real faces loaded:
// 'dm mono/500:loaded' + 'libre franklin/700:loaded', because a 404'd face silently falls
// back and shifts every text box):
//   webkit_cal_chip_1920x1080.json            base tier, calendarTextSize 0
//   webkit_cal_chip_1920x1080_off-2.json      base, offset -2
//   webkit_cal_chip_1920x1080_off+2.json      base, offset +2 (proves spanbar beats its 29 floor)
//   webkit_cal_chip_1024x600.json             compact tier (media<=1500px: block .t)
// Chip boxes (x,y,w,h) must be EXACT. Sub-rects (.t, .appgroup-hint, .spantime) are exact too
// except the wide-mode inline `.t` Y: it rides a .5px half-leading offset (line 22 vs ink 21)
// the port does not model — counted <=1px here; the chip box itself is unaffected.
// The p_width probes carry the CONTENT-WIDTH finding: WebKit wraps at the fractional
// LayoutUnit width (195.5625 / 73.28125), NOT a whole-px rounding (196 / 73) — see the probe
// asserts; the C5d spec summary's 'layout width 196' is only the offsetWidth rounding.
//
/// Mutation evidence (`ink_box_mutation_fails_the_gate`): if the sans line box is the Libre
/// Franklin INK box round(ascent)+round(descent) — 23 at 19px, the "23px line h" artifact the
/// spec warns about — instead of floor(19x1.18)=22, the gate fails on every capture.
///
/// Q1/Q2 (owner D52, DELIBERATE DELTAS): the 1024x600 capture is 1.5.26's rendering, which never
/// applied the narrow-media −2px on `.etitle` (Q1) nor the block `.t`'s `margin-right:0` (Q2).
/// `DELTAS` lists every box that moves because of those two fixes; the gate still compares every
/// OTHER box to the capture exactly, and a listed box must differ from its 1.5.26 value (a listed
/// delta that silently went back fails here).
use dashgo_kiosk::layout::calendar::cal_chip::{
    chip_flow_with, chip_height_with, chip_sizes, line_box, media_narrow, normal_box, t_block_w, ChipFaces, ChipKind,
};
use dashgo_kiosk::layout::calendar::cal_wx_geom::{run_w, FaceAt, R};
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::BTreeMap;

const MONO: &str = "'DM Mono','DM Mono Fallback','DejaVu Sans Mono','Noto Sans Mono',ui-monospace,Menlo,Consolas,monospace";
const CAL: &str = "\"Libre Franklin\",\"Libre Franklin Fallback\",\"Inter\",\"Noto Sans\",\"DejaVu Sans\",-apple-system,system-ui,\"Segoe UI\",sans-serif";

// DOM order of the captured page (cal_chip_page.html); p_* rows are absolute (out of flow).
const FLOW: [(&str, ChipKind); 8] = [
    ("a0_all_day", ChipKind::AllDay),
    ("a1_pay", ChipKind::AllDay),
    ("a2_holiday", ChipKind::AllDay),
    ("a3_birthday", ChipKind::AllDay),
    ("a4_time_title", ChipKind::TimeTitle),
    ("a5_time_only", ChipKind::TimeOnly),
    ("a6_more", ChipKind::More),
    ("a7_group", ChipKind::Group),
];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn face(rp: &mut Replay, stack: &str, weight: u32, px: f64) -> FaceAt {
    let m = rp.measure("0", stack, weight, px as f32, 0.0);
    FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
}

fn r4_arr(v: &Value) -> [f64; 4] {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>().try_into().unwrap()
}

/// Q1/Q2 (owner D52): the boxes this chunk moves away from the 1.5.26 capture — `(capture case,
/// "<owner>.<field>", dim, 1.5.26 value, new value)`. A listed box must land EXACTLY on the new
/// value (and therefore no longer on the old one); every unlisted box still compares to the
/// capture. Q1 = the narrow `.etitle` −2px, Q2 = the block `.t` losing its shadowed 5px margin.
const DELTAS: &[(&str, &str, usize, f64, f64)] = &[
    // Q2: the block `.t` now spans the whole content box (73.28125) instead of content − 5.
    ("1024x600", "a4_time_title..t", 2, 68.28125, 73.28125),
    ("1024x600", "a5_time_only..t", 2, 68.28125, 73.28125),
    // Q1: the group row is a flex line of the TITLE's own line box only (no parent strut), so the
    // 17px → 15px shrink drops the cap from 6+20 to 6+17.
    ("1024x600", "a7_group.box", 3, 26.0, 23.0),
];

#[derive(Default)]
struct Tally {
    /// The capture case this tally is for (`1024x600`, `1920x1080`, …).
    case: String,
    per: BTreeMap<String, (usize, usize, usize)>, // exact, <=1px, worse
    bad: Vec<String>,
    /// Indices into [`DELTAS`] that were actually applied.
    seen: Vec<usize>,
}

impl Tally {
    /// Compare one box; `case` names the capture so a listed deliberate delta can replace the
    /// captured value for exactly that dimension.
    fn check(&mut self, case: &str, cls: &str, field: &str, ours: [f64; 4], cap: [f64; 4]) {
        let key = format!("{cls}.{field}");
        // Start from the capture, then substitute the new value for every listed deliberate delta:
        // the unlisted dimensions still have to match 1.5.26 exactly.
        let mut want = cap;
        for (i, (c, k, dim, old, new)) in DELTAS.iter().enumerate() {
            if *c != case || *k != key {
                continue;
            }
            assert!((cap[*dim] - *old).abs() < 1e-6, "{key}: DELIBERATE delta lists 1.5.26 value {old} but the capture says {}", cap[*dim]);
            assert!((ours[*dim] - *new).abs() < 1e-6, "{key}: the deliberate delta expects ours {new}, got {}", ours[*dim]);
            assert!((ours[*dim] - *old).abs() > 1e-6, "{key}: listed as a Q1/Q2 delta but still paints 1.5.26's {old}");
            want[*dim] = *new;
            self.seen.push(i);
        }
        let d = (0..4).map(|k| (want[k] - ours[k]).abs()).fold(0.0, f64::max);
        let e = self.per.entry(cls.to_string()).or_default();
        if d == 0.0 {
            e.0 += 1
        } else if d <= 1.0 {
            e.1 += 1
        } else {
            e.2 += 1
        }
        if d != 0.0 && self.bad.len() < 12 {
            self.bad.push(format!("{key} want {want:?} got {ours:?}"));
        }
    }
}

/// WebKit snaps an intrinsic width (the LayoutUnit conversion of a fractional text run) by
/// ROUNDING to the 1/64 grid ("Open" at 11px: f32 run 29.540001 -> 1891/64 = 29.546875).
fn snap64(px: f64) -> f64 {
    (px * 64.0).round() / 64.0
}

fn gate(file: &str, sans: &dyn Fn(f64) -> f64) -> Tally {
    let cap = load(file);
    let case = file.trim_start_matches("webkit_cal_chip_").trim_end_matches(".json");
    assert_eq!(cap["engine"], "WebKitGTK 2.52.6");
    let faces: Vec<&str> = cap["fontFaces"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(faces.contains(&"dm mono/500:loaded"), "{file}: DM Mono must be loaded: {faces:?}");
    assert!(faces.contains(&"libre franklin/700:loaded"), "{file}: Libre Franklin 700 must be loaded: {faces:?}");
    let fit = cap["fit"].as_str().unwrap();
    let vw = cap["innerW"].as_f64().unwrap();
    let off = cap["sizeOffset"].as_i64().unwrap();
    let off_f = off as f64;
    assert_eq!(cap["media1500"].as_bool().unwrap(), media_narrow(vw), "{file}: media query echo");
    assert_eq!(cap["tokens"]["--dash-calendar-event-size-offset"], format!("{off}px"), "{file}: inline offset echo");

    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")));
    let s = chip_sizes(fit, vw, off_f);
    let dm16 = face(&mut rp, MONO, 500, 16.0); // `.more` row (fixed 16px)
    let dm_time = face(&mut rp, MONO, 600, s.time);
    let dm_hint = face(&mut rp, MONO, 700, 11.0);
    let faces_in = ChipFaces { dm16 };
    let narrow = media_narrow(vw);

    let items = cap["chips"].as_array().unwrap();
    let by = |id: &str| -> &Value { items.iter().find(|c| c["id"] == id).unwrap() };
    let r4 = |c: &Value| -> [f64; 4] { r4_arr(&c["box"]) };
    let ev = r4_arr(&cap["evlist"]);
    let evr = R { x: ev[0], y: ev[1], w: ev[2], h: ev[3] };
    let mut t = Tally { case: case.to_string(), ..Tally::default() };

    // ---- chip column: x/y/w/h exact for the 8 in-flow chips + the absolute spanbar --------
    let kinds: Vec<ChipKind> = FLOW.iter().map(|(_, k)| *k).collect();
    let want = chip_flow_with(evr, &kinds, fit, vw, off_f, &faces_in, sans);
    for ((id, _), w) in FLOW.iter().zip(&want) {
        t.check(case, id, "box", [w.x, w.y, w.w, w.h], r4(by(id)));
    }
    let sb_h = chip_height_with(ChipKind::Spanbar, fit, vw, off_f, &faces_in, sans);
    t.check(case, "p_spanbar", "box", [ev[0], ev[1], ev[2], sb_h], r4(by("p_spanbar")));

    // ---- sub-rects ----------------------------------------------------------------------
    let strut = sans(s.title);
    for id in ["a4_time_title", "a5_time_only"] {
        let c = by(id);
        let tr = r4_arr(&c["t"]);
        let ch = r4(c);
        if narrow {
            // block .t at content top; width = content - 5 (calendar.css:136 wins the margin tie
            // against the media rule's margin-right:0 at calendar.css:20); h = its own line box.
            t.check(case, id, ".t", [ev[0] + 9.0, ch[1] + 3.0, t_block_w(ev[2]), line_box(s.time)], tr);
        } else {
            // inline .t: mono advance exact (5 x 10), rect h = ink box = normal box (21); y rides
            // the (strut - ink)/2 = .5 half-leading offset, counted in the <=1px class.
            let (tw, th) = (run_w(5, &dm_time, 0.0), normal_box(&dm16));
            t.check(case, id, ".t", [ev[0] + 9.0, ch[1] + 3.0 + ((strut - th) / 2.0).round(), tw, th], tr);
        }
    }
    let g = by("a7_group");
    let gr = r4(g);
    let hint_px = snap64(run_w(4, &dm_hint, 0.035 * 11.0)); // letter-spacing .035em (calendar.css:188)
    t.check(case, "a7_group", ".hint", [gr[0] + gr[2] - 6.0 - hint_px, gr[1] + 3.0 + (gr[3] - 6.0 - 12.0) / 2.0, hint_px, line_box(11.0)], r4_arr(&g["hint"]));
    // .spantime: flex item with its own line box, centered in the spanbar row.
    let sp = by("p_spanbar");
    let st_line = line_box(s.time);
    t.check(case, "p_spanbar", ".spantime", [ev[0] + 9.0, ev[1] + 3.0 + (sb_h - 6.0 - st_line) / 2.0, run_w(5, &dm_time, 0.0), st_line], r4_arr(&sp["stime"]));

    // ---- content-width probes: fractional LayoutUnit budget, not whole px -----------------
    // The mono long word has no break opportunities, so overflow-wrap:break-word puts exactly
    // the glyphs that FIT on line 1; the next glyph boundary was tuned to straddle the two
    // candidate budgets (whole px vs 1/64 LayoutUnit).
    let pw = by("p_width");
    let l0 = pw["etLines"][0].as_array().unwrap();
    let w1 = l0[3].as_f64().unwrap() - l0[2].as_f64().unwrap();
    if narrow {
        // 14px mono: adv round(0.6*14)=8, ls +0.13px -> 9 glyphs = 73.17001px. It fit, so the
        // budget is the LU width 73.28125; a whole-px 73 budget would have broken at 8 glyphs.
        let g9 = 9.0 * 8.13;
        assert!((w1 - g9).abs() < 1e-3, "{file}: probe line 1 should be the 9-glyph prefix ({g9}), got {w1}");
        assert!(w1 > 73.0 && w1 <= 73.28125, "{file}: {w1} must sit in (73, 73.28125] to separate whole px from LU");
    } else {
        // 19px mono: adv round(0.6*19)=11, ls -0.129px -> 17 glyphs = 184.807 (fits both
        // readings) but 18 glyphs = 195.678: > LU 195.5625, <= whole px 196. WebKit chose 17,
        // so the wrap budget is the fractional LayoutUnit width, NOT 196.
        let (g17, g18) = (17.0 * 10.871, 18.0 * 10.871);
        assert!((w1 - g17).abs() < 1e-3, "{file}: probe line 1 should be the 17-glyph prefix ({g17}), got {w1}");
        assert!(g17 <= 195.5625 && g18 > 195.5625 && g18 <= 196.0, "probe math: 18-glyph prefix must straddle 195.5625 vs 196");
    }
    t
}

fn all_exact(t: &Tally, file: &str) {
    // Every deliberate delta this capture owns must have been exercised (anti-rot): a listed box
    // that stops being compared would otherwise silently drop out of the gate.
    let want: Vec<usize> = (0..DELTAS.len()).filter(|i| DELTAS[*i].0 == t.case).collect();
    let mut seen = t.seen.clone();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen, want, "{file}: DELIBERATE deltas not all exercised ({seen:?} vs {want:?})");
    let off1: usize = t.per.values().map(|v| v.1).sum();
    let worse: usize = t.per.values().map(|v| v.2).sum();
    let n: usize = t.per.values().map(|v| v.0 + v.1 + v.2).sum();
    assert!(n >= 13, "{file}: too few box checks ({n}) — 9 chips + 2 x .t + hint + .spantime, each all 4 dims");
    assert_eq!(worse, 0, "{file}: boxes worse than 1px ({}/{off1}): {:?}", t.bad.len(), t.per);
    eprintln!("{file}: per-class exact/<=1px/worse {n}/{off1}/0: {:?}", t.per);
    for b in &t.bad {
        eprintln!("  {b}");
    }
}

#[test]
fn chip_boxes_1920x1080_base() {
    all_exact(&gate("webkit_cal_chip_1920x1080.json", &line_box), "1920 base");
}
#[test]
fn chip_boxes_1920x1080_off_minus2() {
    all_exact(&gate("webkit_cal_chip_1920x1080_off-2.json", &line_box), "1920 off-2");
}
#[test]
fn chip_boxes_1920x1080_off_plus2() {
    all_exact(&gate("webkit_cal_chip_1920x1080_off+2.json", &line_box), "1920 off+2");
}
#[test]
fn chip_boxes_1024x600_compact() {
    all_exact(&gate("webkit_cal_chip_1024x600.json", &line_box), "1024 compact");
}

/// Non-vacuity: swap the floor(1.18) rule for the Libre Franklin INK box (round(ascent) +
/// round(descent): 23 at 19px — the spec's "23px line h" ink artifact) on every sans-driven
/// box; the gate MUST fail on the captures that run the 19/21px title sizes. Note the two
/// 17px-title captures (compact, off-2) are BLIND to this mutation on purpose: ink box and
/// floor rule coincide at 17px (both 20), so the 19px captures are what pin the floor rule —
/// asserted below.
#[test]
fn ink_box_mutation_fails_the_gate() {
    let cache: RefCell<Vec<(f64, f64)>> = RefCell::new(Vec::new());
    {
        let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
        for fs in [11.0, 15.0, 17.0, 19.0, 21.0] {
            let f = face(&mut rp, CAL, 700, fs);
            cache.borrow_mut().push((fs, (f.ascent.round() + f.descent.round()) as f64));
        }
    }
    let ink_at = |fs: f64| cache.borrow().iter().find(|(k, _)| *k == fs).map(|(_, v)| *v).unwrap();
    assert_eq!(ink_at(19.0), 23.0, "ink box at 19px must be the spec's 23px artifact");
    assert_eq!(ink_at(17.0), 20.0, "ink box at 17px coincides with floor(17x1.18)=20");
    assert_eq!(line_box(19.0), 22.0);
    assert_eq!(line_box(17.0), 20.0);
    let ink = |fs: f64| -> f64 { ink_at(fs) };
    for file in ["webkit_cal_chip_1920x1080.json", "webkit_cal_chip_1920x1080_off+2.json"] {
        let t = gate(file, &ink);
        let worse: usize = t.per.values().map(|v| v.2).sum();
        assert!(worse > 0, "{file}: ink-box mutation must fail the gate (per-class {:?})", t.per);
        eprintln!("{file}: ink-box mutation -> worse {worse}: {:?}", t.per);
    }
}
