//! F22e — the Display cards' LIVE loop: the exact write each press issues (method, path, header,
//! body bytes), the lazy read that only happens on a card's first open, and the two effects the
//! state machine owes the rest of the kiosk (the alert-bar preview and the retargeted display
//! modes).
//!
//! The stub is a loopback HTTP/1.1 server on `127.0.0.1:0` (the same literal-IPv4-only dial rule the
//! kiosk's own clients obey, `data/http.rs`), and every assertion is on the request the kiosk SENT —
//! never on the state machine's own claim that it sent one.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::data::settings_post;
use dashgo_kiosk::kiosk::apps::control::{Act, Control};
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::json;

/// One captured request.
#[derive(Clone, Debug, Default)]
struct Req {
    head: String,
    body: String,
}

impl Req {
    fn method_path(&self) -> String {
        self.head.lines().next().unwrap_or("").to_string()
    }
    fn header(&self, name: &str) -> Option<String> {
        self.head
            .lines()
            .find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    }
}

/// A stub server: answers every request with `ok` + a per-path JSON body, and records what arrived.
struct Stub {
    port: u16,
    seen: Arc<Mutex<Vec<Req>>>,
}

impl Stub {
    fn start(answers: Vec<(&'static str, serde_json::Value)>) -> Stub {
        let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let port = l.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        std::thread::spawn(move || {
            for stream in l.incoming() {
                let Ok(mut s) = stream else { continue };
                let mut buf = vec![0u8; 65536];
                let Ok(n) = s.read(&mut buf) else { continue };
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let (head, body) = match text.find("\r\n\r\n") {
                    Some(i) => (text[..i].to_string(), text[i + 4..].to_string()),
                    None => (text.clone(), String::new()),
                };
                let path = head.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
                let answer = answers.iter().find(|(p, _)| *p == path).map(|(_, v)| v.clone()).unwrap_or_else(|| json!({}));
                log.lock().unwrap().push(Req { head, body });
                let payload = answer.to_string();
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    payload.len(),
                    payload
                );
            }
        });
        Stub { port, seen }
    }

    fn take(&self) -> Vec<Req> {
        std::mem::take(&mut *self.seen.lock().unwrap())
    }
}

fn control(port: u16, now: i64) -> Control {
    let mut c = Control::open(Some(port), Fresh::default(), now).expect("a console over the stub");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    c
}

/// `GET /api/weather` / `GET /api/maps/status` are the CARD's own read: nothing is fetched while the
/// card is shut, and exactly one read lands when it opens (`control-display-weather.js:41`,
/// `control-cache.js:85`).
#[test]
fn a_card_reads_only_when_it_first_opens() {
    let stub = Stub::start(vec![("/api/status", json!({})), ("/api/weather", json!({"sourceHealth": []})), ("/api/maps/status", json!({"provider": {}}))]);
    let mut c = control(stub.port, 1_797_000_000_000);
    assert!(stub.take().iter().all(|r| !r.method_path().contains("weather")), "the weather card read eagerly");
    c.tap("sec:display:3", 1);
    c.settle(2_000); // FX57: the card's read answers on the console's request lane
    let seen = stub.take();
    assert_eq!(seen.iter().filter(|r| r.method_path() == "GET /api/weather HTTP/1.1").count(), 1, "{seen:?}");
    // Closing and re-opening the same card does not re-read (the body is kept, as 1.5.26 keeps it).
    c.tap("sec:display:3", 2);
    c.tap("sec:display:3", 3);
    assert!(stub.take().iter().all(|r| !r.method_path().contains("/api/weather")));
    c.tap("sec:display:4", 4);
    c.settle(2_000);
    assert_eq!(stub.take().iter().filter(|r| r.method_path() == "GET /api/maps/status HTTP/1.1").count(), 1);
}

