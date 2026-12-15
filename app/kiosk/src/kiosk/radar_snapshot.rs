//! F20 — the Lite radar SNAPSHOT canvas (`radar-lite.js` `radarBuildLiteFrames` /
//! `radarDrawLiteFrame`): the `radarLiteTilePlan` grid drawn at 1:1 world pixels (256 px tiles,
//! canvas `px` square), base map first, then the current radar frame at full opacity, then the
//! `RADAR_LITE_BASE_DIM` wash. Kept out of `radar_route.rs` (that file is at its line budget) and
//! callable with plain closures, so the snapshot logic has no state of its own.
use std::sync::Arc;

use serde_json::Value;
use tiny_skia::{FilterQuality, Pixmap, PixmapPaint, Transform};

use crate::data::radar::Frame;
use crate::render::blend;

/// `radarTimestamp(ts)` with the kiosk's system zone. 1.5.26 formatted through
/// `Intl.DateTimeFormat(undefined, …)` (`radar-overlay.js:24-28`) — i.e. the DEVICE locale (24 h
/// on the owner's panel, whatever the app's own clock setting said). Q15 owner ruling: follow the
/// app's `clock24` — the same setting the sidebar clock reads (`kiosk::scene` ->
/// `DashScene::clock(settings.clock24)`) — so 24 h prints `HH:MM` and 12 h `h:mm AM/PM`
/// (`cal_sig::fmt_time`, the one `FMT.time` dispatch in the app).
fn local_hm(ts: i64, clock24: bool) -> String {
    let z = crate::time::tz::Zone::load_default();
    crate::layout::calendar::cal_sig::fmt_time(&z, clock24, ts * 1000)
}

/// `radarFrameLabel(frame)` (`radar-overlay.js:29-34`): the local time, a middot, then "just now"
/// or "N min ago"; a LATEST frame (`time == 0`) reads "Latest available". `clock24` is the app's
/// clock setting (Q15).
pub fn stamp(frames: &[Frame], frame: usize, now_ms: i64, clock24: bool) -> String {
    let Some(f) = frames.get(frame) else { return "Latest available".into() };
    if f.time == 0 {
        return "Latest available".into();
    }
    let ago = ((now_ms as f64 / 1000.0 - f.time as f64) / 60.0).round().max(0.0) as i64;
    let age = if ago < 1 { "just now".to_string() } else { format!("{ago} min ago") };
    format!("{} \u{00b7} {age}", local_hm(f.time, clock24))
}

/// `radarSetAttribution(meta)` (`radar-overlay.js:141`).
pub fn attribution(label: &str) -> String {
    format!("Base map \u{00a9} OpenStreetMap contributors \u{00b7} {label}")
}

/// Compose the `px × px` snapshot. `tile(z, x, y)` returns a decoded 256 px tile (its owner caches
/// it); the plan's `ox`/`oy` place the first slot inside the canvas
/// (`radarLiteTilePlan`'s sub-pixel offsets).
pub fn canvas(
    px: u32,
    plan: &Value,
    ox: f64,
    oy: f64,
    mut tile: impl FnMut(bool, i64, i64, i64) -> Option<Arc<Pixmap>>,
) -> Pixmap {
    let mut base = Pixmap::new(px, px).expect("lite base");
    let mut radar = Pixmap::new(px, px).expect("lite radar");
    let Some(slots) = plan["slots"].as_array() else { return blend::compose_lite(px, None, None) };
    for s in slots {
        let (x, y) = (s["x"].as_i64().unwrap_or(0), s["y"].as_i64().unwrap_or(0));
        let (z, row, col) = (s["z"].as_i64().unwrap_or(6), s["row"].as_i64().unwrap_or(0) as f32, s["col"].as_i64().unwrap_or(0) as f32);
        let dx = ox as f32 + col * 256.0;
        let dy = oy as f32 + row * 256.0;
        if let Some(t) = tile(false, z, x, y) {
            draw_tile(&mut base, &t, dx, dy);
        }
        if let Some(t) = tile(true, z, x, y) {
            draw_tile(&mut radar, &t, dx, dy);
        }
    }
    blend::compose_lite(px, Some(&base), Some(&radar))
}

/// Draw one 256 px tile at `(x, y)` in canvas pixels (`ctx.drawImage(img, ...)` at 1:1).
pub fn draw_tile(dst: &mut Pixmap, src: &Pixmap, x: f32, y: f32) {
    let pp = PixmapPaint { opacity: 1.0, quality: FilterQuality::Nearest, ..Default::default() };
    let t = Transform::from_translate(x, y);
    dst.draw_pixmap(0, 0, src.as_ref(), &pp, t, None);
}

/// `radarDrawLiteFrame`'s `#radarstamp` (`radar-lite.js:236-239`): the frame label, the scope word
/// and the counter (` · loading k/N` until every frame is committed, then ` · i/N`; nothing at all
/// for a single-frame view).
#[allow(clippy::too_many_arguments)]
pub fn lite_stamp(seq: &[Frame], idx: usize, available: usize, total: usize, zoom: i64, now_ms: i64, clock24: bool) -> String {
    let label = stamp(seq, idx, now_ms, clock24);
    let scope = if zoom == 7 { "local snapshot" } else { "regional snapshot" };
    let counter = if total > 1 {
        if available >= total {
            format!(" \u{00b7} {}/{}", idx + 1, total)
        } else {
            format!(" \u{00b7} loading {}/{}", available, total)
        }
    } else {
        String::new()
    };
    format!("{label} \u{00b7} {scope}{counter}")
}
