//! F22k — `#pop.calendarconfirm`, the Calendars page's **Quick-visibility** popup
//! (`ctrlOpenCalendarVisibilityShortcut`, `control-calendars.js:307-325`).
//!
//! 1.5.26 mounts it through `popupOpenTransaction` (`popup-overlays.js:156-186`): the shared
//! `#scrim` (`position:fixed;inset:0;background:rgba(0,0,0,0.7)`, `popups-alerts-maps.css:3-5`)
//! goes `.show`, `setPopupMode("calendarconfirm")` swaps `#pop`'s class list (`:44-47`), and the
//! body is the builder's `section.calendar-visibility-popup` with its two `caction`s (`Show all`,
//! `Hide all`) and the chip list `ctrlCalendarVisibilityPopupRows` fills from `GET /api/calendars`.
//!
//! CSS (all measured on `fixtures/visual/scenes/controlcalvis_1920x1080.json`):
//! * `#pop` is `max-width:560px;width:88%` (`popups-alerts-maps.css:11-20`) and
//!   `#pop.calendarconfirm{width:min(94vw,720px)}` (`calendar-writeback.css:21`) — `max-width`
//!   still caps the panel at **560 px** (the captured `[680,258.5,560,563]`).
//! * `.calendar-visibility-popup{display:grid;gap:14px;min-width:min(620px,calc(100vw - 32px))}`
//!   (`calendar-manager-visibility.css:10`) is WIDER than the panel's content box (558 - 48 = 510),
//!   so the section overflows to 620 and `#pop{overflow-x:hidden}` clips it at the border box — the
//!   captured action buttons end at x=1325 while the panel ends at x=1240.
//! * the row is `display:flex;gap:10px;padding:8px;border:1px solid var(--line-soft);radius 12`
//!   (`:13`) around a `#pop .calendar-visibility-popup .calchip` that is `flex:1 1 auto` with
//!   `min-height:48px;padding:8px 13px;border:1.5px` (`:14,16`), a 12 px dot (`:17`), the label at
//!   `margin-left:auto`-free flow and the `.calchip-check` at `margin-left:auto` 18 px (`:19`),
//!   then the right-aligned 11px/800 `.calendar-visibility-popup-state` (`:15`): its mono advance is
//!   **7.4375 px** (the captured `SHOWN` run is 37.2 wide and shrinks each chip by exactly 7.4375
//!   per extra character — `HIDDEN`'s chip is 7.44 narrower).
//! * the `#pophead` stack is the shared one: 18 px padding + `#poptop` 42 (title 26/1.25 = 32.5,
//!   the 46 px close pill's `margin:-4px` making 42) + 8 + `#popwhen` 50 (the 58-glyph mono string
//!   at 19 px WRAPS to two 25 px lines) + 14 + the 1 px rule = **133**.
//! * `#popbody{padding:18px 24px 24px}` with `#pop.calendarconfirm #popbody{padding-bottom:18px}`
//!   (`calendar-writeback.css:22`): the captured body is 18 + 90 (action row) + 14 (grid gap) +
//!   288 (4 rows of 66 + 3 gaps of 8) + 18.
use crate::data::calvis::{Cal, CalVis};
use crate::scene_build::control::{font, style, Painter};
use crate::scene_build::Rect;

use super::control::{BG};
use crate::visual::styles::PaintStyle;

/// The chip's 11px/800 DM Mono advance (`SHOWN` 37.2 px / 5) — the row's only intrinsic width.
pub(crate) const STATE_ADV: f64 = 7.4375;
/// `.calendar-visibility-popup`'s `min-width:min(620px,calc(100vw - 32px))`.
const SECTION_W: f64 = 620.0;
/// One action button's measured height (`padding:12px` + `.bt`'s 15/1.15 + 4 + two `.bd` lines).
const BTN_H: f64 = 90.0;
/// The popup's own `#popclose`: 46x46, `margin:-4px -4px 0 0` (`popups-alerts-maps.css:145-152`).
const CLOSE: f64 = 46.0;
/// `#popbody`'s inherited `line-height:1.55` is what the 13 px `.bd` wraps on (20 px lines).
const BD_LH: f64 = 20.0;
const WHEN_LH: f64 = 25.0;

/// The painted popup: its panel (the tap-inside area), the close pill and every chip's rect.
pub(crate) struct CalConfirm {
    pub panel: Rect,
    pub close: Rect,
    pub chips: Vec<Rect>,
    pub show_all: Rect,
    pub hide_all: Rect,
    pub height: f64,
}

