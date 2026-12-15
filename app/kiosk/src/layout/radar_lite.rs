//! `radar_lite` — T3(C2) Lite radar port: `radarLitePx`/`radarLiteMaxPx` (radar-lite.js:3-12),
//! `radarLiteTilePlan` (radar-overlay.js:56-66), the sparse-frame index algebra
//! (radarLiteFrameIndices/ResolveFrameIndex/StepIndex, radar-lite.js:31-49), plus the decisions
//! embedded in the async view builders — build order (radarBuildLiteFrames :198), prefetch set
//! (radar-overlay.js:174), refresh countdown (radar-lite.js:300-302), zoom toggle (:307-310) and
//! the stamp string (radarDrawLiteFrame :236-238). Replay gate: `fixtures/layout/radar_lite.json`
//! (recorder seams: measured stage box + computed padding, RADAR_STATE literals, fixed Date.now;
//! build/prefetch orders observed through the real JS via its radarTileURL call sequence).
use super::radar::{js_clamp, js_int_out, js_mod_pos, js_num_string, pow2};
use super::tier::{js_number, js_round};
use serde_json::{Number as JsonNumber, Value, json};

pub const RADAR_LITE_MIN_PX: f64 = 384.0; // radar-overlay.js:11
pub const RADAR_LITE_RENDER_PX: f64 = 640.0; // radar-overlay.js:16 — radarLiteMaxPx()
pub const RADAR_LITE_ZOOM: i64 = 6; // radar-overlay.js:13
pub const RADAR_LITE_REFRESH_MS: f64 = 20000.0; // radar-overlay.js:14
pub const RADAR_LITE_EDGE_OVERSCAN_PX: f64 = 2.0; // radar-overlay.js:19
pub const RADAR_PREFETCH_NEAREST_FRAMES: i64 = 2; // radar-overlay.js:8

/// `parseFloat` over the computed-style domain (pad strings from getComputedStyle; the JS uses
/// `parseFloat(cs.paddingLeft||0)` so ""/absent → Number 0 before parseFloat — handled by caller).
pub(crate) fn js_parse_float(s: &str) -> f64 {
    let t = s.trim_start_matches(char::is_whitespace);
    let bytes = t.as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        neg = bytes[i] == b'-';
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    let start = i;
    let mut seen_digit = false;
    while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; seen_digit = true; }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() { i += 1; seen_digit = true; }
    }
    if !seen_digit { return f64::NAN; } // parseFloat matches the longest numeric prefix; none → NaN
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') { j += 1; }
        let ds = j;
        while j < bytes.len() && bytes[j].is_ascii_digit() { j += 1; }
        if j > ds { i = j; } // malformed exponent: parseFloat ignores it (prefix stays)
    }
    match t[start..i].parse::<f64>() {
        Ok(v) => if neg { -v } else { v },
        Err(_) => f64::NAN,
    }
}

/// `radarLitePx()` over the seam (client box + padding strings; `None` box = no stage element):
/// `radarClamp(Math.round(base)||384, 384, 640)` with `base = min(w-pl-pr, h-pt-pb)` and the JS
/// `||0` fallbacks on empty padding strings.
pub fn lite_px(box_wh: Option<(f64, f64)>, pad: [&str; 4]) -> Value {
    let max = RADAR_LITE_RENDER_PX; // radarLiteMaxPx()
    let base = match box_wh {
        None => max,
        Some((w, h)) => {
            let f = |p: &str| if p.is_empty() { 0.0 } else { js_parse_float(p) }; // `cs.paddingX||0`
            let ws = w - f(pad[0]) - f(pad[1]);
            let hs = h - f(pad[2]) - f(pad[3]);
            if ws.is_nan() || hs.is_nan() { f64::NAN } else if ws < hs { ws } else { hs } // Math.min
        }
    };
    let r = js_round(base);
    let seed = if r.is_nan() || r == 0.0 { RADAR_LITE_MIN_PX } else { r }; // `||RADAR_LITE_MIN_PX`
    json!({ "px": js_int_out(js_clamp(seed, RADAR_LITE_MIN_PX, max)), "max": js_int_out(max) })
}

