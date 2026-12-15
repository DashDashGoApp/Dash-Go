// T1 anim (chunk 3b) exactness: for sampled frame times, the clock's scene variant + bbox damage,
// repainted through the existing exact partial-repaint path, must be byte-identical to a FULL paint
// of a scene whose item opacity/colour equals the expected eased value at that time. Covers both
// legs, step boundaries (lite), the stepped level count, duration-0 instant swap, and idle schedule.
use std::path::PathBuf;
use std::sync::Arc;

use dashgo_kiosk::anim::{AnimDriver, Easing, FadeConfig, FadePhase, Fill, Jump, ManualClock, MessageFade, Tween};
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use serde_json::{json, Value};

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

/// the #comptext analogue in the fixture: the biggest text item living in the bottom strip of the
/// viewport (the rotating compliment line). Returns the RAW json index (parsed scenes re-sort by
/// stacking key — map it with scene_idx before touching a Scene).
fn msg_raw(dl: &Value) -> usize {
    dl["items"].as_array().unwrap().iter().enumerate()
        .filter(|(_, it)| it["k"] == "t" && it["fs"].as_f64().unwrap_or(0.0) >= 40.0
            && it["g"].as_array().is_some_and(|g| !g.is_empty()
                && g.iter().all(|r| (560.0..=1010.0).contains(&r[2].as_f64().unwrap()))))
        .max_by(|(_, a), (_, b)| a["fs"].as_f64().unwrap().partial_cmp(&b["fs"].as_f64().unwrap()).unwrap())
        .unwrap().0
}
/// Raw json index → index in the parsed scene's paint order, via the item's content hash.
fn scene_idx(sc: &Scene, dl: &Value, raw: usize) -> usize {
    let one = Scene::from_json(&json!({"items": [&dl["items"][raw]]}));
    let h = one.items[0].hash;
    sc.items.iter().position(|it| it.hash == h).expect("item present in the parsed scene")
}

/// A different message text at identical glyph boxes (the swap "between two variants" the task
/// allows us to synthesize): characters rotated +1 in place, so only the item content changes.
fn swap_variant(dl: &Value, idx: usize) -> Value {
    let mut n = dl.clone();
    let items = n["items"].as_array_mut().unwrap();
    let mut chars = String::new();
    for g in items[idx]["g"].as_array_mut().unwrap() {
        let c = g[0].as_str().unwrap().chars().next().unwrap();
        let c2 = if c.is_ascii_digit() { (b'0' + (c as u8 - b'0' + 1) % 10) as char }
                 else if c.is_ascii_uppercase() { (b'A' + (c as u8 - b'A' + 1) % 26) as char }
                 else if c.is_ascii_lowercase() { (b'a' + (c as u8 - b'a' + 1) % 26) as char }
                 else { c };
        g[0] = Value::String(c2.to_string());
        chars.push(c2);
    }
    items[idx]["s"] = Value::String(chars);
    n
}

/// One exactness step: repaint the driver's frame into `r`, then require r == full paint of `expect`.
fn assert_frame_exact(r: &mut Replay, mk_full: &dyn Fn() -> Replay, drv: &mut AnimDriver, base: &Scene, expect: &Scene, tag: &str) -> f64 {
    let (scene, rects) = drv.paint_frame(base);
    assert!(!rects.is_empty(), "{tag}: animated frame with no damage");
    let area: i64 = rects.iter().map(|q| ((q[2] - q[0]) * (q[3] - q[1])) as i64).sum();
    let frac = area as f64 / (1920.0 * 1080.0);
    let t0 = std::time::Instant::now();
    r.repaint(&scene, &rects);
    let us = t0.elapsed().as_micros();
    let mut full = mk_full();
    full.paint(expect);
    let diff = r.pm.data().iter().zip(full.pm.data()).filter(|(x, y)| x != y).count();
    assert_eq!(diff, 0, "{tag}: incremental frame differs from a full paint of the expected scene");
    eprintln!("{tag}: {} rect(s), {:.2}% of frame, repaint {us} µs, differing bytes {diff}", rects.len(), frac * 100.0);
    frac
}

/// Expected eased opacity of an out leg (from=1 to=0) at frame time t: 1 - e(p).
fn out_op(e: &Easing, t0: i64, dur: i64, t: i64) -> f32 {
    1.0 + (0.0 - 1.0) * e.eval(((t - t0) as f64 / dur as f64).clamp(0.0, 1.0)) as f32
}

