//! F3b-4a — the ONE paint helper the calendar `.etitle` runs go through: it applies the resolved
//! [`CalType`] to a captured `.etitle` style, exactly the F3b-3 `face_of` rule
//! (`msgtext.rs:181-194`): the weight is ALWAYS the resolved one (`--dash-calendar-event-weight`,
//! `calendar.css:97,137` inherit), the family keeps the table's captured string while the resolved
//! stack equals the `default` preset's SANS (byte-identical default build — the capture already
//! holds the resolved family) and swaps to the resolved stack otherwise, and the font size is the
//! captured size + `--dash-calendar-event-size-offset` (both `.ev` and `.ev .etitle` declare
//! `calc(var(--event-title-size) + var(--dash-calendar-event-size-offset))`, `calendar.css:97,137`;
//! the narrow-media `-2px` row (`:21`) is shadowed by the later `:137` re-declaration —
//! capture-proven dead in `cal_chip::chip_sizes`).
//!
//! `.ev .t` (`calendar.css:136`) is NOT touched: it declares the mono family, `--event-time-size`
//! (never offset) and weight 600 itself — the three calendarText* settings cannot move it.
use crate::data::caltype::CalType;
use crate::render::fontpresets::preset_stacks;
use crate::visual::styles::PaintStyle;
use std::collections::HashMap;

/// The captured `.etitle` style with the resolved chip typography applied (family/weight/size).
/// `minus` is the narrow-media `−2px` (Q1, owner D52): `calendar.css:21` for `.ev .etitle` and
/// `:22` for `.spanbar .spantitle`, applied only when the viewport is ≤1500 px. The agenda's
/// `.agev` titles pass 0.
pub fn etitle_style(base: &PaintStyle, ct: &CalType, minus: f64) -> PaintStyle {
    let mut st = base.clone();
    st.font.family = if ct.stack == preset_stacks("default").0 { base.font.family.clone() } else { ct.stack.to_string() };
    st.font.weight = ct.weight.to_string();
    st.font.size = base.font.size + ct.size_offset - minus;
    st
}

/// T-perf-1 — the per-pass cache of [`etitle_style`]'s answers, living beside the pass's `CalType`.
///
/// F3b-4a/4b call the rule once per calendar chip and once per agenda title row, and each call
/// cloned the WHOLE `PaintStyle` (~25 `String`s) to change three fields: a full dashboard build
/// paid thousands of allocations for a handful of distinct answers. The patched style is a pure
/// function of the base style and of the pass's ONE `CalType` (`sections.rs` resolves exactly one
/// per pass, and both callers here take it from that pass), and a `PaintStyle::sig` is a TOTAL
/// paint key (`visual::styles`), so the answer is memoised per base `sig` — single digits in the
/// two fixtures, one `HashMap` allocation for the pass.
///
/// The shipped-default build allocates NOTHING: with the `default` preset's SANS slot, a zero
/// size offset and a base weight that is already the resolved decimal, the rule writes back
/// exactly what the base holds (family untouched, `+ 0.0`, the same weight string), so the base
/// itself is returned. `etitle_style` stays the one place the patch is defined.
#[derive(Default)]
pub struct CalPaint {
    /// base `sig` -> the patched style (only for bases the fast path below cannot serve).
    map: HashMap<String, PaintStyle>,
    /// The `CalType` the entries were made for — a different one invalidates the whole cache,
    /// because the patch depends on it as well as on the base.
    ct: Option<CalType>,
    /// The narrow-media `−2px` the entries were made at (Q1: a pass is one viewport, but the
    /// cache must never answer across a viewport change either).
    minus: f64,
    /// `ct.weight` as the decimal string the rule writes (built once, never per call).
    weight: String,
    /// `ct.stack` is the `default` preset's SANS slot — the rule then keeps the captured family.
    keeps_family: bool,
}

impl CalPaint {
    pub fn new() -> CalPaint { CalPaint::default() }

    /// Exactly `etitle_style(base, ct, 0.0)`, with the value reused instead of rebuilt per
    /// chip/row (the agenda's `.agev` titles).
    pub fn style<'a>(&'a mut self, base: &'a PaintStyle, ct: &CalType) -> &'a PaintStyle {
        self.style_minus(base, ct, 0.0)
    }

