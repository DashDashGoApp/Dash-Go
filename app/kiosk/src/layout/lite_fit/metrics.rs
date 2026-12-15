//! `metrics` — 1:1 port of the Lite message-fit algorithm, `app/ui/js/messages-lite-fit.js:117-218`
//! (`complimentLiteWidth/TokenChunks/LineCount`, `complimentLiteReadingFloors/VisualCaps/
//! MetricsForLines/LargestForLines/complimentLiteFit`), plus the readable-fit tables/derivations it
//! reads from `messages-fit.js` (`COMP_FIT` :5, `COMP_READABLE` :9-14, `complimentReadableTier` :70,
//! `complimentReadableThreshold` :76, `complimentTypographyMultiplier` :66, `complimentRendered-
//! LineHeight/FitLineHeight/VerticalFitReserve` :80-92, `complimentCleanText` :37, and
//! `complimentDisplayText` from messages-layout.js:5).
//!
//! The web width source (`ctx.measureText`, messages-lite-fit.js:120) is replaced by T2
//! `Replay::measure` (plan T2c) — the +3%/+4.5% bias rules at :126 are ported unchanged. The
//! recorder (`tools/recorder/record_lite.mjs`) runs the *real* JS with `measureText` stubbed to the
//! `width_oracle` binary (same T2 widths), so `fixtures/layout/lite_fit.json` pins the ALGORITHM;
//! `tests/layout_lite_fit.rs` replays it exactly (integers/bools equal, floats bit-equal) and
//! re-asserts the width seam itself against the fixture's `widthProbe` (recorded f32 bits).
use serde_json::Value;

use crate::layout::tier::js_round;

/// `COMP_FIT` (messages-fit.js:5). maxVisualSize/minVisualSize belong to the full (non-lite) path
/// and are intentionally not ported here; the lite path only reads hardFloor/maxLines/maxTargetLines.
pub const HARD_FLOOR: f64 = 16.0;
pub const MAX_LINES: i64 = 4;
pub const MAX_TARGET_LINES: i64 = 3;

/// `COMP_READABLE` tier table (messages-fit.js:9-14): preferred [1,2,3]-line floors, the non-
/// priority drop threshold, and the priority fourth-line floor.
const READABLE: [(&str, [f64; 3], f64, f64); 5] = [
    ("xl", [64.0, 46.0, 36.0], 36.0, 30.0),
    ("base", [48.0, 36.0, 28.0], 28.0, 24.0),
    ("compact", [40.0, 30.0, 22.0], 22.0, 20.0),
    ("dense", [34.0, 26.0, 20.0], 20.0, 18.0),
    ("min", [30.0, 22.0, 18.0], 18.0, 16.0),
];

/// The `{tier:base}` visual-cap table (messages-lite-fit.js:166), with the JS `||72` fallback.
pub(crate) fn caps_base(tier: &str) -> f64 {
    match tier {
        "xl" => 92.0,
        "base" => 72.0,
        "compact" => 58.0,
        "dense" => 48.0,
        "min" => 40.0,
        _ => 72.0,
    }
}

/// A recorded geometry snapshot — the seam inputs `complimentLiteReadGeometry`
/// (messages-lite-fit.js:23-41) builds from computed styles/box sizes, as the recorder passes them.
#[derive(Clone, Debug)]
pub struct LiteMetrics {
    pub tier: String,
    pub outer_width: f64,
    pub outer_height: f64,
    pub content_width: f64,
    pub content_height: f64,
    pub el_pad_v: f64,
    pub el_pad_h: f64,
    /// CSS font-family string; its first family picks the face through `render::measure`'s stack
    /// resolution (identical parse to the oracle — both hand the string to `Replay::measure`).
    pub family: String,
    pub weight: String,
    pub style: String,
    pub letter_spacing: f64,
    pub fonts_ready: bool,
    /// `metrics.layoutLines` set only by `complimentLiteMetricsForLines`; inert for measurement.
    pub layout_lines: Option<i64>,
}

