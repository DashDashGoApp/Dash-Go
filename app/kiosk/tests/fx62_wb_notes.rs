//! FX62-1 — the calendar-writeback section's four NON-READY arms (Q68).
//!
//! 1.5.26 (`app/ui/js/calendar-writeback.js:122-137`) — `calendarWritebackEventActions` fills its
//! section from `calendarWritebackStatus().then(...)` and then RETURNS from each of four states
//! before any button is appended:
//!
//! * `cap.state==="conflict"` → `calendarWritebackAttentionNote("Sync conflict", …)` (`:122-125`);
//! * `cap.state==="repair-needed"` → `calendarWritebackAttentionNote("Connection repair", …)`
//!   (`:126-129`);
//! * `cap.state==="master-off"` → `div.calendar-writeback-note` "Dashboard calendar edits are off. …"
//!   (`:130-133`);
//! * `cap.state==="calendar-off"` → `div.calendar-writeback-note` "Dashboard edits are disabled for
//!   this calendar. …" (`:134-137`).
//!
//! `calendarWritebackAttentionNote` (`:52-56`) is `div.calendar-writeback-note.error` holding a
//! `strong.calendar-writeback-note-title` and a `span.calendar-writeback-note-copy`; its CSS is
//! `dashboard/calendar-writeback.css:6-8`: `display:grid;gap:4px;padding:10px 12px;
//! border:1px solid var(--danger,var(--sun));border-left:4px solid var(--danger,var(--sun));
//! border-radius:10px;background:var(--panel);color:var(--fg)`, the title `13px/1.2;850;danger`,
//! the copy `var(--fg);line-height:1.38`.
//!
//! The base painted the READY row and nothing else: with a conflicting registry the section was
//! never appended at all, so a household whose calendar hit a sync conflict saw an event popup with
//! no explanation and no hint that Calendar Manager held the fix.
//!
//! NO WebKit capture exists for these four states: the geometry below is derived from that CSS and
//! from the READY row's own builder (`popup_event_actions::section_h`/`paint_actions`), and the
//! numbers are asserted EXPLICITLY (13 px top edge, 41 px error head, 15 px title box, 4 px grid gap,
//! 17 px copy lines) so a drift in either direction fails here.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{json, Value};

use dashgo_kiosk::data::model::EventsCache;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::kiosk::overlay::{compose_over, OverlaySlot};
use dashgo_kiosk::kiosk::{calcap, calwrite, evtap, msgopts};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::{box_edges, box_items, text_run_boxes};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;

const VP: (f64, f64) = (1920.0, 1080.0);
/// Midday wall clock (2026-06-08T17:33Z): deterministic pin, no night dim.
const T0: i64 = 1_781_050_400_000;
const SRC: &str = "sample://cal/writeback";
const UID: &str = "uid-sample-review";

/// `calwrite::STATUS`, `msgopts`'s port and the capability lane are process-wide: one case at a time.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(|e| e.into_inner())
}

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn zone() -> Zone { Zone::load_default() }

fn table() -> StyleTable { StyleTable::load(&fix("styles_1920x1080.json")).expect("S2 style table") }

/// The base display list: one `body` box is all `popup_event` needs.
fn base() -> Scene {
    let bc = json!(["rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)", "rgb(232, 232, 234)"]);
    Scene::from_json(&json!({
        "bodyBg": "rgb(10, 10, 13)",
        "items": [{
            "k": "b", "owner": "html.profile-lite[0]>body[0]", "zp": [], "o": 0, "z": 0, "pos": 0, "op": 1,
            "clip": [0, 0, VP.0, VP.1], "r": [0, 0, VP.0, VP.1], "bg": "rgb(10, 10, 13)",
            "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"], "bc": bc, "rad": [0, 0, 0, 0]
        }]
    }))
}

/// The event the popup opens: a writeback CANDIDATE on a writable calendar (`:108`).
fn data() -> DashboardData {
    let z = zone();
    let start = z.utc_from_local_pick(2026, 6, 8, 9, 0, 0, false);
    let mut d = DashboardData::default();
    d.theme = "basic".into();
    d.settings.profile = "lite".into();
    d.settings.raw = json!({ "profile": "lite", "timezone": "America/Chicago" });
    d.events = EventsCache::from_value(&json!({ "events": [{
        "start": start, "end": start + 3_600_000, "title": "Sample review", "uid": UID,
        "allDay": false, "desc": "Synthetic note.",
        "cal": { "name": "Sample", "color": "#8ab4d4", "owner": "test" },
        "calUrl": SRC,
        "writeback": { "candidate": true, "canEdit": true, "canOccurrenceEdit": false,
                       "canSeriesEdit": false, "canSkip": false, "occurrenceMs": start }
    }]}));
    let _ = T0;
    d
}

