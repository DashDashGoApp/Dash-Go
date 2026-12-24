//! Overview: is anything wrong, how the device is doing, and the actions used most.
use super::kit::Cx;
use super::rows::{btn, chip, row, Row, Tone};
use crate::data::control_api::{Stat, StatusModel};
use crate::scene_build::control::ControlSpec;

pub(crate) fn home(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    health(cx, s);
    match s.status {
        Some(st) => device(cx, st),
        None => {
            cx.group("Device", "");
            cx.rows(vec![row("Reading device status\u{2026}", "", vec![])]);
        }
    }
    cx.group("Quick actions", "");
    cx.tiles(&[
        ("Sync calendars", "act:sync", "sync"),
        ("Show or hide calendars", "act:visibility", "eye"),
        ("Refresh data", "act:refresh", "refresh"),
        ("Restart display", "act:restart", "display"),
        ("Screen off", "act:screenoff", "moon"),
    ]);
    let Some(st) = s.status else { return };
    cx.group("Data", "");
    cx.rows(vec![pairs(&st.freshness)]);
    cx.gap(12.0);
    let label = if s.more_open { "Fewer device details" } else { "More device details" };
    cx.flow(&[btn(label, "sec:more").quiet().icon(if s.more_open { "up" } else { "down" })]);
    if s.more_open {
        cx.gap(8.0);
        cx.rows(vec![pairs(&st.more)]);
    }
}

fn pairs<'r>(stats: &[Stat]) -> Row<'r> {
    Row::Pairs(stats.iter().map(|s| (s.label.clone(), s.value.clone())).collect())
}

fn health(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let run = btn("Run health check", "act:doctor").primary().icon("refresh");
    let open = btn("Open Diagnostics", "act:diagnostics");
    let Some(d) = s.doctor else {
        cx.banner(Tone::Quiet, "clock", "Reading the last health check\u{2026}", "", &[]);
        return;
    };
    if !d.exists {
        cx.banner(Tone::Quiet, "search", "No health check yet", "A check looks for problems and changes nothing.", &[run]);
        return;
    }
    let sub = format!("Last checked {} \u{b7} {}", crate::data::control_api::age_label(d.checked_at, s.now_ms), d.meta());
    let many = |n: i64, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
    let (tone, icon, title) = if d.fail_count > 0 {
        (Tone::Bad, "bad", many(d.fail_count, "problem needs fixing", "problems need fixing"))
    } else if d.warn_count > 0 {
        (Tone::Warn, "warn", format!("Running, with {} to check", many(d.warn_count, "thing", "things")))
    } else {
        (Tone::Ok, "ok", "Everything is running well".into())
    };
    cx.banner(tone, icon, &title, &sub, &[run, open]);
    if !d.issues.is_empty() {
        cx.gap(10.0);
        let rows = d.issues.iter().take(3).map(|(section, message, level)| {
            let c = if level == "fail" { chip("Problem", Tone::Bad) } else { chip("Check", Tone::Warn) };
            row(message.clone(), section.clone(), vec![c])
        });
        cx.rows(rows.collect());
    }
}

/// How full something is, amber past 80% and red past 92%.
fn used(free: Option<i64>, total: Option<i64>) -> (Option<f64>, Tone) {
    match (free, total) {
        (Some(f), Some(t)) if t > 0 => {
            let p = (t - f).max(0) as f64 * 100.0 / t as f64;
            (Some(p), if p >= 92.0 { Tone::Bad } else if p >= 80.0 { Tone::Warn } else { Tone::Ok })
        }
        _ => (None, Tone::Ok),
    }
}

fn device(cx: &mut Cx<'_, '_>, st: &StatusModel) {
    let of = |list: &[Stat], l: &str| list.iter().find(|s| s.label == l).map(|s| s.value.clone()).unwrap_or_default();
    let ip = of(&st.network, "IP address");
    let profile = format!("{} profile", of(&st.device, "Performance profile"));
    cx.group("Device", &if ip.is_empty() { profile } else { format!("{ip} \u{b7} {profile}") });
    let dash = || "\u{2014}".to_string();
    let g = &st.gauges;
    let (ram, ram_tone) = used(g.mem_free_mb, g.mem_total_mb);
    let (disk, disk_tone) = used(g.disk_free_mb, g.disk_total_mb);
    let temp = g.temp_dc.map(|t| t as f64 / 10.0);
    let hot = temp.map_or(Tone::Ok, |t| if t >= 80.0 { Tone::Bad } else if t >= 70.0 { Tone::Warn } else { Tone::Ok });
    let gb = |mb: i64| format!("{:.1}", mb as f64 / 1024.0);
    cx.meters(
        &[
            ("wifi", of(&st.network, "WiFi"), g.signal.map_or_else(dash, |v| format!("{v}%")), "signal".into(), g.signal.map(|v| v as f64), Tone::Ok),
            ("temp", "Processor".into(), temp.map_or_else(dash, |t| format!("{t:.1}\u{b0}")), "C".into(), temp, hot),
            ("ram", "Memory".into(), g.mem_free_mb.map_or_else(dash, |v| v.to_string()), "MB free".into(), ram, ram_tone),
            ("disk", "Disk".into(), g.disk_free_mb.map_or_else(dash, gb), "GB free".into(), disk, disk_tone),
        ],
        4,
    );
}
