//! FX48 (R7 box-shadow clipping, R8 image downscale) — the two OWNER-APPROVED visible changes,
//! scored against the engine that defines "correct" here: WebKitGTK 2.52.6, the same build that
//! produced every committed `fixtures/visual/png/*.png`.
//!
//! Ground truth: `fixtures/fx48/wk_probe.png`, one 1000x480 WebKit snapshot of
//! `tools/capture/fx48_probe.html` (captured by `tools/capture/fx48_probe.py`, which asserts the
//! capture is byte-stable across two snapshots). The page holds six font-free probes, and the
//! display list below places the SAME elements at the SAME CSS geometry, read off the page
//! (the page's D/E bitmap probes belong to R8 and are asserted there):
//!
//!   A  card `0 6px 18px rgba(0,0,0,.55)`, r=12, `rgba(10,20,40,.5)` over an opaque 200x160 panel
//!      (R7: an outer shadow must be clipped to the OUTSIDE of the rounded border box, so it may
//!      not tint the card's own semi-transparent interior)
//!   B  `inset 0 4px 10px rgba(0,0,0,.6)`, r=14 on a 160x120 box           (R7: the inset ring)
//!   C  1 px solid black border, r=16 on a 160x120 light box              (R7: border ring vs radius)
//!   F  A again with `6px` SPREAD — CSS grows the shadow radius by S      (R7: spread geometry)
//!   G  `0 4px 8px`  and  H  `0 6px 30px`                                  (R7: the sigma ladder)
//!   D1/D2/D3  the 240x160 photo at 120x80 / 96x64 / 60x40 (0.5x/0.4x/0.25x)  (R8: prefilter)
//!   E  a 120x100 map tile at 168x140 (1.4x)                              (R8: bilinear stays)
//!
//! Nothing here depends on fonts (`DASHGO_KIOSK_FONTS` is NOT needed), so this gate runs anywhere.
//! The reported numbers are MAD/255, the max per-channel delta and the share of differing pixels
//! per probe; the asserted caps are the post-FX48 values with headroom, and the semantic tests at
//! the bottom pin the behaviours themselves, so a renderer change that happens to keep MAD low
//! cannot quietly undo the intent.
use std::path::PathBuf;

use dashgo_kiosk::render::{Replay, Scene};
use dashgo_kiosk::visual::metrics::{Crop, Rgba, crop_mad};
use serde_json::{Value, json};
use tiny_skia::Pixmap;

