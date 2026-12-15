#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! FX68 — the family-board urgent footer (`#familyboardfooter`) painted at both tiers.
//!
//! R0 for this element is WebKit's own display list: `fixtures/visual/scenes/family_1920x1080.json`
//! and `family_1024x600.json` (committed, sanitized, WebKitGTK 2.52.6) BOTH paint the `message`
//! card, so every box position, run size, colour and radius asserted here is read off those
//! captures. `alert` mode appears in no committed capture (no scene carries an `alert` summary), so
//! its badge is gated from `css/dashboard/family-board-footer.css:5,25` alone — said plainly below.
//!
//! The two captures' payload (`fixtures/visual/payload/family.json`) has NO sun times, which is why
//! their `#sun` column is the boot en dash and the lane's flex row puts the footer at x=535/289.
//! A live payload with real sun times pushes the same card right by the sun column's width — that
//! is the flex row, not a different geometry, and `a_live_sun_column_shifts_the_card_with_the_row`
//! pins it.
use std::path::PathBuf;

use dashgo_kiosk::data::model::{EventsCache, FamilyBoard};
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::keys::CalChrome;
use dashgo_kiosk::scene_build::sections::DashboardBuilder;
use dashgo_kiosk::scene_build::{DashScene, box_items, box_rings, build_dashboard_docked, data_from_payload, text_fonts, text_runs};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

const PIN: [i64; 6] = [2026, 10, 19, 12, 0, 0];

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }
fn jsonf(p: &PathBuf) -> Value { serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap() }
fn replay() -> Option<Replay> { std::env::var("DASHGO_KIOSK_FONTS").ok().map(|d| Replay::new(load_faces(&d))) }

/// The dashboard's inputs: the CAPTURED payload shape (no sun times, no stale issue) so the lane's
/// flex row is byte-for-byte the one WebKit laid out, plus the family-board summary under test.
fn data_for(family: Value) -> (DashboardData, DashScene) {
    let mut payload = jsonf(&fix("payload/family.json"));
    payload["pin"] = json!(PIN);
    let mut data = data_from_payload(&payload);
    data.messages.compliment_texts = vec!["Synthetic compliment.".into()];
    data.settings.raw = json!({ "timezone": "America/Chicago" });
    data.settings.clock24 = true;
    data.events = EventsCache::from_value(&json!({ "version": 11, "generatedAt": 1, "issues": [], "events": [] }));
    data.family_board = FamilyBoard::from_value(&family);
    (data, DashScene::from_payload(&payload))
}

fn chrome(vp: (u32, u32)) -> (StyleTable, CalChrome, String) {
    let (w, h) = vp;
    let table = StyleTable::load(&fix(&format!("styles_{w}x{h}.json"))).expect("style table");
    let fs = FeedScene::load(fix(&format!("scenes/dash_{w}x{h}.json")).to_str().expect("utf-8 path"));
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let profile = table.profile.clone();
    (table, CalChrome { wrap, port, head_h: port[1] - wrap[1], snapback: true, row0_top: port[1] }, profile)
}

fn build(family: Value, vp: (f64, f64), rp: &mut Replay) -> Scene {
    let (data, seam) = data_for(family);
    let (table, chrome, profile) = chrome((vp.0 as u32, vp.1 as u32));
    let z = Zone::load_named("America/Chicago");
    let clock = seam.clock(true);
    build_dashboard_docked(&data, &seam, vp, &profile, &clock, &z, &chrome, &table, rp, None).scene
}

/// The summary `fixtures/visual/payload/family.json` carries — the exact document WebKit painted
/// the two `family_*` captures from.
fn message_summary() -> Value { jsonf(&fix("payload/family.json"))["summary"].clone() }

fn alert_summary(urgent: i64) -> Value {
    json!({ "showUrgentAlertsOnDashboard": true, "urgentCount": urgent, "displayMode": "alert",
            "note": { "id": "fb_1", "text": "Synthetic note." } })
}

fn footer_boxes(sc: &Scene) -> Vec<[f32; 4]> {
    box_items(sc).into_iter().filter(|(o, _)| o.contains("#familyboardfooter")).map(|(_, r)| r).collect()
}

fn footer_run(sc: &Scene, which: &str) -> (String, f32, f32) {
    text_runs(sc).into_iter().find(|(o, _, _, _)| o.contains(which))
        .map(|(_, s, x, y)| (s, x, y))
        .unwrap_or_else(|| panic!("the footer's {which} run paints"))
}

