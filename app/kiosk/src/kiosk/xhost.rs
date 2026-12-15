//! The X backend for the loop: a fullscreen override-redirect window presented through
//! MIT-SHM, the XI2 input pump, and a blocking `poll(2)` on the connection fd so an idle
//! kiosk sleeps in the kernel instead of spinning on `poll_for_event`.
//!
//! S5b: the scene comes from the LIVE builder for the actual screen size (nearest captured
//! style table) unless `--scene FILE` asks for a captured display list.
use std::os::unix::io::AsRawFd;
use std::time::Instant;

use tiny_skia::Pixmap;
use x11rb::connection::Connection;

use super::frame::{RunOpts, run};
use super::host::{Host, Loader, SceneSource};
use super::scene::{LiveScene, StaticScene, fixtures_dir};
use super::summary::Summary;
use crate::input::device::InputSource;
use crate::input::xevents::InputEvent;
use crate::{data, x11};

/// Open the kiosk window on `$DISPLAY`, pick the scene source, and run the loop until
/// `opts.seconds` (None = until killed).
pub fn run_x(opts: &RunOpts) -> Summary {
    let mut x = x11::open_x11(true);
    x11::shm_attach(&mut x);
    let src = InputSource::new(&x); // negotiates XI2 and selects the input masks on the window
    let vp = (x.root_w as u32, x.root_h as u32);
    let loader: Option<Loader> = opts.port.map(|p| {
        let l: Loader = std::sync::Arc::new(move || data::load_dashboard(p));
        l
    });
    let (mut source, scene): (Box<dyn SceneSource>, String) = match &opts.scene {
        Some(path) => match StaticScene::load(path) {
            Ok(s) => (Box::new(s), format!("static {path}")),
            Err(e) => {
                eprintln!("SCENE --scene unavailable ({e}); using the live builder");
                live_or_empty(vp)
            }
        },
        None => live_or_empty(vp),
    };
    println!("SCENE source={scene}");
    // S6p: an optional live `STATS` line (frames / CPU / RSS) for the dev device session
    // runner's `status`; off unless DASHGO_KIOSK_STATS_MS is set (the exit summary stays
    // the authoritative report).
    let stats_ms = std::env::var("DASHGO_KIOSK_STATS_MS").ok()
        .and_then(|v| v.parse::<u128>().ok()).filter(|v| *v > 0);
    let mut host = XHost {
        x, src, t0: Instant::now(), frames: 0, stats_ms,
        next_stats: stats_ms.unwrap_or(0), cpu0_ms: proc_cpu_ms(), x_dead: false,
    };
    let mut sum = run(&mut host, opts, source.as_mut(), loader);
    sum.scene = scene;
    sum
}

/// The live builder for this screen, else an empty frame (never a capture: synthetic data only).
fn live_or_empty(vp: (u32, u32)) -> (Box<dyn SceneSource>, String) {
    match LiveScene::load(vp, &fixtures_dir()) {
        Ok(l) => {
            let info = format!("live {}", l.info);
            (Box::new(l), info)
        }
        Err(e) => {
            eprintln!("SCENE live builder unavailable ({e}); the frame stays empty");
            (Box::new(StaticScene::empty()), "empty frame".into())
        }
    }
}

struct XHost {
    x: x11::X11,
    src: InputSource,
    t0: Instant,
    /// frames presented with at least one damage rect (the live STATS counter)
    frames: usize,
    stats_ms: Option<u128>,
    next_stats: u128,
    cpu0_ms: Option<u64>,
    /// FX28: a present found the X connection gone (the loop then leaves with status 0)
    x_dead: bool,
}

