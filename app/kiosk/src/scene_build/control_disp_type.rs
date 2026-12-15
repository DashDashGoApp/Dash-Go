//! F22d — the Display page's **Dashboard display** card body (`#ctrldashboarddisplay`), 1:1 with
//! `control-dashboard-typography.js` + `control/display-weather.css`'s `renderCtrlDashboardDisplay`.
//!
//! `renderCtrlDashboardDisplay` (`control-display-weather.js:11-21`) puts TWO children in the host:
//! the typography editor (`renderCtrlDashboardTypography`, `control-dashboard-typography.js:60-92`,
//! a `section.dashboard-typography` it PREPENDS into the host so it is the first `section` child)
//! and the `actionGroup("Clock & footer", …, "displaygroup grid-3-provider")` whose three actions
//! are `caction`s (`:16-20`). The brief for this chunk named "sidebar + agenda toggles"; the frozen
//! JS has none — the toggles are Clock format (`CONFIG.clock24`), Weather units
//! (`CONFIG.tempUnit`) and Clock seconds (`CONFIG.showSeconds`), and those are what is painted.
use crate::data::model::Settings;
use crate::visual::styles::PaintStyle;

use super::control::{font, lh_explicit, style, Painter};
use super::control_disp_util::{centred_line, line_run, run_width};
use super::control_overview::wrap_text;
use super::keys::seg;

/// One `DASHBOARD_TYPOGRAPHY_TARGETS` row (`control-dashboard-typography.js:4-9`).
pub(crate) struct Target {
    pub label: &'static str,
    pub detail: &'static str,
    /// Settings keys: `(size, weight, font)` (`keys:{size,weight,font}`).
    pub keys: (&'static str, &'static str, &'static str),
    pub sizes: &'static [(f64, &'static str)],
    pub weights: &'static [(f64, &'static str)],
}

const CAL_SIZES: [(f64, &str); 5] = [(-1.0, "Compact"), (-0.5, "Small"), (0.0, "Default"), (0.5, "Large"), (1.0, "Extra large")];
const CAL_WEIGHTS: [(f64, &str); 5] = [(400.0, "Light"), (600.0, "Regular"), (700.0, "Default"), (800.0, "Strong"), (900.0, "Bold")];
const STD_SIZES: [(f64, &str); 5] = [(-2.0, "Compact"), (-1.0, "Small"), (0.0, "Default"), (1.0, "Large"), (2.0, "Extra large")];
const STD_WEIGHTS: [(f64, &str); 5] = [(400.0, "Light"), (500.0, "Regular"), (600.0, "Default"), (700.0, "Strong"), (800.0, "Bold")];
const MSG_WEIGHTS: [(f64, &str); 5] = [(600.0, "Light"), (700.0, "Regular"), (800.0, "Default"), (850.0, "Strong"), (900.0, "Bold")];

/// The four targets in `Object.entries` order (`:5-8`).
pub(crate) const TARGETS: [Target; 4] = [
    Target { label: "Calendar events", detail: "Event cards, multiday bars, and agenda titles.", keys: ("calendarTextSize", "calendarTextWeight", "calendarTextFont"), sizes: &CAL_SIZES, weights: &CAL_WEIGHTS },
    Target { label: "Clock & date", detail: "Sidebar date and main time.", keys: ("clockTextSize", "clockTextWeight", "clockTextFont"), sizes: &STD_SIZES, weights: &STD_WEIGHTS },
    Target { label: "Weather text", detail: "Current conditions and forecast rows.", keys: ("weatherTextSize", "weatherTextWeight", "weatherTextFont"), sizes: &STD_SIZES, weights: &STD_WEIGHTS },
    Target { label: "Rotating messages", detail: "Bottom message text; fitting still protects long messages.", keys: ("messageTextSize", "messageTextWeight", "messageTextFont"), sizes: &STD_SIZES, weights: &MSG_WEIGHTS },
];

/// `DASHBOARD_TYPOGRAPHY_FONT_CHOICES` (`:10`).
const FONTS: [(f64, &str); 5] = [(0.0, "System"), (0.0, "Rounded"), (0.0, "Default"), (0.0, "Readable"), (0.0, "Mono")];
const FONT_KEYS: [&str; 5] = ["system", "rounded", "default", "readable", "mono"];
/// `dashboardFontInfo(key).state==="missing"` for the two downloadable presets on a device that has
/// not fetched them (`settings-runtime.js:33`): the caption gains `" ↓"` and the option the
/// `missing-font` class (`control-dashboard-typography.js:21-22`).
const DOWNLOADABLE: [bool; 5] = [false, true, false, true, false];

