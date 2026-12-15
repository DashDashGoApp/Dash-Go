//! The day popup's ALL-DAY section painter — split out of `popup_day` so that file stays inside
//! the kiosk source-size guard (`tests/size_guard.rs`).
//!
//! `day-popup.js:52-57` puts the section at the top of the timeline view: a `.dt-allday` wrapper
//! (`.dt-allday.dt-allday-only` when the day has no timed rows) holding a `div.dt-section-label`
//! reading "All day" and one `button.dt-allday-card` per all-day event. `day_boxes` lays the rects
//! out; this module only paints them, with the same style seam and run painter the day popup's
//! other cards use (`mk_style` / `paint_run`).
//!
//! NO WebKit capture of an all-day day exists — the committed `payload/day.json` carries no
//! all-day rows — so the numbers are a structural block model (`day_boxes::allday_section_h`),
//! never a pixel gate.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::layout::launcher::LPU;
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::paint::paint_run_style;
use super::popup_day::{four, mk_style, paint_run, quad, r, Tokens};
use super::Builder;

/// The section's laid-out geometry (`day_boxes`) plus the owner key and card titles.
pub(super) struct Section {
    /// The `.dt-allday[.dt-allday-only]` owner key (the parent is `.dt-wrap` or `.dt-viewcontent`).
    pub key: String,
    pub rect: [i64; 4],
    pub label: Option<[i64; 4]>,
    /// One `(rect, title, calendar colour)` per all-day event, in payload order.
    pub cards: Vec<([i64; 4], String, String)>,
}

/// Paint the section, its label and its cards.
pub(super) fn paint(b: &mut Builder, tk: &Tokens, plain: &FontStyle, s: &Section, rp: &mut Replay) {
    // 1px `var(--line-soft)`, radius 14, `rgba(255,255,255,.035)` (`day-timeline-popup.css:56-57`;
    // D52 dropped the Lite `var(--bg)` / radius-4 override, `:124`).
    let (bg, rad) = ("rgba(255,255,255,0.035)".to_string(), 14.0);
    b.push_box(r(s.rect[0], s.rect[1], s.rect[2], s.rect[3]),
        &mk_style(&bg, [1.0; 4], four(&tk.line_soft), [rad; 4], "", plain.clone()), &s.key);
    b.push_clip(r(s.rect[0] + LPU, s.rect[1] + LPU, s.rect[2] - 2 * LPU, s.rect[3] - 2 * LPU));

    // `div.dt-section-label`: mono 12/800, `.12em` tracking, `var(--dimmer)`, `margin:0 0 7px 2px`
    // (`:42-45`); the line box floors to whole px (the C1 rule).
    if let Some(lab) = s.label {
        let key = format!("{}>{}~t0", s.key, super::keys::seg("div", &["dt-section-label"], None, 0));
        let st = mk_style(&tk.dimmer, [0.0; 4], four(""), [0.0; 4], "", FontStyle {
            family: MONO_VAR_STACK.into(), size: 12.0, weight: "800".into(), letter_spacing: 1.44, ..plain.clone()
        });
        let m = rp.measure_cached("All day", MONO_VAR_STACK, 800, 12.0, 1.44);
        let gh = (m.ascent + m.descent) as f64;
        paint_run_style(b, &st, &key, [lab[0] as f64 / 64.0, lab[1] as f64 / 64.0, (m.width as f64).max(1.0), gh], 16.0, "All day", rp);
    }

    // `dtBuildAllDayCard` (`event-popup.js:267-277`): `button.dt-allday-card` whose
    // `div.dt-card-main > span.dt-card-title` carries the raw title — no time run, and no
    // `.dt-card-cal` row (the payload day rows carry no `cal` object). The card's own tint is
    // `dtApplyCardColor(…, "allday", …)` (`:270`), independent of that meta row.
    let shadow = "0 1px 2px rgba(0,0,0,0.16)";
    for (k, (card, title, cal)) in s.cards.iter().enumerate() {
        let tn = super::popup_tint::tint(cal, super::popup_tint::Kind::AllDay, tk);
        let card_style = mk_style(&tn.bg, [1.0, 1.0, 1.0, 6.0],
            quad(&tn.border, &tn.border, &tn.border, &tn.border), [12.0; 4], shadow, plain.clone());
        let key = format!("{}>{}", s.key, super::keys::seg("button", &["dt-allday-card"], None, k));
        b.push_box(r(card[0], card[1], card[2], card[3]), &card_style, &key);
        // content box: border-left 6 + padding-left 12, border-top 1 + padding-top 10 (`:58-64`).
        let (x, y) = (card[0] as f64 / 64.0 + 18.0, card[1] as f64 / 64.0 + 11.0);
        let title_key = format!("{key}>{}>{}~t0",
            super::keys::seg("div", &["dt-card-main"], None, 0), super::keys::seg("span", &["dt-card-title"], None, 0));
        b.push_clip(r(card[0] + LPU, card[1] + LPU, card[2] - 2 * LPU, card[3] - 2 * LPU));
        // `.dt-card-title` inherits `#popbody`'s 18px/1.35 (`:13`) with `font-weight:800` (`:48`).
        paint_run(b, &title_key, &tk.fg, "Libre Franklin", 18.0, "800", 24.3, x, y, title, rp);
        b.pop_clip();
    }
    b.pop_clip();
}