fn footer_fonts(sc: &Scene) -> Vec<(u32, f32)> {
    text_fonts(sc).into_iter().filter(|(o, _, _, _)| o.contains("#familyboardfooter")).map(|(_, _, w, px)| (w, px)).collect()
}

/// `#comptext`'s fitted run box: the message lane's items are `k:"v"` (live) runs, so they are read
/// through the paint's item boxes, not `text_runs`.
fn comptext_box(sc: &Scene) -> [f32; 4] {
    sc.items.iter().filter_map(|it| it.owner.as_deref().map(|o| (o, it.bbox)))
        .find(|(o, _)| o.contains("#comptext")).map(|(_, b)| b).expect("#comptext paints")
}

// ---- message mode: the WebKit capture, box for box ---------------------------------------------

#[test]
fn the_message_card_paints_where_webkit_painted_it() {
    let Some(mut rp) = replay() else { return };
    // `family_1920x1080.json`: `button.family-board-footer.mode-message#familyboardfooter[1]`
    //   r = [535, 986.5, 620, 64], bg rgba(255,255,255,0.043), border 1px rgb(217,192,116), rad 14.
    let sc = build(message_summary(), (1920.0, 1080.0), &mut rp);
    assert_eq!(footer_boxes(&sc), vec![[535.0, 986.5, 620.0, 64.0]], "the 1920x1080 card box is the capture's");
    let ring = box_rings(&sc).into_iter().find(|(o, _, _)| o.contains("#familyboardfooter")).expect("card ring").1;
    assert_eq!(ring, [14.0; 4], "`border-radius:14px` (`:3`)");
    // The card's two runs, at the capture's line boxes: label `y=995.5`, text `y=1015.5` (both start
    // at the content edge 535+1+11 = 547).
    let (label, lx, ly) = footer_run(&sc, "family-board-footer-label");
    assert_eq!((label.as_str(), lx, ly), ("! URGENT", 547.0, 995.5), "`.family-board-footer-label` (uppercased by `:8`)");
    let (note, tx, ty) = footer_run(&sc, "family-board-footer-text");
    assert_eq!((note.as_str(), tx, ty), ("Water the ferns before the school run.", 547.0, 1015.5), "`.family-board-footer-text`");
    // `.family-board-footer-label{font-size:14px;font-weight:850}` / `-text{clamp(18px,1.9vh,26px);750}`
    // — 1.9vh of 1080 = 20.52, exactly the captured size.
    assert_eq!(footer_fonts(&sc), vec![(850, 14.0), (750, 20.52)], "the two run sizes at 1920x1080");

    // `family_1024x600.json`: r = [289, 517.5, 356, 54]; label `y=524.5`, text `y=544.5` at 16 px
    // (`clamp(16px,2.4vh,20px)`, the `@media(max-width:1100px)` block).
    let sc = build(message_summary(), (1024.0, 600.0), &mut rp);
    assert_eq!(footer_boxes(&sc), vec![[289.0, 517.5, 356.0, 54.0]], "the 1024x600 card box is the capture's");
    assert_eq!(footer_run(&sc, "family-board-footer-label").2, 524.5, "compact label line box");
    assert_eq!(footer_run(&sc, "family-board-footer-text").2, 544.5, "compact note line box");
    assert_eq!(footer_fonts(&sc), vec![(850, 14.0), (750, 16.0)], "the compact note size");
}

// ---- alert mode: CSS only (no committed capture paints it) -------------------------------------

#[test]
fn the_alert_badge_is_the_touch_safe_fifty_two() {
    let Some(mut rp) = replay() else { return };
    // `#familyboardfooter.mode-alert{flex:0 0 52px;width:52px;height:52px;padding:0}` (`:5`), in flow
    // after `#comptext` (+14 px `margin-left`), vertically centred in the 124 px lane.
    let sc = build(alert_summary(1), (1920.0, 1080.0), &mut rp);
    let b = footer_boxes(&sc);
    assert_eq!(b.len(), 1, "one badge box");
    assert_eq!([b[0][2], b[0][3]], [52.0, 52.0], "52x52 (`:5`)");
    assert_eq!(b[0][1], 992.5, "centred: 956 + floor((124-52)/2) + 0.5");
    // `.family-board-footer-mark{font-size:31px;font-weight:900;line-height:1}` (`:6`) — the only
    // child, centred in the badge's content box (no `family-board-footer-text` run at all).
    let (mark, mx, my) = footer_run(&sc, "family-board-footer-mark");
    assert_eq!((mark.as_str(), my), ("!", 1003.0), "the mark's 31 px line box, centred in 50 px of content");
    assert!(mx > b[0][0] && mx < b[0][0] + 52.0, "the mark is inside the badge (x={mx})");
    assert_eq!(footer_fonts(&sc), vec![(900, 31.0)]);
    // `@media(max-width:1100px)` → 48x48 (`:25`), centred in the 112 px lane.
    let sc = build(alert_summary(1), (1024.0, 600.0), &mut rp);
    let b = footer_boxes(&sc);
    assert_eq!([b[0][2], b[0][3]], [48.0, 48.0], "the compact badge is 48x48 (`:25`)");
    assert_eq!(b[0][1], 520.5, "centred: 488 + floor((112-48)/2) + 0.5");
}

