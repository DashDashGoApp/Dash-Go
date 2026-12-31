//! F23-3 — the MOVED source inside `#fitdockbody`.
//!
//! `openDashboardFitSheet` moves the DOM node (`body.replaceChildren(source)`, `dashboard-fit.js:
//! 239`) and the browser re-lays it out at the panel's width. Native has no DOM, so the same move is
//! expressed as: the source's own MODELS are re-laid out at `#fitdockbody`'s box by the SAME section
//! painters the sidebar uses (`build_agenda`, `build_wxnow`, `build_wx14`) under the SAME owner-key
//! tokens (`div#agendalist`, `div.agev`, `div#wx14`, `div.wxday`, …), so a tap inside the sheet
//! resolves to the same [`crate::kiosk::actions::Action`] a tap in the docked column resolves to.
//!
//! What makes this a MOVE and not a clone, in native terms:
//! * the DATA is the sidebar pass's own input (`SideIn`: the same events, the same weather payload,
//!   the same resolved typography) — one source, no refetch, no second cache;
//! * the SCROLL OFFSET is carried in and back out (`kiosk::sheet_route` moves the dock region's
//!   `scrollTop` into the sheet's port and returns it on close);
//! * the reflow is the sheet's: at 1000x540 the capture's `div.wxday` rows are 758x65 in the sheet
//!   against 260x42.5 docked, and `#agendalist` is 758x2225.
//!
//! Day limit: while the sheet is open `dashboardFitWeatherDayLimit()` returns 0 (`dashboard-fit.js:
//! 211-215`), so `renderWeather()` rebuilds the FULL list — the docked sidebar shows the 3-day
//! preview. `sections_wx::wxin` carries `limit: null`, which is exactly that.
use std::cell::RefCell;

use serde_json::{json, Value};

use crate::layout::calendar::agenda::render_agenda;
use crate::layout::calendar::agenda_geom::{agenda_boxes, line122, AgendaFaces, AgendaSizes, GeomCtx};
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use crate::layout::weather_now::render_weather;
use crate::layout::sidebar_geom::{sb_sizes, SbFaces};
use crate::layout::sidebar_wx::{wx14_rows, wxnow_box};
use crate::render::Replay;
use crate::time::tz::Zone;
use crate::visual::feed::agenda_events;
use crate::visual::styles::StyleTable;

use super::fitdocksheet::{self as sheet, Kind, Tokens};
use super::keys;
use super::sidebar::SideIn;
use super::{agenda::build_agenda, agenda::ListArgs, weather::{build_wx14, build_wxnow}, Builder, Rect};

/// One painted sheet body: the moved source's box, its `scrollHeight`, and the element id it stands
/// for (`wx14` / `weather` / `agendalist`).
pub struct Body {
    pub src: Rect,
    pub content_h: f64,
    pub id: &'static str,
}

