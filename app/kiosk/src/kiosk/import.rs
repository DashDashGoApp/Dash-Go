//! T6-C4 — the one-shot localStorage importer (plan §6 row C4, audit §1 keys #2/#3/#4).
//!
//! The frozen web kiosk kept its message rotation, its per-category "show fewer" weights and
//! its weather-source display filter in WebKitGTK's localStorage. Nothing server-side holds an
//! equivalent (audit §1: no `/api/messages*` route exists; `weatherProviders` is the *fetch*
//! list, not the display filter), so the first native boot after the flip reads the frozen
//! profile once and writes the native copies.
//!
//! # What is migrated (and what is not)
//! * `dashboard:messageRotation:v1` → `ROTATION_FILE` (`rotator.rs:37`), in the rotator's own
//!   native shape (`RotationState::to_rotation_json`, `messages-core.js:143-147,202-207`).
//! * `dashboard:messageCategoryPrefs:v1` → `PREFS_FILE` (`rotator.rs:39`)
//!   (`RotationState::to_prefs_json`, `messages-core.js:148-152,195-201`).
//! * `dashGo.weatherDisabledSources` → [`WEATHER_FILE`] — a validated, sorted, lowercased JSON
//!   array of provider ids (`weather-sources.js:41-50`). Absent on the shipped device; if it is
//!   absent here too, only the file's absence is recorded.
//! * **Discarded:** `dashboard:lastEvents` (a stale shadow of the server's `events.cache.json`,
//!   `event-cache.js:167-183`), `dashboard:messageLongPressDebug`, `dashboard:messageTapDebug`
//!   (never written by shipped code), and `dashboardControlToken` (sessionStorage, per-tab).
//!
//! # The read rule (audit §2)
//! The live values sit in an un-checkpointed 11 MB `-wal`. The importer therefore copies the
//! whole trio — `.localstorage`, `-wal`, `-shm` — into a private temp directory, reads the
//! **copy** with `data::lsdb::read_item_table` (which applies the copy's `-wal`), and removes
//! the copy. It never opens the live file in any mode (`immutable=1` would read stale pages),
//! and it writes nothing outside the kiosk state dir and that temp dir.
//!
//! # Survival rules (the Gate T6 "importer survival assertion")
//! * A [`MARKER_FILE`] in the state dir records the import version plus the names of the keys
//!   migrated (never values). Its presence makes every later boot a no-op — no re-read, no
//!   write, so mtimes stay put.
//! * Per key, **native wins**: if the native file already exists it is left untouched
//!   (`skipped`). A newer native state can therefore never be clobbered, even if the marker is
//!   lost.
//! * A malformed browser value skips that key with one log line; it never crashes the boot and
//!   still writes the marker.
//! * A missing source database writes a `no-source` marker and returns.
//! * A **read failure never blocks the boot and never burns the one-shot import**: the 1.5.x store
//!   is left untouched, the attempt is counted in the *diagnostic* status file (see below) and the
//!   next boot retries. After [`MAX_ATTEMPTS`] failed reads of the SAME store (same size + mtime
//!   fingerprint) the importer stops copying an 11 MB store forever: it writes a `failed` marker
//!   and reports it. A store that changes (the web runtime wrote again) resets the count.
//!
//! # The diagnostic status file (2.0.0 R1)
//! `$XDG_STATE_HOME/dash-go/kiosk-import-status.json` (`~/.local/state/dash-go` otherwise) — the
//! same directory kiosk.sh uses for its remove sentinel, deliberately NOT the kiosk cache state
//! dir, so the importer's own documents stay the only files a test or a reader sees beside the
//! marker. It carries `{import,status,reason,attempts,source,sourceSize,sourceMtime,migrated,
//! skipped,updated}` and is rewritten on every boot; Doctor and Dashboard Control read it instead
//! of asking the user to grep a session log.
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::data::lsdb::read_item_table;
use crate::messages::RotationState;

use super::import_diag::{bump_attempts, record};
use super::rotator::{state_dir, PREFS_FILE, ROTATION_FILE};

// Where the 1.5.x store and the diagnostic status file live (see `import_diag`), re-exported so
// the boot path, Doctor and the tests name one module.
pub use super::import_diag::{
    device_lsdb, device_lsdb_at, diag_dir, LSDB_NAME, MAX_ATTEMPTS, STATUS_FILE,
};

/// The one-shot marker. JSON: import version + the migrated key names, no values.
pub const MARKER_FILE: &str = ".t6-imported";
/// The native form of `dashGo.weatherDisabledSources`.
pub const WEATHER_FILE: &str = "weather-disabled-sources.json";
/// The marker's schema version (`"import":1`).
pub const IMPORT_VERSION: u32 = 1;

