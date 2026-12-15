// F3a1 PART 1: pin the generated Rust theme table (src/visual/themes_gen.rs) to
// fixtures/themes/themes.json, and pin that fixture's shape to the v1.5.26 sources.
// Regenerate with `node tools/gen_themes.mjs`; any drift between the two fails here.
use dashgo_kiosk::visual::themes_gen::{theme, theme_names};
use std::collections::BTreeMap;

type Table = BTreeMap<String, BTreeMap<String, String>>;

fn fixture() -> serde_json::Value {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/themes/themes.json"
    ))
    .expect("fixtures/themes/themes.json — run node tools/gen_themes.mjs");
    serde_json::from_str(&raw).expect("themes.json is valid JSON")
}

fn fixture_themes(doc: &serde_json::Value) -> Table {
    serde_json::from_value(doc["themes"].clone()).expect("themes map")
}

fn gen_table() -> Table {
    let mut out: Table = BTreeMap::new();
    for name in theme_names() {
        let vars = theme(name).expect("name from theme_names() resolves");
        let mut m = BTreeMap::new();
        for (k, v) in vars {
            assert!(m.insert((*k).to_string(), (*v).to_string()).is_none(), "duplicate var in {name}");
        }
        out.insert((*name).to_string(), m);
    }
    out
}

#[test]
fn themes_gen_equals_fixture_exactly() {
    let doc = fixture();
    let want = fixture_themes(&doc);
    let got = gen_table();
    assert_eq!(want.len(), got.len(), "theme count differs");
    for name in want.keys() {
        let w = &want[name];
        let g = got.get(name).unwrap_or_else(|| panic!("themes_gen is missing theme {name}"));
        assert_eq!(w, g, "theme {name} differs");
        // the generated slice must be sorted by var (F3a2 binary-searches it)
        let vars = theme(name).unwrap();
        for pair in vars.windows(2) {
            assert!(pair[0].0 < pair[1].0, "theme {name} vars not sorted");
        }
    }
    for name in got.keys() {
        assert!(want.contains_key(name), "themes_gen has unknown theme {name}");
    }
}

#[test]
fn themes_gen_fixture_matches_the_pinned_source_shape() {
    let doc = fixture();
    let themes = fixture_themes(&doc);
    assert_eq!(doc["generatedFrom"], "v1.5.26");
    // real THEMES key count from the v1.5.26 sources (the plan guessed ~102; it is exactly 102)
    const PINNED_THEME_COUNT: usize = 102;
    assert_eq!(themes.len(), PINNED_THEME_COUNT);
    assert_eq!(doc["themeCount"].as_u64().unwrap() as usize, PINNED_THEME_COUNT);
    assert_eq!(theme_names().len(), PINNED_THEME_COUNT);
    assert!(themes.contains_key("basic"), "base/default theme `basic` must exist");
    assert!(themes.contains_key("thanksgiving"), "the device theme `thanksgiving` must exist");
    assert!(themes["basic"].is_empty(), "in v1.5.26 basic is the empty theme (palette lives in base.css :root)");
    // every non-empty theme defines the same 15 themed variables
    let union: std::collections::BTreeSet<&String> = themes.values().flatten().map(|(k, _)| k).collect();
    assert_eq!(union.len(), 15, "themed variable count");
    for (name, vars) in &themes {
        if !vars.is_empty() {
            assert_eq!(vars.len(), 15, "theme {name} must define the full themed set");
            for k in vars.keys() {
                assert!(union.contains(k), "theme {name} defines unknown var {k}");
            }
        }
    }
    // meta: 100 of 102 (the two aliases `dark`/`default` carry no THEME_META entry)
    let meta = doc["meta"].as_object().expect("meta object");
    assert_eq!(meta.len(), 100);
    assert!(meta.contains_key("thanksgiving"));
}

#[test]
fn basic_palette_fixture_matches_generated_table_sources() {
    let raw = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/themes/basic_palette.json"
    ))
    .expect("fixtures/themes/basic_palette.json — run node tools/gen_themes.mjs");
    let doc: serde_json::Value = serde_json::from_str(&raw).expect("valid JSON");
    let palette = doc["palette"].as_object().unwrap();
    let markers = doc["markers"].as_object().unwrap();
    assert_eq!(palette.len(), 15);
    assert_eq!(markers.len(), 15);
    // markers are unique, all full-alpha rgb(251, 252, N) with distinct N
    let mut seen: std::collections::BTreeSet<String> = Default::default();
    for v in markers.values() {
        let v = v.as_str().unwrap();
        assert!(v.starts_with("rgb(251, 252, ") && v.ends_with(')'), "marker {v} shape");
        assert!(seen.insert(v.to_string()), "duplicate marker {v}");
    }
    // the palette keys are exactly the themed vars of the themes table
    let themes = fixture_themes(&fixture());
    let union: std::collections::BTreeSet<String> = themes.values().flatten().map(|(k, _)| k.clone()).collect();
    let pal: std::collections::BTreeSet<String> = palette.keys().cloned().collect();
    assert_eq!(pal, union);
}
