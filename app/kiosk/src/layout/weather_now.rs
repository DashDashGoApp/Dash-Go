//! `weather_now` — T3(C7b) port of the sidebar WEATHER content model: `renderWeather`
//! (`app/ui/js/weather-now.js:36-90`). Two trees are rebuilt exactly as the DOM would be:
//! * `#wxnow`: `[div.ico, div.big "N°", div.meta[b(desc), span.metrics[feels, wind(sep,text)],
//!   span(sub humidity), span.wxpills[pills…] (only when non-empty)]]` — or, for a null payload
//!   (FX75/Q30), the pre-data placeholder `div.meta > b "weather…"` and nothing else;
//! * `#wx14`: rows `div.wxday[ds{weatherDay,weatherIndex}, div.dd, div.ic, div.desc,
//!   div.temps[hi,lo]]` under the row limit `Math.min(configured, times.length,
//!   dockLimit>0 ? dockLimit : ∞)` — `configured = Math.max(1, Number(CONFIG.weatherForecastMaxDays)
//!   || 16)`, FX75 (Q27) excepted: 0 is the 1-day minimum, while a missing/invalid setting
//!   (""/"abc"/null/bool) keeps 16 and -5 clamps to 1; the C7a-proven limit
//!   `dashboardFitWeatherDayLimit` is consumed as a plain input — or the single
//!   `div.dashstate.warn` "catching up" node when the limit is 0 (`_weatherIndexByDay` then
//!   stays unset, recorded as null).
//! Out of scope here (by plan): icon SVG markup (T5 — only the icon KEY travels), box geometry
//! (C7c), the scroll-anchor/overscan calls (C6; guarded absent in the recorder subset), and
//! `weatherBindDelegatedOpen`'s tap binding (T4/T5 — its only content-visible effect, the
//! `data-weather-delegated` dataset write, is reproduced).
//!
//! Replay gate: `tests/layout_weather_now.rs` against `fixtures/layout/weather_now.json`
//! (recorder `record_weather_now.mjs`, TZ=America/Chicago, Date pinned 2026-03-14 local noon).

use serde_json::{Value, json};

use super::calendar::cal_dates::js_round;
use super::calendar::cal_wx::{Slot, js_num_str, js_to_number};
use super::weather_now_bits::*;

/// A fresh recorder-registry element (`document.createElement("div")`, never rendered into).
fn blank() -> Value {
    json!({"e": "div", "c": null, "kids": []})
}
fn leaf(e: &str, c: Option<&str>, txt: impl Into<String>) -> Value {
    json!({"e": e, "c": c, "txt": txt.into(), "kids": []})
}
fn node(e: &str, c: Option<&str>, kids: Vec<Value>) -> Value {
    json!({"e": e, "c": c, "kids": kids})
}
/// `el("div","ico"|"ic")` + `innerHTML=<svg>` — the recorder kept only the icon KEY (T5 scope).
fn icon_node(c: &str, key: &str) -> Value {
    json!({"e": "div", "c": c, "icon": key, "kids": []})
}

/// `WX.current[field]` (missing key -> hole, like a JS `undefined` read).
fn cur_field(wx: &Value, key: &str) -> Slot {
    wx.get("current").and_then(Value::as_object).and_then(|o| o.get(key)).map(Slot::from_json).unwrap_or(Slot::Missing)
}

/// `String(Math.round(v)) + suffix` — the `el("div","big",Math.round(t)+"°")` family
/// (`Math.round` = half toward +inf; `String(-0)` = "0").
fn rounded(v: &Slot, suffix: &str) -> String {
    format!("{}{}", js_num_str(js_round(v.to_number())), suffix)
}

/// `CONFIG.<k>` truthiness. The recorder harness resets CONFIG to its defaults and applies only
/// per-case overrides, so a missing cfg key is the shipped default (showUV/showAQI/mph/16).
fn cfg_slot(inp: &Value, k: &str, def: &Value) -> Slot {
    inp.get("cfg").and_then(|c| c.get(k)).map(Slot::from_json).unwrap_or_else(|| Slot::from_json(def))
}

/// `Math.max(1, Number(CONFIG.weatherForecastMaxDays) || 16)` (`weather-now.js:62`).
/// FX75 (Q27, owner-approved deliberate delta): `0` is a real setting — the minimum of ONE day —
/// not the 16-day default. 1.5.26's `|| 16` treats 0 as falsy, so a hand-edited 0 showed the
/// full 16 days. Only a value the setting cannot express (absent, null, bool, empty string,
/// non-numeric text) still falls back to 16; negatives clamp to the 1-day minimum as before.
fn forecast_days(slot: &Slot) -> f64 {
    let n = match slot {
        Slot::Num(n) => *n,
        Slot::Text(s) if !s.trim().is_empty() => js_to_number(s),
        _ => return 16.0,
    };
    if !n.is_finite() {
        return 16.0;
    }
    n.max(1.0)
}

