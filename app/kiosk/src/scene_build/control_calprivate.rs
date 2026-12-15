//! F22g — the Calendars page's Calendar Manager GROUPS: the private-connection card
//! (`ctrlPrivateCalendarSettings`, `control-private-calendars.js:4-42`), the writeback card
//! (`ctrlCalendarWritebackSettings`, `control-calendar-writeback.js:6-23`) and Calendar Trash
//! (`ctrlCalendarTrashRow`, `control-calendars.js:250-276`).
//!
//! All three are `section.calendar-manager-group` cards (`consistency.css:273`: `border:1px`,
//! `padding:14px`, radius 14, `background:var(--panel)`, 12 px grid) INSIDE the manager shell, and
//! the trash card overrides the grid gap to 10 (`consistency.css:298`).
use crate::data::calendars_api::{Manage, PrivateRow, Writeback};

use super::control::{font, style, ControlSpec, Painter};
use super::control_calparts as w;
use super::control_disp_ui::state_card;
use super::control_overview::wrap_text;
use super::keys::seg;

const GAP: f64 = 8.0;

/// `section.calendar-manager-group.calprivate-settings`: measured, framed, then painted.
pub(crate) fn private_card(p: &mut Painter, spec: &ControlSpec, m: &Manage, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let key = format!("{parent}>{}", seg("section", &["calendar-manager-group", "calprivate-settings"], None, 0));
    let (cx, cw) = (x + 15.0, w - 30.0);
    // FX43: the manager rows' source identities are the same for the measuring pass and the paint
    // pass — normalise them ONCE here instead of re-normalising both sides of every `same_source`.
    let rows = crate::data::calsource::row_identities(m.rows.iter().map(|r| (r.url.as_str(), r.enabled)));
    let was = p.dry;
    p.dry = true;
    let inner = private_body(p, spec, m, &rows, &key, cx, cw, y + 15.0);
    p.dry = was;
    w::group_card(p, &key, x, y, w, inner + 30.0);
    private_body(p, spec, m, &rows, &key, cx, cw, y + 15.0);
    inner + 30.0
}

fn private_body(p: &mut Painter, _spec: &ControlSpec, m: &Manage, rows: &[(String, bool)], key: &str, cx: f64, cw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let st = &m.private;
    let mut y = top;
    y += w::heading(p, &w::key(key, "div", &["calmanager-heading"], 0), "Private calendar connections", cx, cw, y) + 12.0;
    y += w::para(p, &w::key(key, "p", &["calmanager-note"], 0), "Discover checks connected Google, iCloud, and CalDAV accounts for calendars. Nothing discovered here syncs or changes until you add it.", 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, y) + 12.0;
    let ak = w::key(key, "div", &["calmanager-actions"], 1);
    if st.available {
        let (bt, bd) = if st.discovering {
            ("Discovering calendars\u{2026}", "Reading connected accounts without changing active calendars.")
        } else {
            ("Discover available calendars", "Refresh the review-only inventory. Existing selections stay unchanged.")
        };
        let h = w::act_h(p, bd, cw);
        w::act(p, &ak, 0, "cal:pdiscover", w::Kind::Primary, bt, bd, [cx, y, cw, h]);
        y += h + 12.0;
    } else {
        y += w::para(p, &w::key(&ak, "span", &["calmanager-note"], 0), "Set up a private Google, iCloud, or CalDAV connection first.", 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, y) + 12.0;
    }
    for (i, n) in st.notices.iter().enumerate() {
        y += w::para(p, &w::key(key, "p", &["calmanager-note"], 1 + i), n, 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, y) + 12.0;
    }
    if st.legacy_broad_mirror && !st.selected.is_empty() {
        y += w::para(
            p,
            &w::key(key, "p", &["calmanager-note"], 1 + st.notices.len()),
            "A legacy all-calendars mirror is still preserved. It may overlap these exact selected calendars; review it here and hide it only after you confirm the selected sources look correct.",
            14.0,
            19.0,
            400,
            tok.dim.as_str(),
            cx,
            cw,
            y,
        ) + 12.0;
    }
    if !st.selected.is_empty() {
        y += w::heading(p, &w::key(key, "div", &["calmanager-heading"], 2), "Selected calendars", cx, cw, y) + 12.0;
        let lk = w::key(key, "div", &["calmanager-list"], 3);
        for (i, r) in st.selected.iter().enumerate() {
            if i > 0 {
                y += 10.0;
            }
            // FX16: the server's `url` is lowercased while the private row's `source` is not. FX43:
            // the rows are already normalised, so this is an identity compare, not 28 of them.
            let on = crate::data::calsource::enabled_for(rows, &r.source).unwrap_or(true);
            y += private_row(p, &m.writeback, r, &lk, i, true, on, cx, cw, y);
        }
        y += 12.0;
    }
    let candidates: Vec<&PrivateRow> = st.candidates.iter().filter(|c| !c.selected).collect();
    if !candidates.is_empty() {
        y += w::heading(p, &w::key(key, "div", &["calmanager-heading"], 4), "Available to add", cx, cw, y) + 12.0;
        let lk = w::key(key, "div", &["calmanager-list"], 5);
        for (i, r) in candidates.iter().enumerate() {
            if i > 0 {
                y += 10.0;
            }
            y += private_row(p, &m.writeback, r, &lk, i, false, true, cx, cw, y);
        }
    } else if st.selected.is_empty() && !st.discovering {
        y += state_card(p, key, 2, "empty", "No discovered private calendars", "Use Discover available calendars to review connected account collections. Discovery never enables sync by itself.", cx, cw, y);
    }
    y - top
}

