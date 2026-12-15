//! Headless evidence host: the real frame loop, the real builder, no X. `present` receives the
//! damage rects the loop painted, and the loop's pixmap already holds the PREVIOUS frame outside
//! them (`Replay::repaint` only repaints damage), so each dumped PNG is exactly the pixels a
//! panel would have been sent — a frozen damage rect shows up as frozen digits.
use std::time::{Duration, Instant};

use tiny_skia::Pixmap;

use super::frame::{RunOpts, run};
use super::host::{Host, Loader, SceneSource};
use super::scene::{LiveScene, StaticScene, fixtures_dir};
use super::summary::Summary;
use crate::data;
use crate::input::xevents::InputEvent;

/// Run the loop offscreen for `opts.seconds`, dumping `out/frame-NNN-t<ms>.png` at most once
/// per `every_ms` present (plus the first full paint).
pub fn run_shots(opts: &RunOpts, vp: (u32, u32), out: &str, every_ms: u64) -> Summary {
    let _ = std::fs::create_dir_all(out);
    let (mut source, scene): (Box<dyn SceneSource>, String) = match LiveScene::load(vp, &fixtures_dir()) {
        Ok(l) => {
            let info = format!("live {}", l.info);
            (Box::new(l), info)
        }
        Err(e) => {
            eprintln!("SCENE live builder unavailable ({e}); the frame stays empty");
            (Box::new(StaticScene::empty()), "empty frame".into())
        }
    };
    println!("SCENE source={scene} vp={}x{}", vp.0, vp.1);
    let loader: Option<Loader> = if let Some(f) = opts.messages.as_deref() {
        // G6b evidence mode: a synthetic payload file drives the lane (privacy: never the
        // device's real messages) while the real loop, picker and fit do the work.
        let txt = std::fs::read_to_string(f).unwrap_or_else(|e| { eprintln!("--messages: cannot read {f}: {e}"); String::new() });
        let v: serde_json::Value = serde_json::from_str(&txt).unwrap_or_else(|_| serde_json::json!({"messages": []}));
        let l: Loader = std::sync::Arc::new(move || {
            let mut d = crate::data::DashboardData::default();
            d.messages = crate::data::model::Messages::compliments_from_value(&v);
            d.settings = crate::data::model::Settings::from_value(&serde_json::json!({
                "profile": "balanced", "showSeconds": false,
                "complimentSeconds": 4, "complimentFadeMs": 0,
            }));
            d
        });
        Some(l)
    } else {
        opts.port.map(|p| {
            let l: Loader = std::sync::Arc::new(move || data::load_dashboard(p));
            l
        })
    };
    let mut host = ShotHost { t0: Instant::now(), out: out.to_string(), every: every_ms.max(1), next: 0, n: 0, frames: 0 };
    let mut sum = run(&mut host, opts, source.as_mut(), loader);
    sum.scene = scene;
    sum
}

struct ShotHost {
    t0: Instant,
    out: String,
    every: u64,
    next: u64,
    n: usize,
    frames: usize,
}

impl Host for ShotHost {
    fn now_ms(&self) -> u64 {
        self.t0.elapsed().as_millis() as u64
    }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        if let Some(ms) = timeout_ms {
            if ms > 0 {
                std::thread::sleep(Duration::from_millis(ms));
            }
        } else {
            std::thread::sleep(Duration::from_millis(1000));
        }
        Vec::new()
    }

    fn present(&mut self, pm: &Pixmap, rects: &[[i32; 4]]) {
        self.frames += 1;
        if rects.is_empty() {
            return;
        }
        let t = self.now_ms();
        if t < self.next && self.n > 0 {
            return;
        }
        self.next = t + self.every;
        let path = format!("{}/frame-{:03}-t{}ms.png", self.out, self.n, t);
        match pm.save_png(&path) {
            Ok(()) => println!("SHOT {path} frames={} rects={}", self.frames, rects.len()),
            Err(e) => eprintln!("SHOT {path} failed: {e}"),
        }
        self.n += 1;
    }
}
