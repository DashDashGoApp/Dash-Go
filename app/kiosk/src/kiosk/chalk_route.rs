//! F17 — the CHALKBOARD's live-loop methods (kept out of `app_route.rs` for the 400-line guard).
//!
//! `openChalkboard` (`chalkboard.js:194`): GET `/api/chalkboard` — a success switches the board to
//! PERSISTENT mode; a failure leaves it scratch (1.5.26's `catch` → `resetScratch()`), which is what
//! `Chalk::open(None, …)` models. Writes are the TOKEN route `POST /api/chalkboard`
//! (`http_routes_post.go:182`), so they go through F10's [`AuthClient`]; a locked answer paints
//! "Unlock Dashboard Control to save" (`chalkboard.js:189`).
//!
//! The surface is 1.5.26's OWN root, not the shared app shell: `#chalkboard` is created in JS and
//! appended to `body` (`:42,55`), so the session paints the root, panel, head, board and foot itself
//! (`scene_build::chalk`) and the slot's panel is the whole viewport.
//!
//! Pointer: `chalk_down`/`chalk_move`/`chalk_up` are 1.5.26's `down`/`move`/`up` (`:125-127`) with
//! `pt()`'s board-local clamp (`:65`). `kiosk::app_input` feeds them from the frame loop's drag
//! seam; an append returns only the new segment's bbox, so a live stroke repaints bbox-only.
use crate::data::auth::AuthClient;
use crate::kiosk::app_route::Session;
use crate::kiosk::apps::chalk::{paint_color, Chalk};
use crate::kiosk::apps::lists::ListsApp;
use crate::data::todo_api::HttpTodo;
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::render::Replay;
use crate::scene_build::chalk as body;

/// `S.bandT = setInterval(fadePass, 5*60000)` (`chalkboard.js:168`).
const FADE_EVERY_MS: i64 = 5 * 60_000;

impl Session {
    /// `openChalkboard` — load the saved board, then paint it. The slot's rect is the viewport: the
    /// root is `position:fixed;inset:0` (`chalkboard.css:2`).
    pub fn open_chalk(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        let app = crate::kiosk::apps::by_id(id)?;
        let port = port?;
        let payload = crate::data::http::get(port, "/api/chalkboard", 4 * 1024 * 1024).ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        // D52: the board paints the Balanced caps/tolerances (the Lite cap set is gone).
        let lite = false;
        // FX38: the board runs on the WALL clock (strokes persist epoch `createdAt`/`expiresAt`),
        // and `openBoard` runs `fadePass` once (`chalkboard.js:168`).
        let now = crate::kiosk::chalk_save::epoch_ms();
        let mut chalk = Chalk::open(payload.as_ref(), [0.0, 0.0, vp.0, vp.1], lite, now);
        chalk.fade(now);
        chalk.last_fade = now;
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session {
            app, lists, wheel: None, wheel_body: None, family: None, family_body: None,
            chalk: Some(chalk), maint: None, maint_body: None, routines: None, routines_body: None, auth: Some(AuthClient::new(port)), port: Some(port), host,
            items: Vec::new(), builds: 0, field_sig: String::new(), panel, drag: Default::default(), control: None, control_build: None, theme: String::new(),
        };
        s.rebuild(rp);
        Some(s)
    }

    /// The surface build for the current drawing state; also refreshes the BOARD rect the pointer
    /// coordinates are clamped against (`pt()`, `:65`) and the hit list a press is answered from.
    pub(crate) fn rebuild_chalk(&mut self, rp: &mut Replay) {
        let (w, h, profile) = (self.host.vp.0, self.host.vp.1, self.host.profile.clone());
        let Some(c) = self.chalk.as_ref() else { return };
        let b = body::build_themed(c, w, h, &profile, &self.theme, rp);
        // FX38: keep the board svg's raster resident while the board is open (it is ~7 MB, seven
        // times the default svg budget, and a miss re-rasters every committed stroke).
        crate::kiosk::app_input::raise_svg_budget(rp, (b.board[2].ceil() * b.board[3].ceil() * 4.0) as usize);
        if let Some(c) = self.chalk.as_mut() { c.board_rect = b.board; c.drag_due = false; }
        self.host.panel = [0.0, 0.0, w, h];
        // The hit reach runs to the screen edge: the foot's buttons live BELOW the board, and
        // 1.5.26 has no scroll port here (the OSK never opens over the chalkboard).
        self.host.body = [0.0, 0.0, w, h];
        self.host.hits = b.hits;
        self.items = b.items;
        self.builds += 1;
    }

