//! F3g-eventpop gate — the EVENT POPUP surface built by `scene_build::popup_event`.
//!
//! There is no committed WebKit capture of this popup, so this gate is STRUCTURE and TEXT only:
//! paint order, owner paths, the painted strings, wrap behaviour, containment and the read-back
//! panel/close rects. The spec is `app/ui/js/event-popup.js` + `popup-overlays.js` and the CSS
//! numbers in `dashboard/event-popup-compact.css` / `dashboard/popups-alerts-maps.css`.
use std::cell::RefCell;

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_items, build_popup_event, text_runs, EventFacts};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::json;

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as scene_dashboard)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

/// The base display list the popup opens over: a `body` item supplies the viewport and the V2 owner
/// root (`popup_day`'s `frame_of` contract). One box is enough — the popup paints its own surface.
fn base(vw: f64, vh: f64) -> Scene {
    let bc = json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    Scene::from_json(&json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{
            "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, vw, vh], "r": [0, 0, vw, vh], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0]
        }]
    }))
}

/// The S2 table with no popup entries (the capture has every popup closed), so the builder falls
/// back to the basic palette exactly as the committed base table does.
fn table(vw: u32, vh: u32) -> StyleTable {
    let text = format!(
        r#"{{"viewport":{{"w":{vw},"h":{vh}}},"profile":"base","engine":"webkit-2.52.6","elements":[],"signatures":{{}},"ambiguousBaseSignatures":0}}"#
    );
    StyleTable::parse(&text).expect("minimal style table parses")
}

fn zone() -> Zone { Zone::load_named("America/Chicago") }

/// Wed Nov 25 2026, 09:00–10:30 America/Chicago.
fn timed() -> EventFacts {
    let z = zone();
    let start = z.utc_from_local_pick(2026, 11, 25, 9, 0, 0, false);
    EventFacts {
        title: "Dentist".into(),
        start_ms: start,
        end_ms: Some(start + 90 * 60_000),
        all_day: false,
        location: "123 Main St".into(),
        description: "Bring the insurance card and the referral letter.".into(),
        calendar: "Family".into(),
        writeback: false,
        writeback_recurring: false,
        writeback_pin: false,
        writeback_note: None,
        writeback_input: None,
    }
}

fn owners(pop: &dashgo_kiosk::scene_build::EventPopup, base: &Scene) -> (Vec<String>, Vec<(String, String)>) {
    let scene = base.with_items(pop.items.clone());
    (box_items(&scene).into_iter().map(|(o, _)| o).collect(), text_runs(&scene).into_iter().map(|(o, t, _, _)| (o, t)).collect())
}

