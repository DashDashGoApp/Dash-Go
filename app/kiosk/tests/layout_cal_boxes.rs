// C5a WebKit box-equality gate: validates the CSS-derived calendar geometry model (cal_geom)
// plus the replayed plan (cal_plan) against three sanitized WebKitGTK 2.52.6 captures.
//  (A) fixtures/layout/webkit_cal_geom_{fallback_,}1024x600.json — compact tier, the synthetic
//      "capture" scene injected into the live page (wk_cal_geom.py), captured in BOTH font
//      states (DM Mono/Libre Franklin 404'd -> DejaVu fallbacks, and the real faces loaded;
//      the same checks pass both): EVERY box compared exactly —
//      row tiles, fr-grid cell x/w, cell/row cls from the plan replay, span-bar left/width via
//      the calc()+6-decimal+single-truncation rule, lane tops, zero-lane evlist boxes, chip
//      insets, home-scroll anchor.
//  (B) fixtures/main.json — the live 1920x1080 display list (real household data; only
//      cls+rects used): row/cell fr geometry, base-tier head/step derived from bars, every
//      spanbar's c0/c1/lane reverse-derived then re-projected exactly, chip insets.
// Font-metric boxes (dnum/d/weeknum glyphs, chip heights, the span-offset evlist push that
// calendar-grid-spans.js measures post-fit = C5b seam) are asserted as bounds only.
use dashgo_kiosk::layout::calendar::cal_geom::{calc_offset, evlist_box, fr_edges, fr_tracks, row_height, tier_tokens, LPU};
use dashgo_kiosk::layout::calendar::{BarGeom, PlanConfig, build_calendar_plan, collect_span_offsets};
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;
use std::collections::HashMap;

const CALS: [(&str, &str, &str, &str); 5] = [
    ("Cal A", "#7fd6a8", "", ""),
    ("Cal B", "#d18a8a", "holiday", ""),
    ("Cal C", "#9a8fb0", "birthday", ""),
    ("Cal D", "#8ab4d4", "", "chore-wheel"),
    ("Cal E", "#c9b458", "", "maintenance"),
];

fn root() -> String {
    env!("CARGO_MANIFEST_DIR").to_string()
}
fn load(path: &str) -> Value {
    let p = format!("{}/{}", root(), path);
    serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap()
}

fn wall(zone: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').expect("wall token").split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    zone.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.last() == Some(&"x"))
}

fn capture_case() -> Value {
    let tz = load("fixtures/layout/cal_tz.json");
    tz["inputs"].as_array().unwrap().iter().find(|i| i["kind"].as_str() == Some("plan") && i["a"]["n"].as_str() == Some("capture")).unwrap()["a"].clone()
}

fn events_for(zone: &Zone, rows: &[Value]) -> Vec<dashgo_kiosk::layout::calendar::CalEvent> {
    rows.iter()
        .map(|e| {
            let e = e.as_array().unwrap();
            let ci = e[4].as_u64().unwrap() as usize;
            let (name, color, tag, owner) = CALS[ci];
            let ap = e[5].as_str().unwrap_or("");
            let owner_raw = if ap.is_empty() { owner.to_string() } else { ap.to_string() };
            dashgo_kiosk::layout::calendar::CalEvent {
                start_ms: wall(zone, e[0].as_str().unwrap()),
                end_ms: e[1].as_str().map(|t| wall(zone, t)),
                all_day: e[2].as_bool().unwrap(),
                title: e[3].as_str().unwrap().to_string(),
                cal_tag: tag.to_string(),
                cal_color: color.to_string(),
                uid_len: 0,
                cal_name_len: name.chars().count(),
                owner_for_sig: owner_raw.clone(),
                owner_raw,
            }
        })
        .collect()
}

/// Plan replay for the exact synthetic capture scene the WebKit capture injected.
fn capture_plan(z: &Zone, span_top: i64, lane_step: i64) -> Value {
    let a = capture_case();
    let evs = events_for(z, a["rows"].as_array().unwrap());
    let cfg = PlanConfig { clock24: true, weeks_above: 2, weeks_below: 10, first_day_of_week: 0, show_iso: false, span_top, lane_step };
    let today = wall(z, a["today"].as_str().unwrap());
    build_calendar_plan(z, today, &cfg, &evs)
}