/// `article.calmanager-row.calmanager-private` (`control-private-calendars.js:72-139`): the head +
/// `calmanager-state` pill, the four badges, the presentation detail and the action grid.
#[allow(clippy::too_many_arguments)]
fn private_row(p: &mut Painter, wb: &Writeback, r: &PrivateRow, list: &str, idx: usize, selected: bool, enabled: bool, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{list}>{}", seg("article", &["calmanager-row", "calmanager-private"], None, idx));
    let (kind, label, detail) = if selected {
        let reg = wb.registered(&r.source);
        r.presentation(wb.enabled, reg.is_some(), reg.unwrap_or(false))
    } else {
        ("available", "Available", format!("{} \u{00b7} Not syncing yet", r.provider_label()))
    };
    let iw = w - 28.0;
    let head = 21.0;
    let acts = private_actions(r, wb, selected, kind, enabled);
    let tracks = w::tracks(iw, acts.len().max(1), GAP);
    let rows = acts.len().div_ceil(tracks.len()).max(1);
    let mut row_h = vec![64.0f64; rows];
    for (i, a) in acts.iter().enumerate() {
        let ci = i % tracks.len();
        row_h[i / tracks.len()] = row_h[i / tracks.len()].max(w::act_h(p, a.2, tracks[ci]));
    }
    let ah: f64 = row_h.iter().sum::<f64>() + GAP * (rows - 1) as f64;
    let detail_l = wrap_text(p, &detail, "Libre Franklin", 400, 13.0, iw * w::ADV).len().max(1) as f64;
    // A candidate row paints NO badges row (`ctrlPrivateCalendarCandidateRow`, `:72-85`).
    let badge_h = if selected { 20.0 + 9.0 } else { 0.0 };
    let h = 28.0 + head + 9.0 + badge_h + detail_l * 17.0 + 9.0 + ah;
    w::row_box(p, &key, x, y, w, h);
    let (cx, cw) = (x + 14.0, iw);
    let hk = w::key(&key, "div", &["calmanager-head"], 0);
    let name = if r.name.is_empty() { "Private calendar" } else { r.name.as_str() };
    let color = w::chip_color(if r.color.is_empty() { name } else { &r.color });
    w::title(p, &hk, name, &color, cx, y + 14.0);
    // `span.calmanager-state.<kind>` (`consistency.css:282`), 11px mono pill, right-aligned.
    let sk = w::key(&hk, "span", &["calmanager-state", r_kind(kind)], 0);
    let pill_w = label.chars().count() as f64 * (7.0 + 0.0) + 18.0;
    let (bg, bc) = match kind {
        "healthy" | "on" => (tok.accent_bg.as_str(), tok.accent_border.as_str()),
        "attention" | "conflict" => (tok.danger_bg.as_str(), tok.danger_border.as_str()),
        _ => (tok.fill_quiet.as_str(), tok.line_soft.as_str()),
    };
    let mut pst = style(bg, "", 1.0, bc, 999.0, "", tok.dim.as_str(), font("DM Mono", 11.0, "800", 0.0));
    pst.font.text_transform = "uppercase".into();
    p.boxy([cx + cw - pill_w, y + 14.0, pill_w, head], &pst, &sk);
    let pgh = w::glyph_h(p, "DM Mono", 800, 11.0);
    p.run([cx + cw - pill_w + 9.0, y + 14.0 + 3.0, pill_w - 18.0, pgh], label, &pst, &format!("{sk}~t0"));
    let mut by = y + 14.0 + head + 9.0;
    if selected {
        let bk = w::key(&key, "div", &["calmanager-badges"], 1);
        let health = if r.health_attention() { "Needs attention" } else { "Healthy" };
        let labels = [
            if enabled { "Shown" } else { "Hidden" },
            &r.provider_label(),
            if r.writable { "Two-way" } else { "View-only" },
            health,
        ];
        let classes = [
            if enabled { "shown" } else { "hidden" },
            "source",
            if r.writable { "twoway" } else { "readonly" },
            if r.health_attention() { "attention" } else { "healthy" },
        ];
        let mut bx = cx;
        for (i, (l, c)) in labels.iter().zip(classes.iter()).enumerate() {
            w::badge(p, &bk, i, l, c, bx, by);
            bx += w::badge_w(l) + 6.0;
        }
        by += 20.0 + 9.0;
    }
    w::para(p, &w::key(&key, "div", &["calmanager-detail"], if selected { 2 } else { 1 }), &detail, 13.0, 17.0, 400, tok.dim.as_str(), cx, cw, by);
    by += detail_l * 17.0 + 9.0;
    // `ctrlPrivateCalendarAuthHelp`'s note row (`:76`) sits between the detail and the actions.
    if !r.auth_help().is_empty() {
        by += w::para(p, &w::key(&key, "p", &["calmanager-note"], 0), r.auth_help(), 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, by) + 9.0;
    }
    let ak = w::key(&key, "div", &["calmanager-actions"], if selected { 3 } else { 2 });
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

/// The `.calmanager-state` class the JS writes (`control-private-calendars.js:74,81`).
fn r_kind(kind: &str) -> &str {
    match kind {
        "conflict" => "conflict",
        "attention" => "attention",
        "readonly" => "readonly",
        "healthy" => "healthy",
        _ => "available",
    }
}

/// `ctrlPrivateCalendarSelectedRow` / `CandidateRow`'s action ladder (`:88-136`).
fn private_actions(r: &PrivateRow, wb: &Writeback, selected: bool, kind: &str, enabled: bool) -> Vec<(String, &'static str, &'static str, w::Kind)> {
    let mut out: Vec<(String, &'static str, &'static str, w::Kind)> = Vec::new();
    if !selected {
        out.push((format!("cal:pact:{}:0", r.source), "Add view-only", "Show this calendar on Dash-Go. Dash-Go cannot change the provider calendar.", w::Kind::Plain));
        out.push((format!("cal:pact:{}:1", r.source), "Add with two-way sync", "Create one exact signed-in calendar source. Supported Dash-Go changes can sync through this provider.", w::Kind::Primary));
        return out;
    }
    if kind == "conflict" {
        out.push((format!("cal:presolve:{}:remote", r.source), "Resolve conflict", "Review which version should win for every unresolved conflict in this one calendar. A Dashboard Control PIN is required.", w::Kind::Plain));
    } else if r.sync == "attention-undiscovered" {
        out.push((format!("cal:prepair:{}", r.source), "Repair connection", "Run one deliberate discovery and sync for this exact selected calendar. It does not change calendar selections or remote events.", w::Kind::Primary));
    } else if !r.writable {
        out.push((format!("cal:pedit:{}:1", r.source), "Switch to two-way sync", "Dash-Go will first verify this exact provider calendar, then allow supported calendar changes to sync back. Your sign-in and selected calendar stay the same.", w::Kind::Danger));
    } else if wb.registered(&r.source).is_none() {
        out.push((format!("cal:pedit:{}:1", r.source), "Repair two-way sync", "Rebuild this exact calendar\u{2019}s writeback registration and verify a targeted provider sync before edits are available.", w::Kind::Danger));
    } else if !wb.enabled {
        out.push(("cal:wb:enabled".into(), "Turn on Dashboard edits", "This calendar is set to two-way sync. Turn on the master Dashboard edit setting now.", w::Kind::Primary));
    } else {
        out.push((format!("cal:pedit:{}:0", r.source), "Switch to view-only", "Stop queued Dash-Go writes now, save an owner-only local snapshot, and keep this provider calendar visible. Future provider changes still appear here.", w::Kind::Danger));
    }
    if kind != "conflict" && r.sync != "attention-undiscovered" {
        out.push((format!("cal:ptoggle:{}", r.source), if enabled { "Hide calendar" } else { "Show calendar" }, "Hide this private calendar mirror without stopping sync or changing provider access.", w::Kind::Plain));
        out.push((format!("cal:psync:{}", r.source), "Sync now", "Synchronize only this selected private calendar.", w::Kind::Plain));
    }
    out.push((format!("cal:pdeact:{}", r.source), "Stop syncing", "Stop future sync for this Dash-Go source. The remote calendar is not changed and the local mirror is preserved.", w::Kind::Danger));
    out
}

/// `section.calendar-manager-group.calwriteback-settings` (`control-calendar-writeback.js:6-23`).
pub(crate) fn writeback_card(p: &mut Painter, m: &Manage, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["calendar-manager-group", "calwriteback-settings"], None, 1));
    let wb = &m.writeback;
    let (cx, cw) = (x + 15.0, w - 30.0);
    let note = if wb.calendars.is_empty() {
        "Discover and select a private Google, iCloud, or CalDAV calendar first. Calendar links and generated feeds are always view-only."
    } else {
        "The master switch applies only to exact calendars set to two-way sync. Use each selected calendar row above to switch an individual calendar between view-only and two-way sync."
    };
    let n = wrap_text(p, note, "Libre Franklin", 400, 14.0, cw * w::ADV).len().max(1) as f64;
    let mut h = 15.0 + 19.0 + 12.0 + 19.0 * n + 12.0;
    if !wb.last_detail.is_empty() {
        h += 19.0 * wrap_text(p, &wb.last_detail, "Libre Franklin", 400, 14.0, cw * w::ADV).len().max(1) as f64 + 12.0;
    }
    let acts = writeback_actions(wb);
    let tracks = w::tracks(cw, acts.len().max(1), GAP);
    let ah = acts.iter().enumerate().map(|(i, a)| w::act_h(p, a.2, tracks[i])).fold(64.0f64, f64::max);
    if !acts.is_empty() {
        h += ah;
    }
    h += 15.0;
    w::group_card(p, &key, x, y, w, h);
    let mut top = y + 15.0;
    top += w::heading(p, &w::key(&key, "div", &["calmanager-heading"], 0), "Dashboard calendar edits", cx, cw, top) + 12.0;
    top += w::para(p, &w::key(&key, "p", &["calmanager-note"], 0), note, 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, top) + 12.0;
    if !wb.last_detail.is_empty() {
        top += w::para(p, &w::key(&key, "p", &["calmanager-note"], 1), &wb.last_detail, 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, top) + 12.0;
    }
    if !acts.is_empty() {
        let ak = w::key(&key, "div", &["calmanager-actions"], 1);
        let mut ax = cx;
        for (i, a) in acts.iter().enumerate() {
            w::act(p, &ak, i, &a.0, a.3, a.1, a.2, [ax, top, tracks[i], ah]);
            ax += tracks[i] + GAP;
        }
    }
    h
}

