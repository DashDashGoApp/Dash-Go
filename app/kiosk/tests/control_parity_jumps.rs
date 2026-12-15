#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX16 (5) — the parity sweep's two dead-end shortcuts.
//!
//! 1.5.26 lets a household reach a specific card from ANOTHER page:
//! * `caction("Calendar visibility", …, ctrlOpenCalendarVisibilityShortcut())`
//!   (`control-system-actions.js:104-107`) raises the `#pop.calendarconfirm` popup itself
//!   (`control-calendars.js:307-312`) — it never switches pages;
//! * `caction("Open Diagnostics", …, ctrlOpenSection("system","diagnostics"))`
//!   (`control-status-health.js:157`), and `ctrlOpenSection` is
//!   `switchCtrlPage(page,{openLazy})` (`control-navigation.js:231-239`): it lands on the System
//!   page WITH `details.ctrlsec[4]` open and loaded.
//!
//! Natively both stopped half way: Quick actions' `Calendar visibility` only switched to the
//! Calendars tab (no popup), and the health card's `Open Diagnostics` only switched to the System
//! tab (no card). A household pressing either landed on a page with nothing to act on.
//!
//! FX26n adds the console's BUILD BUDGET to this file: a card toggle is one build, focus scroll
//! included, because the hit bank is banked whole and the scroll is a coordinate shift
//! (`kiosk::control_scroll::repage`) instead of a second console build.
mod common;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;

fn console(port: u16, rp: &mut Replay) -> Session {
    Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), NOW, rp).expect("the console mounts")
}

fn hit(s: &Session, tag: &str) -> [f64; 4] {
    s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect
}

fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = hit(s, tag);
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
}

/// Scroll the page down until `tag` has a hit box, then press it (a card below the fold is painted
/// but inert until it slides into the port).
fn press_reaching(s: &mut Session, tag: &str, rp: &mut Replay) {
    for _ in 0..30 {
        if s.control_build.as_ref().is_some_and(|b| b.hits.iter().any(|h| h.tag == tag)) {
            press(s, tag, rp);
            return;
        }
        if !s.wheel_control(false, rp) {
            break;
        }
    }
    panic!("`{tag}` never became reachable");
}

/// `Calendar visibility` on the Overview page raises the popup, and the popup is PAINTED over the
/// Overview page (not over a switched-to Calendars page).
#[test]
fn the_quick_actions_visibility_shortcut_raises_the_popup() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = console(stub.port, &mut r);
    assert_eq!(s.control.as_ref().unwrap().tab, Tab::Overview);
    // Quick actions is closed at rest (`data-default-open` is Device status only): open it, then the
    // card's `Calendar visibility` button is the press under test.
    press(&mut s, "sec:qa", &mut r);
    press_reaching(&mut s, "act:visibility", &mut r);
    s.settle_ctl(2_000, &mut r); // FX50: the popup's list answers on the console's request lane
    let c = s.control.as_ref().expect("console");
    assert_eq!(c.tab, Tab::Overview, "the shortcut must NOT switch pages");
    let vis = c.calvis.as_ref().expect("the calendar-visibility popup is up");
    assert_eq!(vis.rows.len(), 2, "the popup's own GET /api/calendars landed");
    let cv: Vec<&str> = s.control_build.as_ref().unwrap().hits.iter().filter(|h| h.tag.starts_with("cv:")).map(|h| h.tag.as_str()).collect();
    assert!(cv.contains(&"cv:close") && cv.contains(&"cv:chip:0") && cv.contains(&"cv:chip:1"), "the popup paints its chips + Close: {cv:?}");
    assert!(stub.requests().iter().any(|r| r == "GET /api/calendars"), "the popup read the list: {:?}", stub.requests());
    // Close takes it down again and leaves the Overview page alone.
    press(&mut s, "cv:close", &mut r);
    assert!(s.control.as_ref().unwrap().calvis.is_none());
    assert_eq!(s.control.as_ref().unwrap().tab, Tab::Overview);
}

