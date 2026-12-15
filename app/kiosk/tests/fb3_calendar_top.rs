#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FB3 — the calendar's TOP under the OWNER's settings must equal 1.5.26, proven against the
//! committed WebKitGTK 2.52.6 capture `fixtures/visual/scenes/calhead_1920x1080.json` (unit
//! `calhead`, `tools/capture/wk_scenes.py`).
//!
//! Owner settings: theme `thanksgiving`, `showIsoWeekNumbers true`, `weeksAbove 2`,
//! `weeksBelow 10`, `firstDayOfWeek 0`, calendar text font default; 1920x1080 lite, pinned to the
//! capture's day (2026-11-19, a Thursday inside the week Nov 15-21).
//!
//! Three facts, all owner-visible:
//! 1. `#calhead` is 45 px tall (capture crop [0,0,1537,45]) — `padding:8px 10px` + the 21 px
//!    `.dow-full` line box (28) + `border-bottom:1px` (`calendar.css:3-10`).
//! 2. At boot the current week's row top is FLUSH with the port top: 1.5.26 scrolls to
//!    `#currentweek.offsetTop` (`boot.js:134-137`, `settings-calendar-geometry.js:8`).
//! 3. The current week row is NOT alt-striped and its neighbours are (`calendar.css:50`
//!    `.weekrow.alt{background:var(--altweek)}`; the stripe is keyed on the ABSOLUTE week number,
//!    `calendar-grid-rows.js:41`), so the row colours are `rgba(230,160,90,0.03)` / transparent.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{CalendarEvent, EventsCache, Weather};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{regions, run, Host, LiveScene, Loader, RunOpts, SceneSource};
use dashgo_kiosk::render::Scene;
use dashgo_kiosk::scene_build::{box_bgs, box_items, text_runs};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use tiny_skia::Pixmap;

/// 2026-11-19T12:00:00-06:00 — the capture's pinned day, local noon (outside night dim).
const NOW: i64 = 1_795_108_800_000;
/// Owner's grid: 2 weeks above, 10 below.
const ROWS: usize = 13;
/// Bars from the task: boxes <= 1 px, text <= 1.5 px, colours exact.
const BOX_BAR: f64 = 1.0;
const TEXT_BAR: f64 = 1.5;

struct Snap { t: u64, boot: Option<(u32, Vec<u8>)> }

impl Host for Snap {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { NOW }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        // The loader runs on a REAL thread: a purely virtual clock can run the whole 2 s window
        // out before the data arrives on a loaded machine (the full suite at -j4 painted only the
        // pre-data basic-theme frame once). Sleep a slice of real time per wait so the loader keeps
        // pace with the virtual clock.
        let step = match timeout_ms { Some(ms) if ms > 0 => ms, _ => 1 };
        std::thread::sleep(std::time::Duration::from_millis(step.min(250)));
        self.t += step;
        Vec::new()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        let all = [0, 0, pm.width() as i32, pm.height() as i32];
        // the LAST full-canvas frame: the first one can be the pre-data BASIC-theme paint, before
        // the (re)build that applies the owner's theme
        if rects.len() == 1 && rects[0] == all { self.boot = Some((pm.width(), pm.data().to_vec())); }
    }
}

fn ev(title: &str, start: i64) -> CalendarEvent {
    CalendarEvent { id: format!("id-{title}"), title: title.into(), desc: String::new(), location: String::new(),
        start_ms: start, end_ms: Some(start + 45 * 60_000), all_day: false, uid: format!("uid-{title}"),
        app_owner: "test-cal".into(), cal_name: "Test".into(), cal_color: "#8ab4d4".into(), cal_owner: "test".into(), raw: Value::Null }
}

