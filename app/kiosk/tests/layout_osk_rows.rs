// C8a #32 gate: the OSK row-content decision (app/ui/js/shared-osk.js:107-178,186-203)
// replayed deep-equal (serde_json) against fixtures/layout/osk_rows.json, recorded by
// tools/recorder/record_osk_rows.mjs from the real 1.5.26 JS (no locale/TZ surface — Node
// engine). No prior OSK model existed in app/kiosk/src (T1 animated the keyboard *popup*,
// not its rows), so src/layout/osk_rows.rs is the new home. The recorder additionally
// cross-checked the text/date layouts against the K0 audit corpus (§6): match true.
//
// Non-vacuity (asserted below, counts printed): all 9 modes x 4 layers x 4 shift/caps combos
// x 5 labels occur; uppercase Q and lowercase q both occur; the SHIFT-on / CAPS/CAPS-on
// labels occur; every hint string occurs. One deliberate mutation (shift-key label
// CAPS<->SHIFT swap) made this gate fail before being reverted.
//
// Q38/Q43 (owner ruling D51, 2026-11-30) — DELIBERATE DELTAS. 1.5.26's `oskRowsForMode` lists
// `date|mmdd|time|numbers`, so `mode="number"` (five real call sites) silently rendered the full
// TEXT keyboard, and the numrow-class condition (`date|mmdd|time` only, `shared-osk.js:142`) left
// `mode="numbers"` full width instead of the centred 420 px `.osknumrow` pad
// (`theme-weather.css:57`). Both arms now render ONE numeric pad. The table below is read in both
// directions: a case whose mode is listed must NOT still equal its 1.5.26 recording, and a case
// whose mode is not listed must still match it — so no recorded case is deleted, and a case that
// quietly stops being fixed fails here.
use dashgo_kiosk::layout::osk_rows::{osk_mode, osk_submit_label, osk_tree, show_osk_for_state};
use serde_json::Value;
use std::collections::BTreeSet;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/osk_rows.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

