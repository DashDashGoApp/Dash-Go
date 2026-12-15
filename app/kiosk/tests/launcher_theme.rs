#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-4 — the APP LAUNCHER overlay follows the ACTIVE THEME, gated against real WebKit captures
//! of the same overlay under two non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/launcher{paper,thanksgiving}_1920x1080.json` — the REAL 1.5.26
//! launcher (lite profile, 1920x1080) opened by the app's own `_openLauncher` (the `#applauncher`
//! tile grid) after `_setTheme` applied the theme the way `applyTheme` does (`config-runtime.js:26-29`:
//! one `:root{}` node + `html[data-theme]`). Each capture records its `theme`, so the gate reads the
//! theme FROM the witness it compares against.
//!
//! WHAT IS COMPARED: the overlay's own boxes — the scrim `#applauncher`, `section.app-launcher-panel`,
//! `button#applauncherclose` and the nine `button.app-launcher-tile` — by OWNER KEY, background and
//! border colour within ONE 8-bit step, plus the four text runs the head and tiles paint (h2, subtitle,
//! a tile title, a tile detail). The icons are `Svg` items: their stroke is the theme's `--accent` and
//! the dashboard-control knobs' fill is its `--panel`, both asserted on the emitted SVG string.
//!
//! 1.5.26 source: `app/ui/css/dashboard/app-launcher.css:1-8` — `#applauncher`'s `rgba(0,0,0,.58)`
//! scrim (a literal, no theme variable), `.app-launcher-panel{background:var(--bg)}`, and
//! `var(--line)` borders, `var(--panel)` tiles/close, `var(--fg)` text, `var(--dim)` detail and
//! `var(--accent)` icons.
//!
//! MUTATION the gate catches: put the `basic` panel literal back (`launcher.rs`, `panel_st`) and
//! `launcherpaper` fails at once (its panel is `rgb(244, 239, 228)`).
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::build_launcher_overlay_themed;
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// The two themed units. A capture that lost its `theme` must not silently compare as `basic`.
const UNITS: [(&str, &str); 2] = [("launcherpaper", "paper"), ("launcherthanksgiving", "thanksgiving")];

fn cap_json(name: &str) -> Value {
    // OT5-3: the 1920x1080 witnesses are the BALANCED twins (`<unit>_1920x1080_base.json`).
    serde_json::from_slice(&std::fs::read(base().join(format!("scenes/{name}_1920x1080_base.json"))).expect("capture")).expect("json")
}

fn payload() -> Value {
    serde_json::from_slice(&std::fs::read(base().join("payload/launcher.json")).expect("payload")).expect("json")
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    let d = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    (d <= 1).then_some(d)
}

/// Every launcher box the capture paints, as `(owner, bg, bc, bw)`.
fn cap_box(it: &Value) -> Option<(String, [u8; 4], [u8; 4], f64)> {
    let owner = it.get("owner")?.as_str()?.to_string();
    if !owner.contains("#applauncher") { return None; }
    let bg = parse(it.get("bg")?.as_str()?)?;
    let bc = parse(it.get("bc")?.as_array()?.first()?.as_str()?)?;
    let bw = it.get("bw")?.as_array()?.first()?.as_f64()?;
    Some((owner, bg.quantised(), bc.quantised(), bw))
}

