//! FX42 — the message lane's ROTATION COST table (rig, release build).
//!
//! Three numbers, because the brief names three:
//! * `one rotate step (warm)` — a dwell deadline on a long-running lane, i.e. what the household
//!   feels every 18-45 s. Includes the pool assembly, the fit gate and the persist write;
//! * `first rotation after boot (cold)` — the same step with nothing cached (the audit's 700 ms
//!   `FitGate::warm` over the 248 built-ins);
//! * `warm gate` — the pool-wide fit verdicts alone, the number the audit measured.
//!
//! Numbers are the median of 5 unless stated (the very first call of a process is the cold one).
//! `DASHGO_KIOSK_FONTS` gates every case: without the kiosk fonts nothing here is measurable.
//! Print with `--nocapture`.
use std::path::PathBuf;
use std::time::Instant;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::default_builtins;
use dashgo_kiosk::data::model::Messages;
use dashgo_kiosk::kiosk::msglane::Lane;
use dashgo_kiosk::kiosk::rotator::{Rotator, Step};
use dashgo_kiosk::kiosk::{LiveScene, SceneSource};
use dashgo_kiosk::messages::{assemble_comp_list, eligible_pool, MessageItem, PoolPayloads};
use dashgo_kiosk::render::{Replay, load_faces};
use dashgo_kiosk::scene_build::msgtext;
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::feed_calendar::sb_fit;
use serde_json::{Value, json};

const T0: i64 = 1_781_000_000_000;
const TURN_MS: i64 = 46_000;

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set");
            None
        }
    }
}

fn fixtures() -> PathBuf {
    std::env::var("DASHGO_KIOSK_FIXTURES").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual"))
}

/// The lane as the live frame loop takes it (`sb_fit` tier + `Lane::detect_scene`).
fn lane_of(src: &mut LiveScene) -> Lane {
    let (sc, _) = src.build(&DashboardData::default(), T0);
    let tier = sb_fit(1920.0, 1080.0);
    Lane::detect_scene(&sc, &tier).expect("the builder produces the compliment lane")
}

/// The 248-entry default catalog as the compiled-in `builtin` list (`data/default_builtins.rs`),
/// i.e. the pool the audit's 700 ms `FitGate::warm` judged.
/// The same 248 texts as a `compliments.json` document of CUSTOM messages — the shape the live
/// rotator draws from (the native kiosk's `builtin` list is always empty, `rotator.rs`).
fn custom_pool_doc() -> Value {
    let msgs: Vec<Value> = default_builtins::ENTRIES
        .iter()
        .map(|e| {
            let v: Value = serde_json::from_str::<Value>(e).expect("catalog row");
            json!({ "text": v["text"], "origin": "custom" })
        })
        .collect();
    json!({ "total": msgs.len(), "messages": msgs })
}

