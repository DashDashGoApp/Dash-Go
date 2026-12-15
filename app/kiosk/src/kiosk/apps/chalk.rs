//! F17 — the CHALKBOARD as a pure drawing state machine (`app/ui/chalkboard.js` at tag v1.5.26).
//!
//! Ported rules (each cited):
//! * `strokeWidth(st)` (`:139`): highlighter `w*7`, marker `w*4`, everything else `w` (default 3).
//! * `paint(c)` (`:14`): `auto` resolves to `var(--fg)` (`rgb(232,232,234)` in the default theme).
//! * `down`/`move`/`up` (`:145-150`): a pointer press starts `{id, tool, color, w, pts:[p],
//!   persistent:false, createdAt, expiresAt: now+2 days}`; a move appends only when the point is
//!   at least `MIN_SEG` away (2.5 px for a mouse, 0.7 px for touch — `touchThreshold`);
//!   `up` simplifies the point list with `simplifyPts(pts, STORE_SIMPLIFY)` (0.45, lite 0.75),
//!   i.e. Douglas–Peucker at tol², then commits.
//! * `fadePass` (`:181`): a non-persistent stroke whose `expiresAt <= now` disappears.
//! * `clearTemporaryStrokes` / `Clear all` (`:101,115`) and the `Clear the entire chalkboard?`
//!   confirm (`:171`).
//! * `flush` (`:189`): `POST /api/chalkboard {board, strokes}`, which in 1.5.26 is a TOKEN route
//!   (`http_routes_post.go:182` — it needs the dashboard token; a locked save paints
//!   "Unlock Dashboard Control to save"). The kiosk writes through F10's `AuthClient`.
//!
//! Damage: [`Chalk::drawing_damage`] is the union of the segment boxes touched since the last
//! sample — one per `move`, so a frame repaints only the new ink's bbox.
use serde_json::{json, Value};

/// `SOFT` swatches (`:3-10`).
pub const SOFT: [(&str, &str); 6] = [
    ("auto", "Auto"), ("#8f969c", "Grey"), ("#e58a84", "Red"), ("#86bae5", "Blue"),
    ("#8fc9a9", "Green"), ("#ead77e", "Yellow"),
];
/// `MIN_SEG` / `TOUCH_MIN_SEG` (`:1-2`).
pub const MIN_SEG: f64 = 2.5;
pub const TOUCH_MIN_SEG: f64 = 0.7;
/// `STORE_SIMPLIFY` / `LITE_STORE_SIMPLIFY`.
pub const STORE_SIMPLIFY: f64 = 0.45;
pub const LITE_STORE_SIMPLIFY: f64 = 0.75;
/// `CAP` / `LITE_CAP` — the stroke ceiling.
pub const CAP: usize = 300;
pub const LITE_CAP: usize = 120;
/// `win = 2*DAY` — a temporary stroke's life (`:3`).
pub const WINDOW_MS: i64 = 2 * 86_400_000;
/// The toolbar tools in `build()` order (`:44`).
pub const TOOLS: [(&str, &str); 6] = [("pen", "Pen"), ("marker", "Marker"), ("highlighter", "Highlighter"), ("fill", "Fill"), ("edit", "Edit"), ("eraser", "Eraser")];

#[path = "chalk_stroke.rs"]
mod stroke;
pub use stroke::{normalize_color, Stroke};
#[path = "chalk_tools.rs"]
pub mod tools;
pub use tools::Snap;

/// `paint(c)` at the default theme's `--fg`.
pub fn paint(c: &str) -> &'static str { if c == "auto" { "rgb(232, 232, 234)" } else { "" } }

/// The resolved paint string for a colour key.
pub fn paint_color(c: &str) -> String { if c == "auto" { paint(c).to_string() } else { c.to_string() } }

/// [`paint_color`] under an ACTIVE theme: `auto` is `var(--fg)` (`chalkboard.js:14` `paint()`), so
/// the pen, the selected swatch's ground and the ink it draws all take the theme's `--fg` instead of
/// the `basic` literal. Every other pen colour is a fixed `SOFT` value in 1.5.26 — theme-inert.
pub fn paint_color_themed(c: &str, fg: &str) -> String { if c == "auto" { fg.to_string() } else { c.to_string() } }

