//! `sidebar_wx` — the `#wxnow` current-weather content box and the `#wx14` 14-day rows for
//! C7c: token wrapping, pill shrink-to-min-content wrapping, and the `.wxday` grid rows,
//! measured through the T2 seam exactly like `cal_wrap` (mono stacks quantize, proportional
//! runs measure the WHOLE candidate line string, so spaces resolve as WebKit sees them).
use serde_json::Value;

use super::calendar::cal_wrap::{Measure, quantized_width};
use super::sidebar_geom::*;

/// Width of one run: mono slots take WebKit's per-glyph advance rounding (`quantized_width`,
/// letter-spacing added after every char); proportional runs measure the raw string (the seam
/// applies letter-spacing itself). The readable stack (no Atkinson installed -> DejaVu Sans)
/// ALSO takes the quantized pen: the capture's `.temps`/`.hi`/`.lo` runs are whole-px hinted
/// DejaVu advances ('68°' @21/600 = 41.0 exactly, `minmax(64px,max-content)` track = 88),
/// while the raw T2 seam drifts 1.28 px per run (39.72) — quantized_width is exact on every
/// readable word/prefix probed in the container (Storm 62, Severe 70, storms 71,
/// Thunderstorm 145, Overcast 91, Light 52, Showers 87, cloudy 67, ...).
pub fn run_w(text: &str, stack: &str, weight: u32, fs: f64, ls: f64, _faces: &SbFaces, m: Measure) -> f64 {
    if is_mono_stack(stack) || stack.starts_with("'Atkinson Hyperlegible'") {
        quantized_width(text, stack, weight, fs as f32, ls as f32, m)
    } else {
        m(text, stack, weight, fs as f32, ls as f32)
    }
}

/// Collect the text of a C7b tree node (the wind token's text node serializes as `"t"`, not
/// `"txt"` — weather_now.rs:92).
pub(crate) fn txt(n: &Value) -> String {
    let mut s = String::new();
    if let Some(t) = n.get("txt").and_then(Value::as_str) {
        s.push_str(t);
    }
    if let Some(t) = n.get("t").and_then(Value::as_str) {
        s.push_str(t);
    }
    if let Some(kids) = n.get("kids").and_then(Value::as_array) {
        for k in kids {
            s.push_str(&txt(k));
        }
    }
    s
}

/// Find the first descendant node whose class list contains `cls`.
pub(crate) fn find<'a>(n: &'a Value, cls: &str) -> Option<&'a Value> {
    if n.get("c").and_then(Value::as_str).is_some_and(|c| c.split_whitespace().any(|t| t == cls)) {
        return Some(n);
    }
    n.get("kids").and_then(Value::as_array)?.iter().find_map(|k| find(k, cls))
}

/// The `#wxnow .meta > span.sub` humidity row. The class list must be EXACTLY `sub`:
/// the metrics wrapper `span.sub.wx-current-metrics` (weather_now.rs) shares the token
/// `sub` and comes FIRST among the meta kids, so an any-token match selects the wrapper
/// and `txt()` concatenates feels+sep+wind into the humidity row — the box geometry
/// stays right (this selector) while the painted text is wrong, which is why every
/// box test passed while the device showed `Feels 22°·4 mph` twice (soak 2026-12-08).
/// Layout (box size) and scene_build (painted text) MUST use this ONE selector — the
/// two paths picking the same node must agree on the rule.
pub(crate) fn hum_node(meta: &Value) -> Option<&Value> {
    meta.get("kids")?.as_array()?.iter().find(|n| {
        n.get("cls").or_else(|| n.get("c")).and_then(Value::as_str) == Some("sub")
    })
}

/// Greedy word wrap of `text` into `width` px; every candidate line is measured as a WHOLE
/// string through the seam. Returns the line count (>= 1).
fn wrap_count(text: &str, width: f64, w_of: &mut dyn FnMut(&str, Measure) -> f64, m: Measure) -> usize {
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    let mut lines = 1usize;
    let mut cur = String::new();
    for wd in words {
        let cand = if cur.is_empty() { wd.to_string() } else { format!("{cur} {wd}") };
        if cur.is_empty() || w_of(&cand, m) <= width {
            cur = cand;
        } else {
            lines += 1;
            cur = wd.to_string();
        }
    }
    lines
}

