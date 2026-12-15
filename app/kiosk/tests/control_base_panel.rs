#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! OT6 — the console's panel is ONE sheet: FLAT, with the 55 px halo, on every device.
//!
//! (This file was `control_lite_flat` — it pinned the lite tier's shadowless panel. D52 deleted that
//! tier, so the same probes now pin the BALANCED panel at every tier and the file is renamed
//! `control_base_panel`.)
//!
//! 1.5.26 declares `#ctrlpanel` chrome twice, but only ONE declaration survives the cascade:
//! * `#ctrlpanel{padding:24px 28px 26px;background:linear-gradient(180deg,rgba(255,255,255,0.035),
//!   rgba(255,255,255,0.015)),var(--bg);box-shadow:0 18px 55px rgba(0,0,0,0.52)}`
//!   (`css/dashboard/control-status-maintenance.css:4`) — the gradient here is DEAD CSS: the control
//!   bundle is appended to `<head>` AFTER the dashboard bundle (`ui/js/control-lazy-loader.js:25`),
//!   and `css/control/theme-weather.css:12-17` re-declares the `background` SHORTHAND
//!   (`#ctrlpanel,body.ctrl-lite #ctrlpanel{background:var(--bg);…}`), which resets
//!   `background-image`. Both captures agree: `div#ctrlpanel` is `bg rgb(10,10,13)` with `bgi` null
//!   on the lite units AND on the balanced `1024x600` one, which still carries the shadow.
//! * lite — `body.ctrl-lite #ctrlpanel{background:var(--bg);box-shadow:none}`
//!   (`css/control/lite-performance.css:39`, repeated for the dashboard bundle at
//!   `dashboard/control-theme-actions-lite.css:68`) — the SAME `--bg` sheet with no halo. D52 retired
//!   that tier, so the kiosk now paints the halo the balanced captures carry
//!   (`sh: rgba(0,0,0,0.52) 0px 18px 55px 0px`).
//!
//! This gate scores the presented pixels:
//!
//! 1. the panel's INTERIOR is one flat `--bg` value at four rows the dead gradient would differ on
//!    (the gradient is vertical, so rows near the top and the bottom are 5-6 levels apart);
//! 2. the 55 px HALO BAND around the panel is NOT the bare scrim: it is DARKER at every probe inside
//!    the shadow's reach, and byte-equal to the halo the pre-D52 full-tier witness recorded;
//! 3. a second build of the same unit (the profile argument is inert since D52) presents the SAME
//!    flat sheet and the SAME halo, so no profile name can reach the panel's paint;
//! 4. the System page's in-card console paints `--ctrl-fill` on `--ctrl-line-soft` at every tier
//!    (`theme-weather.css:67-74` resets `console-shell-tabs.css:3-13`'s gradient), byte-identical
//!    between the two builds;
//! 5. the REAL frame loop (`kiosk::run` + a host that presents whole frames) opens the console over
//!    a dashboard config still naming `profile: lite` and paints the same flat interior, with the
//!    halo band DARKER than the scrim-only twin of the same backdrop.
//!
//! Mutations that must bite: painting `PANEL_IMAGE` fails (1) — the interior rows leave `--bg`;
//! dropping `PANEL_SHADOW` fails (2) and (5) — the band collapses onto the bare scrim.

use std::sync::Arc;

use dashgo_kiosk::input::xevents::InputEvent;
use dashgo_kiosk::kiosk::{Host, RunOpts, StaticScene, run};
use dashgo_kiosk::render::scene::Item;
use dashgo_kiosk::render::{Replay, Scene, load_faces};
use serde_json::Value;
use tiny_skia::Pixmap;

#[path = "control_unit/mod.rs"]
mod control_unit;

use dashgo_kiosk::scene_build::control;

/// `--bg` (`tokens.css` / the `basic` palette): the Flat sheet's one colour, `rgb(10, 10, 13)`.
const BG: [u8; 4] = [10, 10, 13, 255];

