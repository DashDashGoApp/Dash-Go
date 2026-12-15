//! T7 — `dashgo-kiosk --scene-name splash|safe-mode`: the two launcher status pages without a
//! browser. `app/kiosk.sh` paints `ui/time-sync.html` at boot (`:204`) and `ui/safe-mode.html`
//! during a recovery cooldown (`:228`); both are static centred text, so this path builds the
//! scene once, presents it, and blocks until the launcher kills it — exactly the lifetime the
//! `surf` process had.
//!
//! `--png FILE` writes the frame headlessly (no `$DISPLAY`), which is how the evidence run and
//! `tests/status_scenes.rs` check the strings and the layout at both committed viewports.
use std::time::Duration;

use tiny_skia::Pixmap;

use super::host::fonts_dir;
use crate::render::{load_faces, Replay, Scene};
use crate::scene_build::status as pages;
use crate::x11;

/// The accepted `--scene-name` values, in the order the error message lists them.
pub const NAMES: [&str; 2] = ["splash", "safe-mode"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Name {
    Splash,
    SafeMode,
}

/// Resolve a `--scene-name` value; the error lists what IS accepted (the CLI exits non-zero).
pub fn parse(name: &str) -> Result<Name, String> {
    match name {
        "splash" => Ok(Name::Splash),
        "safe-mode" => Ok(Name::SafeMode),
        other => Err(format!(
            "dashgo-kiosk: unknown --scene-name {other:?}; accepted values: {}",
            NAMES.join(", ")
        )),
    }
}

/// One `--scene-name` run. `vp`/`png` are the headless path; `seconds` bounds the on-screen run
/// (None = until killed, like the `surf` process it replaces).
pub struct Opts {
    pub name: Name,
    pub vp: Option<(u32, u32)>,
    pub png: Option<String>,
    pub seconds: Option<f64>,
    /// Build string painted in the safe-mode footer (`""` = no footer line).
    pub version: String,
    /// `{{REASON}}` for the safe-mode page.
    pub error: String,
    /// Cooldown seconds left (`0` = paint no countdown).
    pub retry_in: u64,
    /// `{{HOST}}` for the safe-mode footer.
    pub host: String,
}

impl Default for Opts {
    fn default() -> Opts {
        Opts {
            name: Name::Splash,
            vp: None,
            png: None,
            seconds: None,
            version: String::new(),
            error: String::new(),
            retry_in: 0,
            host: "dash-go".into(),
        }
    }
}

/// The display list for this status page at `vp` (CSS px).
pub fn build(o: &Opts, vp: (u32, u32), rp: &mut Replay) -> Scene {
    let (w, h) = (vp.0 as f64, vp.1 as f64);
    match o.name {
        Name::Splash => pages::build_splash(w, h, rp),
        Name::SafeMode => {
            let m = pages::SafeMode { version: &o.version, error: &o.error, retry_in: o.retry_in, host: &o.host };
            pages::build_safe_mode(w, h, &m, rp)
        }
    }
}

/// Build + paint the scene, then either save it (`--png`) or put it on the screen until `seconds`
/// elapses / the process is killed. Returns the process exit code.
pub fn run(o: &Opts) -> i32 {
    let mut rp = Replay::new(load_faces(&fonts_dir()));
    let label = match o.name {
        Name::Splash => NAMES[0],
        Name::SafeMode => NAMES[1],
    };
    if let Some(path) = &o.png {
        let vp = o.vp.unwrap_or((1024, 600));
        // `Replay::new` starts at the reference 1920x1080 canvas; a status page is built for the
        // real panel, so the pixmap has to match the viewport the scene was laid out in.
        rp.pm = match Pixmap::new(vp.0, vp.1) {
            Some(pm) => pm,
            None => {
                eprintln!("dashgo-kiosk: cannot allocate a {}x{} frame", vp.0, vp.1);
                return 1;
            }
        };
        let sc = build(o, vp, &mut rp);
        rp.paint(&sc);
        if let Err(e) = rp.pm.save_png(path) {
            eprintln!("dashgo-kiosk: cannot write {path}: {e}");
            return 1;
        }
        println!("STATUS scene={label} vp={}x{} items={} png={path}", vp.0, vp.1, sc.items.len());
        return 0;
    }
    let mut x = x11::open_x11(true);
    x11::shm_attach(&mut x);
    let vp = (x.root_w as u32, x.root_h as u32);
    if let Some(pm) = Pixmap::new(vp.0, vp.1) {
        rp.pm = pm;
    }
    let sc = build(o, vp, &mut rp);
    rp.paint(&sc);
    x11::present(&mut x, &rp.pm, 0, 0, vp.0 as i32, vp.1 as i32);
    x11rb::connection::Connection::flush(&x.conn).unwrap();
    println!("STATUS scene={label} vp={}x{} items={}", vp.0, vp.1, sc.items.len());
    match o.seconds {
        Some(s) => std::thread::sleep(Duration::from_secs_f64(s.max(0.0))),
        // The launcher owns the lifetime (it kills the page when the clock verifies / the
        // cooldown ends); sleep in kernel time instead of spinning.
        None => loop { std::thread::sleep(Duration::from_secs(3600)); },
    }
    0
}