/// `.wxday .desc`'s line count (Q34): WHOLE-WORD greedy wrap — a word that does not fit the
/// remaining space starts a new line and a word that does not fit a fresh line at all keeps the
/// line to itself (the painter ellipsizes it). 1.5.26 inherited `overflow-wrap:break-word` and
/// split "Thunderstorm" mid-word across three lines; the owner ruling is that a single too-wide
/// word is shortened, never split, so the break-word model is gone and `wrap_count` decides.
/// (The captured `.desc` probe widths stay the reference for which words fit a line.)
/// The longest prefix of `chars` (never fewer than ONE character) whose width fits `width` — the
/// `overflow-wrap:break-word` cut the retired `.desc` break-word model needed for a word that did
/// not fit a whole line (kept as the SANS-pen width witness `tests/sidebar_wx_trunc_equiv.rs`
/// evaluates; Q34 no longer splits words in the sidebar).
///
/// FX43: the width is MONOTONE in the prefix length (every extra character adds its advance plus
/// its letter-spacing, and the mono/Atkinson pens `run_w` uses quantize each glyph to a
/// non-negative whole px), so the longest fitting prefix is a binary search over `cut`: the same
/// `cut`, `O(log n)` shapes instead of `O(n)`. `tests/sidebar_wx_trunc_equiv.rs` pins it against the
/// linear walk for every word the sidebar and the weather panel carry, including the pairs whose
/// kerning could in principle pull a longer prefix back under the budget.
pub fn longest_fitting_prefix(chars: &[char], width: f64, w_of: &mut dyn FnMut(&str, Measure) -> f64, m: Measure) -> usize {
    let (mut lo, mut hi, mut best) = (1usize, chars.len(), 1usize);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let probe: String = chars[..mid].iter().collect();
        if w_of(&probe, m) <= width {
            best = mid;
            lo = mid + 1;
        } else {
            hi = mid - 1;
        }
    }
    best
}

/// min-content width: min over word partitions of the widest line (the flex-shrink floor).
fn min_content(text: &str, w_of: &mut dyn FnMut(&str, Measure) -> f64, m: Measure) -> f64 {
    let words: Vec<&str> = text.split(' ').filter(|w| !w.is_empty()).collect();
    if words.is_empty() {
        return w_of("", m);
    }
    let mut best = f64::INFINITY;
    for mask in 0..(1usize << words.len().saturating_sub(1)) {
        let mut cur = String::new();
        let mut widest: f64 = 0.0;
        for (i, wd) in words.iter().enumerate() {
            if i > 0 {
                if (mask >> (i - 1) & 1) == 0 {
                    cur.push(' ');
                } else {
                    widest = widest.max(w_of(&cur, m));
                    cur.clear();
                }
            }
            cur.push_str(wd);
        }
        widest = widest.max(w_of(&cur, m));
        best = best.min(widest);
    }
    best
}

/// The `#wxnow` box: padding 13/20/11 + max(ico, big, meta) + border-bottom 1. Child rects are
/// relative to the `#wxnow` border box (harness `wr`).
#[derive(Clone, Debug)]
pub struct WxnowOut {
    pub rect: Rect,
    pub kids: Vec<(String, Rect)>,
}

