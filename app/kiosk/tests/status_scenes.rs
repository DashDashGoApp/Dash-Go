// T7 — the two launcher STATUS SCENES (`dashgo-kiosk --scene-name splash|safe-mode`) must paint
// the strings the retired browser pages showed, at both committed viewports, and must wrap a long
// recovery reason instead of clipping it. The captured-display-list path (`--scene FILE`) is the
// evidence-run entry point and must keep working exactly as before.
//
// Rig-local like the other font-dependent gates: without `DASHGO_KIOSK_FONTS` the scene tests
// skip (the CLI tests then only check argument handling, which needs no fonts).
use std::path::Path;
use std::process::{Child, Command, Stdio};

use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::status::{build_safe_mode, build_splash, SafeMode};
use dashgo_kiosk::scene_build::{item_shape, text_clipped, text_fonts, text_runs};

const VIEWPORTS: [(f64, f64); 2] = [(1920.0, 1080.0), (1024.0, 600.0)];
const BIN: &str = env!("CARGO_BIN_EXE_dashgo-kiosk");
/// `main{padding:8vw}` caps the safe-mode section; `page_bg` is `html,body{background:#151a1d}`.
const PAGE_PAD_VW: f64 = 0.08;

fn fonts() -> Option<String> {
    match std::env::var("DASHGO_KIOSK_FONTS") {
        Ok(f) => Some(f),
        Err(_) => {
            eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (kiosk fonts are rig-local)");
            None
        }
    }
}

fn replay(f: &str) -> Replay {
    Replay::new(load_faces(f))
}

/// Every painted text run's string, in paint order.
fn strings(sc: &Scene) -> Vec<String> {
    text_runs(sc).into_iter().map(|(_, s, _, _)| s).collect()
}

fn joined(sc: &Scene) -> String {
    strings(sc).join(" ")
}

/// The section is centred on the optical middle: the ink's vertical midpoint sits within one
/// heading line of `vh/2` (the `main{display:flex;align-items:center}` rule).
fn assert_vcentered(sc: &Scene, h: f64) {
    let boxes = item_shape(sc);
    let top = boxes.iter().map(|(_, b, _)| b[1]).fold(f32::MAX, f32::min);
    let bottom = boxes.iter().map(|(_, b, _)| b[3]).fold(f32::MIN, f32::max);
    let mid = (top + bottom) / 2.0;
    assert!((mid - h as f32 / 2.0).abs() <= 60.0,
        "the text block's midpoint {mid} is not centred in {h} (want {})", h as f32 / 2.0);
}

/// Every item's painted bounds must stay inside the frame.
fn assert_inside(sc: &Scene, w: f64, h: f64) {
    for (_, b, owner) in item_shape(sc) {
        assert!(b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= w as f32 && b[3] <= h as f32,
            "{w}x{h}: item {owner:?} bbox {b:?} escapes the frame");
    }
}

#[test]
fn splash_paints_the_page_strings_at_both_viewports() {
    let Some(f) = fonts() else { return };
    let mut rp = replay(&f);
    for (w, h) in VIEWPORTS {
        let sc = build_splash(w, h, &mut rp);
        assert!(!sc.items.is_empty(), "{w}x{h}: splash painted no items");
        assert_eq!(sc.bg_bytes(), [0x15, 0x1a, 0x1d, 255], "page background must be #151a1d");
        let t = strings(&sc);
        // VERBATIM from `app/ui/time-sync.html` (a paraphrase must fail this gate).
        assert!(t.iter().any(|s| s == "Syncing device time…"), "{w}x{h}: heading missing, got {t:?}");
        assert!(t.iter().any(|s| s == "Dash-Go will continue shortly."), "{w}x{h}: sub-line missing, got {t:?}");
        // The heading carries the page's single U+2026 ellipsis, not three dots.
        let head = t.iter().find(|s| s.starts_with("Syncing")).expect("heading");
        assert_eq!(head.chars().last(), Some('…'), "heading must end in U+2026");
        assert_inside(&sc, w, h);
        assert_vcentered(&sc, h);
        // `h1{font-size:clamp(26px,4vw,52px)}`: 76.8 -> 52 at 1920, 40.96 at 1024.
        let want = (0.04 * w).clamp(26.0, 52.0) as f32;
        let head_px = text_fonts(&sc).into_iter()
            .find(|(o, _, _, _)| o.starts_with("main>section>h1")).expect("heading run").3;
        assert!((head_px - want).abs() < 0.01, "{w}x{h}: heading is {head_px}px, CSS says {want}px");
    }
}