fn data() -> DashboardData {
    let z = Zone::load_named("America/Chicago");
    let day = z.start_of_day_ms(NOW);
    let dates: Vec<String> = (0..14).map(|i| { let l = z.local(day + i as i64 * 86_400_000); format!("{:04}-{:02}-{:02}", l.year, l.month, l.day) }).collect();
    let mut d = DashboardData::default();
    d.theme = "thanksgiving".into();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "firstDayOfWeek": 0,
        "showIsoWeekNumbers": true, "weeksAbove": 2, "weeksBelow": 10 });
    d.settings.first_day_of_week = 0;
    d.settings.show_iso_week_numbers = true;
    d.settings.weeks_above = 2;
    d.settings.weeks_below = 10;
    d.weather = Weather::from_value(&json!({
        "current": { "temperature_2m": 66.6, "apparent_temperature": 64.0, "wind_speed_10m": 3.0, "relative_humidity_2m": 40.0, "weather_code": 1 },
        "daily": { "time": dates, "weather_code": [1,2,3], "temperature_2m_max": [70.0,71.0,72.0], "temperature_2m_min": [50.0,51.0,52.0], "uv_index_max": [2.0,3.0,4.0] }
    }));
    let mut c = EventsCache::default();
    c.version = 3;
    c.events = vec![ev("Morning Brief", day + 9 * 3_600_000), ev("Standup", day + 30 * 3_600_000)];
    d.events = c;
    d
}

/// `rgba(r, g, b, a)` / `rgb(r, g, b)` -> `[r, g, b, a]` with channels 0..255 and alpha 0..1 (the
/// scale `scene_build` stores a box background in).
fn css_rgba(s: &str) -> [f32; 4] {
    let inner = s.trim().trim_start_matches("rgba(").trim_start_matches("rgb(").trim_end_matches(')');
    let p: Vec<&str> = inner.split(',').map(str::trim).collect();
    let n = |i: usize, d: f32| p.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
    [n(0, 0.0), n(1, 0.0), n(2, 0.0), n(3, 1.0)]
}

fn fixtures() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

/// The committed 1.5.26 capture for the owner's calendar top.
fn capture() -> Value {
    let p = fixtures().join("scenes/calhead_1920x1080.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).expect("capture json")
}

fn build() -> Option<(Scene, Vec<regions::Region>)> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return None; }
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&data(), NOW);
    assert_eq!(src.theme(), "thanksgiving", "the themed table must be the owner's theme");
    let regs = regions::detect_scene(&sc, &[]);
    Some((sc, regs))
}

fn row_idx(owner: &str) -> Option<usize> {
    let seg = owner.rsplit('>').next()?;
    seg.rsplit('[').next()?.trim_end_matches(']').parse().ok()
}

/// A `.weekrow` element of the capture in DOM order: `(index, alt, currentweek, rect, bg)`.
fn cap_rows(cap: &Value) -> Vec<(usize, bool, bool, [f64; 4], String)> {
    let mut v: Vec<(usize, bool, bool, [f64; 4], String)> = cap["items"].as_array().expect("items").iter().filter_map(|it| {
        if it["k"] != "b" { return None; }
        let seg = it["owner"].as_str()?.rsplit('>').next()?.to_string();
        if !seg.starts_with("div.weekrow") { return None; }
        let r = it["r"].as_array()?;
        let f = |i: usize| r[i].as_f64().unwrap();
        Some((row_idx(&seg).unwrap_or(usize::MAX), seg.contains(".alt"), seg.contains("#currentweek"),
              [f(0), f(1), f(2), f(3)], it["bg"].as_str().unwrap_or("").to_string()))
    }).collect();
    v.sort_by_key(|r| r.0);
    v
}

