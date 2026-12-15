//! F18 — CALENDAR WRITEBACK: the RUNTIME half (open / paint / tap / save / delete).
//!
//! The surfaces are `scene_build::wbform`'s two popups; this module owns the live state and the
//! router, in 1.5.26's order:
//! * a tap on a FIELD focuses it and retargets `#osk` (`showOSKFor`, `shared-osk.js:186-207`);
//! * a tap on a CAP is a key press (`osk_live::press`), then the field's value flows back into the
//!   form's values — the form's inputs stay the single source of truth (`calendar-event-form.js`
//!   `calendarWritebackFormTimes`/`WriteTimes` read and rewrite the same four inputs);
//! * a tap on a BUTTON is the button's action: the mode pair, the quick chips, More details, the
//!   calendar picker, Cancel, Save, and (confirm) Keep/Delete.
//!
//! Save is `calendar_writeback`'s `save()`: refuse without a calendar, POST the exact payload, and
//! on success drop the cached status + close (1.5.26 then refreshes the calendar; the kiosk's own
//! data poll reloads the event cache). A failure keeps the form open with the server's message —
//! `calendarWritebackShowError` (`:47-50`), which is what the 1.5.26 error note paints.
use std::sync::Mutex;
use crate::render::{Replay, Scene};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::calwrite::{self as cw, Form, Scope};
use super::calwrite_write::Action;
use super::calwrite_press::press;
use super::overlay::{Overlay, OverlayKind, OverlaySlot};
use super::textfield::TextField;
use crate::data::model::CalendarEvent;
use crate::scene_build::wbform::{self, WbForm};
use crate::scene_build::wbform_confirm::build_confirm;

/// One open surface. `form` = the event form; `confirm` = the confirmation panel
/// `(uid, source, action, occurrenceMs)` — `action` is Delete or Skip (`:145`).
/// `spec` is the confirm panel's own copy `(title, body, danger label)` so a rejected write can
/// re-paint the SAME panel with the error note; `note` is that note
/// (`calendarWritebackShowError`, `calendar-writeback.js:50-53`).
pub(super) struct Ctx {
    /// The server the surface was OPENED against (FX51) — never the port `msgopts` reports later.
    pub(super) port: u16,
    pub(super) form: Option<Form>,
    pub(super) confirm: Option<(String, String, Action, i64)>,
    pub(super) spec: Option<(String, String, String)>,
    pub(super) note: Option<String>,
    pub(super) built: WbForm,
}

static CTX: Mutex<Option<Ctx>> = Mutex::new(None);

pub(super) fn take_ctx() -> Option<Ctx> {
    CTX.lock().ok()?.take()
}

pub(super) fn store_ctx(c: Option<Ctx>) {
    if let Ok(mut g) = CTX.lock() {
        *g = c;
    }
}

/// Every press a calendar-writeback surface owns while it is up: the event popup's action buttons
/// (`calendarWritebackEventActions`) and then the day popup's `+ Add event` row.
#[allow(clippy::too_many_arguments)]
pub fn overlay_action(slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    event_action(slot, x, y, z, table, base, rp) || day_add_tap(slot, x, y, now_ms, z, table, base, rp)
}

/// The OPEN day popup's `+ Add event` button box (screen space) and the day it stands for
/// (`calendarWritebackMountDayAdd(root, day, token)` binds the row's own tap to
/// `openCalendarEventForm({day, status})`, `calendar-writeback.js:168`). Armed by `daypop::open`
/// when the row was painted, and only honoured while that DAY popup is still the active surface.
static DAY_ADD: Mutex<Option<([f64; 4], i64)>> = Mutex::new(None);

pub fn arm_day_add(rect: Option<[f64; 4]>, day_ms: i64) { // FX18: `None` disarms (no row painted)
    if let Ok(mut g) = DAY_ADD.lock() {
        *g = rect.map(|r| (r, day_ms));
    }
}

/// Test witness: the confirm panel's error note text, as the rejected press left it
/// (`calendarWritebackShowError`'s message).
pub fn witness_note() -> Option<String> {
    CTX.lock().ok()?.as_ref()?.note.clone()
}

/// Test witness: that note is PAINTED into the panel as `div.calendar-writeback-note.error`
/// (the owner key of the note's box and text runs).
pub fn witness_note_painted() -> bool {
    let Ok(g) = CTX.lock() else { return false };
    g.as_ref().is_some_and(|c| {
        c.built
            .items
            .iter()
            .any(|i| i.owner.as_deref().is_some_and(|o| o.contains("calendar-writeback-note")))
    })
}

