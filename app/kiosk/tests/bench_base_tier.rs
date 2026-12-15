#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! The Lite-vs-Balanced render bench (from the tier audit, TA4), kept as the round's reproducible
//! A/B: every arm is measured in ONE process, interleaved, medians taken across rounds.
//!
//! rig:    DASHGO_KIOSK_FONTS=<fonts> TIER_ROUNDS=4 \
//!           cargo test --release --test bench_base_tier -- --ignored --nocapture --test-threads=1
//! device: cross-build for aarch64-unknown-linux-musl and run from a /tmp dir with DASHGO_KIOSK_ROOT
//!           staged (fixtures/visual/{scenes/dash_1920x1080.json,payload/{dash,day}.json,
//!           styles_1920x1080.json}) and DASHGO_KIOSK_FONTS (the five faces + DejaVu).
//!
//! Arms: `lite` (profile lite, stock capture), `bal` (profile balanced against the SAME capture with
//! its owner keys re-rooted `html.profile-lite[0]` -> `html[0]`, so only the tier's code forks differ)
//! and `balstock` (balanced on the stock table: a fixture artifact, not a tier cost).
//!
//! `OT3_PREWARM=1` runs the Control halo prewarm before each cold-open sample (the head arm of OT3-1);
//! it is inert on a tree without `kiosk::warm`.
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::{layers, overlay, regions, wxpop};
use dashgo_kiosk::kiosk::overlay::OverlaySlot;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, build_popup_day, data_from_payload, DashScene, DayText, DayView};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const NOW: i64 = 1_797_000_000_000;
const ARMS: [&str; 3] = ["lite", "bal", "balstock"];

