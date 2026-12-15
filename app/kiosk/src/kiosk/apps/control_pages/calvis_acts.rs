//! F22k — the Quick-visibility popup's writes (`control-calendars.js:279-325`).
//!
//! 1.5.26's chip handler (`ctrlCalendarVisibilityPopupRows`, `:287-294`) posts ONE
//! `POST /api/calendars/toggle {name,url}`, then runs `ctrlCalendarRefresh` — `discoverCalendars();
//! loadCalendars(); renderCtrlCals()` with the SAME message the response's own `name`/`enabled`
//! compose (`${result.name}${result.enabled?\" shown\":\" hidden\"}.`) — and finally re-reads
//! `GET /api/calendars` to rebuild the row list from the server's answer.
//!
//! `Show all` / `Hide all` (`ctrlCalendarSetAllVisibility`, `:300-306`) do NOT post a bulk route:
//! they re-read the list, toggle every calendar whose `enabled` differs, then announce
//! `All calendars shown on the dashboard.` / `All calendars hidden from the dashboard.` and re-read.
//!
//! FX50: the popup's list read, one chip's write and the re-read that follows it all leave on the
//! console's request lane (the answers are applied in `calendars::adopt`).
//!
//! FX57: `cv:all` / `cv:none` are a CHAINED burst — read the list, toggle every row that differs,
//! announce, re-read — and it now runs on the lane in two submits: the read carries the intent
//! (`Control::cal_setall`), and its answer hands the N toggle bodies to ONE job (`CV_ALL_WRITE`),
//! whose answer announces the line and re-reads (`refresh`). Nothing here waits for the wire.
use crate::data::calendars_api as api;

use super::super::control::{Act, Control};
use super::calendars::After;
use super::ctl_lane::{self, CAL_LIST, CV_ALL_READ, CV_WRITE};

/// `ctrlOpenCalendarVisibilityShortcut` (`:307`): raise the popup and its first read.
///
/// FX50: the popup's body IS the list, so the press paints nothing of its own — the popup appears on
/// the frame that adopts the answer (one build, the FX26p table). 1.5.26 raises the scrim at once
/// with `ctrlSetLoading`; this port has no loading body for it, and inventing one would be a new
/// pixel, not a port.
pub(crate) fn open(c: &mut Control) -> Act {
    let (port, token) = (c.port(), c.token());
    ctl_lane::get_plain(port, token.as_deref(), CAL_LIST, api::CALENDARS_PATH);
    Act::None
}

/// One popup press. `cv:out` is the `#scrim` itself: a tap outside the panel closes the popup and
/// nothing else (`_scrimEl` click → `closeScrim`, `popup-overlays.js:189`).
pub(crate) fn tap(c: &mut Control, tag: &str) -> Act {
    match tag {
        "cv:close" | "cv:out" => {
            c.calvis = None;
            Act::Rebuild
        }
        "cv:all" => set_all(c, true),
        "cv:none" => set_all(c, false),
        _ => match tag.strip_prefix("cv:chip:").and_then(|i| i.parse::<usize>().ok()) {
            Some(i) => chip(c, i),
            None => Act::None,
        },
    }
}

/// One `ctrlCalendarChip` press (`:288-293`): the line it announces is composed from the ANSWER
/// (`${result.name}${result.enabled?\" shown\":\" hidden\"}.`), so the row it was asked about is parked
/// in `cal_after` for `calendars::adopt`.
fn chip(c: &mut Control, i: usize) -> Act {
    let Some(cal) = c.calvis.as_ref().and_then(|v| v.rows.get(i)).cloned() else { return Act::None };
    let body = api::toggle_body(&cal.name, &cal.url);
    c.cal_after = Some(After::Chip { name: cal.name.clone(), enabled: !cal.enabled });
    let (port, token) = (c.port(), c.token());
    ctl_lane::post_plain(port, token.as_deref(), CV_WRITE, api::TOGGLE_PATH, &body);
    Act::Rebuild
}

/// `ctrlCalendarSetAllVisibility` (`:300-306`): read the list, toggle the ones that differ, then an
/// announcement and a re-read — chained on the lane (see the module doc).
fn set_all(c: &mut Control, enabled: bool) -> Act {
    c.cal_setall = Some(enabled);
    let (port, token) = (c.port(), c.token());
    ctl_lane::get_plain(port, token.as_deref(), CV_ALL_READ, api::CALENDARS_PATH);
    Act::Rebuild
}

/// `ctrlCalendarRefresh` + the popup's own list re-read: the page's card is re-loaded AND the chips
/// are rebuilt from `GET /api/calendars`; the dashboard re-reads on the next frame
/// (`Control::reload_calendars` → `refresh::Pickup`).
pub(crate) fn refresh(c: &mut Control) -> Act {
    super::calendars::load(c, 0);
    c.reload_calendars = true;
    let (port, token) = (c.port(), c.token());
    ctl_lane::get_plain(port, token.as_deref(), CAL_LIST, api::CALENDARS_PATH);
    Act::Rebuild
}
