//! FX110 (RB2) — what each `.wxsourcerow` SAYS, per `appendWeatherSourceDetails`
//! (`weather-icons.js:150-175`) over `weatherSourceRowsForDay` (`weather-blend.js:279-303`).
//!
//! The per-provider forecasts are `/api/weather`'s own `sources[]` (`fetchServerWeatherSources`,
//! `weather-sources.js:83-92` — the array the JS keeps as `WX._sources` after
//! `cloneWeatherSource`'s clamps, `weather-blend.js:52-66`), matched to a provider by `_source`.
//! A provider with an entry is the OK form (`hi / lo`, the day's rain/total/wind/UV); one without
//! is the failure form (`Unavailable`, the status entry's `error` or `No response`). The meta line
//! is `[tier, weatherSourceHealthText(status)]` joined (`weather-icons.js:100-119`).
//!
//! Not ported (named gap, `Dash-Go_2.0.0_Quirks.md`): the `Excluded` form and the double-tap
//! exclusion store (`dashGo.weatherDisabledSources`) — the native kiosk shows the server's own
//! merge, so no client-side re-blend exists to exclude a source from.
use serde_json::Value;

use super::popup_weather_body::{precip_total, wx_num};

/// A row's three strings and its form.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowText {
    pub ok: bool,
    /// `.wxsourcecardtop strong` — `hi / lo` or `Unavailable`.
    pub state: String,
    /// The first `.wxsourcecardmeta span` — tier · health.
    pub meta: String,
    /// The second span — the day's numbers, or the failure detail.
    pub detail: String,
}

/// JS `Number(v)` for the shapes a JSON payload carries (`undefined` = `None` -> NaN).
fn js_num(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) if s.trim().is_empty() => 0.0,
        Some(Value::String(s)) => s.trim().parse().unwrap_or(f64::NAN),
        Some(_) => f64::NAN,
    }
}

/// JS truthiness.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0 && !x.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `clampWeatherValue(v, key)` (`weather-blend.js:35-48`).
fn clamp(v: Option<&Value>, key: &str, celsius: bool, wind_unit: &str) -> Option<f64> {
    match v {
        None | Some(Value::Null) => return None,
        Some(Value::String(s)) if s.is_empty() => return None,
        _ => {}
    }
    let n = js_num(v);
    if !n.is_finite() { return None }
    let keep = |lo: f64, hi: f64| (lo..=hi).contains(&n).then_some(n);
    if key.contains("temperature") { return if celsius { keep(-62.0, 55.0) } else { keep(-80.0, 131.0) } }
    match key {
        "precipitation_probability_max" => keep(0.0, 100.0),
        "wind_speed_10m_max" => {
            // `weatherWindPolicy()` (`:67-72`).
            let max = match wind_unit.trim().to_lowercase().as_str() { "kmh" | "kph" => 300.0, "ms" | "m/s" => 85.0, _ => 190.0 };
            keep(0.0, max)
        }
        "uv_index_max" => keep(0.0, 20.0),
        "precipitation_sum" => keep(0.0, 1500.0), // `WEATHER_PRECIP_MM_MAX` (`:19`)
        _ => Some(n),
    }
}

/// `weatherSourceHealthText(status)` (`weather-icons.js:100-119`).
pub(crate) fn health(st: Option<&Value>) -> String {
    let f = |k: &str| st.and_then(|s| s.get(k));
    if truthy(f("cacheHit")) {
        let age_v = if truthy(f("cacheAgeSeconds")) { f("cacheAgeSeconds") } else { f("providerCacheAgeSeconds") };
        let age = if truthy(age_v) { js_num(age_v) } else { 0.0 };
        let label = if truthy(f("stale")) { "stale cache" } else { "cache" };
        return if age > 0.0 { format!("{label} {}m", (age / 60.0).round().max(1.0)) } else { label.into() };
    }
    let ms = js_num(f("durationMs"));
    if ms >= 0.0 && truthy(f("liveAttempted")) {
        let mut parts = vec![if ms >= 1000.0 { format!("{:.1}s", ms / 1000.0) } else { format!("{}ms", ms.round()) }];
        let calls = js_num(f("networkCalls"));
        if calls.is_finite() && calls > 0.0 { parts.push(format!("{calls} call{}", if calls == 1.0 { "" } else { "s" })) }
        let bytes = js_num(f("responseBytes"));
        if bytes.is_finite() && bytes > 0.0 {
            let kb = bytes / 1024.0;
            parts.push(if bytes >= 10240.0 { format!("{kb:.0} KB") } else { format!("{kb:.1} KB") });
        }
        let http = js_num(f("httpStatus"));
        if http.is_finite() && http > 0.0 { parts.push(format!("HTTP {}", http.round())) }
        return parts.join(" \u{b7} ");
    }
    String::new()
}

