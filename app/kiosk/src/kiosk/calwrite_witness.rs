//! F18/F18c — the WRITE state's test witnesses (`calwrite_tap`'s slot state read back after a
//! synthesized press sequence). Split out of `calwrite_tap.rs` for the 400-line size guard: a pure
//! move, the child module reads the same `CTX` static its parent owns.
use super::*;

// ---------------------------------------------------------------- test witnesses

/// The payload the open form would POST.
pub fn witness_payload(z: &Zone) -> Option<serde_json::Value> {
    CTX.lock().ok()?.as_ref()?.form.as_ref().map(|f| f.payload(z))
}

/// The form's current error text (the 1.5.26 error note).
pub fn witness_error() -> Option<String> {
    CTX.lock().ok()?.as_ref()?.form.as_ref().and_then(|f| f.error.clone())
}

/// A painted button box, by id.
pub fn witness_button(id: u16) -> Option<[f64; 4]> {
    CTX.lock().ok()?.as_ref()?.built.buttons.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
}

/// A painted field box, by id.
pub fn witness_field(id: u16) -> Option<[f64; 4]> {
    CTX.lock().ok()?.as_ref()?.built.fields.iter().find(|(i, _)| *i == id).map(|(_, r)| *r)
}

/// The all-day flag / calendar source the form currently holds.
pub fn witness_state() -> Option<(bool, String, Scope)> {
    CTX.lock().ok()?.as_ref()?.form.as_ref().map(|f| (f.all_day, f.source.clone(), f.scope))
}

/// Drop the writeback surface's process globals: the open context and the armed `+ Add event` row.
///
/// FX52 found these leaking between loop cases inside one process (a capture that ran after another
/// case's popup still saw that popup's `Ctx`, and a stale `DAY_ADD` rect could swallow a press). A
/// case that shares a process must call this FIRST — it is the "no surface is open" ground state.
pub fn reset() {
    if let Ok(mut g) = CTX.lock() {
        *g = None;
    }
    arm_day_add(None, 0);
}

/// Point the open form directly at a field value (a test drives the OSK-free path).
pub fn witness_set(id: u16, value: &str) {
    if let Ok(mut g) = CTX.lock()
        && let Some(f) = g.as_mut().and_then(|c| c.form.as_mut()) {
            if let Some(v) = f.values.get_mut(id) {
                *v = value.to_string();
            }
            if let Some((_, tf)) = f.fields.iter_mut().find(|(fid, _)| *fid == id) {
                *tf = TextField::new(&tf.placeholder.clone(), value, tf.mode);
            }
        }
}
