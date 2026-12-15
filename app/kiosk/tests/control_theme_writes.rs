#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F27c — the Display page's **Theme** card writes (`control-theme.js:83-122`): the three routes
//! `POST /api/theme`, `/api/seasonal` and `/api/theme/base`, the already-active guard, the
//! catalogue re-read that must FOLLOW each write, and the error path.
//!
//! The stub is a LOOPBACK control server that records every request's method, path, body and
//! token, so each gate asserts the bytes on the wire, not a return value.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::apps::control::Control;
use serde_json::Value;

const NOW: i64 = 1_797_000_000_000;

// ---- the stub control server ----------------------------------------------------------------

#[derive(Debug, Clone)]
struct Req {
    method: String,
    path: String,
    body: String,
    token: String,
}

/// The routes a gate varies: the catalogue document and the three write replies.
#[derive(Clone)]
struct Cfg {
    themes: String,
    theme: (u16, String),
    seasonal: (u16, String),
    base: (u16, String),
}

impl Cfg {
    fn basic(themes: &str) -> Cfg {
        Cfg { themes: themes.to_string(), theme: (200, "{}".into()), seasonal: (200, "{}".into()), base: (200, r#"{"base":"basic"}"#.into()) }
    }
}

struct Stub {
    port: u16,
    reqs: Arc<Mutex<Vec<Req>>>,
    stop: Arc<AtomicBool>,
    cfg: Arc<Mutex<Cfg>>,
}

impl Stub {
    fn start(cfg: Cfg) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let cfg = Arc::new(Mutex::new(cfg));
        let (r, s, c0) = (reqs.clone(), stop.clone(), cfg.clone());
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut conn) = conn else { continue };
                let mut buf = vec![0u8; 65536];
                let n = conn.read(&mut buf).unwrap_or(0);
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
                let cfg = c0.lock().unwrap().clone();
                let (status, payload) = match (method.as_str(), path.as_str()) {
                    ("POST", "/api/theme") => cfg.theme.clone(),
                    ("POST", "/api/seasonal") => cfg.seasonal.clone(),
                    ("POST", "/api/theme/base") => cfg.base.clone(),
                    ("GET", "/api/themes") => (200, cfg.themes.clone()),
                    ("GET", "/api/lock/status") => (200, r#"{"enabled":false,"available":true}"#.into()),
                    ("GET", "/api/status") => (200, r#"{"wifi":{},"profile":"balanced"}"#.into()),
                    ("GET", "/config/settings.json") => (200, "{}".into()),
                    _ => (200, "{}".into()),
                };
                let reply = format!(
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                    payload.len()
                );
                let _ = conn.write_all(reply.as_bytes());
            }
        });
        Stub { port, reqs, stop, cfg }
    }

    fn set(&self, cfg: Cfg) {
        *self.cfg.lock().unwrap() = cfg;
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

/// The catalogue the Display card paints: `control-theme.js:9-11`'s shape, four non-default slugs.
fn catalogue(current: &str, seasonal: bool) -> String {
    format!(
        r#"{{"current":"{current}","base":"basic","seasonal":{seasonal},"themes":["basic","readable","midnight","forest","paper"]}}"#
    )
}

/// An OPEN console on the Theme card, with the first catalogue read already taken off the log.
fn open_card(stub: &Stub) -> Control {
    let mut c = Control::open(Some(stub.port), Fresh::default(), NOW).expect("a control session");
    c.settle(2_000); // FX50: the console's reads answer on its request lane
    c.tap("sec:display:0", NOW);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let _ = stub.take();
    c
}

fn post_of(r: &[Req]) -> &Req {
    r.iter().find(|x| x.method == "POST").unwrap_or_else(|| panic!("no POST was issued: {r:?}"))
}

// ---- 1. apply ------------------------------------------------------------------------------

#[test]
fn apply_posts_the_chosen_slug_then_rereads_the_catalogue() {
    let stub = Stub::start(Cfg::basic(&catalogue("basic", false)));
    let mut c = open_card(&stub);

    c.tap("theme:pick:midnight", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    assert!(stub.take().is_empty(), "a pick only previews: no request");

    c.tap("theme:act:0", NOW + 20);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let r = stub.take();
    let post = r.iter().position(|x| x.method == "POST").unwrap_or_else(|| panic!("the apply must POST: {r:?}"));
    assert_eq!(r[post].path, "/api/theme", "control-theme.js:90");
    assert_eq!(r[post].body, r#"{"name":"midnight"}"#, "control-theme.js:90's body, exact");
    let get = r[post..].iter().position(|x| x.method == "GET" && x.path == "/api/themes")
        .unwrap_or_else(|| panic!("the catalogue must be re-read AFTER the POST: {r:?}"));
    assert!(get > 0, "the GET follows the POST, never precedes it: {r:?}");
    assert_eq!(c.msg, "Theme applied: Midnight", "control-theme.js:93 `Theme applied: `+label");
    assert_eq!(c.display.as_ref().unwrap().current, "midnight", "`t.current=chosen` (`:96`)");
}

#[test]
fn an_already_active_theme_issues_zero_requests() {
    let stub = Stub::start(Cfg::basic(&catalogue("basic", false)));
    let mut c = open_card(&stub);
    // `chosen` starts at `t.current` (`:9`): the card's first press is the guard (`:85`).
    c.tap("theme:act:0", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    assert!(stub.take().is_empty(), "the guard sends NOTHING — no POST and no GET");
    assert_eq!(c.msg, "That's already the active theme.");

    // After a successful apply the button is `Already active` + disabled, so a second press is
    // the same guard.
    c.tap("theme:pick:forest", NOW + 20);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    c.tap("theme:act:0", NOW + 30);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let _ = stub.take();
    c.tap("theme:act:0", NOW + 40);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    assert!(stub.take().is_empty(), "the freshly applied theme is `already active` too");
    assert_eq!(c.msg, "That's already the active theme.");
}

#[test]
fn a_4xx_surfaces_the_server_message_and_keeps_the_selection() {
    let mut cfg = Cfg::basic(&catalogue("basic", false));
    cfg.theme = (400, r#"{"error":"Theme not found"}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:pick:midnight", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    c.tap("theme:act:0", NOW + 20);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let r = stub.take();
    assert_eq!(post_of(&r).path, "/api/theme");
    assert_eq!(c.msg, "Theme not found", "`ctrlMsg(e.message)` (`:99`)");
    assert_eq!(c.display.as_ref().unwrap().current, "basic", "a failed write leaves the card as it was");
    assert!(
        !r.iter().any(|x| x.method == "GET" && x.path == "/api/themes"),
        "nothing is re-read after a failed write: {r:?}"
    );
}

// ---- 2. seasonal ---------------------------------------------------------------------------

#[test]
fn seasonal_reads_the_response_enabled_not_the_request() {
    // The catalogue says OFF, so the toggle REQUESTS `{enabled:true}`; the stub answers
    // `{enabled:false}` — the message must follow the RESPONSE.
    let mut cfg = Cfg::basic(&catalogue("basic", false));
    cfg.seasonal = (200, r#"{"enabled":false}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:act:1", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let r = stub.take();
    let post = post_of(&r);
    assert_eq!(post.path, "/api/seasonal", "control-theme.js:105");
    assert_eq!(post.body, r#"{"enabled":true}"#, "`{{enabled:!t.seasonal}}` (`:105`)");
    assert_eq!(c.msg, "Seasonal auto-theming OFF — the theme stays as set.", "`r.enabled` drives it (`:107-108`)");
    assert!(r.iter().any(|x| x.method == "GET" && x.path == "/api/themes"), "then a catalogue re-read (`:109`)");

    // Mirror: the catalogue says ON, so the request is `{enabled:false}`; the stub answers ON.
    let mut cfg = Cfg::basic(&catalogue("basic", true));
    cfg.seasonal = (200, r#"{"enabled":true}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:act:1", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let r = stub.take();
    assert_eq!(post_of(&r).body, r#"{"enabled":false}"#);
    assert_eq!(c.msg, "Seasonal auto-theming ON — holiday themes apply automatically.");
}

#[test]
fn a_seasonal_4xx_keeps_the_flag_and_shows_the_message() {
    let mut cfg = Cfg::basic(&catalogue("basic", false));
    cfg.seasonal = (500, r#"{"error":"nope"}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:act:1", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    assert_eq!(c.msg, "nope");
    assert!(!c.display.as_ref().unwrap().seasonal, "the toggle did not flip locally");
}

// ---- 3. seasonal base ----------------------------------------------------------------------

#[test]
fn the_base_write_uses_the_selected_slug_and_the_response_fields() {
    let mut cfg = Cfg::basic(&catalogue("basic", false));
    cfg.base = (200, r#"{"base":"paper","applied":true}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:pick:paper", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    c.tap("theme:act:2", NOW + 20);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    let r = stub.take();
    let post = post_of(&r);
    assert_eq!(post.path, "/api/theme/base", "control-theme.js:114");
    assert_eq!(post.body, r#"{"name":"paper"}"#);
    assert_eq!(
        c.msg,
        "Between-holidays base set to Paper — applied now.",
        "`r.applied` picks the sentence and `r.base` the label (`:117-120`)"
    );
    let st = c.display.as_ref().unwrap();
    assert_eq!(st.base, "paper", "the intro line's `Seasonal base` follows `r.base`");
    assert_eq!(st.current, "paper", "`if(r.applied)applyTheme(chosen)` (`:115`)");

    // Not applied: a holiday theme is live, so the base only sticks for later.
    let mut cfg = Cfg::basic(&catalogue("basic", false));
    cfg.base = (200, r#"{"base":"forest","applied":false}"#.into());
    let stub = Stub::start(cfg);
    let mut c = open_card(&stub);
    c.tap("theme:pick:paper", NOW + 10);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    c.tap("theme:act:2", NOW + 20);
    c.settle(2_000); // FX57: the write and its re-read ride the console's request lane
    assert_eq!(
        c.msg,
        "Between-holidays base set to Forest — a holiday theme is active today; it returns to this afterward."
    );
    assert_eq!(c.display.as_ref().unwrap().current, "basic", "nothing was applied locally");
    assert_eq!(c.display.as_ref().unwrap().base, "forest");
}

// ---- 4. the live session seam: tap -> painted result ---------------------------------------

fn fixture(path: &str) -> Value {
    let p = format!("{}/fixtures/visual/{path}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))).expect("json")
}

/// The capture's own owner key for the theme intro's title run (`~t0`), so the gate reads the
/// key the real 1.5.26 DOM produces instead of a hand-made path.
fn captured_intro_key() -> String {
    let scene = fixture("scenes/controltheme_1920x1080.json");
    let owners: Vec<&str> = scene["items"].as_array().unwrap().iter().filter_map(|i| i["owner"].as_str()).collect();
    owners
        .iter()
        .find(|k| k.ends_with(">div.themeintro[0]>div.themeintrotitle[0]~t0"))
        .map(|k| k.to_string())
        .expect("the capture paints the intro title")
}

/// The LAST owner segment is a `button.themebtn.preview.cur.sel[n]` (its sibling index is the
/// card's place in its group, so only the class list identifies the active card).
fn is_sel(key: &String) -> bool {
    key.rsplit('>').next().is_some_and(|s| s.starts_with("button.themebtn.preview.cur.sel["))
}

#[test]
fn a_theme_apply_through_the_live_session_paints_the_new_current_card() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    use dashgo_kiosk::kiosk::app_route::Session;
    use dashgo_kiosk::render::{load_faces, Replay};

    // The catalogue is the CAPTURE's own `/api/themes` document (real slugs, real order).
    let pay = fixture("payload/controltheme.json");
    let mut cfg = Cfg::basic(&pay["themes"].to_string());
    cfg.theme = (200, r#"{"ok":true}"#.into());
    let stub = Stub::start(cfg);
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let mut s = Session::open_control_at("dashboard-control", Some(stub.port), (1920.0, 1080.0), "full", Fresh::default(), NOW, &mut rp)
        .expect("the console mounts against the stub");
    let _ = stub.take();
    let find = |s: &Session, tag: &str| -> [f64; 4] {
        s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag)
            .unwrap_or_else(|| panic!("the console paints no `{tag}` hit")).rect
    };
    let press = |s: &mut Session, r: [f64; 4], t: i64, rp: &mut Replay| {
        s.tap_control(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, t, rp);
    };
    let tab = find(&s, "tab:display");
    press(&mut s, tab, NOW + 50, &mut rp);
    let sec = find(&s, "sec:display:0");
    press(&mut s, sec, NOW + 100, &mut rp);
    s.settle_ctl(2_000, &mut rp); // FX57: the card's catalogue read answers on the lane
    // The capture is `profile-lite`; the session paints `profile-full`, so compare the owner path
    // from `#ctrlpanel` down (the part the DOM shares).
    let intro = captured_intro_key();
    let tail = &intro[intro.find(">div#ctrlpanel").expect("the capture keys are anchored at #ctrlpanel")..];
    assert!(
        s.control_build.as_ref().unwrap().keys.iter().any(|k| k.ends_with(tail)),
        "the card body paints the capture's own intro-title owner key: {tail}"
    );
    // The cur+sel card before the write.
    let before: Vec<String> = s.control_build.as_ref().unwrap().keys.iter().filter(|k| is_sel(k)).cloned().collect();
    assert_eq!(before.len(), 1, "exactly one card carries `cur sel` (`:30`): {before:?}");

    let pick = find(&s, "theme:pick:midnight");
    press(&mut s, pick, NOW + 150, &mut rp);
    // The action row may sit below the panel's fold: scroll until `theme:act:0` is reachable.
    for _ in 0..6 {
        let act = find(&s, "theme:act:0");
        if act[1] + act[3] <= s.control_build.as_ref().unwrap().panel[3] {
            break;
        }
        s.wheel_control(false, &mut rp);
    }
    let act = find(&s, "theme:act:0");
    assert!(act[1] + act[3] <= s.control_build.as_ref().unwrap().panel[3], "the apply button is inside the panel after scrolling");
    press(&mut s, act, NOW + 200, &mut rp);
    s.settle_ctl(2_000, &mut rp); // FX57: the write and the catalogue re-read answer on the lane

    let r = stub.take();
    let post = r.iter().position(|x| x.method == "POST" && x.path == "/api/theme").unwrap_or_else(|| panic!("the press must write: {r:?}"));
    assert_eq!(r[post].body, r#"{"name":"midnight"}"#);
    assert!(r[post..].iter().any(|x| x.method == "GET" && x.path == "/api/themes"), "the catalogue GET follows the POST: {r:?}");

    // The PAINTED result: the `cur sel` card moved, and the intro title is still painted.
    let after: Vec<String> = s.control_build.as_ref().unwrap().keys.iter().filter(|k| is_sel(k)).cloned().collect();
    assert_eq!(after.len(), 1, "one card carries `cur sel` after the write: {after:?}");
    assert_ne!(after[0], before[0], "`cur` moved to the newly applied card (`:94-95`)");
    assert!(s.control_build.as_ref().unwrap().keys.iter().any(|k| k.ends_with(tail)), "the intro line repainted");
    let st = s.control.as_ref().unwrap().display.as_ref().expect("the catalogue");
    assert_eq!(st.current, "midnight", "the console's current theme followed the write");

    // The state survives several frames of the real loop's per-frame step.
    for i in 0..3 {
        s.tick_control(NOW + 400 + i * 16, &mut rp);
        let keys = &s.control_build.as_ref().unwrap().keys;
        assert_eq!(
            keys.iter().filter(|k| is_sel(k)).count(),
            1,
            "the applied card stays current on tick {i}"
        );
        assert!(keys.iter().any(|k| k.ends_with(tail)), "the card body is still painted on tick {i}");
    }
    assert_eq!(
        s.control.as_ref().unwrap().display.as_ref().unwrap().current,
        "midnight",
        "no tick reverts the applied theme"
    );
}
