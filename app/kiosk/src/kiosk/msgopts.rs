//! F5 — the MESSAGE OPTIONS popup's trigger and its three writes.
//!
//! ## Trigger (verbatim rule)
//! `attachTaps({maxTaps:3, gap:800, moveTol:32})` on `#compliment` (`messages-options.js:196-224`)
//! opens `openMessageOptionsPopup()`; presses on `#sun, #stale, .cb-launch, button, a, input,
//! textarea, select` never count. The kiosk already resolves that gesture to
//! `Action::MessageOptions` (`actions::triple_gap_ms`, 800 ms), so this module only opens the
//! surface — `scene_build::popup_message` paints it.
//!
//! ## What the buttons write (and where)
//! * `Skip once` — `closeScrim(); forceNextCompliment();` (`:166`): the popup closes and the lane
//!   rotates NOW. Native: [`request_skip`] is taken by the frame loop's rotation block, so the next
//!   pick runs on the same wake instead of at the dwell deadline.
//! * `Show fewer like this` — `showFewerMessagesLike(item)` then the same force
//!   (`messages-core.js:195-201`): `prefs.less[category] = clamp(cur*0.65, 0.25, 1)` written to the
//!   `dashboard:messageCategoryPrefs:v1` document (native: [`PREFS_FILE`], the file the T6 importer
//!   filled). [`fewer`] writes exactly `RotationState::to_prefs_json`, then the lane follows on the
//!   same forced pick.
//! * `Hide this message` / `Remove this message` — `messageActionFor(item)`'s POST
//!   (`/api/compliments/delete` &c., `messages-options.js:1-10`), then `loadCompliments()` and the
//!   forced pick. Native: [`remove`] posts the same JSON body to the same loopback route.
//! * `Cancel` — `closeScrim()` only (`:171`).
//!
//! NAMED GAP: 1.5.26 gates the destructive action behind `messageOneShotUnlock` (a PIN pad,
//! `:76-140`) when the control server answers 401 `locked`. The native port does not build that
//! keypad; a locked answer paints the truthful `msgpopstatus` line (`Could not update message:
//! locked`) instead of pretending the edit landed.
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

use crate::data::model::Settings;
use crate::messages::{MessageItem, RotationState};
use crate::render::{Replay, Scene};
use crate::scene_build::popup_message::{self, build_popup_message, build_popup_message_status, MessagePopup};
use crate::visual::styles::StyleTable;

use super::overlay::{Overlay, OverlayKind, OverlaySlot};
use super::actions::Action;
use super::msgpin::{self, Ran};
use super::rotator;

// FX44 (F12): the message popup's write machine — the request lane, the `Saving…` line and the
// one-shot PIN pad. Declared here (its own file) so the module sits with the surface it serves;
// `mod.rs` registers `msgopts` only.
#[path = "msgact.rs"]
pub mod msgact;

/// The rotating item the lane is showing, as the popup needs it (`shell.item = {...item}`,
/// `messages-options.js:166`). Published by `frame_msg::rotate` after every pick.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub text: String,
    pub kind: String,
    pub category: String,
    pub id: String,
    pub default_key: String,
    pub source: String,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);
static SKIP: AtomicBool = AtomicBool::new(false);
static PORT: AtomicU16 = AtomicU16::new(0);
static CATEGORY: Mutex<Option<String>> = Mutex::new(None);

/// Record the message the lane just switched to (`recordMessagePick`'s item).
pub fn remember(item: &MessageItem) {
    let shown = Shown {
        text: item.text.clone(),
        kind: item.kind.as_str().to_string(),
        category: item.category.clone(),
        id: if item.has_id { item.id_text.clone() } else { String::new() },
        default_key: item.default_key.clone(),
        source: item.source.clone(),
    };
    if let Ok(mut s) = SHOWN.lock() {
        *s = Some(shown);
    }
}

/// F27b-2: forget the recorded item — used when a fade is interrupted in its OUT leg, so the pick
/// it carried never reaches the screen (`messages-rotation.js:35-44` discards it). The popup then
/// falls back to the text the lane actually paints, exactly as before the first rotation.
pub fn forget() {
    if let Ok(mut s) = SHOWN.lock() {
        *s = None;
    }
}

/// The item the popup describes. Before the first rotation the lane paints the first loaded
/// message (`scene::build`), which carries no category — the popup then paints its quote with the
/// generic `message` label and no Remove button, exactly as a kindless item does in 1.5.26.
pub fn shown(fallback_text: &str) -> Shown {
    if let Ok(s) = SHOWN.lock()
        && let Some(v) = s.as_ref() {
            return v.clone();
        }
    Shown { text: fallback_text.to_string(), ..Shown::default() }
}

/// The run's control-server port (set once at boot next to the map fetch).
pub fn use_port(port: Option<u16>) {
    PORT.store(port.unwrap_or(0), Ordering::Relaxed);
}

