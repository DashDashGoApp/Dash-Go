//! `day_boxes` — T3(C3) day-popup CSS box geometry: the timeline subtree of
//! `#pop.daytimelinepop` (viewbar → viewcontent → wrap → grid → hours/hour labels → lines →
//! events → cards) computed in WebKit LayoutUnit (1/64 CSS px) exactly as WebKitGTK 2.52.6
//! lays it out, from the `day_timeline` port's model + card style strings. Proven integer-exact
//! against live captures (`fixtures/layout/webkit_day_*.json`, sanitized geometry-only) at
//! 1920x1080 and 800x480 for five synthetic event sets.
//! Chrome: `#pophead` height comes in as `head_px`; `pop_head_height` ports it from T2 face
//! metrics (the C5r real-font capture proved the old "did not match ascent+descent" seam was
//! the DejaVu fallback face). Everything at/below `#popbody` is derived. The two `when`/title
//! boxes, `#popclose` and the view-toggle buttons are glyph-width/metric boxes and intentionally
//! not in this port's output.
//!
//! Layout facts proven by the captures (all in LU integers, `lu(x) = int(x*64)` truncation):
//! - panel `min(92vw|94vw,980)` border-box; `max-height:88vh` = lu(vh*0.88); content height is
//!   `head + 2 + viewbar + 12 + grid + pad-bottom`, panel = min(maxh, content); scrim centers:
//!   `y = lu((vh − panelH)/2)` (the free-space *halving* truncates, `x` is exact-integer half).
//! - `#popbody` clientHeight = `lu_to_int_down(panelH − head − 2)`; scroll content is
//!   `viewbar + 12 + grid + pad-bottom`; scrollTop = `floor(min(anchor, max_scroll))` — WebKit
//!   scrolls whole pixels, and the port's `scroll_initial` anchor feeds in.
//! - `.dt-viewbar` is sticky: it paints at the body top whenever scrolled (never above it).
//! - grid min-height (`gridHeightPx`) truncates to LU; children are all absolute, so the grid's
//!   content height is 0 and its border-box = min-height (border 1px all round, border-box).
//! - absolute % offsets resolve as `lu(fraction × containing-height)` with the fraction the value
//!   of the *serialized inline style string* (6-decimal "33.333333%" ≠ 1/3); `calc(% + px)`
//!   truncates once on the summed double.
//! - hour labels: line box = `floor(font-size × 1.35)` whole px (C1 rule), first-child
//!   `translateY(0)` + 5px padding-top, last `translateY(-100%)` + 5px padding-bottom,
//!   middles `translateY(-50%)`; painted rect = line box + padding.
//! - `.dt-line` paints its 1px border-top at its 0-height box top.
use super::calendar::cal_wx_geom::{line_box_h, FaceAt};
use super::day_timeline::{DayModel, timeline_card};
use super::launcher::LPU;

fn lu(x: f64) -> i64 { (x * 64.0) as i64 }
fn pxf(v: &str) -> f64 { v.trim_end_matches("px").parse::<f64>().expect("px") }
fn pctf(v: &str) -> f64 { v.trim_end_matches('%').parse::<f64>().expect("%") / 100.0 }

/// A computed box: CSS selector, index within that selector's DOM order, and the LU rect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DayBox {
    pub sel: &'static str,
    pub idx: usize,
    pub x: i64, pub y: i64, pub w: i64, pub h: i64,
}

impl DayBox {
    /// Capture-fixture comparison shape: LU rect as the CSS-px doubles WebKit serialized.
    pub fn rect_f64(&self) -> [f64; 4] {
        [self.x as f64 / 64.0, self.y as f64 / 64.0, self.w as f64 / 64.0, self.h as f64 / 64.0]
    }
}

