//! Gate T6 — the "importer survival assertion" (plan §6 row C4, audit §1/§2).
//!
//! One synthetic frozen web profile (`fixtures/lsdb/syn_import.localstorage`, values newer than
//! the main file, live only in the un-checkpointed `-wal`) is imported into a scratch state dir:
//!
//! * the three migratable keys land byte-for-byte in the rotator's native documents;
//! * a second run is a no-op (marker respected) — no file, not even an mtime, changes;
//! * a "reboot" (fresh `Rotator::with_dir` on the same dir) sees exactly what a rotator built
//!   from the expected documents sees;
//! * a "simulated update" (the state dir copied to a new dir, a new `Rotator`) reads identical
//!   bytes and produces an identical rotation document;
//! * a pre-existing newer native file wins over the browser copy;
//! * a malformed browser value skips only its own key;
//! * the source directory is untouched (listing + mtimes).
//!
//! Everything here is synthetic; the device's data is never read.
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dashgo_kiosk::kiosk::import::{
    import_from, Status, K_PREFS, K_ROTATION, K_WEATHER, MARKER_FILE, WEATHER_FILE,
};
use dashgo_kiosk::kiosk::rotator::{Rotator, PREFS_FILE, ROTATION_FILE};

/// Mirrors `tools/make_lsdb_fixture.py`'s `ROT_IMPORT` — the WAL-resident document.
const ROT: &str = concat!(
    "{\"recent\":[",
    "{\"key\":\"compliment:morning\",\"category\":\"compliment\",\"kind\":\"compliment\",\"ts\":1767225600000},",
    "{\"key\":\"weather:heat\",\"category\":\"weather\",\"kind\":\"temp\",\"ts\":1767230000000},",
    "{\"key\":\"scheduled:trash\",\"category\":\"scheduled\",\"kind\":\"scheduled\",\"ts\":1767233600000}",
    "]}"
);
/// The main-file (stale) rotation document — the importer must NOT produce this.
const ROT_OLD: &str = "{\"recent\":[]}";
const PREFS: &str = "{\"less\":{\"compliment\":0.4225,\"weather\":0.25}}";
const WX: &str = "[\"open-meteo\",\"openweathermap\"]";
/// The bad fixture's only valid key, in the rotator's canonical prefs shape.
const PREFS_BAD: &str = "{\"less\":{\"chore\":0.25}}";
const MARKER_OK: &str = concat!(
    "{\"import\":1,\"status\":\"imported\",\"migrated\":[",
    "\"dashboard:messageRotation:v1\",\"dashboard:messageCategoryPrefs:v1\",",
    "\"dashGo.weatherDisabledSources\"]}"
);

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/lsdb").join(name)
}

fn scratch(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("storage_import_{name}"));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("scratch dir");
    p
}

