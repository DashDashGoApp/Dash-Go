// C7b gate: the sidebar WEATHER content model — renderWeather's #wxnow current block and the
// #wx14 strip (app/ui/js/weather-now.js:36-90 + weather-icons wmo/wmoSidebar + weather-blend
// cleanUv/cleanAqi + weather.js weatherDayLabel) — replayed exact (serde_json deep-equal, no
// tolerance) against fixtures/layout/weather_now.json, recorded by tools/recorder/
// record_weather_now.mjs from the real 1.5.26 bundle JS (TZ=America/Chicago, Date pinned to
// 2026-03-14 local noon, FMT.wxDay locale pinned en-US at config-defaults.js:6 — no
// default-locale formatting in this surface, so the container locale archive is not needed).
//
// Non-vacuity (asserted below, counts printed): every uv label appears; every aqi label appears;
// cleanUv/cleanAqi rejections are observed as pill absence; the falsy-0 maxDays quirk lands 14
// rows while maxDays 1 lands 1; the C7a dock limit 3 caps 14 days to 3 and 0 leaves 14; the
// "catching up" state and its null `_weatherIndexByDay` appear; "Today" and shifted labels both
// occur; NaN chips, the "0" of Math.round(-0.5), the sidebar 96/99 brief overrides, the
// string-code WMO hit, element-absence nulls and (recorded) WX-null untouched trees all occur. Cases listed in
// DELIBERATE_DELTAS are FX75 fixes: the fixture keeps the 1.5.26 output and the table pins the new one. One
// deliberate mutation (aqi_category boundary 50 -> 49) made this gate fail at recording time;
// see the commit notes.
use dashgo_kiosk::layout::weather_now::render_weather;
use serde_json::{Value, json};
use std::collections::BTreeSet;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/weather_now.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

fn texts(v: &Value, out: &mut Vec<String>) {
    if let Some(t) = v.get("txt").and_then(Value::as_str) {
        out.push(t.to_string());
    }
    if let Some(t) = v.get("t").and_then(Value::as_str) {
        out.push(t.to_string());
    }
    if let Some(kids) = v.get("kids").and_then(Value::as_array) {
        for k in kids {
            texts(k, out);
        }
    }
}
fn collect_icons(v: &Value, out: &mut BTreeSet<String>) {
    if let Some(i) = v.get("icon").and_then(Value::as_str) {
        out.insert(i.to_string());
    }
    if let Some(kids) = v.get("kids").and_then(Value::as_array) {
        for k in kids {
            collect_icons(k, out);
        }
    }
}
/// True if any "UV …"/"AQI …" pill text is present in the #wxnow tree.
fn has_pill(now: &Value, prefix: &str) -> bool {
    let mut tx = Vec::new();
    texts(now, &mut tx);
    tx.iter().any(|t| t.starts_with(prefix))
}
fn rows_of(want: &Value) -> usize {
    want["strip"]["kids"].as_array().map(|a| a.len()).unwrap_or(0)
}
fn short(v: &Value) -> String {
    v.to_string().chars().take(320).collect()
}

/// FX75 deliberate deltas: (case id, the recorded 1.5.26 projection, the FX75 projection).
/// A projection is a compact exact witness of the case's point — the `#wxnow`/`#wx14` trees are
/// far too large to inline. The replay fails if an UNLISTED case differs from its recorded
/// output, and fails if a LISTED case still equals it or misses its projected new value.
const DELIBERATE_DELTAS: &[(&str, &str, &str)] = &[
    // Q27: forecast days 0 means the 1-day minimum, not the 16-day default.
    ("maxd-0", "rows=14", "rows=1"),
    // Q29: an empty / non-numeric humidity renders the em-dash token, not "0%"/"NaN%".
    ("hum-empty", "0% humidity", "Humidity \u{2014}"),
    ("hum-nan", "NaN% humidity", "Humidity \u{2014}"),
    // Q30: a null payload shows the pre-data placeholder instead of a blank/untouched block.
    ("wx-null", "now.kids=0 desc= strip.kids=0", "now.kids=1 desc=weather\u{2026} strip.kids=0"),
];

