//! `weather_now_bits` — the helper functions `renderWeather` calls, ported 1:1 from
//! `app/ui/js/weather-icons.js:82-93` (`wmo`/`wmoSidebar`, icon markup out of scope: the ports
//! return the icon KEY instead of the SVG), `app/ui/js/weather-blend.js:35-50`
//! (`clampWeatherValue` UV/AQI branches = `cleanUv`/`cleanAqi`), and the `weatherDayLabel` /
//! `FMT.wxDay` path (`app/ui/js/weather.js:25-28` + `data-core.js:88`, LOCALE pinned "en-US" at
//! `config-defaults.js:6` — no default-locale formatting anywhere in this surface).
//!
//! 1.5.26 quirks kept literal (each pinned by a `fixtures/layout/weather_now.json` case):
//! * `WMO[c]` is a JS object lookup: the code slot is stringified like a property key, so a
//!   numeric STRING `"61"` hits, `96.5`/unknown/`undefined` fall to `["—","cloud"]`, and -0 hits
//!   key "0" (`js_num_str` maps -0 -> "0").
//! * `wmoSidebar` overrides only 96 ("Storm + hail") and 99 ("Severe storms"); the current block
//!   uses `wmo`, so code 96 reads "Thunderstorm w/ hail" there but "Storm + hail" in a strip row.
//! * `cleanUv`/`cleanAqi` reject null/undefined/`""`, non-finite, and out-of-range
//!   (uv 0..=20, aqi 0..=500) but ACCEPT booleans via `Number()` (`true` -> 1).
//! * `uvCategory`/`aqiCategory` compare `Math.round(v)` (half toward +inf) at 2/5/7/10 and
//!   50/100/150/200/300.
//! * `weatherDayLabel` returns "Today" when `String(date||"").slice(0,10)` equals
//!   `weatherLocalDateKey(now)`; a non-ISO-string, non-Date `now` (and `_weatherLocalDay: ""` or
//!   garbage) silently falls back to the live clock — pinned by the fixture.

use serde_json::Value;

use super::calendar::cal_wx::{Slot, weather_date_key};

/// JS property-key coercion for `WMO[c]` / the sidebar `brief[c]` lookup.
pub fn js_object_key(s: &Slot) -> String {
    match s {
        Slot::Missing => "undefined".into(),
        Slot::Null => "null".into(),
        Slot::Bool(b) => b.to_string(),
        Slot::Num(n) => crate::layout::calendar::cal_wx::js_num_str(*n),
        Slot::Text(t) => t.clone(),
    }
}

/// `WMO` (`weather-icons.js:82-87`): code -> (description, icon key). Default miss entry
/// `["—","cloud"]` (the `wmo()` fallback).
pub fn wmo(code: &Slot) -> (&'static str, &'static str) {
    match js_object_key(code).as_str() {
        "0" => ("Clear", "sun"),
        "1" => ("Mostly clear", "partly"),
        "2" => ("Partly cloudy", "partly"),
        "3" => ("Overcast", "overcast"),
        "45" => ("Fog", "fog"),
        "48" => ("Rime fog", "fog"),
        "51" => ("Light drizzle", "drizzle"),
        "53" => ("Drizzle", "drizzle"),
        "55" => ("Heavy drizzle", "rain"),
        "61" => ("Light rain", "drizzle"),
        "63" => ("Rain", "rain"),
        "65" => ("Heavy rain", "rain"),
        "66" => ("Freezing rain", "rain"),
        "67" => ("Freezing rain", "rain"),
        "71" => ("Light snow", "snow"),
        "73" => ("Snow", "snow"),
        "75" => ("Heavy snow", "snow"),
        "77" => ("Snow grains", "snow"),
        "80" => ("Showers", "drizzle"),
        "81" => ("Showers", "rain"),
        "82" => ("Violent showers", "storm"),
        "85" => ("Snow showers", "snow"),
        "86" => ("Snow showers", "snow"),
        "95" => ("Thunderstorm", "storm"),
        "96" => ("Thunderstorm w/ hail", "storm"),
        "99" => ("Severe thunderstorm", "storm"),
        _ => ("—", "cloud"),
    }
}

/// `wmoSidebar` (`weather-icons.js:89-93`): the 96/99 brief overrides over `wmo`.
pub fn wmo_sidebar(code: &Slot) -> (&'static str, &'static str) {
    let k = js_object_key(code);
    if k == "96" {
        return ("Storm + hail", "storm");
    }
    if k == "99" {
        return ("Severe storms", "storm");
    }
    wmo(code)
}

/// `uvCategory` (`weather-now.js:1-8`).
pub fn uv_category(v: f64) -> (&'static str, &'static str) {
    let r = crate::layout::calendar::cal_dates::js_round(v);
    if r <= 2.0 {
        ("Low", "uv-low")
    } else if r <= 5.0 {
        ("Moderate", "uv-mod")
    } else if r <= 7.0 {
        ("High", "uv-high")
    } else if r <= 10.0 {
        ("Very High", "uv-vhigh")
    } else {
        ("Extreme", "uv-ext")
    }
}