/// `MESSAGE_ROTATION_STORE` (`messages-core.js:131`).
pub const K_ROTATION: &str = "dashboard:messageRotation:v1";
/// `MESSAGE_CATEGORY_PREF_STORE` (`messages-core.js:132`).
pub const K_PREFS: &str = "dashboard:messageCategoryPrefs:v1";
/// `WEATHER_DISABLED_STORE` (`weather-sources.js:39`).
pub const K_WEATHER: &str = "dashGo.weatherDisabledSources";

/// How one boot's import attempt ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The marker existed: nothing was read or written.
    AlreadyImported,
    /// No source database on this host.
    NoSource,
    /// The source existed but could not be read (typed error, never a panic).
    ReadError,
    /// The source was read and per-key migration ran.
    Imported,
    /// [`MAX_ATTEMPTS`] failed reads of the same store: the marker is written `failed` and no
    /// further attempt is made. The 1.5.x store is untouched.
    Failed,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AlreadyImported => "already-imported",
            Self::NoSource => "no-source",
            Self::ReadError => "read-error",
            Self::Imported => "imported",
            Self::Failed => "failed",
        }
    }
}

/// The run's evidence: what happened, which keys landed, which were left alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: Status,
    /// Keys written to the state dir, in a fixed order (rotation, prefs, weather).
    pub migrated: Vec<&'static str>,
    /// Keys skipped: native file present, key absent, or value malformed.
    pub skipped: Vec<&'static str>,
}

/// The boot call: default device path + the rotator's state dir + the diagnostic status file.
/// Never fatal.
pub fn import_at_boot() -> Outcome {
    let dir = state_dir();
    let diag = diag_dir();
    let diag_ref = diag.as_deref();
    match device_lsdb() {
        Some(src) => import_with_diag(&src, &dir, diag_ref),
        None => {
            let out = Outcome { status: Status::NoSource, migrated: Vec::new(), skipped: Vec::new() };
            record(&diag_ref, &out, "no HOME in the kiosk environment", 0, None);
            eprintln!("T6 import: no HOME; no browser store to read");
            out
        }
    }
}

/// One-shot import from `localstorage` (the `.localstorage` path; its `-wal`/`-shm` siblings
/// are picked up automatically) into `dir`. Idempotent: a second call is a no-op. No diagnostic
/// status file and no attempt cap (the in-memory/test form).
pub fn import_from(localstorage: &Path, dir: &Path) -> Outcome {
    import_with_diag(localstorage, dir, None)
}

/// [`import_from`] plus the diagnostic status file and the bounded retry it enables.
pub fn import_with_diag(localstorage: &Path, dir: &Path, diag: Option<&Path>) -> Outcome {
    let marker = dir.join(MARKER_FILE);
    if marker.exists() {
        let out = Outcome { status: Status::AlreadyImported, migrated: Vec::new(), skipped: Vec::new() };
        record(&diag, &out, "", 0, Some(localstorage));
        return out;
    }
    if !localstorage.is_file() {
        let out = Outcome { status: Status::NoSource, migrated: Vec::new(), skipped: Vec::new() };
        write_marker(&marker, &out);
        record(&diag, &out, "no browser store on this device", 0, Some(localstorage));
        eprintln!("T6 import: no browser store at {} (marker no-source)", localstorage.display());
        return out;
    }
    let rows = match copy_and_read(localstorage) {
        Ok(rows) => rows,
        Err(e) => {
            // A read error (permissions, a mid-write race, a damaged store) must not burn the
            // one-shot import — the next boot retries — and must never block the boot. The attempt
            // is counted per SOURCE FINGERPRINT: an unchanged store that keeps failing reaches
            // MAX_ATTEMPTS and then gets a `failed` marker, so an 11 MB corrupt store is not
            // re-copied on every boot forever. A store the web runtime rewrote resets the count.
            let attempts = bump_attempts(diag, localstorage);
            let skipped = vec![K_ROTATION, K_PREFS, K_WEATHER];
            if attempts >= MAX_ATTEMPTS {
                let out = Outcome { status: Status::Failed, migrated: Vec::new(), skipped };
                write_marker(&marker, &out);
                record(&diag, &out, &format!("{e} ({attempts} attempts)"), attempts, Some(localstorage));
                eprintln!(
                    "T6 import: {attempts} failed reads of {}; giving up (marker failed). The 1.5.x store is untouched.",
                    localstorage.display()
                );
                return out;
            }
            let out = Outcome { status: Status::ReadError, migrated: Vec::new(), skipped };
            record(&diag, &out, &e, attempts, Some(localstorage));
            eprintln!(
                "T6 import: cannot read {}: {e} (attempt {attempts}/{MAX_ATTEMPTS}; no marker; retried next boot)",
                localstorage.display()
            );
            return out;
        }
    };
    let mut out = Outcome { status: Status::Imported, migrated: Vec::new(), skipped: Vec::new() };
    // Rotation: the browser document is normalised through the same function the rotator
    // loads with, so the bytes written are the rotator's native canonical form.
    match rows.get(K_ROTATION) {
        None => out.skipped.push(K_ROTATION),
        Some(raw) => match serde_json::from_str::<Value>(raw) {
            Ok(v) if v.is_object() => {
                let doc = RotationState::load(&v, &Value::Null).to_rotation_json();
                put(&mut out, K_ROTATION, &dir.join(ROTATION_FILE), doc.as_bytes());
            }
            _ => {
                eprintln!("T6 import: {K_ROTATION} is malformed JSON; skipped");
                out.skipped.push(K_ROTATION);
            }
        },
    }
    match rows.get(K_PREFS) {
        None => out.skipped.push(K_PREFS),
        Some(raw) => match serde_json::from_str::<Value>(raw) {
            Ok(v) if v.is_object() => {
                let doc = RotationState::load(&Value::Null, &v).to_prefs_json();
                put(&mut out, K_PREFS, &dir.join(PREFS_FILE), doc.as_bytes());
            }
            _ => {
                eprintln!("T6 import: {K_PREFS} is malformed JSON; skipped");
                out.skipped.push(K_PREFS);
            }
        },
    }
    match rows.get(K_WEATHER) {
        None => out.skipped.push(K_WEATHER),
        Some(raw) => match serde_json::from_str::<Value>(raw).ok().as_ref().and_then(weather_doc) {
            Some(doc) => put(&mut out, K_WEATHER, &dir.join(WEATHER_FILE), doc.as_bytes()),
            None => {
                eprintln!("T6 import: {K_WEATHER} is not a JSON array of strings; skipped");
                out.skipped.push(K_WEATHER);
            }
        },
    }
    write_marker(&marker, &out);
    record(&diag, &out, "", 0, Some(localstorage));
    eprintln!(
        "T6 import: {} migrated={:?} skipped={:?}",
        out.status.as_str(),
        out.migrated,
        out.skipped
    );
    out
}

