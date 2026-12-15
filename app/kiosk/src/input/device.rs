//! `device` — the connection half of the D4 spine: the XI2 version handshake, typed
//! `XISelectEvents` on our window, the device registry (master/slave, touch vs
//! pointer) and `InputSource`, the non-blocking pump a future frame loop calls once
//! per frame. All XI2 traffic goes through x11rb's typed API — no hand-built bytes.
//!
//! ## Why the previous raw-byte attempt failed (what was actually wrong)
//! Its "x11rb serializes wrong" comments are false; re-verified against
//! x11rb-protocol 0.13.2 and the xorg-server 21.1.22 source this rig's Xvfb and the
//! Pi's server both run:
//! * `xinput::xi_query_version` sends XI2 minor 47 (`XI_QUERY_VERSION_REQUEST`,
//!   xinput.rs:11611) and `xi_select_events` minor 46 — the same minors libXi sends.
//! * `EventMask::serialize` writes the mask length as the count of 4-byte mask words,
//!   and 21.1 reads it the same way: `ProcXISelectEvents` validates
//!   `len += sizeof(xXIEventMask) + evmask->mask_len * 4` and calls
//!   `XISetEventMask(…, evmask->mask_len * 4, …)` (Xi/xiselectev.c, tag
//!   xorg-server-21.1.22). A one-element `mask` vec is therefore a valid 4-byte mask
//!   carrying every bit we need (touch bits 18-21 live in word 0).
//! The real bugs were protocol-order and self-inflicted: (1) no `XIQueryVersion` on
//! the connection — the server only honors XI2 requests from a client that negotiated
//! an XI2 version first, and x11rb never sends it implicitly; (2) the code never read
//! the X errors back, so rejections were "explained" by blaming the serializer. Its
//! one *empirical* observation was right: on this rig's Xvfb 21.1.22-1ubuntu1.3 both
//! `XIQueryDevice(256)` and `XISelectEvents(256)` (XIAllMasterDevices) come back
//! XinputDevice/BadDevice — upstream 21.1 accepts the pseudo-id, the Ubuntu build
//! does not — so the per-master fallback in `select_event_masks` is the path this
//! server actually takes. And because the select error arrives *asynchronously* as an
//! `Event::Error` (not from `sync`), `select()` round-trips and reads it back; the
//! parked code's select "succeeded" only because nobody checked.
//!
//! ## Why no threads
//! `Connection::poll_for_event` is non-blocking (returns `Ok(None)` immediately when
//! nothing is queued), so `pump()` drains the X queue in a `while let` without ever
//! blocking the caller: a frame loop running at ≤ 60 Hz gets every event in the
//! inter-frame gap (X delivers sub-ms after input). A dedicated reader thread would
//! add a queue + locks on the exact path that must stay lock-free for scroll
//! latency, and buy nothing we need at kiosk rates. Blocking waits stay available
//! (`wait_for_event`) for callers that want them; the probe sleeps between polls.
//!
//! ## Touch ownership (why no grab today)
//! With the touch mask selected we are a *listening* client: X sends
//! `TouchBegin/Update/End` plus `TouchOwnership`. We do not grab, so we never
//! intercept other clients' input — correct for the probe, and correct beside the
//! live kiosk during device runs (D10): selection conflicts are checked per
//! *window* (xiselectev.c `check_for_touch_selection_conflicts`), and our probe
//! selects on its own override-redirect window, never the kiosk's. x11rb 0.13.2 does
//! not generate XIBeginGrabDevice; when the kiosk itself needs exclusive touches
//! (D5), that is a follow-up (XI2 minor ≥ 2), explicitly out of scope for D4.

use std::collections::HashSet;
use std::time::Instant;

use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, DeviceType, EventMask, XIEventMask};
use x11rb::protocol::Event;

use crate::x11::X11;

use super::xevents::{
    decode_key, decode_pointer, decode_touch, InputEvent, KeySymTable, PointerPress, TouchPhase,
};

/// Bit `n` of a 32-bit XI2 event-mask word: `1 << n`, and **0 when `n` is outside the word**.
/// Built with `checked_shl`, never `<<`: `1u32 << 32` aborts under debug overflow checks
/// (plain `cargo test`) while release silently masks the count, so a probe of a
/// non-existent bit would make the mask mean two different things per profile. Every mask
/// bit — production constants and tests alike — goes through this one function.
pub(crate) const fn mask_bit(n: u32) -> u32 {
    match 1u32.checked_shl(n) {
        Some(v) => v,
        None => 0,
    }
}

