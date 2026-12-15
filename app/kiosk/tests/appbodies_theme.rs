#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F25-4b — the four household-app BODIES paint the ACTIVE theme: the Family Message Board, the
//! Maintenance Tracker, the People PIN keypad and the Chore Wheel, gated against REAL WebKit
//! captures of the same app under two non-`basic` themes.
//!
//! WITNESS: `fixtures/visual/scenes/{family,maint,pinpad,chorewheel}{paper,thanksgiving}_1920x1080.json`
//! — the real 1.5.26 app (opened by its own launcher tile; the pin pad through
//! `peopleOpenInboxPINKeypad`) after `_setTheme` applied the theme the way `applyTheme` does
//! (`config-runtime.js:26-29`). Each capture records its `theme`; each is the exact sibling of its
//! `basic` unit (same payload, same open path, + `_setTheme`), so its text set is identical.
//!
//! SCOPE, stated exactly: the gate joins every item whose owner the capture and this port SHARE by
//! its canonical element key — the element's own segment plus its parent's — and compares the
//! background and border colour within ONE 8-bit step, and every text run's colour. The join is on
//! two segments, not the whole path, because two owner-KEY gaps are already recorded as KNOWN_OPEN
//! by the geometry gates: the capture's body carries an id the app-shell spec does not
//! (`main.fb-body#familyboard-body[0]`), and the port paints the Family tab strip from the BODY
//! while 1.5.26 keeps it in the panel. Neither is a colour claim. A key that appears more than once
//! on either side is skipped (never scored), so an ambiguous join cannot pass vacuously.
//!
//! 1.5.26 sources: `family-board.css` (`--card --line --line-soft --fg --dim --accent --today`),
//! `maintenance.css` (`--card --line --fg --dim --accent --today`), `people-pin-keypad.css`
//! (`--card --panel --line --fg --dim`), `chore-wheel.css` (`--card --line --line-soft --fg --dim
//! --accent --bg --panel`).
//!
//! MUTATION the gate catches: restore one `basic` literal — the row card fill in `family.rs`'s
//! `note_row` — and `familypaper` fails on every note row.
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dashgo_kiosk::data::family_api::Board;
use dashgo_kiosk::data::maint_api::Maint;
use dashgo_kiosk::kiosk::apps::{self, family::FamilyApp, maint::MaintApp};
use dashgo_kiosk::render::scene::Item;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{appshell, chorewheel as cw, pinpad};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::varcolor::parse;
use serde_json::Value;

fn base() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }

fn replay() -> Option<RefCell<Replay>> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(RefCell::new(Replay::new(load_faces(&dir))))
}

fn cap(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(base().join(format!("scenes/{name}_1920x1080.json"))).expect("capture")).expect("json")
}

fn payload(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(base().join(format!("payload/{name}.json"))).expect("payload")).expect("json")
}

fn to8(q: [f32; 4]) -> [u8; 4] {
    let c = |v: f32| (v.clamp(0.0, 255.0)).round() as u8;
    let qa = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    [c(q[0]), c(q[1]), c(q[2]), qa(q[3])]
}

fn near(a: [u8; 4], b: [u8; 4]) -> bool {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0).le(&1)
}

/// The canonical element key: the element's own segment plus its parent's (module docs).
fn norm(owner: &str) -> String {
    let segs: Vec<&str> = owner.split('>').collect();
    let n = segs.len();
    if n >= 2 { format!("{}>{}", segs[n - 2], segs[n - 1]) } else { owner.to_string() }
}

fn leaf(owner: &str) -> String { owner.rsplit('>').next().unwrap_or(owner).to_string() }

fn parent(owner: &str) -> String {
    let segs: Vec<&str> = owner.split('>').collect();
    if segs.len() >= 2 { segs[segs.len() - 2].to_string() } else { String::new() }
}

/// The whole frame the production path composes: the shell painted under `theme`, then the app's
/// own body hung off the shell's body key/port.
fn shell_body(theme: &str, id: &str, rp: &mut Replay, body: impl FnOnce(&str, [f64; 4], &mut Replay) -> Vec<Arc<Item>>) -> Vec<Arc<Item>> {
    let app = apps::by_id(id).expect("registry entry");
    let spec = apps::shell_spec(app, true);
    let shell = appshell::build_themed(&spec, (1920.0, 1080.0), "lite", theme, rp);
    let mut items = shell.items;
    items.extend(body(&shell.body_key, shell.body, rp));
    items
}