fn num_of(s: &Settings, key: &str) -> f64 {
    match key {
        "calendarTextSize" => s.raw.get("calendarTextSize").and_then(|v| v.as_f64()).unwrap_or(0.0),
        "calendarTextWeight" => s.raw.get("calendarTextWeight").and_then(|v| v.as_f64()).unwrap_or(700.0),
        "clockTextSize" | "weatherTextSize" | "messageTextSize" => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0),
        "clockTextWeight" | "weatherTextWeight" => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(600.0),
        _ => s.raw.get(key).and_then(|v| v.as_f64()).unwrap_or(800.0),
    }
}

fn font_of(s: &Settings, key: &str) -> &'static str {
    let own = s.raw.get(key).and_then(|v| v.as_str());
    let name = own.unwrap_or(s.font_preset.as_str());
    FONT_KEYS.iter().copied().find(|k| *k == name).unwrap_or("default")
}

/// `dashboardTypographySummary(keys)` (`settings-runtime.js:101-103`).
fn summary(s: &Settings, t: &Target) -> String {
    let size = t.sizes.iter().find(|(v, _)| *v == num_of(s, t.keys.0)).map(|(_, l)| *l).unwrap_or("Default");
    let weight = t.weights.iter().find(|(v, _)| *v == num_of(s, t.keys.1)).map(|(_, l)| *l).unwrap_or("Default");
    let font = match font_of(s, t.keys.2) {
        "system" => "System",
        "rounded" => "Rounded",
        "readable" => "Readable",
        "mono" => "Mono",
        _ => "Default",
    };
    format!("{size} size · {weight} weight · {font} font")
}

/// The editor's trailing note (`control-dashboard-typography.js:88`): `active.detail`, except the
/// `messages` target, whose note is its own fitting sentence instead.
fn note_for(target: usize) -> &'static str {
    match TARGETS.get(target) {
        Some(t) if t.label == "Rotating messages" => {
            "Long messages still fit to the fixed footer safely; larger choices are applied when the available space permits."
        }
        Some(t) => t.detail,
        None => TARGETS[0].detail,
    }
}

/// `#ctrldashboarddisplay`'s body: `settings` is the loaded `config/settings.json`; `target` is the
/// picker's selected `DASHBOARD_TYPOGRAPHY_TARGETS` index (`CTRL_DASHBOARD_TYPOGRAPHY_TARGET`).
pub(crate) fn body(p: &mut Painter, key: &str, x: f64, w: f64, top: f64, settings: &Settings, target: usize) -> f64 {
    let host = format!("{key}>{}>{}", seg("div", &["ctrlsecbody"], None, 0), seg("div", &[], Some("ctrldashboarddisplay"), 0));
    let mut y = editor(p, &host, x, w, top, settings, target);
    // `#ctrldashboarddisplay .dashboard-typography{margin:0 auto 12px}` (`dashboard-typography.css:3`).
    y += 12.0;
    y = clock_footer(p, &host, x, w, y, settings);
    y - top
}

