//! F4b — painting a [`super::svgmap::Doc`]: the raster tiles, the background, and the marker
//! group's four primitives, composited into ONE [`Pixmap`] exactly as WebKitGTK composites the
//! `<img src="data:image/svg+xml,…">` the kiosk used to hand it.
//!
//! Rules, all of them forced by the way the server composes (`maps_render.go`):
//! * the canvas is the `viewBox` size; the background `<rect>` fills it;
//! * tiles are 256x256 at 1:1, so every tile is sampled at its own offset and clipped to the
//!   canvas — no resampling except the sub-pixel translation a fractional offset implies (WebKit's
//!   `image-rendering:auto` is bilinear; so is this, on premultiplied bytes);
//! * a tile is decoded, blitted and DROPPED one at a time, so the peak extra cost is one 256x256
//!   pixmap (~262 KB) plus the body — the Pi Zero 2 W never holds six decoded tiles;
//! * a JPEG/WebP tile is not decodable with the crates the kiosk already links (only `png` is,
//!   through `tiny-skia`), so it is skipped and the background colour shows where it would have
//!   been; the server only emits those from a `.jpg`/`.webp` cache entry, and the standard and
//!   export composers fetch PNG;
//! * `opacity` on a marker primitive is GROUP opacity (render the shape into a transparent layer,
//!   then composite the layer at that alpha), which is what SVG and WebKit mean — painting the
//!   fill at alpha 0.42 and its 0.42-alpha outline directly would double-darken the overlap.
use std::sync::atomic::{AtomicBool, Ordering};

use tiny_skia::{FillRule, LineJoin, Paint, PathBuilder, Pixmap, PixmapPaint, Rect, Stroke, Transform};

use super::svgmap::{self, Cmd, Doc, Prim, Tile};

/// Refusals are logged once per process: the popup paints `"<Style> map unavailable"` every time it
/// opens, and a line per open would bury the boot log.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// `/api/event-map-img`'s body → a paintable pixmap. A PNG goes through the kiosk's existing PNG
/// decoder (the `staticmap.openstreetmap.de` provider still answers `image/png`); anything else must
/// be this server's SVG composite and is parsed by [`svgmap::parse`].
pub fn decode(body: &[u8]) -> Result<Pixmap, String> {
    let r = if svgmap::is_svg(body) {
        let text = std::str::from_utf8(body).map_err(|e| format!("map SVG is not UTF-8: {e}"))?;
        svgmap::parse(text).and_then(|doc| render(&doc))
    } else {
        Pixmap::decode_png(body).map_err(|e| format!("map image is not a PNG: {e}"))
    };
    if let Err(e) = &r
        && !REFUSED.swap(true, Ordering::Relaxed) {
            eprintln!("evmap: map image refused, painting \"map unavailable\": {e}");
        }
    r
}

/// Composite a parsed document. `Err` means "refuse the whole image", never "paint part of it".
pub fn render(doc: &Doc) -> Result<Pixmap, String> {
    let mut pm = Pixmap::new(doc.w, doc.h).ok_or("map canvas is not allocatable")?;
    pm.fill(tiny_skia::Color::from_rgba8(doc.bg[0], doc.bg[1], doc.bg[2], 255));
    for t in &doc.tiles {
        blit_tile(&mut pm, t)?;
    }
    for p in &doc.marker {
        paint_prim(&mut pm, p)?;
    }
    Ok(pm)
}

/// One raster tile. Skipped (leaving the background) when the kiosk cannot decode its codec.
fn blit_tile(dst: &mut Pixmap, t: &Tile) -> Result<(), String> {
    if t.mime != "image/png" {
        return Ok(());
    }
    let src = Pixmap::decode_png(&t.data).map_err(|e| format!("map tile does not decode: {e}"))?;
    let (sw, sh) = (src.width() as f32, src.height() as f32);
    // The server never scales: a tile is 256x256 and the export labels layer is W x H. A declared
    // size that disagrees would need resampling WebKit does and this reader does not, so refuse.
    let ok_box = |w: f32, h: f32| (w - sw).abs() < 0.51 && (h - sh).abs() < 0.51;
    if !ok_box(t.w, t.h) {
        return Err(format!("map tile is scaled ({:.1}x{:.1} into {:.1}x{:.1})", sw, sh, t.w, t.h));
    }
    if !(ok_box(256.0, 256.0) || ok_box(dst.width() as f32, dst.height() as f32)) {
        return Err(format!("map tile is {:.0}x{:.0}, neither a 256 px tile nor the full canvas", sw, sh));
    }
    blit(dst, &src, t.x, t.y);
    Ok(())
}

