//! FX57 — the System page's ADOPT TABLE: what each answer MEANS.
//!
//! Every arm writes exactly the state the old blocking body wrote, in the old order — the intro line
//! was already painted by the press, the answer only adds the half 1.5.26 composes from the server's
//! document (`control-updates.js:87-94`, `control-backups.js:108-111`, `control-terminal-profile.js:64`,
//! `control-calendars-logs.js:151`), and a write that re-reads its card SUBMITS that read here.
//! Returns whether the page moved (the caller then pays one console rebuild).
use crate::data::auth::AuthError;
use crate::data::system_api::{self, SysUpdate, Terminal, UpdateModel};

use crate::kiosk::apps::control::Control;
use crate::kiosk::apps::control_pages::ctl_lane::{self, Out, Site};
use crate::kiosk::apps::control_pages::system::{self as parent, acts as txt};

/// Apply one System answer. `true` = the page's state moved.
pub(crate) fn adopt(c: &mut Control, site: Site, out: Out) -> bool {
    let Out::Auth(r) = out else { return false };
    match site {
        ctl_lane::SYS_UPDATE => read_update(c, r),
        ctl_lane::SYS_PKG => read_pkg(c, r),
        ctl_lane::SYS_TERM => read_term(c, r),
        ctl_lane::SYS_HIST => match r {
            Ok(v) => set(c, |s| s.history = Some(system_api::history_from(&v))),
            Err(e) => fail(c, e, "Recent actions unavailable"),
        },
        ctl_lane::SYS_LOG_UPDATE => match r {
            Ok(v) => {
                let text = txt::log_of(&v, "No update log entries yet.");
                set(c, |s| s.update_log = Some(text))
            }
            Err(e) => fail(c, e, "Update log unavailable right now"),
        },
        ctl_lane::SYS_LOG_PKG => match r {
            Ok(v) => {
                let text = txt::log_of(&v, "No system update log entries yet.");
                set(c, |s| s.pkg_log = Some(text))
            }
            Err(e) => fail(c, e, "System update log unavailable right now"),
        },
        ctl_lane::SYS_LOG_MEM => match r {
            Ok(v) => {
                let text = txt::memory_snapshot(&v);
                set(c, |s| s.mem_log = Some(text))
            }
            Err(e) => fail(c, e, "Memory snapshot failed"),
        },
        ctl_lane::SYS_W_UPDATE => write_update(c, r),
        ctl_lane::SYS_W_TRACK => match r {
            Ok(_) => {
                // `renderCtrlUpdateRestore({fresh:true})` (`:56`): the card re-reads immediately.
                let (port, token) = (c.port(), c.token().unwrap_or_default());
                ctl_lane::get_auth(port, &token, ctl_lane::SYS_UPDATE, &format!("/api/update/status?fresh=1&_={}", c.now_ms));
                true
            }
            Err(e) => fail(c, e, "Update track unavailable"),
        },
        ctl_lane::SYS_W_BACKUP => match r {
            Ok(v) => {
                let raw = txt::str_field(&v, "name");
                let name = if raw.is_empty() { "local backup" } else { raw };
                let files = v.get("files").and_then(|x| x.as_i64()).unwrap_or(0);
                c.msg = format!("Backup created: {name} \u{b7} {files} files.");
                reload(c, 0);
                true
            }
            Err(e) => fail(c, e, "Backup failed"),
        },
        ctl_lane::SYS_W_PRUNE => {
            let keep = match c.system.as_mut().and_then(|s| s.take(site)) {
                Some(parent::After::BackupPrune { keep }) => keep,
                _ => 50,
            };
            match r {
                Ok(v) => {
                    let removed = v.get("removedCount").and_then(|x| x.as_i64()).unwrap_or(0);
                    let kept = v.get("keep").and_then(|x| x.as_i64()).unwrap_or(keep);
                    c.msg = format!("Cleaned old backups: removed {removed}; kept newest {kept}.");
                    reload(c, 0);
                    true
                }
                Err(e) => fail(c, e, "Backup cleanup failed"),
            }
        }
        ctl_lane::SYS_W_RESTORE | ctl_lane::SYS_W_DELETE => {
            let (restore, asked) = match c.system.as_mut().and_then(|s| s.take(site)) {
                Some(parent::After::BackupMove { restore, name }) => (restore, name),
                _ => (site == ctl_lane::SYS_W_RESTORE, String::new()),
            };
            match r {
                Ok(v) => {
                    let got = txt::str_field(&v, "name");
                    let got = if got.is_empty() { txt::str_field(&v, "deleted") } else { got };
                    let got = if got.is_empty() { asked.as_str() } else { got };
                    c.msg = if restore { format!("Restored {got}.") } else { format!("Deleted backup: {got}.") };
                    reload(c, 0);
                    true
                }
                Err(e) => fail(c, e, if restore { "Restore failed" } else { "Delete failed" }),
            }
        }
        ctl_lane::SYS_W_SYSUP => match r {
            Ok(_) => {
                c.msg = "System update started. You can keep this panel open and refresh the log/status.".into();
                reload(c, 1);
                true
            }
            Err(e) => fail(c, e, "System update could not start"),
        },
        // Reboot / poweroff / the track toggle's POST: the intro is the whole message; 1.5.26 only
        // replaces it with the server's own line when the call fails (`:86`,`:132-133`).
        ctl_lane::SYS_W_REBOOT | ctl_lane::SYS_W_POWEROFF => {
            c.system.as_mut().map(|s| s.take(site));
            match r {
                Ok(_) => true,
                Err(AuthError::Locked) => {
                    c.relock();
                    true
                }
                Err(e) if e.message().is_empty() => false,
                Err(e) => {
                    c.msg = e.message();
                    true
                }
            }
        }
        ctl_lane::SYS_W_TERM => match r {
            Ok(v) => {
                let opened = v.get("opened").and_then(serde_json::Value::as_bool).unwrap_or(false);
                c.msg = if opened {
                    "Terminal opened. Type exit or close it to return to the dashboard.".into()
                } else {
                    "Terminal request sent.".to_string()
                };
                reload(c, 2);
                true
            }
            Err(e) => fail(c, e, "Terminal unavailable right now"),
        },
        ctl_lane::SYS_W_DOCTOR => {
            c.system.as_mut().map(|s| s.take(site));
            match r {
                Ok(_) => {
                    c.load_doctor();
                    c.msg = "Repair plan ready \u{2014} review the details below.".into();
                    true
                }
                Err(e) => fail(c, e, "Doctor unavailable"),
            }
        }
        ctl_lane::SYS_W_DIAG => match r {
            Ok(v) => {
                let file = txt::str_field(&v, "file");
                let file = if file.is_empty() { "dashboard-diagnostics.zip" } else { file };
                let loc = txt::str_field(&v, "location");
                let loc = if loc.is_empty() { format!("~/.dashboard-diagnostics/{file}") } else { loc.to_string() };
                let kb = v.get("size").and_then(|x| x.as_f64()).unwrap_or(0.0) / 1024.0;
                c.msg = format!("Diagnostics ready: {loc} ({kb:.0} KB)");
                true
            }
            Err(e) => fail(c, e, "Diagnostics failed"),
        },
        _ => false,
    }
}

