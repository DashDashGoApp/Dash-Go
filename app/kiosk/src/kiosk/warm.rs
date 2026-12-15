//! FX100 — the Control panel's halo layer, BUILT while the kiosk is idle.
//!
//! The base tier's `#ctrlpanel` carries `box-shadow: 0 18px 55px rgba(0,0,0,.52)`; `blur_shadow`
//! builds that layer once per geometry (a reduced-resolution blur + a bilinear upsample into a
//! 1651x1091 RGBA pixmap, plus the Clear that empties the panel) and then only ever blits it. On the
//! dev device the BUILD is the expensive half: the first Control open after a restart cost +272 ms
//! over the tier that has no halo (461.0 vs 188.5 ms), and that is a build, not a blit.
//!
//! This module buys that build once, in idle time, with the SAME box the open will use
//! (`scene_build::control::panel_rect`) and the SAME shadow literal, so the layer's cache key matches
//! and the open becomes a cache hit (`tests/warm_halo.rs` proves it: after the prewarm the first open
//! adds no `blur_shadow` build). Nothing is painted: `Replay::prewarm` paints into a 1x1 target, so
//! every blit is culled and only the caches fill.
//!
//! Price, both ways: ~the one-off build (timed on the device in the OT3 report) and +7.2 MB resident
//! until the kiosk restarts — the layer is exactly what the first open would hold anyway, moved
//! earlier. Nothing is shown, so the frame on the glass is unchanged.
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

use crate::render::scene::{BoxItem, Item, Kind};
use crate::render::{Replay, Scene};
/// `dashboard/control-status-maintenance.css:4`, the panel's own halo (`scene_build::control`'s
/// `PANEL_SHADOW`): the prewarm parses this through the builder's own parser.
use crate::scene_build::control::PANEL_SHADOW;

/// The panel's corner radius (`control.rs`: `style(..., 14.0, panel_shadow, ...)`).
const PANEL_RAD: f32 = 14.0;
/// Idle delay after boot before the prewarm may run: the first data arrival and the first clock tick
/// go first, so a boot is never a build queue.
const DELAY_MS: u64 = 5_000;

static DONE: AtomicBool = AtomicBool::new(false);
/// Earliest monotonic ms the prewarm may run; 0 = not armed (a surface was open on the last wake).
static NOT_BEFORE: AtomicU64 = AtomicU64::new(0);

/// One call per loop wake, on the loop's own idle state: the halo is built 5 s after boot, at the
/// first wake that has no surface open. Self-gated — a later call is one load and two compares.
/// D52: the halo is the Balanced panel shadow, so every device prewarms it (the Lite skip is gone).
pub fn tick(rp: &mut Replay, now: u64, idle: bool, vp: (f64, f64), _profile: &str) {
    if DONE.load(Ordering::Relaxed) { return }
    if !idle { NOT_BEFORE.store(0, Ordering::Relaxed); return } // a surface is up: re-arm on the next quiet wake
    let nb = NOT_BEFORE.load(Ordering::Relaxed);
    if nb == 0 { NOT_BEFORE.store(now.saturating_add(DELAY_MS), Ordering::Relaxed); return }
    if now < nb { return }
    DONE.store(true, Ordering::Relaxed);
    let t = std::time::Instant::now();
    prewarm_control_halo(rp, vp);
    let kb = rp.cache_usage().into_iter().find(|(n, _, _, _)| *n == "shadow").map(|(_, b, _, _)| b / 1024).unwrap_or(0);
    let (lw, lh) = largest_layer(rp);
    println!("SCENE prewarm control-halo {:.1}ms layer={lw}x{lh} shadow_cache={kb}KB", t.elapsed().as_secs_f64() * 1e3);
}

/// The biggest cached shadow layer (the panel's, once the prewarm has run) as `(w, h)`.
fn largest_layer(rp: &Replay) -> (u32, u32) {
    rp.shadow_cache.map.values().map(|e| (e.v.width(), e.v.height())).max_by_key(|(w, h)| *w as u64 * *h as u64).unwrap_or((0, 0))
}

/// Build the panel's halo layer into `rp`'s shadow cache without painting anything. Not gated: the
/// loop's [`tick`] and `tests/warm_halo.rs` both call it.
pub fn prewarm_control_halo(rp: &mut Replay, vp: (f64, f64)) {
    let panel = crate::scene_build::control::panel_rect(vp);
    let shadows = crate::scene_build::parse_shadows(PANEL_SHADOW).unwrap_or_default(); // the builder's own parser (scene_build/mod.rs)
    let r = [panel[0] as f32, panel[1] as f32, panel[2] as f32, panel[3] as f32];
    // the halo reaches ~3 sigma (82 px) past the box; the bbox is only for completeness — prewarm
    // paints without a cull, and a blurred shadow ignores the window
    let reach = 200.0;
    let it = Item {
        hash: 0x1000_0000,
        bbox: [r[0] - reach, r[1] - reach, r[0] + r[2] + reach, r[1] + r[3] + reach],
        op: 1.0,
        clip: [0.0, 0.0, vp.0 as f32, vp.1 as f32],
        clip_c: None,
        cy: None,
        // a transparent fill and no border: the only thing this item can build is the halo's layer
        kind: Kind::Box(BoxItem { r, rad: [PANEL_RAD; 4], shadows, bg: [0.0; 4], bgi: Vec::new(), bw: [0.0; 4], bs_on: [false; 4], bc: [[0.0; 4]; 4] }),
        xf: tiny_skia::Transform::identity(),
        gop: 1.0,
        owner: None,
    };
    let sc = Scene { bg_raw: None, bg: [0.0, 0.0, 0.0, 1.0], items: vec![Arc::new(it)], fades: Vec::new() };
    rp.prewarm(&sc);
}
