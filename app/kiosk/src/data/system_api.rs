//! F22f — the System page's READ models: `GET /api/update/status`, `/api/system-update/status`,
//! `/api/terminal/status` and `/api/action-history`, parsed into the shapes the four `data-lazy`
//! cards paint. Field names are 1.5.26's own (`control-updates.js`, `control-system-actions.js`,
//! `control-terminal-profile.js`, `control-cache.js`); every optional value keeps the JS's fallback
//! so a missing key paints exactly what the reference paints.
use serde_json::Value;

use super::auth::{AuthClient, AuthError};

/// `/api/update/status` (`renderCtrlUpdateRestore`, `control-updates.js:287-290`).
#[derive(Clone, Default, Debug)]
pub struct UpdateModel {
    pub installed: String,
    pub av: Availability,
    pub pre: Preflight,
    pub progress: Progress,
    pub backups: Vec<Backup>,
    pub keep: i64,
    pub prune_available: bool,
    pub total_size: i64,
    pub count: usize,
    /// `st.updateLogTrack` — the Track tile's fallback when the catalog reports none.
    pub log_track: String,
}

/// `st.availability` (`updateCatalogPresentation`, `control-updates.js:61-70`).
#[derive(Clone, Default, Debug)]
pub struct Availability {
    pub ok: bool,
    pub status: String,
    pub update_available: bool,
    pub available_version: String,
    pub track: String,
    pub fetched_at: Option<i64>,
    pub label: String,
    pub detail: String,
    pub no_downgrade: bool,
}

/// `st.preflight` (`updateActionPresentation`, `:71-77`).
#[derive(Clone, Default, Debug)]
pub struct Preflight {
    pub can_start: bool,
    pub label: String,
    pub detail: String,
    pub problems: Vec<String>,
}

/// `ctrlUpdateProgressState` (`:95-109`).
#[derive(Clone, Default, Debug)]
pub struct Progress {
    pub state: String,
    pub active: bool,
    pub terminal: bool,
    pub label: String,
    pub detail: String,
    pub source: String,
    pub backup: String,
}

/// One row of `st.backups` (`renderBackupRows`, `control-status-health.js:222-270`).
#[derive(Clone, Default, Debug)]
pub struct Backup {
    pub name: String,
    pub reason: String,
    pub kind: String,
    pub version: String,
    /// `(b.createdAt||b.mtime||0)*1000` — the ms stamp `fmtDateTime` formats.
    pub created_ms: i64,
    pub size: f64,
}

/// `/api/system-update/status` (`renderCtrlSystemUpdate`, `control-system-actions.js:37-89`).
#[derive(Clone, Default, Debug)]
pub struct SysUpdate {
    pub running: bool,
    pub state: String,
    pub label: String,
    pub detail: String,
    pub ready: bool,
    pub script_present: bool,
    pub sudo_present: bool,
    pub apt_get_present: bool,
    pub reboot_recommended: bool,
    pub log_exists: bool,
    pub log_size: i64,
    /// `(completedAt||updatedAt||logMtime||0)` seconds.
    pub last: i64,
    pub problems: Vec<String>,
    pub hint: String,
}

impl SysUpdate {
    /// `systemUpdateLevel` (`:1-9`).
    pub fn level(&self) -> &'static str {
        if self.running || self.reboot_recommended {
            return "warn";
        }
        match self.state.as_str() {
            "failed" => "bad",
            "setup" => "warn",
            "success" => "ok",
            "never" => "unknown",
            _ => "warn",
        }
    }
}

/// `/api/terminal/status` (`renderCtrlTerminal`, `control-terminal-profile.js:101-116`).
#[derive(Clone, Default, Debug)]
pub struct Terminal {
    pub enabled: bool,
    pub ready: bool,
    pub shortcut_ready: bool,
    pub xbindkeys: bool,
    pub xterm: bool,
    pub display_available: bool,
    pub browser_running: bool,
    pub pin_enabled: bool,
    pub state: String,
    pub label: String,
    pub problems: Vec<String>,
    pub hint: String,
    pub repair_hint: String,
}

/// One `data.entries[i]` (`renderCtrlActionHistory`, `control-cache.js:25-49`).
#[derive(Clone, Default, Debug)]
pub struct Action {
    pub label: String,
    pub kind: String,
    pub detail: String,
    pub state: String,
    pub at: Option<i64>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

fn b(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn n(v: &Value, k: &str) -> Option<i64> {
    v.get(k).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64)))
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

