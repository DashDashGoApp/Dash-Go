//! V4 feed — calendar surfaces on the dash scenes (crops 1 week-rows, 2 event-chips +N more).
//!
//! Rust inputs: `build_calendar_plan` (plan = rows/cells/candidates), `cal_geom` (fr tracks,
//! row height, evlist box), `cal_clamp` heights (T2 Measure seam) and `cal_fit` (autofit vis).
//! Anchors from the scene: the painted `#calscroll` rect (scroll port) with the app's
//! home-scroll offset (scrollTop = weeks_above * row-height — the same seam layout_cal_boxes
//! pins); everything else is computed. Page placement = port rect + model geometry, exactly
//! what the cal box gates compare modulo the port origin.
use super::feed::*;
use crate::layout::calendar::cal_chip::{ChipFaces, ChipKind, chip_content_w};
use crate::layout::calendar::cal_clamp::{Chip as ClampChip, ClampCtx, chip_clamp};
use crate::layout::calendar::cal_fit::{CellFit, CellMeasure, CellPlan, RowMeasure, RowPlan, fit_calendar};
use crate::layout::calendar::cal_geom::{evlist_box, fr_edges, fr_tracks, row_height, tier_tokens};
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::calendar::{PlanConfig, build_calendar_plan};
use std::cell::RefCell;
use crate::render::Replay;
use crate::render::fontpresets::preset_stacks;
use crate::time::tz::Zone;
use serde_json::Value;

/// evlist flex `gap` (rowGap): the C5d3a gate pins it at 3.0px at both tiers.
const GAP: f64 = 3.0;

pub struct CalModel {
    pub tier: String,
    pub rh: f64,
    /// row index -> (x,y,w,h) rects, port-absolute (port origin added later).
    pub rows: Vec<Rect>,
    /// (row, col) -> cell rect (port-absolute).
    pub cells: Vec<((usize, usize), Rect)>,
    /// (row, col) -> evlist origin (port-absolute) + width.
    pub evlists: Vec<((usize, usize), Rect)>,
    /// (row, col) -> visible chips (rect port-absolute, model stacking) — paint order.
    pub chips: Vec<((usize, usize), Vec<(Rect, bool /*has rect painted*/, usize /*candidate idx*/)>)>,
    pub plan_rows: Vec<Value>,
}

pub fn calendar_model(scene: &Scene, payload: &Value, z: &Zone, rp: &RefCell<Replay>, port: Rect, scroll_top: f64, first_day: u64) -> CalModel {
    calendar_model_at(scene, payload, z, rp, port, scroll_top, first_day, None)
}

