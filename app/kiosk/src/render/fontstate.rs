// FontState (T2e): runtime font change. The 1.5.26 web path applies a font setting change
// (global preset or a per-area clockTextFont/… pick, or a finished font download) via
// `reloadDashboardFontFaces` (settings-runtime.js:36): re-fetch the face manifest, then refit after
// `document.fonts.ready` — the page never paints a half-loaded face set (either the old faces are
// still installed, or the new @font-face rules are all in effect). This module is the native mirror:
// `FontState::build` re-scans the font dirs into a COMPLETE registry off to the side — the running
// Replay keeps painting with the old faces the whole time — and `Replay::swap_faces` installs it with
// a single assignment, then flushes exactly the face-keyed caches. No frame ever renders against a
// half-loaded set, so a preset change cannot flash the fallback face the way a per-file reload would.
//
// Glyph-cache keys are face INDICES into `Replay::faces`, so a swap re-assigns every key's meaning:
// flushing gc/runs/measures with the swap is not an optimization, it is what keeps the frame correct.
use super::fontreg;
use super::{Face, Replay};

/// A font source: the served (dashboard runtime) font dir plus the system dirs to scan, i.e. the
/// same inputs `fontreg::load_faces` takes, held for repeated re-scans (boot, settings change,
/// completed download — mirrors `reloadDashboardFontFaces` call sites).
pub struct FontState {
    dash_dir: String,
    sys_dirs: Vec<String>,
}

impl FontState {
    /// Production shape: served dir + the default system dirs (`fontreg::DEFAULT_SYSTEM_DIRS`).
    pub fn new(dash_dir: impl Into<String>) -> Self {
        FontState { dash_dir: dash_dir.into(), sys_dirs: fontreg::DEFAULT_SYSTEM_DIRS.iter().map(|s| s.to_string()).collect() }
    }
    /// Explicit system dirs (tests; kiosk runs that pin the scan set).
    pub fn with_sys_dirs(dash_dir: impl Into<String>, sys_dirs: Vec<String>) -> Self {
        FontState { dash_dir: dash_dir.into(), sys_dirs }
    }
    /// Full re-scan + parse of every font file: returns a COMPLETE registry. Pure with respect to
    /// any running Replay — nothing installed until `Replay::swap_faces`, and a build that fails
    /// half-way just returns fewer faces, never a part-parsed face set (every Face is fully parsed
    /// by `fontreg::load_faces_in` before it is returned). The old registry stays in use throughout.
    pub fn build(&self) -> Vec<Face> {
        let sys: Vec<&str> = self.sys_dirs.iter().map(String::as_str).collect();
        fontreg::load_faces_in(&self.dash_dir, &sys)
    }
    /// Build + swap in one step (settings-change path: build costs, then one frame boundary, then
    /// `Replay::prewarm`/paint the next frame with the new faces).
    pub fn reload_into(&self, r: &mut Replay) { r.swap_faces(self.build()); }
}

impl Replay {
    /// Install a fully built registry (the only supported way to change faces after construction).
    /// The assignment is the swap: before it every frame uses the old faces, after it every frame
    /// uses the new ones, and the cache flush leaves no face-dependent entry that could mix the two
    /// (a mixed frame would need an old-face cache hit after the swap — impossible once flushed).
    pub fn swap_faces(&mut self, faces: Vec<Face>) {
        self.faces = faces;
        self.flush_face_caches();
    }
    /// The current face registry (read-only: which family/weight a stack resolves to, for tests,
    /// settings UX and diagnostics).
    pub fn font_faces(&self) -> &[Face] { &self.faces }
    /// Flush every cache whose entries depend on the face set (see swap_faces for why it is
    /// mandatory on a swap, and cache.rs for the cache list):
    ///   glyph cache   — keyed by face INDEX into `faces`; the swap re-assigns every index
    ///   shaped runs   — `Placed` entries carry face indices + picks + advances
    ///   measures      — advances/metrics are functions of the faces (measure.rs)
    ///   group layers  — composite text rasters (contents baked with the old faces)
    ///   backdrop      — cached painted prefix (old-face text pixels)
    ///   overlay base  — the frame stored under an open overlay (old-face text pixels)
    /// KEPT: shadows, SVG rasters, clip masks — pure geometry/colour, no face dependence.
    pub fn flush_face_caches(&mut self) {
        self.gc.clear();
        self.runs.clear();
        self.measures.clear();
        self.groups.clear();
        self.backdrop = None;
        self.base = None;
        self.picks.borrow_mut().clear(); // FX41 (R14): face INDICES in the memo are stale too
        self.vruns.clear(); // FX101: placed value runs hold face indices too
    }
}
