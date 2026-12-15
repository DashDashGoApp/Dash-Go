//! The two seams that let the frame loop run without X: `Host` (present + block for
//! input) and `Loader` (one dashboard data fetch). Everything the loop needs from the
//! outside world goes through them, so the headless test swaps in a fake host/loader.
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use tiny_skia::Pixmap;

use crate::data::DashboardData;
use crate::input::xevents::InputEvent;
use crate::render::Scene;

/// The presentation + input backend. The loop never busy-waits: `wait_input` is the
/// only place it blocks, and it must not burn CPU while waiting.
pub trait Host {
    /// Monotonic milliseconds since the host started (the loop's own clock).
    fn now_ms(&self) -> u64;
    /// Block until input arrives or `timeout_ms` (None = until input); return the decoded
    /// events, empty on timeout. Must not present or repaint anything.
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent>;
    /// Put these damage rects of `pm` on the screen and flush the connection.
    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]);
    /// FX101: present the burn-in-SHIFTED frame at destination rects `dst` — each pixel `p` shows
    /// `pm(p - off)`, or `bg` off the frame — without moving `pm`. `false` = this host cannot, and the
    /// caller shifts the frame in place and calls [`Host::present`] (the definition every pixel gate
    /// and test host is written against).
    fn present_shifted(&mut self, _pm: &Pixmap, _dst: &[[i32; 4]], _off: (i32, i32), _bg: [u8; 4]) -> bool { false }
    /// Wall-clock epoch milliseconds (Unix ms) for the text the loop renders — the clock.
    /// The default reads the system clock; a test host drives it with a virtual clock so a
    /// tick test can step whole seconds without sleeping.
    fn epoch_ms(&self) -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64).unwrap_or(0)
    }
    /// Process CPU time consumed so far, ms (None = not measurable, e.g. a fake host).
    fn cpu_ms(&self) -> Option<u64> { None }
    /// (resident, peak resident) kilobytes, if the platform exposes it.
    fn mem_kb(&self) -> Option<(u64, u64)> { None }
    /// FX7-T3: false when the display connection is gone — the loop then leaves normally instead
    /// of hammering (or panicking on) a dead backend. A fake host is always alive.
    fn alive(&self) -> bool { true }
}

pub type Loader = Arc<dyn Fn() -> DashboardData + Send + Sync>;

/// The scene-builder seam: turn ONE dashboard load into the display list the loop paints. The
/// live implementation is `scene_build::build_dashboard`; `--scene` and the tests plug in a
/// static one. `epoch_ms` is the wall clock the clock text is built for.
pub trait SceneSource {
    /// The scene for `data` at `epoch_ms` (Unix ms), and how long the build took in ms.
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64);
    /// G2: the scene for `data` rebuilt SECTIONWISE — only the sections whose fingerprint moved
    /// are rebuilt; `dirty` lists each rebuilt section's name and damage rect (canvas px,
    /// unclamped). `None` = the source cannot do it; the loop falls back to `build` + a full
    /// repaint. The spliced scene must be item-identical to what `build` would produce.
    fn refresh(&mut self, _data: &DashboardData, _epoch_ms: i64) -> Option<Refresh> { None }
    /// F3g-trigger: the S2 style table this source paints with, when it has one (`LiveScene`
    /// does). The day popup resolves its theme tokens off it; a static capture has none, so its
    /// popups stay unopened and the loop keeps the `ACTION ... (emitted)` line.
    fn styles(&self) -> Option<&crate::visual::styles::StyleTable> { None }
}

/// One G2 incremental rebuild: the spliced scene, its build ms, and the dirty sections.
pub struct Refresh {
    pub scene: Scene,
    pub ms: f64,
    pub dirty: Vec<(&'static str, [f32; 4])>,
}

/// One finished background fetch.
pub struct Fetched {
    pub data: DashboardData,
    /// Wall time the fetch took (the loop reports it; frames never waited for it).
    pub ms: u64,
}

/// Start one fetch on its own thread and return the channel it answers on. The frame loop
/// picks the result up on a later wake, so HTTP latency never stalls a frame.
pub fn spawn_fetch(loader: &Loader) -> Receiver<Fetched> {
    let (tx, rx) = channel();
    let l = Arc::clone(loader);
    std::thread::spawn(move || {
        let t = std::time::Instant::now();
        let data = l();
        let _ = tx.send(Fetched { data, ms: t.elapsed().as_millis() as u64 });
    });
    rx
}

/// True when a fetched payload carries at least one usable section. A total failure (every
/// source down, nothing typed) keeps the LAST scene on screen instead of blanking the dashboard.
pub fn usable(d: &DashboardData) -> bool {
    // `Settings::default()` keeps an EMPTY object raw, so "is an object" is not enough.
    d.settings.raw.as_object().is_some_and(|m| !m.is_empty())
        || !d.events.events.is_empty()
        || !d.weather.raw.is_null()
}

/// `$DASHGO_KIOSK_FONTS`, else the device layout (`$HOME/dashboard/ui/fonts`).
pub fn fonts_dir() -> String {
    std::env::var("DASHGO_KIOSK_FONTS")
        .or_else(|_| std::env::var("HOME").map(|h| format!("{h}/dashboard/ui/fonts")))
        .unwrap_or_else(|_| "ui/fonts".into())
}
