#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! OT0 — the BALANCED (base) 1920x1080 witnesses.
//!
//! Phase A of the one-tier round: the kiosk is about to paint the base look everywhere, so every
//! 1920x1080 frame that existed only as Lite (`body.ctrl-lite` / `html.profile-lite`, TA2 §F3)
//! now has a base sibling captured from the REAL 1.5.26 web UI in the pinned WebKitGTK 2.52.6
//! container, same synthetic payload and pinned day as its lite twin, `profile: "balanced"`.
//!
//! This gate is the cheap structural half of that contract (the pixel gates come later in phase B):
//! each file is loaded through the SAME loader its existing gate uses — [`StaticScene::load`] for a
//! captured display list (`tests/control_messages_drawer.rs`, `tests/alertbar_seam.rs`) and
//! [`StyleTable::load`] for a paint-style table (`tests/fx84_surface_cycles.rs`, every S2 table) —
//! and then asserted to be (a) parseable, (b) `profile == "balanced"`, (c) rooted at `html[0]` /
//! `html[0]>body[0]`, never the lite root (`profile-lite` / `ctrl-lite`), and (d) non-vacuous.
//!
//! The paired lite files are asserted too, in the OPPOSITE direction: they must still be `lite`
//! and rooted `html.profile-lite[0]`, so this test fails if a base capture was written over a lite
//! one (the exact mistake phase A must not make).
use std::path::{Path, PathBuf};

use dashgo_kiosk::kiosk::StaticScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

/// The 51 Control captures that existed only as Lite at 1920x1080 (TA2 §F3), by file stem.
/// OT6 retired the `controlsetprofile` unit with the profile card (D52): neither its base nor its
/// lite twin exists any more, so it leaves this list rather than turning the gate into a skip.
const CONTROL_UNITS: [&str; 51] = [
    "control", "controlbday", "controlbuiltins", "controlbuiltinsopen", "controlcalcache",
    "controlcalhealth", "controlcallayout", "controlcalmoon", "controlcals", "controlcalsched",
    "controlcalspaper", "controlcalsthanksgiving", "controlcalvis", "controlceleb", "controldisp",
    "controldisplay", "controldisplaym", "controldisplays", "controldisplayspaper",
    "controldisplaysthanksgiving", "controldisplayw", "controlfeeds", "controlhealth",
    "controlhscnew", "controllunar", "controlmsg", "controlpaper", "controlpin", "controlsched",
    "controlsetloc", "controlsetpaper", "controlsetpeople", "controlsetsec",
    "controlsetthanksgiving", "controlsettodo", "controlsrcs", "controlsysdiag",
    "controlsysdiagpaper", "controlsysdiagthanksgiving", "controlsyshist", "controlsyslog",
    "controlsyspkg", "controlsyspower", "controlsysterm", "controlsysupdate", "controltemp",
    "controltemppaper", "controltempthanksgiving", "controlthanksgiving", "controltheme",
    "controlvisual",
];

/// The popup priority batch (day popup List/Timeline, weather hourly, launcher, OAuth QR, chalk).
const POPUP_UNITS: [&str; 6] = ["daylist", "day", "wxday", "launcher", "oauthqr", "chalk"];

fn vis() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")
}

fn scene_path(unit: &str, suffix: &str) -> PathBuf {
    vis().join(format!("scenes/{unit}_1920x1080{suffix}.json"))
}

