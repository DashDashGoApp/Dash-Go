#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F10 — the PIN KEYPAD gated against the WebKit capture.
//!
//! WITNESS (`fixtures/visual/scenes/pinpad_<WxH>.json`): the REAL 1.5.26 pad, opened through
//! `peopleOpenInboxPINKeypad` (the function `openPINField` calls) on the People page's own copy,
//! with two digits entered and the app's own `Enter 4–8 digits, or tap Cancel.` notice showing
//! (`wk_scenes.py` unit `pinpad`). Bars: box edges <= 1 px, glyph placement <= 1.5 px.
//!
//! Non-vacuity: every captured pad box must be matched by owner key (the count is asserted, not
//! just printed), and two mutations must fail — a panel nudged 3 px and a key label changed by one
//! glyph. Both were run by hand (see the chunk report); a matcher reading a constant could not be
//! moved by either.
use std::cell::RefCell;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::pinpad::{build, masked, PadKind, PinPadSpec, ROOT_DIV_IDX};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// OT5-3: the 1920x1080 witness is the BALANCED twin (`pinpad_1920x1080_base.json`); 1024x600 was
/// captured balanced, so its shipped file is the base frame.
fn scene_path(wh: &str) -> PathBuf {
    let stem = if wh == "1920x1080" { format!("pinpad_{wh}_base") } else { format!("pinpad_{wh}") };
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("fixtures/visual/scenes/{stem}.json"))
}

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn cap_boxes(cap: &Value, needle: &str) -> Vec<(String, [f64; 4])> {
    let mut out = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("b") {
            continue;
        }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains(needle) {
            continue;
        }
        let Some(r) = it["r"].as_array() else { continue };
        if r.len() != 4 {
            continue;
        }
        out.push((o.to_string(), [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]));
    }
    out
}

fn cap_run(cap: &Value, needle: &str) -> Option<(f64, f64)> {
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") {
            continue;
        }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.ends_with(needle) {
            continue;
        }
        let g = it["g"].as_array()?.first()?.as_array()?;
        return Some((g[1].as_f64()?, g[2].as_f64()?));
    }
    None
}

fn cap_run_text(cap: &Value, needle: &str) -> Option<String> {
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") {
            continue;
        }
        if it["owner"].as_str() == Some(needle) {
            return it["s"].as_str().map(str::to_string);
        }
    }
    None
}

fn edges(r: [f64; 4]) -> [f64; 4] {
    [r[0], r[1], r[0] + r[2], r[1] + r[3]]
}

#[test]
fn every_pad_box_and_run_matches_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only pin-pad gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut grand_total = 0usize;
    for wh in ["1920x1080", "1024x600"] {
        let cap: Value = serde_json::from_slice(&std::fs::read(scene_path(wh)).expect("capture")).expect("json");
        let (vw, vh) = (cap["viewport"]["w"].as_f64().unwrap(), cap["viewport"]["h"].as_f64().unwrap());
        let profile = cap["profile"].as_str().unwrap();
        let spec = PinPadSpec {
            kind: PadKind::People,
            title: "New personal inbox PIN",
            detail: "Choose 4\u{2013}8 digits for this shared-display inbox.",
            value: "48",
            notice: "Enter 4\u{2013}8 digits, or tap Cancel.",
            root_idx: ROOT_DIV_IDX,
            profile,
        };
        let built = build(&spec, (vw, vh), &mut rp);
        assert!(built.unsupported.is_empty(), "{wh}: the pad paints nothing the renderer cannot: {:?}", built.unsupported);
        assert_eq!(masked(spec.value), "\u{2022}\u{2022}", "masking is one bullet per digit");

        let capb = cap_boxes(&cap, "people-inbox-pin-keypad");
        assert_eq!(capb.len(), 17, "{wh}: scrim + panel + display + 12 keys + 2 action buttons");
        let builtb: Vec<(String, [f64; 4])> = built
            .items
            .iter()
            .filter_map(|i| {
                let o = i.owner.clone()?;
                let (r, _, _, _) = i.box_geom()?;
                o.contains("people-inbox-pin-keypad").then(|| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
            })
            .collect();

        let mut worst = 0.0f64;
        let mut matched = 0usize;
        for (o, c) in &capb {
            let Some((_, b)) = builtb.iter().find(|(k, _)| k == o) else {
                panic!("{wh}: the builder painted no box for captured owner {o}");
            };
            let (ce, be) = (edges(*c), edges(*b));
            let d = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
            worst = worst.max(d);
            if d <= 1.0 {
                matched += 1;
            }
        }
        assert_eq!(matched, capb.len(), "{wh}: every captured pad box must match by owner (worst edge {worst:.2} px)");
        assert!(worst <= 1.0, "{wh}: worst pad box edge delta {worst:.2} px > 1 px");
        grand_total += matched;

        // Runs: first glyph placement for the title, detail, dots, notice and every key label.
        let capruns: Vec<String> = cap["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["k"].as_str() == Some("t"))
            .filter_map(|i| i["owner"].as_str().map(str::to_string))
            .filter(|o| o.contains("people-inbox-pin-keypad"))
            .collect();
        assert_eq!(capruns.len(), 18, "{wh}: title + detail + dots + notice + 12 key labels + 2 action labels");
        let mut worst_text = 0.0f64;
        for key in &capruns {
            let (cx, cy) = cap_run(&cap, key).unwrap_or_else(|| panic!("{wh}: no glyph for {key}"));
            let (_, bx, by, btext) = built
                .runs
                .iter()
                .find(|(k, _, _, _)| k == key)
                .unwrap_or_else(|| panic!("{wh}: the builder painted no run {key}"));
            // The string itself, not just where it landed: a relabelled key is a different key.
            assert_eq!(btext, &cap_run_text(&cap, key).unwrap_or_default(), "{wh}: {key} paints the wrong text");
            let d = ((cx - bx).abs()).max((cy - by).abs());
            worst_text = worst_text.max(d);
            assert!(d <= 1.5, "{wh}: {key} placed {d:.2} px off (built {bx:.2},{by:.2} vs capture {cx:.2},{cy:.2})");
        }
        assert!(worst_text <= 1.5);
        eprintln!("{wh}: {matched} boxes exact, {} runs (worst glyph {worst_text:.2} px)", capruns.len());
    }
    assert_eq!(grand_total, 34, "both viewports matched ({grand_total} boxes)");
}
