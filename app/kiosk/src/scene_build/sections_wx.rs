//! P3 — the WEATHER section's painted-input projection.
//!
//! `sections::DashboardBuilder` used to fold the WHOLE raw `/api/weather` + `/api/weather/aqi`
//! documents into the weather fingerprint (`h.v(wx)`, `h.v(aqi)`). Those documents carry fields
//! no `#weather` run reads — the fetch/observation stamps (`current.time`), the hourly block, the
//! AQI provider's own timestamps — so a load that repainted nothing still rebuilt the section and
//! repainted its rect on every refresh.
//!
//! The fingerprint must instead cover exactly what `build_side_weather` reads, and no more:
//! * the C7b weather TREE (`layout::weather_now::render_weather`) — every text, pill, row and
//!   box the two runs paint comes from `now_strip["now"]` / `["strip"]`;
//! * the raw WMO codes the icon painter takes straight from the documents
//!   (`build_wxnow`/`build_wx14` call `code_at` on the raw `wx`, not on the tree).
//!
//! [`weathered`] is that TREE, built through the SAME `wxin` document `sidebar_geom` lays out
//! with, so the projection cannot drift from the layout. [`sig`] is the string both the tree and
//! the codes fold into.
use serde_json::{Value, json};

use crate::layout::weather_now::render_weather;

use super::sidebar::SideIn;

/// The `wxin` document `render_weather` reads (one construction, shared by the layout and the
/// fingerprint).
pub fn wxin(inp: &SideIn) -> Value {
    json!({ "id": "s3b", "pres": {"now": true, "strip": true}, "limit": null,
        "pinnedNowKey": inp.pinned_day, "aqi": inp.aqi, "wx": inp.wx,
        // `weatherDetailMode`'s derived flags (`settings-runtime.js:260-263`): the pills the
        // renderer gates on are `CONFIG.showUV`/`CONFIG.showAQI` (`weather-now.js:51-52`).
        // FX79: `weatherForecastMaxDays` is the strip's day ceiling (`weather-now.js:64`:
        // `Math.min(configuredDays, times.length, inlineLimit)`); the reader's `Math.max(1, …)`
        // floor and the `|| 16` fallback live in `layout::weather_now::forecast_days`.
        "cfg": {"showUV": inp.show_uv, "showAQI": inp.show_aqi,
                "weatherForecastMaxDays": inp.geom.wx_forecast_days} })
}

/// The weather tree `{now, strip}` for this section's inputs.
///
/// FX26g: this is the section's ONE render per pass. The fingerprint ([`sig_tree`]) takes the tree
/// the paint takes, so a refresh renders the weather art once instead of once for the fingerprint
/// and again for the geometry/paint pass.
pub fn weathered(inp: &SideIn) -> Value {
    RENDERS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    render_weather(&wxin(inp), inp.pinned_day)
}

/// How many weather trees this PROCESS has rendered ([`weathered`]) — the FX26g witness that one
/// refresh is one render, read by `tests/fx26g_dry_measure.rs` through the real refresh path.
static RENDERS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The process-wide render count (see [`weathered`]).
pub fn renders() -> u64 {
    RENDERS.load(std::sync::atomic::Ordering::Relaxed)
}

// How many times `limit_strip` has capped a tree on this thread: the witness that the pass actually
// WIRES `dashboardFitWeatherDayLimit` into the tree it paints (F23-2's deferral; the gate is
// `tests/dash_dock_daylimit.rs`). Bumped only when rows are dropped, so a class-free pass cannot
// inflate it. Thread-local, not process-wide, for the same reason `geowx::runs` is: a gate walks
// one pass per thread while the test binary runs other cases beside it.
thread_local! {
    static LIMITS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// This thread's day-limit count (see [`limit_strip`]).
pub fn limits() -> u64 {
    LIMITS.with(|c| c.get())
}

/// `wx.current.weather_code` / `wx.daily.weather_code[i]` as `weather::code_at` reads them
/// (a missing, unknown or non-integer code is `u16::MAX` -> the cloud fallback).
fn code(wx: &Value, idx: Option<usize>) -> u16 {
    let node = match idx {
        None => wx.get("current").and_then(|c| c.get("weather_code")),
        Some(i) => wx.get("daily").and_then(|d| d.get("weather_code")).and_then(|a| a.get(i)),
    };
    node.and_then(Value::as_i64).and_then(|c| u16::try_from(c).ok()).unwrap_or(u16::MAX)
}

/// The section's PAINTED inputs: the tree, plus the icon codes of the current slot and of every
/// `#wx14` row the tree actually paints (an unpainted day's code cannot move a pixel).
///
/// FX26g: takes the tree the caller is about to paint — the fingerprint and the paint share ONE
/// [`weathered`] render per pass. [`sig`] keeps the two-step form for a caller that has no tree.
pub fn sig_tree(tree: &Value, inp: &SideIn) -> String {
    let rows = tree["strip"]["kids"].as_array().map_or(0, Vec::len);
    let mut codes = String::with_capacity(8 + rows * 4);
    codes.push_str(&code(inp.wx, None).to_string());
    for i in 0..rows {
        codes.push('\u{1}');
        codes.push_str(&code(inp.wx, Some(i)).to_string());
    }
    format!("{}\u{2}{codes}", serde_json::to_string(tree).unwrap_or_default())
}

/// The same fingerprint from the raw inputs (renders the tree; see [`sig_tree`]).
pub fn sig(inp: &SideIn) -> String {
    sig_tree(&weathered(inp), inp)
}

/// F23-2: apply `dashboardFitWeatherDayLimit` (`dashboard-fit.js:211-224`) to an ALREADY rendered
/// `#wx14` tree — the strip builds at most `n` day rows (`weather-now.js:64-65`: `n =
/// Math.min(configuredDays, times.length, limit)`).
///
/// The limit is a function of the RESOLVED `#app` classes, which are this pass's geometry output, so
/// the render cannot take it as an input without a second render (FX26g: one per pass). Truncating
/// the rendered rows is the same picture: `render_weather` builds the rows in `time` order and only
/// `_weatherIndexByDay` re-reads them, so the kept rows' index map is re-derived here exactly as
/// that loop's `retain`-then-`push` would (`weather_now.rs:208-231`). Equivalence with
/// `render_weather` at the same limit is gated by `tests/dash_dock_daylimit.rs`.
///
/// `n == 0` is the sheet's own answer (`0` = `Infinity` in `weather-now.js:65`), so it never caps.
pub fn limit_strip(tree: &mut Value, n: usize) {
    let Some(strip) = tree.get_mut("strip") else { return };
    let Some(kids) = strip.get("kids").and_then(Value::as_array) else { return };
    if n == 0 || kids.len() <= n {
        return;
    }
    LIMITS.with(|c| c.set(c.get() + 1));
    let keep: Vec<Value> = kids[..n].to_vec();
    let mut idx = serde_json::Map::new();
    for row in &keep {
        let Some(day) = row["ds"]["weatherDay"].as_str() else { continue };
        let i = row["ds"]["weatherIndex"].as_str().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
        idx.insert(day.to_string(), json!(i));
    }
    strip["kids"] = Value::Array(keep);
    strip["idx"] = Value::Object(idx);
}
