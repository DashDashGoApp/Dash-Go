//! `#stale` (the "Check soon" health pill) and the `#sun > .suntimes` column — pure box/text
//! geometry, no paint. `scene_build::chrome` calls these with the measured `#compliment` lane.
//!
//! CSS (frozen 1.5.26, `sidebar-weather-messages.css:100-176`):
//! * `#sun{font-size:22px;display:flex;align-items:center;gap:14px}`; `.suntimes{display:flex;
//!   flex-direction:column;gap:3px;line-height:1.2}` -> each span's line box is `floor(22*1.2)=26`
//!   px and the pitch is `26+3=29`. The spans inherit `nowrap` and the mono stack, 400 weight,
//!   colour `var(--dim)`.
//! * `#stale{margin-left:auto;font:14px mono;line-height:1.25;color:var(--sun);
//!   max-width:min(38ch,32vw);text-align:right;white-space:normal;word-break:break-word;
//!   overflow-wrap:anywhere}` + `.show{display:inline-flex;align-items:center;
//!   justify-content:flex-end}`. `margin-left:auto` in the footer's flex row pins it to the lane's
//!   RIGHT content edge; `align-items:center` of `#compliment` centres it vertically.
//!
//! `ch` is the advance of `0` at the used size (DM Mono: 0.6 em -> 8.4 px at 14 px, so 38ch =
//! 319.2). Painted runs re-anchor on WebKit's HINTED whole-px advances (8 px at this size), which
//! is why line widths are `round(advance) * chars`, not the shaped sum.

use crate::scene_build::Rect;

/// `.suntimes` line box: `22 * 1.2` — the flex column resolves the UNROUNDED 26.4 px (floored only
/// where WebKit paints a line, which is why the captured glyph tops sit 1.3 px inside it), so the
/// column's own height and centring are fractional.
pub const SUN_LINE_H: f64 = 26.4;
/// `.suntimes` `gap:3px` (between the two line boxes).
pub const SUN_GAP: f64 = 3.0;
/// `#sun`'s `gap:14px` between the `.moon` slot and `.suntimes` (`:105`).
pub const SUN_FLEX_GAP: f64 = 14.0;
/// `#stale` line box: `floor(14 * 1.25)`.
pub const PILL_LINE_H: f64 = 17.0;
/// `#stale` used size / per-`0` advance (`ch`).
pub const PILL_FS: f64 = 14.0;
/// `#stale{font-size:13px}` under `[data-fit="dense"]`/`[data-fit="min"]` (`responsive.css:187,194`).
pub const PILL_FS_SMALL: f64 = 13.0;
pub const PILL_CH: f64 = 8.4;
/// `round(advance("0"))` at 14 px — the hinted whole-px advance a painted mono run is spaced by.
pub const PILL_ADV: f64 = 8.0;
/// `#stale{letter-spacing:.02em}` at 14 px — added after EVERY character (`push_text` re-anchors
/// the pen step at `round(adv - ls) + ls`).
pub const PILL_LS: f64 = 0.28;
/// `#compliment`'s horizontal padding (`sidebar-weather-messages.css:88`): the pill's right edge.
pub const LANE_PAD_X: f64 = 36.0;

/// `.suntimes`' border box inside `#sun`'s flex box (`sun` = the `.moon`/`#sun` square, 84 px):
/// the two line boxes plus the gap, centred by `align-items:center` (fractional centres kept —
/// `#sun`'s own 0.5 px centring remainder is in `chrome::sun_box`).
pub fn suntimes_box(sun: Rect) -> [f64; 4] {
    let h = 2.0 * SUN_LINE_H + SUN_GAP;
    // `#sun` is a flex row: `.suntimes` starts AFTER the 84 px `.moon` slot plus the 14 px gap.
    [sun[0] + sun[2] + SUN_FLEX_GAP, sun[1] + (sun[3] - h) / 2.0, sun[2], h]
}

/// `min(38ch, 32vw)` in CSS px (both factors unrounded, as the browser resolves them).
pub fn pill_max_w(vw: f64) -> f64 {
    (38.0 * PILL_CH).min(0.32 * vw)
}

/// Greedy wrap of the pill text at `max_w`, breaking words on U+0020 and breaking a single word
/// that overflows (`word-break:break-word` + `overflow-wrap:anywhere`). Widths use the shaped
/// advance (`ch`), which is what the line breaker measures against.
pub fn pill_lines(text: &str, max_w: f64) -> Vec<String> {
    pill_lines_at(text, max_w, PILL_CH)
}

