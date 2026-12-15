//! `map_state` — T3(C8b) port of the interactive-map state machine + embed-URL builder
//! (app/ui/js/map-interactive.js: constants `MAP_MIN_ZOOM`/`MAP_MAX_ZOOM`/`MAP_ZOOM_PRESETS`
//! :10-22, `mapClamp`/`mapCoord`/`mapEmbedUrl`/`mapEmbedStateUrl` :55-68, and the transitions
//! `setInteractiveMapQuery` / `mapResolveQuery` guard / `mapZoomBy` / `mapSetZoom` / `mapRecenter`
//! :138-166). State and URL ONLY — the map view itself stays a webview/embed (T5); nothing here
//! renders or fetches. Replay gate: `fixtures/layout/map_state.json` (`record_map_state.mjs`).
//!
//! 1.5.26 QUIRKS (all reproduced and fixture-asserted):
//! - `mapCoord(null)` is `Number.isFinite(Number(null))` = true, so the null coords of a fresh
//!   query pass the coord-form guard: `mapEmbedStateUrl` ALWAYS takes the coord form and a fresh
//!   open embeds `q=0.000000%2C0.000000`; the query-string embed branch is dead code.
//! - `mapZoomBy` adds `delta` with JS `+` BEFORE clamping: a string delta takes the concat path
//!   (`15 + "NaN"` -> "15NaN" -> ToNumber NaN -> zoom NaN); the UI only sends numbers.
//! - zoom NaN still produces a usable URL: `String(z || 15)` turns NaN into "15".
use super::js_string::{js_number_string, js_string as js_to_string};
use super::lists_ticker::{js_trim, js_truthy};
use super::radar::js_float_out;
use super::tier::js_number;
use serde_json::{Value, json};

pub const MAP_MIN_ZOOM: f64 = 3.0; // map-interactive.js:10
pub const MAP_MAX_ZOOM: f64 = 20.0; // :11
/// `MAP_ZOOM_PRESETS` (:12-18): label, zoom, title — the tool buttons call `mapSetZoom(preset.zoom)`.
pub const MAP_ZOOM_PRESETS: [(&str, f64, &str); 5] = [
    ("Wide", 8.0, "Wide area view"),
    ("City", 11.0, "City-level view"),
    ("Area", 14.0, "Neighborhood / local area view"),
    ("Street", 17.0, "Street-level view"),
    ("Close", 19.0, "Close-in detail view"),
];

/// `mapClamp` (:55): `Math.max(min, Math.min(max, n))` — NaN-propagating like JS Math.
pub fn map_clamp(n: f64, min: f64, max: f64) -> f64 {
    let m = if n.is_nan() || max.is_nan() { f64::NAN } else if max < n { max } else { n };
    if m.is_nan() || min.is_nan() { f64::NAN } else if m < min { min } else { m }
}