impl UpdateModel {
    pub fn from_value(v: &Value) -> UpdateModel {
        let av = v.get("availability").cloned().unwrap_or(Value::Null);
        let pre = v.get("preflight").cloned().unwrap_or(Value::Null);
        let job = v.get("job").cloned().unwrap_or(Value::Null);
        let p = v.get("state").and_then(Value::as_str).unwrap_or("").to_string();
        let state = if !p.is_empty() {
            p
        } else if let Some(x) = job.get("state").and_then(Value::as_str).filter(|x| !x.is_empty()) {
            x.to_string()
        } else {
            s(v, "updateLogState")
        };
        let active = v.get("active").and_then(Value::as_bool).unwrap_or_else(|| is_active(&state));
        let pick = |key: &str, log: &str| -> String {
            let own = s(v, key);
            if !own.is_empty() {
                return own;
            }
            let j = s(&job, key);
            if !j.is_empty() {
                return j;
            }
            s(v, log)
        };
        let progress = Progress {
            terminal: b(v, "terminal") || (!state.is_empty() && !active),
            label: pick("label", "updateLogLabel"),
            detail: pick("detail", "updateLogDetail"),
            source: pick("source", "updateLogSource"),
            backup: s(v, "backup"),
            active,
            state,
            ..Progress::default()
        };
        let backups: Vec<Backup> = list(v, "backups")
            .iter()
            .map(|x| Backup {
                name: s(x, "name"),
                reason: s(x, "reason"),
                kind: s(x, "kind"),
                version: s(x, "version"),
                created_ms: (n(x, "createdAt").or_else(|| n(x, "mtime")).unwrap_or(0)) * 1000,
                size: x.get("size").and_then(Value::as_f64).unwrap_or(0.0),
            })
            .collect();
        let keep = n(v, "backupKeep").filter(|k| *k >= 1).unwrap_or(50);
        UpdateModel {
            installed: s(v, "installedVersion"),
            av: Availability {
                ok: b(&av, "ok"),
                status: s(&av, "status"),
                update_available: b(&av, "updateAvailable"),
                available_version: s(&av, "availableVersion"),
                track: s(&av, "track"),
                fetched_at: n(&av, "fetchedAt"),
                label: s(&av, "label"),
                detail: s(&av, "detail"),
                no_downgrade: b(&av, "noDowngrade"),
            },
            pre: Preflight {
                can_start: av.get("canStart").and_then(Value::as_bool).unwrap_or(false) || b(&pre, "canStart"),
                label: s(&pre, "label"),
                detail: s(&pre, "detail"),
                problems: list(&pre, "problems").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
            },
            prune_available: backups.len() as i64 > keep,
            total_size: backups.iter().map(|x| x.size as i64).sum(),
            count: backups.len(),
            backups,
            keep,
            log_track: s(v, "updateLogTrack"),
            progress,
        }
    }

    /// `fmtBytes(st.backupTotalSize)` / `st.backupCount`.
    pub fn summary(&self) -> String {
        if self.count == 0 {
            return format!("No local backups \u{b7} keep newest {}", self.keep);
        }
        let plural = if self.count == 1 { "" } else { "s" };
        format!("{} local backup{} \u{b7} {} \u{b7} keep newest {}", self.count, plural, super::display_api::fmt_bytes(self.total_size as f64), self.keep)
    }
}

/// `updateJobIsActive` (`:15`).
pub fn is_active(state: &str) -> bool {
    [
        "preflight", "queued", "starting", "running", "validating-payload", "committing",
        "checking-runtime", "recycling-browser", "post-verify-pending", "rollback-requested",
    ]
    .contains(&state)
}

/// `updateStateClass` (`:9-14`).
pub fn update_state_class(state: &str) -> &'static str {
    match state {
        "success" => "ok",
        "rolledback" | "failed" => "bad",
        _ if is_active(state) => "warn",
        _ => "unknown",
    }
}

/// `updateCatalogPresentation` (`:61-70`) → `(label, state)`.
pub fn catalog_label(av: &Availability) -> (String, &'static str) {
    if av.update_available {
        const W: &str = "warn";
        return (if av.available_version.is_empty() { "Update available".into() } else { av.available_version.clone() }, W);
    }
    match av.status.as_str() {
        "current" if av.ok => ("Up to date".into(), "ok"),
        "installed-newer" => ("Installed version is newer".into(), "quiet"),
        "recovery" => ("Installed version needs repair".into(), "warn"),
        "unconfigured" => ("Not configured".into(), "unknown"),
        "unreachable" | "forbidden" => (if av.label.is_empty() { "Check failed".into() } else { av.label.clone() }, "bad"),
        _ => (if av.label.is_empty() { "Not checked".into() } else { av.label.clone() }, if av.ok { "warn" } else { "unknown" }),
    }
}

