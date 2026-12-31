//! S3b — the SIDEBAR column (`#sidebar` → `#agenda` with `#clock` + `#agendalist`, `#weather`
//! with `#wxnow` + `#wx14`): the second grid cell of the dashboard.
//!
//! Boxes come from C7c `sidebar_layout` (the same model the C7c gate proves against WebKit), the
//! clock digits' line box from `clock_height`'s rule (`floor(min(82, (sw-40)/4.3))` on a
//! `line-height:1` box), text from T2 measurement, paint from the S2 table.
//!
//! Runtime seams: the clock TEXT is passed in (`Clock`), so the test pins it to the payload's
//! time and the kiosk passes the live wall clock; `#sidebar` sits at `vw - sidebarwidth`.
//!
//! G2 (section refresh): the column is ONE shared geometry pass (`sidebar_geom`: content trees,
//! box model, measured heights — everything the paint sections consume, computed once) plus four
//! paint sections that each push their own item run into a caller-owned [`Builder`], in the exact
//! order the whole-column build pushed them: `side` (`#sidebar` + `#agenda` section boxes),
//! `clock` (`#clock` boxes + the clock runs), `agenda` (`#agendalist` box + agenda rows),
//! `weather` (`#weather` box, `#wxnow`, `#wx14`). `scene_build::sections` fingerprints the
//! geometry outputs each section reads and rebuilds only the changed runs; `build_sidebar` keeps
//! the one-call whole-column entry point (it is those four section calls, in order).
use std::cell::RefCell;

use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::typography::{ClockType, WxType};
use crate::layout::calendar::agenda::render_agenda;
use crate::layout::calendar::agenda_geom::{agenda_boxes, line122, time_fonts, AgendaFaces, AgendaSizes, GeomCtx};
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use crate::layout::calendar::cal_wx_geom::FaceAt;
use crate::layout::fit_dock::FitState;
use crate::layout::sidebar_geom::{sb_sizes, Classes, SbAbove, SbFaces, SidebarBoxes, WxBoxes};
use crate::layout::sidebar_wx::{Wx14Row, WxnowOut};
use crate::render::fontpresets::FontSettings;
use crate::render::Replay;
use crate::time::tz::Zone;
use crate::visual::feed::agenda_events;
use crate::visual::styles::StyleTable;

use super::agenda::{build_agenda, ListArgs};
use super::keys::seg;
use super::paint::paint_box;
use super::weather::{build_wx14, build_wxnow};
use super::{Builder, Clock};

pub struct SideIn<'a> {
    /// The pinned local day the weather tree is rendered for (`pinnedNowKey`).
    pub pinned_day: &'a str,
    /// V3-shaped chip events (the S3a calendar seam; still the agenda's own input).
    pub events: &'a [Value],
    pub wx: &'a Value,
    pub aqi: &'a Value,
    pub clock: &'a Clock,
    /// F3b-1: the settings-resolved clock typography (`data::typography::ClockType`) — the
    /// clock's sizes/weight/stack for BOTH geometry (`sidebar_geom.clock_height` via `sz.ct`)
    /// and paint (`build_clock` overrides the table style's font triple).
    pub ct: ClockType,
    /// F3b-2: the settings-resolved weather typography (`data::typography::WxType`) — the six
    /// weather TEXT sizes, the four weights and both weather stacks for BOTH geometry
    /// (`SbSizes::set_wx` + `sidebar_wx`) and paint (`scene_build::weather::WxFonts`).
    pub wt: WxType,
    /// F3b-4b: the settings-resolved calendar-event typography (`data::caltype::CalType`) —
    /// `calendarTextSize`/`calendarTextWeight`/`calendarTextFont` + `fontPreset` for BOTH agenda
    /// geometry (`AgendaSizes` size offset + the `.agtitle` wrap face/weight) and paint
    /// (`scene_build::agenda` applies `caltype_paint::etitle_style` to every title run).
    pub cal: CalType,
    /// F3b-4c: the settings-resolved GEOMETRY preferences (`data::geomtype::GeomType`) — the raw
    /// `rowHeight`/`sidebarWidth` px preferences (`settings-runtime.js:277,282-283`) that the tier
    /// clamps consume: `sidebar_width_px` sizes `#sidebar`/`#agenda`/`#agendalist`/`#wxnow`/`#wx14`
    /// (`sb_sizes` -> `SbSizes::sw`) and every agenda row box (`AgendaSizes`).
    pub geom: crate::data::geomtype::GeomType,
    /// G3: the selected `weatherIconStyle` table (`weather-icons.js:74`,
    /// `settings-runtime.js:13,44-48`), resolved in `build_dashboard`.
    pub icon_style: crate::scene_build::icons::Style,
    /// `weatherDetailMode` → the derived `CONFIG.showUV`/`CONFIG.showAQI` pair
    /// (`settings-runtime.js:260-263`). The two `#wxnow` pills are the only layout this gates
    /// (`weather-now.js:51-52`), and the `weather` fingerprint folds it.
    pub show_uv: bool,
    pub show_aqi: bool,
    /// F23-1: the display profile (`CONFIG.profile`). `lite`/`zero2`/`low` resolve the tier's
    /// CSS geometry but apply `dashboardFitBlankState` (`dashboard-fit.js:178-209`): the tier's
    /// dock/stack classes are NEVER set on that profile.
    pub profile: &'a str,
}

