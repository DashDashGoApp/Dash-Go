//! The SHARED settings write path: `postSettings()` / `applySettings()`
//! (`app/ui/js/settings-runtime.js:249,316` at tag v1.5.26). Reconciled from F22d and F22e.
//!
//! Every Control surface that changes a runtime setting (Display's six cards, the Calendars page and
//! Settings' own rows) calls the SAME function, and 1.5.26's `postSettings` is not a patch: it sends
//! the **complete** settings object, rebuilt from the live `CONFIG` / `SETTINGS` globals, so the body
//! is identical no matter which switch the user flipped. The 35 fields, in the object literal's own
//! order (`:320-353`):
//!
//! ```text
//! clock24 weatherDetailMode alertsMutedUntil alertsDocked alertsDockedRank nightDimEnabled
//! showSeconds showInteractiveMaps mapImageStyle fontPreset weatherIconStyle seasonalDecor
//! calendarTextWeight calendarTextSize calendarTextFont clockTextSize clockTextWeight
//! clockTextFont weatherTextSize weatherTextWeight weatherTextFont messageTextSize
//! messageTextWeight messageTextFont showIsoWeekNumbers tempUnit rowHeight sidebarWidth
//! weeksAbove weeksBelow firstDayOfWeek displaySleepEnabled displaySleepOff displaySleepOn
//! allowPrivateWxApi
//! ```
//!
//! JSON.stringify keeps insertion order, so [`body`] writes the bytes by hand (like
//! `kiosk/calwrite_form.rs` `Form::body`) rather than through `serde_json::Value`, whose `Map` is a
//! BTreeMap and would re-sort them.
//!
//! Value rules, each quoted from the JS:
//! * `clock24: CONFIG.clock24` (`:320`) and `showSeconds: !!CONFIG.showSeconds` (`:326`) read
//!   `CONFIG`, whose stock values are `clock24:true` / `showSeconds:true` (`config-defaults.js:66,94`)
//!   and which `applySettings` refreshes with `!!s[k]` (`:263`); a document that omits the key
//!   therefore still sends `true`. The typed model carries those same defaults, so the raw key wins
//!   when present and the model value is the `CONFIG` fallback.
//! * `tempUnit: CONFIG.tempUnit||""` (`:344`): `CONFIG.tempUnit` is `fahrenheit` on a stock install
//!   (`config-defaults.js:24`) and `applySettings` only replaces it for the two valid names (`:255`),
//!   so a missing/empty document value resolves to the model's unit, never `""`.
//! * `nightDimEnabled: SETTINGS.nightDimEnabled!==false` (`:324`) — a missing/null value is ON.
//! * `weatherIconStyle`/`seasonalDecor`/`fontPreset` are `SETTINGS.x||CONFIG.x||default` (`:328-330`)
//!   where `SETTINGS` only ever holds a known name (`applySettings` validates against
//!   `WEATHER_ICON_STYLES`/`SEASONAL_DECOR_MODES`/`FONT_PRESETS`, `:266-268`), so an unknown raw name
//!   resolves to the documented default.
//! * `showInteractiveMaps` (`:327`), `showIsoWeekNumbers: !!SETTINGS.showIsoWeekNumbers` (`:338`),
//!   `displaySleepEnabled` (`:353`) — plain truthiness.
//! * `+(x)||default` (`:345-349`): unary `+` then `||`, so `0`/`NaN`/garbage fall back to the default
//!   (`rowHeight` 210, `sidebarWidth` 380, `weeksAbove` 2, `weeksBelow` 10, `firstDayOfWeek` 0).
//! * `calendarTextWeight`/`Size` and the six typography numbers pass through
//!   `dashboardTypographyNumber`, which keeps the value only when it is in the key's allowed set
//!   (`:75-78`) and otherwise returns the documented default.
//! * `*TextFont` is `dashboardTypographyEffectiveFont(key)` (`:85-88`): the per-area key only when it
//!   was marked explicit, otherwise `fontPreset`. `applySettings` marks a key explicit whenever the
//!   payload carries it (`:270`), so a patch that names it wins; this port takes that as its explicit
//!   signal, which reproduces the JS for every save the UI issues.
//! * `alertsMutedUntil||0` (`:322`) and `alertsDockedRank||0` (`:324`) — 0/absent become 0.
//! * A patch key OUTSIDE those 35 (`wx:monitor`'s `weatherAlerts`, `control-display-weather.js:44`;
//!   `wx:standard|expanded`'s `showUV`/`showAQI`) is not in the literal, so FX66-4 appends it AFTER
//!   the fixed 35 (see [`body`]); the route MERGES the body into `settings.json`
//!   (`http_routes_post.go:128-140`), so a key the kiosk neither models nor patches is never touched.
//!
//! `Settings::raw` is the settings.json document the loader kept, so the fields `model::Settings`
//! does not type (rowHeight, displaySleepOff, …) read from there; the CONFIG-defaulted fields read
//! the model, which carries `config-defaults.js`' stock values.
use serde_json::{Map, Value};

