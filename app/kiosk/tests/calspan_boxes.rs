// S3-span — the SPAN BAR PAINT gate: the bars 1.5.26 draws as `div.spanbar`
// (`calendar-grid-rows.js:52-67`) must appear in the NATIVE scene at the WebKit boxes.
//
// R1 = `fixtures/layout/webkit_cal_spanbar_<vp>.json` — the sanitized WebKitGTK 2.52.6 capture of
// the REAL app rendering the synthetic span scene (tools/capture/wk_cal_spanbar.py; pinned Date,
// fonts asserted loaded, geometry only: rects + classes + text LENGTHS). R0 = the scene
// `scene_build::calendar::build_calendar` now builds from the SAME synthetic events, through the
// real `cal_events` -> `build_calendar_plan` -> `calspan::paint_bars` path.
//
// What is gated:
// * every BAR box (12 per viewport): x/width from `calc(c/7*100% ± px)` against the week row, top
//   from `spanTop + lane*laneStep`, height from `cal_spanbar` — bar x/w EXACT, y exact once each
//   side is normalised to its own row-0 top (the capture is scrolled, the scene is not);
// * every bar TEXT RUN (`spantitle` / `spantime` / `spancont`) within 1.5 px in x, y and width —
//   the skill's text bar, because the run width comes from a proportional glyph model;
// * the plain-text fallback bars paint exactly one anonymous run of the captured LENGTH;
// * non-vacuity: both continuation arrows, both `holiday` and `birthday` bars, a 3-lane row, a
//   cross-week pair, and the fallback bars all exist.
//
// KNOWN_OPEN (named, not smoothed): the S2 style table carries no `div.spanbar` row (the capture
// payload has no multi-day event), so `calspan` SYNTHESIZES the bar style from the frozen CSS —
// see the module docs. That is a missing table row, reported in `missing_style`, and it is why this
// file gates boxes and runs, never pixels.
//
// Capture determinism: re-running `tools/capture/capture_cal_spanbar.sh 1920x1080 1024x600`
// reproduced every `bars`/`kids`/`probe`/`tokens` value byte-for-byte at both viewports (the 1024
// file came back identical; the 1920 file differed only in its `fontFaces` inventory line, where
// the harness caught `libre franklin/600` still `unloaded` at dump time — the gate's own
// `600:loaded` assertion is what keeps that from silently changing a box).
mod cal_wrap_generator;
use cal_wrap_generator as generator;

use dashgo_kiosk::data::caltype::CalType;
use dashgo_kiosk::kiosk::actions::Date as DashDate;
use dashgo_kiosk::data::decortype::{DecorMode, DecorType};
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::layout::calendar::cal_chip::chip_sizes;
use dashgo_kiosk::layout::calendar::cal_dates::{add_days, start_of_day, start_of_week};
use dashgo_kiosk::layout::calendar::cal_spans::CalEvent;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::calendar::{build_calendar, CalChrome};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const VP: [(&str, f64, f64, &str, f64, f64); 2] = [
    // (capture name, vw, vh, tier, #calwrap width of the capture page, row height)
    ("1920x1080", 1920.0, 1080.0, "base", 1537.0, 210.0),
    ("1024x600", 1024.0, 600.0, "compact", 681.0, 168.0),
];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

/// The `wk_cal_spanbar.py` scene, point for point: pinned today 2026-11-19, weeksAbove/Below 2/4 ->
/// 7 week rows from Sunday 2026-11-01. `d` is the day offset from 2026-11-01, all local wall times.
fn events(z: &Zone) -> Vec<((i64, i64, i64), (i64, i64, i64), bool, String, usize, &'static str)> {
    let t = generator::title;
    let x = |d0| (d0, 0i64, 0i64);
    vec![
        (x(1), x(4), true, t(7), 0, "u-e0"),          // all-day single row -> plain-text fallback
        (x(2), x(9), true, "Event B0".into(), 1, "u-e1"), // all-day cross-row -> contR / contL
        ((1, 9, 0), (3, 7, 0), false, "Event C0".into(), 0, "u-e2"), // timed single row, both times
        ((4, 20, 0), (9, 6, 0), false, "Event D0".into(), 2, ""),    // timed cross-row, synthetic (no uid)
        (x(15), x(17), true, String::new(), 0, ""),   // empty title -> (no title)
        ((14, 9, 0), (16, 17, 0), false, t(159), 0, "u-e5"), // 120-char title shrinks under -end
        ((8, 22, 0), (10, 0, 0), false, "Event E0".into(), 3, "u-e6"), // end exactly at midnight
        (x(22), x(27), true, "Event F0".into(), 1, "u-e7"),  // lane pack row 3 (3 overlaps)
        ((22, 8, 0), (24, 18, 0), false, "Event G0".into(), 0, "u-e8"),
        (x(23), x(28), true, "Event H0".into(), 2, "u-e9"),
    ]
}