/// `section.dashboard-typography#ctrldashboardtypography` (`control-dashboard-typography.js:60-92`;
/// CSS `control/dashboard-typography.css:3`): `width:min(100%,1190px)`, padding 12, radius 12,
/// `border:1px solid var(--line-soft)`, `background:var(--panel)`.
///
/// FX66-3: the picker highlights the SELECTED target and every row below edits THAT target's keys
/// (`objection.entries(DASHBOARD_TYPOGRAPHY_TARGETS)` → `dashboardTypographyOptionGroup(target,…)`,
/// `:67-90`). The four targets share one layout (four equal picker tracks, three five-track option
/// rows), so a non-default target is a RE-DATA of the same chain — no capture of a non-default
/// selection exists, and none is needed: the geometry is the default-target capture's
/// (`controldisplayw`) with the selected index moved. The only copy difference is the trailing note,
/// which is `active.detail` except for `messages`, whose note is its own fitting sentence (`:88`).
fn editor(p: &mut Painter, host: &str, x: f64, w: f64, top: f64, s: &Settings, target: usize) -> f64 {
    let tok = p.t.clone();
    let key = format!("{host}>{}", seg("section", &["dashboard-typography"], Some("ctrldashboardtypography"), 0));
    let label_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.0));
    // MEASURED: the title's line box is 17 px (the detail starts 20 px below the title's top =
    // 17 + its 3 px `margin-top`); `lh_normal` at weight 900 measures 19 on this face.
    let t_lh = 17.0;
    let detail = "Choose one dashboard text area, then set its size, weight, and font. Default is the centered choice in every row.";
    let d_lh = lh_explicit(13.0, 1.34);
    let d_lines = wrap_text(p, detail, "Libre Franklin", 400, 13.0, w - 26.0);
    let targets_h = 86.0;
    let mut h = 2.0 + 24.0 + t_lh + 3.0 + d_lh * d_lines.len() as f64 + 10.0 + targets_h + 11.0;
    // The editor block: `margin-top:11px;padding-top:11px;border-top:1px`.
    // Measured line boxes: `.dashboard-typography-current` 13px -> 16, the group label 12px -> 15,
    // the trailing note 12px -> 16 — the children below paint against them.
    let note = note_for(target);
    let cur_lh = 16.0;
    let g_lh = 15.0;
    let note_lh = 16.0;
    // MEASURED: the reference's editor block is 293 px (the same chain floors one px short of the
    // CSS sum 1+11+16+3*(11+15+6+48)+10+16 = 294), so the box is pinned to the measured value and
    // the children keep their own measured offsets.
    let editor_h = 293.0;
    h += editor_h;

    let st = style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.0));
    p.boxy([x, top, w, h], &st, &key);
    let mut y = top + 1.0 + 12.0;
    let tk = format!("{key}>{}", seg("div", &["dashboard-typography-title"], None, 0));
    line_run(p, x + 13.0, y, w - 26.0, t_lh, "Dashboard typography", &label_st, &format!("{tk}~t0"));
    y += t_lh + 3.0;
    let dk = format!("{key}>{}", seg("div", &["dashboard-typography-detail"], None, 1));
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    for line in &d_lines {
        line_run(p, x + 13.0, y, w - 26.0, d_lh, line, &dst, &format!("{dk}~t0"));
        y += d_lh;
    }
    y += 10.0;

    // `.dashboard-typography-targets{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));
    // gap:8px}` (`:6`): four `caction`s, 64 px touch floor, 12 px action padding.
    let tw = (w - 26.0 - 3.0 * 8.0) / 4.0;
    let tk2 = format!("{key}>{}", seg("div", &["dashboard-typography-targets"], None, 2));
    for (i, t) in TARGETS.iter().enumerate() {
        let bx = x + 13.0 + i as f64 * (tw + 8.0);
        // `const selected=id===CTRL_DASHBOARD_TYPOGRAPHY_TARGET;` (`:70`).
        let sel = i == target;
        let cls: Vec<&str> = if sel { vec!["cbtn", "actionbtn", "dashboard-typography-target", "on"] } else { vec!["cbtn", "actionbtn", "dashboard-typography-target"] };
        let bkey = format!("{tk2}>{}", seg("button", &cls, None, i));
        let bst = if sel {
            style("rgba(143, 196, 166, 0.12)", "", 1.0, "rgb(143, 196, 166)", 10.0, "rgb(143, 196, 166) 0px 0px 0px 1px inset", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0))
        } else {
            style(tok.fill_quiet.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0))
        };
        p.boxy([bx, y, tw, targets_h], &bst, &bkey);
        let bt_lh = lh_explicit(16.0, 1.15);
        let bk = format!("{bkey}>{}", seg("span", &["bt"], None, 0));
        line_run(p, bx + 13.0, y + 13.0, tw - 26.0, bt_lh, t.label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bk}~t0"));
        let bd_lh = lh_explicit(13.0, 1.3);
        let sum = summary(s, t) + if sel { " · Active" } else { "" };
        let bdk = format!("{bkey}>{}", seg("span", &["bd"], None, 1));
        let bdst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
        let mut ly = y + 42.0;
        for line in wrap_text(p, &sum, "Libre Franklin", 400, 13.0, tw - 26.0) {
            line_run(p, bx + 13.0, ly, tw - 26.0, bd_lh, &line, &bdst, &format!("{bdk}~t0"));
            ly += bd_lh;
        }
        p.hit([bx, y, tw, targets_h], &format!("typ:target:{i}"));
    }
    y += targets_h + 11.0;

    // `.dashboard-typography-editor{margin-top:11px;padding-top:11px;border-top:1px solid}` (`:11`).
    let ek = format!("{key}>{}", seg("div", &["dashboard-typography-editor"], None, 3));
    let ebox = [x + 13.0, y, w - 26.0, editor_h];
    let mut est = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    est.border_width = [1.0, 0.0, 0.0, 0.0];
    est.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    est.border_color = [tok.line_soft.as_str().into(), tok.line.as_str().into(), tok.line.as_str().into(), tok.line.as_str().into()];
    p.boxy(ebox, &est, &ek);
    let mut ey = y + 1.0 + 11.0;
    let act = &TARGETS[target];
    let ck = format!("{ek}>{}", seg("div", &["dashboard-typography-current"], None, 0));
    line_run(p, ebox[0], ey, ebox[2], cur_lh, &format!("Current: {}", summary(s, act)), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &format!("{ck}~t0"));
    ey += cur_lh;
    let cur_size = num_of(s, act.keys.0);
    let cur_weight = num_of(s, act.keys.1);
    let sel_size = act.sizes.iter().position(|(v, _)| *v == cur_size).unwrap_or(2);
    let sel_weight = act.weights.iter().position(|(v, _)| *v == cur_weight).unwrap_or(2);
    // `dashboardTypographyOptionGroup(CTRL_DASHBOARD_TYPOGRAPHY_TARGET,"size"|"weight"|"font", …)`.
    // The heights are the pinned chain (three rows, 48 px options): a target only re-datas it.
    for (g, (name, opts, sel)) in [("Size", act.sizes, sel_size), ("Weight", act.weights, sel_weight)].into_iter().enumerate() {
        ey += 11.0;
        let gkey = format!("{ek}>{}", seg("section", &["dashboard-typography-group"], None, g));
        let lk = format!("{gkey}>{}", seg("div", &["dashboard-typography-label"], None, 0));
        let mut lf = font("Libre Franklin", 12.0, "900", 0.0);
        lf.text_transform = "uppercase".into();
        let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), lf);
        line_run(p, ebox[0], ey, ebox[2], g_lh, name, &lst, &format!("{lk}~t0"));
        ey += g_lh + 6.0;
        ey = option_row(p, &gkey, ebox[0], ebox[2], ey, opts, sel, if g == 0 { "size" } else { "weight" });
    }
    // The Font row (`:80`) shares the same grid but its captions carry the download arrow.
    ey += 11.0;
    let gkey = format!("{ek}>{}", seg("section", &["dashboard-typography-group"], None, 2));
    let lk = format!("{gkey}>{}", seg("div", &["dashboard-typography-label"], None, 0));
    let mut lf = font("Libre Franklin", 12.0, "900", 0.0);
    lf.text_transform = "uppercase".into();
    let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), lf);
    line_run(p, ebox[0], ey, ebox[2], g_lh, "Font", &lst, &format!("{lk}~t0"));
    ey += g_lh + 6.0;
    let cur_font = font_of(s, act.keys.2);
    let sel_idx = FONT_KEYS.iter().position(|k| *k == cur_font).unwrap_or(2);
    ey = option_row(p, &gkey, ebox[0], ebox[2], ey, &FONTS, sel_idx, "font");
    let nk = format!("{ek}>{}", seg("div", &["dashboard-typography-note"], None, 1));
    ey += 10.0;
    let nst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "400", 0.0));
    for line in wrap_text(p, note, "Libre Franklin", 400, 12.0, ebox[2]) {
        line_run(p, ebox[0], ey, ebox[2], note_lh, &line, &nst, &format!("{nk}~t0"));
        ey += note_lh;
    }
    top + h
}