/// `#pophead` border-box height for the day popup, PORTED from T2 face metrics (was a
/// measurement seam; the C5r real-font capture proved the seam was just the fallback face):
/// `18` top padding + `#poptop` + `8` margin-top(`#popwhen`) + `#popwhen` + `14` bottom
/// padding + `1` border-bottom. `#poptop` = max(`#poptitle` floor(26 x 1.25) = 32, `#popclose`
/// 46 minus its -4 top margin = 42) = 42 — both explicit, face-independent. `#popwhen` is
/// `line-height:normal` at 19px on `var(--mono)`, so its line box is the used face's
/// `round(ascent) + round(descent) + round(lineGap)` (`line_box_h`): DM Mono 500 @19 =
/// 19 + 6 + 0 = 25 -> head 108; 'DM Mono Fallback' (DejaVu Sans Mono x 1.04) @19.76 =
/// 18 + 5 + 0 = 23 -> head 106 (the C3 fallback captures, exactly).
pub fn pop_head_height(when: &FaceAt) -> f64 {
    18.0 + 42.0 + 8.0 + line_box_h(when) + 14.0 + 1.0
}

/// `.dt-allday` section height in LU (`day-timeline-popup.css:42-66`): 1px border + 10px padding
/// on every side, the `All day` label line box (`floor(12 x 1.35)`, the C1 rule) plus its 7px
/// bottom margin, then one card per all-day event — 1px border + 10px padding top/bottom around
/// `.dt-card-title`'s inherited `#popbody` line box (18px x 1.35, `:13` overrides the panel's
/// 1.55) — with the 6px `margin-top` every card but the first carries.
///
/// NO WebKit capture of an all-day day exists (`payload/day.json` has no all-day rows), so these
/// are STRUCTURE blocks, not a pixel gate: the cards must stack inside the section and above the
/// timeline, which is all the F3g all-day tests assert.
pub fn allday_section_h(n: usize) -> i64 {
    if n == 0 { return 0; }
    let label = 16 * LPU; // floor(12 x 1.35)
    let label_block = label + 7 * LPU;
    let card = 2 * LPU + 20 * LPU + lu(18.0 * 1.35);
    (2 + 20) * LPU + label_block + n as i64 * card + (n as i64 - 1).max(0) * 6 * LPU
}

/// The all-day section's internal block metrics `(label line box, card height)` in LU, for the
/// painters that place the label run and each card's title (`popup_day`).
pub fn allday_label_h() -> i64 { 16 * LPU }
pub fn allday_card_h() -> i64 { 2 * LPU + 20 * LPU + lu(18.0 * 1.35) }

pub use super::day_list_bp::{list_card_h, list_card_h_at, list_compact, list_meta_h, list_meta_h_compact, list_time_fs, list_time_lh, list_time_lh_at, list_title_fs, list_title_h, list_title_h_at};

/// The LIST view's laid-out geometry. `.dt-list` is a `flex-direction:column;gap:10px` stack of
/// one `button.dt-list-card` per event (`day-timeline-popup.css:106`) inside `.dt-viewcontent`
/// (a flex column: one child, so it starts at the content top).
///
/// Ground truth: the live device capture `fixtures/day.json` (1920x1080, a TIMED day opened on
/// List — `initial = lite && timed ? "list" : …`, `day-popup.js:189`) has `.dt-list-card`
/// rects `[489,539.5,942,69]`, `[489,618.5,942,69]`, `[489,697.5,942,69]`: 10px gaps, cards
/// 942 wide inside the 980 panel's 18px padding, and 69 tall = `26 + 22 + (6 + 15)` — the same
/// block model this function uses, plus the capture's meta row. That capture carries a
/// household payload, so it is a shape reference here, not a gate; the synthetic
/// `daylist`/`dayallday` captures ARE the gate (`tests/popup_list_capture.rs`) and they show the
/// same 69 px card — the meta row's line box is what `list_card_h` now includes.
pub struct ListGeom {
    /// `#pop` border box.
    pub panel: [i64; 4],
    /// `.dt-viewbar` (sticky, pinned at the body top).
    pub viewbar: [i64; 4],
    /// `.dt-list` border box.
    pub list: [i64; 4],
    /// One card rect per event, in LIST order (`day_timeline::list_order`).
    pub cards: Vec<[i64; 4]>,
    /// Effective scroll offset (whole px) applied to non-sticky body content.
    pub scroll: i64,
    /// `#popbody` clientHeight (whole px, as JS reads it).
    pub body_ch: i64,
    /// `#popbody`'s own top (the scrolling content's origin — the inset row sits here, the sticky
    /// viewbar only starts `inset` below it).
    pub body_y: i64,
    /// The listing's first card offsetTop relative to the body (`fit` seam for `scroll_initial`).
    pub first_card_top: f64,
    /// `@media(max-width:640px)`: `.dt-list-top` is a COLUMN (time under the title, left-aligned).
    pub compact: bool,
    /// `.dt-list-title` / `.dt-list-time` font sizes at this viewport (`:116-117`, `:172-173`).
    pub title_fs: f64,
    pub time_fs: f64,
    /// The time's line box in 1/64 px at this viewport.
    pub time_lh: i64,
}

