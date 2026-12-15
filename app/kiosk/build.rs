//! Detects the WebKit parity captures under `fixtures/visual/scenes/`.
//!
//! The captures are test-only data (~108 MB) and are not part of the published source. When they
//! are present this sets `cfg(dashgo_scenes)`, which enables the parity tests that compare against
//! them. When they are absent those tests are compiled out, with one warning saying so, and every
//! other test still runs. The captures are produced by the maintainer's WebKit capture tooling,
//! which is not part of the published source. The shipped kiosk never reads them.

fn main() {
    println!("cargo::rustc-check-cfg=cfg(dashgo_scenes)");
    println!("cargo::rerun-if-changed=fixtures/visual/scenes");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual/scenes");
    let present = std::fs::read_dir(&dir)
        .map(|mut it| it.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "json"))))
        .unwrap_or(false);
    if present {
        println!("cargo::rustc-cfg=dashgo_scenes");
    } else {
        println!(
            "cargo::warning=fixtures/visual/scenes/ is not present: the WebKit parity tests that \
             read it are compiled out (the captures are not part of the published source)."
        );
    }
}
