//! `tap` — the 1.5.26 tap primitive (`app/ui/js/tap.js`, `attachTaps`/`bindTap`) ported
//! to a pure state machine (T4 D3). It consumes the D4 `xevents::InputEvent` stream for
//! ONE already-resolved target (hit-testing is out of scope: the caller resolved the
//! element that owns the press start and routes that press's events here) and emits the
//! recognised gestures.
//!
//! ## Acceptance constants (owner ruling D37 Q1)
//! The plan text said 10 px / 300 ms; D37 Q1 rules the port copies the LIVE 1.5.26
//! primitive — move tolerance 24 px (tap.js:54), hold max 1200 ms (tap.js:65), double-tap
//! gap 500 ms (tap.js:51) — in ONE block below so they stay tunable. The plan-text delta
//! is logged in `tests/input_tap.rs::DELIBERATE_DELTAS` and the T4 inventory Q-T4-1 row.
//! All floors port too (`gap` 160, `moveTol` 4, `holdMax` 250) plus JS's
//! `Number(x)||default`: `0`/`NaN`/garbage take the default, negatives the FLOOR.
//!
//! ## No WebKit-only workarounds (D32)
//! Nothing here sleeps, retries or pads frames; the skipped-delay list is in
//! `tests/input_tap.rs`. The one inherited workaround that is STATE rather than a delay is
//! the 700 ms duplicate-click window (tap.js:139): the D4 pump drops `XIPointerEmulated`
//! upstream (`xevents::decode_pointer`) and there is no DOM click, so natively it never fires.
//!
//! ## Not ported (DOM lifecycle, no native analogue)
//! `pruneDashGoTapBindings`/`resetDashGoTapBindings`/`ensureDashGoTapCleanup` (tap.js:10-46:
//! the visibility listener, the MutationObserver prune and its `requestIdleCallback
//! ({timeout:1500})`/`setTimeout(250)` coalescing at tap.js:39) exist only because detached
//! DOM nodes outlive bindings — the caller cancels the machine instead. `dashConfirmTap`
//! (tap.js:223-250, a 3000 ms confirm timer) and `bindSingleDoubleTap`'s deferred single
//! (tap.js:262-273, `setTimeout(wait+40)`) have no `InputEvent` form: app-layer work (D6/D8).

use super::xevents::InputEvent;

// ---- D37 Q1 acceptance constants (live 1.5.26 tap.js values; one tunable block) ----
// `gap` (tap.js:51): double-tap clustering window + its Math.max(160, …) floor.
pub const GAP_MS: f64 = 500.0;
pub const GAP_FLOOR_MS: f64 = 160.0;
// `moveTol` (tap.js:54): per-press move tolerance + its Math.max(4, …) floor.
pub const MOVE_TOL_PX: f64 = 24.0;
pub const MOVE_TOL_FLOOR_PX: f64 = 4.0;
// `holdMax` (tap.js:65): longest press that still commits + its Math.max(250, …) floor.
pub const HOLD_MAX_MS: f64 = 1200.0;
pub const HOLD_MAX_FLOOR_MS: f64 = 250.0;
/// `bindTripleTap` gap when the caller passes none (tap.js:257).
pub const TRIPLE_GAP_MS: f64 = 650.0;
/// Duplicate-click suppression window after a committed release (tap.js:139,171).
pub const CLICK_SUPPRESS_MS: f64 = 700.0;
/// `scrolledSinceDown()` threshold, strict `>` (tap.js:95).
pub const SCROLL_EPS_PX: f64 = 2.0;
// XI2/core left button (`detail` 1) == DOM `button === 0` == the primary pointer that
// `isPrimaryPointer` (tap.js:111) accepts; the spine passes XI `detail` through.
pub const X_LEFT_BUTTON: u32 = 1;

