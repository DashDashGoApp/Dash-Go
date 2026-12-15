//! F23-3 — the FIT DOCK SHEET's kiosk seam: open it on the slot, resolve a press inside it, and
//! hand the sheet's own body back to the dashboard on close.
//!
//! 1.5.26 opens the sheet with `openDashboardFitSheet(kind)` (`js/dashboard-fit.js:231-251`): it
//! MOVES the source node into `#fitdockbody`, shows the root, pauses the UI animations, arms the
//! shared overlay auto-close and focuses `#fitdockclose`. Closing (`:252-279`) puts the same node
//! back between its original siblings and restores focus. The native slot's own rules already are
//! the rest of the contract: a tap inside the panel is consumed, a tap on `#fitdockclose` or
//! anywhere outside the panel closes it (the backdrop, `bindTap(root, e => e.target === root)` at
//! `:294`), and `Escape` closes it (`:295-298` — and ONLY it, because the sheet is the slot's one
//! surface).
//!
//! The sheet's body is REBUILT at open time from the same `DashboardData` the dashboard was built
//! from (`scene_build::fitdocksheet_body`), so it can never show a staler world than the column
//! behind it; the SCROLL OFFSET is the dock region's, moved in (and left where it was, because the
//! region is not scrolled while the sheet owns the screen).
use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::geomtype::GeomType;
use crate::data::typography::{ClockType, WxType};
use crate::data::DashboardData;
use crate::kiosk::actions::Date;
use crate::kiosk::overlay::{Overlay, OverlayKind, OverlaySlot};
use crate::kiosk::popscroll::ScrollBox;
use crate::kiosk::regions::Region;
use crate::render::{Item, Replay, Scene};
use crate::scene_build::fitdocksheet::{self as sheet, Kind};
use crate::scene_build::fitdocksheet_body;
use crate::scene_build::icons::Style as IconStyle;
use crate::scene_build::sidebar::SideIn;
use crate::scene_build::{Builder, Clock};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

/// What the caller needs back from a paint: the boxes a press is tested against.
pub struct Painted {
    pub items: Vec<std::sync::Arc<Item>>,
    pub geom: sheet::Geom,
    /// The body's `scrollHeight` minus its client height (0 = nothing to scroll).
    pub content_h: f64,
}

/// One sheet for `kind` at `vp`, built from `data` (`table` must exist — the surface paints themed).
pub fn build(
    kind: Kind, data: &DashboardData, z: &Zone, today: Date, vp: (f64, f64), table: &StyleTable,
    rp: &mut Replay, _base: &Scene, scroll_top: f64,
) -> Option<(Painted, Option<ScrollBox>)> {
    let today_ms = z.utc_from_local_pick(today.y as i64, today.m as i64, today.d as i64, 12, 0, 0, false);
    let day = format!("{:04}-{:02}-{:02}", today.y, today.m, today.d);
    let events: Vec<Value> = crate::kiosk::scene::chip_events(data, z, today_ms);
    let clock = Clock::default();
    let inp = SideIn {
        pinned_day: &day,
        events: &events,
        wx: &data.weather.raw,
        aqi: &data.aqi.raw,
        clock: &clock,
        ct: ClockType::from_settings(&data.settings),
        wt: WxType::from_settings(&data.settings),
        cal: CalType::from_settings(&data.settings),
        geom: GeomType::from_settings(&data.settings),
        icon_style: IconStyle::parse(data.settings.weather_icon_style()),
        show_uv: data.settings.show_uv,
        show_aqi: data.settings.show_aqi,
        profile: &data.settings.profile,
    };
    let tk = sheet::Tokens::of(table);
    // The h2's line box at the clamp's resolved font size (the CSS clamp is a FONT size).
    let fs = sheet::title_fs(vp.0);
    let m = rp.measure_cached("X", sheet::SANS, sheet::TITLE_WEIGHT, fs as f32, 0.0);
    let g = sheet::geom(vp.0, vp.1, (m.ascent + m.descent) as f64);
    // The vacated area is NOT painted here: the open sheet tells the frame which node it moved
    // (`Overlay::with_moved`), and the base pass then paints none of that subtree while the region's
    // content layer is held back (`surfpaint::base_scene` / `layers::paint_damage`). That is 1.5.26's
    // own picture — the element left the sidebar — instead of an opaque box over a stale raster.
    let mut items: Vec<std::sync::Arc<Item>> = Vec::new();
    let mut b = Builder::new(vp.0, vp.1);
    sheet::chrome(&mut b, kind, &g, &tk, rp);
    let mut missing = Vec::new();
    let body = fitdocksheet_body::paint(&mut b, g.body, kind, &inp, z, today_ms, table, &tk, rp, &mut missing);
    items.extend(b.into_items());
    let scroll = (body.content_h > g.body[3] + 0.5).then(|| ScrollBox {
        body: [g.body[0] as f32, g.body[1] as f32, g.body[2] as f32, g.body[3] as f32],
        content_h: body.content_h as f32,
        base: 0.0,
        offset: scroll_top.clamp(0.0, (body.content_h - g.body[3]).max(0.0)) as f32,
        key: sheet::source_key(kind), // `popscroll` appends the `>` (the subtree prefix)
    });
    Some((Painted { items, geom: g, content_h: body.content_h }, scroll))
}

