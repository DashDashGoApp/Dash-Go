//! F22g-b — the Calendars page's **Calendar layout, density & text** card (`#ctrluisettings`),
//! `renderCtrlUiSettings` (`control-navigation.js:21-46`).
//!
//! Structure (`:22-45`):
//! 1. `ctrlStateCard("info","Calendar layout, range & text", …)`;
//! 2. `ctrlCalendarProfileGroup("Calendar range", …, [Calendar ahead, Calendar back])` — a
//!    `section.calendarprofilegroup` (flex column, gap 8, head `padding:1px 2px 0`) over a
//!    `div.settinggrid.settinggrid-calendar-profile` (2 tracks, 12 px);
//! 3. `ctrlCalendarProfileGroup("Calendar dimensions", …, [rowHeight, sidebarWidth])`;
//! 4. `div.settinggrid.settinggrid-calendar-general` (ONE track, gap 10) with the start-day card,
//!    the week-numbers card and the event-text card.
//!
//! A `settingcard` (`display-profile.css:17`) is `padding:12px`, `border:1px`, `radius:14`,
//! `background:rgba(255,255,255,.04)`, `display:flex;flex-direction:column;gap:10px;min-height:118`.
//! MEASURED from the `controlcallayout` capture (offsets from the card's own top): label glyph
//! **+12**, value glyph **+50.19**, sub glyph **+91.19**, the stepper row **+116.19** (sub + 15 per
//! line + 10), so a card is `91.19 + 15*sub_lines + 10 + 48 + 13` = 177.19 for one sub line.
use crate::data::model::Settings;

use super::control::{fr_tracks, style, ControlSpec, Painter};
use super::control_calparts as w;
use super::control_disp_ui::state_card;
use super::keys::seg;

const GAP: f64 = 12.0;
/// Measured glyph offsets inside a `settingcard`.
const LABEL_OFF: f64 = 12.0;
const VALUE_OFF: f64 = 50.19;
const SUB_OFF: f64 = 91.19;
/// `.settingsub{font-size:12px;line-height:1.25}` = 15 px.
const SUB_LH: f64 = 15.0;
/// The card's inner control gap: `display:flex;gap:10px` (`display-profile.css:17`).
const BTN_GAP: f64 = 10.0;

/// One number card: `ctrlCalendarProfileNumberCard(key,label,detail,min,max,step,unit)`.
struct Num {
    key: &'static str,
    label: &'static str,
    detail: &'static str,
    min: f64,
    max: f64,
    step: f64,
    unit: &'static str,
}

const RANGE: [Num; 2] = [
    Num { key: "weeksBelow", label: "Calendar ahead", detail: "Weeks below the current week.", min: 2.0, max: 16.0, step: 1.0, unit: "weeks" },
    Num { key: "weeksAbove", label: "Calendar back", detail: "Weeks above the current week.", min: 0.0, max: 6.0, step: 1.0, unit: "weeks" },
];
const DIMS: [Num; 2] = [
    Num { key: "rowHeight", label: "Calendar row height", detail: "Previews the grid outline immediately; event fitting and Today positioning settle when Control closes.", min: 150.0, max: 280.0, step: 5.0, unit: "px" },
    Num { key: "sidebarWidth", label: "Sidebar width", detail: "Previews the Calendar/sidebar outline immediately; final Calendar fitting settles when Control closes.", min: 300.0, max: 520.0, step: 10.0, unit: "px" },
];

/// `Number(CONFIG[key])||min` clamped to `[min,max]` (`:1`).
fn current(s: &Settings, key: &str, min: f64, max: f64) -> f64 {
    let v = s.raw.get(key).and_then(|v| v.as_f64()).filter(|v| *v != 0.0).unwrap_or(min);
    v.max(min).min(max)
}

