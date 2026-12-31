//! S3a — the CALENDAR surface built natively: `#calhead` + the seven weekday labels, the five week
//! rows, their day cells, the `dnum` chrome (day number, today pill, weather chip), the event chips
//! (all-day / time+title / app-group, wrapped titles) and the `+N more` row.
//!
//! Inputs are the already-proven pieces, never a capture:
//! * the C5 LAYOUT modules — `build_calendar_plan` (rows/cells/candidates), `cal_geom`
//!   (`fr_tracks`/`fr_edges`/`row_height`/`evlist_box`/`tier_tokens`), `cal_chip` (chip box model),
//!   `cal_clamp` (candidate heights), `cal_fit` (autofit visibility + the `.more` text),
//!   `cal_wx_geom` (header + `dnum` boxes) and `cal_wrap` (title line breaking);
//! * the S2 PAINT-STYLE table, looked up by the V2 owner key of the element being painted (the same
//!   grammar the V3 display list and the style capture both use); week rows the capture does not
//!   pin resolve through the representative captured key of the same row kind + cell class set
//!   (`rowkeys`, F3a2b-1a) before any class-signature fallback;
//! * T2 text measurement through [`Replay::measure`].
//!
//! Seams that come in as measured inputs (skill rule "seams are inputs"): the app grid's calendar
//! column (`#calwrap`) and the scroll port under `#calhead` — the C7/sidebar layout owns those
//! rects, and the scroll offset is runtime state no layout module owns. Everything inside the port
//! is computed here.
use serde_json::Value;

use crate::data::{caltype::CalType, decortype::DecorType, geomtype::GeomType};
use crate::layout::calendar::cal_chip::{chip_content_w, line_box, title_lines, ChipFaces, ChipKind};
use crate::layout::calendar::cal_clamp::{chip_clamp_cached, Chip as ClampChip, ClampCtx};
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use crate::layout::calendar::cal_fit::{fit_calendar, CellMeasure, CellPlan, RowMeasure, RowPlan};
use crate::layout::calendar::cal_geom::{evlist_box, fr_edges, fr_tracks, row_height, tier_tokens};
use crate::layout::calendar::cal_head;
use crate::layout::calendar::cal_wrap::{wrap_title, Run, MONO_VAR_STACK};
use crate::layout::calendar::cal_wx::{wx_chip, Wx};
use crate::layout::calendar::cal_wx_geom::{day_chrome, head_boxes, run_w, FaceAt, R};
use crate::layout::calendar::{cal_plan, PlanConfig};
use crate::render::Replay;
use crate::time::tz::Zone;
use crate::visual::feed::{cal_events, pin_today};
use crate::visual::styles::StyleTable;

pub use super::keys::{CalBuild, CalChrome};
use super::keys::{face, seg};
use super::evuid;
use super::calprof::timed_style as style_rep; // FX31b: the pool's own lookup, timed for the attribution table
use super::{calcell, calprof, Builder, Rect};

/// evlist flex `gap` (`.daycell .evlist{row-gap:3px}`), C5d3a-pinned at both tiers.
const GAP: f64 = 3.0;
/// `.ev` content insets: border-left 3 + padding 6 (horizontal), padding 3 (vertical).
const EV_BORDER_L: f64 = 3.0;
const EV_PAD_H: f64 = 6.0;
const EV_PAD_V: f64 = 3.0;
/// `#snapback` fixed box (identical in both committed captures) and its 14px inset from the
/// calendar's bottom-right corner. Its paint style is NOT in the S2 table — the style capture ran
/// at a scroll state where the button was hidden — so the accent colour comes from the tier's
/// `--accent` (the `today` pill paints the same colour).
pub(super) const SNAPBACK_W: f64 = 112.953125;
pub(super) const SNAPBACK_H: f64 = 42.0;
pub(super) const SNAPBACK_INSET: f64 = 14.0;
/// `.appgroup-hint` trailing inset inside the chip (measured in the V3 scene; the CSS rule that
/// produces it is `justify-content` spacing this port does not model).
const GROUP_HINT_INSET: f64 = 1.5;

