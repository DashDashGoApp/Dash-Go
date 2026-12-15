//! F3g-trigger — the DAY POPUP behind `Action::DayPopup`: the day's payload from the LIVE data,
//! the C3 day model, and the painted surface handed to the overlay slot.
//!
//! The pieces already existed and are reused, never re-derived here:
//! * the payload is the same event cache the calendar cells are built from — the SELECTION rule is
//!   `scene::chip_events`'s (`div.daycell` cell offsets are day offsets from today), so a popup
//!   opened from a cell shows exactly the rows that cell counts;
//! * geometry is `layout::day_timeline::build_day_model` + `scene_build::popup_day`, already gated
//!   against the WebKit day captures by `tests/popup_day.rs`;
//! * the panel rect is the popup's OWN `#pop` box as painted — read back off the built items
//!   (`panel_rect`), so the slot's tap-outside test can never drift from the picture. The same
//!   read-back gives the `#popclose` box, which the slot treats as the dismiss area.
//!
//! F3g-eventtrig: the popup also hands the slot its CARD INDEX — which painted card box stands for
//! which payload row — plus one `EventFacts` per row, so a tap INSIDE the open popup can resolve
//! the card under it and open the event popup (`surfaces::tap`). The card boxes are read back off
//! the painted items by their owner key (`button.dt-list-card[k]` in the List view,
//! `button.dt-event.dt-event-<mode>[e]` in the Timeline, `button.dt-allday-card[k]` in the all-day
//! section — exactly the elements `dtMarkEventCard` stamps `data-dt-evid` on,
//! `event-popup.js:263-266`), and the row they stand for is the one that painted them
//! (`list_rows[k].0` / `timeline.laid[e].i` / `all_day_idx[k]`), so the card a tap lands on is the
//! card whose title it was drawn with. No geometry is re-derived here.
//!
//! `dispatch` is the frame loop's `ACTION` seam: it executes what the action table can execute and
//! otherwise returns the `ACTION <variant> <args> (emitted)` line the loop prints — except for a
//! `DayPopup` it can build, which opens silently (the brief's happy path prints nothing new).
use serde_json::{json, Value};

use crate::data::model::CalendarEvent;
use crate::data::DashboardData;
use crate::layout::day_timeline::{build_day_model, DayModel};
use crate::render::scene::Kind;
use crate::render::{Item, Replay, Scene};
use crate::scene_build::{build_popup_day_wb, DayText, EventFacts};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::actions::{self, Action, Date};
use super::overlay::{CardHit, Overlay, OverlayKind, OverlaySlot, OverlayView, ViewSet};
use super::popscroll::ScrollBox;
use super::regions::Region;

/// The owner suffixes `popup_day` paints for the panel and its close button (both below `#scrim`).
const PANEL_KEY: &str = "div.daytimelinepop#pop[0]";
const CLOSE_KEY: &str = "button#popclose[0]";

/// One day's popup INPUTS: the payload `{d, events}` (`DayText`/`build_day_model` take), that
/// day's local midnight, and one `EventFacts` per payload row. A rebuild (FX58: the `+ Add event`
/// row landing) needs nothing else — no dashboard data is held alive by an open popup.
#[derive(Clone, Debug)]
pub struct Payload {
    /// `{d, events}` — what `DayText` and `build_day_model` take.
    pub day: Value,
    pub evs: Vec<(i64, Option<i64>, bool)>,
    pub day_ms: i64,
    /// One `EventFacts` per payload row, in payload order (`CardHit::fact` indexes THIS vector).
    pub facts: Vec<EventFacts>,
}

/// One built day popup: the surface, the `+ Add event` row's box (armed for the tap) and the day
/// it stands for.
pub struct Built {
    pub ov: Overlay,
    pub add: Option<[f64; 4]>,
    pub day_ms: i64,
}

/// What a REPAINT must carry over: the row's insertion moves everything below it down by
/// `day_add_h()`, so the reader keeps the same `scrollTop`, the same view and the same
/// already-presented set — never the anchor a FRESH build would recompute
/// (`day-popup.js:112-129` jumps only on a view's first mount).
pub struct Keep {
    pub active: usize,
    pub offset: f32,
    pub seen: Vec<bool>,
}

