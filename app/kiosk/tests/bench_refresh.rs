#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! G2 bench — what a data refresh costs: the whole-page rebuild (scene + both scroll layers)
//! against the section refresh (`DashboardBuilder::refresh` + `layers::rebuild_partial` on the
//! dirty regions only), for a no-change, weather-only and one-event arrival.
//!
//! `#[ignore]`d: `DASHGO_KIOSK_FONTS=<dir> cargo test --release --test bench_refresh -- --ignored
//! --nocapture` (on the dev device: the aarch64-musl test binary with `DASHGO_KIOSK_ROOT=<crate copy>`).
//! Synthetic fixtures only (`fixtures/visual/payload/dash.json` + synthetic mutations).
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::data::model::CalendarEvent;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::layers;
use dashgo_kiosk::kiosk::regions;
use dashgo_kiosk::kiosk::scene::seam_from;
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, sections::DashboardBuilder};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{Value, json};

const EPOCH: i64 = 1_765_000_000_000;

fn vis(rel: &str) -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string())).join("fixtures/visual").join(rel)
}

fn chrome_for(label: &str) -> CalChrome {
    let fs = FeedScene::load(vis(&format!("scenes/dash_{label}.json")).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }
}

fn wx_bump(d: &mut DashboardData, k: f64) {
    let mut raw = if d.weather.raw.is_null() { json!({}) } else { d.weather.raw.clone() };
    let t = raw["daily"]["temperature_2m_max"][0].as_f64().unwrap_or(20.0);
    raw["daily"]["temperature_2m_max"][0] = json!(t + k);
    d.weather.raw = raw;
}

/// FX31c: a humidity-only arrival — the `.sub` run's text changes, the column's boxes cannot.
fn hum_bump(d: &mut DashboardData, v: f64) {
    let mut raw = if d.weather.raw.is_null() { json!({}) } else { d.weather.raw.clone() };
    raw["current"]["relative_humidity_2m"] = json!(v);
    d.weather.raw = raw;
}

fn add_event(d: &mut DashboardData, i: usize) {
    d.events.events.push(CalendarEvent {
        id: format!("bench-{i}"), title: format!("Bench synthetic {i}"), desc: String::new(), location: String::new(),
        start_ms: EPOCH + i as i64 * 60_000, end_ms: Some(EPOCH + 3_600_000), all_day: false, uid: format!("bench-{i}"),
        app_owner: String::new(), cal_name: "synthetic".into(), cal_color: "#888888".into(), cal_owner: String::new(),
        raw: Value::Null,
    });
}

fn stats(v: &mut [f64]) -> String {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let q = |p: f64| v[((v.len() as f64 - 1.0) * p).round() as usize];
    format!("p50 {:7.2}  p95 {:7.2}  max {:7.2} ms", q(0.5), q(0.95), v[v.len() - 1])
}

#[test]
#[ignore]
fn refresh_cost_full_vs_sections() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let n: usize = std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).unwrap()).unwrap();
    for (label, vp) in [("1920x1080", (1920.0, 1080.0)), ("1024x600", (1024.0, 600.0))] {
        let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
        let chrome = chrome_for(label);
        let profile = table.profile.clone();
        let mut rp = Replay::new(load_faces(&fonts));
        let base = data_from_payload(&payload);
        // Full path: build_dashboard + all scroll layers (what S5b/F2a did on every refresh).
        // FX31b: timed twice — once with the per-cell cache's store path live (a whole-page build
        // uses a throwaway cache, so it only ever pays the store) and once with it switched off:
        // the cold build must be inside the ±5 % budget.
        let mut full = Vec::new();
        for i in 0..n {
            let mut d = base.clone();
            wx_bump(&mut d, i as f64);
            let seam = seam_from(&d, &z, EPOCH);
            let clock = seam.clock(d.settings.clock24);
            let t = Instant::now();
            let sc = build_dashboard(&d, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp).scene;
            let regs = regions::detect_scene(&sc, &[]);
            let l = layers::build(&sc, &regs, &mut rp);
            full.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(l);
        }
        // Section path: one boot build per ARM (each kind of arrival is timed against its own
        // builder), from the SAME baseline data. One arm's mutation must never ride into another
        // arm's timing (the old shared loop accumulated every `add_event` into all later arms).
        let (mut none, mut wx, mut ev) = (Vec::new(), Vec::new(), Vec::new());
        for (kind, out) in [(0usize, &mut none), (1, &mut wx), (2, &mut ev)] {
            let mut inc = DashboardBuilder::new();
            let seam = seam_from(&base, &z, EPOCH);
            let clock = seam.clock(base.settings.clock24);
            let boot = inc.build(&base, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp).scene;
            let mut regs = regions::detect_scene(&boot, &[]);
            let mut lyr = layers::build(&boot, &regs, &mut rp);
            for i in 0..n {
                let mut d = base.clone();
                match kind { 1 => wx_bump(&mut d, 1.0 + i as f64), 2 => add_event(&mut d, i), _ => {} }
                let seam = seam_from(&d, &z, EPOCH);
                let clock = seam.clock(d.settings.clock24);
                let t = Instant::now();
                let (b, dirty) = inc.refresh(&d, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp);
                if !dirty.is_empty() {
                    let names: Vec<&str> = dirty.iter().map(|(n, _)| *n).collect();
                    regs = regions::detect_scene(&b.scene, &regs);
                    let flags: Vec<bool> = regs.iter().map(|g| names.contains(&g.name)).collect();
                    lyr = layers::rebuild_partial(&b.scene, &regs, lyr, &flags, &mut rp);
                }
                out.push(t.elapsed().as_secs_f64() * 1e3);
                std::hint::black_box(&lyr);
            }
        }
        println!("BENCH {label} full rebuild+layers : {}", stats(&mut full));
        dashgo_kiosk::scene_build::calcell::set_enabled(false);
        let mut full_off = Vec::new();
        for i in 0..n {
            let mut d = base.clone();
            wx_bump(&mut d, i as f64);
            let seam = seam_from(&d, &z, EPOCH);
            let clock = seam.clock(d.settings.clock24);
            let t = Instant::now();
            let sc = build_dashboard(&d, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp).scene;
            let regs = regions::detect_scene(&sc, &[]);
            let l = layers::build(&sc, &regs, &mut rp);
            full_off.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(l);
        }
        dashgo_kiosk::scene_build::calcell::set_enabled(true);
        println!("BENCH {label} full rebuild, cache off: {}", stats(&mut full_off));
        println!("BENCH {label} refresh no-change   : {}", stats(&mut none));
        println!("BENCH {label} refresh weather-only: {}", stats(&mut wx));
        println!("BENCH {label} refresh one event   : {}", stats(&mut ev));
    }
}