/// Lay out the LIST view for `n` events. `head_px` is the measured `#pophead` border-box height
/// (chrome seam). The initial scroll is `dtScrollInitialView`'s list branch
/// (`day-popup.js:118-121`): the first card's offsetTop minus `max(18, clientHeight x .10)`,
/// clamped by the body's maximum scroll — on a day whose content fits the panel (every
/// all-day-only day the kiosk opens) that clamp is 0, i.e. an unscrolled list.
pub fn list_boxes(vw: f64, vh: f64, head_px: f64, n: usize, inset: i64) -> ListGeom {
    let mobile = vw < 900.0;
    let (pad_x, pad_b) = if mobile { (12, 16) } else { (18, 22) };
    let viewbar_h: i64 = (if mobile { 64 } else { 70 }) * LPU;
    let gap = 10 * LPU;
    let card = list_card_h_at(vw);
    let list_h = n as i64 * card + (n as i64 - 1).max(0) * gap;
    let panel_w = lu(if mobile { (0.94 * vw).min(980.0) } else { (0.92 * vw).min(980.0) });
    let inner_w = panel_w - 2 * LPU; // #pop border 1px (border-box)
    let content_w = inner_w - 2 * (pad_x as i64) * LPU; // #popbody padding
    // `inset` is `#popbody`'s first child (`calendar-writeback-day-add`, see `day_add_h`).
    let content = inset + viewbar_h + 12 * LPU + list_h + (pad_b as i64) * LPU;
    let head_lu = (head_px * 64.0) as i64;
    let panel_h = lu(vh * 0.88).min(head_lu + 2 * LPU + content);
    let panel_x = ((vw * 64.0 - panel_w as f64) as i64).max(0) / 2;
    let panel_y = ((vh * 64.0 - panel_h as f64) as i64).max(0) / 2;
    let body_y = panel_y + LPU + head_lu;
    let body_ch = (panel_h - head_lu - 2 * LPU) / LPU;
    let max_scroll = (content - (panel_h - head_lu - 2 * LPU)).max(0);
    let first_card_top = (viewbar_h + 12 * LPU) as f64 / 64.0;
    let anchor = crate::layout::day_timeline::scroll_initial(None, "list", body_ch as f64, 0.0, Some(first_card_top));
    let scroll_px = (anchor.unwrap_or(0.0).floor().max(0.0) as i64).min(max_scroll / LPU);
    let scroll = scroll_px * LPU;
    let list_x = panel_x + LPU + (pad_x as i64) * LPU;
    let list_y = body_y + inset + 12 * LPU + viewbar_h - scroll;
    let cards = (0..n)
        .map(|k| [list_x, list_y + k as i64 * (card + gap), content_w, card])
        .collect();
    ListGeom {
        panel: [panel_x, panel_y, panel_w, panel_h],
        // FX105: pinned under the add row (the kiosk's header block, `popup_view::paint`).
        viewbar: [panel_x + LPU, body_y + inset, inner_w, viewbar_h],
        list: [list_x, list_y, content_w, list_h],
        cards,
        scroll: scroll / LPU,
        body_ch,
        body_y,
        first_card_top,
        compact: list_compact(vw),
        title_fs: list_title_fs(vw),
        time_fs: list_time_fs(vw),
        time_lh: list_time_lh_at(vw),
    }
}

