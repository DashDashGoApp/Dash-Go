//! F22g — Control page: CALENDARS. Its card toggles, the Calendar Manager's writes (exact method,
//! path and body from `data::calendars_api`), each card's first-open read (`GET
//! /api/calendars/manage`) and the painter entry (`scene_build/control_calendars.rs`).
//!
//! `data-accordion`: opening a card closes the one that was open; `cals` is `data-default-open`
//! (`app/index.html:106`), so the page's first show opens and loads it — [`default_open`], called
//! from the tab switch.
use crate::data::calendars_api as api;

/// `POST /api/calendars/sync {}` (`control-calendars-logs.js:57`).
const SYNC_PATH: &str = "/api/calendars/sync";
/// `GET /api/household-schedules` (`hscFetch`, `control-household-schedules.js:30`).
const HSC_PATH: &str = "/api/household-schedules";
/// `POST /api/household-schedules/override` (`:113`).
const HSC_OVERRIDE_PATH: &str = "/api/household-schedules/override";
use crate::data::calendars_api::Manage;

use super::ctl_lane;
// FX50: the page's adopt table (one switch for every card read and write), split out for the
// 400-line guard.
#[path = "calendars_adopt.rs"]
mod adopt_tbl;
pub(crate) use adopt_tbl::adopt;

use super::super::control::{Act, Control};
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

/// One press on the Calendars page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, _now_ms: i64) -> Option<Act> {
    if let Some(rest) = tag.strip_prefix("sec:calendars:") {
        let idx = rest.parse::<usize>().unwrap_or(usize::MAX);
        let open = c.cal_open != Some(idx);
        c.cal_open = if open { Some(idx) } else { None };
        if open {
            load(c, idx);
        }
        return Some(Act::Rebuild);
    }
    if !tag.starts_with("cal:") && !tag.starts_with("calh:") && !tag.starts_with("lay:") && !tag.starts_with("hsc:") && !tag.starts_with("cv:") && !tag.starts_with("osk:") {
        return None;
    }
    if tag.starts_with("cv:") {
        return Some(super::calvis_acts::tap(c, tag));
    }
    // F22n: the rule editor's own keyboard + choice tags (only while its form is open).
    if tag.starts_with("osk:") || tag.starts_with("hsc:e") {
        return super::hsc_edit::tap(c, tag, _now_ms).or(Some(Act::None));
    }
    Some(action(c, tag))
}

/// The page's first show: `data-default-open="true"` on `cals` opens it and its lazy read runs.
pub(crate) fn default_open(c: &mut Control) {
    if c.cal_open.is_none() {
        c.cal_open = Some(0);
        load(c, 0);
    }
}

/// What a write owes once ITS OWN answer (and the re-read that follows it) has landed. `1.5.26`
/// composes each of these from the SERVER's answer, never from the guess it painted, so the work has
/// to wait for the lane: it is parked here and consumed by [`adopt`].
pub enum After {
    /// `cal:repair`'s `Calendar index repaired: N active source(s).` — `N` is counted on the
    /// REFRESHED manager document (`control-calendars.js:60-64`).
    Repair,
    /// A Quick-visibility chip's `${result.name}${result.enabled?" shown":" hidden"}.` (`:288-293`),
    /// with the row it was asked about as the answer's fallback.
    Chip { name: String, enabled: bool },
    /// F22n/FX57 — the rule editor's Save: `hscSave(next, "Household schedule saved.")` then
    /// `renderCtrlHouseholdSchedules()` (`control-household-schedules.js:102-107`). The editor stays
    /// mounted while the POST is out (1.5.26 awaits it with the form still in the DOM), and the
    /// answer is what closes it, sets the line and re-reads the card.
    RuleSaved,
}

/// A card's first-open read (`control-lazy-loader.js`): `cals` reads the manager document, `moon`
/// its status (`control-location-lock.js:36`), `cache` the cache status (`control-cache.js:53`).
///
/// FX50: the GET leaves on the console's request lane and [`adopt`] applies it. A second open while
/// the first read is still out dials nothing — 1.5.26's `data-loaded` latch is set when the read
/// RETURNS (`control-navigation.js:302-312`), so the answer already in flight is the one the card
/// wants.
pub(crate) fn load(c: &mut Control, idx: usize) {
    let (port, token) = (c.port(), c.token());
    let (site, path) = match idx {
        0 => (ctl_lane::CAL_MANAGE, api::MANAGE_PATH),
        2 => (ctl_lane::CAL_MOON, api::MOON_STATUS_PATH),
        3 => (ctl_lane::CAL_HEALTH, api::CACHE_STATUS_PATH),
        4 => (ctl_lane::CAL_CACHE, api::CACHE_STATUS_PATH),
        5 => (ctl_lane::CAL_SCHED, HSC_PATH),
        _ => return,
    };
    ctl_lane::get_plain(port, token.as_deref(), site, path);
}

