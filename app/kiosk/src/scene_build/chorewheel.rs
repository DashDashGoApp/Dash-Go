//! F14 — the CHORE WHEEL app body (`app/ui/chore-wheel.js` + `chore-wheel.css` at tag v1.5.26),
//! painted inside the F8 app shell's `main.cw-body#chorewheel-body`.
//!
//! Geometry, each cited from `chore-wheel.css:1-16` (all at the WIDE tier — panel 1080x860,
//! `chore-wheel.css:3`; the shell owns the panel/head/close, this module the tabs + body row):
//! * `.cw-tabs{display:flex;gap:8px;padding:0 18px 12px}` — buttons `min-height:48px;padding:0 16px;
//!   border:1px solid var(--line);border-radius:14px;font-weight:800` and NO `font` shorthand, so
//!   the label keeps the UA button font: WebKit paints 13 px of generic `Sans` (DejaVu Sans here),
//!   NOT `var(--sans)`. That cascade fact decides every button width in this surface.
//! * `.cw-body{padding:0 18px 18px;overflow:auto}` — the body's content column is the panel inner
//!   box, the scroller is the shell's `popscroll::ScrollBox`.
//! * `.cw-today-grid{grid-template-columns:minmax(280px,.95fr) minmax(0,1.2fr);gap:14px}` — the fr
//!   split truncates to LayoutUnit (1028*0.95/2.15 → 454.21875) exactly as the calendar grid does.
//! * `.cw-card{display:grid;gap:12px;padding:14px}` — and because the today grid STRETCHES its
//!   cards, WebKit shares the leftover height EQUALLY over the card's auto tracks (the title track
//!   grows with the rows). `track_extra` is that rule.
//! * `.cw-wheel{width:min(54vw,310px);border:8px solid var(--line);border-radius:50%}`, pointer
//!   `:before{top:-30px;border-*:12px;border-top:28px}` (relative to the PADDING box), segments
//!   `inset:0` (= the 294 px padding box), label `inset:34%` of that same box.
//! * `.cw-assignment{padding:10px 0;border-top:1px solid var(--line-soft)}` with a 2-column grid
//!   (`minmax(0,1fr) auto`, gap 10) and a `div{gap:4px}` copy column. The UNASSIGNED branch paints
//!   the chore name TWICE (`assignmentRow` appends a `<strong>` before branching, then appends a
//!   second one in the unassigned arm, `chore-wheel.js:96-105`) — reproduced, and that duplicated
//!   line is why an unassigned row is 18.2 px taller than an assigned one.
//! * `.cw-upcoming-actions{margin-top:12px}` stacks on top of the card's own 12 px grid gap.
//!
//! Text: the app's own strings (`renderToday`, `assignmentRow`, `statusChip`, `upcomingRows`), the
//! tab labels and the primary action labels. Bars: box edges <= 1 px, glyphs <= 1.5 px, gated by
//! `tests/chorewheel_capture.rs` against `fixtures/visual/scenes/chore_{WxH}.json`.
use std::sync::Arc;

use crate::data::chores_api::State;
use crate::render::scene::Item;
use crate::render::Replay;
use crate::scene_build::appshell::{self, Tier};

use super::chorewheel_kit::*;
use super::keys::seg;
use super::{Builder, Rect};

/// The app's four tabs, in `render()` order (`chore-wheel.js:236`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View { Today, Plan, Manage, History }
impl View {
    pub fn label(self) -> &'static str { match self { View::Today => "Today", View::Plan => "Plan", View::Manage => "Manage", View::History => "History" } }
    pub fn all() -> [View; 4] { [View::Today, View::Plan, View::Manage, View::History] }
    /// `state.view`'s wire value (`onAction`'s `data-view`).
    pub fn key(self) -> &'static str { match self { View::Today => "today", View::Plan => "plan", View::Manage => "manage", View::History => "history" } }
}

/// What the wheel is doing (`state.spin.phase`), plus the winner the tween lands under the pointer.
#[derive(Clone, Debug, PartialEq)]
pub struct SpinView { pub phase: &'static str, pub chore: String, pub winner: String, pub count: usize, pub target_deg: f32 }

/// The chore form's painted values (`choreForm`, `:154-166`).
#[derive(Clone, Debug, PartialEq)]
pub struct FormProps {
    pub editing: bool,
    pub cadence: String,
    pub day: i64,
    pub every: i64,
    pub effort: i64,
    /// `(person id, name, checked)` in `state.data.people` order — a NEW chore starts with everyone
    /// checked (`new Set(state.data.people.map(person=>person.id))`).
    pub eligible: Vec<(String, String, bool)>,
}

/// An open `<select>`'s option list (the native popup 1.5.26 gets for free).
#[derive(Clone, Debug, PartialEq)]
pub struct Menu { pub key: String, pub options: Vec<String>, pub selected: usize, pub anchor: Rect }

/// Everything the view layer needs beyond the data model.
#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub view: View,
    pub status: String,
    pub form: Option<FormProps>,
    pub confirm: Option<(String, String, String)>,
    pub menu: Option<Menu>,
    /// `data-cw-manual` values: chore id -> chosen person id (empty = "Assign manually").
    pub manual: Vec<(String, String)>,
    pub calendar_off: bool,
}
impl Default for Props {
    fn default() -> Props {
        Props {
            view: View::Today, status: "Local, fair chore rotations · calendar-backed".into(),
            form: None, confirm: None, menu: None, manual: Vec::new(), calendar_off: false,
        }
    }
}

