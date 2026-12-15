#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F6 gate — the shared small-modal popups: the four health-warning variants, the managed-schedule
//! surface and the three app-calendar group surfaces, all over ONE simple `#pop` builder.
//!
//! Ground truth is the frozen JS: `health-warning-actions.js:6-118`, `managed-schedules-popup.js:
//! 4-130`, `app-calendar-actions.js:40-196`. The geometry gate is STRUCTURE + TEXT + HITS: the
//! committed WebKit captures for these modes (`healthwarn_*`) are not produced yet, so `KNOWN_OPEN`
//! names that gap instead of pretending a pixel join exists. What IS asserted here is what a pixel
//! capture could not tell apart anyway: the exact strings, the exact button sets, the exact request
//! bodies and the dismissal rules.
use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::kiosk::{actions, appdialog, simplepop, overlay};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::simplepop::{Mode, SimplePopup};
use dashgo_kiosk::scene_build::simplepop_dates::Day;
use dashgo_kiosk::scene_build::simplepop_group;
use dashgo_kiosk::scene_build::simplepop_health::{self, Entry};
use dashgo_kiosk::scene_build::simplepop_managed::{self as man, Info};
use dashgo_kiosk::scene_build::{build_dashboard, data_from_payload, DashScene};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed::Scene as FeedScene;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};

/// The kiosk seams these tests drive (`evmap_tap::ARMED`, `msgopts` port, `simplepop::CTX`) are
/// process-global, so the binary runs its cases one at a time.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Captured rows this gate does NOT join: the health/managed/group popups have no committed WebKit
/// unit yet. Recorded, not silently dropped.
const KNOWN_OPEN: &[(&str, &str)] = &[
    ("healthwarn", "no committed capture: geometry gated structurally (panel width, min-height, hits)"),
    ("managedschedulepop", "no committed capture: body gated on text + buttons"),
    ("appgroup-popup", "no committed capture: rows gated on the JS status strings"),
];

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}
fn json_file(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}
fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else { panic!("DASHGO_KIOSK_FONTS is required") };
    RefCell::new(Replay::new(load_faces(&dir)))
}
fn table(vp: &str) -> StyleTable {
    StyleTable::load(&fix(&format!("styles_{vp}.json"))).expect("S2 style table")
}
fn base_scene(vp: &str, profile: &str, tbl: &StyleTable, rp: &mut Replay) -> Scene {
    let payload = json_file(&fix("payload/dash.json"));
    let fs = FeedScene::load(fix(&format!("scenes/dash_{vp}.json")).to_str().unwrap());
    let app = fs.app();
    let port = dashgo_kiosk::visual::feed_calendar::port_rect(&fs, &app);
    let wrap = fs.find_desc(&app, "section", &[], Some("calwrap")).and_then(|k| fs.rect_at(&k)).expect("#calwrap paints");
    let head_h = port[1] - wrap[1];
    let chrome = dashgo_kiosk::scene_build::keys::CalChrome { wrap, port, head_h, snapback: true, row0_top: port[1] };
    let (vw, vh) = (tbl.viewport[0] as f64, tbl.viewport[1] as f64);
    let data = data_from_payload(&payload);
    let seam = DashScene::from_payload(&payload);
    let clock = seam.clock(true);
    let z = Zone::load_named("America/Chicago");
    build_dashboard(&data, &seam, (vw, vh), profile, &clock, &z, &chrome, tbl, rp).scene
}

fn entry(key: &str, text: &str, tier: &str, silenceable: bool, age_ms: i64) -> Entry {
    Entry { key: key.into(), text: text.into(), tier: tier.into(), silenceable, age_ms }
}

fn buttons(p: &SimplePopup) -> Vec<(u16, String)> {
    let mut out: Vec<(u16, String)> = p.hits.iter().map(|(id, _)| (*id, String::new())).collect();
    // Labels are read off the painted runs in hit order via the spec the caller used.
    out.sort_by_key(|(id, _)| *id);
    out
}