/// GATE 1 — boxes: `#calhead` (45 px) and the first week rows (tops after the home scroll, height,
/// width) plus the seven weekday label pens, all against the 1.5.26 capture.
#[test]
fn calhead_and_week_rows_match_the_v1_5_26_capture() {
    let Some((sc, regs)) = build() else { return };
    let cap = capture();
    let home = dashgo_kiosk::kiosk::actions::calendar_home_top(&sc);
    let port = regs.iter().find(|g| g.name == "calendar").expect("calendar region").rect;
    assert!(port[2] > 0.0 && port[3] > 0.0, "empty calendar port {port:?}");

    // --- #calhead: the capture's own box (and its crop rect) --------------------------------
    let cap_head: [f64; 4] = {
        let items = cap["items"].as_array().expect("items");
        let it = items.iter().find(|it| it["k"] == "b" && it["owner"].as_str().unwrap_or("").contains("div#calhead")).expect("#calhead in capture");
        let r = it["r"].as_array().expect("r");
        let v: Vec<f64> = r.iter().map(|x| x.as_f64().unwrap()).collect();
        [v[0], v[1], v[2], v[3]]
    };
    let crop: [f64; 4] = {
        let c = cap["cropRects"]["calhead"].as_array().expect("calhead crop");
        let v: Vec<f64> = c.iter().map(|x| x.as_f64().unwrap()).collect();
        [v[0], v[1], v[2], v[3]]
    };
    let head = box_items(&sc).into_iter().find(|(o, _)| o.contains("div#calhead")).expect("#calhead box").1;
    for (i, name) in ["x", "y", "w", "h"].iter().enumerate() {
        assert!((head[i] as f64 - cap_head[i]).abs() <= BOX_BAR, "#calhead {name}: native {} vs 1.5.26 {} (cap {cap_head:?})", head[i], cap_head[i]);
    }
    assert!((head[3] as f64 - crop[3]).abs() <= BOX_BAR, "#calhead height {} vs capture crop {:?}", head[3], crop);
    assert_eq!(head[3] as f64, 45.0, "#calhead must be 45 px (8+8 pad + 28 line box + 1 border)");

    // --- the first week rows: tops are viewport coords in the capture (it is scrolled home) ---
    let rows: Vec<(String, [f32; 4])> = box_items(&sc).into_iter()
        .filter(|(o, _)| o.rsplit('>').next().is_some_and(|s| s.starts_with("div.weekrow")))
        .collect();
    assert_eq!(rows.len(), ROWS, "the owner's grid is weeksAbove 2 + 1 + weeksBelow 10 rows");
    let caps = cap_rows(&cap);
    assert!(caps.len() >= 5, "capture must carry the visible week rows, got {}", caps.len());
    let mut checked = 0;
    for (idx, alt, cur, cr, bg) in caps.iter() {
        let Some((owner, r)) = rows.iter().find(|(o, _)| row_idx(o) == Some(*idx)) else { continue };
        let seg = owner.rsplit('>').next().unwrap_or("");
        assert_eq!(seg.contains(".alt"), *alt, "row {idx} alt class vs 1.5.26 ({seg})");
        assert_eq!(seg.contains("#currentweek"), *cur, "row {idx} #currentweek vs 1.5.26 ({seg})");
        let top = r[1] as f64 - home;
        assert!((top - cr[1]).abs() <= BOX_BAR, "row {idx} top {top:.2} vs 1.5.26 {} (home {home:.2})", cr[1]);
        assert!((r[3] as f64 - cr[3]).abs() <= BOX_BAR, "row {idx} height {} vs 1.5.26 {}", r[3], cr[3]);
        assert!((r[2] as f64 - cr[2]).abs() <= BOX_BAR, "row {idx} width {} vs 1.5.26 {}", r[2], cr[2]);
        // background colours EXACT (`.weekrow.alt{background:var(--altweek)}`, calendar.css:50)
        let painted = box_bgs(&sc).into_iter().find(|(o, _)| o == owner).map(|(_, b)| b).expect("row paints a box");
        let want = css_rgba(bg);
        for c in 0..4 {
            assert!((painted[c] - want[c]).abs() < 0.01,
                "row {idx} background channel {c}: native {} vs 1.5.26 {:?} ({bg})", painted[c], want);
        }
        checked += 1;
    }
    assert!(checked >= 4, "non-vacuity: only {checked} week rows joined the capture");
    // the CURRENT week must be the first row under the port top after the home scroll
    let cur = rows.iter().find(|(o, _)| o.contains("#currentweek")).expect("currentweek row").1;
    assert!((cur[1] as f64 - home - port[1] as f64).abs() <= BOX_BAR,
        "the current week row top ({:.2}) must sit at the port top ({:.2})", cur[1] as f64 - home, port[1]);

    // --- the seven weekday labels: pens within 1.5 px --------------------------------
    // Matched by TEXT (both sides paint SUNDAY..SATURDAY once each) and ordered by pen x, so a
    // header that silently stopped painting a label cannot pass on the others.
    let mut native_labels: Vec<(String, f64, f64, f64)> = text_runs(&sc).into_iter()
        .filter(|(o, _, _, _)| o.rsplit('>').next().is_some_and(|s| s.starts_with("span.dow-full")))
        .map(|(o, txt, x, y)| (txt, x as f64, y as f64, o.len() as f64))
        .collect();
    native_labels.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut cap_labels: Vec<(String, Vec<(f64, f64)>)> = cap["items"].as_array().expect("items").iter().filter_map(|it| {
        if it["k"] != "t" { return None; }
        let seg = it["owner"].as_str()?.rsplit('>').next()?.to_string();
        if !seg.contains("span.dow-full") { return None; }
        let pens: Vec<(f64, f64)> = it["g"].as_array()?.iter()
            .map(|p| (p[1].as_f64().unwrap(), p[2].as_f64().unwrap())).collect();
        Some((it["s"].as_str().unwrap_or("").to_string(), pens))
    }).collect();
    cap_labels.sort_by(|a, b| a.1[0].0.total_cmp(&b.1[0].0));
    assert_eq!(cap_labels.len(), 7, "the capture carries all seven weekday labels");
    assert_eq!(native_labels.len(), 7, "native paints all seven weekday labels, got {}", native_labels.len());
    for ((ctxt, cpens), (ntxt, nx, ny, _)) in cap_labels.iter().zip(native_labels.iter()) {
        assert_eq!(ntxt, ctxt, "weekday label text vs 1.5.26");
        assert!((nx - cpens[0].0).abs() <= TEXT_BAR, "{ctxt} first pen x {nx:.2} vs 1.5.26 {:.2}", cpens[0].0);
        assert!((ny - cpens[0].1).abs() <= TEXT_BAR, "{ctxt} first pen y {ny:.2} vs 1.5.26 {:.2}", cpens[0].1);
    }
    println!("joined {checked} week rows + 7 weekday label runs vs the 1.5.26 capture (home {home:.2})");
}


