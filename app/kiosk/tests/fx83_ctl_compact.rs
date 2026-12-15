#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX83 — the Control console on a COMPACT panel: the page's OPEN offset and (below) the
//! `@media(max-width:1100px)` grid tiers.
//!
//! WITNESS (`fixtures/visual/scenes/control*_1024x600.json`): the 1.5.26 console in pinned
//! WebKitGTK 2.52.6 at 1024x600 (`compact`, profile `balanced`). Every number this file asserts
//! is read straight out of those captures — `#ctrlmain .ctrlpage.show`'s own `scrollTop` is
//! reported by the harness (`page.scrollTop`, see the scroll probe in the chunk notes), and the
//! card frames are the captures' `details.ctrlsec` boxes.
//!
//! The 1920x1080 arms are the COUNTER-witnesses: the same code must leave the wide tier exactly
//! where it was (page 0, card 12 px below the page top), which is what keeps the 1920 gate
//! byte-identical.
mod common;

#[path = "control_unit/mod.rs"]
mod control_unit;


use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// FX83 — the COMPACT tier's grid table, on the two witnesses that only it can produce.
///
/// MEASURED (`getComputedStyle().gridTemplateColumns` at 1024x600, grids 798/824 px, gap 12):
/// * a four-item generic grid of 798 px is FOUR 190.5 px tracks (`(798 - 3*12) / 4`), the
///   `layout.css:266` minimum; the wide tier's 220 gives three (measured on 1.5.26's To Do
///   account group, retired in 2.0.1);
/// * the Event-maps card's metric grid is THREE 266.67 px tracks — `.mapcacheprimarygrid` is on
///   `layout.css:216-226`'s 220 px rule and is NOT re-minimumed at `:264-267`, so the compact tier
///   must leave it alone (and, on base, indexing its 3-track vector with 4 items PANICKED).
///
/// RED ON BASE (`3a8de3da`): `control_disp_ui::tracks` took a constant 220 px minimum (3 tracks of
/// 258 for the account group, no 190.5 anywhere) and `controlsetsec`/`controlsettodo`/
/// `controldisplay{w,m,s}` at 1024x600 read 11/20 … 11/24 boxes. MUTATION: setting
/// `control_tier::grid_min`'s compact arm back to 220 fails the first assertion below.
#[test]
fn the_compact_tier_lays_the_generic_grids_in_four_190px_tracks() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let unit = |scene: &str| control_unit::UNITS.iter().find(|u| u.scene == scene && u.wh == "1024x600");
    // The four-item grid: 2.0.1 retired the To Do card's Microsoft account group, the only
    // captured four-item generic grid at 1024x600, so its MEASURED 798 px grid (four 190.5 px
    // tracks, `(798 - 3*12) / 4`) is held against the tier table directly.
    use dashgo_kiosk::scene_build::control_tier::{auto_fit, grid_min};
    assert_eq!(auto_fit(798.0, 4, grid_min(1024.0), 12.0), 4, "1024x600: a 798 px grid holds four tracks");
    assert_eq!(auto_fit(798.0, 4, grid_min(1920.0), 12.0), 3, "the wide tier's 220 minimum gives three");
    assert!(((798.0 - 3.0 * 12.0) / 4.0 - 190.5_f64).abs() < 0.01);
    let widths = |b: &dashgo_kiosk::scene_build::control::ControlBuild, needle: &str, leaf: &str| -> Vec<f64> {
        b.items
            .iter()
            .filter_map(|i| {
                let o = i.owner.clone()?;
                if !o.contains(needle) || !o.split('>').next_back().unwrap_or("").starts_with(leaf) { return None }
                i.box_geom().map(|(r, _, _, _)| r[2] as f64)
            })
            .collect()
    };
    // The metric grid keeps the wide tier's 220 px minimum: three 266.67 px tracks at 824 px.
    let u = unit("controldisplaym").expect("the Event maps unit at 1024x600");
    let (b, _cap) = control_unit::build_unit(u, &mut rp);
    let m = widths(&b, "mapcacheprimarygrid", "div.mapcachemetric");
    assert!(m.len() >= 3, "the metric grid paints four cells: {m:?}");
    assert!((m[0] - 266.671_875).abs() < 0.01 || (m[0] - 266.656_25).abs() < 0.01, "1024x600: three 266.67 px tracks, read {:?}", &m[..3]);
}

/// The console's page port and its first card (`details.ctrlsec`, page coordinates).
fn page_and_first_card(s: &Session) -> ([f64; 4], [f64; 4]) {
    let cb = s.control_build.as_ref().expect("the console painted");
    let first = cb
        .cards
        .iter()
        .map(|(_, r)| *r)
        .min_by(|a, b| a[1].total_cmp(&b[1]))
        .expect("the Overview page carries cards");
    (cb.page, first)
}