/// Panel-relative probe geometry (1920×1080 ⇒ panel `[220, 80, 1480, 920]`): four interior rows
/// clear of the 28 px padding column and of the 14 px corner radius, and one band probe per side,
/// 12 px outside the frame — well INSIDE the `0 18px 55px` shadow's reach (its Gaussian σ is ~27 px,
/// so 12 px out still carries most of the halo), which is what makes these probes sensitive to it.
const ROW_Y: [f64; 4] = [100.0, 300.0, 600.0, 940.0];
const BAND: [(f64, f64); 4] = [(960.0, 68.0), (960.0, 1012.0), (208.0, 540.0), (1712.0, 540.0)];

fn px(pm: &Pixmap, x: f64, y: f64) -> [u8; 4] {
    let i = (y as usize * pm.width() as usize + x as usize) * 4;
    let d = pm.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}

/// The frame the port presents: the capture's dashboard items (everything OUTSIDE `#ctrl`) plus the
/// console's own items — the composition `tests/control_closed_band.rs` scores.
fn paint(cap: &Value, items: &[Arc<Item>], rp: &mut Replay) -> Pixmap {
    let base = Scene::from_json(cap);
    let mut v: Vec<Arc<Item>> = base.items.iter().filter(|i| !i.owner.as_deref().is_some_and(|o| o.contains("#ctrl"))).cloned().collect();
    v.extend(items.iter().cloned());
    rp.paint(&base.with_items(v));
    rp.pm.clone()
}

/// The BARE SCRIM: the same dashboard with only the console's first item (`div#ctrl` itself, the
/// `rgba(0,0,0,0.6)` scrim) — no panel, no head, no page. Whatever a band probe paints on this
/// frame is what the scrim alone composites to; the panel may add NOTHING there.
fn bare_scrim(cap: &Value, items: &[Arc<Item>], rp: &mut Replay) -> Pixmap {
    paint(cap, &items[..1], rp)
}

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

/// The Lite Overview unit's build (the capture the parity gate scores) and the console's panel.
fn lite_build(rp: &mut Replay) -> (control::ControlBuild, Value) {
    let u = control_unit::UNITS.iter().find(|u| u.scene == "control" && u.wh == "1920x1080").expect("unit");
    control_unit::build_unit(u, rp)
}

/// The same unit painted with the FULL tier's profile (`html[0]`/`body[0]`, no `ctrl-lite` class).
fn full_build(rp: &mut Replay) -> (control::ControlBuild, Value) {
    let u = control_unit::UNITS.iter().find(|u| u.scene == "control" && u.wh == "1920x1080").expect("unit");
    control_unit::build_unit_as(u, "full", rp)
}

/// The System page's `Update log` unit — the in-card output console.
fn log_unit() -> &'static control_unit::Unit {
    control_unit::UNITS.iter().find(|u| u.scene == "controlsyslog").expect("the update-log unit")
}

/// The `div.ctrloutputconsole` wrap's box, as the port painted it.
fn console_wrap(b: &control::ControlBuild) -> [f64; 4] {
    let it = b.items.iter().find(|i| i.owner.as_deref().is_some_and(|o| o.contains("div.ctrloutputconsole"))).expect("the card paints its output console");
    let (r, _, _, _) = it.box_geom().expect("a box");
    [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]
}

/// The wrap's fill, sampled in the `pre`'s own left + top padding (`padding:13px 14px 15px`): the
/// `pre` is transparent, so this pixel is the WRAP's background and nothing else — no line ink can
/// reach the 14 px left column at any depth.
fn console_fill(pm: &Pixmap, wrap: [f64; 4]) -> [u8; 4] {
    px(pm, wrap[0] + 6.0, wrap[1] + 66.0 + 6.0)
}

fn rows(pm: &Pixmap) -> [[u8; 4]; 4] {
    let mut o = [[0u8; 4]; 4];
    for (i, y) in ROW_Y.iter().enumerate() {
        o[i] = px(pm, 232.0, *y);
    }
    o
}

fn band(pm: &Pixmap) -> [[u8; 4]; 4] {
    let mut o = [[0u8; 4]; 4];
    for (i, (x, y)) in BAND.iter().enumerate() {
        o[i] = px(pm, *x, *y);
    }
    o
}