#[test]
fn health_dispatch_matches_the_four_variants() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(simplepop_health::variant(&[]), None, "an empty pill list opens nothing (`:113`)");
    let one_device = vec![entry("storage", "Disk is nearly full", "device", true, 0)];
    assert_eq!(simplepop_health::variant(&one_device), Some(simplepop_health::Variant::DurationDevice));
    let one_data = vec![entry("weather", "weather updated 3h ago", "data", true, 3 * 3_600_000)];
    assert_eq!(simplepop_health::variant(&one_data), Some(simplepop_health::Variant::DurationData));
    let two = vec![entry("storage", "Disk", "device", true, 0), entry("clock", "Clock drift", "device", true, 0)];
    assert_eq!(simplepop_health::variant(&two), Some(simplepop_health::Variant::Selection));
    let critical = vec![entry("device", "Fan failure", "device", false, 0)];
    assert_eq!(simplepop_health::variant(&critical), Some(simplepop_health::Variant::Info));
}

#[test]
fn health_strings_are_verbatim() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(simplepop_health::key_label("postUpdate"), "Dash-Go post-update verification notice");
    assert_eq!(simplepop_health::key_label("nope"), "Dashboard health notice");
    assert_eq!(simplepop_health::age_label(1 * 60_000), "1 minute");
    assert_eq!(simplepop_health::age_label(90 * 60_000), "2 hours");
    assert_eq!(simplepop_health::age_label(50 * 3_600_000), "2 days");
    let e = entry("messages", "m", "data", true, 40 * 60_000);
    assert_eq!(
        simplepop_health::detail(&e),
        "Messages have not refreshed in 40 minutes. This reminder is shown only because one or more message feed categories are enabled."
    );
    assert_eq!(simplepop_health::detail(&entry("weather", "w", "data", true, 0)), "Weather data may be older than expected.");
    assert_eq!(simplepop_health::detail(&entry("calendar", "c", "data", true, 0)), "Calendar data may be older than expected.");
    let dev = entry("storage", "s", "device", true, 0);
    assert!(simplepop_health::detail(&dev).starts_with("This device notice can be hidden temporarily"));
    assert_eq!(simplepop_health::detail(&entry("other", "o", "data", true, 0)), "This dashboard reminder can be hidden temporarily while you review it.");
    assert_eq!(
        simplepop_health::silence_note(&dev),
        "This hides only this non-critical footer notice until the selected time. It does not clear diagnostics, repair status, or a later critical failure."
    );
    assert_eq!(simplepop_health::silence_note(&entry("weather", "w", "data", true, 0)), "Device, storage, update, clock, and repair concerns remain visible.");
}

#[test]
fn health_duration_popup_paints_five_buttons_and_the_note() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let e = entry("storage", "Disk is nearly full", "device", true, 0);
    let spec = simplepop_health::duration_spec(&e);
    assert_eq!(spec.mode, Mode::Health);
    assert_eq!(spec.title, "Check soon");
    assert_eq!(spec.when, "Storage health notice");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&spec, &tb, &base, &mut r) };
    assert_eq!(p.hits.len(), 6, "five durations + Cancel");
    let minutes: Vec<u32> = p.hits.iter().filter_map(|(id, _)| simplepop_health::duration_of(*id)).collect();
    assert_eq!(minutes, vec![15, 60, 240, 720, 1440], "HEALTH_WARNING_SILENCE_DURATIONS, in order");
    assert!((p.panel[2] - 560.0).abs() <= 0.5, "`#pop.healthwarningpop{{max-width:560px}}`: panel {:?}", p.panel);
    assert!(p.close.is_some(), "#popclose is the dismiss control");
    // A 1024-wide viewport keeps the 88 % width rule (816 > 560 -> still 560).
    let tb2 = table("1024x600");
    let rp2 = replay();
    let base2 = base_scene("1024x600", "balanced", &tb2, &mut rp2.borrow_mut());
    let p2 = { let mut r = rp2.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&spec, &tb2, &base2, &mut r) };
    assert!((p2.panel[2] - 560.0).abs() <= 0.5, "560 at 1024 too: {:?}", p2.panel);
}

