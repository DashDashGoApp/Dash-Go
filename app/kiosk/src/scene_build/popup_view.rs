//! The day popup's shared chrome — `#scrim`, the `#pop` panel, `#pophead` (title, `#popwhen`,
//! `#popclose`), the `#popbody` clip and the sticky `.dt-viewbar` with its List/Timeline toggle.
//!
//! Both views paint exactly this chrome; only the toggle's active button and the panel height
//! (each view's own content) differ. `popups-alerts-maps.css:3-36` supplies the panel and head
//! numbers, `day-timeline-popup.css:18-45` the viewbar/toggle/button ones; the capture-verified
//! toggle arithmetic is `mono_run`'s (98.25 px for "TIMELINE", 63.125 for "LIST" at 13px
//! `.06em`). The toggle rects are handed back so a tap can switch views
//! (`kiosk::overlay::ViewSet`).
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::launcher::LPU;
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::day_text::DayText;
use super::keys::seg;
use super::paint::paint_run_style;
use super::popup_day::{font, four, mk_style, mono_run, paint_run, quad, r, DayView, Frame, Tokens};
use super::{Builder, Rect};

/// The laid-out boxes chrome needs, in LayoutUnits: `#pop`, the sticky `.dt-viewbar`, the view's
/// content box (`.dt-viewcontent` for the timeline, `.dt-list` for the list) and the body origin.
pub(super) struct Geom {
    pub panel: [i64; 4],
    pub viewbar: [i64; 4],
    pub body_y: i64,
    /// `day_boxes::day_add_h()` when the writeback `+ Add event` row paints: the row is a DIV that
    /// precedes the viewbar, so it takes div index 0 and shifts the viewbar/viewhost by one.
    pub inset: i64,
    /// `#popbody` scrollHeight (LayoutUnits): the viewbar, its gap, the content and the body's
    /// bottom padding. The body clip is this tall instead of `clientHeight` so the content below
    /// the fold keeps its geometry (`popscroll` translates it in), while the PANEL clip
    /// (`#pop.daytimelinepop{overflow:hidden}`) still cuts it at `#pop`'s border box.
    pub content_h: i64,
    /// FX15 (4): paint the sticky `.dt-viewbar` and its List/Timeline toggle. FALSE for the EMPTY
    /// day, where `showDayPopup` returns before `dtBuildViewBar` ever runs (`day-popup.js:151-154`)
    /// — there is no view to switch between, so the bar does not exist.
    pub bar: bool,
}

/// What the content painters need back from the chrome: the panel box, the dismiss box and the
/// `.dt-viewcontent` owner key the view's children hang off, plus every toggle rect.
pub(super) struct Chrome {
    pub panel: Rect,
    pub close: Rect,
    pub content_key: String,
    pub buttons: Vec<(usize, Rect)>,
    /// `#popbody` client box — the scroll port (`kiosk::popscroll::ScrollBox`).
    pub body: Rect,
    /// `.dt-popup-session`'s key — the element `calendarWritebackMountDayAdd` inserts the writeback
    /// `+ Add event` row into, as its FIRST child (`calendar-writeback.js:169`; the captured DOM is
    /// `#popbody>div.dt-popup-session[0]>div.calendar-writeback-day-add[0]`).
    pub session_key: String,
}

