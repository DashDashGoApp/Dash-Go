#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX22 — the pixel-equality gate for "damage only what the recompose changed".
//!
//! The frame loop used to answer every surface stamp change (a scroll step of `#popbody`, a
//! Dashboard Control page switch / drag step, an open/close) with a WHOLE-FRAME damage. FX22
//! replaces that with `diff_damage(previous presented scene, new)` — the renderer's own damage
//! oracle. Its contract is byte identity:
//!
//!   full(old) -> repaint(new, diff_damage(old, new))  ==  full(new)
//!
//! These gates hold it on the two surfaces the owner reported as slow:
//! 1. the weather day popup's expanded `Show hourly` list, scrolled through its whole range and
//!    back (the frame after each step is compared byte for byte with a fresh full paint);
//! 2. the Dashboard Control console: a page switch, then the page scrolled through its range.
//!
//! Plus the COST regression: a scroll step's damage must never be the whole frame, and must stay
//! inside the port the surface scrolls (`#popbody`, the console's page port) — that is the
//! property that keeps the device from repainting 1920x1080 per move event.
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::overlay::{self, OverlaySlot};
use dashgo_kiosk::kiosk::wxpop;
use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (u32, u32) = (1920, 1080);
const NOW: i64 = 1_797_000_000_000;

fn fonts() -> Option<String> { std::env::var("DASHGO_KIOSK_FONTS").ok() }

fn capture(name: &str) -> Scene {
    let p = format!("{}/fixtures/visual/scenes/{name}.json", env!("CARGO_MANIFEST_DIR"));
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(p).expect("capture")).expect("json");
    Scene::from_json(&raw)
}

fn table() -> StyleTable {
    let p = format!("{}/fixtures/visual/styles_1920x1080.json", env!("CARGO_MANIFEST_DIR"));
    StyleTable::load(std::path::Path::new(&p)).expect("S2 style table")
}

/// One forecast day with `hours` hourly rows — the owner's `Show hourly` list.
fn wx_data(hours: usize) -> DashboardData {
    let time: Vec<String> = (0..hours).map(|h| format!("2026-11-25T{:02}:00", h % 24)).collect();
    let mut d = DashboardData::default();
    d.settings.raw = serde_json::json!({ "timezone": "America/Chicago" });
    d.weather.raw = serde_json::json!({
        "daily": {
            "time": ["2026-11-25"], "weather_code": [61], "temperature_2m_max": [44.6],
            "temperature_2m_min": [31.2], "apparent_temperature_max": [38.0],
            "precipitation_probability_max": [60.0], "precipitation_sum": [3.0],
            "wind_speed_10m_max": [12.4], "uv_index_max": [4.0],
            "sunrise": ["2026-11-25T06:52"], "sunset": ["2026-11-25T16:31"],
        },
        "hourly": {
            "time": time, "weather_code": vec![61; hours],
            "temperature_2m": (0..hours).map(|h| 40.0 + (h % 9) as f64).collect::<Vec<f64>>(),
            "precipitation_probability": vec![35.0; hours],
        },
    });
    d
}

fn box_of(sc: &Scene, suffix: &str) -> Option<[f32; 4]> {
    dashgo_kiosk::scene_build::box_items(sc).into_iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| r)
}

fn int(r: [f32; 4]) -> [i32; 4] {
    [r[0].floor() as i32, r[1].floor() as i32, r[2].ceil() as i32, r[3].ceil() as i32]
}

fn area(rects: &[[i32; 4]]) -> i64 {
    rects.iter().map(|r| (r[2] - r[0]).max(0) as i64 * (r[3] - r[1]).max(0) as i64).sum()
}

/// The presented frame with the open console folded over the base (what the loop composes).
fn folded(base: &Scene, s: &Session) -> Scene {
    let mut sl = OverlaySlot::new();
    sl.open(s.overlay());
    overlay::compose_over(&overlay::compose(base, &[], None, "", "", "", &[], None), &sl)
}

/// Paint `new` FULL into a warm reference replay and compare every byte with `frame`.
fn assert_same_as_full(frame: &tiny_skia::Pixmap, new: &Scene, refr: &mut Replay, what: &str) {
    refr.paint(new);
    if let Some((i, (a, b))) = frame.data().iter().zip(refr.pm.data()).enumerate().find(|(_, (a, b))| a != b) {
        panic!("{what}: byte {i} differs (frame {a} vs full paint {b})");
    }
}

