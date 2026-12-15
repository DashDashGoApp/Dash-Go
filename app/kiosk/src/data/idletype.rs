//! F3e1 — the resolved IDLE-RETURN delay: a faithful port of `dashboardScrollReturnDelay()`
//! `app/ui/js/settings-idle-scroll.js:28-31`:
//! `const seconds=Number(CONFIG.snapBackSeconds);`
//! `return Math.max(1,Number.isFinite(seconds)&&seconds>0?seconds:35)*1000;`
//! with the shipped default `snapBackSeconds: 35` (`config-defaults.js:37`).
//! FX75 (Q20, owner-approved deliberate delta): an explicit numeric `0` means SNAP-BACK OFF —
//! `return_delay_ms` answers the `0.0` sentinel and `IdleCtl::arm` schedules no idle timer.
//! 1.5.26's `>0` test rejected 0 and silently used 35 s. Absent / `null` / an empty string /
//! junk / negatives still resolve to 35000 ms, and a numeric string coerces like `Number()`
//! (`"0"` is also off). The Control console has no field for this key, so 0 arrives only from a
//! hand-edited `settings.json`; 0 is the natural "off" a person would write.
//!
//! D41: every Control-panel setting resolves ONCE per build into a small typed `*Type` read from
//! `Settings.raw` (`data::typography`, `data::caltype`, `data::geomtype`); `snapBackSeconds` was
//! the last scroll setting without one — `kiosk::idle_return` read the raw JSON on every pump.
//! This type is that resolution; the live entry point is `IdleReturn::pump`, which carries one
//! resolved `IdleType` per settings payload (resolved where DATA arrival feeds the frame loop,
//! `kiosk::frame::run`). The decision math itself stays in `return_delay_ms` so the fixture gate
//! (`tests/layout_scroll_policy.rs`) and this production path cannot drift apart; `js_num` is the
//! `Number()` coercion a numeric-string setting goes through (`seconds_of` rejects the shapes a
//! settings file cannot mean — missing, null, bool, object, empty string).
use super::model::Settings;
use crate::layout::scroll_policy::{js_num, return_delay_ms};
use serde_json::Value;

/// `snapBackSeconds: 35` (`config-defaults.js:37`) in ms — what the JS `:35` branch resolves to.
pub const DEFAULT_RETURN_DELAY_MS: f64 = 35_000.0;

/// The settings value a delay can be resolved from: a JSON number, or a non-empty string that
/// `Number()` coerces (FX75/Q20 — `null`/missing/bool/object/empty string mean "unset").
fn seconds_of(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) if !s.trim().is_empty() => js_num(v),
        _ => f64::NAN,
    }
}

/// The one resolved idle-return preference: `dashboardScrollReturnDelay()` in ms, already through
/// the `Number()` coercion, the `isFinite && >0` guard and the `Math.max(1, …) * 1000` floor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IdleType {
    /// The idle deadline `startReturn(false)` arms at (`settings-idle-scroll.js:133-134`).
    pub return_delay_ms: f64,
}

impl IdleType {
    /// Resolve from the raw settings payload. FX75/Q20: the value must be a number or a numeric
    /// string to count at all — a missing key, `null`, a bool or an object is "no value" (NaN,
    /// the 35 s default), so `0` is only ever the explicit off switch.
    pub fn from_raw(raw: &Value) -> IdleType {
        IdleType { return_delay_ms: return_delay_ms(seconds_of(raw.get("snapBackSeconds").unwrap_or(&Value::Null))) }
    }

    /// The D41 shape: resolve from the typed settings section (the raw JSON stays on it,
    /// `model::Settings::raw` — `caltype`/`geomtype` read their keys the same way).
    pub fn from_settings(s: &Settings) -> IdleType {
        IdleType::from_raw(&s.raw)
    }
}

impl Default for IdleType {
    /// The shipped default — exactly what an empty/absent settings payload resolves to, so a
    /// pre-DATA frame and a settings file without the key behave identically.
    fn default() -> IdleType {
        IdleType { return_delay_ms: DEFAULT_RETURN_DELAY_MS }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The two entry points agree, and the `cfg_seconds` handoff to `IdleCtl::arm`
    /// (`scroll_idle.rs:125`) is lossless over the delay's whole image (see `tests/idle_type.rs`
    /// for the full coercion table and the exhaustive round-trip sweep).
    #[test]
    fn resolves_once_and_round_trips_through_cfg_seconds() {
        assert_eq!(IdleType::default(), IdleType::from_raw(&json!({})), "absent key = the 35 s default");
        assert_eq!(IdleType::from_raw(&json!({"snapBackSeconds": 2})).return_delay_ms, 2_000.0);
        let mut s = 1.0f64;
        while s <= 86_400.0 {
            let d = return_delay_ms(s);
            assert_eq!(return_delay_ms(d / 1000.0), d, "pump feeds IdleCtl delay {d} via seconds {}", d / 1000.0);
            s += 1.0;
        }
    }
}
