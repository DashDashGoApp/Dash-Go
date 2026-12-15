//! S3b — the WEATHER block: `#wxnow` (icon slot, `.big`, the meta column with the description,
//! the feels/wind metric tokens and the UV/AQI pills) and the `#wx14` 14-day strip of `.wxday`
//! rows. Content comes from the C7b tree (`layout::weather_now::render_weather`), geometry from
//! C7c (`sidebar_wx::{wxnow_box,wx14_rows}`).
//!
//! SVG icon art is T5 (out of this chunk): `.ico`/`.ic` keep their boxes, no glyph is painted.
//!
//! F3b-2 — every weather TEXT run paints through `WxFonts`, the `data::typography::WxType`
//! triple resolved from `weatherTextSize`/`weatherTextWeight`/`weatherTextFont` (the clock lane's
//! `paint_clock_run` design: the table keeps the colours and everything else, only family/size/
//! weight/letter-spacing are replaced).
use serde_json::Value;

use crate::data::typography::WxType;
use crate::layout::sidebar_geom::WX_PILL_FS;
use crate::layout::sidebar_wx::{Wx14Row, WxnowOut};
use crate::render::Replay;
use crate::visual::styles::{PaintStyle, StyleTable};

use super::keys::{seg, style};
use super::paint::{find_cls, cls_of, kids, paint_box_if_visible, txt, wrap_lines};
use super::weather_pill_wrap::pill_lines;
use super::{icons, Builder, Rect};

/// `.pill` content offset: border-left 1 + 4 + padding 8 (`sidebar_wx::pill_pad_border` = 21).
const PILL_INSET: f64 = 13.0;
const PILL_PAD: f64 = 21.0;

/// The resolved font triple of one weather run. `family = None` keeps the table's own family,
/// i.e. the shipped default stack as the capture quotes it (`"DM Mono", "DM Mono Fallback", …`) —
/// the same byte-identity rule as `sidebar::paint_clock_run`.
#[derive(Clone, Copy)]
struct Font3<'a> {
    family: Option<&'a str>,
    weight: u32,
    size: f64,
    ls: Option<f64>,
}

impl Font3<'_> {
    fn apply(self, s: &mut PaintStyle) {
        if let Some(f) = self.family {
            s.font.family = f.to_string();
        }
        s.font.weight = self.weight.to_string();
        s.font.size = self.size;
        if let Some(ls) = self.ls {
            s.font.letter_spacing = ls;
        }
    }
}

/// One weather pass's seven CSS slots (`sidebar-weather-messages.css:43-69`) plus the pill,
/// resolved from `WxType`; `big_px` is `--dash-weather-big-size`'s `clamp` at this viewport
/// (`SbSizes.big_fs`, derived in `SbSizes::set_wx`).
struct WxFonts<'a> {
    t: &'a WxType,
    big_px: f64,
    d: WxType,
    /// `.wx-metric-sep{margin-right:.32em}` — an `em` of the `.sub` size, so it follows the setting.
    sep_gap: f64,
}

impl<'a> WxFonts<'a> {
    fn new(t: &'a WxType, big_px: f64) -> WxFonts<'a> {
        let d = WxType::default();
        WxFonts { t, big_px, d, sep_gap: 0.32 * t.sub_fs }
    }
    /// `--dash-weather-font` (`.meta`, `.meta b`, `.meta .sub`, `.desc`).
    fn sans(&self) -> Option<&'a str> {
        if self.t.stack_sans == self.d.stack_sans { None } else { Some(self.t.stack_sans) }
    }
    /// `--dash-weather-display-font` (`.big`, `.wxday .dd`, `.temps`).
    fn display(&self) -> Option<&'a str> {
        if self.t.stack_display == self.d.stack_display { None } else { Some(self.t.stack_display) }
    }
    /// `.big`: display slot, `.big` size (`-0.04em` letter-spacing, so it scales with the size),
    /// the PRIMARY weight.
    fn big(&self) -> Font3<'a> {
        Font3 { family: self.display(), weight: self.t.primary_w, size: self.big_px, ls: Some(-0.04 * self.big_px) }
    }
    /// `#wxnow .meta b`: the description, weather font, `.meta` size, EMPHASIS weight.
    fn meta_b(&self) -> Font3<'a> {
        Font3 { family: self.sans(), weight: self.t.emph_w, size: self.t.meta_fs, ls: None }
    }
    /// `#wxnow .sub` (the metrics line, the humidity line, the metric tokens inside them).
    fn sub(&self) -> Font3<'a> {
        Font3 { family: self.sans(), weight: self.t.secondary_w, size: self.t.sub_fs, ls: None }
    }
    /// The UV/AQI pill: `weather-alerts.css:59` pins `font-family:var(--mono)` (the GLOBAL mono,
    /// not a weather token) and `font-size:14px` (no `--dash-weather-*` token), so only the
    /// weight moves — inherited from `.meta`'s `--dash-weather-meta-weight`.
    fn pill(&self) -> Font3<'a> {
        Font3 { family: None, weight: self.t.meta_w, size: WX_PILL_FS, ls: None }
    }
    /// `.wxday .dd`: display slot, day size, SECONDARY weight.
    fn dd(&self) -> Font3<'a> {
        Font3 { family: self.display(), weight: self.t.secondary_w, size: self.t.day_fs, ls: None }
    }
    /// `.wxday .desc`: weather font, desc size, SECONDARY weight.
    fn desc(&self) -> Font3<'a> {
        Font3 { family: self.sans(), weight: self.t.secondary_w, size: self.t.desc_fs, ls: None }
    }
    /// `.wxday .temps span`: display slot, temp size, SECONDARY weight.
    fn temp(&self) -> Font3<'a> {
        Font3 { family: self.display(), weight: self.t.secondary_w, size: self.t.temp_fs, ls: None }
    }
}

