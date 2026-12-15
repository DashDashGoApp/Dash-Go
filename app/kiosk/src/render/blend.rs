//! F20 blend primitive — the ONE compositing the radar overlay needs from CSS that the painter's
//! `PixmapPaint` cannot express: `mix-blend-mode:screen` on a `.radar-overlay` tile over the base
//! map, plus the base layer's `opacity:.72;filter:saturate(.72) brightness(.8)`
//! (`app/ui/css/dashboard/touch-radar.css:34-36`).
//!
//! WebKit composites in sRGB straight alpha; these helpers do the same per channel and keep the
//! destination opaque (the stage is `background:#1b2a35`), so the result is a premultiplied pixmap
//! the painter blits with `PixmapPaint{opacity:1}`. New file on purpose: `render/media.rs` only
//! blits, and no other surface in 1.5.26 asks for a non-normal blend mode.
use tiny_skia::Pixmap;

/// `#radarstage{background:#1b2a35}` (`touch-radar.css:26`) as straight sRGB.
pub const STAGE_BG: [u8; 3] = [0x1b, 0x2a, 0x35];
/// `.radar-base{opacity:.72}` (`touch-radar.css:35`).
pub const BASE_OPACITY: f32 = 0.72;
/// `.radar-frame-layer.radar-layer-active{opacity:.72}` (`touch-radar.css:31`).
pub const LAYER_OPACITY: f32 = 0.72;

/// `saturate(.72) brightness(.8)` on one straight-alpha pixel (CSS filter order, left to right).
fn filter_dim(c: [f32; 3]) -> [f32; 3] {
    let lum = 0.213 * c[0] + 0.715 * c[1] + 0.072 * c[2];
    let sat = 0.72f32;
    let s = [lum + (c[0] - lum) * sat, lum + (c[1] - lum) * sat, lum + (c[2] - lum) * sat];
    [s[0] * 0.8, s[1] * 0.8, s[2] * 0.8]
}

/// One premultiplied RGBA byte quadruple → straight (r, g, b, a) in 0..1.
fn straight(px: &[u8]) -> ([f32; 3], f32) {
    let a = px[3] as f32 / 255.0;
    if a == 0.0 {
        return ([0.0; 3], 0.0);
    }
    (
        [px[0] as f32 / 255.0 / a, px[1] as f32 / 255.0 / a, px[2] as f32 / 255.0 / a],
        a,
    )
}

fn premul(c: [f32; 3], a: f32) -> [u8; 4] {
    let f = |x: f32| (x.clamp(0.0, 1.0) * a * 255.0).round() as u8;
    [f(c[0]), f(c[1]), f(c[2]), (a.clamp(0.0, 1.0) * 255.0).round() as u8]
}

/// `screen(d, s) = d + s - d*s` per channel.
fn screen(d: [f32; 3], s: [f32; 3]) -> [f32; 3] {
    [d[0] + s[0] - d[0] * s[0], d[1] + s[1] - d[1] * s[1], d[2] + s[2] - d[2] * s[2]]
}

/// One composited radar tile: the (dimmed, .72) base map over the stage colour, then the radar
/// layer screen-blended at `.72`. `None` for either layer paints what 1.5.26 paints: a missing base
/// tile leaves the stage colour, a missing radar tile leaves the base alone.
pub fn compose_tile(base: Option<&Pixmap>, radar: Option<&Pixmap>) -> Pixmap {
    let (w, h) = match (base, radar) {
        (Some(b), _) => (b.width(), b.height()),
        (None, Some(r)) => (r.width(), r.height()),
        (None, None) => (1, 1),
    };
    let mut out = Pixmap::new(w, h).expect("tile pixmap");
    let bg = [STAGE_BG[0] as f32 / 255.0, STAGE_BG[1] as f32 / 255.0, STAGE_BG[2] as f32 / 255.0];
    let (bd, od) = (base.map(|p| p.data()), out.data_mut());
    let rd = radar.map(|p| p.data());
    for i in 0..(w as usize * h as usize) {
        let o = i * 4;
        let mut under = bg;
        if let Some(b) = bd
            && o + 3 < b.len() {
                let (c, a) = straight(&b[o..o + 4]);
                let f = filter_dim(c);
                let ea = a * BASE_OPACITY;
                under = [bg[0] * (1.0 - ea) + f[0] * ea, bg[1] * (1.0 - ea) + f[1] * ea, bg[2] * (1.0 - ea) + f[2] * ea];
            }
        let mut c = under;
        if let Some(r) = rd
            && o + 3 < r.len() {
                let (s, a) = straight(&r[o..o + 4]);
                let ea = a * LAYER_OPACITY;
                let sc = screen(under, s);
                c = [under[0] * (1.0 - ea) + sc[0] * ea, under[1] * (1.0 - ea) + sc[1] * ea, under[2] * (1.0 - ea) + sc[2] * ea];
            }
        od[o..o + 4].copy_from_slice(&premul(c, 1.0));
    }
    out
}

/// The Lite canvas compositor (`radar-lite.js` `radarBuildLiteFrames`): full-opacity radar tiles
/// over the base map, then the `RADAR_LITE_BASE_DIM` wash (`radar-overlay.js:15`
/// `rgba(12,20,28,0.40)`), on the Lite stage colour `#0d161f` (`touch-radar.css:44`).
pub fn compose_lite(px: u32, base: Option<&Pixmap>, radar: Option<&Pixmap>) -> Pixmap {
    let dim = [12.0 / 255.0, 20.0 / 255.0, 28.0 / 255.0];
    let bg = [0x0d as f32 / 255.0, 0x16 as f32 / 255.0, 0x1f as f32 / 255.0];
    let mut out = Pixmap::new(px, px).expect("lite canvas");
    let (bd, rd) = (base.map(|p| p.data()), radar.map(|p| p.data()));
    let od = out.data_mut();
    for y in 0..px as usize {
        for x in 0..px as usize {
            let o = (y * px as usize + x) * 4;
            let mut c = bg;
            for src in [bd, rd] {
                let Some(s) = src else { continue };
                if o + 3 >= s.len() {
                    continue;
                }
                let (sc, a) = straight(&s[o..o + 4]);
                c = [c[0] * (1.0 - a) + sc[0] * a, c[1] * (1.0 - a) + sc[1] * a, c[2] * (1.0 - a) + sc[2] * a];
            }
            // The base-dim wash covers the base layer only (it is drawn after the base, before the
            // radar frames in `radarDrawLiteFrame`); the radar sits above it, so apply the wash
            // here only when no radar pixel is present at this spot.
            if rd.is_none_or(|r| o + 3 >= r.len() || r[o + 3] == 0) {
                c = [c[0] * 0.6 + dim[0] * 0.4, c[1] * 0.6 + dim[1] * 0.4, c[2] * 0.6 + dim[2] * 0.4];
            }
            od[o..o + 4].copy_from_slice(&premul(c, 1.0));
        }
    }
    out
}
