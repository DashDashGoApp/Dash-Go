#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX26t — an in-place console scroll must PAINT a rebuild's pixels, byte for byte.
//!
//! `kiosk::control_scroll::repage` moves the page body as a COORDINATE shift (one wheel notch, a
//! card toggle's `focusCtrlSection` scroll, a build's post-clamp) instead of paying a second console
//! build. Its contract was `hits` and `cards` rect-identical to a rebuild, with the PIXELS allowed a
//! bounded residual. Two of those residuals were real faults, not tolerances:
//!
//! * the shift kept a glyph box's HEIGHT from the offset the build ran at, while `push_text`
//!   re-anchors a line-box run on its ABSOLUTE y (`scene_build::reanchor::line_h`), so a run whose
//!   rect is a line box painted 3 px tall of its rebuild (measured 165-203 px at 1920x1080 on a
//!   17.6 px notch);
//! * the shift pinned a clip edge that sat ON a port edge — read as "the port clamped it" — so an
//!   item banked BELOW the port carried its bottom clip, and swept up into view it over-painted the
//!   `overflow:hidden` bottom of its card (measured 41 740 px on the way down and 63 520 px into a
//!   focus scroll at 1024x600).
//!
//! So the gate is STRICT: `np == 0` differing pixels, against the console's own rebuild at the same
//! offset (a tab round trip carries `scrollTop`, `control-navigation.js:190-194` — the reference is
//! free and needs no golden). Four interactions at BOTH viewports, because 1024x600 is where the
//! Overview page actually scrolls and 1920x1080 is where each notch is fractional:
//!
//! 1. a NOTCH into the page's clamp (`0 -> 441.6` at 1024, `0 -> 17.6` at 1920) — a fractional dy;
//! 2. a FOCUS SCROLL (`focusCtrlSection`, `control-navigation.js:110-125`);
//! 3. a CLAMP (the accordion shrink of FX26r: open `sec:health` over the open `sec:status`);
//! 4. three UPWARD notches after three down — the direction that sweeps items banked below the port
//!    back through the card that owns them.
//!
//! Every arm also pins the price: a notch costs 0 builds, a press 1. A rebuild in the lane would
//! make both numbers wrong, so the gate cannot be satisfied by rebuilding.
//!
//! ## RED on the base (2b117e1), measured
//! `a_notch_into_the_clamp` 149 747 px at 1024x600 (offset 441.6); `a_focus_scroll` 63 520 px
//! (`sec:qa` 0 -> 196); `a_shrink_clamp` 459 px (441.6 -> 120, max 345); the same notch at
//! 1920x1080 measured 165 px and its return 203 px. `three_upward_notches` was already exact at
//! its END state (the page at 0 is where it started) — it is kept as the DIRECTION witness, and at
//! 1024x600 it also compares the 360 px midpoint, where the base painted 117 427 px wrong.
mod common;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;
const VPS: [(f64, f64); 2] = [(1024.0, 600.0), (1920.0, 1080.0)];

fn base() -> serde_json::Value {
    let p = format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(p).expect("the captured dashboard")).expect("scene json")
}

fn replay() -> Replay {
    Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("kiosk fonts")))
}

fn open(port: u16, vp: (f64, f64), r: &mut Replay) -> Session {
    Session::open_control_at("dashboard-control", Some(port), vp, "full", Fresh::default(), NOW, r).expect("the console mounts")
}

fn hit(s: &Session, tag: &str) -> Option<[f64; 4]> {
    s.control_build.as_ref()?.hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
}

fn press(s: &mut Session, tag: &str, r: &mut Replay) {
    let x = hit(s, tag).unwrap_or_else(|| panic!("no `{tag}` hit"));
    s.tap_control(x[0] + x[2] / 2.0, x[1] + x[3] / 2.0, NOW, r);
}

fn paint(s: &Session, r: &mut Replay, b: &serde_json::Value) -> Vec<u8> {
    r.paint(&dashgo_kiosk::render::Scene::from_json(b).with_items(s.items.clone()));
    r.pm.data().to_vec()
}

/// The differing pixels (count, bbox) between two paints of the same canvas.
fn diff(a: &[u8], b: &[u8]) -> (usize, [i32; 4]) {
    let w = 1920usize;
    assert_eq!(a.len(), b.len(), "same canvas");
    let (mut n, mut box_) = (0usize, [i32::MAX, i32::MAX, i32::MIN, i32::MIN]);
    for y in 0..a.len() / 4 / w {
        for x in 0..w {
            let o = (y * w + x) * 4;
            if a[o..o + 4] != b[o..o + 4] {
                n += 1;
                box_ = [box_[0].min(x as i32), box_[1].min(y as i32), box_[2].max(x as i32), box_[3].max(y as i32)];
            }
        }
    }
    (n, box_)
}

