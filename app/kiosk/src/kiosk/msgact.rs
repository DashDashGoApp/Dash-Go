//! FX44 (F12) — the message popup's write path ON THE LOOP: `runMessageAction` +
//! `messageOneShotUnlock` (`app/ui/js/messages-options.js:38-113`) as a per-frame machine.
//!
//! 1.5.26's sequence, step for step: the Remove/Hide button paints `Saving…` and POSTs the item's
//! own action (`:97-99`); a normal error paints `Could not update message: <msg>` in that line
//! (`:200`) with the popup up; a `locked` answer (`:38-41`) hands the SAME popup to the one-shot pad
//! (`:50-96`) — 4-8 digits, `/api/lock/message-action {pin,path}` for a one-shot token, then the
//! SAME action retried ONCE with it; a wrong code says `Wrong passcode. Try again.` (`:82-85`) and a
//! `too many|lockout|429` answer arms the server's countdown (`:65-73`); Cancel closes, writing
//! nothing.
//!
//! F12 was the gap: `msgopts::set_pin_asker` had NO caller, so `msgpin::run` saw no pad, mapped its
//! `Ran::Cancelled` to `Ok(())`, and a locked install silently did nothing. This machine is the
//! caller — the request leaves on [`req_lane`], the answer is adopted once per frame from
//! `frame_step`, and the pad is the F10 [`PadKind::Control`] panel over the same slot.
//!
//! Deliberate visible change, LOCKED installs only: the pad appears at all. The panel is the shared
//! pin-pad builder's (`scene_build::pinpad`, the chrome the Control unlock pad uses) rather than
//! `#pop`'s own body — the one place this port's pixels are not 1.5.26's; flow, strings and grid
//! order are.
use std::sync::{Mutex, MutexGuard, OnceLock};

use serde_json::Value;

use crate::kiosk::msgpin;
use crate::kiosk::overlay::{Overlay, OverlayKind, OverlaySlot};
use crate::kiosk::pinpad::{Key, PadOutcome, PinPad};
use crate::kiosk::req_lane::{self, Lane};
use crate::render::{Replay, Scene};
use crate::scene_build::pinpad::{self as pad_build, PadKind, PinPadSpec};
use crate::scene_build::popup_message;
use crate::visual::styles::StyleTable;

use crate::kiosk::msgopts;

/// The pad's own copy (`messageOneShotUnlock`: `#poptitle` / `#popwhen`).
const TITLE: &str = "Enter dashboard passcode";
const DETAIL: &str = "One-time message action";
/// `Saving…` (`:99`) — the line the popup paints while a request is out.
pub const SAVING: &str = "Saving\u{2026}";

/// What one press on the pad means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Btn {
    Digit(u8),
    Clear,
    Backspace,
    Ok,
    Cancel,
}

/// Where the machine is.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// The action's POST is out (`Saving…`).
    Saving,
    /// A `locked` answer: the one-shot pad owns the surface.
    NeedPin,
    /// The unlock POST is out (`Checking…` on the pad).
    Checking,
    /// The retry with the one-shot token is out.
    Retrying,
    /// A non-locked failure: the popup paints `Could not update message: <line>`.
    Failed(String),
}

struct Ask {
    path: String,
    body: Value,
    /// The popup's own inputs, so it can be rebuilt for the status line.
    item: String,
    kind: String,
    source: String,
    phase: Phase,
    pad: PinPad,
    /// The pad's own hit table (rect + meaning), as PAINTED.
    hits: Vec<([f64; 4], Btn)>,
    /// The pad is on the glass (the popup is not).
    pad_up: bool,
    /// The paint is stale (a digit, a notice, a phase change).
    dirty: bool,
    token: String,
}

/// One answer off the lane.
enum Reply {
    Action(Result<(u16, Value), String>),
    Unlock(Result<(u16, Value), String>),
    Retry(Result<(u16, Value), String>),
}

#[derive(Clone, Copy)]
enum Which {
    Action,
    Unlock,
    Retry,
}

