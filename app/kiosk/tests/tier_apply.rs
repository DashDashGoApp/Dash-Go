//! F23-1 — the display TIER reaches the dashboard scene. 1.5.26 resolves `html[data-fit]` from
//! the viewport (`app/ui/js/preflight-fit.js:3-12`, re-checked at `dashboard-fit.js:25-35`), and
//! the dock controller then applies `dashboardFitState(tier, measure)` (`dashboard-fit.js:143-156`)
//! as the `#app` class string. The native scene used to hand `sidebar_layout` a hardcoded
//! `Classes::default()`, so EVERY tier painted the base column even when the viewport resolved to
//! `dense`/`min` (where 1.5.26 stacks the sidebar and hides `#weather`).
//!
//! Gate: `fixtures/layout/tier_apply_<tier>.json`, generated from the spec tag's own JS + CSS by
//! `tools/capture/tier_apply_cases.mjs` (the class strings are `dashboardFitState`'s output; the
//! per-viewport class expectation is the committed WebKit sidebar capture's `#app` class).
//! Mutations that must fail here: forcing `Classes::default()` in `scene_build/sidebar.rs`, and
//! reverting `lane_h` to viewport ratios.
use std::path::PathBuf;

use dashgo_kiosk::data::caltype::CalType;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::data::typography::{ClockType, WxType};
use dashgo_kiosk::layout::fit_dock::{DockMeasure, FitState, fit_state};
use dashgo_kiosk::layout::sidebar_geom::sb_sizes;
use dashgo_kiosk::layout::tier::fit_tier;
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::scene_build::icons::Style as IconStyle;
use dashgo_kiosk::scene_build::sidebar::{SideIn, sidebar_geom};
use dashgo_kiosk::scene_build::{DashScene, data_from_payload};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

const TIERS: [&str; 5] = ["xl", "base", "compact", "dense", "min"];

fn fixture(name: &str) -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/layout").join(name);
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn payload() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/dash.json");
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn measure(c: &Value) -> DockMeasure {
    let m = &c["measure"];
    let f = |k: &str| m[k].as_f64().unwrap();
    DockMeasure {
        sidebar: true,
        agenda: true,
        weather: true,
        clock: true,
        wxnow: true,
        column_width: f("columnWidth"),
        sidebar_height: f("sidebarHeight"),
        agenda_height: f("agendaHeight"),
        weather_height: f("weatherHeight"),
        clock_height: f("clockHeight"),
        current_weather_height: f("currentWeatherHeight"),
        sidebar_overflow: m["expectedSidebarOverflow"].as_bool().unwrap(),
    }
}

/// A 1.5.26 `#app` dock class string -> its three bits, in `dashboardFitApplyDockClasses` order.
/// The scene block stores either the bare "100" form or the capture's class list.
fn sig(s: &str) -> (bool, bool, bool) {
    if s.starts_with("fit-") {
        (s.contains("fit-dock-weather"), s.contains("fit-dock-sidebar"), s.contains("fit-stack"))
    } else {
        let b = s.as_bytes();
        (b[0] == b'1', b[1] == b'1', b[2] == b'1')
    }
}

#[test]
fn tier_ladder_and_fit_state_replay_from_the_spec_js() {
    for t in TIERS {
        let fx = fixture(&format!("tier_apply_{t}.json"));
        assert_eq!(fx["tier"].as_str().unwrap(), t);
        assert!(fx["engine"].as_str().unwrap().starts_with("node v"), "engine: {}", fx["engine"]);
        let (w, h) = (fx["viewport"]["w"].as_f64().unwrap(), fx["viewport"]["h"].as_f64().unwrap());
        // The tier's representative viewport resolves to the tier, on the spec ladder AND on the
        // sidebar module's copy of it (one ladder, two readers).
        assert_eq!(fit_tier(&json!(w), &json!(h)), t, "preflight ladder at {w}x{h}");
        assert_eq!(sb_sizes(w, h, 380.0).fit, t, "sb_sizes at {w}x{h}");

        // The whole preflight grid replayed, both copies of the ladder agreeing.
        for row in fx["ladder"].as_array().unwrap() {
            let (lw, lh) = (row["w"].as_f64().unwrap(), row["h"].as_f64().unwrap());
            assert_eq!(fit_tier(&json!(lw), &json!(lh)), row["tier"].as_str().unwrap(), "ladder {lw}x{lh}");
        }

        // `dashboardFitState(tier, measure)` -> class string, every recorded case.
        let mut seen = std::collections::BTreeSet::new();
        for c in fx["cases"].as_array().unwrap() {
            let st: &FitState = &fit_state(t, &measure(c));
            let want = c["classes"].as_str().unwrap();
            assert_eq!(st.class_sig(), want, "{t}/{}: class string", c["name"]);
            let s = &c["state"];
            for (got, key) in [
                (st.dock_weather, "dockWeather"), (st.dock_sidebar, "dockSidebar"), (st.stack, "stack"),
                (st.calendar_too_narrow, "calendarTooNarrow"), (st.weather_too_short, "weatherTooShort"),
                (st.agenda_too_short, "agendaTooShort"), (st.sidebar_too_short, "sidebarTooShort"),
            ] {
                assert_eq!(got, s[key].as_bool().unwrap(), "{t}/{}: {key}", c["name"]);
            }
            seen.insert(want.to_string());
        }
        // Non-vacuity: the dock-eligible tiers must fire more than one class string here.
        if t == "dense" || t == "min" {
            assert!(seen.len() >= 3, "{t}: decision never varies: {seen:?}");
        }
    }
}

