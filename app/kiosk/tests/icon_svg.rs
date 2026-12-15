#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F2c + G3 — the SVG icon lane: the WMO->icon table, the five 1.5.26 style sets, the style
//! fallback rules, the moon formula and the generated markup.
//!
//! G3's expectations are NOT hand-typed: `tools/gen_weather_icons.mjs` evaluates
//! `ui/js/weather-icons.js` under node and commits its own `weatherIconFor` output for every
//! style x key to `tests/fixtures/weather_icons_js.json` (5 styles x 9 keys = 45 strings) plus the
//! JS `WMO` table as `_wmo`. This test compares `icons::js_markup(style, key)` against those
//! strings BYTE-FOR-BYTE, and pins `icons::icon_key` to the fixture's WMO rows, so a table or the
//! re-assembled outer `<svg>` wrapper can never drift from the JS.
//! The moon expectations stay recorded from `weather-moon.js` under node (F2c).
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::icons::{self, Style};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, moon, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::feed_calendar::port_rect;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

/// The node-generated expectations (`tests/fixtures/weather_icons_js.json`).
fn fixture() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/weather_icons_js.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e} (run node tools/gen_weather_icons.mjs)", p.display()))).unwrap()
}

#[test]
fn every_wmo_code_maps_to_the_js_icon_key() {
    let f = fixture();
    let wmo = f["_wmo"].as_object().expect("fixture _wmo");
    let names: Vec<String> = wmo.keys().cloned().collect();
    for code_s in &names {
        let code: u16 = code_s.parse().expect("numeric WMO key");
        assert_eq!(icons::icon_key(code), wmo[code_s][1].as_str().expect("icon key"), "WMO[{code}]");
    }
    // `wmo(c)` falls back to `["—","cloud"]` for any code the table does not name (`:88`) — the
    // kiosk map names no extras either (JS parity is strict; 56/57/59 included).
    for code in 0u16..=200 {
        if !names.contains(&code.to_string()) {
            assert_eq!(icons::icon_key(code), "cloud", "unknown code {code}");
        }
    }
}

/// 5 styles x 9 keys = 45 byte-for-byte comparisons of the re-assembled 1.5.26 string against
/// node's own `weatherIconFor` output.
#[test]
fn every_style_and_key_renders_the_js_markup_byte_for_byte() {
    let f = fixture();
    let keys: Vec<&str> = f["_keys"].as_array().expect("fixture _keys").iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(keys, icons::KEYS.to_vec(), "fixture keys == icons::KEYS (JS insertion order)");
    let mut fixture_styles: Vec<&str> = f.as_object().expect("fixture object").keys().filter(|k| !k.starts_with('_')).map(|k| k.as_str()).collect();
    let mut rust_styles: Vec<&str> = icons::STYLES.iter().map(|s| s.key()).collect();
    fixture_styles.sort();
    rust_styles.sort();
    assert_eq!(fixture_styles, rust_styles, "fixture covers exactly the five WEATHER_ICON_STYLES");
    let mut compared = 0usize;
    for style in icons::STYLES {
        let mut bodies = std::collections::BTreeSet::new();
        for key in icons::KEYS {
            let want = f[style.key()][key].as_str().unwrap_or_else(|| panic!("fixture {}.{}", style.key(), key));
            assert_eq!(icons::js_markup(style, key), want, "{}.{key} != node's weatherIconFor", style.key());
            compared += 1;
            let art = icons::inner(style, key);
            assert!(art.starts_with('<'), "{}.{key}: art must be an element string", style.key());
            assert!(bodies.insert(art), "{}.{key}: duplicates another key's art", style.key());
        }
    }
    assert_eq!(compared, 45, "5 styles x 9 keys compared");
}

/// The 1.5.26 fallbacks (`weather-icons.js:74`, `settings-runtime.js:13,44-48`): missing, empty
/// or unknown styles select `soft` — at both the settings layer and the style layer. The key
/// fallback (`set[key]||set.cloud`, `:79`) draws the CLOUD OF THE SAME STYLE.
#[test]
fn unknown_or_missing_style_falls_back_to_soft() {
    for (name, want) in [("soft", Style::Soft), ("bold", Style::Bold), ("outline", Style::Outline), ("contrast", Style::Contrast), ("playful", Style::Playful)] {
        assert_eq!(Style::parse(name), want, "Style::parse({name:?})");
        assert_eq!(want.key(), name, "Style::key round-trip");
    }
    for bad in ["", "neon", "Soft", "outline ", "0"] {
        assert_eq!(Style::parse(bad), Style::Soft, "Style::parse({bad:?})");
    }
    for raw in [json!({}), json!({"weatherIconStyle": ""}), json!({"weatherIconStyle": "neon"}), json!({"weatherIconStyle": 7}), json!({"weatherIconStyle": null})] {
        let s = dashgo_kiosk::data::model::Settings::from_value(&raw);
        assert_eq!(s.weather_icon_style(), "soft", "settings.raw {raw}");
    }
    for name in ["soft", "bold", "outline", "contrast", "playful"] {
        let s = dashgo_kiosk::data::model::Settings::from_value(&json!({"weatherIconStyle": name}));
        assert_eq!(s.weather_icon_style(), name, "settings.raw weatherIconStyle={name}");
    }
    for style in icons::STYLES {
        assert_eq!(icons::inner(style, "nonsense"), icons::inner(style, "cloud"), "{}: unknown key -> cloud (`:79`)", style.key());
    }
}

