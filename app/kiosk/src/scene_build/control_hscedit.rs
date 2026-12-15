//! F22n — the Household Schedules rule editor's paint (`hscEditRule`, `control-household-schedules.js:85-110`).
//!
//! `hscEditRule` calls `root.replaceChildren()` (`:86`), so the editor is the WHOLE
//! `#ctrlschedules` body: `div.hsc-editor{display:grid;gap:14px;padding:14px;border:1px solid
//! var(--line-soft);border-radius:14px;background:rgba(255,255,255,.03)}`
//! (`household-schedules.css:15`). Its children, in the JS's append order:
//! `h3` (16px, the page's `#ctrlschedules .hsc-editor>h3{font-size:16px}`), the `label.hsc-field`
//! Name row, the per-kind `section.hsc-editor-section` (12 px padding, radius 12, grid gap 10), the
//! `section.hsc-adjustment` and `div.hsc-editor-actions` (`repeat(3,minmax(0,1fr))`, gap 8).
//!
//! Every choice button is a `cbtn` (`min-height:46` in a `.hsc-choice-grid`, 40 in the month-day
//! grid); the selected one carries `.on` (`--ctrl-accent-bg`/`-border`, `consistency.css:9-19`).
use crate::data::hsc_edit::{choice_grid, month_day_grid, Draft, WEEKDAYS, WEEKDAYS_SHORT};
use crate::scene_build::control_set::OskField;

use super::control::{font, lh_explicit, lh_normal, style, ControlSpec, Painter};
use super::control_calparts as w;
use super::control_set_ui::{field_border, osk_value};
use super::keys::seg;

/// One editor frame: the draft (and its live value), plus the focused `oskInput` when one is open.
pub struct EditorView<'a> {
    pub title: String,
    pub draft: &'a Draft,
    /// `data.holidayLayers` — the installed calendars `hscHolidayLayers` offers (`:69-74`).
    pub layers: &'a [(String, String)],
    /// The live `oskInput` while a field has focus (its typed value + caret).
    pub osk: Option<&'a OskField>,
}

const GAP: f64 = 14.0;
const SEC_GAP: f64 = 10.0;
const PAD: f64 = 14.0;
const SEC_PAD: f64 = 12.0;
const BTN: f64 = 48.0;
/// The picker pad + the actions row (`#ctrlschedules .hsc-editor-actions .cbtn{min-height:48px}`).
const ACT: f64 = 48.0;

/// The whole editor, replacing the card body. Returns the body height.
pub(crate) fn editor(p: &mut Painter, v: &EditorView, parent: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["hsc-editor"], None, 0));
    let (x, cw) = (bx + PAD + 1.0, bw - 2.0 * (PAD + 1.0));
    let d = v.draft;
    let mut y = top + PAD + 1.0;
    // h3 `Edit <label>` — 16px, the section-title rule.
    let h3 = lh_normal(p.rp, "Libre Franklin", 700, 16.0, 0.0);
    let hk = w::key(&key, "h3", &[], 0);
    let hst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    p.run([x, y, cw, h3], &v.title, &hst, &format!("{hk}~t0"));
    y += h3 + GAP;
    // The Name field (`hscField("Name", label, "This name appears on the calendar.")`, `:88`).
    y += field(p, v, "label", "Name", &["label"], d.label(), "label", Some("This name appears on the calendar."), &key, 0, x, cw, y) + GAP;
    if !d.pickup {
        y += kind_section(p, v, &key, x, cw, y) + GAP;
    } else {
        y += pickup_section(p, v, &key, x, cw, y) + GAP;
    }
    y += adjustment(p, v, &key, x, cw, y) + GAP;
    y += actions(p, &key, x, cw, y);
    let h = y + PAD + 1.0 - top;
    let st = style("rgba(255, 255, 255, 0.03)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    p.boxy([bx, top, bw, h], &st, &key);
    h
}

