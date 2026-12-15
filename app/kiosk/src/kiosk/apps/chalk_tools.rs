//! FX38c — the chalkboard's EDITING tools, ported from `app/ui/chalkboard.js` at v1.5.26:
//!
//! * **Undo / Redo** (`:32-41`): `cloneState` = `{board, strokes}`; every board-changing action
//!   pushes `(before, after)` (`pushSnapshot`, capped at `UNDO_CAP` 6 / `LITE_UNDO_CAP` 3, which also
//!   clears the redo stack); `undo`/`redo` restore one side and report `Undone`/`Redone` or
//!   `Nothing to undo`/`Nothing to redo`.
//! * **Hit testing** (`hit`, `bboxHit`, `hitFill`, `:128-131`): the NEAREST stroke whose padded box
//!   holds the point and whose polyline passes within `r` — a fill hits inside any of its spans.
//! * **Edit** (`selectAt`, `showActions`, `mutateSelected`, `:133-160`): select within 30 px, then
//!   Pin / Unpin, `+1d` `+2d` `+3d`, Delete, Done.
//! * **Fill** (`floodFillSpans` / `fillAt`, `:103-107`): every line stroke is rasterised onto a
//!   white mask at `fillScale()` (black, `lineWidth = max(2.5, (width + 1.5) * scale)`, round caps
//!   and joins — tiny-skia here, a 2D canvas there); a 4-neighbour flood from the press marks the
//!   region (`blocked` = any channel below 180), which becomes `[y, x1, x2, h]` spans in board px.
//!   The mask raster is a MODEL input (where the fill stops), not presented pixels: canvas and
//!   tiny-skia anti-aliasing can disagree by a pixel at a line's edge, i.e. a span may differ by one
//!   mask cell (~2.5-3.6 board px) from 1.5.26's at the boundary.
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke as SkStroke, Transform};

use super::{Chalk, Stroke, WINDOW_MS};

/// `UNDO_CAP` / `LITE_UNDO_CAP` (`chalkboard.js:2`).
pub const UNDO_CAP: usize = 6;
pub const LITE_UNDO_CAP: usize = 3;
/// `FILL_MAX_SPANS` / `LITE_FILL_MAX_SPANS` (`:2`).
pub const FILL_MAX_SPANS: usize = 980;
pub const LITE_FILL_MAX_SPANS: usize = 520;
/// The Balanced tier's flood-mask cell budget (`floodFillSpans`, `:105-106`).
///
/// 1.5.26 refused the fill when the mask exceeded 480,000 cells; at the LARGEST shipped viewport
/// (1920x1080: the board is 1882x907, `fill_scale` 0.56 → a 1054x508 = 535,432-cell mask) its own
/// base-profile grid was over that cap, so Fill only ever worked on the Lite tier — a 1.5.26 quirk.
/// D51 (owner): quirks are FIXED and no functionality is lost, so the cap covers that mask with
/// headroom. Bounded by construction: the mask is a `4 x cells` RGBA pixmap plus one `seen` byte per
/// cell, and the BFS queue holds at most one `usize` per visited cell — 640,000 cells is
/// 2.56 MB + 0.64 MB + at most 5.12 MB, and only for the duration of one `fillAt`.
pub const FILL_MAX_CELLS: usize = 640_000;
const DAY: i64 = 86_400_000;

/// `cloneState()` — the board and a deep copy of its strokes.
#[derive(Clone, Debug, PartialEq)]
pub struct Snap {
    pub board: String,
    pub strokes: Vec<Stroke>,
}

impl Chalk {
    pub fn snap(&self) -> Snap { Snap { board: self.board.clone(), strokes: self.strokes.clone() } }

    /// `sameState(a, b)` (`:35`), field for field.
    pub(crate) fn same_as(&self, b: &Snap) -> bool {
        self.board == b.board && self.strokes.len() == b.strokes.len()
            && self.strokes.iter().zip(&b.strokes).all(|(x, y)| x.id == y.id && x.tool == y.tool && x.color == y.color
                && x.persistent == y.persistent && x.expires_at == y.expires_at && x.opacity == y.opacity
                && x.pts.len() == y.pts.len() && x.spans.len() == y.spans.len())
    }

    fn undo_cap(&self) -> usize { if self.lite { LITE_UNDO_CAP } else { UNDO_CAP } }