use super::auth::TOKEN_HEADER;
use super::http_auth::{self, Method};
use super::model::Settings;

/// `POST /api/settings` (`settings-runtime.js:334,344`).
pub const SETTINGS_PATH: &str = "/api/settings";

/// The five presets `FONT_PRESETS` knows (`:34-40`); `dashboardTypographyFont` maps anything else
/// to `default`.
const FONT_PRESETS: [&str; 5] = ["default", "system", "rounded", "readable", "mono"];
/// `WEATHER_ICON_STYLES` keys (`:43-49`); `applySettings` only stores a known name (`:267`).
const ICON_STYLES: [&str; 5] = ["soft", "bold", "outline", "contrast", "playful"];
/// `SEASONAL_DECOR_MODES` keys (`:50-54`); likewise (`:268`).
const DECOR_MODES: [&str; 3] = ["off", "subtle", "standard"];

/// The 35 keys the `postSettings` literal carries, in its own order (`:320-353`); a patch key outside
/// this set is appended after them (FX66-4).
const MODELLED: [&str; 35] = ["clock24", "weatherDetailMode", "alertsMutedUntil", "alertsDocked", "alertsDockedRank", "nightDimEnabled", "showSeconds", "showInteractiveMaps", "mapImageStyle", "fontPreset", "weatherIconStyle", "seasonalDecor", "calendarTextWeight", "calendarTextSize", "calendarTextFont", "clockTextSize", "clockTextWeight", "clockTextFont", "weatherTextSize", "weatherTextWeight", "weatherTextFont", "messageTextSize", "messageTextWeight", "messageTextFont", "showIsoWeekNumbers", "tempUnit", "rowHeight", "sidebarWidth", "weeksAbove", "weeksBelow", "firstDayOfWeek", "displaySleepEnabled", "displaySleepOff", "displaySleepOn", "allowPrivateWxApi"];