fn r64(v: &Value) -> [f64; 4] {
    let a = v.as_array().unwrap_or_else(|| panic!("not an array: {v}"));
    a.iter().map(|n| n.as_f64().unwrap()).collect::<Vec<_>>().try_into().expect("len 4")
}
fn cls_sorted(s: &str) -> String {
    let mut t: Vec<&str> = s.split_whitespace().collect();
    t.sort();
    t.join(" ")
}
fn lu_eq(a: f64, b: f64) -> bool {
    (a * LPU - b * LPU).abs() < 1e-6
}

fn cal_geom_gate(file: &str) {
    // Identical checks for both font states of the 1024x600 `capture` scene:
    //   webkit_cal_geom_fallback_1024x600.json — DM Mono/Libre Franklin 404'd -> DejaVu
    //     fallbacks (a real 1.5.26 state; the fixtures ARE that state and must keep passing it)
    //   webkit_cal_geom_1024x600.json          — the real faces loaded (fontFaces asserted below)
    let cap = load(file);
    assert_eq!(cap["scene"].as_str().unwrap(), "cal-grid");
    assert_eq!(cap["sanitized"].as_bool().unwrap(), true);
    assert!(cap["geometryOnly"].as_bool().unwrap());
    let vp = &cap["viewport"];
    let (w_px, h_px) = (vp["w"].as_i64().unwrap(), vp["h"].as_i64().unwrap());
    assert_eq!((w_px, h_px), (1024, 600));
    let fit = cap["fit"].as_str().unwrap();
    assert_eq!(fit, "compact");
    let tt = tier_tokens(fit);
    // CSS custom properties must carry the responsive.css tier table verbatim.
    let tok = &cap["tokens"];
    assert_eq!(tok["--cell-head"].as_str().unwrap(), format!("{}px", tt.cell_head as i64));
    assert_eq!(tok["--spanbar-lane-step"].as_str().unwrap(), format!("{}px", tt.lane_step as i64));
    assert_eq!(tok["--rowheight"].as_str().unwrap(), format!("clamp({}px,210px,{}px)", tt.row_min as i64, tt.row_max as i64));

    let z = Zone::load_named("America/Chicago");
    let plan = capture_plan(&z, tt.cell_head as i64, tt.lane_step as i64);
    let rows = plan["rows"].as_array().unwrap();
    let items = cap["items"].as_array().unwrap();
    let sel = |s: &str| items.iter().filter(|it| it["sel"].as_str() == Some(s)).collect::<Vec<_>>();

    // --- rows: tile the scroll port exactly at the clamped tier row height
    let sc = &cap["scroll"];
    let roww = sc["clientW"].as_f64().unwrap();
    let rh = row_height(&tt, 210.0);
    assert_eq!(rh, 168.0);
    let wr = sel(".weekrow");
    assert_eq!(wr.len(), rows.len());
    for (i, it) in wr.iter().enumerate() {
        let r = r64(&it["r"]);
        assert_eq!(r[2], roww, "row {i} width");
        assert_eq!(r[3], rh, "row {i} height");
        if i > 0 {
            assert!(lu_eq(r[1] - r64(&wr[i - 1]["r"])[1], rh), "rows must tile: {i}");
        }
        assert_eq!(cls_sorted(it["cls"].as_str().unwrap()), rows[i]["cls"].as_str().unwrap(), "row {i} cls from plan replay");
        assert_eq!(it["id"].as_str().unwrap(), rows[i]["id"].as_str().unwrap(), "row {i} id");
    }
    // home-scroll anchor: current week pinned at the top (scrollTop == 2 rows * rowheight)
    assert_eq!(sc["scrollTop"].as_f64().unwrap(), 2.0 * rh);
    assert_eq!(sc["scrollH"].as_f64().unwrap(), rows.len() as f64 * rh);

    // --- cells: the repeat(7,1fr) grid, x/w straight from the fr-track loop
    let tracks = fr_tracks(roww, 7);
    let edges = fr_edges(0.0, &tracks);
    let dc = sel(".daycell");
    assert_eq!(dc.len(), rows.len() * 7);
    for (i, it) in dc.iter().enumerate() {
        let (row_i, col) = (i / 7, i % 7);
        let r = r64(&it["r"]);
        let rw = r64(&wr[row_i]["r"]);
        assert!(lu_eq(r[0], edges[col]), "cell {row_i}.{col} x: {} vs {}", r[0], edges[col]);
        assert!(lu_eq(r[2], tracks[col]), "cell {row_i}.{col} w");
        assert!(lu_eq(r[1], rw[1]), "cell top == row top");
        assert!(lu_eq(r[3], rh - 1.0), "cell h = row h - border-bottom");
        let pc = &rows[row_i]["cells"][col];
        assert_eq!(cls_sorted(it["cls"].as_str().unwrap()), pc["cls"].as_str().unwrap(), "cell {row_i}.{col} cls from plan replay");
        assert_eq!(it["cellLanes"].as_str().unwrap_or(""), pc["cl"].as_str().unwrap(), "cell {row_i}.{col} --cell-lanes");
    }

    // measured bar heights per row keyed by (c0,c1,lane-top) — the offset pass' measure seam
    let mut per_row_cache: std::collections::HashMap<usize, Vec<(i32, i32, f64)>> = std::collections::HashMap::new();
    for it in sel(".spanbar") {
        let r = r64(&it["r"]);
        let row_i = wr.iter().position(|w| { let wy = r64(&w["r"])[1]; r[1] >= wy && r[1] < wy + rh }).expect("bar row");
        per_row_cache.entry(row_i).or_default().push((it["cd"]["c0"].as_str().unwrap().parse().unwrap(), it["cd"]["c1"].as_str().unwrap().parse().unwrap(), r[3]));
    }
    // --- evlists: every box exact through the CSS model + span-offset pass
    let els = sel(".evlist");
    assert_eq!(els.len(), dc.len());
    for (i, it) in els.iter().enumerate() {
        let (row_i, col) = (i / 7, i % 7);
        let pc = &rows[row_i]["cells"][col];
        let dcr = r64(&dc[i]["r"]);
        let (ex, ey, ew, _eh) = evlist_box(dcr[0], dcr[1], dcr[2], dcr[3], tt.cell_head, col < 6);
        // Span-offset pass (calendar-grid-spans.js port): push the layer under the bar stack.
        let lanes: usize = pc["cl"].as_str().unwrap().parse().unwrap_or(0);
        let row_bars: Vec<BarGeom> = rows[row_i]["bars"]
            .as_array()
            .unwrap()
            .iter()
            .map(|pb| BarGeom {
                c0: pb["c0"].as_str().unwrap().parse().unwrap(),
                c1: pb["c1"].as_str().unwrap().parse().unwrap(),
                top: pb["top"].as_str().unwrap().trim_end_matches("px").parse().unwrap(),
                height: bar_height(&per_row_cache[&row_i], pb), // measured offsetHeight (seam)
            })
            .collect();
        let lane_counts: Vec<usize> = rows[row_i]["cells"].as_array().unwrap().iter().map(|c| c["cl"].as_str().unwrap().parse().unwrap_or(0)).collect();
        let offs = collect_span_offsets(&row_bars, &lane_counts, tt.cell_head);
        let off = offs.iter().find(|o| o.cell == col).map(|o| o.offset).unwrap_or(0.0);
        let r = r64(&it["r"]);
        assert!(lu_eq(r[0], ex) && lu_eq(r[2], ew), "evlist {row_i}.{col} inset");
        assert!(lu_eq(r[1], ey + off), "evlist top after span offset {row_i}.{col}: {} vs {}", r[1], ey + off);
        assert!(lu_eq(r[3], dcr[3] - tt.cell_head - off - 4.0), "evlist bottom pinned at cell_h-4");
        let tot = pc["tot"].as_str().unwrap();
        if !tot.is_empty() {
            assert_eq!(it["cap"]["total"].as_str().unwrap(), tot, "evlist totalEvents {row_i}.{col}");
        }
    }

    // --- span bars: every geometry number re-derived from the plan through the CSS rules
    let sb = sel(".spanbar");
    let mut bars: Vec<(usize, &Value, [f64; 4])> = Vec::new();
    for it in &sb {
        let r = r64(&it["r"]);
        let row_i = wr.iter().position(|w| { let wy = r64(&w["r"])[1]; r[1] >= wy && r[1] < wy + rh }).expect("bar row");
        bars.push((row_i, *it, r));
    }
    let mut per_row: HashMap<usize, Vec<(&Value, [f64; 4])>> = HashMap::new();
    for (row_i, it, r) in &bars {
        per_row.entry(*row_i).or_default().push((*it, *r));
    }
    assert_eq!(sb.len(), rows.iter().map(|rw| rw["bars"].as_array().unwrap().len()).sum::<usize>());
    for (row_i, list) in &per_row {
        let pbars = rows[*row_i]["bars"].as_array().unwrap();
        assert_eq!(list.len(), pbars.len(), "bar count row {row_i}");
        for (k, (it, r)) in list.iter().enumerate() {
            let pb = &pbars[k];
            let c0 = pb["c0"].as_str().unwrap().parse::<i32>().unwrap();
            let c1 = pb["c1"].as_str().unwrap().parse::<i32>().unwrap();
            assert_eq!(it["cd"]["c0"].as_str().unwrap().parse::<i32>().unwrap(), c0, "dataset c0");
            assert_eq!(it["cd"]["c1"].as_str().unwrap().parse::<i32>().unwrap(), c1, "dataset c1");
            assert_eq!(cls_sorted(it["cls"].as_str().unwrap()), pb["cls"].as_str().unwrap(), "bar cls from plan replay");
            let lane = ((r[1] - r64(&wr[*row_i]["r"])[1]) * LPU - tt.cell_head * LPU) / tt.lane_step / LPU;
            assert!((lane - lane.round()).abs() < 1e-9 && lane >= 0.0 && lane <= 2.0, "bar lane from CSS lane-step: {lane}");
            assert_eq!(it["st"]["top"].as_str().unwrap(), pb["top"].as_str().unwrap(), "inline top string");
            let expect_left = calc_offset(c0 as f64 / 7.0 * 100.0, roww, 4.0);
            let expect_w = calc_offset((c1 - c0 + 1) as f64 / 7.0 * 100.0, roww, -8.0);
            assert!(lu_eq(r[0], expect_left), "bar left {row_i}.{k}: {} vs {}", r[0], expect_left);
            assert!(lu_eq(r[2], expect_w), "bar width {row_i}.{k}: {} vs {}", r[2], expect_w);
            assert_eq!(r[3], 29.0, "bar min-height");
        }
    }

    // --- chips / more rows: presence counts from the plan, insets from CSS
    let evs = sel(".ev");
    let mut idx = 0usize;
    for (cell_i, pc) in rows.iter().flat_map(|rw| rw["cells"].as_array().unwrap().iter()).enumerate() {
        let (row_i, col) = (cell_i / 7, cell_i % 7);
        let n = pc["evs"].as_array().unwrap().len();
        let cell = r64(&dc[cell_i]["r"]);
        for j in 0..n {
            let it = evs[idx + j]; // DOM order == candidate order
            let r = r64(&it["r"]);
            if r[2] > 0.0 {
                // autofit may hide candidates (measured seam) — visible ones sit on the layer
                assert!(lu_eq(r[0], cell[0] + 4.0), "chip x {row_i}.{col}");
                assert!(lu_eq(r[2], cell[2] - 8.0 - if col < 6 { 1.0 } else { 0.0 }), "chip w {row_i}.{col}");
            }
        }
        idx += n;
    }
    assert_eq!(idx, evs.len(), "every .ev candidate rendered");
    let more_cells = rows.iter().flat_map(|rw| rw["cells"].as_array().unwrap().iter()).filter(|pc| !pc["tot"].as_str().unwrap().is_empty() && pc["tot"].as_str().unwrap() != "0").count();
    assert_eq!(sel(".more").len(), more_cells, "+N more row present iff rows exist");
    // z-order: span bars paint above cell content (display-list z=2 vs chips z<=1) — in the
    // rect capture this shows as bars covering cell lanes; assert bar rects start below head.
    for (row_i, it, r) in &bars {
        assert!(r[1] >= r64(&wr[*row_i]["r"])[1] + tt.cell_head - 1e-9, "bar below head row {row_i}: st {:?}", it["st"]);
    }
}

