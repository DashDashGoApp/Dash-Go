#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX4 — owner report on the dev device (2026-11-27): "In the weather scroll area, the offscreen svgs from
//! the initial load are the only visible svgs. If I scroll down, none of the days that scroll into
//! view have the weather svgs present."
//!
//! Cause: `scene_build::weather::build_wx14` emitted a row's `.ic` SVG only when the row was inside
//! the strip's INITIAL clip — a rule from before the F2a scroll layers, when a row out of the port
//! could never be shown. The layer now rasterizes the region's full content once and scrolls by
//! blitting (kiosk/layers.rs), so a row with no SVG item stays icon-less however far you scroll.
//! 1.5.26 renders every day's icon (`weather-icons.js:316`) and lets `#wx14{overflow-y:auto}` clip.
//!
//! Asserts at both viewports: (a) every `.wxday` row carries its `.ic` SVG item (RED on the base:
//! 5 of 16 rows at 1920x1080); (b) at least one icon sits below the strip's fold (non-vacuity);
//! (c) the strip port runs to the viewport bottom — the SVG painter does not clip (svg/img blits are
//! unclipped by design, `render/scene.rs` compute_bbox), so an off-port icon must also be
//! off-screen on the page frame, never painted under the strip.
mod geom_prefs_shared;
use dashgo_kiosk::kiosk::regions;

fn wxday_index(owner: &str) -> Option<String> {
    owner.split('>').find(|s| s.starts_with("div.wxday[")).map(str::to_string)
}

#[test]
fn every_forecast_row_carries_its_icon() {
    if !geom_prefs_shared::gated() { return; }
    for wh in ["1920x1080", "1024x600"] {
        let c = geom_prefs_shared::ctx(wh);
        let sc = geom_prefs_shared::build(&c, |_| {});
        let in_strip = |o: &str| o.contains("div#wx14[1]>");
        let mut rows: Vec<String> = sc.items.iter().filter_map(|it| it.owner.as_deref())
            .filter(|o| in_strip(o) && o.rsplit('>').next().unwrap_or("").starts_with("div.wxday[")).filter_map(wxday_index).collect();
        rows.sort(); rows.dedup();
        let mut icons: Vec<String> = sc.items.iter().filter(|it| it.svg_src().is_some()).filter_map(|it| it.owner.as_deref())
            .filter(|o| in_strip(o)).filter_map(wxday_index).collect();
        icons.sort(); icons.dedup();
        println!("{wh}: {} rows, {} with an icon", rows.len(), icons.len());
        assert!(rows.len() >= 14, "{wh}: the strip carries its days ({})", rows.len());
        assert_eq!(icons, rows, "{wh}: every forecast row must carry its `.ic` SVG, including rows below the initial fold");
        let regs = regions::detect_scene(&sc, &[]);
        let g = regs.iter().find(|r| r.name == "wx14").expect("wx14 region");
        let port_bottom = g.rect[1] as f64 + g.scroller.viewport_h();
        let below = sc.items.iter().filter(|it| it.svg_src().is_some() && it.owner.as_deref().is_some_and(in_strip))
            .filter(|it| it.bbox[1] as f64 >= port_bottom).count();
        println!("{wh}: wx14 port {:?} bottom {port_bottom:.1}, viewport h {}, {below} icons below the fold", g.rect, c.vp.1);
        assert!(below > 0, "{wh}: the fixture must put at least one icon below the strip's fold (non-vacuity)");
        assert!(port_bottom >= c.vp.1 - 1.0, "{wh}: the strip port ends at {port_bottom:.1}, above the viewport bottom {} — an off-port icon would paint on the page", c.vp.1);
    }
}