/// `pill_lines` at an arbitrary per-`0` advance (the 13 px tier is 7.8, not 8.4).
pub fn pill_lines_at(text: &str, max_w: f64, ch: f64) -> Vec<String> {
    let fits = |s: &str| (s.chars().count() as f64) * ch <= max_w + 1e-9;
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if fits(&cand) || cur.is_empty() && fits(word) {
            cur = cand;
            continue;
        }
        if !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
        }
        // The word alone may still overflow: hard-break at the character limit.
        let mut rest = word.to_string();
        while !fits(&rest) {
            let n = (max_w / ch).floor().max(1.0) as usize;
            let cut: String = rest.chars().take(n).collect();
            lines.push(cut);
            rest = rest.chars().skip(n).collect();
        }
        cur = rest;
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

/// `#stale`'s used size: `responsive.css:187,194` re-declares `#stale{font-size:13px}` under
/// `:root[data-fit="dense"]` and `[data-fit="min"]`, so the pill is 13 px on the two compact tiers and
/// 14 px above them (`sidebar-weather-messages.css:167`).
pub fn pill_fs(tier: &str) -> f64 {
    if tier == "dense" || tier == "min" { PILL_FS_SMALL } else { PILL_FS }
}

/// `ch` for a used size: mono `0` = `0.6em` (`DM Mono`, 8.4 px at 14, 7.8 at 13).
pub fn pill_ch(fs: f64) -> f64 { 0.6 * fs }

/// `min(38ch, 32vw)` on the ELEMENT's border box (`box-sizing:border-box`).
pub fn pill_max_w_at(vw: f64, fs: f64) -> f64 {
    (38.0 * pill_ch(fs)).min(0.32 * vw)
}

/// `#stale.show`'s painted box (`control-theme-actions-lite.css:51`, the later rule that wins):
/// `box-sizing:border-box; min-width:44px; min-height:44px; border:1px solid rgba(255,213,138,.35);
/// border-radius:12px; background:rgba(255,213,138,.08); padding:5px 10px; color:#ffd58a`. It beats
/// the earlier `#stale.show{display:inline-flex}` on colour/border/background and is the reason the
/// pill is a 44 px-tall bordered chip, not a bare text run.
pub const PILL_BORDER: f64 = 1.0;
pub const PILL_PAD_Y: f64 = 5.0;
pub const PILL_PAD_X: f64 = 10.0;
pub const PILL_MIN_W: f64 = 44.0;
pub const PILL_MIN_H: f64 = 44.0;
pub const PILL_RADIUS: f64 = 12.0;
pub const PILL_BG: &str = "rgba(255, 213, 138, 0.08)";
pub const PILL_BORDER_COLOR: &str = "rgba(255, 213, 138, 0.35)";
pub const PILL_COLOR: &str = "rgb(255, 213, 88)";

/// The pill's whole painted geometry at a used size: `(border box, [(text, [x, top, w, lh])])`.
/// `#stale` is `margin-left:auto` in the lane's flex row, so the BOX's right edge is the lane's right
/// content edge; the text is right-aligned inside the box's 10 px padding + 1 px border; the 17 px
/// line boxes (16 at 13 px) are centred in the box's content area.
pub fn pill_layout(lane: Rect, vw: f64, text: &str, fs: f64) -> ([f64; 4], Vec<(String, [f64; 4])>) {
    let line_h = (fs * 1.25).floor();
    let inner_max = (pill_max_w_at(vw, fs) - 2.0 * (PILL_BORDER + PILL_PAD_X)).max(pill_ch(fs));
    let lines = pill_lines_at(text, inner_max, pill_ch(fs));
    let content_h = lines.len() as f64 * line_h;
    let box_w = (lines.iter().map(|l| l.chars().count() as f64 * pill_ch(fs)).fold(0.0_f64, f64::max)
        + 2.0 * (PILL_BORDER + PILL_PAD_X)).max(PILL_MIN_W);
    let box_h = (content_h + 2.0 * (PILL_BORDER + PILL_PAD_Y)).max(PILL_MIN_H);
    let right = lane[0] + lane[2] - LANE_PAD_X;
    let top = lane[1] + (lane[3] - box_h) / 2.0;
    let inner_top = top + PILL_BORDER + PILL_PAD_Y;
    let inner_h = box_h - 2.0 * (PILL_BORDER + PILL_PAD_Y);
    let text_right = right - PILL_BORDER - PILL_PAD_X;
    let adv = pill_ch(fs).round() + 0.02 * fs;
    let runs = lines
        .into_iter()
        .enumerate()
        .map(|(i, t)| {
            let w = t.chars().count() as f64 * adv;
            (t, [text_right - w, inner_top + (inner_h - content_h) / 2.0 + i as f64 * line_h, w, line_h])
        })
        .collect();
    ([right - box_w, top, box_w, box_h], runs)
}

/// The pill's painted line boxes (`pill_layout`'s runs alone), at the 14 px size.
pub fn pill_boxes(lane: Rect, vw: f64, text: &str) -> Vec<(String, [f64; 4])> {
    pill_layout(lane, vw, text, PILL_FS).1
}
