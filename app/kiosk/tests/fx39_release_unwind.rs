//! FX39 item 2 — panic containment must be ARMED in the binary the device runs.
//!
//! `kiosk/panic_guard.rs` (FX28) contains a frame-loop panic with `std::panic::catch_unwind`. That
//! is only possible when the code is built to UNWIND, but `[profile.release]` asked for
//! `panic = "abort"`: every guarded step in the shipped binary aborted the process instead, so a
//! single bad frame was a `crash` strike (three in 24 h and the kiosk falls back to the web
//! runtime for good) rather than a logged, contained frame.
//!
//! How the profiles actually line up (`cargo` semantics, rustc 1.100):
//! * `cargo test --release` builds the test harness with the **bench** profile, which INHERITS
//!   `[profile.release]` — but cargo FORCES `panic = "unwind"` for test/bench harnesses, so a test
//!   binary can never witness the release setting by observing itself;
//! * what ships is `cargo build --release` = `[profile.release]` exactly.
//!
//! So this gate asserts the shipped profile at the source (the manifest is the only honest witness
//! a test can hold), and then proves the contract the setting buys: a panic inside a guarded step
//! is CAUGHT, logged, and the guard stays usable — exercised here from a `--release` test build.
use std::path::PathBuf;

use dashgo_kiosk::kiosk::panic_guard::Guarded;

/// The `[profile.release]` table of this crate's manifest, as text (empty when absent).
fn release_table() -> String {
    let manifest = include_str!("../Cargo.toml");
    let mut out = String::new();
    let mut inside = false;
    for line in manifest.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            inside = t == "[profile.release]";
            continue;
        }
        if inside { out.push_str(t); out.push('\n'); }
    }
    out
}

#[test]
fn the_release_profile_unwinds() {
    let table = release_table();
    assert!(!table.is_empty(), "Cargo.toml must keep a [profile.release] table");
    let abort = table.lines().filter(|l| l.replace(' ', "").starts_with("panic=\"abort\"")).count();
    assert_eq!(abort, 0,
        "[profile.release] sets panic = \"abort\", which makes FX28's catch_unwind inert in the \
         shipped binary — a panic then kills the kiosk (a crash strike) instead of costing a frame.\n\
         [profile.release]\n{table}");
    // The harness profile cargo picked for THIS binary (always unwind; stated, not assumed).
    println!("FX39-RELEASE test-binary panic strategy: unwind={}", cfg!(panic = "unwind"));
}

#[test]
fn a_guarded_step_contains_a_panic_in_a_release_build() {
    let mut g = Guarded::new();
    let v = g.step("frame", 1_000, || -> u8 { panic!("FX39 injected frame panic") });
    assert!(v.is_none(), "a panicking step yields None, not a process abort");
    assert_eq!(g.total(), 1, "the guard counted the panic: {:?}", g.lines());
    assert!(!g.lost(), "one panic is a bad frame, not a storm");
    let line = g.lines().first().cloned().expect("the panic is logged for the session log");
    assert!(line.contains("PANIC step=frame"), "{line}");
    assert!(line.contains("payload=FX39 injected frame panic"), "{line}");
    assert_eq!(g.step("frame", 1_001, || 7u8), Some(7), "the loop keeps running after it");
}

/// The device target's build has to keep linking: the manifest is what makes that true, so pin the
/// pieces the musl `aarch64` build needs (a `panic` table change plus a dependency edit is the way
/// this file goes wrong). Compiled-in text only — no build is run from a test.
#[test]
fn the_manifest_still_names_the_device_target_linker() {
    let cfg = include_str!("../.cargo/config.toml");
    assert!(cfg.contains("[target.aarch64-unknown-linux-musl]") && cfg.contains("linker = \"rust-lld\""),
        "the Pi Zero 2 W target keeps the lld linker:\n{cfg}");
    let _ = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
}
