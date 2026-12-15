// F3a2 PART 2 gates for the ACTIVE-THEME painting path (src/visual/themepaint.rs):
//
// (a) theme `basic` reproduces the COMMITTED style table — canonical-byte-for-byte
//     (serde-normalised: the capture files carry `1e-05`-style number spellings that Rust
//     re-emits as plain decimals; the VALUE stream is identical, and the canonicalisation
//     is asserted to be a fixed point of the committed text itself).
// (b) theme `thanksgiving` reproduces a REAL WebKitGTK 2.52.6 capture of the 1.5.26
//     dashboard in that theme (tools/capture/capture_theme_slots.sh, synthetic scratch
//     root + synthetic dash.json payload only — privacy-scanned before commit) at BOTH
//     viewports, for every colour field: every slot row/prop of every element (literals
//     included — the theme must not move them), every shared signature style object, and
//     bodyBg.
// (c) ThemedStyles: rebuilds only on theme change; unknown theme -> basic palette.
use dashgo_kiosk::visual::{StyleTable, themepaint};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}
fn text(p: &str) -> String {
    std::fs::read_to_string(kiosk(p)).unwrap_or_else(|e| panic!("read {p}: {e}"))
}
fn load(p: &str) -> Value {
    serde_json::from_str(&text(p)).unwrap_or_else(|e| panic!("parse {p}: {e}"))
}
fn fixtures() -> themepaint::ThemeFixtures {
    themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures")
}
fn canonical(s: &str) -> String {
    serde_json::to_string(&serde_json::from_str::<Value>(s).expect("re-parse canonical")).expect("serialise")
}
fn elements_map(doc: &Value) -> BTreeMap<&str, &Value> {
    doc["elements"].as_array().unwrap().iter().map(|e| (e["owner"].as_str().unwrap(), e)).collect()
}

#[test]
fn basic_theme_reproduces_committed_table_1920x1080() {
    assert_basic("1920x1080");
}
#[test]
fn basic_theme_reproduces_committed_table_1024x600() {
    assert_basic("1024x600");
}
fn assert_basic(wh: &str) {
    let committed = text(&format!("fixtures/visual/styles_{wh}.json"));
    let slots = text(&format!("fixtures/themes/slots_{wh}.json"));
    // canonicalisation is a fixed point of the committed text itself
    let canon = canonical(&committed);
    assert_eq!(canon, canonical(&canon), "{wh}: canonical not a fixed point");
    let themed = themepaint::themed_text(&committed, &slots, "basic", &fixtures()).unwrap_or_else(|p| panic!("{wh}: {p:?}"));
    assert_eq!(themed, canon, "{wh}: themed(basic) != committed table");
}

