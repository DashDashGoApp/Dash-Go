#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! S2 acceptance: the captured paint-style tables (`fixtures/visual/styles_<WxH>.json`) cover
//! every element the V3 dash display lists paint, at both production viewports, and their class
//! signatures are a total, deduplicated paint key.
//!
//! Checks per viewport (1920x1080 / lite, 1024x600 / compact tier):
//! * header agrees with the parsed table (viewport, profile, unique-signature count);
//! * EVERY element key of `fixtures/visual/scenes/dash_<WxH>.json` (text-run `~tN` and pseudo
//!   `::before`/`::after` suffixes folded to their element) resolves through `for_owner` — a
//!   missing entry is the failure, as it would leave a painted element with no style;
//! * every element's signature resolves through `for_signature` to exactly that element's style
//!   (the dedupe is lossless, not first-wins);
//! * non-vacuity: signature count, known surface signatures, at least one gradient, one shadow,
//!   one pseudo-element signature, and real device faces.
use dashgo_kiosk::visual::styles::{element_key, StyleError, StyleTable};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures")
        .join("visual")
}

fn read_json(p: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Element keys painted by a V3 scene, in first-appearance order, deduplicated.
fn scene_element_keys(scene_file: &str) -> Vec<String> {
    let scene = read_json(&root().join("scenes").join(format!("{scene_file}.json")));
    let mut seen = BTreeSet::new();
    for it in scene["items"].as_array().expect("items") {
        if let Some(o) = it["owner"].as_str() {
            seen.insert(element_key(o).to_string());
        }
    }
    seen.into_iter().collect()
}

/// One table against the scene it was captured with. `view` is the viewport the pair pins;
/// `table_file` is the style table's stem, `scene_file` its display list's stem, `profile` the
/// tier both were captured on (D52: base for everything that ships; the retained 1920 LITE
/// table keeps its lite pair as the pre-flip witness).
fn check(view: &str, table_file: &str, scene_file: &str, profile: &str) {
    let path = root().join(format!("{table_file}.json"));
    let raw = read_json(&path);
    let table = StyleTable::load(&path).expect("load style table");

    assert_eq!(
        format!("{}x{}", table.viewport[0], table.viewport[1]),
        view,
        "viewport in {table_file}"
    );
    assert_eq!(table.profile, profile, "profile in {table_file}");
    assert!(table.engine.starts_with("WebKitGTK 2.52.6"), "engine {}", table.engine);
    assert_eq!(
        table.unique_signatures,
        raw["uniqueSignatures"].as_u64().expect("uniqueSignatures") as usize
    );
    assert!(
        table.unique_signatures <= table.signatures.len(),
        "signature count"
    );
    assert_eq!(table.unique_signatures, table.signatures.len());
    assert!(table.len() > 500, "{view}: only {} elements", table.len());

    // 1. Coverage: every painted owner key of the V3 dash scene has a style entry.
    let keys = scene_element_keys(scene_file);
    let mut missing = vec![];
    for k in &keys {
        if let Err(e) = table.for_owner(k) {
            missing.push(format!("{k} ({e})"));
        }
    }
    assert!(
        missing.is_empty(),
        "{view}: {} of {} painted scene owners have no style entry: {:?}",
        missing.len(),
        keys.len(),
        &missing[..missing.len().min(6)]
    );

    // 2. The signature map is a total, deduplicated key over those same elements.
    let mut used = BTreeSet::new();
    for k in &keys {
        let st = table.for_owner(k).expect("covered above");
        assert_eq!(
            table.for_signature(&st.sig).expect("signature present"),
            st,
            "{view}: signature {:?} of {k} does not resolve to its own style",
            st.sig
        );
        used.insert(st.sig.clone());
    }
    // ... and over the whole table, not just the scene's painted subset.
    for (owner, st) in &table.elements {
        assert_eq!(
            table.for_signature(&st.sig).expect("signature present"),
            st,
            "{view}: signature collision at {owner}"
        );
        assert_eq!(st.sig, *table.for_signature(&st.sig).unwrap().sig);
    }
    assert!(
        used.len() >= 40 && used.len() <= table.unique_signatures,
        "{view}: {} signatures reached from the dash scene",
        used.len()
    );
    let all: BTreeSet<&String> = table.elements.values().map(|st| &st.sig).collect();
    assert_eq!(all.len(), table.unique_signatures, "{view}: signature table has orphans");

    // 3. Non-vacuity: the surfaces S2 exists for are present, with real paint values.
    for want in [
        "div.daycell",
        "div.daycell.today",
        "div.daycell.sat",
        "div.daycell.sun",
        "div.daycell.other",
        "div.wxday",
        "div.ev",
        "div.agev",
        "div.agday",
        "button.cb-launch",
        "section.has-app-launcher",
    ] {
        let st = table
            .for_signature(want)
            .unwrap_or_else(|e| panic!("{view}: {e}"));
        assert!(st.font.size > 0.0, "{view}: {want} has no font size");
        assert!(st.display != "none", "{view}: {want} is not displayed");
    }
    assert!(
        table.signatures.keys().any(|s| s.ends_with("::after")),
        "{view}: no pseudo-element signature"
    );
    let (ck, comptext) = table
        .elements
        .iter()
        .find(|(k, _)| k.contains("#comptext["))
        .expect("compliment/message lane text element");
    assert!(
        comptext.font.family.contains("Libre Franklin"),
        "{view}: {ck} font {:?}",
        comptext.font.family
    );
    assert!(
        comptext.font.size >= 18.0
            && ["700", "800", "900"].contains(&comptext.font.weight.as_str())
            && comptext.color != "rgba(0, 0, 0, 0)",
        "{view}: {ck} is not the painted message lane (size {}, weight {}, colour {})",
        comptext.font.size,
        comptext.font.weight,
        comptext.color
    );
    let gradients = table.signatures.values().filter(|s| !s.background_image.is_empty()).count();
    let shadows = table.signatures.values().filter(|s| !s.box_shadow.is_empty()).count();
    let borders = table
        .signatures
        .values()
        .filter(|s| s.border_width.iter().any(|w| *w > 0.0))
        .count();
    assert!(gradients >= 1, "{view}: no gradient captured");
    assert!(shadows >= 1, "{view}: no box-shadow captured");
    assert!(borders >= 5, "{view}: too few bordered signatures ({borders})");
    println!(
        "{view}: {} elements, {} unique signatures ({} ambiguous bases needed a variant), \
         scene owners {} covered, {} gradients / {} shadows / {} bordered",
        table.len(),
        table.unique_signatures,
        table.ambiguous_base_signatures,
        keys.len(),
        gradients,
        shadows,
        borders
    );
}

#[test]
fn styles_1920x1080_cover_the_dash_scene() {
    // D52/OT5-1: the SHIPPED 1920 table is the Balanced capture, so it pairs with the base scene.
    check("1920x1080", "styles_1920x1080", "dash_1920x1080_base", "balanced");
}

#[test]
fn the_retained_lite_1920_table_covers_the_lite_scene() {
    // The lite table (test fixture) still has to be a total, non-vacuous table over ITS scene.
    check("1920x1080", "styles_1920x1080_lite", "dash_1920x1080", "lite");
}

#[test]
fn styles_1024x600_cover_the_dash_scene() {
    check("1024x600", "styles_1024x600", "dash_1024x600", "balanced");
}

#[test]
fn missing_keys_are_errors_and_suffixes_fold() {
    let table = StyleTable::load(&root().join("styles_1920x1080.json")).expect("load");
    match table.for_owner("html[0]>body[0]>div#nope[0]") {
        Err(StyleError::Missing { lookup, key }) => {
            assert_eq!(lookup, "owner key");
            assert!(key.contains("#nope"));
        }
        other => panic!("expected a Missing error, got {other:?}"),
    }
    match table.for_signature("div.no-such-signature") {
        Err(StyleError::Missing { lookup, .. }) => assert_eq!(lookup, "class signature"),
        other => panic!("expected a Missing error, got {other:?}"),
    }
    assert_eq!(element_key("a>b~t2"), "a>b");
    assert_eq!(element_key("a>b::after"), "a>b");
    assert_eq!(element_key("a>b[0]~t11"), "a>b[0]");
    assert_eq!(element_key("div.ev~t0"), "div.ev");
    // A painted text run resolves to its element's style.
    let probe = table
        .elements
        .keys()
        .find(|k| k.contains("#comptext"))
        .expect("#comptext present")
        .clone();
    assert!(table.for_owner(&format!("{probe}~t0")).is_ok());
}
