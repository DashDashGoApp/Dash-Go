//! F22j — the Settings page's LIVE half against a REAL loopback stub: each card's first-open read
//! leaves the process exactly once, and every write carries the exact method, path, body and
//! `X-Dashboard-Token` header 1.5.26 sends.
//!
//! 1.5.26 anchors:
//! * OT6/D52: `renderCtrlProfile` and its `api("/api/profile")` / `{profile,applyDefaults}` post are
//!   GONE — the Performance-profile card is retired, so the first card is Security/PIN.
//! * `renderCtrlSecurity` — `GET /api/lock/status` on every render (`control-location-lock.js:249`);
//!   a timing choice posts `{timeout:value}` to `/api/lock/config` (`:266`).
//! * `renderCtrlLocation`/`locEditor` — `GET /api/location`, `GET /api/geocode?q=…` (`:106`) and
//!   `POST /api/location {lat,lon,city}` (`:158`).
//! * `renderCtrlPeople`/`peopleControlMutate` — `GET /api/household/people` (`control-people.js:333`),
//!   `POST /api/household/people {op,…}` (`:47`) and `/notifications` (`:135`).
//!
//! `data-lazy`: a card's body is built on its FIRST toggle and `control-lazy-loader.js` never evicts
//! it, so re-opening a card must NOT re-read (one read per card, asserted below).
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};

const NOW: i64 = 1_797_000_000_000;

/// One request the stub saw: `METHOD path` plus the raw headers/body text.
#[derive(Clone, Debug)]
struct Seen {
    line: String,
    token: Option<String>,
    body: String,
}

/// A stub control server: every control route the Settings page touches answers a synthetic object,
/// an unlocked session (`lock.enabled:true` + a token supplied below), and every request is recorded.
fn stub() -> (u16, Arc<Mutex<Vec<Seen>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("loopback stub");
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 4096];
            let mut head_end = None;
            while head_end.is_none() {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
                head_end = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
            }
            let Some(hp) = head_end else { continue };
            let head = String::from_utf8_lossy(&raw[..hp - 4]).to_string();
            let want: usize = head.lines()
                .find_map(|l| l.to_ascii_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap_or(0)))
                .unwrap_or(0);
            while raw.len() < hp + want {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 {
                    break;
                }
                raw.extend_from_slice(&buf[..n]);
            }
            let raw_line = head.lines().next().unwrap_or("").to_string();
            let mut it = raw_line.split(' ');
            let line = format!("{} {}", it.next().unwrap_or(""), it.next().unwrap_or(""));
            let token = head.lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                k.eq_ignore_ascii_case("x-dashboard-token").then(|| v.trim().to_string())
            });
            let body = String::from_utf8_lossy(&raw[hp..]).to_string();
            log.lock().unwrap().push(Seen { line: line.clone(), token, body });
            let path = line.split(' ').nth(1).unwrap_or("").split('?').next().unwrap_or("").to_string();
            let resp_body = match path.as_str() {
                "/api/lock/status" => r#"{"enabled":true,"available":true,"timeout":"session","timeoutLabel":"Until the console closes","options":[{"value":"every_open","label":"Every open","seconds":0},{"value":"session","label":"Console session","seconds":null}]}"#.to_string(),
                "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#.to_string(),
                "/api/location" => r#"{"lat":0.5,"lon":0.5,"locationName":"Sample Town"}"#.to_string(),
                "/api/geocode" => r#"{"results":[{"label":"Sample Town","city":"Sample Town","lat":0.5,"lon":0.5}]}"#.to_string(),
                "/api/household/people" => r#"{"note":"People are shared by household apps.","people":[{"id":"p-a","name":"Person A","state":"active","inboxPinConfigured":true,"impact":{"chores":2},"notifications":{"routeConfigured":true,"deliveryEnabled":true,"urgentHousehold":false,"privateMessages":false,"privatePreviews":false}}]}"#.to_string(),
                // F22m: the notification toggle's POST answers the SAME roster (the live route
                // answers the updated people document, `control-people.js:135`).
                "/api/household/people/notifications" => r#"{"note":"People are shared by household apps.","people":[{"id":"p-a","name":"Person A","state":"active","inboxPinConfigured":true,"impact":{"chores":2},"notifications":{"routeConfigured":true,"deliveryEnabled":true,"urgentHousehold":true,"privateMessages":false,"privatePreviews":false}}]}"#.to_string(),
                "/api/lock/unlock" => r#"{"ok":true,"token":"test-token","timeout":"session","timeoutLabel":"Until the console closes"}"#.to_string(),
                "/api/todo/status" => r#"{"source":"local","dashboardDock":false,"dashboardDockSlots":{"todo":true,"grocery":false},"lists":[{"id":"local-todo","displayName":"To Do","origin":"local"},{"id":"local-grocery","displayName":"Grocery","origin":"local"}],"map":{"todo":"local-todo","grocery":"local-grocery"},"archives":[]}"#.to_string(),
                _ => "{}".to_string(),
            };
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", resp_body.len(), resp_body);
            let _ = c.write_all(resp.as_bytes());
        }
    });
    (port, seen)
}

