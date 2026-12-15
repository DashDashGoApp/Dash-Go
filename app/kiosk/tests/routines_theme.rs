#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-4 — the ROUTINES app SHELL + HEAD follows the ACTIVE THEME, gated against real WebKit
//! captures of the same app under two non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/routines{paper,thanksgiving}_1920x1080.json` — the REAL 1.5.26
//! Routines app (opened by its launcher tile) after `_setTheme` applied the theme the way
//! `applyTheme` does (`config-runtime.js:26-29`). Each capture records its `theme`.
//!
//! SCOPE, stated exactly: the gate compares every ROUTINES item whose owner key the port already
//! shares with the capture — the shared APP SHELL (`appshell::build_themed`: root scrim, `.rt-panel`,
//! `.rt-head`, `h2#routines-title`, `#routines-status`, `button.rt-close`, the `.rt-tabs` rail and
//! its four `button.rt-tab`) — by background/border colour within ONE 8-bit step, and the text runs
//! that hang off those keys by colour. A capture-only key (the session cards' `button.rt-action`,
//! `section.rt-session`, …) is NOT a colour claim: this port's body owner keys for those elements
//! still diverge from the capture's class list, which is a geometry-key question for a later chunk,
//! not something this retint may paper over. The floor is the number of items that must match, so
//! the unit cannot pass vacuously.
//!
//! 1.5.26 source: `routines.css` (`var(--bg)`, `var(--line)`, `var(--panel)`, `var(--fg)`,
//! `var(--dim)`, `var(--card)`, `var(--accent)`) — the CSS the port paints from.
//!
//! MUTATION the gate catches: restore the `basic` panel literal (`appshell.rs`, `build_themed`'s
//! `panel_image` / `C.bg`) and `routinespaper` fails at once.
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::data::routines_api::RData;
use dashgo_kiosk::kiosk::apps::{self, routines::RoutinesApp};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::appshell;
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

const UNITS: [(&str, &str); 2] = [("routinespaper", "paper"), ("routinesthanksgiving", "thanksgiving")];

fn cap(name: &str) -> Value {
    // OT5-3: the 1920x1080 witnesses are the BALANCED twins.
    serde_json::from_slice(&std::fs::read(base().join(format!("scenes/{name}_1920x1080_base.json"))).expect("capture")).expect("json")
}

fn app() -> RoutinesApp {
    let pay: Value = serde_json::from_slice(&std::fs::read(base().join("payload/routines.json")).expect("payload")).expect("json");
    let data = RData {
        state: pay.get("state").cloned().unwrap_or(Value::Null),
        summary: pay.get("summary").cloned().unwrap_or(Value::Null),
        day: pay.get("day").cloned().unwrap_or(Value::Null),
    };
    let mut a = RoutinesApp::open(data, "2026-11-19");
    a.seed_expansion(); // the route seeds the first Today render (`routines.js:61`)
    a
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0).le(&1).then(|| 0)
}

/// The whole frame the production path composes: the shell painted under `theme`, then the Routines
/// body hung off the shell's own body key/port.
fn frame(theme: &str, a: &RoutinesApp, rp: &mut Replay) -> Vec<std::sync::Arc<dashgo_kiosk::render::scene::Item>> {
    let app = apps::by_id("routines").expect("routines registry entry");
    let spec = apps::shell_spec(app, true);
    let shell = appshell::build_themed(&spec, (1920.0, 1080.0), "lite", theme, rp);
    let mut items = shell.items;
    let body = a.build_body_themed(&shell.body_key, shell.body, theme, rp);
    items.extend(body.items);
    items
}

fn is_app(owner: &str) -> bool {
    owner.contains("#routines[") || owner.contains("#routines-body[")
}

#[test]
fn the_routines_app_paints_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let a = app();
    let mut rp = rp.borrow_mut();
    let mut fails: Vec<String> = Vec::new();
    let mut grounds: Vec<(String, [u8; 4])> = Vec::new();

    for (scene, want) in UNITS {
        let c = cap(scene);
        let theme = c.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != expected {want}");
        let built = frame(theme, &a, &mut rp);
        let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> =
            built.iter().filter_map(|it| Some((it.owner.clone()?, it.box_paint()?))).collect();
        let mine_text: Vec<(String, [f32; 4])> = built.iter().filter_map(|it| Some((it.owner.clone()?, it.color()?))).collect();
        let (mut n, mut worst) = (0usize, 0u8);
        for it in c["items"].as_array().expect("items") {
            let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
            if !is_app(owner) { continue; }
            let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
            match it.get("k").and_then(Value::as_str) {
                Some("b") => {
                    let (Some(bg), Some(bc), Some(bw)) = (
                        it["bg"].as_str().and_then(parse),
                        it["bc"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).and_then(parse),
                        it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64),
                    ) else { continue };
                    // Capture-only key: not a colour claim this port can make yet (module docs).
                    let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| o == owner) else { continue };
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
                    if owner.ends_with("section.rt-panel[0]") { grounds.push((scene.to_string(), bg.quantised())); }
                }
                Some("t") => {
                    let Some(cc) = it["c"].as_str().and_then(parse) else { continue };
                    let Some((_, b)) = mine_text.iter().find(|(o, _)| o == owner) else { continue };
                    match near(to8(*b), cc.quantised()) {
                        Some(_) => n += 1,
                        None => fails.push(format!("{scene}: {tail} colour built {:?} != capture {:?}", to8(*b), cc.quantised())),
                    }
                }
                _ => {}
            }
        }
        assert!(fails.is_empty(), "{scene}: the Routines surface is theme-blind:\n{}", fails.join("\n"));
        assert!(n >= 12, "{scene}: only {n} routines items compared — the witness lost the shared keys");
        assert!(worst <= 1, "{scene}: worst border delta {worst}");
    }
    assert_eq!(grounds.len(), UNITS.len(), "every unit must contribute its panel");
    assert_ne!(grounds[0].1, grounds[1].1, "paper and thanksgiving panels are identically painted");
}

/// No re-blessing: `basic` still matches the COMMITTED `routines_1920x1080.json` on the same keys.
#[test]
fn the_basic_routines_app_still_matches_the_committed_capture() {
    let Some(rp) = replay() else { return };
    let a = app();
    let mut rp = rp.borrow_mut();
    let c = cap("routines");
    let built = frame("basic", &a, &mut rp);
    let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> =
        built.iter().filter_map(|it| Some((it.owner.clone()?, it.box_paint()?))).collect();
    let (mut n, mut fails) = (0usize, Vec::new());
    for it in c["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("b") { continue; }
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        if !is_app(owner) { continue; }
        let (Some(bg), Some(bc), Some(bw)) = (
            it["bg"].as_str().and_then(parse),
            it["bc"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).and_then(parse),
            it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64),
        ) else { continue };
        let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
        let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| o == owner) else { continue };
        if near(to8(*bbg), bg.quantised()).is_none() {
            fails.push(format!("{tail} bg built {:?} != capture {:?}", to8(*bbg), bg.quantised()));
        }
        if bw > 0.0 && near(to8(bbc[0]), bc.quantised()).is_none() {
            fails.push(format!("{tail} bc built {:?} != capture {:?}", to8(bbc[0]), bc.quantised()));
        }
        n += 1;
    }
    assert!(n >= 6, "only {n} routines boxes compared");
    assert!(fails.is_empty(), "the basic Routines surface drifted:\n{}", fails.join("\n"));
}