/// Write one key's document unless the native file already exists (native wins).
fn put(out: &mut Outcome, key: &'static str, path: &Path, bytes: &[u8]) {
    if path.exists() {
        out.skipped.push(key);
        return;
    }
    match write_atomic(path, bytes) {
        Ok(()) => out.migrated.push(key),
        Err(e) => {
            eprintln!("T6 import: cannot write {}: {e}; skipped", path.display());
            out.skipped.push(key);
        }
    }
}

/// `weather-sources.js:41-50`: keep strings, trim, lowercase, drop empties, dedupe, sort; a
/// non-array or any non-string element is a malformed value, not a silent partial import.
fn weather_doc(v: &Value) -> Option<String> {
    let arr = v.as_array()?;
    let mut ids: Vec<String> = Vec::new();
    for x in arr {
        let t = x.as_str()?.trim().to_lowercase();
        if !t.is_empty() && !ids.contains(&t) {
            ids.push(t);
        }
    }
    ids.sort();
    serde_json::to_string(&ids).ok()
}

/// Copy `.localstorage` + `-wal` + `-shm` into a private temp dir and read the copy.
fn copy_and_read(localstorage: &Path) -> Result<std::collections::BTreeMap<String, String>, String> {
    let tmp = CopyDir::new()?;
    let name = localstorage
        .file_name()
        .ok_or_else(|| "source path has no file name".to_string())?;
    let copy = tmp.0.join(name);
    std::fs::copy(localstorage, &copy).map_err(|e| format!("copy main db: {e}"))?;
    // Siblings are optional (a checkpointed profile has neither); a present one is copied
    // verbatim so the reader sees exactly the live page set.
    for suffix in ["-wal", "-shm"] {
        let src = sibling(localstorage, suffix);
        if src.is_file() {
            std::fs::copy(&src, sibling(&copy, suffix))
                .map_err(|e| format!("copy {suffix}: {e}"))?;
        }
    }
    read_item_table(&copy).map_err(|e| e.to_string())
}

fn sibling(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(suffix);
    PathBuf::from(s)
}

/// A private scratch directory, removed on drop (including on an early return).
struct CopyDir(PathBuf);

impl CopyDir {
    fn new() -> Result<CopyDir, String> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir()
            .join(format!("dashgo-t6-import-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&p).map_err(|e| format!("temp copy dir: {e}"))?;
        Ok(CopyDir(p))
    }
}

impl Drop for CopyDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The marker document: version + migrated key names + status. No values, deterministic bytes.
fn write_marker(marker: &Path, out: &Outcome) {
    let mut keys = String::new();
    for (i, k) in out.migrated.iter().enumerate() {
        if i > 0 {
            keys.push(',');
        }
        keys.push_str(&serde_json::to_string(k).unwrap_or_default());
    }
    let doc = format!(
        "{{\"import\":{IMPORT_VERSION},\"status\":\"{}\",\"migrated\":[{}]}}",
        out.status.as_str(),
        keys
    );
    if let Err(e) = write_atomic(marker, doc.as_bytes()) {
        eprintln!("T6 import: cannot write marker {}: {e}", marker.display());
    }
}

/// temp file + rename (the rotator's `write_atomic` shape: a reader never sees half a doc).
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}