pub const XI_POINTER_EMULATED: u32 = mask_bit(16); // XI2 spec 12.7, xinput.h XIPointerEmulated

/// XI2 event-selection bits we need on our window (XI2.h word 0): KeyPress|KeyRelease|
/// ButtonPress|ButtonRelease|Motion|TouchBegin|TouchUpdate|TouchEnd|TouchOwnership.
/// Xorg 21.1 rejects a touch selection that omits any of the three touch events, so
/// they travel together; Raw* bits are omitted because they are only valid on a root
/// window and our probe window is override-redirect. Core event masks are
/// deliberately NOT selected: with an XI2 mask the server delivers masters as XI2
/// generic events, and the same XIPointerEmulated flag is visible for every pointer
/// event (core events would hide it).
pub const XI_MASK: u32 = mask_bit(2) | mask_bit(3) | mask_bit(4) | mask_bit(5) | mask_bit(6)
    | mask_bit(18) | mask_bit(19) | mask_bit(20) | mask_bit(21);

pub const XI_ALL_MASTER_DEVICES: u16 = 0x100;

#[derive(Debug, Clone)]
pub struct DeviceRec {
    pub id: u16,
    pub name: String,
    pub master: bool,
    pub pointer: bool, // pointer-classed (master pointer or slave pointer)
    pub keyboard: bool,
    pub touch: bool,   // has an XI Touch class (slave); masters roll this up from slaves
    pub attachment: u16, // slave → its master; master → itself
}

/// Registry from one typed `XIQueryDevice(XIAllMasterDevices)`: every master and
/// slave, classified per class list. Event `deviceid` is always the master;
/// `sourceid` is the physical slave — registry lookups by sourceid name the hardware.
#[derive(Debug, Clone, Default)]
pub struct DeviceRegistry { pub devices: Vec<DeviceRec> }

impl DeviceRegistry {
    pub fn scan(x: &X11) -> DeviceRegistry {
        let infos = match xi_query(x, XI_ALL_MASTER_DEVICES) {
            Ok(v) => v,
            Err(err) => {
                // Servers that reject the XIAllMasterDevices pseudo-id: scan ids 1..=64.
                eprintln!("XIQueryDevice(all-masters) rejected ({err}); falling back to per-id scan");
                let mut acc = Vec::new();
                for id in 1u16..=64 {
                    match xi_query(x, id) { Ok(mut v) => acc.append(&mut v), Err(_) => break }
                }
                acc
            }
        };
        if infos.is_empty() { eprintln!("XIQueryDevice returned 0 devices"); }
        finish_scan(&infos)
    }

    pub fn get(&self, id: u16) -> Option<&DeviceRec> { self.devices.iter().find(|d| d.id == id) }
    pub fn touch_masters(&self) -> impl Iterator<Item = &DeviceRec> {
        self.devices.iter().filter(|d| d.master && d.touch)
    }
}

fn xi_query(x: &X11, deviceid: u16) -> Result<Vec<xinput::XIDeviceInfo>, String> {
    xinput::xi_query_device(&x.conn, deviceid)
        .map_err(|e| e.to_string())?
        .reply().map_err(|e| e.to_string())
        .map(|r| r.infos)
}

/// Typed `XISelectEvents`, with the rejection *read back*: the request is unchecked
/// on the wire, so its X error can only arrive as an `Event::Error` in the event
/// stream (the old code's silent-failure root cause: it never checked at all, and
/// `ConnectionExt::sync` does not surface these — measured). Round-trip with
/// `get_input_focus` to force server processing — X's output stream is FIFO, so by
/// the time the round-trip reply lands, every earlier packet (including an error for
/// the select) is already buffered. Swallows this client's own early events
/// (Expose/FocusIn); nothing is injected before the probe is up, so nothing is lost.
fn select(x: &X11, masks: &[EventMask]) -> Result<(), String> {
    xinput::xi_select_events(&x.conn, x.win, masks).map_err(|e| e.to_string())?;
    x11rb::protocol::xproto::get_input_focus(&x.conn).map_err(|e| e.to_string())?
        .reply().map_err(|e| e.to_string())?;
    while let Some(ev) = x.conn.poll_for_event().map_err(|e| e.to_string())? {
        if let Event::Error(e) = ev { return Err(format!("{e:?}")); }
    }
    Ok(())
}