/// `aqiCategory` (`weather-now.js:9-17`).
pub fn aqi_category(v: f64) -> (&'static str, &'static str) {
    let r = crate::layout::calendar::cal_dates::js_round(v);
    if r <= 50.0 {
        ("Good", "aqi-good")
    } else if r <= 100.0 {
        ("Moderate", "aqi-mod")
    } else if r <= 150.0 {
        ("Sensitive", "aqi-usg")
    } else if r <= 200.0 {
        ("Unhealthy", "aqi-unh")
    } else if r <= 300.0 {
        ("Very Unhealthy", "aqi-vunh")
    } else {
        ("Hazardous", "aqi-haz")
    }
}

/// `clampWeatherValue(v, "uv_index_max")` (`weather-blend.js:35-48` + `:49`): null/undefined/""
/// and non-finite -> null; keep 0..=20.
pub fn clean_uv(v: &Slot) -> Option<f64> {
    match v {
        Slot::Missing | Slot::Null => None,
        Slot::Text(t) if t.is_empty() => None,
        _ => {
            let n = v.to_number();
            if n.is_finite() && (0.0..=20.0).contains(&n) {
                Some(n)
            } else {
                None
            }
        }
    }
}

/// `cleanAqi` (`weather-blend.js:50`): same gate at 0..=500.
pub fn clean_aqi(v: &Slot) -> Option<f64> {
    match v {
        Slot::Missing | Slot::Null => None,
        Slot::Text(t) if t.is_empty() => None,
        _ => {
            let n = v.to_number();
            if n.is_finite() && (0.0..=500.0).contains(&n) {
                Some(n)
            } else {
                None
            }
        }
    }
}

/// `weatherLocalDateKey(now)` (`weather.js:5-9`) for the `WX._weatherLocalDay || new Date()`
/// argument: a string that starts `YYYY-MM-DD` slices to its first 10 chars; EVERYTHING else
/// (empty, garbage, a number, absent) reads the live clock — the fixture pins that clock.
pub fn local_day_key(now: &Slot, pinned_now_key: &str) -> String {
    if let Slot::Text(t) = now {
        let bytes = t.as_bytes();
        if bytes.len() >= 10 && bytes[..10].iter().enumerate().all(|(i, b)| match i {
            4 | 7 => *b == b'-',
            _ => b.is_ascii_digit(),
        }) {
            return t[..10].to_string();
        }
    }
    pinned_now_key.to_string()
}

/// `FMT.wxDay.format(new Date(key + "T00:00"))` — `Intl.DateTimeFormat("en-US",
/// {weekday:"short",month:"numeric",day:"numeric"})` serializes `EEE M/d` as "Wed, 3/25"
/// (en-US puts the weekday comma even in numeric patterns). `key` is the sliced
/// `YYYY-MM-DD`; the fixture only carries real calendar dates (V8 rejects out-of-range ISO
/// days, which would make the JS `format` throw), so an invalid key is a port-contract bug.
pub fn fmt_wx_day(key: &str) -> String {
    let b = key.as_bytes();
    let ok = b.len() == 10 && b[4] == b'-' && b[7] == b'-'
        && b.iter().enumerate().all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
    debug_assert!(ok, "fmt_wx_day: non-ISO key {key:?}");
    let y: i64 = key[0..4].parse().unwrap_or(0);
    let m: i64 = key[5..7].parse().unwrap_or(0);
    let d: i64 = key[8..10].parse().unwrap_or(0);
    let names = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let wd = crate::time::civil::weekday_of_epoch_day(crate::time::civil::days_from_civil(y, m, d)) as usize;
    format!("{}, {}/{}", names[wd % 7], m, d)
}

/// `weatherDayLabel(date, now)` (`weather.js:25-28`).
pub fn weather_day_label(date: &Slot, local_key: &str) -> String {
    let key = weather_date_key(date);
    if key == local_key {
        return "Today".into();
    }
    fmt_wx_day(&key)
}

/// One slot of a JSON array at index `i` (out-of-range / non-array -> hole, like JS).
pub fn arr_slot(obj: Option<&Value>, key: &str, i: usize) -> Slot {
    obj.and_then(|o| o.get(key))
        .and_then(Value::as_array)
        .and_then(|a| a.get(i))
        .map(Slot::from_json)
        .unwrap_or(Slot::Missing)
}

/// `WX.<field>` object slot (`Some(v)` when the property is a non-null object — JS `x && y`).
pub fn obj_field<'a>(wx: &'a Value, key: &str) -> Option<&'a Value> {
    wx.get(key).filter(|v| v.is_object())
}
