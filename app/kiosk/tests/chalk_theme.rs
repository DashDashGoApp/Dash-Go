#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-4 — the CHALKBOARD surface follows the ACTIVE THEME, gated against real WebKit captures of
//! the same board under two non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/chalk{paper,thanksgiving}_1920x1080.json` — the REAL 1.5.26
//! chalkboard (`app/ui/chalkboard.js`, opened by its launcher tile) after `_setTheme` applied the
//! theme the way `applyTheme` does (`config-runtime.js:26-29`). Each capture records its `theme`.
//!
//! WHAT IS COMPARED: every box and every text run below the surface's own root
//! (`div#chalkboard[17]>`), by owner key — background and border colour within ONE 8-bit step and,
//! for text, the run's colour. The six pen swatches keep their palette literals by spec
//! (`chalkboard.js` `SOFT`) and therefore match under every theme; everything else paints
//! `chalkboard.css`'s variables.
//!
//! MUTATION the gate catches: restore one `basic` literal at a use site (e.g. the panel's
//! `panel_st` background) and `chalkpaper` fails at once.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::kiosk::apps::chalk::Chalk;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::chalk::build_themed;
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

const UNITS: [(&str, &str); 2] = [("chalkpaper", "paper"), ("chalkthanksgiving", "thanksgiving")];

fn cap(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(base().join(format!("scenes/{name}_1920x1080.json"))).expect("capture")).expect("json")
}

/// The board state the committed unit was captured with: the payload's two strokes, the payload's
/// own clock (`chalk_capture` pins the same instant), no confirm bar, no status.
fn app(pay: &Value) -> Chalk {
    let now = pay["strokes"].as_array().map(|a| a.iter().filter_map(|s| s["expiresAt"].as_i64()).max().unwrap_or(0)).unwrap_or(0) + 1;
    Chalk::open(Some(pay), [0.0, 0.0, 1920.0, 1080.0], true, now)
}

fn key_of(owner: &str) -> Option<String> {
    const MARK: &str = "#chalkboard[17]";
    let i = owner.find(MARK)?;
    Some(owner[i + MARK.len()..].strip_prefix('>').unwrap_or("").to_string())
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0).le(&1).then(|| 0)
}

#[test]
fn the_chalkboard_paints_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let pay: Value = serde_json::from_slice(&std::fs::read(base().join("payload/chalk.json")).expect("payload")).expect("json");
    let a = app(&pay);
    let mut rp = rp.borrow_mut();
    let mut fails: Vec<String> = Vec::new();
    let mut grounds: Vec<(String, [u8; 4])> = Vec::new();

    for (scene, want) in UNITS {
        let cap = cap(scene);
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != expected {want}");
        let built = build_themed(&a, 1920.0, 1080.0, "lite", theme, &mut rp);
        let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> = built
            .items
            .iter()
            .filter_map(|it| Some((it.owner.clone()?, it.box_paint()?)))
            .collect();
        let mine_text: Vec<(String, [f32; 4])> = built
            .items
            .iter()
            .filter_map(|it| Some((it.owner.clone()?, it.color()?)))
            .collect();
        let (mut n, mut worst) = (0usize, 0u8);
        for it in cap["items"].as_array().expect("items") {
            let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
            let Some(k) = key_of(owner) else { continue };
            let tail = if k.is_empty() { "root".to_string() } else { k.rsplit('>').next().unwrap_or(&k).to_string() };
            match it.get("k").and_then(Value::as_str) {
                Some("b") => {
                    let (Some(bg), Some(bc), Some(bw)) = (
                        it["bg"].as_str().and_then(parse),
                        it["bc"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).and_then(parse),
                        it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64),
                    ) else { continue };
                    let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| key_of(o).as_deref() == Some(k.as_str())) else {
                        fails.push(format!("{scene}: MISSING box {tail}"));
                        continue;
                    };
                    match near(to8(*bbg), bg.quantised()) {
                        Some(_) => n += 1,
                        None => fails.push(format!("{scene}: {tail} bg built {:?} != capture {:?}", to8(*bbg), bg.quantised())),
                    }
                    if bw > 0.0 {
                        match near(to8(bbc[0]), bc.quantised()) {
                            Some(d) => worst = worst.max(d),
                            None => fails.push(format!("{scene}: {tail} bc built {:?} != capture {:?}", to8(bbc[0]), bc.quantised())),
                        }
                    }
                    if k.ends_with("section.cb-panel[0]") { grounds.push((scene.to_string(), bg.quantised())); }
                }
                Some("t") => {
                    let (Some(c), true) = (it["c"].as_str().and_then(parse), it.get("s").and_then(Value::as_str).is_some()) else { continue };
                    let Some((_, b)) = mine_text.iter().find(|(o, _)| key_of(o).as_deref() == Some(k.as_str())) else {
                        fails.push(format!("{scene}: MISSING text {tail}"));
                        continue;
                    };
                    match near(to8(*b), c.quantised()) {
                        Some(_) => n += 1,
                        None => fails.push(format!("{scene}: {tail} colour built {:?} != capture {:?}", to8(*b), c.quantised())),
                    }
                }
                _ => {}
            }
        }
        assert!(n >= 40, "{scene}: only {n} chalk items compared — the witness lost the board");
        assert!(worst <= 1, "{scene}: worst border delta {worst}");
    }
    assert_eq!(grounds.len(), UNITS.len(), "every unit must contribute its panel");
    assert_ne!(grounds[0].1, grounds[1].1, "paper and thanksgiving panels are identically painted");
    assert!(fails.is_empty(), "the chalkboard is theme-blind:\n{}", fails.join("\n"));
}

/// No re-blessing: the built `basic` board still matches the COMMITTED `chalk_1920x1080.json`.
#[test]
fn the_basic_chalkboard_still_matches_the_committed_capture() {
    let Some(rp) = replay() else { return };
    let pay: Value = serde_json::from_slice(&std::fs::read(base().join("payload/chalk.json")).expect("payload")).expect("json");
    let a = app(&pay);
    let mut rp = rp.borrow_mut();
    let cap = cap("chalk");
    let built = build_themed(&a, 1920.0, 1080.0, "lite", "basic", &mut rp);
    let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> = built
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, it.box_paint()?)))
        .collect();
    let (mut n, mut fails) = (0usize, Vec::new());
    for it in cap["items"].as_array().expect("items") {
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        if it.get("k").and_then(Value::as_str) != Some("b") { continue; }
        let Some(k) = key_of(owner) else { continue };
        let (Some(bg), Some(bc), Some(bw)) = (
            it["bg"].as_str().and_then(parse),
            it["bc"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).and_then(parse),
            it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64),
        ) else { continue };
        let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| key_of(o).as_deref() == Some(k.as_str())) else {
            fails.push(format!("MISSING {}", k.rsplit('>').next().unwrap_or(&k)));
            continue;
        };
        if near(to8(*bbg), bg.quantised()).is_none() {
            fails.push(format!("{} bg built {:?} != capture {:?}", k.rsplit('>').next().unwrap_or(&k), to8(*bbg), bg.quantised()));
        }
        if bw > 0.0 && near(to8(bbc[0]), bc.quantised()).is_none() {
            fails.push(format!("{} bc built {:?} != capture {:?}", k.rsplit('>').next().unwrap_or(&k), to8(bbc[0]), bc.quantised()));
        }
        n += 1;
    }
    assert!(n >= 26, "only {n} chalk boxes compared");
    assert!(fails.is_empty(), "the basic chalkboard drifted:\n{}", fails.join("\n"));
}