/// The paint style of one weather owner with its `WxType` font triple applied on top of the
/// table's captured style.
fn wx_style(table: &StyleTable, key: &str, tag: &str, classes: &[&str], missing: &mut Vec<String>, f: Font3) -> Option<PaintStyle> {
    let mut s = style(table, key, tag, classes, missing)?.clone();
    f.apply(&mut s);
    Some(s)
}

/// Width of a run through its already-resolved style (the wrap budget — it must match the
/// budget `sidebar_wx` used, or the built wrap points differ from WebKit's).
fn wx_w(rp: &mut Replay, s: &PaintStyle, text: &str) -> f64 {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32).width as f64
}

/// One weather text run: identical to `paint::paint_run`, but on a `WxType`-resolved style.
fn paint_wx(b: &mut Builder, s: &PaintStyle, r: Rect, line_h: f64, text: &str, rp: &mut Replay, key: &str) {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    let y = r[1] + (line_h - gh) / 2.0;
    b.push_text([r[0], y, r[2].max(1.0), gh.max(1.0)], text, s, rp, key);
}

/// The text runs of one `#wxnow`, extracted from the C7b tree (the same nodes `wxnow_box`
/// measured).
struct NowText {
    big: String,
    desc: String,
    feels: String,
    sep: String,
    wind: String,
    hum: String,
    pills: Vec<(String, String)>, // (class list, text)
}

fn now_text(now: &Value) -> NowText {
    let meta = find_cls(now, "meta").cloned().unwrap_or(Value::Null);
    let mk = kids(&meta);
    let desc = mk.first().map(txt).unwrap_or_default();
    // SAME selector as the layout side (sidebar_wx::hum_node): exact `sub` class. The old
    // any-token match hit the `sub wx-current-metrics` wrapper first and painted the
    // concatenated feels+wind text into the humidity row (soak bug, 2026-12-08).
    let hum = crate::layout::sidebar_wx::hum_node(&meta).map(txt).unwrap_or_default();
    let wind_node = find_cls(now, "wx-wind-token");
    let sep = wind_node.and_then(|w| find_cls(w, "wx-metric-sep")).map(txt).unwrap_or_default();
    let wind = wind_node
        .map(txt)
        .unwrap_or_default()
        .strip_prefix(sep.as_str())
        .unwrap_or_default()
        .trim_start()
        .to_string();
    let pills = find_cls(now, "wxpills")
        .map(|p| kids(p).iter().map(|n| (cls_of(n), txt(n))).collect())
        .unwrap_or_default();
    NowText {
        big: find_cls(now, "big").map(txt).unwrap_or_default(),
        desc,
        feels: find_cls(now, "wx-feels-token").map(txt).unwrap_or_default(),
        sep,
        wind,
        hum,
        pills,
    }
}