/// The scene build's sidebar pass must carry the RESOLVED classes (1.5.26 applies them to `#app`
/// before the CSS lays the column out): under `fit-stack` the sidebar/agenda are `display:contents`
/// and `#weather` is `display:none`, so WebKit reports the full-width clock strip and a 0x0 weather
/// box (`sidebar_geom.rs` stack branch); under `fit-dock-sidebar` the weather column is hidden too.
#[test]
fn the_scene_sidebar_pass_applies_the_tier_classes() {
    let Ok(fdir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let z = Zone::load_named("America/Chicago");
    let payload = payload();
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let day = seam.pinned_day();
    let events: Vec<Value> = payload["events"].as_array().cloned().unwrap_or_default();
    let mut rp = Replay::new(load_faces(&fdir));

    for t in TIERS {
        let fx = fixture(&format!("tier_apply_{t}.json"));
        let (vw, vh) = (fx["viewport"]["w"].as_f64().unwrap(), fx["viewport"]["h"].as_f64().unwrap());
        let want = fx["scene"]["classes"].as_str().unwrap();
        let (dock_weather, dock_sidebar, stack) = sig(want);
        let inp = SideIn {
            pinned_day: &day,
            events: &events,
            wx: &payload["wx"],
            aqi: &payload["aqi"],
            clock: &clock,
            ct: ClockType::from_settings(&data.settings),
            wt: WxType::from_settings(&data.settings),
            cal: CalType::from_settings(&data.settings),
            geom: GeomType::from_settings(&data.settings),
            icon_style: IconStyle::parse(data.settings.weather_icon_style()),
            show_uv: data.settings.show_uv,
            show_aqi: data.settings.show_aqi,
            profile: "balanced",
        };
        let wx_tree = dashgo_kiosk::scene_build::sections_wx::weathered(&inp);
        let g = sidebar_geom(vw, vh, &z, 0, &inp, wx_tree, "html[0]>body[0]>div#app[4]", &mut rp);

        // The tier the column was sized for.
        assert_eq!(g.ab.sz.fit, t, "{t}: sidebar tier");
        // The RESOLVED state reached the layout, and it is 1.5.26's for this tier (`#app`'s
        // class string in the committed capture, or the provable "000" for capture-less xl).
        assert_eq!(
            (g.fit.dock_weather, g.fit.dock_sidebar, g.fit.stack),
            (dock_weather, dock_sidebar, stack),
            "{t}: resolved FitState vs the capture's #app classes ({want})"
        );
        let want_sig = format!("{}{}{}", dock_weather as u8, dock_sidebar as u8, stack as u8);
        assert_eq!(g.fit.class_sig(), want_sig, "{t}: class signature");
        // ...and the boxes are the ones those classes imply.
        if stack {
            assert_eq!(g.got.clock.r.w, vw, "{t}: fit-stack clock is the full-width strip");
            assert_eq!(g.got.weather.r.h, 0.0, "{t}: fit-stack hides #weather");
            assert_eq!(g.got.sidebar.r.h, 0.0, "{t}: fit-stack makes #sidebar display:contents");
        } else {
            assert_eq!(g.got.clock.r.w, g.ab.sz.sw, "{t}: normal column clock");
            assert!(g.got.weather.r.h > 0.0, "{t}: #weather lays out");
        }
        let weather_hidden = stack || (dock_sidebar && !stack);
        assert_eq!(g.got.weather.r.h == 0.0, weather_hidden, "{t}: #weather hidden under the dock classes");
    }
}

/// `#compliment{height:var(--compliment-height)}` (`responsive.css:167-172`): the long-standing
/// message lane height must be the RESOLVED tier's token, not a viewport ratio of another tier.
#[test]
fn the_lane_height_reads_the_resolved_tier() {
    use dashgo_kiosk::kiosk::scene::lane_h;
    for t in TIERS {
        let fx = fixture(&format!("tier_apply_{t}.json"));
        let vh = fx["viewport"]["h"].as_f64().unwrap();
        let token = fx["compliment"]["heightAtViewport"].as_f64().unwrap();
        assert!((lane_h(t, vh) - (token + 3.0)).abs() < 1e-9, "{t} @ {vh}px: lane {} vs token {token} + 3", lane_h(t, vh));
    }
    // The two committed captures' lane boxes: 127 px at 1080p base, 115 px at 600p compact.
    assert_eq!(lane_h("base", 1080.0), 127.0);
    assert_eq!(lane_h("compact", 600.0), 115.0);
    // xl is a clamp(124px, 12vh, 200px): the height term only bites above ~1033 px.
    for (vh, want) in [(800.0, 124.0 + 3.0), (1440.0, 172.8 + 3.0), (2160.0, 200.0 + 3.0)] {
        assert!((lane_h("xl", vh) - want).abs() < 1e-9, "xl @ {vh}px: {} vs {want}", lane_h("xl", vh));
    }
}