/// The master switch + PIN policy pair (`control-calendar-writeback.js:14-19`).
fn writeback_actions(wb: &Writeback) -> Vec<(String, &'static str, &'static str, w::Kind)> {
    if wb.calendars.is_empty() {
        return Vec::new();
    }
    vec![
        (
            "cal:wb:enabled".to_string(),
            if wb.enabled { "Disable Dashboard edits" } else { "Enable Dashboard edits" },
            if wb.enabled { "Keep private calendars visible but prevent add, edit, skip, and delete actions." } else { "Allow add, edit, and skip for the selected calendars that are individually enabled." },
            if wb.enabled { w::Kind::Plain } else { w::Kind::Primary },
        ),
        (
            "cal:wb:pin".to_string(),
            if wb.require_pin { "PIN required for edits" } else { "PIN not required for edits" },
            if wb.require_pin { "Calendar changes require Dashboard Control PIN authorization." } else { "Create, edit, and skip are available without a PIN; delete always remains PIN-gated." },
            w::Kind::Plain,
        ),
    ]
}

/// `section.calendar-manager-group.caltrash` (`control-calendars.js:269-276`): a 10 px grid with one
/// dashed `article.caltrash-row` per deleted calendar.
pub(crate) fn trash_card(p: &mut Painter, m: &Manage, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["calendar-manager-group", "caltrash"], None, 2));
    let (cx, cw) = (x + 15.0, w - 30.0);
    let days = if m.retention_days == 0 { 30 } else { m.retention_days };
    let note = format!("Calendar Trash retains local files and links for {days} days. Active calendars are never auto-deleted.");
    let n = wrap_text(p, &note, "Libre Franklin", 400, 14.0, cw * w::ADV).len().max(1) as f64;
    let row_h = 72.0;
    let h = 30.0 + 19.0 + 10.0 + 19.0 * n + 10.0 + row_h * m.trash.len() as f64 + 10.0 * (m.trash.len() - 1) as f64;
    let st = style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, &key);
    let mut top = y + 15.0;
    top += w::heading(p, &w::key(&key, "div", &["calmanager-heading"], 0), "Recently deleted calendars", cx, cw, top) + 10.0;
    top += w::para(p, &w::key(&key, "p", &["calmanager-note"], 0), &note, 14.0, 19.0, 400, tok.dim.as_str(), cx, cw, top) + 10.0;
    for (i, t) in m.trash.iter().enumerate() {
        let rk = format!("{key}>{}", seg("article", &["caltrash-row"], None, i));
        let mut rst = style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "700", 0.0));
        rst.border_style = [(); 4].map(|_| "dashed".into());
        p.boxy([cx, top, cw, row_h], &rst, &rk);
        let copy_k = w::key(&rk, "div", &["caltrash-copy"], 0);
        let sk = w::key(&copy_k, "strong", &[], 0);
        let kst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "700", 0.0));
        let gh = w::glyph_h(p, "Libre Franklin", 700, 15.0);
        let nm = if t.name.is_empty() { "Deleted calendar" } else { t.name.as_str() };
        p.run([cx + 13.0, top + 12.0 + 5.5, cw - 130.0, gh], nm, &kst, &format!("{sk}~t0"));
        let sub = t.sub();
        let subk = w::key(&copy_k, "span", &[], 0);
        let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "400", 0.0));
        p.run([cx + 13.0, top + 12.0 + 5.5 + 18.0 + 4.0, cw - 130.0, 15.0], &sub, &sst, &format!("{subk}~t0"));
        super::control_calmanager::plain_button(p, &rk, 0, &format!("cal:restore:{}", t.id), "Restore", [cx + cw - 13.0 - 102.0, top + 12.0, 102.0, 48.0]);
        top += row_h + 10.0;
    }
    h
}
