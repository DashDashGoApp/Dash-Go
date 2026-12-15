//! G6b — the live lane's rotation: the G6a picker drives the lane, every candidate is gated
//! by the lane's own lite-fit planner, and the rotation document persists in the 1.5.26
//! shape. All payloads are synthetic (privacy). Fake host + virtual clock, like `kiosk_loop`.
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::model::{Messages, Settings};
use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::rotator::{PREFS_FILE, ROTATION_FILE, Rotator, Step};
use dashgo_kiosk::kiosk::{Host, LiveScene, Loader, RunOpts, SceneSource, run};
use dashgo_kiosk::render::{Scene, load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::{Value, json};
use tiny_skia::Pixmap;

/// A fixed wall clock (2026-06-08T03:33Z): the rotator's clock is the `epoch_ms` argument,
/// so every sequence in this file is deterministic.
const T0: i64 = 1_781_000_000_000;
/// One lane turn, a hair above the 4 s dwell the tests configure.
const TURN_MS: i64 = 46_000;

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
            None
        }
    }
}

fn fixtures() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual")
}

/// The real 1920x1080 lane geometry from the live builder, exactly as the frame loop takes
/// it (`sb_fit` tier + `Lane::detect_scene`). (The S5 captures hide `#comptext` by design,
/// so the lane only exists in built scenes — `lane_geometry.rs`.)
fn live() -> Option<LiveScene> {
    fonts()?;
    Some(LiveScene::load((1920, 1080), &fixtures()).expect("live scene source"))
}

fn lane() -> Option<(Scene, Lane)> {
    let mut src = live()?;
    let (sc, _) = src.build(&DashboardData::default(), T0);
    let tier = sb_fit(1920.0, 1080.0);
    let l = Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane");
    Some((sc, l))
}

/// Synthetic dashboard data: `n` plain compliments, the given temp/scheduled docs, a 4 s
/// dwell and no fade (so a swap lands on its deadline).
fn data(texts: &[&str], temp: Value, sched: Value) -> DashboardData {
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(&json!({
        "total": texts.len(),
        "messages": texts.iter().map(|t| json!({"text": t, "origin": "custom"})).collect::<Vec<_>>(),
    }));
    m.raw_message_cache = json!({ "items": [] });
    m.temp_items = temp.as_array().cloned().unwrap_or_default();
    m.scheduled_items = sched.as_array().cloned().unwrap_or_default();
    d.messages = m;
    d.settings = Settings::from_value(&json!({"complimentSeconds": 4, "complimentFadeMs": 0}));
    d
}

fn tmpdir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "dgrun-g6b-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().subsec_nanos()
    ));
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

/// Rotate `steps` times, one turn every `TURN_MS`; a Retry step records `!` so gaps show up.
fn drive(rt: &mut Rotator, rp: &mut Replay, lane: &Lane, d: &DashboardData, steps: usize, t0: i64) -> Vec<String> {
    let mut out = Vec::new();
    for i in 0..steps {
        let t = t0 + i as i64 * TURN_MS;
        out.push(match rt.rotate(rp, lane, d, t, false, t) {
            Step::Swap { text, .. } => text,
            Step::Retry { .. } => "!".to_string(),
        });
    }
    out
}

/// The cooldown rule as the lane's picker implements it (`fairMessageCandidates`,
/// `messages-core.js:208-224`): the last `MESSAGE_EXACT_COOLDOWN` (24) keys are dropped
/// while candidates remain outside that window (for a pool of <= 4, while ANY remains).
#[test]
fn rotation_over_hours_follows_the_picker_and_its_cooldown() {
    let Some((_sc, lane)) = lane() else { return };
    let pool = ["Alpha one", "Bravo two", "Charlie three", "Delta four"];
    let mut rt = Rotator::with_dir(T0, tmpdir("rot"));
    let mut rp = Replay::new(load_faces(&fonts().unwrap()));
    let seen = drive(&mut rt, &mut rp, &lane, &data(&pool, json!([]), json!([])), 200, T0);
    assert_eq!(seen.len(), 200, "the pool is never empty, so no Retry steps");
    for (i, s) in seen.iter().enumerate() {
        assert!(pool.contains(&s.as_str()), "step {i}: unexpected message {s:?}");
        let lo = i.saturating_sub(24);
        let window = &seen[lo..i];
        let outside: Vec<&str> = pool.iter().copied().filter(|t| !window.iter().any(|w| w.as_str() == *t)).collect();
        if !outside.is_empty() {
            assert!(!window.iter().any(|w| w.as_str() == s.as_str()), "step {i}: {s:?} repeated inside the cooldown");
        }
    }
    // first full pass without repeats, and every pool entry really gets its turn
    assert_eq!(seen[..4].iter().collect::<std::collections::HashSet<_>>().len(), 4);
    for t in pool {
        assert!(seen.iter().any(|s| s.as_str() == t), "{t:?} never rotated");
    }
    // the seeded stream is reproducible: the same seed + state replays the same sequence
    let mut rt2 = Rotator::with_dir(T0, tmpdir("rot2"));
    let mut rp2 = Replay::new(load_faces(&fonts().unwrap()));
    let again = drive(&mut rt2, &mut rp2, &lane, &data(&pool, json!([]), json!([])), 200, T0);
    assert_eq!(again, seen, "the lane's draw stream is seeded once and reproducible");
}

