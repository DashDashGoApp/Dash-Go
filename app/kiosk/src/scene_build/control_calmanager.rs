//! F22g — the Calendars page's MANAGE CALENDARS card (`#ctrlcals`), section 1.
//!
//! `renderCtrlCalsData` (`control-calendars.js:307-328`) paints exactly two children inside
//! `div.ctrlrow#ctrlcals`:
//! 1. `div.ctrlrow.compact.calmanager-top-actions` — `Quick visibility` + `Repair calendar index`
//!    (`:313-322`), a two-track grid;
//! 2. `section.calendar-manager-shell` — heading / summary / note / the local rows, then the private
//!    connections card, the writeback card and Calendar Trash (`:255-277`).
//!
//! **The brief's "visibility chips, Show all / Hide all" are NOT in this page body.** In 1.5.26 the
//! chips and those two buttons live in the `calendarconfirm` POPUP that the card's `Quick visibility`
//! button opens (`ctrlCalendarVisibilityPopupRows`, `:279-305`); `renderCtrlCalsData` paints no chip
//! list. This module paints the two buttons; the popup is reported as unbuilt in the chunk doc.
//!
//! MEASURED (capture `controlcals`): `#ctrlcals` is `display:flex;gap:12px` at the 1190 px rail
//! (`y=368`); the top-actions grid is **528.05** wide (`260.015625px 260.03125px`, its own
//! max-content) with 102 px buttons; the shell is `1190x1791` at `y=510` (`padding:14px`, radius 16,
//! `background:var(--card)`, 12 px grid); rows are `1160` wide with `padding:13px` and a 9 px
//! internal rhythm.
use crate::data::calendars_api::{Manage, Row};

use super::control::{fr_tracks, lh_normal, style, ControlSpec, Painter, CARD};
use super::control_calparts as w;
use super::control_disp_ui::state_card;
use super::control_overview::wrap_text;
use super::keys::seg;

/// The top-actions grid's own width at the 1190 px rail (MEASURED: the element's
/// `getBoundingClientRect().width` in the `controlcals` capture).
const TOP_W: f64 = 528.05;
/// `#ctrlcals .calmanager-actions` / top-actions grid gap (`consistency.css:265`).
const GAP: f64 = 8.0;

/// `div.ctrlrow#ctrlcals`' body: the top actions + the manager shell. Returns the body height.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, sec: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let ck = format!("{sec}>div.ctrlsecbody[0]>{}", seg("div", &["ctrlrow"], Some("ctrlcals"), 0));
    let Some(m) = spec.cal else {
        // `ctrlSetError(root,"Calendar Manager unavailable",error,[Try again])` (`:343-346`).
        let y = state_card(p, &ck, 0, "bad", "Calendar Manager unavailable", "The calendar index could not be read.", bx, bw, top);
        let r = [bx, y + 12.0, 220.0, 48.0];
        w::act(p, &ck, 1, "cal:reload", w::Kind::Plain, "Try again", "", r);
        return y + 12.0 + 48.0 - top;
    };
    let y = top + 14.0; // `.calmanager-top-actions{margin-top:14px}` (`consistency.css:271`)
    let ta_w = TOP_W.min(bw);
    let tracks = fr_tracks(ta_w - GAP, 2);
    let quick = ("Quick visibility", "Show or hide calendars quickly. This does not change read-only or two-way sync.");
    let repair = ("Repair calendar index", "Regenerate the manifest, remove stale registrations, and rebuild the event cache.");
    let h = w::act_h(p, quick.1, tracks[0]).max(w::act_h(p, repair.1, tracks[1]));
    let ta_key = format!("{ck}>{}", seg("div", &["ctrlrow", "compact", "calmanager-top-actions"], None, 0));
    let mut x = bx;
    for (i, (tag, (bt, bd))) in [("cal:quick", quick), ("cal:repair", repair)].iter().enumerate() {
        w::act(p, &ta_key, i, tag, w::Kind::Plain, bt, bd, [x, y, tracks[i], h]);
        x += tracks[i] + GAP;
    }
    y + h + 12.0 + 14.0 + shell(p, spec, m, &ck, bx, bw, y + h + 12.0 + 14.0) - top
}

/// `section.calendar-manager-shell` (`consistency.css:272`): measured, then painted behind its body.
fn shell(p: &mut Painter, spec: &ControlSpec, m: &Manage, ck: &str, bx: f64, bw: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{ck}>{}", seg("section", &["calendar-manager-shell"], None, 0));
    let (cx, cw) = (bx + 15.0, bw - 30.0);
    let was = p.dry;
    p.dry = true;
    let inner = shell_body(p, spec, m, &key, cx, cw, y + 15.0);
    p.dry = was;
    let st = style(CARD, "", 1.0, tok.line_soft.as_str(), 16.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 16.0, "400", 0.0));
    p.boxy([bx, y, bw, inner + 30.0], &st, &key);
    shell_body(p, spec, m, &key, cx, cw, y + 15.0);
    inner + 30.0
}