/// Present `kind` in the slot. False when the surface could not be built (no style table).
#[allow(clippy::too_many_arguments)]
pub fn open(
    kind: Kind, slot: &mut OverlaySlot, regs: &[Region], data: &DashboardData, z: &Zone, today: Date,
    vp: (f64, f64), table: Option<&StyleTable>, base: &Scene, rp: &mut Replay,
) -> bool {
    let Some(table) = table else { return false };
    let top = dock_scroll_top(regs, kind);
    let Some((p, scroll)) = build(kind, data, z, today, vp, table, rp, base, top) else { return false };
    let mut o = Overlay::new(OverlayKind::FitDockSheet, p.items, p.geom.panel).with_dismiss(Some(p.geom.close));
    if let Some(s) = scroll {
        o = o.with_body_scroll(s);
    }
    slot.open(o);
    true
}

/// The dock region's live `scrollTop` — what the sheet opens at (the node's own scroll, moved).
pub fn dock_scroll_top(regs: &[Region], kind: Kind) -> f64 {
    let name = if kind == Kind::Agenda { "agenda" } else { "wx14" };
    regs.iter().find(|r| r.name == name).map(|r| r.scroller.top()).unwrap_or(0.0)
}

/// One release inside the presented sheet: a press on a MOVED ROW opens that row's own surface,
/// exactly as the docked row would (this is the handler identity the move buys). True = consumed.
///
/// The row families are the two the sheet can carry: `div.wxday` -> the weather-day popup and
/// `div.agev` -> the event popup. A press that is not on a row is left to the slot (the close
/// control, the backdrop, or a plain inside tap).
pub fn rows(
    slot: &mut OverlaySlot, x: f64, y: f64, base: &Scene, data: &DashboardData, z: &Zone,
    table: Option<&StyleTable>, rp: &mut Replay,
) -> bool {
    let Some(o) = slot.active().filter(|o| o.kind() == OverlayKind::FitDockSheet && !o.on_close(x, y)) else {
        return false;
    };
    let painted = o.painted();
    let Some(key) = key_at(&painted, x, y) else { return false };
    let sc = base.with_items(painted);
    match crate::kiosk::actions::resolve_in_sheet(&sc, &key) {
        Some(crate::kiosk::actions::Action::WeatherDayPopup { index }) => {
            crate::kiosk::wxpop::open(slot, data, index, z, table, base, rp);
            true
        }
        Some(crate::kiosk::actions::Action::AgendaEventPopup { uid, .. }) => {
            crate::kiosk::evtap::open(slot, data, &uid, z, table, base, rp);
            true
        }
        _ => false,
    }
}

/// The owner key of the MOVED ROW under `(x, y)` inside the presented sheet, if any. Rows are what
/// the sheet can act on (`div.wxday` -> the weather-day popup, `div.agev` -> the event popup); the
/// topmost painted box wins, so an overlap resolves the way the picture reads.
pub fn key_at(items: &[std::sync::Arc<Item>], x: f64, y: f64) -> Option<String> {
    items.iter().rev().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !(o.contains("div.wxday") || o.contains("div.agev")) {
            return None;
        }
        let [x0, y0, x1, y1] = it.bbox;
        (x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64).then(|| o.to_string())
    })
}