/// [`calendar_model`] with the Q1 narrow title shrink overridden (`None` = the shipped media rule).
/// The capture-parity gates pass `Some(0.0)` so they keep measuring the model against a 1.5.26
/// rendering at 1.5.26's own typography; the shipped `Some(2.0)`/`None` path is the product.
pub fn calendar_model_at(scene: &Scene, payload: &Value, z: &Zone, rp: &RefCell<Replay>, port: Rect, scroll_top: f64, first_day: u64, title_minus: Option<f64>) -> CalModel {
    let (w, _h) = scene.viewport();
    let fit = sb_fit(w, _h);
    let tt = tier_tokens(&fit);
    // F3b-4c: the JS-replay/capture parity path renders the SHIPPED defaults, so the preference
    // here is `GeomType::default()` — the same 210 the fixtures were captured with.
    let rh = row_height(&tt, crate::data::geomtype::GeomType::default().row_height_px);
    let today = pin_today(z, payload["pin"].as_array().unwrap());
    let evs = cal_events(z, today, payload["events"].as_array().unwrap());
    // `firstDayOfWeek` (`config-defaults.js:32`) rotates the week grid; this feed models the
    // SHIPPED-default capture, so its callers pass the default 0 (see the GeomType note above).
    let plan = build_calendar_plan(z, today, &PlanConfig { weeks_above: 2, weeks_below: 3, first_day_of_week: (first_day % 7) as i64, show_iso: false, clock24: true, span_top: tt.cell_head as i64, lane_step: tt.lane_step as i64 }, &evs);
    let rows = plan["rows"].as_array().unwrap();

    // Scroll port geometry: rows tile at rh; home scroll pins the current week (plan row 2) at
    // the port top; row width = the port client width (no scrollbar: overlay/hidden).
    let roww = port[2];
    let trackw = fr_tracks(roww, 7);
    let edges = fr_edges(0.0, &trackw);
    let mut m = CalModel { tier: fit, rh, rows: vec![], cells: vec![], evlists: vec![], chips: vec![], plan_rows: rows.clone() };
    for i in 0..rows.len() {
        // Scroll anchor: WebKit's scrollTop is runtime state the layout modules do not own; the
        // feed anchors the model's row stack on the first rendered row's captured top (both dash
        // scenes: row 0 pins to the port top). Row ORDER and geometry stay 100% Rust-side.
        m.rows.push([0.0, scroll_top - port[1] + (i as f64) * rh, roww, rh]);
    }
    for (ri, row) in rows.iter().enumerate() {
        for (ci, _cell) in row["cells"].as_array().unwrap().iter().enumerate() {
            let r = m.rows[ri];
            let cr = [edges[ci], r[1], trackw[ci], rh - 1.0]; // border-bottom 1px
            m.cells.push(((ri, ci), cr));
            let (ex, ey, ew, _eh) = evlist_box(cr[0], cr[1], cr[2], cr[3], tt.cell_head, ci < 6);
            m.evlists.push(((ri, ci), [ex, ey, ew, cr[3] - tt.cell_head - 4.0]));
        }
    }

    // Chip heights via cal_clamp, visibility via the composed fit pipeline (no span bars in
    // these scenes -> offsets 0; evlist clientHeight = cell_h - head - 4).
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    // Q9 (owner D52): the `.more` row measures at 16px + the calendar size offset.
    let more_px = crate::layout::calendar::cal_chip::more_font_px(0.0);
    let mm = rp.borrow_mut().measure("0", MONO_VAR_STACK, 500, more_px as f32, 0.0);
    let faces = ChipFaces { dm16: FaceAt { adv: mm.width, ascent: mm.ascent, descent: mm.descent, line_gap: mm.line_gap } };
    let more_h = crate::layout::calendar::cal_chip::chip_height(ChipKind::More, &m.tier, w, 0.0, &faces);
    let (sans, _) = preset_stacks("default");
    let mut plan_rows_in: Vec<RowPlan> = Vec::new();
    let mut meas_rows_in: Vec<RowMeasure> = Vec::new();
    let mut cand_h: Vec<Vec<Vec<f64>>> = Vec::new();
    for (ri, row) in rows.iter().enumerate() {
        let cells = row["cells"].as_array().unwrap();
        let mut cplan = Vec::new();
        let mut cmeas = Vec::new();
        let mut crow_h = Vec::new();
        for (ci, cell) in cells.iter().enumerate() {
            let el = m.evlists[ri * 7 + ci].1;
            let budget = chip_content_w(el[2]);
            let minus = title_minus.unwrap_or_else(|| crate::layout::calendar::cal_chip::media_shrink(w));
            let ctx = ClampCtx { tier: &m.tier, viewport_w: w, size_offset: 0.0, budget, title_stack: sans, weight: 700, faces: &faces, title_minus: minus };
            let mut heights = Vec::new();
            for ev in cell["evs"].as_array().unwrap() {
                let kids: Vec<&str> = ev["kids"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| k[7..].to_string()).unwrap_or_default();
                let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| k[2..].to_string()).unwrap_or_default();
                let kind = if ev["cls"].as_str().unwrap_or("").contains("appcalgroup") { ChipKind::Group } else if time.is_empty() { ChipKind::AllDay } else { ChipKind::TimeTitle };
                heights.push(chip_clamp(&ClampChip { kind, title: title.as_str(), time: time.as_str() }, &ctx, &mut measure).height);
            }
            let h0 = el[3]; // clientHeight at offset 0 (integer px at both tiers)
            cplan.push(CellPlan { lanes: cell["cl"].as_str().unwrap_or("").parse().unwrap_or(0), total: cell["tot"].as_str().unwrap_or("").parse().unwrap_or(0), cap: cell["cap"].as_str().unwrap_or("").parse().unwrap_or(0) });
            cmeas.push(CellMeasure { evlist_h0: h0, heights: heights.clone(), one_line: vec![], more_h });
            crow_h.push(heights);
        }
        plan_rows_in.push(RowPlan { cells: cplan });
        meas_rows_in.push(RowMeasure { bars: vec![], cells: cmeas });
        cand_h.push(crow_h);
    }
    let fits: Vec<Vec<CellFit>> = fit_calendar(&plan_rows_in, &meas_rows_in, &m.tier, Some(GAP));
    for (ri, row) in rows.iter().enumerate() {
        for (ci, cell) in row["cells"].as_array().unwrap().iter().enumerate() {
            let el = m.evlists[ri * 7 + ci].1;
            let vis = &fits[ri][ci].vis;
            let mut y = el[1];
            let mut out = Vec::new();
            let nc = cell["evs"].as_array().unwrap().len();
            for j in 0..nc {
                let v = vis.get(j).copied().unwrap_or(true);
                let h = cand_h[ri][ci][j];
                if v {
                    // x inset 4px; w = cell_w - 8 - border_right(1 on cols 0..5) — CSS, cal_boxes-proven.
                    out.push(([el[0], y, el[2], h], true, j));
                    y += h + GAP;
                }
            }
            m.chips.push(((ri, ci), out));
        }
    }
    m
}