/// The shared sidebar geometry: everything the paint sections read, computed once per build or
/// refresh. A section that turns out clean still leaves its items untouched; the fingerprints are
/// taken over these values, so a rebuild happens exactly when a section's inputs moved.
///
/// FX31d: the pass is stored as two halves. [`SbAbove`] is the weather-FREE half (the C6b agenda
/// tree and its measured rows, the clock/`#agenda`/`#agendalist` rects, the keys); the weather half
/// is `#wxnow`'s measured box, the `#wx14` rows and the placed `#weather` rects. A weather arrival
/// whose projection moved re-places the second half only ([`SideGeom::set_weather`]) — no agenda
/// walk, no title wrap, no measure of the column above.
pub struct SideGeom {
    pub ab: SbAbove,
    /// the C7c box layout (section/column rects; drives box placement + the `wx14` gate).
    pub got: SidebarBoxes,
    /// F23-1: the RESOLVED `#app` dock/stack state this pass laid the column out with
    /// (`dashboardFitState`, or `blank` on the lite profile). F23-2 reads it for the grid.
    pub fit: FitState,
    /// `#wxnow`'s measured inner content box (same inputs as the whole-column pass).
    pub wxnow: WxnowOut,
    /// the `#wx14` row boxes (same inputs; painted only when `got.wx14.r.h > 0`).
    pub rows: Vec<Wx14Row>,
    /// the C7b weather tree `{now, strip}` this pass paints from.
    pub now_strip: Value,
    /// FX31d: the projection (`geowx::wx_key`) the placed weather boxes came from.
    pub wx_fp: u64,
}

/// Place the column for this pass's weather boxes. The class-free layout IS the C7a measure
/// (`dashboardFitMeasure`: the same reads), `dashboardFitState` resolves the classes, and the class
/// pass places the final boxes. `Classes::NONE` short-circuits to the base placement, so every
/// state that is class-free (xl/base/compact — none is dock-eligible — and every lite profile)
/// keeps the single placement it always had, byte-identically.
fn place(ab: &SbAbove, wx: &WxBoxes, _inp: &SideIn) -> (SidebarBoxes, FitState) {
    let base = ab.boxes(wx, Classes::NONE);
    let fit = base.dock.fit(ab.vw, ab.vh);
    (placed(ab, wx, &fit), fit)
}

/// The class pass of [`place`] on its own: place the column for a state the pass already
/// resolved. `Classes::NONE` IS the base placement, so a class-free state keeps it byte-identically.
fn placed(ab: &SbAbove, wx: &WxBoxes, fit: &FitState) -> SidebarBoxes {
    let classes = Classes::from_state(fit);
    if classes == Classes::NONE { ab.boxes(wx, Classes::NONE) } else { ab.boxes(wx, classes) }
}

impl SideGeom {
    /// Assemble a pass from its two halves (the above half comes from [`sidebar_above`]).
    pub fn new(ab: SbAbove, wx: WxBoxes, wx_fp: u64, now_strip: Value, inp: &SideIn) -> SideGeom {
        let (got, fit) = place(&ab, &wx, inp);
        SideGeom { ab, got, fit, wxnow: wx.now, rows: wx.rows, now_strip, wx_fp }
    }

