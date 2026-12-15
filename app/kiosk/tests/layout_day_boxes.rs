// T3(C3) day-popup box gate: `layout::day_boxes` must reproduce the WebKitGTK 2.52.6 element
// boxes captured from a LIVE day popup opened with the SAME synthetic fixture event sets
// (fixtures/layout/webkit_day_<case>_<viewport>.json, geometry-only, sanitized) — every box
// integer-exact on the 1/64-px LayoutUnit grid, including the fractional scroll offset, the
// 6-decimal CSSOM style serialization, and calc() single-truncation placement.
// Two font states are gated:
//   *_fallback.json — DM Mono + Libre Franklin 404'd (/tmp/dgrun had no ui/fonts when these
//     ran): 'DM Mono Fallback' = DejaVu Sans Mono at size-adjust 104% (base.css:24). A real
//     1.5.26 state (font download failed) and a free second-face test of the box model.
//   <no suffix>.json — the same scenes/captures with the real faces loaded (fontFaces asserts
//     'dm mono/500:loaded'); `head_px` for these is PORTED from T2 metrics, not hardcoded.
// `head_px` is the #pophead height (text-metric territory): a hardcoded measurement on the
// fallback captures, model-derived on the real-font ones (see `pop_head_height`).
use dashgo_kiosk::layout::day_boxes::{body_client_height, day_boxes, pop_head_height};
use dashgo_kiosk::layout::day_timeline::{build_day_model, scroll_initial};
use dashgo_kiosk::layout::calendar::cal_wx_geom::{line_box_h, FaceAt};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;
use std::collections::BTreeMap;

const MONO: &str = "'DM Mono','DM Mono Fallback','DejaVu Sans Mono','Noto Sans Mono',ui-monospace,Menlo,Consolas,monospace";

const CAPTURES: [(&str, &str, f64, f64, f64); 6] = [
    // (case, viewport, vw, vh, #pophead height px) — font-missing state: head measured from
    // the capture (the seam as C3 shipped it).
    ("single", "1920x1080", 1920.0, 1080.0, 106.0),
    ("backtoback", "1920x1080", 1920.0, 1080.0, 106.0),
    ("overlap3", "1920x1080", 1920.0, 1080.0, 106.0),
    ("overlap5", "1920x1080", 1920.0, 1080.0, 106.0),
    ("overlap7stack", "1920x1080", 1920.0, 1080.0, 106.0),
    ("overlap3", "800x480", 800.0, 480.0, 106.0),
];
const CHECKED: [&str; 10] = [
    ".dt-viewbar", ".dt-viewcontent", ".dt-wrap", ".dt-grid", ".dt-hours",
    ".dt-hour", ".dt-lines", ".dt-line", ".dt-events", ".dt-event",
];

