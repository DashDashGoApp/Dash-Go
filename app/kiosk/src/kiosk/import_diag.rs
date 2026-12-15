//! Where the 1.5.x store lives and where the importer's diagnostics go (2.0.0 R1).
//!
//! Split out of [`super::import`] so that file stays inside the 400-line source rule. Two
//! responsibilities, both deliberately environment-driven (no baked-in absolute home):
//!
//! * [`device_lsdb`] — the frozen web profile's LSDB under `$HOME`, so a device whose kiosk user is
//!   not the Raspberry Pi OS default still imports its rotation/prefs/weather state.
//! * [`record`] / [`bump_attempts`] — the diagnostic status file in `$XDG_STATE_HOME/dash-go`
//!   (else `$HOME/.local/state/dash-go`), the same directory kiosk.sh uses for its remove
//!   sentinel. It is NOT the kiosk cache state dir: the importer's own documents (marker, rotation,
//!   prefs, weather) must stay the only files a reader or a test sees there.
//!
//! Nothing here is fatal. A missing or read-only diagnostic directory only costs the status file;
//! the marker in the kiosk state dir stays authoritative.
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::import::{Outcome, Status, IMPORT_VERSION};

/// The frozen web profile's LSDB file name for the kiosk origin `http://127.0.0.1:8090`
/// (audit §2).
pub const LSDB_NAME: &str = "http_127.0.0.1_8090.localstorage";
/// How many failed reads of the same store before the importer stops retrying.
pub const MAX_ATTEMPTS: u32 = 5;
/// The diagnostic status file (in [`diag_dir`], never in the kiosk state dir).
pub const STATUS_FILE: &str = "kiosk-import-status.json";

/// `$XDG_STATE_HOME/dash-go`, else `$HOME/.local/state/dash-go`. None when the process has no
/// usable HOME.
pub fn diag_dir() -> Option<PathBuf> {
    if let Some(x) = std::env::var_os("XDG_STATE_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(x).join("dash-go"));
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(home).join(".local").join("state").join("dash-go"))
}

/// The frozen 1.5.x LSDB under `home`, e.g. `<home>/.surf/cache/localstorage/<LSDB_NAME>`.
/// Separate from [`device_lsdb`] so a test can name a home without touching the process env.
pub fn device_lsdb_at(home: &Path) -> PathBuf {
    home.join(".surf").join("cache").join("localstorage").join(LSDB_NAME)
}

/// This process's 1.5.x LSDB, from `$HOME`.
pub fn device_lsdb() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(device_lsdb_at(Path::new(&home)))
}

/// `size-mtime` of the source store: the identity a failed-read count belongs to. A store the web
/// runtime rewrote changes this value, which resets the count.
pub fn source_fingerprint(localstorage: &Path) -> String {
    match std::fs::metadata(localstorage) {
        Ok(m) => {
            let mtime = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            format!("{}-{mtime}", m.len())
        }
        Err(_) => "unknown".to_string(),
    }
}

/// Count one failed read of this exact source store and return the new count. `0` when there is no
/// diagnostic directory (the in-memory form does not count).
pub fn bump_attempts(diag: Option<&Path>, localstorage: &Path) -> u32 {
    let Some(dir) = diag else { return 0 };
    let file = dir.join(STATUS_FILE);
    let print = source_fingerprint(localstorage);
    let mut attempts = 0u32;
    if let Ok(text) = std::fs::read_to_string(&file)
        && let Ok(v) = serde_json::from_str::<Value>(&text) {
            let same = v.get("sourcePrint").and_then(Value::as_str) == Some(print.as_str());
            if same {
                let prior = v.get("attempts").and_then(Value::as_u64).unwrap_or(0);
                attempts = prior.min(u64::from(u32::MAX)) as u32;
            }
        }
    attempts = attempts.saturating_add(1);
    let doc = serde_json::json!({
        "import": IMPORT_VERSION,
        "status": Status::ReadError.as_str(),
        "reason": "read error",
        "attempts": attempts,
        "sourcePrint": print,
        "source": localstorage.display().to_string(),
        "updated": now_secs(),
    });
    write_doc(&file, &doc);
    attempts
}

/// Rewrite the diagnostic status file with one boot's outcome.
pub fn record(
    diag: &Option<&Path>,
    out: &Outcome,
    reason: &str,
    attempts: u32,
    localstorage: Option<&Path>,
) {
    let Some(dir) = diag else { return };
    let doc = serde_json::json!({
        "import": IMPORT_VERSION,
        "status": out.status.as_str(),
        "reason": reason,
        "attempts": attempts,
        "source": localstorage.map(|p| p.display().to_string()).unwrap_or_default(),
        "sourcePrint": localstorage
            .map(source_fingerprint)
            .unwrap_or_else(|| "unknown".to_string()),
        "migrated": out.migrated,
        "skipped": out.skipped,
        "updated": now_secs(),
    });
    write_doc(&dir.join(STATUS_FILE), &doc);
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// temp file + rename (a reader never sees half a doc); best-effort.
fn write_doc(path: &Path, doc: &Value) {
    if let Some(d) = path.parent()
        && let Err(e) = std::fs::create_dir_all(d) {
            eprintln!("T6 import: cannot create {}: {e}", d.display());
            return;
        }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    if let Err(e) = std::fs::write(&tmp, doc.to_string()) {
        eprintln!("T6 import: cannot write {}: {e}", path.display());
        return;
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        eprintln!("T6 import: cannot replace {}: {e}", path.display());
    }
}
