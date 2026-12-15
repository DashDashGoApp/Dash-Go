//! FX44 gate (F12) — the message popup's locked Remove, driven through the REAL loop
//! (`kiosk::run` + a FakeHost feeding pointer events): the one-shot PIN pad the port never installed.
//!
//! F12: `msgopts::set_pin_asker` had no caller, so `msgpin::run` saw no pad, mapped its
//! `Ran::Cancelled` to `Ok(())` and a LOCKED install silently wrote nothing while claiming success.
//!
//! 1.5.26's sequence (`messages-options.js:97-113`, `50-96`):
//! 1. `POST /api/compliments/delete {"id":"msg-1"}` -> `401 {"error":"locked"}`;
//! 2. the SAME popup becomes the pad (`Enter dashboard passcode` / `One-time message action`);
//! 3. `POST /api/lock/message-action {"pin":…,"path":…}` -> `200 {"token":"one-shot"}`;
//! 4. the SAME action retried ONCE with `X-Dashboard-Token: one-shot` -> `200 {}` and the scrim closes.
//!
//! A wrong code keeps the pad up with `Wrong passcode. Try again.` and posts NO retry.
//!
//! RED on the base: the pad never paints (`msgact::pad_paints() == 0`), nothing is written, and the
//! popup closes as if it had worked.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::msgopts;
use dashgo_kiosk::kiosk::msgopts::msgact;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::messages::{MessageItem, MessageKind};
use dashgo_kiosk::render::{Replay, Scene};
use dashgo_kiosk::scene_build::pinpad::{self as pad_build, PadKind};
use dashgo_kiosk::scene_build::{build_popup_message, MsgAct};
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (u32, u32) = (1920, 1080);
const ITEM: &str = "Synthetic rotating note for the harness";

// ---- the synthetic control server ---------------------------------------------------------------

type Seen = Arc<Mutex<Vec<String>>>;

struct Stub {
    port: u16,
    seen: Seen,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Stub {
    fn start(unlock: (&'static str, Value)) -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let seen: Seen = Arc::new(Mutex::new(Vec::new()));
        let (got, release, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        {
            let (seen, got, release, stop) = (seen.clone(), got.clone(), release.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(c) = conn {
                        handle(c, &seen, &got, &release, unlock.clone());
                    }
                }
            });
        }
        Stub { port, seen, got, release, stop }
    }

    fn requests(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); }
}

fn handle(mut c: TcpStream, seen: &Seen, got: &Arc<AtomicBool>, release: &Arc<AtomicBool>, unlock: (&'static str, Value)) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 {
            return;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let body_in = String::from_utf8_lossy(&raw[p + 4..]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            seen.lock().unwrap().push(format!("{method} {path}\n{head}\n\n{body_in}"));
            let (status, body) = if path.starts_with("/api/oauth-display") {
                ("404 Not Found", "{}".to_string())
            } else if method == "POST" && path == "/api/lock/message-action" {
                let (s, j) = &unlock;
                (*s, j.to_string())
            } else if method == "POST" && path == "/api/compliments/delete" {
                if head.to_lowercase().contains("x-dashboard-token: one-shot") {
                    // The retry: hold it until a frame has been presented, so the test can show the
                    // loop never waited on the wire.
                    ("200 OK", "{}".to_string())
                } else {
                    got.store(true, Ordering::SeqCst);
                    let until = Instant::now() + Duration::from_secs(5);
                    while !release.load(Ordering::SeqCst) && Instant::now() < until {
                        thread::sleep(Duration::from_millis(1));
                    }
                    ("401 Unauthorized", json!({"error": "locked"}).to_string())
                }
            } else {
                ("200 OK", "{}".to_string())
            };
            let resp = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = c.write_all(resp.as_bytes());
            return;
        }
    }
}