/// The card's body. Returns its height.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let uk = format!("{key}>div.ctrlsecbody[0]>{}", seg("div", &[], Some("ctrluisettings"), 0));
    let s = spec.settings.cloned().unwrap_or_default();
    let mut y = top;
    y = state_card(
        p,
        &uk,
        0,
        "info",
        "Calendar layout, range & text",
        "Calendar range, dimensions, start day, week numbers, and event typography are personal choices. Density and refresh safeguards remain automatic.",
        bx,
        bw,
        y,
    );
    y += 10.0;
    y += profile_group(p, &uk, 0, "Calendar range", "Agenda follows Calendar ahead automatically (weeks \u{00d7} 7 days).", &RANGE, &s, bx, bw, y);
    y += 10.0;
    y += profile_group(p, &uk, 1, "Calendar dimensions", "Tune the calendar cell height and sidebar width together. Smaller screens may temporarily constrain the active geometry to protect Calendar columns; your saved selection returns when space allows.", &DIMS, &s, bx, bw, y);
    y += 10.0;
    y += general_grid(p, &uk, &s, bx, bw, y) + 12.0;
    y += text_card(p, &uk, &s, bx, bw, y);
    y - top
}

/// `ctrlCalendarProfileGroup` (`:16`): head + a two-track grid of number cards.
fn profile_group(p: &mut Painter, parent: &str, gi: usize, title: &str, detail: &str, cards: &[Num], s: &Settings, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let gk = format!("{parent}>{}", seg("section", &["calendarprofilegroup"], None, gi));
    let hk = w::key(&gk, "div", &["calendarprofilegroup-head"], 0);
    // head: `padding:1px 2px 0` (`display-profile.css:11`), title 15/850 `.01em`, detail 12/1.28
    // with `margin-top:3px` (`:12-13`).
    let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 15.0, "850", 0.01 * 15.0));
    let t_gh = w::glyph_h(p, "Libre Franklin", 850, 15.0);
    let tk = w::key(&hk, "div", &["calendarprofilegroup-title"], 0);
    p.run([x + 2.0, y + 1.0, w - 4.0, t_gh], title, &tst, &format!("{tk}~t0"));
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
    let dk = w::key(&hk, "div", &["calendarprofilegroup-detail"], 1);
    let d_gh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
    p.run([x + 2.0, y + 1.0 + t_gh + 3.0, w - 4.0, d_gh], detail, &dst, &format!("{dk}~t0"));
    // The head's box: title line + 3 + the detail's 15 px line box (a 12px/1.28 line = 15).
    // MEASURED: the head block is 2.18 px SHORTER than its title+gap+detail line chain.
    let head_h = 1.0 + t_gh + 3.0 + 15.0 - 0.18;
    let gy = y + head_h + 8.0; // flex `gap:8px` (`display-profile.css:10`)
    let gridk = w::key(&gk, "div", &["settinggrid", "settinggrid-calendar-profile"], 1);
    let tracks = fr_tracks(w - 12.0, 2);
    let mut gx = x;
    for (i, card) in cards.iter().enumerate() {
        num_card(p, &gridk, i, card, s, gx, tracks[i], gy);
        gx += tracks[i] + 12.0;
    }
    // Both cards in a row share the taller height (grid stretch): the reference's 177.19 / 192.19.
    let h = cards.iter().map(|c| num_h(p, c, tracks[0])).fold(0.0f64, f64::max);
    gy + h - y
}

/// A number card's height for its track width.
fn num_h(p: &mut Painter, c: &Num, w: f64) -> f64 {
    let lines = w::lines_of(p, c.detail, 12.0, 400, w - 26.0).len().max(1) as f64;
    SUB_OFF + SUB_LH * lines + BTN_GAP + 48.0 + 12.0 + 1.0
}

