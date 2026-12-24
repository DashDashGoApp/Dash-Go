#![cfg(dashgo_scenes)] // needs fixtures/visual/scenes (not published; see build.rs)
//! The console inside the real frame loop: opened from the dashboard, pressed, typed into and
//! dragged with timed input events, with every presented frame kept.
mod cx_stub;
use cx_stub::{open, replay, tap_tag, Stub};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{run, Host, RunOpts, StaticScene};
use serde_json::json;
use tiny_skia::Pixmap;

const MOON: (f64, f64) = (92.0, 1018.5);
type Q = Vec<(u64, InputEvent)>;

struct Shot {
    t: u64,
    px: Vec<u8>,
    rects: Vec<[i32; 4]>,
}

/// Waits in real time, so the loopback server's answers land where they would on a device.
struct Glass {
    t: u64,
    q: Q,
    end: u64,
    shots: Vec<Shot>,
}

impl Host for Glass {
    fn now_ms(&self) -> u64 {
        self.t
    }
    fn epoch_ms(&self) -> i64 {
        cx_stub::NOW + self.t as i64
    }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(self.end, |ms| self.t.saturating_add(ms)).min(self.end);
        let to = self.q.first().map_or(limit, |(t, _)| (*t).min(limit)).max(self.t);
        std::thread::sleep(std::time::Duration::from_millis(to - self.t));
        self.t = to;
        let n = self.q.iter().take_while(|(t, _)| *t <= self.t).count();
        self.q.drain(..n).map(|(_, e)| e).collect()
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.shots.push(Shot { t: self.t, px: pm.data().to_vec(), rects: rects.to_vec() });
    }
}

fn touch(q: &mut Q, t: u64, held: u64, r: [f64; 4]) {
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    q.push((t, InputEvent::TouchBegin { id: 0, x, y, t_ms: t }));
    q.push((t + held, InputEvent::TouchEnd { id: 0, x, y, t_ms: t + held }));
}

/// Where each of `tags` is painted once the ones before it have been pressed.
fn places(edit: fn(&mut serde_json::Value), tags: &[&str]) -> Vec<[f64; 4]> {
    let (stub, mut rp) = (Stub::with(edit), replay());
    let mut s = open(&stub, (1920.0, 1080.0), &mut rp);
    tags.iter()
        .map(|t| {
            let r = s.control_build.as_ref().unwrap().hits.iter().rfind(|h| h.tag == *t).unwrap_or_else(|| panic!("no {t}")).rect;
            tap_tag(&mut s, &mut rp, t);
            r
        })
        .collect()
}

fn drive(stub: &Stub, more: Q, end: u64) -> Vec<Shot> {
    let mut q: Q = Vec::new();
    for i in 0..3u64 {
        touch(&mut q, 100 + i * 180, 60, [MOON.0, MOON.1, 0.0, 0.0]);
    }
    q.extend(more);
    let mut h = Glass { t: 0, q, end, shots: Vec::new() };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"))).expect("scene");
    let _ = run(&mut h, &RunOpts { port: Some(stub.port), seconds: Some(end), scene: None, png: None, messages: None }, &mut src, None);
    h.shots
}

fn at(shots: &[Shot], t: u64) -> &Shot {
    shots.iter().rfind(|s| s.t <= t).expect("a frame")
}

fn px(s: &Shot, x: f64, y: f64) -> [u8; 3] {
    let o = (y as usize * 1920 + x as usize) * 4;
    [s.px[o], s.px[o + 1], s.px[o + 2]]
}