    /// [`CalPaint::style`] with the narrow-media `−2px` (Q1, owner D52): the calendar's chips pass
    /// `cal_chip::NARROW_TITLE_SHRINK` at ≤1500 px and 0 above.
    pub fn style_minus<'a>(&'a mut self, base: &'a PaintStyle, ct: &CalType, minus: f64) -> &'a PaintStyle {
        if self.ct != Some(*ct) || self.minus != minus {
            self.map.clear();
            self.weight = ct.weight.to_string();
            self.keeps_family = ct.stack == preset_stacks("default").0;
            self.ct = Some(*ct);
            self.minus = minus;
        }
        // All three of the rule's writes are no-ops for this base -> the patched style would be a
        // field-for-field copy of it. (The size write is `+ 0.0`, which is the identity for every
        // real CSS size; `CalType::size_offset` only ever holds the `CAL_SIZE_GRID` values.)
        if self.keeps_family && ct.size_offset == 0.0 && minus == 0.0 && base.font.weight == self.weight {
            return base;
        }
        if self.map.contains_key(&base.sig) {
            return self.map.get(&base.sig).expect("just checked");
        }
        self.map.insert(base.sig.clone(), etitle_style(base, ct, minus));
        self.map.get(&base.sig).expect("just inserted")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::model::Settings;
    use crate::visual::styles::{FontStyle, Outline};
    use serde_json::json;

    /// A captured-style stand-in: only `font` matters to the helper, the rest mirrors the
    /// defaults `StyleTable::load` produces for a plain `.etitle` capture.
    fn base(size: f64) -> PaintStyle {
        PaintStyle {
            sig: String::new(),
            tag: "span".into(),
            classes: vec!["etitle".into()],
            background_color: String::new(),
            background_image: String::new(),
            color: "rgb(240, 240, 245)".into(),
            opacity: 1.0,
            border_width: [0.0; 4],
            border_style: Default::default(),
            border_color: Default::default(),
            border_radius: Default::default(),
            box_shadow: String::new(),
            outline: Outline { width: 0.0, style: String::new(), color: String::new(), offset: 0.0 },
            font: FontStyle { family: "Captured Sans".into(), size, weight: "700".into(), style: "normal".into(), letter_spacing: 0.0, line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(), white_space: "normal".into(), text_overflow: "clip".into() },
            padding: [0.0; 4],
            visibility: "visible".into(),
            display: "block".into(),
        }
    }

    /// Defaults (unset settings): family/size byte-identical to the capture, weight 700.
    #[test]
    fn defaults_keep_the_captured_family_and_size() {
        let s = etitle_style(&base(19.0), &CalType::default(), 0.0);
        assert_eq!(s.font.family, "Captured Sans", "the default resolved stack keeps the captured string");
        assert_eq!(s.font.size, 19.0);
        assert_eq!(s.font.weight, "700");
    }

    /// 900 / +0.5 / readable: ALL three move — the family swaps because the stack left the default.
    #[test]
    fn non_default_moves_all_three() {
        let ct = CalType::from_settings(&Settings::from_value(&json!({ "calendarTextWeight": 900, "calendarTextSize": 0.5, "calendarTextFont": "readable" })));
        let s = etitle_style(&base(17.0), &ct, 0.0);
        assert_eq!(s.font.weight, "900");
        assert_eq!(s.font.size, 17.5);
        assert!(s.font.family.contains("Atkinson Hyperlegible"), "resolved stack swaps in: {}", s.font.family);
    }

    /// Weight-only (stack stays the default): family STILL captured, size STILL captured.
    #[test]
    fn weight_only_swaps_nothing_but_the_weight() {
        let ct = CalType::from_settings(&Settings::from_value(&json!({ "calendarTextWeight": 400 })));
        let s = etitle_style(&base(15.0), &ct, 0.0);
        assert_eq!(s.font.weight, "400");
        assert_eq!(s.font.family, "Captured Sans");
        assert_eq!(s.font.size, 15.0);
    }

    /// `CalPaint` reuses the rule's value instead of cloning the whole style per chip: the same
    /// `PaintStyle` the rule returns, including when the CalType changes mid-use.
    #[test]
    fn cal_paint_reuses_the_rules_answer() {
        let mut p = CalPaint::new();
        let d = CalType::default();
        let b = base(19.0);
        assert_eq!(p.style(&b, &d), &etitle_style(&b, &d, 0.0), "defaults: the reused style is the rule's");
        assert!(std::ptr::eq(p.style(&b, &d), &b), "defaults: the base itself comes back, zero allocation");
        let ct = CalType::from_settings(&Settings::from_value(&json!({ "calendarTextWeight": 900, "calendarTextSize": 0.5, "calendarTextFont": "readable" })));
        assert_eq!(p.style(&b, &ct), &etitle_style(&b, &ct, 0.0), "patched: the reused style is the rule's");
        assert_eq!(p.style(&b, &ct).font.size, 19.5, "the memoised entry answers the second call");
        assert_eq!(p.style(&b, &d), &etitle_style(&b, &d, 0.0), "a new CalType drops the entries");
    }
}
