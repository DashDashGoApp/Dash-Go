//! `input` — T4 native input-logic ports (plan D1+). Pure state machines replayed
//! against fixtures recorded from the frozen 1.5.x JS by `tools/recorder/`.
//! `map_osk`: the MAP on-screen keyboard (the second keyboard, full-screen map search),
//! K0 audit §2.12, with the owner-ruled F4 fix (plan D25) applied.
//! `keys`: the keydown vocabulary (DOM `key` names). `key_dispatch`: the dispatch table —
//! live-listener phases, guards and merged preventDefault. `key_surfaces`: the 17 live
//! 1.5.26 keydown listeners as pure per-surface state functions (K0 matrix §5, T4 D2).
//! `tap`: the 1.5.26 tap primitive (tap.js) as a pure gesture state machine over the D4
//! stream — hold/move/cluster/gap/double+triple/scroll-cancel + the pressed-pulse hook.
//! `scroller` + `scroll_tuning`: the T4 scroll physics core (drag tracking, WebKitGTK
//! 2.52.6 kinetic fling + smooth scroll-to ports) and their one constants
//! file; every tunable lives in `scroll_tuning`, all values cited to the tag.
//! `xevents`: D4 event spine — typed `InputEvent` stream (XI2 touch begin/update/end,
//! pointer, wheel, key) with timestamps; the pure decode half (FP16.16 coords, keysym
//! map, XIPointerEmulated filter, repeat detection). `device`: the XI2 pump, device
//! registry and window event masks. `keysyms`: X keysym → DOM key table.
pub mod device;
pub mod drag;
pub mod key_dispatch;
pub mod key_state;
pub mod key_surfaces;
pub mod keys;
pub mod keysyms;
pub mod map_osk;
pub mod scroller;
pub mod scroll_tuning;
pub mod kinetic;
pub mod unit_bezier;
pub mod tap;
pub mod xevents;
