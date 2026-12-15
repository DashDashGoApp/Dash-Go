// D3 gate 1/2: the 1.5.26 tap primitive (src/input/tap.rs, ported from app/ui/js/tap.js
// attachTaps/bindTap/bindTripleTap) replayed gesture-for-gesture against
// fixtures/input/tap.json, recorded from the REAL frozen tap.js by
// tools/recorder/record_tap.mjs — 202 gesture streams covering every acceptance boundary:
// moveTol 23/24/25 px plus exact-hypot diagonals, holdMax 1199/1200/1201 ms, gap
// 499/500/501 ms, the 160/4/250 floors and `Number(x)||default` garbage, the
// element-diagonal cluster radius, 650 ms triple taps, multi-touch with `e.touches[0]`,
// ghost clicks at 699/700/701 ms, the 2 px scroll cancel, the whole cancel family
// (pointercancel / lostpointercapture / touchcancel / visibility), disabled in its three
// DOM spellings, opts.ignore (including a throwing one), inert motion, maxTaps (including
// the 2.7 no-truncation quirk), the preventDefault matrix, long chains and NaN coords.
//
// Two independent views per case. (1) EXACT replay of the callback log tap.js really
// fired: onAnyTap(count,x,y,source), onTaps, every e.preventDefault() moment and every
// suppressed duplicate (ghost) click, compared record-for-record. (2) A rule model of
// everything the log cannot see — PressStart/PressEnd, the Cancelled reason histogram,
// Prevented and GhostClick counts — written from tap.js's own branch order, not from
// tap.rs. The press/pulse hook has no 1.5.26 callback to replay (1.5.26 pulses from
// onFirstTap at the app layer, boot.js:19,79) and `cancelGesture` is closure-internal, so
// both are pinned by rule and by the non-vacuity counts; the cancel EFFECTS (counter
// reset, ignoreDown) are pinned by view 1.
//
// The owner ruling (D37 Q1), the skipped WebKit-only workarounds (D32), the mutation
// evidence and the constants gate all live in tests/input_tap_gates.rs.
#[allow(dead_code)]
mod tap_common;
use dashgo_kiosk::input::tap::{BindMode, CancelReason, ClickCtx, Device, Gesture, TapCtx, TapMachine, TapOptions};
use dashgo_kiosk::input::xevents::InputEvent;
use serde_json::Value;
use std::collections::BTreeMap;
use tap_common::{canon_golden, canon_rust, fixture, jnum, reason};

// ---- per-step getters (JS-shaped coercion; absent / null == undefined) --------------
fn sf(s: &Value, k: &str) -> f64 { jnum(s.get(k)).unwrap_or(0.0) } // missing coord -> e.clientX||0
fn si(s: &Value, k: &str) -> i64 { sf(s, k) as i64 }
fn btn(s: &Value) -> u32 { s.get("btn").and_then(|v| v.as_u64()).unwrap_or(1) as u32 } // X space: 1 = left
fn cancelable(s: &Value) -> bool { s.get("cancel").and_then(|v| v.as_bool()).unwrap_or(true) }
fn disabled(s: &Value) -> bool { s.get("dis").is_some() }
/// `opts.ignore` result: a throwing ignore is NOT ignored (tap.js:83-86 catches).
fn ignored(s: &Value) -> bool {
    match s.get("ign") {
        Some(Value::String(t)) => t != "throws",
        Some(v) => v.as_bool().unwrap_or(true),
        None => false,
    }
}
fn device(s: &Value, touch_family: bool) -> Option<Device> {
    match s.get("dev").and_then(|v| v.as_str()) {
        Some("touch") => Some(Device::Touch),
        Some("pen") => Some(Device::Pen),
        Some("mouse") => Some(Device::Mouse),
        _ if touch_family => Some(Device::Touch), // the touch family IS a touch stream (tap.js:172)
        _ => None,
    }
}
const fn or0(v: f64) -> f64 { if v.is_finite() && v != 0.0 { v } else { 0.0 } } // `+x || 0`