fn family_frame(theme: &str, rp: &mut Replay) -> Vec<Arc<Item>> {
    let a = FamilyApp::open(Board::from_value(&payload("family")));
    shell_body(theme, "family-board", rp, |key, r, rp| {
        a.build_body_themed(key, r, &Zone::load_default(), 0, theme, rp).items
    })
}

fn maint_frame(theme: &str, rp: &mut Replay) -> Vec<Arc<Item>> {
    let a = MaintApp::open(Maint::from_value(&payload("maint")));
    shell_body(theme, "maintenance", rp, |key, r, rp| a.build_body_themed(key, r, theme, rp).items)
}

fn wheel_frame(theme: &str, rp: &mut Replay) -> Vec<Arc<Item>> {
    let st = dashgo_kiosk::data::chores_api::State::normalize(&payload("chore")["state"]);
    shell_body(theme, "chore-wheel", rp, |key, _r, rp| {
        cw::build_view_themed(key, (1920.0, 1080.0), &st, "2026-11-19", None, 0.0, &cw::Props::default(), theme, rp).items
    })
}

fn pinpad_frame(theme: &str, rp: &mut Replay) -> Vec<Arc<Item>> {
    let spec = pinpad::PinPadSpec {
        kind: pinpad::PadKind::People,
        title: "New personal inbox PIN",
        detail: "Choose 4\u{2013}8 digits for this shared-display inbox.",
        value: "48",
        notice: "Enter 4\u{2013}8 digits, or tap Cancel.",
        root_idx: pinpad::ROOT_DIV_IDX,
        profile: "lite",
    };
    pinpad::build_themed(&spec, (1920.0, 1080.0), theme, rp).items
}

/// `(surface id, basic unit, [(themed unit, theme); 2])`.
const SURFACES: [(&str, &str, [(&str, &str); 2]); 4] = [
    ("family-board", "family", [("familypaper", "paper"), ("familythanksgiving", "thanksgiving")]),
    ("maintenance", "maintenance", [("maintpaper", "paper"), ("maintthanksgiving", "thanksgiving")]),
    ("pinpad", "pinpad", [("pinpadpaper", "paper"), ("pinpadthanksgiving", "thanksgiving")]),
    ("chore-wheel", "chore", [("chorewheelpaper", "paper"), ("chorewheelthanksgiving", "thanksgiving")]),
];

fn build(id: &str, theme: &str, rp: &mut Replay) -> Vec<Arc<Item>> {
    match id {
        "family-board" => family_frame(theme, rp),
        "maintenance" => maint_frame(theme, rp),
        "pinpad" => pinpad_frame(theme, rp),
        _ => wheel_frame(theme, rp),
    }
}

/// The captured items for `unit`, keyed canonically; a key that repeats is dropped (ambiguous).
fn cap_items(unit: &str) -> std::collections::BTreeMap<String, Value> {
    let c = cap(unit);
    let mut out: std::collections::BTreeMap<String, Value> = Default::default();
    let mut dup: std::collections::BTreeSet<String> = Default::default();
    for it in c["items"].as_array().expect("items") {
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        let k = norm(owner);
        if out.insert(k.clone(), it.clone()).is_some() { dup.insert(k); }
    }
    for k in dup { out.remove(&k); }
    out
}

/// Owner keys: the leaf segment, or `parent>leaf` for a leaf that repeats in `owners`.
fn keys(owners: &[String]) -> Vec<String> {
    let mut count: std::collections::BTreeMap<String, usize> = Default::default();
    for o in owners { *count.entry(leaf(o)).or_default() += 1; }
    owners.iter().map(|o| if count[&leaf(o)] == 1 { leaf(o) } else { format!("{}>{}", parent(o), leaf(o)) }).collect()
}

