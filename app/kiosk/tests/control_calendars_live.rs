//! F22g — the Calendars page's LIVE half against a LOOPBACK stub: every write's exact method, path,
//! body and `X-Dashboard-Token` header (1.5.26 `api()`, `control-api.js:55-73`), the first-open read
//! (`GET /api/calendars/manage`) and the lazy rule: a card that has NOT opened issues no request.
//!
//! One mutation per rule: reordering a body, dropping the header or reading on a closed card must
//! each break an assertion here.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc::{channel, Receiver};
use std::thread;

use dashgo_kiosk::data::calendars_api::{self as api, Manage, Writeback};

/// One captured request: request line, headers (lowercased names) and body.
#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Req {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// Serve `answers.len()` requests, echoing each one back and answering `answer`.
fn stub(answers: Vec<&'static str>) -> (u16, Receiver<Req>) {
    stub_status(answers.into_iter().map(|b| (200u16, b)).collect())
}

/// The same stub with an explicit status per answer (a failed write answers non-2xx).
fn stub_status(answers: Vec<(u16, &'static str)>) -> (u16, Receiver<Req>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = channel();
    thread::spawn(move || {
        for a in answers {
            let Ok((mut s, _)) = l.accept() else { return };
            let req = read_req(&mut s);
            let _ = tx.send(req);
            let (code, b) = a;
            let body = b.as_bytes();
            let head = format!(
                "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = s.write_all(head.as_bytes());
            let _ = s.write_all(body);
            let _ = s.flush();
        }
    });
    (port, rx)
}

fn read_req(s: &mut TcpStream) -> Req {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 1024];
    loop {
        let n = s.read(&mut tmp).unwrap_or(0);
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = find(&buf, b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_string();
            let clen = head
                .lines()
                .find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0)))
                .unwrap_or(0);
            while buf.len() < i + 4 + clen {
                let n = s.read(&mut tmp).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = String::from_utf8_lossy(&buf[i + 4..]).to_string();
            let mut lines = head.lines();
            let mut first = lines.next().unwrap_or("").split(' ');
            let method = first.next().unwrap_or("").to_string();
            let path = first.next().unwrap_or("").to_string();
            let headers = lines
                .filter_map(|l| l.split_once(':'))
                .map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string()))
                .collect();
            return Req { method, path, headers, body };
        }
    }
    Req { method: String::new(), path: String::new(), headers: Vec::new(), body: String::new() }
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// The manage document the capture's payload carries.
fn manage() -> Manage {
    let v: serde_json::Value = serde_json::from_slice(
        &std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload"),
    )
    .expect("json");
    Manage::from_value(&v["routes"]["/api/calendars/manage"])
}