/// `Night dim: on` → `postSettings()` (`control-navigation.js:54`): the FULL settings body, key order
/// included, POSTed to `/api/settings` with the console's token header.
#[test]
fn night_dim_posts_the_complete_settings_body_with_the_token() {
    let stub = Stub::start(vec![("/api/status", json!({})), ("/api/lock/status", json!({"enabled": true, "available": true, "timeout": "session", "options": []})), ("/api/lock/unlock", json!({"token": "tok-1", "timeout": "session"}))]);
    let mut c = control(stub.port, 1_797_000_000_000);
    c.pad.press(dashgo_kiosk::kiosk::pinpad::Key::Digit(1));
    c.pad.press(dashgo_kiosk::kiosk::pinpad::Key::Digit(2));
    c.pad.press(dashgo_kiosk::kiosk::pinpad::Key::Digit(3));
    c.pad.press(dashgo_kiosk::kiosk::pinpad::Key::Digit(4));
    c.submit_pin(2);
    c.settle(2_000); // FX50: the unlock answers on the lane; 1.5.26 paints nothing while it is out
    assert!(!c.locked, "the pad unlocked");
    stub.take();
    let mut patch = serde_json::Map::new();
    patch.insert("nightDimEnabled".into(), json!(false));
    let expect = settings_post::body(&patch, &Settings::default());
    c.tap("sec:display:5", 3);
    c.settle(2_000);
    c.tap("scr:night", 4);
    c.settle(2_000); // FX57: `postSettings` rides the lane; settle before reading the wire
    let seen = stub.take();
    let post = seen.iter().find(|r| r.method_path() == "POST /api/settings HTTP/1.1").expect("a settings write");
    assert_eq!(post.body, expect, "the body must be postSettings' own 35-field JSON");
    assert_eq!(post.header("x-dashboard-token").as_deref(), Some("tok-1"));
    assert_eq!(post.header("content-type").as_deref(), Some("application/json"));
}