fn root() -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}
fn vis(rel: &str) -> PathBuf { root().join("fixtures/visual").join(rel) }
fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS") }
fn rounds() -> usize { std::env::var("TIER_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(4) }
fn ms(t: Instant) -> f64 { t.elapsed().as_secs_f64() * 1e3 }

/// The present half of the loop: every damage rect's rows copied out of the frame pixmap (X11
/// MIT-SHM is one PutImage per rect; the copy is the CPU part). Same shape as fx22's `present`.
fn present(pm: &Pixmap, rects: &[[i32; 4]], buf: &mut Vec<u8>) -> f64 {
    let t = Instant::now();
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let mut n = 0usize;
    for r in rects {
        let (x0, y0, x1, y1) = (r[0].max(0), r[1].max(0), r[2].min(w), r[3].min(h));
        if x1 <= x0 || y1 <= y0 { continue }
        let row = (x1 - x0) as usize * 4;
        for y in y0..y1 {
            let o = (y * w + x0) as usize * 4;
            buf[n..n + row].copy_from_slice(&pm.data()[o..o + row]);
            n += row;
        }
    }
    std::hint::black_box(buf.get(n).copied().unwrap_or(0));
    t.elapsed().as_secs_f64() * 1e3
}

fn chrome_for(capture: &str) -> CalChrome {
    let fs = FeedScene::load(vis(capture).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

fn int(r: [f32; 4]) -> [i32; 4] { [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32] }

struct Ctx {
    data: DashboardData,
    seam: DashScene,
    table: StyleTable,
    /// the same capture with its owner keys re-rooted at `html[0]`, so a base-tier build resolves
    /// every owner key exactly instead of falling back to a class signature
    table_bal: StyleTable,
    chrome: CalChrome,
    z: Zone,
    buf: Vec<u8>,
}

fn reroot_styles(text: &str) -> StyleTable {
    let mut v: Value = serde_json::from_str(text).expect("styles json");
    let els = v.get_mut("elements").and_then(|e| e.as_array_mut()).expect("elements");
    let mut moved = 0usize;
    for rec in els.iter_mut() {
        if let Some(o) = rec.get_mut("owner")
            && let Some(s) = o.as_str()
            && let Some(rest) = s.strip_prefix("html.profile-lite[0]")
        {
            *o = Value::String(format!("html[0]{rest}"));
            moved += 1;
        }
    }
    println!("TIERREROOT moved={moved} owner keys");
    StyleTable::parse(&serde_json::to_string(&v).unwrap()).expect("re-rooted table")
}

impl Ctx {
    fn new() -> Ctx {
        let payload = json(&vis("payload/dash.json"));
        let data = data_from_payload(&payload);
        let seam = DashScene::from_payload(&payload);
        let path = vis("styles_1920x1080.json");
        let table = StyleTable::load(&path).expect("style table");
        let table_bal = reroot_styles(&std::fs::read_to_string(&path).expect("styles text"));
        let chrome = chrome_for("scenes/dash_1920x1080.json");
        Ctx { data, seam, table, table_bal, chrome, z: Zone::load_named("America/Chicago"), buf: vec![0u8; VP.0 as usize * VP.1 as usize * 4] }
    }

    fn profile(arm: &str) -> &'static str { if arm == "lite" { "lite" } else { "balanced" } }
    fn table<'a>(&'a self, arm: &str) -> &'a StyleTable { if arm == "bal" { &self.table_bal } else { &self.table } }

    /// build_dashboard for `profile`; returns (scene, build ms, missing-style count, boxes, runs)
    fn dash(&self, arm: &str, rp: &mut Replay) -> (Scene, f64, usize, usize, usize) {
        let clock = self.seam.clock(true);
        let t = Instant::now();
        let b = build_dashboard(&self.data, &self.seam, (VP.0 as f64, VP.1 as f64), Self::profile(arm), &clock, &self.z, &self.chrome, self.table(arm), rp);
        let dt = ms(t);
        (b.scene, dt, b.missing_style.len(), b.boxes, b.runs)
    }
}

/// Painted-area diagnostic: what the full paint actually covers (bbox area per item, top 6 owners).
fn diag(tag: &str, scene: &Scene) {
    let mut area = 0f64;
    let mut big: Vec<(f64, String)> = vec![];
    for it in &scene.items {
        let b = it.bbox;
        let a = ((b[2] - b[0]).max(0.0) * (b[3] - b[1]).max(0.0)) as f64;
        area += a;
        big.push((a, it.owner.clone().unwrap_or_else(|| "?".into())));
    }
    big.sort_by(|x, y| y.0.total_cmp(&x.0));
    println!("TIERDIAG {tag} items={} area_px={:.0} top6={:?}", scene.items.len(), area,
        big.iter().take(6).map(|(a, o)| format!("{a:.0}:{}", o.chars().rev().take(48).collect::<String>().chars().rev().collect::<String>())).collect::<Vec<_>>());
}

fn arm_order(round: usize, arms: &[&'static str]) -> Vec<&'static str> {
    if round % 2 == 0 { arms.to_vec() } else { arms.iter().rev().copied().collect() }
}


// ---------------------------------------------------------------- 0. RIG-ONLY attribution of a full paint
// `set_paint_stats(true)` costs a clock read per item, so these ms are NOT report numbers — they are
// the µs attribution map that says WHERE a tier's extra paint time goes.
#[test]
#[ignore = "TA4 rig attribution"]
fn tier_attrib() {
    let fdir = fonts();
    let mut rp = Replay::new(load_faces(&fdir));
    let cx = Ctx::new();
    for a in ARMS { let (s, _, _, _, _) = cx.dash(a, &mut rp); rp.paint(&s); }
    for arm in ARMS {
        let (scene, _, _, _, _) = cx.dash(arm, &mut rp);
        rp.paint(&scene);
        rp.paint(&scene);
        rp.clear_counts();
        rp.stats.clear();
        rp.set_paint_stats(true);
        let t = Instant::now();
        rp.paint(&scene);
        let wall = ms(t);
        rp.set_paint_stats(false);
        let c = rp.counts();
        let mut v: Vec<(&str, u64)> = rp.stats.iter().filter(|(k, _)| k.starts_with("us_")).map(|(k, v)| (*k, *v as u64)).collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        println!("TIERATTRIB {arm} wall_stats_on={wall:.1}ms counts kinds={:?} glyphs={} runs={} svg={} blits_fast={}",
            c.kinds, c.glyphs, c.run_hits + c.run_misses, c.svg, c.blits_fast);
        println!("TIERATTRIB {arm} us_top={:?}", v.iter().take(14).collect::<Vec<_>>());

        // the CONTROL panel over it: the tier's only paint difference there is the 55 px halo
        let regs = regions::detect_scene(&scene, &[]);
        let comp = overlay::compose(&scene, &regs, None, "", "", "", &[], None);
        let cs = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(arm), Fresh::default(), NOW, &mut rp).expect("console");
        let mut slot = OverlaySlot::new();
        slot.open(cs.overlay());
        let over = overlay::compose_over(&comp, &slot);
        rp.paint(&over);
        rp.paint(&over);
        rp.stats.clear();
        rp.set_paint_stats(true);
        let t = Instant::now();
        rp.paint(&over);
        let wall2 = ms(t);
        rp.set_paint_stats(false);
        let mut v2: Vec<(&str, u64)> = rp.stats.iter().filter(|(k, _)| k.starts_with("us_")).map(|(k, v)| (*k, *v as u64)).collect();
        v2.sort_by(|a, b| b.1.cmp(&a.1));
        println!("TIERATTRIB {arm} control wall_stats_on={wall2:.1}ms us_top={:?}", v2);
        let cached = rp.stats.get("blur_shadow_cached").copied().unwrap_or(0);
        let shadows: Vec<(&str, usize, usize, usize)> = rp.cache_usage().into_iter().filter(|(n, _, _, _)| n.contains("shadow")).collect();
        println!("TIERATTRIB {arm} control blur_shadow_cached={cached} shadow_cache={:?}", shadows);
    }
}

// ---------------------------------------------------------------- 1. dashboard full paint
#[test]
#[ignore = "TA4 tier cost bench"]
fn tier_dashboard() {
    let fdir = fonts();
    let mut rp = Replay::new(load_faces(&fdir));
    let cx = Ctx::new();
    // warm-up: one build+paint per arm so glyph caches are resident before anything is timed
    for a in ARMS {
        let (s, _, _, _, _) = cx.dash(a, &mut rp);
        rp.paint(&s);
        // which owner keys the arm's tier root leaves unresolved
        let clock = cx.seam.clock(true);
        let b = build_dashboard(&cx.data, &cx.seam, (VP.0 as f64, VP.1 as f64), Ctx::profile(a), &clock, &cx.z, &cx.chrome, cx.table(a), &mut rp);
        println!("TIERMISS {a} n={} first={:?}", b.missing_style.len(), b.missing_style.iter().take(4).collect::<Vec<_>>());
    }
    let r = rounds();
    for round in 0..r {
        for arm in arm_order(round, &ARMS) {
            let (scene, dt, missing, boxes, runs) = cx.dash(arm, &mut rp);
            let mut paints = vec![];
            for _ in 0..3 { let t = Instant::now(); rp.paint(&scene); paints.push(ms(t)); }
            let mut pa = paints.clone(); pa.sort_by(f64::total_cmp);
            println!("TIER bench=dash.build arm={arm} round={round} ms={dt:.2} items={} boxes={boxes} runs={runs} missing={missing}",
                scene.items.len());
            diag(&format!("dash.{arm}.r{round}"), &scene);
            println!("TIER bench=dash.paint arm={arm} round={round} ms={:.2} ms2={:.2} ms3={:.2}",
                paints[0], paints[1], paints[2]);
        }
    }
}

// ---------------------------------------------------------------- 2. Control: open / page switch / scroll step
fn tab_hits(s: &Session) -> Vec<(String, [f64; 4])> {
    s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| (h.tag.clone(), h.rect)).collect()).unwrap_or_default()
}
fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

#[test]
#[ignore = "TA4 tier cost bench"]
fn tier_control() {
    let fdir = fonts();
    let mut rp = Replay::new(load_faces(&fdir));
    let cx = Ctx::new();
    for a in ARMS {
        let (s, _, _, _, _) = cx.dash(a, &mut rp);
        rp.paint(&s);
        // control warm-up: the panel shadow's blur is cached per (style, size) — one open each
        let mut cs = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(a), Fresh::default(), NOW, &mut rp).expect("console");
        let mut slot = OverlaySlot::new();
        slot.open(cs.overlay());
        let regs = regions::detect_scene(&s, &[]);
        let comp = overlay::compose(&s, &regs, None, "", "", "", &[], None);
        rp.paint(&overlay::compose_over(&comp, &slot));
    }
    let r = rounds();
    for round in 0..r {
        for arm in arm_order(round, &ARMS) {
            let (dash, _, _, _, _) = cx.dash(arm, &mut rp);
            rp.paint(&dash);
            let regs = regions::detect_scene(&dash, &[]);

            // ---- open: console mount (its build) + the scrim/panel full-frame paint the loop pays
            let t = Instant::now();
            let mut s = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(arm), Fresh::default(), NOW, &mut rp).expect("console mounts");
            let open_build = ms(t);
            let mut slot = OverlaySlot::new();
            slot.open(s.overlay());
            let comp = overlay::compose(&dash, &regs, None, "", "", "", &[], None);
            let mut prev = overlay::compose_over(&comp, &slot);
            let mut paints = vec![];
            for _ in 0..3 { let t = Instant::now(); rp.paint(&prev); paints.push(ms(t)); }
            println!("TIER bench=ctl.open arm={arm} round={round} build_ms={open_build:.2} paint_ms={:.2} paint_ms2={:.2} paint_ms3={:.2} items={}",
                paints[0], paints[1], paints[2], prev.items.len());

            // ---- one page switch (tap a tab): console rebuild + compose + diff + repaint + present
            let tabs = tab_hits(&s);
            let (tag, rect) = tabs[(round + 1) % tabs.len()].clone();
            let (x, y) = centre(rect);
            let t = Instant::now();
            let _ = s.tap(x, y, NOW, &mut rp);
            let tap_build = ms(t);
            let mut tslot = OverlaySlot::new();
            tslot.open(s.overlay());
            let t = Instant::now();
            let next = overlay::compose_over(&comp, &tslot);
            let compose = ms(t);
            let t = Instant::now();
            let dmg = dashgo_kiosk::render::damage::diff_damage(&prev, &next);
            let diff = ms(t);
            let t = Instant::now();
            rp.repaint(&next, &dmg);
            let raster = ms(t);
            let pres = present(&rp.pm, &dmg, &mut cx_buf());
            let area: i64 = dmg.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum();
            println!("TIER bench=ctl.switch arm={arm} round={round} tab={tag} build_ms={tap_build:.2} compose_ms={compose:.2} diff_ms={diff:.2} raster_ms={raster:.2} present_ms={pres:.2} rects={} area={area}",
                dmg.len());
            prev = next;

            // ---- land on the page with the most overflow, then one scroll step through the loop path
            let mut best = (String::new(), 0.0f64);
            for (t2, r2) in tabs.iter() {
                let mut probe = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(arm), Fresh::default(), NOW, &mut rp).expect("console");
                let (px, py) = centre(*r2);
                probe.tap(px, py, NOW, &mut rp);
                let m = probe.control_build.as_ref().map(|b| b.max_scroll()).unwrap_or(0.0);
                if m > best.1 { best = (t2.clone(), m); }
            }
            let mut s2 = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(arm), Fresh::default(), NOW, &mut rp).expect("console");
            if let Some(rect) = tabs.iter().find(|(t2, _)| *t2 == best.0).map(|(_, r2)| *r2) {
                let (px, py) = centre(rect);
                s2.tap(px, py, NOW, &mut rp);
            }
            let mut sslot = OverlaySlot::new();
            sslot.open(s2.overlay());
            let mut sprev = overlay::compose_over(&comp, &sslot);
            rp.paint(&sprev);
            for i in 0..3 {
                let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
                let t = Instant::now();
                let moved = s2.scroll_by(dy, &mut rp);
                let build = ms(t);
                if !moved { println!("TIER bench=ctl.scroll arm={arm} round={round} step={i} (clamped)"); continue }
                let mut sl = OverlaySlot::new();
                sl.open(s2.overlay());
                let t = Instant::now();
                let nextv = overlay::compose_over(&comp, &sl);
                let compose = ms(t);
                let t = Instant::now();
                let dmg = dashgo_kiosk::render::damage::diff_damage(&sprev, &nextv);
                let diff = ms(t);
                let t = Instant::now();
                rp.repaint(&nextv, &dmg);
                let raster = ms(t);
                let pres = present(&rp.pm, &dmg, &mut cx_buf());
                println!("TIER bench=ctl.scroll arm={arm} round={round} step={i} page={} max={:.0} build_ms={build:.2} compose_ms={compose:.2} diff_ms={diff:.2} raster_ms={raster:.2} present_ms={pres:.2} rects={}",
                    best.0, best.1, dmg.len());
                sprev = nextv;
            }
        }
    }
}