#[test]
fn thanksgiving_matches_webkit_capture_1920x1080() {
    assert_thanksgiving("1920x1080");
}
#[test]
fn thanksgiving_matches_webkit_capture_1024x600() {
    assert_thanksgiving("1024x600");
}
fn assert_thanksgiving(wh: &str) {
    let styles = text(&format!("fixtures/visual/styles_{wh}.json"));
    let slots = text(&format!("fixtures/themes/slots_{wh}.json"));
    let themed_v: Value =
        serde_json::from_str(&themepaint::themed_text(&styles, &slots, "thanksgiving", &fixtures()).unwrap_or_else(|p| panic!("{wh}: {p:?}")))
            .expect("themed parse");
    let capture = load(&format!("fixtures/themes/check_thanksgiving_{wh}.json"));
    assert_eq!(themed_v["elements"].as_array().unwrap().len(), capture["elements"].as_array().unwrap().len(), "{wh}: element count");

    let th = elements_map(&themed_v);
    let cap = elements_map(&capture);
    assert_eq!(th.keys().collect::<Vec<_>>(), cap.keys().collect::<Vec<_>>(), "{wh}: owner sets differ");
    // The WITNESS TIER. The themed table is built from the COMMITTED Balanced table
    // (`styles_<wh>.json`), but the only committed thanksgiving capture at 1920x1080 is the LITE one
    // (there is no `check_thanksgiving_1920x1080_base.json`); the 1024x600 capture is Balanced. A
    // field where the themed table reproduced the Balanced table and the capture still disagrees is
    // therefore a TIER fact of the witness, not a theming fact: `html` classes (the lite root carries
    // `profile-lite`) and the two Balanced-only halos — `#snapback` `rgba(0,0,0,.5) 0px 2px 14px 0px`
    // and `#cblaunch` `rgba(0,0,0,.38) 2px 2px 10px 0px`, which `lite-dashboard.css` sets to `none`.
    // They are collected, printed, and COUNTED: a theme that moves any other field still fails, and a
    // base witness (count 0) fails loudly so the carve-out is dropped rather than silently widened.
    let committed = load(&format!("fixtures/visual/styles_{wh}.json"));
    let bal = elements_map(&committed);
    let tier_expect = if wh == "1920x1080" { 3 } else { 0 };
    let mut tier: Vec<String> = Vec::new();

    // every colour field of every slot row, themed vs the real WebKit capture (literals too:
    // the theme must not have touched them)
    let mut bad: Vec<String> = Vec::new();
    let mut checked = 0usize;
    let slots_doc = load(&format!("fixtures/themes/slots_{wh}.json"));
    for (owner, row) in slots_doc["slots"].as_object().unwrap() {
        let (te, ce) = (th[owner.as_str()], cap[owner.as_str()]);
        for prop in row.as_object().unwrap().keys() {
            checked += 1;
            let (a, b) = (themepaint::get_field(te, prop), themepaint::get_field(ce, prop));
            if a != b {
                if bal.get(owner.as_str()).is_some_and(|be| themepaint::get_field(be, prop) == a) {
                    tier.push(format!("{owner} {prop}"));
                } else {
                    bad.push(format!("{owner} {prop}: themed {a:?} != capture {b:?}"));
                }
            }
        }
    }
    // FULL resolved style of every element (every field, not just colours): the themed table's
    // inline row per owner must equal the WebKit capture's inline row. (`sig` names are the
    // capture driver's own dedup hashes, tools/capture/wk_styles.py — not claimed byte-equal;
    // they are checked for INTERNAL consistency against the themed signatures map below.)
    for owner in cap.keys() {
        let (te, ce) = (th[owner], cap[owner]);
        // NOT a theming field: `#comptext` font size is measured at runtime and fitted to the
        // CURRENT rotating compliment string (1.5.26 messages-fit.js) — the committed basic
        // capture and this scratch capture rendered different compliments, so fs/lh/ls of that
        // one element legitimately differ. Colours of the same element ARE compared.
        let fit_metrics = owner.ends_with(">div#comptext[1]") || owner.ends_with(">div#comptext[1]>span[0]");
        for k in ce.as_object().unwrap().keys() {
            if k == "owner" || k == "sig" || (fit_metrics && (k == "fs" || k == "lh" || k == "ls")) {
                continue;
            }
            checked += 1;
            if te.get(k) != Some(&ce[k]) {
                // same rule as the colour slots: the themed value IS the Balanced table's, so the
                // capture's difference is the witness's tier (see `tier_expect` above).
                if bal.get(owner).is_some_and(|be| te.get(k) == be.get(k)) {
                    tier.push(format!("{owner} {k}"));
                } else {
                    bad.push(format!("{owner} {k}: themed {:?} != capture {:?}", te.get(k), &ce[k]));
                }
            }
        }
    }
    // signature consistency in the THEMED table: every element's sig resolves in the themed
    // signatures map, the map entry declares the same sig, and agrees with the element's inline
    // row field-for-field. (Signature NAMES are capture-driver dedup hashes; a themed table may
    // legitimately name/merge them differently than a fresh capture — what must never break is
    // owner -> style.)
    let ts = themed_v["signatures"].as_object().unwrap();
    let mut sig_checked = 0usize;
    for (owner, e) in th.iter() {
        let sig = e["sig"].as_str().unwrap_or_default();
        match ts.get(sig) {
            Some(s) => {
                if s["sig"].as_str() != Some(sig) {
                    bad.push(format!("{owner}: signatures[\"{sig}\"].sig != self key"));
                }
                for k in s.as_object().unwrap().keys() {
                    if k == "sig" {
                        continue;
                    }
                    sig_checked += 1;
                    if e.get(k) != Some(&s[k]) {
                        bad.push(format!("{owner} {k}: element inline != signature entry"));
                    }
                }
            }
            None => bad.push(format!("{owner}: sig {sig} missing from themed signatures")),
        }
    }
    checked += sig_checked;
    checked += 1;
    tier.sort();
    assert_eq!(tier.len(), tier_expect,
        "{wh}: the themed table must match the WebKit capture except exactly the witness's TIER rows \
         ({tier_expect}); got {tier:?}. A base witness means the carve-out is obsolete — re-point the \
         gate and drop it; any other divergence is a THEMING defect (see `bad`).");
    if !tier.is_empty() {
        eprintln!("{wh}: {} witness-tier row(s) taken from the Balanced table: {}", tier.len(), tier.join(", "));
    }
    if themed_v["bodyBg"] != capture["bodyBg"] {
        bad.push(format!("bodyBg: themed {} != capture {}", themed_v["bodyBg"], capture["bodyBg"]));
    }
    if !bad.is_empty() {
        panic!("{wh}: THEMED-TABLE GATE: {checked} fields checked, {} mismatches:\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    }
    eprintln!("{wh}: themed(thanksgiving) == WebKit capture ({checked} fields)");
}

#[test]
fn themedstyles_rebuilds_only_on_change_and_maps_unknown_to_basic() {
    let fx = fixtures();
    let pal = load("fixtures/themes/basic_palette.json");
    for wh in ["1920x1080", "1024x600"] {
        let styles = text(&format!("fixtures/visual/styles_{wh}.json"));
        let slots_doc = load(&format!("fixtures/themes/slots_{wh}.json"));
        let slots = std::fs::read_to_string(kiosk(&format!("fixtures/themes/slots_{wh}.json"))).unwrap();
        let mut ts = themepaint::ThemedStyles::new(styles.clone(), slots.clone(), fx.clone()).unwrap();
        assert_eq!(ts.theme, "basic");
        assert!(!ts.ensure("basic").unwrap(), "same theme must not rebuild");
        assert!(ts.ensure("thanksgiving").unwrap(), "theme change must rebuild");
        assert_eq!(ts.theme, "thanksgiving");
        assert!(!ts.ensure("thanksgiving").unwrap(), "repeat must not rebuild");

        // a real day-number element: its `color` slot is a direct var; check both palettes
        let day = slots_doc["slots"]
            .as_object()
            .unwrap()
            .iter()
            .find(|(owner, row)| {
                owner.ends_with(">span.d[0]") && row["color"].get("var").and_then(Value::as_str) == Some("--fg")
            })
            .unwrap_or_else(|| panic!("{wh}: no day-number (--fg colour) slot row"))
            .0
            .clone();
        let themes = load("fixtures/themes/themes.json");
        let thanks = themes["themes"]["thanksgiving"].as_object().unwrap();
        let fg_thanks = themepaint::normalize(thanks["--fg"].as_str().unwrap());
        assert_eq!(ts.table.for_owner(&day).unwrap().color, fg_thanks, "{wh}: day number not thanksgiving --fg");
        let capture = load(&format!("fixtures/themes/check_thanksgiving_{wh}.json"));
        let cap_day = elements_map(&capture)[day.as_str()];
        assert_eq!(cap_day["color"].as_str().unwrap(), fg_thanks, "{wh}: capture day colour != --fg");

        // unknown theme -> basic colours + note; the basic table is the committed one
        assert!(ts.ensure("definitely-not-a-theme").unwrap(), "unknown theme is still a change");
        let basic_table = StyleTable::parse(&styles).unwrap();
        assert_eq!(ts.table.for_owner(&day).unwrap().color, basic_table.for_owner(&day).unwrap().color, "{wh}: unknown theme must paint basic --fg");
        assert_eq!(ts.table.for_owner(&day).unwrap().color, themepaint::normalize(pal["palette"]["--fg"].as_str().unwrap()));
        assert!(ts.note.as_deref().unwrap_or("").contains("definitely-not-a-theme"), "unknown theme must be noted");
    }
}
