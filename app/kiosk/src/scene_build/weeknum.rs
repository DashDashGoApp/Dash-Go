//! `.weeknum` ISO week-number badge paint (`showIsoWeekNumbers`, default OFF), moved out of
//! `calendar.rs` for the 400-line guard — same precedent as `snapback.rs`. The rect comes from
//! `cal_wx_geom::day_chrome` (already WebKit-gated by `tests/layout_cal_wx_boxes.rs`); this file
//! only paints it: one pill box + one label, both at `opacity:.86` (`calendar.css:52-58`).
use crate::layout::calendar::cal_wx_geom::{R, WEEKNUM_LS, WEEKNUM_PX};
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::keys::seg;
use super::Builder;

/// Paint one week-number badge: the pill (bg + 1px border + radius 999 clamped to half-height)
/// and the `W48`-style label inside it. `wr` is the badge rect in the SAME space `day_chrome`
/// returned it (cell-local, like `dci.d`); `px0` is the scene x-offset the caller already applies
/// to `dci.d`. Colours follow the active theme: the label is `--dimmer` and the border
/// `--line-soft` (`StyleTable::vars`, set by `ThemedStyles`; the literals are the basic palette's
/// values for the un-themed base table), and themes paper/softmorning/daylight swap the bg/label
/// pair for the dark-ink one (`calendar.css:164-166`). The border stays `--line-soft` there.
pub(super) fn push(b: &mut Builder, rp: &mut Replay, table: &StyleTable, wr: R, px0: f64, label: &str, dwrap_key: &str) {
    let light = crate::visual::theme_ink::light_theme(&table.theme);
    let dimmer = table.vars.get("--dimmer").cloned().unwrap_or_else(|| "rgb(90, 90, 98)".into()); // basic_palette.json --dimmer #5a5a62
    let line = table.vars.get("--line-soft").cloned().unwrap_or_else(|| "rgb(48, 50, 57)".into()); // basic_palette.json --line-soft #303239
    let rad = (wr.h /2.0).min(999.0); // border-radius:999px clamped to half the box height
    let st = PaintStyle {
        sig: String::new(), tag: "span".into(), classes: vec!["weeknum".into()],
        background_color: if light { "rgba(20, 28, 34, 0.072)".into() } else { "rgba(0, 0, 0, 0.18)".into() },
        background_image: String::new(),
        color: if light { "rgb(79, 90, 96)".into() } else { dimmer }, // calendar.css:165 `color:#4f5a60`
        opacity: 0.86, // calendar.css:57
        border_width: [1.0; 4], border_style: std::array::from_fn(|_| "solid".into()),
        border_color: [line.clone(), line.clone(), line.clone(), line],
        border_radius: [rad; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        // .weeknum: var(--mono) 700 12.5px, line-height 1.05, letter-spacing .03em = 0.375px
        font: FontStyle { family: MONO_VAR_STACK.into(), size: WEEKNUM_PX, weight: "700".into(), style: "normal".into(), letter_spacing: WEEKNUM_LS as f64, line_height: "1.05".into(), text_transform: "none".into(), text_align: "start".into(), white_space: "nowrap".into(), text_overflow: "clip".into() },
        padding: [0.0; 4], visibility: "visible".into(), display: "inline-flex".into(),
    };
    let key = format!("{dwrap_key}>{}", seg("span", &["weeknum"], None, 1));
    // WebKit box facts (layout_cal_wx_boxes): border-box height 13+3+3+1+1; the text run is the
    // 13px content line inside the 1px border + 3px/6px padding.
    b.push_box([px0 + wr.x, wr.y, wr.w, wr.h], &st, &key);
    b.push_text([px0 + wr.x + 7.0, wr.y + 4.0, wr.w - 14.0, 13.0], label, &st, rp, &key);
}
