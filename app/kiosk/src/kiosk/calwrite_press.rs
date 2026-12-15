//! F18 — the calendar-writeback form's BUTTON semantics: `press` (mode pair, quick chips, Cancel,
//! Save, Delete) and the quick-chip time arithmetic (`calendar-event-form.js:183-213`). Split from
//! `calwrite_tap.rs` (size guard); the router and the surface ownership stay there.
use crate::time::tz::Zone;

use super::calwrite::{self as cw, Form};
use super::calwrite_tap::Ctx;
use crate::scene_build::wbform;

pub(super) fn press(ctx: &mut Ctx, id: u16, z: &Zone, now_ms: i64) -> bool {
    // The server the surface was opened against, unless the run's port has been re-pointed since
    // (FX51: the port the popup captured is the fallback, never the other way round).
    let port = super::msgopts::port().unwrap_or(ctx.port);
    if ctx.form.is_none() {
        // Confirm mode: Keep closes, the action button posts (`Delete permanently` /
        // `Skip this date`, `calendar-writeback.js:152-162`). Delete is ALWAYS token-gated (Go
        // `http_routes_post_calendar.go:44`), so the press sends the session's Control token — the
        // one Dashboard Control's own unlock minted (1.5.26 never prompts here, it only offers the
        // button when `deleteAllowed`). Skip posts `{calUrl,uid,occurrenceMs}` on the public route.
        let Some((uid, src, action, occurrence_ms)) = ctx.confirm.clone() else { return true };
        match id {
            // FX51: the POST leaves on the request lane. A rejected write KEEPS the panel and paints
            // 1.5.26's note (`calendar-writeback.js:163`); only a success closes — and that is the
            // adoption's call, not this press's, so this always returns "the surface stays".
            wbform::B_DELETE => {
                if !super::calwrite_lane::busy(port) {
                    super::calwrite_lane::begin_confirm(port, action, uid, src, occurrence_ms, String::new());
                }
                false
            }
            _ => true,
        }
    } else {
        let Some(f) = ctx.form.as_mut() else { return true };
        match id {
            wbform::B_TIMED | wbform::B_ALLDAY => {
                f.sync_values();
                f.all_day = id == wbform::B_ALLDAY;
                if f.all_day && f.values.end_date < f.values.start_date {
                    f.values.end_date = f.values.start_date.clone();
                }
                f.sync_fields();
                false
            }
            // The 44 px `summary`: a DISCLOSURE, so it toggles the body (Location/Notes).
            wbform::B_MORE => {
                f.sync_values();
                f.more_open = !f.more_open;
                f.sync_fields();
                false
            }
            // The calendar picker's trigger (`B_MORE + 100`) and its option rows (`+101 + i`).
            n if n == wbform::B_MORE + 100 => {
                f.options_open = !f.options_open;
                false
            }
            n if n >= wbform::B_MORE + 101 => {
                let i = (n - wbform::B_MORE - 101) as usize;
                if let Some(c) = f.calendars.get(i) {
                    f.source = c.source.clone();
                }
                f.options_open = false;
                false
            }
            n if (wbform::B_CHIP0..wbform::B_CHIP0 + 10).contains(&n) => {
                f.sync_values();
                apply_chip(f, n - wbform::B_CHIP0, z, now_ms);
                f.sync_fields();
                false
            }
            wbform::B_CANCEL => true,
            // FX51: the form's Save leaves on the lane; a rejection paints `f.error` and KEEPS every
            // typed value (`calendar-writeback.js:236-240` + `showError`, `:50-53`).
            wbform::B_SAVE => {
                f.sync_values();
                if super::calwrite_lane::busy(port) {
                    return false; // the button is disabled while a write is out
                }
                if f.selected().is_none() {
                    f.error = Some("Choose a calendar before saving this event.".into());
                    return false;
                }
                let (path, body) = (f.path(), f.body(z));
                super::calwrite_lane::begin_save(port, path, body, String::new());
                false
            }
            _ => false,
        }
    }
}

/// `calendarWritebackQuickChip`'s two families (`calendar-event-form.js:186-213`).
fn apply_chip(f: &mut Form, idx: u16, z: &Zone, now_ms: i64) {
    let start = cw::datetime_ms(&f.values.start_date, &f.values.start_time, z);
    let end = cw::datetime_ms(&f.values.end_date, &f.values.end_time, z);
    let Some(start) = start else { return };
    let end = end.unwrap_or(start + 60 * 60_000);
    if idx < 5 {
        let duration = end - start;
        let delta = match idx {
            0 => -60 * 60_000,
            1 => -15 * 60_000,
            2 => 15 * 60_000,
            3 => 60 * 60_000,
            _ => {
                // "Now": round up to the next 5 minutes, keep the duration (`:196-200`).
                let rounded = now_ms / 300_000 * 300_000 + 300_000;
                write_times(f, rounded, rounded + duration, z);
                return;
            }
        };
        let s = start + delta;
        write_times(f, s, s + duration, z);
    } else {
        let minutes = match idx {
            5 => 30,
            6 => 60,
            7 => 90,
            8 => 120,
            _ => 240,
        };
        write_times(f, start, start + minutes * 60_000, z);
    }
}

/// `calendarWritebackWriteTimes` (`:183-188`): end is at least start + 5 minutes.
fn write_times(f: &mut Form, start_ms: i64, end_ms: i64, z: &Zone) {
    let end = end_ms.max(start_ms + 5 * 60_000);
    f.values.start_date = cw::local_date(start_ms, z);
    f.values.start_time = cw::local_time(start_ms, z);
    f.values.end_date = cw::local_date(end, z);
    f.values.end_time = cw::local_time(end, z);
}
