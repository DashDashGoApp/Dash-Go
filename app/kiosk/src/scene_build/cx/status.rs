//! The one-line state under each page's name in the list: `(text, needs attention)`.
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_disp_thememeta::theme_info;

pub(crate) fn status(s: &ControlSpec, slug: &str) -> (String, bool) {
    let raw = |k: &str| s.settings.and_then(|v| v.raw.get(k));
    let flag = |k: &str, d: bool| raw(k).and_then(|v| v.as_bool()).unwrap_or(d);
    let text = |k: &str, d: &str| raw(k).and_then(|v| v.as_str()).unwrap_or(d).to_string();
    let quiet = |t: String| (t, false);
    // Nothing is claimed about a setting before the settings have been read.
    if matches!(slug, "visual" | "type" | "wx" | "maps" | "screen" | "layout") && s.settings.and_then(|v| v.raw.as_object()).is_none_or(|m| m.is_empty()) {
        return (String::new(), false);
    }
    match slug {
        "theme" => quiet(theme_info(s.theme).0),
        "visual" => quiet(s.settings.map_or(String::new(), |v| format!("Icons {}, d\u{e9}cor {}", v.weather_icon_style(), text("seasonalDecor", "subtle")))),
        "type" => quiet(s.settings.map_or(String::new(), |v| {
            format!("{}, {}", if v.clock24 { "24-hour" } else { "12-hour" }, if v.temp_unit == "celsius" { "\u{b0}C" } else { "\u{b0}F" })
        })),
        "wx" => {
            let muted = raw("alertsMutedUntil").and_then(|v| v.as_i64()).unwrap_or(0) > s.now_ms;
            quiet(if muted { "Banner hidden".into() } else if s.settings.is_some_and(|v| v.weather_detail_mode == "expanded") { "Expanded detail".into() } else { "Standard detail".into() })
        }
        "maps" => quiet(if flag("showInteractiveMaps", false) { "Full-screen maps on" } else { "Previews only" }.into()),
        "screen" => quiet(if flag("displaySleepEnabled", false) { format!("Off {} to {}", text("displaySleepOff", "22:30"), text("displaySleepOn", "06:00")) } else { "Always on".into() }),
        "cals" => s.cal.map_or((String::new(), false), |m| {
            let bad = m.rows.iter().filter(|r| r.is_local() && r.health_label() != "Healthy").count() + m.private.selected.iter().filter(|r| r.health_attention()).count();
            let n = super::page_cal::count(m).0;
            if bad > 0 { (format!("{bad} to check"), true) } else { (format!("{n} calendar{}", if n == 1 { "" } else { "s" }), false) }
        }),
        "connect" => quiet(s.cal.map_or(String::new(), |m| if m.writeback.enabled && !m.writeback.calendars.is_empty() { "Editing on".into() } else { "Editing off".into() })),
        "layout" => quiet(s.settings.map_or(String::new(), |v| {
            let n = |k: &str, d: i64| v.raw.get(k).and_then(|x| x.as_i64()).unwrap_or(d);
            format!("{} weeks ahead, {} back", n("weeksBelow", 2).clamp(2, 16), n("weeksAbove", 0).clamp(0, 6))
        })),
        "sched" => quiet(s.cal_sched.map_or(String::new(), |d| {
            let on = d.paydays.iter().chain(&d.pickups).filter(|r| r.enabled).count();
            format!("{on} active")
        })),
        "data" => s.cal_health.map_or((String::new(), false), |h| match h.summary.action + h.summary.check {
            0 => ("Healthy".into(), false),
            1 => ("1 source to check".into(), true),
            n => (format!("{n} sources to check"), true),
        }),
        "sec" => quiet(s.settings_page.and_then(|v| v.security).map_or(String::new(), |d| if d.get("enabled").and_then(|e| e.as_bool()) == Some(true) { "PIN on".into() } else { "PIN off".into() })),
        "people" => quiet(s.settings_page.and_then(|v| v.people).and_then(|d| d.get("people")).and_then(|p| p.as_array()).map_or(String::new(), |a| {
            let on = a.iter().filter(|p| p.get("state").and_then(|x| x.as_str()) == Some("active")).count();
            if on < a.len() { format!("{on} active, {} archived", a.len() - on) } else { format!("{on} active") }
        })),
        "loc" => quiet(s.settings_page.and_then(|v| v.location).and_then(|d| d.get("locationName").or(d.get("city"))).and_then(|n| n.as_str()).unwrap_or("").to_string()),
        "lists" => quiet(s.settings_page.and_then(|v| v.todo).map_or(String::new(), |d| if d.get("dashboardDock").and_then(|x| x.as_bool()) == Some(true) { "Bar on".into() } else { "Bar off".into() })),
        "update" => match s.system.and_then(|v| v.update) {
            Some(m) if m.progress.active => ("Updating\u{2026}".into(), true),
            Some(m) if m.av.update_available => (format!("{} is ready", m.av.available_version), true),
            Some(m) => quiet(crate::data::system_api::catalog_label(&m.av).0),
            None => quiet(String::new()),
        },
        "backups" => quiet(s.system.and_then(|v| v.update).map_or(String::new(), |m| match m.count {
            0 => "None yet".into(),
            1 => "1 backup".into(),
            n => format!("{n} backups"),
        })),
        "diag" => s.doctor.filter(|d| d.exists).map_or((String::new(), false), |d| match (d.fail_count, d.warn_count) {
            (0, 0) => ("Healthy".into(), false),
            (0, w) => (format!("{w} to check"), true),
            (f, _) => (format!("{f} failed"), true),
        }),
        "term" => s.system.and_then(|v| v.terminal).map_or((String::new(), false), |t| if t.ready { ("Ready".into(), false) } else { ("Needs setup".into(), true) }),
        "hist" => s.system.and_then(|v| v.history).map_or((String::new(), false), |h| {
            let bad = h.iter().filter(|a| matches!(a.state.as_str(), "failed" | "error")).count();
            if bad > 0 { (format!("{bad} failed"), true) } else { (format!("{} recent", h.len()), false) }
        }),
        _ => (String::new(), false),
    }
}
