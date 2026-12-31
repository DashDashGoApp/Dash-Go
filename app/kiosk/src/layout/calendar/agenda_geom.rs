//! `agenda_geom` — box geometry for the agenda list. 1.5.26's cascade is the reference: the
//! selectors in `sidebar-weather-messages.css` (15-30) and `responsive.css` (165-168) are equal
//! specificity, and 1.5.26 loaded sidebar-weather-messages LAST — so its STATIC values (pad
//! 10/20/9, row gap 12, row margin 7, time column 82 px, 18/16 px time sizes, a WRAPPING `.lbl`)
//! won at every tier and `responsive.css`'s per-tier tokens were dead. That was the defect
//! (`Dash-Go 2.0.0` quirks Q16/Q17/Q18, owner-approved fix D52): the native model now applies
//! the per-tier agenda spacing, keeps the day label on one line and pins the time column.
//!
//! Consumes the [`super::agenda::render_agenda`] content tree (C6b) and emits LayoutUnit-exact
//! border boxes for `#agendalist` children: `.agday` blocks, `.lbl`, `.agev` rows (flex row:
//! `.at` column + 2-line-clamped `.agtitle`), `.start`/`.end` (flex-column items STRETCHED to
//! the `.at` width), `.allday` (a `.at` too: same fixed column, smaller font) and
//! `.agev.empty`.
//!
//! Rules proven by the captured 1.5.26 render, then deliberately changed where D52 says so:
//! - Line boxes with `line-height:1.22` (`.agev`, inherited) floor to whole px: `floor(fs*1.22)`.
//! - `line-height:normal` (`.lbl`) = `round(asc)+round(desc)+round(gap)` of DM Mono @18 (FaceAt).
//! - Q16: `.agday`=per-tier `--dash-agenda-pad`; `.agev` gap `clamp(7px,1vw,12px)`, margin-top
//!   `clamp(5px,.7vh,7px)`; `.at` min-width per-tier `--dash-agenda-time-min` and its font
//!   `clamp(14px, --agenda-event-size * .95, 18px)` (`.end`/`.allday` `… * .82` clamped to 16).
//!   At the 1920x1080 base tier this resolves to the same numbers the dead static block used —
//!   the base tier's tokens ARE 10px 20px 9px / 82 px / 18 px / 16 px and 1vw/1vh clamp to 12/7.
//! - Q18: the `.at` column is FIXED at the 24-hour width, `max(--dash-agenda-time-min,
//!   5 mono digits)`, or at the widest 12-hour time when `clock24` is off. Either way it is one
//!   width for every row, so no row's own text shifts its title.
//! - Q17: `.lbl` is one line (`white-space:nowrap`); a label too long for the list ellipsizes.
//! - `.agtitle` is `flex:1; min-width:0` -> width = content − at_w − gap, height =
//!   `min(natural lines, -webkit-line-clamp:2) x line box` (C5d3a clamp rule, no padding here).
//! - Block flow: `.agday` = padT + lbl + sum(margin-top + row h) + padB + 1px border;
//!   `#agendalist` pads 4/0/8; row x = pad_x, content = sidebar − 2*pad_x.
use serde_json::Value;

use crate::render::fontpresets::preset_stacks;

use super::cal_wrap::MONO_VAR_STACK;
use super::cal_wrap::{self, Measure, Run};
use super::cal_wrap_cache::WrapCache;
use super::cal_wx_geom::FaceAt;

/// `--sidebarwidth: clamp(tier-min, var(--dash-sidebarwidth-preference)=380px, tier-max)`
/// (base.css:95; responsive.css tier blocks). Preference is the dev device setting (380).
pub fn sidebar_width(fit: &str, preference_px: f64) -> f64 {
    let (lo, hi): (f64, f64) = match fit {
        "xl" | "base" => (300.0, 520.0),
        "compact" => (280.0, 340.0),
        // dense and min share 240..260.
        _ => (240.0, 260.0),
    };
    lo.max(preference_px).min(hi)
}