/// `#popbody`'s first child when ANY calendar is writable: `div.calendar-writeback-day-add`
/// (`calendar-writeback.css:3`) around one `.calendar-writeback-btn` (`:10`) —
/// `display:flex;justify-content:flex-end;padding:2px 0 10px`, so the row's border box is
/// `2 + 46 + 10 = 58` px: inside the popup the button inherits `#popbody`'s `line-height:1.35`
/// (`day-timeline-popup.css:13`), so its content line box is `floor(18 x 1.35) = 24`, its natural
/// height `2 + 9+9 + 24 = 44` is under the 46 px `min-height`, and the floor decides (captured:
/// `button...primary[0]` is `[1297.90625, 283, 133.09375, 46]`, the row 283 -> 339 = 58).
/// `calendarWritebackMountDayAdd` inserts it as `#popbody`'s FIRST child
/// (`calendar-writeback.js:165-170` `root.insertBefore(row,root.firstChild)`), so it pushes the
/// sticky `.dt-viewbar` and every row below it down by exactly this much.
pub fn day_add_h() -> i64 { 58 * LPU }

/// The `.calendar-writeback-day-add` row's border box inside the popup body: `#popbody`'s padding
/// box at the body top (the button itself is right-aligned inside it, `justify-content:flex-end`).
pub fn day_add_row(content_x: i64, content_w: i64, body_y: i64) -> [i64; 4] {
    [content_x, body_y, content_w, day_add_h()]
}

/// `#popbody` clientHeight (whole px, as JS reads it) for the scroll-anchor seam: identical to
/// `DayGeom::body_ch`, computable before the boxes so `scroll_initial` can consume it. An
/// all-day-only day has no timeline: its content is the `.dt-allday-only` section alone.
pub fn body_client_height(vw: f64, vh: f64, head_px: f64, model: &DayModel, inset: i64) -> f64 {
    let mobile = vw < 900.0;
    let pad_b: f64 = if mobile { 16.0 } else { 22.0 };
    let viewbar_h: i64 = (if mobile { 64 } else { 70 }) * LPU;
    let allday_h = allday_section_h(model.all_day_idx.len());
    let wrap_h = match &model.timeline {
        Some(t) => {
            let grid_h = lu(parse6(t.grid_height_px));
            if allday_h > 0 { allday_h + 12 * LPU + grid_h } else { grid_h }
        }
        None => allday_h + 2 * LPU, // `.dt-allday-only{margin-top:2px}`
    };
    let content = inset + viewbar_h + 12 * LPU + wrap_h + (pad_b as i64) * LPU;
    let panel_h = lu(vh * 0.88).min((head_px * 64.0) as i64 + 2 * LPU + content);
    ((panel_h - (head_px * 64.0) as i64 - 2 * LPU) / LPU) as f64
}

pub struct DayGeom {
    pub boxes: Vec<DayBox>,
    /// Effective scrolled offset (whole px) applied to non-sticky body content.
    pub scroll: i64,
    /// `#popbody` clientHeight (whole px, as JS `clientHeight` reads it).
    pub body_ch: i64,
    /// `#popbody`'s own top: the scrolling content's origin (the writeback row sits here).
    pub body_y: i64,
}