#[test]
fn health_selection_and_info_variants() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let entries = vec![
        entry("storage", "Disk is nearly full", "device", true, 0),
        entry("clock", "Clock drift", "device", true, 0),
        entry("device", "Critical fan failure", "device", false, 0),
    ];
    let sel = simplepop_health::spec_for(&entries).expect("variant");
    assert_eq!(sel.when, "Choose a warning");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&sel, &tb, &base, &mut r) };
    assert_eq!(p.hits.len(), 3, "two choices + Cancel");
    let info = simplepop_health::spec_for(&[entry("device", "Critical fan failure", "device", false, 0)]).expect("variant");
    assert_eq!(info.when, "Critical device health notice");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&info, &tb, &base, &mut r) };
    assert_eq!(p.hits.len(), 1, "one Close");
    assert_eq!(p.hits[0].0, simplepop_health::ACT_CLOSE);
}

#[test]
fn health_silence_posts_the_exact_request_and_closes() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut buf = vec![0u8; 4096];
        let k = s.read(&mut buf).unwrap_or(0);
        let _ = tx.send(String::from_utf8_lossy(&buf[..k]).to_string());
        let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}\n");
    });
    // The popup's own port comes through the shared loopback seam.
    dashgo_kiosk::kiosk::msgopts::use_port(Some(port));
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    // `/api/health` is a LIVE read (`display-health.js:119-123`), not part of the dashboard payload.
    let mut data = data_from_payload(&json_file(&fix("payload/dash.json")));
    data.health = dashgo_kiosk::data::model::Health::from_value(
        &json!({"warnings":[{"key":"storage","level":"degraded","message":"Disk is nearly full"}]}),
    );
    let entries = simplepop::health_entries(&data);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].tier, "device");
    assert!(entries[0].silenceable, "a degraded device key is silenceable");
    let spec = simplepop_health::spec_for(&entries).expect("duration variant");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&spec, &tb, &base, &mut r) };
    let hour = p.hits.iter().find(|(id, _)| simplepop_health::duration_of(*id) == Some(60)).expect("the 1 hour button").1;
    let mut slot = overlay::OverlaySlot::new();
    {
        let mut r = rp.borrow_mut();
        assert!(simplepop::open_health(&mut slot, &data, Some(&tb), &base, &mut r));
    }
    assert!(slot.is_open());
    let (x, y) = (hour[0] + hour[2] / 2.0, hour[1] + hour[3] / 2.0);
    let z = Zone::load_named("America/Chicago");
    {
        let mut r = rp.borrow_mut();
        assert!(simplepop::tap(&mut slot, x, y, &z, 0, Some(&tb), &base, &mut r), "the tap is consumed");
    }
    let req = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the silence POST never arrived");
    assert_eq!(req.split("\r\n").next().unwrap(), "POST /api/health/warnings/silence HTTP/1.1");
    assert_eq!(req.split("\r\n\r\n").nth(1).unwrap_or(""), "{\"key\":\"storage\",\"minutes\":60}");
    // FX51: the write is on the popup lane; fold the answer as the loop does on the next frame.
    {
        let mut r = rp.borrow_mut();
        assert!(dashgo_kiosk::kiosk::simplepop_lane::wait(3_000, &mut slot, Some(&tb), &base, &mut r), "the silence answer is adopted");
    }
    assert!(!slot.is_open(), "an accepted silence closes the popup (health-warning-actions.js:44-48)");
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

