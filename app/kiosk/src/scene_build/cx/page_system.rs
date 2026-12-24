//! System: updates, backups, diagnostics, terminal, history and power.
use super::kit::{Cx, MONO};
use super::rows::{btn, chip, row, Ctl, Kind, Lead, Row, Tone};
use crate::data::control_api::age_label;
use crate::data::display_api::fmt_bytes;
use crate::data::system_api::{self, Action, Backup, UpdateModel};
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_sys_update::fmt_dt;
use crate::scene_build::control_system::SystemView;
use crate::scene_build::control_wrap::wrap_text;

fn view<'a>(s: &ControlSpec<'a>) -> Option<&'a SystemView<'a>> {
    s.system
}

/// A log or snapshot, whole, in the mono face.
fn console(cx: &mut Cx<'_, '_>, title: &str, text: &str) {
    let ink = cx.ink.clone();
    cx.gap(12.0);
    let (lh, px) = (19.0, 13.0);
    let w = cx.w - 32.0;
    let lines: Vec<String> = text
        .lines()
        .flat_map(|l| if l.trim().is_empty() { vec![String::new()] } else { wrap_text(cx.p, l, MONO, 400, px, w) })
        .collect();
    let h = 64.0 + lines.len() as f64 * lh + 14.0;
    cx.bx([cx.x, cx.y, cx.w, h], &ink.raise, &ink.soft, 1.0, 12.0);
    let close = btn("Close", "sys:log-close").quiet().icon("x");
    let bw = cx.ctl_size(&close, w).0;
    cx.text(cx.x + 16.0, cx.y + 8.0, w - bw, 48.0, title, 16.0, 800, &ink.fg);
    cx.ctl(&close, cx.x + cx.w - 8.0 - bw, cx.y + 8.0, bw, 48.0);
    for (i, l) in lines.iter().enumerate() {
        cx.text_in(MONO, cx.x + 16.0, cx.y + 60.0 + i as f64 * lh, w + 4.0, lh, l, px, 400, &ink.dim);
    }
    cx.gap(h);
}

pub(crate) fn update(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Updates");
    let v = view(s);
    cx.group("Dash-Go", "");
    match v.and_then(|v| v.update) {
        None => cx.rows(vec![row("Checking the installed version\u{2026}", "", vec![])]),
        Some(m) => dash_go(cx, m),
    }
    if let Some(log) = v.and_then(|v| v.update_log) {
        console(cx, "Update log", log);
    }
    cx.group("Operating system", "");
    let Some(p) = v.and_then(|v| v.pkg) else {
        cx.rows(vec![row("Checking system packages\u{2026}", "", vec![])]);
        return;
    };
    let title = if p.running { "Installing system updates\u{2026}".to_string() } else if p.label.is_empty() { "System packages".into() } else { p.label.clone() };
    let last = if p.last != 0 { format!("Last run {}", fmt_dt(p.last * 1000)) } else { "Not run from here yet".into() };
    let reboot = if p.reboot_recommended { "A reboot is needed" } else { "No reboot needed" };
    let mut rows = vec![row(title, format!("{last}. {reboot}"), vec![btn("Install updates", "sys:pkg-run").confirm("Tap again to run").off(p.running || !p.ready)])];
    if !p.detail.is_empty() {
        rows.push(row("Details", p.detail.clone(), vec![]));
    }
    rows.extend(p.problems.iter().map(|t| row(t.clone(), "", vec![chip("Needs setup", Tone::Warn)])));
    if !p.ready && !p.hint.is_empty() {
        rows.push(row("How to set this up", p.hint.clone(), vec![]));
    }
    let mut acts = vec![btn("Check status", "sys:pkg-refresh").icon("refresh"), btn("View log", "sys:pkg-log").quiet().icon("log")];
    if p.reboot_recommended {
        acts.push(btn("Reboot now", "sys:pkg-reboot").danger("Tap again to reboot"));
    }
    let tools = p.script_present && p.sudo_present && p.apt_get_present;
    acts.push(chip(if tools { "Update tools ready" } else { "Update tools missing" }, if tools { Tone::Ok } else { Tone::Warn }));
    rows.push(Row::Sub(acts));
    cx.rows(rows);
    if let Some(log) = v.and_then(|v| v.pkg_log) {
        console(cx, "System update log", log);
    }
}