/// One `.dashboard-typography-options` row: five equal tracks, `gap:7px`, 48 px options whose label
/// is CENTRED (`.cbtn`'s default centring, `control/dashboard-typography.css:16-17`).
fn option_row(p: &mut Painter, group: &str, x: f64, w: f64, y: f64, opts: &[(f64, &str)], sel: usize, kind: &str) -> f64 {
    let tok = p.t.clone();
    let gk = format!("{group}>{}", seg("div", &["dashboard-typography-options"], None, 1));
    let ow = (w - 4.0 * 7.0) / 5.0;
    let lh = lh_explicit(13.0, 1.12);
    for (i, (_v, label)) in opts.iter().enumerate() {
        let on = i == sel;
        let extra = *label == "Extra large";
        let missing = kind == "font" && DOWNLOADABLE.get(i).copied().unwrap_or(false);
        let mut cls: Vec<&str> = vec!["cbtn", "dashboard-typography-option"];
        if on {
            cls.push("on");
        }
        if missing {
            cls.push("missing-font");
        }
        if extra {
            cls.push("dashboard-typography-option-extra");
        }
        let bkey = format!("{gk}>{}", seg("button", &cls, None, i));
        let st = if on {
            style("rgba(143, 196, 166, 0.13)", "", 1.0, "rgb(143, 196, 166)", 10.0, "rgb(143, 196, 166) 0px 0px 0px 1px inset", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0))
        } else {
            style(tok.fill_quiet.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0))
        };
        let bx = x + i as f64 * (ow + 7.0);
        p.boxy([bx, y, ow, 48.0], &st, &bkey);
        let caption = if missing { format!("{label} ↓") } else { (*label).to_string() };
        let tw = run_width(p, &caption, &st);
        let _ = tw;
        let top = y + (48.0 - lh) / 2.0;
        centred_line(p, bx + 1.0, ow - 2.0, top, lh, &caption, &st, &format!("{bkey}~t0"));
        p.hit([bx, y, ow, 48.0], &format!("typ:{kind}:{i}"));
    }
    y + 48.0
}