/// `Number(opts.x) || dflt` — NaN, 0 and garbage all take the default (tap.js:51,54,65).
pub fn coerce(v: Option<f64>, dflt: f64) -> f64 {
    match v {
        Some(n) if n.is_finite() && n != 0.0 => n,
        _ => dflt,
    }
}
/// `Math.max(160, Number(opts.gap)||500)` (tap.js:51).
pub fn gap_opts(v: Option<f64>) -> f64 {
    f64::max(GAP_FLOOR_MS, coerce(v, GAP_MS))
}
/// `Math.max(4, Number(opts.moveTol)||24)` (tap.js:54).
pub fn move_tol_opts(v: Option<f64>) -> f64 {
    f64::max(MOVE_TOL_FLOOR_PX, coerce(v, MOVE_TOL_PX))
}
/// `Math.max(250, Number(opts.holdMax)||1200)` (tap.js:65).
pub fn hold_max_opts(v: Option<f64>) -> f64 {
    f64::max(HOLD_MAX_FLOOR_MS, coerce(v, HOLD_MAX_MS))
}
/// `Math.max(1, Number(opts.maxTaps)||1)` (tap.js:66). Kept `f64`: tap.js compares
/// `count >= need` without truncating, so `maxTaps: 2.7` needs 3 taps. That quirk is ported.
pub fn max_taps_opts(v: Option<f64>) -> f64 {
    f64::max(1.0, coerce(v, 1.0))
}

/// Which listener family tap.js bound (tap.js:192-201). `Pointer` when
/// `window.PointerEvent` exists, else the touch family. Under X the pump delivers touch
/// as `Touch*` and mouse as `Pointer*`, so the binding family gates what the machine
/// honours exactly like the exclusive `addEventListener` choice did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindMode { Pointer, Touch }

/// `e.pointerType` (the D4 pump knows the source device; the spine carries no string).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device { Mouse, Touch, Pen }

/// Where a registered tap came from: `e.pointerType||"pointer"`, `"touch"`, `"click"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source { Mouse, Touch, Pen, Pointer, Click }

impl Source {
    pub fn as_str(&self) -> &'static str {
        match self {
            Source::Mouse => "mouse", Source::Touch => "touch", Source::Pen => "pen",
            Source::Pointer => "pointer", Source::Click => "click",
        }
    }
}

/// Why a gesture was cancelled. `cancelGesture` (tap.js:76-82) is one function; the
/// reason names the branch that called it, evaluated in tap.js's own `||` order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CancelReason { NotPrimary, Disabled, Ignored, IgnoreDown, Hold, Move, Scroll, NoTouch, PointerCancel, Reset }

/// A recognised gesture on the bound target. `Tap` is every registered tap (tap.js
/// `register`, i.e. the `onAnyTap` moment: `count` is 1/2/3… and clustering already
/// applied); `Fired` is the moment the binding's own callback runs, i.e. `count >= need`
/// (`onTaps` at tap.js:105-108). `PressStart`/`PressEnd` drive the pressed/pulse visual
/// hook (`pulseTapAffordance`, boot.js:19, which 1.5.26 fires from `onFirstTap` at the
/// app layer — there is no JS press callback to replay, so the hook is derived here from
/// the press accept/terminate moments and pinned by rule in `tests/input_tap.rs`).
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    PressStart { x: f64, y: f64, t_ms: i64 },
    /// `committed` = the release validated and registered.
    PressEnd { x: f64, y: f64, t_ms: i64, committed: bool },
    /// The moment tap.js would call `e.preventDefault()` (tap.js:143,172,188). Natively
    /// there is no DOM default to stop; the branch decision is kept because it says
    /// whether the gesture is consumed (D6) and the exact-replay gate pins it.
    Prevented { t_ms: i64 },
    Tap { count: i64, x: f64, y: f64, source: Source, t_ms: i64 },
    Fired { count: i64, x: f64, y: f64, source: Source, t_ms: i64 },
    /// A duplicate (ghost) click swallowed inside `suppressClickUntil` (tap.js:184-189).
    /// State-neutral; recorded so the ghost path is observable in the replay.
    GhostClick { x: f64, y: f64, t_ms: i64 },
    Cancelled { reason: CancelReason, t_ms: i64 },
}