/// `updateActionPresentation` (`:71-77`) → `(label, state)`.
pub fn action_label(pre: &Preflight, active: bool) -> (String, &'static str) {
    if active {
        return ("In progress".into(), "warn");
    }
    if pre.can_start {
        return ("Ready".into(), "ok");
    }
    match pre.label.as_str() {
        "No downgrade" => ("No downgrade".into(), "quiet"),
        "No update needed" => ("No update needed".into(), "ok"),
        "Update blocked" => ("Update setup needed".into(), "warn"),
        other if other.is_empty() => ("Update setup needed".into(), "warn"),
        other => (other.to_string(), "warn"),
    }
}

/// One lazy card's read: `(path, parse)` pairs are the JS's own GETs.
pub fn load_update(auth: &mut AuthClient, fresh: bool, now_ms: i64) -> Result<UpdateModel, AuthError> {
    let path = if fresh { format!("/api/update/status?fresh=1&_={now_ms}") } else { "/api/update/status".to_string() };
    auth.get_json_auth(&path).map(|v| UpdateModel::from_value(&v))
}

impl SysUpdate {
    pub fn from_value(v: &Value) -> SysUpdate {
        SysUpdate {
        running: b(v, "running"),
        state: s(v, "state"),
        label: s(v, "label"),
        detail: s(v, "detail"),
        ready: b(v, "ready"),
        script_present: b(v, "scriptPresent"),
        sudo_present: b(v, "sudoPresent"),
        apt_get_present: b(v, "aptGetPresent"),
        reboot_recommended: b(v, "rebootRecommended"),
        log_exists: b(v, "logExists"),
        log_size: n(v, "logSize").unwrap_or(0),
        last: n(v, "completedAt").or_else(|| n(v, "updatedAt")).or_else(|| n(v, "logMtime")).unwrap_or(0),
        problems: list(v, "problems").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        hint: s(v, "hint"),
        }
    }
}

pub fn load_sysupdate(auth: &mut AuthClient) -> Result<SysUpdate, AuthError> {
    auth.get_json_auth("/api/system-update/status").map(|v| SysUpdate::from_value(&v))
}

impl Terminal {
    pub fn from_value(v: &Value) -> Terminal {
        Terminal {
        enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(true),
        ready: b(v, "ready"),
        shortcut_ready: b(v, "shortcutReady"),
        xbindkeys: b(v, "xbindkeys"),
        xterm: b(v, "xterm"),
        display_available: b(v, "displayAvailable"),
        browser_running: b(v, "browserRunning"),
        pin_enabled: b(v, "pinEnabled"),
        state: s(v, "state"),
        label: s(v, "label"),
        problems: list(v, "problems").iter().filter_map(|x| x.as_str().map(str::to_string)).collect(),
        hint: s(v, "hint"),
        repair_hint: s(v, "repairHint"),
        }
    }
}

pub fn load_terminal(auth: &mut AuthClient) -> Result<Terminal, AuthError> {
    auth.get_json_auth("/api/terminal/status").map(|v| Terminal::from_value(&v))
}

pub fn load_history(auth: &mut AuthClient) -> Result<Vec<Action>, AuthError> {
    auth.get_json_auth("/api/action-history").map(|v| history_from(&v))
}

/// `(data.entries||[])` parsed — also the test seam for a captured payload.
pub fn history_from(v: &Value) -> Vec<Action> {
    {
        list(v, "entries")
            .iter()
            .map(|x| Action {
                label: s(x, "label"),
                kind: s(x, "kind"),
                detail: s(x, "detail"),
                state: s(x, "state"),
                at: n(x, "at"),
            })
            .collect()
    }
}

/// `GET /api/logs?name=system-update` / `GET /api/update/log` — the console text, capped.
///
/// RAM bound: 1.5.26 paints whatever the server returns; a kiosk that keeps an unbounded string per
/// open console leaks on a long apt log. Both consoles therefore keep at most [`LOG_CAP`] bytes
/// (the TAIL, which is what an operator reads) and the painter draws only the first
/// [`LOG_PAINT_MAX`] lines inside the `min(34vh,320px)` scroll box.
pub const LOG_CAP: usize = 64 * 1024;
pub const LOG_PAINT_MAX: usize = 22;

/// One console read: the route, then the `log` string the JS falls back to.
pub fn load_log(auth: &mut AuthClient, path: &str, empty: &str) -> Result<String, AuthError> {
    auth.get_json_auth(path).map(|v| {
        let text = s(&v, "log");
        let text = if text.is_empty() { empty.to_string() } else { text };
        if text.len() <= LOG_CAP {
            return text;
        }
        let cut = tail_from(&text, LOG_CAP);
        format!("\u{2026}[{} bytes trimmed]\n{}", cut, &text[cut..])
    })
}

/// Where to start so at most `cap` bytes remain, never inside a character.
pub fn tail_from(text: &str, cap: usize) -> usize {
    let mut at = text.len().saturating_sub(cap);
    while !text.is_char_boundary(at) {
        at += 1;
    }
    at
}
