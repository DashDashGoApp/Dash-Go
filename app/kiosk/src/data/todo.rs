//! `GET /api/todo/dock` — the todo dock summary (T6-C7 moved this one type out of `model.rs`,
//! which sat at the 400-line cap; it is a pure move, re-exported from `model` so every existing
//! `use super::model::TodoDock` keeps compiling).
//!
//! The endpoint is the cache-only dock read the web UI uses (`lists-dock.js:146`): it never
//! wakes Microsoft Graph, which is exactly why an SSE event may trigger it and a poll loop
//! would be safe to repeat. The native kiosk consumes it twice: once in the S1 full load
//! (`load.rs:107`) and once per debounced SSE burst (`kiosk::listsync`).
use serde_json::Value;

/// `GET /api/todo/dock` — cache-only dock summary (server never wakes Graph for it).
#[derive(Debug, Clone, Default)]
pub struct TodoDock {
    pub raw: Value,
}

impl TodoDock {
    /// Parse one dock document. A body that is not a JSON object is an error, so a truncated
    /// read never replaces a good dock with an empty one.
    pub fn from_json_bytes(b: &[u8]) -> Result<Self, String> {
        let v: Value = serde_json::from_slice(b).map_err(|e| format!("todo dock json: {e}"))?;
        if !v.is_object() {
            return Err("todo dock: body is not a JSON object".to_string());
        }
        Ok(Self { raw: v })
    }
}
