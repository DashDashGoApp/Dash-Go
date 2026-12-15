//! `radar` — T3(C2) radar tile-plan port of `app/ui/js/radar-overlay.js:36-66,123-125`
//! (radarClamp / radarLatitude / radarLongitude / radarTileXY / radarCenterFraction /
//! radarTileSlots / radarPaintGrid). Replay gate: `fixtures/layout/radar_tile.json` recorded by
//! `tools/recorder/record.mjs radar-tile` against the real bundle JS (seams: measured stage box
//! + CONFIG lat/lon + renderTier zoom, recorded as inputs).
//!
//! f64 semantics: every expression replicates the JS op order op-for-op (`Math` doubles are the
//! same IEEE-754 doubles); integer/bool/string outputs only, except center-fraction floats which
//! the gate compares bit-exactly via the fixtures' `*Hex` fields. NaN flows as JSON `null`
//! (JS `JSON.stringify` maps NaN→null); NaN payload *bits* are engine-specific, so NaN outputs
//! are asserted NaN, never bit-compared.
use super::tier::js_number;
use serde_json::{Number as JsonNumber, Value, json};

pub const RADAR_TILE: f64 = 256.0;
pub const RADAR_TILE_GRID: i64 = 3; // full-mode 3×3 window (radar-overlay.js:5)
pub const LAT_DEFAULT: f64 = 41.8781; // radarLatitude() fallback
pub const LON_DEFAULT: f64 = -87.6298; // radarLongitude() fallback

/// JS `Math.max(lo, Math.min(hi, n))` with NaN propagation (unlike f64::max/min).
pub(crate) fn js_clamp(n: f64, lo: f64, hi: f64) -> f64 {
    let m = if n.is_nan() || hi.is_nan() { f64::NAN } else if hi < n { hi } else { n }; // Math.min(hi,n)
    if m.is_nan() || lo.is_nan() { f64::NAN } else if m < lo { lo } else { m } // Math.max(lo,m)
}

/// JS non-negative remainder `(x % n + n) % n` on finite integer-valued doubles.
pub(crate) fn js_mod_pos(x: f64, n: f64) -> f64 {
    if x.is_nan() || n.is_nan() { return f64::NAN; }
    let r = x % n;
    (r + n) % n
}

/// `2 ** z` for the integer zoom domain (exact in f64 for z < 1024).
pub(crate) fn pow2(z: i64) -> f64 {
    (2.0f64).powi(z as i32)
}

/// `radarLatitude()`: `Number(CONFIG.lat)` guarded finite ∧ [-85,85], else 41.8781.
pub(crate) fn radar_latitude(raw: &Value) -> f64 {
    let n = js_number(raw);
    if n.is_finite() && (-85.0..=85.0).contains(&n) { n } else { LAT_DEFAULT }
}

/// `radarLongitude()`: same guard over [-180,180], else -87.6298.
pub(crate) fn radar_longitude(raw: &Value) -> f64 {
    let n = js_number(raw);
    if n.is_finite() && (-180.0..=180.0).contains(&n) { n } else { LON_DEFAULT }
}

/// Integer-valued tile coordinate as JSON: int when finite, `null` for NaN (JS stringify path).
pub(crate) fn js_int_out(x: f64) -> Value {
    if x.is_nan() { return Value::Null; }
    if x == 0.0 { return json!(0); } // covers -0 → "0"
    json!(x as i64)
}

/// `String(x)` for the paint/signature domain: NaN→"NaN", ±0→"0", integers plain (no ".0").
pub(crate) fn js_num_string(x: f64) -> String {
    if x.is_nan() { return "NaN".to_string(); }
    if x == 0.0 { return "0".to_string(); }
    x.trunc().to_string() // Rust Display on an integer-valued f64 yields no fraction; see tests
}

/// Web-Mercator tile coordinate — `radarTileXY(lat,lon,z)` (radar-overlay.js:39-43).
/// Note: lon is NOT pre-clamped here (only `Number`-coerced), matching the JS; the clamp that
/// exists is the final `radarClamp(x,0,n-1)` — a different shape than radarCenterFraction.
pub fn tile_xy(lat: &Value, lon: &Value, z: i64) -> Value {
    let n = pow2(z);
    let x = ((js_number(lon) + 180.0) / 360.0 * n).floor();
    let r = js_clamp(js_number(lat), -85.0, 85.0) * std::f64::consts::PI / 180.0;
    let y = ((1.0 - r.tan().asinh() / std::f64::consts::PI) / 2.0 * n).floor();
    json!({ "x": js_int_out(js_clamp(x, 0.0, n - 1.0)), "y": js_int_out(js_clamp(y, 0.0, n - 1.0)), "n": js_int_out(n) })
}