    /// FX31d: swap in a moved projection. The above half is untouched (it cannot read the weather),
    /// so this is a re-placement, not a re-layout: the dock classes are re-resolved (a taller
    /// `#wxnow` can trip a dock threshold) and `#weather`/`#wxnow`/`#wx14` move; nothing else does.
    pub fn set_weather(&mut self, wx: WxBoxes, wx_fp: u64, inp: &SideIn) {
        let (got, fit) = place(&self.ab, &wx, inp);
        self.got = got;
        self.fit = fit;
        self.wxnow = wx.now;
        self.rows = wx.rows;
        self.wx_fp = wx_fp;
    }

    /// F23-2 capture seam: apply an explicit dock/stack class set to this pass's geometry and
    /// re-place every box for it — `dashboardFitApplyDockClasses` (`dashboard-fit.js:74-82`), the
    /// same write path the WebKit captures use to pin a state the DECISION cannot reach at a
    /// viewport (e.g. `fit-dock-sidebar` at 1000x540). Measurement-free: the above half and the
    /// weather boxes are already this pass's, so only the class-dependent rects move.
    pub fn apply_dock_classes(&mut self, fit: FitState) {
        let wx = WxBoxes { now: self.wxnow.clone(), rows: self.rows.clone() };
        self.got = placed(&self.ab, &wx, &fit);
        self.fit = fit;
    }
}

/// The weather-FREE half: content trees and every box above `#weather`. Paint-free, so a clean
/// section costs only this pass plus its fingerprints; FX31d memoises it without any weather input,
/// so a weather arrival that moves the column's lower boxes reuses it.
///
/// FX26g: `now_strip` is no longer rendered here — the caller renders the weather tree once and
/// hands it to the weather half (`sections_wx::weathered` / `sections_wx::sig_tree`).
pub fn sidebar_above(vw: f64, vh: f64, z: &Zone, today: i64, inp: &SideIn, app: &str, replay: &mut Replay) -> SbAbove {
    let rp = RefCell::new(replay);
    let mut sz = sb_sizes(vw, vh, inp.geom.sidebar_width_px);
    // F3b-1: the clock's settings-resolved typography feeds the box model through SbSizes.
    sz.ct = inp.ct;
    // F3b-2: same for the weather (also re-derives `big_fs` from the resolved `.big` clamp).
    sz.set_wx(vw, inp.wt);
    let stacks = FontSettings { font_preset: "default".into(), clock_text_font: Some("default".into()), weather_text_font: Some("default".into()), ..Default::default() }.area_stacks();

    // --- content tree (C6b agenda) ----------------------------------------------------------
    let ag_events = agenda_events(z, today, inp.events);
    // FX79: the horizon is the user's `weeksBelow` (`calendar-agenda.js:62`), resolved once per pass
    // in `GeomType::agenda_weeks_below` — the same weeks the calendar grid plans rows below the
    // current week with, so the agenda cannot disagree with the grid about the span ahead.
    let weeks_below = serde_json::json!(inp.geom.agenda_weeks_below);
    let tree = render_agenda(z, inp.geom.clock24, today, &weeks_below, &ag_events);
    let m18 = rp.borrow_mut().measure("X", MONO_VAR_STACK, 600, 18.0, 0.0);
    let ag_faces = AgendaFaces { mono18: FaceAt { adv: m18.width, ascent: m18.ascent, descent: m18.descent, line_gap: m18.line_gap } };
    // F3b-4b: the agenda rows' resolved typography (`--dash-calendar-event-*`): the size offset
    // moves `title_fs` (hence every row height and `list_lh`), the stack/weight are the wrap
    // face the title clamp measures with. The mono time column (`AgendaFaces.mono18`) never moves.
    let ctx = GeomCtx { sizes: AgendaSizes::new(&sz.fit, vw, vh, inp.geom.sidebar_width_px, inp.cal.size_offset).with_clock24(inp.geom.clock24), title_stack: inp.cal.stack, weight: inp.cal.weight, faces: &ag_faces };
    let abox = {
        // T-perf-1: memoised measurement. The title clamp probes the same prefixes of the same
        // titles every build, and a measurement is a pure function of (text, stack, weight, px,
        // ls) — `measure_cached` returns the very `TextMetrics` `measure` builds (an evicted entry
        // rebuilds byte-identically), so no box can move; what goes away is a shaping pass per
        // probe per build, which is where F3b-4b's sans title face costs its time (kerning makes
        // each probe dearer than the mono one it replaced).
        let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure_cached(text, stack, weight, px, ls).width as f64 };
        let mut cache = WrapCache::default();
        agenda_boxes(&tree, &ctx, &mut measure, &mut cache)
    };
    let list_sh = abox.iter().filter(|x| x.slot == "agday").map(|x| x.y + x.h).fold(0.0f64, f64::max) + ctx.sizes.list_pad_b;

    // --- weather-free box pieces (both clock heights + the 55/45 flex split) ----------------
    let face = |stack: &str, weight: u32, px: f64| -> FaceAt {
        let m = rp.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
        FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
    };
    let faces = SbFaces { face: &face, stack_sans: inp.wt.stack_sans, stack_display: inp.wt.stack_display, stack_mono: MONO_VAR_STACK, stack_clock: inp.ct.stack };
    let mut ab = SbAbove::geom(&sz, vw, vh, &faces, list_sh);
    ab.stacks = stacks;
    ab.tree = tree;
    ab.abox = abox;
    ab.list_lh = line122(ctx.sizes.title_fs);
    ab.cal = inp.cal;

    // --- owner keys (they only follow `app`) ------------------------------------------------
    let sb_key = format!("{app}>{}", seg("div", &[], Some("sidebar"), 0));
    let ag_key = format!("{sb_key}>{}", seg("section", &[], Some("agenda"), 0));
    let clock_key = format!("{ag_key}>{}", seg("div", &[], Some("clock"), 0));
    let list_key = format!("{ag_key}>{}", seg("div", &[], Some("agendalist"), 1));
    let w_key = format!("{sb_key}>{}", seg("section", &[], Some("weather"), 1));
    let wxnow_key = format!("{w_key}>{}", seg("div", &[], Some("wxnow"), 0));
    let wx14_key = format!("{w_key}>{}", seg("div", &[], Some("wx14"), 1));
    ab.sb_key = sb_key;
    ab.ag_key = ag_key;
    ab.clock_key = clock_key;
    ab.list_key = list_key;
    ab.w_key = w_key;
    ab.wxnow_key = wxnow_key;
    ab.wx14_key = wx14_key;
    ab
}