/// crop 1: week-row + day-cell rects. Anchor: painted #calscroll border box.
pub fn feed_calendar_week(scene: &Scene, m: &CalModel, port: Rect, row_paths: Vec<String>, cell_paths: Vec<((usize, usize), String)>) -> SurfaceFeed {
    let mut boxes = Vec::new();
    let mut skipped = 0usize;
    for (i, p) in row_paths.iter().enumerate() {
        let r = m.rows[i];
        if scene.rect_at(p).is_some() {
            boxes.push(FeedBox { owner: p.clone(), class: "weekrow", old: None, new: [port[0] + r[0], port[1] + r[1], r[2], r[3]] });
        } else {
            skipped += 1; // row painted nothing (offscreen/culled): nothing in the scene to move
        }
    }
    for ((ri, ci), p) in cell_paths {
        let r = m.cells.iter().find(|(k, _)| *k == (ri, ci)).map(|(_, v)| *v).expect("cell model");
        if scene.rect_at(&p).is_some() {
            boxes.push(FeedBox { owner: p, class: "daycell", old: None, new: [port[0] + r[0], port[1] + r[1], r[2], r[3]] });
        } else {
            skipped += 1;
        }
    }
    let mut left_out = vec![
        ("#calhead + .dow-full", "calendar chrome: not boxed by the feed (C5b wx fixture gate, not scene-joined)"),
        (".dnum / .wx / span.d", "font-metric text boxes: cal_boxes gates these as bounds only, no exact rect model"),
        (".evlist", "paints nothing (transparent); its box feeds the chip stacking but substituting it would only move inherited text by the same delta"),
    ];
    if skipped > 0 {
        left_out.push((".daycell(unpainted)", "some cells painted no rect item in this scene; no anchor, left at WebKit position"));
    }
    SurfaceFeed { surface: "calendar_week", boxes, left_out }
}

/// crop 2: visible event-chip rects. Anchor: painted #calscroll border box.
pub fn feed_chips(scene: &Scene, m: &CalModel, port: Rect, chip_paths: Vec<((usize, usize), Vec<String>)>) -> SurfaceFeed {
    let mut boxes = Vec::new();
    for ((ri, ci), paths) in chip_paths {
        let Some((_, vis)) = m.chips.iter().find(|(k, _)| *k == (ri, ci)) else { continue };
        for (n, p) in paths.iter().enumerate() {
            let Some((r, _, _)) = vis.get(n) else { continue }; // hidden candidates paint nothing
            if scene.rect_at(p).is_none() {
                continue; // scene says this candidate paints nothing (display:none) — WebKit-culled
            }
            boxes.push(FeedBox { owner: p.clone(), class: "chip", old: None, new: [port[0] + r[0], port[1] + r[1], r[2], r[3]] });
        }
    }
    SurfaceFeed {
        surface: "event_chips",
        boxes,
        left_out: vec![
            ("hidden .ev candidates", "display:none — paint nothing; autofit visibility proven by layout_cal_autofit_e2e (>=99% cells, misses in the 2px band)"),
            (".more (+N more) row", "paints nothing (text only); cal_fit models its text/hidden state, not a scene-joinable rect"),
            (".t / .etitle / .appgroup-hint", "chip inner spans: C5d1 gates their sub-rects against the chip fixture, not the scene"),
        ],
    }
}

/// `sb_sizes` tier for the calendar: the sidebar module owns the tier function.
pub fn sb_fit(w: f64, h: f64) -> String {
    crate::layout::sidebar_geom::sb_sizes(w, h, crate::data::geomtype::DEFAULT_SIDEBAR_WIDTH_PX).fit
}

pub fn calendar_port(scene: &Scene, app: &str) -> Rect {
    let wrap = scene.find_desc(app, "section", &[], Some("calwrap")).expect("#calwrap in scene");
    let head = scene.kid(&wrap, "div", &[], Some("calhead")).expect("#calhead in scene");
    let wr = scene.rect_at(&wrap).expect("#calwrap paints");
    let hr = scene.rect_at(&head).expect("#calhead paints");
    [wr[0], hr[1] + hr[3], wr[2], wr[3] - (hr[1] + hr[3] - wr[1])]
}
/// #calscroll paints NO rect item in any capture, so the port anchors on calwrap + calhead.
pub fn port_rect(scene: &Scene, app: &str) -> Rect {
    calendar_port(scene, app)
}
