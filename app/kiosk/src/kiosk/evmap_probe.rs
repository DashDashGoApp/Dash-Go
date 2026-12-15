//! FX24 — the DEVICE measurement harness for the event popup's map (`dashgo-kiosk evmap-probe`).
//!
//! The owner's panel is in use and nothing may be tapped on it, so the numbers this chunk is
//! judged on come from the REAL frame loop running headless against the device's OWN control
//! server (`127.0.0.1:8090`), driven by the same seam a finger drives: a press on a calendar day
//! cell opens the day popup, a press on one event card opens the event popup — the exact path
//! `input_route`/`surfaces::tap_app` take. Only the last hop changes: the host presents into a
//! pixmap instead of MIT-SHM, and it polls the event-map wake pipe exactly like `XHost::wait_input`
//! does, so the wake lever is measured, not assumed.
//!
//! Nothing about the panel's content is printed: the event title is synthetic (`PROBE_TITLE`), and
//! only the LOCATION of a real event is reused — the one string the map request needs — never
//! echoed (`EVMAPPROF` prints `loc=A` and a length).
//!
//! `--runs N` runs the whole loop N times in one process: run 1 is the cold press (worker task,
//! skeleton, lane hand-off), run 2.. are repeat opens of the SAME event, which is what the
//! per-location cache (`evmap_cache`) answers. Set `DASHGO_KIOSK_EVMAP_PROF=1` for the per-phase
//! `EVMAPPROF` lines this harness exists to produce.
use std::sync::Arc;
use std::time::Instant;

use crate::data::model::CalendarEvent;
use crate::data::DashboardData;
use crate::input::xevents::InputEvent;
use crate::render::Scene;
use crate::visual::styles::StyleTable;

use super::actions::{self, Action, Date, TapGesture};
use super::{regions, run, Host, Loader, RunOpts, SceneSource};

use crate::time::tz::Zone;

/// The card's synthetic title: never a real event's.
const PROBE_TITLE: &str = "Synthetic probe entry";
/// When the day cell is pressed, and when the card is pressed after it, in ms from loop start.
const DAY_PRESS_MS: u64 = 700;
const CARD_PRESS_MS: u64 = 1600;

pub struct Opts {
    pub port: u16,
    /// The captured dashboard display list the calendar grid paints (a repo fixture).
    pub scene: String,
    /// The style table for the same viewport (a repo fixture).
    pub styles: String,
    /// `--location`: the query to open. Defaults to the first real event that carries one.
    pub location: Option<String>,
    /// Whole loop runs, in one process (the cache survives between them).
    pub runs: usize,
    pub seconds: u64,
}

/// The paint-order boxes the probe presses. Everything is read off the CAPTURE / the built popup —
/// never from layout maths of our own.
struct Geom {
    /// The day cell's painted centre (opens the day popup).
    cell: (f64, f64),
    /// The probe event's card in that day popup (opens the event popup and its map).
    card: (f64, f64),
}

/// The frame-recording headless host: a virtual input queue on a REAL clock, presenting into the
/// live pixmap (no X), and polling the event-map wake pipe the way `XHost` does.
struct ProbeHost {
    t0: Instant,
    queue: Vec<(u64, InputEvent)>,
    end: u64,
    presents: usize,
}

/// The capture PLUS its style table: `StaticScene` reports no styles, and without a table the
/// action seam emits `ACTION DayPopup … (emitted)` instead of opening the surface (the popup path
/// is gated on a themed build). This is the `evmap_loop` harness's `Cap` source, live-shaped.
struct ProbeSource {
    scene: Scene,
    table: StyleTable,
}

impl SceneSource for ProbeSource {
    fn build(&mut self, _d: &DashboardData, _e: i64) -> (Scene, f64) {
        (self.scene.clone(), 0.0)
    }

    fn styles(&self) -> Option<&StyleTable> {
        Some(&self.table)
    }
}

impl ProbeHost {
    fn now(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }
}

/// Block on the map lane's wake pipe for at most `ms` (drain = "a wake with no input"). True = the
/// worker delivered: the caller must return NOW, exactly as `XHost::wait_input` does, or the wake
/// would be swallowed by the rest of the deadline.
fn wait_wake(ms: i32) -> bool {
    let Some(fd) = super::evmap_wake::read_fd() else {
        if ms > 0 {
            std::thread::sleep(std::time::Duration::from_millis(ms as u64));
        }
        return false;
    };
    let mut p = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one initialised `pollfd`.
    let rc = unsafe { libc::poll(&mut p, 1, ms) };
    if rc > 0 && p.revents & libc::POLLIN != 0 {
        super::evmap_wake::drain();
        return true;
    }
    false
}