#[test]
fn ease_in_out_fade_frames_are_byte_exact_both_legs() {
    let fdir = fonts();
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    assert_eq!(dl["items"].as_array().unwrap()[raw]["op"].as_f64().unwrap(), 1.0);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    assert_ne!(swap_sc.items[idx].hash, base.items[idx].hash, "the swap must change the item content");
    let rep = swap_sc.items[idx].clone();
    let mk = || -> Replay { let m = load_faces(&fdir); Replay::new(m) };

    let (t0, dur) = (100_000i64, 750i64);
    let ease = Easing::EaseInOut;
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    drv.add(Tween::opacity(idx, 1.0, 0.0, t0, dur, ease));
    drv.add(Tween::opacity(idx, 0.0, 1.0, t0, dur, ease).with_delay(dur).with_replace(rep.clone()));

    let mut r = mk();
    r.paint(&base);
    let mut max_frac: f64 = 0.0;
    // out leg (incl. exact boundary frames), swap frame, in leg, and one past the end (hold value)
    for t in [t0, t0 + 1, t0 + 94, t0 + 187, t0 + 188, t0 + 375, t0 + 562, t0 + 563, t0 + 700, t0 + 749,
              t0 + 750, t0 + 751, t0 + 844, t0 + 937, t0 + 1125, t0 + 1499, t0 + 1500, t0 + 1501] {
        clk.set(t);
        // the expected scene at this frame time
        let expect = if t < t0 + dur {
            base.replace_item(idx, Arc::new(base.items[idx].with_op(out_op(&ease, t0, dur, t))))
        } else if t < t0 + 2 * dur {
            let p = ((t - t0 - dur) as f64 / dur as f64).clamp(0.0, 1.0);
            base.replace_item(idx, Arc::new(rep.with_op(0.0 + (1.0 - 0.0) * ease.eval(p) as f32)))
        } else {
            base.replace_item(idx, Arc::new(rep.with_op(1.0)))
        };
        max_frac = max_frac.max(assert_frame_exact(&mut r, &mk, &mut drv, &base, &expect, &format!("fade t=+{}", t - t0)));
    }
    assert!(max_frac < 0.20, "fade damage {:.1}% exceeds 20% of the frame", max_frac * 100.0);
    assert_eq!(drv.next_wake(), None, "finished fill:forwards fade must schedule no wake (idle)");
}

#[test]
fn lite_stepped_fade_has_exactly_n_levels_per_leg_and_is_exact() {
    let fdir = fonts();
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    let rep = swap_sc.items[idx].clone();
    let mk = || -> Replay { let m = load_faces(&fdir); Replay::new(m) };

    let (t0, dur) = (200_000i64, 750i64);
    // D28 native lite steps: N = clamp(2, round(750/33), 60) = 23
    let n = FadeConfig { fade_ms: dur, ..Default::default() }.step_count();
    assert_eq!(n, 23);
    let ease = Easing::Steps(n, Jump::End);
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    let mut fade = MessageFade::new(FadeConfig { fade_ms: dur, lite: true, ..Default::default() }, vec![idx], vec![rep]);
    fade.begin(&mut drv, &base, t0);

    let mut r = mk();
    r.paint(&base);
    // sample the out leg every 25 ms plus frames straddling each step boundary (b, b+1 straddle each boundary D·j/N)
    let mut times: Vec<i64> = (0..=dur / 25).map(|k| t0 + 25 * k).collect();
    for j in 1..n { let b = dur * j as i64 / n as i64; times.push(t0 + b); times.push(t0 + b + 1); }
    times.sort(); times.dedup();
    let mut levels = vec![];
    for &t in &times {
        if t > t0 + dur { continue; }
        clk.set(t);
        let expect = if t < t0 + dur {
            levels.push(out_op(&ease, t0, dur, t));
            base.replace_item(idx, Arc::new(base.items[idx].with_op(out_op(&ease, t0, dur, t))))
        } else {
            base.replace_item(idx, Arc::new(base.items[idx].with_op(0.0)))
        };
        assert_frame_exact(&mut r, &mk, &mut drv, &base, &expect, &format!("lite t=+{}", t - t0));
    }
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap());
    levels.dedup();
    // jump-end across the leg shows exactly N levels (1, 1-1/N, ..., 1/N); 0 arrives only at the end
    let mut want: Vec<f32> = (0..n).map(|i| 1.0 - i as f32 / n as f32).collect();
    want.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert_eq!(levels.len(), n as usize, "stepped out leg levels {levels:?}, want {n}");
    for (g, w) in levels.iter().zip(&want) { assert!((g - w).abs() < 1e-7, "level {g} vs {w}"); }
}

#[test]
fn duration_zero_is_an_instant_swap_in_one_frame() {
    let fdir = fonts();
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    let rep = swap_sc.items[idx].clone();
    let mk = || -> Replay { let m = load_faces(&fdir); Replay::new(m) };

    let t0 = 50_000i64;
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    let mut fade = MessageFade::new(FadeConfig { fade_ms: 0, ..Default::default() }, vec![idx], vec![rep.clone()]);
    assert_eq!(fade.phase(t0 - 1), FadePhase::Idle);
    fade.begin(&mut drv, &base, t0);
    assert_eq!(fade.phase(t0), FadePhase::Shown);
    // the swap frame is painted once; nothing is scheduled after it (no fade frames exist)
    let mut r = mk();
    r.paint(&base);
    let expect = base.replace_item(idx, Arc::new(rep.with_op(rep.opacity())));
    assert_frame_exact(&mut r, &mk, &mut drv, &base, &expect, "instant swap");
    clk.set(t0 + 16);
    assert_eq!(drv.next_wake(), None, "instant swap must schedule no further frames");
}

