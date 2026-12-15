//! FX31b — the calendar build's TAIL, moved out of `calendar.rs` (which sits at its 400-line cap)
//! with no logic change: the `#calwrap::after` compositor fade, the `#snapback` button, the page
//! background and the finished scene's census.
//!
//! B12: the calendar fade is WebKit's `#calwrap::after` OVERLAY (`calendar.css:207-216` — 26 px,
//! `linear-gradient(to bottom,rgba(0,0,0,0),var(--bg))`): screen-space-fixed, so a compositor fade
//! (`Scene::fades`), never a layer-raster item. `#snapback` is `z-index:6` (`:141-149`), ABOVE the
//! fade (`:215`) — the LAST in-scene item, so no fade covers it.
use std::sync::Arc;

use crate::render::Replay;
use crate::visual::styles::StyleTable;

pub use super::keys::CalBuild;
use super::keys::CalChrome;
use super::rowkeys::style_rep;
use super::Builder;

/// The `#compliment` lane under the calendar column: crop 2 reaches below `#calwrap` (wrap box +
/// 3px gap). Moved out of `calendar.rs` with no logic change (FX31b, 400-line guard).
pub fn lane(b: &mut Builder, chrome: &CalChrome, vh: f64, lane_trim: f64, table: &StyleTable, missing: &mut Vec<String>, app: &str) {
    let lane_y = chrome.wrap[1] + chrome.wrap[3] + 3.0;
    let lane_key = format!("{app}>{}", super::keys::seg("section", &["has-app-launcher"], Some("compliment"), 1));
    if lane_y < vh
        && let Some(s) = style_rep(table, &lane_key, "section", &["has-app-launcher"], missing) {
            b.push_box([chrome.wrap[0], lane_y, chrome.wrap[2], (vh - lane_y - lane_trim).max(0.0)], s, &lane_key);
        }
}

/// Finish a calendar item run: fade + snapback + body background + census.
///
/// `wrap_styled` is "the `#calwrap` box resolved a paint style" (the fade is its `::after`
/// pseudo-element, so it only exists when the box does), exactly the `wrap_st.and_then(…)` test
/// the inline version made.
#[allow(clippy::too_many_arguments)]
pub fn finish(mut b: Builder, wrap_key: &str, wrap_styled: bool, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay, root: &str, missing: &mut Vec<String>) -> CalBuild {
    let mut cal_fades: Vec<Arc<crate::render::scene::Item>> = Vec::new();
    if let Some(s) = wrap_styled.then(|| style_rep(table, &format!("{wrap_key}::after"), "section", &[], missing)).flatten() {
        let after_key = format!("{wrap_key}::after");
        let fr = [chrome.wrap[0], chrome.wrap[1] + chrome.wrap[3] - super::fades::CAL_FADE_H, chrome.wrap[2], super::fades::CAL_FADE_H];
        match super::fades::fade_from_style([b.vp[0], b.vp[1], b.vp[2], b.vp[3]], fr, s, &after_key) {
            Some(f) => cal_fades.push(f),
            None => b.note("calwrap::after fade: gradient style unparseable"),
        }
    } else {
        b.note("calwrap::after fade: style key absent");
    }
    if chrome.snapback {
        super::snapback::push(&mut b, rp, table, wrap_key, chrome.wrap);
    }
    let body_bg = style_rep(table, &format!("{root}>body[0]"), "body", &[], missing).map(|s| s.background_color.clone()).unwrap_or_else(|| "rgb(10, 10, 13)".into());
    let unsupported = b.unsupported.clone();
    let mut scene = b.finish(&body_bg);
    scene.fades = std::mem::take(&mut cal_fades);
    let (boxes, runs) = super::item_census(&scene);
    CalBuild { scene, unsupported, missing_style: std::mem::take(missing), boxes, runs }
}
