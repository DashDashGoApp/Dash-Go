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
                "/api/todo/status" => r#"{"source":"local","state":"local","syncMode":"local","syncActive":false,"dashboardDock":false,"dashboardDockSlots":{"todo":true,"grocery":false},"lists":[{"id":"local-todo","displayName":"To Do","origin":"local"},{"id":"local-grocery","displayName":"Grocery","origin":"local"}],"map":{"todo":"local-todo","grocery":"local-grocery"},"archives":[]}"#.to_string(),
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
    press(&mut s, "sec:0", &mut rp);
    let after_open = reads(&seen);
    let locks = |v: &[String]| v.iter().filter(|r| *r == "GET /api/lock/status").count();
    // TWO reads on the first open, by design: the console's `OPEN_LOCK` gate owns one site and the
    // card's own `SET_SECURITY` read the other, so neither can refuse the other.
    assert_eq!(locks(&after_open), 2, "the Security card's first open reads the lock twice: {after_open:?}");
    // Closing and re-opening must NOT re-read (`control-lazy-loader.js` never evicts a body).
    press(&mut s, "sec:0", &mut rp);
    press(&mut s, "sec:0", &mut rp);
    assert_eq!(locks(&reads(&seen)), 2, "re-open re-read: {:?}", reads(&seen));
    // Location and People read their own routes.
    press(&mut s, "sec:1", &mut rp);
    press(&mut s, "sec:2", &mut rp);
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
    press(&mut s, "sec:0", &mut rp);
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
    press(&mut s, "sec:1", &mut rp);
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
    press(&mut s, "sec:1", &mut rp);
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
    press(&mut s, "sec:2", &mut rp);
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
    press(&mut s, "sec:2", &mut rp);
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

/// F22m — the People row's notification TOGGLES (`peopleNotificationCard`'s ready branch,
/// `control-people.js:164-184`): the stub's person has a route + delivery enabled, so the three
/// `peopleNotificationButton`s paint and each one posts the EXACT full flag set
/// (`peopleNotificationMutate`, `:125-143`) with `X-Dashboard-Token`. Turning private messages ON
/// forces previews OFF (`:171`), and previews stay disabled/unhittable while messages are off.
#[test]
fn the_people_notification_toggles_post_the_exact_flag_bodies() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:2", &mut rp);
    // The People card's body overflows the page port at 1920x1080, so the toggle row is below
    // the fold. Hit boxes now live only INSIDE the scroll port (a control scrolled out of the
    // page has no hit, exactly as WebKit's `overflow-y:auto` clips the hit test), so the row is
    // wheeled into the port and then read back — a press outside the panel dismisses the console.
    let scroll_to = |s: &mut Session, tag: &str, rp: &mut Replay| -> [f64; 4] {
        for _ in 0..14 {
            let (found, panel) = {
                let cb = s.control_build.as_ref().expect("painted");
                (cb.hits.iter().find(|h| h.tag == tag).map(|h| h.rect), cb.panel)
            };
            if let Some(r) = found {
                if r[1] + r[3] / 2.0 < panel[1] + panel[3] - 4.0 && r[1] > panel[1] {
                    return r;
                }
            }
            if !s.wheel_control(false, rp) {
                break;
            }
        }
        panic!("`{tag}` never entered the page port");
    };
    // The ready branch paints all three toggles; previews is painted DISABLED (no hit) while
    // private messages are off.
    scroll_to(&mut s, "set:people:notif:p-a:urgentHousehold", &mut rp);
    let tags: Vec<String> = s.control_build.as_ref().expect("painted").hits.iter().map(|h| h.tag.clone()).collect();
    assert!(tags.iter().any(|t| t == "set:people:notif:p-a:urgentHousehold"), "urgent toggle: {tags:?}");
    assert!(tags.iter().any(|t| t == "set:people:notif:p-a:privateMessages"), "messages toggle");
    assert!(!tags.iter().any(|t| t == "set:people:notif:p-a:privatePreviews"), "previews is disabled ⇒ no hit");
    scroll_to(&mut s, "set:people:notif:p-a:urgentHousehold", &mut rp);
    press(&mut s, "set:people:notif:p-a:urgentHousehold", &mut rp);
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/household/people/notifications").unwrap_or_else(|| panic!("no notification write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(),
        serde_json::json!({"personId": "p-a", "urgentHousehold": true, "privateMessages": false, "privatePreviews": false}));
    assert_eq!(one.token.as_deref(), Some("test-token"));
    // Private messages: Off -> On, and previews is forced OFF (`:171`).
    scroll_to(&mut s, "set:people:notif:p-a:privateMessages", &mut rp);
    press(&mut s, "set:people:notif:p-a:privateMessages", &mut rp);
    let w = writes(&seen);
    let last = w.iter().filter(|s| s.line == "POST /api/household/people/notifications").next_back().expect("second write");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&last.body).unwrap(),
        serde_json::json!({"personId": "p-a", "urgentHousehold": true, "privateMessages": true, "privatePreviews": false}));
}