#[test]
fn the_hourly_popup_scroll_repaints_only_what_changed_and_paints_the_same_bytes() {
    let Some(dir) = fonts() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only gate)"); return };
    let mut rp = Replay::new(load_faces(&dir));
    let mut refr = Replay::new(load_faces(&dir));
    let base = capture("dash_1920x1080");
    let tb = table();
    let z = Zone::load_named("America/Chicago");
    let mut slot = OverlaySlot::new();
    assert!(wxpop::open(&mut slot, &wx_data(24), 0, &z, Some(&tb), &base, &mut rp), "the weather popup opened");
    let tog = box_of(&base.with_items(slot.active().unwrap().painted()), "button.wxhourtoggle[0]").expect("disclosure");
    assert!(overlay::on_tap(&mut slot, (tog[0] + tog[2] / 2.0) as f64, (tog[1] + tog[3] / 2.0) as f64));
    assert_eq!(slot.active().and_then(|o| o.active_view()), Some(1), "the expanded hourly view is up");
    // `ScrollBox::body` is `[x, y, w, h]` (a client box), not a rect: make it a rect for damage.
    let b = slot.active().and_then(|o| o.scroll()).expect("body port").body;
    let body = int([b[0], b[1], b[0] + b[2], b[1] + b[3]]);
    let max = slot.active().and_then(|o| o.scroll()).map(|s| s.max()).unwrap_or(0.0);
    assert!(max > 100.0, "the expanded day overflows its port (max {max})");

    let mut cur = overlay::compose_over(&base, &slot);
    rp.paint(&cur);
    let mut steps = 0;
    let mut worst = 0i64;
    // Walk the whole range and back: a step at either clamp is the case a "port rect" shortcut
    // would still get right but a stale-bbox diff would not.
    let mut plan: Vec<f32> = (0..=((max / 12.0) as i32)).map(|i| 12.0 * (1 + i) as f32).collect();
    plan.extend((0..=((max / 12.0) as i32)).map(|i| -(12.0 * (1 + i) as f32)));
    for d in plan {
        if !slot.scroll_by(d) { continue }
        let next = overlay::compose_over(&base, &slot);
        let dmg = diff_damage(&cur, &next);
        assert!(!dmg.is_empty(), "a scroll step changes pixels, so the diff must not be empty");
        let full = [0, 0, VP.0 as i32, VP.1 as i32];
        assert!(!dmg.iter().any(|r| *r == full), "a body scroll must never damage the whole frame: {dmg:?}");
        worst = worst.max(area(&dmg));
        rp.repaint(&next, &dmg);
        assert_same_as_full(&rp.pm, &next, &mut refr, "hourly scroll");
        // COST regression: a body scroll repaints AT MOST its port (never the frame). The port is
        // 51 % of this frame, so this line is what separates "one port" from "the page"; the 20 %
        // slack is the bbox reach a BUILT item keeps (a box its shadow, a run its face's overshoot),
        // which a step diffed against the unscrolled build still carries.
        let port_area = (body[2] - body[0]) as i64 * (body[3] - body[1]) as i64;
        assert!(area(&dmg) <= port_area * 12 / 10,
            "a scroll step must stay inside its port ({} px vs port {} px)", area(&dmg), port_area);
        cur = next;
        steps += 1;
    }
    assert!(steps >= 8, "the walk exercised the range ({steps} steps)");
    println!("FX22 hourly: {steps} steps, worst damage {} px ({:.1}% of the frame)",
        worst, 100.0 * worst as f64 / (VP.0 * VP.1) as f64);
}

#[test]
fn a_control_page_switch_and_drag_scroll_repaint_only_what_changed() {
    let Some(dir) = fonts() else { eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only gate)"); return };
    let mut rp = Replay::new(load_faces(&dir));
    let mut refr = Replay::new(load_faces(&dir));
    let base = capture("dash_1920x1080");
    let mut s = Session::open_control_at("dashboard-control", Some(1), (VP.0 as f64, VP.1 as f64), "full", Fresh::default(), NOW, &mut rp)
        .expect("the console mounts");
    let full = [0, 0, VP.0 as i32, VP.1 as i32];
    let mut cur = folded(&base, &s);
    rp.paint(&cur);

    // (a) a PAGE SWITCH: the tab press rebuilds the console. The damage must be the console's own
    // region — never the frame — and the bytes must match a full paint.
    let tabs: Vec<[f64; 4]> = s.control_build.as_ref().map(|b| b.hits.iter().filter(|h| h.tag.starts_with("tab:")).map(|h| h.rect).collect()).unwrap_or_default();
    let mut switched = 0;
    for r in tabs {
        let _ = s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, &mut rp);
        let next = folded(&base, &s);
        let dmg = diff_damage(&cur, &next);
        if dmg.is_empty() { continue }
        assert!(!dmg.iter().any(|x| *x == full), "a page switch must not damage the whole frame: {dmg:?}");
        rp.repaint(&next, &dmg);
        assert_same_as_full(&rp.pm, &next, &mut refr, "control page switch");
        cur = next;
        switched += 1;
    }
    assert!(switched >= 2, "the console has pages to switch ({switched})");

    // (b) the console's page port drag-scroll: only the page's rows move; the rail is fixed chrome
    // (`layout.css:62-78`), so its pixels must be untouched by the damage.
    let page = s.control_build.as_ref().map(|b| int([b.page[0] as f32, b.page[1] as f32, (b.page[0] + b.page[2]) as f32, (b.page[1] + b.page[3]) as f32])).expect("page port");
    let rail = [(page[0] + 2).max(0), (page[1] - 26).max(0), page[2] - 2, (page[1] - 2).max(0)];
    let mut moved = 0;
    for i in 0..24 {
        let d = if i % 2 == 0 { 24.0 } else { -24.0 };
        if !s.scroll_by(d, &mut rp) { continue }
        let next = folded(&base, &s);
        let dmg = diff_damage(&cur, &next);
        assert!(!dmg.is_empty(), "a drag step changes the page");
        assert!(!dmg.iter().any(|x| *x == full), "a drag step must not damage the whole frame: {dmg:?}");
        for r in &dmg {
            assert!(r[3] <= rail[1] || r[1] >= rail[3] || r[0] >= rail[2] || r[2] <= rail[0],
                "the fixed rail must be outside a page-scroll damage rect: {r:?} vs rail {rail:?}");
        }
        rp.repaint(&next, &dmg);
        assert_same_as_full(&rp.pm, &next, &mut refr, "control drag");
        cur = next;
        moved += 1;
    }
    assert!(moved >= 8, "the page drag-scrolled ({moved} steps)");
    println!("FX22 control: {switched} page switches, {moved} drag steps, page port {page:?}");
}