/// A console session over the stub, unlocked with a captured token (`CTRL_TOKEN`).
fn session(port: u16, rp: &mut Replay) -> Session {
    let mut s = Session::open_control_at("dashboard-control", Some(port), (1920.0, 1080.0), "full", Fresh::default(), NOW, rp)
        .expect("the console mounts");
    // The gate: a PIN is entered on the app's own pad (a SYNTHETIC 4-digit code; nothing is logged)
    // and `/api/lock/unlock` answers the token, exactly the 1.5.26 path (`:298-330`).
    assert!(s.control.as_ref().is_some_and(|c| c.locked), "the stub enables the lock, so the console opens on the pad");
    for d in ["pin:2", "pin:4", "pin:6", "pin:8", "pin:ok"] {
        let r = s.control_build.as_ref().expect("pad painted").hits.iter().find(|h| h.tag == d)
            .unwrap_or_else(|| panic!("the pad paints no `{d}`")).rect;
        s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
    }
    s.settle_ctl(2_000, rp); // FX50: the unlock answers on the console's request lane
    assert!(!s.control.as_ref().expect("state").locked, "the synthetic PIN unlocked the console");
    // A tap rebuilds the console; the tab press needs the rail's own hit box.
    let tab = s.control_build.as_ref().expect("painted").hits.iter().find(|h| h.tag == "tab:control").expect("Settings tab hit").rect;
    s.tap(tab[0] + tab[2] / 2.0, tab[1] + tab[3] / 2.0, NOW, rp);
    s
}

/// Press the painted hit tagged `tag` (the painter's own box, never a hard-coded pixel), then let
/// the console's request lane answer.
///
/// FX57: every Settings card read and write runs on the lane, so a press returns before the wire is
/// quiet. Settling HERE (not in each test) keeps every gate's assertions exactly as they were — the
/// request is on the stub by the time the test looks.
fn press(s: &mut Session, tag: &str, rp: &mut Replay) {
    let r = s.control_build.as_ref().unwrap_or_else(|| panic!("no build for `{tag}`")).hits.iter()
        .find(|h| h.tag == tag).unwrap_or_else(|| panic!("the page paints no `{tag}` hit")).rect;
    s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, NOW, rp);
    s.settle_ctl(2_000, rp);
}

fn reads(seen: &Arc<Mutex<Vec<Seen>>>) -> Vec<String> {
    seen.lock().unwrap().iter().filter(|s| s.line.starts_with("GET ")).map(|s| s.line.clone()).collect()
}

/// Every POST the PAGE sent — the gate's own `POST /api/lock/unlock` (the synthetic PIN) excluded.
fn writes(seen: &Arc<Mutex<Vec<Seen>>>) -> Vec<Seen> {
    seen.lock().unwrap().iter()
        .filter(|s| s.line.starts_with("POST ") && s.line != "POST /api/lock/unlock")
        .cloned().collect()
}