/// Paint the chrome and leave `#pophead`'s clip and `#popbody`'s clip PUSHED: the view painter
/// draws inside the body and pops both when its content is done.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    b: &mut Builder,
    tk: &Tokens,
    plain: &FontStyle,
    f: &Frame,
    g: &Geom,
    head_px: f64,
    day: &DayText,
    me: usize,
    order: &[DayView],
    rp: &mut Replay,
) -> Chrome {
    let (vw, vh) = (f.vw, f.vh);
    let head_lu = (head_px * 64.0) as i64;
    let [panel_x, panel_y, panel_w, panel_h] = g.panel;
    let pop = format!("{}>{}", f.body, seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["daytimelinepop"], Some("pop"), 0));
    // `#scrim` rgba(0,0,0,.7) (`popups-alerts-maps.css:3-7`); the panel paints
    // `linear-gradient(var(--panel),var(--panel)),var(--bg)` + 1px `var(--line)` + `14` radius (`:11-21`).
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box(r(panel_x, panel_y, panel_w, panel_h), &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    // #pophead: padding `18px 20px 14px`, 1px bottom `var(--line-soft)` (`popups-alerts-maps.css:25-30`).
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let inner_w = panel_w - 2 * LPU;
    // `#pop.daytimelinepop{overflow:hidden}` (`day-timeline-popup.css:2-5`): the panel is the clip
    // that keeps the (taller-than-the-port) body content inside `#pop`'s border box.
    b.push_clip(r(panel_x, panel_y, panel_w, panel_h));
    b.push_clip(r(panel_x + LPU, panel_y + LPU, inner_w, panel_h - 2 * LPU));
    // FX88: `#pop{overflow:hidden;border-radius:14}` clips the head to the panel's rounded top — the
    // painter's clip masks are rectangles, so the head carries the inner radius (14 - the 1 px border)
    // on its top corners and the corner arc is painted exactly where WebKit clips it.
    b.push_box(r(panel_x + LPU, panel_y + LPU, inner_w, head_lu), &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [13.0, 13.0, 0.0, 0.0], tk.lt.head_shadow(), plain.clone()), &head);
    // `#poptitle` 26/1.25 700 `var(--fg)` and `#popwhen` mono 19 `var(--dim)` (`popups-alerts-maps.css:34-36`).
    // Line boxes floor to whole px (the C1 rule `day_boxes` applies to `.dt-hour`) and the title's
    // block is followed by `#poptop`'s 42 (`#popclose` 46 with `margin:-4px`) then the 8 px
    // `#popwhen` margin — `pop_head_height` proves the same 18+42+8 stack.
    let head_y = (panel_y + LPU) as f64 / 64.0;
    let head_x = (panel_x + LPU) as f64 / 64.0 + 20.0;
    let when_key = format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1));
    paint_run(b, &when_key, &tk.dim, MONO_VAR_STACK, 19.0, "400", 25.0, head_x, head_y + 68.0, &day.when(), rp);
    // #popclose: 46x46, `margin:-4px -4px 0 0` (`popups-alerts-maps.css:145-152`).
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let title_key = format!("{top}>{}~t0", seg("div", &[], Some("poptitle"), 0));
    paint_run(b, &title_key, &tk.fg, "Libre Franklin", 26.0, "700", 32.0, head_x, head_y + 18.0, &day.title(), rp);
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = r(panel_x + panel_w - LPU - 16 * LPU - 46 * LPU, panel_y + LPU + 14 * LPU, 46 * LPU, 46 * LPU);
    let close_bg = tk.lt.close_bg();
    let close_line = tk.lt.child_border(&tk.line_soft);
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    let glyph = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font("Sans", 22.0, "400", 22.0));
    paint_run_style(b, &glyph, &format!("{close}~t0"), [close_r[0] + 14.0, close_r[1] + 12.0, 18.0, 22.0], 22.0, "\u{d7}", rp);

    // #popbody (no paint) owns the viewbar and the content. FX105: the `+ Add event` row and the
    // `.dt-viewbar` are a PINNED header block at the body top, and the scroll PORT starts below
    // them — the content can never paint over (or show through) the bar, the toggle or the add
    // button, and the port's bottom is `#pop`'s inner bottom edge. The port clip is stretched to
    // scrollHeight so the content below the fold keeps its geometry for `popscroll` to translate in
    // (the panel clip above still cuts it at `#pop`'s border box). The EMPTY day (no bar) keeps the
    // whole body as its port.
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let session = format!("{body_key}>{}", seg("div", &["dt-popup-session"], None, 0));
    let pin = if g.bar { g.inset + g.viewbar[3] } else { 0 };
    let port_y = g.body_y + pin;
    let body = r(panel_x + LPU, port_y, inner_w, panel_y + panel_h - LPU - port_y); // the port
    if g.bar && g.inset > 0 {
        // `#popbody`'s padding box at the body top (`day_add_row`), right-aligned button.
        let pad = super::popup_day::tier(vw).0 * LPU;
        super::popup_day::paint_day_add(b, tk, &session, crate::layout::day_boxes::day_add_row(panel_x + LPU + pad, inner_w - 2 * pad, g.body_y), rp);
    }
    // FX15 (4): the EMPTY day has no view bar at all (`day-popup.js:151-154` returns before
    // `dtBuildViewBar` ever runs), so its `Geom` asks for no bar and no toggle.
    let buttons = if g.bar { paint_bar(b, tk, plain, g, rp, &session, me, order, vw) } else { Vec::new() };
    // FX104: pushed as the SCROLL PORT so every clip nested inside the body (the all-day section,
    // each all-day card, the timeline grid's `overflow:hidden`) lands in `Item::clip_c` and moves
    // with the content when `popscroll::shift` translates it.
    b.push_clip_port(r(panel_x + LPU, port_y, inner_w, g.content_h - pin)); // scrollHeight (paint extent)
    let shift = if g.inset > 0 { 1 } else { 0 };
    let content_key = format!("{session}>{}>{}", seg("div", &["dt-viewhost"], None, 1 + shift), seg("div", &["dt-viewcontent"], None, 0));
    Chrome { panel: r(panel_x, panel_y, panel_w, panel_h), close: close_r, content_key, buttons, body, session_key: session }
}