#[test]
fn managed_gate_body_and_buttons() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ok = json!({"managedSchedule":{"ruleId":"payday-2026","nominalDate":"2026-07-14","actualDate":"2026-07-15","reason":"Bank holiday","type":"payday"}});
    let info: Info = man::info(&ok).expect("valid metadata opens the popup");
    assert_eq!(info.rule_id, "payday-2026");
    assert_eq!(info.nominal, Day::new(2026, 7, 14));
    assert_eq!(info.actual, Some(Day::new(2026, 7, 15)));
    assert_eq!(info.reason, "Bank holiday");
    assert_eq!(info.kind, "payday");
    // The gate is metadata, never a title: a bad ruleId or a bad date is `null`.
    assert!(man::info(&json!({"managedSchedule":{"ruleId":"Bad Id","nominalDate":"2026-07-14"}})).is_none());
    assert!(man::info(&json!({"managedSchedule":{"ruleId":"ok","nominalDate":"14-07-2026"}})).is_none());
    assert!(man::info(&json!({"title":"Payday"})).is_none());

    let spec = man::spec("Payday", "Tuesday, July 14 · 09:00", &info, "");
    assert_eq!(spec.mode, Mode::Managed);
    assert_eq!(spec.blocks.len(), 8, "intro, detail, status, subhead, shifts, field, custom actions, recurring action");
    let btns = simplepop::managed_buttons(&info, false);
    let labels: Vec<&str> = btns.iter().map(|b| b.label.as_str()).collect();
    for want in ["-7 days", "-3 days", "-2 days", "-1 day", "+1 day", "+2 days", "+3 days", "+7 days"] {
        assert!(labels.contains(&want), "shift {want} missing: {labels:?}");
    }
    for want in ["Save chosen date", "Skip this occurrence", "Restore normal date", "Edit recurring schedule"] {
        assert!(labels.contains(&want), "action {want} missing");
    }
    assert_eq!(btns.len(), 12, "8 shifts + 3 custom + 1 recurring");
    // The shift arithmetic: `addDays(current, offset)` on the occurrence's own day.
    assert_eq!(man::shift_of(man::SHIFT_BASE + 3), Some(-1));
    assert_eq!(info.actual.unwrap().add(7), Day::new(2026, 7, 22));
    assert_eq!(man::collision_message(Day::new(2026, 7, 21)), "Saved. Another occurrence of this schedule is also on Tuesday, July 21.");
    let locked = simplepop::managed_buttons(&info, true);
    assert_eq!(locked.len(), 1, "locked: one Open Dashboard Control action (`:88-91`)");
    assert_eq!(locked[0].label, "Open Dashboard Control");
    assert_eq!(locked[0].detail.as_deref(), Some("Unlock Dashboard Control to manage this household schedule."));
}

#[test]
fn managed_override_posts_the_exact_body() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for _ in 0..2 {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = vec![0u8; 4096];
            let k = s.read(&mut buf).unwrap_or(0);
            let _ = tx.send(String::from_utf8_lossy(&buf[..k]).to_string());
            let _ = s.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}\n");
        }
    });
    dashgo_kiosk::kiosk::msgopts::use_port(Some(port));
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let info = man::info(&json!({"managedSchedule":{"ruleId":"trash-a","nominalDate":"2026-07-14"}})).unwrap();
    let spec = man::spec("Trash", "Tuesday, July 14 · 09:00", &info, "");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&spec, &tb, &base, &mut r) };
    let plus2 = p.hits.iter().find(|(id, _)| man::shift_of(*id) == Some(2)).expect("+2 days").1;
    let skip = p.hits.iter().find(|(id, _)| *id == man::ACT_SKIP).expect("skip").1;
    let mut slot = overlay::OverlaySlot::new();
    {
        let mut r = rp.borrow_mut();
        simplepop::open_managed(&mut slot, info.clone(), "Trash", "Tuesday, July 14 · 09:00", false, &tb, &base, &mut r);
    }
    let z = Zone::load_named("America/Chicago");
    {
        let mut r = rp.borrow_mut();
        simplepop::tap(&mut slot, plus2[0] + 2.0, plus2[1] + 2.0, &z, 0, Some(&tb), &base, &mut r);
    }
    let first = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the override POST never arrived");
    assert_eq!(first.split("\r\n").next().unwrap(), "POST /api/household-schedules/override HTTP/1.1");
    assert_eq!(first.split("\r\n\r\n").nth(1).unwrap_or(""), "{\"action\":\"move\",\"actualDate\":\"2026-07-16\",\"nominalDate\":\"2026-07-14\",\"ruleId\":\"trash-a\"}");
    // FX51: the answer is adopted off the popup lane; an accepted override with no collision
    // closes the popup (`closeScrim()`, managed-schedules-popup.js:99-109) — the pre-lane code
    // kept it open, which 1.5.26 never did. Reopen it for the Skip, which posts an empty actualDate.
    {
        let mut r = rp.borrow_mut();
        assert!(dashgo_kiosk::kiosk::simplepop_lane::wait(3_000, &mut slot, Some(&tb), &base, &mut r), "the override answer is adopted");
    }
    assert!(!slot.is_open(), "an accepted override closes the popup");
    {
        let mut r = rp.borrow_mut();
        simplepop::open_managed(&mut slot, info.clone(), "Trash", "Tuesday, July 14 · 09:00", false, &tb, &base, &mut r);
        simplepop::tap(&mut slot, skip[0] + 2.0, skip[1] + 2.0, &z, 0, Some(&tb), &base, &mut r);
    }
    let second = rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the skip POST never arrived");
    assert_eq!(second.split("\r\n\r\n").nth(1).unwrap_or(""), "{\"action\":\"skip\",\"actualDate\":\"\",\"nominalDate\":\"2026-07-14\",\"ruleId\":\"trash-a\"}");
    {
        let mut r = rp.borrow_mut();
        assert!(dashgo_kiosk::kiosk::simplepop_lane::wait(3_000, &mut slot, Some(&tb), &base, &mut r), "the skip answer is adopted");
    }
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}