/// `Open Diagnostics` lands on the System page with the Diagnostics card OPEN and its model read.
#[test]
fn the_health_card_open_diagnostics_opens_that_card() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = console(stub.port, &mut r);
    // The health card is closed at rest, so open it the way 1.5.26's action is reachable.
    press(&mut s, "sec:health", &mut r);
    press_reaching(&mut s, "act:diagnostics", &mut r);
    s.settle_ctl(2_000, &mut r); // FX50: the Diagnostics card's own read answers on the lane
    let c = s.control.as_ref().expect("console");
    assert_eq!(c.tab, Tab::System, "the shortcut switches the page");
    assert_eq!(c.system_open, Some(4), "…and opens the Diagnostics card (`ctrlOpenSection`)");
    assert!(c.doctor.is_some(), "the card's own read ran");
    assert!(stub.requests().iter().any(|r| r == "GET /api/doctor/status"), "the saved summary was read: {:?}", stub.requests());
    // The card really is expanded on the painted page: its frame is taller than a closed card.
    let frame = s.control_build.as_ref().unwrap().cards.iter().find(|(t, _)| t == "sec:4").map(|(_, r)| *r);
    assert!(frame.is_some_and(|f| f[3] > 110.0), "the Diagnostics card is open: {frame:?}");
}

/// The painted pixels of a console session, its hit bank and its card frames — the three things a
/// re-place must leave identical to a real rebuild.
fn snap(s: &Session, r: &mut Replay, base: &serde_json::Value) -> (Vec<u8>, Vec<(String, [f64; 4])>, Vec<(String, [f64; 4])>) {
    r.paint(&dashgo_kiosk::render::Scene::from_json(base).with_items(s.items.clone()));
    let px = r.pm.data().to_vec();
    let cb = s.control_build.as_ref().expect("painted");
    (px, cb.hits.iter().map(|h| (h.tag.clone(), h.rect)).collect(), cb.cards.clone())
}

fn has_hit(s: &Session, tag: &str) -> bool {
    s.control_build.as_ref().is_some_and(|b| b.hits.iter().any(|h| h.tag == tag))
}

/// FX26r — the ACCORDION SHRINK clamp: ONE build, and the page it moves IS a rebuild's.
///
/// `#ctrlpage-overview` is `data-accordion`: opening `sec:health` collapses the open `sec:status`,
/// whose body is the TALLER of the two (measures 393.6 px against health's 294), so the page shrinks
/// by ~100 px under the carried `scrollTop`. WebKit clamps the scroller inside the same layout pass
/// that shrank it (`layout.css:62-78`); the native console answered with a SECOND full build
/// (`rebuild_control`'s post-build clamp — FX26p's Q56, the last two-build console interaction). It
/// now moves the page it just built (`control_scroll::clamp_page` -> `repage`), the same coordinate
/// shift a notch makes.
///
/// Pinned at 1024x600, the size where the Overview page actually scrolls (port 291 px), over the two
/// offsets the interaction can start from — INTEGRAL (three notches, offset 360, new max 345) and
/// FRACTIONAL (the whole page): in both, the clamped page is a rebuild's — hits and card frames rect
/// for rect, pixels BYTE for byte, `np == 0` (the reference is free: a tab switch carries
/// `Control::scroll`, `control-navigation.js:190-194`). The fractional arm used to keep a residual
/// of 3 runs / 487 px because `push_text` re-anchors a line-box run off its ABSOLUTE y and the shift
/// kept the OLD height; FX26t banks the run's content y and re-asks that rule (`reanchor::line_h`).
///
/// Both arms end with the CLOSE (the open health card, its offset clamped to a page with NO scroll
/// range at all), one build each, same equality.
///
/// Mutation that must bite: put `rebuild_control_once` back in `rebuild_control`'s clamp branch and
/// every build-count assert here reads 2.
#[test]
fn an_accordion_shrink_clamps_in_place_for_one_build() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    // 3 notches reaches 360 (clamp delta 15); the 4th lands on the page bottom 441.6, whose clamp
    // delta (81.6) is FRACTIONAL — the case that used to carry the line-box re-anchor residual, and
    // that FX26t made byte-exact (`Item::cy` + `reanchor::line_h`). Both arms assert `np == 0`.
    for notches in [3usize, 4] {
        clamp_arm(notches);
    }
}