/// FX15 (4): the sticky `.dt-viewbar` and its List/Timeline toggle — split out of [`paint`] so the
/// EMPTY day (which paints no bar at all, `day-popup.js:151-154`) shares every other box with the
/// two event views. Returns the toggle rects a tap can switch between.
#[allow(clippy::too_many_arguments)]
fn paint_bar(b: &mut Builder, tk: &Tokens, plain: &FontStyle, g: &Geom, rp: &mut Replay, session: &str, me: usize, order: &[DayView], vw: f64) -> Vec<(usize, Rect)> {
    let shift = if g.inset > 0 { 1 } else { 0 };
    let bar = format!("{session}>{}", seg("div", &["dt-viewbar"], None, shift));
    // `.dt-viewbar` bg + `box-shadow:0 8px 12px -12px rgba(0,0,0,.62)` (`day-timeline-popup.css:18-24`).
    let vb = g.viewbar;
    b.push_box(r(vb[0], vb[1], vb[2], vb[3]), &mk_style(&tk.panel, [0.0; 4], four(""), [0.0; 4], "0 8px 12px -12px rgba(0,0,0,0.62)", plain.clone()), &bar);
    let (toggle_x, toggle_y) = if vw < 900.0 { (12, 10) } else { (18, 14) };
    // `dtBuildViewBar(initial, onPick, model.timed.length > 0)` (`event-popup.js:335-349`): the
    // Timeline toggle exists only when the day HAS a timeline, and an all-day-only day opens on
    // `List` (`day-popup.js:145`).
    let labels: &[&str] = if order.len() > 1 { &["Timeline", "List"] } else { &["List"] };
    // `.dt-viewbtn`: min-height 36, `padding:0 14px`, mono 800 13px, `.06em` tracking (`:33-45`).
    let btn_font = font(MONO_VAR_STACK, 13.0, "800", 0.0);
    let mut bx = (toggle_x as i64 + 5) * LPU;
    let mut toggle_w = 2 * 5 * LPU;
    let mut btns = Vec::new();
    for (i, label) in labels.iter().enumerate() {
        // `padding:0 14px` each side; the run is a MONO face, which WebKit hints to whole CSS px
        // advances (8 px at 13 px) and holds `.06em` tracking in LayoutUnits (50/64 px) — the
        // captured 98.25 = 28 + 8 x (8 + 50/64).
        let (tw_px, gh) = mono_run(label, rp);
        let w = ((28.0 + tw_px) * 64.0) as i64;
        // The 4 px `.dt-viewbtn + .dt-viewbtn` margin is BETWEEN buttons only: an all-day-only
        // day's bar has the List toggle alone, and the capture's toggle is 73.125 = 5 + 63.125 + 5
        // (`dayallday_1920x1080`), not the 77.125 a trailing gap produced.
        toggle_w += w + if i + 1 < labels.len() { 4 * LPU } else { 0 };
        btns.push((bx, w, i, label.to_uppercase(), gh, tw_px));
        bx += w + 4 * LPU;
    }
    let toggle_lu = [toggle_x as i64 * LPU + vb[0], toggle_y as i64 * LPU + vb[1], toggle_w, 46 * LPU];
    let toggle = r(toggle_lu[0], toggle_lu[1], toggle_lu[2], toggle_lu[3]);
    let tog = format!("{bar}>{}", seg("div", &["dt-viewtoggle"], None, 0));
    // `.dt-viewtoggle`: radius 999, 1px `var(--line-soft)`, `rgba(255,255,255,.045)`, soft shadow
    // (`:25-31`); the light block (`:142-144`) repaints the fill and the border.
    let tog_bc = tk.lt.dt_toggle_border().map(str::to_string).unwrap_or_else(|| tk.line_soft.clone());
    b.push_box(toggle, &mk_style(tk.lt.dt_toggle_bg(), [1.0; 4], four(&tog_bc), [999.0; 4], "0 2px 10px rgba(0,0,0,0.10)", plain.clone()), &tog);
    let mut buttons = Vec::new();
    for (i, (x, w, target, text, gh, tw_px)) in btns.iter().enumerate() {
        let active = *target == me;
        let cls: &[&str] = if active { &["dt-viewbtn", "is-active"] } else { &["dt-viewbtn"] };
        let key = format!("{tog}>{}", seg("button", cls, None, i));
        let (bg, shadow, color) = if active {
            // `:40` dark (`rgba(127,214,168,.16)`), `:145-147` light (`rgba(43,114,143,.14)`).
            (tk.lt.dt_active_bg(), if tk.lt.on { "inset 0 0 0 1px rgba(43,114,143,0.26)" } else { "inset 0 0 0 1px rgba(127,214,168,0.24)" }, &tk.fg)
        } else {
            ("transparent", "", &tk.dim)
        };
        let br = r(vb[0] + x, toggle_lu[1] + 5 * LPU, *w, 36 * LPU);
        b.push_box(br, &mk_style(bg, [0.0; 4], four(""), [999.0; 4], shadow, plain.clone()), &key);
        let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", FontStyle { family: MONO_VAR_STACK.into(), size: 13.0, weight: "800".into(), letter_spacing: 0.78, ..btn_font.clone() });
        let line_y = br[1] + (36.0 - gh) / 2.0;
        paint_run_style(b, &st, &format!("{key}~t0"), [br[0] + (br[2] - tw_px) / 2.0, line_y, tw_px.max(1.0), *gh], *gh, text, rp);
        buttons.push((*target, br));
    }
    buttons
}