fn fixture() -> Value {
    let p = format!("{}/fixtures/layout/day_timeline.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap()
}

fn replay_case(case: &str, vp: &str, vw: f64, vh: f64, head_px: f64) -> usize {
    replay_case_named(case, vp, vw, vh, head_px, "_fallback")
}

fn replay_case_named(case: &str, vp: &str, vw: f64, vh: f64, head_px: f64, suffix: &str) -> usize {
    let p = format!("{}/fixtures/layout/webkit_day_{case}_{vp}{suffix}.json", env!("CARGO_MANIFEST_DIR"));
    let cap: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(cap["sanitized"], true, "capture must be sanitized before commit");
    assert_eq!(cap["geometryOnly"], true, "capture must be geometry-only");
    let fix = fixture();
    let row = fix["inputs"].as_array().unwrap().iter()
        .find(|i| i["c"] == "model" && i["a"][0] == Value::from(case)
            && i["a"][3].as_f64() == Some(vw) && i["a"][4].as_f64() == Some(vh))
        .unwrap_or_else(|| panic!("no model fixture row for {case} {vp}"));
    let a = row["a"].as_array().unwrap();
    let day = a[1].as_i64().unwrap();
    let ev3: Vec<(i64, Option<i64>, bool)> = a[2].as_array().unwrap().iter()
        .map(|e| (e[0].as_i64().unwrap(), e[1].as_i64(), e[2].as_bool().unwrap())).collect();
    let m = build_day_model(&Zone::load_named("America/Chicago"), day, &ev3, vw, vh); // captures ran with TZ=America/Chicago
    let t = m.timeline.as_ref().expect("fixture popup has a timeline");
    // The grid offsetTop seam (T3a §3 #28): viewbar box + its 12px margin-bottom.
    let viewbar_h = if vw < 900.0 { 64.0 } else { 70.0 };
    let anchor = scroll_initial(Some(t), "timeline", body_client_height(vw, vh, head_px, &m, 0), viewbar_h + 12.0, None);
    let got = day_boxes(vw, vh, head_px, &m, anchor, 0);

    // The port's own scroll/anchor chain must equal the live clamped scrollTop.
    assert_eq!(got.scroll, cap["scrollTop"].as_i64().unwrap(), "{case} {vp} scrollTop");

    let mut checked = 0usize;
    for it in cap["items"].as_array().unwrap() {
        let sel = it["sel"].as_str().unwrap();
        if !CHECKED.contains(&sel) { continue; }
        let idx = it["idx"].as_u64().unwrap() as usize;
        let want: Vec<f64> = it["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let b = got.boxes.iter().find(|b| b.sel == sel && b.idx == idx)
            .unwrap_or_else(|| panic!("{case} {vp}: port has no box for {sel}#{idx}"));
        let have = b.rect_f64();
        assert_eq!(have, want.as_slice(), "{case} {vp}: {sel}#{idx} box mismatch");
        checked += 1;
    }
    // The port must not emit boxes the capture lacked (e.g. phantom cards).
    let emitted = got.boxes.iter().filter(|b| CHECKED.contains(&b.sel)).count();
    assert_eq!(emitted, checked, "{case} {vp}: port emitted {emitted} boxes, capture had {checked}");
    checked
}

#[test]
fn day_boxes_match_webkit_captures() {
    let mut total = 0;
    for (case, vp, w, h, head) in CAPTURES {
        let n = replay_case(case, vp, w, h, head);
        println!("{case} {vp}: {n} boxes exact");
        total += n;
    }
    assert!(total >= 90, "suspiciously few boxes checked: {total}");
}

#[test]
fn captures_are_geometry_only_public_safe() {
    // No text or household data may ride in a capture fixture, and selectors must be the
    // known-generic whitelist.
    for (case, vp, _, _, _) in CAPTURES {
        let p = format!("{}/fixtures/layout/webkit_day_{case}_{vp}_fallback.json", env!("CARGO_MANIFEST_DIR"));
        let raw = std::fs::read_to_string(&p).unwrap();
        let v: Value = serde_json::from_slice(raw.as_bytes()).unwrap();
        assert!(v["sanitized"].as_bool() == Some(true));
        for it in v["items"].as_array().unwrap() {
            let s = it["sel"].as_str().unwrap();
            assert!(s.starts_with(".dt-") || s == "#scrim" || s.starts_with("#pop"), "unexpected selector {s}");
            assert!(it.get("text").is_none() && it.get("s").is_none(), "capture carries text");
        }
    }
}

// ---------- real-font captures (same scenes/viewports, fonts served from /tmp/dgrun/ui/fonts) ----------

const REAL_CAPTURES: [(&str, &str, f64, f64); 6] = [
    ("single", "1920x1080", 1920.0, 1080.0),
    ("backtoback", "1920x1080", 1920.0, 1080.0),
    ("overlap3", "1920x1080", 1920.0, 1080.0),
    ("overlap5", "1920x1080", 1920.0, 1080.0),
    ("overlap7stack", "1920x1080", 1920.0, 1080.0),
    ("overlap3", "800x480", 800.0, 480.0),
];

#[derive(Default)]
struct Tally {
    per: BTreeMap<String, (usize, usize, usize)>, // exact, <=1px, worse
    bad: Vec<String>,
}

impl Tally {
    fn check(&mut self, sel: &str, idx: usize, want: &[f64], got: [f64; 4]) {
        let d = (0..4).map(|k| (want[k] - got[k]).abs()).fold(0.0f64, f64::max);
        let e = self.per.entry(sel.to_string()).or_default();
        if d == 0.0 { e.0 += 1 } else if d <= 1.0 { e.1 += 1 } else { e.2 += 1 }
        if d != 0.0 && self.bad.len() < 12 { self.bad.push(format!("{sel}[{idx}] want {want:?} got {got:?}")); }
    }
}

fn mono_when_face() -> FaceAt {
    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")));
    let m = rp.measure("0", MONO, 500, 19.0, 0.0);
    FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
}

fn gate_realfonts(head_px: f64) -> Tally {
    let mut t = Tally::default();
    for (case, vp, vw, vh) in REAL_CAPTURES {
        let p = format!("{}/fixtures/layout/webkit_day_{case}_{vp}.json", env!("CARGO_MANIFEST_DIR"));
        let cap: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        let faces: Vec<&str> = cap["fontFaces"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        assert!(faces.contains(&"dm mono/500:loaded"), "{case} {vp}: DM Mono must be loaded: {faces:?}");
        assert!(faces.contains(&"libre franklin/700:loaded"), "{case} {vp}: #poptitle renders Libre Franklin 700: {faces:?}");
        let items = cap["items"].as_array().unwrap();
        let r_of = |sel: &str| -> Vec<Vec<f64>> {
            items.iter().filter(|i| i["sel"] == sel).map(|i| i["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()).collect()
        };
        // The ported chrome must equal the capture's chrome (the seam this chunk closes).
        assert_eq!(r_of("#pophead")[0][3], head_px, "{case} {vp}: ported #pophead height vs capture");
        assert_eq!(r_of("#poptop")[0][3], 42.0, "{case} {vp}: #poptop = max(32 title, 46-4 close)");
        assert_eq!(r_of("#popwhen")[0][3], head_px - 83.0, "{case} {vp}: #popwhen = head - (18+42+8+14+1)");

        let fix = fixture();
        let row = fix["inputs"].as_array().unwrap().iter()
            .find(|i| i["c"] == "model" && i["a"][0] == Value::from(case)
                && i["a"][3].as_f64() == Some(vw) && i["a"][4].as_f64() == Some(vh)).unwrap();
        let a = row["a"].as_array().unwrap();
        let day = a[1].as_i64().unwrap();
        let ev3: Vec<(i64, Option<i64>, bool)> = a[2].as_array().unwrap().iter()
            .map(|e| (e[0].as_i64().unwrap(), e[1].as_i64(), e[2].as_bool().unwrap())).collect();
        let m = build_day_model(&Zone::load_named("America/Chicago"), day, &ev3, vw, vh);
        let tmodel = m.timeline.as_ref().expect("fixture popup has a timeline");
        let viewbar_h = if vw < 900.0 { 64.0 } else { 70.0 };
        let anchor = scroll_initial(Some(tmodel), "timeline", body_client_height(vw, vh, head_px, &m, 0), viewbar_h + 12.0, None);
        let got = day_boxes(vw, vh, head_px, &m, anchor, 0);
        assert_eq!(got.scroll, cap["scrollTop"].as_i64().unwrap(), "{case} {vp} scrollTop");
        for it in items {
            let sel = it["sel"].as_str().unwrap();
            if !CHECKED.contains(&sel) { continue; }
            let idx = it["idx"].as_u64().unwrap() as usize;
            let want: Vec<f64> = it["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            match got.boxes.iter().find(|b| b.sel == sel && b.idx == idx) {
                Some(b) => t.check(sel, idx, &want, b.rect_f64()),
                None => t.check(sel, idx, &want, [f64::NAN; 4]),
            }
        }
        let emitted = got.boxes.iter().filter(|b| CHECKED.contains(&b.sel)).count();
        let captured = items.iter().filter(|i| CHECKED.contains(&i["sel"].as_str().unwrap_or(""))).count();
        assert_eq!(emitted, captured, "{case} {vp}: port emitted {emitted} boxes, capture had {captured}");
    }
    t
}

#[test]
fn day_boxes_match_webkit_captures_realfonts() {
    // #popwhen: DM Mono 500 at 19px, line-height normal -> round(ascent)+round(descent)+round(lineGap).
    let face = mono_when_face();
    assert_eq!(line_box_h(&face), 25.0, "DM Mono 500 @19px line box");
    let head = pop_head_height(&face);
    assert_eq!(head, 108.0, "ported #pophead height with the real face");
    let t = gate_realfonts(head);
    eprintln!("realfonts head={head}: {:?}", t.per);
    for b in &t.bad { eprintln!("  {b}"); }
    let n: usize = t.per.values().map(|v| v.0 + v.1 + v.2).sum();
    let off: usize = t.per.values().map(|v| v.1 + v.2).sum();
    assert!(n >= 90, "suspiciously few boxes checked: {n}");
    assert_eq!(off, 0, "{off}/{n} real-font boxes differ: {:?}", t.bad);
}