fn cx_buf() -> Vec<u8> { vec![0u8; VP.0 as usize * VP.1 as usize * 4] }

// ---------------------------------------------------------------- 3. day popup open (List vs Timeline)
#[test]
#[ignore = "TA4 tier cost bench"]
fn tier_day_popup() {
    let fdir = fonts();
    let mut rp = Replay::new(load_faces(&fdir));
    let cx = Ctx::new();
    for a in ARMS { let (s, _, _, _, _) = cx.dash(a, &mut rp); rp.paint(&s); }
    let pay = json(&vis("payload/day.json"));
    let pin = pay["pin"].as_array().expect("pin");
    let today = dashgo_kiosk::visual::feed::pin_today(&cx.z, pin);
    let day = pay["day"].clone();
    let day_ms = cx.z.add_days_ms(today, day["d"].as_i64().unwrap_or(0));
    let evs: Vec<(i64, Option<i64>, bool)> = day["events"].as_array().expect("events").iter()
        .map(|e| (e["startMs"].as_i64().unwrap(), e["endMs"].as_i64(), e["allDay"].as_bool().unwrap_or(false))).collect();
    let model = dashgo_kiosk::layout::day_timeline::build_day_model(&cx.z, day_ms, &evs, VP.0 as f64, VP.1 as f64);
    let dt = DayText::of(&day, day_ms, &cx.z);
    for a in ARMS {
        let (base, _, _, _, _) = cx.dash(a, &mut rp);
        rp.paint(&base);
        let pop = build_popup_day(&model, &dt, cx.table(a), &base, &mut rp);
        for v in pop.views.iter() {
            let mut items = base.items.clone();
            items.extend(v.items.iter().cloned());
            rp.paint(&base.with_items(items));
        }
    }
    let r = rounds();
    for round in 0..r {
        for arm in arm_order(round, &ARMS) {
            let (base, _, _, _, _) = cx.dash(arm, &mut rp);
            rp.paint(&base);
            let t = Instant::now();
            let pop = build_popup_day(&model, &dt, cx.table(arm), &base, &mut rp);
            let build_ms = ms(t);
            let active = pop.views.get(pop.active).map(|v| v.view);
            println!("TIER bench=day.build arm={arm} round={round} ms={build_ms:.2} views={} active={active:?} items_active={}",
                pop.views.len(), pop.items.len());
            for (vi, v) in pop.views.iter().enumerate() {
                let mut items = base.items.clone();
                items.extend(v.items.iter().cloned());
                let sc = base.with_items(items);
                let t = Instant::now();
                rp.paint(&sc);
                let paint = ms(t);
                let tag = match v.view { DayView::Timeline => "timeline", DayView::List => "list" };
                println!("TIER bench=day.paint arm={arm} round={round} view={tag} idx={vi} initial={} ms={paint:.2} items={}",
                    vi == pop.active, sc.items.len());
                diag(&format!("day.{arm}.{tag}.r{round}"), &sc);
            }
        }
    }
}