fn dim(a: [u8; 4], b: [u8; 4]) -> u8 {
    (0..4).map(|i| a[i].abs_diff(b[i])).max().unwrap_or(0)
}

// ---------------------------------------------------------------------------------------------
// Pre-fix witnesses. Recorded on the base commit (`132687f`) BEFORE the FX26b paint change, from
// the same capture units and the same probe points — never re-derived from the port under test.
// ---------------------------------------------------------------------------------------------

/// Lite panel interior rows: the vertical gradient (`rgba(255,255,255,0.035)` → `0.015` over
/// `rgb(10,10,13)`) is ~18.6 at the top and ~13.7 at the bottom, so the rows did NOT match `--bg`.
const BASE_LITE_ROWS: [[u8; 4]; 4] = [[18, 18, 21, 255], [17, 17, 20, 255], [15, 15, 18, 255], [13, 13, 16, 255]];

/// Lite band probes: the 55 px `rgba(0,0,0,0.52)` halo darkened the scrim around the panel.
const BASE_LITE_BAND: [[u8; 4]; 4] = [[4, 4, 6, 255], [3, 3, 4, 255], [3, 3, 5, 255], [3, 3, 5, 255]];

/// Full-tier witnesses — the pre-FX26j gradient (which the reference never painted: dead CSS) and
/// the halo that really is on that tier.
const BASE_FULL_ROWS: [[u8; 4]; 4] = [[18, 18, 21, 255], [17, 17, 20, 255], [15, 15, 18, 255], [13, 13, 16, 255]];
const BASE_FULL_BAND: [[u8; 4]; 4] = [[4, 4, 6, 255], [3, 3, 4, 255], [3, 3, 5, 255], [3, 3, 5, 255]];

/// The Lite in-card console's fill (`rgba(0,0,0,0.30)`) — a NO-OP for FX26b, byte-identical.
const BASE_LITE_CONSOLE: [u8; 4] = [14, 14, 16, 255];
/// The same pixel on the FULL tier before FX26b (the Lite literal painted on both tiers).
const BASE_FULL_CONSOLE: [u8; 4] = [14, 14, 16, 255];

// ---------------------------------------------------------------------------------------------
// 1 + 2 — Lite: a flat sheet, and a band that is nothing but the scrim.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_panel_is_flat_and_its_halo_darkens_the_band() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, cap) = lite_build(&mut rp);
    assert_eq!(b.panel, [220.0, 80.0, 1480.0, 920.0], "the capture's panel frame (`div#ctrlpanel` [220,80,1480,920])");
    let frame = paint(&cap, &b.items, &mut rp);
    let scrim = bare_scrim(&cap, &b.items, &mut rp);

    // (1) FLAT interior: every probe row is exactly `--bg`, and it is the same value the sheet would
    // paint with no chrome at all.
    let got = rows(&frame);
    for (i, p) in got.iter().enumerate() {
        assert_eq!(*p, BG, "row {i} (y={}) must be the flat `--bg` sheet rgb(10,10,13), got {p:?}; the full-tier vertical gradient painted there is {:?}", ROW_Y[i], BASE_LITE_ROWS[i]);
        assert_ne!(*p, BASE_LITE_ROWS[i], "row {i} (y={}) is unchanged from the pre-fix gradient — the tier gate is not painting", ROW_Y[i]);
    }
    // Non-vacuity: the probe rows are ones the gradient DID differ on (top vs bottom, 5-6 levels).
    assert!(dim(BASE_LITE_ROWS[0], BASE_LITE_ROWS[3]) >= 4,
        "the witness rows must be rows the gradient separated: {:?} vs {:?}", BASE_LITE_ROWS[0], BASE_LITE_ROWS[3]);

    // (2) The halo band IS the 55 px shadow: darker than the bare scrim at every probe inside its
    // reach, and byte-equal to the halo the pre-D52 full-tier witness recorded.
    let band_got = band(&frame);
    let band_ref = band(&scrim);
    let mut darker = 0usize;
    for (i, ((x, y), p)) in BAND.iter().zip(band_got.iter()).enumerate() {
        if *p != band_ref[i] {
            darker += 1;
            assert!(p[0] < band_ref[i][0],
                "band probe {i} at ({x},{y}) is LIGHTER than the bare scrim: {p:?} vs {:?}", band_ref[i]);
        }
    }
    assert!(darker >= 3, "only {darker} band probes carry the panel's halo: {band_got:?} vs scrim {band_ref:?}");
    assert_eq!(band_got, BASE_LITE_BAND, "the halo's own bytes moved from the recorded witness {:?}", BASE_LITE_BAND);
}