/// A write, then `ctrlCalendarRefresh`'s re-read (`control-calendars.js:105-118`): the manager model
/// is reloaded and the dashboard's own calendar data is flagged for a re-read.
fn write(c: &mut Control, path: &str, body: &str) -> Act {
    let (port, token) = (c.port(), c.token());
    ctl_lane::post_plain(port, token.as_deref(), ctl_lane::CAL_WRITE, path, body);
    Act::Rebuild
}

/// One Household Schedules control. `hsc:toggle:<id>:<0|1>`, `hsc:remove:<id>` and
/// `hsc:restore:<ruleId>:<nominal>` write; `hsc:add`/`hsc:edit` open the rule editor (F22n).
fn hsc(c: &mut Control, rest: &str) -> Act {
    // F22n: `hscEditRule(data, hscNewPayday(data) | hscNewPickup(id) | rule, type)` — the editor
    // replaces the whole card body (`:86`), so it is opened before any list-state borrow.
    if rest.starts_with("add:") || rest.starts_with("rule:edit:") || rest.starts_with("edit:") {
        return super::hsc_edit::open(c, rest, c.now_ms);
    }
    let Some(d) = c.cal_sched.as_ref() else { return Act::None };
    if let Some(v) = rest.strip_prefix("toggle:") {
        let (id, kind) = v.rsplit_once(':').unwrap_or((v, "0"));
        let next = d.with_toggled(id, kind == "1");
        let body = d.save_body(&next);
        return hsc_write(c, HSC_PATH, &body);
    }
    if let Some(id) = rest.strip_prefix("remove:") {
        let next = d.without_payday(id);
        let body = d.save_body(&next);
        return hsc_write(c, HSC_PATH, &body);
    }
    if let Some(v) = rest.strip_prefix("restore:") {
        let (rule, nominal) = v.rsplit_once(':').unwrap_or((v, ""));
        let body = api::override_body(rule, nominal, "clear");
        return hsc_write(c, HSC_OVERRIDE_PATH, &body);
    }
    Act::None
}

/// A Household Schedules write, then `hscSave`'s re-read (`loadCalendars()` + the card's own reload).
fn hsc_write(c: &mut Control, path: &str, body: &str) -> Act {
    let (port, token) = (c.port(), c.token());
    ctl_lane::post_plain(port, token.as_deref(), ctl_lane::CAL_HSC_WRITE, path, body);
    Act::Rebuild
}

/// One Calendar-layout control: `lay:<key>:<delta>`, `lay:start:<v>`, `lay:week:<0|1>`
/// (`ctrlCalendarProfileNumberCard`'s `set`, `setStartDay`, `setWeekNumbers`).
fn layout(c: &mut Control, rest: &str) -> Act {
    let (kind, val) = rest.rsplit_once(':').unwrap_or((rest, ""));
    let mut patch = serde_json::Map::new();
    if kind == "start" {
        let v: i64 = val.parse().unwrap_or(0);
        patch.insert("firstDayOfWeek".into(), serde_json::json!(v));
    } else if kind == "week" {
        patch.insert("showIsoWeekNumbers".into(), serde_json::json!(val == "1"));
    } else {
        let delta: f64 = val.parse().unwrap_or(0.0);
        let (min, max) = match kind {
            "weeksBelow" => (2.0, 16.0),
            "weeksAbove" => (0.0, 6.0),
            "rowHeight" => (150.0, 280.0),
            "sidebarWidth" => (300.0, 520.0),
            _ => return Act::None,
        };
        let cur = c.settings.raw.get(kind).and_then(|v| v.as_f64()).filter(|v| *v != 0.0).unwrap_or(min).max(min).min(max);
        let next = (cur + delta).max(min).min(max);
        if next == cur {
            return Act::None;
        }
        patch.insert(kind.into(), serde_json::json!(next));
    }
    // `applySettings({...})` runs BEFORE `postSettings()` in 1.5.26 (`control-navigation.js:31`), so
    // the card repaints with the new value immediately and the POST follows on the lane.
    let mut raw = c.settings.raw.clone();
    if let serde_json::Value::Object(m) = &mut raw {
        for (k, v) in patch.iter() {
            m.insert(k.clone(), v.clone());
        }
    }
    c.settings = crate::data::model::Settings::from_value(&raw);
    // The dashboard re-lays-out from the accepted settings document (F3b).
    c.reload_calendars = true;
    let (port, token) = (c.port(), c.token());
    ctl_lane::post_settings(port, token.as_deref(), ctl_lane::CAL_LAYOUT, patch, c.settings.clone());
    Act::Rebuild
}