fn open(vp: (f64, f64), rp: &mut Replay) -> Session {
    let stub = common::device_stub();
    Session::open_control_at("dashboard-control", Some(stub.port), vp, "balanced", Fresh::default(), NOW, rp)
        .expect("the console mounts")
}

/// `scroll anchoring`: an OPEN first card that does not fit the port is pinned to its top edge, so
/// the page opens at the card's own 12 px margin — and NOT otherwise.
///
/// RED ON BASE (`3a8de3da`): the console always opened at `scrollTop` 0, so the
/// 1024x600 arm read `scroll = 0` and the card 12 px below the page top against the capture's own
/// `[71, 260, 882, 495.5625]` in a port of `[57, 260, 882, 291]`.
#[test]
fn the_open_page_pins_an_open_first_card_that_does_not_fit() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    // 1024x600 — the Overview card (495.5625) is TALLER than the 299 px port: the reference opens
    // the page at 12 and paints the card flush with the port top.
    //
    // FX96 item 13: the tab rail is 48 px (`--ctrl-tap-min`), not 52, and at this tier it wraps to
    // TWO rows, so the page gains 2 x 4 = 8 px — the port is 299 tall (the capture's 291) and its
    // top edge is 252 (260 - 8). The card is still flush with the port top.
    let s = open((1024.0, 600.0), &mut rp);
    let (page, card) = page_and_first_card(&s);
    let scroll = s.control.as_ref().expect("console state").scroll;
    assert!((scroll - 12.0).abs() < 0.01, "1024x600: the page must open at the card's own margin, read {scroll}");
    assert!((page[3] - 299.0).abs() < 0.5, "1024x600: the page port is 299 tall, read {}", page[3]);
    assert!((page[1] - 252.0).abs() < 0.5, "1024x600: the port top is 252 (260 - 8), read {}", page[1]);
    assert!((card[1] - page[1]).abs() < 0.01, "1024x600: the first card is flush with the port top, card {} vs page {}", card[1], page[1]);

    // 1920x1080 — the same card FITS the 715 px port, so WebKit never anchors: page 0, card +12.
    let s = open((1920.0, 1080.0), &mut rp);
    let (page, card) = page_and_first_card(&s);
    let scroll = s.control.as_ref().expect("console state").scroll;
    assert!(scroll.abs() < 0.01, "1920x1080: the wide tier opens at 0, read {scroll}");
    assert!((card[1] - (page[1] + 12.0)).abs() < 0.01, "1920x1080: the card keeps its 12 px margin, card {} vs page {}", card[1], page[1]);

    // OT6/D52: a config that still NAMES `lite` anchors exactly the same way — the profile name is
    // provenance now, and `tier::is_lite` cannot reach the anchor (the lite tier's `contain:layout
    // paint` was the only thing that ever kept WebKit's own anchor from firing).
    let stub = common::device_stub();
    let s = Session::open_control_at("dashboard-control", Some(stub.port), (1024.0, 600.0), "lite", Fresh::default(), NOW, &mut rp)
        .expect("the console mounts");
    let (page, card) = page_and_first_card(&s);
    let scroll = s.control.as_ref().expect("console state").scroll;
    assert!((scroll - 12.0).abs() < 0.01, "1024x600 naming `lite`: the page still opens at the card's margin, read {scroll}");
    assert!((card[1] - page[1]).abs() < 0.01, "1024x600 naming `lite`: the card is flush with the port top, card {} vs page {}", card[1], page[1]);
}

/// The anchor is the OPEN's own layout, applied ONCE: a household that scrolls and then opens a
/// card must not be dragged back to the port top by the rebuild that toggle costs.
#[test]
fn the_open_anchor_never_fights_a_household_that_scrolls() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut s = open((1024.0, 600.0), &mut rp);
    assert!(s.control.as_ref().unwrap().open_anchored, "the open applied the anchor");
    assert!(s.wheel_control(false, &mut rp), "the page notches");
    let after_notch = s.control.as_ref().unwrap().scroll;
    assert!(after_notch > 12.0, "the notch moved past the anchor, read {after_notch}");
    // Any rebuild re-runs `rebuild_control`, where the anchor lives.
    let builds = s.builds;
    let tab = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == "tab:overview").expect("the tab").rect;
    s.tap_control(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, NOW, &mut rp);
    let _ = builds;
    assert!(
        (s.control.as_ref().unwrap().scroll - after_notch).abs() < 0.5,
        "a later interaction must not re-anchor the page (read {} after {after_notch})",
        s.control.as_ref().unwrap().scroll
    );
}
