//! F3f/F3g — the DAY POPUP overlay layer (`#pop.daytimelinepop`), built from the C3 day model.
//!
//! The dashboard behind the scrim is already `build_dashboard`'s display list; this module adds
//! ONLY the overlay: `#scrim` + the popup panel, its head, and ONE of the popup's two views. The
//! chrome (panel, head, body clip, view toggle) is `popup_view`; the views are `popup_timeline`
//! (ALL-DAY section above the hour grid) and `popup_list` (the `.dt-list` card stack). Geometry is
//! the C3 port (`layout::day_boxes`) — `day_boxes` for the timeline, `list_boxes` for the list —
//! plus the two panel numbers the box model derives from it (`#pop` is `min(92vw|94vw,980)` wide
//! and `max-height:88vh`, `day-timeline-popup.css:2-5`; the head height is `pop_head_height`).
//!
//! WHICH VIEW: 1.5.26's `initial` (`day-popup.js:145`) is
//! `dtLiteDayPopupProfile() && model.timed.length ? 'list' : (model.timed.length ? 'timeline' :
//! 'list')`. D52: the kiosk is never the Lite profile, so a day with timed rows opens on the
//! TIMELINE — the first frame the user sees when tapping a day — and an all-day-only day on the
//! List. `dtBuildViewBar(initial, pick, model.timed.length > 0)` (`event-popup.js:335-349`) paints
//! both toggles whenever the day HAS timed rows (bar order Timeline then List, unchanged), so the
//! List is one tap away. An ALL-DAY-ONLY day opens on the
//! List with the List toggle alone — the `.dt-allday.dt-allday-only` timeline variant is then
//! unreachable from the UI, which is why the all-day-only surface is the list
//! (`day-popup.js:151-164` never paints it either). Both views are built at open time so a toggle
//! tap is a swap of display lists, not a rebuild (`kiosk::overlay::ViewSet`).
//!
//! Which containers paint NOTHING (`visual/feed_day.rs` documented the same set): `.dt-viewcontent`
//! / `.dt-wrap` / `.dt-lines` / `.dt-events` are structural; `#popbody` has no background/border.
//! Their children are clipped by them (capture clips prove the nesting: grid inner, then body).
//!
//! Style: the S2 table (`fixtures/visual/styles_<WxH>.json`) is captured on the dashboard with
//! EVERY popup closed, so it carries no `#scrim`/`#pop`/`.dt-*` owner entries. The popup's colours
//! therefore come from the table's resolved theme custom properties (same seam `weeknum.rs` /
//! `snapback.rs` use, with the basic palette literals as the base-table fallback) and the size /
//! border facts ported from `dashboard/day-timeline-popup.css` and `dashboard/popups-alerts-maps.css`
//! are cited where they are used. The `profile-lite` flat-timeline overrides (`day-timeline-popup.css:120-133`)
//! follow the base scene's root class.
//!
//! Text: the day MODEL's own runs — view-toggle labels (`event-popup.js:335-349`), the close glyph
//! and the hour labels (`dtFormatHour`, `event-popup.js:120-125`) — plus the POPUP's payload text,
//! which the model carries no strings for and `day_text` therefore formats from the payload's day
//! object: `#poptitle` (`FMT.dayLong`), `#popwhen` (`evs.length`), each timeline card's
//! `div.dt-event-title` / `div.dt-event-time` (`dtAddEventContents`, `dtTimeRangeText`) and each
//! list card's `div.dt-list-title` / `div.dt-list-time` (`dtBuildListCard`).
//!
//! All-day: a MIXED day paints the `.dt-allday` section — the `All day` label plus one
//! `button.dt-allday-card` per event — above the timeline grid in `.dt-wrap` (`day-popup.js:56-66`).
//! An all-day-only day never shows that section: it opens as a list, and its Timeline toggle does
//! not exist. The MIXED day's section is asserted STRUCTURALLY only (`tests/popup_list.rs`): the
//! committed captures have no mixed all-day day. The all-day-ONLY surface now has a capture —
//! `scenes/dayallday_1920x1080.json` — and is gated by `tests/popup_list_capture.rs`.
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::day_boxes::{body_client_height, day_add_h, day_boxes, list_boxes, pop_head_height, DayGeom, ListGeom};
use crate::layout::day_timeline::{scroll_initial, DayModel};
use crate::layout::launcher::LPU;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::day_text::DayText;
use super::keys::face;
use super::paint::paint_run_style;
use super::popup_light::Light;
use super::popup_view::{Chrome, Geom};
use super::{Builder, Rect};