impl Host for ProbeHost {
    fn now_ms(&self) -> u64 { self.now() }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let now = self.now();
        let limit = timeout_ms.map_or(self.end, |ms| (now + ms).min(self.end));
        let due = self.queue.first().map(|(t, _)| *t);
        let until = due.map_or(limit, |d| d.min(limit));
        if until > now && wait_wake((until - now) as i32) {
            return Vec::new(); // a map answer landed: wake with no input, like the X host
        }
        let now = self.now();
        let mut out = Vec::new();
        let i = 0;
        while i < self.queue.len() && self.queue[i].0 <= now {
            out.push(self.queue.remove(0).1);
        }
        if out.is_empty() && now < limit {
            // Nothing was due: sleep out the rest of the loop's own deadline.
            wait_wake((limit - now) as i32);
        }
        out
    }

    fn present(&mut self, _pm: &tiny_skia::Pixmap, rects: &[[i32; 4]]) {
        if !rects.is_empty() {
            self.presents += 1;
        }
    }
}

pub fn probe(o: &Opts) -> i32 {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err()
        && let Ok(h) = std::env::var("HOME") {
            // SAFETY: single-threaded setup, before any host or worker thread starts.
            unsafe { std::env::set_var("DASHGO_KIOSK_FONTS", format!("{h}/dashboard/ui/fonts")) };
        }
    let mut data = crate::data::load_dashboard(o.port);
    // The probe measures the MAP, not the alert bar: with the bar mounted it paints over the
    // calendar strip and can own a press meant for a day cell (its geometry is not this chunk's
    // subject). Switch the feed off in the payload so every run sees the same, alert-free frame.
    if let Some(raw) = data.settings.raw.as_object_mut() {
        raw.insert("weatherAlerts".into(), serde_json::json!({ "enabled": false }));
    }
    let location = match o.location.clone().or_else(|| data.events.events.iter().map(|e| e.location.clone()).find(|l| !l.trim().is_empty())) {
        Some(l) if l.trim().chars().count() >= 3 => l,
        _ => {
            eprintln!("evmap-probe: the server answered no event with a usable location");
            return 2;
        }
    };
    let scene = match load_scene(&o.scene) {
        Some(s) => s,
        None => {
            eprintln!("evmap-probe: {} is not a display list", o.scene);
            return 2;
        }
    };
    let table = match StyleTable::load(std::path::Path::new(&o.styles)) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("evmap-probe: {e}");
            return 2;
        }
    };
    let z = Zone::load_default();
    let mut rp = crate::render::Replay::new(crate::render::load_faces(&super::host::fonts_dir()));
    let Some((cell, date)) = pick_day(&scene, &data, &z) else {
        eprintln!("evmap-probe: the capture paints no free day cell");
        return 2;
    };
    // The probe's own event, on the free day: the ONE event that day popup will paint, so the card
    // press cannot land on a neighbour. Title synthetic; only the location is the real one.
    let day_ms = z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 9, 0, 0, false);
    data.events.events.push(CalendarEvent {
        id: "probe-0".into(),
        title: PROBE_TITLE.into(),
        desc: "Probe card.".into(),
        location: location.clone(),
        start_ms: day_ms,
        end_ms: Some(day_ms + 30 * 60_000),
        all_day: false,
        uid: "probe-0".into(),
        app_owner: "probe".into(),
        cal_name: "Probe".into(),
        cal_color: "#8ab4d4".into(),
        cal_owner: "probe".into(),
        raw: serde_json::Value::Null,
    });
    let Some(card) = card_point(&scene, &table, &data, &z, date, &location, &mut rp) else {
        eprintln!("evmap-probe: the day popup paints no card for the probe event");
        return 2;
    };
    let g = Geom { cell, card };
    for n in 1..=o.runs.max(1) {
        let mut q: Vec<(u64, InputEvent)> = Vec::new();
        press(&mut q, DAY_PRESS_MS, g.cell);
        press(&mut q, CARD_PRESS_MS, g.card);
        let mut h = ProbeHost { t0: Instant::now(), queue: q, end: o.seconds, presents: 0 };
        let mut src = ProbeSource { scene: scene.clone(), table: table.clone() };
        let payload = data.clone();
        let loader: Option<Loader> = Some(Arc::new(move || payload.clone()) as Loader);
        let opts = RunOpts { port: Some(o.port), seconds: Some(o.seconds), scene: None, png: None, messages: None };
        let sum = run(&mut h, &opts, &mut src, loader);
        println!(
            "EVMAPPROBE run={n} presents={} frames={} rebuilds={} card_t={} armed={} queued={} cached={} cached_bytes={}",
            h.presents, sum.frames, sum.rebuilds, CARD_PRESS_MS,
            super::evmap_tap::state().is_some(), h.queue.len(),
            super::evmap_cache::len(), super::evmap_cache::bytes()
        );
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
    0
}

