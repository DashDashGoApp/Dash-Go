//! F9-osk-host — the composition that makes the live keyboard real: an app mounted through the F8
//! shell (`kiosk::apps::open_shell_with`), its body's fields painted by `textfield_paint`, the
//! `#osk` panel appended ABOVE them, and one tap router that keeps 1.5.26's precedence.
//!
//! ## Precedence (`popup-overlays.js` + `#osk`'s own CSS)
//! 1. The keyboard's own panel wins every tap inside it: `#osk{position:fixed;bottom:0;z-index:
//!    10020}` (`messages-osk.css:35-42`) sits above every app panel, so a cap can never be
//!    shadowed by the app's body. A tap on a cap is a key press, always.
//! 2. Otherwise a tap on a FIELD focuses that field and retargets the keyboard to it (`showOSKFor`
//!    is called by the field's own `focus`/`click` handler, `control-content-osk.js:97-98`;
//!    `_oskTarget.classList.remove("oskfocus")` on the previous one, `shared-osk.js:187`).
//! 3. Otherwise the tap DISMISSES the keyboard: a capture-phase `click` anywhere outside `#osk`
//!    (with the 1.5.26 exemptions) runs `hideOSK()` (`:88-99`). Taps inside the same household app
//!    host are exempt in 1.5.26 — there is no household host here, so the plain rule stands.
//! 4. A tap outside the app panel is the slot's business (`OverlaySlot`), not this module's.
//!
//! ## Keeping the field visible (`showOSKFor`'s scroll anchor, :203-206)
//! 1.5.26 pads the host with `--osk-h` and calls `scrollIntoView({block:"center"})` 40 ms later;
//! the kiosk has no such API, so the effect is computed directly: the body port gains `osk_h + 24`
//! of scrollable height (`messages-osk.css:12` for `#ctrlpage-content` — the closest host rule),
//! and the scroll offset centres the field's box inside the part of the port the keyboard does not
//! cover. [`OskHost::reveal`] is that computation, and it is pure geometry, so a test can assert
//! the field's painted box clears the panel's top edge.
use std::cell::RefCell;
use std::sync::Arc;

use crate::kiosk::apps::{self, AppBody};
use crate::kiosk::overlay::{OverlayKind, OverlaySlot};
use crate::kiosk::osk_live::{Edit, OskLive};
use crate::kiosk::popscroll::{self, ScrollBox};
use crate::kiosk::textfield::TextField;
use crate::layout::osk_geom::OskGeom;
use crate::render::scene::Item;
use crate::render::Replay;
use crate::scene_build::hit::{BodyPaint, Hit};

use super::apps::demo;

/// The host pad a keyboard-open body gains, in px: `#ctrlpage-content.osk-open`'s
/// `calc(var(--osk-h) + 24px)` minus the 24 that is this module's own bottom inset.
pub const HOST_PAD: f64 = 24.0;

/// What a tap did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TapOut {
    /// Nothing changed (a tap on chrome).
    None,
    /// The keyboard opened / retargeted / closed.
    Osk,
    /// The field's value changed (the body must be rebuilt — this host already did).
    Edited,
    /// A submit fired; the (field, value) pair is in `submits`.
    Submitted,
    /// The tap landed on one of the body's own tappable boxes: `hits[i]` (the app decides).
    Hit(usize),
    /// The tap was outside the app panel (the slot would close the app).
    Outside,
}

/// One app + its fields + the live keyboard, composed into a frame.
pub struct OskHost {
    pub fields: Vec<TextField>,
    pub osk: OskLive,
    pub scroll: ScrollBox,
    /// F25-4: the ACTIVE theme slug the shell paints from (empty = `basic`).
    pub theme: String,
    /// The app panel (the slot's tap-outside box).
    pub panel: [f64; 4],
    /// The body port (`[x, y, w, h]`, screen px) — `ScrollBox::body`.
    pub body: [f64; 4],
    /// The content-space box of every field, in tap order.
    pub boxes: Vec<[f64; 4]>,
    /// Every tappable box the body painted last frame (content space, the app's own tags).
    pub hits: Vec<Hit>,
    /// The keyboard geometry of the last frame (None while closed).
    pub geom: Option<OskGeom>,
    /// Every submit the engine fired, in order.
    pub submits: Vec<(usize, String)>,
    pub vp: (f64, f64),
    pub profile: String,
    /// The registry entry whose shell this host mounts (the demo's private app, or a launcher app).
    pub app: &'static crate::kiosk::apps::App,
    /// The last composed display list (shell + body, scrolled, then the keyboard on top).
    pub items: Vec<Arc<Item>>,
    base_content_h: f64,
    /// A body rebuild counter: proves the frame really re-ran after an edit.
    pub builds: u32,
}