/// `(file name, len, mtime)` for every entry of `dir`, sorted — the "untouched" fingerprint.
fn fingerprint(dir: &Path) -> Vec<(String, u64, SystemTime)> {
    let mut v: Vec<(String, u64, SystemTime)> = fs::read_dir(dir)
        .expect("list dir")
        .map(|e| {
            let e = e.expect("dir entry");
            let md = e.metadata().expect("entry metadata");
            (
                e.file_name().to_string_lossy().into_owned(),
                md.len(),
                md.modified().expect("mtime"),
            )
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn names(dir: &Path) -> Vec<String> {
    fingerprint(dir).into_iter().map(|(n, _, _)| n).collect()
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"))
}

#[test]
fn imports_the_three_keys_byte_for_byte_and_discards_the_rest() {
    let dir = scratch("basic");
    let out = import_from(&fixture("syn_import.localstorage"), &dir);
    assert_eq!(out.status, Status::Imported);
    assert_eq!(out.migrated, vec![K_ROTATION, K_PREFS, K_WEATHER]);
    assert!(out.skipped.is_empty(), "nothing should be skipped: {:?}", out.skipped);

    assert_eq!(read(&dir, ROTATION_FILE), ROT, "rotation document bytes");
    assert_eq!(read(&dir, PREFS_FILE), PREFS, "prefs document bytes");
    assert_eq!(read(&dir, WEATHER_FILE), WX, "weather-disabled document bytes");
    assert_ne!(read(&dir, ROTATION_FILE), ROT_OLD, "main-file (stale) values must lose");
    assert_eq!(read(&dir, MARKER_FILE), MARKER_OK, "marker: version + migrated keys, no values");

    // The discard list left nothing behind: three documents + the marker, nothing else.
    assert_eq!(
        names(&dir),
        vec![
            MARKER_FILE.to_string(),
            PREFS_FILE.to_string(),
            ROTATION_FILE.to_string(),
            WEATHER_FILE.to_string(),
        ]
    );
    for (n, _, _) in fingerprint(&dir) {
        let body = fs::read(dir.join(&n)).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&body).contains("lastEvents"),
            "{n} must not carry the discarded events cache"
        );
    }
}

#[test]
fn second_run_is_a_no_op_even_to_mtimes() {
    let dir = scratch("idempotent");
    assert_eq!(import_from(&fixture("syn_import.localstorage"), &dir).status, Status::Imported);
    let before = fingerprint(&dir);
    std::thread::sleep(std::time::Duration::from_millis(20));
    let again = import_from(&fixture("syn_import.localstorage"), &dir);
    assert_eq!(again.status, Status::AlreadyImported, "marker must short-circuit the read");
    assert!(again.migrated.is_empty());
    assert_eq!(fingerprint(&dir), before, "marker respected: no write, no mtime change");
}

fn expected_docs_dir(tag: &str) -> PathBuf {
    let d = scratch(tag);
    fs::write(d.join(ROTATION_FILE), ROT).expect("write expected rotation");
    fs::write(d.join(PREFS_FILE), PREFS).expect("write expected prefs");
    d
}

/// (a) "reboot": a fresh `Rotator::with_dir` on the imported dir sees the same picker memory as
/// one built from the expected documents — same seed, same state, same picks.
#[test]
fn reboot_sees_what_the_expected_documents_say() {
    let dir = scratch("reboot");
    import_from(&fixture("syn_import.localstorage"), &dir);
    let exp = expected_docs_dir("reboot_expected");
    let epoch = 1_767_300_000_000i64;
    let rebooted = Rotator::with_dir(epoch, dir);
    let expected = Rotator::with_dir(epoch, exp);
    assert_eq!(rebooted.state().to_rotation_json(), expected.state().to_rotation_json());
    assert_eq!(rebooted.state().to_prefs_json(), expected.state().to_prefs_json());
    assert_eq!(rebooted.state().recent(), expected.state().recent());
    assert_eq!(rebooted.state().less(), expected.state().less());
    assert_eq!(rebooted.state().recent().len(), 3, "all three history entries survived");
    assert_eq!(rebooted.state().less_for("weather"), Some(0.25));
    assert_eq!(rebooted.state().less_for("compliment"), Some(0.4225));
}

/// (b) "simulated update": copy the whole state dir to a new dir (new binary, same state) — the
/// documents and the rotation JSON it loads must be identical to the original run.
#[test]
fn simulated_update_reads_identical_bytes_and_rotation() {
    let dir = scratch("update_a");
    import_from(&fixture("syn_import.localstorage"), &dir);
    let dir2 = scratch("update_b");
    for (n, _, _) in fingerprint(&dir) {
        fs::copy(dir.join(&n), dir2.join(&n)).expect("copy state file");
    }
    let sizes = |d: &Path| -> Vec<(String, u64)> {
        fingerprint(d).into_iter().map(|(n, l, _)| (n, l)).collect()
    };
    assert_eq!(sizes(&dir), sizes(&dir2), "same files, same sizes");
    for (n, _, _) in fingerprint(&dir) {
        assert_eq!(fs::read(dir.join(&n)).unwrap(), fs::read(dir2.join(&n)).unwrap(), "{n} bytes");
    }
    let a = Rotator::with_dir(1_767_300_000_000, dir.clone());
    let b = Rotator::with_dir(1_767_300_000_000, dir2);
    assert_eq!(a.state().to_rotation_json(), b.state().to_rotation_json());
    assert_eq!(a.state().to_prefs_json(), b.state().to_prefs_json());
    assert_eq!(read(&dir, ROTATION_FILE), ROT);
    assert_eq!(a.state().to_rotation_json(), ROT, "loaded state re-serialises to the same doc");
}

#[test]
fn preexisting_newer_native_state_wins() {
    let dir = scratch("native_wins");
    let native = "{\"recent\":[{\"key\":\"native:pick\",\"category\":\"compliment\",\
                  \"kind\":\"compliment\",\"ts\":1790000000000}]}";
    fs::write(dir.join(ROTATION_FILE), native).expect("seed native rotation");
    let out = import_from(&fixture("syn_import.localstorage"), &dir);
    assert_eq!(out.status, Status::Imported);
    assert_eq!(out.migrated, vec![K_PREFS, K_WEATHER], "native file skipped, others imported");
    assert_eq!(out.skipped, vec![K_ROTATION]);
    assert_eq!(read(&dir, ROTATION_FILE), native, "never overwrite newer native state");
    assert_eq!(read(&dir, PREFS_FILE), PREFS);
    assert_eq!(read(&dir, WEATHER_FILE), WX);
    assert_eq!(
        read(&dir, MARKER_FILE),
        "{\"import\":1,\"status\":\"imported\",\"migrated\":[\
         \"dashboard:messageCategoryPrefs:v1\",\"dashGo.weatherDisabledSources\"]}"
    );
}

#[test]
fn malformed_values_skip_only_their_own_key() {
    let dir = scratch("malformed");
    let out = import_from(&fixture("syn_import_bad.localstorage"), &dir);
    assert_eq!(out.status, Status::Imported, "malformed payload is not a fatal boot");
    assert_eq!(out.migrated, vec![K_PREFS]);
    assert_eq!(out.skipped, vec![K_ROTATION, K_WEATHER]);
    assert!(!dir.join(ROTATION_FILE).exists(), "broken JSON must not produce a document");
    assert!(!dir.join(WEATHER_FILE).exists(), "wrong-shape array must not produce a document");
    assert_eq!(read(&dir, PREFS_FILE), PREFS_BAD);
    assert_eq!(
        read(&dir, MARKER_FILE),
        "{\"import\":1,\"status\":\"imported\",\"migrated\":[\"dashboard:messageCategoryPrefs:v1\"]}"
    );
}

#[test]
fn missing_source_writes_a_no_source_marker_only() {
    let dir = scratch("no_source");
    let out = import_from(&dir.join("absent.localstorage"), &dir);
    assert_eq!(out.status, Status::NoSource);
    assert!(out.migrated.is_empty());
    assert_eq!(names(&dir), vec![MARKER_FILE.to_string()]);
    assert_eq!(
        read(&dir, MARKER_FILE),
        "{\"import\":1,\"status\":\"no-source\",\"migrated\":[]}"
    );
}

#[test]
fn an_unreadable_source_leaves_no_marker_so_the_next_boot_retries() {
    let dir = scratch("read_error");
    let src = dir.join("src");
    fs::create_dir_all(&src).unwrap();
    let bad = src.join("bad.localstorage");
    fs::write(&bad, b"not a sqlite database at all").unwrap();
    let state = dir.join("state");
    fs::create_dir_all(&state).unwrap();
    let out = import_from(&bad, &state);
    assert_eq!(out.status, Status::ReadError);
    assert!(names(&state).is_empty(), "no marker, no files: {:?}", names(&state));
    // The retry really happens: the store becomes readable, the next boot imports it.
    let good = fixture("syn_import.localstorage");
    let out = import_from(&good, &state);
    assert_eq!(out.status, Status::Imported, "the retried boot imports");
}

#[test]
fn source_profile_is_untouched() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/lsdb");
    let mut before: Vec<(String, u64, SystemTime)> = fingerprint(&src_dir)
        .into_iter()
        .filter(|(n, _, _)| n.starts_with("syn_import."))
        .collect();
    before.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(before.len(), 3, "the WAL trio must be present");
    let dir = scratch("source_untouched");
    import_from(&fixture("syn_import.localstorage"), &dir);
    let mut after: Vec<(String, u64, SystemTime)> = fingerprint(&src_dir)
        .into_iter()
        .filter(|(n, _, _)| n.starts_with("syn_import."))
        .collect();
    after.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(after, before, "source listing and mtimes must not change");
}