/// `wx.current.weather_code` (`weather-now.js:38`) / `wx.daily.weather_code[i]`
/// (`weather-icons.js:316`): the two codes the dashboard's icons come from. A missing or
/// non-integer code becomes `-1`, which `icons::icon_key` maps to `cloud` — exactly what
/// `wmo(c)` does for an unknown code (`weather-icons.js:88`).
fn code_at(wx: &Value, idx: Option<usize>) -> u16 {
    let node = match idx {
        None => wx.get("current").and_then(|c| c.get("weather_code")),
        Some(i) => wx.get("daily").and_then(|d| d.get("weather_code")).and_then(|a| a.get(i)),
    };
    // -1 for a missing/unknown code: not a valid WMO code, so `icon_key` falls through to `cloud`.
    node.and_then(Value::as_i64).and_then(|c| u16::try_from(c).ok()).unwrap_or(u16::MAX)
}

/// `#wxnow`: the box itself plus its children. `ox`/`oy` = page position of its border box.
pub(crate) fn build_wxnow(b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, now: &Value, w: &WxnowOut, ox: f64, oy: f64, key: &str, wx: &Value, style: icons::Style, wt: &WxType, big_px: f64) {
    let f = WxFonts::new(wt, big_px);
    paint_box_if_visible(b, table, key, "div", &[], [ox, oy, w.rect.w, w.rect.h], missing);
    let t = now_text(now);
    let kid = |name: &str| {
        let (_, r) = w.kids.iter().find(|(k, _)| k == name)?;
        Some([r.x, r.y, r.w, r.h])
    };
    let abs = |r: [f64; 4]| [ox + r[0], oy + r[1], r[2], r[3]];
    let ico_key = format!("{key}>{}", seg("div", &["ico"], None, 0));
    let big_key = format!("{key}>{}", seg("div", &["big"], None, 1));
    let meta_key = format!("{key}>{}", seg("div", &["meta"], None, 2));
    if let Some(r) = kid("meta") {
        paint_box_if_visible(b, table, &meta_key, "div", &["meta"], abs(r), missing);
        let b_key = format!("{meta_key}>{}", seg("b", &[], None, 0));
        let metrics_key = format!("{meta_key}>{}", seg("span", &["sub", "wx-current-metrics"], None, 0));
        let hum_key = format!("{meta_key}>{}", seg("span", &["sub"], None, 1));
        let pills_key = format!("{meta_key}>{}", seg("span", &["wxpills"], None, 2));
        // description word-wrapped at the meta column, clamped to 2 lines
        if let Some(r) = kid("b")
            && let Some(st) = wx_style(table, &b_key, "b", &[], missing, f.meta_b()) {
                let lines = wrap_lines(&t.desc, r[2], &mut |s| wx_w(rp, &st, s));
                let n = lines.len().max(1) as f64;
                let line_h = r[3] / n;
                for (i, line) in lines.iter().enumerate().take(2) {
                    paint_wx(b, &st, [ox + r[0], oy + r[1] + i as f64 * line_h, r[2], line_h], line_h, line, rp, &b_key);
                }
            }
        if let Some(r) = kid("metrics") {
            paint_box_if_visible(b, table, &metrics_key, "span", &["sub", "wx-current-metrics"], abs(r), missing);
            let feels_key = format!("{metrics_key}>{}", seg("span", &["wx-metric-token", "wx-feels-token"], None, 0));
            let wind_key = format!("{metrics_key}>{}", seg("span", &["wx-metric-token", "wx-wind-token"], None, 1));
            let sub = f.sub();
            if let Some(fr) = kid("feels")
                && let Some(st) = wx_style(table, &feels_key, "span", &["wx-metric-token", "wx-feels-token"], missing, sub) {
                    paint_wx(b, &st, abs(fr), fr[3], &t.feels, rp, &feels_key);
                }
            if let Some(wr) = kid("wind") {
                paint_box_if_visible(b, table, &wind_key, "span", &["wx-metric-token", "wx-wind-token"], abs(wr), missing);
                let sep = kid("sep").unwrap_or([0.0; 4]);
                let sep_key = format!("{wind_key}>{}", seg("span", &["wx-metric-sep"], None, 0));
                if let Some(st) = wx_style(table, &sep_key, "span", &["wx-metric-sep"], missing, sub) {
                    paint_wx(b, &st, [ox + sep[0], oy + sep[1], sep[2].max(1.0), sep[3]], sep[3], &t.sep, rp, &sep_key);
                }
                let x = sep[0] + sep[2] + f.sep_gap;
                if let Some(st) = wx_style(table, &wind_key, "span", &["wx-metric-token", "wx-wind-token"], missing, sub) {
                    paint_wx(b, &st, [ox + x, oy + wr[1], (wr[0] + wr[2] - x).max(1.0), wr[3]], wr[3], &t.wind, rp, &wind_key);
                }
            }
        }
        if let Some(r) = kid("hum0")
            && let Some(st) = wx_style(table, &hum_key, "span", &["sub"], missing, f.sub()) {
                let lines = wrap_lines(&t.hum, r[2], &mut |s| wx_w(rp, &st, s));
                let n = lines.len().max(1) as f64;
                let line_h = r[3] / n;
                for (i, line) in lines.iter().enumerate().take(2) {
                    paint_wx(b, &st, [ox + r[0], oy + r[1] + i as f64 * line_h, r[2], line_h], line_h, line, rp, &hum_key);
                }
            }
        if let Some(r) = kid("pills") {
            paint_box_if_visible(b, table, &pills_key, "span", &["wxpills"], abs(r), missing);
            for (i, (cls_s, text)) in t.pills.iter().enumerate() {
                let cls: Vec<&str> = cls_s.split_whitespace().filter(|c| !c.is_empty()).collect();
                let Some((_, pr0)) = w.kids.iter().find(|(k, _)| *k == format!("pill{i}")) else { continue };
                let pr = [pr0.x, pr0.y, pr0.w, pr0.h];
                let pk = format!("{pills_key}>{}", seg("span", &cls, None, i));
                // FX8b: the class set is value-dependent (`uv-low`…`aqi-haz`) and a capture holds
                // only the two it rendered — resolve the base `.pill` + this category's left edge.
                let Some(mut st) = super::weather_pills::pill_style(table, &pk, "span", &cls, missing) else { continue };
                f.pill().apply(&mut st);
                if super::paint::paints(&st) {
                    b.push_box(abs(pr), &st, &pk);
                }
                if !text.is_empty() {
                    let avail = (pr[2] - PILL_PAD).max(1.0);
                    // FX13: wrap the pill on the SAME budget its BOX was modelled with
                    // (`sidebar_wx::wxnow_box` wraps through `run_w(MONO_VAR_STACK, meta_w,
                    // WX_PILL_FS)` = `cal_wrap::quantized_width`, WebKit's per-glyph HINTED mono
                    // advance). Measuring the shaped seam advance here (DM Mono's 8.4 px/char
                    // instead of the hinted 8) put one MORE line in the pill than `pill_h`
                    // reserved — e.g. `UV 1 Low` at the live column width: shaped 67.2 px > 64 px
                    // content, hinted 64 px == 64 px — so the overflow line painted outside the
                    // pill's own background, on top of the pill below it (owner: "the pills
                    // overlap and make them difficult to read").
                    let lines = pill_lines(rp, &st, text, avail);
                    let lh = crate::layout::sidebar_geom::lu(1.3 * WX_PILL_FS).floor().max(1.0);
                    // The box holds `pill_h = lines*18 + 4` (`sidebar_wx`); never paint a line the
                    // box does not cover (`overflow:hidden` on `.pill` gives 1.5.26 the same cut).
                    let cap = (((pr[3] - 4.0) / lh).floor().max(1.0)) as usize;
                    for (li, line) in lines.iter().take(cap).enumerate() {
                        paint_wx(b, &st, [ox + pr[0] + PILL_INSET, oy + pr[1] + 1.0 + li as f64 * lh, avail, lh], lh, line, rp, &pk);
                    }
                }
            }
        }
    }
    // The icon slot: its box, then the SVG art `wmo(current.weather_code)` puts inside it
    // (`weather-now.js:38,41` — `div.ico`'s innerHTML is `weatherIconFor(key)`'s `<svg>`).
    // `.wxsvg{width:1em;height:1em}` at `.ico`'s font size, which is the slot box's own size.
    // The slot is NOT a weather TEXT token (`.ico{font-size:...}` is a tier value), so no `WxType`.
    let ico = kid("ico").map(abs).unwrap_or([0.0; 4]);
    paint_box_if_visible(b, table, &ico_key, "div", &["ico"], ico, missing);
    if ico[2] > 0.0 && ico[3] > 0.0 {
        let svg = icons::svg_style(code_at(wx, None), ico[2] as f32, style);
        b.push_svg(ico, &svg, &format!("{ico_key}>{}", seg("svg", &[], None, 0)));
    }
    if let Some(r) = kid("big")
        && let Some(st) = wx_style(table, &big_key, "div", &["big"], missing, f.big()) {
            paint_wx(b, &st, abs(r), r[3], &t.big, rp, &big_key);
        }
}