pub fn wxnow_box(sz: &SbSizes, now: &Value, faces: &SbFaces, m: Measure) -> WxnowOut {
    let (pad_t, pad_x, pad_b) = (13.0, 20.0, 11.0);
    let big_txt = find(now, "big").map(txt).unwrap_or_default();
    let meta_v = find(now, "meta").cloned().unwrap_or(Value::Null);
    let desc = meta_v.get("kids").and_then(Value::as_array).and_then(|k| k.first()).map(txt).unwrap_or_default();
    let feels_t = find(now, "wx-feels-token").map(txt).unwrap_or_default();
    let wind_node = find(now, "wx-wind-token");
    let sep_t = wind_node.and_then(|w| find(w, "wx-metric-sep")).map(txt).unwrap_or_default();
    let wind_t = wind_node.map(txt).unwrap_or_default().strip_prefix(&sep_t).unwrap_or_default().to_string();
    let hum_t = hum_node(&meta_v).map(txt).unwrap_or_default();
    let pills: Vec<String> = find(now, "wxpills")
        .and_then(|p| p.get("kids").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .iter()
        .map(txt)
        .collect();

    // F3b-2: every weather TEXT size/weight here comes from `sz.wt` (the settings-resolved
    // `WxType`); the pill keeps its own fixed 14 px (`weather-alerts.css:59` declares
    // `font-size:14px`, no `--dash-weather-*` token) but its weight is INHERITED from `.meta`
    // (`--dash-weather-meta-weight`), so it follows `wt.meta_w`.
    let sub_line = (sz.wt.sub_fs * 1.3).floor(); // 19 at the default size 0
    let sans600 = |s: &str, mm: Measure| run_w(s, faces.stack_sans, sz.wt.secondary_w, sz.wt.sub_fs, 0.0, faces, mm);
    let pill_w_of = |s: &str, mm: Measure| run_w(s, faces.stack_mono, sz.wt.meta_w, WX_PILL_FS, 0.0, faces, mm);
    let pill_pad_border = 21.0; // padding 1px 8px (16) + border 1px sides, left 4px (5)

    // max-content widths.
    // `.big` is a flex item's anonymous run: WebKit takes the RAW seam width with tracking
    // (no per-glyph LayoutUnit quantization — that applies to the mono pill/day runs only).
    let big_ico = (sz.ico * 64.0).floor() / 64.0; // vw-derived font-size lands on 1/64 LU
    let big_w = m(&big_txt, faces.stack_display, sz.wt.primary_w, sz.big_fs as f32, (-0.04 * sz.big_fs) as f32);
    let big_h = sz.big_fs.floor();
    let feels_w = sans600(&feels_t, m);
    let sep_w = sans600(&sep_t, m);
    let wind_txt_w = sans600(&wind_t, m);
    let gap_m = 0.32 * sz.wt.sub_fs; // .32em CSS px (captured exactly, not LU-truncated)
    let wind_w = sep_w + gap_m + wind_txt_w;
    let hum_mc = sans600(&hum_t, m);
    let desc_mc = run_w(&desc, faces.stack_sans, sz.wt.emph_w, sz.wt.meta_fs, 0.0, faces, m);
    let pill_mcs_max: Vec<f64> = pills.iter().map(|p| pill_w_of(p, m) + pill_pad_border).collect();
    let pill_mcs_min: Vec<f64> = pills.iter().map(|p| min_content(p, &mut |s, mm| pill_w_of(s, mm), m) + pill_pad_border).collect();

    let metrics_mc = feels_w + gap_m + wind_w;
    const PILL_GAP: f64 = 10.0; // .wxpills gap: 3px 10px
    let pills_mc: f64 = pill_mcs_max.iter().enumerate().map(|(i, w)| w + if i > 0 { PILL_GAP } else { 0.0 }).sum();
    let meta_mc = desc_mc.max(metrics_mc).max(hum_mc).max(pills_mc);
    let avail = sz.sw - 2.0 * pad_x - big_ico - 2.0 * sz.wxnow_gap - big_w;
    let meta_w = meta_mc.min(avail);

    // meta column flow: b, metrics, hum, pills — gap 1px, pills margin-top 3px.
    // `b` is the WMO description ("Partly cloudy") word-wrapped at the meta width, clamped
    // to 2 lines (-webkit-line-clamp:2), each line `floor(1.3 * 17px)` = 22.
    let b_lines = wrap_count(&desc, meta_w, &mut |s, mm| run_w(s, faces.stack_sans, sz.wt.emph_w, sz.wt.meta_fs, 0.0, faces, mm), m).min(2);
    let b_h = b_lines as f64 * (sz.wt.meta_fs * 1.3).floor();
    let hum_lines = wrap_count(&hum_t, meta_w, &mut |s, mm| sans600(s, mm), m).min(2); // -webkit-line-clamp:2
    let hum_h = hum_lines as f64 * sub_line;
    // metrics: unbreakable tokens; the wind token follows the feels token iff it fits. The wind
    // run is the metrics' SECOND flex item, so `.wx-current-metrics{column-gap:.32em}` starts it
    // one gap past the feels token — on the same row only. (Row 1 falls back to the column's left
    // edge; see `wind_x` where the boxes are placed.)
    let wind_row = if feels_w + gap_m + wind_w <= meta_w { 0 } else { 1 };
    let metrics_h = (wind_row + 1) as f64 * sub_line;
    // pills: greedy rows at max-content; an overflowing row shrinks each pill toward its
    // min-content, clamped there (captured: dense pills overflow the meta width by design).
    let mut p_rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (i, w) in pill_mcs_max.iter().enumerate() {
        if p_rows.is_empty() {
            p_rows.push(vec![i]);
            used = *w;
        } else if used + PILL_GAP + w <= meta_w {
            p_rows.last_mut().unwrap().push(i);
            used += PILL_GAP + w;
        } else {
            p_rows.push(vec![i]);
            used = *w;
        }
    }
    let pill_line_h = (WX_PILL_FS * 1.3).floor(); // 18
    let mut pill_w = vec![0.0; pills.len()];
    for row in &p_rows {
        let total: f64 = row.iter().map(|i| pill_mcs_max[*i]).sum::<f64>() + PILL_GAP * (row.len() - 1) as f64;
        if total <= meta_w {
            for i in row {
                pill_w[*i] = pill_mcs_max[*i];
            }
            continue;
        }
        let room = meta_w - PILL_GAP * (row.len() - 1) as f64;
        let mut fixed: Vec<usize> = Vec::new();
        loop {
            let free: Vec<usize> = row.iter().cloned().filter(|i| !fixed.contains(i)).collect();
            if free.is_empty() {
                break;
            }
            let share = room - fixed.iter().map(|i| pill_w[*i]).sum::<f64>();
            let share_each = share / free.len() as f64;
            let below: Vec<usize> = free.iter().cloned().filter(|i| pill_mcs_min[*i] >= share_each).collect();
            if !below.is_empty() {
                for i in &below {
                    pill_w[*i] = pill_mcs_min[*i];
                    fixed.push(*i);
                }
                continue;
            }
            for i in &free {
                pill_w[*i] = share_each;
            }
            break;
        }
    }
    let pill_h: Vec<f64> = pill_w
        .iter()
        .zip(pills.iter())
        .map(|(w, p)| wrap_count(p, w - pill_pad_border, &mut |s, mm| pill_w_of(s, mm), m) as f64 * pill_line_h + 4.0)
        .collect();
    let row_hs: Vec<f64> = p_rows.iter().map(|r| r.iter().map(|i| pill_h[*i]).fold(0.0f64, f64::max)).collect();
    let pills_h = row_hs.iter().sum::<f64>() + 3.0 * p_rows.len().saturating_sub(1) as f64;

    let meta_h = b_h + 1.0 + metrics_h + 1.0 + hum_h + 1.0 + 3.0 + pills_h;
    let content = big_ico.max(big_h).max(meta_h);
    let rect = Rect { x: 0.0, y: 0.0, w: sz.sw, h: pad_t + content + pad_b + 1.0 };

    // Child rects relative to #wxnow (align-items:center => pad_t + LU((content - h)/2)).
    let center = |h: f64| pad_t + lu((content - h) / 2.0);
    let ico_x = pad_x;
    let big_x = ico_x + big_ico + sz.wxnow_gap;
    let meta_x = big_x + big_w + sz.wxnow_gap;
    let my = center(meta_h);
    let mut kids: Vec<(String, Rect)> = Vec::new();
    kids.push(("ico".into(), Rect { x: ico_x, y: center(big_ico), w: big_ico, h: big_ico }));
    kids.push(("big".into(), Rect { x: big_x, y: center(big_h), w: big_w, h: big_h }));
    kids.push(("meta".into(), Rect { x: meta_x, y: my, w: meta_w, h: meta_h }));
    kids.push(("b".into(), Rect { x: meta_x, y: my, w: meta_w, h: b_h }));
    let metrics_y = my + b_h + 1.0;
    kids.push(("metrics".into(), Rect { x: meta_x, y: metrics_y, w: meta_w, h: metrics_h }));
    kids.push(("feels".into(), Rect { x: meta_x, y: metrics_y, w: feels_w, h: sub_line }));
    let wind_y = metrics_y + wind_row as f64 * sub_line;
    // `.wx-current-metrics{display:flex;flex-wrap:wrap;column-gap:.32em}`: on row 0 the wind run
    // is the SECOND flex item and starts one gap past the feels token (`:54`); on its own row it
    // starts at the meta column's left edge. The sep and the text share the run's x.
    let wind_x = if wind_row == 0 { meta_x + feels_w + gap_m } else { meta_x };
    kids.push(("wind".into(), Rect { x: wind_x, y: wind_y, w: wind_w, h: sub_line }));
    kids.push(("sep".into(), Rect { x: wind_x, y: wind_y, w: sep_w, h: sub_line }));
    let hum_y = metrics_y + metrics_h + 1.0;
    kids.push(("hum0".into(), Rect { x: meta_x, y: hum_y, w: meta_w, h: hum_h }));
    let pills_y = hum_y + hum_h + 1.0 + 3.0;
    kids.push(("pills".into(), Rect { x: meta_x, y: pills_y, w: meta_w, h: pills_h }));
    let mut ry = pills_y;
    for (ri, row) in p_rows.iter().enumerate() {
        let mut px = meta_x;
        for i in row {
            kids.push((format!("pill{i}"), Rect { x: px, y: ry, w: pill_w[*i], h: pill_h[*i] }));
            px += pill_w[*i] + PILL_GAP;
        }
        ry += row_hs[ri] + 3.0;
    }
    WxnowOut { rect, kids }
}

/// One `#wx14 .wxday` row: rect and kid rects relative to the `#wx14` padding box at scrollTop 0.
#[derive(Clone, Debug)]
pub struct Wx14Row {
    pub rect: Rect,
    pub kids: Vec<(String, Rect)>,
}

pub fn wx14_rows(sz: &SbSizes, strip: &Value, faces: &SbFaces, m: Measure) -> Vec<Wx14Row> {
    let rows_v = strip.get("kids").and_then(Value::as_array).cloned().unwrap_or_default();
    let gap = sz.row_gap;
    let avail = sz.sw - 2.0 * sz.row_pad_x;
    let dd_lb = normal_box(&(faces.face)(faces.stack_display, sz.wt.secondary_w, sz.wt.day_fs));
    let temp_lb = normal_box(&(faces.face)(faces.stack_display, sz.wt.secondary_w, sz.wt.temp_fs));
    let desc_lb = (sz.wt.desc_fs * 1.12).floor();
    // .desc{max-height:2.35em;overflow:hidden}: a 3+-line desc clamps its BOX at LU(2.35*18)=
    // 42.296875 (dumped 42.297), and the line boxes themselves are whole-px (floor 1.12*18=20:
    // 2 lines measure exactly 40, not 40.32).
    let desc_max_h = lu(2.35 * sz.wt.desc_fs);
    let ic_h = lu(1.18 * sz.row_icon); // .wxday .wxsvg{width:1.18em}
    let lo_margin = 6.0; // .temps .lo{margin-left:6px}
    let mut y = 0.0;
    let mut out = Vec::new();
    for row in &rows_v {
        let dd_t = find(row, "dd").map(txt).unwrap_or_default();
        let desc_t = find(row, "desc").map(txt).unwrap_or_default();
        let hi_t = find(row, "hi").map(txt).unwrap_or_default();
        let lo_t = find(row, "lo").map(txt).unwrap_or_default();
        let hi_w = run_w(&hi_t, faces.stack_display, sz.wt.secondary_w, sz.wt.temp_fs, 0.0, faces, m);
        let lo_w = run_w(&lo_t, faces.stack_display, sz.wt.secondary_w, sz.wt.temp_fs, 0.0, faces, m);
        let t4 = 64.0f64.max(hi_w + lo_margin + lo_w); // grid col4 = minmax(64px, max-content)
        let t3 = avail - sz.day_col - sz.icon_col - t4 - 3.0 * gap;
        let dd_lines = wrap_count(&dd_t, sz.day_col, &mut |s, mm| run_w(s, faces.stack_display, sz.wt.secondary_w, sz.wt.day_fs, 0.0, faces, mm), m);
        let desc_lines = wrap_count(&desc_t, t3, &mut |s, mm| run_w(s, faces.stack_sans, sz.wt.secondary_w, sz.wt.desc_fs, 0.0, faces, mm), m);
        let dd_h = dd_lines as f64 * dd_lb;
        let desc_h = (desc_lines as f64 * desc_lb).min(desc_max_h);
        let content = dd_h.max(ic_h).max(desc_h).max(temp_lb);
        let rh = sz.row_pad_v + content + sz.row_pad_v + 1.0;
        let cy = |h: f64| y + sz.row_pad_v + lu((content - h) / 2.0);
        let dd_x = sz.row_pad_x;
        let ic_x = dd_x + sz.day_col + gap;
        let desc_x = ic_x + sz.icon_col + gap;
        let temps_x = desc_x + t3 + gap;
        let mut kids = Vec::new();
        kids.push(("dd".into(), Rect { x: dd_x, y: cy(dd_h), w: sz.day_col, h: dd_h }));
        kids.push(("ic".into(), Rect { x: ic_x, y: cy(ic_h), w: ic_h, h: ic_h })); // svg renders at 1.18em, not the 40 px column
        kids.push(("desc".into(), Rect { x: desc_x, y: cy(desc_h), w: t3, h: desc_h }));
        kids.push(("temps".into(), Rect { x: temps_x, y: cy(temp_lb), w: t4, h: temp_lb }));
        kids.push(("hi".into(), Rect { x: temps_x, y: cy(temp_lb), w: hi_w, h: temp_lb }));
        kids.push(("lo".into(), Rect { x: temps_x + hi_w + lo_margin, y: cy(temp_lb), w: lo_w, h: temp_lb }));
        out.push(Wx14Row { rect: Rect { x: 0.0, y, w: sz.sw, h: rh }, kids });
        y += rh;
    }
    out
}
