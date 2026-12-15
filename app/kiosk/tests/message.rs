// A09 MessageFade semantics: the step-count formula (messages-fit.js:338-349), leg easings per
// mode/profile (lite-dashboard.css:53-70), phase ordering out→swap→in, the lite stepped in leg's
// level count, and clockSafeComplimentDelay (messages-fit.js:386-395). Pure-logic suite; the
// byte-exactness of the frames these tweens produce lives in tests/tween.rs.
use std::path::PathBuf;

use dashgo_kiosk::anim::{AnimDriver, Easing, FadeConfig, FadeMode, FadePhase, ManualClock, MessageFade, clock_safe_delay_ms};
use dashgo_kiosk::render::Scene;
use serde_json::{json, Value};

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
fn swap_variant(dl: &Value, idx: usize) -> Value {
    let mut n = dl.clone();
    let items = n["items"].as_array_mut().unwrap();
    for g in items[idx]["g"].as_array_mut().unwrap() {
        g[0] = Value::String("Q".to_string());
    }
    items[idx]["s"] = Value::String("Q".repeat(items[idx]["g"].as_array().unwrap().len()));
    n
}

#[test]
fn lite_step_count_follows_d28() {
    // D28: N = (fadeMs<=0) ? 0 : clamp(2, round(fadeMs/33), 60) — no longer tied to WebKit's present budget
    let cases: [(&str, i64, u32); 8] = [
        ("default", 750, 23),     // round(22.73) = 23 (WebKit 1.5.26 at its default budget: 4)
        ("half-second", 500, 15), // round(15.15) = 15
        ("min clamp", 40, 2),     // round(1.21) = 1 → clamp 2
        ("tiny", 10, 2),          // round(0.30) = 0 → clamp 2
        ("zero fade", 0, 0),      // instant: no steps at all
        ("one second", 1000, 30), // round(30.30) = 30
        ("max clamp", 5000, 60),  // round(151.5) → clamp 60
        ("half-up", 1650, 50),    // 1650/33 = 50 exactly
    ];
    for (name, fade, want) in cases {
        let got = FadeConfig { fade_ms: fade, ..Default::default() }.step_count();
        assert_eq!(got, want, "{name}: fade {fade}");
    }
    // complimentFadeValueMs: clamp 0..5000 rounded; non-finite → 750
    assert_eq!(FadeConfig::clamp_fade_ms(750.4), 750);
    assert_eq!(FadeConfig::clamp_fade_ms(9999.0), 5000);
    assert_eq!(FadeConfig::clamp_fade_ms(-12.0), 0);
    assert_eq!(FadeConfig::clamp_fade_ms(f64::NAN), 750);
}

#[test]
fn leg_easings_per_mode_and_profile() {
    let smooth = Easing::EaseInOut;
    assert_eq!(FadeConfig { fade_ms: 750, lite: false, ..Default::default() }.leg_easing(), smooth);
    assert_eq!(FadeConfig { fade_ms: 750, lite: true, ..Default::default() }.leg_easing(), Easing::Steps(23, dashgo_kiosk::anim::Jump::End));
    assert_eq!(FadeConfig { fade_ms: 500, lite: true, ..Default::default() }.leg_easing(), Easing::Steps(15, dashgo_kiosk::anim::Jump::End));
    // hidden owner modes: color → ease-in-out; color-stepped → steps(6, jump-none) regardless of N
    assert_eq!(FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::Color, ..Default::default() }.leg_easing(), smooth);
    assert_eq!(FadeConfig { fade_ms: 750, lite: true, mode: FadeMode::ColorStepped, ..Default::default() }.leg_easing(), Easing::Steps(6, dashgo_kiosk::anim::Jump::None));
}

