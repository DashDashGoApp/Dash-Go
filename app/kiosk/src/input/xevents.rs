//! `xevents` — the X11 input event spine (T4 D4): typed `InputEvent`s with timestamps,
//! the pure decode half (fixed-point conversion, keysym selection, emulated-pointer
//! filter, repeat detection), and the keysym → `keys::Key` mapping.
//!
//! Everything here is pure: it takes the decoded x11rb event structs (or plain values)
//! and returns `InputEvent`s, so unit tests feed synthetic events with no X server.
//! The connection-owning half (poll loop, device registry, event-mask selection)
//! lives in `device::InputSource`.
//!
//! ## Coordinates: why `event_x`/`event_y`
//! XI2 delivers every pointer/touch event twice: `root_x/root_y` (screen) and
//! `event_x/event_y` (window-relative). WebKitGTK's `GdkEvent` for touch/pointer uses
//! the *window*-relative pair (gdk translates via `x21_event` → `event_x/y`), so this
//! layer carries `event_x/event_y` — the exact numbers a WebKit hit-test would see.
//! Both are FP16.16 fixed-point (`Fp1616 = i32`); `fp1616_to_px` converts.
//!
//! ## Emulated pointer events: why they must be filtered
//! When a touch device is configured for pointer emulation (the X default on the Pi's
//! touchscreen), the server delivers, for every touch, BOTH the real XI2
//! `TouchBegin/Update/End` AND synthetic XI2 `ButtonPress/Motion/ButtonRelease`
//! events. The synthetic ones carry `XIPointerEmulated` (flags bit 16, XI2 spec
//! §12.7 "Device Events" — `xinput::POINTER_EMULATED`, x11rb `PointerEventFlags::
//! POINTER_EMULATED`). We pass touch through as Touch* and drop any pointer event
//! with that bit set, so one touch is never delivered twice. Real mouse events never
//! carry the bit (verified on the rig: mouse `button-down` lines show flags=0).

use std::collections::HashSet;
use std::fmt;

use super::keys::{Key, KeyEvent};
use super::keysyms::{keysym_to_dom_key, ks};

/// XI2 `KeyIsRepeat` (XInput2.h `XIIsKeyRepeat`, bit 30): marks the synthetic
/// KeyRelease the server emits immediately before each auto-repeat KeyPress pair.
/// NB: x11rb's generated `KeyEventFlags::KEY_REPEAT` constant is 1<<16, which is
/// XILockedDown in XInput2.h — the wire value for repeat is bit 30 (what SDL and
/// libinput test); do not use the x11rb constant.
pub const KEY_IS_REPEAT: u32 = 1 << 30;

/// Core modifier mask bits (X protocol, x.h) carried in every XI2 event's
/// `mods.effective` (the state after applying latched/locked modifiers).
pub mod mods {
    pub const SHIFT: u32 = 1 << 0;
    pub const CONTROL: u32 = 1 << 2;
    pub const MOD1_ALT: u32 = 1 << 3;
    pub const MODE_SWITCH: u32 = 1 << 5; // AltGr/Mode_switch layout level (Mod5)
    pub const MOD4_SUPER: u32 = 1 << 6; // WebKit's `metaKey` (Super) lives in Mod4
}

/// One input event as the kiosk's frame loop (D5+) will consume it: touch begin/
/// update/end (XI2, the same events WebKitGTK consumes today), mouse pointer, wheel,
/// hardware key. `t_ms` is monotonic ms from the pump's start (the frame loop's own
/// clock; X's server-time is wrap-prone and never used for timing).
#[derive(Debug, Clone, PartialEq)]
pub enum InputEvent {
    TouchBegin { id: u32, x: f64, y: f64, t_ms: u64 },
    TouchUpdate { id: u32, x: f64, y: f64, t_ms: u64 },
    TouchEnd { id: u32, x: f64, y: f64, t_ms: u64 },
    PointerDown { button: u32, x: f64, y: f64, t_ms: u64 },
    PointerMove { button: u32, x: f64, y: f64, t_ms: u64 },
    PointerUp { button: u32, x: f64, y: f64, t_ms: u64 },
    /// Wheel notch. X11 delivers it as a legacy-button press — 4 = up, 5 = down, 6/7 =
    /// left/right, which a single-axis kiosk drops — carrying the pointer point; F3d-c carries
    /// that point and the direction through so the frame loop can scroll the region under the
    /// cursor (WebKit scrolls the scrollable area the wheel is over).
    Wheel { x: f64, y: f64, up: bool },
    Key { key: KeyEvent, down: bool },
}

