//! `cal_wx` — T3(C5b) port of the calendar's weather data path:
//! * `weatherDateKey` / `buildWeatherDateIndex` / `weatherDailyIndexFor` (`data-core.js:36-59`)
//! * `wxForDay` (`calendar-span-helpers.js:53-61`)
//! * `calendarWeatherSignature` (`calendar-grid.js:36-45`), slot-exact (supersedes C5a's
//!   plain-array `cal_sig::calendar_weather_signature`, which predates WX payload shapes).
//!
//! Proof: `tests/layout_cal_wx.rs` replays every case of `fixtures/layout/cal_wx.json`
//! (preset `cal-wx`, `tools/recorder/cal_wx_cases.mjs`). The fixture carries the synthetic WX
//! payloads in `scenes`, so the replay reads its inputs from the recorded file.
//!
//! Faithful-to-the-app decisions (each pinned by a fixture scene):
//! * `wxForDay` guards only `WX`/`WX.daily`: a `time` hit whose temperature slot is a hole gives
//!   `Math.round(undefined)` = NaN (`short`, `holes`). FX75 (Q6) is a DELIBERATE delta on top:
//!   the CHIP (`wx_chip`) requires a finite high AND low, so such a day shows no chip at all
//!   instead of 1.5.26's "NaN°".
//! * `Math.round` is half toward +inf; -0.5 rounds to -0 and `String(-0)` is "0".
//! * The chip reads no condition code (`codes` scene = same temps, other codes, same output).
//! * Date keys are `String(v||"").slice(0,10)`; the first index wins per key; empty keys never
//!   enter the index (`dup`, `mixedkeys`).
//! * A missing temperature ARRAY makes the JS throw (TypeError); payloads always carry both
//!   arrays, and the port treats a missing array as all-holes (NaN) instead of panicking.
use std::collections::HashMap;

use serde_json::{json, Value};

use crate::time::tz::Zone;

use super::cal_dates::{js_round, local_date_key};
use super::cal_sig::js_num;

/// One slot of a WX daily array. JS answers differently to a hole (`undefined`), `null`, a
/// number and a numeric string, so slots stay typed. The fixture spells a hole "U".
#[derive(Clone, Debug, PartialEq)]
pub enum Slot {
    Missing,
    Null,
    Bool(bool),
    Num(f64),
    Text(String),
}

impl Slot {
    pub fn from_json(v: &Value) -> Slot {
        match v {
            Value::Null => Slot::Null,
            Value::Bool(b) => Slot::Bool(*b),
            Value::Number(n) => Slot::Num(n.as_f64().unwrap()),
            Value::String(s) if s == "U" => Slot::Missing,
            Value::String(s) => Slot::Text(s.clone()),
            _ => Slot::Missing, // objects/arrays never appear in a WX slot
        }
    }
    /// JS truthiness.
    pub fn truthy(&self) -> bool {
        match self {
            Slot::Missing | Slot::Null => false,
            Slot::Bool(b) => *b,
            Slot::Num(n) => !(n.is_nan() || *n == 0.0),
            Slot::Text(s) => !s.is_empty(),
        }
    }
    /// JS `ToNumber` (what `Math.round` applies).
    pub fn to_number(&self) -> f64 {
        match self {
            Slot::Missing => f64::NAN,
            Slot::Null => 0.0,
            Slot::Bool(b) => *b as i32 as f64,
            Slot::Num(n) => *n,
            Slot::Text(s) => js_to_number(s),
        }
    }
    /// JS `String(v)` for the non-hole forms (holes/null are handled by `||""` at call sites).
    pub fn to_js_string(&self) -> String {
        match self {
            Slot::Missing => "undefined".into(),
            Slot::Null => "null".into(),
            Slot::Bool(b) => b.to_string(),
            Slot::Num(n) => js_num_str(*n),
            Slot::Text(s) => s.clone(),
        }
    }
}