/// The built body: items, scroll height, the rects a tap router needs, and every press target.
#[derive(Clone)]
pub struct WheelBody {
    pub items: Vec<Arc<Item>>,
    /// Every text run: `(owner key, pen x, line-box top)` — what the capture gate compares.
    pub runs: Vec<(String, f64, f64)>,
    pub content_h: f64,
    pub tabs: Vec<(View, Rect)>,
    pub primary: Vec<(&'static str, Rect)>,
    pub rows: Vec<Rect>,
    pub upcoming: Rect,
    pub plan_button: Rect,
    pub close: Rect,
    pub wheel: Rect,
    /// `(tag, rect)` — the app's dispatch table, in paint order.
    pub hits: Vec<(String, Rect)>,
    /// `.cw-body`'s border box: the confirm layer's coordinate space (`position:absolute;inset:0`).
    pub body_view: Rect,
    /// F25-4b: the palette this body painted from.
    pub colors: Colors,
}

/// The frame every view shares: the panel's inner box, the tab strip, the status line, the body clip.
pub struct Chrome {
    pub panel: Rect,
    pub inner_x: f64,
    pub inner_w: f64,
    pub pad: f64,
    pub body_top: f64,
    pub body_h: f64,
    pub body_view: Rect,
    pub vw: f64,
}

/// The whole body for the C.today view (`Props::default`).
pub fn build(body_key: &str, vp: (f64, f64), st: &State, today: &str, spin: Option<&SpinView>, rp: &mut Replay) -> WheelBody {
    build_view(body_key, vp, st, today, spin, 0.0, &Props::default(), rp)
}

/// The whole body, for any view. `angle` is the wheel's rotation (the spin tween; 0 at rest).
pub fn build_view(body_key: &str, vp: (f64, f64), st: &State, today: &str, spin: Option<&SpinView>, angle: f64, props: &Props, rp: &mut Replay) -> WheelBody {
    build_view_themed(body_key, vp, st, today, spin, angle, props, "basic", rp)
}

/// [`build_view`] painting the ACTIVE theme (`chore-wheel.css` is all `var(--)`).
pub fn build_view_themed(body_key: &str, vp: (f64, f64), st: &State, today: &str, spin: Option<&SpinView>, angle: f64, props: &Props, theme: &str, rp: &mut Replay) -> WheelBody {
    let (mut b, mut wb, ch) = frame(&Colors::of(theme), body_key, vp, props, rp);
    let c = crate::scene_build::chorewheel_views::Ctx {
        body_key: body_key.into(), inner_x: ch.inner_x, inner_w: ch.inner_w, top: ch.body_top, title_lh: line_box(18.0 * 1.2),
        colors: wb.colors.clone(),
    };
    let bottom = match props.view {
        View::Today => {
            let (bb, bottom) = super::chorewheel_today::today_body(b, body_key, vp, st, today, spin, angle, props, rp, &mut wb);
            b = bb;
            bottom
        }
        View::Plan => crate::scene_build::chorewheel_views::plan(&mut b, rp, &mut wb.runs, &mut wb.hits, &c, st, today),
        View::Manage => crate::scene_build::chorewheel_manage::manage(&mut b, rp, &mut wb.runs, &mut wb.hits, &c, st, props),
        View::History => crate::scene_build::chorewheel_views::history(&mut b, rp, &mut wb.runs, &mut wb.hits, &c, st),
    };
    let cl = wb.colors.clone(); let C = cl.strs();
    if let Some(m) = props.menu.as_ref() {
        crate::scene_build::chorewheel_manage::menu(&mut b, &C, rp, &mut wb.runs, &mut wb.hits, m, ch.body_view);
    }
    if let Some((title, detail, accept)) = props.confirm.as_ref() {
        crate::scene_build::chorewheel_manage::confirm(&mut b, &C, rp, &mut wb.runs, &mut wb.hits, title, detail, accept, ch.body_view);
    }
    b.pop_clip();
    b.pop_clip();
    wb.items = b.into_items();
    // `scrollHeight` from the PORT's top (the shell's `ScrollBox` body rect), plus `.cw-body`'s own
    // 18 px bottom padding (`padding:0 18px 18px`, `chore-wheel.css:7`).
    wb.content_h = (bottom - ch.body_view[1] + 18.0).max(0.0);
    wb
}

/// The shared frame: panel clip, the tab strip, the status line under the title, then the body clip.
fn frame(c: &Colors, body_key: &str, vp: (f64, f64), props: &Props, rp: &mut Replay) -> (Builder, WheelBody, Chrome) {
    let C = c.strs();
    let (vw, _vh) = vp;
    let (panel, _pad) = appshell::panel_rect(Tier::Wide, vw, vp.1);
    let narrow = vw <= 760.0;
    let pad = if narrow { 14.0 } else { 18.0 };
    let (panel_bottom, panel_right) = (panel[1] + panel[3] - 1.0, panel[0] + panel[2] - 1.0);
    let inner_x = panel[0] + 1.0 + pad;
    let inner_w = panel[2] - 2.0 - 2.0 * pad;

    // Head bottom = title (34/1.08) + 5 + status (15/1.35) + the head's 12 px bottom padding.
    let fs = (vw * 2.5 / 100.0).clamp(24.0, 34.0);
    let title_lh = line_box(fs * 1.08);
    let status_lh = line_box(15.0 * 1.35);
    let tabs_top = panel[1] + 1.0 + pad + title_lh + 5.0 + status_lh + if narrow { 14.0 } else { 12.0 };
    // The shell's scroll PORT starts under the head (`.cw-body` is the panel's third grid row); the
    // tab strip is the second row and this app paints it, so the port's top is the head's bottom and
    // the CONTENT origin is one tab row lower. Scroll math uses the port; item clips use the content.
    let port_top = panel[1] + 1.0 + pad + title_lh + 5.0 + status_lh + if narrow { 14.0 } else { 12.0 };
    let body_top = tabs_top + 48.0 + if narrow { 10.0 } else { 12.0 };
    let body_h = (panel_bottom - pad - body_top).max(0.0);
    let port_h = (panel_bottom - pad - port_top).max(0.0);

    let mut b = Builder::new(vw, vp.1);
    let mut runs: Vec<(String, f64, f64)> = Vec::new();
    let mut hits: Vec<(String, Rect)> = Vec::new();
    b.push_clip([panel[0] + 1.0, panel[1] + 1.0, panel[2] - 2.0, panel[3] - 2.0]);

    // ---- tabs (`.cw-tabs`), a nav row OUTSIDE the scroller.
    // `nav.cw-tabs` is a PANEL child (grid row 2), not a body child: the body key's parent is the panel.
    let panel_key = body_key.rsplit_once('>').map(|(p, _)| p.to_string()).unwrap_or_default();
    let nav_key = format!("{panel_key}>nav.cw-tabs#chorewheel-tabs[0]");
    let mut tabs: Vec<(View, Rect)> = Vec::new();
    let mut tx = inner_x;
    for v in View::all() {
        let key = format!("{nav_key}>{}", seg("button", &[], None, v as usize));
        // `[aria-pressed="true"]` is the current view — its label takes the accent colour.
        let r = button(&mut b, &C, rp, &mut runs, &key, tx, tabs_top, v.label(), v == props.view, None, 16.0);
        tx += r[2] + 8.0;
        tabs.push((v, r));
        hits.push((format!("view:{}", v.key()), r));
    }
    // `#chorewheel-status` — a HEAD child (`chore-wheel.css:5`). The shell leaves the row unpainted
    // (`open_shell_with` passes `status: None`), so the app paints it under the shell's own key.
    let head_key = format!("{panel_key}>{}", seg("header", &["cw-head"], None, 0));
    let copy_key = format!("{head_key}{}", seg("div", &[], None, 0));
    let status_key = format!("{copy_key}>{}~t0", seg("p", &[], Some("chorewheel-status"), 0));
    let cl = c.clone(); let C = cl.strs();
    let st_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 15.0, "400"));
    let text = if props.status.is_empty() { "Local, fair chore rotations · calendar-backed" } else { props.status.as_str() };
    run(&mut b, rp, &mut runs, &status_key, &st_st, [inner_x, panel[1] + 1.0 + pad + title_lh + 5.0, inner_w, status_lh], status_lh, text, false);
    b.push_clip([inner_x, body_top, inner_w, body_h]);
    let body_view = [inner_x, port_top, inner_w, port_h];
    let wb = WheelBody {
        items: Vec::new(), runs, content_h: 0.0, tabs, primary: Vec::new(), rows: Vec::new(), upcoming: [0.0; 4],
        plan_button: [0.0; 4], close: [panel_right - pad - 52.0, panel[1] + 1.0 + pad, 52.0, 52.0],
        wheel: [0.0; 4], hits, body_view, colors: c.clone(),
    };
    let ch = Chrome { panel, inner_x, inner_w, pad, body_top, body_h, body_view, vw };
    (b, wb, ch)
}