/// `section.hsc-editor-section` / `section.hsc-adjustment`: a boxed 12 px group.
fn group(p: &mut Painter, key: &str, tag: &str, cls: &[&str], idx: usize, title: &str, x: f64, w: f64, y: f64, rows: impl FnOnce(&mut Painter, f64, f64, &mut f64, &str)) -> f64 {
    let tok = p.t.clone();
    let gk = format!("{key}>{}", seg(tag, cls, None, idx));
    let (cx, cw) = (x + SEC_PAD + 1.0, w - 2.0 * (SEC_PAD + 1.0));
    let h4 = lh_normal(p.rp, "Libre Franklin", 700, 16.0, 0.0);
    let mut cy = y + SEC_PAD + 1.0 + h4 + SEC_GAP;
    let start = cy;
    rows(p, cx, cw, &mut cy, &gk);
    let _ = start;
    let h = cy + SEC_PAD + 1.0 - y;
    let st = style("rgba(255, 255, 255, 0.025)", "", 1.0, tok.line_soft.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    p.boxy([x, y, w, h], &st, &gk);
    let tk = w::key(&gk, "h4", &[], 0);
    let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    p.run([cx, y + SEC_PAD + 1.0, cw, h4], title, &tst, &format!("{tk}~t0"));
    h
}

/// `hscChoice(root, options, …)`: a 3-track grid of `cbtn`s, the current value `.on` (`:55-60`).
fn choice(p: &mut Painter, parent: &str, idx: usize, options: &[(&str, &str)], current: &str, tag: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let gk = w::key(parent, "div", &["hsc-choice-grid"], idx);
    let (cw, step) = choice_grid(w);
    let (mut bx, mut by) = (x, y);
    let mut n = 0usize;
    for (value, label) in options {
        let on = *value == current;
        let bk = format!("{gk}>button.{}", if on { "cbtn.on" } else { "cbtn" });
        let bk = format!("{bk}[{n}]");
        let (bg, bc) = if on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line.as_str()) };
        let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
        p.boxy([bx, by, cw, BTN], &st, &bk);
        let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
        p.centred(bx + 8.0, cw - 16.0, by + (BTN - gh) / 2.0, label, &st, &format!("{bk}~t0"), gh);
        p.hit([bx, by, cw, BTN], &format!("{tag}{value}"));
        n += 1;
        if n.is_multiple_of(3) {
            bx = x;
            by += BTN + 7.0;
        } else {
            bx += step;
        }
    }
    let rows = n.div_ceil(3) as f64;
    // The grid's height: `rows*BTN + (rows-1)*7` (`gap:7`, `household-schedules.css:24`). NOTE the
    // loop's own `by` already carries the trailing `BTN + 7`, so the height is derived from `rows`.
    rows * (BTN + 7.0) - 7.0
}

/// `hscField(label, input, detail)` (`:61`): a 13px/800 label, the `input.oskfield`, a 12px detail.
#[allow(clippy::too_many_arguments)]
fn field(p: &mut Painter, v: &EditorView, name: &str, label: &str, _cls: &[&str], value: &str, placeholder: &str, detail: Option<&str>, parent: &str, idx: usize, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let fk = w::key(parent, "label", &["hsc-field"], idx);
    // MEASURED (`controlhscnew`): the 13px/800 label's line box is 16 px, not the face's 1.4 default.
    let lh = 16.0;
    let lk = w::key(&fk, "span", &["hsc-field-label"], 0);
    let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    p.run([x, y, w, lh], label, &lst, &format!("{lk}~t0"));
    let iy = y + lh + 5.0;
    let semi = format!("osk:hsc:{name}");
    let focused = v.osk.is_some_and(|o| o.tag == semi);
    let ik = w::key(&fk, "input", &["oskfield"], 0);
    let h = 46.0;
    // `#ctrl .oskfield{background:var(--panel);box-shadow:inset 0 1px 0 rgba(255,255,255,.035)}`
    // (`consistency.css:53,63`) — the capture's `.024` fill and its one-pixel inset highlight.
    let ist = style(tok.panel.as_str(), "", 1.0, field_border(&p.t, focused), 10.0, "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset", tok.fg.as_str(), font("Libre Franklin", 17.0, "700", 0.0));
    p.boxy([x, iy, w, h], &ist, &ik);
    let rect = [x, iy, w, h];
    match v.osk {
        Some(o) if o.tag == semi => osk_value(p, &ik, rect, "", &o.text, o.caret, 17.0, 700),
        _ => {
            let lh17 = lh_explicit(17.0, 1.2);
            let shown = if value.is_empty() { placeholder } else { value };
            if !shown.is_empty() {
                let top = iy + (h - lh17) / 2.0;
                let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", if value.is_empty() { tok.dimmer.as_str() } else { tok.fg.as_str() }, font("Libre Franklin", 17.0, "700", 0.0));
                p.run([x + 15.0, top, w - 30.0, lh17], shown, &st, &format!("{ik}~t0"));
            }
        }
    }
    p.hit(rect, &semi);
    let mut bottom = iy + h;
    if let Some(dt) = detail {
        let dl = lh_explicit(12.0, 1.3);
        let dk = w::key(&fk, "span", &["hsc-field-detail"], 1);
        let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0));
        let mut ly = bottom + 5.0;
        for line in w::lines_of(p, dt, 12.0, 400, w) {
            p.run([x, ly, w, dl], &line, &dst, &format!("{dk}~t0"));
            ly += dl;
        }
        bottom = ly;
    }
    bottom - y
}

