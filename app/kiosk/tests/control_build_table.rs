//! FX26r — the console's BUILD-COUNT TABLE, measured per interaction at both rig viewports.
//!
//! FX26p published this table (its Q56 listed the accordion-shrink clamp as the one interaction left
//! paying a SECOND build); FX26r removes that build. This gate re-measures every interaction a
//! household actually performs on the console, at both the 1920x1080 and the 1024x600 rigs, so the
//! numbers cannot drift back up: each row asserts its own cost and the table is printed in full.
//!
//! The counter is `Session::builds` — a console build this SESSION ran. (`kiosk::control_route::
//! builds()` counts the same event per THREAD; a gate that reads a delta across two of its own
//! frames uses that one instead — `control_press_loop`.) The script is one console, driven in order:
//!
//! | # | interaction                                             | builds |
//! |---|---------------------------------------------------------|--------|
//! | 1 | open the console (`openCtrl`)                           | 1      |
//! | 2 | wheel notch down (`#ctrlmain .ctrlpage.show` scroll)    | 0      |
//! | 3 | wheel notch up                                          | 0      |
//! | 4 | press the ALREADY-selected tab (no state change)        | 0      |
//! | 5 | press + its 120 ms clear                                | 0      |
//! | 6 | wheel to the page bottom                                | 0      |
//! | 7 | accordion open over a TALLER sibling (shrink clamp)     | 1      |
//! | 8 | card close (the clamp when it shrinks under the offset)  | 1      |
//! | 9 | card open (focus scroll rides the same build)           | 1      |
//! | 10| tab switch (`switchCtrlPage`)                           | 1      |
//! | 11| card open (Quick actions)                               | 1      |
//! | 12| Quick-visibility popup open (`Calendar visibility`)     | 1      |
//! | 13| Quick-visibility popup close                            | 1      |
//! | 14| Escape closes the popup (the topmost surface)           | 1      |
//! | 15| tab switch to the Messages page                         | 1      |
//! | 16| Messages card toggle (`keepMessagesAnchor` rides it)    | 1      |
//!
//! Row 7 is FX26r's: it read 2 before (the post-build clamp rebuilt the page), and 1 is the whole
//! point of the chunk (`control_parity_jumps` pins that page's pixels against a real rebuild).
mod common;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::control_press;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;

fn hit_rect(s: &Session, tag: &str) -> [f64; 4] {
    s.control_build.as_ref().unwrap_or_else(|| panic!("no paint")).hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("no `{tag}` hit")).rect
}

fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = hit_rect(s, tag);
    s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
}

fn has(s: &Session, tag: &str) -> bool {
    s.control_build.as_ref().is_some_and(|b| b.hits.iter().any(|h| h.tag == tag))
}

/// Scroll to the very top / the very bottom with the wheel notch (never a build).
fn to_top(s: &mut Session, rp: &mut Replay) {
    while s.wheel_control(true, rp) {}
}

fn to_bottom(s: &mut Session, rp: &mut Replay) {
    let mut n = 0;
    while s.wheel_control(false, rp) {
        n += 1;
        assert!(n < 40, "the page must stop at its bottom");
    }
}

/// One interaction, its measured cost and what it must cost.
struct Row(&'static str, u32, u32);

fn table(vp: (f64, f64)) -> Vec<Row> {
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), vp, "full", Fresh::default(), NOW, &mut r)
        .expect("the console mounts");
    rows.push(Row("open the console", s.builds, 1));
    let b = s.builds;
    assert!(s.wheel_control(false, &mut r), "{vp:?}: the Overview page must scroll");
    rows.push(Row("wheel notch down", s.builds - b, 0));
    let b = s.builds;
    assert!(s.wheel_control(true, &mut r));
    rows.push(Row("wheel notch up", s.builds - b, 0));
    // `switchCtrlPage` returns early for the page already shown (`control-navigation.js:190-194`).
    let b = s.builds;
    press(&mut s, "tab:overview", &mut r);
    rows.push(Row("press the selected tab", s.builds - b, 0));
    // The pressed paint and its 120 ms clear are in-place (`control_press::tick`).
    let b = s.builds;
    let tab = hit_rect(&s, "tab:content");
    let (px, py) = (tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0);
    let mut opt = Some(s);
    assert!(control_press::press(&mut opt, px, py).is_some(), "{vp:?}: the tab takes the pressed paint");
    control_press::release(&mut opt, 0);
    assert!(control_press::tick(&mut opt, 200, &mut r).is_some(), "{vp:?}: the clear fires");
    s = opt.unwrap();
    rows.push(Row("press + 120 ms clear", s.builds - b, 0));
    let b = s.builds;
    to_bottom(&mut s, &mut r);
    rows.push(Row("wheel to the page bottom", s.builds - b, 0));
    // FX26r's row: `sec:status` is `data-default-open` (`index.html:92`) and `sec:health` is the
    // accordion's other half, whose open body is the SHORTER one (294 px against 393.6), so this tap
    // collapses a taller body and the carried offset lands past the new `scrollHeight`.
    assert!(s.control.as_ref().unwrap().status_open, "{vp:?}: `sec:status` is open at rest");
    assert!(has(&s, "sec:health"), "{vp:?}: `sec:health`'s header is in the port at the page bottom");
    let before = s.control.as_ref().unwrap().scroll;
    let b = s.builds;
    press(&mut s, "sec:health", &mut r);
    let cost = s.builds - b;
    let after = s.control.as_ref().unwrap().scroll;
    let max = s.control_build.as_ref().expect("painted").max_scroll();
    eprintln!("{vp:?}: accordion open at offset {before}: {after} (max {max}) — the clamp {}", if before > max + 0.01 { "TRIPPED" } else { "did not apply (the offset was inside the new range)" });
    rows.push(Row("accordion open over a taller sibling", cost, 1));
    // The open card is top-aligned by the focus scroll, so its header closes it. At 1024x600 the
    // all-closed page is shorter than its port, so this close clamps the offset right down.
    assert!(has(&s, "sec:health"), "{vp:?}: the opened card's header is in the port");
    let before = s.control.as_ref().unwrap().scroll;
    let b = s.builds;
    press(&mut s, "sec:health", &mut r);
    let cost = s.builds - b;
    let after = s.control.as_ref().unwrap().scroll;
    let max = s.control_build.as_ref().expect("painted").max_scroll();
    eprintln!("{vp:?}: close at offset {before}: {after} (max {max}) — the clamp {}", if before > max + 0.01 { "TRIPPED" } else { "did not apply" });
    rows.push(Row("card close", cost, 1));
    // A card open from the top (the focus scroll rides the build when the body does not fit).
    to_top(&mut s, &mut r);
    let b = s.builds;
    press(&mut s, "sec:status", &mut r);
    rows.push(Row("card open (focus scroll rides it)", s.builds - b, 1));
    let b = s.builds;
    press(&mut s, "tab:content", &mut r);
    rows.push(Row("tab switch", s.builds - b, 1));
    rows
}

