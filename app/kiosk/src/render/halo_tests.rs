//! FX100 — the ink-span invariant, on layers built by the SHIPPED blur.
//!
//! `halo::ink_spans` claims four rects hold every non-transparent pixel of a cached blurred-shadow
//! layer. That claim is what makes the span blit byte-identical, so it is checked here against the
//! real build (`Replay::blur_shadow` → the shadow cache's own pixmap) over every shadow geometry the
//! app paints: the Control panel's 0 18px 55px halo, a day-popup card's 0 1px 2px, a keyboard's wide
//! soft layer, a square (rad 0) layer and a spread one.
//!
//! MUTATION THIS TEST BITES: shrink the radius margin in `ink_spans` (`m` from `ceil(rad)+1` to `0`)
//! and the Control panel's corner arcs leave ink outside the spans — the assertion names the pixel.
use std::sync::Arc;

use tiny_skia::{Transform, Pixmap};

use super::ink_spans;
use crate::render::scene::{BoxItem, Item, Kind, Shadow};
use crate::render::util::parse_shadows;
use crate::render::{Replay, Scene};

fn shadow_item(panel: [f32; 4], rad: f32, css: &str) -> Arc<Item> {
    let shadows: Vec<Shadow> = parse_shadows(css).into_iter().map(|(inset, c, g)| Shadow { inset, c, g }).collect();
    let reach = shadows.iter().map(|s| s.g[2] * 3.0 + s.g[3].abs()).fold(0.0f32, f32::max) + 4.0;
    Arc::new(Item {
        hash: 0x51ad,
        bbox: [panel[0] - reach, panel[1] - reach, panel[0] + panel[2] + reach, panel[1] + panel[3] + reach],
        op: 1.0,
        clip: [0.0, 0.0, 1920.0, 1080.0],
        clip_c: None,
        cy: None,
        kind: Kind::Box(BoxItem { r: panel, rad: [rad; 4], shadows, bg: [10.0, 10.0, 13.0, 1.0], bgi: vec![], bw: [0.0; 4], bs_on: [false; 4], bc: [[0.0; 4]; 4] }),
        xf: Transform::identity(),
        gop: 1.0,
        owner: None,
    })
}

/// Paint one shadow-carrying box and assert every non-transparent layer pixel lies in an ink span.
fn check(tag: &str, panel: [f32; 4], rad: f32, css: &str) {
    let mut rp = Replay::new(Vec::new());
    let sc = Scene { bg_raw: None, bg: [0.0, 0.0, 0.0, 1.0], items: vec![shadow_item(panel, rad, css)], fades: Vec::new() };
    rp.paint(&sc);
    assert_eq!(rp.shadow_cache.map.len(), 1, "{tag}: the paint must leave exactly one cached layer");
    let (ckey, e) = rp.shadow_cache.map.iter().next().expect("one entry");
    let lay = &e.v;
    let g = parse_shadows(css)[0].2;
    // the box after snapping, as blur_shadow uses it
    let (x0, y0) = (panel[0].round(), panel[1].round());
    let (x1, y1) = ((panel[0] + panel[2]).round(), (panel[1] + panel[3]).round());
    let (lx0, ly0, lw, lh) = Replay::layer_geom(g, x0, y0, x1, y1);
    assert_eq!((lw, lh), (lay.width(), lay.height()), "{tag}: layer_geom must agree with the built layer");
    let spans = ink_spans(x0, y0, x1, y1, [rad; 4], lx0, ly0, lw, lh);
    // the spans must be DISJOINT: an overlap composites that band twice (a `rad:999` pill did, on the
    // day fixture's card)
    for i in 0..4 {
        for j in i + 1..4 {
            let (a, b) = (spans[i], spans[j]);
            let (w0, h0) = ((a[2] - a[0]).max(0), (a[3] - a[1]).max(0));
            let (w1, h1) = ((b[2] - b[0]).max(0), (b[3] - b[1]).max(0));
            if w0 == 0 || h0 == 0 || w1 == 0 || h1 == 0 { continue; }
            assert!(!(a[2] > b[0] && b[2] > a[0] && a[3] > b[1] && b[3] > a[1]), "{tag}: spans {i} and {j} overlap: {a:?} {b:?}");
        }
    }
    let (lw, lh) = (lay.width() as i32, lay.height() as i32);
    let d = lay.data();
    let mut ink = 0usize;
    let mut out = 0usize;
    let mut first = None;
    for y in 0..lh {
        for x in 0..lw {
            if d[((y * lw + x) * 4 + 3) as usize] == 0 { continue; }
            ink += 1;
            if !spans.iter().any(|s| s[2] > s[0] && s[3] > s[1] && x >= s[0] && x < s[2] && y >= s[1] && y < s[3]) {
                out += 1;
                first.get_or_insert((x, y));
            }
        }
    }
    assert!(ink > 1000, "{tag}: non-vacuity — the layer must carry ink ({ink} px)");
    assert_eq!(out, 0, "{tag}: {out} ink px lie outside the spans, first at {first:?}; key {ckey:?} spans {spans:?}");
    let span_px: i64 = spans.iter().map(|s| (s[2] - s[0]).max(0) as i64 * (s[3] - s[1]).max(0) as i64).sum();
    println!("HALO {tag:<11} layer {}x{} ink {} px spans {:?} span_px {} ({:.0}% of layer)", lay.width(), lay.height(), ink, spans, span_px,
        100.0 * span_px as f64 / (lw as f64 * lh as f64));
}

#[test]
fn ink_spans_cover_every_shadow_layer_pixel() {
    // the Control console's panel halo at 1920x1080 (control.rs PANEL_SHADOW)
    check("panel", [220.0, 80.0, 1480.0, 920.0], 14.0, "rgba(0, 0, 0, 0.52) 0px 18px 55px 0px");
    // a day-popup timeline card (popup_timeline.rs)
    check("card", [563.0, 337.6, 288.0, 139.0], 11.0, "rgba(0, 0, 0, 0.22) 0px 1px 2px 0px");
    // the launcher's / keyboard's big soft layer and a spread shadow
    check("wide", [120.0, 200.0, 900.0, 560.0], 18.0, "rgba(0, 0, 0, 0.45) 0px 22px 80px 0px");
    check("spread", [300.0, 300.0, 600.0, 400.0], 6.0, "rgba(0, 0, 0, 0.35) 0px 2px 12px 8px");
    // a square box (no radii) and a very round one
    check("square", [400.0, 300.0, 500.0, 300.0], 0.0, "rgba(0, 0, 0, 0.30) 0px 4px 24px 0px");
    check("pill", [400.0, 300.0, 500.0, 300.0], 150.0, "rgba(0, 0, 0, 0.30) 0px 4px 24px 0px");
    // a `rad:999` PILL (the day fixture's card): the radius is clamped to half the short side, and
    // the margins must not cross
    check("pill999", [489.0, 471.5, 175.4, 46.0], 999.0, "rgba(0, 0, 0, 0.1) 0px 2px 10px 0px");
    // a 1024x600 viewport panel (the balanced capture's box)
    check("small", [60.0, 30.0, 900.0, 540.0], 14.0, "rgba(0, 0, 0, 0.52) 0px 18px 55px 0px");
    let _: &Pixmap = &Pixmap::new(1, 1).unwrap();
}
