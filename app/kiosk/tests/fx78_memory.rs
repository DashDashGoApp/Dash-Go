//! FX78 — the memory report the RAM levers are read from. Ignored by default (it prints, it does not
//! gate); the assertions live in `tests/display_modes.rs` (the shift holds strips) and
//! `tests/shadow_cache_occupancy.rs` (the shadow budget does not thrash).
//!
//! Run: cargo test --release --test fx78_memory -- --ignored --nocapture --test-threads=1
//!
//! Every line is a number the crate's own accessors report (`Replay::cache_usage`, `layers::stats`,
//! `Modes::shift_bytes`) or `/proc/self/status`. The last two lines are the BEFORE/AFTER pair for the
//! burn-in lever: the resident cost of the FX73 frame-sized mirror, allocated here and touched, so the
//! delta is measured in the same process rather than subtracted from two observations.
use std::path::PathBuf;

use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::kiosk::Host;
use dashgo_kiosk::kiosk::display_modes::Modes;
use dashgo_kiosk::kiosk::layers;
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::time::tz::LocalTime;
use serde_json::Value;
use tiny_skia::Pixmap;

fn kiosk(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel) }
fn rss_kb() -> (u64, u64) {
    let st = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let get = |k: &str| st.lines().find_map(|l| l.strip_prefix(k)).and_then(|v| v.split_whitespace().next()).and_then(|v| v.parse().ok()).unwrap_or(0);
    (get("VmRSS:"), get("VmHWM:"))
}

struct Null;
impl Host for Null {
    fn now_ms(&self) -> u64 { 0 }
    fn wait_input(&mut self, _t: Option<u64>) -> Vec<InputEvent> { Vec::new() }
    fn present(&mut self, _pm: &Pixmap, _rects: &[[i32; 4]]) {}
}

#[test]
#[ignore]
fn fx78_memory_report() {
    let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let main: Value = serde_json::from_slice(&std::fs::read(kiosk("fixtures/main.json")).expect("main")).expect("json");
    let sc = Scene::from_json(&main);
    let mut r = Replay::new(load_faces(&fdir));
    r.paint(&sc);
    let (rss0, _) = rss_kb();
    println!("FX78 frame pixmap            {:>10} B", r.pm.data().len());
    for (name, bytes, entries, ev) in r.cache_usage() {
        println!("FX78 cache {name:<10}          {bytes:>10} B  {entries:>5} entries  {ev:>3} evictions");
    }
    // The burn-in shift, on a real 1920x1080 frame, at the shipped 2 px offset.
    let local = LocalTime { year: 2026, month: 11, day: 25, hour: 12, min: 0, sec: 0, offset: -21_600, isdst: false };
    let settings = Settings::from_value(&serde_json::json!({ "pixelShiftEnabled": true, "pixelShift": 2 }));
    let mut dm = Modes::from_settings(&settings, &local);
    for min in 1..=4 {
        dm.clock(&LocalTime { min, ..local }); // step 4 = (2, 2)
    }
    let bg = sc.bg_bytes();
    let full = [[0, 0, 1920, 1080]];
    dm.present(&mut Null, &mut r.pm, &full, bg);
    let (rss1, _) = rss_kb();
    println!("FX78 shift buffer (after)    {:>10} B   (offset {:?})", dm.shift_bytes(), dm.offset());
    // BEFORE: the FX73 frame-sized mirror, allocated and touched exactly as the old present did.
    let mut mirror = Pixmap::new(1920, 1080).expect("mirror");
    mirror.fill(tiny_skia::Color::from_rgba8(bg[0], bg[1], bg[2], 255));
    let _ = std::hint::black_box(&mirror); // keep the fill: an unread buffer never faults its pages
    let (rss2, hwm) = rss_kb();
    println!("FX78 shift buffer (before)   {:>10} B   (the FX73 mirror, touched)", mirror.data().len());
    println!("FX78 RSS after paint         {:>10} kB", rss0);
    println!("FX78 RSS after in-place pass {:>10} kB", rss1);
    println!("FX78 RSS with the mirror     {:>10} kB  (+{} kB = the lever)", rss2, rss2.saturating_sub(rss1));
    println!("FX78 VmHWM                   {:>10} kB", hwm);
    // The layer budget as the loop prints it (kept for the table's top line).
    println!("FX78 layer budget            {:>10} B  hard max {:>10} B", layers::BUDGET, layers::HARD_MAX);
}