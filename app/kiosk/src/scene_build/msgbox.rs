//! FX1-A — `#comptext`'s box in the 1.5.26 `#compliment` flex row.
//!
//! The bar is ONE flex row (`sidebar-weather-messages.css:78-176` at v1.5.26):
//!
//! ```css
//! #compliment{display:flex;align-items:center;padding:12px 36px}
//! #sun{display:flex;align-items:center;gap:14px}          /* .moon 84px + .suntimes */
//! #comptext{flex:1 1 0;min-width:0;margin:0 auto;
//!           max-width:min(82%,calc(100vw - 360px));text-align:center;padding:13px 34px}
//! #stale{margin-left:auto;max-width:min(38ch,32vw);text-align:right}   /* only with .show */
//! ```
//!
//! The launcher is `position:absolute`, so it takes no flex space. In flow order that leaves
//! `#sun` (a fixed-width item: the `.moon` font box + the 14 px gap + the `.suntimes` column) then
//! `#comptext` (`flex-basis:0`, growing into whatever the row has left, capped by `max-width`) then
//! the optional `#stale` pill. Free space left after the items' used sizes is shared EQUALLY among
//! the row's `auto` margins: two when the pill is hidden (`margin:0 auto` — the box is centred in
//! the gap between the sun column and the lane's right padding), three when it shows (the pill's
//! own `margin-left:auto` claims a third and the box stops short of it).
//!
//! So the message column starts after `.suntimes` — NOT after `.moon`, which is where 2.0.0 put
//! it (the owner: "the rotating message overlaps the sun up and sun down time on the left and
//! overlaps the warnings on the right").
//!
//! Everything here is pure arithmetic on the lane rect; the two flank widths are measured from the
//! SAME style table entries the chrome runs paint with, so a rotation and a rebuild agree.
use serde_json::Value;

use crate::data::sunfmt::SunTimes;
use crate::render::Replay;
use crate::time::tz::Zone;
use crate::visual::styles::{PaintStyle, StyleTable};

use super::keys::seg;
use super::Rect;

/// `#compliment{padding:12px 36px}` (`:88`) — both the lane's padding and the pill's right edge.
pub const LANE_PAD_X: f64 = 36.0;
/// `#compliment.has-app-launcher #sun{margin-left:14px}` (`:203`).
pub const SUN_MARGIN_L: f64 = 14.0;

/// `#sun{gap:…}` per fit tier: 14 px (`:105`), 8 dense / 6 min (`responsive.css:184,192`).
pub fn sun_gap(tier: &str) -> f64 {
    match tier {
        "dense" => 8.0,
        "min" => 6.0,
        _ => 14.0,
    }
}

/// `#comptext{max-width:…}` per tier: `min(82%,calc(100vw - 360px))` (`:127`),
/// `min(82%,calc(100vw - 250px))` dense and `calc(100% - 138px)` min (`responsive.css:182,189`).
/// The percentage resolves against the flex container's CONTENT box (the lane minus its 36 px
/// inline padding); `100vw` against the viewport.
pub fn max_width(lane_w: f64, vw: f64, tier: &str) -> f64 {
    let content = (lane_w - 2.0 * LANE_PAD_X).max(0.0);
    match tier {
        "dense" => (0.82 * content).min(vw - 250.0),
        "min" => content - 138.0,
        _ => (0.82 * content).min(vw - 360.0),
    }
}

/// `#comptext`'s BORDER box inside `lane`, from the two flank widths (`sun_w` = `#sun`'s whole
/// flex width, `pill_w` = the pill's border box, `0` when it is hidden).
///
/// `flex:1 1 0` grows the item into the free space but never past `max-width`; the leftover then
/// goes to the `auto` margins, so the box is centred between the sun and the pill when the cap
/// binds, and flush against the pill when it does not.
pub fn comptext_box(lane: Rect, vw: f64, tier: &str, sun_w: f64, pill_w: f64) -> Rect {
    let avail = (lane[2] - LANE_PAD_X - sun_w - pill_w).max(0.0);
    let w = max_width(lane[2], vw, tier).min(avail).max(1.0);
    let autos = if pill_w > 0.0 { 3.0 } else { 2.0 };
    let free = (avail - w).max(0.0) / autos;
    [lane[0] + sun_w + free, lane[1], w, lane[3]]
}

