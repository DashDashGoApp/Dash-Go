//! FX50 — the Calendars page's ADOPT TABLE: the answers its card reads and writes produce.
//!
//! Split out of `calendars.rs` for the 400-line guard. Every arm writes exactly the state the old
//! blocking body wrote, in the old order (a write's own re-read is SUBMITTED here, so the refresh
//! still follows the write), and returns whether the page moved.
use super::{load, After};
use crate::data::calendars_api as api;
use crate::data::calendars_api::Manage;
use crate::data::calvis::CalVis;
use crate::kiosk::apps::control::Control;
use crate::kiosk::apps::control_pages::calvis_acts::refresh;
use crate::kiosk::apps::control_pages::ctl_lane::{self, Out, Site};

/// Apply one Calendars answer. `true` = the page's state moved (the caller repaints once).
pub(crate) fn adopt(c: &mut Control, site: Site, out: Out) -> bool {
    let r = match out {
        Out::Plain(r) => r,
        // The layout patch's own answer (`data::settings_post`): it reports a refusal, never data.
        Out::Unit(u) => {
            match u {
                Ok(()) => {}
                Err(e) if e == "locked" => c.relock(),
                Err(e) => c.msg = e,
            }
            return true;
        }
        _ => return false,
    };
    match site {
        ctl_lane::CAL_MANAGE => match r {
            Ok(v) => {
                c.cal = Some(Manage::from_value(&v));
                // A write that owes a line composed from the REFRESHED document (`cal:repair`).
                if let Some(After::Repair) = c.cal_after.take()
                    && let Some(m) = c.cal.as_ref() {
                        let n = m.rows.iter().filter(|r| r.enabled && r.output_enabled).count();
                        c.msg = format!("Calendar index repaired: {n} active source{}.", if n == 1 { "" } else { "s" });
                    }
            }
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.cal = None;
                c.msg = e;
            }
        },
        ctl_lane::CAL_MOON => match r {
            Ok(v) => c.cal_moon = Some(crate::data::calstatus::MoonStatus::from_value(&v)),
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.cal_moon = None;
                c.msg = e;
            }
        },
        ctl_lane::CAL_CACHE => match r {
            Ok(v) => {
                let mut st = crate::data::calstatus::CacheStatus::from_value(&v);
                st.zone = Some(crate::time::tz::Zone::load_default());
                c.cal_cache = Some(st);
            }
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.cal_cache = None;
                c.msg = e;
            }
        },
        ctl_lane::CAL_HEALTH => match r {
            Ok(v) => c.cal_health = Some(crate::data::calhealth::Health::from_value(&v)),
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.cal_health = None;
                c.msg = e;
            }
        },
        ctl_lane::CAL_SCHED => match r {
            Ok(v) => c.cal_sched = Some(crate::data::hsc::Schedules::from_value(&v)),
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.cal_sched = None;
                c.msg = e;
            }
        },
        // A manager write: `ctrlCalendarRefresh` re-reads the manager and tells the dashboard its own
        // calendar data is stale (`control-calendars.js:105-118`).
        ctl_lane::CAL_WRITE => match r {
            Ok(_) => {
                c.reload_calendars = true;
                load(c, 0);
            }
            Err(e) if e == "locked" => c.relock(),
            Err(e) => c.msg = e,
        },
        // A Household Schedules write: `hscSave` re-reads the same card. The rule editor's Save
        // closes the form and prints its own line (`hscSave(next, "Household schedule saved.")`).
        ctl_lane::CAL_HSC_WRITE => {
            let saved = matches!(c.cal_after.take(), Some(After::RuleSaved));
            match r {
                Ok(_) => {
                    if saved {
                        c.hsc_edit = None;
                        c.msg = crate::kiosk::apps::control_pages::hsc_edit::SAVED.into();
                    }
                    c.reload_calendars = true;
                    load(c, 5);
                }
                Err(e) if e == "locked" => c.relock(),
                Err(e) => {
                    // `hscSave` has no catch (`:30-37`): the form stays, the line is the server's.
                    c.msg = e;
                }
            }
        }
        // One layout key: the patch was applied optimistically (1.5.26's `applySettings` runs before
        // `postSettings`), so its `Out::Unit` answer is handled above.
        ctl_lane::CAL_LAYOUT => return false,
        // `Show all` / `Hide all`'s own list: the intent says which way, the rows that differ become
        // ONE burst on the worker (`CV_ALL_WRITE`), and that burst's answer announces + re-reads.
        ctl_lane::CV_ALL_READ => {
            let want = c.cal_setall.take();
            match r {
                Ok(v) => {
                    let list = CalVis::from_value(&v);
                    c.calvis = Some(list.clone());
                    if let Some(enabled) = want {
                        let bodies: Vec<String> = list.need_toggle(enabled).iter().map(|cal| api::toggle_body(&cal.name, &cal.url)).collect();
                        // The line is the BURST's to compose, so the intent is parked again.
                        c.cal_setall = Some(enabled);
                        let (port, token) = (c.port(), c.token());
                        ctl_lane::post_batch(port, token.as_deref(), ctl_lane::CV_ALL_WRITE, api::TOGGLE_PATH, bodies);
                    }
                }
                Err(e) if e == "locked" => c.relock(),
                Err(e) => c.msg = e,
            }
        }
        // The toggle burst landed: `All calendars shown/hidden…` then `ctrlCalendarRefresh`.
        ctl_lane::CV_ALL_WRITE => {
            let want = c.cal_setall.take().unwrap_or(false);
            match r {
                Ok(_) => {
                    c.msg = if want {
                        "All calendars shown on the dashboard.".into()
                    } else {
                        "All calendars hidden from the dashboard.".into()
                    };
                    refresh(c);
                }
                Err(e) if e == "locked" => c.relock(),
                Err(e) => c.msg = e,
            }
        }
        // The Quick-visibility popup's own list (`ctrlOpenCalendarVisibilityShortcut`).
        ctl_lane::CAL_LIST => match r {
            Ok(v) => c.calvis = Some(CalVis::from_value(&v)),
            Err(e) if e == "locked" => c.relock(),
            Err(e) => {
                c.calvis = None;
                c.msg = format!("Calendar visibility unavailable: {e}");
            }
        },
        // One chip: `ctrlCalendarRefresh` + the popup's list re-read.
        ctl_lane::CV_WRITE => match r {
            Ok(v) => {
                let (name, want) = match c.cal_after.take() {
                    Some(After::Chip { name, enabled }) => (name, enabled),
                    _ => (String::new(), false),
                };
                let name = v.get("name").and_then(|n| n.as_str()).unwrap_or(&name).to_string();
                let on = v.get("enabled").and_then(|e| e.as_bool()).unwrap_or(want);
                c.msg = format!("{} {}.", name, if on { "shown" } else { "hidden" });
                refresh(c);
            }
            Err(e) if e == "locked" => c.relock(),
            Err(e) => c.msg = e,
        },
        // A small card's write: that card re-runs its own loader.
        s if s >= ctl_lane::CAL_CARD_WRITE => match r {
            Ok(_) => {
                c.reload_calendars = true;
                load(c, (s - ctl_lane::CAL_CARD_WRITE) as usize);
            }
            Err(e) if e == "locked" => c.relock(),
            Err(e) => c.msg = e,
        },
        _ => return false,
    }
    true
}
