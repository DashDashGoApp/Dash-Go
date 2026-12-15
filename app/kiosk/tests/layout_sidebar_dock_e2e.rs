// C7c sidebar DOCK end-to-end gate: feed the Rust-computed sidebar measurements (base,
// class-free layout from layout::sidebar_geom over the C7b/C6b2 content models) into the C7a
// decision `fit_dock::fit_state`, and reproduce the dock/stack classes the dock controller
// actually applied on #app in every WebKitGTK capture phase: the two balanced phases of each
// viewport (which share the computed state) must equal the Rust signature, and the two lite
// phases must equal the Lite blank state (no classes).
use std::cell::RefCell;

use dashgo_kiosk::layout::calendar::agenda::{self};
use dashgo_kiosk::layout::calendar::agenda_geom::{self as geom, AgendaFaces, GeomCtx};
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK;
use dashgo_kiosk::layout::calendar::cal_wrap_cache::WrapCache;
use dashgo_kiosk::layout::fit_dock::FitState;
use dashgo_kiosk::layout::sidebar_geom::{self as sg, Classes, SbFaces};
use dashgo_kiosk::render::fontpresets::FontSettings;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{Value, json};

mod agenda_scene;

const VIEWPORTS: [&str; 4] = ["1920x1080", "1024x600", "1000x540", "800x480"];

fn load(name: &str) -> Value {
    let p = format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_str(&std::fs::read_to_string(p).expect("fixture")).expect("json")
}

fn dayz() -> Vec<String> {
    ["2026-11-19", "2026-11-20", "2026-11-21", "2026-11-22", "2026-11-23", "2026-11-24", "2026-11-25", "2026-11-26",
     "2026-11-27", "2026-11-28", "2026-11-29", "2026-11-30", "2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04"]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn wx_payload() -> Value {
    json!({
      "id": "c7c-e2e", "pres": {"now": true, "strip": true}, "limit": 0.0, "pinnedNowKey": "2026-11-19",
      "aqi": {"current": {"us_aqi": 55}},
      "wx": {
        "_weatherLocalDay": "2026-11-19",
        "current": {"temperature_2m": 66.6, "apparent_temperature": 61.3, "wind_speed_10m": 12.4, "relative_humidity_2m": 58, "weather_code": 2},
        "daily": {"time": dayz(),
          "weather_code": [3,2,61,45,96,0,63,80,99,51,71,3,1,65,48,95],
          "temperature_2m_max": [68,71,64,59,62,70,66,63,61,58,67,72,69,65,60,66],
          "temperature_2m_min": [45,48,44,41,43,47,46,42,40,39,44,49,46,43,40,45],
          "uv_index_max": [6.4,5.2,7.1,3.3,8.8,1.2,4.4,9.9,0.4,2.2,5.5,6.6,10.5,7.7,3.1,4.9]}
      }
    })
}

/// The controller's class string for a state (empty when all-false, like the Lite blank).
fn class_sig(s: &FitState) -> String {
    let mut v: Vec<&str> = Vec::new();
    if s.dock_weather {
        v.push("fit-dock-weather");
    }
    if s.dock_sidebar {
        v.push("fit-dock-sidebar");
    }
    if s.stack {
        v.push("fit-stack");
    }
    v.join(" ")
}

#[test]
fn sidebar_dock_classes_match_webkit() {
    let z = Zone::load_named("America/Chicago");
    let rp = RefCell::new(Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS"))));
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    let mut report = String::new();

    for wh in VIEWPORTS {
        let fx = load(&format!("webkit_sidebar_geom_{wh}.json"));
        let (w, h) = (fx["viewport"]["w"].as_f64().unwrap(), fx["viewport"]["h"].as_f64().unwrap());
        let sz = sg::sb_sizes(w, h, 380.0);
        let events = agenda_scene::scene(&z, false);
        let tree = agenda::render_agenda(&z, true, agenda_scene::today_ms(&z), &json!(3), &events);
        let mono18 = {
            let m = rp.borrow_mut().measure("X", MONO_VAR_STACK, 600, 18.0, 0.0);
            FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
        };
        let faces_ag = AgendaFaces { mono18 };
        let ctx = GeomCtx { sizes: geom::AgendaSizes::new(&sz.fit, w, h, 380.0, 0.0), title_stack: geom::default_title_stack(), weight: 700, faces: &faces_ag };
        let mut cache = WrapCache::default();
        let abox = geom::agenda_boxes(&tree, &ctx, &mut measure, &mut cache);
        let list_sh = abox.iter().filter(|b| b.slot == "agday").map(|b| b.y + b.h).fold(0.0f64, f64::max) + ctx.sizes.list_pad_b;

        for ph in fx["phases"].as_array().unwrap() {
            let phase = ph["phase"].as_str().unwrap();
            let lite = phase.contains("lite");
            let typ = if phase.contains("readable") { "readable" } else { "default" };
            let stacks = FontSettings {
                font_preset: "default".into(),
                clock_text_font: Some(typ.into()),
                weather_text_font: Some(typ.into()),
                ..Default::default()
            }
            .area_stacks();
            let face = |stack: &str, weight: u32, px: f64| -> FaceAt {
                let m = rp.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
                FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
            };
            let faces = SbFaces { face: &face, stack_sans: stacks.weather, stack_display: stacks.weather_display, stack_mono: MONO_VAR_STACK, stack_clock: stacks.clock };
            let now_strip = dashgo_kiosk::layout::weather_now::render_weather(&wx_payload(), "2026-11-19");
            // The controller measures with the classes stripped: base-state boxes, 16 rows.
            let got = sg::sidebar_layout(&sz, w, h, &now_strip["now"], &now_strip["strip"], &faces, &mut measure, list_sh, Classes::NONE);
            // D52: the Lite blank state is gone, so a `lite-*` phase no longer paints the empty
            // class string the WebKit run recorded for `profile-lite` — it paints the MEASURED
            // state, i.e. the same classes the `bal-*` phase of the same viewport/typography takes.
            let state = got.dock.fit(w, h);
            let sig = class_sig(&state);
            let want = if lite {
                let bal = format!("bal-{}", phase.trim_start_matches("lite-"));
                let b = fx["phases"].as_array().unwrap().iter()
                    .find(|p| p["phase"] == json!(bal)).expect("the same viewport's balanced phase");
                let rec = b["appClass"].as_str().unwrap();
                // On a viewport whose Balanced state is class-free too (1920x1080 / 1024x600) the
                // two phases now agree — that IS the flip: the lite phase used to be forced to the
                // empty string by `dashboardFitBlankState`.
                let _ = &ph["appClass"];
                rec
            } else {
                ph["appClass"].as_str().unwrap()
            };
            report.push_str(&format!("{wh}/{phase}: rust[{sig}] webkit[{want}] m={}\n", serde_json::to_string(&json!({
                "col": (got.dock.cal_width - 8.0) / 7.0, "sbH": got.dock.sidebar_client, "agH": got.dock.agenda_client,
                "wH": got.dock.weather_client, "clkH": got.dock.clock_scroll, "wxH": got.dock.wxnow_scroll
            })).unwrap()));
            assert_eq!(sig, want, "{wh}/{phase}: dock class mismatch (see report)");
        }
    }
    println!("{report}");
    assert!(report.contains("fit-stack"), "capture matrix must include a stack state");
    assert!(report.contains("rust[] webkit[]"), "capture matrix must include blank lite states");
}
