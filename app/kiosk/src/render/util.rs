// Free helpers shared by the paint modules (CSS colour/geometry parsing, blur, base64).
use std::collections::hash_map::DefaultHasher;
use std::hash::Hash;

use serde_json::Value;
use tiny_skia::*;

pub(crate) use super::grad::{self, Axis, Grad};

/// Path is one axis-aligned rectangle with integer corners → its AA coverage is exactly 255 inside, 0 outside.
pub(crate) fn int_rect(p: &Path) -> Option<[i32; 4]> {
    let b = p.bounds();
    let (l, t, r, bt) = (b.left(), b.top(), b.right(), b.bottom());
    if [l, t, r, bt].iter().any(|v| v.fract() != 0.0) { return None; }
    let mut moves = 0;
    for s in p.segments() {
        match s { PathSegment::MoveTo(_) => moves += 1, PathSegment::LineTo(_) | PathSegment::Close => {} _ => return None }
    }
    if moves != 1 { return None; }
    let pts = p.points();
    if !pts.iter().all(|q| (q.x == l || q.x == r) && (q.y == t || q.y == bt)) { return None; }
    if !pts.windows(2).all(|w| (w[0].x == w[1].x) != (w[0].y == w[1].y) || w[0] == w[1]) { return None; }
    Some([l as i32, t as i32, r as i32, bt as i32])
}

/// FX28: a malformed payload item — a field the painter needs that is missing or not the right
/// shape — is SKIPPED (the loop paints the rest of the frame). One log line per item KIND, so a
/// persistently broken payload cannot flood the session log.
pub(crate) fn skip_item(kind: &str) {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEEN: AtomicU32 = AtomicU32::new(0);
    let bit = match kind { "box" => 1u32, "text" => 2, _ => 4 };
    if SEEN.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        println!("SCENE skip malformed {kind} item (payload field missing)");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    }
}

/// structural hash of a JSON value; equal ⇔ equal serialization (BTreeMap keys, typed numbers).
/// FX28: moved here from `scene.rs` (that file is at its 400-line cap).
pub(crate) fn hash_value(v: &Value, h: &mut DefaultHasher) {
    match v {
        Value::Null => 0u8.hash(h),
        Value::Bool(b) => { 1u8.hash(h); b.hash(h) }
        Value::Number(n) => {
            if let Some(i) = n.as_u64() { 2u8.hash(h); i.hash(h) }
            else if let Some(i) = n.as_i64() { 3u8.hash(h); i.hash(h) }
            else { 4u8.hash(h); n.as_f64().unwrap_or(0.0).to_bits().hash(h) }
        }
        Value::String(s) => { 5u8.hash(h); s.hash(h) }
        Value::Array(a) => { 6u8.hash(h); a.len().hash(h); for x in a { hash_value(x, h) } }
        Value::Object(m) => { 7u8.hash(h); m.len().hash(h); for (k, x) in m { k.hash(h); hash_value(x, h) } }
    }
}