    /// `pushSnapshot(before, cloneState(), msg, true)`. True = an edit was recorded (save it).
    pub fn push_snapshot(&mut self, before: Snap, msg: &str) -> bool {
        let after = self.snap();
        self.undo.push((before, after));
        while self.undo.len() > self.undo_cap() { self.undo.remove(0); }
        self.redo.clear();
        if !msg.is_empty() { self.status = msg.into() }
        true
    }

    /// `restoreState(st)` (`:39`).
    fn restore(&mut self, st: Snap) {
        self.board = super::norm_board(&st.board);
        self.strokes = st.strokes;
        self.sync_next_id();
        self.clear_selection();
        self.settle_all();
    }

    /// `undo()` (`:40`). True = the board changed.
    pub fn undo(&mut self) -> bool {
        let Some(a) = self.undo.pop() else { self.status = "Nothing to undo".into(); return false };
        self.redo.push(a.clone());
        while self.redo.len() > self.undo_cap() { self.redo.remove(0); }
        self.restore(a.0);
        self.status = "Undone".into();
        true
    }

    /// `redo()` (`:41`).
    pub fn redo(&mut self) -> bool {
        let Some(a) = self.redo.pop() else { self.status = "Nothing to redo".into(); return false };
        self.undo.push(a.clone());
        while self.undo.len() > self.undo_cap() { self.undo.remove(0); }
        self.restore(a.1);
        self.status = "Redone".into();
        true
    }

    /// `hit(p, r)` (`:128`): the index of the NEAREST stroke within `r`.
    pub fn nearest(&self, p: [f64; 2], r: f64) -> Option<usize> {
        let mut best = None;
        let mut bd = r;
        for (k, s) in self.strokes.iter().enumerate() {
            let b = s.bounds();
            if p[0] < b[0] - bd || p[0] > b[2] + bd || p[1] < b[1] - bd || p[1] > b[3] + bd { continue }
            if s.tool == "fill" {
                // `hitFill` (`:130`): inside any span (its bbox padded by 1)
                let inside = p[0] >= b[0] - 1.0 && p[0] <= b[2] + 1.0 && p[1] >= b[1] - 1.0 && p[1] <= b[3] + 1.0
                    && s.spans.iter().any(|sp| p[1] >= sp[0] && p[1] <= sp[0] + sp[3].max(0.5) && p[0] >= sp[1] && p[0] <= sp[2]);
                if inside { best = Some(k) }
                continue;
            }
            for i in 0..s.pts.len() {
                let d = if i == 0 { ((p[0] - s.pts[0][0]).powi(2) + (p[1] - s.pts[0][1]).powi(2)).sqrt() } else { dist_seg(p, s.pts[i - 1], s.pts[i]) };
                if d < bd { bd = d; best = Some(k) }
            }
        }
        best
    }

    /// `clearSelection(false)` (`:135`).
    pub fn clear_selection(&mut self) {
        if self.selected.take().is_some() { self.settle_all() }
    }

    /// The selected stroke (`selectedStroke`, `:134`).
    pub fn selected_stroke(&self) -> Option<&Stroke> {
        let id = self.selected?;
        self.strokes.iter().find(|s| s.id == id)
    }

    /// `selectAt(p)` (`:133`).
    pub fn select_at(&mut self, p: [f64; 2]) {
        self.clear_confirm = false;
        match self.nearest(p, 30.0) {
            None => { self.clear_selection(); self.status = "No stroke selected".into() }
            Some(i) => {
                self.selected = Some(self.strokes[i].id);
                self.settle_all();
                self.status = if self.strokes[i].persistent { "Persistent stroke" } else { "Temporary stroke" }.into();
            }
        }
    }

    /// The Edit actions row for the selection (`showActions`, `:154-159`): `(label, tag)` pairs.
    pub fn edit_actions(&self) -> Option<(&'static str, Vec<(String, String)>)> {
        let st = self.selected_stroke()?;
        let mut v: Vec<(String, String)> = Vec::new();
        if st.persistent {
            v.push(("Unpin".into(), "edit:unpin".into()));
        } else {
            v.push(("Pin".into(), "edit:pin".into()));
            for d in 1..=3 { v.push((format!("+{d}d"), format!("edit:+{d}d"))); }
        }
        v.push(("Delete".into(), "edit:delete".into()));
        v.push(("Done".into(), "edit:done".into()));
        Some((if st.persistent { "Persistent" } else { "Temporary" }, v))
    }

