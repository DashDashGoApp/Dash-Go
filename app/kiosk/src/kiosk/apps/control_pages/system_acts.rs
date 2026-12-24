//! F22f — the System page's WRITE half: every `sys:*` action's exact route, body and intro line,
//! plus the two text helpers the consoles use. Moved VERBATIM out of `system.rs` for the 400-line
//! guard; `system.rs` keeps the page state, the press router, the confirm arming and the lazy reads.
//!
//! The routes are 1.5.26's own (`control-updates.js:253,271`, `control-backups.js:108-111`,
//! `control-system-actions.js:21,86,132-133`, `control-terminal-profile.js:64`,
//! `control-status-health.js:118,145`, `control-calendars-logs.js:151`); `POST /api/system-update`
//! carries NO body. A `locked` answer re-shows the pad (`ctrlHandleLockedApi`, `control-api.js:18`)
//! when the answer lands — it cannot be seen on the frame thread any more.
//!
//! FX57: [`fire`] now SUBMITS and returns; the answer's line is composed in `system_adopt.rs` from
//! the `After` intent parked here. The intro line (`ctrlMsg(intro)`) is painted before the submit
//! exactly as 1.5.26 paints it before its `fetch` (`control-system-actions.js:105`).
use crate::data::system_api::{self, UpdateModel};

use crate::kiosk::apps::control::{Act, Control};

use crate::kiosk::apps::control_pages::ctl_lane;
use crate::kiosk::apps::control_pages::system::{After, SystemState};

/// The page's own state, materialised if a press arrives before any card opened.
fn state(c: &mut Control) -> &mut SystemState {
    c.system.get_or_insert_with(Default::default)
}

/// Park `after` for `site` and hand the request to the lane. `false` = the lane refused (a request
/// for this site is already out), which is 1.5.26's disabled button.
fn send(c: &mut Control, site: ctl_lane::Site, path: &str, body: Option<serde_json::Value>, after: After) -> bool {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    let ok = match body {
        Some(b) => ctl_lane::post_auth_once(port, &token, site, path, &b),
        None => ctl_lane::post_auth_none(port, &token, site, path),
    };
    if ok {
        state(c).park(site, after);
    }
    ok
}

/// One System GET on the lane (the logs and the memory snapshot).
fn get(c: &mut Control, site: ctl_lane::Site, path: &str) -> bool {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    ctl_lane::get_auth(port, &token, site, path)
}

fn str_at<'a>(v: &'a serde_json::Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