/// The shell's children in `renderCtrlCalendarManagerData`'s append order (`:255-277`).
fn shell_body(p: &mut Painter, spec: &ControlSpec, m: &Manage, key: &str, cx: f64, cw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let mut y = top;
    y += w::heading(p, &w::key(key, "div", &["calmanager-heading"], 0), "Manage calendars", cx, cw, y) + 12.0;
    let summary = Row::summary(&m.rows);
    y += w::para(p, &w::key(key, "p", &["calmanager-summary"], 0), &summary, 15.0, 19.0, 800, tok.fg.as_str(), cx, cw, y) + 12.0;
    y += w::para(
        p,
        &w::key(key, "p", &["calmanager-note"], 1),
        "Each calendar keeps its own shown/hidden setting, source, health, and access mode. Shown/hidden affects the dashboard only; view-only/two-way controls whether Dash-Go may send changes back.",
        14.0,
        19.0,
        400,
        tok.dim.as_str(),
        cx,
        cw,
        y,
    ) + 12.0;
    let lk = w::key(key, "div", &["calmanager-list"], 1);
    let local: Vec<&Row> = m.rows.iter().filter(|r| r.is_local()).collect();
    if local.is_empty() {
        y = state_card(p, &lk, 0, "empty", "No local calendars", "Add a read-only calendar link, connect a personal calendar, or open an app that creates a local calendar feed.", cx, cw, y);
    } else {
        for (i, r) in local.iter().enumerate() {
            if i > 0 {
                y += 10.0;
            }
            y += row(p, &lk, i, r, cx, cw, y);
        }
    }
    y += 12.0 + super::control_calprivate::private_card(p, spec, m, key, cx, cw, y + 12.0) + 12.0;
    y += super::control_calprivate::writeback_card(p, m, key, cx, cw, y) + 12.0;
    if m.trash.is_empty() {
        y - 12.0 - top
    } else {
        y + super::control_calprivate::trash_card(p, m, key, cx, cw, y) - top
    }
}

/// One `article.calmanager-row` + its head/badges/detail/actions (`control-calendars.js:183-249`).
fn row(p: &mut Painter, list: &str, idx: usize, r: &Row, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let kind = if r.kind.is_empty() { "unknown" } else { r.kind.as_str() };
    let key = format!("{list}>{}", seg("article", &["calmanager-row", &format!("calmanager-{kind}")], None, idx));
    let iw = w - 28.0;
    let head = 18.0;
    let labels = [r.status_label().to_string(), r.source_label(), r.access_label().to_string(), r.health_label().to_string()];
    let classes: [&str; 4] = [
        if r.enabled && r.output_enabled { "shown" } else { "hidden" },
        "source",
        if r.private_writable { "twoway" } else { "readonly" },
        if r.health_label() == "Healthy" { "healthy" } else { "attention" },
    ];
    let bw_total: f64 = labels.iter().map(|l| w::badge_w(l)).sum::<f64>() + 6.0 * 3.0;
    let badge_rows = if bw_total > iw { (bw_total / iw).ceil() as usize + 1 } else { 1 };
    let badge_h = 20.0 * badge_rows as f64 + 6.0 * (badge_rows - 1) as f64;
    let detail = r.detail();
    let dl = wrap_text(p, &detail, "Libre Franklin", 400, 13.0, iw * w::ADV).len().max(1) as f64 * 17.0;
    let acts = row_actions(r);
    let tracks = w::tracks(iw, acts.len(), GAP);
    let rows = acts.len().div_ceil(tracks.len());
    let mut row_h = vec![64.0f64; rows];
    for (i, a) in acts.iter().enumerate() {
        let ci = i % tracks.len();
        row_h[i / tracks.len()] = row_h[i / tracks.len()].max(w::act_h(p, a.2, tracks[ci]));
    }
    let ah: f64 = row_h.iter().sum::<f64>() + GAP * (rows - 1) as f64;
    let h = 28.0 + head + 9.0 + badge_h + 9.0 + dl + 9.0 + ah;
    w::row_box(p, &key, x, y, w, h);
    let (cx, cw) = (x + 14.0, iw);
    let hk = w::key(&key, "div", &["calmanager-head"], 0);
    let name = if r.name.is_empty() { "Calendar" } else { r.name.as_str() };
    let color = w::chip_color(if r.color.is_empty() { name } else { &r.color });
    w::title(p, &hk, name, &color, cx, y + 14.0);
    let bk = w::key(&key, "div", &["calmanager-badges"], 1);
    let (mut bx, mut by) = (cx, y + 14.0 + head + 9.0);
    for (i, (l, c)) in labels.iter().zip(classes.iter()).enumerate() {
        w::badge(p, &bk, i, l, c, bx, by);
        bx += w::badge_w(l) + 6.0;
    }
    by += badge_h + 9.0;
    w::para(p, &w::key(&key, "div", &["calmanager-detail"], 2), &detail, 13.0, 17.0, 400, tok.dim.as_str(), cx, cw, by);
    by += dl + 9.0;
    let ak = w::key(&key, "div", &["calmanager-actions"], 3);
    let mut ay = by;
    for (ri, rh) in row_h.iter().enumerate() {
        for (ci, tw) in tracks.iter().enumerate() {
            let i = ri * tracks.len() + ci;
            let Some(a) = acts.get(i) else { continue };
            let ax = cx + tracks[..ci].iter().sum::<f64>() + GAP * ci as f64;
            w::act(p, &ak, i, &a.0, a.3, a.1, a.2, [ax, ay, *tw, *rh]);
        }
        ay += rh + GAP;
    }
    h
}