/// What the every-minute [clock,chrome] refresh actually rebuilds, and where its time goes.
///
/// Three arms against ONE builder per arm (each arm boots its own, so no arm's dirty state rides
/// into another): `no-change` (nothing moved: fingerprints + splice only), `minute` (the wall
/// clock advanced 60 s — the live device's `dirty=[clock,chrome]` refresh), and `wx+minute` (a
/// weather arrival on the minute: the `dirty=[calendar,clock,weather,chrome]` rotation pass).
/// `sidebar_geom` is then timed standalone with the identical `SideIn` so the shared geometry
/// pass — run because the clock section is dirty — is attributed instead of inferred.
#[test]
#[ignore]
fn refresh_minute_tick_stages() {
    use dashgo_kiosk::data::caltype::CalType;
    use dashgo_kiosk::data::geomtype::GeomType;
    use dashgo_kiosk::data::typography::{ClockType, WxType};
    use dashgo_kiosk::scene_build::icons::Style as IconStyle;
    use dashgo_kiosk::scene_build::sidebar::{sidebar_geom, SideIn};
    use dashgo_kiosk::visual::feed::pin_today;

    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let n: usize = std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(10);
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).unwrap()).unwrap();
    for (label, vp) in [("1920x1080", (1920.0, 1080.0)), ("1024x600", (1024.0, 600.0))] {
        let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
        let chrome = chrome_for(label);
        let profile = table.profile.clone();
        let mut rp = Replay::new(load_faces(&fonts));
        let base = data_from_payload(&payload);
        let boot_seam = seam_from(&base, &z, EPOCH);
        let boot_clock = boot_seam.clock(base.settings.clock24);

        // --- the builder's own decode: what each section holds, and what a refresh rebuilds ----
        let mut inc = DashboardBuilder::new();
        let boot = inc.build(&base, &boot_seam, vp, &profile, &boot_clock, &z, &chrome, &table, &mut rp);
        println!("PROF {label} boot items={} sections={:?}", boot.scene.items.len(), inc.section_counts());
        let run_arm = |inc: &mut DashboardBuilder, rp: &mut Replay, name: &str, mutate: &dyn Fn(usize) -> (DashboardData, i64)| {
            let mut v = Vec::new();
            for i in 0..n {
                let (d, ep) = mutate(i);
                let seam = seam_from(&d, &z, ep);
                let clock = seam.clock(d.settings.clock24);
                let t = Instant::now();
                let (b, dirty) = inc.refresh(&d, &seam, vp, &profile, &clock, &z, &chrome, &table, rp);
                v.push(t.elapsed().as_secs_f64() * 1e3);
                if i == 0 {
                    let names: Vec<&str> = dirty.iter().map(|(x, _)| *x).collect();
                    println!("PROF {label} {name} dirty=[{}] items={} sections={:?}", names.join(","), b.scene.items.len(), inc.section_counts());
                }
            }
            println!("PROF {label} {name:11}: {}", stats(&mut v));
            v
        };
        let same = run_arm(&mut inc, &mut rp, "no-change", &|_| (base.clone(), EPOCH));
        let tick = run_arm(&mut inc, &mut rp, "minute", &|i| (base.clone(), EPOCH + (i as i64 + 1) * 60_000));
        let wx_tick = run_arm(&mut inc, &mut rp, "wx+minute", &|i| {
            let mut d = base.clone();
            wx_bump(&mut d, 1.0 + i as f64);
            (d, EPOCH + (i as i64 + 91) * 60_000)
        });
        // The shared sidebar geometry pass on its own — same inputs the minute refresh hands it.
        let seam_t = seam_from(&base, &z, EPOCH + 60_000);
        let clock_t = seam_t.clock(base.settings.clock24);
        let empty = Value::Null;
        let wx = if base.weather.raw.is_null() { payload.get("wx").unwrap_or(&empty) } else { &base.weather.raw };
        let aqi = if base.aqi.raw.is_null() { payload.get("aqi").unwrap_or(&empty) } else { &base.aqi.raw };
        let events: Vec<Value> = seam_t.payload["events"].as_array().cloned().unwrap_or_default();
        let today = pin_today(&z, seam_t.payload["pin"].as_array().map(|v| v.as_slice()).unwrap_or(&[]));
        let day = seam_t.pinned_day();
        let inp = SideIn {
            pinned_day: &day, events: &events, wx, aqi, clock: &clock_t,
            ct: ClockType::from_settings(&base.settings), wt: WxType::from_settings(&base.settings),
            cal: CalType::from_settings(&base.settings), geom: GeomType::from_settings(&base.settings),
            icon_style: IconStyle::parse(base.settings.weather_icon_style()),
            show_uv: base.settings.show_uv, show_aqi: base.settings.show_aqi, profile: &profile,
        };
        let app = "html[0]>body[0]>div#app[4]".to_string();
        // FX26g: the weather ART renders once per pass (sections.rs), and sidebar_geom now
        // CONSUMES that tree — the bench hoists it out of the loop for the same reason.
        let wx_tree = dashgo_kiosk::scene_build::sections_wx::weathered(&inp);
        let mut geo = Vec::new();
        for _ in 0..n {
            let t = Instant::now();
            let g = sidebar_geom(vp.0, vp.1, &z, today, &inp, wx_tree.clone(), &app, &mut rp);
            geo.push(t.elapsed().as_secs_f64() * 1e3);
            std::hint::black_box(&g);
        }
        println!("PROF {label} sidebar_geom: {}", stats(&mut geo));
        std::hint::black_box((&same, &tick, &wx_tick, &geo));
    }
}