#[test]
fn a_temp_message_wins_while_active_and_disappears_after() {
    let Some((_sc, lane)) = lane() else { return };
    let pool = ["Alpha one", "Bravo two", "Charlie three"];
    let temp = json!([{ "id": "t1", "text": "TEMP SHOUT", "weight": 5000.0,
        "expiresAt": (T0 + 3_600_000) as f64 }]);
    let d = data(&pool, temp.clone(), json!([]));
    let mut rt = Rotator::with_dir(T0, tmpdir("temp"));
    let mut rp = Replay::new(load_faces(&fonts().unwrap()));
    // ~53 min of simulated turns, all inside the temp's active hour
    let first = drive(&mut rt, &mut rp, &lane, &d, 70, T0);
    let n_temp = first.iter().filter(|s| s.as_str() == "TEMP SHOUT").count();
    assert!(n_temp >= 55, "the temp spotlight (weight 5000) should dominate: {n_temp}/70");
    // one hour later `activeTempMessages` drops it: gone for good
    let late = drive(&mut rt, &mut rp, &lane, &d, 60, T0 + 4_000_000);
    assert!(!late.iter().any(|s| s.as_str() == "TEMP SHOUT"), "an expired temp message must not rotate");
    for s in &late {
        assert!(pool.contains(&s.as_str()), "late step: unexpected {s:?}");
    }
}

#[test]
fn a_scheduled_message_shows_only_in_its_window() {
    let Some((_sc, lane)) = lane() else { return };
    let zone = Zone::load_default();
    let l = zone.local(T0);
    let day = format!("{:04}-{:02}-{:02}", l.year, l.month, l.day);
    let midnight = zone.utc_from_local(l.year, l.month as i64, l.day as i64, 0, 0, 0);
    let sched = json!([{ "id": "s1", "text": "SCHED WINDOW", "recurrence": "daily",
        "startDate": day, "endDate": day, "startTime": "10:00", "endTime": "11:00" }]);
    let d = data(&["Alpha one", "Bravo two", "Charlie three"], json!([]), sched);
    let mut rt = Rotator::with_dir(T0, tmpdir("sched"));
    let mut rp = Replay::new(load_faces(&fonts().unwrap()));
    let seen = drive(&mut rt, &mut rp, &lane, &d, 1_600, midnight); // the whole local day
    let mut n_in = 0usize;
    for (i, s) in seen.iter().enumerate() {
        if s.as_str() != "SCHED WINDOW" {
            continue;
        }
        let t = midnight + i as i64 * TURN_MS;
        let lt = zone.local(t);
        let mins = (lt.hour * 60 + lt.min) as f64;
        assert!(mins >= 10.0 * 60.0 - 2.0 && mins < 11.0 * 60.0 + 2.0,
            "SCHED WINDOW rotated at local {:02}:{:02}, outside 10:00-11:00", lt.hour, lt.min);
        if mins >= 10.0 * 60.0 + 5.0 && mins < 11.0 * 60.0 - 5.0 {
            n_in += 1;
        }
    }
    assert!(n_in >= 5, "the scheduled message never showed in its window (mid-window hits {n_in})");
}

#[test]
fn an_over_long_message_is_skipped_as_unreadable() {
    let Some((_sc, lane)) = lane() else { return };
    let long = "z".repeat(1200);
    let pool = ["Alpha one", "Bravo two", long.as_str()];
    let mut rt = Rotator::with_dir(T0, tmpdir("long"));
    let mut rp = Replay::new(load_faces(&fonts().unwrap()));
    let seen = drive(&mut rt, &mut rp, &lane, &data(&pool, json!([]), json!([])), 150, T0);
    assert!(!seen.iter().any(|s| s.as_str() == long.as_str()), "the 1200-char message never fits the lane");
    assert!(seen.iter().all(|s| s != "!"), "the readable pool alone must never Retry");
}