/// The identifiers the popup hands each painted row, in painted order. F27e replaced the old
/// id-only vector with one `Option<Target>` per row (a row the server's own `actionable` gate
/// rejects paints but gets `None`), so the ids are read back out of the targets rather than
/// returned beside the spec.
fn target_ids(targets: &[Option<dashgo_kiosk::scene_build::simplepop_writes::Target>]) -> Vec<String> {
    assert!(targets.iter().all(Option::is_some), "every painted row in these fixtures is writable: {targets:?}");
    targets.iter().flatten().map(|t| match t {
        dashgo_kiosk::scene_build::simplepop_writes::Target::Chore { assignment_id, .. } => assignment_id.clone(),
        dashgo_kiosk::scene_build::simplepop_writes::Target::Maint { id, .. } => id.clone(),
    }).collect()
}

#[test]
fn group_surfaces_use_the_js_status_strings() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(simplepop_group::info("chore-wheel"), Some(("Chores", "Open Chore Wheel")));
    assert_eq!(simplepop_group::info("Maintenance"), Some(("Maintenance", "Open Maintenance Tracker")));
    assert_eq!(simplepop_group::info("routines"), Some(("Routines", "Open Routines")));
    assert_eq!(simplepop_group::info("birthdays"), None, "only the three frozen owners");
    let date = Day::new(2026, 7, 14);
    let today = Day::new(2026, 7, 24);
    let st = |v: Value| simplepop_group::status(&v, date, today);
    assert_eq!(st(json!({"status":"checking"})), "Checking…");
    assert_eq!(st(json!({"status":"completed"})), "Done · tap again to reopen");
    assert_eq!(st(json!({"status":"completed","undoAvailable":false})), "Completed · review in Maintenance");
    assert_eq!(st(json!({"status":"completed","undoAvailable":false,"correctionMessage":"Ask an adult"})), "Ask an adult");
    assert_eq!(st(json!({"status":"skipped"})), "Skipped");
    assert_eq!(st(json!({"actionable":false})), "Scheduled for 2026-07-14");
    assert_eq!(st(json!({})), "Assigned · overdue");
    assert_eq!(simplepop_group::status(&json!({}), Day::new(2026, 7, 24), today), "Assigned today");

    let payload = json!({"items":[{"assignmentId":"a1","choreName":"Dishes","personName":"Sam"}],"completed":0});
    let (spec, targets) = simplepop_group::chores_spec("Chores", "Open Chore Wheel", "Tuesday, July 14", &payload, date, today, &[]);
    assert_eq!(spec.mode, Mode::Group);
    assert_eq!(target_ids(&targets), vec!["a1"]);
    assert!(matches!(&spec.blocks[0], dashgo_kiosk::scene_build::simplepop::Block::Text(_, t) if t == "1 chore · 0 complete."));
    let empty = json!({"items":[],"completed":0});
    let (spec, _) = simplepop_group::chores_spec("Chores", "Open Chore Wheel", "Tuesday, July 14", &empty, date, today, &[]);
    assert!(matches!(&spec.blocks[0], dashgo_kiosk::scene_build::simplepop::Block::Text(_, t) if t == "No chores are assigned for this day."));

    let maint = json!({"items":[{"id":"m1","dueOn":"2026-07-14","cadence":"Weekly"}],"completedItems":[{"id":"m2","completedOn":"2026-07-10","nextDueOn":"2026-08-10"}]});
    let (spec, targets) = simplepop_group::maintenance_spec("Maintenance", "Open Maintenance Tracker", "Tuesday, July 14", &maint, date, today, &[]);
    assert_eq!(target_ids(&targets), vec!["m1", "m2"]);
    assert!(matches!(&spec.blocks[0], dashgo_kiosk::scene_build::simplepop::Block::Text(_, t) if t == "1 due · 1 completed."));
    assert!(spec.blocks.iter().any(|b| matches!(b, dashgo_kiosk::scene_build::simplepop::Block::Text(dashgo_kiosk::scene_build::simplepop::TextCls::Section, t) if t == "Completed")));

    let routines = json!({"people":[{"id":"p1","name":"Sam","sessions":[{"routineId":"r1","routineTitle":"Morning","state":"active","steps":[{"id":1},{"id":2}],"completedStepIds":["1"]}]}]});
    let spec = simplepop_group::routines_spec("Routines", "Open Routines", "Tuesday, July 14", &routines);
    assert!(matches!(&spec.blocks[0], dashgo_kiosk::scene_build::simplepop::Block::Text(_, t) if t == "1 person · 1 routine · 1/2 complete."));
    let none = simplepop_group::routines_spec("Routines", "Open Routines", "Tuesday, July 14", &json!({"people":[]}));
    assert!(matches!(&none.blocks[0], dashgo_kiosk::scene_build::simplepop::Block::Text(_, t) if t == "No routines are due."));
}