// ---------------------------------------------------------------------------------------------
// 3 — Full: the gradient is dead here too; only the shadow is left.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_panel_is_flat_with_its_shadow_whatever_profile_is_handed() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (b, cap) = full_build(&mut rp);
    let frame = paint(&cap, &b.items, &mut rp);
    let scrim = bare_scrim(&cap, &b.items, &mut rp);
    // (3a) Interior: ONE flat `--bg` at all four rows — the same sheet the Lite panel presents, and
    // NOT the pre-FX26j gradient (`theme-weather.css:12-17` resets `background-image` here too; the
    // balanced capture records no `bgi` on `div#ctrlpanel`).
    let got = rows(&frame);
    for (i, p) in got.iter().enumerate() {
        assert_eq!(*p, BG, "full row {i} (y={}) must be the flat `--bg` sheet rgb(10,10,13), got {p:?}; the dead full-tier gradient is {:?}", ROW_Y[i], BASE_FULL_ROWS[i]);
        assert_ne!(*p, BASE_FULL_ROWS[i], "full row {i} (y={}) still carries the pre-FX26j gradient byte {:?}", ROW_Y[i], BASE_FULL_ROWS[i]);
    }
    let (lb, lcap) = lite_build(&mut rp);
    let lframe = paint(&lcap, &lb.items, &mut rp);
    assert_eq!(got, rows(&lframe), "a profile name must not reach the panel's paint (D52)");
    // (3b) The halo BAND is still the shadow's: byte-identical to the pre-FX26j full tier (the
    // shadow was never dead CSS) and different from the bare scrim at every probe inside its reach.
    let band_got = band(&frame);
    let band_ref = band(&scrim);
    assert_eq!(band_got, BASE_FULL_BAND, "the 55 px halo's bytes moved from the recorded witness");
    let mut darker = 0usize;
    for (i, ((x, y), p)) in BAND.iter().zip(band_got.iter()).enumerate() {
        if *p != band_ref[i] {
            darker += 1;
            assert!(p[0] < band_ref[i][0], "band probe {i} at ({x},{y}) is LIGHTER than the bare scrim: {p:?} vs {:?}", band_ref[i]);
        }
    }
    // Non-vacuity: the scrim alone is a DIFFERENT picture at these probes, so a tier that had lost
    // its shadow could not pass (2).
    assert!(darker >= 3, "only {darker} band probes carry the full tier's halo: {:?} vs scrim {:?}", band_got, band_ref);
}

// ---------------------------------------------------------------------------------------------
// 4 — The in-card output console takes the same branch.
// ---------------------------------------------------------------------------------------------

#[test]
fn the_output_console_paints_the_fill_rule_at_every_profile() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let (lb, lcap) = control_unit::build_unit(log_unit(), &mut rp);
    let lframe = paint(&lcap, &lb.items, &mut rp);
    let lwrap = console_wrap(&lb);
    let px1 = console_fill(&lframe, lwrap);
    // `theme-weather.css:67-74` (`#ctrl .ctrloutputconsole{background:var(--ctrl-fill)}`) is the last
    // word in the bundle, so the wrap is the WHITE 2.4 % fill, not a black sheet: brighter than the
    // pre-fix `rgba(0,0,0,0.30)` composite and with no gradient head.
    assert!(px1[0] > BASE_LITE_CONSOLE[0],
        "the console wrap must paint `--ctrl-fill` over the panel: {px1:?} vs the pre-fix 0.30 black {:?}", BASE_LITE_CONSOLE);

    // The same build with another profile name: byte-identical (D52 — no profile reaches a paint).
    let (fb, fcap) = control_unit::build_unit_as(log_unit(), "full", &mut rp);
    let fframe = paint(&fcap, &fb.items, &mut rp);
    let fwrap = console_wrap(&fb);
    assert_eq!(fwrap, lwrap, "the console's geometry is profile-invariant");
    assert_eq!(console_fill(&fframe, fwrap), px1, "the console's fill is profile-invariant");
}

