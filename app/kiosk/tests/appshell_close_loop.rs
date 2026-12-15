#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F12 LIVE-LOOP gate — a household app's SHELL close control (`button#<close-id>`) must dismiss
//! the surface through the frame loop.
//!
//! `Session::tap` answers a press from the BODY's painted boxes (`OskHost::hits`), and the app head
//! — the title and the `×` — belongs to the SHELL, not the body. So on 5e4668b the X of the
//! Grocery, Family and Routines surfaces answered nothing on the device (the Chore Wheel, To Do
//! and Maintenance X only worked because those routes happen to paint their own close hit).
//! 1.5.26 binds it directly: `closeLists`/`closeFamilyBoard`/`closeChoreWheel`/`closeRoutines` all
//! hang off the shell's close button (`app-launcher.js:362-370` is the launcher's; the household
//! apps bind theirs in `lists-actions.js`, `family-board.js`, `routines.js`).
//!
//! Driven through `kiosk::run` over the captured dashboard: launcher → Grocery → the painted `×`.
//! Both the tile and the close box come from the SAME builders the loop uses, never a hard-coded
//! pixel.
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::overlay::OverlayKind;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::{load_faces, Replay};
use serde_json::Value;
use tiny_skia::Pixmap;

const VP_W: usize = 1920;

#[derive(Clone, Debug)]
struct Snap {
    t: u64,
    /// Digest of the app/launcher panel's body region (inside every app panel at 1920x1080).
    body: u64,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    snaps: Vec<Snap>,
}

/// A PINNED wall clock (midday, 2026-06-08T17:33Z CDT) so night dim / burn-in / the day rollover cannot
/// change what this case paints: an unpinned host reads `SystemTime::now()` and the same assertions pass
/// in the afternoon and fail after sunset.
const T0_EPOCH_MS: i64 = 1_781_050_400_000;

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                if limit != u64::MAX { self.t = limit; }
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) {
        let d = pm.data();
        let mut body: u64 = 0xcbf2_9ce4_8422_2325;
        for y in (200..900).step_by(3) {
            for x in (300..1600).step_by(3) {
                let o = (y * VP_W + x) * 4;
                for c in 0..3 {
                    body ^= d[o + c] as u64;
                    body = body.wrapping_mul(0x0000_0100_0000_01b3);
                }
            }
        }
        self.snaps.push(Snap { t: self.t, body });
    }
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

fn press(q: &mut Vec<(u64, InputEvent)>, t: u64, x: f64, y: f64) {
    q.push((t, ptr(false, x, y, t)));
    q.push((t + 60, ptr(true, x, y, t + 60)));
}

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// The launcher's tile box for `id`: the C1 builder's own painted `button.app-launcher-tile[i]`
/// (`scene_build::build_launcher_overlay`, the surface the loop opens on `Action::AppLauncher`).
fn tile_box(rp: &mut Replay, id: &str) -> [f64; 4] {
    let build = dashgo_kiosk::scene_build::build_launcher_overlay(&Value::Null, (1920.0, 1080.0), "full", rp);
    let idx = dashgo_kiosk::kiosk::apps::APPS.iter().position(|a| a.id == id).expect("registry id");
    let want = format!(">button.app-launcher-tile[{idx}]");
    let it = build.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.ends_with(&want)))
        .unwrap_or_else(|| panic!("the launcher paints {want}"));
    let [x0, y0, x1, y1] = it.bbox;
    [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64]
}

/// The open app's close box, straight from the session's own overlay (`Session::overlay`'s dismiss
/// rect — the box read back off the painted shell).
fn close_box_of(id: &str, rp: &mut Replay) -> [f64; 4] {
    let s = Session::open(id, Some(1), (1920.0, 1080.0), "full", "basic", rp).unwrap_or_else(|| panic!("{id} mounts a live session"));
    let ov = s.overlay();
    assert_eq!(ov.kind(), OverlayKind::App);
    ov.dismiss().unwrap_or_else(|| panic!("{id} paints a button#{}-close box", id))
}

fn drive(app: &str) -> Vec<Snap> {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        return Vec::new();
    }
    let dir = std::env::var("DASHGO_KIOSK_FONTS").unwrap();
    let mut rp = Replay::new(load_faces(&dir));
    let (tx, ty) = centre(tile_box(&mut rp, app));
    let (cx, cy) = centre(close_box_of(app, &mut rp));
    // `#cblaunch` is `[0,968.5,46,100]` in the captured dashboard (`button.cb-launch#cblaunch[0]`).
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    press(&mut q, 200, 23.0, 1018.0);
    press(&mut q, 900, tx, ty);
    press(&mut q, 1800, cx, cy);
    let mut h = FakeHost { t: 0, queue: q, snaps: Vec::new() };
    let mut src = StaticScene::load(&format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR")))
        .expect("captured dashboard scene");
    let opts = RunOpts { port: Some(1), seconds: Some(2600), scene: None, png: None, messages: None };
    let _ = run(&mut h, &opts, &mut src, None);
    h.snaps
}

fn last_in(snaps: &[Snap], from: u64, to: u64) -> &Snap {
    snaps.iter().rev().find(|s| s.t >= from && s.t < to)
        .unwrap_or_else(|| panic!("no frame in [{from},{to}); presented: {:?}", snaps.iter().map(|s| s.t).collect::<Vec<_>>()))
}

#[test]
fn the_shell_close_control_dismisses_the_grocery_app_through_the_loop() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let snaps = drive("grocery");
    let base = last_in(&snaps, 0, 200).body;
    // The launcher's Grocery tile opened the live app: its paint differs from the dashboard.
    let open = last_in(&snaps, 900, 1800);
    assert_ne!(open.body, base, "the Grocery tile opened the app: {open:?}");
    // THE BUG: the shell's × is the app's own `closeLists` — it must dismiss the surface.
    let closed = last_in(&snaps, 1800, 2600);
    assert_eq!(closed.body, base, "the shell close control must return the dashboard, got {closed:?}");
}