/// FX31b probe: the every-minute `[clock,chrome]` refresh, the weather+minute pass
/// (`dirty=[calendar,clock,weather,chrome]`) and the DAY-rotation pass (a pinned-day advance,
/// `dirty=[calendar,clock,agenda,weather,chrome]` — the set the live device logs), each on its own
/// builder, with the per-stage split `calprof` records and the cell cache's hit count. The stages
/// are per pass: `plan` (build_calendar_plan + decorate_plan_with_wx + the uid index), `clamp`
/// (chip_clamp per candidate + cal_fit), `decor`, `emit` (row/cell/chip items, of which `style` is
/// the owner-key lookups), `bars`, `tail` (fade/snapback/lane).
#[test]
#[ignore]
fn refresh_minute_tick_only() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let n: usize = std::env::var("DASHGO_KIOSK_BENCH_N").ok().and_then(|s| s.parse().ok()).unwrap_or(8);
    // FX31c: the plan cache's own A/B (same binary, separate run — the arms above are unaffected).
    if std::env::var("DASHGO_FX31C_NOPLAN").is_ok() {
        dashgo_kiosk::layout::calendar::cal_plan::set_plan_cache_enabled(false);
    }
    let z = Zone::load_named("America/Chicago");
    let payload = serde_json::from_slice::<Value>(&std::fs::read(vis("payload/dash.json")).unwrap()).unwrap();
    for (label, vp) in [("1920x1080", (1920.0, 1080.0)), ("1024x600", (1024.0, 600.0))] {
        let table = StyleTable::load(&vis(&format!("styles_{label}.json"))).expect("style table");
        let chrome = chrome_for(label);
        let profile = table.profile.clone();
        let mut rp = Replay::new(load_faces(&fonts));
        let base = data_from_payload(&payload);
        let boot_seam = seam_from(&base, &z, EPOCH);
        let boot_clock = boot_seam.clock(base.settings.clock24);
        let mut inc = DashboardBuilder::new();
        let boot = inc.build(&base, &boot_seam, vp, &profile, &boot_clock, &z, &chrome, &table, &mut rp);
        println!("PROF {label} boot items={}", boot.scene.items.len());
        // kind: 0 = minute only, 1 = weather arrival on the minute, 2 = day rotation each pass.
        let mut arm = |inc: &mut DashboardBuilder, rp: &mut Replay, name: &str, kind: u8| {
            use dashgo_kiosk::scene_build::calprof::{self, Stages};
            let mut v = Vec::new();
            let mut acc = Stages::default();
            for i in 0..n {
                let mut d = base.clone();
                let ep = match kind {
                    1 => { wx_bump(&mut d, 1.0 + i as f64); EPOCH + (i as i64 + 1) * 60_000 }
                    2 => EPOCH + (i as i64 + 1) * 86_400_000,
                    // FX31c: a humidity-only arrival — PAINTED text, same digit count, no box.
                    3 => { hum_bump(&mut d, 58.0 + i as f64); EPOCH + (i as i64 + 1) * 60_000 }
                    _ => EPOCH + (i as i64 + 1) * 60_000,
                };
                let seam = seam_from(&d, &z, ep);
                let clock = seam.clock(d.settings.clock24);
                let t = Instant::now();
                let (_b, dirty) = inc.refresh(&d, &seam, vp, &profile, &clock, &z, &chrome, &table, rp);
                v.push(t.elapsed().as_secs_f64() * 1e3);
                let s = calprof::take();
                acc.plan += s.plan; acc.clamp += s.clamp; acc.decor += s.decor; acc.emit += s.emit;
                acc.style += s.style; acc.bars += s.bars; acc.finish += s.finish;
                acc.style_calls += s.style_calls; acc.cells += s.cells; acc.cells_hit += s.cells_hit;
                if i == 0 { println!("PROF {label} {name} dirty=[{}]", dirty.iter().map(|(x, _)| *x).collect::<Vec<_>>().join(",")); }
            }
            let per = |x: u64| x as f64 / 1e6 / n as f64;
            println!("PROF {label} {name}: {}", stats(&mut v));
            println!("PROF {label} {name} stages ms/pass: plan {:6.2} clamp {:6.2} decor {:5.2} emit {:6.2} (style {:5.2} in {:5.0} lookups) bars {:5.2} tail {:5.2} | cells {:5.2}% served ({:.0}/{:.0} per pass, {} kept)",
                per(acc.plan), per(acc.clamp), per(acc.decor), per(acc.emit), per(acc.style),
                acc.style_calls as f64 / n as f64, per(acc.bars), per(acc.finish),
                100.0 * acc.cells_hit as f64 / acc.cells.max(1) as f64, acc.cells_hit as f64 / n as f64, acc.cells as f64 / n as f64, inc.cell_cache_len());
        };
        // A/B in ONE process: the same builder, the same data, the same order — once with the
        // per-cell cache serving (shipped) and once with it switched off (the base path).
        // `DASHGO_AB_REVERSE=1` runs the disabled pass FIRST: the only way to tell an A/B delta from
        // thermal drift on the kiosk board.
        let order: [(&str, bool); 2] = if std::env::var("DASHGO_AB_REVERSE").is_ok() {
            [("base", false), ("cache", true)]
        } else {
            [("cache", true), ("base", false)]
        };
        for (tag, on) in order {
            dashgo_kiosk::scene_build::calcell::set_enabled(on);
            arm(&mut inc, &mut rp, &format!("{tag} minute"), 0);
            arm(&mut inc, &mut rp, &format!("{tag} wx+minute"), 1);
            arm(&mut inc, &mut rp, &format!("{tag} day-rotation"), 2);
        }
        dashgo_kiosk::scene_build::calcell::set_enabled(true);
        // FX31c: the geometry projection's own A/B — the SAME arms with the sidebar geometry memo's
        // key back on FX31b's (the whole weather section signature) and the cell cache shipped on.
        // `DASHGO_FX31C_NOGEO=1` runs the shipped side FIRST (thermal-drift control, like AB_REVERSE).
        let geo_order: [(&str, bool); 2] = if std::env::var("DASHGO_FX31C_NOGEO").is_ok() {
            [("proj-off", false), ("proj-on", true)]
        } else {
            [("proj-on", true), ("proj-off", false)]
        };
        for (tag, on) in geo_order {
            dashgo_kiosk::scene_build::geowx::set_enabled(on);
            arm(&mut inc, &mut rp, &format!("{tag} minute"), 0);
            arm(&mut inc, &mut rp, &format!("{tag} wx+minute"), 1);
            arm(&mut inc, &mut rp, &format!("{tag} day-rotation"), 2);
            arm(&mut inc, &mut rp, &format!("{tag} humidity"), 3);
        }
        dashgo_kiosk::scene_build::geowx::set_enabled(true);
        std::hint::black_box(&boot);
    }
}