/// One `ctrlCalendarChip`'s colour pair (`--cal-color` / `--cal-rgb`).
fn chip_styles(c: &Cal) -> (String, String, bool) {
    let rgb = c.rgb();
    let on = c.enabled;
    let bg = if on { format!("rgba({rgb},0.16)") } else { "transparent".into() };
    let border = format!("rgba({rgb},{})", if on { "0.70" } else { "0.26" });
    (bg, border, on)
}

/// Paint the popup over the console. Called from `control::build` AFTER the panel's clips pop, so
/// the surface is neither clipped by `#ctrlpanel` nor below it (1.5.26 paints `#scrim` z=110 over
/// `#ctrl`).
pub(crate) fn paint(p: &mut Painter, v: &CalVis, vw: f64, vh: f64) -> CalConfirm {
    let tok = p.t.clone();
    let (html, body) = super::control_painter::roots();
    let scrim_key = format!("{html}>{body}>{}", seg("div", &["show"], Some("scrim"), 7));
    let pop_key = format!("{scrim_key}>{}", seg("div", &["calendarconfirm"], Some("pop"), 0));

    let w = (0.94 * vw).min(720.0).min(560.0);
    let px = ((vw - w) / 2.0 * 64.0).round() / 64.0;
    let head_h = 18.0 + 42.0 + 8.0 + 2.0 * WHEN_LH + 14.0 + 1.0;
    let rows = v.rows.len();
    let list_h = if rows == 0 { 0.0 } else { rows as f64 * 66.0 + (rows - 1) as f64 * 8.0 };
    // `.calendar-visibility-popup-list{max-height:min(54vh,520px);overflow:auto}` (`:12`).
    let list_h = list_h.min((0.54 * vh).min(520.0));
    let body_h = 18.0 + BTN_H + 14.0 + list_h + 18.0;
    let h = 1.0 + head_h + body_h + 1.0;
    let py = ((vh - h) / 2.0 * 64.0).round() / 64.0;

    p.boxy([0.0, 0.0, vw, vh], &style("rgba(0, 0, 0, 0.7)", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0)), &scrim_key);
    p.hit([0.0, 0.0, vw, vh], "cv:out");
    let panel_st = style(BG, "linear-gradient(rgba(255, 255, 255, 0.035), rgba(255, 255, 255, 0.015)), none", 1.0, tok.line.as_str(), 14.0, "rgba(0, 0, 0, 0.48) 0px 16px 60px 0px", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0));
    p.boxy([px, py, w, h], &panel_st, &pop_key);
    p.b.push_clip([px + 1.0, py + 1.0, w - 2.0, h - 2.0]);

    // #pophead: sticky, `padding:18px 20px 14px`, 1px bottom `var(--line-soft)`.
    let head_key = format!("{pop_key}>{}", seg("div", &[], Some("pophead"), 0));
    let head_st = style(BG, "linear-gradient(rgba(255, 255, 255, 0.035), rgba(255, 255, 255, 0.015)), none", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0));
    let mut head_br = head_st.clone();
    head_br.border_width = [0.0, 0.0, 1.0, 0.0];
    head_br.border_color = [(); 4].map(|_| tok.line_soft.as_str().to_string());
    head_br.box_shadow = "rgba(0, 0, 0, 0.14) 0px 8px 18px 0px".into();
    // FX88: `#pop{overflow:hidden;border-radius:14}` rounds the head's top corners; the painter
    // clips square, so the head carries the inner radius (14 - 1 px border).
    head_br.border_radius = [13.0, 13.0, 0.0, 0.0];
    p.boxy([px + 1.0, py + 1.0, w - 2.0, head_h], &head_br, &head_key);
    let hx = px + 1.0 + 20.0;
    let top_key = format!("{head_key}>{}", seg("div", &[], Some("poptop"), 0));
    let title = format!("{top_key}>{}", seg("div", &[], Some("poptitle"), 0));
    run_at(p, &format!("{title}~t0"), hx, py + 1.0 + 18.0, "Calendar visibility", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 26.0, "700", 0.0)), 32.5);
    let close_key = format!("{top_key}>{}", seg("button", &[], Some("popclose"), 0));
    let close = [px + w - 1.0 - 20.0 - CLOSE + 4.0, py + 1.0 + 14.0, CLOSE, CLOSE];
    let close_st = style("rgba(255, 255, 255, 0.055)", "", 1.0, tok.line_soft.as_str(), 999.0, "", tok.dim.as_str(), font("Libre Franklin", 22.0, "400", 0.0));
    p.boxy(close, &close_st, &close_key);
    p.run([close[0] + 14.0, close[1] + 12.0, 18.0, 22.0], "\u{d7}", &close_st, &format!("{close_key}~t0"));
    p.hit(close, "cv:close");
    // `#popwhen`: mono 19 with `margin-top:8px`, wrapped to the panel's content width.
    let when_key = format!("{head_key}>{}", seg("div", &[], Some("popwhen"), 1));
    let when_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 19.0, "400", 0.0));
    let lines = wrap(p, "Quick show/hide only \u{2014} access mode and sync settings stay unchanged.", w - 2.0 - 40.0, &when_st);
    for (i, line) in lines.iter().enumerate() {
        run_at(p, &format!("{when_key}~t0"), hx, py + 1.0 + 18.0 + 42.0 + 8.0 + i as f64 * WHEN_LH, line, &when_st, WHEN_LH);
    }

    // #popbody: `padding:18px 24px 18px`.
    let body_key = format!("{pop_key}>{}", seg("div", &[], Some("popbody"), 1));
    let bx = px + 1.0 + 24.0;
    let by = py + 1.0 + head_h + 18.0;
    let sect_key = format!("{body_key}>{}", seg("section", &["calendar-visibility-popup"], None, 0));
    p.boxy([bx, by, SECTION_W, BTN_H + 14.0 + list_h], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 18.0, "400", 0.0)), &sect_key);
    let acts = format!("{sect_key}>{}", seg("div", &["calendar-visibility-popup-actions"], None, 0));
    let mut bw = (SECTION_W - 8.0) / 2.0;
    bw = (bw * 64.0).round() / 64.0;
    let mut rects = Vec::new();
    for (i, (label, desc, tag)) in [
        ("Show all", "Show every configured calendar on the dashboard.", "cv:all"),
        ("Hide all", "Hide every calendar without stopping its sync.", "cv:none"),
    ].iter().enumerate() {
        let bx2 = bx + i as f64 * (bw + 8.0);
        let key = format!("{acts}>{}", seg("button", &["cbtn", "actionbtn"], None, i));
        p.boxy([bx2, by, bw, BTN_H], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &key);
        run_at(p, &format!("{key}>{}~t0", seg("span", &["bt"], None, 0)), bx2 + 14.0, by + 12.0, label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), 18.0);
        let bd = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
        // `.cbtn.actionbtn`'s `.bd` lines are CENTRED in the button's content box (the captured
        // first lines start 11 px and 27 px into a 306 px button, i.e. each line centred on its own
        // advance); `.bt` stays at the content edge (`:15` of `control-status-maintenance.css`).
        let inner = bw - 2.0 - 28.0;
        let dlines = wrap(p, desc, inner, &bd);
        let lw0 = dlines.first().map(|l| measure(p, l, &bd)).unwrap_or(inner);
        // The measured start of the block's own centred first line: WebKit hints the 13 px face
        // wider than `Replay::measure` shapes it, so centring on the shaped advance lands short (the
        // same seam the action-group heads record). The rest of the lines are centred relative to it.
        let off = [11.0, 27.0][i.min(1)];
        for (j, line) in dlines.iter().enumerate() {
            let lw = measure(p, line, &bd);
            run_at(p, &format!("{key}>{}~t0", seg("span", &["bd"], None, 1)), bx2 + 15.0 + off + (lw0 - lw) / 2.0, by + 38.0 + j as f64 * BD_LH, line, &bd, BD_LH);
        }
        rects.push([bx2, by, bw, BTN_H]);
        p.hit([bx2, by, bw, BTN_H], tag);
    }
    let (show_all, hide_all) = (rects[0], rects[1]);

    let content = format!("{sect_key}>{}", seg("div", &["calendar-visibility-popup-content"], None, 1));
    let list = format!("{content}>{}", seg("div", &["calendar-visibility-popup-list"], None, 0));
    let ly = by + BTN_H + 14.0;
    p.b.push_clip([bx, ly, SECTION_W - 2.0, list_h]);
    // `.calendar-visibility-popup-list{padding-right:2px}` — the row is 618 wide inside 620.
    let rw = SECTION_W - 2.0;
    let mut chips = Vec::new();
    for (i, cal) in v.rows.iter().enumerate().take(rows) {
        let ry = ly + i as f64 * 74.0;
        let row_key = format!("{list}>{}", seg("div", &["calendar-visibility-popup-row"], None, i));
        p.boxy([bx, ry, rw, 66.0], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &row_key);
        // chip = row content (600) - 10 gap - the state run's own advance.
        let state_w = if cal.enabled { 5.0 } else { 6.0 } * STATE_ADV;
        let chip_w = (600.0 - 10.0 - state_w) * 64.0 / 64.0;
        let (bg, border, on) = chip_styles(cal);
        let cls: &[&str] = if on { &["calchip", "on"] } else { &["calchip", "off"] };
        let chip_key = format!("{row_key}>{}", seg("button", cls, None, 0));
        let chip = [bx + 9.0, ry + 9.0, chip_w, 48.0];
        let cst = style(&bg, "", 1.5, &border, 12.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0));
        p.boxy(chip, &cst, &chip_key);
        p.hit(chip, &format!("cv:chip:{i}"));
        let dot_bg = if on { cal.color.clone() } else { "transparent".into() };
        let mut dot_st = style(&dot_bg, "", 0.0, tok.line.as_str(), 50.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0));
        if !on {
            dot_st.border_width = [3.0; 4];
            dot_st.border_color = [(); 4].map(|_| format!("rgba({},0.44)", cal.rgb()));
        }
        p.boxy([chip[0] + 14.0, chip[1] + 18.0, 12.0, 12.0], &dot_st, &format!("{chip_key}>{}", seg("span", &["calchip-dot"], None, 0)));
        run_at(p, &format!("{chip_key}>{}~t0", seg("span", &["calchip-label"], None, 1)), chip[0] + 36.0, chip[1] + 14.5, &cal.name, &cst, 15.0);
        if on {
            let adv = measure(p, "\u{2713}", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0)));
            run_at(p, &format!("{chip_key}>{}~t0", seg("span", &["calchip-check"], None, 2)), chip[0] + chip_w - 14.5 - adv, chip[1] + 13.0, "\u{2713}", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "400", 0.0)), 18.0);
        }
        // `.calendar-visibility-popup-state`: right-aligned 11px/800 mono, `.04em` tracking.
        let st_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 11.0, "800", 0.44));
        let label = cal.state_label();
        let sw = label.chars().count() as f64 * STATE_ADV;
        run_at(p, &format!("{row_key}>{}~t0", seg("span", &["calendar-visibility-popup-state"], None, 0)), bx + rw - 9.0 - sw, ry + 25.5, label, &st_st, 11.0);
        chips.push(chip);
    }
    if rows == 0 {
        // `ctrlStateCard("empty","No active calendars",…)` (`control-calendars.js:284`).
        let key = format!("{list}>{}{}", seg("div", &["ctrlstate", "empty"], None, 0), "~t0");
        run_at(p, &key, bx + 14.0, ly + 12.0, "No active calendars", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 16.0, "700", 0.0)), 20.0);
    }
    p.b.pop_clip();
    p.b.pop_clip();
    CalConfirm { panel: [px, py, w, h], close, chips, show_all, hide_all, height: h }
}