/// One shared geometry pass (the one-call form): the weather boxes measured ONCE, the weather-free
/// half, then the placement. `now_strip` is the tree the CALLER already rendered (`FX26g`: the
/// section fingerprint renders it, so this pass must not render it again).
pub fn sidebar_geom(vw: f64, vh: f64, z: &Zone, today: i64, inp: &SideIn, now_strip: Value, app: &str, replay: &mut Replay) -> SideGeom {
    let wx = super::geowx::wx_boxes(vw, vh, inp, &now_strip, replay);
    let wx_fp = super::geowx::wx_key(&wx);
    let ab = sidebar_above(vw, vh, z, today, inp, app, replay);
    SideGeom::new(ab, wx, wx_fp, now_strip, inp)
}

/// The `side` run: the `#sidebar` column box + the `#agenda` section box (the run that sits
/// UNDER the clock, agenda and weather paints), then the F23-3 DOCK CONTROLS (`#fitdocktabs` and the
/// two `.fitdock-inline-toggle` buttons — the only way into the fit dock sheet).
/// Inputs (G2 fingerprint): profile, viewport (`vh` sizes the column box) and `got.agenda.r.h`
/// (a flex fraction of the viewport height: viewport-derived only).
///
/// F23-2: under `fit-stack` both boxes are `display:contents` (`responsive.css:219`) — WebKit lays
/// no box, so neither is painted.
///
/// F23-3: the dock controls are NOT painted here. Each one is 1.5.26's child of a different box
/// (`#fitdocktabs` of `#clock`, the toggles of `#weather`/`#agenda`, `index.html:33-43`), so it is
/// painted by the run that paints that parent, in the parent's own order — a press resolves against
/// the TOPMOST item (`regions::hit`), and a control painted here would sit under the parent's own
/// background from a later run.
pub fn build_side_boxes(g: &SideGeom, _inp: &SideIn, b: &mut Builder, table: &StyleTable, _replay: &mut Replay, missing: &mut Vec<String>) {
    if !Classes::from_state(&g.fit).flattened() {
        paint_box(b, table, &g.ab.sb_key, "div", &[], [g.ab.col_x, 0.0, g.ab.sw, g.ab.vh], missing);
        paint_box(b, table, &g.ab.ag_key, "section", &[], [g.ab.col_x, 0.0, g.ab.sw, g.got.agenda.r.h], missing);
    }
}