/// `#wx14`: the 14-day rows. `ox`/`oy` = page position of the strip's padding box at scroll 0;
/// rows past the strip's height are clipped, as WebKit's overflow does.
pub(crate) fn build_wx14(b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, strip: &Value, rows: &[Wx14Row], ox: f64, oy: f64, clip: Rect, key_prefix: &str, wx: &Value, style: icons::Style, wt: &WxType) {
    let f = WxFonts::new(wt, 0.0);
    b.push_clip(clip);
    let days: Vec<Value> = kids(strip);
    for (i, row) in rows.iter().enumerate() {
        let rk = format!("{key_prefix}{}", seg("div", &["wxday"], None, i));
        paint_box_if_visible(b, table, &rk, "div", &["wxday"], [ox, oy + row.rect.y, row.rect.w, row.rect.h], missing);
        // The row's `.ic` slot carries the day's SVG (`weather-icons.js:316` — `wmo(d.weather_code[i])`
        // into the `.ic` cell). FX4: EVERY row gets its icon. The strip is a scroll region whose
        // layer rasterizes its full content once (kiosk/layers.rs), so a row skipped here for lying
        // outside the INITIAL port stayed icon-less however far it was scrolled (owner report:
        // only the first five days had icons). `#wx14{overflow-y:auto}` clips, and so does the
        // SVG painter now (render/media.rs `paint_svg` honours the item clip).
        // `.wxday` is a grid whose cells center within the row, and WebKit dumps those cell
        // offsets relative to the `#wx14` CONTENT BOX (C7 gate: row 1's `.ic` dumps at
        // 74.047 px from the strip top = Σ preceding row heights + pad + half-lead). `Wx14Row.
        // kids` carry exactly that contract — do NOT re-add `row.rect.y` here (that double-
        // counted the running cursor: built `.ic` slots landed at 779/903/1045 vs WebKit's
        // 779/844/915). `row.rect.y` is used only for the row's own box.
        if let Some((_, rr)) = row.kids.iter().find(|(k, _)| k == "ic") {
            let ir = [ox + rr.x, oy + rr.y, rr.w, rr.h];
            let _ = clip;
            if ir[2] > 0.0 && ir[3] > 0.0 {
                let svg = icons::svg_style(code_at(wx, Some(i)), ir[3] as f32, style);
                let owner = format!("{rk}>{}>{}", seg("div", &["ic"], None, 1), seg("svg", &[], None, 0));
                b.push_svg(ir, &svg, &owner);
            }
        }
        let day = days.get(i).cloned().unwrap_or(Value::Null);
        for (slot, class) in [("dd", "dd"), ("desc", "desc"), ("hi", "hi"), ("lo", "lo")] {
            let Some((_, rr)) = row.kids.iter().find(|(k, _)| k == slot) else { continue };
            let r = [rr.x, rr.y, rr.w, rr.h];
            let node = find_cls(&day, class);
            let text = node.map(txt).unwrap_or_default();
            if text.is_empty() {
                continue;
            }
            // `.dd`/`.desc` additionally live inside `.temps` for the temps.
            let owner = if slot == "hi" || slot == "lo" {
                format!("{rk}>{}>{}", seg("div", &["temps"], None, 3), seg("span", &[class], None, usize::from(slot == "lo")))
            } else {
                let idx = if slot == "dd" { 0 } else { 2 };
                let tag = "div"; // both slots were a div
                format!("{rk}>{}", seg(tag, &[class], None, idx))
            };
            let font = match slot {
                "dd" => f.dd(),
                "desc" => f.desc(),
                _ => f.temp(),
            };
            if let Some(st) = wx_style(table, &owner, "div", &[class], missing, font) {
                let mut lines = wrap_lines(&text, r[2], &mut |s| wx_w(rp, &st, s));
                // Q34: `.desc` wraps whole words only; a single word wider than the column keeps
                // its line and is ELLIPSIZED here instead of being split mid-word.
                if slot == "desc" {
                    for line in lines.iter_mut() {
                        *line = super::paint::ellipsize(line, r[2], &mut |s| wx_w(rp, &st, s)).into_owned();
                    }
                }
                let n = lines.len().max(1) as f64;
                let line_h = r[3] / n;
                for (li, line) in lines.iter().enumerate() {
                    // kid rects are `#wx14`-relative (see the `.ic` comment above): no `row.rect.y`.
                    paint_wx(b, &st, [ox + r[0], oy + r[1] + li as f64 * line_h, r[2], line_h], line_h, line, rp, &owner);
                }
            }
        }
    }
    b.pop_clip();
}

#[cfg(test)]
#[path = "weather_tests.rs"]
mod now_text_tests;
