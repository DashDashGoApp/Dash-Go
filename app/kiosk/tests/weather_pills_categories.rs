#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX8b — the sidebar's UV and AQI pills must paint for EVERY category, not just the two the
//! style capture happened to render.
//!
//! 1.5.26 assigns `span.pill.<category>` (`weather-now.js:50-53`) from the value
//! (`uvCategory`/`aqiCategory`, `weather-now.js:1-17`) — five UV classes and six AQI classes.
//! They differ ONLY in `border-left-color` (`app/ui/css/dashboard/weather-alerts.css:64-69`);
//! everything else is the `.pill` base at `:59-63`. The committed style tables hold exactly
//! `span.pill.uv-high` and `span.aqi-mod.pill` (the capture payload's 6.4 / 55), so a build whose
//! values land in any other band had NOTHING to paint from and the pill vanished (owner report:
//! the dev device's `uv-low` + `aqi-good` never showed).
//!
//! For every category of both families, at both committed viewports (1920x1080 lite,
//! 1024x600 balanced, basic theme), this gate asserts on the built scene:
//!   * the pill's BOX is painted (and its owner is not reported in `missing_style`),
//!   * `border-left-color` is the CSS literal for that class (`weather-alerts.css:64-69`), to the
//!     8-bit step,
//!   * the other three borders, background, border widths and the text font equal the captured
//!     BASE `.pill`'s (same family),
//!   * the text run reads exactly `UV <n> <label>` / `AQI <n> <label>` (`weather-now.js:51-52`).
//! The two categories the capture DOES carry must stay byte-identical to `for_owner`'s entry —
//! the fallback may never move an exact hit.
//!
//! Paper/softmorning/daylight re-tint the pill background
//! (`app/ui/css/dashboard/sidebar-weather-messages.css:182-184`,
//! `html[data-theme="paper|softmorning|daylight"] .pill{background:rgba(20,28,34,0.045)}`);
//! that rule is asserted too (the pill's committed `bg` is a `literal` slot in
//! `fixtures/themes/slots_*.json`, so it is the one pill field the theme owns).
//!
//! Every case is reported, not just the first: the failure list names each band that does not
//! paint (that list IS the RED evidence on the pre-fix build).
use std::path::PathBuf;

use dashgo_kiosk::render::scene::Scene;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{
    box_paints, build_dashboard, data_from_payload, parse_color, text_fonts, text_runs, DashScene,
};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::{PaintStyle, StyleTable};
use serde_json::{Value, json};

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

/// A colour string -> its `[r, g, b]` at the CSS 8-bit step.
fn rgb8(s: &str) -> [i32; 3] {
    let c = parse_color(s);
    [c[0].round() as i32, c[1].round() as i32, c[2].round() as i32]
}

/// `uvCategory` bands (`weather-now.js:1-7`): (class, payload value, `UV <round> <label>`).
const UV: [(&str, f64, &str); 5] = [
    ("uv-low", 1.0, "UV 1 Low"),
    ("uv-mod", 4.4, "UV 4 Moderate"),
    ("uv-high", 6.4, "UV 6 High"),
    ("uv-vhigh", 9.0, "UV 9 Very High"),
    ("uv-ext", 11.5, "UV 12 Extreme"),
];

/// `aqiCategory` bands (`weather-now.js:9-17`): (class, payload value, `AQI <round> <label>`).
const AQI: [(&str, f64, &str); 6] = [
    ("aqi-good", 30.0, "AQI 30 Good"),
    ("aqi-mod", 75.0, "AQI 75 Moderate"),
    ("aqi-usg", 130.0, "AQI 130 Sensitive"),
    ("aqi-unh", 175.0, "AQI 175 Unhealthy"),
    ("aqi-vunh", 250.0, "AQI 250 Very Unhealthy"),
    ("aqi-haz", 350.0, "AQI 350 Hazardous"),
];

/// `weather-alerts.css:64-69` — the category literals, verbatim (plain hex, never `var(--…)`, so
/// they are theme-independent).
const CAT_COLOR: [(&str, &str); 11] = [
    ("uv-low", "#6fbf6f"),
    ("uv-mod", "#e0c84f"),
    ("uv-high", "#e0883f"),
    ("uv-vhigh", "#d8503f"),
    ("uv-ext", "#b06fd8"),
    ("aqi-good", "#6fbf6f"),
    ("aqi-mod", "#e0c84f"),
    ("aqi-usg", "#e0883f"),
    ("aqi-unh", "#d8503f"),
    ("aqi-vunh", "#a05fc8"),
    ("aqi-haz", "#8f3f4f"),
];