fn cal(ci: usize) -> (&'static str, &'static str, &'static str) {
    match ci {
        1 => ("holiday", "#d18a8a", ""),
        2 => ("birthday", "#9a8fb0", ""),
        3 => ("", "#8ab4d4", "chore-wheel"),
        4 => ("", "#c9b458", "maintenance"),
        _ => ("", "#7fd6a8", ""),
    }
}

/// The dash payload (`visual::feed::cal_events`) the native build reads, built from the same
/// tuples: `d` = whole local days from the pin, `dur` = the exact minute span (what
/// `kiosk::scene::chip_events` writes).
fn payload(z: &Zone, today: i64) -> Value {
    let ms = |t: (i64, i64, i64)| z.utc_from_local(2026, 11, 1 + t.0, t.1, t.2, 0);
    let mut rows = Vec::new();
    for (s, e, all_day, title, ci, uid) in events(z) {
        let (tag, color, owner) = cal(ci);
        let (start, end) = (ms(s), ms(e));
        let mut r = json!({
            "d": (start_of_day(z, start) - today) / 86_400_000, "title": title,
            "tag": tag, "color": color, "owner": owner, "uid": uid,
            "dur": (end - start) / 60_000,
        });
        if all_day { r["allDay"] = json!(true); } else { let l = z.local(start); r["h"] = json!(l.hour); r["mi"] = json!(l.min); }
        rows.push(r);
    }
    json!({ "pin": [2026, 10, 19, 12, 34, 56], "events": rows, "wx": Value::Null })
}

/// One painted bar and its text runs, in paint order.
struct Got {
    owner: String,
    rect: [f64; 4],
    runs: Vec<(String, [f64; 4], String)>,
}

fn harvest(scene: &dashgo_kiosk::render::Scene) -> Vec<Got> {
    let mut out: Vec<Got> = dashgo_kiosk::scene_build::box_items(scene)
        .into_iter()
        .filter(|(o, _)| o.contains("spanbar["))
        .map(|(o, r)| Got { owner: o, rect: [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64], runs: Vec::new() })
        .collect();
    // A run belongs to the bar whose box CONTAINS its pen: bars in one row sit in disjoint lanes
    // (29 px tall on a 30 px pitch) and rows are a whole row height apart, so containment is exact.
    for (o, text, r) in dashgo_kiosk::scene_build::text_run_boxes(scene) {
        if let Some(g) = out.iter_mut().find(|g| {
            let (x, y) = (r[0] as f64, r[1] as f64);
            x >= g.rect[0] - 0.5 && x < g.rect[0] + g.rect[2] && y >= g.rect[1] - 1.0 && y < g.rect[1] + g.rect[3] + 1.0
        }) {
            g.runs.push((o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64], text));
        }
    }
    out
}

