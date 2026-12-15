//! FX75 (Q24): the family-board footer's urgent count, clamped at zero.
//!
//! 1.5.26 asks `!Number(summary.urgentCount)` for the mode (`family-board-footer.js:6-17`: 0 and
//! NaN are "no footer") and then `Math.max(1, Number(summary.urgentCount) || 1)` for the label
//! (`:28`). A NEGATIVE count passes the truthiness test and is then floored to 1 by the label
//! arithmetic, so a nonsense payload shows "1 urgent note" — a footer out of nothing.
//!
//! FX75 clamps the count to >= 0 BEFORE the mode decision (the seam `scene_build::famfooter::plan`
//! hands `layout::family_footer`), so a negative count hides the footer exactly like 0. A
//! missing/null/non-numeric value is 0 as well.
//!
//! `layout::family_footer` is another lane's file and is unchanged. If that lane wants the clamp
//! INSIDE the module, the two hook lines are:
//! * `mode()`: `let urgent_n = js_number(s.urgent);` -> `let urgent_n = crate::data::famcount::urgent_count(s.urgent);`
//!   (the `urgent_n.is_nan()` arm becomes unreachable — `urgent_count` never answers NaN);
//! * `footer_render()`: `let raw = js_number(s.urgent);` -> `let raw = crate::data::famcount::urgent_count(s.urgent);`
//!   (the trailing `.max(1.0)` stays).
use serde_json::Value;

/// `Number(v)`, clamped into `0 ..= +max` — the effective urgent count.
pub fn urgent_count(v: &Value) -> f64 {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.trim().parse::<f64>().unwrap_or(0.0),
        _ => 0.0,
    };
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn clamps_negatives_and_junk_to_zero() {
        assert_eq!(urgent_count(&json!(-2)), 0.0, "a negative count is no notes");
        assert_eq!(urgent_count(&json!(-0.5)), 0.0);
        assert_eq!(urgent_count(&json!("-3")), 0.0, "a numeric string clamps too");
        assert_eq!(urgent_count(&json!(0)), 0.0);
        assert_eq!(urgent_count(&json!(null)), 0.0);
        assert_eq!(urgent_count(&json!("")), 0.0);
        assert_eq!(urgent_count(&json!("abc")), 0.0);
        assert_eq!(urgent_count(&Value::Null), 0.0, "missing key");
        assert_eq!(urgent_count(&json!(1)), 1.0);
        assert_eq!(urgent_count(&json!(2.5)), 2.5);
        assert_eq!(urgent_count(&json!("3")), 3.0);
    }
}
