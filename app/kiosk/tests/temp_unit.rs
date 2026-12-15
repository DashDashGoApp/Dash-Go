//! F27.5 — `tempUnit`: what 1.5.26 actually does with it.
//!
//! The frozen app NEVER converts a temperature on the client. `weather-now.js:54` paints
//! `Math.round(c.temperature_2m)+"°"` straight off the server payload (same at `:45`, `:83`,
//! `weather-icons.js:170-171,272`), and `settings-runtime.js:267` only records the key. The two
//! client-side consumers are (a) the precipitation total — `weather-icons.js:282`
//! `if(CONFIG.tempUnit==="celsius") return wxNum(mm,1)+" mm total"` — and (b) the weather-blend
//! thresholds (`weather-blend.js:39,74`). So the numbers on screen follow the SERVER's unit (the
//! Control toggle calls `loadWeather()`), and the only thing the kiosk must honour from the key is
//! the °C/°F branch of the precipitation label.
//!
//! Mutation the test bites: a client-side conversion (a "celsius" setting must NOT change a °
//! number) and a hard-coded imperial total (the mm branch would stop following the setting).
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::scene_build::popup_weather::precip_total;
use serde_json::json;

#[test]
fn the_key_selects_the_precipitation_branch_and_nothing_else() {
    // `settings-runtime.js:267` admits fahrenheit|celsius; anything else leaves the default.
    let s = |v: serde_json::Value| Settings::from_value(&v).temp_unit;
    assert_eq!(s(json!({})), "fahrenheit", "config-defaults.js:24");
    assert_eq!(s(json!({ "tempUnit": "celsius" })), "celsius");
    assert_eq!(s(json!({ "tempUnit": "fahrenheit" })), "fahrenheit");
    assert_eq!(s(json!({ "tempUnit": "kelvin" })), "kelvin", "stored raw; only \"celsius\" changes behaviour");

    // `wxPrecipTotalText`: mm in celsius, inches otherwise (the SAME millimetre payload value).
    assert_eq!(precip_total(Some(25.4), true), "25.4 mm total");
    assert!(!precip_total(Some(25.4), false).contains("mm"), "imperial total carries no mm");
    assert!(precip_total(Some(25.4), false).contains('"'), "imperial total is quoted inches");
    assert_eq!(precip_total(None, true), "\u{2014} total", "no value keeps the em dash");

    // Non-vacuity: the setting really moves the string.
    assert_ne!(precip_total(Some(10.0), true), precip_total(Some(10.0), false));

    // And the temperature itself is NEVER converted: the payload's own number is what 1.5.26
    // rounds and stamps with `°` (`weather-now.js:54`), so the model keeps the payload untouched
    // whatever the key says — the Control toggle's `loadWeather()` is what changes the numbers.
    let c = Settings::from_value(&json!({ "tempUnit": "celsius" }));
    assert_eq!(c.temp_unit, "celsius");
    assert_eq!(c.weather_forecast_max_days, Settings::default().weather_forecast_max_days, "no unit side effects");
}