pub(crate) fn color(s: &str) -> [f32; 4] {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("color(srgb ").and_then(|x| x.strip_suffix(')')) {
        // color(srgb r g b / a) — channels 0..1 (color-mix output)
        let (rgb, a) = inner.split_once('/').map(|(x, y)| (x, y.trim().parse().unwrap_or(1.0))).unwrap_or((inner, 1.0));
        let v: Vec<f32> = rgb.split_whitespace().map(|x| x.parse().unwrap_or(0.0)).collect();
        if v.len() >= 3 { return [v[0] * 255.0, v[1] * 255.0, v[2] * 255.0, a]; }
    }
    let inner = s.split('(').nth(1).unwrap_or("0,0,0,0").trim_end_matches(')');
    let inner = inner.replace('/', ",");
    let v: Vec<f32> = inner.split(|c| c == ',' || c == ' ').filter(|x| !x.is_empty()).map(|x| x.trim().parse().unwrap_or(0.0)).collect();
    if v.len() < 3 { return [0.0; 4]; }
    [v[0], v[1], v[2], if v.len() > 3 { v[3] } else { 1.0 }]
}
pub(crate) fn paint_rgba(c: [f32; 4], op: f32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color_rgba8(c[0] as u8, c[1] as u8, c[2] as u8, (c[3] * op * 255.0).round().clamp(0.0, 255.0) as u8);
    p.anti_alias = true;
    p
}
pub(crate) fn rrect(x0: f32, y0: f32, x1: f32, y1: f32, r: [f32; 4]) -> Option<Path> {
    let m = ((x1 - x0).min(y1 - y0) / 2.0).max(0.0);
    let [tl, tr, br, bl] = r.map(|v| v.min(m).max(0.0));
    let k = 0.552_284_7;
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + tl, y0);
    pb.line_to(x1 - tr, y0);
    if tr > 0.0 { pb.cubic_to(x1 - tr + tr * k, y0, x1, y0 + tr - tr * k, x1, y0 + tr); }
    pb.line_to(x1, y1 - br);
    if br > 0.0 { pb.cubic_to(x1, y1 - br + br * k, x1 - br + br * k, y1, x1 - br, y1); }
    pb.line_to(x0 + bl, y1);
    if bl > 0.0 { pb.cubic_to(x0 + bl - bl * k, y1, x0, y1 - bl + bl * k, x0, y1 - bl); }
    pb.line_to(x0, y0 + tl);
    if tl > 0.0 { pb.cubic_to(x0, y0 + tl - tl * k, x0 + tl - tl * k, y0, x0 + tl, y0); }
    pb.close();
    pb.finish()
}
pub(crate) fn f(v: &Value) -> f32 { v.as_f64().unwrap_or(0.0) as f32 }
/// FX28: a payload array that is missing, not an array, or shorter than four entries pads with
/// zeroes instead of panicking — `from_json` runs over captured/persisted display lists, which are
/// not guaranteed to be well-formed (`r`/`rad`/`bw` are read on every item kind).
pub(crate) fn arr4(v: &Value) -> [f32; 4] {
    let a = v.as_array();
    let at = |i: usize| a.and_then(|a| a.get(i)).map_or(0.0, f);
    [at(0), at(1), at(2), at(3)]
}

pub(crate) fn parse_shadows(s: &str) -> Vec<(bool, [f32; 4], [f32; 4])> {
    // split on commas that are not inside parentheses
    let mut out = vec![]; let mut depth = 0; let mut cur = String::new();
    let mut parts = vec![];
    for ch in s.chars() {
        match ch { '(' => depth += 1, ')' => depth -= 1, ',' if depth == 0 => { parts.push(cur.clone()); cur.clear(); continue; } _ => {} }
        cur.push(ch);
    }
    parts.push(cur);
    for p in parts {
        let p = p.trim();
        let (col, rest) = match p.find(')') { Some(i) => (&p[..=i], &p[i + 1..]), None => ("rgb(0,0,0)", p) };
        let inset = rest.contains("inset");
        let n: Vec<f32> = rest.split_whitespace().filter_map(|t| t.trim_end_matches("px").parse().ok()).collect();
        let g = [n.first().copied().unwrap_or(0.0), n.get(1).copied().unwrap_or(0.0), n.get(2).copied().unwrap_or(0.0), n.get(3).copied().unwrap_or(0.0)];
        out.push((inset, color(col), g));
    }
    out
}

/// FX26o: the stop colours of a `linear-gradient(...)` layer PLUS its axis. An axis-aligned
/// direction token (`0/90/180/270deg`, `to right/left/top/bottom`) is consumed and mapped through
/// `grad::direction` — `to top` / `to left` come back as a REVERSED stop list on the matching
/// raster axis, so the painter only ever draws down or right. Anything else (any other angle,
/// `to top right`, `radial-gradient`, a non-gradient image) is `None`, which every caller treats as
/// an unhandled layer — the 45/135deg `<select>` chevrons in `chore_*.json` keep their old path.
pub(crate) fn gradient_stops(g: &str) -> Option<Grad> {
    let inner = g.strip_prefix("linear-gradient(")?.strip_suffix(')')?;
    let parts: Vec<String> = split_top(inner).iter().map(|p| p.trim().to_string()).collect();
    let (axis, flip, from) = match parts.first().map(|p| grad::direction(p)) {
        Some(Some((a, f))) => (a, f, 1),
        // a direction the engine cannot raster: unhandled, never read as a stop colour
        Some(None) if grad::is_direction(&parts[0]) => return None,
        _ => (Axis::Down, false, 0),
    };
    let g = Grad::new(parts[from..].iter().map(|p| color(p)).collect(), axis);
    Some(if flip { g.flipped() } else { g })
}

