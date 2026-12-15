//! F22d — the Display page's three card bodies end to end: 1.5.26's settings write path
//! (`data::settings_post`), the lazy read that only runs when a card opens
//! (`control-lazy-loader.js`), and the exact bytes + header each Display control puts on the wire.
//!
//! The stub is a LOOPBACK control server (same shape as `tests/control_live.rs`): every request is
//! recorded with its method, path, body and headers, so the gate asserts the bytes, not a return
//! value. Mutations that must bite: a body missing the token header, a body that drops the keys
//! `postSettings` always sends, and a lazy body that renders before its card opens.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::data::settings_post;
use dashgo_kiosk::kiosk::apps::control::Control;
use serde_json::{json, Map};

const NOW: i64 = 1_797_000_000_000;

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
    token: String,
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    /// `lock_enabled` answers `/api/lock/status`; `settings_reply` is the status+body of
    /// `POST /api/settings`.
    fn start(lock_enabled: bool, settings_reply: (u16, &'static str)) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r, s) = (reqs.clone(), stop.clone());
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let head = text.split("\r\n\r\n").next().unwrap_or("").to_string();
                let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
                let mut lines = head.lines();
                let mut first = lines.next().unwrap_or("").split_whitespace();
                let method = first.next().unwrap_or("").to_string();
                let path = first.next().unwrap_or("").to_string();
                let mut token = String::new();
                for l in lines {
                    if let Some(v) = l.to_ascii_lowercase().strip_prefix("x-dashboard-token:") {
                        token = v.trim().to_string();
                    }
                }
                r.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), body, token });
                let reply = if path.starts_with("/api/settings") {
                    format!("HTTP/1.1 {} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", settings_reply.0, settings_reply.1.len(), settings_reply.1)
                } else {
                    let payload = match path.as_str() {
                        "/api/lock/status" => json!({"enabled": lock_enabled, "available": true, "timeout": "session", "timeoutLabel": "Until idle", "lockoutRemaining": 0, "options": []}),
                        "/api/status" => json!({"wifi": {"ssid": "SampleNet", "signal": 71, "ip": "10.0.0.9"}, "profile": "balanced"}),
                        "/api/themes" => json!({"current": "basic", "base": "basic", "seasonal": false, "themes": ["basic", "paper"]}),
                        "/config/settings.json" => json!({"showSeconds": false, "weatherIconStyle": "soft", "rowHeight": 245}),
                        _ => json!({}),
                    };
                    format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", payload.to_string().len(), payload)
                };
                let _ = c.write_all(reply.as_bytes());
            }
        });
        Stub { port, reqs, stop }
    }

    fn take(&self) -> Vec<Req> {
        std::mem::take(&mut *self.reqs.lock().unwrap())
    }
}

impl Drop for Stub {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(("127.0.0.1", self.port));
    }
}

// ---- 1. the body ---------------------------------------------------------------------------

/// The 35 keys `postSettings` always sends, in the JS object's insertion order
/// (`settings-runtime.js:320-353`) — `JSON.stringify` preserves it.
const KEYS: [&str; 35] = [
    "clock24", "weatherDetailMode", "alertsMutedUntil", "alertsDocked", "alertsDockedRank",
    "nightDimEnabled", "showSeconds", "showInteractiveMaps", "mapImageStyle", "fontPreset",
    "weatherIconStyle", "seasonalDecor", "calendarTextWeight", "calendarTextSize", "calendarTextFont",
    "clockTextSize", "clockTextWeight", "clockTextFont", "weatherTextSize", "weatherTextWeight",
    "weatherTextFont", "messageTextSize", "messageTextWeight", "messageTextFont",
    "showIsoWeekNumbers", "tempUnit", "rowHeight", "sidebarWidth", "weeksAbove", "weeksBelow",
    "firstDayOfWeek", "displaySleepEnabled", "displaySleepOff", "displaySleepOn", "allowPrivateWxApi",
];

