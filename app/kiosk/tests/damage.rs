// Gate T1(b): partial repaint is exact. For each mutation, full(old) → repaint(new, diff_damage(old, new))
// must be byte-identical to full(new), and the damage must stay local (not silently the whole screen).
use std::path::PathBuf;

use dashgo_kiosk::render::{diff_damage, load_faces, Replay, Scene};
use serde_json::Value;

fn fonts() -> String { std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory") }
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

/// first text item whose glyphs sit inside `area` gets its characters rotated (a clock/ticker tick)
fn tick_text(dl: &Value, area: [f32; 4]) -> Value {
    let mut n = dl.clone();
    for it in n["items"].as_array_mut().unwrap() {
        if it["k"] != "t" { continue; }
        let g = it["g"].as_array().unwrap();
        if g.is_empty() || !g.iter().all(|g| { let (x, y) = (g[1].as_f64().unwrap() as f32, g[2].as_f64().unwrap() as f32);
            x >= area[0] && y >= area[1] && x <= area[2] && y <= area[3] }) { continue; }
        let mut chars = String::new();
        for g in it["g"].as_array_mut().unwrap() {
            let c = g[0].as_str().unwrap().chars().next().unwrap();
            let c2 = if c.is_ascii_digit() { (b'0' + (c as u8 - b'0' + 1) % 10) as char } else if c.is_ascii_uppercase() { (b'A' + (c as u8 - b'A' + 1) % 26) as char } else { c };
            g[0] = Value::String(c2.to_string());
            chars.push(c2);
        }
        it["s"] = Value::String(chars);
        return n;
    }
    panic!("no text item inside {area:?}");
}

fn check(name: &str, old: &Value, new: &Value, fdir: &str, max_area_frac: f64) {
    let (old, new) = (&Scene::from_json(old), &Scene::from_json(new));
    let mut a = Replay::new(load_faces(fdir));
    a.paint(old);
    let rects = diff_damage(old, new);
    assert!(!rects.is_empty(), "{name}: no damage for a real change");
    let area: i64 = rects.iter().map(|r| ((r[2] - r[0]) * (r[3] - r[1])) as i64).sum();
    let frac = area as f64 / (1920.0 * 1080.0);
    let t0 = std::time::Instant::now();
    a.repaint(new, &rects);
    let us = t0.elapsed().as_micros();
    let mut b = Replay::new(load_faces(fdir));
    b.paint(new);
    let diff = a.pm.data().iter().zip(b.pm.data()).filter(|(x, y)| x != y).count();
    eprintln!("{name}: {} rect(s), {:.2}% of frame, repaint {us} µs, differing bytes {diff}", rects.len(), frac * 100.0);
    assert_eq!(diff, 0, "{name}: partial repaint differs from a full repaint");
    assert!(frac <= max_area_frac, "{name}: damage {:.1}% exceeds {:.1}%", frac * 100.0, max_area_frac * 100.0);
}

#[test]
fn clock_tick_repaint_is_exact_and_local() {
    let fdir = fonts();
    let old = load("main");
    let new = tick_text(&old, [1540.0, 60.0, 1920.0, 140.0]); // sidebar clock row
    check("clock tick", &old, &new, &fdir, 0.05);
}

#[test]
fn calendar_text_change_is_exact_and_local() {
    let fdir = fonts();
    let old = load("main");
    let new = tick_text(&old, [0.0, 100.0, 1500.0, 1000.0]);
    check("calendar chip", &old, &new, &fdir, 0.05);
}

#[test]
fn popup_open_and_close_repaint_is_exact() {
    let fdir = fonts();
    let (main, day) = (load("main"), load("day"));
    check("popup open", &main, &day, &fdir, 1.0);
    check("popup close", &day, &main, &fdir, 1.0);
}

/// main + the overlay layer (top-level z ≥ 95: popups 110, launcher 120, keyboard 95/10020) of another scene
fn with_overlay(base: &Value, scene: &Value) -> Value {
    let mut n = base.clone();
    let top: Vec<Value> = scene["items"].as_array().unwrap().iter()
        .filter(|it| it["zp"].as_array().and_then(|a| a.first()).and_then(|v| v.as_i64()).unwrap_or(0) >= 95).cloned().collect();
    assert!(!top.is_empty());
    n["items"].as_array_mut().unwrap().extend(top);
    n
}

/// drive `Replay::update` through a sequence; after every step the frame must equal a full repaint
fn run(name: &str, steps: &[Value], fdir: &str) {
    let steps: Vec<Scene> = steps.iter().map(Scene::from_json).collect();
    let mut a = Replay::new(load_faces(fdir));
    a.paint(&steps[0]);
    for (i, w) in steps.windows(2).enumerate() {
        let t0 = std::time::Instant::now();
        let rects = a.update(&w[0], &w[1]);
        let us = t0.elapsed().as_micros();
        let mut b = Replay::new(load_faces(fdir));
        b.paint(&w[1]);
        let diff = a.pm.data().iter().zip(b.pm.data()).filter(|(x, y)| x != y).count();
        let area: i64 = rects.iter().map(|r| ((r[2] - r[0]) * (r[3] - r[1])) as i64).sum();
        eprintln!("{name} step {}: {} µs, present {:.1}% of frame, differing bytes {diff}", i + 1, us, area as f64 / 20736.0);
        assert_eq!(diff, 0, "{name} step {}: update() differs from a full repaint", i + 1);
    }
}

#[test]
fn popup_lifecycle_with_clock_ticking_underneath() {
    let fdir = fonts();
    let main = load("main");
    let open = with_overlay(&main, &load("day"));
    let main2 = tick_text(&main, [1540.0, 60.0, 1920.0, 140.0]);
    let open2 = with_overlay(&main2, &load("day"));
    // open → clock ticks under the popup → close (restore must show the NEW clock)
    run("day popup", &[main.clone(), open, open2, main2], &fdir);
}

#[test]
fn launcher_and_keyboard_overlays() {
    let fdir = fonts();
    let main = load("main");
    let menu = with_overlay(&main, &load("menu"));
    let osk = with_overlay(&main, &load("osk"));
    run("launcher", &[main.clone(), menu, main.clone()], &fdir);
    run("keyboard", &[main.clone(), osk, main], &fdir);
}