// ---- the fake host ------------------------------------------------------------------------------

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    early: usize,
    released: bool,
    got: Arc<AtomicBool>,
    release: Arc<AtomicBool>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        let step = limit.min(self.t.saturating_add(40));
        let due = self.queue.first().map_or(u64::MAX, |(t, _)| *t);
        if due > step {
            thread::sleep(Duration::from_millis(1));
            self.t = step;
            return Vec::new();
        }
        self.t = self.t.max(due.min(limit));
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t && *t <= limit) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        if rects.is_empty() {
            return;
        }
        self.presented += 1;
        if !self.released {
            self.early += 1;
        }
        if !self.released && self.got.load(Ordering::SeqCst) {
            self.released = true;
            self.release.store(true, Ordering::SeqCst);
        }
    }
}

struct Src { live: LiveScene }

impl SceneSource for Src {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) { self.live.build(data, epoch_ms) }
    fn styles(&self) -> Option<&StyleTable> { self.live.styles() }
}

// ---- helpers ------------------------------------------------------------------------------------

fn fix(rel: &str) -> std::path::PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel) }

fn live() -> Option<LiveScene> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return None;
    }
    Some(LiveScene::load(VP, &fix("")).expect("live scene source"))
}

fn data() -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true });
    d.settings.profile = "lite".into();
    d.messages.compliment_texts = vec![ITEM.to_string()];
    d
}

/// A `custom` pool item — the kind whose `messageActionFor` yields `POST /api/compliments/delete`.
fn item() -> MessageItem {
    let mut it = MessageItem::from_value(&json!({ "text": ITEM, "id": "msg-1" }));
    it.kind = MessageKind::Custom;
    it.has_id = true;
    it.id_text = "msg-1".into();
    it
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

fn tap_at(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 60 }));
}

// ---- the gates ----------------------------------------------------------------------------------

/// Every tap the household makes, in one list: three taps on the compliment (the message popup's
/// trigger), one on Remove, then the pad's digits.
fn run_case(unlock: (&'static str, Value), digits: &[u8]) -> (Stub, dashgo_kiosk::kiosk::Summary) {
    // `msgact`'s machine, its lane and `msgopts::SHOWN` are per PROCESS (one kiosk per process):
    // two gates driving the popup at once would clobber each other's ask.
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Some(src_live) = live() else { panic!("fonts are required for this gate") };
    let stub = Stub::start(unlock);
    let d = data();
    // The press targets come from the SAME builders the loop paints with.
    let (compliment, remove) = {
        let mut r = Replay::new(dashgo_kiosk::render::load_faces(&std::env::var("DASHGO_KIOSK_FONTS").unwrap()));
        let mut p = LiveScene::load(VP, &fix("")).expect("probe source");
        let (base, _) = p.build(&d, 1_781_050_400_000);
        let table = p.styles().expect("styles").clone();
        // `#comptext` — the rotating message's own run, inside `#compliment`.
        let c = base.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("comptext")) && i.bbox[2] > i.bbox[0]);
        let c = c.unwrap_or_else(|| panic!("no #comptext painted: {:?}", base.items.iter().filter_map(|i| i.owner.clone()).collect::<Vec<_>>()));
        let c = ((c.bbox[0] + c.bbox[2]) as f64 / 2.0, (c.bbox[1] + c.bbox[3]) as f64 / 2.0);
        let pop = build_popup_message(ITEM, "custom", "", true, &table, &base, &mut r);
        let rm = pop.hits.iter().find(|(a, _)| *a == MsgAct::Remove).expect("the popup paints Remove").1;
        (c, centre(rm))
        // (the popup's own build is the probe: `msgopts::open` paints the same body)
    };
    let vp = (VP.0 as f64, VP.1 as f64);
    let lay = pad_build::layout(vp.0, vp.1, PadKind::Control);
    let key = |label: &str| -> (f64, f64) {
        let r = lay.keys.iter().find(|(_, l)| *l == label).unwrap_or_else(|| panic!("no {label} key")).0;
        centre(r)
    };
    msgopts::use_port(Some(stub.port));
    msgopts::remember(&item());

    let mut queue = Vec::new();
    // 1. the message popup's triple tap (`attachTaps({maxTaps:3,gap:800,moveTol:32})`).
    for (i, t) in [600u64, 900, 1200].iter().enumerate() {
        let _ = i;
        tap_at(&mut queue, *t, compliment.0, compliment.1);
    }
    // 2. the Remove button, once the popup is up.
    tap_at(&mut queue, 2_000, remove.0, remove.1);
    // 3. the pad's digits, then OK — long after the 401 landed and the pad painted.
    let mut t = 6_000u64;
    for d in digits {
        let (x, y) = key(&d.to_string());
        tap_at(&mut queue, t, x, y);
        t += 300;
    }
    let (okx, oky) = key("OK");
    tap_at(&mut queue, t, okx, oky);

    let mut host = FakeHost { t: 0, queue, presented: 0, early: 0, released: false, got: stub.got.clone(), release: stub.release.clone() };
    let mut src = Src { live: src_live };
    let opts = RunOpts { port: Some(stub.port), seconds: Some(12_000), scene: None, png: None, messages: None };
    let payload = data();
    let loader: Loader = std::sync::Arc::new(move || payload.clone());
    let sum = run(&mut host, &opts, &mut src, Some(loader));
    msgopts::use_port(None);
    assert!(host.early > 0, "a frame was presented while the server HELD the action's answer");
    (stub, sum)
}