// ---- the registry stub (`/api/calendar/writeback/status`) --------------------------------------

struct Stub {
    port: u16,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// A stub whose registry answers exactly `status`, after `hold_ms`.
    fn start(status: Value, hold_ms: u64) -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        let body = status.to_string();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let path = text.split(' ').nth(1).unwrap_or("").to_string();
                let route = path.split('?').next().unwrap_or("");
                let payload = if route == calwrite::STATUS_PATH {
                    if hold_ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(hold_ms));
                    }
                    body.clone()
                } else {
                    "{\"ok\":true}".to_string()
                };
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}", payload.len()).as_bytes());
            }
        });
        Stub { port, stop }
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

/// One registry row: writable, and whatever `sync`/`state`/`enabled` the case needs.
fn status(enabled: bool, cal_enabled: bool, sync: &str, state: &str) -> Value {
    json!({
        "enabled": enabled, "requirePin": false,
        "calendars": [{
            "source": SRC, "name": "Sample", "provider": "caldav", "writable": true,
            "enabled": cal_enabled, "sync": sync, "state": state, "deleteAllowed": true
        }]
    })
}

// ---- read-back helpers ------------------------------------------------------------------------

fn boxes(sc: &Scene) -> Vec<(String, [f64; 4])> {
    box_items(sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn runs(sc: &Scene) -> Vec<(String, String, [f32; 4])> { text_run_boxes(sc) }

fn find_box(sc: &Scene, suffix: &str) -> Option<[f64; 4]> {
    boxes(sc).into_iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| r)
}

/// The lines painted under `owner_suffix`, in paint order.
fn lines_under(sc: &Scene, owner_suffix: &str) -> Vec<String> {
    let mut v: Vec<(String, String)> = runs(sc)
        .into_iter()
        .filter(|(o, _, _)| o.contains(owner_suffix))
        .map(|(o, s, _)| (o, s))
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v.into_iter().map(|(_, s)| s).collect()
}

fn run_rect(sc: &Scene, owner_suffix: &str) -> Option<(String, [f32; 4])> {
    runs(sc).into_iter().find(|(o, _, _)| o.ends_with(owner_suffix)).map(|(_, s, r)| (s, r))
}

// ---- one case ---------------------------------------------------------------------------------

const SECTION: &str = "section.calendar-writeback-actions[0]";

/// Open the event popup against `status` and settle the capability lane; returns the composed scene.
fn open_case(st: Value, b: &Scene, tb: &StyleTable, rp: &mut Replay) -> Scene {
    let stub = Stub::start(st, 0);
    calwrite::invalidate();
    calcap::clear();
    msgopts::use_port(Some(stub.port));
    let d = data();
    let mut slot = OverlaySlot::new();
    assert!(evtap::open(&mut slot, &d, UID, &zone(), Some(tb), b, rp), "the event popup builds");
    // The FIRST frame is 1.5.26's `<section hidden>` (`calendar-writeback.js:107`): no section.
    let opened = compose_over(b, &slot);
    assert!(!boxes(&opened).iter().any(|(o, _)| o.contains("calendar-writeback")),
        "the open frame paints no writeback item");
    assert!(calcap::wait(4_000, &mut slot, tb, b, rp), "the registry answered and repainted the popup");
    let after = compose_over(b, &slot);
    drop(stub);
    after
}

/// The boxed arm: `div.calendar-writeback-note.error` + title + copy, and NO button anywhere.
fn assert_error_arm(sc: &Scene, title: &str, copy: &str) {
    let section = find_box(sc, &format!(">{SECTION}")).unwrap_or_else(|| panic!("the section is appended: {:?}", boxes(sc)));
    let err = find_box(sc, ">div.calendar-writeback-note.error[0]").expect("`calendarWritebackAttentionNote` paints the .error box");
    // `padding-top:12px` under a `border-top:1px` (`calendar-writeback.css:5`).
    assert_eq!((err[0], err[1]), (section[0], section[1] + 13.0), "the error box sits under the section's 1 px top edge + 12 px padding");
    assert!((err[2] - section[2]).abs() < 0.01, "the note is the section's full width ({} vs {})", err[2], section[2]);
    // 1 px top + 1 px bottom border + 10+10 padding + the 15 px title box + the 4 px grid gap.
    let copy_lines = lines_under(sc, "span.calendar-writeback-note-copy[1]");
    assert!(!copy_lines.is_empty(), "the copy is painted: {:?}", runs(sc).iter().map(|(o,_,_)| o).filter(|o| o.contains("calendar-writeback")).collect::<Vec<_>>());
    let want_h = 2.0 + 20.0 + 15.0 + 4.0 + copy_lines.len() as f64 * 17.0;
    assert!((err[3] - want_h).abs() < 0.01, "the error box is {want_h} px tall ({} copy lines), got {}", copy_lines.len(), err[3]);
    assert!((section[3] - (13.0 + err[3])).abs() < 0.01, "the section is 1+12 px plus the box ({})", section[3]);
    // `strong.calendar-writeback-note-title` at 13 / 1.2, weight 850, `var(--danger)`.
    let (t, r) = run_rect(sc, "strong.calendar-writeback-note-title[0]~t0").expect("the title run");
    assert_eq!(t, title, "1.5.26's own title string");
    let (ty, tx) = (r[1] as f64, r[0] as f64);
    assert!((ty - (err[1] + 11.0)).abs() < 0.5, "the title sits 1 border + 10 px into the box ({ty} vs {})", err[1] + 11.0);
    assert!((tx - (err[0] + 4.0 + 12.0)).abs() < 0.5, "the title starts after the 4 px left edge + 12 px padding ({tx})");
    // `span.calendar-writeback-note-copy`: the same x, one 15 px title box + 4 px gap below.
    let (_, cr) = run_rect(sc, "span.calendar-writeback-note-copy[1]~t0").expect("the first copy line");
    // The copy starts one 15 px title box + the 4 px grid gap below it. Both runs are 13 px, but the
    // copy's 17 px line box centres its glyphs 1 px lower than the title's 15 px box, so the glyph
    // tops differ by 20 — the LINE boxes are 19 apart (asserted via the pitch below).
    assert!((cr[1] as f64 - ty - 19.0).abs() < 2.0, "the copy starts one title box + 4 px gap below the title ({} vs {})", cr[1], ty + 19.0);
    assert!((cr[0] as f64 - tx).abs() < 0.5, "title and copy share the box's text column");
    assert_eq!(copy_lines.join(" "), copy, "the whole sentence is painted, wrapped");
    // `line-height:1.38` at 13 px = 17.94 FLOORED to 17: every extra line moves exactly 17 px.
    let ys: Vec<f64> = runs(sc).into_iter().filter(|(o, _, _)| o.contains("span.calendar-writeback-note-copy[1]")).map(|(_, _, r)| r[1] as f64).collect();
    for w in ys.windows(2) {
        assert!((w[1] - w[0] - 17.0).abs() < 0.5, "copy lines pitch 17 px ({} -> {})", w[0], w[1]);
    }
    // Nothing else: those arms RETURN before the action row (`:124,129`).
    assert!(!boxes(sc).iter().any(|(o, _)| o.contains("button.calendar-writeback-btn")), "no action button is painted");
    assert!(!lines_under(sc, "calendar-writeback-note[0]").iter().any(|s| s.contains("Dashboard edits save locally first")), "no READY note");
    assert!(!lines_under(sc, "calendar-writeback-note[2]").iter().any(|s| s.contains("Dashboard Control PIN")), "no PIN hint");
    // `var(--danger,var(--sun))` on the left edge: the SAME token the READY `Delete event` button
    // paints its border with (`calendar-writeback.css:12`), so a theme swap moves both together.
    let edge = box_edges(sc).into_iter().find(|(o, _, _, _)| o.ends_with("div.calendar-writeback-note.error[0]")).expect("the box's edges").1;
    assert!(edge[0] > edge[1] && edge[1] == edge[2] && edge[3] == 1.0, "the left edge is the `--danger` tint (red-dominant, opaque), not the panel's grey: {edge:?}");
}

/// The plain arm: one dim `div.calendar-writeback-note`, no box, no title, no button.
fn assert_plain_arm(sc: &Scene, copy: &str) {
    let section = find_box(sc, &format!(">{SECTION}")).expect("the section is appended");
    assert!(find_box(sc, ">div.calendar-writeback-note.error[0]").is_none(), "this arm paints no .error box");
    let lines = lines_under(sc, "div.calendar-writeback-note[0]");
    assert!(!lines.is_empty(), "the note is painted");
    assert_eq!(lines.join(" "), copy, "1.5.26's own sentence, wrapped");
    let want_h = 13.0 + lines.len() as f64 * 17.0;
    assert!((section[3] - want_h).abs() < 0.01, "the section is 1+12 px plus the {}-line note, got {}", lines.len(), section[3]);
    let (_, r) = run_rect(sc, "div.calendar-writeback-note[0]~t0").expect("the note's first line");
    assert!((r[1] as f64 - (section[1] + 13.0)).abs() < 6.0, "the note sits under the 1 px top edge + 12 px padding: run {r:?} section {section:?}");
    assert!((r[0] as f64 - section[0]).abs() < 0.5, "the note starts at the section's own x");
    assert!(!boxes(sc).iter().any(|(o, _)| o.contains("button.calendar-writeback-btn")), "no action button is painted");
}

#[test]
fn a_conflicting_calendar_paints_1_5_26s_sync_conflict_note() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let sc = open_case(status(true, true, "conflict", ""), &b, &tb, &mut rp);
    assert_error_arm(
        &sc,
        "Sync conflict",
        "Normal event changes are paused to protect both versions. Resolve this calendar in Calendar Manager.",
    );
}