/// `#sun`'s right edge measured from the LANE's left edge: the bar's 36 px padding + the
/// `.has-app-launcher` 14 px margin + the `.moon` font box + the gap + `.suntimes`' own width.
pub fn sun_width(tier: &str, moon: f64, times_w: f64) -> f64 {
    LANE_PAD_X + SUN_MARGIN_L + moon + sun_gap(tier) + times_w
}

/// The width of one painted mono run — `round(advance("0")) × chars`, the hinted whole-px advance
/// `chrome::build_sun_times` lays its runs out with (`:83-84`).
pub fn run_width(rp: &mut Replay, s: &PaintStyle, text: &str) -> f64 {
    let chars = text.chars().count() as f64;
    let weight = s.font.weight.parse().unwrap_or(400);
    let adv = rp.measure_cached("0", &s.font.family, weight, s.font.size as f32, 0.0).width as f64;
    adv.round() * chars
}

/// `(sun_w, pill_w)` for `comptext_box`: `#sun`'s right edge from the lane's left edge and
/// the pill's border box when `pill` is `Some` (i.e. `#stale.show`), else `0`.
///
/// The `.moon` and `.suntimes` faces come from the same S2 entries the sun runs paint with; a
/// missing entry falls back to the layout constants rather than dropping the reserve (a zero
/// reserve would put the message back on top of the sun times).
pub fn flanks(lane: Rect, vw: f64, tier: &str, table: &StyleTable, app: &str, rp: &mut Replay, sun: &SunTimes, pill: Option<&str>) -> (f64, f64) {
    let lane_key = format!("{app}>{}", seg("section", &["has-app-launcher"], Some("compliment"), 1));
    let sun_key = format!("{lane_key}>{}", seg("div", &[], Some("sun"), 0));
    let st_key = format!("{sun_key}>{}", seg("span", &["suntimes"], None, 1));
    let mut miss = Vec::new();
    let moon = super::keys::style(table, &format!("{sun_key}>{}", seg("span", &["moon"], None, 0)), "span", &["moon"], &mut miss)
        .map(|s| s.font.size)
        .unwrap_or(super::chrome::MOON);
    let times = super::keys::style(table, &format!("{st_key}>{}", seg("span", &[], Some("sunrise"), 0)), "span", &[], &mut miss)
        .or_else(|| super::keys::style(table, &format!("{st_key}>{}", seg("span", &[], Some("sunset"), 1)), "span", &[], &mut miss));
    let times_w = times
        .map(|s| run_width(rp, s, &sun.rise).max(run_width(rp, s, &sun.set)))
        .unwrap_or(0.0);
    let pill_w = pill
        .map(|t| crate::layout::chromepill::pill_layout(lane, vw, t, crate::layout::chromepill::pill_fs(tier)).0[2])
        .unwrap_or(0.0);
    (sun_width(tier, moon, times_w), pill_w)
}

/// [`flanks`] straight from the RAW inputs `chrome::build_runs` paints: the sun texts
/// (`data::sunfmt::from_daily`) and the `#stale` pill text (`data::calstale`), so the message box
/// can never disagree with the runs that flank it.
#[allow(clippy::too_many_arguments)]
pub fn flanks_for(lane: Rect, vw: f64, tier: &str, table: &StyleTable, app: &str, rp: &mut Replay, wx: &Value, clock24: bool, z: &Zone, now_ms: i64, cache: &Value, stale_hours: f64) -> (f64, f64) {
    let sun = crate::data::sunfmt::from_daily(wx, clock24, z, wx.is_null());
    let pill = crate::data::calstale::pill_text(&crate::data::calstale::issues_from_cache(cache, now_ms, stale_hours));
    flanks(lane, vw, tier, table, app, rp, &sun, pill.as_deref())
}