    /// A press on the toolbar / footer: tool, colour, board picker, clear and its confirm, or the
    /// close control (`×` → the slot dismisses, `closeChalkboard`, `:169`).
    pub(crate) fn tap_chalk(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        let out = self.host.tap(x, y, now_ms, rp);
        let TapOut::Hit(i) = out else {
            match out {
                TapOut::Edited | TapOut::Osk => self.rebuild(rp),
                _ => {}
            }
            return out;
        };
        let tag = self.host.hits.get(i).map(|h| h.tag.clone()).unwrap_or_default();
        if tag == "close:" { return TapOut::Outside }
        let mut save = false;
        if let Some(c) = self.chalk.as_mut() {
            if let Some(t) = tag.strip_prefix("tool:") { c.set_tool(t) }
            else if let Some(col) = tag.strip_prefix("color:") { c.set_color(col) }
            else if let Some(b) = tag.strip_prefix("board:") { c.set_board(b); save = true }
            else if tag == "clear:temp" { c.clear_temp(); save = true }
            else if tag == "clear:all" { c.request_clear_all() }
            else if tag == "confirm:all" { c.resolve_clear_all(true); save = true }
            else if tag == "confirm:keep" { c.resolve_clear_all(false); }
            // FX38c: `undo()` / `redo()` (`:40-41`) and the Edit row (`showActions`, `:154-159`).
            else if tag == "undo:" { save = c.undo() }
            else if tag == "redo:" { save = c.redo() }
            else if tag.starts_with("edit:") { let now = crate::kiosk::chalk_save::epoch_ms(); save = c.edit_action(&tag, now) }
        }
        if save { self.chalk_save(rp) } else { self.rebuild(rp) }
        TapOut::Edited
    }

    /// `scheduleSave()` (`chalkboard.js:164`): FX38 — the save is DEBOUNCED and runs off the frame
    /// thread (`kiosk::chalk_save`), exactly as 1.5.26 never POSTs on the release itself.
    pub(crate) fn chalk_save(&mut self, rp: &mut Replay) {
        let auth = self.auth.clone();
        if let Some(c) = self.chalk.as_mut() {
            let (now, lite, persist) = (c.now_ms(), c.lite, c.persist);
            c.saver.schedule(now, lite, persist, auth.as_ref());
        }
        self.rebuild(rp);
    }

    /// Test/close seam: run the owed save NOW and wait for its answer (`flush()` + await), then
    /// paint its status line. Production never blocks on this — the frame step polls instead.
    pub fn chalk_flush_now(&mut self, rp: &mut Replay) {
        let auth = self.auth.clone();
        if let Some(c) = self.chalk.as_mut() {
            if let Some(a) = auth.as_ref() { c.saver.auth = Some(a.clone()) }
            let body = c.save_body();
            c.saver.start(c.persist, body);
            if let Some(r) = c.saver.wait() { c.status = crate::kiosk::chalk_save::status_of(&r) }
        }
        self.rebuild(rp);
    }

    /// `down(ev)` (`:125`): a press INSIDE `#cbboard` opens the stroke; anywhere else the press is
    /// not a drag. False = not ours (the press keeps its ordinary tap meaning).
    pub fn chalk_down(&mut self, x: f64, y: f64, touch: bool, now: i64, rp: &mut Replay) -> bool {
        let Some(c) = self.chalk.as_mut() else { return false };
        let r = c.board_rect;
        if x < r[0] || y < r[1] || x >= r[0] + r[2] || y >= r[1] + r[3] { return false }
        let p = local(r, x, y);
        c.set_now(now);
        // FX38c: Fill acts on the PRESS (`down()`, `:125`) — a fill that landed is saved like a stroke.
        let filled = c.pointer_down(p, touch, now);
        if filled { self.chalk_save(rp) } else { self.rebuild(rp) }
        true
    }