/// A write from a small card: POST, then that card's own re-read (`renderCtrlMoon`/`renderCtrlCache`
/// both re-run their loader after a successful write).
fn card_write(c: &mut Control, card: usize, path: &str, body: &str) -> Act {
    let (port, token) = (c.port(), c.token());
    ctl_lane::post_plain(port, token.as_deref(), ctl_lane::card_write(card), path, body);
    Act::Rebuild
}

/// One `cal:*` tag → its 1.5.26 route and body. A tag the page does not own is a no-op.
fn action(c: &mut Control, tag: &str) -> Act {
    match tag {
        "cal:quick" => {
            // `caction("Quick visibility",…)` → `ctrlOpenCalendarVisibilityShortcut`
            // (`control-calendars.js:331,307`): raise the `#pop.calendarconfirm` popup.
            return super::calvis_acts::open(c);
        }
        "cal:repair" => {
            // `ctrlCalendarRepair` counts the ACTIVE sources on the refreshed document (`:60-64`),
            // so the line is composed when that re-read lands (`After::Repair`).
            c.cal_after = Some(After::Repair);
            return write(c, api::REPAIR_PATH, "{}");
        }
        // `ctrlSetError(wrap,"Calendar Manager unavailable",error,[cbtn("Try again","",…renderCtrlCalendarManager(wrap))])`
        // (`control-calendars.js:279`): the retry re-runs the CARD's loader, i.e. the manager
        // document is read again (`renderCtrlCalendarManagerData` re-GETs `/api/calendars/manage`).
        // FX61: the painter emitted `cal:reload` but no router claimed it, so the only control on the
        // error card was dead.
        "cal:reload" => {
            load(c, 0);
            return Act::Rebuild;
        }
        "cal:pdiscover" => return write(c, &format!("{}discover", api::PRIVATE_PREFIX), "{}"),
        // `Open Dashboard typography →` (`:40-41`): `openDashboardTypographyTarget("calendar")`
        // switches the console to Display's Dashboard-display card.
        "lay:typography" => {
            c.tab = super::super::control_tabs::Tab::Display;
            c.display_open = Some(2);
            c.load_display_card(2);
            return Act::Rebuild;
        }
        // Moon: `api("/api/moon/update","POST",{})` then `renderCtrlMoon()` (`:33-34`).
        "cal:moon:update" => return card_write(c, 2, api::MOON_UPDATE_PATH, "{}"),
        // Event cache: `{force:true}` / `{force:true,clear:true}` (`control-cache.js:73,79`).
        "cal:cache:rebuild" => return card_write(c, 4, api::CACHE_REBUILD_PATH, r#"{"force":true}"#),
        "cal:cache:clear" => return card_write(c, 4, api::CACHE_REBUILD_PATH, r#"{"force":true,"clear":true}"#),
        "cal:wb:enabled" => {
            let Some(m) = c.cal.as_ref() else { return Act::None };
            let b = api::writeback_body(&m.writeback, Some(("enabled", !m.writeback.enabled)));
            return write(c, api::WRITEBACK_CONFIG_PATH, &b);
        }
        "cal:wb:pin" => {
            let Some(m) = c.cal.as_ref() else { return Act::None };
            let b = api::writeback_body(&m.writeback, Some(("requirePin", !m.writeback.require_pin)));
            return write(c, api::WRITEBACK_CONFIG_PATH, &b);
        }
        _ => {}
    }
    // Calendar source health (`control-calendars-logs.js:47-74`): two writes + a plain re-read.
    if let Some(rest) = tag.strip_prefix("calh:") {
        return match rest {
            "sync" => card_write(c, 3, SYNC_PATH, "{}"),
            "rebuild" => card_write(c, 3, api::CACHE_REBUILD_PATH, r#"{"force":true}"#),
            _ => {
                load(c, 3);
                Act::Rebuild
            }
        };
    }
    // Household Schedules (`control-household-schedules.js`): the list's own writes.
    if let Some(rest) = tag.strip_prefix("hsc:") {
        return hsc(c, rest);
    }
    // Calendar layout, density & text (`control-navigation.js:1-45`): every control patches ONE
    // settings key and posts the whole `postSettings` payload.
    if let Some(rest) = tag.strip_prefix("lay:") {
        return layout(c, rest);
    }
    // `cal:appout:<owner>:<0|1>` (`:195,199`).
    if let Some(rest) = tag.strip_prefix("cal:appout:") {
        let (owner, en) = rest.rsplit_once(':').unwrap_or((rest, "1"));
        return write(c, api::APP_OUTPUT_PATH, &api::app_output_body(owner, en == "1"));
    }
    // `cal:delete:<url>` (`:232`), `cal:restore:<id>` (`:257`).
    if let Some(url) = tag.strip_prefix("cal:delete:") {
        let name = c.cal.as_ref().and_then(|m| m.rows.iter().find(|r| r.url == url).map(|r| r.name.clone())).unwrap_or_default();
        return write(c, api::DELETE_PATH, &api::delete_body(url, &name));
    }
    if let Some(id) = tag.strip_prefix("cal:restore:") {
        return write(c, api::RESTORE_PATH, &api::restore_body(id));
    }
    // `cal:toggle:<url>` / `cal:ptoggle:<source>` — one `/api/calendars/toggle` body (`{name,url}`).
    if let Some(url) = tag.strip_prefix("cal:toggle:").or_else(|| tag.strip_prefix("cal:ptoggle:")) {
        let name = c.cal.as_ref().map(|m| name_for(m, url)).unwrap_or_default();
        return write(c, api::TOGGLE_PATH, &api::toggle_body(&name, url));
    }
    // `cal:pact:<source>:<0|1>` (`control-private-calendars.js:141`).
    if let Some(rest) = tag.strip_prefix("cal:pact:") {
        let (source, ed) = rest.rsplit_once(':').unwrap_or((rest, "0"));
        let (pair, remote) = c
            .cal
            .as_ref()
            .and_then(|m| m.private.candidates.iter().find(|r| r.source == source))
            .map(|r| (r.pair.clone(), r.remote_id.clone()))
            .unwrap_or_default();
        return write(c, &format!("{}activate", api::PRIVATE_PREFIX), &api::activate_body(&pair, &remote, ed == "1"));
    }
    if let Some(rest) = tag.strip_prefix("cal:pedit:") {
        let (source, ed) = rest.rsplit_once(':').unwrap_or((rest, "1"));
        return write(c, &format!("{}editable", api::PRIVATE_PREFIX), &api::editable_body(source, ed == "1"));
    }
    if let Some(source) = tag.strip_prefix("cal:prepair:") {
        return write(c, &format!("{}repair", api::PRIVATE_PREFIX), &api::source_body(source));
    }
    if let Some(source) = tag.strip_prefix("cal:psync:") {
        return write(c, &format!("{}sync", api::PRIVATE_PREFIX), &api::source_body(source));
    }
    if let Some(source) = tag.strip_prefix("cal:pdeact:") {
        return write(c, &format!("{}deactivate", api::PRIVATE_PREFIX), &api::source_body(source));
    }
    if let Some(rest) = tag.strip_prefix("cal:presolve:") {
        let (source, winner) = rest.rsplit_once(':').unwrap_or((rest, "remote"));
        return write(c, &format!("{}resolve", api::PRIVATE_PREFIX), &api::resolve_body(source, winner));
    }
    Act::None
}

/// The row's `name` for a toggle body: the enriched row (or the private twin) that owns `url`.
fn name_for(m: &Manage, url: &str) -> String {
    if let Some(r) = m.rows.iter().find(|r| r.url == url || r.name == url) {
        return r.name.clone();
    }
    m.private
        .selected
        .iter()
        .chain(m.private.candidates.iter())
        .find(|r| r.source == url)
        .map(|r| r.name.clone())
        .unwrap_or_default()
}

/// The page body (`#ctrlpage-calendars`), painted by `scene_build/control_calendars.rs`.
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_calendars::calendars(p, spec, page, cursor, root)
}