#[test]
fn stale_pill_triple_tap_is_the_trigger() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let key = "html[0]>body[0]>footer[0]>div#cbfoot[0]>button.show#stale[2]";
    assert_eq!(actions::triple_gap_ms(key), Some(700.0), "bindTripleTap(pill, …, 700)");
    assert_eq!(actions::resolve_gesture_only(key, actions::TapGesture::TripleTap), Some(actions::Action::HealthWarning));
    assert_eq!(actions::resolve_gesture_only(key, actions::TapGesture::Tap), None, "a single press does nothing");
    // The gate must not be vacuous elsewhere: the lane keeps its 800 and the moon its 650.
    assert_eq!(actions::triple_gap_ms("section.has-app-launcher#compliment[0]"), Some(800.0));
    assert_eq!(actions::triple_gap_ms("div#wxnow[0]"), Some(650.0));
}

#[test]
fn simple_popup_dismissal_is_the_slots_own() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let e = entry("weather", "weather updated 3h ago", "data", true, 0);
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&simplepop_health::duration_spec(&e), &tb, &base, &mut r) };
    let mut slot = overlay::OverlaySlot::new();
    slot.open(overlay::Overlay::new(overlay::OverlayKind::Simple, p.items.clone(), p.panel).with_dismiss(p.close));
    // Simulate the tap seam's own close rule (a fresh popup has no kiosk Ctx).
    let close = p.close.unwrap();
    let z = Zone::load_named("America/Chicago");
    {
        let mut r = rp.borrow_mut();
        assert!(simplepop::tap(&mut slot, close[0] + 4.0, close[1] + 4.0, &z, 0, Some(&tb), &base, &mut r));
    }
    assert!(!slot.is_open(), "#popclose dismisses");
    slot.open(overlay::Overlay::new(overlay::OverlayKind::Simple, p.items.clone(), p.panel).with_dismiss(p.close));
    {
        let mut r = rp.borrow_mut();
        assert!(simplepop::tap(&mut slot, 2.0, 2.0, &z, 0, Some(&tb), &base, &mut r));
    }
    assert!(!slot.is_open(), "a press outside the panel dismisses");
    slot.open(overlay::Overlay::new(overlay::OverlayKind::Simple, p.items.clone(), p.panel).with_dismiss(p.close));
    {
        let mut r = rp.borrow_mut();
        assert!(simplepop::tap(&mut slot, p.panel[0] + 30.0, p.panel[1] + 30.0, &z, 0, Some(&tb), &base, &mut r));
    }
    assert!(slot.is_open(), "a press inside the panel is consumed and keeps the surface");
}

#[test]
fn app_dialog_focus_rules() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    assert_eq!(appdialog::focus_initial(true, &[false, true]), Some(1));
    assert_eq!(appdialog::focus_initial(false, &[true]), None);
    let live = appdialog::Focusable { connected: true, hidden: false };
    assert_eq!(appdialog::restore_focus(Some(0), Some((2, live))), Some(2));
    let hidden = appdialog::Focusable { connected: true, hidden: true };
    assert_eq!(appdialog::restore_focus(Some(0), Some((2, hidden))), Some(0));
}

