//! `tap_route` — S5d: the recogniser ROUTER the frame loop feeds input to. It owns one
//! [`TapMachine`] per gesture family and binds it to the element that owns the press start
//! (tap hit-test, S5a), so `bindTap` vs `bindTripleTap` per element — including the 800 ms lane
//! gap — is reproduced without the loop knowing about gestures. [`super::actions`] holds the
//! table itself; this module is only plumbing.
use crate::input::tap::{BindMode, Gesture as TapGestureEvent, TapCtx, TapMachine, TapOptions};
use crate::input::xevents::InputEvent;
use crate::render::Scene;

use super::actions::{TapGesture, triple_gap_ms};
use super::actions_gesture::bind_key;
use super::regions::Region;

// ---- routing: press → owner key → per-target recogniser --------------------------------

/// One press's recogniser. The gesture options depend on the target (single vs triple, and the
/// lane's 800 ms gap), so a machine is created when the press starts, on the element that owns
/// the press start — the native equivalent of `bindTap`/`bindTripleTap` on one element.
pub struct TapRouter {
    ptr: Option<(String, TapMachine)>,
    touch: Option<(String, TapMachine)>,
}

impl Default for TapRouter {
    fn default() -> Self {
        Self::new()
    }
}


impl TapRouter {
    pub fn new() -> TapRouter {
        TapRouter { ptr: None, touch: None }
    }

    fn fired(ev: &InputEvent, m: &mut TapMachine, out: &mut Vec<(String, TapGesture)>, key: &str) {
        // `Gesture::Fired` carries the count AFTER `register` reset it (tap.rs `register` resets
        // then builds the Fired event, so its `count` field is always 0); the `Tap` immediately
        // before it in the same batch holds the real clustering count.
        let mut tap = 0;
        for g in m.handle(ev, &TapCtx::LIVE) {
            match g {
                TapGestureEvent::Tap { count, .. } => tap = count,
                TapGestureEvent::Fired { .. } => {
                    if let Some(k) = TapGesture::from_count(tap) {
                        out.push((key.to_string(), k));
                    }
                }
                _ => {}
            }
        }
    }

    /// Feed one input event; returns every fired `(owner key, gesture)`.
    ///
    /// FX19: a PRESS is hit-tested against the scene as PAINTED — each scroll region's items moved
    /// by its live top (`hitscene::for_tap`) — never the unscrolled list `cur` carries. Built once
    /// per press and only while a region is scrolled (`for_tap` returns None otherwise).
    ///
    /// FX84: the press's owner key comes from [`press_key`], so the weather block is resolved from
    /// its LIVE box (see the module's `#wxnow` note) rather than from whichever item paints last.
    pub fn feed(&mut self, ev: &InputEvent, scene: &Scene, regs: &[Region]) -> Vec<(String, TapGesture)> {
        let pressed = matches!(ev, InputEvent::PointerDown { .. } | InputEvent::TouchBegin { .. });
        let scrolled = pressed.then(|| super::hitscene::for_tap(scene, regs)).flatten();
        let scene = scrolled.as_ref().unwrap_or(scene);
        let mut out = Vec::new();
        match ev {
            InputEvent::PointerDown { x, y, .. } => match press_key(scene, *x, *y) {
                // The binding belongs to the element: a second press on the SAME owner key keeps
                // its tap counter (that is how `bindTripleTap` clusters three presses). A press
                // on another element rebinds; a press on nothing drops the binding. FX18: a triple
                // surface binds on its BOUND element (`bind_key`), not the leaf child hit.
                Some(key) => {
                    if self.ptr.as_ref().is_none_or(|(k, _)| *k != key) {
                        self.ptr = Some((key.clone(), machine(&key, BindMode::Pointer, scene)));
                    }
                    if let Some((k, m)) = self.ptr.as_mut() {
                        let k = k.clone();
                        Self::fired(ev, m, &mut out, &k);
                    }
                }
                None => self.ptr = None,
            },
            InputEvent::PointerUp { .. } | InputEvent::PointerMove { .. } => {
                if let Some((key, m)) = self.ptr.as_mut() {
                    let key = key.clone();
                    Self::fired(ev, m, &mut out, &key);
                }
            }
            InputEvent::TouchBegin { x, y, .. } => match press_key(scene, *x, *y) {
                Some(key) => {
                    if self.touch.as_ref().is_none_or(|(k, _)| *k != key) {
                        self.touch = Some((key.clone(), machine(&key, BindMode::Touch, scene)));
                    }
                    if let Some((k, m)) = self.touch.as_mut() {
                        let k = k.clone();
                        Self::fired(ev, m, &mut out, &k);
                    }
                }
                None => self.touch = None,
            },
            InputEvent::TouchUpdate { .. } | InputEvent::TouchEnd { .. } => {
                if let Some((key, m)) = self.touch.as_mut() {
                    let key = key.clone();
                    Self::fired(ev, m, &mut out, &key);
                }
            }
            _ => {}
        }
        out
    }
}