fn dash_go(cx: &mut Cx<'_, '_>, m: &UpdateModel) {
    let (label, _) = system_api::catalog_label(&m.av);
    let title = if m.progress.active {
        "Updating\u{2026}".into()
    } else if m.av.update_available && !m.av.available_version.is_empty() {
        format!("{} is ready", m.av.available_version)
    } else {
        label
    };
    let track = [&m.av.track, &m.log_track].into_iter().find(|t| !t.is_empty()).map_or("stable", |t| t.as_str());
    let have = if m.installed.is_empty() { "Installed version unknown".into() } else { format!("You have {}", m.installed) };
    let checked = m.av.fetched_at.map_or("Not checked yet".into(), |t| format!("Checked {}", fmt_dt(t * 1000)));
    let mut b = btn("Update now", "sys:update-run").primary().confirm("Tap again to start");
    if m.progress.active || !m.pre.can_start {
        b = b.off(true);
    }
    // The version line carries the six-tap track switch.
    let mut rows = vec![row(title, format!("{have}, on the {track} track. {checked}"), vec![b]).tap("sys:track")];
    let p = &m.progress;
    if p.active || !p.label.is_empty() || !p.detail.is_empty() {
        let tone = match p.state.as_str() {
            "success" | "complete" | "done" => Tone::Ok,
            "failed" | "error" => Tone::Bad,
            _ if p.active => Tone::Warn,
            _ => Tone::Quiet,
        };
        let mut bits: Vec<String> = Vec::new();
        bits.extend((!p.detail.is_empty()).then(|| p.detail.clone()));
        bits.extend((!p.source.is_empty()).then(|| format!("Started from {}", if p.source == "terminal" { "SSH / terminal" } else { &p.source })));
        bits.extend((!p.backup.is_empty()).then(|| format!("Backup {}", p.backup)));
        let state = if p.label.is_empty() { "Last update".to_string() } else { p.label.clone() };
        rows.push(row(state, bits.join(" \u{b7} "), vec![chip(if p.active { "In progress" } else { "Last run" }, tone)]));
    }
    if m.av.no_downgrade {
        rows.push(row("This device is newer than the published release", "Nothing will be downgraded.", vec![]));
    }
    rows.extend(m.pre.problems.iter().map(|t| row(t.clone(), "", vec![chip("Blocks updating", Tone::Warn)])));
    rows.push(Row::Sub(vec![
        btn("Check again", "sys:update-check").icon("refresh"),
        btn("View log", "sys:update-log").quiet().icon("log"),
        Ctl::Text("A backup is made and checked first".into()),
    ]));
    cx.rows(rows);
}

pub(crate) fn backups(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Backups");
    let Some(m) = view(s).and_then(|v| v.update) else {
        cx.lead("Reading backups\u{2026}");
        return;
    };
    cx.flow(&[
        btn("Back up now", "sys:backup-create").primary().icon("box"),
        btn("Remove old backups", "sys:backup-prune").danger("Confirm cleanup").off(!m.prune_available),
        Ctl::Text(format!("Keeps the newest {}", m.keep)),
    ]);
    cx.group("On this device", &format!("{} backup{}, {}", m.count, if m.count == 1 { "" } else { "s" }, fmt_bytes(m.total_size as f64)));
    if m.backups.is_empty() {
        cx.rows(vec![row("No backups yet", "Updates and restores also make one automatically.", vec![])]);
        return;
    }
    cx.rows(m.backups.iter().map(backup).collect());
}

fn backup<'r>(b: &Backup) -> Row<'r> {
    let title = if b.reason.is_empty() { b.name.clone() } else { b.reason.clone() };
    let kind = b.kind.replace('-', " ");
    let mut bits = vec![fmt_dt(b.created_ms)];
    bits.extend((!b.version.is_empty()).then(|| format!("Version {}", b.version)));
    bits.push(fmt_bytes(b.size));
    bits.extend((!kind.is_empty()).then_some(kind));
    if title != b.name {
        bits.push(b.name.clone());
    }
    let acts = vec![
        btn("Restore", format!("sys:backup-restore:{}", b.name)).confirm("Confirm restore"),
        btn("Delete", format!("sys:backup-delete:{}", b.name)).danger("Confirm delete"),
    ];
    row(title, bits.join(" \u{b7} "), acts).lead(Lead::Icon("box"))
}

pub(crate) fn diagnostics(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Diagnostics");
    let run = btn("Run health check", "sys:diag-check").primary().icon("refresh");
    match s.doctor {
        None => cx.banner(Tone::Quiet, "clock", "Reading the last health check\u{2026}", "", &[]),
        Some(d) if !d.exists => cx.banner(Tone::Quiet, "search", "No health check yet", "A check looks for problems and changes nothing.", &[run]),
        Some(d) => {
            let (tone, icon, fallback) = if d.fail_count > 0 { (Tone::Bad, "bad", "Problems found") } else if d.warn_count > 0 { (Tone::Warn, "warn", "Working, with warnings") } else { (Tone::Ok, "ok", "Healthy") };
            let title = if d.label.is_empty() { fallback } else { &d.label };
            cx.banner(tone, icon, title, &format!("Checked {} \u{b7} {}", age_label(d.checked_at, s.now_ms), d.meta()), &[run]);
            if !d.issues.is_empty() {
                cx.gap(10.0);
                let issue = |(section, message, level): &(String, String, String)| {
                    let c = match level.as_str() {
                        "fail" => chip("Problem", Tone::Bad),
                        "fix" | "fixed" => chip("Fixed", Tone::Ok),
                        _ => chip("Check", Tone::Warn),
                    };
                    row(message.clone(), section.clone(), vec![c])
                };
                cx.rows(d.issues.iter().map(issue).collect());
            }
        }
    }
    cx.group("Repair", "");
    cx.rows(vec![
        row("See what would be repaired", "Changes nothing", vec![btn("Show plan", "sys:diag-plan")]),
        row("Run safe repairs", "Backs up invalid settings, then applies reversible fixes only", vec![btn("Repair", "sys:diag-repair").confirm("Tap again to apply")]),
    ]);
    cx.group("Support", "");
    cx.rows(vec![
        row("Memory snapshot", "Memory and running processes", vec![btn("Show", "sys:diag-memory").icon("ram")]),
        row("Export diagnostics", "Makes a private file you collect over SSH", vec![btn("Export", "sys:diag-export")]),
    ]);
    if let Some(log) = view(s).and_then(|v| v.mem_log) {
        console(cx, "Memory snapshot", log);
    }
}

