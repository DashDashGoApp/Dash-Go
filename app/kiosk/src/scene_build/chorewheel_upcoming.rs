//! F14 — the Chore Wheel's `.cw-upcoming` card (`chore-wheel.js:112-123`, `upcomingRows(4)`): the
//! next four days that have due chores, one row per day, then the full-width `View plan` button.
//! Geometry: `.cw-upcoming{margin-top:14px}` (which WINS over `.cw-body>*+*{margin-top:12px}` by
//! collapsing to the larger margin), `.cw-upcoming-row{padding:8px 0;border-top:1px solid
//! var(--line-soft);grid-template-columns:110px minmax(0,1fr)}` and `.cw-upcoming-actions{margin-top:12px}`
//! stacked ON TOP of the card's own 12 px row gap.
use crate::data::chores_api::State;
use crate::render::Replay;
use crate::scene_build::keys::seg;

use super::chorewheel_kit::{style, font, normal_lh, run, top_border, button, Strs};
use super::Builder;
use super::Rect;

/// `(card rect, plan-button rect)`.
pub(crate) fn build_upcoming(
    b: &mut Builder, c: &Strs, rp: &mut Replay, runs: &mut Vec<(String, f64, f64)>,
    body_key: &str, x: f64, w: f64, y: f64, st: &State, today: &str, title_lh: f64,
) -> (Rect, Rect) {
    let C = c;
    let grid_top = y;
    let inner_x = x;
    let inner_w = w;
    // The card's own paint, shared with the today cards (`chore-wheel.css:9-12`).
    let title_lh18 = title_lh;
    let card_st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let title_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    // ---- `.cw-upcoming` card.
    let up_key = format!("{body_key}>{}", seg("section", &["cw-card", "cw-upcoming"], None, 0));
    let up_y = grid_top + 14.0; // `.cw-upcoming{margin-top:14px}` wins over `.cw-body>*+*{12px}`
    let mut up_rows: Vec<(String, String)> = Vec::new();
    for offset in 1..=4i64 {
        let key = crate::data::chores_api::add_days(today, offset);
        let chores = st.due_chores(&key);
        if chores.is_empty() { continue }
        let line = chores.iter().map(|c| {
            let who = st.assignment_for(&c.id, &key).map(|a| if a.person_name.is_empty() { "Unassigned".to_string() } else { a.person_name.clone() }).unwrap_or_else(|| "Unassigned".into());
            format!("{} — {}", c.name, who)
        }).collect::<Vec<_>>().join(" · ");
        up_rows.push((key, line));
    }
    let up_row_lh = normal_lh(rp, "Libre Franklin", 400, 14.0);
    let up_row_h = 8.0 + up_row_lh + 8.0 + 1.0;
    let mut up_h = 1.0 + 14.0 + title_lh18 + 12.0;
    if up_rows.is_empty() { up_h += up_row_h } else { up_h += up_rows.len() as f64 * up_row_h + 12.0 * (up_rows.len() as f64 - 1.0) }
    up_h += 12.0 + 12.0 + 48.0 + 14.0 + 1.0;
    let up = [inner_x, up_y, inner_w, up_h];
    b.push_box(up, &card_st, &up_key);
    run(b, rp, runs, &format!("{up_key}>div.cw-card-title[0]~t0"), &title_st, [inner_x + 15.0, up_y + 15.0, inner_w - 30.0, title_lh18], title_lh18, "Upcoming", false);
    let mut uy = up_y + 1.0 + 14.0 + title_lh18 + 12.0;
    for (i, (key, line)) in up_rows.iter().enumerate() {
        let rk = format!("{up_key}>{}", seg("div", &["cw-upcoming-row"], None, i + 1));
        b.push_box([inner_x + 15.0, uy, inner_w - 30.0, up_row_h], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 14.0, "400"))), &rk);
        let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "700"));
        let text_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "400"));
        run(b, rp, runs, &format!("{rk}>strong[0]~t0"), &strong_st, [inner_x + 15.0, uy + 8.0, 110.0, up_row_lh], up_row_lh, key, false);
        run(b, rp, runs, &format!("{rk}>span[0]~t0"), &text_st, [inner_x + 15.0 + 110.0 + 10.0, uy + 8.0, inner_w - 30.0 - 120.0, up_row_lh], up_row_lh, line, false);
        uy += up_row_h + 12.0;
    }
    let pa = format!("{up_key}>{}", seg("div", &["cw-upcoming-actions"], None, up_rows.len() + 1));
    let plan_button = button(b, C, rp, runs, &format!("{pa}>{}", seg("button", &[], None, 0)), inner_x + 15.0, uy + 12.0, "View plan", true, Some(inner_w - 30.0), 14.0);
    (up, plan_button)
}