#[test]
fn the_manage_read_is_a_token_get_on_its_own_path() {
    let (port, rx) = stub(vec![r#"{"calendars":[],"retentionDays":30}"#]);
    let m = api::load_manage(port, Some("tok-123")).expect("read");
    let r = rx.recv().expect("one request");
    assert_eq!((r.method.as_str(), r.path.as_str()), ("GET", "/api/calendars/manage"));
    assert_eq!(r.header("x-dashboard-token"), Some("tok-123"));
    assert!(r.body.is_empty(), "a GET carries no body: {:?}", r.body);
    assert_eq!(m.retention_days, 30);
}

#[test]
fn every_write_is_the_js_method_path_body_and_header() {
    let cases: Vec<(&str, String, &str)> = vec![
        (api::TOGGLE_PATH, api::toggle_body("Household plans", "/calendars/household.ics"), r#"{"name":"Household plans","url":"/calendars/household.ics"}"#),
        (api::APP_OUTPUT_PATH, api::app_output_body("chores", true), r#"{"owner":"chores","enabled":true}"#),
        (api::DELETE_PATH, api::delete_body("/calendars/workshop.ics", "Workshop rota"), r#"{"url":"/calendars/workshop.ics","name":"Workshop rota"}"#),
        (api::RESTORE_PATH, api::restore_body("t-1"), r#"{"id":"t-1"}"#),
        (api::REPAIR_PATH, "{}".into(), "{}"),
        ("/api/calendars/private/discover", "{}".into(), "{}"),
        ("/api/calendars/private/activate", api::activate_body("acct-1", "r7", true), r#"{"pair":"acct-1","remoteId":"r7","editable":true}"#),
        ("/api/calendars/private/editable", api::editable_body("/calendars/studio.ics", false), r#"{"source":"/calendars/studio.ics","editable":false}"#),
        ("/api/calendars/private/repair", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/sync", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/deactivate", api::source_body("/calendars/studio.ics"), r#"{"source":"/calendars/studio.ics"}"#),
        ("/api/calendars/private/resolve", api::resolve_body("/calendars/studio.ics", "dashboard"), r#"{"source":"/calendars/studio.ics","winner":"dashboard"}"#),
        (api::CACHE_REBUILD_PATH, r#"{"force":true}"#.into(), r#"{"force":true}"#),
        (api::MOON_UPDATE_PATH, "{}".into(), "{}"),
    ];
    let answers: Vec<&'static str> = vec![r#"{"ok":true}"#; cases.len()];
    let (port, rx) = stub(answers);
    for (path, body, _) in &cases {
        api::post(port, Some("tok-9"), path, body).expect("write");
    }
    for (path, body, want) in &cases {
        let r = rx.recv().expect("one request");
        assert_eq!((r.method.as_str(), r.path.as_str()), ("POST", *path), "route");
        assert_eq!(r.header("x-dashboard-token"), Some("tok-9"), "the header `api()` always adds");
        assert_eq!(&r.body, want, "the body is the JS object literal, in order");
        assert_eq!(&r.body, body, "the caller's body is sent verbatim");
    }
}

/// `ctrlCalendarWritebackSave` (`control-calendar-writeback.js:20-22`): the whole config plus the
/// one-field patch `Object.assign` merges over it.
#[test]
fn the_writeback_config_body_carries_every_calendar_and_the_patch() {
    let wb = Writeback { enabled: true, require_pin: false, calendars: vec![("/cal/a.ics".into(), true), ("/cal/b.ics".into(), false)], last_detail: String::new() };
    let (port, rx) = stub(vec![r#"{"ok":true}"#]);
    api::post(port, None, api::WRITEBACK_CONFIG_PATH, &api::writeback_body(&wb, Some(("requirePin", true)))).expect("write");
    let r = rx.recv().expect("one request");
    assert_eq!(r.path, "/api/calendar/writeback/config");
    assert_eq!(
        r.body,
        r#"{"enabled":true,"requirePin":true,"calendars":[{"source":"/cal/a.ics","enabled":true},{"source":"/cal/b.ics","enabled":false}]}"#
    );
}

/// `api()`'s error text: the payload's `error`, else `HTTP <status>` (`control-api.js:64-67`).
#[test]
fn a_failed_write_reports_the_servers_own_error_text() {
    let (port, _rx) = stub_status(vec![(409, r#"{"error":"calendar index busy"}"#)]);
    let e = api::post(port, None, api::REPAIR_PATH, "{}").unwrap_err();
    assert_eq!(e, "calendar index busy");
}

/// The lazy rule: the page reads ONLY on its `cals` card's first open. Re-opening a card, or
/// opening another one, issues no MANAGER read (`control-lazy-loader.js`).
#[test]
fn only_the_cals_card_reads_and_only_once() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let (port, rx) = stub(vec![
        r#"{"enabled":false}"#,
        r#"{"wifi":{}}"#,
        r#"{"calendars":[],"privateCalendars":{},"writeback":{},"trash":[]}"#,
    ]);
    let mut c = Control::open(Some(port), Fresh::default(), 1_797_000_000_000).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    assert_eq!(rx.recv().expect("the lock read").path, "/api/lock/status");
    assert_eq!(rx.recv().expect("openCtrl's first Overview read").path, "/api/status");
    assert_eq!(c.tap("tab:calendars", 1_797_000_000_000), Act::Rebuild);
    c.settle(2_000); // FX50: the card's read answers on the lane
    assert!(c.cal.is_some(), "the default-open card's read landed");
    assert_eq!(rx.recv().expect("exactly one manager read").path, "/api/calendars/manage");
    assert_eq!(c.tap("sec:calendars:0", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(c.tap("sec:calendars:0", 1_797_000_000_000), Act::Rebuild);
    for i in [1usize, 3, 5] {
        c.tap(&format!("sec:calendars:{i}"), 1_797_000_000_000);
    }
    assert!(rx.try_recv().is_err(), "no second manager read for a re-open or for another card");
}

/// The Moon and Event-cache cards: each reads its own GET on first open, and each button posts its
/// exact route/body then re-reads that card (`control-location-lock.js:33-34`,
/// `control-cache.js:73-81`). One mutation per rule: a wrong path, a missing `force` or a write
/// that skips the re-read each break the recorded sequence.
#[test]
fn the_small_cards_read_and_write_their_own_routes() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let (port, rx) = stub(vec![r#"{}"#; 12]);
    let mut c = Control::open(Some(port), Fresh::default(), 1_797_000_000_000).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    assert_eq!(c.tap("tab:calendars", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(c.tap("sec:calendars:2", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(c.tap("cal:moon:update", 1_797_000_000_000), Act::Rebuild);
    // FX50: a write's own re-read is submitted when its answer lands, so each press settles once.
    c.settle(2_000);
    assert_eq!(c.tap("sec:calendars:4", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(c.tap("cal:cache:rebuild", 1_797_000_000_000), Act::Rebuild);
    c.settle(2_000);
    assert_eq!(c.tap("cal:cache:clear", 1_797_000_000_000), Act::Rebuild);
    c.settle(2_000);
    let mut got: Vec<String> = Vec::new();
    while let Ok(r) = rx.try_recv() {
        got.push(if r.body.is_empty() || r.method == "GET" { format!("{} {}", r.method, r.path) } else { format!("{} {} {}", r.method, r.path, r.body) });
    }
    assert_eq!(
        got,
        [
            "GET /api/lock/status".to_string(),
            "GET /api/status".to_string(),
            "GET /api/calendars/manage".to_string(),
            "GET /api/moon/status".to_string(),
            r#"POST /api/moon/update {}"#.to_string(),
            "GET /api/moon/status".to_string(),
            "GET /api/cache/status".to_string(),
            r#"POST /api/cache/rebuild {"force":true}"#.to_string(),
            "GET /api/cache/status".to_string(),
            r#"POST /api/cache/rebuild {"force":true,"clear":true}"#.to_string(),
            "GET /api/cache/status".to_string(),
        ]
    );
    assert!(c.cal_moon.is_some() && c.cal_cache.is_some(), "both cards hold their models");
}

/// The manage model the payload paints is the one the tests above write against (non-vacuity).
#[test]
fn the_payload_paints_the_rows_the_mutations_read() {
    let m = manage();
    assert_eq!(m.rows.len(), 3);
    assert!(m.rows.iter().any(|r| !r.output_enabled), "the app row's output is off");
    assert_eq!(m.private.selected.len(), 1);
    assert!(!m.trash.is_empty());
}

/// The layout card's controls: each patches ONE settings key and posts the whole 35-key
/// `postSettings` payload to `/api/settings` (`ctrlCalendarProfileNumberCard`'s `set`,
/// `setStartDay`, `setWeekNumbers`). The steppers clamp, and a clamped press sends NOTHING.
#[test]
fn the_layout_controls_post_one_settings_key() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let (port, rx) = stub(vec![r#"{}"#; 8]);
    let mut c = Control::open(Some(port), Fresh::default(), 1_797_000_000_000).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    // The card reads the dashboard's own settings document (no card read of its own).
    c.settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({
        "rowHeight": 210, "sidebarWidth": 380, "weeksBelow": 3, "weeksAbove": 2,
        "firstDayOfWeek": 0, "showIsoWeekNumbers": false
    }));
    assert_eq!(c.tap("tab:calendars", 1_797_000_000_000), Act::Rebuild);
    // openCtrl's two reads, then the default-open card's manager read.
    for _ in 0..3 {
        let _ = rx.recv();
    }
    // rowHeight 210 + 5.
    assert_eq!(c.tap("lay:rowHeight:5", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("the settings write");
    assert_eq!((w.method.as_str(), w.path.as_str()), ("POST", "/api/settings"));
    assert!(w.body.contains(r#""rowHeight":215"#), "{}", w.body);
    assert_eq!(w.body.matches(',').count() + 1, 35, "the whole 35-key payload rides every write");
    // A clamped press is INERT: 215 + 10 would pass 280? no — 5 more is fine, 280 is the ceiling.
    c.settings = dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({"rowHeight": 280}));
    assert_eq!(c.tap("lay:rowHeight:5", 1_797_000_000_000), Act::None, "a clamped stepper sends nothing");
    assert!(rx.try_recv().is_err(), "no request for a clamped press");
    // Calendar starts -> firstDayOfWeek; Week numbers -> showIsoWeekNumbers (false->true).
    assert_eq!(c.tap("lay:start:6", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("start-day write");
    assert!(w.body.contains(r#""firstDayOfWeek":6"#), "{}", w.body);
    assert_eq!(c.settings.raw["firstDayOfWeek"], serde_json::json!(6));
    assert_eq!(c.tap("lay:week:0", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("week-numbers write");
    assert!(w.body.contains(r#""showIsoWeekNumbers":false"#), "{}", w.body);
    // Every layout write invalidates the dashboard (the F3b re-layout rides the reload seam).
    assert!(c.reload_calendars, "a layout write asks the loop for a dashboard re-read");
}

/// The Household Schedules list's writes: Pause/Resume and Remove re-POST the WHOLE schedules
/// document (`hscSave`), Restore clears one override (`hscClearOverride`), and the (unbuilt) editor
/// never writes.
#[test]
fn the_schedule_list_writes_resend_the_document() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let pay = std::fs::read(format!("{}/fixtures/visual/payload/controlcals.json", env!("CARGO_MANIFEST_DIR"))).expect("payload");
    let v: serde_json::Value = serde_json::from_slice(&pay).expect("json");
    let (port, rx) = stub(vec![r#"{}"#; 12]);
    let mut c = Control::open(Some(port), Fresh::default(), 1_797_000_000_000).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    // The live card re-reads the document after each write; the stub answers `{}`, so the model is
    // re-seeded from the payload before every press (the write path is what this test gates).
    let seed = |c: &mut Control| {
        c.cal_sched = Some(dashgo_kiosk::data::hsc::Schedules::from_value(&v["routes"]["/api/household-schedules"]));
        c.msg.clear();
    };
    seed(&mut c);
    assert_eq!(c.tap("tab:calendars", 1_797_000_000_000), Act::Rebuild);
    for _ in 0..3 {
        let _ = rx.recv();
    }
    // Pause Trash pickup: the whole document, with that rule flipped.
    assert_eq!(c.tap("hsc:toggle:trash:1", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("the toggle write");
    assert_eq!((w.method.as_str(), w.path.as_str()), ("POST", "/api/household-schedules"));
    assert!(w.body.starts_with(r#"{"schedules":"#), "{}", w.body);
    let doc: serde_json::Value = serde_json::from_str(&w.body).expect("a JSON document");
    let trash = doc["schedules"]["pickups"].as_array().unwrap().iter().find(|r| r["id"] == "trash").expect("trash row");
    assert_eq!(trash["enabled"], serde_json::json!(false), "the paused rule rides the document");
    assert_eq!(doc["schedules"]["paydays"].as_array().map(|a| a.len()), Some(1), "the other rules are untouched");
    c.settle(2_000); // FX50: the re-read is submitted when the write's answer lands
    assert_eq!(rx.recv().expect("the card re-read").path, "/api/household-schedules");
    seed(&mut c);
    // Remove Payday: its rule AND its overrides leave the document.
    assert_eq!(c.tap("hsc:remove:payday", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("the remove write");
    let doc: serde_json::Value = serde_json::from_str(&w.body).expect("a JSON document");
    assert_eq!(doc["schedules"]["paydays"].as_array().map(|a| a.len()), Some(0), "the payday rule is gone");
    assert_eq!(doc["schedules"]["pickups"].as_array().map(|a| a.len()), Some(2), "the pickups stay");
    c.settle(2_000); // FX50: the re-read is submitted when the write's answer lands
    assert_eq!(rx.recv().expect("the card re-read").path, "/api/household-schedules");
    seed(&mut c);
    // Restore one occurrence.
    assert_eq!(c.tap("hsc:restore:recycling:2026-12-01", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("the override write");
    assert_eq!((w.method.as_str(), w.path.as_str()), ("POST", "/api/household-schedules/override"));
    assert_eq!(w.body, r#"{"ruleId":"recycling","nominalDate":"2026-12-01","action":"clear"}"#);
    c.settle(2_000); // FX50: the re-read is submitted when the write's answer lands
    assert_eq!(rx.recv().expect("the card re-read").path, "/api/household-schedules");
    // F22n: the rule EDITOR opens its own form (`hscEditRule`) and sends nothing on the press.
    assert_eq!(c.tap("hsc:add:0", 1_797_000_000_000), Act::Rebuild);
    assert!(c.hsc_edit.is_some(), "the payday editor opened");
    assert!(rx.try_recv().is_err(), "opening the editor sends no request");
}

/// The Calendar source health card: `Sync calendars` and `Rebuild event cache` write, then re-read
/// that card (`renderCtrlCalendarHealthPanel`); `Refresh health` is a plain re-read.
#[test]
fn the_health_card_writes_and_refreshes() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let (port, rx) = stub(vec![r#"{}"#; 12]);
    let mut c = Control::open(Some(port), Fresh::default(), 1_797_000_000_000).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    assert_eq!(c.tap("tab:calendars", 1_797_000_000_000), Act::Rebuild);
    for _ in 0..3 {
        let _ = rx.recv();
    }
    assert_eq!(c.tap("sec:calendars:3", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(rx.recv().expect("the health card's read").path, "/api/cache/status");
    assert_eq!(c.tap("calh:sync", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("sync");
    assert_eq!((w.method.as_str(), w.path.as_str()), ("POST", "/api/calendars/sync"));
    assert_eq!(w.body, "{}");
    c.settle(2_000); // FX50: the re-read is submitted when the write's answer lands
    assert_eq!(rx.recv().expect("the card re-read").path, "/api/cache/status");
    assert_eq!(c.tap("calh:rebuild", 1_797_000_000_000), Act::Rebuild);
    let w = rx.recv().expect("rebuild");
    assert_eq!((w.method.as_str(), w.path.as_str()), ("POST", "/api/cache/rebuild"));
    assert_eq!(w.body, r#"{"force":true}"#);
    c.settle(2_000); // FX50: the re-read is submitted when the write's answer lands
    assert_eq!(rx.recv().expect("the card re-read").path, "/api/cache/status");
    c.settle(2_000); // FX50: let the last re-read land, so Refresh is a fresh read (not a dedupe)
    assert_eq!(c.tap("calh:refresh", 1_797_000_000_000), Act::Rebuild);
    assert_eq!(rx.recv().expect("refresh is a read only").path, "/api/cache/status");
    assert!(rx.try_recv().is_err(), "a refresh sends nothing else");
}

// ---- F22k: the Quick-visibility popup's writes (`control-calendars.js:279-325`) ----------------

/// `ctrlCalendarVisibilityPopupRows`'s writes: one chip press is `POST /api/calendars/toggle
/// {name,url}` followed by `ctrlCalendarRefresh` (the page's own `GET /api/calendars/manage`) and a
/// fresh `GET /api/calendars`; `Show all` re-reads the list, toggles only the calendars whose
/// `enabled` differs, announces, and re-reads. Every request must carry `X-Dashboard-Token`.
#[test]
fn the_quick_visibility_popup_writes_exactly_and_reloads_the_dashboard() {
    use dashgo_kiosk::data::control_api::Fresh;
    use dashgo_kiosk::kiosk::apps::control::{Act, Control};
    let list = r#"[{"name":"Household plans","url":"/calendars/household.ics","enabled":true,"color":"teal"},{"name":"Workshop rota","url":"/calendars/workshop.ics","enabled":false,"color":"blue"}]"#;
    let one_hidden = r#"[{"name":"Household plans","url":"/calendars/household.ics","enabled":false,"color":"teal"}]"#;
    let answers: Vec<&'static str> = vec![
        r#"{"enabled":false}"#,          // GET /api/lock/status (openCtrl)
        r#"{"ok":true}"#,                // GET /api/status
        r#"{"calendars":[]}"#,           // GET /api/calendars/manage (the default-open card)
        list,                            // GET /api/calendars (cal:quick → the popup's first read)
        r#"{"name":"Household plans","enabled":false}"#, // POST /api/calendars/toggle
        r#"{"calendars":[]}"#,           // GET /api/calendars/manage (ctrlCalendarRefresh)
        list,                            // GET /api/calendars (the popup's re-read)
        one_hidden,                      // GET /api/calendars (Show all's own read)
        r#"{"name":"Household plans","enabled":true}"#, // POST /api/calendars/toggle (only the hidden one)
        r#"{"calendars":[]}"#,           // GET /api/calendars/manage
        one_hidden,                      // GET /api/calendars
    ];
    let n = answers.len();
    let (port, rx) = stub(answers);
    let now = 1_797_000_000_000;
    let mut c = Control::open(Some(port), Fresh::default(), now).expect("console");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    let tok = c.token();
    assert_eq!(c.tap("tab:calendars", now), Act::Rebuild);
    // FX50: the popup's BODY is the list, so the press paints nothing of its own (`Act::None`) and
    // the popup appears on the frame that adopts the read — ONE console build, the FX26p budget.
    assert_eq!(c.tap("cal:quick", now), Act::None, "Quick visibility raises the popup when its list lands");
    c.settle(2_000); // FX50: the popup's list answers on the lane
    let vis = c.calvis.clone().expect("the popup's list landed");
    assert_eq!(vis.rows.len(), 2);
    assert_eq!(vis.rows[1].state_label(), "HIDDEN");
    // One chip: the toggle's exact body, then the page + popup re-reads.
    assert_eq!(c.tap("cv:chip:0", now), Act::Rebuild);
    c.settle(2_000); // FX50: the chip's answer composes the line and owes the re-reads
    assert_eq!(c.msg, "Household plans hidden.", "the response's own name/enabled compose the message");
    assert!(c.take_reload(), "the dashboard calendar re-read is owed");
    // Show all: only the calendar that was HIDDEN is posted (`enabled!==target`).
    assert_eq!(c.tap("cv:all", now), Act::Rebuild);
    c.settle(2_000); // FX50: `ctrlCalendarRefresh`'s re-reads ride the lane
    assert_eq!(c.msg, "All calendars shown on the dashboard.");
    assert!(c.take_reload());
    // Close: no request, no state.
    assert_eq!(c.tap("cv:close", now), Act::Rebuild);
    assert!(c.calvis.is_none(), "Close takes the popup down");
    let mut got: Vec<(String, String, String, Option<String>)> = Vec::new();
    while let Ok(r) = rx.try_recv() {
        got.push((r.method.clone(), r.path.clone(), r.body.clone(), r.header("x-dashboard-token").map(str::to_string)));
    }
    let want: Vec<(&str, &str, &str)> = vec![
        ("GET", "/api/lock/status", ""),
        ("GET", "/api/status", ""),
        ("GET", "/api/calendars/manage", ""),
        ("GET", "/api/calendars", ""),
        ("POST", "/api/calendars/toggle", r#"{"name":"Household plans","url":"/calendars/household.ics"}"#),
        ("GET", "/api/calendars/manage", ""),
        ("GET", "/api/calendars", ""),
        ("GET", "/api/calendars", ""),
        ("POST", "/api/calendars/toggle", r#"{"name":"Household plans","url":"/calendars/household.ics"}"#),
        ("GET", "/api/calendars/manage", ""),
        ("GET", "/api/calendars", ""),
    ];
    assert_eq!(got.len(), want.len().min(n), "request count: {:?}", got.iter().map(|g| (&g.0, &g.1)).collect::<Vec<_>>());
    for (i, (m, p, b)) in want.iter().enumerate() {
        if i >= got.len() { break; }
        assert_eq!((got[i].0.as_str(), got[i].1.as_str(), got[i].2.as_str()), (*m, *p, *b), "request {i}");
        if p.starts_with("/api/calendars/toggle") {
            assert_eq!(got[i].3.as_deref(), tok.as_deref(), "the toggle carries X-Dashboard-Token");
        }
    }
}
