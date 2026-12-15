//! F23-2 — the `#clock` paint in BOTH templates: the sidebar COLUMN form and the
//! `#app.fit-stack` slim TOP STRIP (`responsive.css:220-227`).
//!
//! Moved out of `scene_build/sidebar.rs` (400-line guard) with the column logic unchanged; the
//! strip form is new in F23-2.
//!
//! Column form (`#clock{padding:var(--dash-clock-pad)}`, `#cdate` then `#ctime` stacked):
//! `#fitclockinfo` is a plain block, its width the clock's content box, `#ctime` `margin-top:4px`
//! under the date.
//!
//! Strip form (`#app.fit-stack #clock{display:flex;align-items:center;gap:10px;text-align:left}`
//! `#fitclockinfo{display:flex;align-items:baseline;gap:10px;min-width:0}`): the date and the
//! digits sit on ONE baseline row — the digits' `line-height:1` box flush with the strip's content
//! top, the date's `line-height:normal` box hanging below it — and `#fitdocktabs`
//! (`margin-left:auto`, F23-3's paint) takes the right end of the row, so the info block is only
//! as wide as the row leaves it (both facts measured in `fixtures/layout/dash_grid_*`).
use crate::data::typography::ClockType;
use crate::layout::clock_inline::{clock_pieces, clock_pieces_w, ClockAdv, ClockPieces};
use crate::layout::sidebar_geom::{clock_pad_x, clock_strip, is_mono_stack, normal_box, Rect as SbRect, SbSizes};
use crate::render::Replay;
use crate::visual::styles::StyleTable;

use super::keys::{face, seg, style};
use super::paint::paint_box;
use super::{Builder, Clock, Rect};

/// `layout`'s `Rect` struct -> the scene builder's `[x, y, w, h]`.
fn sb(r: SbRect) -> Rect {
    [r.x, r.y, r.w, r.h]
}

/// One clock text run: the table's PaintStyle with ONLY the font triple overridden
/// (`--dash-clock-font` / `--dash-clock-weight` + the size; colours/layout stay from the
/// table). The family stays the table's when the resolved stack is the shipped default clock
/// stack — the capture serializes that stack differently (double quotes), and the default
/// fixtures carry the capture's serialization byte-for-byte.
#[allow(clippy::too_many_arguments)]
fn paint_run(b: &mut Builder, table: &StyleTable, key: &str, tag: &str, classes: &[&str], r: Rect, line_h: f64, text: &str, rp: &mut Replay, missing: &mut Vec<String>, stack: &str, weight: u32, size: f64) {
    let Some(s0) = style(table, key, tag, classes, missing) else { return };
    let mut s = s0.clone();
    if stack != ClockType::default().stack {
        s.font.family = stack.to_string();
    }
    s.font.size = size;
    s.font.weight = weight.to_string();
    let m = rp.measure_cached(text, &s.font.family, weight, size as f32, s.font.letter_spacing as f32);
    let gh = (m.ascent + m.descent) as f64;
    let y = r[1] + (line_h - gh) / 2.0;
    b.push_text([r[0], y, r[2].max(1.0), gh.max(1.0)], text, &s, rp, key);
}

/// The `(hm, ss, ap)` character counts of the clock text (`clock.js:43-49`: `.ss` empty when
/// seconds are off, `.ap` empty in 24 h).
fn run_lens(c: &Clock) -> (usize, usize, usize) {
    let hm_len = c.time.trim_end_matches(" AM").trim_end_matches(" PM").chars().count();
    (hm_len, c.ss.chars().count(), c.ap.chars().count())
}

/// The family a run is PAINTED with (FB1-A): the table's serialization for the shipped stack,
/// else the resolved preset stack. (`style` with a throwaway `missing` is a pure lookup.)
fn run_family(table: &StyleTable, key: &str, tag: &str, classes: &[&str], stack: &str) -> String {
    if stack != ClockType::default().stack {
        return stack.to_string();
    }
    style(table, key, tag, classes, &mut Vec::new()).map(|s| s.font.family.clone()).unwrap_or_else(|| stack.to_string())
}