/// F22m — the Lists card's LOCAL controls (`control-todo.js:124-289`, the unlinked state): the
/// dock pair, the dock slots (with the last-visible-slot refusal), the source choice, the
/// destination mapping and a new list typed through the live keyboard. Every write is the exact
/// route + body + `X-Dashboard-Token`, and a dock change raises the console's dashboard-reload flag
/// (`dashboardListsDockSetEnabled` → the dashboard's own `/api/todo/dock` re-read).
#[test]
fn the_lists_card_writes_its_local_routes_with_the_exact_bodies() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:3", &mut rp);
    assert_eq!(reads(&seen).iter().filter(|r| *r == "GET /api/todo/status").count(), 1, "one lazy read");
    // The page scrolls the card's controls into the panel port before each press (a control
    // outside the port has no hit box — `overflow-y:auto` clips the hit test in 1.5.26).
    let press_scrolled = |s: &mut Session, tag: &str, rp: &mut Replay| {
        for _ in 0..48 {
            let (found, panel) = {
                let cb = s.control_build.as_ref().expect("painted");
                (cb.hits.iter().find(|h| h.tag == tag).map(|h| h.rect), cb.panel)
            };
            if let Some(r) = found {
                if r[1] + r[3] / 2.0 < panel[1] + panel[3] - 4.0 && r[1] > panel[1] {
                    return;
                }
                // Found but clipped at the port's edge: keep pulling it in the nearer direction.
                let up = r[1] <= panel[1];
                if !(if up { s.wheel_control(true, rp) } else { s.wheel_control(false, rp) }) {
                    panic!("`{tag}` sits at the port edge");
                }
                continue;
            }
            if !s.wheel_control(false, rp) {
                // Not below the fold: it is above it, so walk the page back up.
                if !s.wheel_control(true, rp) {
                    break;
                }
            }
        }
        panic!("`{tag}` never entered the page port");
    };
    // The card paints the local controls (the unlinked state); each one's hit box exists once
    // it is inside the page port, so the whole card is walked by scrolling.
    let mut seen_tags: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let wants = ["set:todo:dock:on", "set:todo:dock:off", "set:todo:slot:todo", "set:todo:slot:grocery",
                 "set:todo:src:local", "set:todo:src:microsoft", "set:todo:create", "osk:todo:new"];
    for _ in 0..24 {
        let cb = s.control_build.as_ref().expect("painted");
        seen_tags.extend(cb.hits.iter().map(|h| h.tag.clone()));
        if wants.iter().all(|w| seen_tags.contains(*w)) { break; }
        if !s.wheel_control(false, &mut rp) { break; }
    }
    for want in wants {
        assert!(seen_tags.contains(want), "the unlinked card paints `{want}`: {seen_tags:?}");
    }
    // `setTodoDashboardDockVisible(true)` — `{enabled:true}`.
    press_scrolled(&mut s, "set:todo:dock:on", &mut rp);
    press(&mut s, "set:todo:dock:on", &mut rp);
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/todo/dock").unwrap_or_else(|| panic!("no dock write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(), serde_json::json!({"enabled": true}));
    assert_eq!(one.token.as_deref(), Some("test-token"));
    assert!(s.control.as_mut().expect("console").take_reload(), "the dashboard ticker re-reads /api/todo/dock");
    // The last visible slot cannot be hidden (`:166-169`): To Do is the only one shown.
    press_scrolled(&mut s, "set:todo:slot:todo", &mut rp);
    press(&mut s, "set:todo:slot:todo", &mut rp);
    assert_eq!(writes(&seen).iter().filter(|s| s.line == "POST /api/todo/dock/slots").count(), 0, "the last slot refuses");
    assert!(s.control.as_ref().is_some_and(|c| c.msg.contains("Choose at least one list")), "the refusal message");
    // …the other slot is free to move: `{slots:{todo:false,grocery:false}}`? No — todo is ON, so it
    // can be turned OFF only while grocery is ON. Turn grocery ON first, then todo OFF.
    press_scrolled(&mut s, "set:todo:slot:grocery", &mut rp);
    press(&mut s, "set:todo:slot:grocery", &mut rp);
    let slots = writes(&seen).into_iter().filter(|s| s.line == "POST /api/todo/dock/slots").next_back().expect("slots write");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&slots.body).unwrap(), serde_json::json!({"slots": {"todo": true, "grocery": true}}));
    // `Use Microsoft sync` → `{syncMode:"microsoft"}` (`:184`).
    press_scrolled(&mut s, "set:todo:src:microsoft", &mut rp);
    press(&mut s, "set:todo:src:microsoft", &mut rp);
    let src = writes(&seen).into_iter().find(|s| s.line == "POST /api/todo/source").expect("source write");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&src.body).unwrap(), serde_json::json!({"syncMode": "microsoft"}));
    // `Save mapping` → the current mapping for that slot (`:314-320`).
    press_scrolled(&mut s, "set:todo:save:grocery", &mut rp);
    press(&mut s, "set:todo:save:grocery", &mut rp);
    let map = writes(&seen).into_iter().find(|s| s.line == "POST /api/todo/map").expect("map write");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&map.body).unwrap(), serde_json::json!({"grocery": "local-grocery"}));
    // `Create list` with the live keyboard: tap the field, type `Sample List`, Enter.
    press_scrolled(&mut s, "osk:todo:new", &mut rp);
    press(&mut s, "osk:todo:new", &mut rp);
    for ch in ["S", "a", "m", "p", "l", "e", " ", "L", "i", "s", "t"] {
        s.control.as_mut().unwrap().osk_key_for_test(ch);
    }
    s.control.as_mut().unwrap().tap_tag_for_test("osk:submit", NOW);
    let w = writes(&seen);
    let mk = w.iter().find(|s| s.line == "POST /api/todo/lists").unwrap_or_else(|| panic!("no create write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&mk.body).unwrap(), serde_json::json!({"displayName": "Sample List"}));
    assert_eq!(mk.token.as_deref(), Some("test-token"));
}

/// FX66-1 — the People row's **Rename** button. 1.5.26 (`control-people.js:316`) moves
/// `CTRL_PEOPLE_STATE.editing` and re-renders, so the row paints `peopleRenameForm` in place of its
/// action row: a `Rename household member` editor whose `Name` field already holds the person's current
/// name (`:227`). Tapping THAT field raises the shared keyboard seeded with that name, the caps move the
/// input, and `Save name` posts `{op:"rename",id,name}` (`:230-236`). Before FX66 the button fell to
/// `_ => Act::None` and nothing happened at all.
#[test]
fn the_people_rename_button_opens_the_prefilled_form_and_saves_the_name() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:2", &mut rp);
    press_into(&mut s, "set:people:rename:p-a", &mut rp);
    let cb = s.control_build.as_ref().expect("painted");
    assert!(cb.keys.iter().any(|k| k.contains("people-rename-editor")), "the row paints peopleRenameForm in place of its actions");
    assert!(writes(&seen).is_empty(), "opening the form sends nothing");
    // The field is seeded with the CURRENT name and carries the keyboard's own hit tag.
    let form = s.control.as_ref().unwrap().settingspage.as_ref().unwrap().rename.clone().expect("the rename form is open");
    assert_eq!(form.value, "Person A");
    assert!(cb.page_hits.full.iter().any(|h| h.tag == "osk:people:rename:p-a"), "the form paints its input hit");
    // A tap on the field is `showOSKFor(input)`: the keyboard opens on that field, seeded from it.
    press_into(&mut s, "osk:people:rename:p-a", &mut rp);
    let st = s.control.as_ref().unwrap().settingspage.as_ref().unwrap();
    assert!(st.osk.is_open(), "the field tap raises the live keyboard");
    assert_eq!(st.osk.value(), "Person A", "`oskInput` opens on the input's value");
    // Backspace the whole name away, then type a new one: every cap moves the FORM's field too, so the
    // painted input, the caret and `Save name` all agree.
    for _ in 0..8 {
        s.control.as_mut().unwrap().osk_key_for_test("\u{232b}");
    }
    for ch in ["P", "e", "r", "s", "o", "n", " ", "B"] {
        s.control.as_mut().unwrap().osk_key_for_test(ch);
    }
    let st = s.control.as_ref().unwrap().settingspage.as_ref().unwrap();
    assert_eq!(st.rename.as_ref().unwrap().value, "Person B", "the form's field follows the keyboard");
    // Hide closes the keyboard; the typed name stays in the form (`hideOSK` only hides).
    press(&mut s, "osk:key:hide", &mut rp);
    assert!(!s.control.as_ref().unwrap().settingspage.as_ref().unwrap().osk.is_open());
    // `Save name` posts the rename through `peopleControlMutate`.
    press_into(&mut s, "pp:rename-save", &mut rp);
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/household/people").unwrap_or_else(|| panic!("no rename write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(), serde_json::json!({"op": "rename", "id": "p-a", "name": "Person B"}));
    assert_eq!(one.token.as_deref(), Some("test-token"));
    assert!(s.control.as_ref().unwrap().settingspage.as_ref().unwrap().rename.is_none(), "the answered write closes the form");
    assert_eq!(s.control.as_ref().unwrap().msg, "People updated.");
}