/// The maps + display writes carry the JS's own bodies (`control-cache.js:74-82`,
/// `settings-display-sleep.js:53,73`).
#[test]
fn the_maps_and_display_writes_send_the_js_bodies() {
    let stub = Stub::start(vec![("/api/status", json!({})), ("/api/maps/status", json!({"provider": {}}))]);
    let mut c = control(stub.port, 1_797_000_000_000);
    c.tap("sec:display:4", 1);
    c.settle(2_000);
    stub.take();
    for (tag, path, body) in [
        ("map:cleanup", "/api/maps/cleanup", "{}"),
        ("map:clear-images", "/api/maps/clear", "{}"),
        ("map:clear-tiles", "/api/maps/clear", r#"{"clearTiles":true}"#),
        ("map:clear-all", "/api/maps/clear", r#"{"clearGeocodes":true,"clearProvider":true,"clearTiles":true}"#),
        ("scr:off", "/api/display/off", "{}"),
        ("scr:on", "/api/display/on", "{}"),
    ] {
        c.tap(tag, 2);
        c.settle(2_000);
        let seen = stub.take();
        let post = seen.iter().find(|r| r.method_path() == format!("POST {path} HTTP/1.1")).unwrap_or_else(|| panic!("{tag} did not POST {path}: {seen:?}"));
        assert_eq!(post.body, body, "{tag}");
    }
    // `Prewarm visible maps` (`:79`): the 14-day/90-day window, the profile's cap, eventMaps on.
    c.tap("sec:display:4", 3);
    c.settle(2_000);
    c.tap("map:prewarm", 4);
    c.settle(2_000);
    let seen = stub.take();
    let post = seen.iter().find(|r| r.method_path() == "POST /api/maps/prewarm HTTP/1.1").expect("prewarm");
    let v: serde_json::Value = serde_json::from_str(&post.body).expect("json");
    let start = v["windowStart"].as_i64().unwrap();
    let end = v["windowEnd"].as_i64().unwrap();
    assert_eq!((end - start) / 86_400_000, 104, "14 days back + 90 forward");
    assert_eq!(v["eventMaps"], json!(true));
    assert!(v["limit"].as_u64().unwrap() >= 12);
}

/// The inline time editor (`control-navigation.js:64-76`): a bad value is REFUSED with the JS's own
/// message and no write, a good one posts `{displaySleepOff:"HH:MM"}` and closes.
#[test]
fn the_inline_time_editor_refuses_a_bad_value_and_posts_a_good_one() {
    let stub = Stub::start(vec![("/api/status", json!({}))]);
    let mut c = control(stub.port, 1_797_000_000_000);
    c.tap("sec:display:5", 1);
    c.settle(2_000);
    c.tap("scr:off-time", 2);
    assert_eq!(c.time_edit.as_deref(), Some("displaySleepOff"));
    assert_eq!(c.time_value, "22:30");
    c.time_value = "25:99".into();
    c.tap("scr:save", 3);
    assert_eq!(c.msg, "Use HH:MM, e.g. 22:30");
    assert!(stub.take().iter().all(|r| !r.method_path().starts_with("POST /api/settings")));
    c.time_value = "23:15".into();
    c.tap("scr:save", 4);
    c.settle(2_000);
    let seen = stub.take();
    let post = seen.iter().find(|r| r.method_path() == "POST /api/settings HTTP/1.1").expect("a settings write");
    assert!(post.body.contains(r#""displaySleepOff":"23:15""#), "{}", post.body);
    assert!(c.time_edit.is_none());
}

/// `Preview alert` (`settings-alerts.js:130-140`): the console CLOSES and hands the caller a 15-minute
/// preview alert, which the alert bar paints even while alerts are muted (`display_mode`'s
/// `has_preview` bypass).
#[test]
fn preview_alert_closes_the_console_and_raises_the_bar() {
    use dashgo_kiosk::data::alerts::Alert;
    use dashgo_kiosk::scene_build::alertbar::{display_mode, AlertDisplay, Mode};
    let stub = Stub::start(vec![("/api/status", json!({}))]);
    let mut c = control(stub.port, 1_797_000_000_000);
    c.tap("sec:display:3", 1);
    assert_eq!(c.tap("wx:preview", 1_797_000_000_000), Act::Close);
    let until = c.preview.expect("the caller owes the alert bar a preview");
    assert_eq!(until - 1_797_000_000_000, 15_000);
    // The bar paints it even when the mute window covers `now`.
    let a = Alert { event: "Test Alert — Preview".into(), severity: "extreme".into(), ends_ms: Some(until), ..Alert::default() };
    let muted = AlertDisplay { docked: true, docked_rank: 4, muted_until_ms: until + 1 };
    assert_eq!(display_mode(&[a], &muted, true, 1_797_000_000_000), Mode::Bar);
}

/// A night-dim change reaches the live display modes: the accepted payload retargets `Modes`, and the
/// pinned night hour then resolves NO dim overlay (the switch is off).
#[test]
fn a_night_dim_change_retargets_the_display_modes() {
    use dashgo_kiosk::kiosk::display_modes::Modes;
    use dashgo_kiosk::time::tz::Zone;
    let zone = Zone::utc();
    // The shipped window is 23:00-04:00 (`display-health.js:137`), so pin 01:00 UTC.
    let at = 1_798_000_000_000 - 3 * 3_600_000;
    let night = zone.local(at).hour as f64; // pinned instant, dim decision from it
    let on = Settings::default();
    let mut off = Settings::default();
    off.raw["nightDimEnabled"] = json!(false);
    let mut modes = Modes::from_settings(&on, &zone.local(at));
    let before = modes.dim();
    modes.retarget(&off);
    // `retarget` swaps the resolved settings; the overlay takes them on the next minute tick
    // (`display_modes::Modes::retarget` — the JS re-runs both passes on the minute, `boot.js:122`).
    assert!(modes.clock(&zone.local(at + 60_000)), "the tick must see the retarget");
    let after = Modes::from_settings(&off, &zone.local(at)).dim();
    assert_eq!(modes.dim(), after);
    // Non-vacuity: the two settings resolve differently at the pinned hour.
    assert_ne!(before, after, "night dim must differ with the switch off at hour {night}");
}

fn _fonts() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}