/// One tag per kind of control: a tab, a list entry, a plain button.
#[test]
fn a_press_is_seen_at_once_and_clears_after_the_release() {
    let tags = ["tab:calendars", "nav:calendars/data", "cal:cache:rebuild"];
    let r = places(|_| {}, &tags);
    let stub = Stub::start();
    let mut q = Vec::new();
    for (i, r) in r.iter().enumerate() {
        touch(&mut q, 1_500 + 1_500 * i as u64, 300, *r);
    }
    let shots = drive(&stub, q, 6_500);
    for (i, r) in r.iter().enumerate() {
        let t = 1_500 + 1_500 * i as u64;
        let (x, y) = (r[0] + 9.0, r[1] + r[3] / 2.0);
        let held = shots.iter().find(|s| s.t >= t && s.t < t + 100).unwrap_or_else(|| panic!("{}: no frame for the press", tags[i]));
        assert_ne!(px(held, x, y), px(at(&shots, t - 1), x, y), "{} shows nothing while held", tags[i]);
        for d in &held.rects {
            assert!(d[0] as f64 >= r[0] - 3.0 && d[1] as f64 >= r[1] - 3.0 && d[2] as f64 <= r[0] + r[2] + 3.0 && d[3] as f64 <= r[1] + r[3] + 3.0, "{}: repainted {d:?}, not just {r:?}", tags[i]);
        }
        assert_ne!(px(at(&shots, t + 1_200), x, y), px(held, x, y), "{} stayed pressed", tags[i]);
    }
    assert!(stub.posts().iter().any(|(p, b)| p == "/api/cache/rebuild" && b == r#"{"force":true}"#), "the write went out: {:?}", stub.posts());
}

#[test]
fn a_name_is_typed_and_sent_through_the_loop() {
    let tags = ["tab:control", "nav:control/people", "osk:people:add", "osk:key:a", "osk:key:b", "set:people:add"];
    let r = places(|_| {}, &tags);
    let stub = Stub::start();
    let mut q = Vec::new();
    for (i, r) in r.iter().enumerate() {
        touch(&mut q, 1_500 + 400 * i as u64, 60, *r);
    }
    drive(&stub, q, 4_500);
    assert!(stub.posts().iter().any(|(p, b)| p == "/api/household/people" && b.contains(r#""name":"Ab""#)), "{:?}", stub.posts());
}

/// Eight moves that arrive together are one frame, the same one eight separate frames end on.
#[test]
fn a_burst_of_drag_events_is_one_frame() {
    fn many(r: &mut serde_json::Value) {
        r["/api/calendars/manage"]["calendars"] = json!((0..60).map(|i| json!({ "name": format!("Calendar number {i}"), "url": format!("calendars/c{i}.ics"), "color": "#7fc4c4", "kind": "local", "enabled": true })).collect::<Vec<_>>());
    }
    let tab = places(many, &["tab:calendars"])[0];
    let go = |every: u64| {
        let stub = Stub::with(many);
        let mut q = Vec::new();
        touch(&mut q, 1_500, 60, tab);
        let (x, y) = (1_200.0, 900.0);
        q.push((3_000, InputEvent::TouchBegin { id: 7, x, y, t_ms: 3_000 }));
        for i in 1..=8u64 {
            let t = 3_001 + every * i;
            q.push((t, InputEvent::TouchUpdate { id: 7, x, y: y - 12.0 * i as f64, t_ms: t }));
        }
        drive(&stub, q, 3_700)
    };
    let (one, spread) = (go(0), go(40));
    let n = |s: &[Shot]| s.iter().filter(|s| s.t > 3_000 && !s.rects.is_empty() && s.rects.iter().any(|r| r[3] - r[1] > 400)).count();
    assert_eq!(n(&one), 1, "the burst");
    assert!(n(&spread) >= 7, "one by one: {}", n(&spread));
    assert_ne!(at(&one, 2_999).px, one.last().unwrap().px, "the page moved");
    let page = |s: &Shot| (150..1_000).flat_map(|y| s.px[(y * 1920 + 700) * 4..(y * 1920 + 1_700) * 4].to_vec()).collect::<Vec<u8>>();
    assert!(page(one.last().unwrap()) == page(spread.last().unwrap()), "both ways end on the same picture");
}