/// `simplifyPts(pts, tol)` — Douglas–Peucker, iterative, tolerating the JS `pts.length<5` early out.
pub fn simplify_pts(pts: &[[f64; 2]], tol: f64) -> Vec<[f64; 2]> {
    if pts.len() < 5 || tol <= 0.0 { return pts.to_vec() }
    let t2 = tol * tol;
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let mut best = usize::MAX;
        let mut bd = 0.0;
        for i in (a + 1)..b {
            let d = dist2(pts[i], pts[a], pts[b]);
            if d > bd { bd = d; best = i; }
        }
        if best != usize::MAX && bd > t2 {
            keep[best] = true;
            stack.push((a, best));
            stack.push((best, b));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn dist2(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let (wx, wy) = (p[0] - a[0], p[1] - a[1]);
    let c = vx * vx + vy * vy;
    let mut u = if c != 0.0 { (wx * vx + wy * vy) / c } else { 0.0 };
    u = u.clamp(0.0, 1.0);
    let (x, y) = (a[0] + u * vx, a[1] + u * vy);
    (p[0] - x).powi(2) + (p[1] - y).powi(2)
}

pub struct Chalk {
    pub board: String,
    pub strokes: Vec<Stroke>,
    pub tool: String,
    pub color: String,
    pub width: f64,
    pub lite: bool,
    pub persist: bool,
    pub next_id: u64,
    pub board_rect: [f64; 4],
    /// `S.clearConfirm` — the `Clear all` confirm is up.
    pub clear_confirm: bool,
    pub status: String,
    /// The bbox of the ink added since the last sample (`None` = nothing to repaint).
    pub damage: Option<[f64; 4]>,
    cur: Option<Stroke>,
    touch: bool,
    now: i64,
    /// FX15 (2): the committed strokes' ink, cached across builds (`scene_build::chalk::InkCache`).
    /// Interior mutability keeps every builder signature unchanged: the cache validates itself
    /// against the stroke set, so nothing has to invalidate it.
    pub(crate) ink_cache: std::cell::RefCell<crate::scene_build::chalk::InkCache>,
    /// FX15 (2): a drag move appended a point and parked the surface rebuild — the frame step
    /// flushes ONE build per frame (`chalk_route::flush_drag`), however many touch updates it got.
    pub(crate) drag_due: bool,
    /// FX38: `strokes[..settled]` are painted by the cached board svg; the strokes committed since
    /// (`strokes[settled..]`) still paint as their own segments, so a release never re-rasters the
    /// board. They fold into the svg once the pen rests ([`Chalk::fold_due`]); any edit that is not
    /// an append (erase, clear, fade, a cap trim) folds everything at once.
    pub(crate) settled: usize,
    /// FX38: epoch ms of the last committed stroke (the fold clock).
    pub(crate) last_up: i64,
    /// FX38: epoch ms of the last `fadePass` (every 5 min while open).
    pub(crate) last_fade: i64,
    /// FX38: `scheduleSave` / `flush` (`chalkboard.js:164-165`), off the frame thread.
    pub(crate) saver: crate::kiosk::chalk_save::Saver,
    /// FX38c: `S.undo` / `S.redo` (`chalkboard.js:38-41`), each `(before, after)`.
    pub undo: Vec<(Snap, Snap)>,
    pub redo: Vec<(Snap, Snap)>,
    /// FX38c: `S.selected` — the Edit tool's stroke id (`selectAt`, `:133`).
    pub selected: Option<u64>,
    /// FX38c: an eraser drag in flight: the state before its first erase (`cur.before`, `:125-127`).
    pub(crate) erasing: Option<Option<Snap>>,
}

/// FX38: the pen has rested this long since the last release -> fold the pending strokes.
pub const FOLD_MS: i64 = 2000;
/// FX38: more pending points than this fold at once (bounds the per-frame segment items).
pub const FOLD_POINTS: usize = 1500;

impl Chalk {
    pub fn open(payload: Option<&Value>, rect: [f64; 4], lite: bool, now: i64) -> Chalk {
        let mut c = Chalk {
            board: "dark".into(), strokes: Vec::new(), tool: "pen".into(), color: "auto".into(), width: 3.0,
            lite, persist: payload.is_some(), next_id: 1, board_rect: rect, clear_confirm: false,
            status: String::new(), damage: None, cur: None, touch: false, now,
            ink_cache: std::cell::RefCell::new(Default::default()), drag_due: false,
            settled: 0, last_up: 0, last_fade: now, saver: Default::default(),
            undo: Vec::new(), redo: Vec::new(), selected: None, erasing: None,
        };
        if let Some(p) = payload {
            c.board = norm_board(p.get("board").and_then(Value::as_str).unwrap_or("dark"));
            c.strokes = p.get("strokes").and_then(Value::as_array).map(|a| a.iter().filter_map(Stroke::from_json).collect()).unwrap_or_default();
            c.sync_next_id();
        }
        c.settle_all();
        c
    }

    pub fn sync_next_id(&mut self) {
        let m = self.strokes.iter().map(|s| s.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(m + 1);
    }

    pub fn cap(&self) -> usize { if self.lite { LITE_CAP } else { CAP } }
    fn simplify_tol(&self) -> f64 { if self.lite { LITE_STORE_SIMPLIFY } else { STORE_SIMPLIFY } }

    pub fn set_tool(&mut self, t: &str) {
        self.tool = t.to_string();
        self.clear_selection();
        self.status = match t { "edit" => "Tap a stroke to edit", "eraser" => "Drag over strokes to erase", "fill" => "Tap an enclosed area to fill", _ => "" }.into();
    }

    pub fn set_color(&mut self, c: &str) { self.color = if c.is_empty() { "auto".into() } else { c.to_string() } }

    /// A board choice (`:51`): `pushSnapshot(before, after, "Dark board"/"Light board", true)`.
    pub fn set_board(&mut self, b: &str) {
        let before = self.snap();
        self.board = norm_board(b);
        let msg = if self.board == "light" { "Light board" } else { "Dark board" };
        self.push_snapshot(before, msg);
    }

    /// `down(ev)`. True = the press itself changed the saved board (a Fill landed).
    pub fn pointer_down(&mut self, p: [f64; 2], touch: bool, now: i64) -> bool {
        self.now = now;
        self.touch = touch;
        // `down()` (`:125`): Edit and Fill act on the PRESS and open no stroke.
        match self.tool.as_str() {
            "edit" => { self.select_at(p); return false }
            "fill" => return self.fill_at(p),
            "eraser" => {
                let before = self.nearest(p, 26.0).map(|_| self.snap());
                self.erasing = Some(before);
                self.erase_at(p);
                return false;
            }
            _ => {}
        }
        let id = self.next_id;
        self.next_id += 1;
        let s = Stroke { id, tool: self.tool.clone(), color: self.color.clone(), w: self.width, pts: vec![p], persistent: false, created_at: now, expires_at: now + WINDOW_MS, spans: Vec::new(), opacity: None };
        self.damage = Some(s.bounds());
        self.cur = Some(s);
        false
    }

    /// `move(ev)`: append only past `touchThreshold()`, and grow the damage bbox.
    pub fn pointer_move(&mut self, p: [f64; 2], now: i64) -> bool {
        self.now = now;
        let Some(cur) = self.cur.as_mut() else { return false };
        let last = *cur.pts.last().unwrap();
        let thr = if self.touch { TOUCH_MIN_SEG } else { MIN_SEG };
        if ((p[0] - last[0]).powi(2) + (p[1] - last[1]).powi(2)).sqrt() < thr { return false }
        cur.pts.push(p);
        let seg = [
            p[0].min(last[0]) - cur.width() * 0.7, p[1].min(last[1]) - cur.width() * 0.7,
            p[0].max(last[0]) + cur.width() * 0.7, p[1].max(last[1]) + cur.width() * 0.7,
        ];
        self.damage = Some(match self.damage {
            Some(d) => [d[0].min(seg[0]), d[1].min(seg[1]), d[2].max(seg[2]), d[3].max(seg[3])],
            None => seg,
        });
        true
    }

    /// `up()`: simplify at the store tolerance, enforce the cap, commit.
    pub fn pointer_up(&mut self) -> bool {
        // An eraser drag ends: ONE snapshot for the whole drag (`up()`, `:127`).
        if let Some(before) = self.erasing.take() {
            return match before { Some(b) if !self.same_as(&b) => self.push_snapshot(b, "Erased"), _ => false };
        }
        let Some(mut cur) = self.cur.take() else { return false };
        let snap_before = self.snap();
        cur.pts = simplify_pts(&cur.pts, self.simplify_tol());
        if self.strokes.len() >= self.cap() && !self.strokes.iter().any(|s| !s.persistent) {
            self.status = "Board full — clear or pin fewer strokes".into();
            return false;
        }
        let before = self.strokes.len();
        while self.strokes.len() >= self.cap() {
            match self.strokes.iter().position(|s| !s.persistent) {
                Some(i) => { self.strokes.remove(i); }
                None => break,
            }
        }
        let trimmed = self.strokes.len() != before;
        self.last_up = self.now;
        self.strokes.push(cur);
        if trimmed { self.settle_all() }
        self.push_snapshot(snap_before, "Stroke added");
        true
    }

    /// The ink bbox to repaint, cleared by the frame that consumes it.
    pub fn take_damage(&mut self) -> Option<[f64; 4]> { self.damage.take() }

    /// `Clear temp` (`:105`): only non-persistent strokes go.
    pub fn clear_temp(&mut self) -> usize {
        let snap = self.snap();
        self.clear_selection();
        let before = self.strokes.len();
        self.strokes.retain(|s| s.persistent);
        self.settle_all();
        let n = before - self.strokes.len();
        if n > 0 { self.push_snapshot(snap, "Temporary strokes cleared"); } else { self.status = "No temporary strokes".into() }
        n
    }

    /// `Clear all` → the confirm, then `resolveClearAllConfirm(true)`.
    pub fn request_clear_all(&mut self) { self.clear_selection(); self.clear_confirm = true }
    pub fn resolve_clear_all(&mut self, yes: bool) -> bool {
        self.clear_confirm = false;
        if !yes { self.status = "Clear all canceled".into(); return false }
        let before = self.snap();
        self.strokes.clear();
        self.clear_selection();
        self.settle_all();
        self.push_snapshot(before, "Board cleared");
        true
    }

    /// `eraseAt(p)` (`:132`): the NEAREST stroke within 26 px (`hit(p, 26)`).
    pub fn erase_at(&mut self, p: [f64; 2]) -> bool {
        match self.nearest(p, 26.0) {
            Some(i) => {
                if self.selected == Some(self.strokes[i].id) { self.clear_selection() }
                self.strokes.remove(i);
                self.settle_all();
                true
            }
            None => false,
        }
    }

    /// `fadePass`: drop expired temporary strokes.
    pub fn fade(&mut self, now: i64) -> bool {
        let before = self.strokes.len();
        self.strokes.retain(|s| s.persistent || s.expires_at > now);
        let changed = self.strokes.len() != before;
        if changed { self.settle_all() }
        changed
    }

    /// `taskRow`-free: every stroke whose `expiresAt` is inside the life window paints at full
    /// opacity (`.cb-band-0`), the older buckets fade (`.cb-band-1` .65, `.cb-band-2` .38).
    pub fn band_opacity(&self, s: &Stroke) -> f64 {
        if s.persistent { return 1.0 }
        let left = s.expires_at - self.now;
        if left > 43_200_000 { 1.0 } else if left > 21_600_000 { 0.65 } else { 0.38 }
    }

    /// `flush()`'s payload: `{board, strokes:cloneStrokes()}`.
    pub fn save_body(&self) -> Value {
        json!({"board": self.board, "strokes": self.strokes.iter().map(Stroke::to_json).collect::<Vec<_>>()})
    }

    /// The stroke being drawn (a UI/test witness for the live point list).
    pub fn current(&self) -> Option<&Stroke> { self.cur.as_ref() }

    /// The frame clock this state machine last saw (`now`), for the fade buckets (`bandId`, `:96`).
    pub fn now_ms(&self) -> i64 { self.now }
    /// Stamp the frame clock before painting (`bandId`) — the live loop calls this each build.
    pub fn set_now(&mut self, now: i64) { self.now = now }
}

pub fn norm_board(b: &str) -> String { if matches!(b, "white" | "grey" | "light") { "light".into() } else { "dark".into() } }