/// Independent rule model of everything 1.5.26 keeps inside the closure (written from
/// tap.js's branch order, not from tap.rs): press accept/terminate, cancel reason,
/// preventDefault decision, duplicate-click suppression.
#[derive(Default)]
struct Model {
    ps: usize, pe_ok: usize, pe_no: usize, prevent: usize, ghost: usize,
    cancel: BTreeMap<&'static str, usize>,
    ignore_down: bool, press: bool, down_at: i64, down_x: f64, down_y: f64,
    sr_press: bool, sr_top_press: f64, sr_top: f64, sr_on: bool, suppress: i64,
    active: Vec<(u32, f64, f64)>,
}
impl Model {
    fn cancel(&mut self, r: CancelReason) {
        if self.press { self.pe_no += 1; }
        self.ignore_down = true; self.press = false; self.sr_press = false; self.suppress = 0;
        *self.cancel.entry(reason(r)).or_insert(0) += 1;
    }
    /// `onPointerDown`/`onTouchStart` guard chain, then the accept branch (tap.js:112,151).
    fn press(&mut self, prim: bool, dis: bool, ign: bool, has_touch: bool, x: f64, y: f64, t: i64) {
        if !prim { self.cancel(CancelReason::NotPrimary); }
        else if dis { self.cancel(CancelReason::Disabled); }
        else if ign { self.cancel(CancelReason::Ignored); }
        else if !has_touch { self.cancel(CancelReason::NoTouch); }
        else {
            self.ignore_down = false; self.press = true; self.down_at = t;
            self.down_x = or0(x); self.down_y = or0(y);
            self.sr_press = self.sr_on; self.sr_top_press = self.sr_top; self.ps += 1;
        }
    }
    /// `onPointerUp`/`onTouchEnd` guard chain, then `validRelease` in tap.js's `&&` order.
    #[allow(clippy::too_many_arguments)]
    fn release(&mut self, x: f64, y: f64, t: i64, prim: bool, dis: bool, ign: bool, has_touch: bool,
               hold: f64, tol: f64, pd_opt: bool, dev: Option<Device>, cancel_ok: bool) {
        if self.ignore_down { self.cancel(CancelReason::IgnoreDown); return; }
        if !prim { self.cancel(CancelReason::NotPrimary); return; }
        if dis { self.cancel(CancelReason::Disabled); return; }
        if ign { self.cancel(CancelReason::Ignored); return; }
        if !has_touch { self.cancel(CancelReason::NoTouch); return; }
        let moved = (or0(x) - self.down_x).hypot(or0(y) - self.down_y);
        let scrolled = self.sr_press && (self.sr_top - self.sr_top_press).abs() > SCROLL_EPS;
        if (t - self.down_at) as f64 > hold { self.cancel(CancelReason::Hold); return; }
        if moved > tol { self.cancel(CancelReason::Move); return; }
        if scrolled { self.cancel(CancelReason::Scroll); return; }
        self.suppress = t + CLICK_SUPPRESS as i64;
        if (pd_opt || matches!(dev, Some(Device::Touch) | Some(Device::Pen))) && cancel_ok { self.prevent += 1; }
        self.press = false; self.pe_ok += 1; self.down_at = 0; // tap.js:147 `downAt = 0`
    }
}
// The model keeps the JS literals rather than importing the port's constants, so the two
// can never drift together: the golden below is what pins 700/2 (tap.js:139, tap.js:95).
const CLICK_SUPPRESS: f64 = 700.0;
const SCROLL_EPS: f64 = 2.0;

#[derive(Default, Debug)]
struct Totals {
    cases: usize, steps: usize, logs: usize, any: usize, fired: usize, cancelled: usize,
    ps: usize, pe_ok: usize, pe_no: usize, prevent: usize, ghost: usize, reasons: BTreeMap<String, usize>,
}