impl InputEvent {
    /// One-line probe rendering (`--input-probe`).
    pub fn probe_line(&self) -> String {
        match self {
            InputEvent::TouchBegin { id, x, y, t_ms } => line("touch-begin", *id, *x, *y, *t_ms),
            InputEvent::TouchUpdate { id, x, y, t_ms } => line("touch-update", *id, *x, *y, *t_ms),
            InputEvent::TouchEnd { id, x, y, t_ms } => line("touch-end", *id, *x, *y, *t_ms),
            InputEvent::PointerDown { button, x, y, t_ms } => pline("button-down", *button, *x, *y, *t_ms),
            InputEvent::PointerMove { button, x, y, t_ms } => pline("button-move", *button, *x, *y, *t_ms),
            InputEvent::PointerUp { button, x, y, t_ms } => pline("button-up", *button, *x, *y, *t_ms),
            InputEvent::Wheel { x, y, up } => format!("wheel {} at {x:.0},{y:.0}", if *up { "up" } else { "down" }),
            InputEvent::Key { key, down } => {
                let mut m = String::new();
                if key.ctrl { m.push_str("+ctrl"); }
                if key.alt { m.push_str("+alt"); }
                if key.shift { m.push_str("+shift"); }
                if key.meta { m.push_str("+meta"); }
                let rep = if key.repeat { " repeat=true" } else { "" };
                format!("key-{} key={} code={} mods={}{rep}", if *down { "down" } else { "up" },
                        key.key.dom_key(), key.code_str(), if m.is_empty() { "-".into() } else { m })
            }
        }
    }
}

fn line(kind: &str, id: u32, x: f64, y: f64, t: u64) -> String {
    format!("{kind} t={t} id={id} x={x:.2} y={y:.2}")
}
fn pline(kind: &str, b: u32, x: f64, y: f64, t: u64) -> String {
    format!("{kind} t={t} button={b} x={x:.2} y={y:.2}")
}

/// FP16.16 → pixels. The wire value is a two's-complement fixed-point i32: integer
/// part is the high 16 bits, fraction the low 16 (always in [0, 1/65536, …, 65535/65536],
/// even for negatives, so arithmetic-shift-right is a floor and the split below is exact:
/// -1.5 → raw −98304 → (−2) + 0.5. Rust's `>>` on i32 is the arithmetic shift.
pub const fn fp1616_to_px(f: i32) -> f64 {
    (f >> 16) as f64 + ((f & 0xffff) as f64) / 65536.0
}