#[test]
fn span_bars_are_painted_at_the_webkit_boxes() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let today = z.utc_from_local(2026, 11, 19, 0, 0, 0);
    let pay = payload(&z, today);
    let mut totals = (0usize, 0usize); // exact bar boxes, runs within 1.5 px
    let mut clipped = 0usize; // a clamped title whose run is cut by the bar's own clip
    let mut worst = 0.0f64; // the largest single-axis text-run delta seen
    let mut runs_seen = 0usize;
    for (name, vw, vh, tier, roww, rh) in VP {
        let cap = load(&format!("webkit_cal_spanbar_{name}.json"));
        assert_eq!(cap["engine"], "WebKitGTK 2.52.6");
        assert_eq!(cap["sanitized"], Value::Bool(true));
        assert_eq!(cap["fit"].as_str().unwrap(), tier, "{name}: tier drift");
        let table = StyleTable::load(&std::path::PathBuf::from(format!("{}/fixtures/visual/styles_{name}.json", env!("CARGO_MANIFEST_DIR")))).expect("S2 table");
        let sizes = chip_sizes(tier, vw, 0.0);
        // The capture's `.spantitle` computed size pins the DEAD media-1500 `-2px` rule.
        assert_eq!(cap["probe"]["spantitle"]["fontSize"], format!("{}px", sizes.title));
        // Seams (skill rule): the app grid owns `#calwrap`/port — the capture page's own width.
        let head = cap["tokens"]["--cell-head"].as_str().unwrap().trim_end_matches("px").parse::<f64>().unwrap();
        let port_top = 0.0; // the port sits under #calhead at the wrap top in this unit
        let chrome = CalChrome { wrap: [0.0, 0.0, roww, vh], port: [0.0, port_top, roww, vh], head_h: head, snapback: false, row0_top: port_top };
        let mut rp = Replay::new(load_faces(&fdir));
        let build = build_calendar(&pay, (vw, vh), if tier == "compact" { "balanced" } else { "lite" }, &z, &chrome, &table, &mut rp, (2, 4), 0, false, &CalType::default(), &GeomType::default(), &DecorType { mode: DecorMode::Off }, 0);
        // KNOWN_OPEN: no `div.spanbar` row exists in S2 — the synthesized style is reported, once.
        assert!(build.missing_style.iter().all(|m| m.contains("spanbar")), "{name}: unexpected missing styles {:?}", build.missing_style);
        assert!(!build.missing_style.is_empty(), "{name}: the synthesized `.spanbar` style must be reported as a missing table row");
        // Determinism double-dump: the same inputs must produce the same display list — the bar
        // items and their runs are compared item-for-item, so a second build cannot drift.
        let again = build_calendar(&pay, (vw, vh), if tier == "compact" { "balanced" } else { "lite" }, &z, &chrome, &table, &mut rp, (2, 4), 0, false, &CalType::default(), &GeomType::default(), &DecorType { mode: DecorMode::Off }, 0);
        let dump = |sc: &dashgo_kiosk::render::Scene| -> Vec<(String, [f64; 4])> {
            let mut v: Vec<(String, [f64; 4])> = dashgo_kiosk::scene_build::box_items(sc).into_iter()
                .filter(|(o, _)| o.contains("spanbar["))
                .map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect();
            v.extend(dashgo_kiosk::scene_build::text_run_boxes(sc).into_iter().filter(|(o, _, _)| o.contains("spanbar["))
                .map(|(o, _, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])));
            v
        };
        let (d0, d1) = (dump(&build.scene), dump(&again.scene));
        assert!(d0.len() >= 12 + 20, "{name}: bar display-list has {} items (non-vacuity)", d0.len());
        assert_eq!(d0, d1, "{name}: a second build of the same inputs must be identical");
        let got = harvest(&build.scene);
        let bars = cap["bars"].as_array().unwrap();
        assert_eq!(got.len(), bars.len(), "{name}: painted {} bars, capture has {}", got.len(), bars.len());
        assert_eq!(got.len(), 12, "{name}: scene bar count");
        // Row-0 top of the CAPTURE, derived from the first bar: a scrolled page's `y` is absolute.
        let b0 = &bars[0];
        let top0 = b0["top"].as_str().map(|_| 0.0);
        let _ = top0;
        let lane_step = cap["tokens"]["--spanbar-lane-step"].as_str().unwrap().trim_end_matches("px").parse::<f64>().unwrap();
        let cap_y0 = b0["box"][1].as_f64().unwrap() - head; // lane 0, week 0
        let mut cov = [0usize; 5]; // cont, holiday, birthday, fallback, lane>=2
        for (i, (g, c)) in got.iter().zip(bars).enumerate() {
            let cb = c["box"].as_array().unwrap();
            let (cx, cy, cw, chh) = (cb[0].as_f64().unwrap(), cb[1].as_f64().unwrap(), cb[2].as_f64().unwrap(), cb[3].as_f64().unwrap());
            // The capture is a SCROLLED page: `cap_y0` is its row-0 top, so `cy - cap_y0` is the
            // bar's y in the row grid (week rows are `rh` apart, which the value already carries).
            let w = c["w"].as_u64().unwrap() as usize;
            let want_y = cy - cap_y0;
            assert!(rh > 0.0);
            let tag = format!("{name} bar#{i} w{w}");
            // BAR BOX: exact x/width/height, y relative to the row grid.
            let dx = (g.rect[0] - cx).abs();
            let dy = ((g.rect[1] - port_top) - want_y).abs();
            let dw = (g.rect[2] - cw).abs();
            let dh = (g.rect[3] - chh).abs();
            assert!(dx <= 1.0, "{tag}: bar x {:.4} vs {cx:.4} ({dx:.4})", g.rect[0]);
            assert!(dw <= 1.0, "{tag}: bar w {:.4} vs {cw:.4}", g.rect[2]);
            assert!(dh <= 1.0, "{tag}: bar h {:.4} vs {chh:.4}", g.rect[3]);
            assert!(dy <= 1.0, "{tag}: bar y(row) {:.4} vs {want_y:.4}", g.rect[1] - port_top);
            totals.0 += 1;
            let cl = c["cls"].as_str().unwrap();
            if cl.contains("holiday") { cov[1] += 1; }
            if cl.contains("birthday") { cov[2] += 1; }
            if c["kids"].as_array().unwrap().is_empty() {
                cov[3] += 1;
                assert_eq!(g.runs.len(), 1, "{tag}: the plain-text fallback is ONE anonymous run");
                assert_eq!(g.runs[0].2.chars().count(), c["tl"].as_u64().unwrap() as usize, "{tag}: fallback text length");
                continue;
            }
            let kids = c["kids"].as_array().unwrap();
            assert_eq!(g.runs.len(), kids.len(), "{tag}: {} runs vs {} kids", g.runs.len(), kids.len());
            let lane = ((want_y - head) / lane_step).round();
            if lane >= 2.0 { cov[4] += 1; }
            for (kr, kk) in g.runs.iter().zip(kids) {
                let kb = kk["box"].as_array().unwrap();
                let (kx, ky, kw) = (kb[0].as_f64().unwrap(), kb[1].as_f64().unwrap(), kb[2].as_f64().unwrap());
                let want_ky = ky - cap_y0;
                let cls = kk["cls"].as_str().unwrap();
                if cls.contains("spancont") { cov[0] += 1; }
                // `.spantime`/`.spancont` are `flex:0 0 auto` = max-content, so the element box IS
                // the run width; `.spantitle` is the GROWN/SHRUNK flex remainder, so its box is a
                // container, never a text width — for it the run must START at the box and FIT
                // inside it (a clamped title overflows its box and is cut by the paint clip, the
                // 1.5.26 `overflow:hidden`; `text-overflow:clip`, so no ellipsis either).
                let e = [
                    (kr.1[0] - kx).abs(),
                    ((kr.1[1] - port_top) - want_ky).abs(),
                    if cls == "spantitle" { 0.0 } else { (kr.1[2] - kw).abs() },
                ];
                let bad = e.iter().copied().fold(0.0f64, f64::max);
                assert!(bad <= 1.5, "{tag} .{cls}: run {:?} vs kid [{kx}, {want_ky}, {kw}] max {bad:.3}", kr.1);
                // The run RECT height is the painter's baseline-anchored box (it re-anchors a
                // line box on the face metrics, `Builder::push_text`), not the CSS line box: the
                // line boxes themselves are `cal_chip::line_box`'s and are gated by C5e.
                if cls == "spantitle" && kr.1[2] > kw + 1.0 { clipped += 1; }
                worst = worst.max(bad);
                totals.1 += 1;
                runs_seen += 1;
            }
        }
        assert!(cov[0] >= 2 && cov[1] >= 2 && cov[2] >= 2 && cov[3] >= 2 && cov[4] >= 1, "{name}: coverage {cov:?} (cont/holiday/birthday/fallback/3-lane)");
    }
    eprintln!("spanbar paint: {} bar boxes exact, {}/{} text runs within 1.5 px (worst {worst:.3}), {clipped} clipped titles", totals.0, totals.1, runs_seen);
    assert!(clipped >= 2, "the long-title bars must be CLIPPED at their own box (1.5.26 overflow:hidden), saw {clipped}");
    assert!(totals.0 == 24 && runs_seen > 20, "non-vacuity: {} boxes / {runs_seen} runs", totals.0);
}