/// Which of the popup's two views a surface shows (`dtBuildViewBar`'s keys,
/// `event-popup.js:335-349`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DayView {
    Timeline,
    List,
}

/// One built view: its complete display list plus everything the overlay slot needs to present it
/// and to switch away from it.
pub struct PopupView {
    pub view: DayView,
    pub items: Vec<Arc<Item>>,
    /// `#pop` border box of THIS view (the panel grows with its content).
    pub panel: Rect,
    /// `#popclose` box — the surface's own dismiss area.
    pub dismiss: Option<Rect>,
    /// `(index into PopupDay::views, rect)` for every toggle painted in this view. A tap swaps to
    /// that index; a tap on the ACTIVE button is consumed and changes nothing
    /// (`event-popup.js:344`).
    pub buttons: Vec<(usize, Rect)>,
    /// `#popbody` client box, its scrollHeight and the offset the layout already applied — the
    /// `kiosk::popscroll::ScrollBox` the slot scrolls this view's body with.
    pub body: Rect,
    pub content_h: f64,
    pub base: f64,
    /// Owner path of the scrolled content (`.dt-viewcontent`): its subtree translates, the sticky
    /// viewbar/close/panel do not.
    pub key: String,
}

/// The overlay build: paint items in paint order plus the non-vacuity counts, and every view.
pub struct PopupDay {
    /// The DEFAULT view's items — what the slot presents first.
    pub items: Vec<Arc<Item>>,
    pub boxes: usize,
    pub runs: usize,
    /// Every view built, in view-bar order (Timeline first on a day with timed rows, else List).
    pub views: Vec<PopupView>,
    /// Index of the DEFAULT view in `views` — `initial` (`day-popup.js:145`) on the Balanced tier:
    /// the Timeline on a day with timed rows, the List for an all-day-only day. Both are index 0 of
    /// the view bar's own order, so this is always the first view. `items` mirrors `views[active]`.
    pub active: usize,
}

/// Viewport and body owner root from the base display list's body item.
pub(super) struct Frame {
    pub vw: f64,
    pub vh: f64,
    pub body: String,
}

impl PopupDay {
    fn empty() -> PopupDay {
        PopupDay { items: Vec::new(), boxes: 0, runs: 0, views: Vec::new(), active: 0 }
    }
}

/// Build the day-popup overlay for `model`. `base` is the dashboard's already-built display list:
/// its first item is `body`, which supplies the viewport, the `profile-lite` tier and the V2 owner
/// root every popup key hangs off. `table` resolves theme tokens; `day` supplies the payload
/// strings the model does not carry; `rp` shapes the runs.
pub fn build_popup_day(model: &DayModel, day: &DayText, table: &StyleTable, base: &Scene, rp: &mut Replay) -> PopupDay {
    build_popup_day_wb(model, day, table, base, rp, false)
}

/// [`build_popup_day`] plus the writeback `+ Add event` row. `writeback` is `calwrite::day_add()`
/// — 1.5.26 mounts the row when ANY calendar is writable (`calendarWritebackActiveCalendars`,
/// `calendar-writeback.js:167`) and inserts it as `#popbody`'s FIRST child (`:169`), shifting the
/// sticky viewbar and every row below it by `day_add_h()`.
pub fn build_popup_day_wb(model: &DayModel, day: &DayText, table: &StyleTable, base: &Scene, rp: &mut Replay, writeback: bool) -> PopupDay {
    let Some(f) = frame_of(base) else { return PopupDay::empty() };
    let tk = Tokens::of(table);
    let head_px = pop_head_height(&face(rp, MONO_VAR_STACK, 500, 19.0));
    // FX15 (4): an EMPTY day opens the popup too — `.dt-empty` "No events." plus the writeback row,
    // exactly `day-popup.js:151-154` (the OWNER RULING behind it: every day cell opens its day, so
    // `+ Add event` is always reachable). A day with all-day rows but NO timeline still opens — on
    // the list.
    if model.timeline.is_none() && model.all_day_idx.is_empty() {
        return super::popup_day_empty::build(&f, day, &tk, head_px, writeback, rp);
    }
    // `dtBuildViewBar` order: Timeline (only when the day HAS timed rows) then List. `initial`
    // (`day-popup.js:145`) on the Balanced tier is the TIMELINE when the day has timed rows and the
    // List otherwise — index 0 of this order in both cases.
    let order: &[DayView] = if model.timeline.is_some() {
        &[DayView::Timeline, DayView::List]
    } else {
        &[DayView::List]
    };
    let active = 0; // `initial` on the Balanced tier is the first view in `order` (Timeline | List)
    let inset = if writeback { day_add_h() } else { 0 };
    let views: Vec<PopupView> = order
        .iter()
        .enumerate()
        .map(|(me, v)| build_view(*v, me, order, model, day, &tk, &f, head_px, inset, rp))
        .collect();
    if views.iter().any(|v| v.items.is_empty()) {
        return PopupDay::empty();
    }
    let items = views[active].items.clone();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    PopupDay { items, boxes, runs, views, active }
}