/// The `clock` run: the `#clock` box, `#fitclockinfo`/`#ctime`, the `#cdate` date run, the
/// `#ctime > .hm` digits (plus a live `sup.ss` / `span.ap` when the seam carries them).
/// Inputs (G2 fingerprint): profile, viewport (sidebar width -> digit size), the clock TEXT
/// (date/time/ss/ap), the clock `ClockType` (F3b-1) and `got.clock.r.h` (the box this run sits in).
///
/// F23-2: under `fit-stack` `#clock` is the grid's row 1 — the full-width slim strip — and the
/// date/digits sit on one baseline row (`scene_build::clock_paint`).
pub fn build_side_clock(g: &SideGeom, inp: &SideIn, b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>) {
    let classes = Classes::from_state(&g.fit);
    let (x, w) = if classes.flattened() { (0.0, g.ab.vw) } else { (g.ab.col_x, g.ab.sw) };
    paint_box(b, table, &g.ab.clock_key, "div", &[], [x, 0.0, w, g.got.clock.r.h], missing);
    let sz = &g.ab.sz;
    let strip = classes.flattened().then(|| (g.ab.clock_strip_ch - sz.clock_t - sz.clock_b).max(50.0));
    // `--sans` (`#fitdocktabs button{font:800 13px/1 var(--sans)}`, `responsive.css:234`) is the
    // preset's sans slot, which `AreaStacks::calendar` always carries (`fontpresets` doc).
    super::clock_paint::paint(b, table, rp, missing, &g.ab.clock_key, g.ab.vw, x, w, sz, inp.clock, strip, g.ab.stacks.calendar);
    // F23-3: `#fitdocktabs` is `#clock`'s child (`index.html:33-36`) — painted on the clock's own
    // run, after the strip's boxes and runs (the pill sits at the strip's right end).
    super::fitdocksheet_ctl::paint_tabs(g, b, table, rp, crate::layout::sidebar_geom::clock_pad_x(&sz.fit));
}

/// The `agenda` run: the `#agendalist` box + the day/event rows (`agenda_boxes` geometry).
/// Inputs (G2 fingerprint): profile, viewport, events (the tree + the row boxes), the pinned
/// local day (the `today` slot), the resolved `CalType` (F3b-4b — the rows and title runs follow
/// it) and `got.agendalist.r` (the row run's offset/clip).
pub fn build_side_agenda(g: &SideGeom, b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, fades: &mut Vec<std::sync::Arc<crate::render::scene::Item>>) {
    // F23-2: `#agendalist{display:none}` under `fit-stack` (`responsive.css:227`).
    if Classes::from_state(&g.fit).agendalist_hidden() {
        return;
    }
    let ab = &g.ab;
    // Q16: the mono time runs paint at the per-tier clamps, not the captured base-tier 18/16.
    let (at_fs, end_fs) = time_fonts(&ab.sz.fit, ab.vw);
    paint_box(b, table, &ab.list_key, "div", &[], [ab.col_x, g.got.agendalist.r.y, ab.sw, g.got.agendalist.r.h], missing);
    build_agenda(b, table, rp, missing, &ab.tree, &ab.abox, &ListArgs { list_key: &ab.list_key, panel_key: &ab.ag_key, ox: ab.col_x, oy: g.got.agendalist.r.y, h: g.got.agendalist.r.h, title_lh: ab.list_lh, at_fs, end_fs, cal: &ab.cal }, fades);
    // F23-3: `#fitdock-weather-compact` is `#agenda`'s LAST child (`index.html:39`) — after the rows.
    super::fitdocksheet_ctl::paint_compact_toggle(g, b, table, rp, crate::layout::sidebar_geom::clock_pad_x(&g.ab.sz.fit));
}