/// The captured display list at `path` (the same reader `dashgo-kiosk run --scene` uses).
fn load_scene(path: &str) -> Option<Scene> {
    let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(Scene::from_json(&raw))
}

/// Now, in epoch ms (the live panel's own "today").
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, at: (f64, f64)) {
    q.push((t, InputEvent::PointerDown { button: 1, x: at.0, y: at.1, t_ms: t }));
    q.push((t + 60, InputEvent::PointerUp { button: 1, x: at.0, y: at.1, t_ms: t + 60 }));
}

/// The day cell the press lands on: the first PAINTED cell — current week's row first — whose day
/// carries no real event, so the day popup paints exactly one card (the probe's) and the press
/// cannot land on a neighbour.
fn pick_day(scene: &Scene, data: &DashboardData, z: &Zone) -> Option<((f64, f64), Date)> {
    let busy = |d: Date| {
        data.events.events.iter().any(|e| {
            let l = z.local(e.start_ms);
            (l.year as i32, l.month as u8, l.day as u8) == (d.y, d.m, d.d)
        })
    };
    day_cells(scene, z).into_iter().find(|(_, d)| !busy(*d))
}

/// The painted point of the probe event's card in the day popup for `date` — read off the SAME
/// builder the loop runs, at the SAME clock, so the press is the card a finger sees.
fn card_point(scene: &Scene, table: &StyleTable, data: &DashboardData, z: &Zone, date: Date, location: &str, rp: &mut crate::render::Replay) -> Option<(f64, f64)> {
    let vp = (table.viewport[0] as f64, table.viewport[1] as f64);
    let mut slot = super::overlay::OverlaySlot::new();
    let now = z.local(now_ms());
    let today_ms = z.utc_from_local_pick(now.year, now.month as i64, now.day as i64, 0, 0, 0, false);
    if !super::daypop::open(&mut slot, data, z, date, today_ms, table, scene, vp, rp) {
        return None;
    }
    let s = slot.active().and_then(|o| o.scroll())?;
    let body = [s.body[0] as f64, s.body[1] as f64, s.body[2] as f64, s.body[3] as f64];
    let want = location.trim().to_string();
    // The card's own painted EXTENT, not its first row: the loop's popup can be a row taller than
    // this probe build (the `+ Add event` row depends on a live writeback status), which shifts
    // every card by ~30 px — a point on the card's edge would miss it, its centre cannot.
    let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut y = body[1] + 2.0;
    while y < body[1] + body[3] - 2.0 {
        let mut x = body[0] + 2.0;
        while x < body[0] + body[2] - 2.0 {
            if let Some(fact) = slot.active().and_then(|o| o.card_at(x, y))
                && slot.active().and_then(|o| o.facts().get(fact)).is_some_and(|f| f.location.trim() == want) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            x += 4.0;
        }
        y += 4.0;
    }
    (x0 <= x1 && y0 <= y1).then(|| ((x0 + x1) / 2.0, (y0 + y1) / 2.0))
}

/// Every painted `div.daycell` whose own action table resolves to a `DayPopup`, at its PAINTED
/// position (the grid opens at the current week, so the cell sits `top` px above the capture), and
/// where the loop's OWN hit test (`regions::hit` over the tap scene) lands on that very cell — a
/// point something paints over is not a press a finger could make, so it is skipped.
fn day_cells(scene: &Scene, z: &Zone) -> Vec<((f64, f64), Date)> {
    let mut regs = regions::detect_scene(scene, &[]);
    super::snapback::restore_home(&mut regs, scene, None);
    let tap = super::hitscene::for_tap(scene, &regs).unwrap_or_else(|| scene.clone());
    let Some(cal) = regs.iter().find(|g| g.name == "calendar") else { return Vec::new() };
    let top = cal.scroller.top();
    let today = z.local(now_ms());
    let today = Date::new(today.year as i32, today.month as u8, today.day as u8);
    let mut out = Vec::new();
    for (o, r) in crate::scene_build::box_items(scene) {
        if !o.split('>').last().is_some_and(|s| s.starts_with("div.daycell")) || r[3] < 40.0 {
            continue;
        }
        let painted = [r[0] as f64, r[1] as f64 - top, r[2] as f64, r[3] as f64];
        let (cx, cy) = (painted[0] + painted[2] / 2.0, painted[1] + painted[3] / 2.0);
        if regions::hit(&tap, cx, cy).as_deref() != Some(o.as_str()) {
            continue;
        }
        if let Some(Action::DayPopup { date }) = actions::resolve(scene, today, &o, TapGesture::Tap) {
            out.push(((cx, cy), date, o.contains("#currentweek")));
        }
    }
    // The current week's row first: it is the row the grid opens on and the one a finger reaches.
    out.sort_by_key(|c| !c.2);
    out.into_iter().map(|(p, d, _)| (p, d)).collect()
}