fn read_json(path: &Path) -> Value {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    serde_json::from_slice(&bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// One base display list: loaded through the gates' scene loader, then checked for the base tier.
fn base_scene(unit: &str) -> Value {
    let path = scene_path(unit, "_base");
    // The loader `tests/control_messages_drawer.rs` / `tests/alertbar_seam.rs` use for a capture.
    StaticScene::load(path.to_str().expect("utf-8 path")).unwrap_or_else(|e| panic!("{unit}: {e}"));
    let v = read_json(&path);
    assert_eq!(v["profile"], "balanced", "{unit}: base capture must be the balanced profile");
    assert_eq!(v["variant"], "base", "{unit}: must be the `_base` variant");
    assert_eq!(v["viewport"]["w"], 1920, "{unit}");
    assert_eq!(v["viewport"]["h"], 1080, "{unit}");
    assert_eq!(v["ownerKeys"], true, "{unit}");
    let d = &v["determinism"];
    assert_eq!(d["displayListByteIdentical"], true, "{unit}");
    assert_eq!(d["pngSha256Identical"], true, "{unit}");
    assert_eq!(
        d["pngSha256"].as_str().map(str::len),
        Some(64),
        "{unit}: the PNG reference must be a sha256"
    );
    assert!(
        v["cropRects"].as_object().is_some_and(|m| !m.is_empty()),
        "{unit}: a captured unit carries at least one crop probe"
    );
    let items = v["items"].as_array().unwrap_or_else(|| panic!("{unit}: items"));
    assert!(items.len() > 300, "{unit}: only {} items", items.len());
    let mut owned = 0usize;
    for it in items {
        let Some(owner) = it.get("owner").and_then(|o| o.as_str()) else { continue };
        assert!(!owner.is_empty(), "{unit}: empty owner key");
        assert!(
            owner.starts_with("html[0]>body[0]"),
            "{unit}: owner key is not rooted at html[0]>body[0]: {owner}"
        );
        assert!(
            !owner.contains("profile-lite") && !owner.contains("ctrl-lite"),
            "{unit}: lite root leaked into a base capture: {owner}"
        );
        owned += 1;
    }
    assert_eq!(owned, items.len(), "{unit}: every painted item is owner-keyed");
    v
}

/// The lite twin of a base unit, asserted to still be the LITE root (a base capture must never
/// overwrite it, and this also proves the base assertions above are not vacuous).
fn lite_scene(unit: &str) -> Value {
    let path = scene_path(unit, "");
    assert!(path.exists(), "{}: missing lite twin", path.display());
    let v = read_json(&path);
    assert_eq!(v["profile"], "lite", "{unit}: the shipped 1920 capture must stay lite");
    assert!(
        v["items"].as_array().is_some_and(|a| a.iter().any(|i| {
            i.get("owner").and_then(|o| o.as_str())
                .is_some_and(|o| o.starts_with("html.profile-lite[0]"))
        })),
        "{unit}: the lite twin should still be rooted at html.profile-lite[0]"
    );
    v
}

#[test]
fn every_base_control_capture_parses_balanced_and_is_rooted_at_html_body() {
    for unit in CONTROL_UNITS {
        let base = base_scene(unit);
        let lite = lite_scene(unit);
        // Same payload/state as the lite twin: the capture header pins both.
        assert_eq!(base["payload"], lite["payload"], "{unit}: payload drifted");
        assert_eq!(base["pinDay"], lite["pinDay"], "{unit}: pinned day drifted");
        assert_eq!(
            base["bodyClass"], "",
            "{unit}: a base capture must not carry body.ctrl-lite"
        );
    }
}

#[test]
fn every_base_popup_capture_parses_balanced_and_is_rooted_at_html_body() {
    for unit in POPUP_UNITS {
        base_scene(unit);
        lite_scene(unit);
    }
}

#[test]
fn the_base_dashboard_capture_and_style_table_are_balanced() {
    let dash = base_scene("dash");
    lite_scene("dash");
    assert_eq!(dash["bodyClass"], "", "the dashboard never carries ctrl-lite");

    // D52/OT5-1: the SHIPPED 1920 table is the Balanced one now (the runtime loads it), so this
    // is the file the kiosk paints from — the base witness moved into the runtime name.
    let table = StyleTable::load(&vis().join("styles_1920x1080.json"))
        .expect("balanced 1920x1080 style table loads through the S2 loader");
    assert_eq!(table.profile, "balanced");
    assert_eq!(table.viewport, [1920, 1080]);
    assert!(table.engine.starts_with("WebKitGTK 2.52"), "engine: {}", table.engine);
    assert!(table.len() >= 700, "only {} elements", table.len());
    assert_eq!(
        table.unique_signatures,
        table.signatures.len(),
        "signature count must agree with the map it loaded"
    );
    assert!(
        table.elements.contains_key("html[0]>body[0]"),
        "the base table must key the document body as html[0]>body[0]"
    );
    for key in table.elements.keys() {
        assert!(key.starts_with("html[0]"), "base style key is not html-rooted: {key}");
        assert!(
            !key.contains("profile-lite") && !key.contains("ctrl-lite"),
            "lite root leaked into the base style table: {key}"
        );
    }

    // The retained LITE table is the counter-example: lite profile, lite root, test fixture only.
    let lite = StyleTable::load(&vis().join("styles_1920x1080_lite.json")).expect("lite style table");
    assert_eq!(lite.profile, "lite");
    assert!(
        lite.elements.keys().any(|k| k.starts_with("html.profile-lite[0]")),
        "the lite table should still be rooted at html.profile-lite[0]"
    );
}

#[test]
fn the_base_manifest_indexes_only_existing_balanced_frames() {
    let m = read_json(&vis().join("manifest_base.json"));
    let crops = m["crops"].as_array().expect("manifest_base.json crops");
    assert!(!crops.is_empty(), "manifest_base.json is empty");
    for e in crops {
        assert_eq!(e["profile"], "balanced", "manifest entry: {e}");
        assert_eq!(e["viewport"]["w"], 1920);
        let scene = vis().join(e["scene"].as_str().expect("scene path"));
        assert!(scene.exists(), "manifest points at a missing scene: {}", scene.display());
        let v = read_json(&scene);
        assert_eq!(v["profile"], "balanced");
        assert_eq!(v["variant"], "base");
        let png = vis().join(e["pngCommitted"].as_str().expect("png path"));
        assert!(png.exists(), "manifest points at a missing PNG: {}", png.display());
        let png_len = std::fs::read(&png).map(|b| b.len()).expect("PNG readable");
        assert!(png_len > 10_000, "PNG looks truncated: {} bytes", png_len);
        assert_eq!(
            e["pngSha256"].as_str().map(str::len),
            Some(64),
            "manifest must pin a sha256 for the PNG"
        );
    }
}
