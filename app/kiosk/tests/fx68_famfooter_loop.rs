//! FX68 gate — the family-board footer through the REAL loop (`kiosk::run` + a FakeHost feeding
//! pointer events), which is the only path that proves the PAINT and the TAP agree.
//!
//! 1.5.26 (`family-board-footer.js:23-50`): the dashboard fetches `/api/family-board/summary`,
//! paints `#familyboardfooter` as the lane's third child while `urgentCount > 0` and the summary's
//! `displayMode` is `alert`/`message`, and `bindTap`s it to `openFamilyBoard()`. When the count goes
//! back to 0 the render clears the element AND drops the lane's `has-family-board-*` classes, so the
//! message lane is plain `#comptext` again.
//!
//! The gate: with an urgent summary the loop must PAINT the gold-bordered card (sampled off the
//! frame that reaches the glass) and a tap on it must mount the Family Board app (the loopback stub
//! sees the app's own `GET /api/family-board`); with the summary cleared, the same tap must do
//! nothing and the lane must carry no card pixel.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use dashgo_kiosk::data::model::FamilyBoard;
use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use serde_json::{json, Value};
use tiny_skia::Pixmap;

const VP: (f64, f64) = (1920.0, 1080.0);
const PI: f64 = std::f64::consts::PI;

/// The wall clock the gate pins: 2026-06-09 18:13:20 CDT. Both the build under test AND the loop
/// must see it — the loop renders the frame through `display_modes`' night-dim overlay
/// (`nightDim` 23:00-04:00 at level .45), so a frame sampled at an unpinned local hour is 55 %
/// darker and the card's gold border no longer reaches the sampled threshold. That is a property
/// of the SCREEN, not of the card: `the_card_does_not_depend_on_the_date` proves the card itself
/// is identical on 2026-11-30, 2026-12-01 and inside the dim window.
const PIN_EPOCH: i64 = 1_781_050_400_000;

// ---- the loopback stub --------------------------------------------------------------------------

type Seen = Arc<Mutex<Vec<String>>>;

struct Stub { port: u16, seen: Seen, stop: Arc<AtomicBool> }

impl Stub {
    fn start() -> Stub {
        let listener = TcpListener::bind("127.0.0.1:0").expect("loopback listener");
        let port = listener.local_addr().unwrap().port();
        let seen: Seen = Seen::default();
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (seen, stop) = (seen.clone(), stop.clone());
            thread::spawn(move || {
                for conn in listener.incoming() {
                    if stop.load(Ordering::SeqCst) { break }
                    if let Ok(c) = conn { handle(c, &seen) }
                }
            });
        }
        Stub { port, seen, stop }
    }
    fn requests(&self) -> Vec<String> { self.seen.lock().unwrap().clone() }
}

impl Drop for Stub { fn drop(&mut self) { self.stop.store(true, Ordering::SeqCst); } }

fn handle(mut c: TcpStream, seen: &Seen) {
    let mut raw = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let Ok(n) = c.read(&mut buf) else { return };
        if n == 0 { return }
        raw.extend_from_slice(&buf[..n]);
        if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&raw[..p]).to_string();
            let mut line = head.lines().next().unwrap_or("").split(' ');
            let (method, path) = (line.next().unwrap_or("").to_string(), line.next().unwrap_or("").to_string());
            seen.lock().unwrap().push(format!("{method} {path}"));
            let body = payload().to_string();
            let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            let _ = c.flush();
            return;
        }
    }
}

/// The Family Board's own document (the same synthetic payload the app bodies are gated against).
fn payload() -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/payload/family.json");
    serde_json::from_slice(&std::fs::read(p).expect("family payload")).expect("json")
}

fn summary() -> Value { payload()["summary"].clone() }

// ---- the fake host: taps in, painted frames out -------------------------------------------------

struct FakeHost {
    t: u64,
    /// The virtual wall clock the loop renders for (`Host::epoch_ms`). The trait's default reads
    /// the real system clock, which made this gate pass or fail by the hour the suite ran.
    epoch: i64,
    queue: Vec<(u64, InputEvent)>,
    presented: usize,
    /// The most gold-on-lane pixels any presented frame carried (the card's `--today` border).
    gold: usize,
    /// Frames presented at all — a card that never reaches the glass is not painted.
    card_frames: usize,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }

    fn epoch_ms(&self) -> i64 { self.epoch }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        let step = limit.min(self.t.saturating_add(20));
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

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        if rects.is_empty() { return }
        self.presented += 1;
        // The card's border is `var(--today)` = rgb(217,192,116) — a hue nothing else in the lane
        // band paints (`#sun` is grey, the moon is grey, the pill is amber `#ffd58a` and is hidden
        // in this fixture: no stale issue).
        let n = gold_on_lane(pm);
        if n > 20 { self.card_frames += 1; }
        self.gold = self.gold.max(n);
    }
}