/// `--agenda-event-size` resolved (responsive.css:27/56/74/105/136; `vw` truncates to LU).
/// The device `calendarTextSize` offset adds to `.agev`'s font-size (`+ var(--dash-calendar-event-size-offset)`).
pub fn agenda_event_size(fit: &str, viewport_w: f64, size_offset_px: f64) -> f64 {
    let base = match fit {
        "xl" => vw_clamp(viewport_w, 1.15, 20.0, 23.0),
        "compact" => 17.0,
        "dense" => 16.0,
        "min" => 15.0,
        _ => vw_clamp(viewport_w, 1.08, 19.0, 20.0),
    };
    base + size_offset_px
}

/// `clamp(lo, num*1vw, hi)` with the WebKit vw->LayoutUnit truncation (skill rule).
fn vw_clamp(viewport_w: f64, num: f64, lo: f64, hi: f64) -> f64 {
    let vw = ((viewport_w * num * 64.0) / 100.0).floor() / 64.0;
    lo.max(vw.min(hi))
}

/// `line-height:1.22` line box, floored to whole px (capture: 18px->21, 16px->19, 20px->24).
pub fn line122(fs: f64) -> f64 {
    (fs * 1.22).floor()
}

/// The winning agenda geometry: 1.5.26's dead-static values replaced by the per-tier tokens and
/// clamps `responsive.css:165-168` declares (Q16) plus the Q17/Q18 single-line label and fixed
/// time column.
#[derive(Clone, Copy, Debug)]
pub struct AgendaSizes {
    pub sidebar_w: f64,
    pub list_pad_t: f64,
    pub list_pad_b: f64,
    pub agday_pad_t: f64,
    pub agday_pad_x: f64,
    pub agday_pad_b: f64,
    pub agday_border_b: f64,
    pub row_margin_t: f64,
    pub row_gap: f64,
    pub at_min_w: f64,
    pub at_fs: f64,
    pub end_fs: f64,
    pub lbl_fs: f64,
    pub title_fs: f64,
    /// Which clock the fixed `.at` column is sized for.
    pub clock24: bool,
}

/// `--dash-agenda-pad` per tier (responsive.css:11 `10px 20px 9px` (:root, the base default),
/// :37 xl `12px 24px 11px`, :86 compact `8px 16px`, :117 dense `7px 13px`, :145 min `6px 12px`).
/// The two-value forms set both vertical sides.
fn agenda_pad(fit: &str) -> (f64, f64, f64) {
    match fit {
        "xl" => (12.0, 24.0, 11.0),
        "compact" => (8.0, 16.0, 8.0),
        "dense" => (7.0, 13.0, 7.0),
        "min" => (6.0, 12.0, 6.0),
        _ => (10.0, 20.0, 9.0), // base, and the `:root` default every other tier inherits
    }
}

/// `--dash-agenda-time-min` per tier (responsive.css:12 82px, :38 xl 92px, :87 compact 70px,
/// :118 dense 60px, :146-ish min 56px).
fn agenda_time_min(fit: &str) -> f64 {
    match fit {
        "xl" => 92.0,
        "compact" => 70.0,
        "dense" => 60.0,
        "min" => 56.0,
        _ => 82.0,
    }
}

/// A px length resolved from a viewport unit lands on WebKit's 1/64 LayoutUnit grid.
fn lu(v: f64) -> f64 {
    (v * 64.0).floor() / 64.0
}

/// `clamp(lo, unit, hi)` with the unit resolved to LayoutUnit first (CSS `clamp` of lengths).
fn lu_clamp(lo: f64, mid: f64, hi: f64) -> f64 {
    lo.max(lu(mid).min(hi))
}

/// Q16 — the `.agev .at` and `.end`/`.at.allday` font sizes for a tier/viewport pair:
/// `.agev .at{font-size:clamp(14px,calc(--agenda-event-size * .95),18px)}` and the `… * .82`
/// clamp to 16 px on the end/all-day runs (responsive.css:166-167). Both use the RAW
/// `--agenda-event-size` token: the device `calendarTextSize` offset is applied to `.agev` only.
pub fn time_fonts(fit: &str, viewport_w: f64) -> (f64, f64) {
    let ev = agenda_event_size(fit, viewport_w, 0.0);
    ((ev * 0.95).clamp(14.0, 18.0), (ev * 0.82).clamp(12.0, 16.0))
}

