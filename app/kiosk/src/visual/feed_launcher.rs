//! V4 feed — the app launcher grid (crop 6a) on the launcher scenes. The OSK surface
//! (crop 6b) moved to `super::feed_osk` once C9 ported the keyboard key geometry.
//!
//! Launcher: `layout::launcher::layout_launcher(w,h)` (C1, the exact-LU port proven against
//! six WebKit captures). scrim/panel/close/tiles all paint rect items in the scene, so all
//! four classes join directly. The grid/status/head boxes paint nothing (transparent) — the
//! C1 gate checks them structurally; the feed leaves them at their WebKit positions.
//!
use super::feed::*;
use crate::layout::launcher::layout_launcher;
use serde_json::Value;

pub fn feed_launcher(scene: &Scene) -> SurfaceFeed {
    let (w, h) = scene.viewport();
    let g = layout_launcher(w as i64, h as i64);
    let body = scene.body();
    let scrim_p = scene.kid(&body, "div", &["app-launcher", "show"], Some("applauncher")).expect("#applauncher");
    let panel_p = scene.kid(&scrim_p, "section", &["app-launcher-panel"], None).expect("panel");
    let mut boxes = Vec::new();
    let rl = |r: crate::layout::launcher::RectL| [r.x as f64 / 64.0, r.y as f64 / 64.0, r.w as f64 / 64.0, r.h as f64 / 64.0];
    let close_p = scene.find_desc(&panel_p, "button", &["app-launcher-close"], Some("applauncherclose")).expect("close");
    for (p, r, class) in [(scrim_p.clone(), g.scrim, "launcher-scrim"), (panel_p.clone(), g.panel, "launcher-panel"), (close_p, g.close, "launcher-close")] {
        if scene.rect_at(&p).is_some() {
            boxes.push(FeedBox { owner: p, class, old: None, new: rl(r) });
        }
    }
    let grid_p = scene.kid(&panel_p, "div", &[], Some("applaunchergrid")).expect("#applaunchergrid");
    let tiles = scene.kids_by(&grid_p, "button", &["app-launcher-tile"], None);
    for (i, p) in tiles.iter().enumerate() {
        let Some(r) = g.tiles.get(i) else { break };
        if scene.rect_at(p).is_some() {
            boxes.push(FeedBox { owner: p.clone(), class: "launcher-tile", old: None, new: rl(*r) });
        }
    }
    SurfaceFeed {
        surface: "launcher",
        boxes,
        left_out: vec![
            (".app-launcher-head / .app-launcher-grid / #applauncherstatus", "paint nothing (transparent); the C1 gate checks grid/status structurally — no scene rect, left at WebKit position"),
            (".app-launcher-icon svgs", "icon CONTENT inside the painted tile: T5 paint parity, not layout"),
            ("tile label spans", "text runs of painted tiles inherit the tile entry; no separate geometry"),
        ],
    }
}


pub fn feed_day_left() -> Value {
    Value::Null
}