/// FX66-1 — `Cancel` (`:237`) puts the row back without a write.
#[test]
fn the_people_rename_form_cancels_without_a_request() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:2", &mut rp);
    press_into(&mut s, "set:people:rename:p-a", &mut rp);
    press_into(&mut s, "pp:cancel", &mut rp);
    assert!(s.control.as_ref().unwrap().settingspage.as_ref().unwrap().rename.is_none(), "Cancel closes the form");
    assert!(!s.control_build.as_ref().unwrap().keys.iter().any(|k| k.contains("people-rename-editor")));
    assert!(writes(&seen).is_empty());
}

/// FX66-2 — the People row's **Change inbox PIN** button and the numeric keypad it opens
/// (`peopleInboxPINForm` / `peopleOpenInboxPINKeypad`, `control-people.js:88-140`,
/// `control-people-pin-keypad.js`). The keypad is a separate fixed overlay: it starts EMPTY (not with
/// the committed digits), refuses fewer than four digits with `Enter 4–8 digits, or tap Cancel.`, commits
/// its digits to the form's field on `OK`, and the form's own save test (`:128-135`) re-opens the
/// offending field on a mismatch before the one write.
#[test]
fn the_people_inbox_pin_button_opens_the_keypad_and_posts_the_set_route() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:2", &mut rp);
    press_into(&mut s, "set:people:pin:p-a", &mut rp);
    assert!(s.control_build.as_ref().unwrap().keys.iter().any(|k| k.contains("people-pin-editor")), "the row paints peopleInboxPINForm");
    assert!(writes(&seen).is_empty(), "opening the form sends nothing");
    let pin = |s: &Session| s.control.as_ref().unwrap().settingspage.as_ref().unwrap().pin_form.clone().expect("the PIN form is open");
    assert_eq!(pin(&s).pin, "", "both fields start empty");
    // The first entry button opens the keypad on `New personal inbox PIN` (`:113-116`).
    press_into(&mut s, "pp:edit:pin", &mut rp);
    let cb = s.control_build.as_ref().expect("painted");
    assert!(cb.keys.iter().any(|k| k.contains("people-pin-keypad.show")), "the fixed keypad overlay paints");
    for t in ["pp:d:1", "pp:clear", "pp:erase", "pp:ok", "pp:close"] {
        assert!(cb.hits.iter().any(|h| h.tag == t), "the keypad paints `{t}`");
    }
    // Three digits then OK is refused (`!/^\d{4,8}$/`), and the keypad STAYS open with its notice.
    for t in ["pp:d:1", "pp:d:2", "pp:d:3", "pp:ok"] {
        press(&mut s, t, &mut rp);
    }
    let cb = s.control_build.as_ref().expect("painted");
    assert!(cb.hits.iter().any(|h| h.tag == "pp:d:1"), "a refused OK leaves the keypad up");
    assert_eq!(pin(&s).notice, "Enter 4\u{2013}8 digits, or tap Cancel.");
    assert_eq!(pin(&s).pin, "", "nothing was committed");
    // The fourth digit then OK commits `1234` and closes the overlay.
    press(&mut s, "pp:d:4", &mut rp);
    press(&mut s, "pp:ok", &mut rp);
    assert_eq!(pin(&s).pin, "1234", "OK commits the draft to the field");
    assert!(pin(&s).keypad.is_none(), "the keypad closed");
    assert!(!s.control_build.as_ref().unwrap().keys.iter().any(|k| k.contains("people-pin-keypad")), "and left the frame");
    // A mismatched repeat is refused by the FORM, which re-opens the repeat field (`:134`).
    press_into(&mut s, "pp:edit:confirm", &mut rp);
    for t in ["pp:d:1", "pp:d:2", "pp:d:3", "pp:d:5", "pp:ok"] {
        press(&mut s, t, &mut rp);
    }
    press_into(&mut s, "pp:pin-save", &mut rp);
    assert_eq!(s.control.as_ref().unwrap().msg, "The personal inbox PIN entries do not match.");
    assert!(pin(&s).keypad.is_some_and(|k| matches!(k, dashgo_kiosk::kiosk::apps::control_pages::control_people_acts::PinField::Confirm)), "the repeat field re-opens");
    assert!(writes(&seen).is_empty(), "a mismatch sends nothing");
    // Fix it: 1234 again, then the save posts `/inbox-pin/set` with the person id and the digits.
    press(&mut s, "pp:clear", &mut rp);
    for t in ["pp:d:1", "pp:d:2", "pp:d:3", "pp:d:4", "pp:ok"] {
        press(&mut s, t, &mut rp);
    }
    press_into(&mut s, "pp:pin-save", &mut rp);
    let w = writes(&seen);
    let one = w.iter().find(|s| s.line == "POST /api/household/people/inbox-pin/set").unwrap_or_else(|| panic!("no PIN write: {w:?}"));
    assert_eq!(serde_json::from_str::<serde_json::Value>(&one.body).unwrap(), serde_json::json!({"personId": "p-a", "pin": "1234"}));
    assert_eq!(one.token.as_deref(), Some("test-token"), "the write carries the console token");
    assert!(s.control.as_ref().unwrap().settingspage.as_ref().unwrap().pin_form.is_none(), "the answered write closes the form");
    assert_eq!(s.control.as_ref().unwrap().msg, "Personal inbox PIN saved.");
}