/// The payday `typeBox` (`:89-97`): Schedule choices, then the kind's own controls.
fn kind_section(p: &mut Painter, v: &EditorView, key: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let d = v.draft;
    let kind = d.kind().to_string();
    group(p, key, "section", &["hsc-editor-section"], 0, "Schedule", x, w, y, |p, cx, cw, cy, gk| {
        let opts = [("every-weeks", "Every N weeks"), ("monthly-dates", "Monthly date(s)"), ("nth-weekday", "Nth weekday")];
        *cy += choice(p, gk, 0, &opts, &kind, "hsc:ekind:", cx, cw, *cy) + SEC_GAP;
        match kind.as_str() {
            "monthly-dates" => {
                let pk = w::key(gk, "div", &["hsc-day-picker"], 1);
                let lh = lh_normal(p.rp, "Libre Franklin", 800, 13.0, 0.0);
                let lk = w::key(&pk, "div", &["hsc-field-label"], 0);
                p.run([cx, *cy, cw, lh], "Monthly date(s)", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &format!("{lk}~t0"));
                *cy += lh + 7.0;
                let gk2 = w::key(&pk, "div", &["hsc-month-day-grid"], 1);
                let (cw2, step) = month_day_grid(cw);
                let days = d.days();
                let (mut bx, mut by) = (cx, *cy);
                for day in 1..=31i64 {
                    let on = days.contains(&day);
                    let classes = if on { "cbtn.on" } else { "cbtn" };
                    let bk = format!("{gk2}>{classes}[{}]", (day - 1) as usize);
                    let (bg, bc) = if on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line.as_str()) };
                    let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
                    p.boxy([bx, by, cw2, 40.0], &st, &bk);
                    let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
                    p.centred(bx, cw2, by + (40.0 - gh) / 2.0, &day.to_string(), &st, &format!("{bk}~t0"), gh);
                    p.hit([bx, by, cw2, 40.0], &format!("hsc:eday:{day}"));
                    if day % 7 == 0 {
                        bx = cx;
                        by += 40.0 + 5.0;
                    } else {
                        bx += step;
                    }
                }
                *cy = by + 40.0;
            }
            "nth-weekday" => {
                let lh = lh_normal(p.rp, "Libre Franklin", 800, 13.0, 0.0);
                let lk = w::key(gk, "div", &["hsc-field-label"], 1);
                p.run([cx, *cy, cw, lh], "Which weekday?", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &format!("{lk}~t0"));
                *cy += lh + SEC_GAP;
                let nth: Vec<(&str, &str)> = vec![("1", "First"), ("2", "Second"), ("3", "Third"), ("4", "Fourth"), ("-1", "Last")];
                let cur = d.nth().to_string();
                *cy += choice(p, gk, 1, &nth, if cur == "0" { "1" } else { &cur }, "hsc:enth:", cx, cw, *cy) + SEC_GAP;
                let wd: Vec<(&str, &str)> = WEEKDAYS.to_vec();
                *cy += choice(p, gk, 2, &wd, if d.weekday().is_empty() { "friday" } else { d.weekday() }, "hsc:ewd:", cx, cw, *cy);
            }
            _ => {
                // `Known payday` then `Every how many weeks`, `gap:10` between the two fields.
                // The section's two `label.hsc-field` siblings are `[0]`/`[1]` in the DOM (the
                // owner key's index is per-parent, `controlhscnew` capture).
                let s = d.start().to_string();
                *cy += field(p, v, "start", "Known payday", &[], &s, "YYYY-MM-DD", None, gk, 0, cx, cw, *cy) + SEC_GAP;
                let wk = weeks(d.every_weeks());
                *cy += field(p, v, "weeks", "Every how many weeks", &[], &wk, "weeks", None, gk, 1, cx, cw, *cy);
            }
        }
    })
}