/// `JSON.stringify(payload)` (`settings-runtime.js:331`), key order included.
pub fn body(patch: &Map<String, Value>, current: &Settings) -> String {
    let g = Gate { patch, cur: current };
    let mut out = String::from("{");
    // (key, rendered JSON) in the literal's order. `push` keeps the commas honest.
    let mut add = |k: &str, v: String| {
        if out.len() > 1 {
            out.push(',');
        }
        out.push_str(&serde_json::to_string(k).unwrap_or_default());
        out.push(':');
        out.push_str(&v);
    };
    // `clock24: CONFIG.clock24` / `showSeconds: !!CONFIG.showSeconds` (`:320,326`).
    add("clock24", json_bool(g.bool_or("clock24", current.clock24)));
    add("weatherDetailMode", json_str(&g.str_or("weatherDetailMode", "expanded")));
    add("alertsMutedUntil", json_num(g.num_or("alertsMutedUntil", 0.0)));
    add("alertsDocked", json_bool(g.truthy("alertsDocked")));
    add("alertsDockedRank", json_num(g.num_or("alertsDockedRank", 0.0)));
    // `!== false`, not truthiness: a missing key is ON.
    add("nightDimEnabled", json_bool(g.get("nightDimEnabled") != Some(&Value::Bool(false))));
    add("showSeconds", json_bool(g.bool_or("showSeconds", current.show_seconds)));
    add("showInteractiveMaps", json_bool(g.truthy("showInteractiveMaps")));
    add("mapImageStyle", json_str(&g.str_or("mapImageStyle", "standard")));
    add("fontPreset", json_str(&g.choice("fontPreset", &FONT_PRESETS, "default")));
    add("weatherIconStyle", json_str(&g.choice("weatherIconStyle", &ICON_STYLES, "soft")));
    add("seasonalDecor", json_str(&g.choice("seasonalDecor", &DECOR_MODES, "off")));
    add("calendarTextWeight", json_num(g.allowed("calendarTextWeight", &[400.0, 600.0, 700.0, 800.0, 900.0], 700.0)));
    add("calendarTextSize", json_num(g.allowed("calendarTextSize", &[-1.0, -0.5, 0.0, 0.5, 1.0], 0.0)));
    add("calendarTextFont", json_str(&g.font("calendarTextFont")));
    add("clockTextSize", json_num(g.allowed("clockTextSize", &[-2.0, -1.0, 0.0, 1.0, 2.0], 0.0)));
    add("clockTextWeight", json_num(g.allowed("clockTextWeight", &[400.0, 500.0, 600.0, 700.0, 800.0], 600.0)));
    add("clockTextFont", json_str(&g.font("clockTextFont")));
    add("weatherTextSize", json_num(g.allowed("weatherTextSize", &[-2.0, -1.0, 0.0, 1.0, 2.0], 0.0)));
    add("weatherTextWeight", json_num(g.allowed("weatherTextWeight", &[400.0, 500.0, 600.0, 700.0, 800.0], 600.0)));
    add("weatherTextFont", json_str(&g.font("weatherTextFont")));
    add("messageTextSize", json_num(g.allowed("messageTextSize", &[-2.0, -1.0, 0.0, 1.0, 2.0], 0.0)));
    add("messageTextWeight", json_num(g.allowed("messageTextWeight", &[600.0, 700.0, 800.0, 850.0, 900.0], 800.0)));
    add("messageTextFont", json_str(&g.font("messageTextFont")));
    add("showIsoWeekNumbers", json_bool(g.truthy("showIsoWeekNumbers")));
    // `CONFIG.tempUnit||""`: the model's unit is the CONFIG fallback (`config-defaults.js:24`).
    add("tempUnit", json_str(&g.str_or("tempUnit", &current.temp_unit)));
    add("rowHeight", json_num(g.num_or("rowHeight", 210.0)));
    add("sidebarWidth", json_num(g.num_or("sidebarWidth", 380.0)));
    add("weeksAbove", json_num(g.num_or("weeksAbove", 2.0)));
    add("weeksBelow", json_num(g.num_or("weeksBelow", 10.0)));
    add("firstDayOfWeek", json_num(g.num_or("firstDayOfWeek", 0.0)));
    add("displaySleepEnabled", json_bool(g.truthy("displaySleepEnabled")));
    add("displaySleepOff", json_str(&g.str_or("displaySleepOff", "22:30")));
    add("displaySleepOn", json_str(&g.str_or("displaySleepOn", "06:00")));
    add("allowPrivateWxApi", json_bool(g.truthy("allowPrivateWxApi")));
    // FX66-4: a patched key the literal does not carry is FORWARDED, appended after the fixed 35 (whose
    // bytes and order do not move) — `wx:monitor`'s `weatherAlerts`, `wx:standard|expanded`'s
    // `showUV`/`showAQI`. The route merges the body, so an untouched key is never lost.
    for (k, v) in patch {
        if !MODELLED.contains(&k.as_str()) {
            add(k, v.to_string());
        }
    }
    out.push('}');
    out
}

/// `POST /api/settings` with that body and `X-Dashboard-Token` when a token is held
/// (`:344-346`; `api()` adds the header for every request, `control-api.js:62`).
///
/// Errors are the JS's own text: `api()` rejects with the payload's `error`, or `HTTP <status>`
/// when the server sent none (`control-api.js:64-67`); a 401 `locked` surfaces as `"locked"`.
/// `postSettings` treats every rejection as "could not save" (`:365`), so the caller shows it in
/// the console's message line and reverts the switch.
pub fn post(port: u16, token: Option<&str>, patch: &Map<String, Value>, current: &Settings) -> Result<(), String> {
    let b = body(patch, current);
    let headers: Vec<(&str, &str)> = match token {
        Some(t) if !t.is_empty() => vec![(TOKEN_HEADER, t)],
        _ => Vec::new(),
    };
    let resp = http_auth::send(port, Method::Post, SETTINGS_PATH, Some(b.as_bytes()), &headers, 1 << 20)
        .map_err(|e| e.0)?;
    if (200..300).contains(&resp.status) {
        return Ok(());
    }
    let json: Value = serde_json::from_slice(&resp.body).unwrap_or(Value::Null);
    match json.get("error").and_then(Value::as_str) {
        Some(e) if !e.is_empty() => Err(e.to_string()),
        _ => Err(format!("HTTP {}", resp.status)),
    }
}

/// The merged `CONFIG`/`SETTINGS` view: a patch value wins, then the stored document.
struct Gate<'a> {
    patch: &'a Map<String, Value>,
    cur: &'a Settings,
}