/// Compute the popup body's boxes. `model.timeline` may be `None` for a day with ONLY all-day
/// events: then the body holds the `.dt-allday.dt-allday-only` section and no grid (the F3g
/// all-day variant, `day-popup.js:52-55`). A model with neither a timeline nor all-day rows has
/// nothing to lay out — `day_boxes` returns just the viewbar for it, and `build_popup_day`
/// refuses before calling. `head_px` is the measured `#pophead` border-box height (chrome seam).
/// `anchor` is `scroll_initial(t,"timeline",…)`'s value for this popup (grid offsetTop = viewbar +
/// its 12px margin-bottom, body clientHeight = derived).
pub fn day_boxes(vw: f64, vh: f64, head_px: f64, model: &DayModel, anchor: Option<f64>, inset: i64) -> DayGeom {
    let t = model.timeline.as_ref();
    let mobile = vw < 900.0;
    let (pad_x, pad_b, hours_w, ev_inset, ev_right, hour_fs): (f64, f64, f64, f64, f64, f64) = if mobile {
        (12.0, 16.0, 58.0, 66.0, 8.0, 15.0)
    } else {
        (18.0, 22.0, 70.0, 78.0, 8.0, 17.0)
    };
    let viewbar_h: i64 = (if mobile { 10 + 46 + 8 } else { 14 + 46 + 10 }) * LPU; // padding + toggle 46
    let gap: i64 = 12 * LPU; // viewbar margin-bottom AND viewcontent gap never co-occur (single wrap child)
    let allday_h = allday_section_h(model.all_day_idx.len());
    let grid_h = t.map(|t| lu(parse6(t.grid_height_px))).unwrap_or(0);
    // `.dt-wrap` is a flex column: the all-day section, the 12px gap, then the grid. The
    // all-day-only variant is the section alone, inside `.dt-viewcontent`.
    let wrap_h = match t {
        Some(_) => if allday_h > 0 { allday_h + gap + grid_h } else { grid_h },
        None => allday_h + 2 * LPU, // `.dt-allday-only{margin-top:2px}`
    };
    let body_pad = ((pad_x * 2.0).round() as i64) * LPU;
    let content = inset + viewbar_h + gap + wrap_h + (pad_b as i64) * LPU; // body scroll content, LU
    let panel_w = lu(if mobile { (0.94 * vw).min(980.0) } else { (0.92 * vw).min(980.0) });
    let inner_w = panel_w - 2 * LPU; // #pop border 1px (border-box)
    let panel_h = lu(vh * 0.88).min((head_px * 64.0) as i64 + 2 * LPU + content);
    // Scrim flex-centers: free space is an LU integer, the halving truncates (capture-verified).
    let panel_x = ((vw * 64.0 - panel_w as f64) as i64).max(0) / 2;
    let panel_y = ((vh * 64.0 - panel_h as f64) as i64).max(0) / 2;
    let body_y = panel_y + LPU + (head_px * 64.0) as i64; // body border-box top (1px panel border)
    let body_ch = (panel_h - (head_px * 64.0) as i64 - 2 * LPU) / LPU; // clientHeight reads whole px
    let max_scroll = (content - (panel_h - (head_px * 64.0) as i64 - 2 * LPU)).max(0);
    let scroll_px = (anchor.unwrap_or(0.0).floor().max(0.0) as i64).min(max_scroll / LPU);
    let scroll = scroll_px * LPU;

    let content_x = panel_x + LPU + (pad_x as i64) * LPU;
    let content_w = inner_w - body_pad;
    let grid_w = content_w;
    let grid_x = content_x;
    let wrap_y = body_y + inset + gap + viewbar_h - scroll; // inset row + viewbar + margin-bottom
    let grid_y = wrap_y + if allday_h > 0 && t.is_some() { allday_h + gap } else { 0 };
    let inner_grid_w = grid_w - 2 * LPU;
    let inner_h = grid_h - 2 * LPU;
    let hours_x = grid_x + LPU;
    let hours_y = grid_y + LPU;
    let lines_x = hours_x + (hours_w as i64) * LPU;
    let lines_w = inner_grid_w - (hours_w as i64) * LPU;
    let events_x = grid_x + LPU + (ev_inset as i64) * LPU;
    let events_w = inner_grid_w - (ev_inset as i64) * LPU - (ev_right as i64) * LPU;
    let line_h = ((hour_fs * 1.35) as i64) * LPU; // floor to whole CSS px, then to LU

    let mut boxes = Vec::new();
    let mut push = |sel: &'static str, idx: usize, x: i64, y: i64, w: i64, h: i64| {
        boxes.push(DayBox { sel, idx, x, y, w, h });
    };
    // FX105: the kiosk pins the add row + viewbar as a header block above the scroll port
    // (`popup_view::paint`), so the bar sits right under the row at every scrollTop.
    push(".dt-viewbar", 0, panel_x + LPU, body_y + inset, inner_w, viewbar_h);
    push(".dt-viewcontent", 0, content_x, wrap_y, grid_w, wrap_h);
    if t.is_some() {
        push(".dt-wrap", 0, content_x, wrap_y, grid_w, wrap_h);
        push(".dt-grid", 0, grid_x, grid_y, grid_w, grid_h);
    }
    // `.dt-allday` (`.dt-allday-only` when the day has no timed rows): 1px border + 10px padding,
    // the section label, then the cards in payload order (`day-popup.js:53-57`).
    if allday_h > 0 {
        let sec_y = wrap_y + if t.is_none() { 2 * LPU } else { 0 };
        push(".dt-allday", 0, content_x, sec_y, grid_w, allday_h);
        let inner_x = content_x + LPU + 10 * LPU;
        let inner_w2 = grid_w - 2 * LPU - 20 * LPU;
        let label_y = sec_y + LPU + 10 * LPU;
        push(".dt-section-label", 0, inner_x + 2 * LPU, label_y, inner_w2 - 2 * LPU, allday_label_h());
        let mut card_y = label_y + allday_label_h() + 7 * LPU;
        for k in 0..model.all_day_idx.len() {
            if k > 0 { card_y += 6 * LPU; }
            push(".dt-allday-card", k, inner_x, card_y, inner_w2, allday_card_h());
            card_y += allday_card_h();
        }
    }
    let Some(t) = t else {
        return DayGeom { boxes, scroll: scroll / LPU, body_ch, body_y };
    };
    push(".dt-hours", 0, hours_x, hours_y, (hours_w as i64) * LPU, inner_h);
    push(".dt-lines", 0, lines_x, hours_y, lines_w, inner_h);
    push(".dt-events", 0, events_x, hours_y, events_w, inner_h);
    // Hour labels and grid lines: both loops run startHour..=endHour, same `top`% strings.
    for (k, h) in (t.start_hour..=t.end_hour).enumerate() {
        let p = ((h - t.start_hour) * 60) as f64 / t.total_minutes as f64 * 100.0;
        let f = parse6(p / 100.0); // style.top round trip (CSSOM 6-decimal serialization)
        let last = h == t.end_hour;
        let lbl_h = line_h + if h == t.start_hour || last { 5 * LPU } else { 0 };
        let lbl_y = if h == t.start_hour {
            hours_y
        } else if last {
            hours_y + inner_h - lbl_h
        } else {
            hours_y + (f * inner_h as f64) as i64 - line_h / 2
        };
        let label_w = if mobile { 52 } else { 62 };
        push(".dt-hour", k, hours_x, lbl_y, label_w * LPU, lbl_h);
        push(".dt-line", k, lines_x, hours_y + (f * inner_h as f64) as i64, lines_w, LPU);
    }
    // Cards, in `laid` order (the staging loop appends exactly this order).
    for (k, seg) in t.laid.iter().enumerate() {
        let c = timeline_card(seg, t);
        let x = if c.left == "0px" { events_x } else { events_x + calc_term(&c.left, events_w) };
        let w = if c.width == "100%" { events_w } else { calc_term(&c.width, events_w) };
        let y = if c.stacked {
            hours_y + lu(parse6(pxf(&c.top)))
        } else {
            let f = raw6(pctf(&c.top) * 100.0).parse::<f64>().expect("pct") / 100.0;
            hours_y + (f * inner_h as f64) as i64
        };
        let h = lu(parse6(pxf(&c.height)));
        push(".dt-event", k, x, y, w, h);
    }
    DayGeom { boxes, scroll: scroll / LPU, body_ch, body_y }
}