impl Host for XHost {
    fn now_ms(&self) -> u64 { self.t0.elapsed().as_millis() as u64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let fd = self.x.conn.stream().as_raw_fd();
        // FX24: the event-map worker's wake pipe, if it has one. Polling a second fd costs
        // nothing here and turns the lane's 100 ms hand-off poll into an immediate wake.
        let wake = super::evmap_wake::read_fd();
        let deadline = timeout_ms.map(|ms| Instant::now() + std::time::Duration::from_millis(ms));
        loop {
            let evs = self.src.pump(&self.x);
            if !evs.is_empty() {
                let _ = self.x.conn.flush();
                return evs;
            }
            let wait = match deadline {
                Some(d) => {
                    let now = Instant::now();
                    if now >= d { return Vec::new(); }
                    (d - now).as_millis().max(1) as i32
                }
                None => -1, // block until the server has something for us
            };
            let mut p = [libc::pollfd { fd, events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: wake.unwrap_or(-1), events: libc::POLLIN, revents: 0 }];
            let n = if wake.is_some() { 2 } else { 1 };
            // SAFETY: `p` holds exactly `n` initialised `pollfd`s.
            let rc = unsafe { libc::poll(p.as_mut_ptr(), n, wait) };
            if rc > 0 && p[1].revents & libc::POLLIN != 0 {
                // A map answer landed while we waited: drain the byte and return "a wake with no
                // input" — the frame step then picks the lane up in this iteration.
                super::evmap_wake::drain();
                return Vec::new();
            }
        }
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        // FX28: EVERY X call on the present path can find the connection gone between the input
        // pump and here. A lost X is a NORMAL end (FX7's `Host::alive()` rule): say so once, latch
        // it, and let the loop leave through its shutdown tail with status 0.
        for rc in rects {
            if !x11::present_checked(&mut self.x, pm, rc[0], rc[1], rc[2], rc[3]) { return self.x_lost(); }
        }
        self.presented(!rects.is_empty());
    }

    fn present_shifted(&mut self, pm: &Pixmap, dst: &[[i32; 4]], off: (i32, i32), bg: [u8; 4]) -> bool {
        if !x11::has_shm(&self.x) { return false; } // the PutImage fallback keeps the in-place shift
        for d in dst {
            if x11::present_shifted_checked(&mut self.x, pm, *d, off, bg) == Some(false) { self.x_lost(); return true; }
        }
        self.presented(!dst.is_empty());
        true
    }

    fn cpu_ms(&self) -> Option<u64> { proc_cpu_ms() }
    fn mem_kb(&self) -> Option<(u64, u64)> { proc_mem_kb() }
    /// FX7-T3: the pump latched a dead X connection; the loop's next iteration exits cleanly
    /// through the normal shutdown tail (no `process::exit` from the input path).
    /// FX28: the PRESENT path latches the same fact (`x_dead`) — one rule, one exit.
    fn alive(&self) -> bool { !self.src.conn_lost && !self.x_dead }
}

impl XHost {
    /// The tail every present shares: flush, count the frame, and the periodic `STATS` line.
    fn presented(&mut self, any: bool) {
        if self.x.conn.flush().is_err() { return self.x_lost(); }
        if !any { return; }
        self.frames += 1;
        let Some(ms) = self.stats_ms else { return };
        let t = self.t0.elapsed().as_millis();
        if t < self.next_stats { return; }
        self.next_stats = t + ms;
        let cpu = proc_cpu_ms().unwrap_or(0).saturating_sub(self.cpu0_ms.unwrap_or(0));
        let (rss, hwm) = proc_mem_kb().unwrap_or((0, 0));
        println!("STATS t={t}ms frames={} cpu_ms={cpu} rss_kb={rss} hwm_kb={hwm}", self.frames);
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
}

impl XHost {
    /// A present found the connection gone: one log line, latch, and the loop leaves with status 0.
    fn x_lost(&mut self) {
        if !self.x_dead { eprintln!("X connection closed at present — exiting"); }
        self.x_dead = true;
    }
}

/// Process CPU time (utime + stime) in ms; CLK_TCK is 100 on every target we build.
fn proc_cpu_ms() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let rest = &stat[stat.rfind(')')? + 1..];
    let f: Vec<&str> = rest.split_whitespace().collect();
    let ticks: u64 = f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
    Some(ticks * 10)
}

/// (VmRSS, VmHWM) in kB.
fn proc_mem_kb() -> Option<(u64, u64)> {
    let st = std::fs::read_to_string("/proc/self/status").ok()?;
    let get = |k: &str| st.lines().find(|l| l.starts_with(k))
        .and_then(|l| l.split_whitespace().nth(1)).and_then(|v| v.parse::<u64>().ok());
    Some((get("VmRSS:")?, get("VmHWM:")?))
}