impl<'a> Gate<'a> {
    fn get(&self, key: &str) -> Option<&'a Value> {
        self.patch.get(key).or_else(|| self.cur.raw.get(key))
    }

    /// JS `!!x`.
    fn truthy(&self, key: &str) -> bool {
        match self.get(key) {
            None | Some(Value::Null) => false,
            Some(Value::Bool(b)) => *b,
            Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
            Some(Value::String(s)) => !s.is_empty(),
            Some(_) => true,
        }
    }

    /// A `CONFIG` boolean the model also carries: the document's value when present, else the
    /// model's (the `config-defaults.js` stock value `applySettings` would leave in place).
    fn bool_or(&self, key: &str, cur: bool) -> bool {
        match self.get(key) {
            Some(_) => self.truthy(key),
            None => cur,
        }
    }

    /// `x||default` for the string fields: absent and `""` both take the fallback.
    fn str_or(&self, key: &str, default: &str) -> String {
        match self.get(key) {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            _ => default.to_string(),
        }
    }

    /// A name out of a fixed table (`applySettings` never stores an unknown one, `:266-268`).
    fn choice(&self, key: &str, keys: &[&str], default: &str) -> String {
        let v = self.str_or(key, default);
        if keys.contains(&v.as_str()) {
            v
        } else {
            default.to_string()
        }
    }

    /// `+(x)||default` (`:341-352`).
    fn num_or(&self, key: &str, default: f64) -> f64 {
        let n = match self.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            Some(Value::Bool(b)) => {
                if *b {
                    1.0
                } else {
                    0.0
                }
            }
            _ => f64::NAN,
        };
        if !n.is_finite() || n == 0.0 {
            default
        } else {
            n
        }
    }

    /// `dashboardTypographyNumber(key, value)` (`:75-78`): the value only when the key's allowed
    /// set holds it, else the default (`Array.includes` is `===`, so `-0.5` needs the exact f64).
    fn allowed(&self, key: &str, set: &[f64], default: f64) -> f64 {
        let n = match self.get(key) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
            Some(Value::String(s)) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
            _ => f64::NAN,
        };
        if set.contains(&n) {
            n
        } else {
            default
        }
    }

    /// `dashboardTypographyEffectiveFont(key)` (`:85-88`) with the explicit set derived from the
    /// patch (`applySettings` marks a carried key explicit, `:270`).
    fn font(&self, key: &str) -> String {
        if self.patch.contains_key(key) {
            return font_choice(&self.str_or(key, ""));
        }
        font_choice(&self.str_or("fontPreset", "default"))
    }
}

/// `dashboardTypographyFont(value)` (`:126`): a known preset, else `default`.
fn font_choice(value: &str) -> String {
    if FONT_PRESETS.contains(&value) { value.to_string() } else { "default".to_string() }
}

fn json_bool(b: bool) -> String {
    if b { "true".into() } else { "false".into() }
}