impl OskHost {
    /// A host over the demo body (one input + one textarea) at `(vw, vh)`.
    pub fn demo(vp: (f64, f64), profile: &str) -> OskHost { OskHost::over(&demo::DEMO, demo::fields(), vp, profile) }

    /// A host over `app`'s shell at `(vw, vh)` with `fields` as its body's inputs.
    pub fn over(app: &'static crate::kiosk::apps::App, fields: Vec<TextField>, vp: (f64, f64), profile: &str) -> OskHost {
        OskHost {
            fields,
            osk: OskLive::new(),
            scroll: ScrollBox { body: [0.0; 4], content_h: 0.0, base: 0.0, offset: 0.0, key: String::new() },
            panel: [0.0; 4],
            body: [0.0; 4],
            boxes: Vec::new(),
            hits: Vec::new(),
            geom: None,
            submits: Vec::new(),
            vp,
            profile: profile.to_string(),
            // F25-4's single theme source: the ACTIVE slug; empty = `basic` (an unknown slug
            // resolves to it), which is exactly the paint the committed `osk` captures record.
            theme: String::new(),
            app,
            items: Vec::new(),
            base_content_h: 0.0,
            builds: 0,
        }
    }

    /// Compose one frame: the F8 shell + this body (through `apps::open_shell_with`), scrolled by
    /// the port's live offset, with the keyboard appended last when it is open.
    pub fn frame(&mut self, rp: &mut Replay) -> Vec<Arc<Item>> {
        let fields = self.fields.clone();
        self.frame_with(rp, &mut |key, r, rp| {
            let d = demo::body(key, r, &fields, rp);
            BodyPaint { items: d.items, content_h: d.content_h, hits: Vec::new(), fields: d.boxes }
        })
    }

    /// Compose one frame over an ARBITRARY app body: `build` is handed the shell's body key and
    /// port rect and returns the painted body, its hits and its field boxes. This is the seam the
    /// live loop uses for every open app (`kiosk::app_route`); [`OskHost::frame`] is the demo body
    /// on top of it, so the demo's proven behaviour and a shipping app's frame cannot diverge.
    pub fn frame_with(&mut self, rp: &mut Replay, build: &mut dyn FnMut(&str, [f64; 4], &mut Replay) -> BodyPaint) -> Vec<Arc<Item>> {
        let boxes: RefCell<Vec<[f64; 4]>> = RefCell::new(Vec::new());
        let hits: RefCell<Vec<Hit>> = RefCell::new(Vec::new());
        let content: RefCell<f64> = RefCell::new(0.0);
        let mut slot = OverlaySlot::new();
        let (vp, profile) = (self.vp, self.profile.clone());
        {
            let mut bb = |key: &str, r: [f64; 4], rp: &mut Replay| -> AppBody {
                let d = build(key, r, rp);
                *boxes.borrow_mut() = d.fields;
                *hits.borrow_mut() = d.hits;
                *content.borrow_mut() = d.content_h;
                AppBody { items: d.items, content_h: d.content_h }
            };
            // The registry entry for the app the host was mounted over is the caller's; the demo
            // path keeps the F9 witness app.
            let _ = apps::open_shell_with(&mut slot, self.app, vp, profile.as_str(), &self.theme, Some(&mut bb), rp);
        }
        let Some(ov) = slot.active() else { return Vec::new() };
        assert_eq!(ov.kind(), OverlayKind::App, "the host mounts an app shell");
        let (base_items, panel) = (ov.items().to_vec(), ov.rect());
        let (body, key, built_h) = match ov.scroll() {
            Some(s) => (s.body, s.key.clone(), s.content_h),
            None => ([0.0; 4], String::new(), 0.0),
        };
        self.panel = panel;
        self.body = [body[0] as f64, body[1] as f64, body[2] as f64, body[3] as f64];
        self.boxes = boxes.into_inner();
        self.hits = hits.into_inner();
        self.base_content_h = built_h as f64;

        // The keyboard's height, measured from its own geometry: `--osk-h` with its `|| 300`
        // fallback (`shared-osk.js:179-185`).
        let osk_open = self.osk.is_open();
        let (osk_items, geom, osk_top) = if osk_open {
            let t = self.osk.tree();
            let (items, g) = crate::scene_build::build_osk_panel_themed(self.vp.0, self.vp.1, &t, "html[0]>body[0]", &self.theme, rp);
            let top = g.panel_app.y as f64 / 64.0;
            (items, Some(g), Some(top))
        } else {
            (Vec::new(), None, None)
        };

        // The port: `--osk-h` pushed onto the scrollable content while the keyboard is up, so the
        // last field can always be scrolled clear of the panel.
        self.scroll.body = body;
        self.scroll.key = key;
        self.scroll.base = 0.0;
        self.scroll.content_h = if osk_open {
            (self.base_content_h + geom.as_ref().map_or(0.0, |g| g.osk_h_px as f64) + HOST_PAD) as f32
        } else {
            self.base_content_h as f32
        };
        if !osk_open {
            // A closed keyboard does not rewind the body: `scrollTop` simply clamps to the new
            // extents (`Element::scrollTop`'s own rule), so a scrolled app stays where it was.
            let keep = self.scroll.offset;
            self.scroll.set(keep);
        } else if let Some(t) = osk_top {
            self.reveal_with(t);
        }
        self.geom = geom;

        let mut out = popscroll::painted(&base_items, Some(&self.scroll));
        out.extend(osk_items); // precedence: the keyboard paints last, i.e. on top
        self.items = out.clone();
        self.builds += 1;
        out
    }

