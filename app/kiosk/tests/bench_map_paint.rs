//! FX109b bench (ignored; run on the device): what one interactive-map FRAME costs — the surface
//! build and the full raster of a docked 1920x1080 map with a full 40-tile grid — so a "not
//! snappy" report can be answered with numbers. `cargo test --release --test bench_map_paint --
//! --ignored --nocapture` with `DASHGO_KIOSK_FONTS` set.
use std::sync::Arc;
use std::time::Instant;

use dashgo_kiosk::layout::map_tiles;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::map::{self as paint, MapPaint};

fn tile(seed: u8) -> Arc<tiny_skia::Pixmap> {
    let mut px = tiny_skia::Pixmap::new(256, 256).expect("pixmap");
    for (i, p) in px.pixels_mut().iter_mut().enumerate() {
        let v = (i as u32).wrapping_mul(2654435761).wrapping_add(seed as u32);
        *p = tiny_skia::PremultipliedColorU8::from_rgba((v >> 8) as u8, (v >> 16) as u8, (v >> 24) as u8, 255).unwrap();
    }
    Arc::new(px)
}

#[test]
#[ignore]
fn bench_map_frame() {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&dir));
    let vp = (1920.0, 1080.0);
    let stage = paint::geom_kb(vp, false).stage;
    let pool: Vec<_> = (0..48).map(|i| tile(i as u8)).collect();
    let mut build_ms = Vec::new();
    let mut paint_ms = Vec::new();
    for f in 0..30 {
        // A pan of 7.3 px per frame (fractional on purpose: the painter rounds).
        let pan = (f as f64 * 7.3, f as f64 * 3.1);
        let (slots, _) = map_tiles::view(41.8787, -87.6403, 15, stage, pan);
        let tiles: Vec<_> = slots.iter().enumerate().map(|(i, s)| (*s, pool[i % pool.len()].clone())).collect();
        let p = MapPaint { vp, title: "OpenStreetMap", query: "Union Station", zoom: 15, tiles, marker: None, rows: Vec::new(), has_base: true, shifted: false, keyboard: false, notice: None, stand_ins: Vec::new() };
        let t0 = Instant::now();
        let (_b, sc) = paint::build_scene(&p, &mut rp);
        let t1 = Instant::now();
        rp.paint(&sc);
        let t2 = Instant::now();
        if f >= 5 {
            build_ms.push((t1 - t0).as_secs_f64() * 1e3);
            paint_ms.push((t2 - t1).as_secs_f64() * 1e3);
        }
    }
    let med = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    println!("BENCH map frame (docked, 1920x1080, {} tiles): build median {:.1} ms, full paint median {:.1} ms",
        map_tiles::view(41.8787, -87.6403, 15, stage, (0.0, 0.0)).0.len(), med(&mut build_ms), med(&mut paint_ms));
}