/// Build the calendar region from the dash payload (`pin`/`events`/`wx`); `seq_base` = G2 section seq space.
#[allow(clippy::too_many_arguments)]
pub fn build_calendar(payload: &Value, viewport: (f64, f64), profile: &str, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay, weeks: (i64, i64), first_day: u64, show_iso: bool, cal_ty: &CalType, geom: &GeomType, decor_ty: &DecorType, seq_base: u64) -> CalBuild {
    // The whole-page build is cold every time: a throwaway cell cache (nothing persists to reuse).
    build_calendar_trimmed(payload, viewport, profile, z, chrome, table, rp, weeks, first_day, show_iso, cal_ty, geom, decor_ty, seq_base, 0.0, &mut calcell::CellCache::new(), &mut WrapCache::new())
}
/// T5: the same build, with `lane_trim` px off `#compliment`; FX31b: `cells` = the per-cell item-run cache (survives a refresh).
#[allow(clippy::too_many_arguments)]
pub fn build_calendar_trimmed(payload: &Value, viewport: (f64, f64), profile: &str, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay, weeks: (i64, i64), first_day: u64, show_iso: bool, cal_ty: &CalType, geom: &GeomType, decor_ty: &DecorType, seq_base: u64, lane_trim: f64, cells: &mut calcell::CellCache, wraps: &mut WrapCache) -> CalBuild {
    let (vw, vh) = viewport;
    let fit = crate::visual::feed_calendar::sb_fit(vw, vh);
    let tt = tier_tokens(&fit);
    let mut b = Builder::new(vw, vh).with_seq_base(seq_base);
    let mut missing: Vec<String> = Vec::new(); let mut cal_paint = super::caltype_paint::CalPaint::new(); // T-perf-1: one patched-style cache per pass
    let root = crate::tier::root_class(profile);
    let app = format!("{root}>body[0]>div#app[4]");
    let wrap_key = format!("{app}>{}", seg("section", &[], Some("calwrap"), 0));
    let head_key = format!("{wrap_key}>{}", seg("div", &[], Some("calhead"), 0));
    let scroll_key = format!("{wrap_key}>{}", seg("div", &[], Some("calscroll"), 1));

    // --- page + calendar chrome -------------------------------------------------------------
    if let Some(s) = style_rep(table, &format!("{root}>body[0]"), "body", &[], &mut missing) {
        b.push_box([0.0, 0.0, vw, vh], s, &format!("{root}>body[0]"));
    }
    if let Some(s) = style_rep(table, &app, "div", &[], &mut missing) {
        b.push_box([0.0, 0.0, vw, vh], s, &app);
    }
    let wrap_st = style_rep(table, &wrap_key, "section", &[], &mut missing);
    if let Some(s) = wrap_st { b.push_box(chrome.wrap, s, &wrap_key); }

    // --- plan (rows / cells / candidates) ---------------------------------------------------
    let t_plan = calprof::start();
    // FX43 (P13): a payload without `pin`/`events`/`rows` paints an empty calendar, never an abort.
    let pin: &[Value] = payload["pin"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let today = if pin.len() >= 3 { pin_today(z, pin) } else { 0 };
    let evs = cal_events(z, today, payload["events"].as_array().map(Vec::as_slice).unwrap_or(&[]));
    // Weeks above/below + `firstDayOfWeek` from settings (config-defaults.js:27-28,32); mod 7 as `startOfWeek()` reads it (`data-core.js:8`), 0 = Sunday.
    let cfg = PlanConfig { weeks_above: weeks.0, weeks_below: weeks.1, first_day_of_week: (first_day % 7) as i64, show_iso, clock24: geom.clock24, span_top: tt.cell_head as i64, lane_step: tt.lane_step as i64 };
    let wx = Wx::from_json(&payload["wx"]).windowed(geom.wx_forecast_days);
    let plan = cal_head::decorate_plan_with_wx(cal_plan::build_calendar_plan_cached(z, today, &cfg, &evs, &mut cells.plans), z, today, &cfg, &wx);
    let rows = plan["rows"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    // C3/C5: chips are marked with their event's `uid` so a tap resolves the EVENT (`calendar-grid-rows.js:120`).
    let uids = evuid::UidIndex::new(payload["events"].as_array().map(Vec::as_slice).unwrap_or(&[]), geom.clock24);
    let week0 = evuid::week_start(z, &cfg, today);
    calprof::mark(calprof::St::Plan, t_plan);

    // --- header (chrome above the port; outside crop 1) -------------------------------------
    let head_cell_st = style_rep(table, &format!("{head_key}>{}", seg("div", &["dow-sun"], None, 0)), "div", &["dow-sun"], &mut missing);
    if let (Some(hs), Some(cs)) = (style_rep(table, &head_key, "div", &[], &mut missing), head_cell_st) {
        b.push_box([chrome.wrap[0], chrome.wrap[1], chrome.wrap[2], chrome.head_h], hs, &head_key);
        let dow_stack = cs.font.family.clone();
        let dow = face(rp, &dow_stack, cs.font.weight.parse().unwrap_or(600), cs.font.size);
        let labels: Vec<String> = plan["head"].as_array().map(|a| a.iter().map(|h| h["kids"][0].as_str().unwrap_or("").trim_start_matches("dow-full:").to_uppercase()).collect()).unwrap_or_default();
        let hb = head_boxes(chrome.wrap[2], &dow, cs.font.size, &labels);
        for (i, cell) in hb.cells.iter().enumerate() {
            let classes: Vec<&str> = plan["head"][i]["cls"].as_str().filter(|c| !c.is_empty()).into_iter().collect();
            // Keyed by WEEKDAY (the S2 table files `dow-sun`/`dow-sat` runs by weekday index), not by visual column: a rotated header still resolves its exact entry, and at the default the two indices coincide.
            let ck = format!("{head_key}>{}", seg("div", &classes, None, ((first_day % 7) as usize + i) % 7));
            if let Some(s) = style_rep(table, &ck, "div", &classes, &mut missing) {
                b.push_box([chrome.wrap[0] + cell.x, chrome.wrap[1] + cell.y, cell.w, cell.h], s, &ck);
            }
            let lk = format!("{ck}>{}", seg("span", &["dow-full"], None, 0));
            if let (Some(s), Some(lbl)) = (style_rep(table, &lk, "span", &["dow-full"], &mut missing), labels.get(i)) {
                let l = hb.labels[i];
                b.push_text([chrome.wrap[0] + l.x, chrome.wrap[1] + l.y, l.w.max(1.0), l.h], lbl, s, rp, &lk);
            }
        }
    }

    // --- rows, cells, chips -----------------------------------------------------------------
    let roww = chrome.port[2];
    let tracks = fr_tracks(roww, 7);
    let edges = fr_edges(0.0, &tracks);
    // F3b-4c: the `rowHeight` preference, tier-clamped (base.css `--rowheight: clamp(min,pref,max)`).
    let rh = row_height(&tt, geom.row_height_px);
    let px0 = chrome.port[0];
    let mut cells_all: Vec<(usize, usize, Rect)> = Vec::with_capacity(rows.len() * 7);
    for ri in 0..rows.len() {
        for ci in 0..7 {
            cells_all.push((ri, ci, [edges[ci], chrome.row0_top + (ri as f64) * rh, tracks[ci], rh - 1.0]));
        }
    }
    let evlists: Vec<((usize, usize), Rect)> = cells_all.iter().map(|&(ri, ci, cr)| {
        let (ex, ey, ew, _) = evlist_box(cr[0], cr[1], cr[2], cr[3], tt.cell_head, ci < 6);
        ((ri, ci), [ex, ey, ew, cr[3] - tt.cell_head - 4.0]) }).collect();
    let el = |ri: usize, ci: usize| evlists[ri * 7 + ci].1;

    // chip heights (cal_clamp) + visibility (cal_fit), exactly the V4 feed's pipeline
    let t_clamp = calprof::start();
    // Q9 (owner D52): `.more` measures at 16px + the calendar size offset (`calendar.css:138`).
    let more_px = crate::layout::calendar::cal_chip::more_font_px(cal_ty.size_offset);
    let mm = rp.measure_cached("0", MONO_VAR_STACK, 500, more_px as f32, 0.0);
    let faces = ChipFaces { dm16: FaceAt { adv: mm.width, ascent: mm.ascent, descent: mm.descent, line_gap: mm.line_gap } };
    let more_h = crate::layout::calendar::cal_chip::chip_height(ChipKind::More, &fit, vw, cal_ty.size_offset, &faces);
    let mut plan_rows: Vec<RowPlan> = Vec::new();
    let mut meas_rows: Vec<RowMeasure> = Vec::new();
    for (ri, row) in rows.iter().enumerate() {
        let mut cplan = Vec::new();
        let mut cmeas = Vec::new();
        for ci in 0..7 {
            let cell = &row["cells"][ci];
            let evs_j = cell["evs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
            let budget = chip_content_w(el(ri, ci)[2]);
            let ctx = ClampCtx { tier: &fit, viewport_w: vw, size_offset: cal_ty.size_offset, budget, title_stack: cal_ty.stack, weight: cal_ty.weight, faces: &faces, title_minus: crate::layout::calendar::cal_chip::media_shrink(vw) };
            let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.measure_cached(text, stack, weight, px, ls).width as f64 };
            let (mut heights, mut one_line) = (Vec::new(), Vec::new());
            for ev in evs_j {
                let kids: Vec<&str> = ev["kids"].as_array().map(|a| a.iter().map(|k| k.as_str().unwrap_or("")).collect()).unwrap_or_default();
                let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| &k[7..]).unwrap_or("");
                let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| &k[2..]).unwrap_or("");
                let kind = if ev["cls"].as_str().unwrap_or("").contains("appcalgroup") { ChipKind::Group } else if time.is_empty() { ChipKind::AllDay } else { ChipKind::TimeTitle };
                let c = chip_clamp_cached(&ClampChip { kind, title, time }, &ctx, &mut measure, wraps);
                one_line.push(crate::layout::calendar::cal_clamp::one_line_height(&c, kind, &ctx)); heights.push(c.height);
            }
            let num = |k: &str| cell[k].as_str().and_then(|s| s.parse().ok()).unwrap_or(0usize);
            cplan.push(CellPlan { lanes: num("cl"), total: num("tot"), cap: num("cap") });
            cmeas.push(CellMeasure { evlist_h0: el(ri, ci)[3], heights, one_line, more_h });
        }
        plan_rows.push(RowPlan { cells: cplan });
        // Span bars feed `collect_span_offsets` (`.evlist{margin-top:var(--cell-span-offset)}`).
        let bars = super::calspan::bar_measures(row, tt.cell_head, tt.lane_step, &fit, vw, cal_ty.size_offset);
        meas_rows.push(RowMeasure { bars, cells: cmeas });
    }
    let fits = fit_calendar(&plan_rows, &meas_rows, &fit, Some(GAP));
    calprof::mark(calprof::St::Clamp, t_clamp);
    // F3g: the seasonal-decor setting resolved ONCE per build (`off` = no placements, no item).
    let t_decor = calprof::start();
    let decor = super::decor::DecorPlan::resolve(decor_ty, table, profile, vw, rows, &fits, &meas_rows, &payload["pin"]);
    calprof::mark(calprof::St::Decor, t_decor);

    b.push_clip([chrome.port[0], chrome.port[1], chrome.port[2], chrome.port[3]]);
    // FX31b: the run every cell is built under (the cache key folds it) and the pass's table id.
    let outer_clip = b.clip(); let table_fp = calcell::table_fp(table);
    let t_emit = calprof::start();
    for (ri, row) in rows.iter().enumerate() {
        let row_y = chrome.row0_top + (ri as f64) * rh;
        // DOM class order, not the plan's sorted string: owner keys are the S2 lookup key.
        let mut row_cls: Vec<&str> = vec!["weekrow"];
        if row["cls"].as_str().unwrap_or("").split(' ').any(|c| c == "alt") { row_cls.push("alt"); }
        let rid = row["id"].as_str().unwrap_or("");
        let row_key = format!("{scroll_key}>{}", seg("div", &row_cls, Some(rid), ri));
        if let Some(s) = style_rep(table, &row_key, "div", &row_cls, &mut missing) {
            b.push_box([px0, row_y, roww, rh], s, &row_key);
        }
        for ci in 0..7 {
            let cell = &row["cells"][ci];
            let (_, _, cr) = cells_all[ri * 7 + ci];
            let cls_s = cell["cls"].as_str().unwrap_or("daycell");
            let mut cell_cls: Vec<&str> = cls_s.split(' ').filter(|c| !c.is_empty() && *c != "daycell").collect();
            cell_cls.sort_unstable();
            let today_c = cell_cls.contains(&"today");
            let last_col = ci == 6;
            let cell_day = crate::layout::calendar::cal_dates::add_days(z, week0, (ri * 7 + ci) as i64);
            let cell_key = format!("{row_key}>{}", seg("div", &[&["daycell"], cell_cls.as_slice()].concat(), None, ci));
            // FX31b: this cell's data identity — serve its remembered item run, else rebuild + remember.
            let elb = el(ri, ci);
            let ck = calcell::key(&calcell::KeyIn {
                cell, cell_day, today, row_key: &row_key, ci, cell_rect: cr,
                evlist_rel: [elb[0] - cr[0], elb[1] - cr[1], elb[2], elb[3]],
                rh, row_w: roww, tier: &fit, vw, cal: cal_ty, table_fp,
                decor_mode: decor.signature(), decor_art: decor.cell_art(ri * 7 + ci),
                heights: &fits[ri][ci].heights, fit: &fits[ri][ci], outer_clip,
            });
            let start = b.len();
            let hit = cells.serve(ck, &mut b);
            calprof::cell(hit);
            if hit { continue; }
            if let Some(s) = super::daystate::cell_style(table, &cell_key, &[&["daycell"], cell_cls.as_slice()].concat(), &mut missing) {
                b.push_box([px0 + cr[0], cr[1], cr[2], cr[3]], &s, &cell_key);
                // F3g: the decal is `z-index:0` INSIDE the cell — on the cell box, under `.dnum`/`.evlist`.
                decor.paint_cell(&mut b, ri * 7 + ci, [px0 + cr[0], cr[1], cr[2], cr[3]], s.border_width[1], s.border_width[2], &cell_key);
            }
            // dnum chrome: day number (+7px pill padding when today) and the weather chip
            let dnum_key = format!("{cell_key}>{}", seg("div", &["dnum"], None, 0));
            let dwrap_key = format!("{dnum_key}>{}", seg("span", &["dwrap"], None, 0));
            let d_key = format!("{dwrap_key}>{}", seg("span", &["d"], None, 0));
            let has_wx = cell["dnum"]["chip"].is_object();
            let wx_key = format!("{dnum_key}>{}", seg("span", &["wx"], None, 1));
            let d_st = super::daystate::daynum_style(table, &d_key, &cell_cls, &mut missing).or_else(|| style_rep(table, &dwrap_key, "span", &["dwrap"], &mut missing).cloned());
            if let Some(ds) = d_st {
                let day = face(rp, &ds.font.family, ds.font.weight.parse().unwrap_or(700), ds.font.size);
                let week = face(rp, MONO_VAR_STACK, 700, 12.5); // weight 700: what tests/layout_cal_wx_boxes.rs:116 gates the .weeknum rect with (CSS font-weight:700)
                let wx_f = face(rp, MONO_VAR_STACK, 600, 16.0);
                let dtext = cell["d"].as_str().unwrap_or("");
                let wxv: Option<(f64, f64)> = if has_wx { wx_chip(z, &wx, cell_day) } else { None };
                let chip_txt: Option<(String, String)> = wxv.map(|(hi, lo)| (format!("{hi:.0}°"), format!("{hi:.0}°/{lo:.0}°")));
                let dci = day_chrome(
                    &crate::layout::calendar::cal_wx_geom::DayChromeIn {
                        cell: R { x: cr[0], y: cr[1], w: cr[2], h: cr[3] },
                        last_col, today: today_c, d_text: dtext,
                        weeknum_text: cell["wn"].as_str(),
                        chip: chip_txt.as_ref().map(|(a, b)| (a.as_str(), b.as_str())),
                    },
                    &day, &week, &wx_f,
                );
                if today_c
                    && let Some(s) = super::daystate::daynum_style(table, &d_key, &cell_cls, &mut missing) {
                        b.push_box([px0 + dci.d.x, dci.d.y, dci.d.w, dci.d.h], &s, &d_key);
                    }
                let dx = px0 + dci.d.x + if today_c { 7.0 } else { 0.0 };
                b.push_text([dx, dci.d.y, dci.d.w, dci.d.h], dtext, &ds, rp, &d_key);
                if let (Some(wr), Some(wl)) = (dci.weeknum, cell["wn"].as_str()) { super::weeknum::push(&mut b, rp, table, wr, px0, wl, &dwrap_key); }
                if let (Some(wr), Some((hi, _)), Some((_, lo_n))) = (dci.wx, chip_txt.as_ref(), wxv) {
                    b.push_clip([px0 + wr.x, wr.y, wr.w, wr.h]);
                    if let Some(s) = style_rep(table, &format!("{wx_key}>{}", seg("b", &[], None, 0)), "b", &[], &mut missing) {
                        b.push_text([px0 + wr.x, wr.y, wr.w, wr.h], hi, s, rp, &format!("{wx_key}>b[0]"));
                    }
                    if let Some(s) = style_rep(table, &wx_key, "span", &["wx"], &mut missing) {
                        let bx = dci.wx_b.map_or(0.0, |x| x.w);
                        let tail = format!("/{lo_n:.0}°");
                        b.push_text([px0 + wr.x + bx, wr.y, (wr.w - bx).max(1.0), wr.h], &tail, s, rp, &wx_key);
                    }
                    b.pop_clip();
                }
            }
            // event chips
            let evlist_key = format!("{cell_key}>{}", seg("div", &["evlist"], None, 1));
            for (j, ev) in cell["evs"].as_array().into_iter().flatten().enumerate() {
                if !fits[ri][ci].vis.get(j).copied().unwrap_or(true) { continue; }
                let h = fits[ri][ci].heights[j]; let one_line = h < meas_rows[ri].cells[ci].heights[j];
                // `.weekrow .daycell .evlist{margin-top:var(--cell-span-offset,0px)}` (`calendar.css:135`):
                // a cell crossed by span bars starts its list under the span stack (`fits[..].offset`).
                let off = fits[ri][ci].offset;
                let y = el(ri, ci)[1] + off + fits[ri][ci].heights[..j].iter().map(|v| v + GAP).sum::<f64>();
                let (x, w) = (el(ri, ci)[0], el(ri, ci)[2]);
                let pcls: Vec<&str> = ev["cls"].as_str().unwrap_or("ev").split(' ').filter(|c| !c.is_empty()).collect();
                let group = pcls.contains(&"appcalgroup"); let mut key_cls: Vec<&str> = vec!["ev"];
                for c in pcls.iter().filter(|c| **c != "ev" && **c != "appcalgroup") { key_cls.push(c); }
                if group { key_cls.push("appcalgroup"); }
                let kids: Vec<&str> = ev["kids"].as_array().map(|a| a.iter().map(|k| k.as_str().unwrap_or("")).collect()).unwrap_or_default();
                let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| &k[2..]);
                let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| &k[7..]).unwrap_or("");
                let chip_key = format!("{evlist_key}>{}", seg("div", &key_cls, None, j));
                // The uid the chip stands for; groups are not events (1.5.26: `calendar-grid-rows.js:120`).
                let chip_uid = if group { None } else { uids.chip(crate::layout::calendar::cal_dates::day_diff(z, today, cell_day), title, time) };
                let own = evuid::ChipOwn::new(ev, group); // `~g<owner>` for a group chip, else none
                let chip_own = own.mark(&chip_key, chip_uid);
                let chip_st = super::calchip_holiday::chip_style(table, &chip_key, "div", &key_cls, &mut missing); if let Some(s) = &chip_st {
                    // `.ev` border-left colour is per-event DATA: the plan's chip carries `blc`
                    // (`ev.cal.color || var(--accent)`, groups: the row colour), so an explicit
                    // colour overrides the table's representative; `var(…)` stays on the table.
                    let mut st = s.clone();
                    if let Some(c) = ev["blc"].as_str().or_else(|| ev["color"].as_str()).filter(|c| !c.contains("var(")) {
                        st.border_color[3] = c.trim().to_string();
                    }
                    b.push_box([px0 + x, y, w, h], &st, &chip_own);
                }
                let (cx, top) = (px0 + x + EV_BORDER_L + EV_PAD_H, y + EV_PAD_V);
                let content_w = w - EV_BORDER_L - 2.0 * EV_PAD_H;
                // `.ev.appcalgroup` is a flex row: the title takes what the hint leaves +6px gap.
                let hint = if group { kids.iter().find_map(|k| k.strip_prefix("appgroup-hint:")) } else { None };
                let hint_key = format!("{chip_key}>{}", seg("span", &["appgroup-hint"], None, 1));
                let hint_st = if hint.is_some() { style_rep(table, &hint_key, "span", &["appgroup-hint"], &mut missing) } else { None };
                let hint_w = match (hint, hint_st) {
                    (Some(t), Some(s)) => run_w(t.chars().count(), &face(rp, &s.font.family, s.font.weight.parse().unwrap_or(700), s.font.size), s.font.letter_spacing as f32),
                    _ => 0.0,
                };
                let title_content_w = if group { (content_w - hint_w - 6.0).max(1.0) } else { content_w };
                let et_idx = if time.is_some() { 1 } else { 0 };
                // `@media (max-width:1500px)` (calendar.css:19-23): block `.t` above the title, the
                // title run −2px, and `.t` without its inline 5px margin (Q1/Q2, owner D52).
                let narrow = crate::layout::calendar::cal_chip::media_narrow(vw);
                let ek = format!("{chip_key}>{}", seg("span", &["etitle"], None, et_idx));
                // Q1 (owner D52): the `@media (max-width:1500px)` −2px now applies to the title run.
                let title_minus = if narrow { crate::layout::calendar::cal_chip::NARROW_TITLE_SHRINK } else { 0.0 };
                let e_st = super::calchip_pay::title_style(style_rep(table, &ek, "span", &["etitle"], &mut missing).map(|s| cal_paint.style_minus(s, cal_ty, title_minus).clone()), &chip_st, &key_cls);
                let lh = e_st.as_ref().map(|s| line_box(s.font.size)).unwrap_or(22.0);
                let mut tx = cx;
                let mut title_w = title_content_w;
                let mut title_top = top;
                let mut time_px: Option<f64> = None;
                if let Some(t) = time {
                    let tk = format!("{chip_key}>{}", seg("span", &["t"], None, 0));
                    if let Some(s) = style_rep(table, &tk, "span", &["t"], &mut missing) {
                        let tbox = line_box(s.font.size);
                        b.push_text([cx, top, content_w, if narrow { tbox } else { lh }], t, s, rp, &own.mark(&tk, chip_uid));
                        // `.t` is mono: whole-CSS-px advances (C5b), so the title starts at that width.
                        let tf = face(rp, &s.font.family, s.font.weight.parse().unwrap_or(600), s.font.size);
                        let tw = crate::layout::calendar::cal_wx_geom::run_w(t.chars().count(), &tf, s.font.letter_spacing as f32);
                        time_px = Some(s.font.size);
                        if narrow {
                            title_top = top + tbox;
                        } else {
                            tx = cx + tw + 5.0;
                            title_w = (content_w - tw - 5.0).max(1.0);
                        }
                    }
                }
                if let Some(s) = &e_st {
                    let mut width = |t: &str| rp.measure_cached(t, &s.font.family, s.font.weight.parse().unwrap_or(700), s.font.size as f32, s.font.letter_spacing as f32).width as f64;
                    let title = &*if one_line { super::paint::ellipsize(title, title_w, &mut width) } else { title.into() };
                    if width(title) <= title_w {
                        b.push_text([tx, title_top, title_w, lh], title, s, rp, &own.mark(&ek, chip_uid));
                    } else {
                        // greedy break (C5d2) at full width: the time run is a nowrap PREFIX, so
                        // only line 1 loses its width + 5px margin; lines 2+ break at the full budget.
                        let mut runs: Vec<Run> = Vec::new();
                        if !narrow
                            && let (Some(t), Some(tpx)) = (time, time_px) { runs.push(Run::time(t, tpx)); }
                        runs.push(Run::title(title, &s.font.family, s.font.size, s.font.weight.parse().unwrap_or(700)));
                        let starts = wrap_title(&runs, title_content_w, &mut |t: &str, st: &str, w: u32, px: f32, ls: f32| rp.measure_cached(t, st, w, px, ls).width as f64);
                        let chars: Vec<char> = title.chars().collect();
                        let mut xs = starts.clone();
                        xs.push(chars.len());
                        // Only the lines that fit BELOW the `.t` run may paint (narrow: one).
                        let budget_total = title_lines(h, top, title_top, lh);
                        for li in 0..(xs.len() - 1).min(budget_total) {
                            let line: String = chars[xs[li]..xs[li + 1]].iter().collect();
                            let line = line.trim_end_matches(' ');
                            let x0 = if li == 0 { tx } else { cx };
                            let wmax = if li == 0 { title_w } else { title_content_w };
                            b.push_text([x0, title_top + (li as f64) * lh, wmax, lh], line, s, rp, &own.mark(&ek, chip_uid));
                        }
                    }
                }
                if let (Some(hint), Some(s)) = (hint, hint_st) {
                    let hx = cx + content_w - hint_w - GROUP_HINT_INSET;
                    b.push_text([hx.max(cx), title_top + ((lh - 14.0) / 2.0).round(), hint_w.max(1.0), 14.0], hint, s, rp, &own.mark(&hint_key, chip_uid));
                }
            }
            // `+N more` row (Q9: the run's size follows the calendar text-size setting).
            if !fits[ri][ci].more_hidden && !fits[ri][ci].more_text.is_empty() {
                let el_more = { let e = el(ri, ci); [e[0], e[1] + fits[ri][ci].offset, e[2], e[3]] };
                super::calmore::paint_more(&mut b, rp, table, &mut missing, more_px, &faces.dm16, &evlist_key, el_more, &fits[ri][ci].heights, &fits[ri][ci].vis, &fits[ri][ci].more_text, px0);
            }
            cells.store(ck, &b.items_ref()[start..]);
        }
    }
    // S3-span: the BARS above the cells they sit over (`z-index:2`, calendar.css:120) — `calspan` owns it all.
    calprof::mark(calprof::St::Emit, t_emit); let t_bars = calprof::start();
    super::calspan::paint_bars(&mut b, rows, &super::calspan::BarCtx { roww, px0, row0_top: chrome.row0_top, rh, span_top: tt.cell_head, lane_step: tt.lane_step, tier: &fit, vw, size_offset: cal_ty.size_offset, cal: cal_ty }, z, week0, &evs, payload["events"].as_array().map(Vec::as_slice).unwrap_or(&[]), table, rp, &mut missing, &scroll_key); calprof::mark(calprof::St::Bars, t_bars);
    b.pop_clip();
    // The `#compliment` lane + the fade/snapback tail (both in `calfinish`, moved for the 400-line guard).
    let t_finish = calprof::start();
    super::calfinish::lane(&mut b, chrome, vh, lane_trim, table, &mut missing, &app);
    let out = super::calfinish::finish(b, &wrap_key, wrap_st.is_some(), chrome, table, rp, root, &mut missing);
    calprof::mark(calprof::St::Finish, t_finish); out
}

pub use super::item_census;