/// See [`DELIBERATE_DELTAS`].
fn wx_projection(id: &str, out: &Value) -> String {
    match id {
        "maxd-0" => format!("rows={}", rows_of(out)),
        _ if id.starts_with("hum-") => {
            let mut tx = Vec::new();
            texts(&out["now"], &mut tx);
            tx.into_iter().find(|t| t.contains("umidity")).unwrap_or_else(|| panic!("no humidity token in {id}"))
        }
        "wx-null" => {
            let kids = out["now"]["kids"].as_array().map_or(0, |a| a.len());
            let desc = out["now"]["kids"].as_array()
                .and_then(|a| a.iter().find(|k| k.get("c").and_then(Value::as_str) == Some("meta")))
                .and_then(|m| m["kids"].as_array())
                .and_then(|k| k.first())
                .and_then(|b| b["txt"].as_str())
                .unwrap_or("")
                .to_string();
            format!("now.kids={kids} desc={desc} strip.kids={}", rows_of(out))
        }
        _ => panic!("no projection for delta {id}"),
    }
}
/// First differing JSON path (debug aid for mismatch reports).
fn diff<'a>(a: &'a Value, b: &Value, path: String, out: &mut Vec<String>) {
    if out.len() >= 3 {
        return;
    }
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                if let Some(p) = diff_path(&path, k) {
                    diff(&x[k], &y[k], p, out);
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: len {} vs {}", x.len(), y.len()));
            }
            for (i, (u, v)) in x.iter().zip(y.iter()).enumerate() {
                diff(u, v, format!("{path}[{i}]"), out);
            }
        }
        (u, v) if u != v => out.push(format!("{path}: got {u} want {v}")),
        _ => {}
    }
}
fn diff_path(path: &str, k: &str) -> Option<String> {
    Some(format!("{path}.{k}"))
}

/// FX75 (Q27): the forecast-days reader. 0 is the 1-day minimum; only a setting the file cannot
/// express falls back to 16, and negatives keep clamping to 1.
#[test]
fn forecast_days_zero_is_one_day() {
    let times: Vec<String> = (0..20).map(|i| format!("2026-03-{:02}", 1 + i)).collect();
    let wx = json!({ "current": {}, "daily": {
        "time": times,
        "weather_code": vec![0; 20],
        "temperature_2m_max": vec![60; 20],
        "temperature_2m_min": vec![40; 20],
    }});
    let rows = |cfg: Value| {
        let inp = json!({ "id": "q27", "pres": {"now": false, "strip": true}, "limit": null,
            "pinnedNowKey": "2026-03-01", "aqi": null, "cfg": cfg, "wx": wx });
        rows_of(&render_weather(&inp, "2026-03-01"))
    };
    assert_eq!(rows(json!({ "weatherForecastMaxDays": 0 })), 1, "0 = the 1-day minimum");
    assert_eq!(rows(json!({ "weatherForecastMaxDays": 1 })), 1);
    assert_eq!(rows(json!({ "weatherForecastMaxDays": 7 })), 7);
    assert_eq!(rows(json!({ "weatherForecastMaxDays": "7" })), 7, "a numeric string still coerces");
    assert_eq!(rows(json!({ "weatherForecastMaxDays": -5 })), 1, "a negative keeps the minimum");
    assert_eq!(rows(json!({ "weatherForecastMaxDays": 16 })), 16);
    // Missing / invalid settings keep the 1.5.26 default of 16.
    for v in [json!(null), json!(""), json!("abc"), json!(true)] {
        assert_eq!(rows(json!({ "weatherForecastMaxDays": v })), 16, "invalid maxDays {v} keeps 16");
    }
    assert_eq!(rows(json!({})), 16, "absent setting keeps 16");
    // The dock limit still caps whatever the setting says (:77 `inlineLimit`).
    let capped = json!({ "id": "q27", "pres": {"now": false, "strip": true}, "limit": 3,
        "pinnedNowKey": "2026-03-01", "aqi": null, "cfg": {"weatherForecastMaxDays": 0}, "wx": wx });
    assert_eq!(rows_of(&render_weather(&capped, "2026-03-01")), 1, "the 1-day setting stays 1 under a 3-row dock");
}