/// Re-lay out and paint `kind`'s source at `body`'s width, from the sidebar pass's own input.
#[allow(clippy::too_many_arguments)]
pub fn paint(
    b: &mut Builder, body: Rect, kind: Kind, inp: &SideIn, zone: &Zone, today_ms: i64,
    table: &StyleTable, tokens: &Tokens, rp: &mut Replay, missing: &mut Vec<String>,
) -> Body {
    let src_key = sheet::source_key(kind);
    let mut sz = sb_sizes(b.vp[2] as f64, b.vp[3] as f64, inp.geom.sidebar_width_px);
    sz.ct = inp.ct;
    sz.set_wx(b.vp[2] as f64, inp.wt);
    // THE REFLOW: the column is the sheet body's width; every other tier token stays.
    sz.sw = body[2];
    let rpc = RefCell::new(rp);
    let face = |stack: &str, weight: u32, px: f64| -> crate::layout::calendar::cal_wx_geom::FaceAt {
        let m = rpc.borrow_mut().measure("X", stack, weight, px as f32, 0.0);
        crate::layout::calendar::cal_wx_geom::FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
    };
    let faces = SbFaces {
        face: &face,
        stack_sans: inp.wt.stack_sans,
        stack_display: inp.wt.stack_display,
        stack_mono: MONO_VAR_STACK,
        stack_clock: inp.ct.stack,
    };
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 {
        rpc.borrow_mut().measure_cached(text, stack, weight, px, ls).width as f64
    };
    match kind {
        Kind::Forecast | Kind::Weather => {
            let tree = render_weather(&super::sections_wx::wxin(inp), inp.pinned_day);
            let now = wxnow_box(&sz, &tree["now"], &faces, &mut measure);
            let rows = wx14_rows(&sz, &tree["strip"], &faces, &mut measure);
            let rows_h: f64 = rows.iter().map(|r| r.rect.h).sum();
            b.push_clip(body);
            let top = if kind == Kind::Forecast {
                // `#fitdockbody>#wx14{display:flex;height:100%;min-height:0}` — the body box itself.
                body[1]
            } else {
                // `#fitdockbody>#weather{display:flex;height:100%;min-height:0;border:0}`: `#wxnow`
                // first, then the 14-day list under it.
                let mut st = sheet::box_style(&tokens.bg, 0.0, "", 0.0, "", &tokens.fg);
                st.display = "flex".into();
                b.push_box(body, &st, &src_key);
                let wxnow_key = format!("{}>{}", src_key, keys::seg("div", &[], Some("wxnow"), 0));
                build_wxnow(b, table, &mut rpc.borrow_mut(), missing, &tree["now"], &now, body[0], body[1],
                    &wxnow_key, inp.wx, inp.icon_style, &sz.wt, sz.big_fs);
                body[1] + now.rect.h
            };
            let strip_key = if kind == Kind::Forecast {
                format!("{src_key}>")
            } else {
                format!("{}>{}>", src_key, keys::seg("div", &[], Some("wx14"), 0))
            };
            build_wx14(b, table, &mut rpc.borrow_mut(), missing, &tree["strip"], &rows, body[0], top, body,
                &strip_key, inp.wx, inp.icon_style, &sz.wt);
            b.pop_clip();
            Body { src: body, content_h: (top - body[1]) + rows_h, id: kind.source() }
        }
        Kind::Agenda => {
            let ev = agenda_events(zone, today_ms, inp.events);
            let tree = render_agenda(zone, inp.geom.clock24, today_ms, &json!(3), &ev);
            let mut sizes = AgendaSizes::new(&sz.fit, b.vp[2] as f64, b.vp[3] as f64, inp.geom.sidebar_width_px, inp.cal.size_offset).with_clock24(inp.geom.clock24);
            sizes.sidebar_w = body[2]; // `.agday`'s content width follows the sheet body
            let afaces = AgendaFaces { mono18: face(MONO_VAR_STACK, 600, 18.0) };
            let ctx = GeomCtx { sizes, title_stack: inp.cal.stack, weight: inp.cal.weight, faces: &afaces };
            let abox = agenda_boxes(&tree, &ctx, &mut measure, &mut WrapCache::default());
            let content_h = abox.iter().filter(|x| x.slot == "agday").map(|x| x.y + x.h).fold(0.0f64, f64::max) + ctx.sizes.list_pad_b;
            let title_lh = line122(ctx.sizes.title_fs);
            let mut fades = Vec::new();
            b.push_clip(body);
            build_agenda(b, table, &mut rpc.borrow_mut(), missing, &tree, &abox,
                &ListArgs { list_key: &src_key, panel_key: &sheet::body_key(), ox: body[0], oy: body[1], h: content_h, title_lh, at_fs: ctx.sizes.at_fs, end_fs: ctx.sizes.end_fs, cal: &inp.cal },
                &mut fades);
            b.pop_clip();
            Body { src: [body[0], body[1], body[2], content_h], content_h, id: kind.source() }
        }
    }
}

/// The C6b agenda tree for a zone-local day — the same call `sidebar_above` makes, exposed so the
/// sheet's gate can compare the moved rows against the docked column's without re-deriving them.
pub fn agenda_tree(zone: &Zone, clock24: bool, today_ms: i64, events: &[Value]) -> Value {
    render_agenda(zone, clock24, today_ms, &json!(3), &agenda_events(zone, today_ms, events))
}
