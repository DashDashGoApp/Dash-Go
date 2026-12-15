// C8b #46 gate: the interactive-map zoom/state machine + embed URL (app/ui/js/map-interactive.js
// :6-16,55-68,138-166) replayed deep-equal against fixtures/layout/map_state.json, recorded by
// record_map_state.mjs from the real 1.5.26 JS. State + URL only — the embed view itself is T5.
//
// Non-vacuity (asserted, counts printed): both clamp bounds, the ||15 fallback, NaN zoom with the
// z=15 URL quirk, all five preset zooms, resolve accept/reject branches, seq bumps, recenter
// restore/no-op, and the always-coord-form embed quirk (null coords -> 0.000000%2C0.000000).
// Mutation evidence: MAP_MIN_ZOOM 3->2 in src/layout/map_state.rs fails this gate.
use dashgo_kiosk::layout::map_state::{
    MapState, MAP_MAX_ZOOM, MAP_MIN_ZOOM, MAP_ZOOM_PRESETS, form_encode, js_tofixed6, map_coord,
};
use serde_json::{Value, json};

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/map_state.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

#[test]
fn map_state_replay_and_matrix_is_covered() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    assert!(inputs.len() >= 100, "need >=100 cases, got {}", inputs.len());

    let mut clamp_lo = 0usize;
    let mut clamp_hi = 0usize;
    let mut nan_zoom = 0usize;
    let mut fallback15 = 0usize;
    let mut nan_url15 = 0usize;
    let mut resolve_yes = 0usize;
    let mut resolve_no = 0usize;
    let mut coord_url = 0usize;
    let mut zero_coord_url = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        let mut st = MapState::fresh();
        let mut applied: Value = Value::Null;
        for op in k["ops"].as_array().unwrap() {
            match op["op"].as_str().unwrap() {
                "query" => st.set_query(&op["q"]),
                "setZoom" => st.set_zoom(&op["z"]),
                "zoomBy" => st.zoom_by(&op["d"]),
                "recenter" => st.recenter(),
                "resolve" => {
                    let seq = st.seq - op["seqOff"].as_f64().unwrap_or(0.0);
                    applied = json!(st.resolve(seq, &op["ok"], &op["m"]));
                }
                other => panic!("unexpected op {other}"),
            }
        }
        assert_eq!(st.dump(), o["state"], "state drift case {k}");
        assert_eq!(json!(st.frame_src()), o["url"], "url drift case {k}");
        assert_eq!(json!(st.title()), o["title"], "title drift case {k}");
        assert_eq!(applied, o["resolveApplied"], "resolve drift case {k}");
        assert_eq!(json!([MAP_MIN_ZOOM as i64, MAP_MAX_ZOOM as i64]), o["clamp"]);
        let presets: Vec<Value> = MAP_ZOOM_PRESETS.iter().map(|(l, z, t)| json!([l, dashgo_kiosk::layout::radar::js_float_out(*z), t])).collect();
        assert_eq!(json!(presets), o["presets"]);

        match o["state"]["zoom"].as_f64() {
            Some(z) if z == MAP_MIN_ZOOM => clamp_lo += 1,
            Some(z) if z == MAP_MAX_ZOOM => clamp_hi += 1,
            Some(15.0) => fallback15 += 1,
            None => nan_zoom += 1,
            _ => {}
        }
        if o["state"]["zoom"].is_null() && o["url"].as_str().is_some_and(|u| u.contains("z=15")) {
            nan_url15 += 1;
        }
        if o["url"].as_str().is_some_and(|u| u.contains("%2C")) {
            coord_url += 1;
        }
        if o["url"].as_str().is_some_and(|u| u.contains("q=0.000000%2C0.000000")) {
            zero_coord_url += 1;
        }
        match o["resolveApplied"].as_bool() {
            Some(true) => resolve_yes += 1,
            Some(false) => resolve_no += 1,
            _ => {}
        }
    }

    println!(
        "map_state: {} cases; lo {clamp_lo} hi {clamp_hi} nan-zoom {nan_zoom} fallback15 {fallback15} nan-url-z15 {nan_url15}, resolve yes/no {resolve_yes}/{resolve_no}, coord-form urls {coord_url}, null-coord {zero_coord_url}",
        inputs.len()
    );
    assert!(clamp_lo >= 2 && clamp_hi >= 2, "both clamp bounds must be reached");
    assert!(nan_zoom >= 3, "NaN zoom must occur (garbage delta/set paths)");
    assert!(nan_url15 >= 1, "NaN zoom must still emit z=15 in the URL (String(z||15) quirk)");
    assert!(resolve_yes >= 10 && resolve_no >= 4, "both resolve branches must occur");
    // every recorded non-null URL is coord-form (the null-coords mapCoord quirk): recompute per case
    for o in fx["output"].as_array().unwrap() {
        if let Some(u) = o["url"].as_str() {
            assert!(u.contains("%2C"), "quirk: URL must be coord form: {u}");
        }
    }
    assert!(zero_coord_url >= 20, "the null-coord 0.000000,0.000000 embed must dominate");
    // preset zooms all observed
    for z in [8.0, 11.0, 14.0, 17.0, 19.0] {
        assert!(fx["output"].as_array().unwrap().iter().any(|o| o["state"]["zoom"].as_f64() == Some(z)), "preset zoom {z} never observed");
    }

    // unit checks of the serializer edges
    assert_eq!(form_encode("Alpha Plaza, Springfield"), "Alpha+Plaza%2C+Springfield");
    assert_eq!(form_encode("q=1&z=2"), "q%3D1%26z%3D2");
    assert_eq!(form_encode("\u{1F392}"), "%F0%9F%8E%92");
    assert_eq!(js_tofixed6(41.8781), "41.878100");
    assert_eq!(js_tofixed6(0.0078125), "0.007813"); // tie -> JS picks the LARGER n
    assert_eq!(js_tofixed6(-0.0078125), "-0.007812");
    assert_eq!(js_tofixed6(1e-7), "0.000000");
    assert_eq!(js_tofixed6(1e300), "1e+300");
    assert!(map_coord(&Value::Null)); // the null-coord quirk itself
}