#[test]
fn scrim_first_then_panel_owns_the_head_and_body() {
    let rp = replay();
    let b = base(1280.0, 800.0);
    let pop = build_popup_event(&timed(), &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    let (boxes, _) = owners(&pop, &b);
    assert!(pop.items.len() > 10, "the popup paints a real surface: {} items", pop.items.len());
    assert!(boxes.iter().any(|o| o.ends_with("div.show#scrim[7]")), "scrim box painted: {boxes:?}");
    assert!(pop.items[0].owner.as_deref().unwrap_or("").ends_with("div.show#scrim[7]"), "the scrim is the FIRST item (paint order)");
    let panel = pop.items.iter().find(|i| i.owner.as_deref().unwrap_or("").ends_with("div.eventpop#pop[0]")).expect("panel box");
    let panel_owner = panel.owner.clone().unwrap();
    // Every head/body item hangs off the panel in the V2 owner grammar.
    for it in pop.items.iter().skip(1) {
        let o = it.owner.as_deref().unwrap_or("");
        assert!(o.starts_with(&panel_owner), "item {o} is outside the panel subtree");
    }
    // `#poptop` is a transparent flex row (no paint of its own); its children carry its key.
    assert!(pop.items.iter().any(|i| i.owner.as_deref().unwrap_or("").contains("div#poptop[0]>")), "poptop subtree");
    // Text runs carry a `~tN` suffix, and `#popbody` is a transparent container: match paths.
    for want in ["div#pophead[0]", "div#poptitle[0]", "div#popwhen[1]", "button#popclose[0]", "div#popbody[1]>"] {
        assert!(pop.items.iter().any(|i| i.owner.as_deref().unwrap_or("").contains(want)), "missing {want}");
    }
    assert!(pop.items.iter().any(|i| i.owner.as_deref().unwrap_or("").contains("div.eventpopupmeta[0]>")), "meta block painted");
    assert!(pop.items.iter().any(|i| i.owner.as_deref().unwrap_or("").contains("eventmetaitem.eventlocation")), "location row");
    assert!(pop.items.iter().any(|i| i.owner.as_deref().unwrap_or("").contains("eventmetaitem.eventcalendar")), "calendar row");
}

#[test]
fn title_and_when_text_are_painted() {
    let rp = replay();
    let b = base(1280.0, 800.0);
    let pop = build_popup_event(&timed(), &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    let (_, runs) = owners(&pop, &b);
    let title: Vec<&str> = runs.iter().filter(|(o, _)| o.contains("#poptitle[0]")).map(|(_, t)| t.as_str()).collect();
    assert_eq!(title, vec!["Dentist"], "the #poptitle run carries the event title");
    let when: Vec<&str> = runs.iter().filter(|(o, _)| o.contains("#popwhen[1]")).map(|(_, t)| t.as_str()).collect();
    assert_eq!(when, vec!["Starts Wed, Nov 25 \u{b7} 09:00", "Ends 10:30"], "FMT.popDay + FMT.time, same-day end collapses to a time");

    // `eventPopupWhen`'s all-day branch: one line, no `.wend`.
    let mut f = timed();
    f.all_day = true;
    f.end_ms = None;
    let pop = build_popup_event(&f, &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    let (_, runs) = owners(&pop, &b);
    let when: Vec<&str> = runs.iter().filter(|(o, _)| o.contains("#popwhen[1]")).map(|(_, t)| t.as_str()).collect();
    assert_eq!(when, vec!["Wed, Nov 25 \u{b7} All day"]);
}

#[test]
fn no_additional_details_follows_the_js_gate() {
    let rp = replay();
    let b = base(1280.0, 800.0);
    let t = table(1280, 800);
    let count_none = |f: &EventFacts| -> (usize, Vec<String>) {
        let pop = build_popup_event(f, &zone(), &t, &b, &mut rp.borrow_mut());
        let (_, runs) = owners(&pop, &b);
        let none: Vec<String> = runs.iter().filter(|(o, _)| o.contains("eventpopupnone")).map(|(_, t)| t.clone()).collect();
        (none.len(), none)
    };
    let bare = EventFacts { title: "Bare".into(), start_ms: timed().start_ms, ..Default::default() };
    let (n, _) = count_none(&EventFacts { location: "Hall".into(), ..bare.clone() });
    assert_eq!(n, 0, "a location is a detail: the JS shows the line only without one");
    // The JS gate is `!ev.location && !details.desc` (`event-popup.js:75`) — a CALENDAR row is not a
    // detail, so the calendar-only event paints its row AND this line (witnessed by the `evpop`
    // capture; the builder used to suppress it, which was the R5 divergence).
    let (n, _) = count_none(&EventFacts { calendar: "Family".into(), ..bare.clone() });
    assert_eq!(n, 1, "a calendar row does NOT suppress the line (event-popup.js:75)");
    let (n, _) = count_none(&EventFacts { description: "Only a note.".into(), ..bare.clone() });
    assert_eq!(n, 0, "a description is a detail: {n}");
    let (n, texts) = count_none(&bare);
    assert_eq!(n, 1, "no meta and no description shows the line once");
    assert_eq!(texts, vec!["No additional details.".to_string()]);
}

#[test]
fn a_long_description_wraps_and_stays_inside_the_panel() {
    let rp = replay();
    let b = base(1280.0, 800.0);
    let long = "Please bring the completed intake form, the insurance card, a photo ID, \
the referral letter from the clinic, and a list of every medication currently taken, \
including dosage and the prescribing doctor, so the appointment does not run late.";
    let f = EventFacts { description: long.into(), ..timed() };
    let pop = build_popup_event(&f, &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    let scene = b.with_items(pop.items.clone());
    let desc: Vec<(String, String, f32, f32)> = text_runs(&scene).into_iter().filter(|(o, _, _, _)| o.contains("eventpopupdesc")).collect();
    assert!(desc.len() > 1, "the description wraps instead of clipping: {} line(s)", desc.len());
    let [px, py, pw, ph] = pop.panel;
    for it in pop.items.iter() {
        let o = it.owner.as_deref().unwrap_or("");
        if !o.contains("eventpopup") || o.contains("#popbody") || o.contains("eventpopupmeta") {
            continue;
        }
        let [x0, y0, x1, y1] = it.bbox;
        assert!(x0 as f64 >= px && y0 as f64 >= py && (x1 as f64) <= px + pw && (y1 as f64) <= py + ph,
            "run {o} [{} {} {} {}] escapes the panel [{px} {py} {pw} {ph}]", x0, y0, x1, y1);
    }
    // ... and the wrapped block grew the panel: same event without the description is shorter.
    let short = build_popup_event(&EventFacts { description: String::new(), ..f.clone() }, &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    assert!(pop.panel[3] > short.panel[3], "panel {} vs {} without the description", pop.panel[3], short.panel[3]);
}

#[test]
fn the_close_control_sits_inside_the_panel() {
    let rp = replay();
    let b = base(1280.0, 800.0);
    let pop = build_popup_event(&timed(), &zone(), &table(1280, 800), &b, &mut rp.borrow_mut());
    let close = pop.close.expect("#popclose painted");
    assert_eq!([close[2], close[3]], [46.0, 46.0], "46x46");
    let [px, py, pw, ph] = pop.panel;
    assert!(close[0] >= px && close[1] >= py && close[0] + close[2] <= px + pw && close[1] + close[3] <= py + ph,
        "close {close:?} inside panel {panel:?}", panel = pop.panel);
    // The glyph is painted in the button's own run.
    let scene = b.with_items(pop.items.clone());
    assert!(text_runs(&scene).iter().any(|(o, t, _, _)| o.ends_with("button#popclose[0]~t0") && t == "\u{d7}"));
}

#[test]
fn empty_facts_give_a_minimal_but_well_formed_surface() {
    let rp = replay();
    let b = base(1024.0, 600.0);
    let pop = build_popup_event(&EventFacts::default(), &zone(), &table(1024, 600), &b, &mut rp.borrow_mut());
    assert!(pop.boxes >= 3 && pop.runs >= 3, "scrim/panel/head/close + title/when/none: {} boxes {} runs", pop.boxes, pop.runs);
    assert!(pop.panel[2] > 0.0 && pop.panel[3] > 0.0);
    assert!(pop.panel[0] >= 0.0 && pop.panel[1] >= 0.0 && pop.panel[0] + pop.panel[2] <= 1024.0, "panel inside the viewport");
    assert!(pop.close.is_some(), "the close control always exists");
    let (_, runs) = owners(&pop, &b);
    assert!(runs.iter().any(|(o, t)| o.contains("#poptitle[0]") && t == "(no title)"), "title fallback");
    assert!(runs.iter().any(|(o, t)| o.contains("eventpopupnone") && t == "No additional details."));
}

#[test]
fn the_narrow_tier_stacks_the_meta_rows() {
    let rp = replay();
    let b = base(600.0, 900.0);
    let pop = build_popup_event(&timed(), &zone(), &table(600, 900), &b, &mut rp.borrow_mut());
    // `#pop.eventpop{width:94%}` under 640 (`event-popup-compact.css:84`) and a single-column grid
    // with an 8 px row gap (`:87`): the calendar row sits BELOW the location row, not beside it.
    assert!((pop.panel[2] - 564.0).abs() < 0.01, "94% of 600 = {}", pop.panel[2]);
    let scene = b.with_items(pop.items.clone());
    let boxes = box_items(&scene);
    let loc = boxes.iter().find(|(o, _)| o.contains("span.eventlocationtext")).map(|(_, r)| *r).expect("location box");
    let cal = boxes.iter().find(|(o, _)| o.contains("div.eventmetaitem.eventcalendar")).map(|(_, r)| *r).expect("calendar box");
    assert!(cal[1] > loc[1] + loc[3], "calendar {cal:?} stacks under location {loc:?}");
    assert_eq!(cal[0], loc[0], "both rows share the single column's left edge");
    assert!((cal[2] - loc[2]).abs() < 0.01, "both rows take the full single-column width");
}