fn build(vp: (f64, f64), profile: &str, table: &StyleTable, rp: &mut Replay, uv: f64, aqi: f64) -> dashgo_kiosk::scene_build::DashBuild {
    let z = Zone::load_named("America/Chicago");
    let mut payload: Value = serde_json::from_slice(&std::fs::read(fix("payload/dash.json")).expect("payload")).expect("json");
    // The only inputs this gate moves: the pill value sources.
    payload["wx"]["daily"]["uv_index_max"][0] = json!(uv);
    payload["aqi"]["current"]["us_aqi"] = json!(aqi);
    let (vw, vh) = (vp.0 as u32, vp.1 as u32);
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vw}x{vh}.json")).to_str().expect("utf-8 path"));
    let app_path = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app_path);
    let wrap = fs.find_desc(&app_path, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] };
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    build_dashboard(&data, &seam, vp, profile, &clock, &z, &chrome, table, rp)
}

/// The `…>span.pill.<cat>[` fragment of a pill's owner key.
fn pill_owner(cat: &str) -> String {
    format!(">span.pill.{cat}[")
}

/// Every painted pill BOX for `cat` off the display list: `(owner, bg, border colours, widths)`.
fn pill_boxes(sc: &Scene, cat: &str) -> Vec<(String, [f32; 4], [[f32; 4]; 4], [f32; 4])> {
    let needle = pill_owner(cat);
    box_paints(sc).into_iter().filter(|(o, ..)| o.contains(&needle)).collect()
}

/// One category's painted facts vs the captured base pill and the CSS literal.
fn check_pill(sc: &Scene, missing: &[String], cat: &str, want: &str, cap: &PaintStyle) -> Result<(), String> {
    let boxes = pill_boxes(sc, cat);
    if boxes.len() != 1 {
        return Err(format!("{cat}: {} painted pill boxes (expected 1) — the pill is skipped", boxes.len()));
    }
    if missing.iter().any(|m| m.contains(&pill_owner(cat))) {
        return Err(format!("{cat}: the pill is reported in missing_style {missing:?}"));
    }
    let (owner, bg, bc, bw) = boxes.into_iter().next().unwrap();
    let lit = CAT_COLOR.iter().find(|(c, _)| *c == cat).map(|(_, v)| *v).ok_or_else(|| format!("{cat}: no CAT_COLOR entry"))?;
    let got = [bc[3][0], bc[3][1], bc[3][2]].map(|c| c.round() as i32);
    if got != rgb8(lit) {
        return Err(format!("{cat}: border-left-color {got:?} != {lit} {:?}", rgb8(lit)));
    }
    for i in 0..3 {
        if bc[i] != parse_color(&cap.border_color[i]) {
            return Err(format!("{cat}: border side {i} {:?} moved off the captured base {:?}", bc[i], cap.border_color[i]));
        }
    }
    if bg != parse_color(&cap.background_color) {
        return Err(format!("{cat}: background {bg:?} moved off the captured base {}", cap.background_color));
    }
    let widths = [0, 1, 2, 3].map(|i| cap.border_width[i] as f32);
    if bw != widths {
        return Err(format!("{cat}: border widths {bw:?} != captured base {widths:?}"));
    }
    // A wrapped pill paints one run per line; the source text is the runs joined by the spaces
    // the wrap consumed (the pill's text is plain space-separated words).
    let runs: Vec<String> = text_runs(sc).into_iter().filter(|(o, ..)| *o == owner).map(|(_, t, ..)| t).collect();
    if runs.join(" ") != want {
        return Err(format!("{cat}: pill text {:?} != {want:?}", runs.join(" ")));
    }
    let font = text_fonts(sc).into_iter().find(|(o, ..)| *o == owner).map(|(_, s, w, p)| (s, w, p));
    let want_font = (cap.font.family.clone(), cap.font.weight.parse().unwrap(), cap.font.size as f32);
    if font.as_ref() != Some(&want_font) {
        return Err(format!("{cat}: pill text font {font:?} != captured base {want_font:?}"));
    }
    Ok(())
}

/// The captured BASE `.pill` style of one family (both committed tables carry exactly one style
/// per family; the two families' styles agree on every field but `border-left-color`).
fn base<'a>(table: &'a StyleTable, sig: &str) -> &'a PaintStyle {
    table.for_signature(sig).unwrap_or_else(|e| panic!("{sig}: {e}"))
}

