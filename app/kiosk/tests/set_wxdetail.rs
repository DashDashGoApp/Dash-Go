#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! `weatherDetailMode` drives the native sidebar — the Control card preference that 1.5.26
//! resolves into the two derived flags every renderer reads
//! (`settings-runtime.js:258-263`: `CONFIG.showUV = CONFIG.showAQI = mode==="expanded"`).
//!
//! Before this wiring the parsed `weatherDetailMode` string (`data/model.rs:147`) never reached
//! `layout/weather_now.rs:100,106`, whose `cfg_slot` gates the two `#wxnow` pills
//! (`weather-now.js:51-52`); the native sidebar always passed no `cfg`, so a `standard` device
//! still showed UV and AQI.
//!
//! Asserts:
//! (a) the resolver is the JS rule verbatim — the two names, case folding, the shipped default,
//!     and the legacy `showUV===false && showAQI===false` migration;
//! (b) `expanded` (default) paints the `span.wxpills` box with its UV/AQI pills, `standard`
//!     paints neither — and the default build is byte-identical to before the wiring (the pills
//!     were already there, so the frame must not move);
//! (c) a `weatherDetailMode`-only refresh dirties exactly the `weather` section.
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

use dashgo_kiosk::data::wxdetail::resolve_wx_detail;
use dashgo_kiosk::scene_build::text_runs;
use serde_json::json;

/// The pill runs of one build: the `span.pill` text under `span.wxpills` (UV/AQI).
fn pills(sc: &Scene) -> Vec<String> {
    text_runs(sc)
        .into_iter()
        .filter(|(owner, _, _, _)| owner.contains("span.wxpills"))
        .map(|(_, text, _, _)| text)
        .collect()
}

fn detail(s: &mut Settings, mode: &str) {
    let (m, uv, aqi) = resolve_wx_detail(&json!({ "weatherDetailMode": mode }));
    s.weather_detail_mode = m;
    s.show_uv = uv;
    s.show_aqi = aqi;
}

/// (a) The resolver is `settings-runtime.js:258-263`.
#[test]
fn weather_detail_mode_resolves_like_the_js() {
    // Missing / null / empty / 0 / false -> `|| SETTINGS.weatherDetailMode` -> "expanded".
    for v in [json!({}), json!({"weatherDetailMode": null}), json!({"weatherDetailMode": ""}), json!({"weatherDetailMode": 0})] {
        assert_eq!(resolve_wx_detail(&v), ("expanded".into(), true, true), "{v}: the shipped default");
    }
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "standard"})), ("standard".into(), false, false));
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "expanded"})), ("expanded".into(), true, true));
    // `.toLowerCase()`: the stored name is normalised, like SETTINGS/CONFIG in the browser.
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "STANDARD"})), ("standard".into(), false, false));
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "Expanded"})), ("expanded".into(), true, true));
    // Unknown name -> the legacy migration, and it is `===false` STRICT on BOTH flags.
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "weird", "showUV": false, "showAQI": false})), ("standard".into(), false, false));
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "weird", "showUV": false})), ("expanded".into(), true, true));
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": "weird", "showUV": false, "showAQI": true})), ("expanded".into(), true, true));
    // A non-string truthy value is stringified and is not a mode name either.
    assert_eq!(resolve_wx_detail(&json!({"weatherDetailMode": 5, "showUV": false, "showAQI": false})), ("standard".into(), false, false));
    // The settings JSON path reaches the same triple.
    let s = Settings::from_value(&json!({"weatherDetailMode": "standard"}));
    assert_eq!((s.weather_detail_mode.as_str(), s.show_uv, s.show_aqi), ("standard", false, false));
    let s = Settings::from_value(&json!({}));
    assert_eq!((s.weather_detail_mode.as_str(), s.show_uv, s.show_aqi), ("expanded", true, true));
}