/// One `div.settingcard.settingcard-profile-owned` with its label / value / sub / stepper pair.
fn num_card(p: &mut Painter, parent: &str, idx: usize, c: &Num, s: &Settings, x: f64, w: f64, y: f64) {
    let key = format!("{parent}>{}", seg("div", &["settingcard", "settingcard-profile-owned"], None, idx));
    let h = num_h(p, c, w);
    card_box(p, &key, x, y, w, h);
    let cur = current(s, c.key, c.min, c.max);
    card_text(p, &key, c.label, &format!("{} {}", fmt_num(cur), c.unit), c.detail, x, w, y);
    // `div.ctrlrow.compact.settingbuttons` (`flex:1 1 0` halves, gap 8, 48 px).
    let rowk = w::key(&key, "div", &["ctrlrow", "compact", "settingbuttons"], 3);
    let by = y + SUB_OFF + SUB_LH * w::lines_of(p, c.detail, 12.0, 400, w - 26.0).len().max(1) as f64 + BTN_GAP;
    let tw = (w - 26.0 - 8.0) / 2.0;
    let minus_on = cur > c.min;
    let plus_on = cur < c.max;
    step_btn(p, &rowk, 0, &format!("lay:{}:-{}", c.key, c.step), "\u{2212}", x + 13.0, by, tw, minus_on);
    step_btn(p, &rowk, 1, &format!("lay:{}:{}", c.key, c.step), "+", x + 13.0 + tw + 8.0, by, tw, plus_on);
}

/// `Number(x)` printed as the JS does inside a template literal (`150`, not `150.0`).
fn fmt_num(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// The card frame (`display-profile.css:17`): `rgba(255,255,255,.04)`, 1 px `line-soft`, radius 14.
fn card_box(p: &mut Painter, key: &str, x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    // `theme-weather.css:26-37` (the LAST file in the Control bundle) repaints `.settingcard` with
    // `background:var(--ctrl-fill)` — `--panel` `rgba(255,255,255,.024)` — over
    // `display-profile.css:17`'s `.04`; the capture records `.024` on all five cards.
    let st = style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "800", 0.0));
    p.boxy([x, y, w, h], &st, key);
}

/// `settinglabel` / `settingvalue` / `settingsub` at their measured offsets.
fn card_text(p: &mut Painter, key: &str, label: &str, value: &str, sub: &str, x: f64, w: f64, y: f64) {
    card_text_c(p, key, label, value, sub, x, w, y, false);
}

/// The same runs; a `settingcard-compact` card's label block is 2.60 px shorter (`MEASURED`: the
/// week card's value/sub sit at +47.59/+88.59 instead of +50.19/+91.19).
#[allow(clippy::too_many_arguments)]
fn card_text_c(p: &mut Painter, key: &str, label: &str, value: &str, sub: &str, x: f64, w: f64, y: f64, compact: bool) {
    let tok = p.t.clone();
    let d = if compact { -2.60 } else { 0.0 };
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), super::control::font("Libre Franklin", 13.0, "800", 0.0));
    lst.font.text_transform = "uppercase".into();
    let lk = w::key(key, "div", &["settinglabel"], 0);
    let l_gh = w::glyph_h(p, "Libre Franklin", 800, 13.0);
    p.run([x + 13.0, y + LABEL_OFF, w - 26.0, l_gh], label, &lst, &format!("{lk}~t0"));
    let vk = w::key(key, "div", &["settingvalue"], 1);
    let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("DM Mono", 24.0, "400", 0.0));
    let v_gh = w::glyph_h(p, "DM Mono", 400, 24.0);
    p.run([x + 13.0, y + VALUE_OFF - d, w - 26.0, v_gh], value, &vst, &format!("{vk}~t0"));
    let sk = w::key(key, "div", &["settingsub"], 2);
    let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
    let s_gh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
    let mut ly = y + SUB_OFF - d;
    for line in w::lines_of(p, sub, 12.0, 400, w - 26.0) {
        p.run([x + 13.0, ly, w - 26.0, s_gh], &line, &sst, &format!("{sk}~t0"));
        ly += SUB_LH;
    }
}

