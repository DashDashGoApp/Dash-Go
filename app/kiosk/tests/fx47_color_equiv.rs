//! FX47 (P11) — `parse_color` is allocation-free and BIT-IDENTICAL.
//!
//! Every colour string the captured style tables carry (both viewports: every string value in
//! `fixtures/visual/styles_*.json`, so gradients, shadows and outline colours included, not just
//! the typed fields) plus an adversarial set is pushed through the new parse and through
//! `scene_build::parse_color_reference` — the pre-FX47 body, kept verbatim as the oracle because
//! the captured pixels were produced through it. Equality is `to_bits` per channel: the painters
//! take these floats straight to tiny-skia, so a 1-ulp difference is a different pixel.
use std::path::PathBuf;

use dashgo_kiosk::scene_build::{parse_color, parse_color_reference};

fn vis(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

/// Every string value anywhere in the JSON tree (keys excluded).
fn strings(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| strings(x, out)),
        serde_json::Value::Object(o) => o.values().for_each(|x| strings(x, out)),
        _ => {}
    }
}

fn same(a: [f32; 4], b: [f32; 4]) -> bool {
    (0..4).all(|i| a[i].to_bits() == b[i].to_bits())
}

fn check(s: &str) {
    let (new, old) = (parse_color(s), parse_color_reference(s));
    assert!(same(new, old), "{s:?}: new {new:?} vs reference {old:?}");
}

/// The captured tables: every colour-ish string in them, exactly as the builder will parse it.
#[test]
fn every_colour_in_the_captured_style_tables_parses_identically() {
    let mut n = 0;
    for label in ["1024x600", "1920x1080"] {
        let text = std::fs::read_to_string(vis(&format!("styles_{label}.json"))).expect("style table");
        let v: serde_json::Value = serde_json::from_str(&text).expect("json");
        let mut all = Vec::new();
        strings(&v, &mut all);
        assert!(all.len() > 1000, "{label}: expected a full style table, got {} strings", all.len());
        for s in &all { check(s); }
        n += all.len();
    }
    // The tables really do carry the colour forms this parse serves — the loop above is not
    // vacuously comparing empty strings.
    let t = std::fs::read_to_string(vis("styles_1920x1080.json")).expect("style table");
    for (needle, count) in [("rgb(", 10), ("rgba(", 10), ("#", 10)] {
        assert!(t.matches(needle).count() >= count, "the table should carry `{needle}` colours");
    }
    println!("FX47 colour equivalence: {n} captured table strings");
}

#[test]
fn adversarial_colour_strings_parse_identically() {
    let cases = [
        "", " ", "\t", "transparent", "TRANSPARENT", " transparent ", "none", "inherit", "currentcolor",
        "rgb(0,0,0)", "rgb(0, 0, 0)", "rgb( 0 , 0 , 0 )", "rgb(255,255,255)", "rgb(1,2)", "rgb(1,2,3,4)",
        "rgb(,1,2,3)", "rgb(1,,2,3)", "rgb(1,2,3,)", "rgb(1 2 3)", "rgb(1 2 3 / 0.5)", "rgb(1 2 3 / )",
        "rgb(50%, 0, 0)", "rgb(nan, 0, 0)", "rgb(inf, 0, 0)", "rgb(-1, 0, 0)", "rgb(1e2, 0, 0)",
        "rgba(0,0,0,0)", "rgba(0,0,0,.5)", "rgba(0, 0, 0, 0.6)", "rgba(0,0,0,0.6,0.7)", "rgba()",
        "rgba( )", "rgba(1/2/3/4)", "rgba(1//2)", "RGBA(1,2,3,1)",
        "#abc", "#ABC", "#aabbcc", "#AABBCC", "#ab", "#abcd", "#12345", "#gggggg", "#-1-2-3", "#",
        "color(srgb 1 0.5 0)", "color(srgb 1 0.5 0 / 0.25)", "color(srgb 1 0.5)", "color(srgb 1 0.5 0 0.6)",
        "color(srgb)", "color(srgb 1 x 0)", "color(srgb 1 x 0 0.6 / 0.5)", "color(srgb 1 2 3 / 1 / 2)",
        "color(srgb 1 2 3/)", "color(srgb  -0.5 0.25 2 )", "color(display-p3 0.5 0.5 0.5)",
        "hsl(1, 2%, 3%)", "linear-gradient(red, blue)", "rgba(255,255,255,0.025)",
        "rgb(232, 232, 234)", "rgb(67, 69, 79)", "rgb(10, 10, 13)",
    ];
    for s in cases { check(s); }
    // Spot-check the answers so the oracle itself cannot silently drift (these are the pixel
    // values the captured frames were painted with).
    assert_eq!(parse_color("rgb(232, 232, 234)"), [232.0, 232.0, 234.0, 1.0]);
    assert_eq!(parse_color("rgba(255, 255, 255, 0.025)"), [255.0, 255.0, 255.0, 0.025]);
    assert_eq!(parse_color("#abc"), [170.0, 187.0, 204.0, 1.0]);
    assert_eq!(parse_color("transparent"), [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(parse_color("rgb(1,2)"), [1.0, 2.0, 0.0, 1.0]);
    assert_eq!(parse_color("rgb(1,2,3,4)"), [1.0, 2.0, 3.0, 4.0]);
    // Space-separated channels are ONE token here (`rgb()` is split on `,` and `/` only): the
    // first channel is unparseable, so it keeps its 0 default and the alpha lands in channel 1.
    assert_eq!(parse_color("rgb(1 2 3 / 0.5)"), [0.0, 0.5, 0.0, 1.0]);
    assert_eq!(parse_color("color(srgb 1 0.5 0 / 0.25)"), [255.0, 127.5, 0.0, 0.25]);
    // Four parseable channels is NOT a `color(srgb)` colour (the pre-FX47 `Vec::len() == 3` test).
    assert_eq!(parse_color("color(srgb 1 0.5 0 0.6)"), [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(parse_color("rgb(50%, 0, 0)"), [0.0, 0.0, 0.0, 1.0]);
}