/// JS `Number(string)`: trimmed; "" -> 0; decimal literals (incl. ".5", "1.", exponents);
/// "Infinity" with an optional sign; 0x/0o/0b integers; anything else NaN.
pub fn js_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    let radix = match body.get(..2) {
        Some("0x") | Some("0X") => 16,
        Some("0o") | Some("0O") => 8,
        Some("0b") | Some("0B") => 2,
        _ => 10,
    };
    if radix != 10 {
        // JS allows no sign on prefixed literals.
        if sign < 0.0 || t.starts_with('+') || body.len() == 2 {
            return f64::NAN;
        }
        return u128::from_str_radix(&body[2..], radix).map(|v| v as f64).unwrap_or(f64::NAN);
    }
    let ok = body.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-'));
    if !ok || body.starts_with(['e', 'E']) {
        return f64::NAN; // Rust would accept "inf"/"nan" words; JS does not
    }
    body.parse::<f64>().map(|v| sign * v).unwrap_or(f64::NAN)
}

/// JS `String(number)`: "NaN", "Infinity", -0 -> "0", integers without a fraction, else the
/// shortest round-trip form (`cal_sig::js_num`).
pub fn js_num_str(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if x == 0.0 {
        return "0".into();
    }
    if x.fract() == 0.0 && x.abs() < 1e21 {
        return format!("{}", x as i128);
    }
    js_num(x)
}

/// `weatherDateKey(v)` = `String(v||"").slice(0,10)`, counted in UTF-16 units. (A surrogate pair
/// straddling unit 10 would leave a lone surrogate in JS; it is dropped here — no date has one.)
pub fn weather_date_key(v: &Slot) -> String {
    let s = if v.truthy() { v.to_js_string() } else { String::new() };
    let mut units = 0;
    let mut out = String::new();
    for ch in s.chars() {
        units += ch.len_utf16();
        if units > 10 {
            break;
        }
        out.push(ch);
    }
    out
}

/// `buildWeatherDateIndex(times)`: first index wins, empty keys skipped.
pub fn build_weather_date_index(times: &[Slot]) -> HashMap<String, usize> {
    let mut index = HashMap::new();
    for (i, v) in times.iter().enumerate() {
        let key = weather_date_key(v);
        if !key.is_empty() {
            index.entry(key).or_insert(i);
        }
    }
    index
}

/// `WX.daily` as the calendar reads it. `None` arrays = the property is absent/not an array.
#[derive(Clone, Debug, Default)]
pub struct WxDaily {
    pub time: Option<Vec<Slot>>,
    pub hi: Option<Vec<Slot>>,
    pub lo: Option<Vec<Slot>>,
}

/// The WX global: `None` = `WX` null or `WX.daily` falsy (both make every reader bail).
#[derive(Clone, Debug, Default)]
pub struct Wx {
    pub daily: Option<WxDaily>,
    index: HashMap<String, usize>,
}

impl Wx {
    pub fn new(daily: Option<WxDaily>) -> Wx {
        let index = daily
            .as_ref()
            .and_then(|d| d.time.as_ref())
            .map(|t| build_weather_date_index(t))
            .unwrap_or_default();
        Wx { daily, index }
    }
    /// From an Open-Meteo-shaped `{daily:{time,temperature_2m_max,temperature_2m_min}}` value.
    pub fn from_json(wx: &Value) -> Wx {
        let d = &wx["daily"];
        if !(d.is_object()) {
            return Wx::new(None);
        }
        let arr = |k: &str| d[k].as_array().map(|a| a.iter().map(Slot::from_json).collect::<Vec<_>>());
        Wx::new(Some(WxDaily { time: arr("time"), hi: arr("temperature_2m_max"), lo: arr("temperature_2m_min") }))
    }
    /// `weatherDailyIndexFor(key)`: -1 on a miss (and whenever `daily`/`time` is unusable).
    pub fn daily_index_for(&self, key: &str) -> i64 {
        let k = weather_date_key(&Slot::Text(key.to_string()));
        self.index.get(&k).map(|&i| i as i64).unwrap_or(-1)
    }

