//! F22e — the Display page's last three cards' DATA: `GET /api/weather` (the Weather & alerts
//! source-health block), `GET /api/maps/status` (rendered maps, tiles, provider, prewarm), and the
//! exact write routes those cards issue.
//!
//! 1.5.26 sources (`app/ui/js/` at tag v1.5.26):
//! * `renderCtrlWeatherAlerts` reads `/api/weather` and walks `payload.sourceHealth`
//!   (`control-display-weather.js:41-46`) — NOT `/api/weather/aqi`: the AQI route is only used by
//!   the dashboard's own `refreshAQINonblocking` after an Expanded switch (`weather.js:33`), and
//!   `POST /api/weather/refresh` is the server-side source refresh the card reaches through
//!   `loadWeather()` (`:52`).
//! * `renderCtrlMapCache` reads `GET /api/maps/status` (`control-cache.js:85`).
//! * writes: `POST /api/maps/{prewarm,clear,cleanup}` (`:74-82`) — token-gated like every Control
//!   API call (`http_routes_post.go:31-33` runs the token check before
//!   `http_routes_post_presentation.go:58-63` dispatches them); `POST /api/display/{off,on}`
//!   (`settings-display-sleep.js:53,73`) — token-gated UNLESS the body carries
//!   `automatic:true`, which the card's own buttons never send (`http_routes_post.go:29`).
//! * `POST /api/settings` goes through [`crate::data::settings_post`].
use serde_json::Value;

/// `GET /api/weather` (`control-display-weather.js:41`).
pub const WEATHER_PATH: &str = "/api/weather";
/// `GET /api/maps/status` (`control-cache.js:85`).
pub const MAPS_STATUS_PATH: &str = "/api/maps/status";
/// `POST /api/maps/prewarm` (`:79`).
pub const MAPS_PREWARM_PATH: &str = "/api/maps/prewarm";
/// `POST /api/maps/clear` (`:76-80`).
pub const MAPS_CLEAR_PATH: &str = "/api/maps/clear";
/// `POST /api/maps/cleanup` (`:74`).
pub const MAPS_CLEANUP_PATH: &str = "/api/maps/cleanup";
/// `POST /api/display/off` (`settings-display-sleep.js:53`).
pub const DISPLAY_OFF_PATH: &str = "/api/display/off";
/// `POST /api/display/on` (`:73`).
pub const DISPLAY_ON_PATH: &str = "/api/display/on";

/// One `sourceHealth[]` row (`weatherHealthLabel`/`weatherHealthDetail`, `:24-38`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WxSource {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub freshness: String,
    pub status: String,
    pub reason: String,
    pub error: String,
    pub tier: String,
    pub days_returned: Option<f64>,
    pub daily_budget: Option<f64>,
    pub daily_requests: Option<f64>,
    /// `nextRetry` in epoch ms (the JS puts it through `new Date(...)`).
    pub next_retry_ms: Option<i64>,
}

impl WxSource {
    fn from_value(v: &Value) -> WxSource {
        let n = |k: &str| v.get(k).and_then(Value::as_f64);
        WxSource {
            id: s(v, "id"),
            label: s(v, "label"),
            ok: v.get("ok").and_then(Value::as_bool).unwrap_or(false),
            freshness: s(v, "freshness"),
            status: s(v, "status"),
            reason: s(v, "reason"),
            error: s(v, "error"),
            tier: s(v, "tier"),
            days_returned: n("daysReturned"),
            daily_budget: n("dailyBudget"),
            daily_requests: n("dailyRequests"),
            next_retry_ms: v.get("nextRetry").and_then(Value::as_i64),
        }
    }

    /// `weatherHealthLabel(item)` (`:24-31`): `Active · <freshness>` for an ok source with a known
    /// freshness, else the status with its first letter capitalized, else Active/Unavailable.
    pub fn label_state(&self) -> String {
        let status = self.status.replace('_', " ");
        if self.ok && self.freshness == "fresh" {
            return "Active \u{00b7} fresh".into();
        }
        if self.ok && self.freshness == "cached" {
            return "Active \u{00b7} cached".into();
        }
        if self.ok && self.freshness == "stale" {
            return "Active \u{00b7} stale".into();
        }
        if !status.is_empty() {
            let mut c = status.chars();
            return match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => "Unavailable".into(),
            };
        }
        if self.ok { "Active".into() } else { "Unavailable".into() }
    }

    /// `weatherHealthDetail(item)` (`:32-38`) — the ` · `-joined bits, each present only when the
    /// payload carries it. `nextRetry` is formatted by the caller (it needs the zone).
    pub fn detail_bits(&self) -> Vec<String> {
        let mut bits = Vec::new();
        if !self.reason.is_empty() {
            bits.push(self.reason.clone());
        } else if !self.error.is_empty() {
            bits.push(self.error.clone());
        } else if !self.tier.is_empty() {
            bits.push(self.tier.clone());
        }
        if let Some(d) = self.days_returned {
            bits.push(format!("{} days returned", num(d)));
        }
        if let Some(b) = self.daily_budget {
            bits.push(format!("today {}/{}", num(self.daily_requests.unwrap_or(0.0)), num(b)));
        }
        bits
    }

    /// `label||id||"Weather source"` (`:46`).
    pub fn name(&self) -> String {
        if !self.label.is_empty() {
            self.label.clone()
        } else if !self.id.is_empty() {
            self.id.clone()
        } else {
            "Weather source".into()
        }
    }
}