pub fn is_open() -> bool {
    CTX.lock().map(|g| g.is_some()).unwrap_or(false) || super::calwrite_manage::is_open()
}

// FX62-2: the form's paint spec moved to `calwrite_spec` (the 400-line guard), a pure move.
pub(super) use super::calwrite_spec::spec_for;

/// Compose the surface: the form/confirm paint plus, when a field is focused, the live keyboard
/// ABOVE it (`#osk{position:fixed;bottom:0;z-index:10020}`).
fn vp_of(base: &Scene, table: &StyleTable) -> (f64, f64) {
    let (w, h, _) = crate::scene_build::popup_alert::frame_of(base, table);
    (w, h)
}

fn compose(ctx: &mut Ctx, base: &Scene, table: &StyleTable, rp: &mut Replay) -> Vec<std::sync::Arc<crate::render::Item>> {
    let mut items = match &ctx.form {
        Some(f) => {
            ctx.built = wbform::build(&spec_for(f), table, base, rp);
            ctx.built.items.clone()
        }
        // The confirm panel is rebuilt on every present so a rejected write can add its note
        // without losing the panel (`calendarWritebackShowError` appends to the live root).
        None => match &ctx.spec {
            Some((title, copy, danger)) => {
                ctx.built = build_confirm(title, copy, danger, ctx.note.as_deref(), table, base, rp);
                ctx.built.items.clone()
            }
            None => ctx.built.items.clone(),
        },
    };
    if let Some(f) = &ctx.form
        && f.osk.is_open() {
            let t = f.osk.tree();
            let (vw, vh) = vp_of(base, table);
            let (osk_items, _g) = crate::scene_build::osk::build_osk_panel_themed(vw, vh, &t, "html[0]>body[0]", &table.theme, rp);
            items.extend(osk_items);
        }
    items
}

pub(super) fn present(slot: &mut OverlaySlot, mut ctx: Ctx, base: &Scene, table: &StyleTable, rp: &mut Replay) {
    let items = compose(&mut ctx, base, table, rp);
    let (panel, close) = (ctx.built.panel, ctx.built.close);
    store_ctx(Some(ctx));
    slot.open(Overlay::new(OverlayKind::Simple, items, panel).with_dismiss(close));
}

/// `openCalendarEventForm({day})` — start 09:00 local on the tapped day, one hour long.
///
/// FX62: 1.5.26 reads the registry BEFORE it opens anything (`calendar-event-form.js:128-131`), and
/// that await leaves the surface under it alone. With no answer in hand the press therefore dials
/// the registry on the request lane and paints NOTHING this frame (`calwrite_open`); the form
/// replaces the surface when the answer lands. A warm cache opens it in the press frame, which is
/// the same picture 1.5.26 paints a round-trip later.
pub fn open_create(slot: &mut OverlaySlot, day_ms: Option<i64>, z: &Zone, now_ms: i64, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    match cw::cached() {
        Some(st) => open_create_with(slot, &st, day_ms, z, now_ms, table, base, rp),
        None => super::calwrite_open::need_create(day_ms, now_ms, z),
    }
}

/// [`open_create`] against a registry already in hand (the press's warm cache, or the lane's answer).
pub(super) fn open_create_with(slot: &mut OverlaySlot, st: &cw::Status, day_ms: Option<i64>, z: &Zone, now_ms: i64, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let calendars: Vec<cw::Cal> = cw::active(st).into_iter().cloned().collect();
    if calendars.is_empty() {
        return false;
    }
    let at = z.local(day_ms.unwrap_or(now_ms));
    let start = z.utc_from_local_pick(at.year, at.month as i64, at.day as i64, 9, 0, 0, false);
    let end = start + 60 * 60_000;
    let values = wbform::Values {
        title: String::new(),
        start_date: cw::local_date(start, z),
        start_time: cw::local_time(start, z),
        end_date: cw::local_date(end, z),
        end_time: cw::local_time(end, z),
        location: String::new(),
        notes: String::new(),
    };
    let form = Form {
        event: None,
        scope: Scope::Single,
        occurrence_ms: 0,
        source: calendars[0].source.clone(),
        calendars,
        all_day: false,
        fields: Form::new_fields(&values),
        values,
        options_open: false,
        more_open: false,
        error: None,
        osk: super::osk_live::OskLive::new(),
    };
    let built = wbform::build(&spec_for(&form), table, base, rp);
    present(slot, Ctx { port: super::msgopts::port().unwrap_or(0), form: Some(form), confirm: None, spec: None, note: None, built }, base, table, rp);
    true
}