    /// FX79: the DAILY WINDOW the browser's `WX` actually has. `weather-blend.js:257` builds the
    /// merged daily arrays from `Object.keys(byDate).sort().slice(0, Math.max(1, Number(
    /// CONFIG.weatherForecastMaxDays) || 16))`, so every reader of `WX.daily.time` — the `#wx14`
    /// strip (`weather-now.js:64`), `buildWeatherDateIndex` (`data-core.js:37-44`) that feeds
    /// `wxForDay` and therefore every calendar weather CHIP — sees at most that many days. The kiosk
    /// paints the server's own merge (sized by the server's provider config, up to 16), so it must
    /// cut the arrays here or a payload longer than the setting paints chips and strip rows past it.
    ///
    /// `days` is the resolved window (`GeomType::wx_forecast_days`, already >= 1); a payload shorter
    /// than the window comes back unchanged, which keeps the default build byte-identical.
    pub fn windowed(&self, days: i64) -> Wx {
        let Some(d) = self.daily.as_ref() else { return self.clone() };
        let n = days.max(1) as usize;
        let Some(time) = d.time.as_ref() else { return self.clone() };
        if time.len() <= n {
            return self.clone();
        }
        let cut = |a: &Option<Vec<Slot>>| a.as_ref().map(|v| v.iter().take(n).cloned().collect::<Vec<_>>());
        Wx::new(Some(WxDaily { time: cut(&d.time), hi: cut(&d.hi), lo: cut(&d.lo) }))
    }
}

fn slot_at(arr: &Option<Vec<Slot>>, i: usize) -> Slot {
    arr.as_ref().and_then(|a| a.get(i).cloned()).unwrap_or(Slot::Missing)
}

/// `wxForDay(day)` -> rounded (hi, lo); NaN survives (the app prints "NaN°").
pub fn wx_for_day(z: &Zone, wx: &Wx, day_ms: i64) -> Option<(f64, f64)> {
    let d = wx.daily.as_ref()?;
    let i = wx.daily_index_for(&local_date_key(z, day_ms));
    if i < 0 {
        return None;
    }
    let i = i as usize;
    Some((js_round(slot_at(&d.hi, i).to_number()), js_round(slot_at(&d.lo, i).to_number())))
}

/// FX75 (Q6, owner-approved deliberate delta): the day CHIP needs a real high AND low.
/// 1.5.26's `wxForDay` guards only `WX`/`WX.daily` (`calendar-span-helpers.js:53-61`), so a
/// `time` hit whose temperature slot is a hole renders `Math.round(undefined)` = NaN ("NaN°") and
/// a `null` slot renders `Math.round(null)` = 0 ("0°", a temperature the payload never reported).
/// Both chip painters (`cal_head::dnum_json` and `scene_build::calendar`) read the chip through
/// this function instead, so a day whose temperature is absent or non-finite carries no chip.
/// `wx_for_day` itself stays the faithful data-path port the replay gate pins.
pub fn wx_chip(z: &Zone, wx: &Wx, day_ms: i64) -> Option<(f64, f64)> {
    let d = wx.daily.as_ref()?;
    let i = wx.daily_index_for(&local_date_key(z, day_ms));
    if i < 0 {
        return None;
    }
    let (hi_s, lo_s) = (slot_at(&d.hi, i as usize), slot_at(&d.lo, i as usize));
    let (hi, lo) = (hi_s.to_number(), lo_s.to_number());
    let present = |s: &Slot| !matches!(s, Slot::Missing | Slot::Null);
    if !present(&hi_s) || !present(&lo_s) || !hi.is_finite() || !lo.is_finite() {
        return None;
    }
    Some((js_round(hi), js_round(lo)))
}