pub(crate) fn day_payload(data: &DashboardData, z: &Zone, date: Date, today_ms: i64) -> Payload {
    let day_ms = z.utc_from_local_pick(date.y as i64, date.m as i64, date.d as i64, 0, 0, 0, false);
    // Civil-date offsets: an ms difference / 86 400 000 truncates across spring-forward.
    let off = crate::layout::calendar::cal_dates::day_diff(z, today_ms, day_ms);
    let rows: Vec<&CalendarEvent> = data
        .events
        .events
        .iter()
        .filter(|e| crate::layout::calendar::cal_dates::day_diff(z, today_ms, e.start_ms) == off)
        .collect();
    let events: Vec<Value> = rows
        .iter()
        .map(|e| {
            let mut o = json!({ "startMs": e.start_ms, "endMs": e.end_ms, "allDay": e.all_day, "title": e.title });
            // `dtEventColor` (`event-popup.js:229`) reads `ev.cal.color`: the card tint needs it on
            // the row, the same way `chip_events` puts it on the grid chip (`scene.rs`).
            if !e.cal_color.is_empty() {
                o["color"] = json!(e.cal_color);
            }
            o
        })
        .collect();
    let evs: Vec<(i64, Option<i64>, bool)> = rows.iter().map(|e| (e.start_ms, e.end_ms, e.all_day)).collect();
    // One `EventFacts` per payload row, in payload order — `CardHit::fact` indexes THIS vector. The
    // card title comes from the same payload row, so the popup the tap opens spells the title the
    // card was drawn with; location/description/calendar are the cache row's own fields (the day
    // payload carries only the four keys the day model needs).
    //
    // FX58: the WRITEBACK section is not painted here and is not resolved here. `evtap::facts_of`
    // is the one derivation a card tap and a chip/agenda tap share, and it hands the capability's
    // INPUTS (`writeback_input`) over: the event popup a card opens paints its first frame without
    // the section and `kiosk::calcap` adds it when the registry answers — exactly
    // `calendarWritebackEventActions` (`calendar-writeback.js:106-112`). Reading the registry per
    // card here would ALSO be N synchronous reads on the frame thread, which is what FX58 removes.
    let facts: Vec<EventFacts> = rows.iter().map(|e| super::evtap::facts_of(e)).collect();
    Payload { day: json!({ "d": off, "events": events }), evs, day_ms, facts }
}

/// The painted box of the first item whose owner ends with `suffix`, as a screen-space
/// `[x, y, w, h]` — the item's own `bbox` is `[x0, y0, x1, y1]`.
fn box_rect(items: &[std::sync::Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        let [x0, y0, x1, y1] = it.bbox;
        let r = [x0 as f64, y0 as f64, (x1 - x0) as f64, (y1 - y0) as f64];
        (r[2] > 0.0 && r[3] > 0.0).then_some(r)
    })
}

/// Which painted element a card box belongs to — the three `dtMarkEventCard` callers.
#[derive(Clone, Copy)]
enum CardKind {
    /// `button.dt-list-card[k]` (the List view, `dtBuildListCard`) — painted in `list_rows` order.
    List,
    /// `button.dt-event[.dt-event-<mode>][e]` (the Timeline grid, `dtBuildTimelineCard`) — painted
    /// in `timeline.laid` order.
    Timed,
    /// `button.dt-allday-card[k]` (the mixed day's all-day section, `dtBuildAllDayCard`).
    AllDay,
}

/// The trailing `[k]` of an owner key segment, as written by `keys::seg`.
fn seg_index(s: &str) -> Option<usize> {
    s.strip_suffix(']')?.rsplit('[').next()?.parse().ok()
}

/// Every painted event CARD in `items`, with the element it is and its index among its siblings.
/// The card's box is the item's OWN box rect (`Kind::Box::r`) — `Item::bbox` is damage bounds and
/// inflates by the card's shadow, which would make neighbouring cards overlap.
fn card_boxes(items: &[std::sync::Arc<Item>]) -> Vec<(CardKind, usize, [f64; 4])> {
    items
        .iter()
        .filter_map(|it| {
            let last = it.owner.as_deref()?.rsplit('>').next()?;
            let (kind, idx) = if let Some(rest) = last.strip_prefix("button.dt-list-card[") {
                (CardKind::List, seg_index(rest)?)
            } else if let Some(rest) = last.strip_prefix("button.dt-event.") {
                (CardKind::Timed, seg_index(&rest[rest.find('[')?..])?)
            } else if let Some(rest) = last.strip_prefix("button.dt-allday-card[") {
                (CardKind::AllDay, seg_index(rest)?)
            } else {
                return None;
            };
            let Kind::Box(bx) = &it.kind else { return None };
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            (r[2] > 0.0 && r[3] > 0.0).then_some((kind, idx, r))
        })
        .collect()
}