/// `String(rule.everyWeeks || 2)` for the weeks field.
fn weeks(v: f64) -> String {
    if v == 0.0 { "2".into() } else { format!("{}", v as i64) }
}

/// The pickup `base` (`:98-100`): the day grid, then `Every how many weeks` + its detail.
fn pickup_section(p: &mut Painter, v: &EditorView, key: &str, x: f64, w: f64, y: f64) -> f64 {
    let d = v.draft;
    let wd = if d.weekday().is_empty() { "monday".to_string() } else { d.weekday().to_string() };
    let wk = weeks(d.every_weeks());
    group(p, key, "section", &["hsc-editor-section"], 0, "Recurring pickup", x, w, y, |p, cx, cw, cy, gk| {
        let opts: Vec<(&str, &str)> = WEEKDAYS_SHORT.to_vec();
        *cy += choice(p, gk, 0, &opts, &wd, "hsc:epwd:", cx, cw, *cy) + SEC_GAP;
        *cy += field(p, v, "pweeks", "Every how many weeks", &[], &wk, "weeks", Some("Use 1 for weekly, 2 for every other week."), gk, 0, cx, cw, *cy);
    })
}

/// `hscAdjustmentEditor` (`:80-88`): mode grid, the weekend toggle, the shift-days field and (unless
/// `none`) the holiday-layer picker; the whole box is re-drawn on every choice.
fn adjustment(p: &mut Painter, v: &EditorView, key: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let d = v.draft;
    let mode = d.adj_mode();
    // Both editor sections are `<section>` siblings, so the adjustment box is `section[1]`.
    group(p, key, "section", &["hsc-adjustment"], 1, "Automatic adjustment", x, w, y, |p, cx, cw, cy, gk| {
        let modes = crate::data::hsc_edit::adj_modes(d.pickup);
        let mut idx = 0;
        *cy += choice(p, gk, idx, &modes, &mode, "hsc:eadj:", cx, cw, *cy);
        idx += 1;
        let business = mode == "previous-business-day" || mode == "next-business-day";
        if business {
            *cy += SEC_GAP;
            let label = if d.adj_weekends() { "Weekends: adjust" } else { "Weekends: ignore" };
            let (on, bg, bc) = if d.adj_weekends() { (true, tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (false, tok.fill_quiet.as_str(), tok.line.as_str()) };
            let bk = w::key(gk, "button", &["cbtn"], idx);
            let bk = if on { format!("{bk}~on") } else { bk };
            let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
            p.boxy([cx, *cy, cw, ACT], &st, &bk);
            let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
            p.centred(cx + 12.0, cw - 24.0, *cy + (ACT - gh) / 2.0, label, &st, &format!("{bk}~t0"), gh);
            p.hit([cx, *cy, cw, ACT], "hsc:ewknd");
            *cy += ACT;
        }
        if mode == "shift-forward" || mode == "shift-backward" {
            *cy += SEC_GAP;
            let days = d.adj_days().to_string();
            *cy += field(p, v, "adjdays", "Shift by 1\u{2013}7 days", &[], &days, "days", Some("Use this only for the selected holiday calendars."), gk, 0, cx, cw, *cy);
        }
        if mode != "none" {
            *cy += SEC_GAP;
            *cy += holidays(p, v, gk, cx, cw, *cy);
        }
    })
}

/// `hscHolidayLayers` (`:69-74`): the label, then one choice button per installed holiday calendar,
/// or the "no installed holiday calendars" note when the document has none.
fn holidays(p: &mut Painter, v: &EditorView, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let hk = w::key(parent, "div", &["hsc-holidays"], 2);
    let lh = lh_normal(p.rp, "Libre Franklin", 800, 13.0, 0.0);
    let lk = w::key(&hk, "div", &["hsc-field-label"], 0);
    p.run([x, y, w, lh], "Holiday calendars to treat as non-business days", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &format!("{lk}~t0"));
    let y = y + lh + 7.0;
    if v.layers.is_empty() {
        let dl = lh_explicit(12.0, 1.3);
        let dk = w::key(&hk, "div", &["hsc-field-detail"], 1);
        let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0));
        let mut ly = y;
        for line in w::lines_of(p, "No installed holiday calendars are available. You can still adjust for weekends.", 12.0, 400, w) {
            p.run([x, ly, w, dl], &line, &st, &format!("{dk}~t0"));
            ly += dl;
        }
        return ly - y + lh + 7.0;
    }
    let sel = v.draft.adj_layers();
    let opts: Vec<(&str, &str)> = v.layers.iter().map(|(id, label)| (id.as_str(), label.as_str())).collect();
    let gk = w::key(&hk, "div", &["hsc-choice-grid"], 1);
    let (cw, step) = choice_grid(w);
    let (mut bx, mut by) = (x, y);
    for (i, (id, label)) in opts.iter().enumerate() {
        let on = sel.iter().any(|s| s == id);
        let classes = if on { "cbtn.on" } else { "cbtn" };
        let bk = format!("{gk}>button.{classes}[{i}]");
        let (bg, bc) = if on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line.as_str()) };
        let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
        p.boxy([bx, by, cw, BTN], &st, &bk);
        let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
        p.centred(bx + 8.0, cw - 16.0, by + (BTN - gh) / 2.0, label, &st, &format!("{bk}~t0"), gh);
        p.hit([bx, by, cw, BTN], &format!("hsc:ehol:{id}"));
        if (i + 1) % 3 == 0 {
            bx = x;
            by += BTN + 7.0;
        } else {
            bx += step;
        }
    }
    let rows = opts.len().div_ceil(3) as f64;
    lh + 7.0 + rows * (BTN + 7.0) - 7.0
}

