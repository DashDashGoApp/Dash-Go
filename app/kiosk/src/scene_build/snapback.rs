//! `#snapback` ("↑ TODAY") paint, moved out of `calendar.rs` for the 400-line guard (B12).
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;
use crate::visual::styles::{PaintStyle, StyleTable};

use super::calendar::{SNAPBACK_H, SNAPBACK_INSET, SNAPBACK_W};
use super::keys::seg;
use super::{Builder, Rect};

/// The active theme's `--today` background, read from the table's today-day-number pill
/// (`span.d` inside the `div.daycell.today` cell, `calendar.css:88`): the snap-back button
/// paints that same variable (`calendar.css:147` `background:var(--today)`), so taking the
/// colour from the themed table makes it follow the active theme with no extra plumbing.
/// `None` when the table carries no today pill (then the caller keeps the basic value).
fn today_bg(table: &StyleTable) -> Option<String> {
    let mut hits: Vec<&String> = table.elements.keys()
        .filter(|k| k.contains("div.daycell.today") && k.ends_with(">span.d[0]"))
        .collect();
    hits.sort(); // deterministic pick if a capture ever pins more than one today cell
    hits.first().map(|k| table.elements[k.as_str()].background_color.clone())
}

/// Paint the snap-back button at the bottom-right of `#calwrap` (`wrap` = its page rect).
pub(super) fn push(b: &mut Builder, rp: &mut Replay, table: &StyleTable, wrap_key: &str, wrap: Rect) {
    // not in the S2 table at the build's scroll state (hidden at the style capture); the button
    // paints `--today` (same variable as the today pill) + the fixed `#0a0a0d` ink
    let sb_key = format!("{wrap_key}>{}", seg("button", &["show"], Some("snapback"), 0));
    let st = PaintStyle {
        sig: String::new(), tag: "button".into(), classes: vec!["show".into()],
        background_color: today_bg(table).unwrap_or_else(|| "rgb(217, 192, 116)".into()), background_image: String::new(),
        color: "rgb(10, 10, 13)".into(), opacity: 1.0,
        border_width: [0.0; 4], border_style: std::array::from_fn(|_| "none".into()), border_color: std::array::from_fn(|_| "rgb(0, 0, 0)".to_string()),
        border_radius: [24.0; 4],
        // OT10 — the Balanced tier's `#snapback` halo: `calendar.css:146` `box-shadow:0 2px 14px
        // rgba(0,0,0,.5)`, which `lite-dashboard.css:78-81` overrides to `none` (the paint this crate
        // shipped until now). It widens the item bbox to the blur reach (25 px), so it landed with:
        // one painter for the button on all three paint paths (`snapback::bare_button` +
        // `layers::paint_fades`), a repair window that contains the box of every item it paints, a
        // fade pass that composites each overlay once per pixel, the flip damage clipped to the
        // calendar port (`snapback::damage`), and a hit-test that answers the BORDER box (a shadow is
        // not hit-testable). `tests/ot10_snapback_paint.rs` holds all of it.
        box_shadow: "rgba(0, 0, 0, 0.5) 0px 2px 14px 0px".into(),
        outline: crate::visual::styles::Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        // calendar.css:143 `letter-spacing:0.05em` of `font-size:17px` = 0.85px (the S2 capture agrees: ls=0.85)
        font: crate::visual::styles::FontStyle { family: MONO_VAR_STACK.into(), size: 17.0, weight: "600".into(), style: "normal".into(), letter_spacing: 0.85, line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(), white_space: "nowrap".into(), text_overflow: "clip".into() },
        padding: [0.0; 4], visibility: "visible".into(), display: "inline-block".into(),
    };
    let x = wrap[0] + wrap[2] - SNAPBACK_INSET - SNAPBACK_W;
    let y = wrap[1] + wrap[3] - SNAPBACK_INSET - SNAPBACK_H;
    b.push_box([x, y, SNAPBACK_W, SNAPBACK_H], &st, &sb_key);
    b.push_text([x + 18.0, y + 10.0, SNAPBACK_W - 24.0, 22.0], "↑ TODAY", &st, rp, &sb_key);
}
