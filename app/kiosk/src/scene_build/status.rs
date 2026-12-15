//! T7 — the two STATUS SCENES the launcher shows outside the dashboard: the boot splash
//! (`app/ui/time-sync.html`, painted by `app/kiosk.sh:204` while the clock is unverified) and the
//! safe-mode page (`app/ui/safe-mode.html`, painted at `:228` for the recovery cooldown).
//!
//! Both pages are one `<main><section>` of centred text on the same flat `#151a1d` page; there is
//! no shared stylesheet to resolve, so every value here comes from the page's own inline `<style>`
//! block (cited per constant). The painted strings are the pages' text VERBATIM — `…` is U+2026 in
//! the splash's heading, and the safe-mode footer keeps its full sentence — so a screenshot of the
//! native scene and of the retired page read the same.
//!
//! Layout model (CSS box model, reduced): the section is a block container inside a centred flex
//! `main`; its width is `min(max-content, available)`, which is what makes a long `{{REASON}}`
//! wrap instead of clip. Sibling vertical margins COLLAPSE (max of the two), and the whole section
//! is centred vertically, so the block sits on the optical centre at both committed viewports.
use crate::render::{Replay, Scene};
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::paint::paint_run_style;
use super::Builder;

// ---- strings, copied from the pages ----------------------------------------------------------

/// `time-sync.html` `<h1>` (the ellipsis is the single character U+2026, as in the file).
pub const SPLASH_TITLE: &str = "Syncing device time…";
/// `time-sync.html` `<p>`.
pub const SPLASH_LINE: &str = "Dash-Go will continue shortly.";
/// `safe-mode.html` `<h1>`.
pub const SAFE_TITLE: &str = "Dashboard is recovering";
/// `safe-mode.html` `<p class="small">`, with `{{HOST}}` substituted. This is the page's own
/// cooldown notice: the launcher holds the page until `retry_after`, then attempts one clean start.
pub fn safe_footer(host: &str) -> String {
    format!("Device: {host}. A clean restart will be attempted automatically.")
}
/// Prefix of the countdown line painted when the caller knows how long the cooldown still runs.
/// NOT in the page (the template carries no `{{RETRY_AFTER}}`); `app/kiosk.sh:228` knows the value
/// and logs it, so the native scene can show it. Disabled (`retry_in == 0`) it never paints.
pub const SAFE_RETRY_PREFIX: &str = "Retrying in ";
/// The safe-mode reason is truncated to 220 characters by the launcher before it reaches the page
/// (`app/bin/dashboard-resilience-lib.sh:127`, `reason[:220]`).
pub const SAFE_REASON_MAX: usize = 220;

// ---- page CSS (`html,body` + `main` + `h1` + `p` in both files) -------------------------------

pub const PAGE_BG: &str = "#151a1d";
pub const PAGE_FG: &str = "#eef3f5";
/// `font-family:sans-serif` — `render/fontreg.rs:33` resolves `sans-serif` to DejaVu Sans.
const FAMILY: &str = "sans-serif";
/// `main{padding:8vw}` on the safe-mode page only (the splash has no padding).
const MAIN_PAD_VW: f64 = 0.08;
/// `h1{font-size:clamp(26px,4vw,52px)}`.
const H1_PX: (f64, f64, f64) = (26.0, 0.04, 52.0);
/// `p{font-size:clamp(16px,2vw,25px)}`.
const P_PX: (f64, f64, f64) = (16.0, 0.02, 25.0);
/// `.small{font-size:clamp(13px,1.5vw,18px)}`.
const SMALL_PX: (f64, f64, f64) = (13.0, 0.015, 18.0);
/// `h1{margin:0 0 .4em}` (splash) / `margin:0 0 .45em` (safe-mode).
const H1_MB: (f64, f64) = (0.4, 0.45);
/// `p{margin:.4em 0}` (safe-mode); the splash's `p{margin:0}`.
const P_M: f64 = 0.4;
/// `.small{margin-top:2em}`.
const SMALL_MT: f64 = 2.0;
/// `p{opacity:.78}` (splash) / `.8` (safe-mode); `.small{opacity:.62}`.
const P_OP: (f64, f64) = (0.78, 0.8);
const SMALL_OP: f64 = 0.62;

