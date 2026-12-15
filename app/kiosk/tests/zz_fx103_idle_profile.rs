//! FX103 attribution bench (`#[ignore]`): the REAL frame loop (`kiosk::run`) on a virtual clock,
//! with the device's idle conditions (seconds shown, burn-in shift, 248-message pool, opacity
//! fade), timing the loop's work per WAKE. A wake is classified by what it presented:
//! `fade` (a step 33 ms after the previous wake), `swap` (the wake that started a fade), `clock`
//! (everything else). Presents are free here (no X), so the device adds ~0.9 ms per present.
//!
//! `DASHGO_KIOSK_FONTS=<dir> cargo test --release --test zz_fx103_idle_profile -- --ignored --nocapture`
//! (`DASHGO_KIOSK_ROOT` = a crate copy with `fixtures/visual` on the device).
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use dashgo_kiosk::data::default_builtins;
use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, run};
use dashgo_kiosk::scene_build::data_from_payload;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

const T0_EPOCH_MS: i64 = 1_781_050_400_000; // midday CDT: no night dim

fn root() -> PathBuf {
    PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or_else(|_| env!("CARGO_MANIFEST_DIR").to_string()))
}

struct ProfHost {
    t: u64,
    back: Option<Instant>,
    /// (virtual ms of the wake, work µs, rects presented)
    wakes: Vec<(u64, u64, usize)>,
    rects: usize,
}

impl Host for ProfHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }
    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        if let Some(b) = self.back.take() {
            self.wakes.push((self.t, b.elapsed().as_micros() as u64, self.rects));
        }
        self.rects = 0;
        std::thread::sleep(std::time::Duration::from_micros(200)); // let the fetch thread run
        if let Some(ms) = timeout_ms { self.t = self.t.saturating_add(ms); }
        self.back = Some(Instant::now());
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) { self.rects += rects.len().max(1); }
}

fn pool() -> Value {
    let msgs: Vec<Value> = default_builtins::ENTRIES.iter().map(|e| {
        let v: Value = serde_json::from_str(e).expect("catalog row");
        json!({ "text": v["text"], "origin": "custom" })
    }).collect();
    json!({ "total": msgs.len(), "messages": msgs })
}

fn pct(v: &mut [u64], p: f64) -> f64 {
    if v.is_empty() { return 0.0; }
    v.sort_unstable();
    v[((v.len() as f64 - 1.0) * p).round() as usize] as f64 / 1000.0
}

#[test]
#[ignore]
fn idle_loop_work_per_wake() {
    let Ok(_f) = std::env::var("DASHGO_KIOSK_FONTS") else { eprintln!("SKIP: fonts"); return };
    let secs: u64 = std::env::var("FX103_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    let vis = root().join("fixtures/visual");
    let payload: Value = serde_json::from_slice(&std::fs::read(vis.join("payload/dash.json")).unwrap()).unwrap();
    let pool = pool();
    let loader: Loader = Arc::new(move || {
        let mut d = data_from_payload(&payload);
        d.events.raw = json!({ "events": payload["events"].clone() });
        let mut m = Messages::compliments_from_value(&pool);
        m.raw_message_cache = json!({ "items": [] });
        d.messages = m;
        d.settings = Settings::from_value(&json!({ "showSeconds": true, "pixelShiftEnabled": true, "clock24": false }));
        d
    });
    let state = std::env::temp_dir().join(format!("fx103-{}", std::process::id()));
    std::fs::create_dir_all(&state).unwrap();
    // SAFETY: single-threaded test setup before the loop spawns anything.
    unsafe { std::env::set_var("DASHGO_KIOSK_STATE_DIR", &state); }
    let mut src = LiveScene::load((1920, 1080), &vis).expect("live scene");
    let mut h = ProfHost { t: 0, back: None, wakes: Vec::new(), rects: 0 };
    let opts = RunOpts { port: None, seconds: Some(secs * 1000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    // skip the first 20 s (boot, first fetch, rebuild)
    let w: Vec<(u64, u64, usize)> = h.wakes.iter().copied().filter(|x| x.0 >= 20_000).collect();
    let (mut fade, mut swap, mut clock, mut land) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..w.len() {
        let gap_prev = if i > 0 { w[i].0 - w[i - 1].0 } else { 1000 };
        let gap_next = if i + 1 < w.len() { w[i + 1].0 - w[i].0 } else { 1000 };
        if gap_prev < 100 && gap_next >= 100 { land.push(w[i].1); }
        else if gap_prev < 100 { fade.push(w[i].1); }
        else if gap_next < 100 { swap.push(w[i].1); }
        else { clock.push(w[i].1); }
    }
    let span_s = (w.last().map_or(0, |x| x.0) - w.first().map_or(0, |x| x.0)) as f64 / 1000.0;
    let tot = |v: &[u64]| v.iter().sum::<u64>() as f64 / 1000.0;
    println!("FX103 span {span_s:.0}s swaps {} wakes {}", sum.msg_swaps, w.len());
    for (name, v) in [("swap", &mut swap), ("fade", &mut fade), ("land", &mut land), ("clock", &mut clock)] {
        let t = tot(v);
        println!("FX103 {name:5} n {:5}  total {t:9.1} ms  ({:6.2} ms/s)  p50 {:7.3}  p95 {:7.3}  max {:7.3} ms",
            v.len(), t / span_s.max(1.0), pct(v, 0.5), pct(v, 0.95), pct(v, 1.0));
    }
    let _ = std::fs::remove_dir_all(&state);
}