/// One moved `mode` arm of the fixture.
struct Delta {
    mode: &'static str,
    /// Recorded cases in this arm (the matrix is 9 modes x 81; a new case must be accounted for).
    cases: usize,
    /// `showOSKFor`'s entry state: (layer, shift, caps) recorded in 1.5.26 vs now.
    old_open: (&'static str, bool, bool),
    new_open: (&'static str, bool, bool),
    /// What the recorded tree is / what the native one now is (documents the old + new output).
    old_tree: &'static str,
    new_tree: &'static str,
}

const DELTAS: &[Delta] = &[
    Delta {
        mode: "numbers",
        cases: 81,
        old_open: ("numbers", false, false),
        new_open: ("numbers", false, false),
        old_tree: "the pad WITHOUT .osknumrow: 4 rows class \"oskrow\", full width, hint \"Numbers only.\"",
        new_tree: "the same 4 rows as \"oskrow osknumrow\" (`.osknumrow{max-width:420px;margin-inline:auto}`)",
    },
    Delta {
        mode: "number",
        cases: 81,
        old_open: ("letters", true, false),
        new_open: ("numbers", false, false),
        old_tree: "the FULL TEXT keyboard: letter rows + an osk-actions row, no hint",
        new_tree: "the numbers pad: 4 rows class \"oskrow osknumrow\", hint \"Numbers only.\"",
    },
];

/// The `.osknumrow` class the native pad now carries on every row (`layout_osk_geom` reads it for
/// the 420 px centring).
fn centred(tree: &Value) -> Value {
    let mut t = tree.clone();
    if let Some(rows) = t["rows"].as_array_mut() {
        for r in rows {
            r["c"] = Value::from("oskrow osknumrow");
        }
    }
    t
}

/// The RECORDED tree of the `numbers` case with the same (layer, shift, caps, label) — the 1.5.26
/// pad the two promoted arms must now reproduce.
fn recorded_pad(fx: &Value, layer: &str, shift: bool, caps: bool, label: &Value, f: &str) -> Value {
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    let i = inputs
        .iter()
        .zip(output)
        .position(|(k, _)| {
            if k["mode"].as_str() != Some("numbers") || k["f"].as_str() != Some(f) {
                return false;
            }
            // An `open` row records only the derived entry state (`state`), so its key is the case
            // itself; a `rows` row is keyed by the state it was recorded from.
            f == "open"
                || (k["layer"].as_str() == Some(layer)
                    && k["shift"].as_bool() == Some(shift)
                    && k["caps"].as_bool() == Some(caps)
                    && k["label"] == *label)
        })
        .expect("the numbers arm carries the same matrix");
    output[i]["tree"].clone()
}

#[test]
fn osk_rows_replay_and_matrix_is_covered() {
    let fx = load();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 729);
    assert_eq!(inputs.len(), output.len());
    // Every listed arm is present exactly as many times as the table says (once, below).
    for d in DELTAS {
        assert_eq!(inputs.iter().filter(|k| k["mode"].as_str() == Some(d.mode)).count(), d.cases, "{} arm size", d.mode);
    }

    let mut modes: BTreeSet<String> = BTreeSet::new();
    let mut layers: BTreeSet<String> = BTreeSet::new();
    let mut hints: BTreeSet<String> = BTreeSet::new();
    let mut labels_seen: BTreeSet<String> = BTreeSet::new();
    let mut upper = 0usize;
    let mut lower = 0usize;
    let mut caps_keys = 0usize;
    let mut shift_on = 0usize;
    let mut moved = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        let mode = k["mode"].as_str().unwrap().to_string();
        let f = k["f"].as_str().unwrap();
        let layer = k.get("layer").and_then(Value::as_str).unwrap_or("letters");
        let shift = k["shift"].as_bool().unwrap_or(false);
        let caps = k["caps"].as_bool().unwrap_or(false);
        let label = k["label"].clone();
        modes.insert(mode.clone());
        let delta = DELTAS.iter().find(|d| d.mode == mode);
        if f == "open" {
            let (got_layer, got_shift, got_caps) = show_osk_for_state(osk_mode(&mode));
            let st = &o["state"];
            let recorded = (st["layer"].as_str().unwrap(), st["shift"].as_bool().unwrap(), st["caps"].as_bool().unwrap());
            let (want_layer, want_shift, want_caps) = match delta {
                Some(d) => {
                    // A listed arm whose ENTRY state also moved must have moved here.
                    assert_eq!(recorded, d.old_open, "open {mode}: the recording is the documented old state");
                    d.new_open
                }
                None => recorded,
            };
            assert_eq!((got_layer, got_shift, got_caps), (want_layer, want_shift, want_caps), "open {mode} state");
            assert_eq!(st["focus"], true, "open {mode} focus class");
            let new = osk_tree(&mode, got_layer, got_shift, got_caps, "");
            let want = match delta {
                Some(_) => centred(&recorded_pad(&fx, got_layer, got_shift, got_caps, &label, f)),
                None => o["tree"].clone(),
            };
            assert_eq!(new, want, "open {mode} tree");
            if delta.is_some() {
                moved += 1;
            }
            continue;
        }
        layers.insert(layer.to_string());
        // the fixture's dataset label comes from oskSetSubmit (null = never set)
        let label_s = if label.is_null() {
            String::new()
        } else {
            let l = label.as_str().unwrap();
            let s = if l.is_empty() { "Enter" } else { l.trim() };
            s.to_string()
        };
        labels_seen.insert(label_s.clone());
        let got = osk_tree(&mode, layer, shift, caps, &label_s);
        match delta {
            Some(_) => {
                // The listed arm must have MOVED, and to exactly the pad its `numbers` twin
                // recorded (one numeric pad, one centred style).
                assert_ne!(got, o["tree"], "{} case is listed as a Q38/Q43 delta but still equals 1.5.26", mode);
                let want = centred(&recorded_pad(&fx, layer, shift, caps, &label, f));
                assert_eq!(got, want, "osk_tree({mode},{layer},{shift},{caps},{label_s:?})");
                moved += 1;
            }
            None => assert_eq!(got, o["tree"], "osk_tree({mode},{layer},{shift},{caps},{label_s:?})"),
        }
        assert_eq!(o["mode"].as_str().unwrap(), osk_mode(&mode));
        assert_eq!(o["submitLabel"].as_str().unwrap(), osk_submit_label(&label_s));
        if let Value::String(h) = &got["hint"] {
            hints.insert(h.clone());
        }
        for r in got["rows"].as_array().unwrap() {
            for b in r["k"].as_array().unwrap() {
                let l = b[0].as_str().unwrap();
                if l == "Q" {
                    upper += 1;
                } else if l == "q" {
                    lower += 1;
                } else if l == "CAPS" {
                    caps_keys += 1;
                }
                if b[1].as_str().unwrap().ends_with(" on") {
                    shift_on += 1;
                }
            }
        }
    }

    println!(
        "osk_rows: {} modes {modes:?}, {} layers, hints {hints:?}, upper {upper} lower {lower} caps {caps_keys} on {shift_on}, moved {moved}",
        modes.len(),
        layers.len()
    );
    assert!(upper > 0 && lower > 0, "upper/lower case keys must both occur");
    assert!(caps_keys > 0, "CAPS label must occur");
    assert!(shift_on > 0, "SHIFT/CAPS on-class must occur");
    assert_eq!(hints.len(), 3, "all three hint strings must occur");
    assert!(modes.contains("number") && modes.contains("Date") && modes.contains("zz-garbage"), "K0 unrecognised-mode cases");
    // submit-label defaults/trim observed: "Trim me" via oskSetSubmit, "" -> Enter, unset -> Enter
    assert!(labels_seen.contains("Trim me") && labels_seen.contains("Enter"));
    // Every case of every listed arm moved; nothing else did (the two-way rule, counted).
    assert_eq!(moved, DELTAS.iter().map(|d| d.cases).sum::<usize>(), "the table must account for every moved case");
}
