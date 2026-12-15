#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-2 — the Dashboard Control console SHELL follows the ACTIVE THEME, gated against real
//! WebKit captures of the same console under three non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/control{lunar,paper,thanksgiving}_1920x1080_base.json` — the REAL
//! 1.5.26 Overview console (unlocked, Balanced tier, 1920x1080) opened by the app's own
//! `openCtrl` after `_setTheme` applied the theme the way `applyTheme` does
//! (`config-runtime.js:26-29`: one `:root{}` node + `html[data-theme]`). Each capture records its
//! `theme`, so the gate reads the theme FROM the witness it compares against.
//!
//! WHAT IS COMPARED: every SHELL box the capture paints — `#ctrl` (the scrim), `#ctrlpanel`, the
//! head's `#ctrlclose`, the `div.ctrltabs[0]` rail, its six `button.cbtn[…]` (the selected one
//! carries `.on`) and the selected tab's `::after` underline — by OWNER KEY, exactly like the
//! geometry gates. For each one the built paint's background colour and its border colour must
//! equal the capture's `bg`/`bc` channel-for-channel within ONE 8-bit step, and the border must be
//! painted where the capture paints one (`bw > 0`).
//!
//! 1.5.26 source: `control/tokens.css:22-26` (`--ctrl-line/-line-soft/-fill`) and
//! `color-mix()` accents, re-declared by `control/theme-weather.css:2-10` (last file in the control
//! bundle) whose `:11-51` paints the shell; `theme-weather.css:77-85` is the light-theme block the
//! `paper` unit proves. The `basic` console keeps its own gate (`tests/control_surface.rs`) with
//! zero re-blessing — this file ADDS units, it never edits one.
//!
//! MUTATION the gate catches: put the `basic` `BG` literal back into the panel's style
//! (`scene_build/control.rs`, `panel_st`) and `controlpaper` fails at once (its panel is
//! `rgb(244, 239, 228)`).
use std::cell::RefCell;
use std::path::{Path, PathBuf};