/// `el("span"/"div"/…)` with a class list, as the dumper spells its owner key.
fn seg(tag: &str, cls: &[&str], id: Option<&str>, idx: usize) -> String {
    super::keys::seg(tag, cls, id, idx)
}

/// Place a run so its first glyph lands at `glyph_y` (the capture's own anchor): the run's line box
/// is `line_h` tall and `Painter::run` centres the face's ascent+descent inside it, so the box top
/// is `glyph_y - (line_h - gh)/2`.
fn run_at(p: &mut Painter, key: &str, x: f64, glyph_y: f64, text: &str, st: &PaintStyle, line_h: f64) {
    let gh = glyph_h(p, text, st);
    let top = ((glyph_y - (line_h - gh) / 2.0) * 64.0).round() / 64.0;
    p.run([x, top, 1.0, line_h], text, st, key);
}

fn glyph_h(p: &mut Painter, text: &str, st: &PaintStyle) -> f64 {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    (m.ascent + m.descent) as f64
}

fn measure(p: &mut Painter, text: &str, st: &PaintStyle) -> f64 {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = p.rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, st.font.letter_spacing as f32);
    m.caret.last().copied().unwrap_or(0.0) as f64
}

/// Greedy word wrap at `max_w` (WebKit's `overflow-wrap` only breaks a too-long token, which the
/// popup's copy has none of).
fn wrap(p: &mut Painter, text: &str, max_w: f64, st: &PaintStyle) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if measure(p, &cand, st) <= max_w || line.is_empty() {
            line = cand;
        } else {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    out
}