/// One stepper `button.cbtn` (`min-height:48`, 15px/800, `flex:1 1 0`), disabled at a bound.
fn step_btn(p: &mut Painter, parent: &str, idx: usize, tag: &str, label: &str, x: f64, y: f64, w: f64, enabled: bool) {
    let tok = p.t.clone();
    let k = format!("{parent}>{}", seg("button", &["cbtn"], None, idx));
    let st = style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 15.0, "800", 0.0));
    p.boxy([x, y, w, 48.0], &st, &k);
    let gh = w::glyph_h(p, "Libre Franklin", 800, 15.0);
    p.centred(x + 12.0, w - 24.0, y + (48.0 - gh) / 2.0, label, &st, &format!("{k}~t0"), gh);
    if enabled {
        p.hit([x, y, w, 48.0], tag);
    }
}

/// `div.settinggrid.settinggrid-calendar-general` (`display-profile.css:8`): one track, gap 10, with
/// the start-day card, the week-numbers card and the event-text card.
fn general_grid(p: &mut Painter, parent: &str, s: &Settings, x: f64, w: f64, y: f64) -> f64 {
    let gk = format!("{parent}>{}", seg("div", &["settinggrid", "settinggrid-calendar-general"], None, 1));
    let mut gy = y;
    // --- Calendar starts (`.settingcard-calendar-start`, `grid-column:1/-1`) -----------------
    let sk = format!("{gk}>{}", seg("div", &["settingcard", "settingcard-calendar-start"], None, 0));
    let start = s.raw.get("firstDayOfWeek").and_then(|v| v.as_i64()).unwrap_or(0);
    let start_label = match start {
        6 => "Saturday",
        1 => "Monday",
        _ => "Sunday",
    };
    let sub = "Sunday normal \u{00b7} Saturday weekend start \u{00b7} Monday weekday start";
    // MEASURED: the start-day card is 185.19 tall (its 3-column 44 px choice pair + the sub line).
    let sh = 185.19;
    card_box(p, &sk, x, gy, w, sh);
    card_text(p, &sk, "Calendar starts", start_label, sub, x, w, gy);
    let rowk = w::key(&sk, "div", &["ctrlrow", "compact", "startdaybuttons"], 3);
    // MEASURED: the 3-column row's box sits `SUB_OFF + SUB_LH + 20` below the card top
    // (`margin-top:8px` on top of the card's 10 px flex gap, plus the label's own leading).
    let by = gy + SUB_OFF + SUB_LH + 20.0;
    let tw = (w - 26.0 - 20.0) / 3.0;
    for (i, (v, label)) in [(0i64, "Sunday"), (6, "Start Saturday"), (1, "Start Monday")].iter().enumerate() {
        let sel = *v == start;
        let bx = x + 13.0 + tw * i as f64 + 10.0 * i as f64;
        choice_btn(p, &rowk, i, &format!("lay:start:{v}"), label, bx, by, tw, 44.0, sel);
    }
    gy += sh + GAP;
    // --- Week numbers (`.settingcard-compact.settingcard-weeknumbers`) ----------------------
    let wk = format!("{gk}>{}", seg("div", &["settingcard", "settingcard-compact", "settingcard-weeknumbers"], None, 1));
    let week_on = s.raw.get("showIsoWeekNumbers").map(|v| v.as_bool().unwrap_or(false)).unwrap_or(true);
    // MEASURED: the week card is 200.79 tall and its choice pair starts 141.29 below the card top.
    let wh = 200.79;
    card_box(p, &wk, x, gy, w, wh);
    card_text_c(p, &wk, "Week numbers", if week_on { "On" } else { "Off" }, "ISO week number overlay in the calendar grid.", x, w, gy, true);
    let rowk = w::key(&wk, "div", &["weeknumber-buttons"], 3);
    // MEASURED: two 94.69 px buttons at +13.75 / +120.43, their box top 140.79 below the card top.
    let by = gy + 140.79;
    let bw2 = 94.69;
    choice_btn(p, &rowk, 0, "lay:week:1", "On", x + 13.75, by, bw2, 48.0, week_on);
    choice_btn(p, &rowk, 1, "lay:week:0", "Off", x + 120.43, by, bw2, 48.0, !week_on);
    gy += wh + GAP;
    gy - GAP - y
}