/// Pixels of the `#compliment` band (y 956..1080 of the 1537 px calendar column) whose colour is
/// the footer's gold border.
fn gold_on_lane(pm: &Pixmap) -> usize {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let d = pm.data();
    let mut n = 0;
    for y in 956..h.min(1080) {
        for x in 0..w.min(1537) {
            let i = (y * w + x) * 4;
            let (r, g, b) = (d[i] as i32, d[i + 1] as i32, d[i + 2] as i32);
            if r > 150 && g > 120 && b < 165 && r - b > 45 { n += 1; }
        }
    }
    n
}

struct Src { live: LiveScene }

impl SceneSource for Src {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) { self.live.build(data, epoch_ms) }
    fn styles(&self) -> Option<&dashgo_kiosk::visual::styles::StyleTable> { self.live.styles() }
}

// ---- inputs -------------------------------------------------------------------------------------

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)"); None }
    }
}

fn data_for(family: Value) -> DashboardData {
    let mut d = DashboardData::default();
    d.settings.raw = json!({ "timezone": "America/Chicago", "clock24": true, "profile": "lite" });
    d.settings.profile = "lite".into();
    d.settings.clock24 = true;
    d.messages.compliment_texts = vec!["Synthetic compliment.".into()];
    d.family_board = FamilyBoard::from_value(&family);
    d
}

/// The painted card's centre, read off the build the loop itself uses (`LiveScene::build`), so the
/// press lands on the element the paint produced — never on a hand-written coordinate.
fn card_centre(data: &DashboardData, fonts_dir: &str) -> Option<(f64, f64)> {
    let mut live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
    // D52: the shipped 1920x1080 table is the BALANCED capture now (the kiosk paints one tier).
    assert_eq!(live.styles().map(|s| s.profile.clone()).unwrap_or_default(), "balanced");
    let _ = fonts_dir;
    let (sc, _) = live.build(data, PIN_EPOCH);
    let r = sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("#familyboardfooter"))).map(|i| i.bbox)?;
    // `Item::bbox` is [x0, y0, x1, y1] (damage bounds), so the centre is the mean of the edges.
    Some((((r[0] + r[2]) / 2.0) as f64, ((r[1] + r[3]) / 2.0) as f64))
}

fn tap_at(q: &mut Vec<(u64, InputEvent)>, t: u64, p: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: p.0, y: p.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: p.0, y: p.1, t_ms: t + 60 }));
}

fn main_data() -> DashboardData { data_for(summary()) }

fn cleared_data() -> DashboardData {
    data_for(json!({ "showUrgentAlertsOnDashboard": true, "urgentCount": 0, "displayMode": "message" }))
}

fn run_once(stub: &Stub, payload: DashboardData, point: (f64, f64)) -> (FakeHost, Vec<String>) {
    let mut queue = Vec::new();
    tap_at(&mut queue, 1200, point);
    let before = stub.requests().len();
    let mut host = FakeHost { t: 0, epoch: PIN_EPOCH, queue, presented: 0, gold: 0, card_frames: 0 };
    let live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
    let mut src = Src { live };
    let loader: Loader = Arc::new(move || payload.clone());
    let opts = RunOpts { port: Some(stub.port), seconds: Some(6_000), scene: None, png: None, messages: None };
    let _ = run(&mut host, &opts, &mut src, Some(loader));
    let _ = PI;
    (host, stub.requests().into_iter().skip(before).collect())
}

// ---- the gate -----------------------------------------------------------------------------------