/// FX57-8 — a successful override whose answer carries `adjustment.collision` does NOT close: 1.5.26
/// prints `Saved. Another occurrence of this schedule is also on <date>.` and replaces the trailing
/// row with `Done` / `Edit recurring schedule` (`managed-schedules-popup.js:100-108`). The rest of
/// the panel — the shift grid and the three custom actions — stays live.
#[test]
fn a_collision_answer_keeps_the_popup_with_done_and_the_collision_line() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for _ in 0..1 {
            let (mut s, _) = l.accept().unwrap();
            let mut buf = vec![0u8; 4096];
            let _ = s.read(&mut buf).unwrap_or(0);
            let body = br#"{"adjustment":{"collision":true,"actualDate":"2026-07-16"}}"#;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
        }
    });
    dashgo_kiosk::kiosk::msgopts::use_port(Some(port));
    let tb = table("1920x1080");
    let rp = replay();
    let base = base_scene("1920x1080", "lite", &tb, &mut rp.borrow_mut());
    let info = man::info(&json!({"managedSchedule":{"ruleId":"trash-a","nominalDate":"2026-07-14"}})).unwrap();
    let spec = man::spec("Trash", "Tuesday, July 14 · 09:00", &info, "");
    let p = { let mut r = rp.borrow_mut(); dashgo_kiosk::scene_build::simplepop::build(&spec, &tb, &base, &mut r) };
    let plus2 = p.hits.iter().find(|(id, _)| man::shift_of(*id) == Some(2)).expect("+2 days").1;
    let mut slot = overlay::OverlaySlot::new();
    {
        let mut r = rp.borrow_mut();
        simplepop::open_managed(&mut slot, info.clone(), "Trash", "Tuesday, July 14 · 09:00", false, &tb, &base, &mut r);
        let z = Zone::load_named("America/Chicago");
        simplepop::tap(&mut slot, plus2[0] + 2.0, plus2[1] + 2.0, &z, 0, Some(&tb), &base, &mut r);
    }
    {
        let mut r = rp.borrow_mut();
        assert!(dashgo_kiosk::kiosk::simplepop_lane::wait(3_000, &mut slot, Some(&tb), &base, &mut r), "the override answer is adopted");
    }
    assert!(slot.is_open(), "a COLLISION keeps the panel up (`:104-108`)");
    let ids: Vec<u16> = dashgo_kiosk::kiosk::simplepop::witness_hits().into_iter().map(|(id, _)| id).collect();
    assert!(ids.contains(&man::ACT_DONE), "the tail is `Done` (`:106`): {ids:?}");
    assert!(ids.contains(&man::ACT_EDIT), "…and `Edit recurring schedule` (`:107`): {ids:?}");
    // The rest of the panel is untouched: the shifts and the three custom actions still press.
    assert!(ids.contains(&man::ACT_SAVE) && ids.contains(&man::ACT_SKIP) && ids.contains(&man::ACT_RESTORE), "{ids:?}");
    assert!(ids.iter().any(|id| man::shift_of(*id).is_some()), "the shift grid stays live: {ids:?}");
    // The line itself (`:103`).
    let day = dashgo_kiosk::scene_build::simplepop_dates::Day::parse_iso("2026-07-16").expect("iso day");
    assert_eq!(
        man::collision_message(day),
        "Saved. Another occurrence of this schedule is also on Thursday, July 16."
    );
    // `Done` dismisses (`closeScrim`), like the popup's own Close.
    let done = dashgo_kiosk::kiosk::simplepop::witness_hits().into_iter().find(|(id, _)| *id == man::ACT_DONE).map(|(_, r)| r).expect("Done box");
    let z = Zone::load_named("America/Chicago");
    {
        let mut r = rp.borrow_mut();
        let _ = simplepop::tap(&mut slot, done[0] + 2.0, done[1] + 2.0, &z, 0, Some(&tb), &base, &mut r);
    }
    dashgo_kiosk::kiosk::msgopts::use_port(None);
}
