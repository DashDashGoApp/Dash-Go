//! The INK-CENTRE engine: for one painted frame and one button box, the bbox of the label's ink
//! inside the box. "Ink" = a pixel whose luminance differs from the button's own background
//! luminance by more than [`INK_DELTA`] (the owner's reported artefact: a glyph whose face/size or
//! baseline is wrong). The scan window is the union of the CAPTURE's glyph boxes for that button's
//! label runs, padded and clipped to the box's content area — so a scan cannot see the border, the
//! focus ring or a `.cbtn.on::after` underline, and both frames are scored over the SAME window
//! (a native label that moved still has to put its ink where the reference put its own).
use serde_json::Value;

/// Luminance delta from the button's background that counts as label ink (the owner's own metric).
pub const INK_DELTA: f64 = 60.0;

/// Ink bbox + the sample count, in absolute frame px: `(x0, y0, x1, y1, n)` — exclusive right/bottom.
pub type Ink = (f64, f64, f64, f64, usize);

pub fn lum(data: &[u8], i: usize) -> f64 {
    0.299 * data[i] as f64 + 0.587 * data[i + 1] as f64 + 0.114 * data[i + 2] as f64
}

/// A pixel is label ink when it is within [`INK_DELTA`] of one of the label's OWN colours (the
/// capture's computed `color` for the runs in the window). Luminance-against-the-median is wrong on
/// a button with a gradient/lit fill (`.primary`, `.danger`): there half the face is "ink" and the
/// bbox becomes the whole window. Colour distance is immune to the fill.
pub fn is_ink(px: &[u8], fgs: &[[u8; 3]]) -> bool {
    fgs.iter().any(|f| {
        (0..3).all(|c| (px[c] as f64 - f[c] as f64).abs() <= INK_DELTA)
    })
}

/// The label ink inside `win` (clipped to the frame). Returns `None` when the window holds no ink.
pub fn ink_in(pm: &tiny_skia::Pixmap, win: [f64; 4], fgs: &[[u8; 3]]) -> Option<Ink> {
    let (w, h) = (pm.width() as f64, pm.height() as f64);
    let x0 = win[0].max(0.0).floor() as i32;
    let y0 = win[1].max(0.0).floor() as i32;
    let x1 = (win[0] + win[2]).min(w).ceil() as i32;
    let y1 = (win[1] + win[3]).min(h).ceil() as i32;
    let (mut u, mut n) = ([f64::MAX, f64::MAX, f64::MIN, f64::MIN], 0usize);
    let stride = (w as usize) * 4;
    let d = pm.data();
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y as usize * stride + x as usize * 4;
            if is_ink(&d[i..i + 4], fgs) {
                u = [u[0].min(x as f64), u[1].min(y as f64), u[2].max(x as f64 + 1.0), u[3].max(y as f64 + 1.0)];
                n += 1;
            }
        }
    }
    if n == 0 { None } else { Some((u[0], u[1], u[2], u[3], n)) }
}

/// The button's background luminance: the median over the box's interior — the flat face (a label
/// is a few percent of the area, so the median IS the face). Kept for the report's bg column.
#[allow(dead_code)]
pub fn bg_lum(pm: &tiny_skia::Pixmap, r: [f64; 4]) -> f64 {
    let (w, h) = (pm.width() as f64, pm.height() as f64);
    let inset = 4.0;
    let x0 = (r[0] + inset).max(0.0) as usize;
    let y0 = (r[1] + inset).max(0.0) as usize;
    let x1 = ((r[0] + r[2] - inset).min(w)).max(0.0) as usize;
    let y1 = ((r[1] + r[3] - inset).min(h)).max(0.0) as usize;
    let stride = (w as usize) * 4;
    let d = pm.data();
    let mut s: Vec<f64> = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        for x in x0..x1 {
            s.push(lum(d, y * stride + x * 4));
        }
    }
    if s.is_empty() { return 0.0; }
    s.sort_by(|a, b| a.total_cmp(b));
    s[s.len() / 2]
}

/// One button-like owner in a capture: its box, the union window of its label glyph boxes, and the
/// label text (for the report).
#[derive(Clone)]
pub struct Btn {
    pub owner: String,
    pub r: [f64; 4],
    pub win: [f64; 4],
    pub text: String,
    /// Every label run's computed colour in this window (the ink predicate's target set).
    pub fgs: Vec<[u8; 3]>,
}

fn seg_of(owner: &str) -> &str { owner.rsplit('>').next().unwrap_or(owner) }

/// Is `owner`'s own segment button-like? The owner's report names every class it saw, and 1.5.26's
/// own selectors carry the rest (`button`, `summary`, `.cbtn`, `.actionbtn`, `.chip`, `.pill`,
/// `.oskkey`, `.tile`, `.close`, `.tab`).
pub fn is_button(owner: &str) -> bool {
    let seg = seg_of(owner);
    let tag: &str = seg.split(|c| c == '.' || c == '#' || c == '[').next().unwrap_or("");
    if tag == "button" || tag == "summary" { return true; }
    seg.split('.').skip(1).map(|c| c.split('[').next().unwrap_or(c)).any(|c| {
        matches!(c, "cbtn" | "actionbtn" | "chip" | "pill" | "oskkey" | "tile" | "close" | "tab")
    })
}

/// `rgb(r, g, b)` / `rgba(r, g, b, a)` → the RGB triple.
fn colour(s: &str) -> Option<[u8; 3]> {
    let inner = s.trim().strip_prefix("rgb")?;
    let inner = inner.trim_start_matches('a').trim_start_matches('(').trim_end_matches(')');
    let v: Vec<u8> = inner.split(',').take(3).filter_map(|p| p.trim().parse::<f64>().ok().map(|n| n.round().clamp(0.0, 255.0) as u8)).collect();
    (v.len() == 3).then(|| [v[0], v[1], v[2]])
}