/// FX75 (Q29): the humidity token shows only for a real number; anything else is the em dash.
#[test]
fn humidity_token_hidden_unless_numeric() {
    let hum = |v: Value| {
        let inp = json!({ "id": "q29", "pres": {"now": true, "strip": false}, "limit": null,
            "pinnedNowKey": "2026-03-14", "aqi": null, "cfg": {},
            "wx": {"current": { "temperature_2m": 60, "apparent_temperature": 58, "wind_speed_10m": 3,
                "weather_code": 1, "relative_humidity_2m": v }}});
        let got = render_weather(&inp, "2026-03-14");
        let mut tx = Vec::new();
        texts(&got["now"], &mut tx);
        tx.into_iter().find(|t| t.contains("umidity")).expect("humidity token")
    };
    assert_eq!(hum(json!(65.4)), "65% humidity");
    assert_eq!(hum(json!(65)), "65% humidity");
    assert_eq!(hum(json!("65")), "65% humidity", "a numeric string still reads as a number");
    assert_eq!(hum(json!(0)), "0% humidity", "a real zero is a value");
    assert_eq!(hum(json!(-0.5)), "0% humidity", "Math.round(-0.5) = -0 -> \"0\"");
    // Missing / empty / non-numeric: the token is hidden (1.5.26 printed "0%"/"NaN%").
    for v in [json!(""), json!(" "), json!("abc"), json!("U"), json!(null), json!(true)] {
        assert_eq!(hum(v.clone()), "Humidity \u{2014}", "humidity {v} must render the em dash");
    }
    // A payload without the field at all is the same em dash.
    let inp = json!({ "id": "q29", "pres": {"now": true, "strip": false}, "limit": null,
        "pinnedNowKey": "2026-03-14", "aqi": null, "cfg": {}, "wx": {"current": {"temperature_2m": 60}} });
    let got = render_weather(&inp, "2026-03-14");
    let mut tx = Vec::new();
    texts(&got["now"], &mut tx);
    assert!(tx.iter().any(|t| t == "Humidity \u{2014}"), "missing field -> em dash, got {tx:?}");
}

/// FX75 (Q30): a null weather payload (or one with no `current` object) shows the block's pre-data
/// placeholder — never the previous readings, and never a NaN-junk block.
#[test]
fn null_weather_shows_the_placeholder() {
    let run = |wx: Value, now: bool| {
        let inp = json!({ "id": "q30", "pres": {"now": now, "strip": true}, "limit": null,
            "pinnedNowKey": "2026-03-14", "aqi": null, "cfg": {}, "wx": wx });
        render_weather(&inp, "2026-03-14")
    };
    for wx in [Value::Null, json!({}), json!({ "daily": {"time": ["2026-03-14"] } }), json!({ "current": null })] {
        let got = run(wx.clone(), true);
        assert_eq!(got["now"]["kids"].as_array().map(|k| k.len()), Some(1), "one placeholder child for wx={wx}");
        let mut tx = Vec::new();
        texts(&got["now"], &mut tx);
        assert_eq!(tx, vec!["weather\u{2026}".to_string()], "the placeholder carries only the placeholder wording");
        // No stale/junk values of any kind.
        for bad in ["NaN°", "NaN", "Feels", "Humidity", "% humidity"] {
            assert!(!tx.iter().any(|t| t.contains(bad)), "wx={wx} must not paint {bad}");
        }
        // The strip stays empty and untouched.
        assert_eq!(rows_of(&got), 0, "no forecast rows for wx={wx}");
        assert!(got["strip"]["ds"].is_null(), "no data-weather-delegated write for wx={wx}");
    }
    // With no #wxnow element present the tree stays absent (the recorder's null contract).
    let absent = run(Value::Null, false);
    assert!(absent["now"].is_null(), "an absent #wxnow stays absent");
    // The old behaviour is the delta: a stale-looking untouched tree was the recorded 1.5.26 value.
    let recorded = load();
    let (inp, want) = recorded["inputs"].as_array().unwrap().iter().zip(recorded["output"].as_array().unwrap())
        .find(|(i, _)| i["id"] == "wx-null").unwrap();
    assert_eq!(inp["wx"], Value::Null);
    assert_ne!(&run(Value::Null, true), want, "the null case must no longer equal the 1.5.26 output");
}