/// The inline pieces of `#ctime`, from the face that PAINTS the run (FB1-A): the mono model when
/// the resolved stack is a mono face, else the measured advances.
fn pieces(rp: &mut Replay, family: &str, ct: &ClockType, clock: &Clock, fs: f64, time_raw: f64) -> ClockPieces {
    let (hm_len, ss_n, ap_n) = run_lens(clock);
    let (fs_suffix, wm) = (ct.suffix_fs.min(0.36 * time_raw), ct.weight);
    let fs2 = fs_suffix as f32;
    let hm_w = crate::render::measure::painted_width(&rp.measure_cached(&clock.time, family, wm, time_raw as f32, 0.0), 0.0);
    let mono = clock_pieces(fs as f32, fs2, hm_len, ss_n, ap_n);
    if (mono.hm[2] - hm_w).abs() < 0.01 {
        mono
    } else {
        let ss_ch = rp.measure_cached("0", family, wm, fs2, 0.0).width;
        let ap_adv = rp.measure_cached("A", family, wm, (0.34 * time_raw) as f32, 0.0).width;
        clock_pieces_w(fs as f32, fs2, ClockAdv { hm_w, ss_ch, ap_adv }, ss_n, ap_n)
    }
}

/// `#cdate`'s content width: the date is a `tabular-nums` mono run, so WebKit lays it out at the
/// INTEGER advance `round(0.6 * fs)` per glyph plus the run's `letter-spacing:0.015em`
/// (`sidebar-weather-messages.css:8`) — proven by the capture (17 glyphs at 28 px = 296.141 px).
/// A non-mono resolved stack is measured instead.
fn date_w(rp: &mut Replay, family: &str, ct: &ClockType, text: &str) -> f64 {
    let n = text.chars().count() as f64;
    let ls = 0.015 * ct.date_fs;
    if is_mono_stack(family) {
        (0.6 * ct.date_fs).round() * n + ls * n
    } else {
        f64::from(rp.measure_cached(text, family, ct.weight, ct.date_fs as f32, 0.0).width)
    }
}

/// `#fitdocktabs`' border-box width (`responsive.css:228-235`): `padding:5px` + a 1 px border on
/// both sides, two buttons of `padding:0 12px` + a 1 px border around their `800 13px` label, and
/// the strip's `gap:7px` between them. F23-3 paints the tabs; the strip reserves exactly the space
/// they take, so `#fitclockinfo` ends where WebKit ends it.
pub fn tabs_w(sans: &str, rp: &mut Replay) -> f64 {
    let btn = |t: &str, rp: &mut Replay| 2.0 * (12.0 + 1.0) + f64::from(rp.measure_cached(t, sans, 800, 13.0, 0.0).width);
    let (a, b) = (btn("Agenda", rp), btn("Weather", rp));
    2.0 * (5.0 + 1.0) + a + 7.0 + b
}