fn rect(v: &Value) -> Option<[f64; 4]> {
    let a = v.as_array()?;
    if a.len() != 4 { return None; }
    Some([a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?, a[3].as_f64()?])
}

/// Every button-like box in `cap` whose label runs the capture paints, with the scan window.
pub fn buttons(cap: &Value) -> Vec<Btn> {
    let items = match cap["items"].as_array() { Some(a) => a, None => return Vec::new() };
    let mut out = Vec::new();
    for it in items {
        if it["k"].as_str() != Some("b") { continue; }
        let Some(o) = it["owner"].as_str() else { continue; };
        if !is_button(o) { continue; }
        let Some(r) = rect(&it["r"]) else { continue; };
        if r[2] < 8.0 || r[3] < 8.0 { continue; }
        // The label runs hang off the button's own key: `…[0]~t0`, `…[0]>span~t0`, `…[0]>div[1]~t2`.
        let (mut u, mut txt, mut fgs) = ([f64::MAX; 4], String::new(), Vec::<[u8; 3]>::new());
        for t in items {
            if t["k"].as_str() != Some("t") { continue; }
            let Some(to) = t["owner"].as_str() else { continue; };
            // A `::after`/`::before` run (the summary's caret, a pill's tick) is part of the
            // button's painted content: its glyph box widens the window and its colour joins the
            // ink set, so both frames are measured over the same content.
            let base = to.split("::").next().unwrap_or(to);
            let is_child = base.starts_with(&format!("{o}~")) || base.starts_with(&format!("{o}>"));
            if !is_child { continue; }
            if let Some(s) = t["s"].as_str() {
                if txt.is_empty() { txt = s.to_string(); }
            }
            if let Some(c) = t["c"].as_str().and_then(colour) {
                if !fgs.contains(&c) { fgs.push(c); }
            }
            for g in t["g"].as_array().into_iter().flatten() {
                let Some(a) = g.as_array() else { continue; };
                if a.len() < 5 { continue; }
                let (gx, gy, gw, gh) = (a[1].as_f64().unwrap_or(0.0), a[2].as_f64().unwrap_or(0.0),
                                        a[3].as_f64().unwrap_or(0.0), a[4].as_f64().unwrap_or(0.0));
                if gw <= 0.0 { continue; }
                u = [u[0].min(gx), u[1].min(gy), u[2].max(gx + gw), u[3].max(gy + gh)];
            }
        }
        if u[0] > u[2] { continue; }
        // 3 px pad: AA spill; clip to the box's content area (past the 1 px border + the 10 px
        // radius's corner): a scan must never see the border or an `::after` underline.
        let pad = 3.0;
        let cx0 = (r[0] + 5.0).max(u[0] - pad);
        let cy0 = (r[1] + 5.0).max(u[1] - pad);
        let cx1 = (r[0] + r[2] - 5.0).min(u[2] + pad);
        let cy1 = (r[1] + r[3] - 5.0).min(u[3] + pad);
        if cx1 <= cx0 || cy1 <= cy0 { continue; }
        if fgs.is_empty() { continue; }
        out.push(Btn { owner: o.to_string(), r, win: [cx0, cy0, cx1 - cx0, cy1 - cy0], text: txt, fgs });
    }
    out
}

/// The native build's OWN rect for `owner` — a label is judged against the box it was painted in,
/// so a row whose buttons were laid out at a different x (an intrinsic-width flex row) reports its
/// label's alignment, not its box's position (the box gates own that).
pub fn native_box(scene: &dashgo_kiosk::render::Scene, owner: &str) -> Option<[f64; 4]> {
    for it in &scene.items {
        if it.owner.as_deref() != Some(owner) { continue; }
        if let Some((r, _, _, _)) = it.box_geom() {
            return Some([r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]);
        }
    }
    None
}

/// The label ink for one button in one frame — `None` when the label cannot be told from the fill.
pub fn measure(pm: &tiny_skia::Pixmap, b: &Btn) -> Option<Ink> {
    // A button whose FILL is within the ink threshold of its own label colour (a `.calchip.off`
    // pill is `color:var(--dim)` on a dim wash) has no measurable ink: every interior pixel would
    // count. Such a button is SKIPPED, never scored.
    let bg = fill_colour(pm, b.r)?;
    let close = b.fgs.iter().any(|f| (0..3).all(|c| (f[c] as i32 - bg[c] as i32).abs() < 60));
    if close { return None; }
    ink_in(pm, b.win, &b.fgs)
}

/// The button's own fill: the median channel value over its interior (a label is a small fraction
/// of the area, so the median IS the fill).
fn fill_colour(pm: &tiny_skia::Pixmap, r: [f64; 4]) -> Option<[u8; 3]> {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let (x0, y0) = (((r[0] + 5.0) as i32).max(0), ((r[1] + 5.0) as i32).max(0));
    let (x1, y1) = (((r[0] + r[2]) as i32 - 5).min(w), ((r[1] + r[3]) as i32 - 5).min(h));
    if x1 <= x0 || y1 <= y0 { return None; }
    let stride = (pm.width() as usize) * 4;
    let d = pm.data();
    let mut ch = [Vec::<u8>::new(), Vec::new(), Vec::new()];
    for y in y0..y1 {
        for x in x0..x1 {
            let i = y as usize * stride + x as usize * 4;
            for c in 0..3 { ch[c].push(d[i + c]); }
        }
    }
    let mid = |v: &mut Vec<u8>| { v.sort_unstable(); v[v.len() / 2] };
    Some([mid(&mut ch[0]), mid(&mut ch[1]), mid(&mut ch[2])])
}