// ---- 2.0.0 R1: the importer's diagnostics and its bounded retry --------------

use dashgo_kiosk::kiosk::import::{device_lsdb_at, import_with_diag, MAX_ATTEMPTS, STATUS_FILE};

/// The status document as `(status, attempts)`.
fn status_of(diag: &Path) -> (String, u64) {
    let text = fs::read_to_string(diag.join(STATUS_FILE)).expect("status document");
    let v: serde_json::Value = serde_json::from_str(&text).expect("status json");
    (
        v.get("status").and_then(|x| x.as_str()).unwrap_or_default().to_string(),
        v.get("attempts").and_then(|x| x.as_u64()).unwrap_or(0),
    )
}

/// The boot path resolves the frozen store from `$HOME` (no absolute home in the binary).
#[test]
fn device_store_path_comes_from_the_home_directory() {
    let home = Path::new("/tmp/example-home");
    assert_eq!(
        device_lsdb_at(home),
        home.join(".surf/cache/localstorage/http_127.0.0.1_8090.localstorage")
    );
}

/// A readable store records a `status=imported` document beside the marker and leaves the kiosk
/// state dir with exactly the four documents it already had.
#[test]
fn a_successful_import_records_its_status() {
    let dir = scratch("diag_ok");
    let diag = scratch("diag_ok_state");
    let out = import_with_diag(&fixture("syn_import.localstorage"), &dir, Some(&diag));
    assert_eq!(out.status, Status::Imported);
    assert_eq!(status_of(&diag).0, "imported");
    let text = fs::read_to_string(diag.join(STATUS_FILE)).unwrap();
    assert!(text.contains("\"dashboard:messageRotation:v1\""), "migrated keys recorded: {text}");
    assert_eq!(
        names(&dir),
        vec![
            MARKER_FILE.to_string(),
            PREFS_FILE.to_string(),
            ROTATION_FILE.to_string(),
            WEATHER_FILE.to_string(),
        ],
        "the diagnostic document must not land in the kiosk state dir"
    );
}

