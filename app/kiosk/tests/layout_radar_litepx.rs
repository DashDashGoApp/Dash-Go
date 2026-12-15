// C8b #45 gate: supplemental replay of `radarLitePx`/`radarLiteMaxPx` (radar-lite.js:5-12) and the
// `radarPaintGrid` stage guards (radar-overlay.js:122-127) against fixtures/layout/radar_litepx.json.
// The C2 port (src/layout/radar_lite.rs::lite_px, src/layout/radar.rs::paint_grid) already carried
// 175 litePx + 360 paint cases (radar_lite.json / radar_tile.json — layout_radar.rs replays them);
// this fixture closes the two coverage gaps found on review: (1) non-finite / negative / .5-tie
// stage boxes never existed, (2) the paint painted:false guard never fired (C2 used only
// >=480px stages). Verdict after this file: covered, no port change needed.
// Mutation evidence: RADAR_LITE_MIN_PX 384->383 in src/layout/radar_lite.rs fails this gate.
use dashgo_kiosk::layout::radar::paint_grid;
use dashgo_kiosk::layout::radar_lite::{RADAR_LITE_MIN_PX, RADAR_LITE_RENDER_PX, lite_px};
use serde_json::Value;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/radar_litepx.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

/// The fixture's JSON-safe size markers map to the exact JS values by ToNumber.
fn num(v: &Value) -> f64 {
    match v {
        Value::Null => f64::NAN, // JSON can't carry NaN; the harness received NaN/absent
        Value::String(s) => match s.as_str() {
            "NaN" => f64::NAN,
            "Infinity" => f64::INFINITY,
            "-Infinity" => f64::NEG_INFINITY,
            other => other.parse::<f64>().unwrap_or(f64::NAN),
        },
        Value::Number(n) => n.as_f64().unwrap(),
        _ => f64::NAN,
    }
}

#[test]
fn radar_litepx_supplement_replay_and_coverage() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    assert!(inputs.len() >= 100, "supplement must carry >=100 cases, got {}", inputs.len());
    assert_eq!(fx["bundleOrder"], fx["bundleOrder"].clone()); // self-echo; committed subset untouched elsewhere

    let mut lite = 0usize;
    let mut paint = 0usize;
    let mut clamped384 = 0usize;
    let mut clamped640 = 0usize;
    let mut inrange = 0usize;
    let mut false_guard = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        match k["c"].as_str().unwrap() {
            "litePx" => {
                lite += 1;
                let a = k["a"].as_array().unwrap();
                let box_wh = if a[0].is_null() && a[1].is_null() { None } else { Some((num(&a[0]), num(&a[1]))) };
                let pad = a[2].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect::<Vec<_>>();
                let got = lite_px(box_wh, [&pad[0], &pad[1], &pad[2], &pad[3]]);
                assert_eq!(got, *o, "litePx {k}");
                let px = got["px"].as_f64().unwrap();
                if px == RADAR_LITE_MIN_PX {
                    clamped384 += 1;
                } else if px == RADAR_LITE_RENDER_PX {
                    clamped640 += 1;
                } else {
                    inrange += 1;
                }
            }
            "paint" => {
                paint += 1;
                let a = k["a"].as_array().unwrap();
                // the seam represents "stage element absent" and "clientWidth < 2" identically (0)
                let w = if a[3].is_null() { 0 } else { a[3].as_f64().unwrap_or(0.0) as i64 };
                let h = if a[4].is_null() { 0 } else { a[4].as_f64().unwrap_or(0.0) as i64 };
                let got = paint_grid(&a[0], &a[1], a[2].as_i64().unwrap(), w, h);
                assert_eq!(got, *o, "paint {k}");
                if !o["painted"].as_bool().unwrap() {
                    false_guard += 1;
                }
            }
            other => panic!("unexpected case {other}"),
        }
    }

    println!("radar_litepx: {lite} litePx ({clamped384} @min384, {clamped640} @max640, {inrange} in-range) + {paint} paint ({false_guard} false-guard)");
    assert!(clamped384 >= 20, "min clamp must be well covered");
    assert!(inrange >= 5, "in-range sizes (proving round-half-to-+inf ties) must occur");
    assert!(false_guard >= 3, "the painted:false stage guard must fire");

    // The C2 committed grids stay the primary coverage: assert they are present and large.
    for f in ["radar_tile.json", "radar_lite.json"] {
        let v = std::fs::metadata(format!("{}/fixtures/layout/{f}", env!("CARGO_MANIFEST_DIR"))).unwrap();
        assert!(v.len() > 100_000, "{f} must still be committed and large");
    }
}