/// Build ONE view's complete surface (scrim + panel + head + body + viewbar + content).
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
fn build_view(v: DayView, me: usize, order: &[DayView], model: &DayModel, day: &DayText, tk: &Tokens, f: &Frame, head_px: f64, inset: i64, rp: &mut Replay) -> PopupView {
    let (vw, vh) = (f.vw, f.vh);
    let (pad_x, pad_b) = tier(vw);
    let head_lu = (head_px * 64.0) as i64;
    let viewbar_h = if vw < 900.0 { 64.0 } else { 70.0 };
    let (g, timeline, list) = match v {
        DayView::Timeline => {
            let t = model.timeline.as_ref().expect("the Timeline view needs a timeline");
            let anchor = scroll_initial(Some(t), "timeline", body_client_height(vw, vh, head_px, model, inset), inset as f64 / 64.0 + viewbar_h + 12.0, None);
            let g: DayGeom = day_boxes(vw, vh, head_px, model, anchor, inset);
            let at = |sel: &str, idx: usize| -> Option<[i64; 4]> {
                g.boxes.iter().find(|b| b.sel == sel && b.idx == idx).map(|b| [b.x, b.y, b.w, b.h])
            };
            let (Some(vc), Some(viewbar)) = (at(".dt-viewcontent", 0), at(".dt-viewbar", 0)) else {
                return empty_view(v);
            };
            // Panel: derived from `.dt-viewcontent` (content_w = panel - 2 border - 2 pad) and the
            // sticky viewbar (body_y = panel_y + border + head). `max-height:88vh` truncates to
            // LayoutUnit (`day_boxes` proves the same `lu()` on every other box). With a timeline
            // the viewcontent is the grid's own rect (+ the all-day section when the day has one),
            // so this is unchanged for the captured days.
            let content = inset + viewbar[3] + 12 * LPU + vc[3] + pad_b * LPU;
            let panel_h = (((vh * 0.88) * 64.0) as i64).min(head_lu + 2 * LPU + content);
            let panel_x = vc[0] - LPU - pad_x * LPU;
            let geom = Geom {
                panel: [panel_x, viewbar[1] - inset - LPU - head_lu, vc[2] + 2 * LPU + 2 * pad_x * LPU, panel_h],
                viewbar,
                inset,
                body_y: g.body_y,
                content_h: content,
                bar: true,
            };
            (geom, Some(g), None)
        }
        DayView::List => {
            let n = model.all_day_idx.len() + model.timed_idx.len();
            let lg: ListGeom = list_boxes(vw, vh, head_px, n, inset);
            if n == 0 {
                return empty_view(v);
            }
            let content = inset + lg.viewbar[3] + 12 * LPU + lg.list[3] + pad_b * LPU;
            let geom = Geom { panel: lg.panel, viewbar: lg.viewbar, inset, body_y: lg.body_y, content_h: content, bar: true };
            (geom, None, Some(lg))
        }
    };
    // The content is painted at scrollHeight (not clientHeight) so the rows past the fold keep
    // their geometry; the bbox clamp is the Builder viewport, so it is stretched past the panel
    // too — otherwise a card below 1080 px would lose its damage bounds before it can scroll in.
    let vp_h = vh.max((g.body_y + g.content_h) as f64 / 64.0 + 8.0);
    let mut b = Builder::new(vw, vp_h);
    let plain = font(MONO_VAR_STACK, 19.0, "400", 25.0);
    let Chrome { panel, close, content_key, buttons, body, session_key: _ } = super::popup_view::paint(&mut b, tk, &plain, f, &g, head_px, day, me, order, rp);
    // FX105: the writeback row is painted by the chrome as part of the pinned header block
    // (`popup_view::paint`), above the viewbar and outside the scroll port.
    let base = timeline.as_ref().map(|t| t.scroll).or_else(|| list.as_ref().map(|l| l.scroll)).unwrap_or(0) as f64;
    match (timeline, list) {
        (Some(g), _) => super::popup_timeline::paint(&mut b, tk, f, &plain, model, day, &g, &content_key, rp),
        (_, Some(lg)) => super::popup_list::paint(&mut b, tk, f, &plain, &lg, &content_key, &day.list_rows(), day, rp),
        _ => return empty_view(v),
    }
    b.pop_clip(); // #popbody
    b.pop_clip(); // #pophead
    b.pop_clip(); // #pop
    // The port starts below the pinned header (add row + viewbar), so its scrollHeight does too:
    // `max = content_h - port_h` is unchanged, and so is every scrollTop.
    let pin = inset + g.viewbar[3];
    PopupView { view: v, items: b.into_items(), panel, dismiss: Some(close), buttons, body, content_h: (g.content_h - pin) as f64 / 64.0, base, key: content_key }
}