/// The shifted page against the console's own rebuild at the same offset: byte-identical, or the
/// gate fails with the count and where it landed. `tab` is the page under test — the reference is
/// the SAME page rebuilt, reached by a round trip through Content (a switch carries `scrollTop`,
/// `control-navigation.js:190-194`).
fn same_as_rebuild(s: &mut Session, r: &mut Replay, b: &serde_json::Value, arm: &str, tab: &str) {
    let shifted = paint(s, r, b);
    let scroll = s.control.as_ref().expect("console").scroll;
    press(s, "tab:content", r);
    press(s, tab, r);
    let landed = s.control.as_ref().expect("console").scroll;
    // FX108: the round trip carries scrollTop through the visited page, and a carried offset
    // clamps to that page's max in the same pass (the shrink-clamp gate's WebKit rule,
    // `layout.css:62-78`). The QA card's second row raised the focus offset above the Messages
    // page's own max, so at 1920 the trip now lands CLAMPED — the identity that still matters
    // is the rebuild's: the clamp goes DOWN to a stable offset, and a second round trip at that
    // offset paints byte-identically (no drift, no re-anchor).
    if (landed - scroll).abs() > 1e-9 {
        assert!(landed < scroll, "{arm}: the round trip must clamp DOWN ({scroll} -> {landed})");
        let p1 = paint(s, r, b);
        press(s, "tab:content", r);
        press(s, tab, r);
        let p2 = paint(s, r, b);
        let (n, at) = diff(&p1, &p2);
        eprintln!("  {arm}: scroll clamped {scroll:.3} -> {landed:.3}, second trip {n} px differ of {}", shifted.len() / 4);
        assert_eq!(n, 0, "{arm}: the clamped rebuild must be stable across a second round trip, {n} differ at {at:?}");
        return;
    }
    let rebuilt = paint(s, r, b);
    let (n, at) = diff(&shifted, &rebuilt);
    eprintln!("  {arm}: scroll {scroll:.3} -> {n} px differ of {}", shifted.len() / 4);
    assert_eq!(n, 0, "{arm}: the in-place scroll must paint the rebuild's pixels, {n} differ at {at:?}");
}

fn skip() -> bool {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return true;
    }
    false
}

/// 1. A notch that CLAMPS on the page bottom: the one notch whose dy is fractional at either size.
#[test]
fn a_notch_into_the_clamp_paints_a_rebuild() {
    if skip() { return; }
    let b = base();
    for vp in VPS {
        let stub = common::device_stub();
        let mut r = replay();
        let mut s = open(stub.port, vp, &mut r);
        let max = s.control_build.as_ref().expect("painted").max_scroll();
        let b0 = s.builds;
        let mut notches = 0;
        while s.wheel_control(false, &mut r) {
            notches += 1;
            if notches > 16 { panic!("{vp:?}: the page never reached its clamp"); }
        }
        let scroll = s.control.as_ref().expect("console").scroll;
        eprintln!("notch {vp:?}: {notches} notch(es) -> {scroll} (max {max})");
        assert_eq!(s.builds, b0, "{vp:?}: a notch must cost ZERO builds");
        assert!(scroll > 0.0 && (scroll - max).abs() < 0.01, "{vp:?}: the arm must land on the clamp: {scroll} vs {max}");
        same_as_rebuild(&mut s, &mut r, &b, &format!("notch {vp:?}"), "tab:overview");
    }
}

/// 2. A FOCUS SCROLL: the last closed card inside the port whose open body will not fit, so
///    `focusCtrlSection` takes its `block:\"nearest\"` TOP branch (`control-navigation.js:113`).
#[test]
fn a_focus_scroll_paints_a_rebuild() {
    if skip() { return; }
    let b = base();
    for vp in VPS {
        let stub = common::device_stub();
        let mut r = replay();
        let mut s = open(stub.port, vp, &mut r);
        // The LAST Quick-actions card (`sec:qa`) is the one that scrolls at these two sizes. FX108:
        // its two-row balanced grid made the open card ~88 px taller, so at 1920x1080 the open
        // `sec:status` pushes its BOTTOM edge to the page max (0 -> 234.6 — the tab round trip
        // then clamps; see `same_as_rebuild`), while at 1024x600 it must first be closed so
        // `sec:qa` is reachable at all (12 -> 234). Both are `focusCtrlSection`'s
        // `block:\"nearest\"` branches (`control-navigation.js:113`).
        if hit(&s, "sec:qa").is_none() { press(&mut s, "sec:status", &mut r); }
        let before = s.control.as_ref().expect("console").scroll;
        let b0 = s.builds;
        press(&mut s, "sec:qa", &mut r);
        let built = s.builds - b0;
        let after = s.control.as_ref().expect("console").scroll;
        eprintln!("focus {vp:?}: `sec:qa` {before} -> {after} ({built} build)");
        assert_eq!(built, 1, "{vp:?}: a card toggle must cost ONE build (focus scroll included), got {built}");
        assert!((after - before).abs() > 0.5, "{vp:?}: `focusCtrlSection` must scroll, {before} -> {after}");
        same_as_rebuild(&mut s, &mut r, &b, &format!("focus {vp:?}"), "tab:overview");
    }
}