/// One view's card index: the payload row each painted card box stands for. A card whose row
/// cannot be resolved (an index past the model — never seen) is simply not tappable.
fn cards(items: &[std::sync::Arc<Item>], model: &DayModel, list: &[(usize, String, String)]) -> Vec<CardHit> {
    card_boxes(items)
        .into_iter()
        .filter_map(|(kind, idx, rect)| {
            let fact = match kind {
                CardKind::List => list.get(idx)?.0,
                CardKind::Timed => model.timeline.as_ref()?.laid.get(idx)?.i,
                CardKind::AllDay => *model.all_day_idx.get(idx)?,
            };
            Some(CardHit { rect, fact })
        })
        .collect()
}

/// Build one day popup. `writeback` is `calendarWritebackMountDayAdd`'s row (`:165-170`); `keep`
/// carries a REPAINT's scroll/view state (see [`Keep`]) — `None` is a fresh open, whose layout
/// bakes its own initial anchor (`scroll_initial`, `day-popup.js:112-129`).
///
/// The slot receives EVERY view the popup built (Timeline + List on a day with timed rows, List
/// alone on an all-day-only day) as a `ViewSet`, so the view toggle is a tap-time swap
/// (`overlay::on_tap`); the panel and dismiss boxes come from the DEFAULT view's own layout, which
/// is what the slot's tap-outside test uses. Each view also carries its own CARD INDEX (the card
/// boxes read back off that view's items plus the payload row each stands for) and the surface gets
/// one `EventFacts` per payload row — `surfaces::tap` turns a card tap into the event popup, and a
/// view switch swaps `cards` along with `items` (`Overlay::sync`).
pub fn build(
    p: &Payload,
    z: &Zone,
    table: &StyleTable,
    base: &Scene,
    vp: (f64, f64),
    writeback: bool,
    keep: Option<Keep>,
    rp: &mut Replay,
) -> Option<Built> {
    let model = build_day_model(z, p.day_ms, &p.evs, vp.0, vp.1);
    let dt = DayText::of(&p.day, p.day_ms, z);
    let rows = dt.list_rows();
    // `calendarWritebackMountDayAdd` (`calendar-writeback.js:165-170`): the `+ Add event` row is
    // mounted when ANY calendar is writable — the caller passes that, because the registry read is
    // a promise (`calcap`) and the first frame paints without the row.
    // F25-5: the popup reads its colours off `StyleTable::vars` (`popup_event::Tokens::of`), so
    // hand it the RAW palette (rule 1: a declared alpha must not be narrowed to 8 bits before the
    // paint reads it). The table's geometry/signatures are untouched — only `vars` changes.
    let ink = crate::visual::theme_ink::Ink::from_table(table);
    let themed = ink.raw_table(table);
    let pop = build_popup_day_wb(&model, &dt, &themed, base, rp, writeback);
    // Every box the slot uses is read back off the PAINTED items (the `#pop` and `#popclose`
    // boxes of each view), so the tap-outside/dismiss areas can never drift from the picture —
    // the same seam this module used before the List view existed.
    let views: Vec<OverlayView> = pop
        .views
        .iter()
        .map(|v| OverlayView {
            items: v.items.clone(),
            panel: box_rect(&v.items, PANEL_KEY).unwrap_or(v.panel),
            dismiss: box_rect(&v.items, CLOSE_KEY),
            toggles: v.buttons.clone(),
            cards: cards(&v.items, &model, &rows),
            // The view's own `#popbody` port: the panel clamps at 88vh and the body scrolls
            // (`day-timeline-popup.css:2-15`). Its layout already applied the initial anchor
            // (`scroll_initial`, `day-popup.js:112-129`), which `base` records.
            scroll: Some(ScrollBox {
                body: [v.body[0] as f32, v.body[1] as f32, v.body[2] as f32, v.body[3] as f32],
                content_h: v.content_h as f32,
                base: v.base as f32,
                offset: v.base as f32,
                key: v.key.clone(),
            }),
        })
        .collect();
    let Some(active) = views.get(pop.active) else { return None };
    if box_rect(&active.items, PANEL_KEY).is_none() {
        return None;
    }
    // The `+ Add event` row's own tap (`calendar-writeback.js:165-170`): arm its painted box so
    // `surfaces::tap` can open the create form for THIS day. No row painted, nothing armed.
    let add = box_rect(&active.items, "div.calendar-writeback-day-add[0]>button.calendar-writeback-btn.primary[0]");
    let mut vs = ViewSet { views, active: pop.active, seen: Vec::new() };
    if let Some(k) = keep {
        vs.active = k.active.min(vs.views.len().saturating_sub(1));
        if !k.seen.is_empty() {
            vs.seen = k.seen;
        }
        // `mountView` keeps the SHARED `#popbody` scrollTop through a re-mount (`:167-182`).
        if let Some(sc) = vs.views[vs.active].scroll.as_mut() {
            sc.set(k.offset);
        }
    }
    let o = Overlay::new(OverlayKind::DayPopup, vs.views[vs.active].items.clone(), vs.views[vs.active].panel)
        .with_dismiss(vs.views[vs.active].dismiss)
        .with_facts(p.facts.clone())
        .with_views(vs);
    Some(Built { ov: o, add, day_ms: p.day_ms })
}