fn clamp_arm(want_notches: usize) {
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), (1024.0, 600.0), "full", Fresh::default(), NOW, &mut r)
        .expect("the console mounts");
    let base: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))).expect("the captured dashboard")).expect("scene json");
    assert!(s.control.as_ref().unwrap().status_open, "`sec:status` is `data-default-open` (`index.html:92`)");
    // The accordion needs `sec:health` pressable, and it sits below the open status body (102 px
    // header at content y 779.6, page port 291 px): the Overview page has to be scrolled.
    let mut notches = 0;
    while notches < want_notches && s.wheel_control(false, &mut r) {
        notches += 1;
    }
    assert_eq!(notches, want_notches, "the Overview page must take {want_notches} notch(es)");
    assert!(has_hit(&s, "sec:health"), "`sec:health`'s header is inside the port at this offset");
    let scroll_open = s.control.as_ref().unwrap().scroll;
    assert!(scroll_open > 0.0, "the open arm needs a carried offset, got {scroll_open}");
    let b0 = s.builds;
    press(&mut s, "sec:health", &mut r);
    let open_cost = s.builds - b0;
    {
        let c = s.control.as_ref().expect("console");
        assert!(!c.status_open && c.health_open, "the tap opened `sec:health` and the accordion collapsed `sec:status`");
    }
    let (px_open, hits_open, cards_open) = snap(&s, &mut r, &base);
    let (max_open, scroll_after_open) = {
        let cb = s.control_build.as_ref().expect("painted");
        (cb.max_scroll(), s.control.as_ref().unwrap().scroll)
    };
    assert!(scroll_open > max_open + 1.0,
        "the collapse must leave the carried offset past the new `scrollHeight` ({scroll_open} vs max {max_open}) — otherwise this test is vacuous");
    assert_eq!(open_cost, 1, "the shrink clamp must NOT pay a second build (FX26p measured 2), got {open_cost}");
    assert!(scroll_after_open <= max_open + 0.01, "the offset is clamped to the new range: {scroll_after_open} vs {max_open}");
    // The reference: the same state rebuilt at the same offset by a tab-switch round trip.
    tap_tag(&mut s, "tab:content", &mut r);
    tap_tag(&mut s, "tab:overview", &mut r);
    assert_eq!(s.control.as_ref().unwrap().scroll, scroll_after_open, "the reference built at the clamped offset");
    let (px_ref, hits_ref, cards_ref) = snap(&s, &mut r, &base);
    assert_eq!(hits_open, hits_ref, "the clamped hit bank must be a rebuild's, rect for rect");
    assert_eq!(cards_open, cards_ref, "the clamped card frames must be a rebuild's");
    let (d1, at1) = diff_bytes(&px_open, &px_ref);
    same_pixels(d1, at1, px_open.len() / 4, &s, "open");
    // The CLOSE arm: the open card is top-aligned by the focus scroll, so its header is the press
    // under test — and all three cards closed leaves the page SHORTER than its port (no scroll
    // range at all), so this clamp pulls the offset right down.
    assert!(has_hit(&s, "sec:health"), "the open card's header is in the port");
    let scroll_before_close = s.control.as_ref().unwrap().scroll;
    assert!(scroll_before_close > 1.0, "the close arm needs a carried offset, got {scroll_before_close}");
    let b1 = s.builds;
    press(&mut s, "sec:health", &mut r);
    let close_cost = s.builds - b1;
    let (px_close, hits_close, cards_close) = snap(&s, &mut r, &base);
    let (max_close, scroll_after_close) = {
        let cb = s.control_build.as_ref().expect("painted");
        (cb.max_scroll(), s.control.as_ref().unwrap().scroll)
    };
    assert!(scroll_before_close > max_close + 1.0, "the close shrinks the page under the offset ({scroll_before_close} vs max {max_close})");
    assert_eq!(close_cost, 1, "a close whose shrink trips the clamp must cost ONE build, got {close_cost}");
    assert!(scroll_after_close <= max_close + 0.01, "the closed page's offset is clamped: {scroll_after_close} vs {max_close}");
    tap_tag(&mut s, "tab:content", &mut r);
    tap_tag(&mut s, "tab:overview", &mut r);
    let (px_ref2, hits_ref2, cards_ref2) = snap(&s, &mut r, &base);
    assert_eq!(hits_close, hits_ref2, "the closed page's hit bank must be a rebuild's");
    assert_eq!(cards_close, cards_ref2, "the closed page's card frames must be a rebuild's");
    let (d2, at2) = diff_bytes(&px_close, &px_ref2);
    let page = s.control_build.as_ref().unwrap().page;
    same_pixels(d2, at2, px_close.len() / 4, &s, "close");
    eprintln!("FX26r shrink clamp 1024x600, {want_notches} notch(es): open {scroll_open} -> {scroll_after_open} (max {max_open}) {open_cost} build / {d1} px differ at {at1:?}; close {scroll_before_close} -> {scroll_after_close} (max {max_close}) {close_cost} build / {d2} px differ at {at2:?}; port {page:?}");
}

