//! The run summary: what `dashgo-kiosk run` prints at exit (frames, frame-time
//! percentiles, scene build times, every logged tap with its owner key, scroll positions,
//! data loads, idle CPU and RSS). The Xvfb test reads these lines.
//!
//! The tap LOGIN lived in `frame.rs` until the F3g-trigger chunk (the loop is at its line cap):
//! it is pure bookkeeping over the two `TapMachine`s, so it lives with the summary that reports it.
use crate::input::tap::{Gesture, TapCtx, TapMachine};
use crate::input::xevents::InputEvent;
use crate::render::Scene;

use super::regions;

pub struct TapLog {
    pub x: f64,
    pub y: f64,
    pub owner: Option<String>,
    pub t_ms: u64,
}

/// FX45: the tap log keeps the most recent taps only.
pub const TAP_LOG_CAP: usize = 512;
/// FX45: frame-time samples kept for the percentiles (the most recent ones).
pub const FRAME_SAMPLES_CAP: usize = 8192;

/// FX45: the per-frame work-time samples, BOUNDED. Every presented frame pushes one; the native
/// kiosk is never recycled, so an unbounded `Vec` grew ~0.7 MB a day at one frame a second (and its
/// doubling capacity up to twice that) — a slow RSS creep read only by the exit report.
#[derive(Default, Clone, Debug)]
pub struct Samples(Vec<f64>);

impl Samples {
    pub fn push(&mut self, v: f64) {
        if self.0.len() >= FRAME_SAMPLES_CAP { self.0.drain(..FRAME_SAMPLES_CAP / 2); }
        self.0.push(v);
    }
    pub fn len(&self) -> usize { self.0.len() }
    pub fn is_empty(&self) -> bool { self.0.is_empty() }
    pub fn as_slice(&self) -> &[f64] { &self.0 }
}

#[derive(Default)]
pub struct Summary {
    /// frames that presented at least one damage rect
    pub frames: usize,
    /// work time per presented frame (repaint + present call), ms
    pub frame_ms: Samples,
    pub taps: Vec<TapLog>,
    /// (region, scrollTop, max scroll) at exit
    pub scrolls: Vec<(&'static str, f64, f64)>,
    pub clock_ticks: usize,
    /// P3: frames presented WITHOUT a repaint (the minute pass moved only the pixel shift).
    pub present_only: usize,
    /// F27b-3 witness: how many times the once-a-minute pass actually RAN (1.5.26's
    /// `visualMinute`, `boot.js:110-123`). While the chalkboard is focus-active it is parked
    /// (`map-interactive.js:21-28`), so a visit that straddles two minutes still counts ONE pass —
    /// the catch-up — and a per-missed-minute flush would be visible here.
    pub minute_passes: usize,
    /// compliment-lane rotations started (the A09 fade)
    pub msg_swaps: usize,
    /// texts the picker put on screen, in order (G6b evidence; capped at 400)
    pub msg_texts: Vec<String>,
    /// what is on screen: the live builder (`live ...`) or a `--scene` capture
    pub scene: String,
    /// scene build times (startup + every rebuild), ms
    pub builds: Vec<f64>,
    pub rebuilds: usize,
    /// data arrivals whose load produced nothing usable (the last scene was kept)
    pub data_kept: usize,
    /// Consecutive loads whose WEATHER source failed (0 after a good one): the retry backoff's
    /// step, `loadWeather._retry` in 1.5.26 (`weather.js:68-69`). See `refresh::weather_retry_ms`.
    pub wx_retry: u32,
    pub data_loads: usize,
    pub data_errors: usize,
    pub first_data_ms: Option<u64>,
    pub last_input_ms: Option<u64>,
    pub elapsed_ms: u64,
    // CPU accounting (process ticks at start / at the last input / at exit)
    pub cpu_start_ms: Option<u64>,
    pub cpu_input_ms: Option<u64>,
    pub cpu_end_ms: Option<u64>,
    pub rss_kb: Option<u64>,
    pub hwm_kb: Option<u64>,
    // T6-wire display sleep: 60 s evaluations run, suspends driven, resumes driven.
    pub ds_ticks: usize,
    pub ds_suspends: usize,
    pub ds_resumes: usize,
    /// FX28: frame steps that panicked and were CONTAINED (the loop logged them and ran on)
    pub panics: usize,
    /// FX28: the panic-storm policy fired (`panic_guard`): the run must exit non-zero
    pub panic_limit: bool,
    /// FX28: every line the panic guard wrote (empty on a clean run — the session log has them too)
    pub panic_lines: Vec<String>,
}

impl Summary {
    /// Nearest-rank percentile of the frame times (`p` in 0..=1).
    pub fn pct(&self, p: f64) -> f64 {
        if self.frame_ms.is_empty() { return 0.0; }
        let mut v = self.frame_ms.as_slice().to_vec();
        v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        v[((v.len() as f64 - 1.0) * p).round() as usize]
    }