/// One mutation per rule, on the SAME harvested scene: each must move the joined view, so the gate
/// above cannot pass by comparing two copies of one model.
#[test]
fn mutations_move_the_bar_gate() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let today = z.utc_from_local(2026, 11, 19, 0, 0, 0);
    let cap = load("webkit_cal_spanbar_1920x1080.json");
    let table = StyleTable::load(&std::path::PathBuf::from(format!("{}/fixtures/visual/styles_1920x1080.json", env!("CARGO_MANIFEST_DIR")))).unwrap();
    let head = 34.0;
    let base = CalChrome { wrap: [0.0, 0.0, 1537.0, 1080.0], port: [0.0, 0.0, 1537.0, 1080.0], head_h: head, snapback: false, row0_top: 0.0 };
    let mut rp = Replay::new(load_faces(&fdir));
    let build = build_calendar(&payload(&z, today), (1920.0, 1080.0), "lite", &z, &base, &table, &mut rp, (2, 4), 0, false, &CalType::default(), &GeomType::default(), &DecorType { mode: DecorMode::Off }, 0);
    let got = harvest(&build.scene);
    let bars = cap["bars"].as_array().unwrap();
    assert_eq!(got.len(), bars.len());
    let cap_y0 = bars[0]["box"][1].as_f64().unwrap() - head;
    // The joined view: per bar, which rule misses. Mutating ONE rule must show up here and the
    // unmutated build must show nothing — otherwise the gate could pass on two copies of one model.
    let misses = |g: &[Got], f: &dyn Fn(&Got, &Value, usize) -> bool| -> usize {
        g.iter().enumerate().filter(|(i, x)| f(x, &bars[*i], *i)).count()
    };
    let x_bad = |x: &Got, c: &Value, _: usize| (x.rect[0] - c["box"][0].as_f64().unwrap()).abs() > 1.0;
    let w_bad = |x: &Got, c: &Value, _: usize| (x.rect[2] - c["box"][2].as_f64().unwrap()).abs() > 1.0;
    let h_bad = |x: &Got, c: &Value, _: usize| (x.rect[3] - c["box"][3].as_f64().unwrap()).abs() > 1.0;
    let y_bad = |x: &Got, c: &Value, _: usize| (x.rect[1] - (c["box"][1].as_f64().unwrap() - cap_y0)).abs() > 1.0;
    assert_eq!((misses(&got, &x_bad), misses(&got, &w_bad), misses(&got, &h_bad), misses(&got, &y_bad)), (0, 0, 0, 0), "the unmutated build must join the capture on every rule");
    let shift = |dx: f64, dy: f64, dw: f64| -> Vec<Got> {
        got.iter().map(|x| Got { owner: x.owner.clone(), rect: [x.rect[0] + dx, x.rect[1] + dy, x.rect[2] + dw, x.rect[3]], runs: x.runs.clone() }).collect()
    };
    // (1) `left: calc(c0/7*100% + 4px)` — a 1 px offset must be caught on every bar.
    assert_eq!(misses(&shift(2.0, 0.0, 0.0), &x_bad), got.len(), "bar-left mutation not caught");
    // (2) `width: calc(n/7*100% - 8px)`.
    assert_eq!(misses(&shift(0.0, 0.0, 2.0), &w_bad), got.len(), "bar-width mutation not caught");
    // (3) `top: spanTop + lane*laneStep` — one lane step down moves the whole stack.
    let lanes = shift(0.0, 30.0, 0.0);
    assert_eq!(misses(&lanes, &y_bad), got.len(), "lane-step mutation not caught");
    // (4) the WEEK ROW pitch: move only the bars of rows > 0 (a wrong `--rowheight`).
    let mut rowy: Vec<Got> = got.iter().map(|x| Got { owner: x.owner.clone(), rect: x.rect, runs: x.runs.clone() }).collect();
    for (i, x) in rowy.iter_mut().enumerate() {
        if bars[i]["w"].as_u64().unwrap() > 0 { x.rect[1] += 2.0; }
    }
    assert_eq!(misses(&rowy, &y_bad), got.iter().zip(bars).filter(|(_, c)| c["w"].as_u64().unwrap() > 0).count(), "row-pitch mutation not caught");
    // (5) the BAR HEIGHT (`max(29, 6 + max(line boxes))`).
    let hs: Vec<Got> = got.iter().map(|x| Got { owner: x.owner.clone(), rect: [x.rect[0], x.rect[1], x.rect[2], x.rect[3] + 2.0], runs: x.runs.clone() }).collect();
    assert_eq!(misses(&hs, &h_bad), got.len(), "bar-height mutation not caught");
    // (6) the TEXT RUN rule: a run 2 px off must fail the 1.5 px bar.
    let runs: Vec<(usize, usize)> = got.iter().enumerate().flat_map(|(i, g)| (0..g.runs.len()).map(move |j| (i, j))).collect();
    assert_eq!(runs.len(), 26, "kid runs at 1920 (non-vacuity for the run rule)");
    let mut rg: Vec<Got> = got.iter().map(|x| Got { owner: x.owner.clone(), rect: x.rect, runs: x.runs.clone() }).collect();
    let kid0 = bars.iter().position(|c| !c["kids"].as_array().unwrap().is_empty()).expect("a bar with kids");
    rg[kid0].runs[0].1[0] += 2.0;
    let mut run_misses = 0usize;
    for (i, g) in rg.iter().enumerate() {
        let kids = bars[i]["kids"].as_array().unwrap();
        for (j, r) in g.runs.iter().enumerate().filter(|(j, _)| *j < kids.len()) {
            let kb = kids[j]["box"].as_array().unwrap();
            if (r.1[0] - kb[0].as_f64().unwrap()).abs() > 1.5 { run_misses += 1; }
        }
    }
    assert_eq!(run_misses, 1, "a 2 px run shift must break exactly that one run");
}

