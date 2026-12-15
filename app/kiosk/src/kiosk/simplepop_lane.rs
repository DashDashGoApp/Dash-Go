//! FX51 — the shared small-popup surfaces' requests on the lane: the health-warning silence POST
//! (`health-warning-actions.js:40-48`), the managed-schedule override
//! (`managed-schedules-popup.js:99`), and an app-calendar group row's write
//! (`app-calendar-actions.js:91,118,126`).
//!
//! The pending paint each one gets is 1.5.26's own:
//! * managed — `message.textContent = "Saving schedule adjustment…"` with the panel up (`:97`);
//! * a group row — the row reads `Saving…` and its checkbox is disabled (`:74-77`). The native
//!   popup paints its rows from one payload and has no per-row live state yet, so the wait is
//!   invisible here; that is the SAME recorded divergence the rejected-write arm carries;
//! * health — nothing: the popup simply stays until the answer (`:44-48` closes it).
use serde_json::Value;

use crate::kiosk::req_lane;
use crate::kiosk::req_lane::Lane;
use crate::scene_build::simplepop_dates::Day;
use crate::scene_build::simplepop_managed as man;

/// One answer off the popup lane.
pub enum Done {
    /// The silence POST (`{key,minutes}`).
    Health(Result<Value, String>),
    /// The override POST (`{ruleId,nominalDate,action,actualDate}`).
    Managed(Result<Value, String>),
    /// A group row's write: the answer IS the new day (`next.day || next`).
    Group(Result<Value, String>),
}

const KEY: &str = "simplepop";

fn lane() -> std::sync::MutexGuard<'static, Lane<Done>> {
    static LANE: std::sync::OnceLock<std::sync::Mutex<Lane<Done>>> = std::sync::OnceLock::new();
    LANE.get_or_init(|| std::sync::Mutex::new(Lane::new("simplepop"))).lock().unwrap_or_else(|e| e.into_inner())
}

/// Is a request out for this surface? (A second press while one is in flight is refused, as every
/// 1.5.26 `busy` guard does.)
pub fn busy() -> bool { lane().inflight() > 0 }

/// `postHealthWarningSilence(key, minutes)` (`health-warning-actions.js:40-48`).
pub fn begin_health(key: String, minutes: u32) -> bool {
    let Some(port) = super::msgopts::port() else { return false };
    lane().submit(req_lane::key(KEY, port), move || {
        let body = crate::scene_build::simplepop_health::silence_body(&key, minutes);
        Done::Health(post(port, crate::scene_build::simplepop_health::SILENCE_PATH, &body))
    })
}

/// `managedSchedulePost({ruleId,nominalDate,action,actualDate})` (`managed-schedules-popup.js:99`).
pub fn begin_managed(info: man::Info, action: String, actual: Option<Day>) -> bool {
    let Some(port) = super::msgopts::port() else { return false };
    lane().submit(req_lane::key(KEY, port), move || {
        let body = man::post_body(&info, &action, actual);
        Done::Managed(post(port, man::OVERRIDE_PATH, &body))
    })
}

/// A group row's write (`appCalendarActionRequest(path, body)`, `app-calendar-actions.js:5-7`).
pub fn begin_group(path: String, body: String) -> bool {
    let Some(port) = super::msgopts::port() else { return false };
    lane().submit(req_lane::key(KEY, port), move || {
        let out = crate::data::http::post_json(port, &path, body.as_bytes(), 1 << 20)
            .map_err(|e| e.0)
            .and_then(|b| serde_json::from_slice::<Value>(&b).map_err(|e| format!("json: {e}")));
        Done::Group(out)
    })
}

/// One POST whose failure keeps the server's own `error` line (`payload.error || "…"`).
fn post(port: u16, path: &str, body: &Value) -> Result<Value, String> {
    let bytes = serde_json::to_vec(body).map_err(|e| format!("encode: {e}"))?;
    match crate::data::http::post_json(port, path, &bytes, 1 << 20) {
        Ok(b) => Ok(serde_json::from_slice(&b).unwrap_or(Value::Null)),
        Err(e) => {
            // `http::post_json`'s message embeds the body snippet after `": "`: keep the server's
            // own `error` when it carried one, else the whole line.
            let msg = e.0;
            let tail = msg.split_once(": ").map(|(_, t)| t).unwrap_or(msg.as_str());
            let parsed: Value = serde_json::from_str(tail).unwrap_or(Value::Null);
            Err(parsed.get("error").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string).unwrap_or(msg))
        }
    }
}

/// The frame thread's adoption. `true` = the picture moved.
pub fn poll(
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    table: Option<&crate::visual::styles::StyleTable>,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    let mut moved = false;
    loop {
        let Some(l) = lane().poll() else { break };
        moved = true;
        super::simplepop::adopt(slot, l.reply, table, base, rp);
    }
    moved
}

/// TEST / one-shot door: block (bounded) for the next answer and fold it.
pub fn wait(
    ms: u64,
    slot: &mut crate::kiosk::overlay::OverlaySlot,
    table: Option<&crate::visual::styles::StyleTable>,
    base: &crate::render::Scene,
    rp: &mut crate::render::Replay,
) -> bool {
    if lane().inflight() == 0 {
        return false; // nothing was sent: do not sit out the whole budget
    }
    let Some(l) = lane().wait_for(ms) else { return false };
    super::simplepop::adopt(slot, l.reply, table, base, rp);
    true
}