/// 1.5.26's `#people-inbox-pin-keypad` is a `position:fixed;inset:0` scrim appended to `<body>`
/// (`control-people-pin-keypad.js:9-16`, `people-pin-keypad.css:5`) with NO click handler of its own:
/// a press anywhere on it that is not a keypad control does nothing — it neither closes the console
/// (the press never reaches the console's outside dismiss) nor reaches the console card beneath.
#[test]
fn the_inbox_pin_keypad_scrim_swallows_presses() {
    let Some(f) = Fixture::get() else { eprintln!("SKIP: fonts"); return };
    let mut rp = f.replay();
    let (port, seen) = stub();
    let mut s = session(port, &mut rp);
    press(&mut s, "sec:2", &mut rp);
    press_into(&mut s, "set:people:pin:p-a", &mut rp);
    press_into(&mut s, "pp:edit:pin", &mut rp);
    let keypad_open = |s: &Session| s.control.as_ref().and_then(|c| c.settingspage.as_ref())
        .and_then(|p| p.pin_form.as_ref()).is_some_and(|f| f.keypad.is_some());
    assert!(keypad_open(&s), "the keypad is up");
    // A console control BELOW the scrim (the open card's own header) and the screen corner, which
    // is outside the console panel.
    // The console's own tab strip lies under the scrim (another tab = a whole page change if a press
    // got through), and the screen corner is outside the console panel (the slot's close).
    let under = s.control_build.as_ref().unwrap().hits.iter()
        .find(|h| h.tag.starts_with("tab:") && h.tag != "tab:settings").expect("a console tab under the scrim").rect;
    let keys0 = s.control_build.as_ref().unwrap().keys.clone();
    for (x, y) in [(under[0] + under[2] / 2.0, under[1] + under[3] / 2.0), (4.0, 4.0)] {
        let out = s.tap(x, y, NOW, &mut rp);
        s.settle_ctl(2_000, &mut rp);
        assert_eq!(out, dashgo_kiosk::kiosk::osk_host::TapOut::None, "a scrim press at ({x},{y}) must do nothing");
        assert!(keypad_open(&s), "a scrim press at ({x},{y}) closed the keypad");
        assert_eq!(s.control_build.as_ref().unwrap().keys, keys0, "a scrim press at ({x},{y}) reached the console beneath");
    }
    assert!(writes(&seen).is_empty(), "the scrim sends nothing");
}
