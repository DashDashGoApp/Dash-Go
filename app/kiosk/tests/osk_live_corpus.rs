//! F9-corpus — the live keyboard replays the K0 audit corpus (`Dash-Go_2.0.0_K0_osk_corpus.json`,
//! copied verbatim to `tests/fixtures/osk_corpus.json`). Those 50 cases were PRODUCED BY EXECUTING
//! the real 1.5.26 `shared-osk.js` in the audit's fake-DOM harness (`Dash-Go_2.0.0_K0_osk_oracle.mjs`),
//! so this is the keyboard's oracle, not a transcription of the spec prose.
//!
//! Replay shape, matching the oracle: each case opens a FRESH field (`showOSKFor`), taps are 100 ms
//! apart, and `wait:N` advances the clock. Value, layer, shift, caps and open/closed are compared;
//! the submit handler's view of the value is compared where the case binds one.
//!
//! ## The three D25-F3 cases are re-expected
//! Cases with `dataset.oskMode == "number"` (5 real call sites, incl. the inbox PIN) fell through to
//! the full LETTER keyboard in 1.5.26 because the engine only recognised `"numbers"`. D25-F3 gives
//! them the digit keypad, so their expected values are the FIXED ones below, and each is asserted
//! on the pad it opens as well. Everything else must match 1.5.26 exactly.
//!
//! The `map` block of the corpus drives the SEPARATE map keyboard (`map-keyboard-controls.js`) and
//! is another chunk's module (`input::map_osk`); it is deliberately not replayed here.
use std::path::Path;

use dashgo_kiosk::kiosk::osk_live::{Edit, Layer, OskLive};
use dashgo_kiosk::kiosk::textfield::{Mode, TextField};
use serde_json::Value;

fn corpus() -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/osk_corpus.json");
    serde_json::from_str(&std::fs::read_to_string(&p).expect("corpus fixture")).expect("corpus json")
}

/// The FIXED expectation for the promoted `"number"` cases (digits only). `None` when the case is
/// not one of them, i.e. when the oracle's own value stands.
fn f3_fix(seq: &[String]) -> Option<&'static str> {
    let typed: Vec<&str> = seq.iter().map(String::as_str).filter(|s| !s.starts_with("wait:")).collect();
    match typed.as_slice() {
        ["1", "2"] => Some("12"),
        ["a", "1"] => Some("1"),      // 'a' is not on a digit pad; 1 is
        ["⌫", "x"] => Some(""),       // ⌫ clears the "2"; 'x' is not a digit
        _ => None,
    }
}

