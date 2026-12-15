//! FX103 gate: a fade step painted from the ink map leaves the frame byte-identical to the same step
//! blitted glyph by glyph (`paint_one`), over colours, alphas (incl. 0 and 1), clipped runs,
//! overlapping items (the `multi` path), both storage modes (a flat panel = TABLE, a background with
//! thousands of colours = DIRECT), and placement / clip changes mid-leg (the map must rebuild).
use std::sync::Arc;

use serde_json::json;
use tiny_skia::Pixmap;

use super::super::fontreg;
use super::super::scene::{Item, Scene};
use super::super::Replay;
use super::InkSlot;

fn faces() -> Vec<super::super::Face> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    fontreg::load_faces_in(&dir, &[])
}

fn value(text: &str, r: [f32; 4], px: f32, clip: Option<[f32; 4]>) -> Arc<Item> {
    let mut v = json!({ "k": "v", "op": 1.0, "r": r, "ff": "\"Libre Franklin\", \"DejaVu Sans\", sans-serif", "fw": "600",
        "fs": px, "ls": 0.0, "c": "rgb(240, 236, 220)", "text": text, "owner": "t", "ta": "center" });
    if let Some(c) = clip { v["clip"] = json!(c); }
    Scene::from_json(&json!({ "items": [v] })).items[0].clone()
}

/// `busy`: a colour per pixel (DIRECT mode); else a flat panel with one darker band (TABLE mode).
fn paint_bg(pm: &mut Pixmap, busy: bool) {
    let w = pm.width() as usize;
    for (i, px) in pm.data_mut().as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (i % w, i / w);
        let c = if busy { [(x * 7 + y) as u8, (y * 5) as u8, (x ^ y) as u8, 255] }
            else if (250..260).contains(&y) { [20, 24, 31, 255] } else { [31, 36, 44, 255] };
        px.copy_from_slice(&c);
    }
}

/// One step both ways from the same frame; returns (blit frame, ink frame, ink engaged).
fn step(r: &mut Replay, slot: &mut InkSlot, p: [i32; 4], bg: &Pixmap, items: &[Arc<Item>]) -> (Vec<u8>, Vec<u8>, bool) {
    let refs: Vec<&Arc<Item>> = items.iter().collect();
    let restore = |r: &mut Replay| {
        let (pw, stride) = ((p[2] - p[0]) as usize, r.pm.width() as usize);
        for y in p[1]..p[3] {
            let o = (y as usize * stride + p[0] as usize) * 4;
            let so = (y - p[1]) as usize * pw * 4;
            r.pm.data_mut()[o..o + pw * 4].copy_from_slice(&bg.data()[so..so + pw * 4]);
        }
    };
    restore(r);
    for it in &refs { r.paint_one(it); }
    let a = r.pm.data().to_vec();
    restore(r);
    let hit = r.fade_ink(slot, p, p, bg, &refs);
    if !hit { for it in &refs { r.paint_one(it); } }
    (a, r.pm.data().to_vec(), hit)
}

fn case(busy: bool) {
    let mut r = Replay::new(faces());
    paint_bg(&mut r.pm, busy);
    let p = [100, 200, 1300, 420];
    let mut bg = Pixmap::new((p[2] - p[0]) as u32, (p[3] - p[1]) as u32).unwrap();
    {
        let (pw, stride) = ((p[2] - p[0]) as usize, r.pm.width() as usize);
        for y in p[1]..p[3] {
            let o = (y as usize * stride + p[0] as usize) * 4;
            let so = (y - p[1]) as usize * pw * 4;
            bg.data_mut()[so..so + pw * 4].copy_from_slice(&r.pm.data()[o..o + pw * 4]);
        }
    }
    let lines = vec![
        value("You are doing great — keep going, fi ffl!", [110.0, 210.0, 1180.0, 70.0], 44.0, None),
        // overlaps line one's box: every pixel both can write is a `multi`
        value("Overlapping second line WAVY", [130.0, 236.0, 1100.0, 70.0], 40.0, None),
        // a run cut by its clip mid-glyph
        value("Clipped at the edge of its own box", [110.0, 320.0, 1180.0, 60.0], 36.0, Some([300.0, 330.0, 900.0, 370.0])),
        value("", [110.0, 380.0, 1180.0, 30.0], 30.0, None),
    ];
    let mut slot = InkSlot::with_off(false);
    let (mut n, mut hits) = (0, 0);
    for c in [[240.0, 236.0, 220.0, 1.0], [12.0, 250.0, 99.0, 0.8], [255.0, 0.0, 128.0, 0.33]] {
        for op in [1.0f32, 0.97, 0.5, 0.1234, 0.004, 0.0] {
            let items: Vec<Arc<Item>> = lines.iter().map(|it| Arc::new(it.with_color(c).with_op(op))).collect();
            let (a, b, hit) = step(&mut r, &mut slot, p, &bg, &items);
            assert!(a == b, "busy={busy} colour {c:?} op {op}: the ink map changed pixels");
            hits += hit as usize;
            n += 1;
        }
    }
    assert_eq!(hits, n, "busy={busy}: every step must take the ink path (no silent fallback)");
    let m = slot.map.as_ref().expect("a live map");
    assert!(!m.multi.is_empty(), "busy={busy}: the case must exercise overlapping blits");
    if busy {
        assert!(m.singles.is_empty() && m.direct.len() > 1000, "a many-colour background runs DIRECT");
    } else {
        assert!(m.direct.is_empty() && m.palette.len() == 2 && m.singles.len() > 1000, "a flat panel runs TABLE ({} colours)", m.palette.len());
    }
    // a placement change mid-leg (same text, box moved 3 px; same item count): the map is rebuilt,
    // the pixels still match
    let mut moved = lines.clone();
    moved[0] = value("You are doing great — keep going, fi ffl!", [113.0, 210.0, 1180.0, 70.0], 44.0, None);
    let (a, b, hit) = step(&mut r, &mut slot, p, &bg, &moved);
    assert!(hit && a == b, "busy={busy}: a moved run must rebuild the map");
    // only the CLIP differs (the placement cache does not key on it): rebuilt too
    let mut clipped = moved.clone();
    clipped[1] = Arc::new(clipped[1].with_clip([400.0, 200.0, 700.0, 300.0]));
    let (a, b, hit) = step(&mut r, &mut slot, p, &bg, &clipped);
    assert!(hit && a == b, "busy={busy}: a re-clipped run must rebuild the map");
    // ink outside the restored band: the map refuses and the frame is untouched
    let refs: Vec<&Arc<Item>> = moved.iter().collect();
    let before = r.pm.data().to_vec();
    assert!(!r.fade_ink(&mut slot, p, [0, 0, 1, 1], &bg, &refs), "ink outside the restored band must fall back");
    assert!(r.pm.data() == &before[..], "a refused step must not write");
    // the lever
    let mut off = InkSlot::with_off(true);
    assert!(!r.fade_ink(&mut off, p, p, &bg, &refs));
}

#[test]
fn the_ink_map_paints_the_blit_pixels_on_a_flat_panel() { case(false); }

#[test]
fn the_ink_map_paints_the_blit_pixels_on_a_busy_background() { case(true); }