#[test]
fn the_message_card_degrades_to_the_badge_when_the_health_pill_is_up() {
    let Some(mut rp) = replay() else { return };
    // `family-board-footer.js:12-16`: at a compact lane width a `message` degrades to `alert` when
    // the `#stale` health pill is visible (the threshold becomes 760, and 681 < 760 at 1024x600).
    let (mut data, seam) = data_for(message_summary());
    data.events = EventsCache::from_value(&json!({ "version": 11, "generatedAt": 1, "issues": ["1 calendar unreadable"], "events": [] }));
    let (table, chrome, profile) = chrome((1024, 600));
    let z = Zone::load_named("America/Chicago");
    let clock = seam.clock(true);
    let sc = build_dashboard_docked(&data, &seam, (1024.0, 600.0), &profile, &clock, &z, &chrome, &table, &mut rp, None).scene;
    assert!(text_runs(&sc).iter().any(|(o, s, _, _)| o.contains("#stale") && s.contains("Check soon")),
        "precondition: the health pill shows (that is the 760 px threshold's input)");
    let b = footer_boxes(&sc);
    assert_eq!([b[0][2], b[0][3]], [48.0, 48.0], "the card degraded to the compact badge");
    assert_eq!(footer_run(&sc, "family-board-footer-mark").0, "!", "the badge's mark, not the card");
}

// ---- the urgent count's own chrome ------------------------------------------------------------

#[test]
fn two_urgent_notes_paint_the_extra_line() {
    let Some(mut rp) = replay() else { return };
    // `family-board-footer.js:34-35`: `extra.textContent = urgentCount>1 ? "+N urgent" : ""`.
    let mut s = message_summary();
    s["urgentCount"] = json!(3);
    let sc = build(s, (1920.0, 1080.0), &mut rp);
    let (extra, ex, ey) = footer_run(&sc, "family-board-footer-extra");
    assert_eq!((extra.as_str(), ey), ("+2 urgent", 995.5), "the extra rides the label's row");
    let card = footer_boxes(&sc)[0];
    assert!(ex > card[0] + card[2] / 2.0, "`justify-self:end` puts it in the card's right column (x={ex})");
    // ...and one urgent note paints no extra run at all (`:34`).
    let sc = build(message_summary(), (1920.0, 1080.0), &mut rp);
    assert!(!text_runs(&sc).iter().any(|(o, _, _, _)| o.contains("family-board-footer-extra")), "no extra for a single note");
}

// ---- urgentCount 0 / a failed read: gone, and the lane restored --------------------------------

#[test]
fn clearing_the_urgent_note_removes_the_card_and_restores_the_lane() {
    let Some(mut rp) = replay() else { return };
    let base = build(Value::Null, (1920.0, 1080.0), &mut rp); // no summary at all = mode none
    let lane = comptext_box(&base);
    assert!(footer_boxes(&base).is_empty(), "the default dashboard paints no footer");
    let shown = build(message_summary(), (1920.0, 1080.0), &mut rp);
    assert_eq!(footer_boxes(&shown).len(), 1);
    assert_ne!(comptext_box(&shown), lane, "the card reflows `#comptext` while it shows");
    // `urgentCount` back to 0 (`family-board-footer.js:7`): mode none, `hidden`, children cleared,
    // and both lane classes dropped (`:19-21`) — so `#comptext` is the untouched flex box again.
    for cleared in [json!({ "showUrgentAlertsOnDashboard": true, "urgentCount": 0, "displayMode": "message" }),
                    json!({ "showUrgentAlertsOnDashboard": false, "urgentCount": 2, "displayMode": "message" }),
                    json!({ "urgentCount": 2, "displayMode": "none" })] {
        let sc = build(cleared.clone(), (1920.0, 1080.0), &mut rp);
        assert!(footer_boxes(&sc).is_empty(), "no card for {cleared}");
        assert!(text_runs(&sc).iter().all(|(o, _, _, _)| !o.contains("#familyboardfooter")), "no runs either");
        assert_eq!(comptext_box(&sc), lane, "the lane is restored for {cleared}");
    }
    // A FAILED summary read: `catch(_){familyBoardFooterRender({})}` (`:45`) — empty object, so the
    // same `none`, and the message lane keeps its default box.
    let failed = build(json!({}), (1920.0, 1080.0), &mut rp);
    assert!(footer_boxes(&failed).is_empty(), "a failed /api/family-board/summary paints nothing");
    assert_eq!(comptext_box(&failed), lane, "and restores the lane");
}

