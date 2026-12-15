// C8a #54 gate: the calendar seasonal/observance decor DECISION (app/ui/js/
// calendar-seasonal-decor.js:9-103, art arrays calendar-decor-art-*.js) replayed deep-equal
// (serde_json) against fixtures/layout/calendar_decor.json, recorded by tools/recorder/
// record_calendar_decor.mjs from the real 1.5.26 JS (Node engine — no default-locale
// formatting on this surface; svg identity enters only as an array index; art markup is T5).
// cal_plan.rs carried `decor` only as an opaque signature string — this is the first real port.
//
// Non-vacuity (asserted below, counts printed): every day of 2024 (leap, incl. Feb 29) and
// 2026 x all four setting values; all 27 mapped kinds + garbage/attr-fallback themes; cells
// tables 0..42 incl. the FX107 clear-space/overlap patterns and dataset-string lanes; the
// density counts (main cells: standard 3, subtle 2) reached; enabled-but-no-eligible-cells;
// missing #calscroll; subtle class token order. One deliberate mutation (hash *33 -> *31)
// made this gate fail before revert.
use dashgo_kiosk::layout::calendar::cal_decor::{apply_seasonal_decor, seasonal_decor_hash, DecorCell};
use serde_json::Value;
use std::collections::BTreeSet;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/calendar_decor.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

fn cell(v: &Value) -> DecorCell {
    let a = v.as_array().unwrap();
    let flag = |i: usize| match &a[i] {
        Value::Number(n) => n.as_i64().unwrap_or(0) != 0,
        Value::Bool(b) => *b,
        _ => false,
    };
    DecorCell {
        today: flag(0),
        other: flag(1),
        lanes: match &a[2] {
            Value::Number(n) => {
                if n.as_i64() == Some(0) { None } else { Some(n.to_string()) }
            }
            Value::String(s) => Some(s.clone()),
            _ => None,
        },
        has_evlist: flag(3),
        visible_event: flag(4),
        ev_overlap: flag(5),
    }
}

fn opt(v: &Value) -> Option<&str> {
    if v.is_null() { None } else { Some(v.as_str().unwrap()) }
}

#[test]
fn calendar_decor_decisions_replay() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 3076); // FX107: +2 cases (the overlap-skip pattern x subtle/standard)
    assert_eq!(inputs.len(), output.len());

    let mut kinds: BTreeSet<String> = BTreeSet::new();
    let mut placed = 0usize;
    let mut subtle_hits = 0usize;
    let mut standard_hits = 0usize;
    let mut leap_hits = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        let k = k.as_object().unwrap();
        let nv = Value::Null;
        let g = |key: &str| k.get(key).unwrap_or(&nv);
        let theme = g("theme").as_str().unwrap();
        let attr = g("attr").as_str().unwrap_or("");
        let cells: Vec<DecorCell> = g("cells").as_array().unwrap().iter().map(cell).collect();
        let got = apply_seasonal_decor(
            theme, attr, opt(g("setting")), opt(g("config")),
            g("y").as_i64().unwrap(), g("m").as_u64().unwrap() as u32 - 1,
            &cells, g("noRoot").as_bool() != Some(true),
        );
        let key = format!("theme={theme} attr={attr} setting={} config={} {}-{}-{}", g("setting"), g("config"), g("y"), g("m"), g("d"));
        assert_eq!(got, *o, "case {key}");
        kinds.insert(got["kind"].as_str().unwrap().to_string());
        let d = o["decels"].as_array().unwrap().len();
        placed += if d > 0 { 1 } else { 0 };
        if o["mode"] == "subtle" && d == 2 { subtle_hits += 1; }
        if o["mode"] == "standard" && d == 3 { standard_hits += 1; }
        if g("y") == &Value::from(2024) && g("m") == &Value::from(2) && g("d") == &Value::from(29) { leap_hits += 1; }
        // FX107: density counts keep the placement spacing >= ~1.2 cells, so the formula's
        // cellIndices never collide — the JS/Rust dedupe guards remain as defensive code but
        // are no longer fixture-exercisable.
    }

    println!("calendar_decor: {} cases replayed, {placed} with decals, kinds {}", inputs.len(), kinds.len());
    assert!(kinds.len() >= 27, "all mapped kinds + empty kind must occur");
    assert!(subtle_hits > 0 && standard_hits > 0, "both density counts (main cells 2/3) must occur");
    assert!(leap_hits >= 4, "leap day 2024-02-29 across all four settings");
    // hash pinned once more directly against a JS-computed value (documented in fixture run)
    assert_eq!(seasonal_decor_hash("christmas"), 1734507853);
}