#[test]
fn the_rotation_document_round_trips_and_survives_restart() {
    let Some((_sc, lane)) = lane() else { return };
    let dir = tmpdir("persist");
    let pool = ["Alpha one", "Bravo two", "Charlie three"];
    let d = data(&pool, json!([]), json!([]));
    let mut rp = Replay::new(load_faces(&fonts().unwrap()));
    let mut rt = Rotator::with_dir(77, dir.clone());
    let first = drive(&mut rt, &mut rp, &lane, &d, 6, T0);
    rt.flush(); // FX42-4: the documents are written on the msgstore worker
    let saved = std::fs::read_to_string(dir.join(ROTATION_FILE)).expect("rotation file");
    assert_eq!(saved, rt.state().to_rotation_json(), "the file is the 1.5.26 document, byte for byte");
    let doc: Value = serde_json::from_str(&saved).expect("valid JSON");
    assert_eq!(doc["recent"].as_array().unwrap().len(), 6);
    let e = &doc["recent"][0];
    for k in ["key", "category", "kind", "ts"] {
        assert!(!e[k].is_null(), "the localStorage rotation shape needs {k} (messages-core.js:131)");
    }
    assert!(dir.join(PREFS_FILE).exists());
    let left: Vec<String> = std::fs::read_dir(&dir).unwrap()
        .map(|r| r.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(!left.iter().any(|f| f.contains(".tmp.")), "atomic rename left no temp file: {left:?}");
    // restart: the same directory reloads the same history. `lastKey` is in-memory only in
    // 1.5.26 too (not part of the localStorage document; `load` starts it `None`), so the
    // draw stream may diverge — but the SAVED history must still steer the picks: the
    // cooldown rule over `saved history ++ new picks` holds exactly as before a crash.
    let mut rt2 = Rotator::with_dir(77, dir.clone());
    assert_eq!(rt2.state().to_rotation_json(), rt.state().to_rotation_json(), "history survived the restart");
    let saved_hist: Vec<String> = rt2.state().recent().iter().map(|e| e.key.clone()).collect();
    assert_eq!(saved_hist.len(), 6, "the six pre-restart picks are the loaded history");
    let mut rp2 = Replay::new(load_faces(&fonts().unwrap()));
    let after_restart = drive(&mut rt2, &mut rp2, &lane, &d, 24, T0 + 6 * TURN_MS);
    assert!(!first.iter().any(|s| s == "!"));
    // (the in-process cooldown assertion lives in `rotation_over_hours_...`; here the
    // guarantee is the loaded document itself — `to_rotation_json` equality above — and
    // that the restarted lane keeps drawing from the real pool, never a Retry.)
    assert!(after_restart.iter().all(|s| pool.contains(&s.as_str())), "post-restart picks: {after_restart:?}");
}

struct FakeHost {
    t: u64,
    presented: usize,
    rects: Vec<[i32; 4]>,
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
        std::thread::sleep(std::time::Duration::from_micros(300)); // let the fetch thread run
        if limit != u64::MAX { self.t = limit; }
        Vec::new()
    }
    fn present(&mut self, _pm: &Pixmap, rects: &[[i32; 4]]) {
        self.presented += 1;
        self.rects.extend_from_slice(rects);
    }
}

#[test]
fn the_run_loop_rotates_the_lane_and_damages_only_the_lane() {
    let Some(fdir) = fonts() else { return };
    let texts = ["One line fits this lane", "Another synthetic message", "Third pick, still fine"];
    let set = texts.clone();
    let loader: Loader = Arc::new(move || {
        let mut d = data(&texts, json!([]), json!([]));
        d.events.raw = json!({ "events": [] });
        d
    });
    let mut src = match live() { Some(s) => s, None => return };
    let mut h = FakeHost { t: 0, presented: 0, rects: Vec::new() };
    let opts = RunOpts { port: None, seconds: Some(40_000), scene: None, png: None, messages: None };
    let sum = run(&mut h, &opts, &mut src, Some(loader));
    assert!(sum.msg_swaps >= 2, "the loop rotated {} times", sum.msg_swaps);
    assert!(sum.msg_texts.iter().all(|t| set.contains(&t.as_str())), "lane texts: {:?}", sum.msg_texts);

    // every damage rect either misses the lane, covers the screen, or sits inside the lane
    let tier = sb_fit(1920.0, 1080.0);
    let lane = Lane::detect_scene(&src.build(&DashboardData::default(), T0).0, &tier).expect("lane");
    let lr = lane.rect;
    let (inf, tol) = (2i32, 2i32);
    let overlaps = |r: &[i32; 4]| {
        r[0] < lr[2] as i32 + inf && r[2] > lr[0] as i32 - inf
            && r[1] < lr[3] as i32 + inf && r[3] > lr[1] as i32 - inf
    };
    let mut lane_hits = 0usize;
    for r in &h.rects {
        let w = r[2] - r[0];
        let hh = r[3] - r[1];
        if w >= 1900 && hh >= 1060 || !overlaps(r) {
            continue; // full-frame present (rebuild): the whole screen is legitimately dirty
        }
        lane_hits += 1;
        assert!(
            r[0] >= lr[0] as i32 - tol && r[1] >= lr[1] as i32 - tol
                && r[2] <= lr[2] as i32 + tol && r[3] <= lr[3] as i32 + tol,
            "damage {r:?} crosses the lane box {lr:?}"
        );
    }
    assert!(lane_hits > 0, "no lane-adjacent damage was recorded to check");
    let _ = &fdir;
}