/// A missing store records `no-source` in both places and never reads anything.
#[test]
fn a_missing_store_records_no_source() {
    let dir = scratch("diag_none");
    let diag = scratch("diag_none_state");
    let out = import_with_diag(&dir.join("absent.localstorage"), &dir, Some(&diag));
    assert_eq!(out.status, Status::NoSource);
    assert_eq!(status_of(&diag).0, "no-source");
}

/// An unreadable store is counted per boot, the 1.5.x store is left untouched, the kiosk state dir
/// stays empty for the first attempts, and the attempt cap finally writes a `failed` marker so an
/// 11 MB corrupt store is not re-copied forever.
#[test]
fn failed_reads_are_bounded_and_end_in_a_failed_marker() {
    let base = scratch("diag_bounded");
    let src = base.join("bad.localstorage");
    fs::write(&src, b"not a sqlite database at all").unwrap();
    let state = base.join("state");
    let diag = base.join("diag");
    fs::create_dir_all(&state).unwrap();
    let before = fingerprint(&base);
    for attempt in 1..MAX_ATTEMPTS {
        let out = import_with_diag(&src, &state, Some(&diag));
        assert_eq!(out.status, Status::ReadError, "attempt {attempt} must stay retryable");
        assert_eq!(status_of(&diag), ("read-error".to_string(), u64::from(attempt)));
        assert!(names(&state).is_empty(), "no marker before the cap: {:?}", names(&state));
    }
    let out = import_with_diag(&src, &state, Some(&diag));
    assert_eq!(out.status, Status::Failed, "the cap must stop the retry");
    assert_eq!(status_of(&diag), ("failed".to_string(), u64::from(MAX_ATTEMPTS)));
    assert_eq!(
        read(&state, MARKER_FILE),
        "{\"import\":1,\"status\":\"failed\",\"migrated\":[]}"
    );
    // The capped boot is final: the next boot does not read the store again.
    let again = import_with_diag(&src, &state, Some(&diag));
    assert_eq!(again.status, Status::AlreadyImported);
    // The 1.5.x store and its siblings are exactly as they were.
    let after: Vec<(String, u64, SystemTime)> =
        fingerprint(&base).into_iter().filter(|(n, _, _)| n.starts_with("bad.")).collect();
    let mut before_bad: Vec<(String, u64, SystemTime)> =
        before.into_iter().filter(|(n, _, _)| n.starts_with("bad.")).collect();
    before_bad.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(after, before_bad, "the source store must never be modified");
}

/// A store that changes between boots (the web runtime wrote again) resets the count instead of
/// being abandoned early.
#[test]
fn a_changed_store_resets_the_attempt_count() {
    let base = scratch("diag_reset");
    let src = base.join("bad.localstorage");
    fs::write(&src, b"still not sqlite").unwrap();
    let state = base.join("state");
    let diag = base.join("diag");
    fs::create_dir_all(&state).unwrap();
    for _ in 0..(MAX_ATTEMPTS - 1) {
        assert_eq!(import_with_diag(&src, &state, Some(&diag)).status, Status::ReadError);
    }
    assert_eq!(status_of(&diag).1, u64::from(MAX_ATTEMPTS - 1));
    fs::write(&src, b"still not sqlite, but longer now").unwrap();
    let out = import_with_diag(&src, &state, Some(&diag));
    assert_eq!(out.status, Status::ReadError, "a rewritten store is a new attempt series");
    assert_eq!(status_of(&diag).1, 1);
    assert!(names(&state).is_empty());
}