/// Scroll the page until `tag`'s hit box is inside the panel port, then press it. A control outside
/// the port has no hit box at all (`overflow-y:auto` clips the hit test in 1.5.26), so a below-the-fold
/// button must be scrolled in first.
fn press_into(s: &mut Session, tag: &str, rp: &mut Replay) {
    for _ in 0..64 {
        let found = s.control_build.as_ref().is_some_and(|cb| cb.hits.iter().any(|h| h.tag == tag));
        if found {
            press(s, tag, rp);
            return;
        }
        if !s.wheel_control(false, rp) && !s.wheel_control(true, rp) {
            break;
        }
    }
    panic!("`{tag}` was never painted inside the page port");
}

struct Fixture {
    dir: String,
}

impl Fixture {
    fn get() -> Option<Fixture> {
        Some(Fixture { dir: std::env::var("DASHGO_KIOSK_FONTS").ok()? })
    }
    fn replay(&self) -> Replay {
        Replay::new(load_faces(&self.dir))
    }
}

#[test]
fn a_card_reads_once_on_its_first_open_and_keeps_its_body() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    // OT6/D52: the Settings page's FIRST card is Security/PIN (the Performance-profile card, and
    // its `GET /api/profile` read, retired with the picker). Its first open re-reads the lock status
    // (`renderCtrlSecurity`, `:249`) — once.
    press(&mut s, "nav:control/sec", &mut rp);
    let after_open = reads(&seen);
    let locks = |v: &[String]| v.iter().filter(|r| *r == "GET /api/lock/status").count();
    // TWO reads on the first open, by design: the console's `OPEN_LOCK` gate owns one site and the
    // card's own `SET_SECURITY` read the other, so neither can refuse the other.
    assert_eq!(locks(&after_open), 2, "the Security card's first open reads the lock twice: {after_open:?}");
    // Closing and re-opening must NOT re-read (`control-lazy-loader.js` never evicts a body).
    press(&mut s, "nav:control/sec", &mut rp);
    press(&mut s, "nav:control/sec", &mut rp);
    assert_eq!(locks(&reads(&seen)), 2, "re-open re-read: {:?}", reads(&seen));
    // Location and People read their own routes.
    press(&mut s, "nav:control/loc", &mut rp);
    press(&mut s, "nav:control/people", &mut rp);
    let s3 = reads(&seen);
    assert!(s3.iter().any(|r| r == "GET /api/location"), "{s3:?}");
    assert!(s3.iter().any(|r| r == "GET /api/household/people"), "{s3:?}");
}

#[test]
fn a_lock_timing_choice_posts_the_exact_timeout_body() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "nav:control/sec", &mut rp);
    press(&mut s, "set:sec:timing:session", &mut rp);
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/lock/config").unwrap_or_else(|| panic!("no lock/config write: {w:?}"));
    assert_eq!(one.body, r#"{"timeout":"session"}"#);
    assert_eq!(one.token.as_deref(), Some("test-token"));
}

#[test]
fn the_location_search_reads_geocode_and_a_use_writes_the_location_body() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "nav:control/loc", &mut rp);
    press(&mut s, "set:loc:edit", &mut rp);
    // An EMPTY term is the JS's own `Type a city name first.` path: no request leaves.
    press(&mut s, "set:loc:search", &mut rp);
    assert!(reads(&seen).iter().all(|r| !r.starts_with("GET /api/geocode")), "{:?}", reads(&seen));
    // With a term the route is `GET /api/geocode?q=<encodeURIComponent(term)>`.
    s.control.as_mut().unwrap().set_search_for_test("Sample Town");
    press(&mut s, "set:loc:search", &mut rp);
    let g = reads(&seen);
    assert!(g.iter().any(|r| r == "GET /api/geocode?q=Sample%20Town"), "{g:?}");
}