// ---------------------------------------------------------------- 4. weather hourly popup: one scroll step
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut w = serde_json::Map::new();
    w.insert("time".into(), serde_json::json!(["2026-11-25"]));
    w.insert("weather_code".into(), serde_json::json!([61]));
    w.insert("temperature_2m_max".into(), serde_json::json!([44.6]));
    w.insert("temperature_2m_min".into(), serde_json::json!([31.2]));
    w.insert("apparent_temperature_max".into(), serde_json::json!([38.0]));
    w.insert("precipitation_probability_max".into(), serde_json::json!([60.0]));
    w.insert("precipitation_sum".into(), serde_json::json!([3.0]));
    w.insert("wind_speed_10m_max".into(), serde_json::json!([12.4]));
    w.insert("uv_index_max".into(), serde_json::json!([4.0]));
    w.insert("sunrise".into(), serde_json::json!(["2026-11-25T06:52"]));
    w.insert("sunset".into(), serde_json::json!(["2026-11-25T16:31"]));
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": w,
        "hourly": { "time": time, "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours] },
    });
    d
}

#[test]
#[ignore = "TA4 tier cost bench"]
fn tier_wx_scroll() {
    let fdir = fonts();
    let mut rp = Replay::new(load_faces(&fdir));
    let cx = Ctx::new();
    for a in ARMS { let (s, _, _, _, _) = cx.dash(a, &mut rp); rp.paint(&s); }
    let r = rounds();
    for round in 0..r {
        for arm in arm_order(round, &ARMS) {
            let (scene, _, _, _, _) = cx.dash(arm, &mut rp);
            let regs = regions::detect_scene(&scene, &[]);
            rp.paint(&scene);
            let wxd = wx_data(24);
            let mut slot = OverlaySlot::new();
            assert!(wxpop::open(&mut slot, &wxd, 0, &cx.z, Some(cx.table(arm)), &scene, &mut rp), "weather popup opens");
            // the `Show hourly` disclosure: the 2nd view is the expanded one
            let tog = dashgo_kiosk::scene_build::box_items(&scene.with_items(slot.active().unwrap().painted()))
                .into_iter().find(|(o, _)| o.ends_with("button.wxhourtoggle[0]")).map(|(_, r)| r).expect("the hourly disclosure paints");
            assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
            let comp = overlay::compose(&scene, &regs, None, "", "", "", &[], None);
            let mut prev = overlay::compose_over(&comp, &slot);
            rp.paint(&prev);
            for i in 0..8 {
                let dy = if i % 2 == 0 { 24.0 } else { -24.0 };
                let t = Instant::now();
                let moved = slot.scroll_by(dy);
                let build = ms(t);
                let t = Instant::now();
                let next = overlay::compose_over(&comp, &slot);
                let compose = ms(t);
                let t = Instant::now();
                let dmg = dashgo_kiosk::render::damage::diff_damage(&prev, &next);
                let diff = ms(t);
                let t = Instant::now();
                rp.repaint(&next, &dmg);
                let raster = ms(t);
                let pres = present(&rp.pm, &dmg, &mut cx_buf());
                println!("TIER bench=wx.step arm={arm} round={round} step={i} moved={moved} build_ms={build:.2} compose_ms={compose:.2} diff_ms={diff:.2} raster_ms={raster:.2} present_ms={pres:.2} rects={}",
                    dmg.len());
                prev = next;
            }
        }
    }
}