/// `Number(v)` extended over the full JSON domain (tier::js_number covers primitives; arrays go
/// through JS ToPrimitive: `[]` -> 0, single-element recurses, `[null]` -> 0 like `[null].toString()
/// === ""`, multi-element joins are never a valid number, objects are NaN).
pub fn js_num(v: &Value) -> f64 {
    match v {
        Value::Array(a) => match a.len() {
            0 => 0.0,
            1 => js_num(&a[0]),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
        other => js_number(other),
    }
}

/// `mapCoord` (:56): `Number.isFinite(Number(n))` — QUIRK: true for null (Number(null)===0).
pub fn map_coord(n: &Value) -> bool {
    js_num(n).is_finite()
}

/// JS `Number.prototype.toFixed(6)` for the finite domain (the coord form guards non-finite out;
/// |x| >= 1e21 falls back to ToString like the spec). Ties at the 6th decimal can only occur for
/// x = odd/128; ECMAScript picks the LARGER n (half toward +inf), unlike Rust's half-to-even.
pub fn js_tofixed6(x: f64) -> String {
    if x.is_nan() {
        return "NaN".to_string();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".to_string() } else { "-Infinity".to_string() };
    }
    if x == 0.0 {
        return "0.000000".to_string(); // -0 formats without the sign (x < 0 is false for -0)
    }
    if x.abs() >= 1e21 {
        return js_number_string(x);
    }
    let scaled = x * 1e6;
    let fl = scaled.floor();
    if scaled - fl == 0.5 {
        // exact tie: JS rounds toward +infinity
        let n = (fl + 1.0) as i128;
        let (sign, a) = if n < 0 { ("-", -n) } else { ("", n) };
        return format!("{sign}{}.{:06}", a / 1_000_000, a % 1_000_000);
    }
    format!("{:.6}", x)
}

/// application/x-www-form-urlencoded serialization exactly as URLSearchParams writes it:
/// space -> '+', `*-._` and alphanumerics stay, every other UTF-8 byte -> `%XX` uppercase.
pub fn form_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' | b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' => out.push(*b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// `mapEmbedUrl(q,z)` (:57-63): the old maps.google.com embed form with fixed param order.
pub fn map_embed_url(q: &Value, z: &Value) -> String {
    let qs = if js_truthy(q) { js_to_string(q) } else { String::new() }; // String(q||"")
    let zs = if js_truthy(z) { js_to_string(z) } else { "15".to_string() }; // String(z||15) — QUIRK: NaN -> "15"
    format!(
        "https://maps.google.com/maps?output=embed&q={}&z={}&hl=en&iwloc=addr",
        form_encode(&qs),
        form_encode(&zs)
    )
}

/// The mutable `MAP_STATE` (:19) as a value; every transition below mirrors the JS assignment order.
#[derive(Clone, Debug)]
pub struct MapState {
    pub query: String,
    pub label: Value,
    pub lat: Value,
    pub lon: Value,
    pub base_lat: Value,
    pub base_lon: Value,
    pub zoom: Value,
    pub seq: f64,
}

impl MapState {
    /// The initial/`setInteractiveMapQuery` reset shape (query/label/zoom/seq handled by the ops).
    pub fn fresh() -> Self {
        MapState {
            query: String::new(),
            label: json!(""),
            lat: Value::Null,
            lon: Value::Null,
            base_lat: Value::Null,
            base_lon: Value::Null,
            zoom: js_float_out(15.0),
            seq: 0.0,
        }
    }

    /// `setInteractiveMapQuery` (:145-152): full reset + seq bump. (The title/frame.src effects are
    /// `query ? "Google Maps" : "Map"` and url-on-query — exposed via `title`/`embed_state_url`.)
    pub fn set_query(&mut self, q: &Value) {
        let query = js_trim(&if js_truthy(q) { js_to_string(q) } else { String::new() });
        self.query = query.clone();
        self.label = json!(query);
        self.lat = Value::Null;
        self.lon = Value::Null;
        self.base_lat = Value::Null;
        self.base_lon = Value::Null;
        self.zoom = js_float_out(15.0);
        self.seq = (if self.seq.is_nan() || self.seq == 0.0 { 0.0 } else { self.seq }) + 1.0;
    }

    /// The awaited `mapResolveQuery` decision (:152-158, fetch/latency are outside the port):
    /// applies only while seq still matches AND res.ok AND m.ok AND both coords pass `mapCoord`.
    pub fn resolve(&mut self, seq: f64, res_ok: &Value, m: &Value) -> bool {
        if seq != self.seq || !js_truthy(res_ok) || !js_truthy(&m["ok"]) || !map_coord(&m["lat"]) || !map_coord(&m["lon"]) {
            return false;
        }
        let lat = js_num(&m["lat"]);
        let lon = js_num(&m["lon"]);
        self.lat = js_float_out(lat);
        self.lon = js_float_out(lon);
        self.base_lat = self.lat.clone();
        self.base_lon = self.lon.clone();
        self.label = if js_truthy(&m["label"]) { m["label"].clone() } else { json!(self.query) };
        true
    }

    /// `mapZoomBy` (:161-164): `(Number(zoom)||15) + delta` with JS `+` semantics — number
    /// addition for number deltas, string concat then ToNumber for string deltas (QUIRK), then
    /// the [3,20] clamp (NaN clamps to NaN).
    pub fn zoom_by(&mut self, delta: &Value) {
        let cur = js_number(&self.zoom);
        let cur = if cur.is_nan() || cur == 0.0 { 15.0 } else { cur };
        let z = match delta {
            Value::String(s) => js_number(&json!(format!("{}{}", js_number_string(cur), s))),
            d => cur + js_number(d),
        };
        self.zoom = js_float_out(map_clamp(z, MAP_MIN_ZOOM, MAP_MAX_ZOOM));
    }

    /// `mapSetZoom` (:165): `mapClamp(Number(level)||15, 3, 20)`.
    pub fn set_zoom(&mut self, level: &Value) {
        let n = js_number(level);
        let n = if n.is_nan() || n == 0.0 { 15.0 } else { n };
        self.zoom = js_float_out(map_clamp(n, MAP_MIN_ZOOM, MAP_MAX_ZOOM));
    }

    /// `mapRecenter` (:159-166 no-op guard + restore): base coords copied verbatim (no Number()).
    pub fn recenter(&mut self) {
        if !map_coord(&self.base_lat) || !map_coord(&self.base_lon) {
            return;
        }
        self.lat = self.base_lat.clone();
        self.lon = self.base_lon.clone();
    }

    /// `mapEmbedStateUrl` (:64-68): coord form whenever BOTH coords pass `mapCoord` — QUIRK:
    /// always, since null/0 both pass — `toFixed(6)` joined by ",".
    pub fn embed_state_url(&self) -> String {
        if map_coord(&self.lat) && map_coord(&self.lon) {
            let q = format!("{},{}", js_tofixed6(js_num(&self.lat)), js_tofixed6(js_num(&self.lon)));
            return map_embed_url(&json!(q), &self.zoom);
        }
        map_embed_url(&json!(self.query), &self.zoom)
    }

    /// The `mapUpdateFrame`/`setInteractiveMapQuery` title decision (:130, :149).
    pub fn title(&self) -> &'static str {
        if self.query.is_empty() { "Map" } else { "Google Maps" }
    }

    /// frame.src is only assigned while the query is truthy (`if(frame && MAP_STATE.query)`).
    pub fn frame_src(&self) -> Option<String> {
        if self.query.is_empty() { None } else { Some(self.embed_state_url()) }
    }

    /// The full recorded state object.
    pub fn dump(&self) -> Value {
        json!({
            "query": self.query, "label": self.label, "lat": self.lat, "lon": self.lon,
            "baseLat": self.base_lat, "baseLon": self.base_lon, "zoom": self.zoom, "seq": js_float_out(self.seq),
        })
    }
}