/// `GET /api/update/status` — the card's model, then (for a `check`) its line, then the poll rules.
fn read_update(c: &mut Control, r: Result<serde_json::Value, AuthError>) -> bool {
    match r {
        Ok(v) => {
            let m = UpdateModel::from_value(&v);
            let check = matches!(c.system.as_mut().and_then(|s| s.take(ctl_lane::SYS_UPDATE)), Some(parent::After::Check));
            if check {
                c.msg = txt::check_message(&m);
            }
            // The card's FIRST open has no `SystemState` yet (it is materialised by the page's own
            // `sys:` branch), so the model is stored through `set`, never an `if let`.
            set(c, |s| s.update = Some(m));
            // `renderCtrlUpdateRestore` stops the poll at its start and re-arms it only when the
            // fresh status says the job is still running (`control-updates.js:284,302`).
            let now = c.now_ms;
            crate::kiosk::apps::control_pages::system_poll::after_read(c, now);
            true
        }
        Err(e) => fail(c, e, "Update status unavailable"),
    }
}

fn read_pkg(c: &mut Control, r: Result<serde_json::Value, AuthError>) -> bool {
    match r {
        Ok(v) => set(c, |s| s.pkg = Some(SysUpdate::from_value(&v))),
        Err(e) => fail(c, e, "System update status unavailable"),
    }
}

fn read_term(c: &mut Control, r: Result<serde_json::Value, AuthError>) -> bool {
    match r {
        Ok(v) => set(c, |s| s.terminal = Some(Terminal::from_value(&v))),
        Err(e) => fail(c, e, "Terminal status unavailable"),
    }
}

/// `POST /api/update` (`:253-262`): `noUpdate` is 1.5.26's "nothing to install" branch.
fn write_update(c: &mut Control, r: Result<serde_json::Value, AuthError>) -> bool {
    c.system.as_mut().map(|s| s.take(ctl_lane::SYS_W_UPDATE));
    match r {
        Ok(v) => {
            let no_update = v.get("noUpdate").and_then(serde_json::Value::as_bool) == Some(true);
            if no_update {
                c.msg = txt::no_update_line(&v);
                return true;
            }
            c.msg = "Safety backup verified. Update started.".into();
            reload(c, 0);
            // `scheduleCtrlUpdatePoll(350)` right after the start (`:262`) — the card picks the job
            // up while the updater service is still coming up.
            let now = c.now_ms;
            crate::kiosk::apps::control_pages::system_poll::after_start(c, now);
            true
        }
        Err(e) => fail(c, e, "Could not start update"),
    }
}

/// A card's own re-read, submitted from the answer (never awaited here).
fn reload(c: &mut Control, idx: usize) {
    let now = c.now_ms;
    parent::reload(c, idx, now);
}

fn set(c: &mut Control, f: impl FnOnce(&mut parent::SystemState)) -> bool {
    let mut s = c.system.take().unwrap_or_default();
    f(&mut s);
    c.system = Some(s);
    true
}

/// `locked` re-shows the pad (`ctrlHandleLockedApi`, `control-api.js:18`); anything else is the
/// server's own line behind 1.5.26's intro (`ctrlMsg(\`${intro}: ${error}\`)`).
fn fail(c: &mut Control, e: AuthError, intro: &str) -> bool {
    if e == AuthError::Locked {
        c.relock();
    } else {
        c.msg = format!("{intro}: {}", e.message());
    }
    true
}