/// `hscEditorActions` (`:101-108`): `Save schedule` (`.on`) + `Cancel` in the fixed 3-track grid.
fn actions(p: &mut Painter, key: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let rk = w::key(key, "div", &["hsc-editor-actions"], 0);
    let (cw, step) = choice_grid(w);
    for (i, (tag, label, on)) in [("hsc:esave", "Save schedule", true), ("hsc:ecancel", "Cancel", false)].iter().enumerate() {
        let bx = x + i as f64 * step;
        let classes = if *on { "cbtn.on" } else { "cbtn" };
        let bk = format!("{rk}>button.{classes}[{i}]");
        let (bg, bc) = if *on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line.as_str()) };
        let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0));
        p.boxy([bx, y, cw, ACT], &st, &bk);
        let gh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
        p.centred(bx + 12.0, cw - 24.0, y + (ACT - gh) / 2.0, label, &st, &format!("{bk}~t0"), gh);
        p.hit([bx, y, cw, ACT], tag);
    }
    ACT
}

/// The card body's entry: the editor replaces the list (`root.replaceChildren()`, `:86`).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, parent: &str, bx: f64, bw: f64, top: f64) -> Option<f64> {
    let v = spec.hsc_edit?;
    Some(editor(p, v, parent, bx, bw, top))
}