// ---------------------------------------------------------------------------------------------
// 5 — The real frame loop, over a `profile: lite` dashboard config.
// ---------------------------------------------------------------------------------------------

const VP_W: usize = 1920;
const T0_EPOCH_MS: i64 = 1_781_050_400_000;
/// 1.5.26's console launcher: a triple tap on the dashboard's moon tile.
const MOON: (f64, f64) = (92.0, 1018.5);

/// Every presented frame, whole: the loop's `present` hands over the surface it is about to show.
struct Frame {
    t: u64,
    pm: Pixmap,
}

struct FakeHost {
    t: u64,
    queue: Vec<(u64, InputEvent)>,
    frames: Vec<Frame>,
}

impl Host for FakeHost {
    fn now_ms(&self) -> u64 { self.t }
    fn epoch_ms(&self) -> i64 { T0_EPOCH_MS + self.t as i64 }

    fn wait_input(&mut self, timeout_ms: Option<u64>) -> Vec<InputEvent> {
        let limit = timeout_ms.map_or(u64::MAX, |ms| self.t.saturating_add(ms));
        match self.queue.first().map(|(t, _)| *t) {
            Some(at) if at <= limit => self.t = self.t.max(at),
            _ => {
                std::thread::sleep(std::time::Duration::from_micros(200));
                self.t = limit;
                return Vec::new();
            }
        }
        let mut out = Vec::new();
        while self.queue.first().is_some_and(|(t, _)| *t <= self.t) {
            out.push(self.queue.remove(0).1);
        }
        out
    }

    fn present(&mut self, pm: &Pixmap, _rects: &[[i32; 4]]) {
        self.frames.push(Frame { t: self.t, pm: pm.clone() });
    }
}

/// A control server whose `/config/settings.json` carries the DEVICE's tier (`profile: lite`, the
/// same document `openCtrl` reads to set `body.ctrl-lite`), `{}` for every other read.
fn stub() -> u16 {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    let l = TcpListener::bind("127.0.0.1:0").expect("bind the console's control port");
    let port = l.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let mut buf = [0u8; 8192];
            let n = c.read(&mut buf).unwrap_or(0);
            if n == 0 { continue }
            let text = String::from_utf8_lossy(&buf[..n]).to_string();
            let mut it = text.lines().next().unwrap_or("").split(' ');
            let _m = it.next().unwrap_or("");
            let path = it.next().unwrap_or("").to_string();
            let body = match path.split('?').next().unwrap_or("") {
                "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
                "/api/status" => r#"{"wifi":{},"profile":"lite","profileLabel":"Lite"}"#,
                "/config/settings.json" => r#"{"profile":"lite"}"#,
                _ => "{}",
            };
            let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = c.write_all(r.as_bytes());
        }
    });
    port
}

fn ptr(up: bool, x: f64, y: f64, t: u64) -> InputEvent {
    if up { InputEvent::PointerUp { button: 1, x, y, t_ms: t } } else { InputEvent::PointerDown { button: 1, x, y, t_ms: t } }
}