/// Caller state for one event: `isTapDisabled(elm)` (tap.js:71-75), `ignored(e)`
/// (tap.js:83-86) and the event's cancelability/device, which the spine does not carry.
#[derive(Debug, Clone, Copy)]
pub struct TapCtx {
    pub disabled: bool,
    pub ignored: bool,
    pub cancelable: bool,
    pub device: Option<Device>,
}
impl TapCtx {
    pub const LIVE: TapCtx = TapCtx { disabled: false, ignored: false, cancelable: true, device: None };
}
/// Same, for the `click` path (`handle_click`), which also reads `e.button`.
#[derive(Debug, Clone, Copy)]
pub struct ClickCtx {
    pub x: f64,
    pub y: f64,
    pub t_ms: i64,
    pub button: u32,
    pub disabled: bool,
    pub ignored: bool,
    pub cancelable: bool,
}

/// Resolved options — one `bindTap`/`bindTripleTap` binding.
#[derive(Debug, Clone)]
pub struct TapOptions {
    pub gap: f64,
    pub move_tol: f64,
    pub hold_max: f64,
    pub max_taps: f64,
    /// `opts.clusterTol` explicit override (`Number(x)||0`, tap.js:63).
    pub cluster_tol: Option<f64>,
    /// `elm.getBoundingClientRect()` size, fed in by the caller (tap.js:61).
    pub element_w: f64,
    pub element_h: f64,
    pub prevent_default: bool,
    pub scroll_root: bool,
    pub mode: BindMode,
}
impl Default for TapOptions {
    fn default() -> Self { TapOptions { gap: GAP_MS, move_tol: MOVE_TOL_PX, hold_max: HOLD_MAX_MS, max_taps: 1.0, cluster_tol: None,
        element_w: 0.0, element_h: 0.0, prevent_default: false, scroll_root: false, mode: BindMode::Pointer } }
}
impl TapOptions {
    /// `bindTap(elm, fn, opts)` (tap.js:251-253): `maxTaps` is forced to 1 after the
    /// spread, so a caller `maxTaps` never reaches `bindTap`.
    pub fn bind_tap(gap: Option<f64>, move_tol: Option<f64>, hold_max: Option<f64>, cluster_tol: Option<f64>) -> TapOptions {
        TapOptions { max_taps: 1.0, gap: gap_opts(gap), move_tol: move_tol_opts(move_tol), hold_max: hold_max_opts(hold_max), cluster_tol, ..Default::default() }
    }
    /// `bindTripleTap(elm, fn, gap)` (tap.js:254-261): `maxTaps` 3 and
    /// `gap: gap || 650` — the default is 650, NOT the 500 `bindTap` inherits.
    pub fn bind_triple(gap: Option<f64>) -> TapOptions {
        TapOptions { max_taps: 3.0, gap: f64::max(GAP_FLOOR_MS, coerce(gap, TRIPLE_GAP_MS)), ..Default::default() }
    }
}

/// The recogniser for one bound target.
#[derive(Debug, Clone)]
pub struct TapMachine {
    o: TapOptions,
    count: i64, last_at: i64, last_x: f64, last_y: f64,
    down_at: i64, down_x: f64, down_y: f64,
    ignore_down: bool, pointer_active: bool,
    /// `scrollRoot` captured at press (tap.js:79) and the `scrollTop` seen with it.
    scroll_at_press: bool, scroll_at_press_top: f64,
    /// live `scrollRoot.scrollTop`, fed by `note_scroll_offset` (the D5 scroller).
    scroll_top: f64,
    suppress_click_until: i64,
    /// mirror of the DOM `e.touches` list, insertion order, for `e.touches[0]`.
    touches: Vec<(u32, f64, f64)>,
}