/// `radarLiteTilePlan(px,lat,lon,z)` — the Lite 3×3/4×4 plan derived from the measured canvas
/// size: world-pixel viewport `[wx±(span/2+edge)]` floored/ceiled to tile indices, longitude
/// wrapped, latitude clamped, plus the sub-pixel canvas offsets `ox`/`oy` (returned raw; the
/// gate asserts them bit-exactly via the `oxHex`/`oyHex` fixture fields — NaN → `null`).
/// `cols`/`rows` are NaN → `null` when the center is NaN (slots legitimately empty).
pub fn lite_tile_plan(px: f64, lat: &Value, lon: &Value, z: i64) -> (Value, f64, f64) {
    let n = pow2(z);
    let r = js_clamp(js_number(lat), -85.0, 85.0) * std::f64::consts::PI / 180.0;
    let wx = (js_clamp(js_number(lon), -180.0, 180.0) + 180.0) / 360.0 * n;
    let wy = (1.0 - r.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    let edge = RADAR_LITE_EDGE_OVERSCAN_PX / super::radar::RADAR_TILE;
    let span = px / super::radar::RADAR_TILE;
    let start_x = (wx - span / 2.0 - edge).floor();
    let end_x = (wx + span / 2.0 + edge).ceil();
    let start_y = (wy - span / 2.0 - edge).floor();
    let end_y = (wy + span / 2.0 + edge).ceil();
    let mut slots: Vec<Value> = Vec::new();
    if start_y < end_y && start_x < end_x {
        let mut y = start_y;
        while y < end_y {
            let mut x = start_x;
            while x < end_x {
                slots.push(json!({
                    "x": js_int_out(js_mod_pos(x, n)),
                    "y": js_int_out(js_clamp(y, 0.0, n - 1.0)),
                    "z": z, "row": js_int_out(y - start_y), "col": js_int_out(x - start_x),
                }));
                x += 1.0;
            }
            y += 1.0;
        }
    }
    let ox = (start_x - wx) * super::radar::RADAR_TILE + px / 2.0;
    let oy = (start_y - wy) * super::radar::RADAR_TILE + px / 2.0;
    let cols = end_x - start_x;
    let rows = end_y - start_y;
    let out = json!({
        "slots": slots,
        "cols": js_int_out(cols), "rows": js_int_out(rows),
        "planned": slots.len(),
        "ox": js_float_out_pub(ox), "oy": js_float_out_pub(oy),
        "edgePx": js_int_out(RADAR_LITE_EDGE_OVERSCAN_PX),
    });
    (out, ox, oy)
}

fn js_float_out_pub(x: f64) -> Value {
    if x.is_nan() { return Value::Null; }
    if x == 0.0 { return json!(0); }
    if x.is_finite() && x == x.trunc() && x.abs() < 9.007199254740992e15 { return json!(x as i64); }
    Value::Number(JsonNumber::from_f64(x).expect("finite float"))
}

/// `radarLiteFrameIndices()` — indices of non-null committed Lite frames.
pub fn frame_indices(frames: &[Value]) -> Vec<usize> {
    frames.iter().enumerate().filter(|(_, f)| !f.is_null()).map(|(i, _)| i).collect()
}

/// `radarLiteResolveFrameIndex(index)` — clamp the wanted index into the full timeline, keep it
/// if committed, else take the nearest committed frame, ties favoring the higher index
/// (`d===distance&&i>best`). `-1` when no frame is committed.
pub fn resolve_frame_index(frames: &[Value], index: &Value) -> i64 {
    let available = frame_indices(frames);
    if available.is_empty() { return -1; }
    let raw = js_number(index);
    let raw = if raw.is_nan() || raw == 0.0 { 0.0 } else { raw }; // `Number(index)||0`
    let top = (frames.len() as i64 - 1).max(0) as f64;
    let wanted = js_clamp(raw, 0.0, top);
    if wanted.is_finite() && wanted == wanted.trunc() && wanted >= 0.0
        && (wanted as usize) < frames.len()
        && !frames[wanted as usize].is_null() { return wanted as i64; }
    let mut best = available[0] as f64;
    let mut distance = (best - wanted).abs();
    for &i in &available {
        let d = (i as f64 - wanted).abs();
        if d < distance || (d == distance && (i as f64) > best) {
            best = i as f64;
            distance = d;
        }
    }
    best as i64
}

/// `radarLiteStepIndex(delta)` — ring-step among *committed* frames (delta restricted to the
/// numeric integers the UI produces; string deltas would take JS's string-concat path).
pub fn step_index(frames: &[Value], current: &Value, delta: i64) -> i64 {
    let available = frame_indices(frames);
    if available.is_empty() { return -1; }
    let cur = resolve_frame_index(frames, current);
    let at = available.iter().position(|&i| i as i64 == cur).map_or(0, |p| p as i64); // max(0,indexOf)
    let len = available.len() as i64;
    let idx = js_mod_pos((at + delta + len) as f64, len as f64) as usize;
    available[idx] as i64
}

/// Frame order the real `radarBuildLiteFrames` consumes (newest first, then 0..newest-1;
/// radar-lite.js:198). Emitted as observed on-air: an empty timeline builds nothing.
pub fn frame_order(seq_len: usize) -> Vec<i64> {
    if seq_len == 0 { return Vec::new(); }
    let mut order = vec![(seq_len - 1) as i64];
    order.extend(0..(seq_len - 1) as i64);
    order
}

/// Prefetch set the real `radarPrefetchFrames` builds (nearest `RADAR_PREFETCH_NEAREST_FRAMES`
/// older frames by ring index; radar-overlay.js:173-175). `frame` is the displayed timeline slot.
pub fn prefetch_order(frame: i64, frames_len: usize) -> Vec<i64> {
    let mut out = Vec::new();
    if frames_len <= 1 { return out; }
    let steps = RADAR_PREFETCH_NEAREST_FRAMES.min(frames_len as i64 - 1);
    for step in 1..=steps {
        out.push(js_mod_pos((frame - step + frames_len as i64) as f64, frames_len as f64) as i64);
    }
    out
}

/// `radarRefreshLite` countdown (radar-lite.js:299-303): `Some(sec)` with the seconds string
/// `"Refresh available in {sec} sec"`, `None` when the rebuild path fires. `elapsed` is
/// `Date.now() - liteLastRefreshAt` at click time (fixed-Date seam).
pub fn refresh_wait(elapsed: f64) -> Option<String> {
    if elapsed < RADAR_LITE_REFRESH_MS {
        let sec = ((RADAR_LITE_REFRESH_MS - elapsed) / 1000.0).ceil();
        Some(format!("Refresh available in {} sec", js_num_string(sec)))
    } else {
        None
    }
}

/// `radarLiteToggleZoom` next zoom (radar-lite.js:310): 7 → RADAR_LITE_ZOOM, anything else → 7.
pub fn zoom_next(lite_zoom: i64) -> i64 {
    if lite_zoom == 7 { RADAR_LITE_ZOOM } else { 7 }
}

/// `radarDrawLiteFrame` stamp text (radar-lite.js:236-238) for the recorded frame inputs: all
/// frames carry `time:0` so `radarFrameLabel` is the deterministic "Latest available".
/// `None` mirrors an early return (no canvas / nothing committed / unresolvable index).
pub fn stamp_text(lite_zoom: i64, frames: &[Value], index: &Value, px_state: f64) -> Option<String> {
    if frames.is_empty() { return None; } // `if(!target||!frames.length)return`
    let idx = resolve_frame_index(frames, index);
    if idx < 0 { return None; }
    let _ = px_state; // canvas sizing has no textual effect
    let available = frame_indices(frames).len();
    let total = frames.len();
    let scope = if lite_zoom == 7 { "local snapshot" } else { "regional snapshot" };
    let counter = if total > 1 {
        if available == total { format!(" · {}/{total}", idx + 1) } else { format!(" · loading {available}/{total}") }
    } else {
        String::new()
    };
    Some(format!("Latest available · {scope}{counter}"))
}