/// The two endpoints of the gradient line inside `[x0,y0]-[x1,y1]` for `axis`. `Axis::Down`
/// reproduces the endpoints this file has always used (`(x0,y0) -> (x0,y1)`) so every existing
/// vertical fill stays byte-identical; `Axis::Right` is the same line transposed.
pub(crate) fn gradient_line(axis: Axis, x0: f32, y0: f32, x1: f32, y1: f32) -> (Point, Point) {
    match axis {
        Axis::Down => (Point::from_xy(x0, y0), Point::from_xy(x0, y1)),
        Axis::Right => (Point::from_xy(x0, y0), Point::from_xy(x1, y0)),
    }
}

pub(crate) fn linear_gradient(stops: &[[f32; 4]], axis: Axis, x0: f32, y0: f32, x1: f32, y1: f32, op: f32) -> Option<Shader<'static>> {
    let n = stops.len();
    if n == 0 { return None; } // FX28: `n - 1` below would underflow on an empty stop list
    let stops: Vec<GradientStop> = stops.iter().enumerate().map(|(i, c)| {
        GradientStop::new(i as f32 / (n - 1).max(1) as f32, Color::from_rgba8(c[0] as u8, c[1] as u8, c[2] as u8, (c[3] * op * 255.0) as u8))
    }).collect();
    let (p0, p1) = gradient_line(axis, x0, y0, x1, y1);
    LinearGradient::new(p0, p1, stops, SpreadMode::Pad, Transform::identity())
}

pub(crate) fn split_top(s: &str) -> Vec<String> {
    let mut depth = 0; let mut cur = String::new(); let mut parts = vec![];
    for ch in s.chars() {
        match ch { '(' => depth += 1, ')' => depth -= 1, ',' if depth == 0 => { parts.push(cur.clone()); cur.clear(); continue; } _ => {} }
        cur.push(ch);
    }
    parts.push(cur);
    parts
}

pub(crate) fn box_blur(a: &mut [f32], w: usize, h: usize, d: usize, horiz: bool) {
    let (n, m) = if horiz { (h, w) } else { (w, h) };
    let mut line = vec![0f32; m];
    let r = d / 2;
    for i in 0..n {
        for j in 0..m { line[j] = if horiz { a[i * w + j] } else { a[j * w + i] }; }
        let mut acc = 0f32;
        let get = |k: isize| if k < 0 || k as usize >= m { 0.0 } else { line[k as usize] };
        for k in -(r as isize)..=(d as isize - 1 - r as isize) { acc += get(k); }
        for j in 0..m {
            let v = acc / d as f32;
            if horiz { a[i * w + j] = v; } else { a[j * w + i] = v; }
            acc += get(j as isize + d as isize - r as isize) - get(j as isize - r as isize);
        }
    }
}

pub(crate) fn b64_decode(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c { b'A'..=b'Z' => c - b'A', b'a'..=b'z' => c - b'a' + 26, b'0'..=b'9' => c - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, _ => continue } as u32;
        buf = (buf << 6) | v; bits += 6;
        if bits >= 8 { bits -= 8; out.push((buf >> bits) as u8); }
    }
    out
}

/// highp source-over of a black pixel with alpha `a` over channel `d`: [colour: (a, d)] ++ [alpha: (a, d)]
pub(crate) fn black_over_lut() -> Vec<u8> {
    let mut t = vec![0u8; 131072];
    for a in 0..256usize {
        let ia = 1.0 - a as f32 * K;
        for d in 0..256usize {
            t[a * 256 + d] = st(d as f32 * K * ia + 0.0 * K);
            t[65536 + a * 256 + d] = st(d as f32 * K * ia + a as f32 * K);
        }
    }
    t
}

/// length of the run of bytes equal to `v` starting at `i` (word-at-a-time)
pub(crate) fn run_len(b: &[u8], i: usize, v: u8) -> usize {
    let w = u64::from_ne_bytes([v; 8]);
    let mut j = i;
    while j + 8 <= b.len() && u64::from_ne_bytes(b[j..j + 8].try_into().unwrap()) == w { j += 8; }
    while j < b.len() && b[j] == v { j += 1; }
    j - i
}

/// highp constants: tiny-skia loads u8 channels as `v as f32 * (1/255)` and stores clamp·255, ties-even
pub(crate) const K: f32 = 1.0 / 255.0;
#[inline(always)]
pub(crate) fn st(v: f32) -> u8 { (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as i32 as u8 }