/// The run's control-server port, shared with the other loopback surfaces (F6 reads it too).
pub fn port() -> Option<u16> {
    match PORT.load(Ordering::Relaxed) {
        0 => None,
        p => Some(p),
    }
}

/// `forceNextCompliment()`: rotate on the next frame instead of at the dwell deadline.
pub fn request_skip() {
    SKIP.store(true, Ordering::Relaxed);
}

/// The frame loop's one poll: true once, on the wake after any force.
pub fn take_skip() -> bool {
    SKIP.swap(false, Ordering::Relaxed)
}

/// `showFewerMessagesLike` + `saveMessageCategoryPrefs` (`messages-core.js:195-201`): the prefs
/// DOCUMENT is rewritten in the rotator's own byte shape, so the lane's next pick weights the
/// category 0.65x lower.
pub fn fewer(category: &str) -> Result<String, String> {
    if category.is_empty() {
        return Ok(String::new());
    }
    let dir = rotator::state_dir();
    let mut state = RotationState::load(&serde_json::Value::Null, &read_json(&dir.join(rotator::PREFS_FILE)));
    state.show_fewer_messages_like(category);
    let body = state.to_prefs_json();
    write_atomic(&dir.join(rotator::PREFS_FILE), &body).map_err(|e| e.to_string())?;
    Ok(body)
}

fn read_json(path: &PathBuf) -> serde_json::Value {
    std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(serde_json::Value::Null)
}