fn fix(rel: &str) -> PathBuf { PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/fx48").join(rel) }

/// Minimal standard base64 (no dependency): the display list carries bitmaps as `data:` URIs.
fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(A[(n >> 18) as usize & 63] as char);
        out.push(A[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { A[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { A[n as usize & 63] as char } else { '=' });
    }
    out
}

fn data_uri(name: &str) -> String {
    format!("data:image/png;base64,{}", b64(&std::fs::read(fix(name)).expect("fixture image")))
}

/// A box item as the scene builder emits it: `bs`/`bc` are the four per-side styles/colours.
fn boxy(r: [f64; 4], rad: f64, bg: &str, sh: &str, bw: [f64; 4], bc: &str) -> Value {
    json!({ "k":"b", "r":r, "rad":[rad,rad,rad,rad], "bg":bg, "sh":sh, "bgi":"none", "op":1.0,
            "bw":bw, "bs":["solid","solid","solid","solid"], "bc":[bc,bc,bc,bc] })
}

/// The five probes as one display list, in paint order (`pos` is the z-within-parent key).
fn probe_scene() -> Scene {
    let mut items = vec![
        // A: the bright panel under the card (index 0, painted first)
        boxy([20.0, 20.0, 200.0, 160.0], 8.0, "rgb(210,215,225)", "none", [0.0; 4], "rgb(0,0,0)"),
        // A: the translucent card with the blurred outer shadow
        boxy([60.0, 50.0, 120.0, 90.0], 12.0, "rgba(10,20,40,0.5)", "rgba(0,0,0,0.55) 0px 6px 18px 0px", [0.0; 4], "rgb(0,0,0)"),
        // B: inset shadow
        boxy([250.0, 20.0, 160.0, 120.0], 14.0, "rgb(200,200,205)", "rgba(0,0,0,0.6) 0px 4px 10px 0px inset", [0.0; 4], "rgb(0,0,0)"),
        // C: hairline border with a radius
        boxy([440.0, 20.0, 160.0, 120.0], 16.0, "rgb(245,245,248)", "none", [1.0; 4], "rgb(0,0,0)"),
        // F: the A card again, now with a POSITIVE SPREAD — CSS grows the shadow radius by it
        boxy([20.0, 240.0, 200.0, 160.0], 8.0, "rgb(210,215,225)", "none", [0.0; 4], "rgb(0,0,0)"),
        boxy([60.0, 270.0, 110.0, 80.0], 10.0, "rgba(10,20,40,0.5)", "rgba(0,0,0,0.45) 0px 8px 12px 6px", [0.0; 4], "rgb(0,0,0)"),
        // G/H: the small and the large blur rungs (blur 8 -> sigma 4; blur 30 -> sigma 15)
        boxy([620.0, 20.0, 160.0, 120.0], 8.0, "rgb(210,215,225)", "none", [0.0; 4], "rgb(0,0,0)"),
        boxy([650.0, 40.0, 100.0, 60.0], 8.0, "rgba(10,20,40,0.5)", "rgba(0,0,0,0.5) 0px 4px 8px 0px", [0.0; 4], "rgb(0,0,0)"),
        boxy([820.0, 20.0, 160.0, 120.0], 8.0, "rgb(210,215,225)", "none", [0.0; 4], "rgb(0,0,0)"),
        boxy([850.0, 40.0, 100.0, 60.0], 8.0, "rgba(10,20,40,0.5)", "rgba(0,0,0,0.5) 0px 6px 30px 0px", [0.0; 4], "rgb(0,0,0)"),
    ];
    let photo = data_uri("photo_240x160.png");
    let tile = data_uri("tile_120x100.png");
    for (r, uri) in [
        ([300.0, 240.0, 120.0, 80.0], &photo), // 0.5x
        ([300.0, 340.0, 96.0, 64.0], &photo),  // 0.4x — the box-prefilter path
        ([300.0, 420.0, 60.0, 40.0], &photo),  // 0.25x — the ladder's second rung
        ([440.0, 240.0, 168.0, 140.0], &tile), // 1.4x — the bilinear path that stays
    ] {
        items.push(json!({ "k":"i", "r":r, "src":uri, "op":1.0 }));
    }
    let items: Vec<Value> = items.into_iter().enumerate().map(|(i, mut v)| {
        v["pos"] = json!(i as i64);
        v
    }).collect();
    Scene::from_json(&json!({ "bodyBg": "rgb(20,24,30)", "items": items }))
}

fn paint() -> Pixmap {
    let mut r = Replay::new(vec![]); // no faces: every probe is a box or a bitmap
    r.paint(&probe_scene());
    let mut out = Pixmap::new(1000, 480).expect("crop pixmap");
    let (sw, dw) = (r.pm.width() as usize, 1000usize);
    for y in 0..480usize {
        let a = y * sw * 4;
        out.data_mut()[y * dw * 4..(y + 1) * dw * 4].copy_from_slice(&r.pm.data()[a..a + dw * 4]);
    }
    out
}

/// The probe crops: (name, x, y, w, h) — each covers the element AND its shadow reach.
const PROBES: &[(&str, u32, u32, u32, u32)] = &[
    ("A_card_shadow_over_panel", 20, 20, 200, 200),
    ("B_inset_shadow", 245, 15, 170, 130),
    ("C_hairline_border_radius", 435, 15, 170, 130),
    ("F_card_shadow_spread6", 20, 240, 200, 200),
    ("G_card_shadow_blur8", 616, 16, 168, 128),
    ("H_card_shadow_blur30", 816, 16, 168, 128),
    ("D1_photo_0.5x", 296, 236, 128, 88),
    ("D2_photo_0.4x", 296, 336, 104, 72),
    ("D3_photo_0.25x", 296, 416, 68, 48),
    ("E_tile_1.4x", 436, 236, 180, 148),
];

/// MAD/255, max per-channel delta and share of differing pixels of `a` vs `b` over `c`.
fn score(a: &Pixmap, b: &Pixmap, c: Crop) -> (f64, u32, f64) {
    let mad = crop_mad(Rgba::from_pixmap(a), Rgba::from_pixmap(b), c).mad;
    let (aw, bw) = (a.width() as usize, b.width() as usize);
    let (mut mx, mut diff, mut n) = (0u32, 0usize, 0usize);
    for y in c.y as usize..c.y as usize + c.h as usize {
        for x in c.x as usize..c.x as usize + c.w as usize {
            let (pa, pb) = (&a.data()[(y * aw + x) * 4..][..4], &b.data()[(y * bw + x) * 4..][..4]);
            let d = (0..3).map(|i| pa[i].abs_diff(pb[i]) as u32).max().unwrap();
            mx = mx.max(d);
            if d > 0 { diff += 1 }
            n += 1;
        }
    }
    (mad, mx, diff as f64 * 100.0 / n as f64)
}

/// The native frame of the same five elements, scored against the WebKit snapshot.
#[test]
fn fx48_probe_webkit_parity() {
    let native = paint();
    if let Ok(p) = std::env::var("DASHGO_FX48_DUMP") {
        native.save_png(&p).expect("dump native probe frame");
        eprintln!("native probe frame -> {p}");
    }
    let wk = Pixmap::load_png(fix("wk_probe.png")).expect("committed WebKit probe snapshot");
    assert_eq!((wk.width(), wk.height()), (1000, 480), "wk_probe.png is the 1000x480 probe page");
    eprintln!("\nFX48 probe — native vs WebKitGTK 2.52.6 (fixtures/fx48/wk_probe.png):");
    eprintln!("{:<28} {:>9} {:>7} {:>8}", "probe", "MAD/255", "maxΔ", "% px");
    let mut worst = 0.0f64;
    for &(name, x, y, w, h) in PROBES {
        let c = Crop::new(x, y, w, h);
        let (mad, mx, pct) = score(&native, &wk, c);
        eprintln!("{name:<28} {mad:>9.3} {mx:>7} {pct:>7.1}%");
        worst = worst.max(mad);
        assert!(mad <= CAPS.iter().find(|p| p.0 == name).expect("cap").1, "{name}: MAD {mad:.3} over its cap");
    }
    eprintln!("worst probe MAD {worst:.3}");
}

/// Post-FX48 caps, MAD/255, per probe: the measured native-vs-WebKit residual with ~2x headroom.
/// A renderer change that moves any probe past these is a visible regression against WebKit. The
/// pre-FX48 values are A 1.799, F 0.124, G 1.164, H 3.289, D1 0.422, D2 9.409, D3 2.454, E 0.151,
/// C 0.200, B 5.575 — every one of them is over its cap except B (see the known-open note below),
/// C (the hairline AA) and D1/E (the scales FX48 deliberately leaves on the bilinear path).
///
/// B is the one row FX48 does NOT move, on purpose: an INSET shadow ignores its blur radius
/// entirely (`render/boxes.rs`, the inset ring at the end of `paint_box` fills a solid outer-minus-
/// inner ring and never reads `g[2]`), so `inset 0 4px 10px` paints a hard 4 px band. That is a
/// real gap against WebKit, but it is NOT one of the two approved visible changes, and it is
/// latent: all 174 committed scenes carry inset shadows with blur 0 only. It is capped where it
/// is today so a fix (or a regression) is visible in the table; fixing it is a separate item.
const CAPS: &[(&str, f64)] = &[
    ("A_card_shadow_over_panel", 1.0),
    ("B_inset_shadow", 6.0),
    ("C_hairline_border_radius", 1.0),
    ("F_card_shadow_spread6", 1.5),
    ("G_card_shadow_blur8", 1.0),
    ("H_card_shadow_blur30", 2.0),
    ("D1_photo_0.5x", 1.5),
    ("D2_photo_0.4x", 2.0),
    ("D3_photo_0.25x", 2.0),
    ("E_tile_1.4x", 1.0),
];

// ---------------------------------------------------------------- native-only semantic gates
// No capture needed: these pin the two behaviours themselves, so the intent survives a change
// that happens to keep the MAD table happy (and they run on a machine without the rig fonts).

/// RGB of one pixel of a painted frame.
fn px(pm: &Pixmap, x: u32, y: u32) -> [u8; 3] {
    let i = ((y as usize) * pm.width() as usize + x as usize) * 4;
    let d = &pm.data()[i..i + 4];
    [d[0], d[1], d[2]]
}

fn paint_scene(items: Vec<Value>) -> Pixmap {
    let items: Vec<Value> = items.into_iter().enumerate().map(|(i, mut v)| { v["pos"] = json!(i as i64); v }).collect();
    let mut r = Replay::new(vec![]);
    r.paint(&Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": items })));
    let mut out = Pixmap::new(260, 260).expect("crop pixmap");
    let sw = r.pm.width() as usize;
    for y in 0..260usize {
        out.data_mut()[y * 260 * 4..(y + 1) * 260 * 4].copy_from_slice(&r.pm.data()[y * sw * 4..y * sw * 4 + 260 * 4]);
    }
    out
}

/// R7 — an outer shadow is clipped to the OUTSIDE of the rounded border box: the box's own
/// semi-transparent interior keeps exactly its own composite, and the corner NOTCH (inside the
/// box's rect, outside its rounded edge) still shows the shadow.
#[test]
fn fx48_outer_shadow_clip_is_the_rounded_border_box() {
    let f = paint_scene(vec![
        boxy([20.0, 20.0, 200.0, 200.0], 0.0, "rgb(200,200,200)", "none", [0.0; 4], "rgb(0,0,0)"),
        // radius 20, a centred blurred shadow, and a 25 % card so a tint WOULD show through
        boxy([70.0, 70.0, 100.0, 100.0], 20.0, "rgba(0,0,0,0.25)", "rgba(0,0,0,0.6) 0px 0px 12px 0px", [0.0; 4], "rgb(0,0,0)"),
    ]);
    // (a) interior: 25 % black over the 200 panel — the shadow must not be under it
    let mid = px(&f, 120, 120);
    assert!(mid.iter().all(|c| c.abs_diff(150) <= 1), "the card interior is tinted by its own shadow: {mid:?} != [150,150,150]");
    // ... and it is flat: no shadow gradient leaking in anywhere inside the rounded box
    for (x, y) in [(95u32, 95u32), (160, 95), (95, 160), (160, 160), (120, 78), (120, 162)] {
        let p = px(&f, x, y);
        assert!(p.iter().all(|c| c.abs_diff(150) <= 1), "interior pixel ({x},{y}) is tinted: {p:?}");
    }
    // (b) the corner notch — inside the box rect, OUTSIDE the 20 px rounded edge — is shadowed
    let notch = px(&f, 72, 72);
    assert!(notch[0] < 190, "the rounded corner notch lost its shadow (clipped to a plain rect?): {notch:?}");
    // (c) and a point well outside the box, where the shadow has fallen off, is the bare panel
    let far = px(&f, 210, 210);
    assert!(far[0] >= 197, "the shadow reaches past its blur: {far:?}");
}

/// R7 — a shadow with NO offset must be SYMMETRIC about its box. `util::box_blur` averages the
/// window `k-d/2 ..= k+d/2-1`, whose centroid is -0.5 px for an EVEN width, so an even `d` drags
/// the whole shadow 1.5 px down-right over the three passes (the pre-FX48 blur did exactly that
/// at sigma 9). The two sides must agree within a level or two.
#[test]
fn fx48_blurred_shadow_is_centred_on_its_box() {
    let f = paint_scene(vec![
        boxy([0.0, 0.0, 260.0, 260.0], 0.0, "rgb(200,200,200)", "none", [0.0; 4], "rgb(0,0,0)"),
        boxy([80.0, 80.0, 100.0, 100.0], 0.0, "rgb(200,200,200)", "rgba(0,0,0,0.5) 0px 0px 18px 0px", [0.0; 4], "rgb(0,0,0)"),
    ]);
    // The box is invisible (its own background IS the panel colour), so only the shadow paints.
    let (l, r) = (px(&f, 70, 130)[0], px(&f, 190, 130)[0]); // 10 px outside each side, same row
    let (t, b) = (px(&f, 130, 70)[0], px(&f, 130, 190)[0]);
    assert!(l.abs_diff(r) <= 3, "the shadow is shifted horizontally: left {l} vs right {r}");
    assert!(t.abs_diff(b) <= 3, "the shadow is shifted vertically: top {t} vs bottom {b}");
}

/// R8 — a bitmap drawn at a quarter of its size is the AREA MEAN of each block: a 1 px on/off
/// checkerboard must come out a flat mid grey. A 4-tap bilinear that only reads the two source
/// pixels nearest each centre samples the checkerboard's own colour (0 or 255) instead.
#[test]
fn fx48_downscale_averages_the_source_block() {
    let mut src = Pixmap::new(8, 8).expect("checkerboard");
    {
        let d = src.data_mut();
        for y in 0..8usize {
            for x in 0..8usize {
                let v = if (x + y) % 2 == 0 { 0u8 } else { 255u8 };
                let i = (y * 8 + x) * 4;
                d[i] = v; d[i + 1] = v; d[i + 2] = v; d[i + 3] = 255;
            }
        }
    }
    let uri = format!("data:image/png;base64,{}", b64(&src.encode_png().expect("png")));
    // 0.4x: a bilinear tap lands at source 1.25 (inside a pixel), so it reads two of the four
    // neighbours around a 2-px-mean block and returns ~96 — neither the mean nor either colour.
    let f = paint_scene(vec![json!({ "k":"i", "r":[10.0, 10.0, 3.2, 3.2], "src":uri, "op":1.0 })]);
    for (x, y) in [(10u32, 10u32), (11, 10), (10, 11), (11, 11)] {
        let p = px(&f, x, y);
        assert!(p.iter().all(|c| c.abs_diff(127) <= 2), "the 0.4x downscale is aliased, not averaged: ({x},{y}) = {p:?} (the mean of a 1 px checker is 127)");
    }
}