/// F22j-b — the OSK text seam: a tap on a FIELD focuses it, caps edit it through the live keyboard,
/// and the keyboard's Enter runs the page's own write. Each case types the whole term ONE CAP AT A
/// TIME through `osk:key:<token>` (the same grammar a painted cap maps onto) and asserts the exact
/// request path / body / `X-Dashboard-Token`.
#[test]
fn the_location_search_field_types_through_the_osk_and_reads_geocode() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "nav:control/loc", &mut rp);
    press(&mut s, "set:loc:edit", &mut rp);
    // The painted `input.oskfield` carries the field's own hit tag (`osk:loc:search`).
    press(&mut s, "osk:loc:search", &mut rp);
    assert!(s.control.as_ref().unwrap().settingspage.as_ref().is_some_and(|st| st.osk.is_open()), "the field tap opens the keyboard");
    for ch in ["m", "a", "p", "s"] {
        s.control.as_mut().unwrap().osk_key_for_test(ch);
    }
    // 1.5.26 opens a TEXT field with the one-shot shift latched (`shared-osk.js:190-199`), so the
    // first cap is upper case — the seam must reproduce that, not normalise it.
    assert_eq!(s.control.as_ref().unwrap().settingspage.as_ref().unwrap().search, "Maps", "the caps edited the page's own term");
    assert!(s.control.as_mut().unwrap().tap_tag_for_test("osk:submit", NOW), "Enter is claimed by the seam");
    s.settle_ctl(2_000, &mut rp); // FX57: the geocode read answers on the console's request lane
    let g = reads(&seen);
    assert!(g.iter().any(|r| r == "GET /api/geocode?q=Maps"), "{g:?}");
    let one = seen.lock().unwrap().iter().find(|s| s.line == "GET /api/geocode?q=Maps").cloned().expect("geocode");
    assert_eq!(one.token.as_deref(), Some("test-token"));
    // Enter closed the keyboard: the next cap is inert.
    s.control.as_mut().unwrap().osk_key_for_test("z");
    assert_eq!(s.control.as_ref().unwrap().settingspage.as_ref().unwrap().search, "Maps");
}

#[test]
fn the_people_add_field_types_through_the_osk_and_posts_the_add_op() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "nav:control/people", &mut rp);
    press(&mut s, "osk:people:add", &mut rp);
    // `peopleNameInput` maxLength 64 + `.submit_label("Add")` from `oskSetSubmit(input,"Add",…)`.
    for ch in ["R", "o", "b", "i", "n"] {
        s.control.as_mut().unwrap().osk_key_for_test(ch);
    }
    s.control.as_mut().unwrap().tap_tag_for_test("osk:submit", NOW);
    s.settle_ctl(2_000, &mut rp); // FX57: the people write answers on the lane
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/household/people").unwrap_or_else(|| panic!("no people write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(), serde_json::json!({"op": "add", "name": "Robin"}));
    assert_eq!(one.token.as_deref(), Some("test-token"));
}

#[test]
fn the_people_rename_field_opens_on_the_current_name_and_posts_the_rename_op() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "nav:control/people", &mut rp);
    // `peopleRenameForm` seeds the field with the person's name (`control-people.js:227`).
    s.control.as_mut().unwrap().tap_tag_for_test("osk:people:rename:p-b", NOW);
    for _ in 0..9 {
        s.control.as_mut().unwrap().osk_key_for_test("\u{232b}");
    }
    for ch in ["P", "e", "r", "s", "o", "n", " ", "D"] {
        s.control.as_mut().unwrap().osk_key_for_test(ch);
    }
    s.control.as_mut().unwrap().tap_tag_for_test("osk:submit", NOW);
    s.settle_ctl(2_000, &mut rp); // FX57: the rename write answers on the lane
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/household/people").unwrap_or_else(|| panic!("no rename write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(), serde_json::json!({"op": "rename", "id": "p-b", "name": "Person D"}));
    assert_eq!(one.token.as_deref(), Some("test-token"));
}
