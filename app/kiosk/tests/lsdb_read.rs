//! T6-C3 gate: the pure-Rust localStorage (`ItemTable`) reader against the
//! checked-in synthetic fixtures. Covers exact map equality, newline-free
//! UTF-16LE values, surrogate pairs, a ~200 KB value (overflow chain), WAL
//! overlay (a reader that ignores `-wal` must see the stale values), a UTF-8
//! mutant, truncated/garbage input (Err, never panic), and the read-only
//! promise (directory listing + mtimes untouched).
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use dashgo_kiosk::data::lsdb::{LsdbError, read_item_table};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/lsdb").join(name)
}

fn scratch(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("lsdb_{name}"));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("scratch dir");
    p
}

const PREF_V1: &str = "{\"less\":{}}";
const PREF_V2: &str = "{\"less\":{\"weather\":true}}";

fn rotation(extra: Option<(&str, &str, &str)>) -> String {
    let mut entries = vec![
        ("2026-01-02T08:15:00Z", "bundle-alpha", "Good morning \u{e9}\u{fc}\u{f1}"),
        ("2026-01-02T09:00:00Z", "bundle-bravo", "Trash day \u{1f5d1}\u{fe0f}"),
        ("2026-01-03T07:45:00Z", "bundle-charlie", "\u{65e5}\u{672c}\u{8a9e} \u{b7} \u{4f60}\u{597d}"),
    ];
    if let Some(e) = extra {
        entries.push(e);
    }
    let parts: Vec<String> = entries
        .iter()
        .map(|(at, id, text)| format!("{{\"at\":\"{at}\",\"id\":\"{id}\",\"text\":\"{text}\"}}"))
        .collect();
    format!("{{\"entries\":[{}],\"v\":1}}", parts.join(","))
}

/// Mirrors the fixture generator's hand-built ~200 KB events document.
fn last_events(n: usize) -> String {
    let notes = "x".repeat(96);
    let items: Vec<String> = (0..n)
        .map(|i| {
            format!(
                "{{\"id\":\"evt-{i:05}\",\"title\":\"synthetic event title\",\
                 \"start\":\"2026-02-01T09:00:00Z\",\"allDay\":false,\
                 \"calendar\":\"household-synthetic\",\"notes\":\"{notes}\"}}"
            )
        })
        .collect();
    format!("{{\"events\":[{}]}}", items.join(","))
}

fn map(rotation: String, prefs: &str, events: String) -> BTreeMap<String, String> {
    let mut m = BTreeMap::new();
    m.insert("dashboard:messageRotation:v1".to_string(), rotation);
    m.insert("dashboard:messageCategoryPrefs:v1".to_string(), prefs.to_string());
    m.insert("dashboard:lastEvents".to_string(), events);
    m
}

fn ckpt_map() -> BTreeMap<String, String> {
    map(rotation(None), PREF_V1, last_events(520))
}

fn wal_map() -> BTreeMap<String, String> {
    let extra = ("2026-01-04T18:30:00Z", "bundle-delta", "New in WAL \u{1f680}");
    map(rotation(Some(extra)), PREF_V2, last_events(530))
}

#[test]
fn checkpointed_fixture_is_an_exact_map() {
    let got = read_item_table(&fixture("syn_ckpt.localstorage")).expect("read ckpt fixture");
    assert_eq!(got, ckpt_map());
    // The big value crossed the overflow threshold; prove it round-tripped whole.
    assert_eq!(got["dashboard:lastEvents"].len(), last_events(520).len());
    assert!(got["dashboard:lastEvents"].chars().all(|c| c != '\0'));
}

#[test]
fn wal_fixture_returns_the_newer_committed_values() {
    let got = read_item_table(&fixture("syn_wal.localstorage")).expect("read wal fixture");
    assert_eq!(got, wal_map());
    assert_ne!(got, ckpt_map());
}

#[test]
fn mutant_that_ignores_the_wal_sees_stale_values_and_fails() {
    // Same database, but copied WITHOUT its -wal: exactly what an importer that
    // copies only the main file (or opens it immutable) would read.
    let dir = scratch("main_only");
    let copy = dir.join("stale.localstorage");
    fs::copy(fixture("syn_wal.localstorage"), &copy).expect("copy main file");
    let stale = read_item_table(&copy).expect("read main-only copy");
    assert_eq!(stale, ckpt_map(), "main file must still hold the OLD values");
    assert_ne!(stale, wal_map(), "a WAL-ignoring reader must NOT match live state");
}

#[test]
fn utf8_decoding_mutant_produces_different_text() {
    // The pref value is stored UTF-16LE as a BLOB. A UTF-8-reading mutant feeds
    // these exact bytes to str::from_utf8/lossy — never the expected document.
    let want = map(rotation(None), PREF_V1, String::new())["dashboard:messageCategoryPrefs:v1"]
        .clone();
    let utf16: Vec<u8> = want.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let ckpt = fs::read(fixture("syn_ckpt.localstorage")).expect("read fixture bytes");
    assert!(
        ckpt.windows(utf16.len()).any(|w| w == utf16.as_slice()),
        "UTF-16LE value blob must be present verbatim on disk"
    );
    let mutant = String::from_utf8_lossy(&utf16).into_owned();
    assert_ne!(mutant, want, "UTF-8 mutant must not decode to the same text");
    assert!(mutant.contains('\0'));
}

fn try_bad_bytes(bytes: &[u8]) -> Result<BTreeMap<String, String>, LsdbError> {
    let dir = scratch("bad");
    let p = dir.join("bad.localstorage");
    fs::write(&p, bytes).expect("write bad db");
    read_item_table(&p)
}

#[test]
fn truncated_and_garbage_input_is_a_typed_error_not_a_panic() {
    let full = fs::read(fixture("syn_ckpt.localstorage")).expect("fixture bytes");
    for cut in [0usize, 1, 16, 99, 100, 101, 4096, 8192, 8704, 100_000] {
        let r = try_bad_bytes(&full[..cut.min(full.len())]);
        assert!(r.is_err(), "truncation at {cut} must be rejected");
    }
    assert!(matches!(try_bad_bytes(b""), Err(LsdbError::NotSqlite)));
    assert!(matches!(try_bad_bytes(b"not a database at all, sorry"), Err(LsdbError::NotSqlite)));
    let mut bad = full.clone();
    bad[0] = b'X';
    assert!(matches!(try_bad_bytes(&bad), Err(LsdbError::NotSqlite)));
}

fn snapshot(dir: &Path) -> Vec<(String, Option<SystemTime>, u64)> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .expect("read_dir")
        .map(|e| {
            let e = e.expect("dir entry");
            let md = e.metadata().expect("metadata");
            (e.file_name().to_string_lossy().into_owned(), md.modified().ok(), md.len())
        })
        .collect();
    v.sort();
    v
}

#[test]
fn reader_leaves_the_directory_and_mtimes_untouched() {
    let dir = fixture("");
    let before = snapshot(&dir);
    for name in ["syn_ckpt.localstorage", "syn_wal.localstorage"] {
        read_item_table(&dir.join(name)).expect("read fixture");
    }
    let after = snapshot(&dir);
    assert_eq!(before, after, "reader must not create, delete or touch files");
    for name in ["syn_ckpt.localstorage", "syn_wal.localstorage", "syn_wal.localstorage-wal"] {
        assert!(dir.join(name).exists());
    }
}