/// The keys in the string's OWN order (a `serde_json::Map` would sort them away).
fn key_order(body: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let b = body.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        match b[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b'"' if depth == 1 => {
                let start = i + 1;
                let mut j = start;
                while j < b.len() && b[j] != b'"' {
                    j += 1;
                }
                // A key is a string immediately followed by `:`.
                if j + 1 < b.len() && b[j + 1] == b':' {
                    out.push(body[start..j].to_string());
                }
                i = j;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

#[test]
fn the_settings_body_is_the_exact_postsettings_payload() {
    let s = Settings::default();
    let body = settings_post::body(&Map::new(), &s);
    assert_eq!(key_order(&body), KEYS, "key order must be JSON.stringify's");
    // The exact bytes for the shipped defaults: 35 keys, `nightDimEnabled` resolved as
    // `!== false` (ON), and the typography rows resolved through the numeric tables.
    assert_eq!(
        body,
        concat!(
            r#"{"clock24":true,"weatherDetailMode":"expanded","alertsMutedUntil":0,"alertsDocked":false,"alertsDockedRank":0,"#,
            r#""nightDimEnabled":true,"showSeconds":true,"showInteractiveMaps":false,"mapImageStyle":"standard","fontPreset":"default","#,
            r#""weatherIconStyle":"soft","seasonalDecor":"off","calendarTextWeight":700,"calendarTextSize":0,"calendarTextFont":"default","#,
            r#""clockTextSize":0,"clockTextWeight":600,"clockTextFont":"default","weatherTextSize":0,"weatherTextWeight":600,"#,
            r#""weatherTextFont":"default","messageTextSize":0,"messageTextWeight":800,"messageTextFont":"default","#,
            r#""showIsoWeekNumbers":false,"tempUnit":"fahrenheit","rowHeight":210,"sidebarWidth":380,"weeksAbove":2,"#,
            r#""weeksBelow":10,"firstDayOfWeek":0,"displaySleepEnabled":false,"displaySleepOff":"22:30","#,
            r#""displaySleepOn":"06:00","allowPrivateWxApi":false}"#
        )
    );
}

#[test]
fn a_patch_folds_into_the_loaded_document_and_keeps_the_order() {
    // The Display cards' four write shapes (`control-visual-style.js:20,42`,
    // `control-dashboard-typography.js:46-47`, `control-display-weather.js:17-19`).
    let s = Settings::from_value(&json!({"rowHeight": 245, "weatherIconStyle": "soft", "calendarTextWeight": 700}));
    let mut patch = Map::new();
    patch.insert("weatherIconStyle".into(), json!("bold"));
    let b = settings_post::body(&patch, &s);
    assert!(b.contains(r#""weatherIconStyle":"bold""#), "{b}");
    assert!(b.contains(r#""rowHeight":245"#), "a loaded value survives a one-key patch: {b}");
    assert_eq!(key_order(&b), KEYS);

    let mut p2 = Map::new();
    p2.insert("calendarTextSize".into(), json!(-0.5));
    let b2 = settings_post::body(&p2, &s);
    assert!(b2.contains(r#""calendarTextSize":-0.5"#), "JS prints -0.5, not -0.500: {b2}");

    // `showSeconds` is a CONFIG boolean: the patch wins over the loaded value.
    let mut p3 = Map::new();
    p3.insert("showSeconds".into(), json!(true));
    let b3 = settings_post::body(&p3, &Settings::from_value(&json!({"showSeconds": false})));
    assert!(b3.contains(r#""showSeconds":true"#), "{b3}");

    // FX66-4: a key OUTSIDE the 35 now RIDES the body, appended after them (`wx:monitor`'s
    // `weatherAlerts`, `control-display-weather.js:44`); the fixed 35 keep the JS's own order and
    // bytes, and the route merges the body so nothing else is touched.
    let mut p4 = Map::new();
    p4.insert("weatherAlerts".into(), json!({"enabled": true}));
    let b4 = settings_post::body(&p4, &s);
    assert!(b4.ends_with(r#","weatherAlerts":{"enabled":true}}"#), "{b4}");
    let order = key_order(&b4);
    assert_eq!(&order[..35], KEYS, "the fixed 35 keep their order: {b4}");
    assert_eq!(order.len(), 36, "{b4}");
}

// ---- 2. the POST ---------------------------------------------------------------------------

#[test]
fn the_post_carries_the_token_and_reports_the_api_error_text() {
    let ok = Stub::start(false, (200, "{}"));
    settings_post::post(ok.port, Some("tok-9"), &Map::new(), &Settings::default()).expect("200 is Ok");
    let r = ok.take();
    let post = r.iter().find(|r| r.method == "POST").expect("a POST");
    assert_eq!(post.path, "/api/settings", "control-api.js:359/365");
    assert_eq!(post.token, "tok-9", "`X-Dashboard-Token` when held (`control-api.js:62`)");
    assert_eq!(post.body, settings_post::body(&Map::new(), &Settings::default()), "the recorded bytes are the body");

    // No token in hand -> no header at all (an unlocked console).
    let anon = Stub::start(false, (200, "{}"));
    settings_post::post(anon.port, None, &Map::new(), &Settings::default()).expect("200 is Ok");
    assert!(anon.take().iter().all(|r| r.token.is_empty()));

    // 401 `{"error":"locked"}` is a STATE, surfaced as api()'s message (`control-api.js:64-67`).
    let locked = Stub::start(false, (401, r#"{"error":"locked"}"#));
    assert_eq!(settings_post::post(locked.port, None, &Map::new(), &Settings::default()), Err("locked".into()));

    // Any other failure is `HTTP <status>` (the JS's own fallback text).
    let bad = Stub::start(false, (500, "{}"));
    assert_eq!(settings_post::post(bad.port, None, &Map::new(), &Settings::default()), Err("HTTP 500".into()));
}

// ---- 3. the lazy read + the Display writes --------------------------------------------------

#[test]
fn a_display_card_reads_only_when_it_opens_and_its_controls_write_the_full_body() {
    let stub = Stub::start(false, (200, "{}"));
    let mut c = Control::open(Some(stub.port), Fresh::default(), NOW).expect("a control session");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    let _ = stub.take();

    // Nothing is loaded while every card is closed (`data-lazy`).
    assert!(c.display.is_none(), "no lazy body before its card opens");
    assert!(stub.take().is_empty(), "a closed card issues no read");

    // Opening Visual style reads the settings document (`control-visual-style.js:13,35`).
    c.tap("sec:display:1", NOW);
    c.settle(2_000); // FX57: the card's read answers on the console's request lane
    let r = stub.take();
    assert_eq!(r.len(), 1, "one read: {r:?}");
    assert_eq!(r[0].path, "/config/settings.json");
    assert!(c.display.is_some(), "the card's model is loaded");

    // A choice writes the WHOLE payload, so the dashboard's own settings reload repaints with it
    // (the F3b settings-parity path).
    c.tap("vis:icon:bold", NOW);
    c.settle(2_000); // FX57: `postSettings` rides the lane
    let r = stub.take();
    let post = r.iter().find(|r| r.method == "POST").expect("the write");
    assert_eq!(post.path, "/api/settings");
    assert_eq!(key_order(&post.body), KEYS, "the full 35-key payload, not a diff");
    assert!(post.body.contains(r#""weatherIconStyle":"bold""#), "{}", post.body);
    assert!(post.body.contains(r#""rowHeight":245"#), "the loaded document's other keys survive");
    assert_eq!(c.settings.weather_icon_style(), "bold", "the console shows the new choice");

    // Closing the card takes the body out of the paint (an accordion of ONE).
    c.tap("sec:display:1", NOW);
    assert_eq!(c.display_open, None);
}

#[test]
fn the_theme_card_reads_the_catalogue_and_leaves_the_other_cards_alone() {
    let stub = Stub::start(false, (200, "{}"));
    let mut c = Control::open(Some(stub.port), Fresh::default(), NOW).expect("a control session");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    let _ = stub.take();
    c.tap("sec:display:0", NOW);
    c.settle(2_000);
    let r = stub.take();
    assert_eq!(r.len(), 1, "one read: {r:?}");
    assert_eq!(r[0].path, "/api/themes", "control-theme.js:4");
    let st = c.display.as_ref().expect("the catalogue");
    assert_eq!(st.current, "basic");
    assert_eq!(st.themes, vec!["basic".to_string(), "paper".to_string()]);
    assert!(!st.fonts_ready);
}