#[test]
fn a_locked_remove_paints_the_pad_and_the_pin_writes_once() {
    let (stub, _sum) = run_case(("200 OK", json!({"token": "one-shot"})), &[4, 8, 2, 1]);
    let reqs = stub.requests();
    let lines: Vec<&str> = reqs.iter().map(|r| r.lines().next().unwrap_or("")).collect();
    // F12's bug: no pad ever painted and nothing was written.
    assert!(msgact::pad_paints() > 0, "the one-shot PIN pad painted (F12: it never did); stats={:?} active={} notice={:?}", msgact::stats(), msgact::active(), msgact::pad_notice());
    assert!(lines.iter().any(|l| *l == "POST /api/compliments/delete"), "the action was posted: {lines:?}");
    assert!(lines.iter().any(|l| *l == "POST /api/lock/message-action"), "the pad's PIN was posted: {lines:?}");
    assert_eq!(
        lines.iter().filter(|l| **l == "POST /api/compliments/delete").count(),
        2,
        "the action was retried exactly once: {lines:?}"
    );
    // The retry carries the one-shot token; the first attempt carries none.
    let deletes: Vec<&String> = reqs.iter().filter(|r| r.starts_with("POST /api/compliments/delete")).collect();
    assert!(!deletes[0].to_lowercase().contains("x-dashboard-token"), "step 1 has no token");
    assert!(deletes[1].contains("X-Dashboard-Token: one-shot"), "step 2 carries the token: {}", deletes[1]);
    let unlock = reqs.iter().find(|r| r.starts_with("POST /api/lock/message-action")).expect("unlock");
    assert!(unlock.contains("\"pin\":\"4821\""), "the typed PIN: {unlock}");
    assert!(unlock.contains("\"path\":\"/api/compliments/delete\""), "the one-shot body names the action: {unlock}");
    assert!(!msgact::active(), "the machine closed the surface instead of leaving it half-done");
}

#[test]
fn a_wrong_pin_keeps_the_pad_up_with_1_5_26s_line() {
    let (stub, _sum) = run_case(("401 Unauthorized", json!({"error": "wrong passcode"})), &[4, 8, 2, 1]);
    let reqs = stub.requests();
    let lines: Vec<&str> = reqs.iter().map(|r| r.lines().next().unwrap_or("")).collect();
    assert!(msgact::pad_paints() > 0, "the pad painted; stats={:?} active={} notice={:?}", msgact::stats(), msgact::active(), msgact::pad_notice());
    assert_eq!(
        msgact::pad_notice(),
        "Wrong passcode. Try again.",
        "1.5.26's own line (`messages-options.js:85`), and the pad stays up"
    );
    assert_eq!(
        lines.iter().filter(|l| **l == "POST /api/compliments/delete").count(),
        1,
        "a wrong code retries NOTHING: {lines:?}"
    );
    assert!(lines.iter().any(|l| *l == "POST /api/lock/message-action"), "the PIN was checked: {lines:?}");
}