/// The `weather` run: the `#weather` section box, `#wxnow` (tokens + UV/AQI pills) and the
/// `#wx14` strip (rows + its `::after` fade block, gated on `got.wx14.r.h > 0`).
/// Inputs (G2 fingerprint): profile, viewport, the raw `wx` + `aqi` payloads, the pinned local
/// day (`pinnedNowKey`), the icon style, and `got.weather.r` / `got.wxnow.r` / `got.wx14.r`.
pub fn build_side_weather(g: &SideGeom, inp: &SideIn, b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, fades: &mut Vec<std::sync::Arc<crate::render::scene::Item>>) {
    // F23-2: `#weather{display:none}` under `fit-dock-sidebar` (not stacked) and under
    // `fit-stack` (`responsive.css:209,227`) — the section and `#wxnow`/`#wx14` inside it lay no
    // box, so nothing is painted (the dock sheet is where F23-3 shows them).
    if Classes::from_state(&g.fit).weather_hidden() {
        return;
    }
    let ab = &g.ab;
    paint_box(b, table, &ab.w_key, "section", &[], [ab.col_x, g.got.weather.r.y, ab.sw, g.got.weather.r.h], missing);
    // F23-3: `#fitdock-weather-toggle` is `#weather`'s FIRST child (`index.html:43`) — after the
    // section's own background and before `#wxnow`.
    super::fitdocksheet_ctl::paint_forecast_toggle(g, b, table, rp, crate::layout::sidebar_geom::clock_pad_x(&g.ab.sz.fit));
    build_wxnow(b, table, rp, missing, &g.now_strip["now"], &g.wxnow, g.got.wxnow.r.x, g.got.wxnow.r.y, &ab.wxnow_key, inp.wx, inp.icon_style, &ab.sz.wt, ab.sz.big_fs);
    if g.got.wx14.r.h > 0.0 {
        paint_box(b, table, &ab.wx14_key, "div", &[], [g.got.wx14.r.x, g.got.wx14.r.y, g.got.wx14.r.w, g.got.wx14.r.h], missing);
        let clip = [g.got.wx14.r.x, g.got.wx14.r.y, g.got.wx14.r.w, g.got.wx14.r.h];
        build_wx14(b, table, rp, missing, &g.now_strip["strip"], &g.rows, g.got.wx14.r.x, g.got.wx14.r.y, clip, &format!("{}>", ab.wx14_key), inp.wx, inp.icon_style, &ab.sz.wt);
        let wbot = g.got.weather.r.y + g.got.weather.r.h;
        // The `#wx14` pane edge: the same Balanced-tier mask as the agenda list (see there) — the
        // fade belongs to the STRIP, not to a `::after` overlay (the Lite one is gone with the tier).
        let wr = [g.got.wx14.r.x, wbot - super::fades::AGENDA_FADE_H, g.got.wx14.r.w, super::fades::AGENDA_FADE_H];
        if let Ok(ps) = table.for_owner(&ab.w_key)
            && let Some(f) = super::fades::mask_fade([b.vp[0], b.vp[1], b.vp[2], b.vp[3]], wr, &ps.background_color, &ab.wx14_key) {
                fades.push(f);
            }
    }
}

/// Build `#sidebar` and everything inside it in one pass: the four section runs, in order.
/// `app` is the `#app` owner key.
#[allow(clippy::too_many_arguments)]
pub fn build_sidebar(b: &mut Builder, vw: f64, vh: f64, z: &Zone, today: i64, inp: &SideIn, app: &str, table: &StyleTable, replay: &mut Replay, missing: &mut Vec<String>, fades: &mut Vec<std::sync::Arc<crate::render::scene::Item>>) {
    let g = sidebar_geom(vw, vh, z, today, inp, super::sections_wx::weathered(inp), app, replay);
    build_sidebar_geom(&g, inp, b, table, replay, missing, fades);
}

/// F23-2: paint the column from a geometry pass the caller already resolved. The dashboard uses
/// this because the resolved classes change the `#app` grid template — the calendar column has to
/// be laid out AFTER the strip is known, so the pass cannot be buried in `build_sidebar`.
#[allow(clippy::too_many_arguments)]
pub fn build_sidebar_geom(g: &SideGeom, inp: &SideIn, b: &mut Builder, table: &StyleTable, rp: &mut Replay, missing: &mut Vec<String>, fades: &mut Vec<std::sync::Arc<crate::render::scene::Item>>) {
    build_side_boxes(g, inp, b, table, rp, missing);
    build_side_clock(g, inp, b, table, rp, missing);
    build_side_agenda(g, b, table, rp, missing, fades);
    build_side_weather(g, inp, b, table, rp, missing, fades);
}