#[test]
fn safe_mode_paints_title_error_countdown_and_footer_at_both_viewports() {
    let Some(f) = fonts() else { return };
    let mut rp = replay(&f);
    let err = "dashboard health guard tripped after three failed starts";
    for (w, h) in VIEWPORTS {
        let m = SafeMode { version: "1.5.26", error: err, retry_in: 30, host: "dash-go" };
        let sc = build_safe_mode(w, h, &m, &mut rp);
        assert!(!sc.items.is_empty(), "{w}x{h}: safe-mode painted no items");
        let all = joined(&sc);
        // VERBATIM from `app/ui/safe-mode.html` (a paraphrase must fail this gate).
        assert!(all.contains("Dashboard is recovering"), "{w}x{h}: title missing in {all:?}");
        assert!(all.contains(err), "{w}x{h}: missing the reason in {all:?}");
        assert!(all.contains("Device: dash-go. A clean restart will be attempted automatically."),
            "{w}x{h}: missing the page's restart notice in {all:?}");
        assert!(all.contains("Retrying in 30s."), "{w}x{h}: missing the countdown in {all:?}");
        assert!(all.contains("Dash-Go 1.5.26"), "{w}x{h}: missing the build string in {all:?}");
        assert_inside(&sc, w, h);
        assert_vcentered(&sc, h);
        assert!(text_clipped(&sc).iter().all(|(_, clipped)| !clipped), "{w}x{h}: a run was ellipsised");
        // The extra footer lines only exist when the launcher knows the values.
        let m0 = SafeMode { version: "", error: err, retry_in: 0, host: "dash-go" };
        let plain = joined(&build_safe_mode(w, h, &m0, &mut rp));
        assert!(!plain.contains("Retrying in "), "retry_in=0 must paint no countdown: {plain:?}");
        assert!(!plain.contains("Dash-Go 1.5.26"), "empty version must paint no build line: {plain:?}");
    }
}

#[test]
fn safe_mode_wraps_a_long_error_instead_of_clipping_it() {
    let Some(f) = fonts() else { return };
    let mut rp = replay(&f);
    // A realistic `{{REASON}}`: 397 characters, well past one line at 1024x600.
    let long = "the dashboard health guard tripped after three failed starts in a row; the local \
                server did not answer within 75 seconds; the launcher entered safe mode to avoid \
                a crash storm, recorded the failure in the launch history, and will attempt one \
                clean normal start when the cooldown expires";
    assert!(long.len() > 220, "fixture must exceed the launcher's 220-char truncation");
    let m = SafeMode { version: "1.5.26", error: long, retry_in: 20, host: "dash-go" };
    for (w, h) in VIEWPORTS {
        let sc = build_safe_mode(w, h, &m, &mut rp);
        let runs = text_runs(&sc);
        let reason: Vec<String> = runs.into_iter()
            .filter(|(o, _, _, _)| o.starts_with("main>section>p>"))
            .map(|(_, s, _, _)| s).collect();
        assert!(reason.len() >= 2, "{w}x{h}: a {}-char reason must wrap, got {reason:?}", long.len());
        // Wrapped, never truncated: the runs reassemble into the launcher's 220-char reason
        // (`app/bin/dashboard-resilience-lib.sh:127`).
        let want: String = long.chars().take(220).collect();
        assert_eq!(reason.join(" "), want, "{w}x{h}: the wrapped reason must reassemble to the page's text");
        assert!(text_clipped(&sc).iter().all(|(_, clipped)| !clipped), "{w}x{h}: a run was ellipsised (clipped)");
        assert_inside(&sc, w, h);
        // And every line's INK respects `main{padding:8vw}` on both sides. (`Item.bbox` is the
        // conservative DAMAGE box — every glyph padded by `px.max(8)` — so the check measures the
        // run itself: origin + shaped width, at the run's own face.)
        let pad = PAGE_PAD_VW * w;
        let face: std::collections::HashMap<String, (String, f32)> =
            text_fonts(&sc).into_iter().map(|(o, stack, _, px)| (o, (stack, px))).collect();
        for (owner, s, x, _) in text_runs(&sc) {
            let (stack, px) = &face[&owner];
            let ink = rp.measure(&s, stack, 400, *px, 0.0).width as f64;
            assert!(x as f64 >= pad - 0.5 && x as f64 + ink <= w - pad + 0.5,
                "{w}x{h}: {owner:?} runs {x}..{} outside the {pad}px page padding", x as f64 + ink);
        }
    }
}