/// Paint `#clock` and its runs. `strip` = `Some(digits_h)` under `#app.fit-stack`: the digits'
/// content height the strip was laid out with (`SbAbove::clock_strip_ch` minus the paddings);
/// `vw`/`col_x` place the box (the strip spans the frame). `sans` is the root `--sans` stack the
/// dock tabs' labels are measured in.
#[allow(clippy::too_many_arguments)]
pub fn paint(b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, clock_key: &str, vw: f64, col_x: f64, sw: f64, sz: &SbSizes, clock: &Clock, strip: Option<f64>, sans: &str) {
    let ct = sz.ct;
    let pad = clock_pad_x(&sz.fit);
    let info_key = format!("{clock_key}>{}", seg("div", &[], Some("fitclockinfo"), 0));
    let cdate_key = format!("{info_key}>{}", seg("div", &[], Some("cdate"), 0));
    let ctime_key = format!("{info_key}>{}", seg("div", &[], Some("ctime"), 1));
    let hm_key = format!("{ctime_key}>{}", seg("span", &["hm"], None, 0));
    let date_family = run_family(table, &cdate_key, "div", &[], ct.stack);
    let ctime_family = run_family(table, &hm_key, "span", &["hm"], ct.stack);
    let cdate_h = normal_box(&face(rp, &date_family, ct.weight, ct.date_fs));

    if let Some(digits_h) = strip {
        // `#app.fit-stack #ctime{font-size:var(--dash-clock-time-size)}` (`responsive.css:226`):
        // the TYPED size, not the sidebar-width clamp the column form applies.
        let time_fs = ct.time_fs_cap;
        let p = pieces(rp, &ctime_family, &ct, clock, time_fs, time_fs);
        let clock_w = f64::from(p.ap[0]) + f64::from(p.ap[2]);
        let st = clock_strip(sz, vw, digits_h, (date_w(rp, &date_family, &ct, &clock.date), cdate_h), clock_w, tabs_w(sans, rp));
        paint_box(b, table, &info_key, "div", &[], sb(st.info), missing);
        paint_box(b, table, &ctime_key, "div", &[], sb(st.ctime), missing);
        paint_run(b, table, &cdate_key, "div", &[], sb(st.cdate), cdate_h, &clock.date, rp, missing, ct.stack, ct.weight, ct.date_fs);
        paint_run(b, table, &hm_key, "span", &["hm"], [st.ctime.x, st.ctime.y, f64::from(p.hm[2]), time_fs], time_fs, &clock.time, rp, missing, ct.stack, ct.weight, time_fs);
        paint_suffix(b, table, rp, missing, &ctime_key, &ct, clock, sb(st.ctime), time_fs, p);
        return;
    }

    let time_raw = ((sw - 40.0) / 4.3).min(ct.time_fs_cap);
    let time_fs = time_raw.floor();
    let w = (sw - 2.0 * pad).max(1.0);
    let cdate_y = sz.clock_t;
    let ctime_y = cdate_y + cdate_h + 4.0;
    paint_box(b, table, &info_key, "div", &[], [col_x + pad, cdate_y, w, time_fs + 4.0], missing);
    paint_box(b, table, &ctime_key, "div", &[], [col_x + pad, ctime_y, w, time_fs], missing);
    paint_run(b, table, &cdate_key, "div", &[], [col_x + pad, cdate_y, w, cdate_h], cdate_h, &clock.date, rp, missing, ct.stack, ct.weight, ct.date_fs);
    paint_run(b, table, &hm_key, "span", &["hm"], [col_x + pad, ctime_y, w, time_fs], time_fs, &clock.time, rp, missing, ct.stack, ct.weight, time_raw);
    // G7: a seconds run or a split AM/PM run (live text) places `sup.ss` / `span.ap` where
    // WebKit puts them (layout::clock_inline). The pinned seam text carries neither, so the
    // default built scene is unchanged. F3b-1: their sizes follow the CSS em rules off the
    // RAW clamp value: `sup.ss`/`.ap` = `min(--dash-clock-suffix-size, 0.36em)`
    // (sidebar-weather-messages.css:14) and `.ap` = `0.34em` (control-overlay.css:120).
    if !clock.ss.is_empty() || !clock.ap.is_empty() {
        let p = pieces(rp, &ctime_family, &ct, clock, time_fs, time_raw);
        paint_suffix(b, table, rp, missing, &ctime_key, &ct, clock, [col_x + pad, ctime_y, w, time_fs], time_raw, p);
    }
}

/// `sup.ss` + `span.ap`, placed from the `#ctime` line box's top-left (G7 / FB1-A).
#[allow(clippy::too_many_arguments)]
fn paint_suffix(b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, ctime_key: &str, ct: &ClockType, clock: &Clock, ctime: Rect, time_raw: f64, p: ClockPieces) {
    let (x, y) = (ctime[0], ctime[1]);
    if !clock.ss.is_empty() {
        let ss_key = format!("{ctime_key}>{}", seg("sup", &["ss"], None, 1));
        let ss_fs = ct.suffix_fs.min(0.36 * time_raw);
        paint_run(b, table, &ss_key, "sup", &["ss"], [x + f64::from(p.ss[0]), y + f64::from(p.ss[1]), f64::from(p.ss[2]), f64::from(p.ss[3])], f64::from(p.ss[3]), &clock.ss, rp, missing, ct.stack, ct.weight, ss_fs);
    }
    if !clock.ap.is_empty() {
        let ap_key = format!("{ctime_key}>{}", seg("span", &["ap"], None, 2));
        let ap_fs = 0.34 * time_raw;
        paint_run(b, table, &ap_key, "span", &["ap"], [x + f64::from(p.ap[0]), y + f64::from(p.ap[1]), f64::from(p.ap[2]), f64::from(p.ap[3])], f64::from(p.ap[3]), &clock.ap, rp, missing, ct.stack, ct.weight, ap_fs);
    }
}