/// `[tier, health].filter(Boolean).join(" · ")`.
fn meta_line(tier: &str, health: &str) -> String {
    [tier, health].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" \u{b7} ")
}

/// `weatherSourceDailyIndexFor(src, date)` (`data-core.js:36-41,60-70`): the FIRST `daily.time`
/// entry whose 10-char date key equals the day's.
fn day_index(src: &Value, day: &str) -> Option<usize> {
    let key: String = day.chars().take(10).collect();
    src.get("daily")?.get("time")?.as_array()?.iter().position(|t| {
        let s = match t { Value::String(s) => s.clone(), Value::Null => String::new(), v => v.to_string() };
        !s.is_empty() && s.chars().take(10).collect::<String>() == key
    })
}

/// The per-provider entry `weatherSourceRowsForDay` keys by `_source` (`weather-blend.js:283`).
pub(crate) fn source_entry<'a>(raw: &'a Value, id: &str) -> Option<&'a Value> {
    raw.get("sources")?.as_array()?.iter().rev() // later entries win `byId[...]=src`
        .find(|s| s.get("_source").and_then(Value::as_str).map(|v| v.trim().to_lowercase()).as_deref() == Some(id))
}

/// The OK row (`weather-icons.js:165-172`) for `src` on `day`.
pub(crate) fn ok_row(src: &Value, day: &str, tier: &str, status: Option<&Value>, celsius: bool, wind_unit: &str) -> RowText {
    let idx = day_index(src, day);
    let d = src.get("daily");
    let arr = |k: &str| d.and_then(|d| d.get(k)).and_then(Value::as_array);
    let at = |k: &str| idx.and_then(|i| arr(k).map(|a| clamp(a.get(i), k, celsius, wind_unit)));
    let deg = |k: &str| match at(k) { Some(v) => format!("{}\u{b0}", wx_num(v, 1)), None => "\u{2014}".into() };
    let opt = |k: &str| at(k).flatten();
    let pp = opt("precipitation_probability_max").map_or("\u{2014}".into(), |v| format!("{}%", wx_num(Some(v), 1)));
    let total = opt("precipitation_sum").map_or("\u{2014}".into(), |v| precip_total(Some(v), celsius).replace(" total", ""));
    let wind = opt("wind_speed_10m_max").map_or("\u{2014}".into(), |v| format!("{} {wind_unit}", wx_num(Some(v), 1)));
    // `weatherSourceUvText` (`:95-99`): no index or no array -> `UV —`; a cleaned-away value -> `UV ignored`.
    let uv = match at("uv_index_max") { None => "UV \u{2014}".into(), Some(None) => "UV ignored".into(), Some(v) => format!("UV {}", wx_num(v, 1)) };
    RowText {
        ok: true,
        state: format!("{} / {}", deg("temperature_2m_max"), deg("temperature_2m_min")),
        meta: meta_line(tier, &health(status)),
        detail: format!("rain {pp} \u{b7} total {total} \u{b7} wind {wind} \u{b7} {uv}"),
    }
}

/// The failure row (`weather-icons.js:158-164`, not excluded).
pub(crate) fn fail_row(tier: &str, error: &str, status: Option<&Value>) -> RowText {
    RowText { ok: false, state: "Unavailable".into(), meta: meta_line(tier, &health(status)), detail: error.into() }
}