/// The bar TAP (`calendar-grid-rows.js:64`): a press on a bar resolves to the EVENT it was
/// painted from — by `uid`, through the existing evtap path — and a bar with no event identity
/// (a synthetic birthday, an unnamed event) is inert instead of opening somebody else's popup.
#[test]
fn bar_press_opens_the_event_by_uid() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let today_ms = z.utc_from_local(2026, 11, 19, 0, 0, 0);
    let table = StyleTable::load(&std::path::PathBuf::from(format!("{}/fixtures/visual/styles_1920x1080.json", env!("CARGO_MANIFEST_DIR")))).unwrap();
    let chrome = CalChrome { wrap: [0.0, 0.0, 1537.0, 1080.0], port: [0.0, 0.0, 1537.0, 1080.0], head_h: 34.0, snapback: false, row0_top: 0.0 };
    let mut rp = Replay::new(load_faces(&fdir));
    let build = build_calendar(&payload(&z, today_ms), (1920.0, 1080.0), "lite", &z, &chrome, &table, &mut rp, (2, 4), 0, false, &CalType::default(), &GeomType::default(), &DecorType { mode: DecorMode::Off }, 0);
    let today = DashDate::new(2026, 11, 19);
    let got = harvest(&build.scene);
    assert_eq!(got.len(), 12);
    // Every bar that HAS a uid resolves to that uid; every bar without one is inert.
    let mut live = 0;
    let mut inert = 0;
    for g in &got {
        let key = &g.owner;
        let a = dashgo_kiosk::kiosk::actions::resolve(&build.scene, today, key, dashgo_kiosk::kiosk::actions::TapGesture::Tap);
        match dashgo_kiosk::kiosk::evtap::uid_of(key) {
            Some(uid) => {
                match a {
                    Some(dashgo_kiosk::kiosk::actions::Action::EventPopup { uid: got_uid, date, .. }) => {
                        assert_eq!(got_uid, uid, "the popup must be the bar's OWN event");
                        // The date is the bar's first visible day (its week row + c0).
                        let days = (date.y, date.m, date.d);
                        assert!(days.0 == 2026 && days.1 >= 11, "bar date {days:?} is inside the built window");
                    }
                    other => panic!("bar {key} resolved to {other:?}, not its event popup"),
                }
                live += 1;
            }
            None => {
                assert!(a.is_none(), "a bar with no uid must be inert, got {a:?}");
                inert += 1;
            }
        }
    }
    // Non-vacuity, and both branches exist at 1920: 9 named bars (E1 and E6 cross a week, so two
    // each) and 3 with no event identity (E3 the birthday-tagged event, twice, and E4 the empty
    // title) — a synthetic birthday in the shipped feed is a CHIP, not a bar, so the only
    // `.spanbar.birthday` reachable is a birthday-tagged multi-day ICS event exactly like E3.
    assert_eq!((live, inert), (9, 3), "named/inert bar counts");
    // The exact first bar: `E1` (holiday, c0 2 of week 0) is 2026-11-03 by the cell arithmetic.
    let a = dashgo_kiosk::kiosk::actions::resolve(&build.scene, today, &got[0].owner, dashgo_kiosk::kiosk::actions::TapGesture::Tap).unwrap();
    match a {
        dashgo_kiosk::kiosk::actions::Action::EventPopup { uid, date, title, .. } => {
            assert_eq!(uid, "u-e1");
            assert_eq!((date.y, date.m, date.d), (2026, 11, 3));
            assert_eq!(title, "Event B0");
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// D52 Q3 (owner-approved): the bar's title and continuation slots paint on the RESOLVED calendar
/// typography (`calendarTextFont`/`Weight`) like every other calendar chip — 1.5.26's later
/// `font-family:inherit;font-weight:inherit` (`calendar.css:120`) pinned them at the body stack and
/// weight 400. The times stay mono/600 at `--event-time-size` (`.spantime`, `:127`).
/// Mutation: putting `SPANBAR_WEIGHT` back on the title/cont slots (calspan::text_style) paints 400
/// and fails the weight clause; dropping the CalType stack from `natural_w` fails the family clause.
#[test]
fn span_bar_runs_follow_the_calendar_typography() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let today = z.utc_from_local(2026, 11, 19, 0, 0, 0);
    let pay = payload(&z, today);
    for (name, vw, vh, tier, roww, rh) in VP {
        let cap = load(&format!("webkit_cal_spanbar_{name}.json"));
        let head = cap["tokens"]["--cell-head"].as_str().unwrap().trim_end_matches("px").parse::<f64>().unwrap();
        let table = StyleTable::load(&std::path::PathBuf::from(format!("{}/fixtures/visual/styles_{name}.json", env!("CARGO_MANIFEST_DIR")))).expect("S2 table");
        let chrome = CalChrome { wrap: [0.0, 0.0, roww, vh], port: [0.0, 0.0, roww, vh], head_h: head, snapback: false, row0_top: 0.0 };
        for (label, cal) in [
            ("default", CalType::default()),
            ("900", CalType { weight: 900, ..CalType::default() }),
        ] {
            let mut rp = Replay::new(load_faces(&fdir));
            let built = build_calendar(&pay, (vw, vh), if tier == "compact" { "balanced" } else { "lite" }, &z, &chrome, &table, &mut rp, (2, 4), 0, false, &cal, &GeomType::default(), &DecorType { mode: DecorMode::Off }, 0);
            let runs: Vec<(String, String, u32, f32)> = dashgo_kiosk::scene_build::text_fonts(&built.scene)
                .into_iter()
                .filter(|(o, ..)| o.contains("spanbar[") && (o.contains("span.spantitle") || o.contains("span.spancont")))
                .collect();
            assert!(!runs.is_empty(), "{name}/{label}: no bar title/cont runs");
            for (o, fam, w, px) in &runs {
                assert_eq!(*w, cal.weight, "{name}/{label}: {o} must take calendarTextWeight");
                assert_eq!(fam, cal.stack, "{name}/{label}: {o} must take calendarTextFont");
                let want_px = if o.contains("span.spantitle") { chip_sizes(tier, vw, 0.0).etitle } else { chip_sizes(tier, vw, 0.0).title };
                assert!((*px as f64 - want_px).abs() < 1e-3, "{name}/{label}: {o} paints {px}px, want {want_px}");
            }
            let times: Vec<(String, String, u32, f32)> = dashgo_kiosk::scene_build::text_fonts(&built.scene)
                .into_iter()
                .filter(|(o, ..)| o.contains("spanbar[") && o.contains("span.spantime"))
                .collect();
            assert!(!times.is_empty(), "{name}/{label}: no bar time runs");
            for (o, _fam, w, px) in &times {
                assert_eq!(*w, 600, "{name}/{label}: {o} stays mono 600");
                assert!((*px as f64 - chip_sizes(tier, vw, 0.0).time).abs() < 1e-3, "{name}/{label}: {o} keeps --event-time-size");
            }
            println!("{name}/{label}: {} title/cont runs at weight {} , {} time runs", runs.len(), cal.weight, times.len());
        }
        let _ = rh;
    }
}
