//! `popup_weather`'s numeric PLAN — the tiered box model, split out of `popup_weather.rs` so both
//! files stay inside the kiosk source-size guard. Everything here is measured/derived, nothing
//! paints; `popup_weather::build` reads the plan back.
//!
//! The numbers are the CSS at 1.5.26 (`dashboard/popups-alerts-maps.css` +
//! `dashboard/event-popup-compact.css` + `dashboard/touch-radar.css`), with the two cascade traps
//! the R6 WebKit capture settled written down where they bite:
//! * `#pop.weatherpop` has a THIRD tier, `@media (min-width:1600px) and (min-height:900px)` →
//!   `max-width:min(1320px,90vw)` (`popups-alerts-maps.css:311-317`), which wins over the
//!   `min(1180px,92vw)` rule at `:280` (later file, same specificity). At 1920x1080 the panel is
//!   1320 wide, not 1180.
//! * the hourly row grid is re-declared LATER in `event-popup-compact.css:73-92` and wins over
//!   `popups-alerts-maps.css:266,296`: `72px 30px minmax(48px,1fr) 54px`, `gap:7px`,
//!   `padding:8px 11px` at this tier (the `78px 34px` rule is dead).
//! * `.wxhourtoggle` is re-sized by `touch-radar.css:15` (`min-height:48px;padding:10px 14px`), so
//!   the disclosure button is 48 px tall, not its own `min-height:32px` (`:142`).
//!
//! Line boxes: an explicit `line-height` floors to WHOLE px (`floor(fs*mult)`) — `26*1.25 -> 32`,
//! `64*.95 -> 60`, `16*1.55 -> 24` — and auto grid rows STRETCH to fill a `min-height` box, which is
//! why each `.wxsummaryrow` track is 26/28/16 rather than 24/26/14.
use crate::render::{Replay, Scene};
use crate::visual::styles::StyleTable;

use super::super::popup_weather::{lu, measure, SANS};
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;

/// Whole-px line box for an explicit `line-height` (`floor(fs*lh)`).
pub(crate) fn lb(fs: f64, mult: f64) -> f64 { (fs * mult).floor() }

/// `#popwhen`'s icon: `font-size:30px;line-height:1` around an SVG at `1.22em`
/// (`weather-icons.js:319`, `popups-alerts-maps.css:137`) → 36.594 px, which is what sets the
/// condition row's height (the 19 px text line is shorter).
pub(crate) const WHEN_ICON: f64 = 30.0 * 1.22;

/// `.wxhourtoggle`'s box height (`touch-radar.css:15` `min-height:48px`; the 12 px label is
/// shorter, so the min-height is the height).
pub(crate) const TOGGLE_H: f64 = 48.0;

/// Everything the height and the paint both need. `rp` measures/wraps; nothing paints here.
pub(crate) struct Plan {
    pub(super) panel: [f64; 4], pub(super) wide: bool,
    pub(super) head_top: f64, pub(super) head_h: f64, pub(super) title_h: f64,
    pub(super) title: Vec<String>, pub(super) when: Vec<String>, pub(super) when_h: f64,
    pub(super) hero: [f64; 4], pub(super) hero_pad: (f64, f64), pub(super) hero_top: f64,
    pub(super) high_fs: f64, pub(super) low_fs: f64, pub(super) meta_fs: f64, pub(super) meta_lh: f64,
    pub(super) grid_top: f64, pub(super) grid_h: f64,
    pub(super) cards: Vec<[f64; 4]>, pub(super) card_pad: (f64, f64),
    pub(super) value_fs: f64, pub(super) unit_fs: f64,
    /// Each card's three grid tracks (label / value / unit rows), already stretched to the card.
    pub(super) card_rows: [f64; 3],
    pub(super) hours: Vec<usize>, pub(super) hour_block: [f64; 4],
    pub(super) hour_pad: (f64, f64), pub(super) hour_fs: f64, pub(super) hour_lh: f64,
    /// The `.wxhourrows` grid tracks (`time icon temp precip`) and its gap.
    pub(super) hour_cols: [f64; 4], pub(super) hour_gap: f64,
    /// The `.wxhourtoggle` box (inside `.wxhourhead`) when the disclosure exists.
    pub(super) toggle: Option<[f64; 4]>, pub(super) toggle_label: &'static str,
    /// `.wxsourcecompare.wxsourcenotes`' top and height, and its notes already wrapped to the
    /// card's width (one `Vec<String>` per note = one `.row`).
    pub(super) notes_top: f64, pub(super) notes_h: f64, pub(super) notes: Vec<Vec<String>>,
    /// `.wxsourcecompare.wxsources`' own (collapsed) rect and one laid-out rect per source row —
    /// the rows are clipped away while the disclosure is closed (`popup_weather_sources`).
    pub(super) source_card: Option<[f64; 4]>, pub(super) source_rows: Vec<super::popup_weather_sources::SourceRow>,
    /// FX110: the sources disclosure is OPEN (`card.open`) — the card grows to its grid.
    pub(super) sources_open: bool,
    pub(super) content: [f64; 4],
    /// `#popbody`'s content height, padding excluded — the extent `popup_weather_scroll` adds to.
    pub(super) content_h: f64,
}