/// `clamp(min, <frac>vw, max)` against the viewport width in CSS px.
fn clamped(vw: f64, spec: (f64, f64, f64)) -> f64 {
    (vw * spec.1).clamp(spec.0, spec.2)
}

fn text_style(px: f64, op: f64) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: "p".to_string(),
        classes: Vec::new(),
        background_color: "rgba(0, 0, 0, 0)".into(),
        background_image: String::new(),
        color: PAGE_FG.into(),
        opacity: op,
        border_width: [0.0; 4],
        border_style: std::array::from_fn(|_| "none".into()),
        border_color: std::array::from_fn(|_| "rgb(0, 0, 0)".to_string()),
        border_radius: [0.0; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: FontStyle {
            family: FAMILY.into(),
            size: px,
            weight: "400".into(),
            style: "normal".into(),
            letter_spacing: 0.0,
            line_height: "normal".into(),
            text_transform: "none".into(),
            text_align: "center".into(),
            white_space: "normal".into(),
            text_overflow: "clip".into(),
        },
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// One stacked block of the section: its wrapped lines, the style they paint with, the line height
/// (`line-height:normal` — the face's ascent+descent, DejaVu Sans has no line gap) and the CSS
/// vertical margins in px.
struct Block {
    key: String,
    lines: Vec<String>,
    st: PaintStyle,
    lh: f64,
    mt: f64,
    mb: f64,
}

impl Block {
    fn new(key: &str, text: &str, px: f64, op: f64, mt: f64, mb: f64, avail: f64, rp: &mut Replay) -> Block {
        Block::from_lines(key, wrap(text, avail, px, rp), px, op, mt, mb, rp)
    }

    fn from_lines(key: &str, lines: Vec<String>, px: f64, op: f64, mt: f64, mb: f64, rp: &mut Replay) -> Block {
        let m = rp.measure_cached("Ag", FAMILY, 400, px as f32, 0.0);
        Block { key: key.to_string(), lines, st: text_style(px, op), lh: (m.ascent + m.descent) as f64, mt, mb }
    }
}

/// Width of one run in CSS px.
fn width_of(s: &str, px: f64, rp: &mut Replay) -> f64 {
    rp.measure_cached(s, FAMILY, 400, px as f32, 0.0).width as f64
}

/// Greedy word wrap at `avail`, then a hard character split for any single token still wider than
/// the line (an unbroken reason must not run off the panel — the page would break it too, because
/// `overflow-wrap` defaults to `normal` only for words, and WebKit still clips at the section edge).
fn wrap(text: &str, avail: f64, px: f64, rp: &mut Replay) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for wd in text.split_whitespace() {
        let cand = if cur.is_empty() { wd.to_string() } else { format!("{cur} {wd}") };
        if cur.is_empty() || width_of(&cand, px, rp) <= avail {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = wd.to_string();
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out.into_iter().flat_map(|l| split_long(l, avail, px, rp)).collect()
}

/// Break one line that is still too wide into chunks that fit (at least one character each).
fn split_long(line: String, avail: f64, px: f64, rp: &mut Replay) -> Vec<String> {
    if width_of(&line, px, rp) <= avail {
        return vec![line];
    }
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let mut end = start + 1;
        while end < chars.len() {
            let cand: String = chars[start..=end].iter().collect();
            if width_of(&cand, px, rp) > avail {
                break;
            }
            end += 1;
        }
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}

/// Paint the centred section: blocks stacked in order, sibling margins collapsed (`max`), the whole
/// stack centred vertically in `vh`, every line centred horizontally in `vw`.
fn paint_page(vw: f64, vh: f64, blocks: &[Block], pad: f64, rp: &mut Replay) -> Scene {
    let mut b = Builder::new(vw, vh);
    let avail = (vw - 2.0 * pad).max(1.0);
    let mut total = 0.0;
    for (i, blk) in blocks.iter().enumerate() {
        let h = blk.lines.len() as f64 * blk.lh;
        if i > 0 && !blk.lines.is_empty() {
            total += blocks[i - 1].mb.max(blk.mt);
        }
        total += h;
    }
    let mut y = ((vh - total) / 2.0).max(0.0);
    for (i, blk) in blocks.iter().enumerate() {
        if i > 0 && !blk.lines.is_empty() {
            y += blocks[i - 1].mb.max(blk.mt);
        }
        for (j, line) in blk.lines.iter().enumerate() {
            let w = width_of(line, blk.st.font.size, rp).min(avail);
            // `text-align:center` inside the centred section: the line's own centre is the page's.
            let x = ((vw - w) / 2.0).max(pad);
            let key = format!("{}>{j}", blk.key);
            paint_run_style(&mut b, &blk.st, &key, [x, y, w.max(1.0), blk.lh], blk.lh, line, rp);
            y += blk.lh;
        }
    }
    b.finish(PAGE_BG)
}

/// The boot splash: `h1` + one `p`, both centred, no padding, `p{margin:0}`.
pub fn build_splash(vw: f64, vh: f64, rp: &mut Replay) -> Scene {
    let (h1, p) = (clamped(vw, H1_PX), clamped(vw, P_PX));
    let blocks = [
        Block::new("main>section>h1", SPLASH_TITLE, h1, 1.0, 0.0, H1_MB.0 * h1, vw, rp),
        Block::new("main>section>p", SPLASH_LINE, p, P_OP.0, 0.0, 0.0, vw, rp),
    ];
    paint_page(vw, vh, &blocks, 0.0, rp)
}

/// What the launcher knows when it shows the safe-mode page (`app/kiosk.sh:224-234`).
pub struct SafeMode<'a> {
    /// `dashgo-kiosk --version`-style build string; painted as a `.small` footer line when non-empty.
    pub version: &'a str,
    /// The recovery reason (`{{REASON}}`), shown as the page's main paragraph.
    pub error: &'a str,
    /// Seconds left in the cooldown (`retry_after - now`); `0` paints no countdown.
    pub retry_in: u64,
    /// `{{HOST}}` — the launcher passes `hostname`.
    pub host: &'a str,
}

/// The safe-mode page: `h1`, the reason (wrapped, not clipped), and the `.small` footer lines
/// (host/restart notice, countdown, build). `main{padding:8vw}` caps the section at `vw - 16vw`.
pub fn build_safe_mode(vw: f64, vh: f64, m: &SafeMode, rp: &mut Replay) -> Scene {
    let (h1, p, sm) = (clamped(vw, H1_PX), clamped(vw, P_PX), clamped(vw, SMALL_PX));
    let avail = (vw - 2.0 * MAIN_PAD_VW * vw).max(1.0);
    let reason: String = m.error.chars().take(SAFE_REASON_MAX).collect();
    let mut small = safe_footer(m.host);
    if m.retry_in > 0 {
        small.push_str(&format!("\n{SAFE_RETRY_PREFIX}{}s.", m.retry_in));
    }
    if !m.version.is_empty() {
        small.push_str(&format!("\nDash-Go {}", m.version));
    }
    // The `.small` block is one run per line so the page's `p.small` stays a single footer.
    let footer_lines: Vec<String> =
        small.lines().flat_map(|l| wrap(l, avail, sm, rp)).collect();
    let footer = Block::from_lines("main>section>p.small", footer_lines, sm, SMALL_OP, SMALL_MT * sm, 0.0, rp);
    let blocks = [
        Block::new("main>section>h1", SAFE_TITLE, h1, 1.0, 0.0, H1_MB.1 * h1, avail, rp),
        Block::new("main>section>p", &reason, p, P_OP.1, P_M * p, P_M * p, avail, rp),
        footer,
    ];
    paint_page(vw, vh, &blocks, MAIN_PAD_VW * vw, rp)
}