#[test]
fn the_launcher_paints_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let pay = payload();
    let mut rp = rp.borrow_mut();
    let mut fails: Vec<String> = Vec::new();
    let mut panels: Vec<(String, [u8; 4])> = Vec::new();

    for (scene, want) in UNITS {
        let cap = cap_json(scene);
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != expected {want}");

        let built = build_launcher_overlay_themed(&pay, (1920.0, 1080.0), "balanced", theme, &mut rp);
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
            if it.get("k").and_then(Value::as_str) != Some("b") { continue; }
            let Some((owner, cbg, cbc, cbw)) = cap_box(it) else { continue };
            let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
            let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| *o == owner) else {
                fails.push(format!("{scene}: MISSING launcher box {tail}"));
                continue;
            };
            match near(to8(*bbg), cbg) {
                Some(d) => worst = worst.max(d),
                None => fails.push(format!("{scene}: {tail} bg built {:?} != capture {cbg:?}", to8(*bbg))),
            }
            if cbw > 0.0 {
                match near(to8(bbc[0]), cbc) {
                    Some(d) => worst = worst.max(d),
                    None => fails.push(format!("{scene}: {tail} bc built {:?} != capture {cbc:?}", to8(bbc[0]))),
                }
            }
            if owner.ends_with("section.app-launcher-panel[0]") {
                panels.push((scene.to_string(), cbg));
            }
            n += 1;
        }
        // Text: the head's h2/subtitle and two tile runs, coloured by the same palette.
        for it in cap["items"].as_array().expect("items") {
            if it.get("k").and_then(Value::as_str) != Some("t") { continue; }
            let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
            if !owner.contains("#applauncher") { continue; }
            let Some(cc) = it.get("c").and_then(Value::as_str).and_then(parse) else { continue };
            let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
            let Some((_, b)) = mine_text.iter().find(|(o, _)| o == owner) else {
                fails.push(format!("{scene}: MISSING launcher text {tail}"));
                continue;
            };
            match near(to8(*b), cc.quantised()) {
                Some(d) => worst = worst.max(d),
                None => fails.push(format!("{scene}: {tail} colour built {:?} != capture {:?}", to8(*b), cc.quantised())),
            }
            n += 1;
        }
        assert!(n >= 12, "{scene}: only {n} launcher items compared — the witness lost the overlay");
        assert!(worst <= 1, "{scene}: worst channel delta {worst}");
    }

    assert!(fails.is_empty(), "the launcher is theme-blind:\n{}", fails.join("\n"));
    assert_eq!(panels.len(), UNITS.len(), "every unit must contribute its panel");
    assert_ne!(panels[0].1, panels[1].1, "paper and thanksgiving panels are identically painted");
}

/// The tile ICONS: `app-launcher.css:8` strokes them with `var(--accent)` and the dashboard-control
/// art fills its knobs with `var(--panel)` — both must come from the theme, not the `basic` literal.
#[test]
fn the_tile_icons_carry_the_theme_accent() {
    let Some(rp) = replay() else { return };
    let pay = payload();
    let mut rp = rp.borrow_mut();
    for (scene, _) in UNITS {
        let cap = cap_json(scene);
        let theme = cap["theme"].as_str().expect("theme");
        let built = build_launcher_overlay_themed(&pay, (1920.0, 1080.0), "balanced", theme, &mut rp);
        let svgs: Vec<&str> = built.items.iter().filter_map(|i| i.svg_src()).collect();
        assert!(svgs.len() >= 9, "{scene}: only {} tile icons painted", svgs.len());
        let pal = dashgo_kiosk::visual::palette::Palette::from_theme(theme);
        let stroke = format!("stroke=\"{}\"", pal.accent().css());
        assert!(svgs.iter().all(|s| s.contains(&stroke)), "{scene}: a tile icon is not stroked with the theme accent");
        // The dashboard-control knobs' `fill:var(--panel)` (the only icon with a panel fill).
        let fill = format!("fill=\"{}\"", pal.panel().css());
        assert!(svgs.iter().any(|s| s.contains(&fill)), "{scene}: the control icon's knobs lost the theme panel");
    }
}

/// The `basic` theme is NOT re-blessed: the built overlay still matches the COMMITTED
/// `launcher_1920x1080.json` box for box with zero fixture edits.
#[test]
fn the_basic_launcher_still_matches_the_committed_capture() {
    let Some(rp) = replay() else { return };
    let cap = cap_json("launcher");
    let pay = payload();
    let mut rp = rp.borrow_mut();
    let built = build_launcher_overlay_themed(&pay, (1920.0, 1080.0), "balanced", "basic", &mut rp);
    let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> = built
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, it.box_paint()?)))
        .collect();
    let (mut n, mut fails) = (0usize, Vec::new());
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("b") { continue; }
        let Some((owner, cbg, cbc, cbw)) = cap_box(it) else { continue };
        let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
        let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| *o == owner) else {
            fails.push(format!("MISSING {tail}"));
            continue;
        };
        if near(to8(*bbg), cbg).is_none() {
            fails.push(format!("{tail} bg built {:?} != capture {cbg:?}", to8(*bbg)));
        }
        if cbw > 0.0 && near(to8(bbc[0]), cbc).is_none() {
            fails.push(format!("{tail} bc built {:?} != capture {cbc:?}", to8(bbc[0])));
        }
        n += 1;
    }
    assert!(n >= 12, "only {n} launcher boxes compared");
    assert!(fails.is_empty(), "the basic launcher drifted:\n{}", fails.join("\n"));
}