#[test]
fn a_calendar_awaiting_repair_paints_1_5_26s_connection_repair_note() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let sc = open_case(status(true, true, "attention-undiscovered", ""), &b, &tb, &mut rp);
    assert_error_arm(
        &sc,
        "Connection repair",
        "This calendar needs one deliberate repair before it can sync. Use Repair connection in Calendar Manager.",
    );
}

#[test]
fn a_master_off_registry_paints_the_dashboard_edits_are_off_note() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let sc = open_case(status(false, true, "", ""), &b, &tb, &mut rp);
    assert_plain_arm(&sc, "Dashboard calendar edits are off. Turn them on in Calendar Manager to edit this private calendar.");
}

#[test]
fn a_disabled_calendar_paints_the_dashboard_edits_are_disabled_note() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let sc = open_case(status(true, false, "", ""), &b, &tb, &mut rp);
    assert_plain_arm(&sc, "Dashboard edits are disabled for this calendar. Enable them in Calendar Manager to change this event.");
}

/// A `state:"conflict"` row is the same conflict arm (`calendarWritebackCalendarBlocked`, `:19-22`).
#[test]
fn a_conflict_state_row_paints_the_sync_conflict_note_too() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let sc = open_case(status(true, true, "", "conflict"), &b, &tb, &mut rp);
    assert_error_arm(
        &sc,
        "Sync conflict",
        "Normal event changes are paused to protect both versions. Resolve this calendar in Calendar Manager.",
    );
}