/// The chip as the recorder's DOM walker serialized it: `<span class="wx"><b>{hi}°</b>` then a
/// text node `/{lo}°` (classless children print as ":" + text).
pub fn chip_json(hi: f64, lo: f64) -> Value {
    json!({ "cls": "wx", "tags": ["B", "#text"],
        "kids": [format!(":{}\u{b0}", js_num_str(hi)), format!(":/{}\u{b0}", js_num_str(lo))] })
}

/// `calendarWeatherSignature()`. `max_days` is the raw `CONFIG.weatherForecastMaxDays` value.
pub fn weather_signature(wx: &Wx, weeks_above: i64, weeks_below: i64, max_days: &Slot) -> String {
    let Some(d) = wx.daily.as_ref() else { return "nowx".into() };
    let Some(time) = d.time.as_ref() else { return "nowx".into() };
    let cfg = max_days.to_number();
    let cap = if cfg.is_nan() || cfg == 0.0 { 16.0 } else { cfg }.max(1.0); // max(1, Number(v)||16)
    let n = (((weeks_above + 1 + weeks_below) * 7) as f64).min(time.len() as f64).min(cap);
    let temp = |arr: &Option<Vec<Slot>>, i: usize| -> String {
        // Math.round(arr && arr[i] || 0)
        let s = slot_at(arr, i);
        js_num_str(js_round(if s.truthy() { s.to_number() } else { 0.0 }))
    };
    let mut out = String::new();
    let mut i = 0usize;
    while (i as f64) < n {
        let t = slot_at(&d.time, i);
        let date = if t.truthy() { t.to_js_string() } else { String::new() };
        out.push_str(&format!("{}:{}/{};", date, temp(&d.hi, i), temp(&d.lo, i)));
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn number_and_string_conversions_follow_js() {
        assert_eq!(js_num_str(js_round(-0.5)), "0");
        assert_eq!(js_num_str(js_round(-1.5)), "-1");
        assert_eq!(js_num_str(106.0), "106");
        assert_eq!(js_num_str(f64::NAN), "NaN");
        assert_eq!(js_to_number(" 68.7 "), 68.7);
        assert_eq!(js_to_number(""), 0.0);
        assert!(js_to_number("abc").is_nan() && js_to_number("inf").is_nan() && js_to_number("1e").is_nan());
        assert_eq!(js_to_number("0x10"), 16.0);
        assert_eq!(js_to_number("-Infinity"), f64::NEG_INFINITY);
    }

    #[test]
    fn date_keys_slice_ten_utf16_units_and_first_index_wins() {
        assert_eq!(weather_date_key(&Slot::Text("2026-11-17T00:00+08:00".into())), "2026-11-17");
        assert_eq!(weather_date_key(&Slot::Num(20261115.0)), "20261115");
        assert_eq!(weather_date_key(&Slot::Num(0.0)), "");
        assert_eq!(weather_date_key(&Slot::Text("\u{1F300}\u{1F300}\u{1F300}\u{1F300}2026".into())).encode_utf16().count(), 10);
        let idx = build_weather_date_index(&[Slot::Text("2026-11-20".into()), Slot::Null, Slot::Text("2026-11-20".into())]);
        assert_eq!((idx.len(), idx["2026-11-20"]), (1, 0));
    }

    #[test]
    fn signature_bound_and_early_returns() {
        let wx = |time: Vec<Slot>| Wx::new(Some(WxDaily { time: Some(time), hi: Some(vec![]), lo: Some(vec![]) }));
        assert_eq!(weather_signature(&Wx::new(None), 2, 10, &Slot::Num(16.0)), "nowx");
        assert_eq!(weather_signature(&wx(vec![]), 2, 10, &Slot::Num(16.0)), "");
        let three = wx(vec![Slot::Text("a".into()), Slot::Null, Slot::Num(5.0)]);
        assert_eq!(weather_signature(&three, 0, 0, &Slot::Text("abc".into())), "a:0/0;:0/0;5:0/0;");
        assert_eq!(weather_signature(&three, 0, 0, &Slot::Num(1.5)), "a:0/0;:0/0;"); // i < 1.5 -> 2
    }
}