/// The rows the main script does not reach: the Quick-visibility popup and the Messages page's
/// anchor (FX26c scrolls its pressed summary as a PRE-build change, so it rides the same build).
fn extra(vp: (f64, f64)) -> Vec<Row> {
    let stub = common::device_stub();
    let mut r = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
    let mut rows: Vec<Row> = Vec::new();
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), vp, "full", Fresh::default(), NOW, &mut r)
        .expect("the console mounts");
    // `sec:qa` is closed at rest (`data-default-open` is Device status only) and sits below the open
    // status body, so the page has to be scrolled to it first.
    let mut n = 0;
    while !has(&s, "sec:qa") {
        assert!(s.wheel_control(false, &mut r), "{vp:?}: the page must scroll `sec:qa` into the port");
        n += 1;
        assert!(n < 30, "{vp:?}: `sec:qa` never became reachable");
    }
    let b = s.builds;
    press(&mut s, "sec:qa", &mut r);
    rows.push(Row("card open (Quick actions)", s.builds - b, 1));
    // Its `Calendar visibility` button raises the popup (`ctrlOpenCalendarVisibilityShortcut`,
    // `control-system-actions.js:104-107`) and reads the calendar list.
    let mut n = 0;
    while !has(&s, "act:visibility") {
        assert!(s.wheel_control(false, &mut r), "{vp:?}: the page must scroll `act:visibility` into the port");
        n += 1;
        assert!(n < 30, "{vp:?}: `act:visibility` never became reachable");
    }
    let b = s.builds;
    press(&mut s, "act:visibility", &mut r);
    s.settle_ctl(2_000, &mut r); // FX50: the popup's list answers on the console's lane
    assert!(s.control.as_ref().unwrap().calvis.is_some(), "{vp:?}: the popup is up");
    rows.push(Row("Quick-visibility popup open", s.builds - b, 1));
    let b = s.builds;
    press(&mut s, "cv:close", &mut r);
    assert!(s.control.as_ref().unwrap().calvis.is_none(), "{vp:?}: `cv:close` takes it down");
    rows.push(Row("Quick-visibility popup close", s.builds - b, 1));
    // Escape closes the popup (the topmost surface) and rebuilds once.
    assert!(has(&s, "act:visibility"), "{vp:?}: the button is still in the port");
    press(&mut s, "act:visibility", &mut r);
    s.settle_ctl(2_000, &mut r); // FX50: the popup's list answers on the console's lane
    let b = s.builds;
    s.escape_control(&mut r);
    assert!(s.control.as_ref().unwrap().calvis.is_none(), "{vp:?}: Escape closed the popup");
    rows.push(Row("Escape closes the popup", s.builds - b, 1));
    // The Messages page: a card toggle whose anchor scroll is a pre-build change (`FX26c`).
    let b = s.builds;
    press(&mut s, "tab:content", &mut r);
    rows.push(Row("tab switch (Messages)", s.builds - b, 1));
    let card = {
        let cb = s.control_build.as_ref().expect("painted");
        cb.cards.iter().find(|(t, f)| t.starts_with("sec:content:") && cb.hits.iter().any(|h| &h.tag == t))
            .map(|(t, _)| t.clone()).expect("a Messages card header in the port")
    };
    let b = s.builds;
    press(&mut s, &card, &mut r);
    rows.push(Row("Messages card toggle (anchor scroll rides it)", s.builds - b, 1));
    rows
}

#[test]
fn every_console_interaction_costs_at_most_one_build() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let mut worst = 0u32;
    for vp in [(1920.0, 1080.0), (1024.0, 600.0)] {
        let rows = table(vp);
        for Row(name, got, want) in &rows {
            eprintln!("{}x{}  {:<52} {got} build(s)  (must be {want})", vp.0 as i32, vp.1 as i32, name);
            assert_eq!(got, want, "{vp:?}: `{name}` cost {got} build(s), the table says {want}");
            worst = worst.max(*got);
        }
        let rows = extra(vp);
        for Row(name, got, want) in &rows {
            eprintln!("{}x{}  {:<52} {got} build(s)  (must be {want})", vp.0 as i32, vp.1 as i32, name);
            assert_eq!(got, want, "{vp:?}: `{name}` cost {got} build(s), the table says {want}");
            worst = worst.max(*got);
        }
    }
    assert_eq!(worst, 1, "no console interaction may cost more than one build");
}