    /// One Edit action (`mutateSelected` / Delete / Done). True = the board changed (save it).
    pub fn edit_action(&mut self, tag: &str, now: i64) -> bool {
        let Some(id) = self.selected else { return false };
        let before = self.snap();
        let Some(i) = self.strokes.iter().position(|s| s.id == id) else { self.clear_selection(); return false };
        let msg = match tag {
            "edit:done" => { self.clear_selection(); self.status.clear(); return false }
            "edit:delete" => {
                self.strokes.remove(i);
                self.clear_selection();
                self.settle_all();
                return self.push_snapshot(before, "Deleted");
            }
            "edit:pin" => { let s = &mut self.strokes[i]; s.persistent = true; s.expires_at = 0; "Pinned".to_string() }
            "edit:unpin" => { let s = &mut self.strokes[i]; s.persistent = false; s.expires_at = now + 2 * DAY; "Unpinned".to_string() }
            t => {
                let Some(d) = t.strip_prefix("edit:+").and_then(|d| d.strip_suffix('d')).and_then(|d| d.parse::<i64>().ok()) else { return false };
                let s = &mut self.strokes[i];
                s.persistent = false;
                s.expires_at = now + d * DAY;
                format!("Extended +{d}d")
            }
        };
        self.settle_all();
        self.push_snapshot(before, &msg)
    }

    fn fill_scale(&self, w: f64, h: f64) -> f64 {
        let area = w.max(1.0) * h.max(1.0);
        if self.lite { if area > 1_400_000.0 { 0.28 } else { 0.40 } } else if area > 1_800_000.0 { 0.46 } else { 0.56 }
    }

    /// `fillAt(p)` (`:107`). True = a fill was added (save it).
    pub fn fill_at(&mut self, p: [f64; 2]) -> bool {
        let can_add = self.strokes.len() < self.cap() || self.strokes.iter().any(|s| !s.persistent);
        if !can_add { self.status = "Board full — clear or pin fewer strokes".into(); return false }
        let (w, h) = (self.board_rect[2], self.board_rect[3]);
        let spans = match flood_spans(&self.strokes, p, w, h, self.fill_scale(w, h), self.lite) {
            Ok(s) if !s.is_empty() => s,
            Ok(_) => return false,
            Err(m) => { self.status = m.into(); return false }
        };
        let before = self.snap();
        let id = self.next_id;
        self.next_id += 1;
        let now = self.now_ms();
        let st = Stroke {
            id, tool: "fill".into(), color: self.color.clone(), w: self.width, pts: vec![p, [p[0] + 0.1, p[1] + 0.1]],
            persistent: false, created_at: now, expires_at: now + WINDOW_MS, spans,
            opacity: Some(if self.color == "auto" { 0.24 } else { 0.42 }),
        };
        while self.strokes.len() >= self.cap() {
            match self.strokes.iter().position(|s| !s.persistent) { Some(i) => { self.strokes.remove(i); } None => break }
        }
        self.strokes.push(st);
        self.settle_all();
        self.push_snapshot(before, "Area filled")
    }
}