/// `actionGroup("Clock & footer", "Always-visible dashboard choices.", "displaygroup grid-3-provider")`
/// (`control-display-weather.js:15-20`): three `caction`s in three 380 px tracks, 64 px floor.
fn clock_footer(p: &mut Painter, host: &str, x: f64, w: f64, y: f64, s: &Settings) -> f64 {
    let tok = p.t.clone();
    let key = format!("{host}>{}", seg("div", &["actiongroup", "displaygroup", "grid-3-provider"], None, 0));
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let (pad, gap) = (12.0, 12.0);
    let gx = x + 1.0 + pad;
    let gw = w - 2.0 - 2.0 * pad;
    let head_h = 16.0;
    let btn_h = 71.0;
    let h = 2.0 + 2.0 * pad + head_h + 8.0 + btn_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let mut tf = font("Libre Franklin", 14.0, "750", 0.07 * 14.0);
    tf.text_transform = "uppercase".into();
    let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), tf);
    let tw = run_width(p, "CLOCK & FOOTER", &tst);
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    line_run(p, gx, y + 13.0, tw.max(1.0), head_h, "Clock & footer", &tst, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    line_run(p, gx + tw + 12.0, y + 13.0, gw - tw - 12.0, head_h, "Always-visible dashboard choices.", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
    let colw = (gw - 2.0 * gap) / 3.0;
    let bt_lh = lh_explicit(16.0, 1.15);
    let bd_lh = lh_explicit(13.0, 1.3);
    let labels = [
        (format!("Time: {}", if s.clock24 { "24-hour" } else { "12-hour" }), "Clock format"),
        (format!("Temperature: {}", if s.temp_unit == "celsius" { "°C" } else { "°F" }), "Weather units"),
        (format!("Clock seconds: {}", if s.show_seconds { "On" } else { "Off" }), "Show seconds in the large clock."),
    ];
    let gy = y + 13.0 + head_h + 8.0;
    for (i, (bt, bd)) in labels.iter().enumerate() {
        let bx = gx + i as f64 * (colw + gap);
        let bkey = format!("{gk}>{}", seg("button", &["cbtn", "actionbtn"], None, i));
        let st: PaintStyle = style(tok.fill_quiet.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0));
        p.boxy([bx, gy, colw, btn_h], &st, &bkey);
        let bk = format!("{bkey}>{}", seg("span", &["bt"], None, 0));
        line_run(p, bx + 13.0, gy + 13.0, colw - 26.0, bt_lh, bt, &st, &format!("{bk}~t0"));
        let bdk = format!("{bkey}>{}", seg("span", &["bd"], None, 1));
        // MEASURED: the `.bd` sits 29 px under the `.bt`'s line top in this group (the reference's
        // flex column leaves the 71 px button's spare space above the pair).
        line_run(p, bx + 13.0, gy + 13.0 + 29.0, colw - 26.0, bd_lh, bd, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{bdk}~t0"));
        p.hit([bx, gy, colw, btn_h], &format!("typ:clock:{i}"));
    }
    y + h
}
