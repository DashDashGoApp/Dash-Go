//! FX101 gate: a value item painted through the placement cache is byte-identical to the same item
//! painted from a cold cache (the pre-FX101 body: place, probe, blit) — over colours, opacities,
//! alignments, cap references, letter spacing, a settings change and a repeat of every case.
use super::super::fontreg;
use super::super::scene::ValueItem;
use super::super::Replay;

fn faces() -> Vec<super::super::Face> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    fontreg::load_faces_in(&dir, &[])
}

fn item(text: &str, ta: Option<&str>, ls: f32, px: f32, c: [f32; 4]) -> ValueItem {
    ValueItem { r: [40.0, 30.0, 700.0, 90.0], stack: "\"Libre Franklin\", \"DejaVu Sans\", sans-serif".into(), weight: 600,
        px, ls, c, text: text.chars().collect(), ta: ta.map(str::to_string) }
}

fn cases() -> Vec<ValueItem> {
    let mut v = Vec::new();
    for (i, op) in [255.0f32, 200.0, 17.0].into_iter().enumerate() {
        let c = [230.0, 120.0 + i as f32 * 30.0, 40.0, op / 255.0];
        v.push(item("You are doing great — keep going!", None, 0.0, 32.0, c));
        v.push(item("Centred line fi ffl", Some("center"), 0.6, 28.5, c));
        v.push(item("12:34", Some("right"), 0.0, 64.0, c));
        v.push(item(":56", Some("right|cap:30,90,64"), 0.0, 30.0, c));
        v.push(item("  spaced  out  ", Some("end"), 1.25, 20.0, c));
        // the same box/face/size as the first line, only the TEXT differs (a key that forgot the
        // text would paint the first line's glyphs here)
        v.push(item("Different words, same box", None, 0.0, 32.0, c));
        let mut moved = item("Different words, same box", None, 0.0, 32.0, c);
        moved.r[0] += 3.0; // only the BOX differs
        v.push(moved);
    }
    v
}

fn paint(r: &mut Replay, it: &ValueItem, op: f32, cold: bool) -> Vec<u8> {
    r.pm.fill(tiny_skia::Color::from_rgba8(12, 14, 20, 255));
    if cold { r.vruns.clear(); }
    r.paint_value(it, op, [0.0, 0.0, 1920.0, 1080.0]);
    r.pm.data().to_vec()
}

#[test]
fn a_cached_value_run_paints_the_cold_pixels() {
    let mut cold = Replay::new(faces());
    let mut warm = Replay::new(faces());
    let mut n = 0;
    for round in 0..2 {
        for it in cases() {
            for op in [1.0f32, 0.5, 0.04] {
                let a = paint(&mut cold, &it, op, true);
                let b = paint(&mut warm, &it, op, false);
                assert!(a == b, "round {round} text {:?} ta {:?} op {op}", it.text.iter().collect::<String>(), it.ta);
                n += 1;
            }
        }
    }
    assert!(warm.vruns.v.len() >= 5 && n == 126, "the warm Replay must actually hit its cache");
    // a placement setting change must re-place, never reuse
    for r in [&mut cold, &mut warm] { r.bold_adv = 0.5; r.hint = !r.hint; }
    for it in cases() {
        assert!(paint(&mut cold, &it, 1.0, true) == paint(&mut warm, &it, 1.0, false), "after a settings change");
    }
}
