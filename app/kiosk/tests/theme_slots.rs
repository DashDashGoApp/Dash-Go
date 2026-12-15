// F3a1 PART 2 consistency gate: the colour-slot map must fully explain the committed
// default style table. For every slot, substituting the effective `basic` palette back
// (direct var, marker-substituted derived string, or the literal itself) must reproduce
// the committed colour field EXACTLY. F3a2 moved the substitution rules into the PRODUCTION
// path (src/visual/themepaint.rs) — this test now runs the gate through exactly the code
// the kiosk will use to paint themes, over only committed artifacts (slots_<wh>.json,
// fixtures/visual/styles_<wh>.json, fixtures/themes/basic_palette.json): if the map or the
// substitution logic drifts, this fails.
use dashgo_kiosk::visual::themepaint;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
fn load(p: &str) -> Value {
    let raw = std::fs::read_to_string(kiosk(p)).unwrap_or_else(|e| panic!("read {p}: {e}"));
    serde_json::from_str(&raw).unwrap_or_else(|e| panic!("parse {p}: {e}"))
}
use themepaint::{fmt_alpha, get_field, normalize, substitute};

fn check_viewport(wh: &str) {
    let slots = load(&format!("fixtures/themes/slots_{wh}.json"));
    let styles = load(&format!("fixtures/visual/styles_{wh}.json"));
    let pal_doc = load("fixtures/themes/basic_palette.json");
    let palette: BTreeMap<String, String> =
        serde_json::from_value(pal_doc["palette"].clone()).unwrap();
    let markers: BTreeMap<String, String> =
        serde_json::from_value(pal_doc["markers"].clone()).unwrap();
    let var_of: BTreeMap<String, String> = markers.iter().map(|(v, m)| (m.clone(), v.clone())).collect();

    let mut basic: BTreeMap<String, &Value> = BTreeMap::new();
    for e in styles["elements"].as_array().unwrap() {
        basic.insert(e["owner"].as_str().unwrap().to_string(), e);
    }

    let mut bad: Vec<String> = Vec::new();
    let slots_obj = slots["slots"].as_object().unwrap();
    assert_eq!(slots_obj.len(), basic.len(), "{wh}: slot rows != committed rows");
    for (owner, entry) in slots_obj {
        let row = basic
            .get(owner)
            .unwrap_or_else(|| panic!("{wh}: slot owner {owner} not in committed table"));
        for (prop, cls) in entry.as_object().unwrap() {
            let committed = get_field(row, prop)
                .unwrap_or_else(|| panic!("{wh}: {owner} {prop} not in committed table"));
            let got = if let Some(var) = cls.get("var").and_then(Value::as_str) {
                normalize(palette.get(var).unwrap_or_else(|| panic!("unknown var {var}")))
            } else if cls.get("literal").and_then(Value::as_bool) == Some(true) {
                committed.to_string() // literal slots are not substituted; check is identity below
            } else if let Some(raw) = cls.get("derived").and_then(Value::as_str) {
                substitute(raw, &palette, &var_of)
            } else {
                bad.push(format!("{wh}: {owner} {prop}: unknown class {cls}"));
                continue;
            };
            if got != committed {
                bad.push(format!("{wh}: {owner} {prop}: substituted {got:?} != committed {committed:?}"));
            }
            // every colour-bearing slot must be one of the three classes
            assert!(
                cls.get("var").is_some()
                    || cls.get("literal").is_some()
                    || cls.get("derived").is_some()
                    || cls.get("unmatched").is_some(),
                "{wh}: {owner} {prop}: slot with no class"
            );
        }
    }
    let sum = &slots["summary"];
    assert_eq!(
        sum["unmatched"].as_u64().unwrap(),
        0,
        "{wh}: unmatched colour slots: {sum:?}"
    );
    // The map references 13 of the 15 themed colour vars. The two exceptions, `--panel`
    // and `--pay`, are confirmed absent: their sentinel markers appear NOWHERE in either
    // capture. They are only consumed on overlay/dock surfaces that are never shown on
    // the captured home screen (#pop, #radarbar, #ctrlpanel, map UI, .listsdock-*,
    // .fitdock-*) and as `.pay` event-chip border colours (no pay-type events exist in
    // the synthetic payload), so they produce no colour slot at either viewport.
    // If a future capture starts painting them, this assertion fails and the slot maps
    // must be regenerated.
    let used = slots["varsUsed"].as_array().unwrap();
    let used: std::collections::BTreeSet<&str> = used.iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!(used.len(), 13, "{wh}: themed vars referenced by the slot map");
    for v in ["--panel", "--pay"] {
        assert!(!used.contains(v), "{wh}: {v} unexpectedly referenced");
    }
    if !bad.is_empty() {
        panic!(
            "{wh}: CONSISTENCY GATE: {} slots failed substitution:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }
}

#[test]
fn slots_reproduce_committed_table_1920x1080() {
    check_viewport("1920x1080");
}

#[test]
fn slots_reproduce_committed_table_1024x600() {
    check_viewport("1024x600");
}

#[test]
fn fmt_alpha_matches_the_pinned_webkit_probe() {
    // values measured on dg-webkit:2.52.6 (see build_theme_slots.py docstring)
    let cases = [
        (0.022f64, "0.024"),
        (0.0235, "0.024"),
        (0.025, "0.024"),
        (0.04, "0.04"),
        (0.045, "0.043"),
        (0.0431, "0.043"),
        (0.06, "0.06"),
        (0.12, "0.12"),
        (0.1216, "0.12"),
        (0.16, "0.16"),
        (0.42, "0.42"),
        (0.5, "0.5"),
    ];
    for (a, want) in cases {
        assert_eq!(fmt_alpha(a), want, "fmt_alpha({a})");
    }
}