/// A JS number literal: an integral value prints with no fraction (`210`, not `210.0`).
fn json_num(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(raw: Value) -> Settings {
        Settings { raw, ..Settings::default() }
    }

    /// The byte-for-byte body of a stock install's first save, keys in `JSON.stringify` order.
    #[test]
    fn the_body_is_the_js_object_literal_in_order() {
        let s = settings(json!({
            "clock24": true, "showSeconds": true, "nightDimEnabled": true,
            "rowHeight": 245, "sidebarWidth": 380, "weeksAbove": 2, "weeksBelow": 10,
            "weatherDetailMode": "expanded"
        }));
        let mut patch = Map::new();
        patch.insert("nightDimEnabled".into(), json!(false));
        let b = body(&patch, &s);
        assert_eq!(
            b,
            concat!(
                r#"{"clock24":true,"weatherDetailMode":"expanded","alertsMutedUntil":0,"#,
                r#""alertsDocked":false,"alertsDockedRank":0,"nightDimEnabled":false,"#,
                r#""showSeconds":true,"showInteractiveMaps":false,"mapImageStyle":"standard","#,
                r#""fontPreset":"default","weatherIconStyle":"soft","seasonalDecor":"off","#,
                r#""calendarTextWeight":700,"calendarTextSize":0,"calendarTextFont":"default","#,
                r#""clockTextSize":0,"clockTextWeight":600,"clockTextFont":"default","#,
                r#""weatherTextSize":0,"weatherTextWeight":600,"weatherTextFont":"default","#,
                r#""messageTextSize":0,"messageTextWeight":800,"messageTextFont":"default","#,
                r#""showIsoWeekNumbers":false,"tempUnit":"fahrenheit","rowHeight":245,"sidebarWidth":380,"#,
                r#""weeksAbove":2,"weeksBelow":10,"firstDayOfWeek":0,"displaySleepEnabled":false,"#,
                r#""displaySleepOff":"22:30","displaySleepOn":"06:00","allowPrivateWxApi":false}"#
            )
        );
    }

    /// `!== false` for night dim, and an ABSENT value stays ON (`settings-runtime.js:324`).
    #[test]
    fn night_dim_is_on_unless_explicitly_false() {
        let b = body(&Map::new(), &settings(json!({})));
        assert!(b.contains(r#""nightDimEnabled":true"#), "{b}");
        let b = body(&Map::new(), &settings(json!({"nightDimEnabled": null})));
        assert!(b.contains(r#""nightDimEnabled":true"#), "{b}");
    }

    /// `clock24:CONFIG.clock24` / `showSeconds:!!CONFIG.showSeconds` read the CONFIG defaults
    /// (`config-defaults.js:66,94`) when the document omits them; the document wins when present.
    #[test]
    fn config_booleans_fall_back_to_the_shipped_defaults() {
        let b = body(&Map::new(), &settings(json!({})));
        assert!(b.contains(r#""clock24":true"#), "{b}");
        assert!(b.contains(r#""showSeconds":true"#), "{b}");
        let off = settings(json!({"clock24": false, "showSeconds": false}));
        let b = body(&Map::new(), &off);
        assert!(b.contains(r#""clock24":false"#), "{b}");
        assert!(b.contains(r#""showSeconds":false"#), "{b}");
    }

    /// `+(x)||default`: 0, garbage and a missing key all fall back; a real number survives as an
    /// integer literal.
    #[test]
    fn numeric_fallbacks_are_the_unary_plus_or_chain() {
        let b = body(&Map::new(), &settings(json!({"rowHeight": 0, "sidebarWidth": "garbage", "weeksAbove": 3.5})));
        assert!(b.contains(r#""rowHeight":210"#), "{b}");
        assert!(b.contains(r#""sidebarWidth":380"#), "{b}");
        assert!(b.contains(r#""weeksAbove":3.5"#), "{b}");
    }

    /// `dashboardTypographyNumber` keeps only the allowed set's values (`:75-78`), and an unknown
    /// icon/decor/preset name resolves to its documented default (`:266-268,328-330`).
    #[test]
    fn typography_numbers_are_clamped_and_names_are_validated() {
        let b = body(&Map::new(), &settings(json!({"calendarTextWeight": 500, "clockTextSize": 3, "messageTextWeight": 850})));
        assert!(b.contains(r#""calendarTextWeight":700"#), "{b}");
        assert!(b.contains(r#""clockTextSize":0"#), "{b}");
        assert!(b.contains(r#""messageTextWeight":850"#), "{b}");
        let b = body(&Map::new(), &settings(json!({"calendarTextSize": -0.5})));
        assert!(b.contains(r#""calendarTextSize":-0.5"#), "{b}");
        let b = body(&Map::new(), &settings(json!({"weatherIconStyle": "neon", "seasonalDecor": "loud", "fontPreset": "fancy"})));
        assert!(b.contains(r#""weatherIconStyle":"soft""#), "{b}");
        assert!(b.contains(r#""seasonalDecor":"off""#), "{b}");
        assert!(b.contains(r#""fontPreset":"default""#), "{b}");
    }

    /// The effective font is `fontPreset` unless the patch itself names the key (`:85-88,270`).
    #[test]
    fn the_effective_font_follows_the_preset_until_the_key_is_patched() {
        let s = settings(json!({"fontPreset": "mono", "calendarTextFont": "rounded"}));
        let b = body(&Map::new(), &s);
        assert!(b.contains(r#""calendarTextFont":"mono""#), "{b}");
        let mut patch = Map::new();
        patch.insert("calendarTextFont".into(), json!("readable"));
        let b = body(&patch, &s);
        assert!(b.contains(r#""calendarTextFont":"readable""#), "{b}");
    }

    /// A pre-format change that names no typography key is a patch of ONE field and still ships all
    /// 35 — the JS rebuilds the whole payload every time.
    #[test]
    fn a_patch_of_one_field_still_carries_every_field() {
        let mut patch = Map::new();
        patch.insert("displaySleepOff".into(), json!("23:15"));
        let b = body(&patch, &settings(json!({})));
        assert_eq!(b.matches(',').count() + 1, 35, "{b}");
        assert!(b.contains(r#""displaySleepOff":"23:15""#), "{b}");
    }
}

/// FX66-4's own gates (`weatherAlerts` and every other unmodelled key), in their own file so this
/// one stays inside the 400-line guard.
#[cfg(test)]
#[path = "settings_post_roundtrip.rs"]
mod roundtrip;