impl AgendaSizes {
    pub fn new(fit: &str, viewport_w: f64, viewport_h: f64, sidebar_pref: f64, size_offset_px: f64) -> Self {
        let (pad_t, pad_x, pad_b) = agenda_pad(fit);
        let (at_fs, end_fs) = time_fonts(fit, viewport_w);
        AgendaSizes {
            sidebar_w: sidebar_width(fit, sidebar_pref),
            list_pad_t: 4.0,
            list_pad_b: 8.0,
            agday_pad_t: pad_t,
            agday_pad_x: pad_x,
            agday_pad_b: pad_b,
            agday_border_b: 1.0,
            // `.agev{gap:clamp(7px,1vw,12px);margin-top:clamp(5px,.7vh,7px)}` (responsive.css:166).
            row_margin_t: lu_clamp(5.0, 0.7 * viewport_h / 100.0, 7.0),
            row_gap: lu_clamp(7.0, viewport_w / 100.0, 12.0),
            at_min_w: agenda_time_min(fit),
            at_fs,
            end_fs,
            lbl_fs: 18.0,
            title_fs: agenda_event_size(fit, viewport_w, size_offset_px),
            clock24: true,
        }
    }
    /// `.agday` content width = sidebar − 2*pad_x (`#agendalist` has 0 x-padding).
    pub fn content_w(&self) -> f64 {
        self.sidebar_w - 2.0 * self.agday_pad_x
    }
    pub fn with_clock24(mut self, clock24: bool) -> Self {
        self.clock24 = clock24;
        self
    }
    /// Q18: the `.at` column is FIXED — `max(--dash-agenda-time-min, the clock's widest time)` at
    /// the resolved `.at` size. It never follows the row's own text, so titles stay aligned; on the
    /// 12-hour clock it must hold "12:30 PM", which the 24-hour width would ellipsize to "12:30…".
    pub fn at_w(&self, measure: Measure) -> f64 {
        let widest = if self.clock24 { "88:88" } else { "88:88 PM" };
        self.at_min_w.max(cal_wrap::quantized_width(widest, MONO_VAR_STACK, 600, self.at_fs as f32, 0.0, measure))
    }
}


/// One emitted box. `slot` matches the capture dump key: `agday`, `lbl`, `agev`, `at`,
/// `at allday`, `start`, `end`, `agtitle`, `empty`.
#[derive(Clone, Debug, PartialEq)]
pub struct ABox {
    pub block: usize,
    pub row: i64,
    pub slot: &'static str,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// `agtitle` only: the lines the row height was counted from. The painter draws THESE; wrapping
    /// again at another width put a second line on top of the next row.
    pub lines: Vec<String>,
}

/// Faces the model needs: DM Mono at the fixed 18px `.lbl` size (`line-height:normal` box).
pub struct AgendaFaces {
    pub mono18: FaceAt,
}

/// Everything besides the content tree: sizes, the `.agtitle` font, faces.
pub struct GeomCtx<'a> {
    pub sizes: AgendaSizes,
    /// `--dash-calendar-event-font` (default preset `.sans`, same as the calendar chips).
    pub title_stack: &'a str,
    pub weight: u32,
    pub faces: &'a AgendaFaces,
}

impl Default for AgendaFaces {
    fn default() -> Self {
        unreachable!("faces come from the T2 Replay in the gate/test callers")
    }
}

/// The `.at` column width for a row. Q18: FIXED per clock (`AgendaSizes::at_w`) —
/// 1.5.26 let a 12-hour "12:30 PM" (8 mono glyphs) grow the column past 82 px and push that
/// row's title right; the row's own text no longer takes part in the decision at all (the
/// arguments stay for the callers/tests that classify a row).
pub fn at_width(row_kind: &str, start: &str, end: Option<&str>, all_day_label: Option<&str>, ctx: &GeomCtx, measure: Measure) -> f64 {
    let _ = (row_kind, start, end, all_day_label);
    ctx.sizes.at_w(measure)
}