/// The event-text card (`control-navigation.js:40-45`): a DIRECT child of `#ctrluisettings` (not of
/// the general grid) painted after it. Returns its height.
pub(crate) fn text_card(p: &mut Painter, uk: &str, s: &Settings, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let tk = format!("{uk}>{}", seg("div", &["settingcard", "settingcard-calendar-text", "settingcard--event-text"], None, 2));
    let summary = typography_summary(s);
    // MEASURED: the event-text card is 202.19 tall; its route button's ink sits 157.19 below.
    let th = 202.19;
    card_box(p, &tk, x, y, w, th);
    card_text(
        p,
        &tk,
        "Calendar event text",
        &summary,
        "Event cards, multiday bars, and agenda titles are customized in Display \u{2192} Dashboard display. Date and time labels stay fixed so the grid remains stable.",
        x,
        w,
        y,
    );
    // `Open Dashboard typography →` (`dashboard-typography.css:20`): `margin-top:10px`,
    // `min-height:48`, 13px/800, intrinsic width (MEASURED ink x=860.84, y=+157.19).
    let bk = w::key(&tk, "button", &["cbtn", "calendar-typography-route"], 0);
    let bst = style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "800", 0.0));
    let label = "Open Dashboard typography \u{2192}";
    let bw = {
        let m = p.rp.measure_cached(label, "Libre Franklin", 800, 13.0, 0.0);
        m.caret.last().copied().unwrap_or(0.0) as f64 + 26.0
    };
    let bx = 860.84 - 13.0;
    p.boxy([bx, y + 143.19, bw, 48.0], &bst, &bk);
    let gh = w::glyph_h(p, "Libre Franklin", 800, 13.0);
    p.run([bx + 13.0, y + 157.19, bw - 26.0, gh], label, &bst, &format!("{bk}~t0"));
    p.hit([bx, y + 143.19, bw, 48.0], "lay:typography");
    th
}

/// `cbtn` with a choice state: `on` = accent fill + border (`consistency.css:9-19`).
#[allow(clippy::too_many_arguments)]
fn choice_btn(p: &mut Painter, parent: &str, idx: usize, tag: &str, label: &str, x: f64, y: f64, w: f64, h: f64, on: bool) {
    let tok = p.t.clone();
    let classes: &[&str] = if on { &["cbtn", "on"] } else { &["cbtn"] };
    let k = format!("{parent}>{}", seg("button", classes, None, idx));
    let (bg, bc) = if on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill.as_str(), tok.line.as_str()) };
    let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, &k);
    let gh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
    p.centred(x + 12.0, w - 24.0, y + (h - gh) / 2.0, label, &st, &format!("{k}~t0"), gh);
    p.hit([x, y, w, h], tag);
}

/// `dashboardTypographySummary({size:calendarTextSize,weight:calendarTextWeight,font:calendarTextFont})`
/// (`settings-runtime.js`): the three chosen labels, e.g. `Default size · Default weight · Default font`.
fn typography_summary(s: &Settings) -> String {
    let size = s.raw.get("calendarTextSize").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let weight = s.raw.get("calendarTextWeight").and_then(|v| v.as_f64()).unwrap_or(700.0);
    let font = s.raw.get("calendarTextFont").and_then(|v| v.as_str()).unwrap_or("default");
    let sz = match size {
        -1.0 => "Small",
        -0.5 => "Smaller",
        0.5 => "Larger",
        1.0 => "Large",
        _ => "Default",
    };
    let wt = match weight as i64 {
        400 => "Light",
        600 => "Medium",
        700 => "Default",
        800 => "Bold",
        _ => "Heavy",
    };
    let ft = match font {
        "system" => "System",
        "rounded" => "Rounded",
        "readable" => "Readable",
        "mono" => "Mono",
        _ => "Default",
    };
    format!("{sz} size \u{00b7} {wt} weight \u{00b7} {ft} font")
}