#[test]
fn the_scene_wrapper_is_sized_in_px_not_1em() {
    // The wrapper is the CSS box, not `1em`: WebKit rasterized these at the computed px size
    // (the captures carry `height="68"`/`height="33.03125"`), so `page` takes the size.
    let s = icons::svg_style(3, 40.109375, Style::Soft);
    assert!(s.contains("width=\"40.109375\" height=\"40.109375\""), "{s}");
    assert!(s.contains("viewBox=\"0 0 24 24\""), "{s}");
    assert!(!s.contains("1em"), "{s}");
    assert!(s.contains(icons::inner(Style::Soft, "overcast")), "{s}");
}

/// G3 end-to-end: `weatherIconStyle = "outline"` in the settings JSON reaches the BUILT scene —
/// every 24x24 weather `<svg>` carries an outline key's art and no soft art leaked in.
#[test]
fn built_dashboard_with_outline_style_paints_outline_art() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let fix = |rel: &str| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel);
    let json_at = |rel: &str| -> Value {
        let p = fix(rel);
        serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
    };
    let payload = json_at("payload/dash.json");
    let table = StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table");
    // The app-shell seam, exactly as the S3b scene test takes it.
    let scene_path = fix("scenes/dash_1920x1080.json");
    let fs = FeedScene::load(scene_path.to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };

    let z = Zone::load_named("America/Chicago");
    let mut data = data_from_payload(&payload);
    data.settings.raw = json!({"weatherIconStyle": "outline"});
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let mut rp = Replay::new(load_faces(&fdir));
    let built = build_dashboard(&data, &seam, (1920.0, 1080.0), "lite", &clock, &z, &chrome, &table, &mut rp);

    let wx: Vec<&str> = built.scene.items.iter().filter_map(|i| i.svg_src()).filter(|s| s.contains("viewBox=\"0 0 24 24\"")).collect();
    assert!(wx.len() >= 6, "the built sidebar strip, now + visible wx14 rows: {} 24x24 svgs", wx.len());
    let outlines: Vec<&str> = icons::KEYS.iter().map(|k| icons::inner(Style::Outline, k)).collect();
    let softs: Vec<&str> = icons::KEYS.iter().map(|k| icons::inner(Style::Soft, k)).collect();
    for s in &wx {
        // The wrapper tag carries no '>' inside its attributes, so the art is the slice between
        // the first '>' and the last '</svg>' — pin it by equality, not containment (the outline
        // cloud's art is a substring of partly/fog/rain/...).
        let open = s.find('>').expect("svg tag close");
        let inner = &s[open + 1..s.rfind("</svg>").expect("svg close")];
        let hits = outlines.iter().filter(|a| **a == inner).count();
        assert_eq!(hits, 1, "exactly one outline key's art per icon: {s}");
        for soft_art in &softs {
            assert!(!s.contains(soft_art), "soft art leaked into the outline scene: {s}");
        }
    }
}

/// `moonPhaseAt(nowMs)` — node's output at five instants, 12 dp (`weather-moon.js:8-13`).
#[test]
fn moon_phase_matches_the_js_formula() {
    let cases: [(i64, f64); 5] = [
        (1795089600000, 0.326352969672), // 2026-11-19T12:00:00Z
        (1767225600000, 0.405474078786), // 2026-01-01T00:00:00Z
        (1749958200000, 0.637774388846), // 2025-06-15T03:30:00Z
        (1709251199000, 0.683272955735), // 2024-02-29T23:59:59Z
        (1817712488000, 0.193056243075), // 2027-08-08T08:08:08Z
    ];
    for (ms, want) in cases {
        let got = moon::phase_at(ms as f64);
        assert!((got - want).abs() < 5e-13, "{ms}: {got} != {want}");
        // `uid = "mp" + Math.round(p*10000)` (`:19`).
        let uid = (got * 10000.0).round() as i64;
        let want_uid = (want * 10000.0).round() as i64;
        assert_eq!(uid, want_uid, "{ms}: phase bucket");
    }
    // p is normalized into [0,1) for any finite instant before the epoch too (`:12`).
    assert!((0.0..1.0).contains(&moon::phase_at(-1.0)));
}

#[test]
fn moon_disc_carries_the_js_geometry() {
    let p = moon::phase_at(1795089600000.0); // the first instant above, full f64 precision
    let s = moon::svg(p, 84.0);
    assert!(s.starts_with("<svg viewBox=\"0 0 32 32\" width=\"84\" height=\"84\""), "{}", &s[..60]);
    assert!(s.contains("id=\"discmp3264\""), "phase bucket in every id");
    assert!(s.contains("r=\"14.08\""), "r = size*0.44, printed the way JS prints it");
    // litClip: waxing gibbous-ish side math at p<0.5 -> oS=1, iS=1 (`:32`).
    assert!(s.contains("M16,1.92 A14.08,14.08 0 0,1 16,30.08 A6.498601677298851,14.08 0 0,1 16,1.92 Z"), "litClip path == node's own output");
    assert!(s.contains("stroke=\"#c9d7ee\""), "terminator stroke at a non-cardinal phase");
    // New/full moons collapse the lit clip to a point / the full disc (`:30-31`).
    assert!(moon::svg(0.0, 84.0).contains("r=\"0.01\""));
    assert!(moon::svg(0.5, 84.0).contains("id=\"litmp5000\"><circle"));
}