/// `Math.round(c.relative_humidity_2m)` when the value is really a number.
/// 1.5.26 tests only `c.relative_humidity_2m != null` (`weather-now.js:49`), so `""` reaches
/// `Math.round("")` = 0 ("0% humidity") and a non-numeric string prints "NaN% humidity".
/// FX75 (Q29, owner-approved deliberate delta): only a finite number (or a numeric string)
/// produces the token; every other value renders "Humidity —", like `null` already does.
fn humidity(s: &Slot) -> Option<f64> {
    let n = match s {
        Slot::Num(n) => *n,
        Slot::Text(t) if !t.trim().is_empty() => js_to_number(t),
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// The pre-data `#wxnow` content. `app/index.html:44` mounts `<div class="loading">weather…</div>`
/// inside the empty block until the first payload paints it.
///
/// FX75 (Q30, owner-approved deliberate delta) reuses that wording through the description slot
/// (`div.meta > b "weather…"`) instead of a `.loading` div: `.loading` has no entry in any
/// committed style table (every capture had data), so a `.loading` node would paint nothing. The
/// description slot paints through the captured `.meta b` style, so the placeholder is visible and
/// carries no data values at all.
fn placeholder_now() -> Value {
    node("div", None, vec![node("div", Some("meta"), vec![leaf("b", None, "weather\u{2026}")])])
}

/// Replay `renderWeather()` for one recorded case; returns `{id, now, strip}` exactly as the
/// recorder serialized the fake DOM (tree = null when the element was absent from the registry).
/// `pinned_now_key` is the fixture's pinned clock day (the JS Date shim's `weatherLocalDateKey`).
pub fn render_weather(inp: &Value, pinned_now_key: &str) -> Value {
    let pres = &inp["pres"];
    let mut now = if pres["now"].as_bool().unwrap() { Some(blank()) } else { None };
    let mut strip =
        if pres["strip"].as_bool().unwrap() { Some(json!({"e": "div", "c": null, "kids": [], "idx": null})) } else { None };
    let wx = &inp["wx"];
    // FX75 (Q30, owner-approved deliberate delta): 1.5.26's `if(!WX)return;` (:37) leaves the
    // PREVIOUS weather on screen after a null payload (and a payload without `current` throws at
    // :38 before `replaceChildren`, with the same effect). The port keeps no stale copy — a null
    // payload rebuilds `#wxnow` — and now shows the pre-data placeholder instead of a blank block.
    // The strip keeps its empty (no rows, no `_weatherIndexByDay`) state either way.
    if wx.is_null() || !wx.get("current").is_some_and(Value::is_object) {
        if let Some(nowv) = now.as_mut() {
            *nowv = placeholder_now();
        }
        return json!({ "id": inp["id"], "now": now, "strip": strip });
    }

    // ---- #wxnow (weather-now.js:39-55)
    if let Some(nowv) = now.as_mut() {
        let (desc, icon) = wmo(&cur_field(wx, "weather_code"));
        let feels = match cur_field(wx, "apparent_temperature") {
            // `Number.isFinite(c.apparent_temperature)` is strict: a numeric STRING fails too.
            Slot::Num(n) if n.is_finite() => format!("Feels\u{a0}{}°", js_num_str(js_round(n))),
            _ => "Feels —".into(),
        };
        let hum = cur_field(wx, "relative_humidity_2m");
        let hum_txt = match humidity(&hum) {
            Some(v) => rounded(&Slot::Num(v), "% humidity"), // `Math.round(v) + "% humidity"`
            None => "Humidity —".into(),
        };
        let wind_unit = cfg_slot(inp, "windUnit", &json!("mph"));
        let wind = node(
            "span",
            Some("wx-metric-token wx-wind-token"),
            vec![
                json!({"e": "span", "c": "wx-metric-sep", "attrs": {"aria-hidden": "true"}, "txt": "·", "kids": []}),
                // JS source joins value and unit with U+00A0 (:48), like the Feels token (:45)
                json!({"t": format!("{}\u{a0}{}", rounded(&cur_field(wx, "wind_speed_10m"), ""), wind_unit.to_js_string())}),
            ],
        );
        let metrics = node("span", Some("sub wx-current-metrics"), vec![leaf("span", Some("wx-metric-token wx-feels-token"), feels), wind]);
        // pills (:51-52): `WX.daily && WX.daily.uv_index_max && cleanUv(x[0]) != null` — an
        // EMPTY array is truthy in JS, so its hole slot [0] decides via clean_uv (-> no pill).
        let daily = obj_field(wx, "daily");
        let mut pills: Vec<Value> = Vec::new();
        if cfg_slot(inp, "showUV", &json!(true)).truthy()
            && let Some(v) = daily.filter(|d| d.get("uv_index_max").and_then(Value::as_array).is_some()).and_then(|_| clean_uv(&arr_slot(daily, "uv_index_max", 0)))
        {
            let (lbl, cls) = uv_category(v);
            pills.push(leaf("span", Some(&format!("pill {cls}")), format!("UV {} {lbl}", js_num_str(js_round(v)))));
        }
        if cfg_slot(inp, "showAQI", &json!(true)).truthy() {
            let v = inp.get("aqi").and_then(|a| a.get("current")).and_then(|c| c.get("us_aqi")).map(Slot::from_json).and_then(|s| clean_aqi(&s));
            if let Some(v) = v {
                let (lbl, cls) = aqi_category(v);
                pills.push(leaf("span", Some(&format!("pill {cls}")), format!("AQI {} {lbl}", js_num_str(js_round(v)))));
            }
        }
        let mut meta_kids = vec![leaf("b", None, desc), metrics, leaf("span", Some("sub"), hum_txt)];
        if !pills.is_empty() {
            meta_kids.push(node("span", Some("wxpills"), pills)); // `if(pills.childNodes.length)`
        }
        *nowv = node("div", None, vec![
            icon_node("ico", icon),
            leaf("div", Some("big"), rounded(&cur_field(wx, "temperature_2m"), "°")),
            node("div", Some("meta"), meta_kids),
        ]);
    }

    // ---- #wx14 (weather-now.js:57-88)
    if let Some(stripv) = strip.as_mut() {
        let d = obj_field(wx, "daily"); // `WX.daily||{}`
        let times: Vec<Slot> = d
            .and_then(|dd| dd.get("time"))
            .and_then(Value::as_array)
            .map(|a| a.iter().map(Slot::from_json).collect())
            .unwrap_or_default();
        // FX75 (Q27): `Math.max(1, Number(cfg) || 16)` with 0 meaning the 1-day minimum.
        let configured = forecast_days(&cfg_slot(inp, "weatherForecastMaxDays", &json!(16.0)));
        let limit = inp["limit"].as_f64().unwrap_or(0.0);
        let mut n_f = configured.min(times.len() as f64);
        if limit > 0.0 {
            n_f = n_f.min(limit); // `inlineLimit>0 ? inlineLimit : Infinity` (C7a seam)
        }
        if !n_f.is_finite() {
            n_f = 0.0; // `if(!n)` treats NaN as 0 (no recorded cfg lands here)
        }
        stripv["ds"] = json!({"weatherDelegated": "1"}); // weatherBindDelegatedOpen :26
        let n = n_f.trunc() as usize;
        if n == 0 {
            stripv["kids"] = json!([node("div", Some("dashstate warn"), vec![
                leaf("div", Some("title"), "Today\u{2019}s forecast is catching up"),
                leaf("div", Some("detail"), "Cached days are from before today. Dash-Go is requesting a fresh forecast."),
            ])]);
        } else {
            // `WX._weatherLocalDay` lives on WX, not on WX.daily
            let local_key = local_day_key(
                &wx.get("_weatherLocalDay").map(Slot::from_json).unwrap_or(Slot::Missing),
                inp["pinnedNowKey"].as_str().unwrap_or(pinned_now_key),
            );
            let mut rows = Vec::with_capacity(n);
            let mut idx: Vec<(String, usize)> = Vec::new(); // `_weatherIndexByDay`: re-set key keeps the first slot, takes the last value
            for (i, day) in times.iter().take(n).enumerate() {
                let (desc, icon) = wmo_sidebar(&arr_slot(d, "weather_code", i));
                let dk = day.to_js_string(); // dataset/_weatherIndexByDay keys are the RAW dayKey
                idx.retain(|(k, _)| *k != dk);
                idx.push((dk.clone(), i));
                let mut row = node("div", Some("wxday"), vec![
                    leaf("div", Some("dd"), weather_day_label(day, &local_key)),
                    icon_node("ic", icon),
                    leaf("div", Some("desc"), desc),
                    node("div", Some("temps"), vec![
                        leaf("span", Some("hi"), rounded(&arr_slot(d, "temperature_2m_max", i), "°")),
                        leaf("span", Some("lo"), rounded(&arr_slot(d, "temperature_2m_min", i), "°")),
                    ]),
                ]);
                row["ds"] = json!({"weatherDay": dk, "weatherIndex": i.to_string()});
                rows.push(row);
            }
            stripv["kids"] = Value::Array(rows);
            let mut map = serde_json::Map::new();
            for (k, v) in idx {
                map.insert(k, json!(v));
            }
            stripv["idx"] = Value::Object(map);
        }
    }
    json!({"id": inp["id"], "now": now, "strip": strip})
}