/// A clamped page's pixels against the rebuild's: BYTE-EQUAL, both directions (`np == 0`) — FX26t
/// closed the fractional residual these arms used to allow (`tests/control_scroll_exact.rs`).
fn same_pixels(differ: usize, at: [i32; 4], _total: usize, _s: &Session, arm: &str) {
    assert_eq!(differ, 0, "the {arm} clamp must paint the rebuild's pixels, {differ} differ at {at:?}");
}

fn tap_tag(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.control_build.as_ref().expect("painted").hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect;
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
}

/// The differing bytes between two paints of the same 1920x1080 canvas, and where they are.
fn diff_bytes(a: &[u8], b: &[u8]) -> (usize, [i32; 4]) {
    const W: usize = 1920;
    assert_eq!(a.len(), b.len(), "same canvas");
    let h = a.len() / 4 / W;
    let mut n = 0;
    let mut box_ = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    for y in 0..h {
        for x in 0..W {
            let o = (y * W + x) * 4;
            if a[o..o + 4] != b[o..o + 4] {
                n += 1;
                box_ = [box_[0].min(x as i32), box_[1].min(y as i32), box_[2].max(x as i32), box_[3].max(y as i32)];
            }
        }
    }
    (n, box_)
}

/// FX26p — the OPEN-DOESN'T-FIT toggle: ONE console build, and the scroll it banks IS a rebuild's.
///
/// `focusCtrlSection` (`control-navigation.js:110-125`) has three branches; the one this test drives
/// is `dr.bottom - dr.top > pr.bottom - pr.top || dr.top < pr.top + 6` -> align the card's TOP
/// (`d.scrollIntoView({block:"nearest"})`), and it is the branch a 1024x600 console takes whenever a
/// card is opened: the page port is 291 px and an open card's body is ~396, so it can never fit.
/// (`sec:status` is `data-default-open` and is one half of the accordion's lazy pair, so the test
/// closes it first and then opens `sec:health` — a card whose open body is 396 px in a 291 px port.)
///
/// The scroll used to be a SECOND console build (FX26f measured 3: the scroll's, the focus bank's,
/// the toggle's). FX26n made it `control_scroll::repage` — a coordinate shift of the page body — so
/// the toggle pays the build it already had. This pins the case at the size where it actually
/// scrolls, with the numbers FX26n's 1920x1080 card did not cover:
/// * `Session::builds` +1 (the process-wide counter is not the witness: it is per THREAD now);
/// * the card lands with its TOP on the port's ±6 band, at exactly `scroll + (top - ptop)`;
/// * the hit bank and the card frames are RECT-IDENTICAL to a real rebuild at that offset (the
///   reference is free: a tab switch carries `Control::scroll`, `control-navigation.js:190-194`);
/// * the pixels are identical too (measured 0 differing bytes at this size — see the eprintln).
///
/// Mutation that must bite: put `self.rebuild_control(rp)` back in `focus_opened_card` (i.e. re-pay
/// the focus build) and the build-count assert reads 2.
#[test]
fn an_open_that_does_not_fit_costs_one_build_and_shifts_exactly() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), (1024.0, 600.0), "full", Fresh::default(), NOW, &mut r)
        .expect("the console mounts");
    assert!(s.control_build.as_ref().unwrap().max_scroll() > 0.0, "the Overview page scrolls at 1024x600");
    // `sec:status` is `data-default-open` (`index.html:92`) and it is one half of the accordion's lazy
    // pair, so it has to be CLOSED first: opening `sec:health` while it is open collapses it, and that
    // SHRINK (health's body is shorter than status's) pulls the carried offset past the new
    // `scrollHeight` and makes `rebuild_control` pay its clamp rebuild — two builds for reasons that
    // are nothing to do with the focus scroll (FX26n's remaining follow-up, reported not fixed here).
    // FX50: the Health card's body is as tall as its SAVED doctor summary, and that summary answers
    // on the console's request lane one frame after the card's first open. Prime the card (open →
    // settle → close) and put `sec:status` back open, so the measured press below is the OPEN the
    // doc above describes rather than a half-built card — no assertion is relaxed by this.
    press_reaching(&mut s, "sec:health", &mut r);
    s.settle_ctl(2_000, &mut r);
    press_reaching(&mut s, "sec:health", &mut r); // close it again
    press_reaching(&mut s, "sec:status", &mut r); // the accordion's other half, back OPEN
    while s.wheel_control(true, &mut r) {} // back to the top: the measured press starts at scroll 0
    s.settle_ctl(2_000, &mut r);
    assert!(s.control.as_ref().is_some_and(|c| c.doctor.is_some()), "the saved doctor summary is held");
    assert!(s.control.as_ref().is_some_and(|c| c.scroll == 0.0), "back at the top before the measurement");
    let close_cost = { let b = s.builds; press(&mut s, "sec:status", &mut r); s.builds - b };
    assert_eq!(close_cost, 1, "closing the default-open card at scroll 0 is one build (the shrink leaves the offset inside the new scrollHeight): {close_cost}");
    assert!(s.control_build.as_ref().unwrap().cards.iter().all(|(_, f)| f[3] < 110.0),
        "every card is closed now, so the next tap is an OPEN that no sibling collapse can shrink");
    let (tag, before, page) = {
        let cb = s.control_build.as_ref().expect("painted");
        let pbot = cb.page[1] + cb.page[3] - 6.0;
        // The last CLOSED card whose header is inside the port (`sec:health`): pressing it is an OPEN,
        // and the body it opens with is taller than the port, so `focusCtrlSection` takes its
        // `block:"nearest"` TOP branch (`control-navigation.js:113`).
        let pick = cb.cards.iter().rev()
            .find(|(t, f)| f[3] < 110.0 && f[1] >= cb.page[1] + 6.0 && f[1] + 60.0 <= pbot
                && cb.hits.iter().any(|h| &h.tag == t))
            .map(|(t, f)| (t.clone(), *f))
            .expect("a closed card inside the port whose open body will not fit");
        (pick.0, pick.1, cb.page)
    };
    let scroll0 = s.control.as_ref().unwrap().scroll;
    let b0 = s.builds;
    press(&mut s, &tag, &mut r);
    let built = s.builds - b0;
    assert_eq!(built, 1, "an open-doesn't-fit card toggle must cost ONE console build (`{tag}`), got {built}");
    let cb = s.control_build.as_ref().expect("painted");
    let f = cb.cards.iter().find(|(t, _)| *t == tag).map(|(_, f)| *f).expect("the card's frame");
    let ptop = page[1] + 6.0;
    assert!(f[3] > before[3] + 1.0, "the tap OPENED the card: {f:?} vs {before:?}");
    assert!(f[3] > page[3], "the opened card is taller than the port, which is the case under test: {f:?} vs page {page:?}");
    assert!((f[1] - ptop).abs() < 1.0,
        "a card taller than the port aligns its TOP on the `+6` band (`:113`): frame {f:?}, port top {ptop}");
    let scroll1 = s.control.as_ref().unwrap().scroll;
    assert!((scroll1 - (scroll0 + before[1] - ptop)).abs() < 0.51,
        "`scrollTop` must be `scroll + (top - ptop)`: {scroll0} -> {scroll1}, card top was {} (ptop {ptop})", before[1]);
    assert!(scroll1 < cb.max_scroll() - 0.01, "the focus scroll is NOT clamped by the port here: {scroll1} vs max {}", cb.max_scroll());
    // The shifted frame, then the REFERENCE: the same page at the same offset reached by a real
    // rebuild (a tab switch carries `scrollTop`, `control-navigation.js:190-194`).
    let base: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))).expect("the captured dashboard")).expect("scene json");
    let canvas = || dashgo_kiosk::render::Scene::from_json(&base);
    r.paint(&canvas().with_items(s.items.clone()));
    let shifted_px = r.pm.data().to_vec();
    let shifted_hits: Vec<(String, [f64; 4])> = cb.hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    let shifted_cards = cb.cards.clone();
    let shifted_items = s.items.clone();
    tap_tag(&mut s, "tab:content", &mut r);
    tap_tag(&mut s, "tab:overview", &mut r);
    assert_eq!(s.control.as_ref().unwrap().scroll, scroll1, "the reference rebuilt at the focus offset");
    let rebuilt_hits: Vec<(String, [f64; 4])> = s.control_build.as_ref().unwrap().hits.iter().map(|h| (h.tag.clone(), h.rect)).collect();
    assert_eq!(shifted_hits, rebuilt_hits, "the shifted hit bank must be the rebuilt one, rect for rect");
    assert_eq!(shifted_cards, s.control_build.as_ref().unwrap().cards, "the shifted card frames must be the rebuilt ones");
    assert_eq!(shifted_items.len(), s.items.len(), "same item count");
    let mut worst = 0.0f64;
    for (i, (a, b)) in shifted_items.iter().zip(s.items.iter()).enumerate() {
        assert_eq!(a.owner, b.owner, "item {i}: paint order");
        for k in 0..4 {
            let d = (a.bbox[k] as f64 - b.bbox[k] as f64).abs();
            assert!(d <= 3.01, "item {i} ({:?}) bbox[{k}] moved {d} px: {:?} vs {:?}", a.owner, a.bbox, b.bbox);
            worst = worst.max(d);
        }
    }
    r.paint(&canvas().with_items(shifted_items.clone()));
    let shifted_paint = r.pm.data().to_vec();
    r.paint(&canvas().with_items(s.items.clone()));
    let (differ, at) = diff_bytes(&shifted_paint, r.pm.data());
    eprintln!("open-doesn't-fit `{tag}`: {built} build, scroll {scroll0} -> {scroll1}, frame {f:?}, {differ} of {} px differ (worst bbox {worst}) at {at:?}",
        shifted_paint.len() / 4);
    assert_eq!(differ, 0, "the focus shift must paint the rebuild's pixels: {differ} px differ at {at:?}");
}