impl LiteMetrics {
    /// Build from a recorder fixture input (`m`/`mPortrait` objects; both are validated records).
    pub fn from_value(v: &Value) -> LiteMetrics {
        let num = |k: &str| v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0);
        let str_ = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        LiteMetrics {
            tier: str_("tier"),
            outer_width: num("outerWidth"),
            outer_height: num("outerHeight"),
            content_width: num("contentWidth"),
            content_height: num("contentHeight"),
            el_pad_v: num("elPadV"),
            el_pad_h: num("elPadH"),
            family: str_("fontFamily"),
            weight: str_("fontWeight"),
            style: str_("fontStyle"),
            letter_spacing: num("letterSpacing"),
            fonts_ready: v
                .get("fontsReady")
                .and_then(|x| x.as_bool())
                .unwrap_or(true),
            layout_lines: None,
        }
    }
}

/// `complimentLiteFont` (messages-lite-fit.js:117) — the canvas font shorthand the web path sets
/// before measuring; the oracle seam ignores the string (widths key on the stack) but the port
/// builds it for exactness, and the recorder's stub parses the px out of it.
pub fn lite_font(m: &LiteMetrics, size: f64) -> String {
    let size = js_max(1.0, js_round(size));
    format!(
        "{} {} {}px {}",
        js_str(&m.style, "normal"),
        js_str(&m.weight, "800"),
        size,
        js_str(&m.family, "sans-serif")
    )
}

/// JS `String(x)||fallback` for the string fields the JS defaults (`||"normal"` etc.).
pub(crate) fn js_str<'a>(s: &'a str, fallback: &'static str) -> &'a str {
    if s.is_empty() { fallback } else { s }
}

/// JS `Math.max` over 2..4 args with NaN propagation (unlike f64::max).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a > b {
        a
    } else {
        b
    }
}
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a < b {
        a
    } else {
        b
    }
}
/// JS `Math.floor` as a number (`Math.trunc` == floor for the non-negative values floored here).
pub(crate) fn js_floor(x: f64) -> f64 {
    x.floor()
}
/// `Number(lines)||1` on already-numeric lines (messages-fit.js:85), then clamp to maxLines.
pub(crate) fn clamp_lines(lines: f64) -> i64 {
    let n = if lines == 0.0 || lines.is_nan() {
        1.0
    } else {
        lines
    };
    js_min(js_max(1.0, n), MAX_LINES as f64) as i64
}

/// `complimentCleanText` (messages-fit.js:37): trim, then collapse every whitespace run to one space.
pub fn clean_text(text: &str) -> String {
    let collapsed: String = {
        let mut out = String::with_capacity(text.len());
        let mut ws = false;
        for c in text.chars() {
            if is_ws(c) {
                ws = true;
                continue;
            }
            if ws && !out.is_empty() {
                out.push(' ');
            }
            ws = false;
            out.push(c);
        }
        out
    };
    collapsed
}

/// JS `\s` (WhiteSpace + LineTerminator): Zs/Zl/Zp, plus TAB/LF/VT/FF/CR/BOM and the narrow/no-
/// break/NbSP/Mongolian vowel spaces JS treats as whitespace but Unicode `White_Space` excludes.
pub(crate) fn is_ws(c: char) -> bool {
    if matches!(
        c,
        '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | '\u{FEFF}' | ' ' | '\u{00A0}'
    ) {
        return true;
    }
    matches!(u32::from(c), 0x1680 | 0x2028 | 0x2029 | 0x202F | 0x205F)
        || matches!(u32::from(c), 0x2000..=0x200A | 0x3000)
}

/// `complimentDisplayText` (messages-layout.js:5): drop CR, clean each line, drop empty lines,
/// rejoin; if nothing survives, the cleaned raw text.
pub fn display_text(text: &str) -> String {
    let lines: Vec<String> = text
        .replace('\r', "")
        .split('\n')
        .map(clean_text)
        .filter(|l| !l.is_empty())
        .collect();
    let joined = lines.join("\n");
    if !joined.is_empty() {
        joined
    } else {
        clean_text(text)
    }
}

/// `complimentTypographyMultiplier` (messages-fit.js:66-69). `SETTINGS.messageTextSize` is the
/// recorder-seamed bucket (settings-runtime.js:159-162 ladder); `CONFIG.messageTypographyMultiplier`
/// is undefined on the dashboard defaults → `Number(undefined)||1` = 1, which floors the whole
/// expression at 1 (the ladder's sub-1 buckets are inert on this path — ported as-is).
pub fn typography_multiplier(settings_message_text_size: f64) -> f64 {
    let bucket = match js_floor(settings_message_text_size) as i64 {
        -2 => 0.84,
        -1 => 0.92,
        0 => 1.0,
        1 => 1.08,
        2 => 1.16,
        _ => 1.0,
    };
    let user = if settings_message_text_size.is_nan() {
        1.0
    } else {
        bucket
    };
    let v = js_max(user, 1.0); // `Math.max(user, Number(CONFIG.messageTypographyMultiplier)||1)`
    js_min(1.45, js_max(0.55, v))
}