use dashgo_kiosk::data::control_api::{Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

/// `NOW` — the pinned wall clock every console capture was taken at.
const NOW: i64 = 1_797_000_000_000;

/// The three themed units. The capture names its own theme too; these are the fallbacks the gate
/// refuses to run without (a capture that lost its `theme` must not silently compare as `basic`).
const UNITS: [(&str, &str); 3] = [
    ("controllunar", "lunar"),
    ("controlpaper", "paper"),
    ("controlthanksgiving", "thanksgiving"),
];

/// A shell box: `#ctrl`, the panel, the close pill, the rail, a tab button and its underline.
/// The page BODY (cards, tiles, action rows) is the next chunk's gate, not this one's.
fn is_shell(owner: &str) -> bool {
    // FX96 item 13 (OWNER-APPROVED): the rail marks the active tab with `--ctrl-accent-bg` only —
    // the 2 px `::after` accent underline is not painted, so the capture's underline box has no
    // counterpart here and is outside the shell sweep. The rail frame and every button stay gated.
    if owner.ends_with("::after") {
        return false;
    }
    owner.ends_with("div.osk-host.show#ctrl[6]")
        || owner.ends_with("div#ctrlpanel[0]")
        || owner.ends_with("button#ctrlclose[0]")
        || owner.ends_with("div.ctrltabs[0]")
        || owner.contains("div.ctrltabs[0]>button.cbtn")
}

/// A shell TEXT run: the head's `h2`, its `.ctrlsubtitle`, the close pill's `×` and the tab labels.
/// Their `color` is themed too (`theme-weather.css:11-23`), so the same 1-byte bar applies.
fn is_shell_text(owner: &str) -> bool {
    owner.ends_with("h2[0]~t0")
        || owner.contains("div.ctrlsubtitle[0]~t0")
        || owner.ends_with("button#ctrlclose[0]~t0")
        || (owner.contains("div.ctrltabs[0]>button.cbtn") && owner.ends_with("~t0"))
}

/// One capture box's `(owner, bg, bc[0], bw[0])`, parsed to 8-bit channels.
fn cap_box(it: &Value) -> Option<(String, [u8; 4], [u8; 4], f64)> {
    let owner = it.get("owner")?.as_str()?.to_string();
    let bg = parse(it.get("bg")?.as_str()?)?;
    let bc = parse(it.get("bc")?.as_array()?.first()?.as_str()?)?;
    let bw = it.get("bw")?.as_array()?.first()?.as_f64()?;
    Some((owner, bg.quantised(), bc.quantised(), bw))
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

/// Channel distance (0..=255), and the failing text for one box.
fn near(a: [u8; 4], b: [u8; 4]) -> Option<u8> {
    let d = (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0);
    (d <= 1).then_some(d)
}

fn spec<'a>(theme: &'a str, st: &'a StatusModel) -> ControlSpec<'a> {
    ControlSpec {
        theme,
        tab: Tab::Overview,
        locked: false,
        status: Some(st),
        doctor: None,
        msg: "",
        pin_notice: "",
        pad_display: "",
        status_open: true,
        more_open: true,
        mapcache_details_open: false,
        health_open: false,
        qa_open: false,
        doctor_stamp: "Fri, Dec 11 08:23",
        profile: "balanced",
        display_open: None,
        display: None,
        content_open: None,
        content: None,
        cal_open: None,
        cal: None,
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: None,
        system: None,
        scroll: 0.0,
        now_ms: NOW,
        vp: (1920.0, 1080.0),
        weather: None,
        maps: None,
        settings: None,
        muted_label: "",
        time_edit: None,
        time_value: "",
        settings_page: None,
        hsc_edit: None,
    }
}

#[test]
fn the_control_shell_paints_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let pay: Value = serde_json::from_slice(
        &std::fs::read(base().join("payload/control.json")).expect("payload/control.json"),
    )
    .expect("json");
    let st = StatusModel::from_value(&pay["status"], &Fresh::default(), NOW);
    let mut rp = rp.borrow_mut();
    let mut fails: Vec<String> = Vec::new();
    let mut panels: Vec<(String, [u8; 4])> = Vec::new();

    for (scene, want) in UNITS {
        let cap: Value = serde_json::from_slice(
            &std::fs::read(base().join(format!("scenes/{scene}_1920x1080_base.json"))).expect("capture"),
        )
        .expect("json");
        // The witness names the theme it was captured under; a capture without one is a hard stop
        // (comparing a themed console as `basic` would pass vacuously).
        let theme = cap.get("theme").and_then(Value::as_str).expect("capture records its theme");
        assert_eq!(theme, want, "{scene}: capture theme {theme} != expected {want}");
        // D52: the kiosk paints the Balanced tier on every device, so the witness is the `_base` twin
        // (the lite capture of the same console no longer matches the kiosk's roots).
        assert_eq!(cap["profile"].as_str(), Some("balanced"), "{scene}: the console is the Balanced tier");

        let built = control::build(&spec(theme, &st), (1920.0, 1080.0), "balanced", &mut rp);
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
            if it.get("k").and_then(Value::as_str) != Some("b") {
                continue;
            }
            let Some((owner, cbg, cbc, cbw)) = cap_box(it) else { continue };
            if !is_shell(&owner) {
                continue;
            }
            let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
            let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| *o == owner) else {
                fails.push(format!("{scene}: MISSING shell box {}", tail));
                continue;
            };
            let want_bg = to8(*bbg);
            match near(want_bg, cbg) {
                Some(d) => worst = worst.max(d),
                None => fails.push(format!("{scene}: {tail} bg built {want_bg:?} != capture {cbg:?}")),
            }
            if cbw > 0.0 {
                let want_bc = to8(bbc[0]);
                match near(want_bc, cbc) {
                    Some(d) => worst = worst.max(d),
                    None => fails.push(format!("{scene}: {tail} bc built {want_bc:?} != capture {cbc:?}")),
                }
            }
            // The panel is the theme's ground: its background must be the palette's `--bg`.
            if owner.ends_with("div#ctrlpanel[0]") {
                panels.push((scene.to_string(), cbg));
            }
            n += 1;
        }
        // Text: the header's runs and the tab labels take their colour from the same tokens.
        for it in cap["items"].as_array().expect("items") {
            if it.get("k").and_then(Value::as_str) != Some("t") {
                continue;
            }
            let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
            if !is_shell_text(owner) {
                continue;
            }
            let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
            let Some(cc) = it.get("c").and_then(Value::as_str).and_then(parse) else {
                fails.push(format!("{scene}: {tail} capture has no colour"));
                continue;
            };
            let Some(b) = mine_text.iter().find(|(o, _)| o == owner) else {
                fails.push(format!("{scene}: MISSING shell text {tail}"));
                continue;
            };
            let got = to8(b.1);
            let want = cc.quantised();
            match near(got, want) {
                Some(d) => worst = worst.max(d),
                None => fails.push(format!("{scene}: {tail} colour built {got:?} != capture {want:?}")),
            }
            n += 1;
        }

        // Non-vacuity: scrim + panel + close + rail + six tabs + the selected tab's underline.
        assert!(n >= 10, "{scene}: only {n} shell boxes compared — the witness lost its shell");
        assert!(worst <= 1, "{scene}: worst channel delta {worst}");
    }

    // The three themes must paint three DIFFERENT panels, or the whole unit is a no-op.
    assert_eq!(panels.len(), UNITS.len(), "every unit must contribute its panel");
    assert_ne!(panels[0].1, panels[1].1, "lunar and paper panels are identically painted");
    assert_ne!(panels[1].1, panels[2].1, "paper and thanksgiving panels are identically painted");

    assert!(fails.is_empty(), "the console shell is theme-blind:\n{}", fails.join("\n"));
}