impl TapMachine {
    pub fn new(o: TapOptions) -> TapMachine {
        TapMachine { o, count: 0, last_at: 0, last_x: 0.0, last_y: 0.0, down_at: 0, down_x: 0.0,
            down_y: 0.0, ignore_down: false, pointer_active: false, scroll_at_press: false,
            scroll_at_press_top: 0.0, scroll_top: 0.0, suppress_click_until: 0, touches: Vec::new() }
    }
    pub fn options(&self) -> &TapOptions { &self.o }
    /// `elm.getBoundingClientRect()` re-read (cluster radius follows control resizes).
    pub fn note_element_size(&mut self, w: f64, h: f64) { self.o.element_w = w; self.o.element_h = h; }
    /// live `scrollRoot.scrollTop` (tap.js:95 reads it at release).
    pub fn note_scroll_offset(&mut self, y: f64) { self.scroll_top = y; }
    /// `opts.scrollRoot` presence, re-resolvable mid-session (`resolveScrollRoot`, tap.js:87-93).
    pub fn set_scroll_root(&mut self, on: bool) { self.o.scroll_root = on; }

    /// `clusterTol()` (tap.js:60-64): max(moveTol, opts.clusterTol, element diagonal).
    pub fn cluster_tol(&self) -> f64 {
        let diag = (self.o.element_w.max(0.0) * self.o.element_w.max(0.0)
            + self.o.element_h.max(0.0) * self.o.element_h.max(0.0)).sqrt();
        let opt = match self.o.cluster_tol { Some(n) if n.is_finite() => n, _ => 0.0 };
        self.o.move_tol.max(opt).max(diag)
    }

    /// Feed one D4 event for this target.
    pub fn handle(&mut self, ev: &InputEvent, ctx: &TapCtx) -> Vec<Gesture> {
        let mut out = Vec::new();
        // The spine clock is `u64` ms; the recogniser needs signed deltas (`now - lastAt`,
        // `now - downAt`), so it works in `i64` ms — monotonic from pump start: lossless.
        let t = match ev {
            InputEvent::TouchBegin { t_ms, .. } | InputEvent::TouchUpdate { t_ms, .. } | InputEvent::TouchEnd { t_ms, .. }
            | InputEvent::PointerDown { t_ms, .. } | InputEvent::PointerMove { t_ms, .. } | InputEvent::PointerUp { t_ms, .. } => *t_ms as i64,
            InputEvent::Wheel { .. } | InputEvent::Key { .. } => return out,
        };
        match ev {
            InputEvent::PointerDown { button, x, y, .. } if self.o.mode == BindMode::Pointer => {
                self.press(*x, *y, t, *button == X_LEFT_BUTTON, ctx, &mut out);
            }
            InputEvent::PointerUp { button, x, y, .. } if self.o.mode == BindMode::Pointer => {
                self.release(*x, *y, t, *button == X_LEFT_BUTTON, ctx, Self::source_of(ctx.device), &mut out);
            }
            InputEvent::TouchBegin { id, x, y, .. } if self.o.mode == BindMode::Touch => {
                self.touches.push((*id, *x, *y));
                // tap.js:158 reads `e.touches[0]`, i.e. the FIRST finger still down.
                let (fx, fy) = match self.touches.first() { Some(f) => (f.1, f.2), None => { out.extend(self.cancel_gesture(CancelReason::NoTouch, t)); return out; } };
                self.press(fx, fy, t, true, ctx, &mut out);
            }
            InputEvent::TouchEnd { id, x, y, .. } if self.o.mode == BindMode::Touch => {
                if let Some(i) = self.touches.iter().position(|f| f.0 == *id) { self.touches.remove(i); }
                // `changedTouches[0]` == the finger that just lifted, i.e. this event.
                self.release(*x, *y, t, true, ctx, Source::Touch, &mut out);
            }
            // `validRelease` (tap.js:110) samples ONLY the release position: tap.js binds no
            // pointermove/touchmove listener, so motion, the unbound event family (tap.js:192
            // -201) and wheel/key are inert. Explicit so the test asserts the invariant.
            _ => {}
        }
        out
    }

    /// `onPointerCancel` (tap.js:150) — `pointercancel`, `lostpointercapture` and
    /// `touchcancel` all route here, and it only tears down an OPEN press: a
    /// `lostpointercapture` that lands after a successful release must not clear the
    /// duplicate window (tap.js:144-146).
    pub fn pointer_cancel(&mut self, t_ms: i64) -> Vec<Gesture> {
        if !self.pointer_active { return Vec::new(); }
        self.cancel_gesture(CancelReason::PointerCancel, t_ms)
    }