/// (b) `standard` removes both pills from the painted sidebar; `expanded` keeps them.
#[test]
fn standard_drops_the_uv_and_aqi_pills() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let exp = build(&c, |_| {});
        let std = build(&c, |s| detail(s, "standard"));
        let pe = pills(&exp);
        assert!(pe.len() >= 2, "{wh}: the default build paints UV + AQI: {pe:?}");
        assert!(pe.iter().any(|p| p.starts_with("UV ")), "{wh}: UV pill present by default: {pe:?}");
        assert!(pe.iter().any(|p| p.starts_with("AQI ")), "{wh}: AQI pill present by default: {pe:?}");
        assert_eq!(pills(&std), Vec::<String>::new(), "{wh}: `standard` must paint no UV/AQI pill");
        // The pills themselves paint (`span.pill` boxes); `standard` removes every one.
        assert!(leaf(&exp, "span.pill").len() >= 4, "{wh}: the UV and AQI pills paint their boxes");
        assert!(leaf(&std, "span.pill").is_empty(), "{wh}: the standard build has no pill boxes");
        assert!(std.items.len() < exp.items.len(), "{wh}: removing the pill row must drop items");
    }
}

/// (b cont.) The default path is unchanged: an untouched settings payload IS `expanded`, and an
/// explicit `expanded` build is item-for-item identical to it (the pills already painted before
/// the mode was wired, so the captured frame must not move).
#[test]
fn default_expanded_is_byte_identical() {
    if !gated() {
        return;
    }
    // D52 Q16/Q17/Q18 (FX80): same witness as tests/geom_prefs.rs — 0xe6ff20d7be90cb49 ->
    // 0x40b7ae45ff8e4e8b @1920, 0xd2ebffa2f8249ec1 -> 0x6f17efe976a5d5e5 @1024 (one-line day
    // labels + the fixed 24-hour time column). Then FX81's narrow chip titles and FX92's chip line
    // budget move only the 1024 witness again: 617 items, 0x76df9c52d0a9e19e (proof and the old
    // numbers live in tests/geom_prefs.rs test (a)).
    // OT5-1 (D52 base flip): the 1920x1080 witness re-pins with tests/geom_prefs.rs (paint-only,
    // 638 items): 0x40b7_ae45_ff8e_4e8b -> 0x9b8f_40c4_31a0_93ce. 1024x600 is unchanged.
    // Soak fixround P1 (2026-12-08): hum-row text fix re-pins BOTH (delta evidence in
    // tests/geom_prefs.rs): 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea (1920),
    // 0xe8ad_a408_eb01_572c -> 0xc587_e5e9_182b_cfde (1024).
    // 2.1.2 re-pin: clamped agenda titles, delta evidence in tests/geom_prefs.rs.
    for (wh, pin) in [("1920x1080", 0x2c62_1c4d_bde6_7925u64), ("1024x600", 0x998a_ea9e_63c4_41b7u64)] {
        let c = ctx(wh);
        let d = build(&c, |_| {});
        assert_eq!(fold(&d), pin, "{wh}: the untouched build keeps its witness");
        assert_eq!(hashes(&d), hashes(&build(&c, |s| detail(s, "expanded"))), "{wh}: explicit expanded == default");
        // Legacy payloads that only carry the derived flags still resolve to the same frame.
        assert_eq!(hashes(&d), hashes(&build(&c, |s| { s.show_uv = true; s.show_aqi = true; })), "{wh}: flags on == default");
    }
}

/// (c) `weatherDetailMode` dirties exactly the weather section (a live save repaints the pills).
#[test]
fn mode_change_dirties_only_the_weather_section() {
    if !gated() {
        return;
    }
    use dashgo_kiosk::kiosk::scene::seam_from;
    use dashgo_kiosk::render::{load_faces, Replay};
    use dashgo_kiosk::scene_build::sections::DashboardBuilder;
    use dashgo_kiosk::time::tz::Zone;

    let c = ctx("1920x1080");
    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&c.payload);
    let epoch = z.utc_from_local(2026, 11, 19, 12, 34, 56);
    let seam = seam_from(&data, &z, epoch);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let mut b = DashboardBuilder::new();
    let mut refresh = |d: &dashgo_kiosk::data::DashboardData| -> Vec<&'static str> {
        let (_, dirty) = b.refresh(d, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, &mut rp);
        let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
        v.sort_unstable();
        v
    };
    assert!(refresh(&data).len() >= 6, "the first refresh after boot dirties (nearly) every section");
    assert_eq!(refresh(&data), Vec::<&str>::new(), "a no-change refresh must dirty nothing");
    detail(&mut data.settings, "standard");
    assert_eq!(refresh(&data), ["weather"], "the pills live only in the weather section");
    assert_eq!(refresh(&data), Vec::<&str>::new(), "the same mode must dirty nothing twice");
    detail(&mut data.settings, "expanded");
    assert_eq!(refresh(&data), ["weather"], "back to expanded dirties the weather section again");
}