/// `div.calendar-writeback-day-add` + its `+ Add event` button (`calendar-writeback.css:3-10`,
/// `calendar-writeback.js:168`): a right-aligned `button.calendar-writeback-btn.primary`.
pub(super) fn paint_day_add(b: &mut Builder, tk: &Tokens, session_key: &str, row: [i64; 4], rp: &mut Replay) {
    use super::wbform_paint::{btn_w, text};
    let r = [row[0] as f64 / 64.0, row[1] as f64 / 64.0, row[2] as f64 / 64.0, row[3] as f64 / 64.0];
    let key = format!("{session_key}>{}", super::keys::seg("div", &["calendar-writeback-day-add"], None, 0));
    b.push_box(r, &mk_style("rgba(0, 0, 0, 0)", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 19.0, "400", 25.0)), &key);
    let label = "+ Add event";
    // `justify-content:flex-end` + `#popbody`'s `line-height:1.35`: 46 px floor, 24 px line box.
    let bw = btn_w(rp, label);
    let br = [r[0] + r[2] - bw, r[1] + 2.0, bw, 46.0];
    let bk = format!("{key}>{}", super::keys::seg("button", &["calendar-writeback-btn", "primary"], None, 0));
    b.push_box(br, &mk_style(&tk.card, [1.0; 4], four(&tk.accent), [10.0; 4], "", font("Libre Franklin", 18.0, "760", 24.0)), &bk);
    text(b, &format!("{bk}~t0"), &tk.accent, "Libre Franklin", 18.0, 760, 24.0, br[0] + 14.0, br[1] + 1.0 + 9.0 + 1.0, label, rp); // (26 - 24) / 2, exactly 1.0
}

fn empty_view(v: DayView) -> PopupView {
    PopupView { view: v, items: Vec::new(), panel: [0.0; 4], dismiss: None, buttons: Vec::new(), body: [0.0; 4], content_h: 0.0, base: 0.0, key: String::new() }
}

/// `#pop` width per tier: `min(92vw,980)` base, `min(94vw,980)` under 900 px
/// (`day-timeline-popup.css:2,161`); `#popbody` padding `0 18px 22px` / `0 12px 16px` (`:9,163`).
pub(super) fn tier(vw: f64) -> (i64, i64) {
    if vw < 900.0 { (12, 16) } else { (18, 22) }
}

/// Viewport and body owner root from the base display list's body item.
fn frame_of(base: &Scene) -> Option<Frame> {
    for it in &base.items {
        let (Some(owner), Kind::Box(bx)) = (&it.owner, &it.kind) else { continue };
        if owner.ends_with(">body[0]") {
            return Some(Frame {
                vw: bx.r[2] as f64,
                vh: bx.r[3] as f64,
                body: owner.clone(),
            });
        }
    }
    None
}