/// Build the day popup for `date` and open it in `slot`. False = nothing was opened (no view for
/// that day, no style table, or a build whose panel box is missing); the caller then keeps its
/// `ACTION ... (emitted)` line, so an unopenable day behaves exactly as it did before this chunk —
/// and a closed slot leaves the frame byte-identical.
///
/// The slot receives EVERY view the popup built (Timeline + List on a day with timed rows, List
/// alone on an all-day-only day) as a `ViewSet`, so the view toggle is a tap-time swap
/// (`overlay::on_tap`); the panel and dismiss boxes come from the DEFAULT view's own layout, which
/// is what the slot's tap-outside test uses. Each view also carries its own CARD INDEX (the card
/// boxes read back off that view's items plus the payload row each stands for) and the slot gets
/// one `EventFacts` per payload row — `surfaces::tap` turns a card tap into the event popup, and a
/// view switch swaps `cards` along with `items` (`Overlay::sync`).
///
/// FX58: the `+ Add event` row is mounted by `calendarWritebackMountDayAdd`, i.e. from a PROMISE
/// (`:165-170`) — so the FIRST frame of every day popup paints without it, and `kiosk::calcap`
/// repaints this surface (keeping the reader's scroll) when the registry answers. Nothing here
/// dials the registry on the frame thread.
#[allow(clippy::too_many_arguments)]
pub fn open(
    slot: &mut OverlaySlot,
    data: &DashboardData,
    z: &Zone,
    date: Date,
    today_ms: i64,
    table: &StyleTable,
    base: &Scene,
    vp: (f64, f64),
    rp: &mut Replay,
) -> bool {
    let p = day_payload(data, z, date, today_ms);
    let Some(b) = build(&p, z, table, base, vp, false, None, rp) else { return false };
    // A popup WITHOUT the row disarms the last one: a stale arm would let a press where some
    // earlier day's row was open the create form from a popup that never painted it.
    super::calwrite_tap::arm_day_add(b.add, b.day_ms);
    slot.open(b.ov);
    super::calcap::arm_day(p, z, vp);
    true
}

/// The frame loop's action seam: execute, else open the day popup, else return the line to print.
/// An empty string means "handled — print nothing" (the happy path of a popup that opened).
#[allow(clippy::too_many_arguments)]
pub fn dispatch(
    a: &Action,
    slot: &mut OverlaySlot,
    data: &DashboardData,
    z: &Zone,
    today: Date,
    table: Option<&StyleTable>,
    base: &Scene,
    cur: &Scene,
    vp: (f64, f64),
    regs: &mut [Region],
    rp: &mut Replay,
) -> String {
    let done = actions::apply(a, cur, regs);
    let Action::DayPopup { date } = a else { return a.line(done) };
    let Some(table) = table else { return a.line(done) };
    let today_ms = z.utc_from_local_pick(today.y as i64, today.m as i64, today.d as i64, 0, 0, 0, false);
    if open(slot, data, z, *date, today_ms, table, base, vp, rp) {
        return String::new();
    }
    a.line(done)
}