/// The Weather & alerts card's model (`renderCtrlWeatherAlerts`, `:39-68`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WeatherAlerts {
    pub sources: Vec<WxSource>,
}

impl WeatherAlerts {
    /// `const list=Array.isArray(payload.sourceHealth)?payload.sourceHealth:(Array.isArray(payload.status)?payload.status:[])`
    /// (`:42`).
    pub fn from_value(v: &Value) -> WeatherAlerts {
        let list = v
            .get("sourceHealth")
            .and_then(Value::as_array)
            .or_else(|| v.get("status").and_then(Value::as_array));
        WeatherAlerts { sources: list.map(|a| a.iter().map(WxSource::from_value).collect()).unwrap_or_default() }
    }

    /// `healthy`/`stale` counts (`:42`).
    pub fn counts(&self) -> (usize, usize) {
        (self.sources.iter().filter(|s| s.ok).count(), self.sources.iter().filter(|s| s.freshness == "stale").count())
    }

    /// `Weather source health · ${healthy} active${stale?` · ${stale} stale`:""}` (`:44`).
    pub fn title(&self) -> String {
        let (healthy, stale) = self.counts();
        if stale > 0 {
            format!("Weather source health \u{00b7} {healthy} active \u{00b7} {stale} stale")
        } else {
            format!("Weather source health \u{00b7} {healthy} active")
        }
    }
}

/// One `provider.providers[]` row (`:118`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapProvider {
    pub name: String,
    pub label: String,
    pub styles: Vec<String>,
    pub last_error: String,
}

impl MapProvider {
    /// `` `${pr.label||pr.name} · ${(pr.styles||[]).join(", ")||"default"} · ${pr.lastError?`warning: ${pr.lastError}`:"healthy"}` ``
    /// (`:118`).
    pub fn line(&self) -> String {
        let name = if !self.label.is_empty() { self.label.clone() } else { self.name.clone() };
        let styles = if self.styles.is_empty() { "default".to_string() } else { self.styles.join(", ") };
        let state = if self.last_error.is_empty() { "healthy".to_string() } else { format!("warning: {}", self.last_error) };
        format!("{name} \u{00b7} {styles} \u{00b7} {state}")
    }
}

/// `GET /api/maps/status` (`renderCtrlMapCache`, `:85-120`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapCache {
    pub primary: String,
    pub primary_label: String,
    pub provider_error: String,
    pub providers: Vec<MapProvider>,
    pub prewarm_running: bool,
    pub prewarm_last_end: Option<i64>,
    pub last_result: Option<Value>,
    pub image_count: f64,
    pub image_max_files: Option<f64>,
    pub image_bytes: f64,
    pub image_max_bytes: f64,
    pub oldest_image: Option<i64>,
    pub image_location_count: f64,
    pub image_max_locations: Option<f64>,
    /// `imageStyleCounts` in the payload's own key order (`Object.entries`).
    pub style_counts: Vec<(String, f64)>,
    pub geocode_count: f64,
    pub tile_count: f64,
    pub tile_max_files: Option<f64>,
    pub tile_bytes: f64,
    pub tile_max_bytes: f64,
    pub oldest_tile: Option<i64>,
    pub newest_tile: Option<i64>,
}