    /// The unconditional `cancelGesture` (tap.js:76): `binding.cancel()` and the
    /// `visibilitychange` reset (tap.js:15-20). Callers use this for anything the pump
    /// cannot express as an `InputEvent`.
    pub fn cancel(&mut self, reason: CancelReason, t_ms: i64) -> Vec<Gesture> {
        self.cancel_gesture(reason, t_ms)
    }

    /// `onClick` (tap.js:177-191). `button` is in spine space (XI `detail`); primary is
    /// `X_LEFT_BUTTON`, matching DOM `button === 0`.
    pub fn handle_click(&mut self, c: &ClickCtx) -> Vec<Gesture> {
        let mut out = Vec::new();
        if c.button != X_LEFT_BUTTON || c.disabled { return out; } // plain return: no cancelGesture
        let duplicate = c.t_ms < self.suppress_click_until;
        if self.o.prevent_default && c.cancelable { out.push(Gesture::Prevented { t_ms: c.t_ms }); } // tap.js:188, before the guards
        // `GhostClick` names the swallowed duplicate that WOULD otherwise have registered
        // (tap.js:189 returns on `duplicate || ignored`); an ignored duplicate is invisible
        // to the caller either way, so it is not reported.
        if duplicate && !c.ignored { out.push(Gesture::GhostClick { x: c.x, y: c.y, t_ms: c.t_ms }); }
        if duplicate || c.ignored { return out; }
        out.extend(self.register(c.x, c.y, Source::Click, c.t_ms));
        out
    }

    // ---- internals ---------------------------------------------------------------
    /// `e.pointerType || "pointer"` for the pointer family (`source` at tap.js:148).
    const fn source_of(dev: Option<Device>) -> Source {
        match dev { Some(Device::Mouse) => Source::Mouse, Some(Device::Touch) => Source::Touch, Some(Device::Pen) => Source::Pen, None => Source::Pointer }
    }

    /// `onPointerDown`/`onTouchStart` (tap.js:112-124, 151-160) after the touch list is
    /// resolved. `x`/`y` are already the `e.clientX||0` coerced values.
    fn press(&mut self, x: f64, y: f64, t: i64, primary: bool, ctx: &TapCtx, out: &mut Vec<Gesture>) {
        if !primary { out.extend(self.cancel_gesture(CancelReason::NotPrimary, t)); return; }
        if ctx.disabled { out.extend(self.cancel_gesture(CancelReason::Disabled, t)); return; }
        if ctx.ignored { out.extend(self.cancel_gesture(CancelReason::Ignored, t)); return; }
        self.ignore_down = false;
        self.pointer_active = true;
        self.down_at = t;
        self.down_x = or_zero(x);
        self.down_y = or_zero(y);
        self.mark_scroll_start();
        out.push(Gesture::PressStart { x, y, t_ms: t });
    }