/// Theme custom properties (`StyleTable::vars`, set by `ThemedStyles`) with the basic-palette
/// literals of `styles_<WxH>.json` as the base-table fallback — the same seam `weeknum.rs` uses.
pub(super) struct Tokens {
    pub(super) panel: String,
    pub(super) bg: String,
    pub(super) fg: String,
    pub(super) dim: String,
    pub(super) line: String,
    pub(super) line_soft: String,
    pub(super) accent: String,
    pub(super) dimmer: String,
    /// `--card`, the surface every writeback button paints (`calendar-writeback.css:10`).
    pub(super) card: String,
    /// `dtPanelBaseRGB` (`event-popup.js:144-148`): the RAW `--panel` composited over the RAW
    /// `--bg`, which is what the lite tier's OPAQUE card tint blends against (`panel` above is the
    /// same stack already flattened for painting, so it cannot be un-mixed).
    pub(super) panel_base: [i64; 3],
    /// `dtIsLightTheme` (`event-popup.js:225-228`): `data-theme` paper / softmorning / daylight.
    pub(super) light: bool,
    /// F25-6: the same predicate's LITERAL blocks (`popups-alerts-maps.css:7-9,184-191`,
    /// `day-timeline-popup.css:142-159`), resolved once from the table.
    pub(super) lt: Light,
}

impl Tokens {
    fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            panel: super::popup_tint::flat_panel(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgb(10, 10, 13)")),
            bg: g("--bg", "rgb(10, 10, 13)"),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            accent: g("--accent", "rgb(127, 214, 168)"),
            // `--dimmer:#5a5a62` (`base.css:35`) — the `.dt-section-label` colour.
            dimmer: g("--dimmer", "rgb(90, 90, 98)"),
            card: g("--card", "rgba(255, 255, 255, 0.045)"),
            panel_base: super::popup_tint::panel_base(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgba(255, 255, 255, 0.025)")),
            light: crate::visual::theme_ink::light_theme(&t.theme),
            lt: super::popup_light::Light::of(t),
        }
    }
}

/// A MONO run's width and glyph height: WebKit hints the face advance to whole CSS px and keeps
/// letter-spacing on the LayoutUnit grid (`push_text` documents the same hint for painted runs).
pub(super) fn mono_run(text: &str, rp: &mut Replay) -> (f64, f64) {
    let m = rp.measure_cached(text, MONO_VAR_STACK, 800, 13.0, 0.78);
    let n = text.chars().count().max(1) as f64;
    let ls_lu = (0.78f64 * 64.0).round() as i64;
    let adv = (m.width as f64 / n - 0.78).round();
    let step = (adv * 64.0).round() as i64 + ls_lu;
    ((n * step as f64) / 64.0, (m.ascent + m.descent) as f64)
}

/// One popup text run on the scene's LayoutUnit grid: the caller supplies the LINE-BOX top and the
/// CSS line-height (floored to whole px, the C1 rule); `paint_run_style` centres the face metrics
/// inside it, which is what WebKit's baseline does.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_run(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: &str, line_h: f64, x: f64, y: f64, text: &str, rp: &mut Replay) {
    let m = rp.measure_cached(text, family, weight.parse::<u32>().unwrap_or(400), size as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, size, weight, line_h));
    paint_run_style(b, &st, key, [x, y, (m.width as f64).max(1.0), gh], line_h, text, rp);
}

pub(super) fn col(s: &str) -> String { s.to_string() }
pub(super) fn four(s: &str) -> [String; 4] { std::array::from_fn(|_| s.to_string()) }
pub(super) fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] { [col(a), col(b), col(c), col(d)] }
pub(super) fn r(x: i64, y: i64, w: i64, h: i64) -> Rect { [x as f64 / 64.0, y as f64 / 64.0, w as f64 / 64.0, h as f64 / 64.0] }

pub(super) fn font(family: &str, size: f64, weight: &str, line_h: f64) -> FontStyle {
    FontStyle {
        family: family.into(), size, weight: weight.into(), style: "normal".into(), letter_spacing: 0.0,
        line_height: format!("{line_h}").into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "nowrap".into(), text_overflow: "clip".into(),
    }
}

/// One resolved paint style: bg, optional border (width per side; colour only where the border
/// paints), radii, shadow and the run's font/colour.
pub(super) fn mk_style(bg: &str, bw: [f64; 4], bc: [String; 4], rad: [f64; 4], shadow: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: bg.into(), opacity: 1.0,
        border_width: bw,
        border_style: bw.map(|w| if w > 0.0 { "solid".into() } else { "none".into() }),
        border_color: bc, border_radius: rad, box_shadow: shadow.into(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