/// Decode a touch event (`detail` is the XI touch id; it is stable for the whole
/// sequence Begin→…→Update→End, which is what the tap/scroll state machines key on).
pub fn decode_touch(ev_type: TouchPhase, detail: u32, event_x: i32, event_y: i32, t_ms: u64) -> InputEvent {
    let (x, y) = (fp1616_to_px(event_x), fp1616_to_px(event_y));
    match ev_type {
        TouchPhase::Begin => InputEvent::TouchBegin { id: detail, x, y, t_ms },
        TouchPhase::Update => InputEvent::TouchUpdate { id: detail, x, y, t_ms },
        TouchPhase::End => InputEvent::TouchEnd { id: detail, x, y, t_ms },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchPhase { Begin, Update, End }

/// Decode a pointer button/motion event. `flags` is the raw XI2 event-flags word.
/// Returns None for (a) events with `XIPointerEmulated` (bit 16) — the touch-
/// emulation duplicates we already deliver as Touch* — and (b) motion events for
/// buttons 0 (no button pressed) when `button_motion` filtering asks for it; motion
/// carries the last-pressed button in `button` (0 = plain hover-move, still passed).
pub fn decode_pointer(press: PointerPress, detail: u32, flags: u32, event_x: i32, event_y: i32, t_ms: u64) -> Option<InputEvent> {
    if flags & super::device::XI_POINTER_EMULATED != 0 { return None; }
    let (x, y) = (fp1616_to_px(event_x), fp1616_to_px(event_y));
    // Wheel = core buttons 4 (up), 5 (down), 6/7 (left/right; the vertical kiosk drops them).
    if matches!(press, PointerPress::Press) && (4..=5).contains(&detail) { return Some(InputEvent::Wheel { x, y, up: detail == 4 }); }
    if matches!(press, PointerPress::Press | PointerPress::Release) && (4..=7).contains(&detail) { return None; }
    Some(match press {
        PointerPress::Press => InputEvent::PointerDown { button: detail, x, y, t_ms },
        PointerPress::Motion => InputEvent::PointerMove { button: detail, x, y, t_ms },
        PointerPress::Release => InputEvent::PointerUp { button: detail, x, y, t_ms },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerPress { Press, Release, Motion }

/// The keycode→keysym table (`GetKeyboardMapping`, 4 levels per keycode: base,
/// shift, altgr, altgr+shift — exactly what `XLookupString` selects from).
#[derive(Debug, Clone)]
pub struct KeySymTable {
    pub first: u8,
    pub per: u8, // keysyms_per_keycode (4 on every X server we target)
    pub syms: Vec<u32>,
}

impl KeySymTable {
    pub fn syms_for(&self, keycode: u16) -> [u32; 4] {
        let mut out = [ks::NO_SYMBOL; 4];
        let per = self.per as usize;
        let idx = (keycode as usize - self.first as usize) * per;
        if (keycode as usize) < self.first as usize { return out; }
        for (o, v) in out.iter_mut().zip(self.syms.iter().skip(idx).take(per)) { *o = *v; }
        out
    }
}

/// Choose the keysym for a key event the way XLookupString does: level = shift +
/// AltGr·2, and a NoSymbol slot falls back to the next lower usable level.
pub fn select_level(syms: [u32; 4], shift: bool, altgr: bool) -> u32 {
    let hi = if altgr { syms[3] } else if shift { syms[1] } else { syms[0] };
    if hi != ks::NO_SYMBOL { return hi; }
    let lo = if altgr { syms[2] } else { syms[0] };
    if lo != ks::NO_SYMBOL { return lo; }
    syms[0]
}

/// Decode a key event into a `keys::KeyEvent`. `down_keys` carries the auto-repeat
/// state: with detectable-auto-repeat OFF (the X default, and what WebKit saw), a
/// hardware auto-repeat arrives as repeated KeyPress with NO KeyRelease between —
/// "KeyPress for a keycode already down" is therefore a repeat. A KeyRelease marked
/// `KEY_IS_REPEAT` (bit 30) is the synthetic pre-repeat release and must NOT clear
/// the down state (only the real release does).
pub fn decode_key(keycode: u16, syms: [u32; 4], effective_mods: u32, key_flags: u32,
                  down: bool, down_keys: &mut HashSet<u16>, _t_ms: u64) -> InputEvent {
    // `_t_ms`: the spec's Key variant carries no timestamp (dispatch is state-machine
    // driven); kept for call-site symmetry with the pointer/touch decoders.
    let shift = effective_mods & mods::SHIFT != 0;
    let altgr = effective_mods & mods::MODE_SWITCH != 0;
    let sym = select_level(syms, shift, altgr);
    let repeat = down && !down_keys.insert(keycode); // insert()==false ⇒ was already down
    if !down && key_flags & KEY_IS_REPEAT == 0 { down_keys.remove(&keycode); }
    let dom = keysym_to_dom_key(sym);
    // from_dom_key already folds digits to Key::Digit and single chars to Key::Char,
    // so the X level selection above fully determines the DOM `key`.
    let key = Key::from_dom_key(&dom);
    InputEvent::Key { down, key: KeyEvent {
        key,
        code: keycode, // FX44: the raw X keycode (an allocation here was one String per key event); `KeyEvent::code_str` renders it
        ctrl: effective_mods & mods::CONTROL != 0,
        alt: effective_mods & mods::MOD1_ALT != 0,
        shift: effective_mods & mods::SHIFT != 0,
        meta: effective_mods & mods::MOD4_SUPER != 0,
        repeat,
    } }
}

impl fmt::Display for InputEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result { f.write_str(&self.probe_line()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::device::XI_POINTER_EMULATED;
    use crate::input::keysyms::{is_modifier_keysym, keysym_digit};

    #[test]
    fn fp1616_fixed_point_conversion_is_exact_both_signs() {
        assert_eq!(fp1616_to_px(0), 0.0);
        assert_eq!(fp1616_to_px(65536), 1.0);
        assert_eq!(fp1616_to_px(0x0001_8000), 1.5);
        assert_eq!(fp1616_to_px(1), 1.0 / 65536.0);
        assert_eq!(fp1616_to_px(-65536), -1.0);
        assert_eq!(fp1616_to_px(-98304), -1.5); // floor split: (-2) + 0.5
        assert_eq!(fp1616_to_px(i32::MIN), -32768.0);
        assert_eq!(fp1616_to_px(0x1234_5678), 4660.3377685546875); // 0x5678/65536 = 0.3377685546875
    }

    #[test]
    fn touch_id_lifecycle_stable_across_begin_update_end() {
        let b = decode_touch(TouchPhase::Begin, 7, 0x0064_0000, 0x0032_0000, 10);
        let u = decode_touch(TouchPhase::Update, 7, 0x0065_8000, 0x0032_0000, 26);
        let e = decode_touch(TouchPhase::End, 7, 0x0065_8000, 0x0033_0000, 41);
        let ids = |ev: &InputEvent| match ev {
            InputEvent::TouchBegin { id, .. } | InputEvent::TouchUpdate { id, .. } | InputEvent::TouchEnd { id, .. } => *id,
            _ => unreachable!(),
        };
        assert_eq!((ids(&b), ids(&u), ids(&e)), (7, 7, 7));
        assert_eq!(b, InputEvent::TouchBegin { id: 7, x: 100.0, y: 50.0, t_ms: 10 });
        assert!(matches!(u, InputEvent::TouchUpdate { x, .. } if (x - 101.5).abs() < 1e-9));
        assert!(matches!(e, InputEvent::TouchEnd { y, t_ms, .. } if (y - 51.0).abs() < 1e-9 && t_ms == 41));
    }

    #[test]
    fn emulated_pointer_events_are_dropped_real_mouse_passes() {
        let d = decode_pointer(PointerPress::Press, 1, XI_POINTER_EMULATED, 0, 0, 5);
        let m = decode_pointer(PointerPress::Motion, 1, XI_POINTER_EMULATED, 0, 0, 6);
        assert_eq!(d, None, "touch-emulated ButtonPress must not double-deliver");
        assert_eq!(m, None, "touch-emulated Motion must not double-deliver");
        let r = decode_pointer(PointerPress::Press, 1, 0, 0x00c8_0000, 0x0064_0000, 7);
        assert_eq!(r, Some(InputEvent::PointerDown { button: 1, x: 200.0, y: 100.0, t_ms: 7 }));
        // Wheel: press of 4/5 folds to a directional Wheel carrying the point; its release is
        // dropped, and 6/7 (horizontal) are dropped at the decode.
        assert_eq!(decode_pointer(PointerPress::Press, 4, 0, 0, 0, 8), Some(InputEvent::Wheel { x: 0.0, y: 0.0, up: true }));
        assert_eq!(decode_pointer(PointerPress::Press, 6, 0, 0, 0, 8), None);
        assert_eq!(decode_pointer(PointerPress::Release, 4, 0, 0, 0, 9), None);
        // Plain hover motion (button 0) passes through.
        assert!(matches!(decode_pointer(PointerPress::Motion, 0, 0, 0, 0, 10),
                         Some(InputEvent::PointerMove { button: 0, .. })));
    }

    #[test]
    fn keysym_map_covers_the_1526_vocabulary_including_shift() {
        assert_eq!(keysym_to_dom_key(ks::ESCAPE), "Escape");
        assert_eq!(keysym_to_dom_key(ks::BACKSPACE), "Backspace");
        assert_eq!(keysym_to_dom_key(ks::ENTER), "Enter");
        assert_eq!(keysym_to_dom_key(ks::KP_ENTER), "Enter");
        assert_eq!(keysym_to_dom_key(0x0020), " ");
        assert_eq!(keysym_to_dom_key(ks::LEFT), "ArrowLeft");
        assert_eq!(keysym_to_dom_key(ks::END), "End");
        assert_eq!(keysym_to_dom_key(ks::DELETE), "Delete");
        assert_eq!(keysym_to_dom_key(0x0035), "5"); // top-row 5
        assert_eq!(keysym_digit(0x0035), Some(5));
        assert_eq!(keysym_digit(0xffb6), Some(6)); // KP_6
        assert_eq!(keysym_to_dom_key(0x0025), "%"); // Shift+5 level — DOM key is '%'
        assert_eq!(keysym_to_dom_key(ks::F1), "F1");
        assert_eq!(keysym_to_dom_key(ks::F12), "F12");
        assert_eq!(keysym_to_dom_key(ks::F13), "F13");
        assert_eq!(keysym_to_dom_key(0x0100_2764), "❤"); // Unicode-range keysym
        assert_eq!(keysym_to_dom_key(0xff00), "Unmapped(0xff00)");
        assert!(is_modifier_keysym(ks::ALT_L) && is_modifier_keysym(ks::SUPER_L));
        assert!(!is_modifier_keysym(ks::ESCAPE));
    }

    #[test]
    fn shift_level_selection_matches_x_lookup_string() {
        let row5 = [0x0035, 0x0025, ks::NO_SYMBOL, ks::NO_SYMBOL]; // '5' / '%'
        assert_eq!(select_level(row5, false, false), 0x0035);
        assert_eq!(select_level(row5, true, false), 0x0025);
        // NoSymbol fall-through: shift slot empty ⇒ base wins (DOM key stays '5').
        let kp = [0xffb6, ks::NO_SYMBOL, ks::NO_SYMBOL, ks::NO_SYMBOL];
        assert_eq!(select_level(kp, true, false), 0xffb6);
        // AltGr pair.
        let eu = [0x0035, 0x0025, 0x20ac, ks::NO_SYMBOL];
        assert_eq!(select_level(eu, false, true), 0x20ac);
    }

    #[test]
    fn key_repeat_detected_from_press_without_release_and_mods_captured() {
        let mut down = HashSet::new();
        let enter = [ks::ENTER, ks::NO_SYMBOL, ks::NO_SYMBOL, ks::NO_SYMBOL];
        let k1 = decode_key(36, enter, 0, 0, true, &mut down, 0);
        let k2 = decode_key(36, enter, 0, 0, true, &mut down, 33); // auto-repeat
        let InputEvent::Key { key: a, down: true } = k1 else { panic!("key-down expected") };
        let InputEvent::Key { key: b, down: true } = k2 else { panic!("key-down expected") };
        assert!(!a.repeat && b.repeat, "KeyPress while already down is a repeat");
        assert_eq!(a.key, Key::Enter);
        // Synthetic pre-repeat release (KEY_IS_REPEAT) keeps the down state alive.
        decode_key(36, enter, 0, KEY_IS_REPEAT, false, &mut down, 66);
        let k3 = decode_key(36, enter, 0, 0, true, &mut down, 67);
        let InputEvent::Key { key: c, .. } = k3 else { panic!() };
        assert!(c.repeat, "repeat chain survives synthetic release");
        // Real release clears: the next press is fresh.
        decode_key(36, enter, 0, 0, false, &mut down, 500);
        let k4 = decode_key(36, enter, 0, 0, true, &mut down, 900);
        let InputEvent::Key { key: d, .. } = k4 else { panic!() };
        assert!(!d.repeat);
        // Modifiers surface on the KeyEvent (Ctrl+Alt+T parity needs them).
        let t = [0x0074, 0x0054, ks::NO_SYMBOL, ks::NO_SYMBOL];
        let ev = decode_key(28, t, mods::CONTROL | mods::MOD1_ALT | mods::SHIFT | mods::MOD4_SUPER, 0, true, &mut down, 0);
        let InputEvent::Key { key: e, .. } = ev else { panic!() };
        assert!(e.ctrl && e.alt && e.shift && e.meta);
        assert_eq!(e.key, Key::Char('T')); // Shift held ⇒ level-1 keysym 'T', like the DOM
    }
}