/// Walk the `render_agenda` tree (C6b) and lay it out. All coordinates are relative to the
/// `#agendalist` border box, scroll position 0 (the capture contract).
pub fn agenda_boxes(tree: &Value, ctx: &GeomCtx, measure: Measure, cache: &mut WrapCache) -> Vec<ABox> {
    let s = &ctx.sizes;
    let mut boxes = Vec::new();
    let content_w = s.content_w();
    let mut y = s.list_pad_t;
    let days = tree.get("days").and_then(Value::as_array).cloned().unwrap_or_default();
    for (bi, blk) in days.iter().enumerate() {
        let block_y = y;
        let mut bh = s.agday_pad_t;
        boxes.push(ABox { block: bi, row: -1, slot: "agday", x: 0.0, y: block_y, w: s.sidebar_w, h: 0.0, lines: Vec::new() });
        let agday_idx = boxes.len() - 1;
        // .lbl block: one line (`white-space:nowrap` — Q17), `line-height:normal` box height.
        // A label too long for the list is ellipsized by the painter, never wrapped, so the
        // block flow below cannot depend on the label's text.
        let lbl_h = cal_wx_line_box_h(&ctx.faces.mono18);
        boxes.push(ABox { block: bi, row: -2, slot: "lbl", x: s.agday_pad_x, y: block_y + bh, w: content_w, h: lbl_h, lines: Vec::new() });
        bh += lbl_h;
        let mut ry = block_y + bh;
        let kids = blk.get("kids").and_then(Value::as_array).cloned().unwrap_or_default();
        let mut ri = -1isize;
        for kid in &kids {
            let cls = kid.get("cls").and_then(Value::as_str).unwrap_or("");
            if cls == "lbl" {
                continue; // the day label is already boxed above
            }
            bh += s.row_margin_t;
            ry += s.row_margin_t;
            if cls == "agev empty" {
                ri += 1;
                let h = line122(s.title_fs);
                boxes.push(ABox { block: bi, row: ri as i64, slot: "agev", x: s.agday_pad_x, y: ry, w: content_w, h, lines: Vec::new() });
                bh += h;
                ry += h;
                continue;
            }
            ri += 1;
            let mut at_node: Option<&Value> = None;
            let mut title_node: Option<&Value> = None;
            let row_kids = kid.get("kids").and_then(Value::as_array).cloned().unwrap_or_default();
            for k in &row_kids {
                let kc = k.get("cls").and_then(Value::as_str).unwrap_or("");
                if kc == "agtitle" {
                    title_node = Some(k);
                } else {
                    at_node = Some(k);
                }
            }
            let (kind, start, end, allday) = match at_node {
                Some(a) if a.get("kids").is_some() => {
                    let mut start = String::new();
                    let mut end: Option<String> = None;
                    for t in a.get("kids").and_then(Value::as_array).unwrap() {
                        match t.get("cls").and_then(Value::as_str).unwrap_or("") {
                            "start" => start = t.get("t").and_then(Value::as_str).unwrap_or("").to_string(),
                            "end" => end = t.get("t").and_then(Value::as_str).map(str::to_string),
                            _ => {}
                        }
                    }
                    ("timed", start, end, None)
                }
                Some(a) => ("allday", String::new(), None, Some(a.get("t").and_then(Value::as_str).unwrap_or("").to_string())),
                None => ("allday", String::new(), None, None),
            };
            let at_w = at_width(kind, &start, end.as_deref(), allday.as_deref(), ctx, measure);
            let title = title_node.and_then(|t| t.get("t")).and_then(Value::as_str).unwrap_or("");
            // Placement width: the .agtitle flex RECT (capture x = at_x + at_w + gap, w = content − at − gap).
            let title_w = (content_w - at_w - s.row_gap).max(0.0);
            // WRAP-DECISION width (C7c3 dense finding): WebKit decides line breaks at the flex
            // intrinsic pass width, which does NOT charge the 12px `.agev` gap, and the line is
            // never re-flowed after the item shrinks to the placement rect. Bracketed by the
            // 1000x540 capture: "Tidy Workshop" (WebKit layout width 133.7) holds ONE line and
            // "Evening Wind-Down" (182.7) wraps — the only box-model boundary in that range is
            // content − at_w = 138 (fixtures/layout/webkit_agenda_geom_1000x540.json b0/b2).
            let wrap_w = (content_w - at_w).max(0.0);
            let runs = [Run { text: title, stack: ctx.title_stack, weight: ctx.weight, px: s.title_fs as f32, ls: 0.0, nowrap: false, margin_right: 0.0 }];
            let starts = cal_wrap::wrap_title_cached(&runs, wrap_w, measure, cache); // contract: LINE START offsets
            let lines = clamped_lines(&runs[0], &starts, wrap_w, measure);
            let title_h = line122(s.title_fs) * lines.len() as f64;
            let at_h = if kind == "timed" {
                line122(s.at_fs) + if end.is_some() { line122(s.end_fs) } else { 0.0 }
            } else {
                line122(s.end_fs)
            };
            let row_h = at_h.max(title_h);
            boxes.push(ABox { block: bi, row: ri as i64, slot: "agev", x: s.agday_pad_x, y: ry, w: content_w, h: row_h, lines: Vec::new() });
            let at_slot = if kind == "timed" { "at" } else { "at allday" };
            boxes.push(ABox { block: bi, row: ri as i64, slot: at_slot, x: s.agday_pad_x, y: ry, w: at_w, h: at_h, lines: Vec::new() });
            if kind == "timed" {
                let sh = line122(s.at_fs);
                boxes.push(ABox { block: bi, row: ri as i64, slot: "start", x: s.agday_pad_x, y: ry, w: at_w, h: sh, lines: Vec::new() });
                if end.is_some() {
                    boxes.push(ABox { block: bi, row: ri as i64, slot: "end", x: s.agday_pad_x, y: ry + sh, w: at_w, h: line122(s.end_fs), lines: Vec::new() });
                }
            }
            let ax = s.agday_pad_x + at_w + s.row_gap;
            boxes.push(ABox { block: bi, row: ri as i64, slot: "agtitle", x: ax, y: ry, w: title_w, h: title_h, lines });
            bh += row_h;
            ry += row_h;
        }
        bh += s.agday_pad_b + s.agday_border_b;
        boxes[agday_idx].h = bh;
        y = block_y + bh;
    }
    boxes
}