/// The captured owner key of the single element filed under `sig`.
fn captured_owner(table: &StyleTable, sig: &str) -> String {
    let mut owners: Vec<&String> = table.elements.iter().filter(|(_, s)| s.sig == sig).map(|(k, _)| k).collect();
    owners.sort();
    assert_eq!(owners.len(), 1, "exactly one captured owner for {sig}, got {owners:?}");
    owners[0].clone()
}

#[test]
fn every_uv_and_aqi_category_paints_its_pill() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut fails: Vec<String> = Vec::new();
    let mut cases = 0usize;
    for (wh, profile) in [("1920x1080", "lite"), ("1024x600", "balanced")] {
        let (vw, vh) = (wh[..4].parse().unwrap(), wh[5..].parse().unwrap());
        let table = StyleTable::load(&fix(&format!("styles_{wh}.json"))).expect("style table");
        let uv_base = base(&table, "span.pill.uv-high");
        let aqi_base = base(&table, "span.aqi-mod.pill");
        for (fam, list) in [("uv", &UV[..]), ("aqi", &AQI[..])] {
            for (cat, v, want) in list {
                // Keep the OTHER pill at a captured category so the layout is the shipped pair.
                let (uv, aqi) = if fam == "uv" { (*v, 75.0) } else { (6.4, *v) };
                let out = build((vw, vh), profile, &table, &mut rp, uv, aqi);
                let cap = if fam == "uv" { uv_base } else { aqi_base };
                cases += 1;
                if let Err(e) = check_pill(&out.scene, &out.missing_style, cat, want, cap) {
                    fails.push(format!("{wh} {profile} {e}"));
                }
                // The two categories the capture DOES carry must keep the CAPTURED owner key —
                // i.e. an exact hit, never the fallback path.
                let sig = match *cat {
                    "uv-high" => Some("span.pill.uv-high"),
                    "aqi-mod" => Some("span.aqi-mod.pill"),
                    _ => None,
                };
                if let Some(sig) = sig {
                    let want_owner = captured_owner(&table, sig);
                    let got = pill_boxes(&out.scene, cat).into_iter().map(|b| b.0).collect::<Vec<_>>();
                    if got != [want_owner] {
                        fails.push(format!("{wh} {profile} {cat}: built owner {got:?} != captured {sig} owner"));
                    }
                }
            }
        }
        // Each captured pill signature has exactly ONE captured element, and its entry is the
        // signature's own style (the fallback may never move an exact hit).
        for sig in ["span.pill.uv-high", "span.aqi-mod.pill"] {
            let hit = table.for_owner(&captured_owner(&table, sig)).unwrap();
            assert_eq!(base(&table, sig), hit, "{wh}: exact capture changed");
        }
    }
    assert!(fails.is_empty(), "{} of {cases} pill builds failed:\n  {}", fails.len(), fails.join("\n  "));
}

/// Paper/Soft Morning/Daylight re-tint the pill fill (`sidebar-weather-messages.css:182-184`);
/// the computed serialisation of a `0.045` alpha is `0.043` (`themepaint::fmt_alpha`, pinned
/// against dg-webkit 2.52.6). A captured category and a fallback category take it alike — one
/// rule, every pill.
#[test]
fn light_themes_re_tint_the_pill_background() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&fonts));
    let mut table = StyleTable::load(&fix("styles_1920x1080.json")).expect("style table");
    table.theme = "paper".into();
    let want = parse_color("rgba(20, 28, 34, 0.043)");
    let mut fails = Vec::new();
    for (uv, aqi, cats) in [(1.0, 30.0, ["uv-low", "aqi-good"]), (6.4, 75.0, ["uv-high", "aqi-mod"])] {
        let out = build((1920.0, 1080.0), "lite", &table, &mut rp, uv, aqi);
        for cat in cats {
            match pill_boxes(&out.scene, cat).as_slice() {
                [(_, bg, ..)] if *bg == want => {}
                [(_, bg, ..)] => fails.push(format!("{cat}: paper pill background {bg:?} != {want:?}")),
                other => fails.push(format!("{cat}: {} painted pill boxes", other.len())),
            }
        }
    }
    assert!(fails.is_empty(), "paper `.pill` background (sidebar-weather-messages.css:182-184):\n  {}", fails.join("\n  "));
}