/// `floodFillSpans(seed)` (`:105-106`). `Err` carries the exact status line 1.5.26 paints.
pub fn flood_spans(strokes: &[Stroke], seed: [f64; 2], w: f64, h: f64, scale: f64, lite: bool) -> Result<Vec<[f64; 4]>, &'static str> {
    let (cw, ch) = (((w * scale).round() as i64).max(1) as usize, ((h * scale).round() as i64).max(1) as usize);
    let max_cells = if lite { 300_000 } else { FILL_MAX_CELLS };
    if cw * ch > max_cells { return Err("Fill skipped — area too large") }
    let mut pm = Pixmap::new(cw as u32, ch as u32).ok_or("Fill skipped — area too large")?;
    pm.fill(tiny_skia::Color::WHITE);
    let mut paint = Paint::default();
    paint.set_color_rgba8(0, 0, 0, 255);
    paint.anti_alias = true;
    for st in strokes.iter().filter(|s| s.tool != "fill" && !s.pts.is_empty()) {
        let mut pb = PathBuilder::new();
        pb.move_to((st.pts[0][0] * scale) as f32, (st.pts[0][1] * scale) as f32);
        for q in &st.pts[1..] { pb.line_to((q[0] * scale) as f32, (q[1] * scale) as f32); }
        if st.pts.len() == 1 { pb.line_to(((st.pts[0][0] + 0.2) * scale) as f32, ((st.pts[0][1] + 0.2) * scale) as f32); }
        let Some(path) = pb.finish() else { continue };
        let sk = SkStroke { width: (2.5f64).max((st.width() + 1.5) * scale) as f32, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
        pm.stroke_path(&path, &paint, &sk, Transform::identity(), None);
    }
    let data = pm.data();
    let blocked = |i: usize| { let o = i * 4; data[o] < 180 || data[o + 1] < 180 || data[o + 2] < 180 };
    let sx = ((seed[0] * scale).floor() as i64).clamp(0, cw as i64 - 1) as usize;
    let sy = ((seed[1] * scale).floor() as i64).clamp(0, ch as i64 - 1) as usize;
    let total = cw * ch;
    let start = sy * cw + sx;
    if blocked(start) { return Err("Tap inside an enclosed area, not on a line") }
    let mut seen = vec![false; total];
    let mut queue = Vec::with_capacity(4096);
    queue.push(start);
    seen[start] = true;
    let (mut head, mut count) = (0usize, 0usize);
    let (mut minx, mut maxx, mut miny, mut maxy) = (sx, sx, sy, sy);
    while head < queue.len() {
        let i = queue[head];
        head += 1;
        let (x, y) = (i % cw, i / cw);
        count += 1;
        minx = minx.min(x); maxx = maxx.max(x); miny = miny.min(y); maxy = maxy.max(y);
        let mut visit = |n: usize| if !seen[n] && !blocked(n) { seen[n] = true; queue.push(n); };
        if x > 0 { visit(i - 1) }
        if x < cw - 1 { visit(i + 1) }
        if y > 0 { visit(i - cw) }
        if y < ch - 1 { visit(i + cw) }
    }
    if count < 3 { return Err("Fill area too small") }
    if count as f64 > total as f64 * 0.88 { return Err("Fill needs a more enclosed area") }
    let inv = 1.0 / scale;
    let r1 = |v: f64| (v * 10.0).round() / 10.0;
    let mut spans = Vec::new();
    for y in miny..=maxy {
        let mut x = minx;
        while x <= maxx {
            while x <= maxx && !seen[y * cw + x] { x += 1; }
            if x > maxx { break }
            let x1 = x;
            while x <= maxx && seen[y * cw + x] { x += 1; }
            if x > x1 { spans.push([r1(y as f64 * inv), r1(x1 as f64 * inv), r1(x as f64 * inv), r1(inv)]); }
        }
    }
    Ok(reduce_spans(spans, if lite { LITE_FILL_MAX_SPANS } else { FILL_MAX_SPANS }))
}

/// `reduceFillSpans(spans, max)` (`:104`).
fn reduce_spans(spans: Vec<[f64; 4]>, max: usize) -> Vec<[f64; 4]> {
    if spans.len() <= max { return spans }
    let step = spans.len().div_ceil(max);
    let mut out = Vec::with_capacity(max + 1);
    let mut i = 0;
    while i < spans.len() {
        let mut a = spans[i];
        let mut last = a;
        for j in 1..step { if i + j < spans.len() { last = spans[i + j] } }
        let l0 = if last[0] != 0.0 { last[0] } else { a[0] };
        let l3 = if last[3] != 0.0 { last[3] } else if a[3] != 0.0 { a[3] } else { 1.0 };
        a[3] = (l0 + l3) - a[0];
        out.push(a);
        i += step;
    }
    out
}

/// `distSeg(p, a, b)`.
pub(crate) fn dist_seg(p: [f64; 2], a: [f64; 2], b: [f64; 2]) -> f64 {
    let (vx, vy) = (b[0] - a[0], b[1] - a[1]);
    let (wx, wy) = (p[0] - a[0], p[1] - a[1]);
    let c = vx * vx + vy * vy;
    let mut t = if c != 0.0 { (wx * vx + wy * vy) / c } else { 0.0 };
    t = t.clamp(0.0, 1.0);
    ((p[0] - (a[0] + t * vx)).powi(2) + (p[1] - (a[1] + t * vy)).powi(2)).sqrt()
}