/// Source-over blit of an opaque-or-alpha tile at a fractional offset, clipped to the canvas.
/// Bilinear on premultiplied bytes with a clamped edge (WebKit's `image-rendering:auto`); an
/// integral offset reduces to an exact pixel copy, which is what the fixtures gate.
fn blit(dst: &mut Pixmap, src: &Pixmap, ox: f32, oy: f32) {
    let (dw, dh) = (dst.width() as i32, dst.height() as i32);
    let (sw, sh) = (src.width() as i32, src.height() as i32);
    let sd = src.data();
    let (x0, y0) = (ox.floor() as i32, oy.floor() as i32);
    let (x1, y1) = (x0 + sw, y0 + sh);
    let dx0 = x0.max(0);
    let dy0 = y0.max(0);
    let dx1 = x1.min(dw);
    let dy1 = y1.min(dh);
    let dd = dst.data_mut();
    for y in dy0..dy1 {
        for x in dx0..dx1 {
            let u = x as f32 - ox + 0.5;
            let v = y as f32 - oy + 0.5;
            if u < 0.0 || v < 0.0 || u > sw as f32 || v > sh as f32 { continue; }
            let s = sample(sd, sw, sh, u, v);
            let ia = 1.0 - s[3] / 255.0;
            let i = ((y * dw + x) * 4) as usize;
            for c in 0..4 {
                let out = if c == 3 { s[3] + dd[i + 3] as f32 * ia } else { s[c] + dd[i + c] as f32 * ia };
                dd[i + c] = out.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Bilinear sample of premultiplied bytes at source coordinate `(u, v)` (0..w, top-left origin).
fn sample(d: &[u8], w: i32, h: i32, u: f32, v: f32) -> [f32; 4] {
    let (fx, fy) = (u - 0.5, v - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let at = |x: i32, y: i32| -> [f32; 4] {
        let (x, y) = (x.clamp(0, w - 1), y.clamp(0, h - 1));
        let i = ((y * w + x) * 4) as usize;
        [d[i] as f32, d[i + 1] as f32, d[i + 2] as f32, d[i + 3] as f32]
    };
    let (x0, y0) = (x0 as i32, y0 as i32);
    let a = at(x0, y0);
    let b = at(x0 + 1, y0);
    let c = at(x0, y0 + 1);
    let e = at(x0 + 1, y0 + 1);
    let mut out = [0.0f32; 4];
    for k in 0..4 {
        let top = a[k] + (b[k] - a[k]) * tx;
        let bot = c[k] + (e[k] - c[k]) * tx;
        out[k] = top + (bot - top) * ty;
    }
    out
}

fn paint_prim(dst: &mut Pixmap, p: &Prim) -> Result<(), String> {
    let op = match p {
        Prim::Ellipse { opacity, .. } | Prim::Path { opacity, .. } => *opacity,
        Prim::Circle { .. } => 1.0,
    };
    if op >= 1.0 {
        return draw(dst, p);
    }
    // Group opacity: a transparent layer of the same size, then one composite at `op`.
    let mut layer = Pixmap::new(dst.width(), dst.height()).ok_or("marker layer is not allocatable")?;
    draw(&mut layer, p)?;
    let paint = PixmapPaint { opacity: op, ..PixmapPaint::default() };
    dst.draw_pixmap(0, 0, layer.as_ref(), &paint, Transform::identity(), None);
    Ok(())
}

fn draw(dst: &mut Pixmap, p: &Prim) -> Result<(), String> {
    let solid = |c: [u8; 3], a: f32| {
        let mut paint = Paint::default();
        paint.set_color_rgba8(c[0], c[1], c[2], (a * 255.0).round().clamp(0.0, 255.0) as u8);
        paint.anti_alias = true;
        paint
    };
    match p {
        Prim::Ellipse { cx, cy, rx, ry, fill, .. } => {
            let r = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0).ok_or("degenerate marker ellipse")?;
            let mut pb = PathBuilder::new();
            pb.push_oval(r);
            let path = pb.finish().ok_or("degenerate marker ellipse")?;
            dst.fill_path(&path, &solid(*fill, 1.0), FillRule::Winding, Transform::identity(), None);
        }
        Prim::Path { cmds, fill, stroke, stroke_opacity, width, round_join, .. } => {
            let mut pb = PathBuilder::new();
            for c in cmds {
                match c {
                    Cmd::Move(x, y) => pb.move_to(*x, *y),
                    Cmd::Cubic(v) => pb.cubic_to(v[0], v[1], v[2], v[3], v[4], v[5]),
                    Cmd::Close => pb.close(),
                }
            }
            let path = pb.finish().ok_or("degenerate marker path")?;
            dst.fill_path(&path, &solid(*fill, 1.0), FillRule::Winding, Transform::identity(), None);
            let mut st = Stroke::default();
            st.width = *width;
            if *round_join { st.line_join = LineJoin::Round; }
            dst.stroke_path(&path, &solid(*stroke, *stroke_opacity), &st, Transform::identity(), None);
        }
        Prim::Circle { cx, cy, r, fill, stroke, stroke_opacity, width } => {
            let mut pb = PathBuilder::new();
            pb.push_circle(*cx, *cy, *r);
            let path = pb.finish().ok_or("degenerate marker circle")?;
            dst.fill_path(&path, &solid(*fill, 1.0), FillRule::Winding, Transform::identity(), None);
            let mut st = Stroke::default();
            st.width = *width;
            dst.stroke_path(&path, &solid(*stroke, *stroke_opacity), &st, Transform::identity(), None);
        }
    }
    Ok(())
}
