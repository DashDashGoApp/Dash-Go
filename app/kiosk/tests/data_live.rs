//! Environment-gated integration test for the S1 data client against the REAL Go control
//! server on a synthetic `/tmp/dgrun-data` root (same scratch-root recipe as the capture
//! harnesses; started/stopped by `app/kiosk/tools/live_data_probe.sh`, which plants this
//! fixture). Skips (prints SKIP, passes) unless both env vars are set — never runs against a
//! real data root, and never starts the server itself.
//!
//! Env: DASHGO_KIOSK_LIVE_PORT=<port>  DASHGO_KIOSK_EXPECTED=<expected.json>
use dashgo_kiosk::data::load_dashboard;

fn env_gate() -> Option<(u16, serde_json::Value)> {
    let port: u16 = std::env::var("DASHGO_KIOSK_LIVE_PORT").ok()?.parse().ok()?;
    let path = std::env::var("DASHGO_KIOSK_EXPECTED").ok()?;
    let expected = serde_json::from_slice(&std::fs::read(path).expect("read expected.json")).expect("parse expected.json");
    Some((port, expected))
}

#[test]
fn live_dashboard_data_matches_planted_synthetic_payload() {
    let Some((port, x)) = env_gate() else {
        eprintln!("SKIP: set DASHGO_KIOSK_LIVE_PORT + DASHGO_KIOSK_EXPECTED (see tools/live_data_probe.sh)");
        return;
    };
    let d = load_dashboard(port);
    assert!(d.errors.is_empty(), "per-source errors kept: {:?}", d.errors.iter().map(|e| (e.source, e.detail.as_str())).collect::<Vec<_>>());

    // F3a2: the ACTIVE theme comes from config/config.local.js — only the slug, never the
    // synthetic private-looking decoys (homeName/lat/lon) planted around it.
    assert_eq!(d.theme, x["theme"].as_str().unwrap());

    // Settings: every typed field equals what we planted in config/settings.json.
    let s = &x["settings"];
    assert_eq!(d.settings.profile, s["profile"].as_str().unwrap());
    assert_eq!(d.settings.clock24, s["clock24"].as_bool().unwrap());
    assert_eq!(d.settings.show_seconds, s["showSeconds"].as_bool().unwrap());
    assert_eq!(d.settings.weeks_above, s["weeksAbove"].as_u64().unwrap());
    assert_eq!(d.settings.weeks_below, s["weeksBelow"].as_u64().unwrap());
    assert_eq!(d.settings.temp_unit, s["tempUnit"].as_str().unwrap());
    assert_eq!(d.settings.wind_unit, s["windUnit"].as_str().unwrap());
    assert_eq!(d.settings.weather_forecast_max_days, s["weatherForecastMaxDays"].as_u64().unwrap());
    assert_eq!(d.settings.show_uv, s["showUV"].as_bool().unwrap());
    assert_eq!(d.settings.show_aqi, s["showAQI"].as_bool().unwrap());
    assert_eq!(d.settings.font_preset, s["fontPreset"].as_str().unwrap());
    assert_eq!(d.settings.clock_text_font.as_deref(), s["clockTextFont"].as_str());

    // Weather: the V3-shaped synthetic payload served from the server's own weather cache.
    let wx = &x["wx"];
    assert_eq!(d.weather.weather_local_day, wx["_weatherLocalDay"].as_str().unwrap());
    let cur = wx.get("current").filter(|c| !c.is_null());
    assert_eq!(d.weather.current.is_some(), cur.is_some());
    if let (Some(c), Some(e)) = (&d.weather.current, cur) {
        for k in ["temperature_2m", "apparent_temperature", "wind_speed_10m", "relative_humidity_2m"] {
            assert_eq!(match k {
                "temperature_2m" => c.temperature_2m,
                "apparent_temperature" => c.apparent_temperature,
                "wind_speed_10m" => c.wind_speed_10m,
                _ => c.relative_humidity_2m,
            }, e[k].as_f64(), "wx.current.{k}");
        }
        assert_eq!(c.weather_code, e["weather_code"].as_i64().or_else(|| e["weather_code"].as_f64().map(|f| f as i64)));
    }
    let daily = &wx["daily"];
    assert_eq!(d.weather.daily.time, daily["time"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!(d.weather.daily.weather_code, daily["weather_code"].as_array().unwrap().iter().map(|v| v.as_i64().unwrap()).collect::<Vec<_>>());
    assert_eq!(d.weather.daily.temperature_2m_max, daily["temperature_2m_max"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());
    assert_eq!(d.weather.daily.temperature_2m_min, daily["temperature_2m_min"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());
    assert_eq!(d.weather.daily.uv_index_max, daily["uv_index_max"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>());

    // AQI: pill value from the server's aqi cache.
    assert_eq!(d.aqi.us_aqi, x["aqi"]["current"]["us_aqi"].as_f64());

    // Events: the events.cache.json (version 11) rows the dashboard renders from.
    let ev = x["events"].as_array().unwrap();
    assert_eq!(d.events.version, 11);
    assert_eq!(d.events.events.len(), ev.len(), "event count");
    for (i, e) in ev.iter().enumerate() {
        let got = &d.events.events[i];
        assert_eq!(got.title, e["title"].as_str().unwrap(), "event {i} title");
        assert_eq!(got.start_ms, e["start"].as_i64().unwrap(), "event {i} start");
        assert_eq!(got.end_ms, e["end"].as_i64(), "event {i} end");
        assert_eq!(got.all_day, e["allDay"].as_bool().unwrap_or(false), "event {i} allDay");
        assert_eq!(got.uid, e["uid"].as_str().unwrap_or(""), "event {i} uid");
        assert_eq!(got.app_owner, e["appOwner"].as_str().unwrap_or(""), "event {i} appOwner");
    }

    // Calendars / messages: counts + first texts equal the planted files.
    let cals = x["calendars"].as_array().unwrap();
    assert_eq!(d.calendars.len(), cals.len());
    for (i, c) in cals.iter().enumerate() {
        // The server may have regenerated the manifest from the planted .ics sources
        // (first /api/health); url+name are what GenerateManifest derives deterministically.
        assert_eq!(d.calendars[i].url, c["url"].as_str().unwrap(), "calendar {i} url");
        assert_eq!(d.calendars[i].name, c["name"].as_str().unwrap(), "calendar {i} name");
    }
    assert_eq!(d.messages.compliment_texts, x["complimentTexts"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>());
    assert_eq!(d.messages.cache_items.len() as u64, x["messageCacheItems"].as_u64().unwrap());
    assert_eq!(d.messages.temp_items.len() as u64, x["tempItems"].as_u64().unwrap());
    assert_eq!(d.messages.scheduled_items.len() as u64, x["scheduledItems"].as_u64().unwrap());

    // Server-computed sections: present and parsed (values are the server's, not planted).
    assert!(d.family_board.raw.is_object(), "family-board summary is a JSON object");
    assert!(d.todo_dock.raw.is_object(), "todo dock summary is a JSON object");
    assert!(d.health.raw.is_object(), "health is a JSON object");
}