/// `openCalendarEventForm({event, scope})` — the same registry rule as [`open_create`].
pub fn open_event(slot: &mut OverlaySlot, ev: &CalendarEvent, scope: Scope, occurrence_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    match cw::cached() {
        Some(st) => open_event_with(slot, &st, ev, scope, occurrence_ms, z, table, base, rp),
        None => super::calwrite_open::need_event(ev, scope, occurrence_ms, z),
    }
}

/// [`open_event`] against a registry already in hand.
pub(super) fn open_event_with(slot: &mut OverlaySlot, st: &cw::Status, ev: &CalendarEvent, scope: Scope, occurrence_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let calendars: Vec<cw::Cal> = cw::active(st).into_iter().cloned().collect();
    if calendars.is_empty() {
        return false;
    }
    let src = ev.raw.get("calUrl").and_then(serde_json::Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or_else(|| calendars[0].source.clone());
    let start = ev.start_ms;
    let end = ev.end_ms.unwrap_or(start + 60 * 60_000);
    // Stored all-day ends are exclusive; the form shows the INCLUSIVE last day (`:134-138`).
    let end_display = if ev.all_day { end - 86_400_000 } else { end };
    let values = wbform::Values {
        title: ev.title.clone(),
        start_date: cw::local_date(start, z),
        start_time: cw::local_time(start, z),
        end_date: cw::local_date(end_display, z),
        end_time: cw::local_time(end, z),
        location: ev.location.clone(),
        notes: ev.desc.clone(),
    };
    let form = Form {
        event: Some((ev.uid.clone(), src.clone())),
        scope,
        occurrence_ms,
        source: src,
        calendars,
        all_day: ev.all_day,
        fields: Form::new_fields(&values),
        values,
        options_open: false,
        more_open: false,
        error: None,
        osk: super::osk_live::OskLive::new(),
    };
    let built = wbform::build(&spec_for(&form), table, base, rp);
    present(slot, Ctx { port: super::msgopts::port().unwrap_or(0), form: Some(form), confirm: None, spec: None, note: None, built }, base, table, rp);
    true
}

/// `calendarWritebackConfirm(ev,action,occurrenceMs)` (`:145-172`) — Delete from the event popup,
/// Skip from the recurring-manage surface's `Skip this occurrence`.
pub fn open_confirm(slot: &mut OverlaySlot, ev: &CalendarEvent, action: Action, occurrence_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let src = ev.raw.get("calUrl").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
    let cal_name = if ev.cal_name.is_empty() { "this calendar".to_string() } else { ev.cal_name.clone() };
    let title = if ev.title.is_empty() { "this event".to_string() } else { ev.title.clone() };
    let label = crate::scene_build::wbmanage::occurrence_label(z, occurrence_ms, ev.start_ms);
    let (head, copy) = action.copy(&title, &cal_name, &label);
    let built = build_confirm(&head, &copy, action.button(), None, table, base, rp);
    let spec = Some((head, copy, action.button().to_string()));
    let ctx = Ctx { port: super::msgopts::port().unwrap_or(0), form: None, confirm: Some((ev.uid.clone(), src, action, occurrence_ms)), spec, note: None, built };
    present(slot, ctx, base, table, rp);
    true
}

fn close_all(slot: &mut OverlaySlot) -> bool {
    store_ctx(None);
    super::calwrite_lane::bump(); // a late write must not land on the next surface
    slot.close();
    true
}

/// Apply a button press. Returns `Ok(())` when the form survives, `Err(close)` when it closes.
fn wb_button(items: &[std::sync::Arc<crate::render::Item>], x: f64, y: f64) -> Option<u16> {
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        let last = o.rsplit('>').next()?;
        if !last.starts_with("button.calendar-writeback-btn") {
            return None;
        }
        let idx: u16 = last.strip_suffix(']')?.rsplit('[').next()?.parse().ok()?;
        let crate::render::scene::Kind::Box(_) = &it.kind else { return None };
        let [x0, y0, x1, y1] = it.bbox;
        (x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64).then_some(idx)
    })
}