    /// Repaint after an edit. The DEMO body owns its own rebuild (the F9 witness asserts the build
    /// counter moves on every key), while a shipped app's body depends on state its `Session` owns
    /// — there the session repaints, and this is deliberately a no-op.
    fn repaint_after_edit(&mut self, rp: &mut Replay) {
        if std::ptr::eq(self.app, &demo::DEMO) {
            self.frame(rp);
        }
    }

    /// `scrollHeight` without the keyboard's `--osk-h` pad (the app body's own content height).
    pub fn base_content_h(&self) -> f64 { self.base_content_h }

    /// The keyboard panel's top edge in screen px, for the last frame.
    pub fn osk_top(&self) -> Option<f64> { self.geom.as_ref().map(|g| g.panel_app.y as f64 / 64.0) }

    /// A field's box as painted (`content + dy`, clipped to the port by the painter).
    pub fn field_box_screen(&self, i: usize) -> [f64; 4] {
        let mut r = self.boxes[i];
        r[1] += self.scroll.dy() as f64;
        r
    }

    /// Centre the focused field in the part of the port the keyboard leaves visible.
    fn reveal_with(&mut self, osk_top: f64) {
        let Some(i) = self.osk.target else { return };
        let Some(r) = self.boxes.get(i).copied() else { return };
        let band_bottom = (self.body[1] + self.body[3]).min(osk_top);
        let band = (band_bottom - self.body[1]).max(1.0);
        let centre = r[1] + r[3] / 2.0;
        self.scroll.set((centre - band / 2.0) as f32);
    }

    /// Focus field `i` and open the keyboard on it (`showOSKFor`'s two callers: `focus` and a
    /// stopped-propagation `click`).
    pub fn focus_field(&mut self, i: usize, now_ms: i64, rp: &mut Replay) {
        if i >= self.fields.len() {
            return;
        }
        for (j, f) in self.fields.iter_mut().enumerate() {
            f.focused = j == i;
        }
        let mut f = self.fields[i].clone();
        self.osk.open_for(i, &mut f, now_ms);
        self.fields[i] = f;
        let _ = rp;
    }