/// The owner key a PRESS binds to — the element 1.5.26's `bindTap`/`bindTripleTap` attached its
/// listener to, for the point under the finger.
///
/// FX84: the WEATHER BLOCK is resolved from its own LIVE box (`div#wxnow`), never from whichever
/// item happens to paint last at that pixel. The device walk found the radar triple unreachable:
/// the block's height follows its CONTENT (`sidebar_wx::wxnow_box`: 177 px with the rig's weather
/// payload, 108 px with an empty one), while the committed capture's `#wxnow` rect is 175 px — so
/// two landings that the owner made on the same painted block resolved to different elements (the
/// block, then the forecast list's container that starts where the block's own box ends), each
/// press rebinding the recogniser and the count never reaching three. `getBoundingClientRect()`
/// in the DOM is the block's box, so every press inside it is the block's — including the rounding
/// overlap a later sibling box (`div#wx14[1]`, `section#weather[1]`) can cover by a couple of px.
fn press_key(scene: &Scene, x: f64, y: f64) -> Option<String> {
    block_at(scene, x, y).or_else(|| super::regions::hit(scene, x, y).map(|k| bind_key(&k)))
}

/// The weather block's own painted box containing `(x, y)` (`…>section#weather[1]>div#wxnow[0]`,
/// `scene_build::sidebar`) — the dashboard's, never the fit-dock sheet body's copy of the block
/// (that one is reached through `sheet_route`, and its owner chain carries no `section#weather`).
fn block_at(scene: &Scene, x: f64, y: f64) -> Option<String> {
    scene.items.iter().rev().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.contains(">section#weather[") || !o.rsplit('>').next()?.starts_with("div#wxnow[") {
            return None;
        }
        if it.opacity() <= 0.02 {
            return None;
        }
        let [x0, y0, x1, y1] = it.bbox;
        (x >= x0 as f64 && x < x1 as f64 && y >= y0 as f64 && y < y1 as f64).then(|| o.to_string())
    })
}

/// The recogniser for `key`, sized like `getBoundingClientRect()` of the bound element: 1.5.26's
/// `clusterTol()` is max(moveTol, element diagonal) (`tap.js:60-64`), so on `#wxnow` three taps
/// anywhere on the panel cluster. FX18: the router never sized the machine, so the tolerance was
/// the bare 24 px move tolerance and taps on different children never clustered either.
fn machine(key: &str, mode: BindMode, scene: &Scene) -> TapMachine {
    let mut m = TapMachine::new(options_for(key, mode));
    if let Some((w, h)) = element_size(key, scene) {
        m.note_element_size(w, h);
    }
    m
}

/// `elm.getBoundingClientRect()` for the bound element: the element's OWN painted box when it has
/// one, else the UNION of the boxes its descendants paint. FX21: a bare `<span class="moon">`
/// paints no item of its own — only its `moonSVG()` child `<svg>` (`scene_build/chrome.rs`
/// `push_svg`) — so the exact-owner lookup missed it and the moon's cluster radius stayed the bare
/// 24 px `moveTol`. Taps on the 84 px disc land 20-40 px apart and the third press reset the
/// counter, i.e. the device's "triple tap to open still missing" (the DOM listener clusters over
/// the element's whole 118 px diagonal, `tap.js:60-64`).
fn element_size(key: &str, scene: &Scene) -> Option<(f64, f64)> {
    if let Some(b) = scene.items.iter().find(|it| it.owner.as_deref() == Some(key)).map(|it| it.bbox) {
        return Some(((b[2] - b[0]) as f64, (b[3] - b[1]) as f64));
    }
    let (mut u, mut any) = ([f32::MAX, f32::MAX, f32::MIN, f32::MIN], false);
    for it in scene.items.iter() {
        let Some(o) = it.owner.as_deref() else { continue };
        // A child (`key>…`) or one of the element's own text runs (`key~tN`); a SIBLING index
        // (`key` + `[`) is a different element and must not widen the bound one.
        if o.len() > key.len() && o.starts_with(key) && matches!(o.as_bytes()[key.len()], b'>' | b'~') {
            any = true;
            let b = it.bbox;
            u = [u[0].min(b[0]), u[1].min(b[1]), u[2].max(b[2]), u[3].max(b[3])];
        }
    }
    any.then(|| ((u[2] - u[0]) as f64, (u[3] - u[1]) as f64))
}

/// `bindTap` for a single-tap surface, `bindTripleTap` (with the surface's gap) for a triple.
fn options_for(key: &str, mode: BindMode) -> TapOptions {
    match triple_gap_ms(key) {
        Some(gap) => TapOptions { mode, ..TapOptions::bind_triple(Some(gap)) },
        None => TapOptions { mode, ..TapOptions::bind_tap(None, None, None, None) },
    }
}