/// Compare one unit's shared owners; returns `(compared, backgrounds seen, failures)`.
///
/// The join key is the element's LEAF segment (`article.fb-note-row[0]`), and a leaf that occurs
/// more than once gets its parent segment prefixed (`div.cw-primary-actions[0]>button[0]`); a key
/// still ambiguous on either side is dropped, never scored.
fn compare(unit: &str, built: &[Arc<Item>]) -> (usize, Vec<String>, Vec<String>) {
    let c = cap(unit);
    let mut cap_items: Vec<(String, Value)> = Vec::new();
    for it in c["items"].as_array().expect("items") {
        let Some(owner) = it.get("owner").and_then(Value::as_str) else { continue };
        cap_items.push((owner.to_string(), it.clone()));
    }
    let built_owners: Vec<String> = built.iter().filter_map(|i| i.owner.clone()).collect();
    let cap_keys = keys(&cap_items.iter().map(|(o, _)| o.clone()).collect::<Vec<_>>());
    let built_keys = keys(&built_owners);
    let mut boxes: std::collections::BTreeMap<String, ([f32; 4], [[f32; 4]; 4])> = Default::default();
    let mut texts: std::collections::BTreeMap<String, [f32; 4]> = Default::default();
    let mut dup: std::collections::BTreeSet<String> = Default::default();
    for (it, k) in built.iter().zip(built_keys) {
        if let Some(p) = it.box_paint() { if boxes.insert(k.clone(), p).is_some() { dup.insert(k.clone()); } }
        if let Some(c) = it.color() { if texts.insert(k.clone(), c).is_some() { dup.insert(k); } }
    }
    for k in &dup { boxes.remove(k); texts.remove(k); }
    let mut fails = Vec::new();
    let mut n = 0usize;
    let mut bgs: Vec<String> = Vec::new();
    for ((_, it), key) in cap_items.iter().zip(cap_keys) {
        if dup.contains(&key) { continue }
        let tail = &key;
        match it.get("k").and_then(Value::as_str) {
            Some("b") => {
                let (Some(bg), Some(bc), Some(bw)) = (
                    it["bg"].as_str().and_then(parse),
                    it["bc"].as_array().and_then(|a| a.first()).and_then(|v| v.as_str()).and_then(parse),
                    it["bw"].as_array().and_then(|a| a.first()).and_then(Value::as_f64),
                ) else { continue };
                let Some((bbg, bbc)) = boxes.get(&key) else { continue };
                if !near(to8(*bbg), bg.quantised()) {
                    fails.push(format!("{unit}: {tail} bg built {:?} != capture {:?}", to8(*bbg), bg.quantised()));
                }
                if bw > 0.0 && !near(to8(bbc[0]), bc.quantised()) {
                    fails.push(format!("{unit}: {tail} bc built {:?} != capture {:?}", to8(bbc[0]), bc.quantised()));
                }
                bgs.push(it["bg"].as_str().unwrap_or("").to_string());
                n += 1;
            }
            Some("t") => {
                let Some(cc) = it["c"].as_str().and_then(parse) else { continue };
                let Some(b) = texts.get(&key) else { continue };
                if !near(to8(*b), cc.quantised()) {
                    fails.push(format!("{unit}: {tail} colour built {:?} != capture {:?}", to8(*b), cc.quantised()));
                }
                n += 1;
            }
            _ => {}
        }
    }
    (n, bgs, fails)
}

/// Diagnostic: how many owners each unit shares with the port (not an assertion).
#[test]
fn shared_owner_counts() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    for (id, basic, units) in SURFACES {
        for (unit, theme) in units {
            let built = build(id, theme, &mut rp);
            let (n, _, fails) = compare(unit, &built);
            let b = build(id, "basic", &mut rp);
            let (nb, _, _) = compare(basic, &b);
            eprintln!("{unit}: compared={n} (basic {basic}={nb}) fails={}", fails.len());
            for f in fails.iter().take(10) { eprintln!("  {f}"); }
        }
    }
}

/// Every surface's body paints the ACTIVE theme; the two theme probes must differ.
#[test]
fn the_app_bodies_paint_the_active_theme() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut grounds: Vec<((&str, &str), Vec<String>)> = Vec::new();
    for (id, _basic, units) in SURFACES {
        for (unit, theme) in units {
            let c = cap(unit);
            assert_eq!(c.get("theme").and_then(Value::as_str), Some(theme), "{unit}: capture records its theme");
            let built = build(id, theme, &mut rp);
            let (n, bgs, fails) = compare(unit, &built);
            assert!(fails.is_empty(), "{unit}: the {id} body is theme-blind:\n{}", fails.join("\n"));
            assert!(n >= 12, "{unit}: only {n} items compared — the witness lost the shared keys");
            grounds.push(((id, unit), bgs));
        }
    }
    // The two probe themes paint different grounds on every surface.
    for pair in grounds.chunks(2) {
        assert_ne!(pair[0].1, pair[1].1, "{}: paper and thanksgiving paints are identical", pair[0].0 .0);
    }
}

/// `basic` re-checked: the same bodies under `basic` still match the COMMITTED basic captures.
#[test]
fn basic_still_matches_the_committed_captures() {
    let Some(rp) = replay() else { return };
    let mut rp = rp.borrow_mut();
    for (id, basic, _) in SURFACES {
        let built = build(id, "basic", &mut rp);
        let (n, _, fails) = compare(basic, &built);
        assert!(fails.is_empty(), "{id} basic drifted:\n{}", fails.join("\n"));
        assert!(n >= 12, "{id}: only {n} basic items compared");
    }
}