impl MapCache {
    pub fn from_value(st: &Value) -> MapCache {
        let p = st.get("provider").cloned().unwrap_or(Value::Null);
        let pre = st.get("prewarm").cloned().unwrap_or(Value::Null);
        let n = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        let opt = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64);
        let stamp = |k: &str| st.get(k).and_then(Value::as_i64);
        let providers = p
            .get("providers")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|pr| MapProvider {
                        name: s(pr, "name"),
                        label: s(pr, "label"),
                        styles: pr.get("styles").and_then(Value::as_array).map(|s| s.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
                        last_error: s(pr, "lastError"),
                    })
                    .collect()
            })
            .unwrap_or_default();
        MapCache {
            primary: s(&p, "primary"),
            primary_label: s(&p, "primaryLabel"),
            provider_error: s(&p, "lastError"),
            providers,
            prewarm_running: pre.get("running").and_then(Value::as_bool).unwrap_or(false),
            prewarm_last_end: pre.get("lastEnd").and_then(Value::as_i64),
            last_result: pre.get("lastResult").cloned(),
            image_count: n(st, "imageCount"),
            image_max_files: opt(st, "imageMaxFiles"),
            image_bytes: n(st, "imageBytes"),
            image_max_bytes: n(st, "imageMaxBytes"),
            oldest_image: stamp("oldestImage"),
            image_location_count: n(st, "imageLocationCount"),
            image_max_locations: opt(st, "imageMaxLocations"),
            style_counts: st
                .get("imageStyleCounts")
                .and_then(Value::as_object)
                .map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.0))).collect())
                .unwrap_or_default(),
            geocode_count: n(st, "geocodeCount"),
            tile_count: n(st, "tileCount"),
            tile_max_files: opt(st, "tileMaxFiles"),
            tile_bytes: n(st, "tileBytes"),
            tile_max_bytes: n(st, "tileMaxBytes"),
            oldest_tile: stamp("oldestTile"),
            newest_tile: stamp("newestTile"),
        }
    }

    /// `` `Provider: ${p.primaryLabel||p.primary||"auto"} · ${p.lastError?"needs attention":"healthy"}` ``
    /// (`:92`).
    pub fn provider_line(&self) -> String {
        let name = if !self.primary_label.is_empty() {
            self.primary_label.clone()
        } else if !self.primary.is_empty() {
            self.primary.clone()
        } else {
            "auto".into()
        };
        let state = if self.provider_error.is_empty() { "healthy" } else { "needs attention" };
        format!("Provider: {name} \u{00b7} {state}")
    }
}

/// `fmtBytes(n)` (`control-ui.js:212-217`): GB/MB keep one decimal, KB rounds, bytes stay bare.
pub fn fmt_bytes(n: f64) -> String {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if n >= GB {
        format!("{:.1} GB", n / GB)
    } else if n >= MB {
        format!("{:.1} MB", n / MB)
    } else if n >= 1024.0 {
        format!("{} KB", js_round(n / 1024.0))
    } else {
        format!("{} B", num(n))
    }
}

/// A JS number as `String(n)` prints it: integers with no fraction, `-31251` not `-31251.0`.
pub fn num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// JS `Math.round` (half toward +inf).
pub fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn source_health_labels_follow_the_js_chain() {
        let w = WeatherAlerts::from_value(&json!({
            "sourceHealth": [
                {"label": "A", "ok": true, "freshness": "fresh", "status": "active"},
                {"label": "B", "ok": true, "freshness": "stale", "status": "active_stale"},
                {"label": "C", "ok": false, "status": "rate_limited"}
            ]
        }));
        assert_eq!(w.title(), "Weather source health \u{00b7} 2 active \u{00b7} 1 stale");
        assert_eq!(w.sources[0].label_state(), "Active \u{00b7} fresh");
        assert_eq!(w.sources[1].label_state(), "Active \u{00b7} stale");
        assert_eq!(w.sources[2].label_state(), "Rate limited");
    }

    #[test]
    fn source_detail_bits_prefer_reason_over_error_over_tier() {
        let src = WxSource::from_value(&json!({"reason": "quota", "error": "x", "tier": "primary", "daysReturned": 7, "dailyBudget": 500, "dailyRequests": 3}));
        assert_eq!(src.detail_bits().join(" \u{00b7} "), "quota \u{00b7} 7 days returned \u{00b7} today 3/500");
    }

    #[test]
    fn bytes_and_provider_lines_match_the_js_formatting() {
        assert_eq!(fmt_bytes(2097152.0), "2.0 MB");
        assert_eq!(fmt_bytes(1536.0), "2 KB");
        assert_eq!(fmt_bytes(12.0), "12 B");
        let m = MapCache::from_value(&json!({"provider": {"primary": "osm", "providers": [{"name": "osm", "styles": []}]}}));
        assert_eq!(m.provider_line(), "Provider: osm \u{00b7} healthy");
        assert_eq!(m.providers[0].line(), "osm \u{00b7} default \u{00b7} healthy");
    }
}