    /// S5d: log every recognised tap of this event with its hit-tested owner key (pointer and
    /// touch recognisers both feed the one log). FX19: the hit test consults the scene as PAINTED
    /// (`hitscene::for_tap` — region items at their live scroll tops), the same one the router
    /// binds, so a logged `TAP` line names the element the finger was over after a scroll.
    pub fn log_taps(&mut self, cur: &Scene, regs: &[regions::Region], ev: &InputEvent, ptr: &mut TapMachine, touch: &mut TapMachine) {
        // A tap is registered on the RELEASE (`tap.js:110`), so only a release can need the scene.
        // FX45: the painted-scene rebuild (a whole-scene clone while any region is scrolled) runs
        // only when a release actually RECOGNISED a tap, not on every release; the log is bounded
        // (the kiosk runs for weeks — it was a per-tap leak read only at exit).
        let mut scrolled: Option<Option<Scene>> = None;
        for g in ptr.handle(ev, &TapCtx::LIVE).into_iter().chain(touch.handle(ev, &TapCtx::LIVE)) {
            if let Gesture::Tap { x, y, t_ms, .. } = g {
                let sc = scrolled.get_or_insert_with(|| super::hitscene::for_tap(cur, regs)).as_ref().unwrap_or(cur);
                if self.taps.len() >= TAP_LOG_CAP { self.taps.drain(..TAP_LOG_CAP / 2); }
                self.taps.push(TapLog { x, y, owner: regions::hit(sc, x, y), t_ms: t_ms.max(0) as u64 });
            }
        }
    }

    fn cpu_pct(from: Option<u64>, to: Option<u64>, span_ms: u64) -> Option<f64> {
        let (a, b) = (from?, to?);
        (span_ms > 0).then(|| (b.saturating_sub(a)) as f64 / span_ms as f64 * 100.0)
    }

    /// `last avg max` of the scene build times, ms.
    pub fn build_stats(&self) -> (Option<f64>, Option<f64>, Option<f64>) {
        let last = self.builds.last().copied();
        let avg = (!self.builds.is_empty()).then(|| self.builds.iter().sum::<f64>() / self.builds.len() as f64);
        let max = self.builds.iter().cloned().reduce(f64::max);
        (last, avg, max)
    }

    pub fn report(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("RUN scene={}\n", if self.scene.is_empty() { "?" } else { &self.scene }));
        let (last, avg, max) = self.build_stats();
        let f = |v: Option<f64>| v.map_or("?".into(), |v| format!("{v:.2}"));
        s.push_str(&format!("RUN build ms last={} avg={} max={} builds={} rebuilds={}\n",
            f(last), f(avg), f(max), self.builds.len(), self.rebuilds));
        s.push_str(&format!("RUN frames={} clock_ticks={} minute_passes={} elapsed={}ms present_only={}\n",
            self.frames, self.clock_ticks, self.minute_passes, self.elapsed_ms, self.present_only));
        s.push_str(&format!("RUN frame ms p50={:.2} p95={:.2} max={:.2} (n={})\n",
            self.pct(0.5), self.pct(0.95), self.pct(1.0), self.frame_ms.len()));
        let avg = Self::cpu_pct(self.cpu_start_ms, self.cpu_end_ms, self.elapsed_ms);
        let idle = match (self.last_input_ms, self.cpu_input_ms) {
            (Some(t), c) => Self::cpu_pct(c, self.cpu_end_ms, self.elapsed_ms.saturating_sub(t)),
            _ => None,
        };
        s.push_str(&format!("RUN cpu avg={} idle_tail={} rss={}kB hwm={}kB\n",
            fmt_pct(avg), fmt_pct(idle),
            self.rss_kb.map_or("?".into(), |v| v.to_string()),
            self.hwm_kb.map_or("?".into(), |v| v.to_string())));
        s.push_str(&format!("RUN dsleep ticks={} suspends={} resumes={}\n",
            self.ds_ticks, self.ds_suspends, self.ds_resumes));
        s.push_str(&format!("RUN data loads={} errors={} kept={} first={}ms\n",
            self.data_loads, self.data_errors, self.data_kept,
            self.first_data_ms.map_or("?".into(), |v| v.to_string())));
        if self.panics > 0 {
            s.push_str(&format!("RUN panics={} panic_limit={}\n", self.panics, self.panic_limit));
        }
        for t in &self.taps {
            s.push_str(&format!("TAP x={:.1} y={:.1} t={}ms owner={}\n",
                t.x, t.y, t.t_ms, t.owner.as_deref().unwrap_or("<none>")));
        }
        for (name, top, max) in &self.scrolls {
            s.push_str(&format!("SCROLL {name} top={top:.1} max={max:.1}\n"));
        }
        for (i, t) in self.msg_texts.iter().enumerate() {
            s.push_str(&format!("MSG #{i} {t}\n"));
        }
        s
    }
}

fn fmt_pct(v: Option<f64>) -> String {
    v.map_or("?".into(), |v| format!("{v:.2}%"))
}