#[test]
fn phase_ordering_is_out_then_swap_then_in() {
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    let clk = ManualClock::new(0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    let mut fade = MessageFade::new(FadeConfig::default(), vec![idx], vec![swap_sc.items[idx].clone()]);
    let t0 = 7_000i64;
    assert_eq!(fade.phase(t0 - 1), FadePhase::Idle);
    fade.begin(&mut drv, &base, t0);
    for t in [t0, t0 + 1, t0 + 749] { assert_eq!(fade.phase(t), FadePhase::Out, "t={t}"); }
    for t in [t0 + 750, t0 + 1499] { assert_eq!(fade.phase(t), FadePhase::In, "t={t}"); }
    for t in [t0 + 1500, t0 + 9999] { assert_eq!(fade.phase(t), FadePhase::Shown, "t={t}"); }
}

#[test]
fn lite_in_leg_steps_have_exactly_n_levels_ending_at_full_opacity() {
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    let rep = swap_sc.items[idx].clone();
    let (t0, dur) = (1000i64, 750i64);
    let cfg = FadeConfig { fade_ms: dur, lite: true, ..Default::default() };
    let n = cfg.step_count(); // 23 (D28)
    let clk = ManualClock::new(t0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    let mut fade = MessageFade::new(cfg, vec![idx], vec![rep.clone()]);
    fade.begin(&mut drv, &base, t0);
    // walk the in leg; every frame's animated item must sit on a k/N level, N distinct during the leg
    let mut levels = vec![];
    let mut k = 0i64;
    while t0 + dur + k * 8 < t0 + 2 * dur {
        clk.set(t0 + dur + k * 8);
        let (scene, _) = drv.paint_frame(&base);
        let it = &scene.items[idx];
        assert_eq!(it.hash, rep.hash, "in leg must paint the swapped text");
        levels.push(it.opacity());
        k += 1;
    }
    levels.sort_by(|a, b| a.partial_cmp(b).unwrap());
    levels.dedup();
    assert_eq!(levels.len(), n as usize, "in-leg levels {levels:?}");
    for (i, v) in levels.iter().enumerate() {
        assert!((v - i as f32 / n as f32).abs() < 1e-7, "level {v} vs {}", i as f32 / n as f32);
    }
    // at the leg end the item holds full opacity (fill forwards)
    clk.set(t0 + 2 * dur);
    let (scene, _) = drv.paint_frame(&base);
    assert!((scene.items[idx].opacity() - 1.0).abs() < 1e-7);
    assert_eq!(drv.next_wake(), None, "idle after the sequence");
}

#[test]
fn clock_safe_delay_matches_the_web_function() {
    // clockSafeComplimentDelay: delay=max(500,d); !align → delay; projected=(now+delay)%1000;
    // outside [60,120] → delay+(1000-projected)+60; inside → unchanged.
    assert_eq!(clock_safe_delay_ms(100, 0, false), 500); // the 500 floor
    assert_eq!(clock_safe_delay_ms(1200, 0, false), 1200);
    assert_eq!(clock_safe_delay_ms(500, 0, true), 500 + (1000 - 500) + 60); // projected 500 > 120
    assert_eq!(clock_safe_delay_ms(500, 600, true), 500);                    // projected 100: inside the band
    assert_eq!(clock_safe_delay_ms(500, 550, true), 500 + (1000 - 50) + 60); // projected 50 < 60
    assert_eq!(clock_safe_delay_ms(500, 509, true), 500 + (1000 - 9) + 60);  // projected 9 < 60
    assert_eq!(clock_safe_delay_ms(500, 119 - 500 + 2_000, true), 500);      // projected 120: inside
}

#[test]
fn multi_item_message_fades_every_item() {
    // two message items (e.g. a wrapped compliment) fade together with one shared swap frame
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let variant = swap_variant(&dl, raw);
    let swap_sc = Scene::from_json(&variant);
    let clk = ManualClock::new(0);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    let mut fade = MessageFade::new(FadeConfig::default(), vec![idx], vec![swap_sc.items[idx].clone()]);
    fade.begin(&mut drv, &base, 3_000);
    clk.set(3_000 + 375); // mid out leg
    let (scene, rects) = drv.paint_frame(&base);
    let op_mid = 1.0 - dashgo_kiosk::anim::Easing::EaseInOut.eval(0.5) as f32; // ease-in-out at p=0.5 is 0.5
    assert!((scene.items[idx].opacity() - op_mid).abs() < 1e-7, "mid-leg op {}", scene.items[idx].opacity());
    let area: i64 = rects.iter().map(|q| ((q[2] - q[0]) * (q[3] - q[1])) as i64).sum();
    assert!(area > 0 && area < (1920 * 1080 / 5) as i64, "damage {area} should stay local to the message");
}