/// The note arms grow the panel: the section is BELOW the description, so the popup's own height and
/// its panel box carry the extra 13 + note box (`calendar-writeback.css:5`, `margin-top:14px`).
#[test]
fn the_note_arms_add_their_height_to_the_panel() {
    let _g = serial();
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, tb) = (base(), table());
    let ready = open_case(status(true, true, "", ""), &b, &tb, &mut rp);
    let conflict = open_case(status(true, true, "conflict", ""), &b, &tb, &mut rp);
    let panel = |sc: &Scene| boxes(sc).into_iter().find(|(o, _)| o.contains("div.eventpop#pop[0]")).expect("the panel").1;
    let (p0, p1) = (panel(&ready), panel(&conflict));
    // The READY section is `14 + 1 + 12 + 17 + 9 + 46 = 99`; the conflict one is
    // `14 + 1 + 12 + (41 + n*17)` for its `n` wrapped copy lines.
    let n = lines_under(&conflict, "span.calendar-writeback-note-copy[1]").len();
    assert!(n >= 1, "the conflict note paints its copy");
    let ready_h = 99.0;
    let conflict_h = 14.0 + 13.0 + 41.0 + n as f64 * 17.0;
    assert!((p1[3] - p0[3] - (conflict_h - ready_h)).abs() < 0.02,
        "the conflict panel differs from the READY one by {:.4} px, expected {:.4}", p1[3] - p0[3], conflict_h - ready_h);
}