#[test]
fn k0_corpus_replays_on_the_native_keyboard() {
    let c = corpus();
    let cases = c["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 50, "the corpus carries the audit's 50 shared-OSK cases");

    let mut ran = 0usize;
    let mut f3 = 0usize;
    for (i, case) in cases.iter().enumerate() {
        let mode_raw = case["mode"].as_str().unwrap_or("");
        let initial = case["initial"].as_str().unwrap_or("");
        let seq: Vec<String> = case["seq"].as_array().expect("seq").iter().map(|s| s.as_str().unwrap().to_string()).collect();
        let want = case["value"].as_str().unwrap_or("");

        let mode = Mode::from_dataset(mode_raw);
        let mut f = TextField::new("f", initial, mode);
        let mut osk = OskLive::new();
        let mut now = 1000i64; // >= the 700 ms double-tap window, so the first SHIFT tap toggles
        osk.open_for(0, &mut f, now);
        let mut submitted: Option<String> = None;
        for tok in &seq {
            if let Some(ms) = tok.strip_prefix("wait:") {
                now += ms.parse::<i64>().unwrap();
                continue;
            }
            match osk.press(tok, &mut f, now) {
                Edit::Submit => submitted = Some(f.value().to_string()),
                _ => {}
            }
            now += 100;
        }

        // D25-F3: the promoted `"number"` sites now open the DIGIT pad.
        let promoted = mode_raw == "number";
        if promoted {
            f3 += 1;
            assert_eq!(mode, Mode::Numbers, "case {i}: \"number\" maps onto numbers");
            let labels = osk.labels();
            assert_eq!(labels.len(), 4, "case {i}: a keypad has four rows");
            assert_eq!(labels[0], vec!["1", "2", "3"], "case {i}: digit pad row 1");
            // Digit rows only: a letter key (other than the `hide`/submit captions in the actions
            // row) would mean the F3 promotion had not taken effect.
            assert!(labels[..3].iter().flatten().all(|l| l.chars().all(|ch| ch.is_ascii_digit())), "case {i}: digit rows carry no letters");
        }

        let want_effective = if promoted { f3_fix(&seq).unwrap_or(want) } else { want };
        assert_eq!(f.value(), want_effective, "case {i}: value after {seq:?} (mode {mode_raw:?}, initial {initial:?})");

        let st = &case["state"];
        let layer = match st["layer"].as_str().unwrap() {
            "letters" => Layer::Letters,
            "symbols" => Layer::Symbols,
            _ => Layer::Numbers,
        };
        // A promoted field opens on the numbers layer; its end state otherwise follows the oracle.
        let want_layer = if promoted { Layer::Numbers } else { layer };
        assert_eq!(osk.layer, want_layer, "case {i}: layer");
        assert_eq!(osk.shift, st["shift"].as_bool().unwrap() && !promoted, "case {i}: shift");
        assert_eq!(osk.caps, st["caps"].as_bool().unwrap() && !promoted, "case {i}: caps");
        assert_eq!(osk.open, st["open"].as_bool().unwrap(), "case {i}: open");

        if case["submitted"].is_string() {
            assert_eq!(submitted.as_deref(), Some(want_effective), "case {i}: the submit handler saw the value");
            assert!(!osk.open, "case {i}: submit hides the keyboard first (shared-osk.js:76)");
        }
        ran += 1;
    }
    assert_eq!(ran, 50);
    assert_eq!(f3, 3, "exactly three of the audit's cases ride the promoted \"number\" mode");
}

/// The corpus' own layout assertions (`§6.8`), read off the LIVE keyboard's rows: the letters layer
/// with the one-shot shift latched, shift off, caps on, and the symbol layer.
#[test]
fn k0_layout_assertions_hold_on_the_live_keyboard() {
    let c = corpus();
    let l = &c["layouts"];
    let mut f = TextField::new("f", "", Mode::Text);
    let mut osk = OskLive::new();
    osk.open_for(0, &mut f, 1000); // letters + one-shot shift
    assert_eq!(osk.labels(), rows(&l["text"]));
    osk.shift = false;
    assert_eq!(osk.labels(), rows(&l["textShiftOff"]));
    osk.shift = true;
    osk.caps = true;
    assert_eq!(osk.labels(), rows(&l["textCaps"]));
    osk.caps = false;
    osk.shift = false;
    osk.layer = Layer::Symbols;
    assert_eq!(osk.labels(), rows(&l["textSymbols"]));

    // And the numeric pads, one per numeric mode (they render the same keys; only the hint and the
    // `osknumrow` class differ, which `layout::osk_rows`' own gate covers).
    for m in ["date", "mmdd", "time", "numbers"] {
        let mut f2 = TextField::new("f", "", Mode::from_dataset(m));
        let mut o = OskLive::new();
        o.open_for(0, &mut f2, 1000);
        assert_eq!(o.labels(), rows(&l["date"]), "mode {m} paints the keypad");
    }
}

/// The corpus' layout rows. The numeric layouts carry a trailing EMPTY row (the oracle's dump
/// lists the actions row placeholder even where keypad geometry has none), so empties are dropped.
fn rows(v: &Value) -> Vec<Vec<String>> {
    v.as_array()
        .expect("rows")
        .iter()
        .map(|r| r.as_array().expect("row").iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>())
        .filter(|r| !r.is_empty())
        .collect()
}