/// Fractional center within its tile — `radarCenterFraction(lat,lon,z)` (radar-overlay.js:44-48).
/// Unlike tile_xy, both coordinates are clamped *before* projection. Returns raw doubles; the
/// replay gate asserts `fx`/`fy` bit-for-bit against the fixture `fxHex`/`fyHex` fields.
pub fn center_fraction(lat: &Value, lon: &Value, z: i64) -> (f64, f64) {
    let n = pow2(z);
    let r = js_clamp(js_number(lat), -85.0, 85.0) * std::f64::consts::PI / 180.0;
    let x = (js_clamp(js_number(lon), -180.0, 180.0) + 180.0) / 360.0 * n;
    let y = (1.0 - r.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    (x - x.floor(), y - y.floor())
}

/// 3×3 full-mode window — `radarTileSlots(lat,lon,z)` (radar-overlay.js:49-54). Longitude wraps
/// modulo `n` (JS `%` on integer-valued doubles); latitude clamps at the polar tile rows.
pub fn tile_slots(lat: &Value, lon: &Value, z: i64) -> Value {
    let c = tile_xy_raw(lat, lon, z);
    let half = RADAR_TILE_GRID / 2;
    let mut out = Vec::new();
    for row in -half..=half {
        for col in -half..=half {
            out.push(json!({
                "x": js_int_out(js_mod_pos(c.0 + col as f64, c.2)),
                "y": js_int_out(js_clamp(c.1 + row as f64, 0.0, c.2 - 1.0)),
                "z": z, "row": row + half, "col": col + half,
            }));
        }
    }
    Value::Array(out)
}

/// Unclamped tile coords (x,y,n as doubles) — the `radarTileXY` result before its JSON fields.
fn tile_xy_raw(lat: &Value, lon: &Value, z: i64) -> (f64, f64, f64) {
    let n = pow2(z);
    let x = ((js_number(lon) + 180.0) / 360.0 * n).floor();
    let r = js_clamp(js_number(lat), -85.0, 85.0) * std::f64::consts::PI / 180.0;
    let y = ((1.0 - r.tan().asinh() / std::f64::consts::PI) / 2.0 * n).floor();
    (js_clamp(x, 0.0, n - 1.0), js_clamp(y, 0.0, n - 1.0), n)
}

/// `radarPaintGrid` positioning arithmetic (radar-overlay.js:124) over the *seam*: the measured
/// stage client box and the CONFIG/resolved-zoom inputs replace `radarStage()` reads. Produces
/// the exact `style.left/top` strings JS writes (`"{Math.round(px)}px"`, NaN → "NaNpx").
pub fn paint_grid(lat: &Value, lon: &Value, z: i64, stage_w: i64, stage_h: i64) -> Value {
    if stage_w < 2 || stage_h < 2 {
        return json!({ "painted": false }); // JS: stage too small → false, nothing written
    }
    let (w, h) = (stage_w as f64, stage_h as f64);
    let tile_px = (js_max_f64(w, h) / (RADAR_TILE_GRID - 1) as f64).ceil();
    let (fx, fy) = center_fraction(&json!(radar_latitude(lat)), &json!(radar_longitude(lon)), z);
    let (cx, cy) = (w / 2.0, h / 2.0);
    let slots = tile_slots(&json!(radar_latitude(lat)), &json!(radar_longitude(lon)), z);
    let painted: Vec<Value> = slots
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let col = s["col"].as_i64().unwrap_or(0) as f64;
            let row = s["row"].as_i64().unwrap_or(0) as f64;
            let dx = (col - 1.0 - fx) * tile_px;
            let dy = (row - 1.0 - fy) * tile_px;
            json!({ "left": format!("{}px", js_num_string(super::tier::js_round(cx + dx))),
                    "top": format!("{}px", js_num_string(super::tier::js_round(cy + dy))) })
        })
        .collect();
    json!({ "painted": true, "tilePx": format!("{}px", js_num_string(tile_px)), "slots": painted })
}

fn js_max_f64(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}

/// Serialize one float exactly the way the recorder's `*Hex` fields capture it (test support).
pub fn f64_hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

/// Decode a fixture `*Hex` field.
pub fn f64_from_hex(hex: &str) -> f64 {
    f64::from_bits(u64::from_str_radix(hex, 16).expect("fixture hex field"))
}

/// Canonical JSON number for a possibly-integer-valued f64 output (int when integral so the
/// fixture's `0`/`64` compare equal; NaN → null like JSON.stringify; see module docs).
pub fn js_float_out(x: f64) -> Value {
    if x.is_nan() { return Value::Null; }
    if x == 0.0 { return json!(0); } // -0.0 → 0: JS String/stringify both emit "0"
    if x.is_finite() && x == x.trunc() && x.abs() < 9.007199254740992e15 { return json!(x as i64); }
    Value::Number(JsonNumber::from_f64(x).expect("finite float"))
}