/// One write/read action: set the intro (if 1.5.26 paints one first), park the intent, submit.
pub(super) fn fire(c: &mut Control, tag: &str, now_ms: i64) -> Act {
    match tag {
        "sys:update-check" => {
            // `renderCtrlUpdateRestore({fresh:true})`: a fresh read whose answer carries the line.
            let (port, token) = (c.port(), c.token().unwrap_or_default());
            if ctl_lane::get_auth(port, &token, ctl_lane::SYS_UPDATE, &format!("/api/update/status?fresh=1&_={now_ms}")) {
                state(c).park(ctl_lane::SYS_UPDATE, After::Check);
            }
        }
        "sys:track" => {
            // `ctrlUpdateToggleTrack` (`control-updates.js:47-56`): the gesture is the TILE, and the
            // sixth tap posts `{}` once, then re-reads the update status
            // (`renderCtrlUpdateRestore({fresh:true})`). A pending switch / an active job is ignored
            // (`CTRL_UPDATE_TRACK_SWITCH_PENDING`, `ui.lastProgress.active`).
            let armed = c.system.as_mut().is_some_and(|s| s.track_tap(now_ms));
            let busy = c.system.as_ref().and_then(|s| s.update.as_ref()).is_some_and(|m| m.progress.active);
            if !armed || busy {
                return Act::None;
            }
            send(c, ctl_lane::SYS_W_TRACK, "/api/update/track/toggle", Some(serde_json::json!({})), After::Track);
        }
        "sys:update-run" => {
            send(c, ctl_lane::SYS_W_UPDATE, "/api/update", Some(serde_json::json!({})), After::UpdateRun);
        }
        "sys:update-log" => {
            get(c, ctl_lane::SYS_LOG_UPDATE, "/api/update/log");
        }
        "sys:backups" => {}
        "sys:backup-create" => {
            c.msg = "Creating local backup\u{2026}".into();
            send(c, ctl_lane::SYS_W_BACKUP, "/api/backup", Some(serde_json::json!({})), After::BackupCreate);
        }
        "sys:backup-prune" => {
            c.msg = "Cleaning old local backups\u{2026}".into();
            let keep = c.system.as_ref().and_then(|s| s.update.as_ref()).map(|m| m.keep).unwrap_or(50);
            send(c, ctl_lane::SYS_W_PRUNE, "/api/backup/prune", Some(serde_json::json!({ "keep": keep })), After::BackupPrune { keep });
        }
        t if t.starts_with("sys:backup-restore:") || t.starts_with("sys:backup-delete:") => {
            let restore = t.starts_with("sys:backup-restore:");
            // The name is everything after the action, colons included.
            let name = t.splitn(3, ':').nth(2).unwrap_or_default().to_string();
            c.msg = if restore {
                "Creating a safety backup, then restoring the selected backup\u{2026}".into()
            } else {
                "Deleting selected backup\u{2026}".into()
            };
            let site = if restore { ctl_lane::SYS_W_RESTORE } else { ctl_lane::SYS_W_DELETE };
            let path = if restore { "/api/backup/restore" } else { "/api/backup/delete" };
            send(c, site, path, Some(serde_json::json!({ "name": name.clone() })), After::BackupMove { restore, name });
        }
        "sys:pkg-run" | "sys:power-update" => {
            c.msg = "Starting system update\u{2026} this can take a while.".into();
            // `api("/api/system-update","POST")` — NO request body (`control-system-actions.js:21`).
            send(c, ctl_lane::SYS_W_SYSUP, "/api/system-update", None, After::PkgRun);
        }
        "sys:pkg-log" => {
            get(c, ctl_lane::SYS_LOG_PKG, "/api/logs?name=system-update");
        }
        "sys:pkg-refresh" => {
            super::reload(c, 1, now_ms);
            c.msg = "System update status refreshed.".into();
        }
        "sys:pkg-reboot" | "sys:power-reboot" => {
            c.msg = "Rebooting\u{2026}".into();
            send(c, ctl_lane::SYS_W_REBOOT, "/api/reboot", Some(serde_json::json!({})), After::Plain);
        }
        "sys:power-off" => {
            c.msg = "Shutting down\u{2026} (unplug/replug power to start again)".into();
            send(c, ctl_lane::SYS_W_POWEROFF, "/api/poweroff", Some(serde_json::json!({})), After::Plain);
        }
        "sys:term-open" => {
            c.msg = "Opening terminal\u{2026}".into();
            send(c, ctl_lane::SYS_W_TERM, "/api/terminal/open", Some(serde_json::json!({})), After::TermOpen);
        }
        "sys:term-refresh" => {
            super::reload(c, 2, now_ms);
            c.msg = "Terminal status refreshed.".into();
        }
        "sys:history-refresh" => {
            super::reload(c, 3, now_ms);
            c.msg = "Action history refreshed.".into();
        }
        "sys:diag-check" | "sys:diag-plan" | "sys:diag-repair" => {
            let (fix, plan) = match tag {
                "sys:diag-check" => (false, false),
                "sys:diag-plan" => (false, true),
                _ => (true, false),
            };
            c.msg = if plan {
                "Finding and explaining possible repairs; no changes are being made\u{2026}".into()
            } else if fix {
                "Applying only safe, reversible Doctor repairs\u{2026}".into()
            } else {
                "Running health check\u{2026}".into()
            };
            send(c, ctl_lane::SYS_W_DOCTOR, "/api/doctor", Some(serde_json::json!({ "fix": fix, "plan": plan })), After::Diag);
        }
        "sys:diag-memory" => {
            get(c, ctl_lane::SYS_LOG_MEM, "/api/memory/status");
        }
        "sys:diag-export" => {
            c.msg = "Building diagnostics bundle\u{2026}".into();
            send(c, ctl_lane::SYS_W_DIAG, "/api/diagnostics", Some(serde_json::json!({})), After::DiagExport);
        }
        _ => {}
    }
    Act::Rebuild
}