/// FX26n (FX26f task 4) — a CARD TOGGLE costs ONE console build, focus scroll included.
///
/// `focusCtrlSection` (`control-navigation.js:110-125`) scrolls the card that just opened into the
/// page port. That scroll is a pure translation of the page body, so it rides the build the toggle
/// already paid for; FX26f measured 3 builds here (scroll rebuild + focus-bank rebuild + toggle) and
/// had to revert. The card is chosen so the scroll MUST happen: the last card the page shows whose
/// frame runs past the port's bottom band.
#[test]
fn a_card_toggle_costs_one_build_and_banks_the_focus_scroll() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut s = console(stub.port, &mut r);
    let (tag, before, page) = {
        let cb = s.control_build.as_ref().expect("painted");
        let pbot = cb.page[1] + cb.page[3] - 6.0;
        let pick = cb.cards.iter().rev()
            .find(|(t, f)| f[1] + f[3] > pbot && cb.hits.iter().any(|h| &h.tag == t))
            .map(|(t, f)| (t.clone(), *f))
            .expect("a visible card whose frame runs past the port");
        (pick.0, pick.1, cb.page)
    };
    // A PER-SESSION counter: the process-wide one is per THREAD now (FX26p), and `Session::builds`
    // is stricter still — it cannot see a build this session did not run.
    let b0 = s.builds;
    press(&mut s, &tag, &mut r);
    let n = s.builds - b0;
    assert_eq!(n, 1, "a card toggle must cost ONE console build (focus scroll included), got {n}");
    // ...and `focusCtrlSection` really ran: the opened card now sits inside the port (a card taller
    // than the port aligns its TOP, `scrollIntoView({block:"nearest"})`).
    //
    // FX26t: "inside the port" is only reachable while the PORT can carry the request. The focus
    // offset `bottom - pbot` can exceed `scrollHeight - clientHeight`, and WebKit clamps it — the
    // card then stops that many px short (1920x1080 `sec:qa`: asks 152.6, `scrollTop` holds 146.6).
    // The shift now translates the frames by the offset the scroller ACTUALLY took, which is what a
    // rebuild at that offset paints; the old raw-delta shift over-scrolled the picture by the clamp
    // and hid this. So the frame is on the band, or the page is at its clamp.
    let cb = s.control_build.as_ref().expect("painted");
    let f = cb.cards.iter().find(|(t, _)| *t == tag).map(|(_, f)| *f).expect("the card's frame");
    let pbot = page[1] + page[3] - 6.0;
    let at_clamp = s.control.as_ref().expect("console").scroll >= cb.max_scroll() - 0.01;
    assert!(f[3] > page[3] || (f[1] >= page[1] + 6.0 - 1.0 && (f[1] + f[3] <= pbot + 1.0 || at_clamp)),
        "the opened card is not in the port (clamped: {at_clamp}): {f:?} (page {page:?}, before {before:?})");
    assert!(f[1] < before[1], "the page scrolled up under the card: {f:?} vs {before:?}");
    assert!(f[3] > before[3] + 1.0, "the tap OPENED the card: {f:?} vs {before:?}");
    // The SHIFTED bank answers the next press: `press` looks the header up in `hits` (and panics when
    // it is absent), so a header whose rect was outside the port at build time but is on screen after
    // the scroll only works if the bank was kept whole. Its tap must CLOSE the card again.
    let b1 = s.builds;
    press(&mut s, &tag, &mut r);
    assert!(s.builds > b1, "the header tap was consumed (a close rebuilds the console)");
    let closed = s.control_build.as_ref().unwrap().cards.iter().find(|(t, _)| *t == tag).map(|(_, f)| *f).expect("frame");
    assert!(closed[3] < f[3] - 1.0, "the second tap closed the card: {closed:?} vs {f:?}");
}
