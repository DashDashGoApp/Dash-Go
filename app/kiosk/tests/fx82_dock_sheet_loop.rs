//! FX82 gate — the FIT DOCK SHEET through the REAL LOOP (`kiosk::run` over a `LiveScene` built at a
//! dock-eligible viewport), in both dock states:
//!
//! * 1000x540 (`dense` → `#app.fit-dock-weather`): the inline `#fitdock-weather-toggle` inside
//!   `#weather` is the only way in;
//! * 800x480 (`min` → `#app.fit-stack`): the `#fitdocktabs` pill's `Agenda`/`Weather` buttons.
//!
//! What the loop must do with each press (1.5.26's `dashboard-fit.js:231-298`): OPEN the sheet over
//! the dashboard, SCROLL its body under a wheel notch (`#fitdockbody{overflow:hidden}` +
//! `[data-scroll-policy=hot-list]`), and CLOSE on `Escape` or a backdrop tap with the dashboard
//! back exactly as it was. These are the end-to-end claims the F23-2/F23-3 merge had never been
//! driven through: the sheet's slot, `surfpaint`'s base scene, the layer hold for the moved source
//! and the frame's damage all have to agree.
//!
//! Harness: the shipped `kiosk::run` with a fake host; presses and the wheel go in through the
//! loop's own `Host::wait_input`. The `LiveScene` is loaded at the DOCK viewport, so the frame the
//! loop paints carries that viewport's `#app` grid and control boxes (the loop's own pixmap is the
//! device size, 1920x1080 — the sheet is centred in it, which is what a modal does).
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{Settings, Weather};
use dashgo_kiosk::input::keys::KeyEvent;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::Scene;
use tiny_skia::Pixmap;

/// `2026-06-10T00:13:20Z` — mid-morning in the device zone (no night dim, no day rollover).
const T0: i64 = 1_781_050_400_000;

/// `DASHGO_KIOSK_STATE_DIR` and the message-options global are process-wide: one run at a time.
static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

fn fixtures() -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual") }
fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-fx82-{tag}-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

/// The synthetic dashboard: the fixtures' own weather (so the dock decision really docks) with every
/// refresh interval an hour out — inside a run only the loop's own work can present.
fn data() -> DashboardData {
    let p = fixtures().join("payload/dash.json");
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).expect("payload")).expect("json");
    let mut d = DashboardData::default();
    d.weather = Weather::from_value(&v["wx"]);
    d.settings = Settings::from_value(&serde_json::json!({
        "profile": "balanced", "showSeconds": false, "clock24": true,
        "complimentSeconds": 3600, "complimentMaxSeconds": 3600,
        "refreshCalMinutes": 600, "refreshWxMinutes": 600,
    }));
    d.events.raw = serde_json::json!({ "events": [] });
    d
}

/// One presented frame.
struct Pres { t: u64, full: bool, px: Vec<u8> }

type Q = Vec<(u64, InputEvent)>;

struct FakeHost {
    t: u64,
    q: Q,
    pres: Vec<Pres>,
    /// the next time the operator wants a look-in
    att: Option<u64>,
    hook: Option<Box<dyn FnMut(u64, &mut Q) -> Option<u64>>>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0 + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let mut limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
        let mut out = Vec::new();
        loop {
            if let Some(h) = self.hook.as_mut() {
                self.att = h(self.t, &mut self.q);
                if let Some(a) = self.att { limit = limit.min(a.max(self.t + 1)); }
            }
            while self.q.first().is_some_and(|(t, _)| *t <= self.t) {
                out.push(self.q.remove(0).1);
            }
            match self.q.first().map(|(t, _)| *t) {
                Some(at) if at <= limit => { self.t = at; }
                _ => break,
            }
        }
        if out.is_empty() {
            std::thread::sleep(std::time::Duration::from_micros(200));
            if limit != u64::MAX { self.t = limit; }
        }
        out
    }
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.pres.push(Pres { t: self.t, full: rects.len() == 1 && rects[0] == [0, 0, pm.width() as i32, pm.height() as i32], px: pm.data().to_vec() });
    }
}