fn touch_key_button_mask() -> Vec<XIEventMask> { vec![XIEventMask::from(XI_MASK)] }

/// Select on the window: one call on `XIAllMasterDevices` first (the libXi-idiomatic
/// shape); if the server rejects the pseudo-id, one call carrying each master id from
/// the registry. Both shapes are the same typed request, only the deviceid differs.
fn select_event_masks(x: &X11, masters: &[u16]) {
    let all = [EventMask { deviceid: XI_ALL_MASTER_DEVICES, mask: touch_key_button_mask() }];
    match select(x, &all) {
        Ok(()) => return,
        Err(e) => eprintln!("XISelectEvents(XIAllMasterDevices) rejected ({e}); selecting masters individually"),
    }
    let per_master: Vec<EventMask> = masters
        .iter()
        .map(|id| EventMask { deviceid: *id, mask: touch_key_button_mask() })
        .collect();
    select(x, &per_master).expect("per-master XISelectEvents");
}

fn finish_scan(infos: &[xinput::XIDeviceInfo]) -> DeviceRegistry {
    let mut reg = DeviceRegistry::default();
    for d in infos {
        if reg.devices.iter().any(|e| e.id == d.deviceid) { continue; } // per-id scan overlaps
        let touch = d.classes.iter().any(|c| matches!(c.data,
            xinput::DeviceClassData::Touch(_) | xinput::DeviceClassData::Gesture(_)));
        let master = matches!(d.type_, DeviceType::MASTER_POINTER | DeviceType::MASTER_KEYBOARD);
        reg.devices.push(DeviceRec {
            id: d.deviceid,
            name: String::from_utf8_lossy(&d.name).to_string(),
            master,
            pointer: matches!(d.type_, DeviceType::MASTER_POINTER | DeviceType::SLAVE_POINTER),
            keyboard: matches!(d.type_, DeviceType::MASTER_KEYBOARD | DeviceType::SLAVE_KEYBOARD),
            touch,
            attachment: d.attachment,
        });
    }
    // Virtual-touch roll-up onto master pointers (matches libinput/WebKit view).
    let touch: Vec<u16> = reg.devices.iter().filter(|s| s.touch).map(|s| s.attachment).collect();
    for m in reg.devices.iter_mut().filter(|m| m.master && m.pointer) {
        if touch.contains(&m.id) { m.touch = true; }
    }
    reg
}

/// The pump: holds the keycode→keysym table, the per-key down state (auto-repeat
/// detection), the touch-id lifecycle checker, and a monotonic clock for `t_ms`.
pub struct InputSource {
    reg: DeviceRegistry,
    keys: KeySymTable,
    down_keys: HashSet<u16>,
    t0: Instant,
    active_touches: HashSet<u32>,
    pub touch_seq_errors: u64,
    /// FX7-T3: the X connection went away (the server exited before us, or the socket died).
    /// The pump reports it once and stops touching the connection; the frame loop then leaves.
    pub conn_lost: bool,
}

impl InputSource {
    /// Negotiates XI2 2.2, selects the mask on `x.win`, takes keyboard focus
    /// (override-redirect windows are not focus-managed by the WM; explicit
    /// SetInputFocus is what the kiosk needs anyway), scans devices, reads the keymap.
    /// Order is load-bearing: every other XI2 call requires the version handshake.
    pub fn new(x: &X11) -> InputSource {
        let v = xinput::xi_query_version(&x.conn, 2, 2)
            .expect("XIQueryVersion send").reply().expect("XIQueryVersion reply");
        eprintln!("XI2 negotiated {}.{}", v.major_version, v.minor_version);
        let reg = DeviceRegistry::scan(x);
        let masters: Vec<u16> = reg.devices.iter().filter(|d| d.master).map(|d| d.id).collect();
        select_event_masks(x, &masters);
        x11rb::protocol::xproto::set_input_focus(&x.conn,
            x11rb::protocol::xproto::InputFocus::PARENT, x.win, 0u32)
            .expect("SetInputFocus"); // revert_to=Parent so focus returns to the root when we vanish
        x.conn.flush().expect("flush");
        let setup = x.conn.setup();
        let count = setup.max_keycode - setup.min_keycode + 1;
        let reply = x11rb::protocol::xproto::get_keyboard_mapping(&x.conn, setup.min_keycode, count)
            .expect("GetKeyboardMapping").reply().expect("keymap reply");
        let keys = KeySymTable { first: setup.min_keycode, per: reply.keysyms_per_keycode, syms: reply.keysyms };
        InputSource { reg, keys, down_keys: HashSet::new(),
                      t0: Instant::now(), active_touches: HashSet::new(), touch_seq_errors: 0, conn_lost: false }
    }