/// Replay one fixture case through the Rust machine and cross-check both views.
fn replay(case: &Value, tot: &mut Totals) {
    let id = case["id"].as_str().unwrap();
    let mode = if case["mode"].as_str() == Some("touch") { BindMode::Touch } else { BindMode::Pointer };
    let kind = case["bind"]["kind"].as_str().unwrap();
    let bo = |k: &str| case["bind"]["opts"].get(k);
    let mut opts = match kind {
        "tap" => TapOptions::bind_tap(jnum(bo("gap")), jnum(bo("moveTol")), jnum(bo("holdMax")), jnum(bo("clusterTol"))),
        "triple" => TapOptions::bind_triple(jnum(case["bind"].get("gap"))),
        _ => TapOptions { max_taps: dashgo_kiosk::input::tap::max_taps_opts(jnum(bo("maxTaps"))),
                          ..TapOptions::bind_tap(jnum(bo("gap")), jnum(bo("moveTol")), jnum(bo("holdMax")), jnum(bo("clusterTol"))) },
    };
    opts.mode = mode;
    opts.element_w = case["rect"][0].as_f64().unwrap_or(0.0);
    opts.element_h = case["rect"][1].as_f64().unwrap_or(0.0);
    opts.prevent_default = bo("preventDefault").and_then(|v| v.as_bool()).unwrap_or(false);
    opts.scroll_root = case["scrollRoot"].as_bool().unwrap_or(false);
    let (hold, tol, pd_opt, sr0) = (opts.hold_max, opts.move_tol, opts.prevent_default, opts.scroll_root);
    let mut m = TapMachine::new(opts);
    let mut e = Model::default();
    e.sr_on = sr0; // opts.scrollRoot, live until an `sr` step re-resolves it
    let mut got: Vec<Gesture> = Vec::new();

    for s in case["steps"].as_array().unwrap() {
        let k = s["k"].as_str().unwrap();
        let (t, x, y) = (si(s, "t"), sf(s, "x"), sf(s, "y"));
        let touchy = matches!(k, "tb" | "te");
        let (dis, ign, prim, cok, dev) = (disabled(s), ignored(s), btn(s) == 1, cancelable(s), device(s, touchy));
        let ctx = TapCtx { disabled: dis, ignored: ign, cancelable: cok, device: dev };
        let id2 = s.get("id").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        // tap.js binds pointer OR touch listeners, never both (tap.js:192-201): in touch
        // mode a pointer event is inert and vice versa (the click listener always lives).
        let inert = (mode == BindMode::Touch && matches!(k, "pd" | "pu" | "pm" | "pc" | "lpc"))
            || (mode == BindMode::Pointer && matches!(k, "tb" | "te" | "tu" | "tc"));
        if inert { continue; }
        match k {
            "pd" => {
                got.extend(m.handle(&InputEvent::PointerDown { button: btn(s), x, y, t_ms: t as u64 }, &ctx));
                e.press(prim, dis, ign, true, x, y, t);
            }
            "pu" => {
                got.extend(m.handle(&InputEvent::PointerUp { button: btn(s), x, y, t_ms: t as u64 }, &ctx));
                e.release(x, y, t, prim, dis, ign, true, hold, tol, pd_opt, dev, cok);
            }
            "pm" => { got.extend(m.handle(&InputEvent::PointerMove { button: btn(s), x, y, t_ms: t as u64 }, &ctx)); }
            "tb" => {
                // `e.touches[0]` (tap.js:158) is the first finger still down, i.e. NOT this one.
                let first = e.active.first().map(|a| (a.1, a.2)).unwrap_or((x, y));
                e.active.push((id2, x, y));
                got.extend(m.handle(&InputEvent::TouchBegin { id: id2, x, y, t_ms: t as u64 }, &ctx));
                e.press(true, dis, ign, true, first.0, first.1, t);
            }
            "te" => {
                if let Some(i) = e.active.iter().position(|a| a.0 == id2) { e.active.remove(i); }
                got.extend(m.handle(&InputEvent::TouchEnd { id: id2, x, y, t_ms: t as u64 }, &ctx));
                e.release(x, y, t, true, dis, ign, true, hold, tol, pd_opt, dev, cok);
            }
            "tu" => {
                if let Some(a) = e.active.iter_mut().find(|a| a.0 == id2) { a.1 = x; a.2 = y; }
                got.extend(m.handle(&InputEvent::TouchUpdate { id: id2, x, y, t_ms: t as u64 }, &ctx));
            }
            "nots" => { got.extend(m.cancel(CancelReason::NoTouch, t)); e.press(true, dis, ign, false, x, y, t); }
            "notte" => { got.extend(m.cancel(CancelReason::NoTouch, t)); e.release(x, y, t, true, dis, ign, false, hold, tol, pd_opt, dev, cok); }
            "pc" | "lpc" | "tc" => { got.extend(m.pointer_cancel(t)); if e.press { e.cancel(CancelReason::PointerCancel); } }
            "vis" => { got.extend(m.cancel(CancelReason::Reset, t)); e.cancel(CancelReason::Reset); }
            "cl" => {
                got.extend(m.handle_click(&ClickCtx { x, y, t_ms: t, button: btn(s), disabled: dis, ignored: ign, cancelable: cok }));
                if prim && !dis {
                    if pd_opt && cok { e.prevent += 1; }
                    if t < e.suppress && !ign { e.ghost += 1; }
                }
            }
            "sc" => { let v = sf(s, "top"); m.note_scroll_offset(v); e.sr_top = v; }
            "sr" => { let on = s["on"].as_bool().unwrap_or(false); m.set_scroll_root(on); e.sr_on = on; }
            "sz" => { m.note_element_size(sf(s, "w"), sf(s, "h")); }
            other => panic!("{id}: unhandled step kind {other}"),
        }
    }
    // (1) exact callback replay against the real tap.js recording
    assert_eq!(canon_rust(&got), canon_golden(&case["log"]), "{id}: callback log mismatch");
    // (2) rule model over the internals the recording cannot see
    let mut gc: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut ps, mut pok, mut pno, mut prevent, mut ghost) = (0usize, 0usize, 0usize, 0usize, 0usize);
    for g in &got {
        match g {
            Gesture::PressStart { .. } => ps += 1,
            Gesture::PressEnd { committed, .. } => if *committed { pok += 1 } else { pno += 1 },
            Gesture::Prevented { .. } => prevent += 1,
            Gesture::GhostClick { .. } => ghost += 1,
            Gesture::Cancelled { reason: r, .. } => { *gc.entry(reason(*r)).or_insert(0) += 1; }
            _ => {}
        }
    }
    let w = format!("{id}: rule model");
    assert_eq!(ps, e.ps, "{w} PressStart");
    assert_eq!(pok, e.pe_ok, "{w} committed PressEnd");
    assert_eq!(pno, e.pe_no, "{w} cancelled PressEnd");
    assert_eq!(prevent, e.prevent, "{w} Prevented");
    assert_eq!(ghost, e.ghost, "{w} GhostClick");
    assert_eq!(gc, e.cancel.iter().map(|(k, v)| (*k, *v)).collect(), "{w} Cancelled reasons");
    tot.cases += 1;
    tot.steps += case["steps"].as_array().unwrap().len();
    tot.logs += case["log"].as_array().unwrap().len();
    tot.any += got.iter().filter(|g| matches!(g, Gesture::Tap { .. })).count();
    tot.fired += got.iter().filter(|g| matches!(g, Gesture::Fired { .. })).count();
    tot.cancelled += got.iter().filter(|g| matches!(g, Gesture::Cancelled { .. })).count();
    tot.ps += ps; tot.pe_ok += pok; tot.pe_no += pno; tot.prevent += prevent; tot.ghost += ghost;
    for (k, v) in gc { *tot.reasons.entry(k.to_string()).or_insert(0) += v; }
}

#[test]
fn tap_corpus_replays_tap_js_exact() {
    let f = fixture();
    let mut tot = Totals::default();
    for c in f["cases"].as_array().unwrap() { replay(c, &mut tot); }
    assert!(tot.cases >= 150, "corpus too small: {}", tot.cases);
    // The per-case asserts above already proved record-for-record equality; these totals
    // only prove the corpus actually exercised the machinery.
    assert!(tot.any >= tot.cases && tot.fired > 100 && tot.cancelled > 30, "{tot:?}");
    assert!(tot.ps > 100 && tot.pe_ok > 80 && tot.pe_no > 20 && tot.prevent > 8 && tot.ghost >= 5, "{tot:?}");
    for (r, _) in tap_common::REASONS {
        assert!(tot.reasons.get(r).copied().unwrap_or(0) > 0, "cancel reason {r} never observed: {:?}", tot.reasons);
    }
    println!("tap replay OK: {} cases / {} steps / {} golden records; any={} fired={} cancelled={} pressStart={} pressEnd={}+{} prevented={} ghost={}",
        tot.cases, tot.steps, tot.logs, tot.any, tot.fired, tot.cancelled, tot.ps, tot.pe_ok, tot.pe_no, tot.prevent, tot.ghost);
}