#[test]
fn weather_now_replays_exactly() {
    let fx = load();
    // Engine tag shape-checked only (the rig has more than one Node; task rule).
    assert!(fx["engine"].as_str().unwrap().starts_with("node v"), "engine: {}", fx["engine"]);
    assert_eq!(fx["tz"].as_str().unwrap(), "America/Chicago");
    assert_eq!(fx["pinnedNowKey"].as_str().unwrap(), "2026-03-14");
    let bo: Vec<&str> = fx["bundleOrder"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    for f in ["data-core.js", "weather-icons.js", "weather-blend.js", "weather-now.js", "weather.js"] {
        assert!(bo.contains(&f), "bundleOrder: {bo:?}");
    }
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert!(inputs.len() >= 170, "weather fixture too small: {}", inputs.len());
    assert_eq!(inputs.len(), output.len());

    let mut mism = vec![];
    let mut cap = |m: &mut Vec<String>, msg: String| {
        if m.len() < 25 {
            m.push(msg);
        }
    };
    // non-vacuity witnesses
    let mut uv_lbl: BTreeSet<String> = Default::default();
    let mut aqi_lbl: BTreeSet<String> = Default::default();
    let mut icons: BTreeSet<String> = Default::default();
    let mut wind_units: BTreeSet<String> = Default::default();
    let (mut uv_rej, mut aqi_rej, mut today_cnt, mut catchup, mut nan_chip, mut neg_half_zero) = (0, 0, 0, 0, 0, 0);
    let (mut brief96, mut brief99, mut str_code_hit, mut lim3_rows3, mut lim0_rows14, mut maxd1_rows1) = (false, false, false, false, false, false);
    let (mut idx_null, mut idx_last_wins, mut absent_null, mut wx_null_untouched) = (false, false, 0, false);
    let mut deltas = 0usize;
    let rows_total: usize;
    let mut acc = 0usize;

    for (i, (inp, want)) in inputs.iter().zip(output).enumerate() {
        let id = inp["id"].as_str().unwrap();
        let got = render_weather(inp, "2026-03-14");
        let delta = DELIBERATE_DELTAS.iter().find(|(cid, _, _)| *cid == id);
        if let Some((_, old, new)) = delta {
            assert_eq!(&wx_projection(id, want), old, "{id}: fixture no longer holds the 1.5.26 value");
            assert_eq!(&wx_projection(id, &got), new, "{id}: FX75 value");
            assert_ne!(&got, want, "{id}: listed delta still equals its 1.5.26 output");
            deltas += 1;
        } else if got != *want {
            let mut d = vec![];
            diff(&got, want, String::new(), &mut d);
            cap(&mut mism, format!("#{i} {id}: {}", d.join(" | ")));
        }
        // witnesses ride on the recorded output (proven equal to our render)
        let now = &want["now"];
        let strip = &want["strip"];
        let mut tx: Vec<String> = Vec::new();
        if !now.is_null() {
            texts(now, &mut tx);
            collect_icons(now, &mut icons);
        }
        for t in &tx {
            if let Some(rest) = t.strip_prefix("UV ") {
                uv_lbl.insert(rest.split(' ').skip(1).collect::<Vec<_>>().join(" "));
            }
            if let Some(rest) = t.strip_prefix("AQI ") {
                aqi_lbl.insert(rest.split(' ').skip(1).collect::<Vec<_>>().join(" "));
            }
            if t.starts_with("NaN") {
                nan_chip += 1;
            }
            if t == "0°" && id == "temp-neghalf" {
                neg_half_zero += 1;
            }
            if id.starts_with("wunit-") && !t.starts_with("Feels") && !t.starts_with("UV") && !t.starts_with("AQI") {
                if let Some(u) = t.split_once([' ', '\u{a0}']).map(|(_, u)| u) {
                    if u != "humidity" {
                        wind_units.insert(u.to_string());
                    }
                }
            }
        }
        // pill rejections observed as pill ABSENCE on cases that feed cleanUv/cleanAqi garbage
        if !now.is_null() {
            if id.starts_with("uv-") && ["N", "m0p5", "20p0001", "999", "null", "U", ""].iter().any(|x| id.ends_with(x) || id.ends_with(&format!("-{x}"))) {
                if !has_pill(now, "UV ") {
                    uv_rej += 1;
                }
            }
            if id.starts_with("aqi-") && ["N", "m1", "500p5", "null", "U", ""].iter().any(|x| id.ends_with(x) || id.ends_with(&format!("-{x}"))) {
                if !has_pill(now, "AQI ") {
                    aqi_rej += 1;
                }
            }
        }
        if !strip.is_null() {
            let kids = strip["kids"].as_array().unwrap();
            acc += kids.len();
            if kids.first().is_some_and(|k| k["c"].as_str() == Some("dashstate warn")) {
                catchup += 1;
                if strip["idx"].is_null() {
                    idx_null = true;
                }
            }
            for r in kids {
                collect_icons(r, &mut icons);
                match r["kids"][2]["txt"].as_str() {
                    Some("Storm + hail") => brief96 = true,
                    Some("Severe storms") => brief99 = true,
                    _ => {}
                }
                if r["kids"][0]["txt"].as_str() == Some("Today") {
                    today_cnt += 1;
                }
            }
            if id == "wmo-x-s61" && rows_of(want) == 1 {
                str_code_hit = true;
            }
            if id == "times-dup" && strip["idx"].get("2026-03-14").and_then(Value::as_i64) == Some(2) {
                idx_last_wins = true;
            }
        }
        if (id == "no-wxnow" || id == "none") && want["now"].is_null() {
            absent_null += 1;
        }
        if id == "wx-null" {
            // The RECORDED 1.5.26 tree (empty kids, untouched strip) — FX75's replacement is the
            // "wx-null" entry of DELIBERATE_DELTAS above.
            wx_null_untouched =
                now.is_object() && now["kids"].as_array().is_some_and(|a| a.is_empty()) && rows_of(want) == 0 && strip["ds"].is_null();
        }
        match id {
            "lim3-cfg16-t14" if rows_of(want) == 3 => lim3_rows3 = true,
            "lim0-cfg16-t14" if rows_of(want) == 14 => lim0_rows14 = true,
            "maxd-1" if rows_of(want) == 1 => maxd1_rows1 = true,
            _ => {}
        }
    }
    rows_total = acc;
    if !mism.is_empty() {
        panic!("{} mismatch(es), first {}:\n{}", mism.len(), mism.len(), mism.join("\n"));
    }
    // Non-vacuity.
    assert_eq!(uv_lbl, ["Extreme", "High", "Low", "Moderate", "Very High"].into_iter().map(String::from).collect(), "uv labels {uv_lbl:?}");
    assert_eq!(
        aqi_lbl,
        ["Good", "Hazardous", "Moderate", "Sensitive", "Unhealthy", "Very Unhealthy"].into_iter().map(String::from).collect(),
        "aqi labels {aqi_lbl:?}"
    );
    assert!(uv_rej >= 6, "uv pill rejections observed: {uv_rej}");
    assert!(aqi_rej >= 5, "aqi pill rejections observed: {aqi_rej}");
    assert!(catchup >= 4 && idx_null, "catch-up states: {catchup}, idx_null {idx_null}");
    assert!(today_cnt > 10, "Today labels: {today_cnt}");
    assert!(nan_chip > 5, "NaN chips: {nan_chip}");
    assert!(neg_half_zero == 1, "Math.round(-0.5) -> \"0°\" witness: {neg_half_zero}");
    assert!(brief96 && brief99, "sidebar 96/99 brief overrides");
    assert!(str_code_hit, "string weather_code WMO key hit");
    assert!(lim3_rows3 && lim0_rows14 && maxd1_rows1, "limits: {lim3_rows3}/{lim0_rows14}/{maxd1_rows1}");
    assert!(absent_null == 2 && wx_null_untouched, "presence nulls / recorded WX-null untouched tree");
    assert!(idx_last_wins, "_weatherIndexByDay last-wins");
    assert_eq!(deltas, DELIBERATE_DELTAS.len(), "every listed delta case was replayed");
    assert!(icons.len() >= 9, "icon keys seen: {icons:?}");
    assert!(wind_units.len() >= 7, "wind unit variants: {wind_units:?}");
    println!(
        "weather_now: {} cases, {rows_total} strip rows, uv labels {uv_lbl:?}, aqi labels {aqi_lbl:?}, {} distinct icons, {catchup} catch-up, {today_cnt} Today, {nan_chip} NaN chips",
        inputs.len(),
        icons.len()
    );
}