    /// `onPointerUp`/`onTouchEnd` (tap.js:125-149, 161-176).
    fn release(&mut self, x: f64, y: f64, t: i64, primary: bool, ctx: &TapCtx, source: Source, out: &mut Vec<Gesture>) {
        if self.ignore_down { out.extend(self.cancel_gesture(CancelReason::IgnoreDown, t)); return; }
        if !primary { out.extend(self.cancel_gesture(CancelReason::NotPrimary, t)); return; }
        if ctx.disabled { out.extend(self.cancel_gesture(CancelReason::Disabled, t)); return; }
        if ctx.ignored { out.extend(self.cancel_gesture(CancelReason::Ignored, t)); return; }
        // tap.js:130 `!validRelease(...) || scrolledSinceDown()`, split in `&&` order.
        let held = (t - self.down_at) as f64;
        let moved = dist(or_zero(x) - self.down_x, or_zero(y) - self.down_y);
        let reason = if held > self.o.hold_max { Some(CancelReason::Hold) }
            else if moved > self.o.move_tol { Some(CancelReason::Move) }
            else if self.scrolled_since_down() { Some(CancelReason::Scroll) }
            else { None };
        // A failed release is just a cancelGesture: it emits the single PressEnd (at the
        // press coordinates — the pressed visual is torn down where it started).
        if let Some(r) = reason { out.extend(self.cancel_gesture(r, t)); return; }
        self.suppress_click_until = t + CLICK_SUPPRESS_MS as i64;
        // tap.js:143 — opts.preventDefault OR a touch/pen pointer stream, and cancelable.
        let prevented = (self.o.prevent_default
            || matches!(ctx.device, Some(Device::Touch) | Some(Device::Pen))) && ctx.cancelable;
        if prevented { out.push(Gesture::Prevented { t_ms: t }); }
        self.pointer_active = false;
        self.down_at = 0;
        out.push(Gesture::PressEnd { x, y, t_ms: t, committed: true });
        out.extend(self.register(x, y, source, t));
    }

    /// `register` (tap.js:96-109).
    fn register(&mut self, x: f64, y: f64, source: Source, t: i64) -> Vec<Gesture> {
        let px = finite_or(x, 0.0);
        let py = finite_or(y, 0.0);
        let in_window = (t - self.last_at) as f64 <= self.o.gap && dist(px - self.last_x, py - self.last_y) <= self.cluster_tol();
        self.count = if in_window { self.count + 1 } else { 1 };
        self.last_at = t;
        self.last_x = px;
        self.last_y = py;
        let mut out = vec![Gesture::Tap { count: self.count, x: px, y: py, source, t_ms: t }];
        if (self.count as f64) >= self.o.max_taps {
            self.reset();
            out.push(Gesture::Fired { count: self.count, x: px, y: py, source, t_ms: t });
        }
        out
    }

    /// `reset` (tap.js:70): the tap counter only.
    fn reset(&mut self) { self.count = 0; self.last_at = 0; self.last_x = 0.0; self.last_y = 0.0; }

    /// `cancelGesture` (tap.js:76-82).
    fn cancel_gesture(&mut self, reason: CancelReason, t: i64) -> Vec<Gesture> {
        let open = self.pointer_active;
        let (px, py) = (self.down_x, self.down_y); // the press the visual is on
        self.ignore_down = true;
        self.pointer_active = false;
        self.down_at = 0; self.down_x = 0.0; self.down_y = 0.0;
        self.scroll_at_press = false; self.scroll_at_press_top = 0.0;
        self.reset();
        self.suppress_click_until = 0;
        let mut out = Vec::new();
        // The pressed visual must come down whenever an open press is torn down. Derived
        // (no JS callback exists); pinned by rule in tests/input_tap.rs.
        if open { out.push(Gesture::PressEnd { x: px, y: py, t_ms: t, committed: false }); }
        out.push(Gesture::Cancelled { reason, t_ms: t });
        out
    }

    /// `markScrollStart` (tap.js:94).
    fn mark_scroll_start(&mut self) {
        self.scroll_at_press = self.o.scroll_root;
        self.scroll_at_press_top = finite_or(self.scroll_top, 0.0);
    }
    /// `scrolledSinceDown` (tap.js:95), strict `>`.
    fn scrolled_since_down(&self) -> bool {
        self.scroll_at_press && (finite_or(self.scroll_top, 0.0) - self.scroll_at_press_top).abs() > SCROLL_EPS_PX
    }
}

/// `+x || 0` (tap.js:110, 123, 159): NaN/±0 → 0.
const fn or_zero(v: f64) -> f64 {
    if v.is_finite() && v != 0.0 { v } else { 0.0 }
}
/// `Number.isFinite(+x) ? +x : 0` (tap.js:98) — keeps negatives.
const fn finite_or(v: f64, d: f64) -> f64 {
    if v.is_finite() { v } else { d }
}
/// `Math.hypot`.
fn dist(dx: f64, dy: f64) -> f64 {
    dx.hypot(dy)
}