fn write_atomic(path: &PathBuf, bytes: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

/// The F10 pad's asking seam: `(prompt) -> Some(digits)` when the household types a PIN, `None` when
/// they cancel. The kiosk input layer installs the pad session here (`set_pin_asker`); with no pad
/// mounted the seam is `None`, which is 1.5.26's own cancelled state — the action is NOT retried and
/// no status line is painted.
static PIN_ASK: Mutex<Option<fn(&str) -> Option<String>>> = Mutex::new(None);

/// Install (or clear) the PIN pad that a `401 locked` message action hands over to.
pub fn set_pin_asker(f: Option<fn(&str) -> Option<String>>) {
    if let Ok(mut g) = PIN_ASK.lock() {
        *g = f;
    }
}

/// The destructive action (`runMessageAction`, `messages-options.js:56-75`) THROUGH the locked gate
/// (`:97-113`): POST the item's own route; a `401 locked` opens the one-shot PIN pad
/// (`/api/lock/message-action {pin,path}`) and retries the SAME action once with the token.
/// `Ok(())` = the server accepted it, or the pad was cancelled (nothing was written, no error line).
pub fn remove(kind: &str, id: &str, default_key: &str) -> Result<(), String> {
    let Some((path, body)) = popup_message::action_for(kind, id, default_key) else {
        return Ok(());
    };
    let port = match PORT.load(Ordering::Relaxed) {
        0 => return Err("no control server".into()),
        p => p,
    };
    let ask = |prompt: &str| -> Option<String> {
        match PIN_ASK.lock().ok().and_then(|g| *g) {
            Some(f) => f(prompt),
            None => None,
        }
    };
    match msgpin::run(port, &path, &body, ask) {
        Ran::Done | Ran::DoneWithPin => Ok(()),
        // A cancelled pad leaves the message in place and paints nothing (`:50-96`).
        Ran::Cancelled => Ok(()),
        Ran::Failed(e) => Err(e),
    }
}

/// Open the popup for the message the lane is showing (or `fallback` before the first pick).
/// False = no style table, so the caller keeps its own `ACTION ... (emitted)` line.
pub fn open(slot: &mut OverlaySlot, fallback: &str, table: Option<&StyleTable>, base: &Scene, rp: &mut Replay) -> bool {
    let Some(table) = table else { return false };
    let s = shown(fallback);
    let act = popup_message::action_for(&s.kind, &s.id, &s.default_key).is_some();
    let p: MessagePopup = build_popup_message(&s.text, &s.kind, &s.source, act, table, base, rp);
    if let Ok(mut c) = CATEGORY.lock() {
        *c = Some(s.category.clone());
    }
    slot.open(Overlay::new(OverlayKind::MessagePopup, p.items, p.panel).with_dismiss(p.close));
    true
}

/// FX44 (F12): repaint the popup with `.msgpopstatus` carrying `status` — the machine's
/// `Saving…`/`PIN required…`/failure line. The body is the same body (`has_remove` is true because
/// the only caller is a surface that HAD a server action).
pub fn paint_status(slot: &mut OverlaySlot, s: (&str, &str, &str), status: &str,
                    table: &StyleTable, base: &Scene, rp: &mut Replay) {
    let p = build_popup_message_status(s.0, s.1, s.2, true, table, base, rp, status);
    slot.open(Overlay::new(OverlayKind::MessagePopup, p.items, p.panel).with_dismiss(p.close));
}

/// The four painted buttons of the open message popup, resolved from their OWN painted keys and
/// through the SAME action table (`actions::resolve_gesture_only`, whose rows are
/// `messages-options.js:142-145`) — one source of truth for what a button means. They are painted
/// INSIDE the panel, so `overlay::on_tap` swallowed every press on them before they could fire;
/// this read-back is what lets the slot's tap seam reach them. `None` = not a button of it.
pub fn button_at(slot: &mut OverlaySlot, x: f64, y: f64) -> Option<Action> {
    // FX44 (F12): while the one-shot PIN pad is up it owns every press (its own hit table from the
    // painted key boxes). `None` hands the press to `overlay::on_tap`, which swallows a press
    // inside the panel — a key repaint is not a dismissal.
    if msgact::pad_up() {
        msgact::tap(x, y);
        return None;
    }
    let o = slot.active()?;
    if o.kind() != OverlayKind::MessagePopup || !o.hit(x, y) {
        return None;
    }
    let mut best: Option<(usize, Action)> = None;
    for it in o.items() {
        let Some(key) = it.owner.as_deref() else { continue };
        if !key.contains("msgpopbtn") {
            continue;
        }
        let [x0, y0, x1, y1] = it.bbox;
        if x < x0 as f64 || x >= x1 as f64 || y < y0 as f64 || y >= y1 as f64 {
            continue;
        }
        // The label run under a button carries the button's key plus `~t0`: the BOX is the target,
        // so take the SHORTEST key that resolves (the button itself, not its text run).
        if let Some(a @ (Action::MessagePopupSkip | Action::MessagePopupFewer | Action::MessagePopupRemove | Action::MessagePopupCancel)) =
            crate::kiosk::actions::resolve_gesture_only(key, crate::kiosk::actions::TapGesture::Tap)
            && best.as_ref().is_none_or(|(n, _)| *n > key.len()) {
                best = Some((key.len(), a));
            }
    }
    best.map(|(_, a)| a)
}

/// F5: one `Action::MessagePopup*` — the four buttons `messages-options.js:142-171` defines.
/// `Some(line)` = it was one of them and the surface was closed (a non-empty line is the caller's
/// to print); `None` = not a message-popup action. The loop reaches it BOTH ways: through the
/// action table (a dashboard key) and through `surfaces::tap_app` (a press inside the open panel).
pub fn act(a: &Action, slot: &mut OverlaySlot) -> Option<String> {
    // FX44 (F12): the destructive button now runs 1.5.26's `runMessageAction` ON THE LOOP — the POST
    // leaves on the request lane, the popup paints `Saving…`, a 401 opens the one-shot pad and the
    // token retries the same action once. The surface stays UP until that machine closes it, so this
    // arm must not fall through to the `slot.close()` below.
    if *a == Action::MessagePopupRemove {
        let s = shown("");
        if msgact::start(&s.kind, &s.id, &s.default_key, &s.text) {
            return Some(String::new());
        }
        // No control server (or an item with no server action): 1.5.26 would not have painted the
        // button at all. Keep the old synchronous seam, which is also the tests' door.
        let line = match remove(&s.kind, &s.id, &s.default_key) {
            Ok(()) => {
                request_skip();
                String::new()
            }
            Err(e) => format!("Could not update message: {e}"),
        };
        slot.close();
        return Some(line);
    }
    let line = match a {
        Action::MessagePopupFewer => {
            let cat = category();
            request_skip();
            fewer(&cat).err().map(|e| format!("Could not update message: {e}")).unwrap_or_default()
        }
        Action::MessagePopupRemove => {
            let s = shown("");
            match remove(&s.kind, &s.id, &s.default_key) {
                Ok(()) => {
                    request_skip();
                    String::new()
                }
                Err(e) => format!("Could not update message: {e}"),
            }
        }
        Action::MessagePopupSkip => {
            request_skip();
            String::new()
        }
        Action::MessagePopupCancel => String::new(),
        _ => return None,
    };
    slot.close();
    Some(line)
}

/// The category the open popup belongs to (`Skip`/`Fewer` are the category-wide actions).
pub fn category() -> String {
    CATEGORY.lock().ok().and_then(|c| c.clone()).unwrap_or_default()
}

/// The lane's fallback text for the popup when no rotation has happened yet (the first loaded
/// message, which is what `scene::build` painted).
pub fn first_text(data: &crate::data::DashboardData) -> String {
    data.messages.compliment_texts.first().cloned().unwrap_or_default()
}

/// `complimentLiteProfile()`-independent: 1.5.26 holds the rotation for 120 s while the popup is up
/// (`holdMessageRotationForPopup`, `messages-options.js:120-129`). The native rotation is wall-clock
/// driven and the popup is modal (it owns every press), so nothing can rotate underneath it — a
/// documented no-op rather than an invented pause token.
pub fn hold_rotation(_settings: &Settings) {}