/// `ctrlCalendarManagerRow`'s action list (`:198-247`) → `(tag, .bt, .bd, kind)`.
fn row_actions(r: &Row) -> Vec<(String, &'static str, &'static str, w::Kind)> {
    let toggle = w::toggle_tag(&r.url);
    let mut out: Vec<(String, &'static str, &'static str, w::Kind)> = Vec::new();
    if r.kind == "app" {
        if !r.output_enabled {
            out.push((format!("cal:appout:{}:1", r.owner), "Enable calendar output", "Rebuild this app\u{2019}s local calendar from existing data.", w::Kind::Primary));
        } else {
            out.push((format!("cal:appout:{}:0", r.owner), "Stop calendar output", "Keep app data; remove the generated feed until you enable it again.", w::Kind::Danger));
            out.push((toggle.clone(), if r.enabled { "Hide calendar" } else { "Show calendar" },
                if r.enabled { "Keep output but hide its events on the dashboard." } else { "Show generated events on the dashboard." }, w::Kind::Plain));
        }
    } else if r.kind == "writeback" {
        out.push((toggle.clone(), if r.enabled { "Hide calendar" } else { "Show calendar" },
            if r.enabled { "Hide this mirror without altering the remote calendar." } else { "Show this private calendar mirror on the dashboard." }, w::Kind::Plain));
    } else if r.kind == "local" || r.kind == "symlink" {
        out.push((toggle.clone(), if r.enabled { "Hide calendar" } else { "Show calendar" },
            if r.enabled { "Hide this source without deleting it." } else { "Show this local source on the dashboard." }, w::Kind::Plain));
        let is_link = r.kind == "symlink";
        out.push((format!("cal:delete:{}", r.url),
            if is_link { "Remove calendar link" } else { "Delete local calendar" },
            if is_link { "Only the Dash-Go symlink is removed. Its external target stays untouched and can be restored for 30 days." } else { "Move this .ics file to Calendar Trash. Restore is available for 30 days." },
            w::Kind::Danger));
    } else {
        out.push((toggle, if r.enabled { "Hide calendar" } else { "Show calendar" }, "Unknown source types are visibility-only.", w::Kind::Plain));
    }
    out
}

/// `#ctrlcals .calmanager-actions .cbtn:not(.actionbtn)` / the trash row's plain `cbtn` label
/// (`consistency.css:117,262`): 15px/800, `min-height:48`.
pub(crate) fn plain_button(p: &mut Painter, parent: &str, idx: usize, tag: &str, label: &str, r: super::Rect) {
    let tok = p.t.clone();
    let k = format!("{parent}>{}", seg("button", &["cbtn"], None, idx));
    // `#ctrl button.cbtn` carries no border width and `--ctrl-fill` is the panel gradient, so the
    // reference emits NO box for a plain `cbtn` — only its text node (17px/400, the button's own
    // font). MEASURED: the ink starts 19 px into the 102 px `min-width` box and 14 px down.
    let _ = lh_normal;
    let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
    let gh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
    let tw = {
        let m = p.rp.measure_cached(label, "Libre Franklin", 400, 17.0, 0.0);
        m.caret.last().copied().unwrap_or(0.0) as f64
    };
    p.run([r[0] + 19.0, r[1] + 14.0, tw.max(1.0), gh], label, &st, &format!("{k}~t0"));
    p.hit(r, tag);
}