#[test]
fn color_fade_ease_in_out_frames_are_byte_exact() {
    let fdir = fonts();
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let idx = scene_idx(&base, &dl, msg_raw(&dl));
    let vis = base.items[idx].color().expect("message item is text");
    let (t0, dur) = (10_000i64, 750i64);
    let ease = Easing::EaseInOut;
    let transparent = [0.0f32; 4];
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    drv.add(Tween::color(idx, vis, transparent, t0, dur, ease));

    let mk = || -> Replay { let m = load_faces(&fdir); Replay::new(m) };
    let mut r = mk();
    r.paint(&base);
    for t in [t0, t0 + 375, t0 + 376, t0 + 749, t0 + 750] {
        clk.set(t);
        let p = ((t - t0) as f64 / dur as f64).clamp(0.0, 1.0);
        // the expected colour is the driver's own premultiplied lerp (its semantics are pinned by
        // lerp_color_is_premultiplied below); the frame test is about the repaint path staying exact
        let c = dashgo_kiosk::anim::lerp_color(vis, transparent, ease.eval(p) as f32);
        let expect = base.replace_item(idx, Arc::new(base.items[idx].with_color(c)));
        assert_frame_exact(&mut r, &mk, &mut drv, &base, &expect, &format!("color t=+{}", t - t0));
    }
}

#[test]
fn lerp_color_is_premultiplied() {
    use dashgo_kiosk::anim::lerp_color;
    let white = [232.0f32, 232.0, 234.0, 1.0];
    let clear = [0.0f32; 4];
    // fading to transparent: RGB stays the hue (within float round-trip), alpha scales by (1-t)
    for t in [0.0f32, 0.25, 0.5, 0.75, 1.0] {
        let c = lerp_color(white, clear, t);
        assert!((c[3] - (1.0 - t)).abs() < 1e-6, "alpha at {t}: {}", c[3]);
        if t < 1.0 {
            for i in 0..3 {
                assert!((c[i] - white[i]).abs() < 1e-3 * white[i], "rgb drift at {t}: {:?} from {white:?}", c);
            }
        }
    }
    // two opaque colours: plain RGB midpoint at t=0.5
    let m = lerp_color([0.0, 0.0, 0.0, 1.0], [255.0, 128.0, 64.0, 1.0], 0.5);
    assert!((m[0] - 127.5).abs() < 1e-3 && (m[1] - 64.0).abs() < 1e-3 && (m[2] - 32.0).abs() < 1e-3 && (m[3] - 1.0).abs() < 1e-6, "{m:?}");
    // premultiplied specifically: half-fading a half-alpha colour does NOT blend toward black RGB
    let half = lerp_color([200.0, 100.0, 50.0, 0.5], [0.0, 0.0, 0.0, 0.0], 0.5);
    assert!((half[3] - 0.25).abs() < 1e-6 && (half[0] - 200.0).abs() < 0.5, "{half:?}");
}

#[test]
fn idle_schedule_wakes_then_goes_quiet() {
    let t0 = 1_000i64;
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(50, clk.time_fn());
    assert_eq!(drv.next_wake(), None, "no tweens = idle, no frames scheduled");
    // a delayed tween: the only pending wake is its active start
    drv.add(Tween::opacity(0, 1.0, 0.0, t0, 500, Easing::Linear).with_delay(1000));
    assert_eq!(drv.next_wake(), Some(t0 + 1000));
    // active: fixed 50 ms grid anchored at the active start, and the exact end is always hit
    clk.set(t0 + 1000);
    assert_eq!(drv.next_wake(), Some(t0 + 1050));
    clk.set(t0 + 1010);
    assert_eq!(drv.next_wake(), Some(t0 + 1050));
    clk.set(t0 + 1490);
    assert_eq!(drv.next_wake(), Some(t0 + 1500)); // exact end (final eased value)
    clk.set(t0 + 1500);
    assert_eq!(drv.next_wake(), None, "finished fill:forwards tween wakes nobody");
    // fill:none gets its end (revert) frame scheduled, then is reaped and goes quiet
    let one_item = Scene::from_json(&json!({"items": [
        {"k": "t", "ff": "dejavu sans", "fw": "400", "fs": 10, "ls": 0, "c": "rgb(255,255,255)",
         "g": [], "op": 1.0, "clip": [0, 0, 1920, 1080], "zp": [], "pos": 0, "o": 0}]}));
    let mut drv2 = AnimDriver::new(50, clk.time_fn());
    drv2.add(Tween::opacity(0, 1.0, 0.0, t0, 500, Easing::Linear).with_fill(Fill::None));
    clk.set(t0);
    assert_eq!(drv2.next_wake(), Some(t0 + 50)); // normal grid; the end tick (revert) is also scheduled
    assert!(drv2.active());
    clk.set(t0 + 500);
    drv2.paint_frame(&one_item); // revert frame painted at the end
    clk.set(t0 + 501);
    drv2.paint_frame(&one_item); // reap
    assert!(!drv2.active());
    assert_eq!(drv2.next_wake(), None);
}