/// CSSOM inline-style round trip: assigning `el.style.top = (raw)+"%"` serializes the number at
/// 6 decimals (trailing zeros trimmed) and WebKit re-parses THAT — 33.33333333333333 becomes
/// 0.33333333. Every percent/px the port feeds through a style string must take the same path.
pub fn parse6(v: f64) -> f64 { raw6(v).parse::<f64>().unwrap() }
fn raw6(v: f64) -> String {
    let s = format!("{:.6}", v);
    let t = s.trim_end_matches('0').trim_end_matches('.');
    if t == "-0" { "0".to_string() } else { t.to_string() }
}

/// `calc(33.3333% + 2.67px)` against container width `w`: WebKit sums percent-of-container and
/// px in double precision and truncates to LayoutUnit ONCE (capture-verified).
fn calc_term(s: &str, w: i64) -> i64 {
    let inner = s.strip_prefix("calc(").and_then(|s| s.strip_suffix(')')).expect("calc");
    let (a, rest) = inner.split_once('%').expect("percent term");
    let p = a.trim().parse::<f64>().expect("pct") / 100.0;
    let (op, v) = rest.trim().split_once(' ').expect("px term");
    let v = v.trim().trim_end_matches("px").parse::<f64>().expect("px");
    // w is already LU; sum percent-of-container and px*64 in double, truncate to LU once.
    (p * w as f64 + (if op == "+" { v } else { -v }) * 64.0) as i64
}