    pub fn registry(&self) -> &DeviceRegistry { &self.reg }
    pub fn device_name(&self, id: u16) -> String { self.reg.get(id).map(|d| d.name.clone()).unwrap_or_else(|| format!("id{id}")) }

    /// Frame-loop API: drain everything queued, decode to `InputEvent`s, never block.
    pub fn pump(&mut self, x: &X11) -> Vec<InputEvent> { self.drain(x).into_iter().map(|(_, _, e)| e).collect() }

    /// Same, carrying `(deviceid, sourceid)` — probes/telemetry only; the frame loop
    /// (D5) wants the plain `pump()`. Filtered events (emulated pointers, wheel
    /// releases) are dropped entirely — never placeholder-emitted.
    pub fn drain(&mut self, x: &X11) -> Vec<(u16, u16, InputEvent)> {
        let mut out = Vec::new();
        loop {
            let ev = match x.conn.poll_for_event() {
                Ok(Some(e)) => e,
                Ok(None) => break,
                // FX7-T3: a session teardown (X server gone) used to panic here on EVERY exit
                // (30 of them in one device log). A lost connection is a normal end: say so
                // once and let the caller leave the frame loop with status 0.
                Err(_) => {
                    if !self.conn_lost { eprintln!("X connection closed — exiting"); }
                    self.conn_lost = true;
                    break;
                }
            };
            if input_debug() { eprintln!("raw {ev:?}"); } // FX45: env read once, not per X event
            let t_ms = self.t0.elapsed().as_millis() as u64;
            let decoded: Option<(u16, u16, InputEvent)> = match ev {
                Event::XinputTouchBegin(e) => { self.touch_lifecycle(e.detail, true);
                    Some((e.deviceid, e.sourceid, decode_touch(TouchPhase::Begin, e.detail, e.event_x, e.event_y, t_ms))) }
                Event::XinputTouchUpdate(e) =>
                    Some((e.deviceid, e.sourceid, decode_touch(TouchPhase::Update, e.detail, e.event_x, e.event_y, t_ms))),
                Event::XinputTouchEnd(e) => { self.touch_lifecycle(e.detail, false);
                    Some((e.deviceid, e.sourceid, decode_touch(TouchPhase::End, e.detail, e.event_x, e.event_y, t_ms))) }
                Event::XinputButtonPress(e) => decode_pointer(PointerPress::Press, e.detail, u32::from(e.flags), e.event_x, e.event_y, t_ms)
                    .map(|iev| (e.deviceid, e.sourceid, iev)),
                Event::XinputButtonRelease(e) => decode_pointer(PointerPress::Release, e.detail, u32::from(e.flags), e.event_x, e.event_y, t_ms)
                    .map(|iev| (e.deviceid, e.sourceid, iev)),
                Event::XinputMotion(e) => decode_pointer(PointerPress::Motion, 0, u32::from(e.flags), e.event_x, e.event_y, t_ms)
                    .map(|iev| (e.deviceid, e.sourceid, iev)),
                Event::XinputKeyPress(e) => Some((e.deviceid, e.sourceid, decode_key(e.detail as u16, self.keys.syms_for(e.detail as u16),
                    e.mods.effective, u32::from(e.flags), true, &mut self.down_keys, t_ms))),
                Event::XinputKeyRelease(e) => Some((e.deviceid, e.sourceid, decode_key(e.detail as u16, self.keys.syms_for(e.detail as u16),
                    e.mods.effective, u32::from(e.flags), false, &mut self.down_keys, t_ms))),
                _ => None, // Enter/Leave/Focus/Ownership/DeviceChanged/Property/Raw*: not InputEvents (D5 adds gesture routing)
            };
            if let Some(triple) = decoded { out.push(triple); }
        }
        out
    }