    /// `move(ev)` (`:126`): only a point past the threshold appends (2.5 px pointer / 0.7 px touch);
    /// the returned rect is the new segment's bbox in SCREEN space — the only damage the frame takes.
    ///
    /// FX15 (2): the surface build is PARKED ([`Self::flush_drag`], one per frame). The owner's
    /// "way too much lag in the chalkboard drawing" was this line: every accepted move rebuilt the
    /// whole surface AND (through `ov.open`) took a whole-frame repaint, for a damage rect the size
    /// of one segment.
    pub fn chalk_move(&mut self, x: f64, y: f64, now: i64, _rp: &mut Replay) -> Option<[f64; 4]> {
        let c = self.chalk.as_mut()?;
        let r = c.board_rect;
        let p = local(r, x, y);
        c.set_now(now);
        if c.tool == "eraser" {
            // `cur.erase`: the drag erases along its path (`:126`); the 26 px reach is the damage.
            // `move()` (`:126`): the drag's undo snapshot is taken before its FIRST erase.
            if matches!(c.erasing, Some(None)) && c.nearest(p, 26.0).is_some() { c.erasing = Some(Some(c.snap())) }
            if !c.erase_at(p) { return None }
            c.drag_due = true;
            return Some([r[0] + p[0] - 26.0, r[1] + p[1] - 26.0, r[0] + p[0] + 26.0, r[1] + p[1] + 26.0]);
        }
        if !c.pointer_move(p, now) { return None }
        let d = c.damage?;
        c.drag_due = true;
        Some([r[0] + d[0], r[1] + d[1], r[0] + d[2], r[1] + d[3]])
    }

    /// FX15 (2): the frame step's DRAG FLUSH — one surface build for every move the frame collected,
    /// then the open surface's items are swapped in place. True = the loop must recompose (the
    /// loop's display-list diff damages only the items that changed).
    ///
    /// FX38: the same per-frame hook folds rested pending strokes into the board svg, runs the
    /// 5-minute `fadePass` (`chalkboard.js:168`), and adopts / starts the debounced save.
    pub fn flush_drag(&mut self, ov: &mut crate::kiosk::overlay::OverlaySlot, rp: &mut Replay) -> bool {
        let Some(c) = self.chalk.as_mut() else { return false };
        let now = crate::kiosk::chalk_save::epoch_ms();
        let mut due = c.drag_due;
        if c.fold_due(now) { c.settle_all(); due = true; }
        if now - c.last_fade >= FADE_EVERY_MS {
            c.last_fade = now;
            c.set_now(now);
            if c.fade(now) { due = true; }
        }
        let (lite, persist) = (c.lite, c.persist);
        // The payload is built only on the frame a POST actually starts.
        let body = c.saver.due.is_some_and(|d| now >= d).then(|| c.save_body());
        if let Some(r) = c.saver.step(now, lite, persist, move || body.unwrap_or(serde_json::Value::Null)) {
            c.status = crate::kiosk::chalk_save::status_of(&r);
            due = true;
        }
        if !due { return false }
        self.rebuild(rp);
        ov.swap_content(self.overlay());
        true
    }

    /// `up()` (`:127`): simplify + commit, then persist when the board is on the server.
    pub fn chalk_up(&mut self, rp: &mut Replay) -> bool {
        let done = match self.chalk.as_mut() { Some(c) => c.pointer_up(), None => false };
        if done { self.chalk_save(rp); true } else { self.rebuild(rp); false }
    }

    /// `Escape` (`:57`): the clear-all confirm cancels first; otherwise the slot closes the app.
    pub(crate) fn escape_chalk(&mut self, rp: &mut Replay) -> bool {
        let confirm = self.chalk.as_ref().map(|c| c.clear_confirm).unwrap_or(false);
        if !confirm { return false }
        if let Some(c) = self.chalk.as_mut() { c.resolve_clear_all(false); }
        self.rebuild(rp);
        true
    }

    /// The colour the next stroke would paint (`paint(color)`), for a UI witness.
    pub fn chalk_paint(&self) -> String {
        self.chalk.as_ref().map(|c| paint_color(&c.color)).unwrap_or_default()
    }
}

/// `pt(ev)` (`:65`): board-local (`clientX - rect.left`), clamped into the board's own box.
fn local(r: [f64; 4], x: f64, y: f64) -> [f64; 2] {
    [(x - r[0]).clamp(0.0, r[2]), (y - r[1]).clamp(0.0, r[3])]
}