    /// A tap at `(x, y)` — the precedence rules in the module docs, in order.
    pub fn tap(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        // 1. The keyboard's own caps.
        if let (true, Some(g)) = (self.osk.is_open(), self.geom.clone())
            && let Some(k) = crate::scene_build::key_at(&g, x, y) {
                let Some(tok) = crate::kiosk::osk_live::token_of(k) else { return TapOut::None };
                let Some(i) = self.osk.target else { return TapOut::None };
                let mut f = self.fields[i].clone();
                let e = self.osk.press(&tok, &mut f, now_ms);
                self.fields[i] = f;
                return match e {
                    Edit::Changed | Edit::Newline => {
                        self.repaint_after_edit(rp);
                        TapOut::Edited
                    }
                    Edit::Hide | Edit::Submit => {
                        if e == Edit::Submit {
                            self.submits.push((i, self.fields[i].value().to_string()));
                            self.repaint_after_edit(rp);
                            TapOut::Submitted
                        } else {
                            self.fields[i].focused = false;
                            self.repaint_after_edit(rp);
                            TapOut::Osk
                        }
                    }
                    Edit::Idle => {
                        self.repaint_after_edit(rp); // SHIFT/LAYER changed: the caps' labels move
                        TapOut::Osk
                    }
                };
            }
        // 2. A field: focus it and place the caret where the tap landed.
        if let Some(i) = self.field_at(x, y) {
            let r = self.field_box_screen(i);
            let (sans, _) = crate::render::fontpresets::preset_stacks("default");
            let px = 17.0f32;
            self.focus_field(i, now_ms, rp);
            let line = ((y - r[1]) / 20.0).max(0.0) as usize;
            let mut f = self.fields[i].clone();
            if f.multiline {
                f.set_caret_line(line);
            }
            let x_local = (x - (r[0] + 1.0 + 14.0)) as f32;
            let ci = crate::kiosk::textfield::caret_at_x(&f, rp, sans, 700, px, 0.0, x_local);
            f.set_caret(ci);
            self.fields[i] = f;
            self.repaint_after_edit(rp);
            return TapOut::Osk;
        }
        // 2b. A tappable box the body painted: the app's own handler decides what it means. This
        //     is the generic seam (`kiosk::app_route`) — the press is answered from the picture.
        if let Some(i) = self.hit_at(x, y) {
            return TapOut::Hit(i);
        }
        // 3. Anywhere else: the keyboard closes.
        if self.osk.is_open() {
            if let Some(i) = self.osk.target {
                self.fields[i].focused = false;
            }
            self.osk.close();
            self.repaint_after_edit(rp);
            return TapOut::Osk;
        }
        // 4. Outside the panel → the slot's business.
        let p = self.panel;
        if x < p[0] || y < p[1] || x >= p[0] + p[2] || y >= p[1] + p[3] {
            return TapOut::Outside;
        }
        TapOut::None
    }

    /// The index of the body HIT at a screen point (`hits` are content-space: the painted box is
    /// `content + dy`, exactly as `field_box_screen` maps a field).
    pub fn hit_at(&self, x: f64, y: f64) -> Option<usize> {
        let dy = self.scroll.dy() as f64;
        let limit = self.osk_top().map_or(self.body[1] + self.body[3], |t| (self.body[1] + self.body[3]).min(t));
        self.hits.iter().position(|h| {
            let r = [h.rect[0], h.rect[1] + dy, h.rect[2], h.rect[3]];
            x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] && y < limit
        })
    }

    /// The field index a screen point lands on (only visible parts of a field are tappable: a field
    /// scrolled under the keyboard's panel is not).
    pub fn field_at(&self, x: f64, y: f64) -> Option<usize> {
        let limit = self.osk_top().map_or(self.body[1] + self.body[3], |t| (self.body[1] + self.body[3]).min(t));
        (0..self.boxes.len()).find(|&i| {
            let r = self.field_box_screen(i);
            x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] && y < limit
        })
    }

    /// `Escape` (and the household apps' own close paths): the keyboard goes first.
    pub fn escape(&mut self, rp: &mut Replay) -> bool {
        if self.osk.is_open() {
            if let Some(i) = self.osk.target {
                self.fields[i].focused = false;
            }
            self.osk.close();
            self.repaint_after_edit(rp);
            return true;
        }
        false
    }

    /// `Done`/`hide` by token (the app's own button, not a key press).
    pub fn done(&mut self, rp: &mut Replay) -> bool {
        if self.osk.is_open() {
            if let Some(i) = self.osk.target {
                self.fields[i].focused = false;
            }
            self.osk.close();
            self.repaint_after_edit(rp);
            return true;
        }
        false
    }

    /// A held ⌫: start, tick, end — each pass repaints only when the value moved.
    pub fn hold_start(&mut self, now_ms: i64, rp: &mut Replay) -> TapOut {
        let Some(i) = self.osk.target else { return TapOut::None };
        let mut f = self.fields[i].clone();
        let e = self.osk.hold_start("⌫", &mut f, now_ms);
        self.fields[i] = f;
        if e == Edit::Changed {
            self.repaint_after_edit(rp);
            TapOut::Edited
        } else {
            TapOut::None
        }
    }

    pub fn hold_tick(&mut self, now_ms: i64, rp: &mut Replay) -> u32 {
        let Some(i) = self.osk.target else { return 0 };
        let mut f = self.fields[i].clone();
        let n = self.osk.hold_tick(now_ms, &mut f);
        self.fields[i] = f;
        if n > 0 {
            self.repaint_after_edit(rp);
        }
        n
    }
}