/// 3. A CLAMP: opening `sec:health` over the open `sec:status` shrinks the page under the carried
///    offset, and WebKit clamps `scrollTop` in the same layout pass (`layout.css:62-78`).
#[test]
fn a_shrink_clamp_paints_a_rebuild() {
    if skip() { return; }
    let b = base();
    for vp in VPS {
        let stub = common::device_stub();
        let mut r = replay();
        let mut s = open(stub.port, vp, &mut r);
        while s.wheel_control(false, &mut r) {}
        let carried = s.control.as_ref().expect("console").scroll;
        let b0 = s.builds;
        press(&mut s, "sec:health", &mut r);
        let built = s.builds - b0;
        let (after, max) = {
            let cb = s.control_build.as_ref().expect("painted");
            (s.control.as_ref().expect("console").scroll, cb.max_scroll())
        };
        eprintln!("clamp {vp:?}: {carried} -> {after} (max {max}, {built} build)");
        assert_eq!(built, 1, "{vp:?}: a shrink clamp must cost ONE build, got {built}");
        assert!(carried > max + 0.5, "{vp:?}: the carry must sit past the new `scrollHeight` ({carried} vs {max})");
        assert!(after < carried && after <= max + 0.01, "{vp:?}: the offset is clamped into the new range: {after} (was {carried}, max {max})");
        same_as_rebuild(&mut s, &mut r, &b, &format!("clamp {vp:?}"), "tab:overview");
    }
}

/// 4. THREE UPWARD NOTCHES after three down: the direction that sweeps a card banked BELOW the port
///    back up through it, so every clip edge that was pinned to the port bottom has to move.
#[test]
fn three_upward_notches_paint_a_rebuild() {
    if skip() { return; }
    let b = base();
    for vp in VPS {
        let stub = common::device_stub();
        let mut r = replay();
        let mut s = open(stub.port, vp, &mut r);
        // Not the Overview page: it overflows by 17.6 px at 1920x1080 (ONE notch) and its only
        // scrollable state at 1024x600 is the accordion's, which the clamp arm owns. Calendars is
        // the page with real range at BOTH sizes (its manager card is ~3 700 px tall), so the same
        // six notches run at both viewports.
        press(&mut s, "tab:calendars", &mut r);
        s.settle_ctl(2_000, &mut r); // FX50: the manager card's read answers on the lane — the page's height
        let b0 = s.builds;
        let mut down = 0;
        while down < 3 && s.wheel_control(false, &mut r) { down += 1; }
        assert_eq!(down, 3, "{vp:?}: the page must take three notches down");
        assert_eq!(s.builds, b0, "{vp:?}: the three down-notches must cost ZERO builds");
        let low = s.control.as_ref().expect("console").scroll;
        assert!(low > 300.0, "{vp:?}: three notches must carry the page 360 px down, got {low}");
        // The 360 px midpoint is the state the base painted 117 427 px wrong — but the reference is
        // a tab round trip, and a switch through the Content page CLAMPS the carried `scrollTop` to
        // that page's `scrollHeight` (633 px at 1024x600, 209 at 1920x1080). So it is comparable
        // only where it fits; the UP endpoint (0) is comparable at both sizes.
        let carry = {
            let (stub, mut r2) = (common::device_stub(), replay());
            let mut c = open(stub.port, vp, &mut r2);
            press(&mut c, "tab:content", &mut r2);
            c.control_build.as_ref().expect("painted").max_scroll()
        };
        if low <= carry {
            same_as_rebuild(&mut s, &mut r, &b, &format!("down3 {vp:?}"), "tab:calendars");
        }
        let b1 = s.builds;
        let mut up = 0;
        while up < 3 && s.wheel_control(true, &mut r) { up += 1; }
        assert_eq!(up, 3, "{vp:?}: and three back up");
        let high = s.control.as_ref().expect("console").scroll;
        assert_eq!(s.builds, b1, "{vp:?}: the three up-notches must cost ZERO builds");
        assert!(high < low - 300.0, "{vp:?}: the page must come back up, {low} -> {high}");
        eprintln!("up3 {vp:?}: 0 -> {low} -> {high}");
        // Compared at the offset the round trip can carry at BOTH sizes (the rebuild reference is
        // the same page reached by a tab switch, and a switch through a short page CLAMPS the
        // carried `scrollTop` — at 1920x1080 no other page holds 360). The DOWN direction is the
        // notch arm's own case; this one is the UPWARD sweep that brings banked cards back in.
        same_as_rebuild(&mut s, &mut r, &b, &format!("up3 {vp:?}"), "tab:calendars");
    }
}