pub(crate) fn terminal(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Terminal");
    let Some(t) = view(s).and_then(|v| v.terminal) else {
        cx.lead("Checking the terminal\u{2026}");
        return;
    };
    let open = btn("Open terminal", "sys:term-open").primary();
    let pin = if t.pin_enabled { "Asks for the PIN." } else { "No PIN is set, so anyone can open it." };
    if !t.enabled {
        cx.banner(Tone::Quiet, "term", "Terminal access is off", "It is turned on in the installer.", &[]);
    } else if t.ready {
        cx.banner(Tone::Ok, "term", "Terminal is ready", &format!("Opens over the dashboard. {pin} Type exit to come back."), &[open]);
    } else {
        let title = if t.label.is_empty() { "Terminal needs setup" } else { &t.label };
        cx.banner(Tone::Warn, "warn", title, &t.hint, &[open]);
    }
    cx.group("Checks", "");
    let c = |l: &str, ok: bool| chip(l, if ok { Tone::Ok } else { Tone::Warn });
    let mut rows = vec![
        Row::Sub(vec![
            c("Open button", t.ready),
            c("Ctrl+Alt+T", t.shortcut_ready),
            c("xterm", t.xterm),
            c("xbindkeys", t.xbindkeys),
            c("Display", t.display_available),
            c("Dashboard running", t.browser_running),
        ]),
    ];
    rows.extend(t.problems.iter().map(|p| row(p.clone(), "", vec![])));
    if !t.repair_hint.is_empty() && !(t.xterm && t.xbindkeys) {
        rows.push(row("How to repair", t.repair_hint.clone(), vec![]));
    }
    rows.push(Row::Sub(vec![btn("Check again", "sys:term-refresh").kind(Kind::Quiet).icon("refresh")]));
    cx.rows(rows);
}

pub(crate) fn history(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("History");
    match view(s).and_then(|v| v.history) {
        None => cx.lead("Reading recent actions\u{2026}"),
        Some([]) => cx.rows(vec![row("Nothing yet", "Updates, backups, health checks and terminal sessions appear here.", vec![])]),
        Some(list) => cx.rows(list.iter().map(action).collect()),
    }
    cx.gap(12.0);
    cx.flow(&[btn("Refresh", "sys:history-refresh").quiet().icon("refresh")]);
}

fn action<'r>(a: &Action) -> Row<'r> {
    let (label, tone) = match a.state.as_str() {
        "success" => ("Done", Tone::Ok),
        "failed" | "error" => ("Failed", Tone::Bad),
        "rolledback" => ("Rolled back", Tone::Warn),
        "running" => ("In progress", Tone::Quiet),
        "check" => ("Check soon", Tone::Warn),
        "unknown" => ("Outcome unknown", Tone::Quiet),
        _ => ("Logged", Tone::Quiet),
    };
    let title = [&a.label, &a.kind].into_iter().find(|t| !t.is_empty()).cloned().unwrap_or_else(|| "Action".into());
    let when = a.at.map_or("Time not recorded".into(), |t| fmt_dt(t * 1000));
    let sub = if a.detail.is_empty() { when } else { format!("{when} \u{b7} {}", a.detail) };
    row(title, sub, vec![chip(label, tone)])
}

pub(crate) fn power(cx: &mut Cx<'_, '_>, _s: &ControlSpec) {
    cx.h2("Power");
    cx.lead("Each button asks for a second tap.");
    let one = |cx: &mut Cx<'_, '_>, title: &str, sub: &str, b: Ctl| cx.rows(vec![row(title, sub, vec![]), Row::Sub(vec![b])]);
    let reboot = btn("Reboot device", "sys:power-reboot").danger("Tap again to reboot").icon("refresh");
    let off = btn("Shut down", "sys:power-off").danger("Tap again to shut down").icon("power");
    let (x, w) = (cx.x, cx.w);
    if cx.sm {
        one(cx, "Reboot", "Back in about a minute", reboot);
        cx.gap(16.0);
        one(cx, "Shut down", "Unplug and plug back in to start again", off);
        return;
    }
    let half = (w - 20.0) / 2.0;
    let a = cx.col(x, half, |cx| one(cx, "Reboot", "Back in about a minute", reboot));
    let b = cx.col(x + half + 20.0, half, |cx| one(cx, "Shut down", "Unplug and plug back in to start again", off));
    cx.y = a.max(b);
}