/// `complimentReadableTier` (messages-fit.js:70-73): the COMP_READABLE row for `metrics.tier`,
/// falling back to the `base` row (the `||` after a missing key, before the dataset fallback the
/// metrics seam already resolved).
pub(crate) fn readable_row(tier: &str) -> (&'static [f64; 3], f64, f64) {
    match READABLE.iter().find(|(k, ..)| *k == tier) {
        Some((_, f, d, p)) => (f, *d, *p),
        None => {
            let (_, f, d, p) = &READABLE[1];
            (f, *d, *p)
        }
    }
}

/// `complimentReadableThreshold` (messages-fit.js:76-79): the drop/priority threshold, raised by
/// the multiplier when above 1 but never lowered below the table value.
pub fn readable_threshold(tier: &str, kind: &str, multiplier: f64) -> f64 {
    let (_, drop, priority) = readable_row(tier);
    let base = if kind == "priority" { priority } else { drop };
    js_max(
        base,
        js_round(base * (if multiplier > 1.0 { multiplier } else { 1.0 })),
    )
}

/// `complimentLiteReadingFloors` (messages-lite-fit.js:159-164).
pub fn reading_floors(tier: &str, multiplier: f64) -> [f64; 3] {
    let (floors, _, _) = readable_row(tier);
    let m = if multiplier > 1.0 { multiplier } else { 1.0 };
    std::array::from_fn(|i| js_max(HARD_FLOOR, js_round(floors[i] * m)))
}

/// `complimentFitLineHeight` (messages-fit.js:81; the rendered 1.03/1.08 variant belongs to the
/// apply/verify path, not the fit search, so it is deliberately not ported here).
pub fn fit_line_height(lines: f64) -> f64 {
    if !(lines > 1.0) { 1.06 } else { 1.13 }
}

/// `complimentVerticalFitReserve` (messages-fit.js:82-92).
pub fn vertical_fit_reserve(size: f64, lines: f64, lite: bool) -> f64 {
    let count = clamp_lines(lines);
    let px = if size.is_nan() {
        0.0
    } else {
        js_max(1.0, size)
    }; // `Math.max(1, Number(size)||0)`
    let base = match count {
        1 => 5.0,
        2 => 8.0,
        3 => 11.0,
        _ => 13.0,
    };
    let scale = js_min(3.0, js_max(0.0, ((px / 40.0).ceil() as i64 - 1) as f64));
    base + scale + if lite && px >= 28.0 { 2.0 } else { 0.0 }
}

/// `complimentLiteVisualCaps` (messages-lite-fit.js:165-173): per-line cap from the tier base ×
/// the ladder values (base, .84, .70, .58), height-divided OUTSIDE the 18px floor clamp.
pub fn visual_caps(m: &LiteMetrics, multiplier: f64) -> [f64; 4] {
    let base = caps_base(&m.tier);
    let ladder = [1.0, 0.84, 0.70, 0.58];
    std::array::from_fn(|i| {
        let lines = (i + 1) as f64;
        let value = base * ladder[i];
        let ratio = fit_line_height(lines);
        let reserve = vertical_fit_reserve(value * multiplier, lines, true);
        js_max(
            HARD_FLOOR,
            js_floor(js_min(
                value * multiplier,
                js_max(18.0, m.content_height - reserve) / (lines * ratio),
            )),
        )
    })
}

/// `complimentLiteMetricsForLines` (messages-lite-fit.js:174-180).
pub fn metrics_for_lines(m: &LiteMetrics, lines: i64) -> LiteMetrics {
    if lines <= 1 {
        return m.clone();
    }
    let outer = js_max(m.outer_height, m.content_height + m.el_pad_v);
    let compact_pad = js_min(js_max(0.0, m.el_pad_v), 12.0);
    if outer == 0.0 || !(compact_pad < m.el_pad_v) {
        return m.clone();
    }
    LiteMetrics {
        el_pad_v: compact_pad,
        content_height: js_max(18.0, outer - compact_pad),
        layout_lines: Some(lines),
        ..m.clone()
    }
}