/// `.agtitle{-webkit-line-clamp:2}`: the title's first two lines, the second one ending in `…` when
/// more text follows. Always at least one line (an empty title still has a line box).
fn clamped_lines(title: &Run, starts: &[usize], width: f64, measure: Measure) -> Vec<String> {
    let chars: Vec<char> = title.text.chars().collect();
    let line = |i: usize| -> String {
        let end = starts.get(i + 1).copied().unwrap_or(chars.len());
        chars[starts[i]..end].iter().collect::<String>().trim_end().to_string()
    };
    let mut out: Vec<String> = (0..starts.len().min(2)).map(line).collect();
    if starts.len() > 2 {
        let last = &mut out[1];
        loop {
            let cand = format!("{}\u{2026}", last.trim_end());
            if last.is_empty() || cal_wrap::quantized_width(&cand, title.stack, title.weight, title.px, title.ls, measure) <= width {
                *last = cand;
                break;
            }
            last.pop();
        }
    }
    out
}

/// `line-height:normal` box (round(asc)+round(desc)+round(gap)) — same rule as cal_wx_geom.
fn cal_wx_line_box_h(f: &FaceAt) -> f64 {
    (f.ascent.round() + f.descent.round() + f.line_gap.round()) as f64
}

/// The default (device) `--dash-calendar-event-font` stack (base.css:61 `var(--sans)`).
pub fn default_title_stack() -> &'static str {
    preset_stacks("default").1
}