// ---- the flex row: a live sun column shifts the card -----------------------------------------

#[test]
fn a_live_sun_column_shifts_the_card_with_the_row() {
    let Some(mut rp) = replay() else { return };
    // The captures' payload has no sun times (the lane starts at the boot en dash), so their card
    // sits at x=535. With real sun times the `#sun` column is wider and the whole row moves right by
    // exactly that much — the footer is a flex item, not a pinned coordinate.
    let (mut data, seam) = data_for(message_summary());
    data.weather = dashgo_kiosk::data::model::Weather::from_value(&json!({
        "daily": { "time": ["2026-11-19"], "sunrise": ["2026-11-19T06:52"], "sunset": ["2026-11-19T16:31"],
                   "temperature_2m_max": [8.0], "temperature_2m_min": [-2.0] } }));
    let (table, chrome, profile) = chrome((1920, 1080));
    let z = Zone::load_named("America/Chicago");
    let clock = seam.clock(true);
    let sc = build_dashboard_docked(&data, &seam, (1920.0, 1080.0), &profile, &clock, &z, &chrome, &table, &mut rp, None).scene;
    let card = footer_boxes(&sc)[0];
    assert_eq!(card[2], 620.0, "the card keeps its 620 px cap");
    assert!(card[0] > 535.0, "a wider `#sun` pushes the card right (x={})", card[0]);
    let sun = text_runs(&sc).into_iter().find(|(o, _, _, _)| o.contains("#sunrise")).map(|(_, s, _, _)| s).unwrap_or_default();
    assert!(sun.len() > 1, "the live sun time paints (got {sun:?} — the capture's boot `–` is one char)");
}

// ---- the sectioned refresh paints and clears the same lane ------------------------------------

#[test]
fn the_sectioned_refresh_paints_and_clears_the_card() {
    let Some(mut rp) = replay() else { return };
    let (table, chrome, profile) = chrome((1920, 1080));
    let z = Zone::load_named("America/Chicago");
    let vp = (1920.0, 1080.0);
    let (urgent, seam) = data_for(message_summary());
    let (clear, _) = data_for(json!({}));
    let clock = seam.clock(true);
    let mut sec = DashboardBuilder::new();
    let full = sec.build(&urgent, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp).scene;
    assert_eq!(footer_boxes(&full).len(), 1, "the sectioned build paints the card");
    let whole = build(message_summary(), vp, &mut rp);
    assert_eq!(full.items.len(), whole.items.len(), "and is item-for-item the whole-page build");
    // The SUMMARY is a lane fingerprint input (FX68): clearing it must rebuild the lane, not leave
    // the card painted. (The mutation that makes the fingerprint bite: drop
    // `h.v(&data.family_board.raw)` from `sections.rs` and this refresh keeps the stale card.)
    let (_, dirty) = sec.refresh(&urgent, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp);
    assert!(dirty.is_empty(), "an unchanged summary rebuilds nothing: {dirty:?}");
    let (out, dirty) = sec.refresh(&clear, &seam, vp, &profile, &clock, &z, &chrome, &table, &mut rp);
    assert!(dirty.iter().any(|(n, _)| *n == "lane"), "the lane section rebuilt: {dirty:?}");
    assert!(footer_boxes(&out.scene).is_empty(), "the card is gone after the refresh");
    assert!(text_runs(&out.scene).iter().all(|(o, _, _, _)| !o.contains("#familyboardfooter")), "and no footer run survives");
}