#[test]
fn the_real_console_loop_paints_the_panel_flat_with_its_halo() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let port = stub();
    // The console opens on the frame after the third tap; give it a second, then hold still.
    let mut q: Vec<(u64, InputEvent)> = Vec::new();
    // Tap LATE: the full-tier default is what an un-loaded settings document reports, so the tap
    // must land after the loop's first accepted dashboard load (`control_route::live`).
    for i in 0..3u64 {
        let t = 1_500 + i * 180;
        q.push((t, ptr(false, MOON.0, MOON.1, t)));
        q.push((t + 60, ptr(true, MOON.0, MOON.1, t + 60)));
    }
    q.sort_by_key(|(t, _)| *t);
    let mut h = FakeHost { t: 0, queue: q, frames: Vec::new() };
    let scene = format!("{}/fixtures/visual/scenes/dash_1920x1080.json", env!("CARGO_MANIFEST_DIR"));
    let mut src = StaticScene::load(&scene).expect("captured dashboard scene");
    // `RunOpts::seconds` is MILLISECONDS of run time, as the other loop gates drive it.
    let opts = RunOpts { port: Some(port), seconds: Some(2_800), scene: None, png: None, messages: None };
    // The loader is what carries `config/settings.json` (and so `profile: lite`) into the session the
    // console opens with — without it the console builds on `Settings::default()`.
    let loader: dashgo_kiosk::kiosk::Loader = std::sync::Arc::new(move || dashgo_kiosk::data::load_dashboard(port));
    let _ = run(&mut h, &opts, &mut src, Some(loader));
    assert!(!h.frames.is_empty(), "the loop presented nothing");
    // The console is the LAST state the loop presented (no damage after it settles).
    let open = h.frames.last().expect("a frame");

    // (a) The interior is the flat sheet — four rows, no gradient, no halo.
    for (i, y) in ROW_Y.iter().enumerate() {
        let p = px(&open.pm, 232.0, *y);
        assert_eq!(p, BG, "the loop's panel interior at y={y} is not the flat `--bg` sheet: {p:?}");
        assert_ne!(p, BASE_LITE_ROWS[i], "the loop still presents the pre-fix gradient at y={y} ({:?})", BASE_LITE_ROWS[i]);
    }

    // (b) The halo band is DARKER than the bare scrim, witnessed from the loop's OWN two frames.
    // The scrim is `rgba(0,0,0,0.6)` over the whole viewport (`control-overlay.css:5`), so the console
    // open frame is a pure function of the dashboard pixel that was there before: pick scrim-only
    // points (`#ctrl`'s scrim, far from the panel's 55 px reach), map their pre-open colour to their
    // open-frame colour, and require every band probe to land on that same byte for the same
    // backdrop. A drop shadow would darken only the band, i.e. a band probe would fall BELOW the
    // scrim byte its backdrop maps to.
    let pre = h.frames.iter().rev().find(|f| f.t < 1_500).expect("a dashboard frame before the tap");
    let mut scrim_of: std::collections::HashMap<[u8; 4], [u8; 4]> = std::collections::HashMap::new();
    let far = (0..190).chain(1730..1920);
    for x in far {
        for y in [20usize, 540, 1060] {
            scrim_of.insert(px(&pre.pm, x as f64, y as f64), px(&open.pm, x as f64, y as f64));
        }
    }
    for y in [10usize, 40, 1060, 1070] {
        for x in (0..1920).step_by(7) {
            scrim_of.insert(px(&pre.pm, x as f64, y as f64), px(&open.pm, x as f64, y as f64));
        }
    }
    let sum = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
    let mut darker = 0usize;
    for (i, (x, y)) in BAND.iter().enumerate() {
        let back = px(&pre.pm, *x, *y);
        let here = px(&open.pm, *x, *y);
        let Some(want) = scrim_of.get(&back) else {
            panic!("band probe {i} at ({x},{y}): the dashboard under it ({back:?}) has no scrim-only twin in this frame");
        };
        assert!(here != *want,
            "band probe {i} at ({x},{y}) carries no halo: the dashboard there is {back:?}, which the scrim alone paints {want:?}, and the loop presented {here:?}");
        assert!(sum(here) <= sum(*want),
            "band probe {i} at ({x},{y}) is LIGHTER than the bare scrim: {here:?} vs {want:?}");
        if sum(here) < sum(*want) {
            darker += 1;
        }
    }
    // Non-vacuity: the shadow's `0 18px` offset makes the underside strongest, so at least half the
    // probes must be strictly darker than the scrim — a panel that lost its halo lands on all four.
    assert!(darker >= 2, "only {darker}/4 band probes are darker than the bare scrim");
}

/// A throwaway replay for compositions that only need geometry (the scrim item's rect).
fn rp_dash() -> Replay {
    Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("fonts")))
}