fn ask() -> MutexGuard<'static, Option<Ask>> {
    static ASK: OnceLock<Mutex<Option<Ask>>> = OnceLock::new();
    ASK.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|e| e.into_inner())
}

fn lane() -> MutexGuard<'static, Lane<Reply>> {
    static LANE: OnceLock<Mutex<Lane<Reply>>> = OnceLock::new();
    LANE.get_or_init(|| Mutex::new(Lane::new("msgact"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// Send one request for the open ask. One in flight per surface key: the phases are sequential, so
/// a second submit while one is out is a bug, not a burst.
fn submit(port: u16, path: String, body: Value, token: Option<String>, which: Which) -> bool {
    lane().submit(req_lane::key("msgact", port), move || {
        let r = msgpin::post(port, &path, &body, token.as_deref());
        match which {
            Which::Action => Reply::Action(r),
            Which::Unlock => Reply::Unlock(r),
            Which::Retry => Reply::Retry(r),
        }
    })
}

/// `runMessageAction`'s first POST on the lane. `false` = this item has no server action (or there
/// is no control server): the caller keeps its old behaviour.
pub fn start(kind: &str, id: &str, default_key: &str, item: &str) -> bool {
    let Some((path, body)) = popup_message::action_for(kind, id, default_key) else { return false };
    let Some(port) = msgopts::port() else { return false };
    {
        let mut g = ask();
        *g = Some(Ask {
            path: path.clone(),
            body: body.clone(),
            item: item.to_string(),
            kind: kind.to_string(),
            source: String::new(),
            phase: Phase::Saving,
            pad: PinPad::new(PadKind::Control),
            hits: Vec::new(),
            pad_up: false,
            dirty: true,
            token: String::new(),
        });
    }
    submit(port, path, body, None, Which::Action)
}

/// Is the one-shot pad on the glass? (The press seam asks before it resolves a tap.)
pub fn pad_up() -> bool { ask().as_ref().is_some_and(|a| a.pad_up && a.phase == Phase::NeedPin) }

/// One press on the pad. `true` = the press was the pad's (never the popup's buttons).
pub fn tap(x: f64, y: f64) -> bool {
    let mut g = ask();
    let Some(a) = g.as_mut() else { return false };
    if !a.pad_up {
        return false;
    }
    let Some(btn) = a.hits.iter().rev().find(|(r, _)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(_, b)| *b) else {
        return false;
    };
    let port = msgopts::port().unwrap_or(0);
    match btn {
        Btn::Cancel => {
            *g = None; // `closeScrim()` on cancel: nothing is written, nothing is painted
            return true;
        }
        Btn::Ok => match a.pad.press(Key::Ok) {
            Some(PadOutcome::Commit(pin)) => {
                a.phase = Phase::Checking;
                a.pad.set_notice("Checking\u{2026}");
                a.dirty = true;
                let path = a.path.clone();
                let body = serde_json::json!({ "pin": pin, "path": path });
                submit(port, msgpin::UNLOCK_PATH.to_string(), body, None, Which::Unlock);
            }
            Some(PadOutcome::Cancel) => { *g = None; }
            None => a.dirty = true, // the pad's own `Enter 4-8 digits.` notice
        },
        other => {
            let k = match other {
                Btn::Digit(d) => Key::Digit(d),
                Btn::Clear => Key::Clear,
                _ => Key::Backspace,
            };
            a.pad.press(k);
            a.dirty = true;
        }
    }
    true
}

/// Drop the machine (the surface went away from under it).
pub fn clear() { *ask() = None; }

/// The machine's whole frame step: adopt an answer, then repaint what it changed. `true` = the
/// surface changed this frame (the caller recomposes and repaints it).
pub fn step(slot: &mut OverlaySlot, table: &StyleTable, base: &Scene, vp: [i32; 2], rp: &mut Replay) -> bool {
    let mut g = ask();
    let Some(a) = g.as_mut() else { return false };
    if !slot.is_open() {
        *g = None; // dismissed (Escape, a scrim press, the idle close): the ask is over
        return false;
    }
    let port = msgopts::port().unwrap_or(0);
    let mut done = false;
    // The guard must NOT outlive this statement: the arms below submit the next phase, and a
    // `lane()` temporary held by an `if let` scrutinee would be a re-entrant lock (deadlock).
    let landed = lane().poll();
    if let Some(l) = landed {
        match l.reply {
            Reply::Action(Ok((s, _j))) if (200..300).contains(&s) => done = true,
            Reply::Action(Ok((s, j))) => {
                let msg = err_msg(s, &j);
                if msgpin::is_locked(s, &msg) {
                    // `:103` — the SAME popup hands over to the one-shot pad.
                    a.phase = Phase::NeedPin;
                    a.pad = PinPad::new(PadKind::Control);
                    a.pad_up = true;
                    a.dirty = true;
                } else {
                    a.phase = Phase::Failed(format!("Could not update message: {msg}"));
                    a.dirty = true;
                }
            }
            Reply::Action(Err(e)) => {
                a.phase = Phase::Failed(format!("Could not update message: {e}"));
                a.dirty = true;
            }
            Reply::Unlock(r) => match token_of(r) {
                Ok(t) if !t.is_empty() => {
                    // The pad stays UP while the token retries the action (`:104-107` writes
                    // `Saving…` into the pad's own status row).
                    a.token = t.clone();
                    a.phase = Phase::Retrying;
                    a.pad.set_notice(SAVING);
                    a.dirty = true;
                    let (path, body) = (a.path.clone(), a.body.clone());
                    submit(port, path, body, Some(t), Which::Retry);
                }
                Ok(_) => { wrong_pin(a); }
                Err(e) => { notice_err(a, &e); }
            },
            Reply::Retry(Ok((s, _))) if (200..300).contains(&s) => done = true,
            // A refused retry paints 1.5.26's line in the pad's own status row (`:200`).
            Reply::Retry(Ok((s, j))) => {
                a.pad.set_notice(&format!("Could not update message: {}", err_msg(s, &j)));
                a.dirty = true;
            }
            Reply::Retry(Err(e)) => {
                a.pad.set_notice(&format!("Could not update message: {e}"));
                a.dirty = true;
            }
        }
    }
    if done {
        *g = None;
        slot.close();
        msgopts::request_skip(); // `forceNextCompliment()`
        return true;
    }
    let Some(a) = g.as_mut() else { return true };
    if !a.dirty {
        return false;
    }
    a.dirty = false;
    // The pad keeps the surface once it is up (its status row carries `Checking…`/`Saving…`); only a
    // surface that never reached the pad paints the popup's own `.msgpopstatus`.
    if a.pad_up {
        paint_pad(a, slot, vp, rp);
    } else {
        msgopts::paint_status(slot, (&a.item, &a.kind, &a.source), status_of(a), table, base, rp);
    }
    true
}

/// Fold a wrong PIN back into the pad (`setStatus("Wrong passcode. Try again.")`, `:85`).
fn wrong_pin(a: &mut Ask) {
    a.pad.set_wrong_pin();
    a.phase = Phase::NeedPin;
    a.pad_up = true;
    a.dirty = true;
}

/// A `too many|lockout|429` answer arms the server's own countdown; anything else is a wrong code.
fn notice_err(a: &mut Ask, e: &str) {
    let low = e.to_lowercase();
    if low.contains("too many") || low.contains("lockout") || low.contains("429") {
        a.pad.set_lockout(msgpin::lockout_seconds(e).unwrap_or(60).max(1) as u32);
    } else {
        a.pad.set_wrong_pin();
    }
    a.phase = Phase::NeedPin;
    a.pad_up = true;
    a.dirty = true;
}

/// The one-shot token out of `/api/lock/message-action`'s answer, or the server's own line.
fn token_of(r: Result<(u16, Value), String>) -> Result<String, String> {
    match r {
        Ok((s, j)) if (200..300).contains(&s) => Ok(j.get("token").and_then(Value::as_str).unwrap_or("").to_string()),
        Ok((s, j)) => Err(format!("{} {msg}", if s == 0 { String::new() } else { format!("HTTP {s}") }, msg = err_msg(s, &j))),
        Err(e) => Err(e),
    }
}

/// `messagePost`'s error line: the body's `error`, else the status (`:32`).
fn err_msg(status: u16, j: &Value) -> String {
    j.get("error").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("HTTP {status}"))
}

/// Repaint the pad over the slot and re-arm its hit table.
fn paint_pad(a: &mut Ask, slot: &mut OverlaySlot, vp: [i32; 2], rp: &mut Replay) {
    let vpf = (vp[0] as f64, vp[1] as f64);
    let spec = PinPadSpec {
        kind: PadKind::Control,
        title: TITLE,
        detail: DETAIL,
        value: a.pad.value(),
        notice: a.pad.notice(),
        root_idx: 0,
        profile: "basic",
    };
    let built = pad_build::build(&spec, vpf, rp);
    let mut hits = Vec::new();
    for (r, label) in built.layout.keys.iter().chain(built.layout.actions.iter()) {
        if let Some(b) = btn_of(label) {
            hits.push((*r, b));
        }
    }
    a.hits = hits;
    PAD_PAINTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    slot.open(Overlay::new(OverlayKind::MessagePopup, built.items, built.layout.panel));
}

/// The pad button a label stands for (`control-location-lock.js:326-330` + this popup's Cancel).
fn btn_of(label: &str) -> Option<Btn> {
    match label {
        "Clear" => Some(Btn::Clear),
        "OK" => Some(Btn::Ok),
        "Cancel" => Some(Btn::Cancel),
        "\u{232b}" => Some(Btn::Backspace),
        d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => Some(Btn::Digit(d.as_bytes()[0] - b'0')),
        _ => None,
    }
}

/// The popup's status line for this phase (`Saving…`, `PIN required…`, the failure).
fn status_of(a: &Ask) -> &str {
    match &a.phase {
        Phase::Saving | Phase::Checking | Phase::Retrying => SAVING,
        Phase::Failed(m) => m.as_str(),
        Phase::NeedPin => "PIN required\u{2026}",
    }
}

/// The lane's witness (tests).
pub fn stats() -> req_lane::Stats { lane().stats() }

/// How many times the one-shot pad has been PAINTED (the loop test's witness that it reached the
/// glass; F12's whole bug was that it never did).
pub fn pad_paints() -> u32 { PAD_PAINTS.load(std::sync::atomic::Ordering::Relaxed) }

/// The pad's current notice (`Wrong passcode. Try again.` and friends) — empty when no pad is up.
pub fn pad_notice() -> String { ask().as_ref().map(|a| a.pad.notice().to_string()).unwrap_or_default() }

/// Is a message action still running? (Dropped when the surface goes away or the action lands.)
pub fn active() -> bool { ask().is_some() }

static PAD_PAINTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// TEST door: block for the next answer and run one step (the frame thread never waits).
pub fn wait_step(ms: u64, slot: &mut OverlaySlot, table: &StyleTable, base: &Scene, vp: [i32; 2], rp: &mut Replay) -> bool {
    let _ = lane().wait_for(ms);
    step(slot, table, base, vp, rp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pads_labels_map_to_its_keys() {
        assert_eq!(btn_of("7"), Some(Btn::Digit(7)));
        assert_eq!(btn_of("0"), Some(Btn::Digit(0)));
        assert_eq!(btn_of("Clear"), Some(Btn::Clear));
        assert_eq!(btn_of("OK"), Some(Btn::Ok));
        assert_eq!(btn_of("Cancel"), Some(Btn::Cancel));
        assert_eq!(btn_of("\u{232b}"), Some(Btn::Backspace));
        assert_eq!(btn_of("Show fewer like this"), None);
    }

    #[test]
    fn a_non_json_answer_falls_back_to_the_status_line() {
        assert_eq!(err_msg(500, &Value::Null), "HTTP 500");
        assert_eq!(err_msg(401, &serde_json::json!({"error":"locked"})), "locked");
    }
}