/// The console's text, RAM-bounded to `system_api::LOG_CAP` bytes (the TAIL an operator reads).
pub(crate) fn log_of(v: &serde_json::Value, empty: &str) -> String {
    let text = str_at(v, "log");
    let text = if text.is_empty() { empty } else { text };
    let cap = system_api::LOG_CAP;
    if text.len() <= cap {
        return text.to_string();
    }
    let cut = system_api::tail_from(text, cap);
    format!("\u{2026}[{cut} bytes trimmed]\n{}", &text[cut..])
}

/// `formatMemorySnapshot` (`control-calendars-logs.js:120-123`), including its `===== label =====`
/// sections; a missing section prints an empty line exactly like `r.free||""`.
pub(crate) fn memory_snapshot(r: &serde_json::Value) -> String {
    let when = match r.get("capturedAt").and_then(|x| x.as_i64()) {
        Some(t) => crate::scene_build::control_sys_update::fmt_dt(t * 1000),
        None => "now".into(),
    };
    [
        format!("Memory snapshot \u{2014} {when}"),
        "===== free -h =====".into(),
        str_at(r, "free").into(),
        "===== swapon --show =====".into(),
        str_at(r, "swap").into(),
        "===== swap activity =====".into(),
        str_at(r, "swapio").into(),
        "===== vmstat =====".into(),
        str_at(r, "vmstat").into(),
        "===== top RSS =====".into(),
        str_at(r, "top").into(),
        "===== dashboard/browser tree =====".into(),
        str_at(r, "tree").into(),
        "===== cache/log sizes =====".into(),
        str_at(r, "cache").into(),
    ]
    .join("\n")
}

/// `updateCheckMessage` (`control-updates.js:87-94`).
pub(crate) fn check_message(m: &UpdateModel) -> String {
    let av = &m.av;
    if av.update_available {
        let v = if av.available_version.is_empty() { "A newer release".to_string() } else { av.available_version.clone() };
        let suffix = if m.pre.can_start { " and ready to install." } else { ". Update installation still needs setup." };
        return format!("{v} is available{suffix}");
    }
    match av.status.as_str() {
        "current" if av.ok => "No newer release is available on the selected track.".into(),
        "installed-newer" => if av.detail.is_empty() { "Installed Dash-Go is newer than the selected release. Dash-Go will not downgrade.".into() } else { av.detail.clone() },
        "recovery" => if av.detail.is_empty() { "The installed version needs repair. A verified selected-track release can repair it.".into() } else { av.detail.clone() },
        _ => {
            let why = if !av.detail.is_empty() { av.detail.clone() } else if !av.label.is_empty() { av.label.clone() } else { "the selected update source needs attention".into() };
            format!("Could not complete the update check: {why}")
        }
    }
}

/// `(detail||label||default)` for `POST /api/update`'s `noUpdate` answer (`:253-262`).
pub(crate) fn no_update_line(v: &serde_json::Value) -> String {
    let d = str_at(v, "detail");
    let l = str_at(v, "label");
    if !d.is_empty() {
        d.to_string()
    } else if !l.is_empty() {
        l.to_string()
    } else {
        "Already up to date. No update work was started.".to_string()
    }
}

/// The System page's server-side strings, reachable from the adopt table.
pub(crate) fn str_field<'a>(v: &'a serde_json::Value, k: &str) -> &'a str {
    str_at(v, k)
}