/// `--scene-name splash --png`: the CLI path paints the same 2-item page headlessly (no X).
#[test]
fn cli_scene_name_writes_the_splash_png_without_a_display() {
    let Some(f) = fonts() else { return };
    let out = std::env::temp_dir().join(format!("dashgo-splash-{}.png", std::process::id()));
    let o = Command::new(BIN)
        .args(["--scene-name", "splash", "--png", out.to_str().unwrap(), "--vp", "1024x600"])
        .env("DASHGO_KIOSK_FONTS", &f)
        .env_remove("DISPLAY")
        .output().expect("run dashgo-kiosk");
    assert!(o.status.success(), "status run failed: {}", String::from_utf8_lossy(&o.stderr));
    let stdout = String::from_utf8_lossy(&o.stdout);
    assert!(stdout.contains("STATUS scene=splash vp=1024x600 items=2"), "stdout: {stdout}");
    let pm = tiny_skia::Pixmap::load_png(&out).expect("png written");
    assert_eq!((pm.width(), pm.height()), (1024, 600), "the png is the requested viewport");
    let _ = std::fs::remove_file(&out);
}

/// An unknown `--scene-name` is rejected, non-zero, listing the accepted values — on both the
/// top-level form and inside `run`.
#[test]
fn unknown_scene_name_is_rejected_with_the_accepted_values() {
    for args in [vec!["--scene-name", "splashy"], vec!["run", "--scene-name", "dialog"]] {
        let o = Command::new(BIN).args(&args).env_remove("DISPLAY").output().expect("run dashgo-kiosk");
        assert!(!o.status.success(), "{args:?} must fail");
        assert_eq!(o.status.code(), Some(2), "{args:?} must exit 2");
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("unknown --scene-name"), "{args:?}: {err}");
        assert!(err.contains("accepted values: splash, safe-mode"), "{args:?}: {err}");
    }
    // A missing value is the same class of error.
    let o = Command::new(BIN).arg("--scene-name").env_remove("DISPLAY").output().expect("run");
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("accepted values: splash, safe-mode"));
}

/// The captured-display-list override is untouched: `run --scene FILE` still loads the file and
/// reports it as the scene source. Needs an X server, so it runs on a private Xvfb (skips if none).
#[test]
fn run_scene_file_override_is_unchanged() {
    let Some(f) = fonts() else { return };
    let Some(mut xvfb) = xvfb() else { return };
    let dpy = format!(":{}", xvfb.0);
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/main.json");
    let o = Command::new(BIN)
        .args(["run", "--scene", fixture.to_str().unwrap(), "--seconds", "0.2"])
        .env("DASHGO_KIOSK_FONTS", &f)
        .env("DISPLAY", &dpy)
        .output().expect("run dashgo-kiosk");
    let _ = xvfb.1.kill();
    let _ = xvfb.1.wait();
    assert!(o.status.success(), "run --scene failed: {}", String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("SCENE source=static "), "stdout: {out}");
    assert!(out.contains("fixtures/main.json"), "stdout: {out}");
    // The capture's own item count: the override is the scene, not a rebuilt dashboard.
    let dl: serde_json::Value = serde_json::from_slice(&std::fs::read(&fixture).unwrap()).unwrap();
    let n = Scene::from_json(&dl).items.len();
    assert!(out.contains(&format!("items={n}")), "expected items={n} in: {out}");
}

/// Spawn a private Xvfb; `None` (with a SKIP line) when it is unavailable.
fn xvfb() -> Option<(u16, Child)> {
    let mut port = 47u16;
    while port > 40 && Path::new(&format!("/tmp/.X11-unix/X{port}")).exists() {
        port -= 1;
    }
    if Path::new(&format!("/tmp/.X11-unix/X{port}")).exists() {
        eprintln!("SKIP: no free Xvfb display in :40..:47");
        return None;
    }
    let child = match Command::new("Xvfb")
        .args([format!(":{port}"), "-screen".into(), "0".into(), "1024x600x24".into(), "-nolisten".into(), "tcp".into()])
        .stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("SKIP: Xvfb unavailable ({e})");
            return None;
        }
    };
    let sock = format!("/tmp/.X11-unix/X{port}");
    let start = std::time::Instant::now();
    while !Path::new(&sock).exists() {
        if start.elapsed().as_secs() > 10 {
            eprintln!("SKIP: Xvfb :{port} did not come up");
            let mut c = child;
            let _ = c.kill();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Some((port, child))
}