/// GATE 2 — pixels: the booted frame's port top is the CURRENT week's row (no previous-week
/// sliver, no gap): the first three pixel rows inside the port are the page background of a
/// non-alt row and the already-painted today cell (only the current week has today) is in the
/// first visible row.
#[test]
fn booted_port_top_is_the_current_week_row_under_the_owner_settings() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set"); return; }
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let d = data();
    let (sc0, _) = src.build(&d, NOW);
    let port = regions::detect_scene(&sc0, &[]).iter().find(|g| g.name == "calendar").expect("calendar region").rect;
    let loader: Loader = Arc::new(data);
    let mut hist = Snap { t: 0, boot: None };
    let opts = RunOpts { port: None, seconds: Some(2), scene: None, png: None, messages: None };
    run(&mut hist, &opts, &mut src, Some(loader));
    let (pw, px) = hist.boot.expect("a full-canvas boot frame");
    let pw = pw as usize;
    let at = |x: usize, y: usize| { let o = (y * pw + x) * 4; [px[o], px[o + 1], px[o + 2]] };
    let (x0, y0, w) = (port[0] as usize, port[1] as usize, port[2] as usize);
    // a column inside Monday's cell of the first visible row (never the today cell at column 4)
    let x = x0 + w / 7 + 40;
    let bg = [17u8, 11, 6]; // --bg #110b06 (thanksgiving), the non-alt row's own background
    for y in y0..y0 + 3 {
        assert_eq!(at(x, y), bg, "y={y} at x={x} is {:?}, not the current row's page background — the previous week's row (or a gap) shows", at(x, y));
    }
    // the previous row's `border-bottom:1px solid var(--line-soft)` must NOT be at the port top
    let line_soft = [54u8, 41, 27];
    for y in y0.saturating_sub(1)..y0 + 2 {
        assert_ne!(at(x, y), line_soft, "y={y} carries the previous week's bottom rule — the home scroll stopped short");
    }
    // non-vacuity + "this is the CURRENT week": today's ring (`--today` #e8b85f, calendar.css:79)
    // is painted inside the first visible row, and only the current week owns the today cell.
    let ring = [232u8, 184, 95];
    let near = |p: [u8; 3], q: [u8; 3]| p.iter().zip(q).all(|(a, b)| (*a as i32 - b as i32).abs() <= 6);
    let (cx0, cw) = (x0 + 4 * w / 7, w / 7);
    let mut today_px = 0;
    for y in y0..y0 + 60 {
        for xx in cx0..cx0 + cw {
            if near(at(xx, y), ring) { today_px += 1; }
        }
    }
    assert!(today_px > 40, "no today ring in the first visible row ({today_px} px) — that row is not the current week");
    let ink = (y0..y0 + 200).any(|y| (x0..x0 + w).any(|xx| at(xx, y) != bg));
    assert!(ink, "nothing paints under the port top — the calendar is not here");
    println!("port {port:?} top row bg {bg:?} today px {today_px}");
}