/// A press on the OPEN event popup's writeback buttons (`popup_event_actions`' own hit ids):
/// `Manage event` opens the form for the event the popup was built from, `Manage recurring event`
/// the `#pop.calendarrecurringmanage` surface (`:138`), `Delete event` the confirmation panel.
#[allow(clippy::too_many_arguments)]
pub fn event_action(slot: &mut OverlaySlot, x: f64, y: f64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let Some(o) = slot.active() else { return false };
    if o.kind() != OverlayKind::EventPopup || !o.hit(x, y) {
        return false;
    }
    let Some(i) = wb_button(o.items(), x, y) else { return false };
    let Some(ev) = cw::open_event() else { return false };
    match i {
        0 => open_event(slot, &ev, Scope::Single, 0, z, table, base, rp),
        // FX62: 1.5.26's closure already HOLDS the capability the popup was painted with
        // (`:113-120`), so the press reads nothing; a popup whose answer never landed dials the
        // registry on the lane instead of blocking this frame (`calwrite_open`).
        1 => match super::calwrite_open::cap().or_else(|| cw::event_cap_now(&ev)) {
            Some(cap) => super::calwrite_manage::open(slot, &ev, &cap, z, table, base, rp),
            None => super::calwrite_open::need_manage(&ev, z),
        },
        2 => open_confirm(slot, &ev, Action::Delete, 0, z, table, base, rp),
        _ => false,
    }
}

/// A press on the day popup's `+ Add event` row: opens the create form for THAT day, exactly as
/// 1.5.26's row tap does. `false` = not this surface (no row armed, another popup replaced it, or
/// the press missed the button).
#[allow(clippy::too_many_arguments)]
pub fn day_add_tap(slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    let armed = DAY_ADD.lock().ok().and_then(|g| *g);
    let Some((rect, day_ms)) = armed else { return false };
    if !wbform::within(rect, x, y) {
        return false;
    }
    // The row belongs to the DAY popup that painted it: once another surface replaces it (an event
    // popup, the form itself) or the slot closes, the armed rect is dead.
    let Some(o) = slot.active() else { return false };
    if o.kind() != OverlayKind::DayPopup || !o.hit(x, y) {
        return false;
    }
    open_create(slot, Some(day_ms), z, now_ms, table, base, rp)
}

/// The frame loop's TAP seam for a writeback surface. `true` = consumed.
#[allow(clippy::too_many_arguments)]
pub fn tap(slot: &mut OverlaySlot, x: f64, y: f64, now_ms: i64, z: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> bool {
    // F18c: the recurring-manage surface owns every press while it is up (it replaced the event
    // popup in the slot, `popupOpenTransaction`), so it is routed before any form/confirm state.
    if super::calwrite_manage::is_open() {
        return super::calwrite_manage::tap(slot, x, y, z, table, base, rp);
    }
    let Some(mut ctx) = take_ctx() else { return false };
    let panel = ctx.built.panel;
    let close_box = ctx.built.close;
    // 1. The keyboard's caps win every tap inside it.
    if let Some(f) = ctx.form.as_mut() {
        if f.osk.is_open() {
            let t = f.osk.tree();
            let (vw, vh) = vp_of(base, table);
            let (_items, g) = crate::scene_build::osk::build_osk_panel_themed(vw, vh, &t, "html[0]>body[0]", &table.theme, rp);
            if let Some(k) = crate::scene_build::key_at(&g, x, y) {
                if let (Some(tok), Some(i)) = (super::osk_live::token_of(k), f.osk.target) {
                    let mut tf: TextField = f.fields[i].1.clone();
                    let e = f.osk.press(&tok, &mut tf, now_ms);
                    f.fields[i].1 = tf;
                    if matches!(e, super::osk_live::Edit::Changed | super::osk_live::Edit::Newline) {
                        f.sync_values();
                    }
                }
                present(slot, ctx, base, table, rp);
                return true;
            }
        }
        // 2. A field focuses and raises the keyboard.
        if let Some(id) = ctx.built.field_at(x, y) {
            if let Some(i) = f.fields.iter().position(|(fid, _)| *fid == id) {
                let mut tf = f.fields[i].1.clone();
                f.osk.open_for(i, &mut tf, now_ms);
                f.fields[i].1 = tf;
            }
            present(slot, ctx, base, table, rp);
            return true;
        }
    }
    // 3. A button.
    if let Some(id) = ctx.built.button_at(x, y) {
        let closes = press(&mut ctx, id, z, now_ms);
        if closes {
            return close_all(slot);
        }
        present(slot, ctx, base, table, rp);
        return true;
    }
    // 4. The dismiss control, or a tap outside the panel.
    let outside = !(x >= panel[0] && x < panel[0] + panel[2] && y >= panel[1] && y < panel[1] + panel[3]);
    if outside || close_box.is_some_and(|c| wbform::within(c, x, y)) {
        return close_all(slot);
    }
    present(slot, ctx, base, table, rp);
    true
}

// F18c: the state witnesses live in their own file (`calwrite_witness.rs`, size guard); a child
// module may read this module's own `CTX` static, so the move changes nothing observable.
#[path = "calwrite_witness.rs"]
mod witness;
pub use witness::*;