// ---------------------------------------------------------------- 5. COLD first open (the shadow/blur build)
// A fresh `Replay` per sample: every glyph raster, clip mask and the panel's 55 px halo blur is paid
// again, exactly like the first Control open after a kiosk restart. One sample per arm per round.
#[test]
#[ignore = "TA4 tier cost bench"]
fn tier_cold_open() {
    let fdir = fonts();
    let cx = Ctx::new();
    let r = rounds();
    for round in 0..r {
        for arm in arm_order(round, &ARMS) {
            let mut rp = Replay::new(load_faces(&fdir));
            // OT3-1: model a restart whose idle prewarm has already run (head-only line; the base
            // arm has no such API and simply skips it — unset there)
            let pre = std::time::Instant::now();
            if std::env::var("OT3_PREWARM").is_ok() {
                dashgo_kiosk::kiosk::warm::prewarm_control_halo(&mut rp, (VP.0 as f64, VP.1 as f64));
                println!("TIER prewarm_ms={:.1}", ms(pre));
            }
            let t = Instant::now();
            let (dash, _, _, _, _) = cx.dash(arm, &mut rp);
            let build = ms(t);
            let t = Instant::now();
            rp.paint(&dash);
            let first_paint = ms(t);
            let regs = regions::detect_scene(&dash, &[]);
            let comp = overlay::compose(&dash, &regs, None, "", "", "", &[], None);
            let t = Instant::now();
            let cs = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), Ctx::profile(arm), Fresh::default(), NOW, &mut rp).expect("console");
            let ctl_build = ms(t);
            let mut slot = OverlaySlot::new();
            slot.open(cs.overlay());
            let over = overlay::compose_over(&comp, &slot);
            let t = Instant::now();
            rp.paint(&over);
            let ctl_paint = ms(t);
            let t = Instant::now();
            rp.paint(&over);
            let ctl_paint2 = ms(t);
            println!("TIER bench=cold.open arm={arm} round={round} dash_build={build:.1} dash_first_paint={first_paint:.1} ctl_build={ctl_build:.2} ctl_paint_cold={ctl_paint:.2} ctl_paint_warm={ctl_paint2:.2}");
        }
    }
}
