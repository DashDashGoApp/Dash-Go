//! F3g-eventpop — the EVENT POPUP surface (`#pop.eventpop`): the generic popup chrome
//! (`popupOpenTransaction`) plus the event body `eventPopupDetails` builds
//! (`app/ui/js/event-popup.js:34-53,69-75`).
//!
//! There is NO committed WebKit capture for this popup (the S2 style table is captured with every
//! popup closed, so it has no `#scrim`/`#pop`/`.event*` owner rows): the gate this module honestly
//! carries is STRUCTURE and TEXT (`tests/popup_event.rs`) — paint order, owner paths, painted
//! strings, wrap behaviour, containment — never a pixel MAD. Colours come from the table's resolved
//! theme custom properties (the `weeknum.rs`/`popup_day.rs` seam) with basic-palette literals as the
//! base-table fallback; the box model is ported from `dashboard/popups-alerts-maps.css:2-45,145-152`
//! and `dashboard/event-popup-compact.css:4-34`, cited where used.
//!
//! Pure BUILDER: it never opens anything. It returns the painted items plus the `#pop`/`#popclose`
//! rects READ BACK off them, so the future trigger can hit-test without guessing geometry.
//! `calendarWritebackEventActions`' READY section lives in `popup_event_actions`, witnessed by the
//! `evpop3` unit. The interactive map block (`loadEventMap`'s toolbar, stage and tile) lives in
//! `event_map` and is painted between the meta row and the description by [`build_popup_event_map`];
//! [`build_popup_event`] is the map-absent build (`MapState::Off`, `draw`'s `wrap.remove()`).
//!
//! WITNESS: `fixtures/visual/scenes/evpop{,_2,_3}_1920x1080.json` (1.5.26 in WebKitGTK 2.52.6 at
//! the lite 1920x1080 profile) join this builder box-for-box, run-for-run AND line-wrap-for-line-wrap
//! in `tests/popup_event_capture.rs`: `evpop` calendar-only, `evpop2` location + description,
//! `evpop3` writeback actions. It corrected three things here: the calendar row's own div is the
//! bordered box (the `.eventcalname` span paints nothing), `#popwhen`'s lines are owned by
//! `span.wstart`/`span.wend`, and a calendar-only event DOES paint "No additional details."
//! (`event-popup.js:75` gates on `!ev.location && !details.desc`) — this header used to document the
//! opposite as a deliberate divergence.
use std::sync::Arc;