/// VIEWPORT + body owner root from the base display list's body item — the same contract
/// `popup_day`/`popup_event` read, with the table viewport as the empty-base fallback.
pub(crate) struct Frame { pub(super) vw: f64, pub(super) vh: f64, pub(super) body: String }

pub(crate) fn frame_of(base: &Scene, table: &StyleTable) -> Frame {
    for it in &base.items {
        let (Some(owner), crate::render::scene::Kind::Box(bx)) = (&it.owner, &it.kind) else { continue };
        if owner.ends_with(">body[0]") {
            return Frame { vw: bx.r[2] as f64, vh: bx.r[3] as f64, body: owner.clone() };
        }
    }
    Frame { vw: table.viewport[0] as f64, vh: table.viewport[1] as f64, body: "html[0]>body[0]".into() }
}

impl Plan {
    pub(crate) fn new(f: &Frame, facts: &super::super::popup_weather::WeatherDayFacts, expanded: bool, sources_open: bool, rp: &mut Replay) -> Plan {
        let (vw, vh) = (f.vw, f.vh);
        let wide = vw >= 1200.0 && vh >= 760.0;
        // `@media (min-width:1600px) and (min-height:900px)` — `popups-alerts-maps.css:311-317`.
        let xwide = vw >= 1600.0 && vh >= 900.0;
        let narrow = vw <= 640.0;
        // `#pop`: 88%/max 560 base (`:14`); weatherpop wide tier `min(92vw,1180)` (`:280`), then the
        // 1600x900 tier's `min(1320px,90vw)` (`:312`) which is the one that applies at 1920x1080.
        let panel_w = if xwide {
            (0.90 * vw).min(1320.0)
        } else if wide {
            (0.92 * vw).min(1180.0)
        } else {
            (0.88 * vw).min(560.0)
        };
        // `#popbody` padding `18px 24px 24px` (`:39`), `18px 22px 24px` on the wide tier (`:281`).
        let (hpad, btop, bbot) = if wide { (22.0, 18.0, 24.0) } else { (24.0, 18.0, 24.0) };
        // `#pophead` padding `18px 20px 14px`, 1px bottom border (`:25-30`).
        let inner = panel_w - 2.0;
        let head_text_w = inner - 40.0;
        let title_avail = (head_text_w - 46.0 - 16.0).max(40.0);
        let mut title = wrap_lines(&label(facts), title_avail, &mut |s| measure(rp, s, SANS, 700, 26.0));
        if title.is_empty() { title.push(label(facts)) }
        // `#popwhen` is inline-flex (icon 30 px font, `1.22em` svg, gap 8) inside a column flex
        // (`:36`, js `:317-320`); the icon is what sets the row's height.
        let when_avail = (head_text_w - WHEN_ICON - 8.0).max(40.0);
        let mut when = wrap_lines(&cond(facts), when_avail, &mut |s| measure(rp, s, MONO_VAR_STACK, 400, 19.0));
        if when.is_empty() { when.push(cond(facts)) }
        let title_lb = lb(26.0, 1.25);
        let when_lb = lb(19.0, 1.55);
        // `#poptop` is a flex row whose tallest item is the 46 px close button with `margin-top:-4px`
        // (`:145-152`) — 42 px, taller than one 32 px title line.
        let title_h = (title.len() as f64 * title_lb).max(42.0);
        let when_h = (when.len() as f64 * when_lb).max(lu(WHEN_ICON));
        let head_h = 18.0 + title_h + 8.0 + when_h + 14.0 + 1.0;

        // `.wxhero`: 1px border, radius 16, padding 18/22 (14/16 under 640, 20/28 wide), `margin:0 0
        // 12px` (14 wide) (`:244,274,282`).
        let (hpx, hpy) = if wide { (28.0, 20.0) } else if narrow { (16.0, 14.0) } else { (22.0, 18.0) };
        let (high_fs, low_fs) = if wide { (64.0, 25.0) } else if narrow { (44.0, 23.0) } else { (52.0, 23.0) };
        let meta_fs = if wide { 16.0 } else { 15.0 };
        let meta_lh = lb(meta_fs, 1.15);
        let high_lh = lb(high_fs, 0.95);
        let hero_h = 2.0 + 2.0 * hpy + high_lh.max(2.0 * meta_lh + 4.0);
        let hero_mb = if wide { 14.0 } else { 12.0 };

        // `.wxsummarygrid`: auto-fit `minmax(128px,1fr)` gap 8, or 5 equal columns gap 12 wide.
        let (gap, grid_mb) = if wide { (12.0, 18.0) } else { (8.0, 14.0) };
        let cols = if wide { 5 } else { (((inner - 2.0 * hpad + gap) / (128.0 + gap)) as usize).clamp(1, 5) };
        let cw = (inner - 2.0 * hpad - (cols - 1) as f64 * gap) / cols as f64;
        let (card_h, card_pad) = if wide { (100.0, (14.0, 12.0)) } else { (86.0, (12.0, 10.0)) };
        let rows = 5usize.div_ceil(cols);
        let rows_w = inner - 2.0 * hpad;
        let cards: Vec<[f64; 4]> = (0..5)
            .map(|k| {
                let (c, r) = (k % cols, k / cols);
                [cards_x(cw, gap, c), r as f64 * (card_h + gap), cw, card_h]
            })
            .collect();
        let grid_h = rows as f64 * card_h + (rows - 1) as f64 * gap;
        // The card's three auto rows: icon/label, value, unit — stretched to the `min-height` box.
        let ico: f64 = if wide { 24.0 } else { 22.0 };
        let value_fs = if wide { 25.0 } else { 22.0 };
        let unit_fs = if wide { 13.0 } else { 12.0 };
        let label_lb = lb(13.0, 1.12);
        let value_lb = lb(value_fs, 1.05);
        let unit_lb = lb(unit_fs, 1.12);
        let card_rows = stretch_rows(card_h - 2.0 - 2.0 * card_pad.1, [ico.max(label_lb), value_lb, unit_lb.max(unit_fs)]);

        // `.wxhourblock` (`:140`): margin-top 12 (0 wide); head carries the `Show hourly` button when
        // the day has more than six hours (`:237`); rows are a 2-column down-first grid, gap
        // `7px 10px` (`:252`), each row padded+bordered on the wide tier (`:295`).
        let all = facts.hours.len();
        let shown: Vec<usize> = if expanded { (0..all).collect() } else { compact_hours(all, if wide { 10 } else { 6 }) };
        let ((padx, pady), hour_fs) = if wide { ((11.0, 8.0), 16.0) } else if narrow { ((10.0, 8.0), 15.0) } else { ((11.0, 8.0), 18.0) };
        let hour_lh = lb(hour_fs, 1.55);
        let border = if wide { 2.0 } else { 1.0 };
        let row_h = 2.0 * pady + border + hour_lh;
        // `event-popup-compact.css:73-92` — the later rule, so the one that wins.
        let (hour_cols, hour_gap) = if wide {
            ([72.0, 30.0, 48.0, 54.0], 7.0)
        } else if narrow {
            ([60.0, 26.0, 38.0, 46.0], 5.0)
        } else {
            ([68.0, 28.0, 44.0, 50.0], 6.0)
        };
        let hour_mt = if wide { 0.0 } else { 12.0 };
        let toggle_label = if expanded { "Show fewer" } else { "Show hourly" };
        // `.wxhourtoggle`: `min-height:48px`, `padding:10px 14px`, 1px border, mono 12
        // (`touch-radar.css:15` over `popups-alerts-maps.css:142`), sized by the CURRENT label.
        let toggle_w = (all > 6).then(|| {
            // DM Mono's advance quantizes to whole CSS px per glyph (`quantized_width`'s mono rule,
            // `cal_wrap::Run::width_cached`): raw 7.2 -> 7 at 12 px, so `Show fewer` (10 chars) is
            // 70 px and the button 100 (`Show hourly`, 11 chars, is 107 — the JS sets `textContent`,
            // so the pill RESIZES when the label flips; the capture's two units pin both widths).
            let adv = (rp.measure_cached("0", MONO_VAR_STACK, 400, 12.0, 0.0).width as f64).round();
            let n = toggle_label.chars().count() as f64;
            n * adv + 2.0 * 14.0 + 2.0
        });
        let hour_head_h = if toggle_w.is_some() { TOGGLE_H } else { hour_lh };
        // `.wxhourhead{margin-bottom:2px}` (`:141`) — the rows start 2 px after the head.
        let hours_h = if shown.is_empty() { 0.0 } else {
            hour_mt + hour_head_h + 2.0 + shown.len().div_ceil(2) as f64 * row_h + (shown.len().div_ceil(2) - 1) as f64 * 7.0
        };

        // `.wxsourcecompare.wxsourcenotes` (`:157,174-177`): `margin-top:14px`, 1px border, radius
        // 14, an 11 px mono upper-case head (`7px 10px`, 1.55 inherited) and one 13/1.25 row per
        // note (`6px 10px`). No notes ⇒ no card (`weather-review-notes.js:39`).
        let mut notes: Vec<Vec<String>> = Vec::new();
        for n in &facts.notes {
            let mut lines = wrap_lines(n, (rows_w - 2.0 - 20.0).max(40.0), &mut |s| measure(rp, s, MONO_VAR_STACK, 400, 13.0));
            if lines.is_empty() { lines.push(n.clone()) }
            notes.push(lines);
        }
        let notes_h = if notes.is_empty() { 0.0 } else {
            2.0 + 14.0 + lb(11.0, 1.55) + 1.0
                + notes.iter().map(|l| 12.0 + l.len() as f64 * lb(13.0, 1.25)).sum::<f64>()
        };

        // `appendWeatherSourceDetails` sits between the hourly block and the notes card
        // (`weather-icons.js:339-342`), and both cards carry `margin-top:14px` (`:157`). A closed
        // `<details>` contributes ONLY its summary, so the card's own height is what the panel grows
        // by — 46 px (44 px summary + its 2 borders) plus the 14 px margin, the 60 px the collapsed
        // capture's panel is taller than a build without the card.
        // FX110: an OPEN card is summary + grid + `.wxsources[open]`'s bottom padding (10 px on the
        // wide tier, `:297`); its height does not depend on where it sits, so it is measured first.
        let open_pad = sources_open.then_some(if wide { 10.0 } else { 0.0 });
        let source_block = if facts.sources.is_empty() { 0.0 } else if open_pad.is_some() {
            super::popup_weather_sources::layout(&facts.sources, 0.0, 0.0, rows_w, xwide, open_pad, rp).0.map_or(0.0, |c| c[3]) + 14.0
        } else { super::popup_weather_sources::card_h() + 14.0 };

        let content_h = hero_h + hero_mb + grid_h + grid_mb + hours_h + source_block + notes_h;
        let max_h = (if wide { 0.86 } else { 0.82 }) * vh;
        let panel_h = (2.0 + head_h + btop + content_h + bbot).min(max_h).max(0.0);
        let panel_x = lu((vw - panel_w) / 2.0);
        let panel_y = lu((vh - panel_h) / 2.0);
        let cx = panel_x + 1.0 + hpad;
        let hero_top = panel_y + 1.0 + head_h + btop;
        let grid_top = hero_top + hero_h + hero_mb;
        let hour_top = grid_top + grid_h + grid_mb;
        let toggle = toggle_w.map(|w| [cx + rows_w - w, hour_top + hour_mt, w, TOGGLE_H]);
        let (source_card, source_rows) = super::popup_weather_sources::layout(
            &facts.sources, cx, hour_top + hours_h + 14.0, rows_w, xwide, open_pad, rp);
        let notes_top = hour_top + hours_h + source_block + 14.0;
        Plan {
            wide,
            panel: [panel_x, panel_y, panel_w, panel_h],
            head_top: panel_y + 1.0, head_h, title_h, title, when, when_h,
            hero: [cx, hero_top, rows_w, hero_h], hero_pad: (hpx, hpy), hero_top,
            high_fs, low_fs, meta_fs, meta_lh,
            grid_top, grid_h, cards: cards.iter().map(|c| [cx + c[0], grid_top + c[1], c[2], c[3]]).collect(),
            card_pad, value_fs, unit_fs, card_rows,
            hours: shown, hour_block: [cx, hour_top, rows_w, hours_h], hour_pad: (padx, pady),
            hour_fs, hour_lh, hour_cols, hour_gap,
            toggle, toggle_label, notes_top, notes_h, notes, source_card, source_rows, sources_open,
            content: [cx, hero_top, rows_w, (panel_h - 1.0 - head_h - btop).max(0.0)], content_h,
        }
    }
}

/// Split `free` px evenly over three auto rows — CSS `align-content:stretch` on a grid whose
/// `min-height` exceeds its content (the `.wxsummaryrow` 26/28/16 tracks at 100 px).
pub(crate) fn stretch_rows(box_content_h: f64, natural: [f64; 3]) -> [f64; 3] {
    let sum: f64 = natural.iter().sum();
    let free = (box_content_h - sum - 4.0).max(0.0) / 3.0;
    natural.map(|r| lu(r + free))
}

/// `compactHourlyIndexes` (`weather-icons.js:194-200`): keep every `step`-th index, at most `limit`.
fn compact_hours(n: usize, limit: usize) -> Vec<usize> {
    if n == 0 { return Vec::new() }
    if n <= limit { return (0..n).collect() }
    let step = n.div_ceil(limit).max(1);
    (0..n).step_by(step).take(limit).collect()
}

/// Grid column x for card `c` inside the summary grid (width `cw`, gap `gap`).
fn cards_x(cw: f64, gap: f64, c: usize) -> f64 { c as f64 * (cw + gap) }

// Re-exported from `popup_weather` (the module that owns the formatters) to keep one owner.
use super::super::popup_weather::{cond, label};
use super::super::paint::wrap_lines;