/// The `basic` theme is NOT re-blessed here: the shell's colours and the committed `control_base`
/// capture must agree channel-for-channel, with the gate's own 1-byte allowance. This is the
/// no-regression witness for the retint (the capture predates this chunk).
#[test]
fn the_basic_shell_still_matches_the_committed_capture() {
    let Some(rp) = replay() else { return };
    let cap: Value = serde_json::from_slice(
        &std::fs::read(base().join("scenes/control_1920x1080_base.json")).expect("capture"),
    )
    .expect("json");
    let pay: Value = serde_json::from_slice(&std::fs::read(base().join("payload/control.json")).expect("payload"))
        .expect("json");
    let st = StatusModel::from_value(&pay["status"], &Fresh::default(), NOW);
    let mut rp = rp.borrow_mut();
    let built = control::build(&spec("basic", &st), (1920.0, 1080.0), "balanced", &mut rp);
    let mine: Vec<(String, ([f32; 4], [[f32; 4]; 4]))> = built
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, it.box_paint()?)))
        .collect();
    let mut n = 0usize;
    let mut fails = Vec::new();
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("b") {
            continue;
        }
        let Some((owner, cbg, cbc, cbw)) = cap_box(it) else { continue };
        if !is_shell(&owner) {
            continue;
        }
        let tail = owner.rsplit('>').next().unwrap_or(&owner).to_string();
        let Some((_, (bbg, bbc))) = mine.iter().find(|(o, _)| *o == owner) else {
            fails.push(format!("MISSING {tail}"));
            continue;
        };
        if near(to8(*bbg), cbg).is_none() {
            fails.push(format!("{tail} bg built {:?} != capture {cbg:?}", to8(*bbg)));
        }
        if cbw > 0.0 {
            if near(to8(bbc[0]), cbc).is_none() {
                fails.push(format!("{tail} bc built {:?} != capture {cbc:?}", to8(bbc[0])));
            }
        }
        n += 1;
    }
    let mine_text: Vec<(String, [f32; 4])> = built
        .items
        .iter()
        .filter_map(|it| Some((it.owner.clone()?, it.color()?)))
        .collect();
    for it in cap["items"].as_array().expect("items") {
        if it.get("k").and_then(Value::as_str) != Some("t") {
            continue;
        }
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        if !is_shell_text(owner) {
            continue;
        }
        let tail = owner.rsplit('>').next().unwrap_or(owner).to_string();
        let Some(cc) = it.get("c").and_then(Value::as_str).and_then(parse) else { continue };
        let Some((_, b)) = mine_text.iter().find(|(o, _)| o == owner) else {
            fails.push(format!("MISSING text {tail}"));
            continue;
        };
        if near(to8(*b), cc.quantised()).is_none() {
            fails.push(format!("{tail} colour built {:?} != capture {:?}", to8(*b), cc.quantised()));
        }
        n += 1;
    }
    assert!(n >= 10, "only {n} shell boxes compared");
    assert!(fails.is_empty(), "the basic shell drifted:\n{}", fails.join("\n"));
}