fn press(q: &mut Q, t: u64, x: f64, y: f64) {
    q.push((t, InputEvent::PointerDown { button: 1, x, y, t_ms: t }));
    q.push((t + 30, InputEvent::PointerUp { button: 1, x, y, t_ms: t + 30 }));
}

/// The pixel bytes of `rect` in a whole-frame dump.
fn crop(px: &[u8], w: usize, rect: [i32; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    for y in rect[1].max(0)..rect[3] {
        let o = (y as usize * w + rect[0].max(0) as usize) * 4;
        out.extend_from_slice(&px[o..o + (rect[2] - rect[0].max(0)) as usize * 4]);
    }
    out
}

/// The `#app` dock classes the built scene resolved — read off the controls it painted.
fn classes(sc: &Scene) -> (bool, bool) {
    let has = |needle: &str| sc.items.iter().any(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle)));
    (has("button.fitdock-inline-toggle#fitdock-weather-toggle[0]"), has("nav#fitdocktabs[0]"))
}

fn box_of(sc: &Scene, needle: &str) -> [f32; 4] {
    sc.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains(needle)))
        .map(|i| i.bbox).unwrap_or_else(|| panic!("the built scene paints {needle}"))
}

/// Drive one dock viewport: press `control`, wheel the sheet's body, then close with `close`.
/// Returns the presents plus the panel/body rects the sheet occupies in the loop's frame.
fn drive(tag: &str, vp: (u32, u32), control: &str, wheel: bool, close: Close) -> (FakeHost, dashgo_kiosk::kiosk::summary::Summary) {
    let _guard = serial();
    let dir = tmpdir(tag);
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &dir) };
    let d = data();
    let mut src = LiveScene::load(vp, &fixtures()).expect("live scene source");
    let (sc, _) = src.build(&d, T0);
    let want = if vp.0 == 1000 { (true, false) } else { (false, true) };
    assert_eq!(classes(&sc), want, "{tag}: the {vp:?} build resolves the dock state this gate drives");
    let c = box_of(&sc, control);
    let (cx, cy) = ((c[0] + c[2]) as f64 / 2.0, (c[1] + c[3]) as f64 / 2.0);

    let (panel, body) = sheet_rects();
    let (bx, by) = (((body[0] + body[2]) / 2) as f64, ((body[1] + body[3]) / 2) as f64);
    let (mut did_open, mut did_wheel, mut did_close) = (false, false, false);
    let mut h = FakeHost { t: 0, q: Vec::new(), pres: Vec::new(), att: None, hook: Some(Box::new(move |now: u64, q: &mut Q| -> Option<u64> {
        if !did_open {
            if now < 1_000 { return Some(1_000); }
            press(q, now, cx, cy);
            did_open = true;
            return Some(2_500);
        }
        if !did_wheel {
            if now < 2_500 { return Some(2_500); }
            if wheel { for _ in 0..3 { q.push((now, InputEvent::Wheel { x: bx, y: by, up: false })); } }
            did_wheel = true;
            return Some(4_500);
        }
        if !did_close {
            if now < 4_500 { return Some(4_500); }
            match close {
                Close::Escape => q.push((now, InputEvent::Key { key: KeyEvent::synthetic("Escape"), down: true })),
                Close::Backdrop => press(q, now, 8.0, 8.0),
            }
            did_close = true;
        }
        None
    })) };
    let dd = d.clone();
    let loader: Loader = Arc::new(move || dd.clone());
    let opts = RunOpts { port: None, seconds: Some(6_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    (h, sum)
}

/// The sheet's panel and body in the loop's own frame (1920x1080): `#fitdocksheet{padding:
/// clamp(10px,3vw,28px)}`, `#fitdockpanel{width:min(760px,100%);height:min(92vh,860px)}` centred on
/// the padded area, a 1 px border, `#fitdockhead{min-height:62px;padding:12px}` + the 46 px close.
fn sheet_rects() -> ([i32; 4], [i32; 4]) {
    let (pw, ph) = (760.0f32, (1080.0f32 * 0.92).min(860.0));
    let (px, py) = ((1920.0 - pw) / 2.0, ((1080.0 - ph) / 2.0).max(28.0));
    let panel = [px as i32, py as i32, (px + pw) as i32, (py + ph) as i32];
    let body = [px as i32 + 1, py as i32 + 72, (px + pw) as i32 - 1, (py + ph) as i32 - 1];
    (panel, body)
}

#[derive(Clone, Copy)]
enum Close { Escape, Backdrop }

/// The three moves, checked against the presents of one run: the sheet covers the dashboard, a wheel
/// notch moves its body, and closing gives the dashboard back BYTE FOR BYTE.
fn check(tag: &str, h: &FakeHost, panel: [i32; 4], body: [i32; 4], expect_scroll: bool) {
    let w = 1920;
    // The state the sheet opens over: the last frame before the press (the boot frame predates the
    // data arrival, and that arrival legitimately repainted the dashboard).
    let pre = h.pres.iter().filter(|p| p.t < 1_000).last().unwrap_or_else(|| panic!("{tag}: nothing was presented before the press")).px.clone();
    let at = |from: u64, to: u64| -> Vec<&Pres> { h.pres.iter().filter(|p| p.t >= from && p.t < to).collect() };
    let shows = |p: &Pres, r: [i32; 4], base: &[u8]| crop(&p.px, w, r) != crop(base, w, r);
    let opened = at(1_000, 2_500).into_iter().find(|p| shows(p, panel, &pre))
        .unwrap_or_else(|| panic!("{tag}: no frame after the press shows the sheet over the dashboard (presents: {:?})", h.pres.iter().map(|p| p.t).collect::<Vec<_>>()));
    let opened = opened.px.clone();
    if expect_scroll {
        let scrolled = at(2_500, 4_500).into_iter().find(|p| shows(p, body, &opened))
            .unwrap_or_else(|| panic!("{tag}: the wheel did not move the sheet's body (presents: {:?})", h.pres.iter().map(|p| p.t).collect::<Vec<_>>()));
        assert_ne!(scrolled.px, opened, "{tag}: the body moved");
    }
    let closed = at(4_500, u64::MAX);
    assert!(!closed.is_empty(), "{tag}: nothing was presented after the close");
    assert!(closed.iter().any(|p| p.px == pre), "{tag}: closing must give the dashboard back byte for byte");
}

#[test]
fn the_dense_dock_opens_scrolls_and_escapes_back_to_the_dashboard() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let (h, sum) = drive("dense", (1000, 540), "button.fitdock-inline-toggle#fitdock-weather-toggle[0]", true, Close::Escape);
    assert_eq!(sum.panics, 0, "no frame panicked");
    let (panel, body) = sheet_rects();
    check("dense/escape", &h, panel, body, true);
}

#[test]
fn the_stack_tab_opens_scrolls_and_a_backdrop_tap_returns_the_dashboard() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let (h, sum) = drive("stack-agenda", (800, 480), "button#fitdock-agenda-tab[0]", false, Close::Backdrop);
    assert_eq!(sum.panics, 0, "no frame panicked");
    let (panel, body) = sheet_rects();
    check("stack/agenda+backdrop", &h, panel, body, false);
}

/// The stack's OTHER tab: `#fitdock-weather-tab` opens the weather sheet, whose body IS the 16-day
/// list — the one surface in this dock state that scrolls. Closed with `Escape`.
#[test]
fn the_stack_weather_tab_opens_scrolls_and_escapes_back_to_the_dashboard() {
    let Ok(_) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: DASHGO_KIOSK_FONTS unset"); return };
    let (h, sum) = drive("stack-weather", (800, 480), "button#fitdock-weather-tab[1]", true, Close::Escape);
    assert_eq!(sum.panics, 0, "no frame panicked");
    let (panel, body) = sheet_rects();
    check("stack/weather+escape", &h, panel, body, true);
}
