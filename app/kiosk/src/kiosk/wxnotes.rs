//! The weather day popup's `Source notes` card TEXTS — `appendWeatherSourceNotes`
//! (`app/ui/js/weather-review-notes.js:6-46`), the card `popup_weather` paints.
//!
//! The JS reads `WX._blend`: the blend statistics `weather-blend.js` attaches CLIENT-SIDE after
//! merging the providers (`weather-blend.js:249-269`). The server payload (`GET /api/weather`,
//! `data/model.rs::Weather::raw`) carries no `_blend`, and the kiosk does no client-side merge, so
//! this module produces NO notes unless the payload actually carries those statistics — the card
//! is then absent, exactly as the JS's own `if(!notes.length) return` (`:39`) leaves it. Nothing
//! is invented: every row below is a JS row, word for word, including the plural forms.
//!
//! The formatters are the JS ones the notes spell (`wxNum`/`wxDegree`/`wxPercent`/
//! `wxPrecipTotalText`, `weather-icons.js:18-23,270-284`), re-stated here because the popup body's
//! copies are private to that module.
use serde_json::Value;

/// A finite number from `v[key]`, else `None` (JS `Number.isFinite(+v)`).
fn n(v: &Value, k: &str) -> Option<f64> {
    v.get(k).and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// JS `wxNum(v, digits)`: `—` when not finite; an integral value prints with no decimal point,
/// else the fixed-point form with trailing zeros stripped.
fn num(v: Option<f64>, digits: usize) -> String {
    let Some(x) = v else { return "\u{2014}".into() };
    let f = 10f64.powi(digits as i32);
    let r = (x * f).round() / f;
    if (r - r.round()).abs() < 0.0001 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.digits$}").trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// `wxDegree(v)`: `Math.round(v) + "°"`.
fn deg(v: Option<f64>) -> String {
    match v {
        Some(x) => format!("{}\u{b0}", x.round() as i64),
        None => "\u{2014}".into(),
    }
}

/// `wxPercent(v)`: `wxNum(v, 1) + "%"`.
fn pct(v: Option<f64>) -> String { format!("{}%", num(v, 1)) }

/// `wxPrecipTotalText(v).replace(" total", "")` — the unit the note spells.
fn precip(v: &Value, k: &str) -> String {
    match n(v, k) {
        Some(mm) => format!("{}\"", num(Some(mm / 25.4), 2)),
        None => "\u{2014}".into(),
    }
}

/// Every note `appendWeatherSourceNotes` would push for `day`, in the JS's own order. An empty
/// list means "no blend statistics in this payload" — and therefore no card.
pub fn notes(raw: &Value, day: &str) -> Vec<String> {
    let Some(blend) = raw.get("_blend") else { return Vec::new() };
    let Some(b) = blend.get("daily").and_then(|d| d.get(day)) else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    if let Some(s) = raw.get("_sourceFallbackNote").and_then(Value::as_str) {
        out.push(s.to_string());
    }
    let count = |st: &Value, k: &str| st.get(k).and_then(Value::as_f64);
    if let (Some(c), Some(t)) = (count(b, "contributors"), count(b, "totalSources"))
        && c < t {
            out.push(format!("This day uses {} of {} available sources.", num(Some(c), 0), num(Some(t), 0)));
        }
    if let Some(s) = count(b, "staleExcluded").filter(|s| *s > 0.0) {
        out.push(format!("{} stale source{} excluded because fresh data was available.",
            num(Some(s), 0), if s == 1.0 { " was" } else { "s were" }));
    }
    if b.get("usedStaleFallback").and_then(Value::as_bool).unwrap_or(false) {
        out.push("Only stale provider data was available for this day.".into());
    }
    for (label, key) in [("High", "temperature_2m_max"), ("Low", "temperature_2m_min"),
        ("Feels", "apparent_temperature_max"), ("Wind", "wind_speed_10m_max"), ("UV", "uv_index_max")]
    {
        let Some(st) = b.get(key).filter(|v| v.is_object()) else { continue };
        let (c, dropped) = (count(st, "count"), count(st, "dropped").unwrap_or(0.0));
        if c.unwrap_or(0.0) > 1.0 && dropped > 0.0 {
            out.push(format!("{label}: {}/{} sources used, {} outlier{} ignored",
                num(count(st, "used"), 0), num(c, 0), num(Some(dropped), 0), if dropped == 1.0 { "" } else { "s" }));
        } else if st.get("method").and_then(Value::as_str) == Some("three-source median") {
            out.push(format!("{label}: a three-source disagreement was resolved with the median."));
        }
    }
    if let Some(t) = b.get("precipitation_sum").filter(|v| v.is_object())
        && count(t, "count").unwrap_or(0.0) > 1.0 && t.get("disagree").and_then(Value::as_bool).unwrap_or(false) {
            out.push(format!("Precipitation totals range from {} to {}; the median is shown.",
                precip(t, "min"), precip(t, "max")));
        }
    if let Some(p) = b.get("precipitation_probability_max").filter(|v| v.is_object()) {
        let c = count(p, "count").unwrap_or(0.0);
        if c > 1.0 && p.get("disagree").and_then(Value::as_bool).unwrap_or(false) {
            out.push(format!("Precipitation sources disagree: {}\u{2013}{} across {} sources; {} is shown.",
                pct(n(p, "min")), pct(n(p, "max")), num(Some(c), 0),
                if c >= 3.0 { "the median" } else { "the mean" }));
        }
    }
    if let Some(cur) = blend.get("current") {
        for (label, key, is_pct) in [("Temperature now", "temperature_2m", false),
            ("Feels now", "apparent_temperature", false), ("Humidity now", "relative_humidity_2m", true)]
        {
            let Some(st) = cur.get(key).filter(|v| v.is_object()) else { continue };
            let c = count(st, "count").unwrap_or(0.0);
            if c > 1.0 && st.get("disagree").and_then(Value::as_bool).unwrap_or(false) {
                let f = if is_pct { pct } else { deg };
                out.push(format!("{label}: {}\u{2013}{} across {} sources; the {} is shown.",
                    f(n(st, "min")), f(n(st, "max")), num(Some(c), 0),
                    st.get("method").and_then(Value::as_str).unwrap_or("median")));
            }
        }
    }
    if let Some(h) = blend.get("hourly") {
        let rows = count(h, "rows").unwrap_or(0.0);
        let sources = count(h, "sources").unwrap_or(0.0);
        if rows > 0.0 {
            let tail = if h.get("usedFallback").and_then(Value::as_bool).unwrap_or(false)
                || h.get("singleSource").and_then(Value::as_bool).unwrap_or(false)
            {
                " \u{2014} no shared timestamps, so one provider's hours are shown"
            } else {
                ""
            };
            out.push(format!("Hourly: {} hours from {} source{}{tail}.",
                num(Some(rows), 0), num(Some(sources), 0), if sources == 1.0 { "" } else { "s" }));
        }
    }
    out
}