#[test]
fn an_urgent_note_paints_a_pressable_footer_and_a_cleared_one_paints_nothing() {
    let Some(_fonts) = fonts() else { return };
    let stub = Stub::start();
    let point = card_centre(&data_for(summary()), "").expect("the urgent summary paints a footer");
    // Preflight: the loop's own hit test + resolver on that point must name the footer, else the
    // press below would be testing nothing.
    {
        let mut live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
        let (sc, _) = live.build(&data_for(summary()), PIN_EPOCH);
        let key = dashgo_kiosk::kiosk::regions::hit(&sc, point.0, point.1).expect("something is under the card");
        eprintln!("HIT {key} at {point:?}");
        assert!(key.contains("#familyboardfooter"), "the press point is on the card: {key}");
        let a = dashgo_kiosk::kiosk::actions::resolve(&sc, dashgo_kiosk::kiosk::actions::Date::new(2026, 11, 19), &key, dashgo_kiosk::kiosk::actions::TapGesture::Tap);
        eprintln!("RESOLVE {a:?}");
        assert_eq!(a, Some(dashgo_kiosk::kiosk::actions::Action::FamilyBoard));
    }
    // 1. The urgent dashboard: the card reaches the glass, and a press on it mounts the app.
    let (host, reqs) = run_once(&stub, main_data(), point);
    assert!(host.card_frames > 0, "the card was painted on {} of {} presented frames", host.card_frames, host.presented);
    let app_reads = reqs.iter().filter(|r| r.starts_with("GET /api/family-board")).count();
    assert_eq!(app_reads, 1, "the footer tap mounted the Family Board (`openFamilyBoard`): {reqs:?}");

    // 2. The cleared dashboard: the same press paints and opens nothing — the card is gone and the
    //    lane is the plain `#comptext` again.
    let (host2, after) = run_once(&stub, cleared_data(), point);
    assert_eq!(host2.card_frames, 0, "urgentCount 0 paints no card (gold pixels seen: {})", host2.gold);
    assert!(card_centre(&cleared_data(), "").is_none(), "and the build paints no footer item");
    assert!(!after.iter().any(|r| r.starts_with("GET /api/family-board")),
        "a press where the card would have been opens nothing: {after:?}");
}


/// The wall-clock dependence this gate tripped over, pinned down. The CARD does not depend on the
/// date: built at 2026-11-30 19:00, 2026-12-01 19:00 and 2026-12-01 03:00 local (the last one
/// INSIDE `nightDim`'s 23:00-04:00 window) it has the same box and the same two runs. What changes
/// is the SCREEN: `display_modes` paints `nightDim`'s translucent black over the finished frame
/// (opacity `1-level` = .55), so a loop sampled at 03:00 shows a 45 %-brightness card and the gate's
/// absolute gold threshold cannot see it. Hence the loop gate pins `Host::epoch_ms` (PIN_EPOCH).
#[test]
fn the_card_does_not_depend_on_the_date() {
    let Some(_fonts) = fonts() else { return };
    // Local (America/Chicago) instants: two adjacent dates at 19:00 and one at 03:00.
    let epochs = [1_796_043_600_000i64, 1_796_130_000_000, 1_796_072_400_000];
    let mut live = LiveScene::load((VP.0 as u32, VP.1 as u32), &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")).expect("live scene");
    let data = data_for(summary());
    let mut seen: Vec<(Vec<f32>, Vec<(String, String)>)> = Vec::new();
    for e in epochs {
        let (sc, _) = live.build(&data, e);
        let b = dashgo_kiosk::scene_build::box_items(&sc).into_iter()
            .find(|(o, _)| o.contains("#familyboardfooter")).map(|(_, r)| r.to_vec())
            .unwrap_or_else(|| panic!("{e}: the urgent card is not painted"));
        let runs: Vec<(String, String)> = dashgo_kiosk::scene_build::text_runs(&sc).into_iter()
            .filter(|(o, ..)| o.contains("#familyboardfooter"))
            .map(|(o, s, ..)| (o, s)).collect();
        assert_eq!(runs.len(), 2, "{e}: the card paints its label and its note: {runs:?}");
        seen.push((b, runs));
    }
    assert_eq!(seen[0], seen[1], "the card moves across the 2026-11-30 -> 2026-12-01 boundary");
    assert_eq!(seen[0], seen[2], "the card moves inside the night-dim window (product bug) or at 03:00");
    // ... and this is why the gate must pin the clock: the dimmer is a SCREEN layer, not a card.
    let nd = dashgo_kiosk::data::displaytype::NightDim { enabled: true, start: 23.0, end: 4.0, level: 0.45 };
    assert_eq!(nd.opacity(19.0), 0.0, "19:00 is outside the night window");
    assert!(nd.opacity(3.0) > 0.5, "03:00 is inside it: {:.2}", nd.opacity(3.0));
}