    fn touch_lifecycle(&mut self, id: u32, begin: bool) {
        let fresh = if begin { self.active_touches.insert(id) } else { self.active_touches.remove(&id) };
        if !fresh { self.touch_seq_errors += 1; }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use x11rb::protocol::xinput::{DeviceClass, DeviceClassData, DeviceClassDataTouch, DeviceType, TouchMode, XIDeviceInfo};

    fn info(id: u16, ty: DeviceType, attach: u16, name: &[u8], touch: bool) -> XIDeviceInfo {
        XIDeviceInfo {
            deviceid: id, type_: ty, attachment: attach, enabled: true,
            name: name.to_vec(),
            classes: if touch { vec![DeviceClass { len: 0, sourceid: id,
                data: DeviceClassData::Touch(DeviceClassDataTouch { mode: TouchMode::DIRECT, num_touches: 10 }) }] } else { vec![] },
        }
    }

    #[test]
    fn registry_classifies_masters_slaves_and_rolls_touch_up() {
        let infos = vec![
            info(3, DeviceType::MASTER_POINTER, 3, b"Virtual core pointer", false),
            info(4, DeviceType::MASTER_KEYBOARD, 4, b"Virtual core keyboard", false),
            info(9, DeviceType::SLAVE_KEYBOARD, 4, b"keyboard2", false),
            info(11, DeviceType::SLAVE_POINTER, 3, b"Touch-Dev USB touchscreen", true),
        ];
        let reg = finish_scan(&infos);
        let m = reg.get(3).unwrap();
        assert!(m.master && m.pointer && m.touch, "touch slave rolls up to its master pointer");
        assert!(reg.get(4).unwrap().master && !reg.get(4).unwrap().touch);
        let s = reg.get(11).unwrap();
        assert!(s.touch && !s.master && s.pointer);
        assert_eq!(s.attachment, 3);
        assert_eq!(reg.touch_masters().map(|d| d.id).collect::<Vec<_>>(), vec![3]);
        // A per-id fallback scan overlaps itself; dedup keeps one entry per device.
        let doubled = [infos.as_slice(), infos.as_slice()].concat();
        assert_eq!(finish_scan(&doubled).devices.len(), 4);
    }

    #[test]
    fn mask_carries_all_touch_bits_together_and_no_root_only_bits() {
        // Xorg 21.1 (xiselectev.c): touch selection is rejected unless Begin, Update
        // and End are all set at once; Raw* bits are rejected on non-root windows;
        // gesture-swipe bits would need mask words >= 2 (we send word 0 only).
        // The probes go through `mask_bit`, not `1 << b`: bit 32 does not exist in a u32
        // word, and `1 << 32` would abort under the debug overflow check.
        for b in [18u32, 19, 20, 21] { assert_ne!(XI_MASK & mask_bit(b), 0, "touch bit {b} missing"); }
        for b in [2u32, 3, 4, 5, 6] { assert_ne!(XI_MASK & mask_bit(b), 0, "core bit {b} missing"); }
        for b in [24u32, 25, 26, 27, 30, 31, 32] { assert_eq!(XI_MASK & mask_bit(b), 0, "forbidden bit {b} set"); }
        assert_eq!(XI_ALL_MASTER_DEVICES, 0x100);
        assert_eq!(XI_POINTER_EMULATED, mask_bit(16));
    }

    #[test]
    fn mask_bit_is_out_of_word_safe_in_debug_and_release() {
        // Regression guard for the debug-only panic: a bit index at or past the word width
        // is 0, never a shift overflow. `1u32 << 32` aborts under `debug-assertions` (plain
        // `cargo test`) but wraps to `1 << 0` in release — two different masks per profile.
        // `mask_bit` is a single `const fn` with `checked_shl`, so both profiles agree.
        assert_eq!(mask_bit(0), 1);
        assert_eq!(mask_bit(15), 0x8000);
        assert_eq!(mask_bit(31), 0x8000_0000);
        for b in [32u32, 33, 56, 64, 65, u32::MAX] {
            assert_eq!(mask_bit(b), 0, "bit {b} is outside the 32-bit mask word");
        }
        // The shipped mask is one fixed value regardless of profile: core bits 2-6
        // (0x7C) plus touch bits 18-21 (0x3C_0000), and nothing else.
        assert_eq!(XI_MASK, 0x003C_007C);
        assert_eq!(XI_POINTER_EMULATED, 0x0001_0000);
    }
}

/// FX45: `DASHGO_INPUT_DEBUG`, read once.
fn input_debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("DASHGO_INPUT_DEBUG").is_some())
}
