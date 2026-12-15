// Frame oracle — plan §2 look clause (D20), gate T1(a).
//  (1) per-arch stability: each fixture renders byte-identically twice in-process and matches the committed
//      per-arch digest in goldens/<arch>.digests;
//  (2) cross-arch look tolerance: every 64×64 region of this arch's frame is within mean-abs-diff ≤ 2/255
//      of the arm64 reference PNG in goldens/ref-aarch64/.
// Fonts are not in the repo (the installer downloads them): DASHGO_KIOSK_FONTS must point at a directory with
// DMMono-500, LibreFranklin-{400,600,700,800} and DejaVu{Sans,SansMono}[-Bold] — the test fails loudly otherwise.
// DASHGO_KIOSK_BLESS=1 records missing digests/references instead of failing (never in CI).
use std::path::{Path, PathBuf};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::visual::metrics::{Rgba, worst_region_mad};
use sha2::{Digest, Sha256};
use tiny_skia::Pixmap;

const SCENES: [&str; 4] = ["main", "menu", "osk", "day"];
const REGION: u32 = 64;
const TOL: f64 = 2.0;

// DASHGO_KIOSK_ROOT lets a cross-built test binary run on the device (or under qemu) against a copied crate tree.
fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn arch() -> &'static str {
    match std::env::consts::ARCH {
        "arm" if cfg!(target_feature = "v7") => "armv7",
        "arm" => "armv6",
        a => a,
    }
}
fn bless() -> bool { std::env::var("DASHGO_KIOSK_BLESS").as_deref() == Ok("1") }

fn fonts() -> String {
    let d = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    for f in ["DMMono-500.ttf", "LibreFranklin-400.ttf", "DejaVuSans.ttf", "DejaVuSansMono.ttf"] {
        assert!(Path::new(&d).join(f).exists(), "missing font {f} in {d}");
    }
    d
}

fn render(scene: &str, fdir: &str) -> Pixmap {
    let path = root().join("fixtures").join(format!("{scene}.json"));
    let dl: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(dl["sanitized"], true, "{scene}: fixture is not sanitized — never commit raw dumps");
    let mut r = Replay::new(load_faces(fdir));
    r.paint(&Scene::from_json(&dl));
    r.pm
}

fn hex(pm: &Pixmap) -> String {
    Sha256::digest(pm.data()).iter().map(|b| format!("{b:02x}")).collect()
}

fn read_digests(p: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(p).unwrap_or_default().lines()
        .filter_map(|l| l.split_once(' ').map(|(s, h)| (s.to_string(), h.trim().to_string()))).collect()
}

#[test]
fn per_arch_goldens_are_stable() {
    let fdir = fonts();
    let gpath = root().join("goldens").join(format!("{}.digests", arch()));
    let mut digests = read_digests(&gpath);
    let mut dirty = false;
    for s in SCENES {
        let (a, b) = (render(s, &fdir), render(s, &fdir));
        assert!(a.data() == b.data(), "{s}: two renders in one process differ (nondeterministic raster)");
        let h = hex(&a);
        match digests.iter().find(|(n, _)| n == s) {
            Some((_, g)) => assert_eq!(&h, g, "{s}: frame digest changed on {} — re-bless only for an intended change", arch()),
            None if bless() => { digests.push((s.to_string(), h)); dirty = true; }
            None => panic!("{s}: no golden digest for {} (run once with DASHGO_KIOSK_BLESS=1 on that arch)", arch()),
        }
    }
    if dirty {
        digests.sort();
        let body: String = digests.iter().map(|(n, h)| format!("{n} {h}\n")).collect();
        std::fs::write(&gpath, body).unwrap();
    }
}

// The region-MAD math now lives in the crate: `dashgo_kiosk::visual::metrics::worst_region_mad`
// (src/visual/metrics.rs), shared with tests/inkparity.rs and the T3 visual gate. It is a verbatim
// move of this file's former `region_mad` — the golden numbers in Progress.md must not move.
#[test]
fn cross_arch_look_tolerance() {
    let fdir = fonts();
    let refdir = root().join("goldens").join("ref-aarch64");
    for s in SCENES {
        let pm = render(s, &fdir);
        let rp = refdir.join(format!("{s}.png"));
        if !rp.exists() {
            if bless() && arch() == "aarch64" { std::fs::create_dir_all(&refdir).unwrap(); pm.save_png(&rp).unwrap(); continue; }
            panic!("{s}: missing arm64 reference {} (bless on aarch64)", rp.display());
        }
        let r = Pixmap::load_png(&rp).unwrap();
        assert_eq!((r.width(), r.height()), (pm.width(), pm.height()), "{s}: size mismatch");
        let (m, at) = worst_region_mad(Rgba::from_pixmap(&pm), Rgba::from_pixmap(&r), REGION as usize);
        assert!(m <= TOL, "{s}: region at {at:?} differs {m:.2}/255 from the arm64 reference (limit {TOL})");
        eprintln!("{s}: worst {REGION}px region MAD {m:.3}/255 at {at:?} ({})", arch());
    }
}