#[test]
fn webkit_cal_geom_compact_1024x600_font_fallback() {
    cal_geom_gate("fixtures/layout/webkit_cal_geom_fallback_1024x600.json");
}

#[test]
fn webkit_cal_geom_compact_1024x600_real_fonts() {
    let cap = load("fixtures/layout/webkit_cal_geom_1024x600.json");
    let faces: Vec<&str> = cap["fontFaces"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    // dm mono/500 is the used face (the fallback face also reports "loaded" — a local() src
    // always can — but the stack resolves the real face first). The calendar surface uses
    // Libre Franklin 400 (.spanbar) and 700 (.ev chips), so both must be loaded.
    assert!(faces.contains(&"dm mono/500:loaded"), "DM Mono must be loaded: {faces:?}");
    assert!(faces.contains(&"libre franklin/400:loaded"), ".spanbar renders Libre Franklin 400: {faces:?}");
    assert!(faces.contains(&"libre franklin/700:loaded"), ".ev chips render Libre Franklin 700: {faces:?}");
    cal_geom_gate("fixtures/layout/webkit_cal_geom_1024x600.json");
}

#[test]
fn webkit_main_json_1920x1080_calendar_boxes_match_css_model() {
    let cap = load("fixtures/main.json");
    assert_eq!(cap["engine"].as_str().unwrap(), "WebKitGTK 2.52.6");
    let items = cap["items"].as_array().unwrap();
    let tt = tier_tokens("base"); // 1920x1080 -> base tier (confirmed below from bars)
    let by_cls = |p: &dyn Fn(&str) -> bool| items.iter().filter(|it| it["cls"].as_str().map(|c| p(c)).unwrap_or(false)).collect::<Vec<_>>();

    let rows = by_cls(&|c| c.split_whitespace().next() == Some("weekrow"));
    assert!(!rows.is_empty());
    let rw = r64(&rows[0]["r"])[2];
    assert_eq!(rw, 1537.0);
    for it in &rows {
        let r = r64(&it["r"]);
        assert_eq!(r[2], rw);
        assert!((r[3] - 245.0).abs() < 1e-9, "uniform row height");
        assert!(r[3] >= tt.row_min && r[3] <= tt.row_max, "rowheight inside base-tier clamp");
    }
    let rowh = r64(&rows[0]["r"])[3];

    // cells: fr-grid over 1537px reproduces the measured non-uniformity (col1 = +1/64)
    let tracks = fr_tracks(rw, 7);
    assert_eq!(tracks[0], 14052.0 / 64.0);
    assert_eq!(tracks[1], 14053.0 / 64.0);
    let edges = fr_edges(r0f(&rows), &tracks);
    let cells = by_cls(&|c| c.split_whitespace().next() == Some("daycell"));
    let mut n_today = 0usize;
    for it in &cells {
        let r = r64(&it["r"]);
        let row = rows.iter().map(|w| r64(&w["r"])).find(|wr| r[1] >= wr[1] && r[1] < wr[1] + rowh).expect("cell row");
        let col = (0..7).filter(|k| (r[0] - edges[*k]).abs() < 0.5).next().expect("cell col");
        assert!(lu_eq(r[0], edges[col]), "cell x");
        assert!(lu_eq(r[2], tracks[col]), "cell w");
        assert!(lu_eq(r[3], row[3] - 1.0), "cell h = row h - border");
        if it["cls"].as_str().unwrap().split_whitespace().any(|t| t == "today") {
            n_today += 1;
        }
    }
    assert_eq!(n_today, 1, "exactly one highlighted today cell");

    // span bars: reverse-derive lane + span width, then re-project left/width exactly
    let bars = by_cls(&|c| c.split_whitespace().next() == Some("spanbar"));
    assert!(!bars.is_empty());
    let mut head = f64::INFINITY;
    for it in &bars {
        let r = r64(&it["r"]);
        let row = rows.iter().map(|w| r64(&w["r"])).find(|wr| r[1] >= wr[1] - 1.0 && r[1] < wr[1] + rowh).expect("bar row");
        head = head.min(r[1] - row[1]);
    }
    assert_eq!(head, tt.cell_head, "base-tier --cell-head from bar tops");
    // step: second distinct top offset within any row
    let mut step = 0.0;
    'outer: for wr in rows.iter().map(|w| r64(&w["r"])) {
        let mut offs: Vec<f64> = bars.iter().map(|b| r64(&b["r"])).filter(|r| r[1] >= wr[1] && r[1] < wr[1] + rowh).map(|r| r[1] - wr[1] - head).collect();
        offs.sort_by(|a, b| a.partial_cmp(b).unwrap());
        offs.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        if offs.len() >= 2 {
            step = offs[1] - offs[0];
            break 'outer;
        }
    }
    assert_eq!(step, tt.lane_step, "base-tier --spanbar-lane-step");
    for it in &bars {
        let r = r64(&it["r"]);
        let cls: Vec<&str> = it["cls"].as_str().unwrap().split_whitespace().collect();
        assert!(cls.iter().all(|t| matches!(*t, "spanbar" | "holiday" | "birthday" | "pay" | "other")), "bar cls tokens: {cls:?}");
        let row = rows.iter().map(|w| r64(&w["r"])).find(|wr| r[1] >= wr[1] && r[1] < wr[1] + rowh).expect("bar row");
        let lane = ((r[1] - row[1] - head) / step).round();
        assert!((r[1] - row[1] - head - lane * step).abs() * LPU < 0.5, "bar lane grid");
        // days: unique span width d with trunc64(pct(d) * rowW - 8px) == measured w
        let ds: Vec<i32> = (1..=7).filter(|d| lu_eq(calc_offset(*d as f64 / 7.0 * 100.0, rw, -8.0), r[2])).collect();
        assert_eq!(ds.len(), 1, "unique projected span width for {:?}", r);
        // c0: unique k with trunc64(pct(k) * rowW + 4px) == measured x
        let c0s: Vec<i32> = (0..=6).filter(|k| lu_eq(calc_offset(*k as f64 / 7.0 * 100.0, rw, 4.0), r[0])).collect();
        assert_eq!(c0s.len(), 1, "unique projected c0 for {:?}", r);
        let c0 = c0s[0];
        assert!(c0 + ds[0] - 1 <= 6, "span within the week: c0={c0} days={}", ds[0]);
        assert_eq!(r[3], 29.0, "bar min-height");
    }

    // chips: evlist layer inset exactly cell_x + 4px, width cell_w - 8px
    let chips = by_cls(&|c| c.split_whitespace().next() == Some("ev"));
    assert!(!chips.is_empty());
    for it in &chips {
        let r = r64(&it["r"]);
        if r[2] <= 0.0 {
            continue;
        }
        let cell = cells.iter().map(|c| r64(&c["r"])).find(|cr| r[0] >= cr[0] && r[0] < cr[0] + cr[2]).expect("chip cell");
        let col = (0..7).filter(|k| (cell[0] - edges[*k]).abs() < 0.5).next().expect("chip cell col");
        assert!(lu_eq(r[0], cell[0] + 4.0), "chip x inset");
        assert!(lu_eq(r[2], cell[2] - 8.0 - if col < 6 { 1.0 } else { 0.0 }), "chip width (evlist resolves in the padding box: -9 with border-right, -8 last-child)");
    }
}

/// measured offsetHeight for the plan bar (same lane ordering: match on c0/c1 then unused).
fn bar_height(measured: &[(i32, i32, f64)], pb: &Value) -> f64 {
    let c0 = pb["c0"].as_str().unwrap().parse::<i32>().unwrap();
    let c1 = pb["c1"].as_str().unwrap().parse::<i32>().unwrap();
    measured.iter().filter(|m| m.0 == c0 && m.1 == c1).map(|m| m.2).next().unwrap_or(29.0)
}

fn r0f<'a>(rows: &[&'a Value]) -> f64 {
    r64(&rows[0]["r"])[0]
}