fn data(pool: &Value) -> DashboardData {
    let mut d = DashboardData::default();
    let mut m = Messages::compliments_from_value(pool);
    m.raw_message_cache = json!({ "items": [] });
    d.messages = m;
    d
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn ms(d: std::time::Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// One lane_plan of the representative long compliment: cold (first call ever in the process)
/// and warm (median of 20).
#[test]
fn one_lane_plan_cold_and_warm() {
    let Some(fdir) = fonts() else { return };
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let lane = lane_of(&mut src);
    let mut rp = Replay::new(load_faces(&fdir));
    let (w, h) = ((lane.rect[2] - lane.rect[0]) as f64, (lane.rect[3] - lane.rect[1]) as f64);
    let text = "You make hard days feel lighter just by showing up the way you always do, and everyone around you notices it.";
    assert!((100..=120).contains(&text.chars().count()), "representative length: {}", text.chars().count());
    let t = Instant::now();
    let cold = msgtext::lane_plan(&mut rp, text, &lane.face, w, h, false, 1.0);
    let cold_ms = ms(t.elapsed());
    assert!(cold.is_some(), "the representative compliment must fit the lane");
    let mut v = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let _ = msgtext::lane_plan(&mut rp, text, &lane.face, w, h, false, 1.0);
        v.push(ms(t.elapsed()));
    }
    println!("LANE_PLAN_COLD_MS {cold_ms:.2}");
    println!("LANE_PLAN_WARM_MS {:.2}", median(v));
}

/// The pool-wide fit verdicts: one `lane_plan` per eligible entry, cold (nothing measured yet)
/// and fully warm (the same pool judged a second time).
#[test]
fn pool_wide_warm_gate() {
    let Some(fdir) = fonts() else { return };
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let lane = lane_of(&mut src);
    let mut rp = Replay::new(load_faces(&fdir));
    let (w, h) = ((lane.rect[2] - lane.rect[0]) as f64, (lane.rect[3] - lane.rect[1]) as f64);
    let zone = Zone::try_load_named("America/Chicago").expect("tz");
    let empty = Value::Array(vec![]);
    let doc = custom_pool_doc();
    let comp = assemble_comp_list(
        &PoolPayloads { compliments: &doc, message_cache: &json!({ "items": [] }), temp_messages: &json!([]), scheduled_messages: &json!([]) },
        &empty, T0 as f64, &zone,
    );
    let live: Vec<MessageItem> = eligible_pool(&comp, &empty, &[], T0 as f64, &zone);
    println!("ELIGIBLE_POOL_AT_T0 {}", live.len());
    // the audit's worst case: every one of the 248 catalog entries judged (the `when`/holiday
    // selectors only shrink the pool at a given instant, they never change a judged cost)
    let pool: Vec<MessageItem> = default_builtins::ENTRIES
        .iter()
        .map(|e| MessageItem::from_value(&serde_json::from_str(e).expect("catalog row")))
        .collect();
    assert_eq!(pool.len(), 248, "the default catalog is the audit's 248-item pool");
    let judge = |rp: &mut Replay| {
        let mut n = 0usize;
        for it in &pool {
            if msgtext::lane_plan(rp, &it.text, &lane.face, w, h, it.priority, 1.0).is_some() {
                n += 1;
            }
        }
        n
    };
    let t = Instant::now();
    let readable = judge(&mut rp);
    let cold_ms = ms(t.elapsed());
    let mut v = Vec::new();
    for _ in 0..3 {
        let t = Instant::now();
        let _ = judge(&mut rp);
        v.push(ms(t.elapsed()));
    }
    println!("POOL_GATE_COLD_MS {cold_ms:.1} readable={readable}/{}", pool.len());
    println!("POOL_GATE_AGAIN_MS {:.1}", median(v));
}

/// The rotate step itself: the first call after boot (cold: pool parse + gate + persist) and a
/// long run's warm median.
#[test]
fn rotation_step_cold_and_warm() {
    let Some(fdir) = fonts() else { return };
    let mut src = LiveScene::load((1920, 1080), &fixtures()).expect("live scene source");
    let lane = lane_of(&mut src);
    let mut rp = Replay::new(load_faces(&fdir));
    let d = data(&custom_pool_doc());
    let dir = std::env::temp_dir().join(format!("dg-fx42-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut rt = Rotator::with_dir(T0, dir.clone());
    let t = Instant::now();
    let first = rt.rotate(&mut rp, &lane, &d, T0, false, T0);
    let cold_ms = ms(t.elapsed());
    assert!(matches!(first, Step::Swap { .. }), "the first rotation must pick a message");
    let mut v = Vec::new();
    for i in 1..=20i64 {
        let now = T0 + i * TURN_MS;
        let t = Instant::now();
        let _ = rt.rotate(&mut rp, &lane, &d, now, false, now);
        v.push(ms(t.elapsed()));
    }
    println!("ROTATE_COLD_MS {cold_ms:.1}");
    println!("ROTATE_WARM_MS {:.2}", median(v));
    let _ = std::fs::remove_dir_all(&dir);
}
/// The POOL assembly alone: the pre-FX42 path (`assemble_comp_list` + `eligible_pool`, which
/// deep-clones every payload entry and re-parses it) against the FX42-3 split (time-filtered head
/// + the cached parsed tail), both at the same instant.
#[test]
fn pool_assembly_old_and_new() {
    let Some(_fdir) = fonts() else { return };
    let zone = Zone::try_load_named("America/Chicago").expect("tz");
    let empty = Value::Array(vec![]);
    let doc = custom_pool_doc();
    let temp: Value = json!([]);
    let sched: Value = json!([]);
    let p = PoolPayloads { compliments: &doc, message_cache: &json!({ "items": [] }), temp_messages: &temp, scheduled_messages: &sched };
    let mut old = Vec::new();
    for i in 0..20i64 {
        let now = (T0 + i * 1000) as f64;
        let t = Instant::now();
        let comp = assemble_comp_list(&p, &empty, now, &zone);
        let pool = eligible_pool(&comp, &empty, &[], now, &zone);
        std::hint::black_box(&pool);
        old.push(ms(t.elapsed()));
    }
    let mut cache = dashgo_kiosk::messages::PoolCache::new();
    let mut new = Vec::new();
    for i in 0..20i64 {
        let now = (T0 + i * 1000) as f64;
        let t = Instant::now();
        let mut head: Vec<MessageItem> = dashgo_kiosk::messages::schedule::active_temp_messages(&temp, now)
            .iter().map(MessageItem::from_value).collect();
        head.extend(
            dashgo_kiosk::messages::schedule::active_scheduled_messages(&sched, now, &zone)
                .iter().map(MessageItem::from_value),
        );
        let pool = {
            let tail = cache.tail(&p, &empty);
            dashgo_kiosk::messages::eligible_from(&[&head, tail], &empty, &[], now, &zone)
        };
        std::hint::black_box(&pool);
        new.push(ms(t.elapsed()));
    }
    assert_eq!(cache.builds(), 1, "one payload revision = one tail build");
    println!("POOL_ASSEMBLY_OLD_MS {:.3}", median(old));
    println!("POOL_ASSEMBLY_NEW_MS {:.3}", median(new));
}
/// The calendar-event array: the old code deep-cloned the whole `events` Array every rotation
/// (FX42-3 now borrows it). 200 events, the size of a real household cache's active window.
#[test]
fn events_array_borrow_vs_clone() {
    let v: Vec<Value> = (0..200i64)
        .map(|i| json!({
            "id": format!("e{i}"), "title": "Synthetic event", "desc": "synthetic description",
            "start": T0 + i * 60_000, "end": T0 + i * 60_000 + 1_800_000,
            "cal": { "name": "Family", "color": "#3366cc", "owner": "house", "url": "synthetic.ics" }
        }))
        .collect();
    let doc = json!({ "events": v });
    let mut old = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let e: Vec<Value> = doc["events"].as_array().cloned().unwrap_or_default();
        std::hint::black_box(&e);
        old.push(ms(t.elapsed()));
    }
    let mut new = Vec::new();
    for _ in 0..20 {
        let t = Instant::now();
        let e: &[Value] = doc["events"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        std::hint::black_box(e);
        new.push(ms(t.elapsed()));
    }
    println!("EVENTS_CLONE_MS {:.3}", median(old));
    println!("EVENTS_BORROW_MS {:.3}", median(new));
}
