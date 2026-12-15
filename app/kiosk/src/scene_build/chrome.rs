//! S3b — dashboard chrome below the calendar: the compliment lane's app-launcher button
//! (`#cblaunch` + its three dots). The lane box itself (`section.has-app-launcher#compliment`) is
//! painted by the calendar builder from the measured app-shell seam (it is the calendar column's
//! footer); this module adds the button that sits in it.
//!
//! Also here (F3): the `#sun > .suntimes` sunrise/sunset runs (data: `data::sunfmt`, geometry:
//! `layout::chromepill`) and the `#stale` "Check soon" pill (rule: `data::calstale`, geometry:
//! `layout::chromepill`). The compliment TEXT stays out of this module (hidden in the V3 capture —
//! `Math.random` lane, see the skill's capture rule).
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::keys::seg;
use super::paint::paint_box;
use super::{Builder, Rect};

/// Fixed launcher box (identical at both committed viewports).
const LAUNCH_W: f64 = 46.0;
const LAUNCH_H: f64 = 100.0;

/// The `#sun` moon/icon slot. The icon art is T5 (not painted), but 1.5.26 lays it OUT: the
/// lane is `display:flex` with `padding:12px 36px`, `#compliment.has-app-launcher #sun`
/// pushes the block to x=36+14=50 (`sidebar-weather-messages.css:88,203`), `.moon` is
/// `font-size:84px` (`:107`) and `#sun` puts a 14px `gap` before `.suntimes` (`:105`).
/// The message column therefore starts at 148, never at the launcher's 46: without the
/// reserve, `#comptext` is painted on top of the moon.
pub const SUN_X: f64 = 50.0;
pub const MOON: f64 = 84.0;
pub const SUN_GAP: f64 = 14.0;
/// Left edge of the `.suntimes` column (moon's right edge + `#sun`'s 14 px gap). The `#comptext`
/// message column starts AFTER this column, not here — see `msgbox::comptext_box` (FX1-A).
pub const TEXT_X: f64 = SUN_X + MOON + SUN_GAP;

/// The moon slot's box in `lane` (the `#compliment` border box): vertically centred like the
/// launcher, with the same 0.5px centring remainder the captures show.
pub fn sun_box(lane: Rect) -> [f64; 4] {
    [lane[0] + SUN_X, lane[1] + ((lane[3] - MOON) / 2.0).floor() + 0.5, MOON, MOON]
}
const DOT: f64 = 8.0;
const DOT_X: f64 = 18.0;
const DOT_Y0: f64 = 30.0;
const DOT_STEP: f64 = 16.0;