use crate::layout::calendar::cal_head::WEEKDAY_SHORT;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::time::civil::{days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::keys::seg;
use super::paint::{paint_run_style, wrap_lines};

use super::event_map::{self, MapState};
use super::popup_event_actions::{paint_actions, section_h, WbNote};
use super::popup_event_meta::{meta_row, paint_meta, MetaRow};
use super::Builder;

/// `Intl` short month names at `en-US` (`FMT.popDay`'s `month:"short"`).
const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
pub(super) const BODY_LH: f64 = 23.0; // `#popbody` 17 px / 1.4 line box FLOORED to whole px (23.8 -> 23)
/// Title face — the dashboard's body face, 26 px at the base `#poptitle` rule.
pub(super) const SANS: &str = "Libre Franklin";

/// The event facts the popup spells out (`eventPopupWhen` + `eventPopupDetails` inputs).
#[derive(Default, Clone, Debug)]
pub struct EventFacts {
    pub title: String, // `ev.title`; the JS falls back to `"(no title)"` when empty
    pub start_ms: i64,
    pub end_ms: Option<i64>,
    pub all_day: bool,
    pub location: String, // `ev.location` — `.eventlocationtext` (not the interactive `.locbtn`)
    pub description: String, // `ev.desc` — `.eventpopupdesc`
    pub calendar: String, // `ev.cal.name` — `.eventcalendar`
    /// `calendarWritebackEventActions` paints its READY section: `ev.writeback.candidate` plus a
    /// writable, enabled calendar with `deleteAllowed` (calendar-writeback.js:106-145). The capture
    /// stubs the status registry; there is no live fetch in the builder.
    pub writeback: bool,
    /// `canOccurrenceEdit||canSeriesEdit||canSkip` (`:138`): the `Manage recurring event` button.
    pub writeback_recurring: bool,
    /// `cap.deleteRequiresPin` (`calendar-writeback.js:141-144`): the ready section paints NO
    /// Delete button and adds the PIN hint note instead. Default `false` keeps the committed
    /// `evpop3` witness (both buttons) byte-identical.
    pub writeback_pin: bool,
    /// FX62 — a NON-READY arm (`calendar-writeback.js:122-137`): one note, no action row.
    pub writeback_note: Option<WbNote>,
    /// FX58 — the capability check's INPUTS: `ev.writeback` (only when `candidate===true`, `:108`)
    /// + the `calUrl` a registry row is matched by (`:60`). `Some` = the section is still OWED (the
    /// first frame paints without it, `:106-112`; `kiosk::calcap` rebuilds the popup when the answer
    /// lands); `None` = this event never dials `/api/calendar/writeback/status` at all.
    pub writeback_input: Option<(serde_json::Value, String)>,
}

pub use super::popup_event_surface::{event_scroll, EventPopup};

const PANEL_KEY: &str = "div.eventpop#pop[0]";
const CLOSE_KEY: &str = "button#popclose[0]";

/// Build the event-popup overlay. `base` is the dashboard's already-built display list: its body
/// item supplies the viewport and the V2 owner root. `zone` formats the start/end wall clock.
pub fn build_popup_event(facts: &EventFacts, zone: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> EventPopup {
    build_with(facts, &MapState::Off, zone, table, base, rp)
}

/// The same popup with its EVENT MAP block (`event_map`): `MapState::Loading` while the metadata is
/// in flight, `Ready` for the toolbar + stage, `Off` when the metadata answer was not ok.
pub fn build_popup_event_map(facts: &EventFacts, map: &MapState, zone: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> EventPopup {
    build_with(facts, map, zone, table, base, rp)
}

fn build_with(facts: &EventFacts, map: &MapState, zone: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> EventPopup {
    let (vw, vh, body) = frame_of(base, table);
    let p = geometry(vw);
    let mut g = layout(&p, vw, vh, facts, map, zone, rp);
    let panel_h = g.total_h.min(vh - 24.0).max(0.0);
    let panel_y = lu((vh - panel_h) * 0.5);
    let panel_x = lu((vw - p.w) * 0.5);
    let tk = Tokens::of(table);

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body}>{}", seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["eventpop"], Some("pop"), 0));
    let panel_key = panel.clone(); // the scrolled subtree's root (`#pop.eventpop`)
    let plain = font(MONO_VAR_STACK, 17.0, "400", BODY_LH);
    // `#scrim` rgba(0,0,0,.7) (`popups-alerts-maps.css:3-7`); `#pop` paints
    // `linear-gradient(var(--panel),var(--panel)),var(--bg)` + 1px `var(--line)` + `14` radius
    // + `0 16px 60px rgba(0,0,0,.48)` (`:10-21`).
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, p.w, panel_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    // `#pophead`: padding `14px 18px 12px` (13/14/11 under 640), 1px bottom `var(--line-soft)`,
    // `0 8px 18px rgba(0,0,0,.14)` (`event-popup-compact.css:9`, `popups-alerts-maps.css:25-30`).
    // ONE clip for the whole scrolled content: `#pop.eventpop` IS the scroll root, so the head and the
    // body move together inside the panel's padding box (see `popup_event_surface.rs`).
    b.push_clip([panel_x + 1.0, panel_y + 1.0, p.w - 2.0, panel_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    // FX88: `#pop` clips the head to its 14 px top corners; rect-only masks mean the head carries it.
    b.push_box([panel_x + 1.0, head_y, p.w - 2.0, g.head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [13.0, 13.0, 0.0, 0.0], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let text_x = panel_x + 1.0 + p.hpad;
    // `#poptitle` (`event-popup-compact.css:10`): `clamp(22px,3.1vw,30px)` / 1.16, `var(--fg)`.
    for (i, line) in g.title.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        paint_run(&mut b, &key, &tk.fg, SANS, g.title_fs, "700", g.title_lh, text_x, head_y + p.htop + i as f64 * g.title_lh, line, rp);
    }
    // `#popwhen` (`event-popup-compact.css:11`, `popups-alerts-maps.css:34-36`): mono
    // `clamp(16px,2.15vw,19px)` / 1.28, `margin-top:7px`, column `gap:3px`; `.wstart` is
    // `var(--accent)`, `.wend` `var(--endtime)`.
    let when_y = head_y + p.htop + g.top_h + 7.0;
    for (i, (role, text)) in g.when.iter().enumerate() {
        // `eventPopupWhen` wraps each line in its own `span.wstart` / `span.wend` (`:2-11`), so the
        // run's owner leaf is the SPAN, not `#popwhen` — the capture joins on exactly that.
        let key = format!("{head}>{}>{}~t0", seg("div", &[], Some("popwhen"), 1), seg("span", &[role], None, i));
        let color = if *role == "wstart" { &tk.accent } else { &tk.endtime };
        paint_run(&mut b, &key, color, MONO_VAR_STACK, g.when_fs, "400", g.when_lh, text_x, when_y + i as f64 * (g.when_lh + 1.0), text, rp);
    }
    // `#popclose`: 46x46, `margin:-4px -4px 0 0` (`popups-alerts-maps.css:145-152`).
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [panel_x + p.w - 1.0 - p.hpad - 46.0 + 4.0, head_y + p.htop - 4.0, 46.0, 46.0];
    let (close_bg, close_line) = (tk.lt.close_bg(), tk.lt.child_border(&tk.line_soft));
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    let glyph = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font("Sans", 22.0, "400", 22.0));
    paint_run_style(&mut b, &glyph, &format!("{close}~t0"), [close_r[0] + 14.0, close_r[1] + 12.0, 18.0, 22.0], 22.0, "\u{d7}", rp);
    // NO pop here: the clip pushed at `#pop`'s padding box stays in force for the BODY. `#pop.eventpop`
    // is the one scroll root (`event-popup-compact.css:1-7`), so the head and the body are clipped by
    // the same port and the port is what the scroll travels under — the `#popbody` items keep this
    // clip (`popscroll::painted` never moves it), and dropping it let a long description paint below
    // the panel's border box.

    // `#popbody` paints nothing (`popups-alerts-maps.css:37`); padding `12px 18px 16px` (11/12/14
    // under 640, `event-popup-compact.css:12,86`), 17 / 1.4, normal wrap.
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let ox = panel_x + 1.0 + p.bpad;
    let inner_w = p.w - 2.0 - 2.0 * p.bpad;
    let mut y = head_y + g.head_h + p.btop;
    let mut div_i = 0usize;
    let mut locbtn = None;
    if let Some(meta) = g.meta.as_mut() {
        let meta_key = format!("{body_key}>{}", seg("div", &["eventpopupmeta"], None, div_i));
        div_i += 1;
        locbtn = paint_meta(&mut b, meta, &tk, rp, &meta_key, ox, y);
        y += meta.row_h;
    }
    let mut map_origin = None;
    if g.map_h > 0.0 {
        // Between the meta row and the description, in DOM order (`event-popup.js:73`).
        map_origin = Some([ox, y + event_map::DESC_GAP]);
        y += event_map::paint(&mut b, &tk, &body_key, div_i, ox, y + event_map::DESC_GAP, inner_w, vw, vh, map, rp);
        y += event_map::DESC_GAP;
        div_i += 1;
    }
    if !g.desc.is_empty() {
        let desc_key = format!("{body_key}>{}", seg("div", &["eventpopupdesc"], None, div_i));
        let top_y = if g.meta.is_some() { y + 10.0 } else { y };
        for (i, line) in g.desc.iter().enumerate() {
            paint_run(&mut b, &format!("{desc_key}~t{i}"), &tk.dim, SANS, 17.0, "400", BODY_LH, ox, top_y + i as f64 * BODY_LH, line, rp);
        }
        y = top_y + g.desc.len() as f64 * BODY_LH;
    } else if facts.location.is_empty() {
        // `.eventpopupnone` (`event-popup.js:75`, `!ev.location && !details.desc`) inherits
        // `#popbody`'s 17 / 1.4 `var(--dim)`. A calendar-only event paints it too — the capture
        // proves that (calendar row AND this line), so the meta block is NOT a detail here.
        let key = format!("{body_key}>{}~t0", seg("div", &["eventpopupnone"], None, div_i));
        paint_run(&mut b, &key, &tk.dim, SANS, 17.0, "400", BODY_LH, ox, y, "No additional details.", rp);
        y += BODY_LH;
    }
    let mut hits = Vec::new();
    if facts.wb_section() {
        hits = paint_actions(&mut b, &tk, rp, &body_key, ox, y + 14.0, p.w - 2.0 - 2.0 * p.bpad, facts);
    }
    b.pop_clip();

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    let panel = box_rect(&items, PANEL_KEY).unwrap_or([panel_x, panel_y, p.w, panel_h]);
    let map_origin = map_origin.filter(|_| matches!(map, MapState::Ready(_)));
    let scroll = event_scroll(panel_key, panel, panel_h, g.total_h);
    EventPopup { close: box_rect(&items, CLOSE_KEY), items, panel, map_origin, map_inner_w: inner_w, locbtn, scroll, boxes, runs, hits }
}

/// `#pop.eventpop` width `min(94vw,760px)` (`event-popup-compact.css:5-6`) and the head/body
/// paddings per tier (`:9,12,85-86`).
struct Geom { w: f64, hpad: f64, htop: f64, hbot: f64, bpad: f64, btop: f64, bbot: f64 }

fn geometry(vw: f64) -> Geom {
    let w = (0.94 * vw).min(760.0);
    if vw <= 640.0 { Geom { w, hpad: 14.0, htop: 13.0, hbot: 11.0, bpad: 12.0, btop: 11.0, bbot: 14.0 } }
    else { Geom { w, hpad: 18.0, htop: 14.0, hbot: 12.0, bpad: 18.0, btop: 12.0, bbot: 16.0 } }
}

/// The painted layout, computed before any item exists so the height and the paint cannot drift.
struct Layout {
    title: Vec<String>, title_fs: f64, title_lh: f64,
    when: Vec<(&'static str, String)>, when_fs: f64, when_lh: f64,
    top_h: f64, head_h: f64, meta: Option<MetaRow>, desc: Vec<String>, total_h: f64, map_h: f64,
}

/// Everything the height and the paint both need. `rp` measures/wraps; nothing is painted here.
fn layout(p: &Geom, vw: f64, vh: f64, facts: &EventFacts, map: &MapState, zone: &Zone, rp: &mut Replay) -> Layout {
    let title_fs = clamp(0.031 * vw, 22.0, 30.0);
    // Explicit `line-height` boxes FLOOR to whole px (30*1.16=34.8 -> 34, 19*1.28=24.32 -> 24):
    // the capture's `#pophead` is 125 px, which only closes with the floored boxes + the 1 px
    // `#popwhen` grid gap (`event-popup-compact.css:11`, `gap:1px`).
    let title_lh = (title_fs * 1.16).floor();
    let title_avail = (p.w - 2.0 - 2.0 * p.hpad - 46.0 - 12.0).max(40.0);
    let mut title = wrap_lines(&title_text(facts), title_avail, &mut |s| rp.measure_cached(s, SANS, 700, title_fs as f32, 0.0).width as f64);
    if title.is_empty() {
        title.push(title_text(facts));
    }
    let when = when_runs(facts, zone);
    let when_fs = clamp(0.0215 * vw, 16.0, 19.0);
    let when_lh = (when_fs * 1.28).floor();
    let when_h = when.len() as f64 * when_lh + (when.len().saturating_sub(1)) as f64 * 1.0;
    let top_h = (title.len() as f64 * title_lh).max(42.0);
    let head_h = p.htop + top_h + 7.0 + when_h + p.hbot + 1.0;

    let inner_w = p.w - 2.0 - 2.0 * p.bpad;
    let meta = meta_row(vw, facts, rp, inner_w);
    let desc = desc_lines(facts, inner_w, rp);
    // `showEventPopup` appends `.eventmap` between the meta row and the description
    // (`event-popup.js:72-78`); `.eventmap`'s own `margin-top:10px` (`event-popup-compact.css:35`).
    let map_h = event_map::block_height(inner_w, vw, vh, map);
    let map_h = if map_h > 0.0 { event_map::DESC_GAP + map_h } else { 0.0 };
    let mut y = meta.as_ref().map(|m| m.row_h).unwrap_or(0.0) + map_h;
    if !desc.is_empty() {
        y += if meta.is_some() || map_h > 0.0 { 10.0 } else { 0.0 } + desc.len() as f64 * BODY_LH;
    } else if facts.location.is_empty() {
        // `eventPopupDetails`/`showEventPopup`: the line is gated on `!ev.location && !details.desc`,
        // NOT on the meta block — a calendar-only event paints its calendar row AND this line.
        y += BODY_LH;
    }
    // `calendarWritebackEventActions`: `margin-top:14px` + the 85 px section
    // (`calendar-writeback.css:5-10`), after every detail node.
    if facts.wb_section() {
        y += 14.0 + section_h(rp, p.w - 2.0 - 2.0 * p.bpad, facts);
    }
    // `#popbody`'s padding is `12px 18px 16px` (11/12/14 under 640): bpad is the HORIZONTAL 18,
    // the bottom edge is its own 16 px (`event-popup-compact.css:12`).
    let total_h = 2.0 + head_h + p.btop + p.bbot + y;
    Layout { title, title_fs, title_lh, when, when_fs, when_lh, top_h, head_h, meta, desc, total_h, map_h }
}

/// `div.eventpopupdesc` — the description wrapped at the body width (`overflow-wrap:anywhere` is
/// approximated by the same greedy word wrap the sidebar uses).
fn desc_lines(facts: &EventFacts, width: f64, rp: &mut Replay) -> Vec<String> {
    let text = facts.description.replace(['\n', '\r'], " ");
    if text.trim().is_empty() {
        return Vec::new();
    }
    wrap_lines(&text, width, &mut |s| rp.measure_cached(s, SANS, 400, 17.0, 0.0).width as f64)
}

/// `#poptitle` text: the JS falls back to `"(no title)"`.
fn title_text(f: &EventFacts) -> String {
    if f.title.is_empty() { "(no title)".to_string() } else { f.title.clone() }
}

/// `eventPopupWhen` (`event-popup.js:2-11`): `".wstart"` first, `".wend"` only when the end is a
/// different instant. All-day events collapse to one `"<day> · All day"` line.
fn when_runs(f: &EventFacts, z: &Zone) -> Vec<(&'static str, String)> {
    if f.all_day {
        return vec![("wstart", format!("{} \u{b7} All day", pop_day(z, f.start_ms)))];
    }
    let mut out = vec![("wstart", format!("Starts {} \u{b7} {}", pop_day(z, f.start_ms), clock(z, f.start_ms)))];
    if let Some(end) = f.end_ms.filter(|e| *e != f.start_ms) {
        let label = if same_day(z, f.start_ms, end) { clock(z, end) } else { format!("{} \u{b7} {}", pop_day(z, end), clock(z, end)) };
        out.push(("wend", format!("Ends {label}")));
    }
    out
}
/// `FMT.popDay.format(ms)` — `{weekday:"short",month:"short",day:"numeric"}` at `en-US`, "Mon, Nov 25".
pub(super) fn pop_day(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    let dow = weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
    format!("{}, {} {}", WEEKDAY_SHORT[dow], MONTHS_SHORT[l.month as usize - 1], l.day)
}
/// `FMT.time.format(ms)` at the kiosk's 24-hour clock: zero-padded `HH:MM` (`day_text` rule).
fn clock(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    format!("{:02}:{:02}", l.hour, l.min)
}
fn same_day(z: &Zone, a: i64, b: i64) -> bool {
    let (x, y) = (z.local(a), z.local(b));
    (x.year, x.month, x.day) == (y.year, y.month, y.day)
}
/// fallback so an empty base still yields a well-formed surface instead of panicking.
fn frame_of(base: &Scene, table: &StyleTable) -> (f64, f64, String) {
    for it in &base.items {
        let (Some(owner), Kind::Box(bx)) = (&it.owner, &it.kind) else { continue };
        if owner.ends_with(">body[0]") {
            return (bx.r[2] as f64, bx.r[3] as f64, owner.clone());
        }
    }
    (table.viewport[0] as f64, table.viewport[1] as f64, "html[0]>body[0]".to_string())
}
/// The painted box of the first item whose owner ends with `suffix`, `[x, y, w, h]` — the same
/// read-back shape `daypop::box_rect`/`surfaces::box_rect` use. The item's own box geometry is
/// preferred over `Item::bbox`, which is damage bounds and inflates by the panel's 60 px shadow.
fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        if let Kind::Box(bx) = &it.kind {
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            return (r[2] > 0.0 && r[3] > 0.0).then_some(r);
        }
        let [x0, y0, x1, y1] = it.bbox;
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        (r[2] > 0.0 && r[3] > 0.0).then_some(r)
    })
}
pub(super) fn measure(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, 0.0).width as f64
}
fn clamp(v: f64, lo: f64, hi: f64) -> f64 { v.max(lo).min(hi) }
/// LayoutUnit snap (`1/64 px`) — the grid the popup box model quantizes to.
fn lu(v: f64) -> f64 { (v * 64.0).round() / 64.0 }
/// Theme custom properties (`StyleTable::vars`) with the basic-palette literals as fallback.
pub(super) struct Tokens { pub(super) panel: String, pub(super) bg: String, pub(super) fg: String, pub(super) dim: String, pub(super) dimmer: String, pub(super) line: String, pub(super) line_soft: String, pub(super) accent: String, pub(super) endtime: String, pub(super) card: String, pub(super) danger: String, pub(super) lt: super::popup_light::Light }

impl Tokens {
    pub(super) fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            panel: super::popup_tint::flat_panel(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgb(10, 10, 13)")),
            bg: g("--bg", "rgb(10, 10, 13)"),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            dimmer: g("--dimmer", "rgb(108, 108, 118)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            accent: g("--accent", "rgb(127, 214, 168)"),
            endtime: g("--endtime", "rgb(192, 160, 112)"),
            card: g("--card", "rgb(20, 24, 30)"),
            danger: g("--danger", "rgb(217, 154, 154)"),
            lt: super::popup_light::Light::of(t),
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_run(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: &str, line_h: f64, x: f64, y: f64, text: &str, rp: &mut Replay) {
    let m = rp.measure_cached(text, family, weight.parse::<u32>().unwrap_or(400), size as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, size, weight, line_h));
    paint_run_style(b, &st, key, [x, y, (m.width as f64).max(1.0), gh], line_h, text, rp);
}

pub(super) fn four(s: &str) -> [String; 4] { std::array::from_fn(|_| s.to_string()) }
fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] { [a.to_string(), b.to_string(), c.to_string(), d.to_string()] }

pub(super) fn font(family: &str, size: f64, weight: &str, line_h: f64) -> FontStyle {
    FontStyle {
        family: family.into(), size, weight: weight.into(), style: "normal".into(), letter_spacing: 0.0,
        line_height: format!("{line_h}").into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "nowrap".into(), text_overflow: "clip".into(),
    }
}

pub(super) fn mk_style(bg: &str, bw: [f64; 4], bc: [String; 4], rad: [f64; 4], shadow: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: bg.into(), opacity: 1.0,
        border_width: bw, border_color: bc, border_radius: rad, box_shadow: shadow.into(),
        border_style: bw.map(|w| if w > 0.0 { "solid".into() } else { "none".into() }),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