/// `lane` is the `#compliment` border box; `app` is the `#app` owner key. `phase` is
/// `moon::phase_at` of the scene's instant: the `#sun` slot's moon disc is `.moon`'s 84 px font
/// box (`sidebar-weather-messages.css:107`), painted at `sun_box(lane)`.
pub fn build_launcher(b: &mut Builder, table: &StyleTable, missing: &mut Vec<String>, lane: Rect, app: &str, phase: f64, _rp: &mut Replay) {
    let lane_key = format!("{app}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1));
    // align-items:center in a 124/112 px lane; the captured 0.5 px offset is the LU rounding of
    // the centred 100 px box (lane.h 124 -> 12, 112 -> 6, both captured at .5).
    let y = lane[1] + ((lane[3] - LAUNCH_H) / 2.0).floor() + 0.5;
    let btn_key = format!("{lane_key}>{}", seg("button", &["cb-launch"], Some("cblaunch"), 0));
    paint_box(b, table, &btn_key, "button", &["cb-launch"], [lane[0], y, LAUNCH_W, LAUNCH_H], missing);
    let dots_key = format!("{btn_key}>{}", seg("span", &["cb-launch-dots"], None, 0));
    // F3c-1 (G14) diagnosis: these dots are PLACED right — 8x8 at x+18, y+30/46/62 — and paint
    // right: `rad=[999;4]` clamps against the 8 px box in `rrect` to an exact 4 px-radius disc,
    // and the captured 1 px `rgba(255,255,255,.16)` spread ring lands inside their 1 px snap pad
    // + 5 px shadow-reach. A probe of the built scene reporting "32x20 at x=12" is `Item.bbox` —
    // the conservative DAMAGE bounds (`scene.rs compute_bbox`), never the painted rect (`box_geom`)
    // — which is what made them look inflated. No change needed here; the white-outline symptom
    // was entirely the button's border raster (`render/boxes.rs`).
    for i in 0..3 {
        let k = format!("{dots_key}>{}", seg("span", &[], None, i));
        paint_box(b, table, &k, "span", &[], [lane[0] + DOT_X, y + DOT_Y0 + i as f64 * DOT_STEP, DOT, DOT], missing);
    }
    // `#sun > span.moon`: `moonSVG()`'s disc (`weather-moon.js:4-6`), not clippable art.
    let moon_key = format!("{lane_key}>{}>{}>{}", seg("div", &[], Some("sun"), 0), seg("span", &["moon"], None, 0), seg("svg", &[], None, 0));
    b.push_svg(sun_box(lane), &super::moon::svg(phase, MOON as f32), &moon_key);
}

/// `.suntimes`' two time runs (`#sunrise`/`#sunset`): 22 px mono, `line-height:1.2` boxes, 3 px
/// apart, starting at `TEXT_X` (the moon's 84 px slot + `#sun`'s 14 px gap). The runs' colours
/// and stack come from the S2 table (both owners are painted in the V3 capture, just with the
/// boot `–`), so a resolved style costs no new constant.
pub fn build_sun_times(b: &mut Builder, table: &StyleTable, missing: &mut Vec<String>, lane: Rect, app: &str, rp: &mut Replay, sun: &crate::data::sunfmt::SunTimes) {
    let lane_key = format!("{app}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1));
    let sun_key = format!("{lane_key}>{}", seg("div", &[], Some("sun"), 0));
    let st_key = format!("{sun_key}>{}", seg("span", &["suntimes"], None, 1));
    let st = crate::layout::chromepill::suntimes_box(sun_box(lane));
    for (i, (id, text)) in [(0usize, ("sunrise", &sun.rise)), (1, ("sunset", &sun.set))] {
        let key = format!("{st_key}>{}", seg("span", &[], Some(id), i));
        let Some(s) = super::keys::style(table, &key, "span", &[], missing) else { continue };
        let chars = text.chars().count() as f64;
        let adv = rp.measure_cached("0", &s.font.family, s.font.weight.parse().unwrap_or(400), s.font.size as f32, 0.0).width as f64;
        let w = adv.round() * chars;
        let top = st[1] + i as f64 * (crate::layout::chromepill::SUN_LINE_H + crate::layout::chromepill::SUN_GAP);
        b.push_text([st[0], top, w, crate::layout::chromepill::SUN_LINE_H], text, s, rp, &key);
    }
}

/// `#stale.show` (`display-health.js:100-105`): the "Check soon" pill, right-aligned in the lane,
/// one run per wrapped line. `text` is `None` when nothing is stale — the pill then keeps
/// `display:none` and nothing is painted.
pub fn build_stale(b: &mut Builder, table: &StyleTable, lane: Rect, vw: f64, app: &str, rp: &mut Replay, text: Option<&str>, tier: &str) {
    use crate::layout::chromepill as cp;
    let Some(text) = text.filter(|t| !t.is_empty()) else { return };
    let lane_key = format!("{app}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1));
    // The pill's stack: the same mono face the sun runs are painted with (the lane carries one
    // `--mono`), so the table's `#sunrise` font family is the truthful source, not a literal.
    let mono = super::keys::style(table, &format!("{lane_key}>{}>{}>{}", seg("div", &[], Some("sun"), 0), seg("span", &["suntimes"], None, 1), seg("span", &[], Some("sunrise"), 0)), "span", &[], &mut Vec::new())
        .map(|s| s.font.family.clone())
        .unwrap_or_else(|| crate::layout::calendar::cal_wrap::MONO_VAR_STACK.to_string());
    // `#stale.show`'s colour comes from the later `control-theme-actions-lite.css:51` rule
    // (`color:#ffd58a`), NOT `var(--sun)` — same specificity as `:167`'s `#stale` and later in the
    // bundle. `#stale.severe{color:#ffb1a8}` (`sidebar-weather-messages.css:174`) is DEAD: that rule
    // is (1,1,0) and sits BEFORE the `.show` rule that re-declares `color`, so nothing paints red.
    let fs = cp::pill_fs(tier);
    let st = mono_text(&mono, cp::PILL_COLOR, fs, 400);
    // `button#stale` is the lane's third button (`#cblaunch`, `#familyboardfooter`, `#stale`).
    let key = format!("{lane_key}>{}", seg("button", &["show"], Some("stale"), 2));
    let (boxr, runs) = cp::pill_layout(lane, vw, text, fs);
    b.push_box(boxr, &pill_box_style(), &key);
    for (i, (line, r)) in runs.into_iter().enumerate() {
        let run_key = format!("{key}>{}", seg("span", &[], None, i));
        b.push_text(r, &line, &st, rp, &run_key);
    }
}

/// `#stale.show`'s border box (`control-theme-actions-lite.css:51`): a 1 px amber border, 12 px
/// radius, 8% amber fill, 5x10 padding, `box-sizing:border-box` (the width/height the geometry
/// already computed), and the same `#ffd58a` ink the runs use.
fn pill_box_style() -> PaintStyle {
    use crate::layout::chromepill as cp;
    PaintStyle {
        sig: String::new(), tag: "button".into(), classes: vec!["show".into()],
        background_color: cp::PILL_BG.into(), background_image: String::new(),
        color: cp::PILL_COLOR.into(), opacity: 1.0,
        border_width: [cp::PILL_BORDER; 4],
        border_style: ["solid".into(), "solid".into(), "solid".into(), "solid".into()],
        border_color: [cp::PILL_BORDER_COLOR.into(), cp::PILL_BORDER_COLOR.into(), cp::PILL_BORDER_COLOR.into(), cp::PILL_BORDER_COLOR.into()],
        border_radius: [cp::PILL_RADIUS; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: cp::PILL_COLOR.into(), offset: 0.0 },
        font: FontStyle {
            family: String::new(), size: 0.0, weight: "400".into(), style: "normal".into(),
            letter_spacing: 0.0, line_height: "1.25".into(), text_transform: "none".into(),
            text_align: "right".into(), white_space: "normal".into(), text_overflow: "".into(),
        },
        padding: [cp::PILL_PAD_Y, cp::PILL_PAD_X, cp::PILL_PAD_Y, cp::PILL_PAD_X],
        visibility: "visible".into(), display: "inline-flex".into(),
    }
}

/// F3: the two data-driven chrome runs in paint order (sun times, then the stale pill) from the
/// RAW inputs — shared by the whole-page build and the incremental section refresh, so the two
/// stay item-for-item identical.
#[allow(clippy::too_many_arguments)]
pub fn build_runs(b: &mut Builder, table: &StyleTable, missing: &mut Vec<String>, lane: Rect, vw: f64, app: &str, rp: &mut Replay, wx: &serde_json::Value, clock24: bool, z: &crate::time::tz::Zone, now_ms: i64, cache: &serde_json::Value, stale_hours: f64) {
    let sun = crate::data::sunfmt::from_daily(wx, clock24, z, wx.is_null());
    build_sun_times(b, table, missing, lane, app, rp, &sun);
    let pill = crate::data::calstale::pill_text(&crate::data::calstale::issues_from_cache(cache, now_ms, stale_hours));
    let tier = crate::layout::tier::fit_tier(&serde_json::json!(vw), &serde_json::json!(b_vh(b)));
    build_stale(b, table, lane, vw, app, rp, pill.as_deref(), tier);
}

/// The build's viewport height — `#stale`'s tier is `dashboardFitTierFromViewport(w,h)`, so the
/// height has to travel with the width.
fn b_vh(b: &Builder) -> f64 { b.vp[3] as f64 }

/// The fingerprint material `build_runs` reads: the two sun texts and the stale issue list.
pub fn runs_sig(wx: &serde_json::Value, clock24: bool, z: &crate::time::tz::Zone, now_ms: i64, cache: &serde_json::Value, stale_hours: f64) -> String {
    let sun = crate::data::sunfmt::from_daily(wx, clock24, z, wx.is_null());
    let issues = crate::data::calstale::issues_from_cache(cache, now_ms, stale_hours);
    format!("{}\u{1}{}\u{1}{}", sun.rise, sun.set, issues.join("\u{1}"))
}

/// A bare text style for an element the capture never painted (the pill is hidden in every
/// committed scene): the caller supplies the three font axes, everything else is zeroed.
fn mono_text(family: &str, color: &str, size: f64, weight: u32) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: "button".into(),
        classes: vec!["show".into()],
        background_color: "rgba(0, 0, 0, 0)".into(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [0.0; 4],
        border_style: ["none".into(), "none".into(), "none".into(), "none".into()],
        border_color: [color.to_string(), color.to_string(), color.to_string(), color.to_string()],
        border_radius: [0.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: color.to_string(), offset: 0.0 },
        font: FontStyle {
            family: family.to_string(),
            size,
            weight: weight.to_string(),
            style: "normal".into(),
            letter_spacing: 0.02 * size, // `#stale{letter-spacing:.02em}`
            line_height: "1.25".into(),
            text_transform: "none".into(),
            text_align: "right".into(),
            white_space: "normal".into(),
            text_overflow: "".into(),
        },
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "inline-flex".into(),
    }
}
