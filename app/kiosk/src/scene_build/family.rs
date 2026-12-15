//! F15 — the Family Message Board BODY (`app/ui/family-board.js` + `family-board.css` at tag
//! v1.5.26), painted inside the F8 shell's `div.fb-body#familyboard-body`.
//!
//! Cascade + geometry, each cited:
//! * `.fb-tabs{display:flex;gap:8px;padding:0 18px 12px}` — a 48 px pill row (`min-height:48px`,
//!   radius 14) above the view; here it is the body's first row (the shell owns head/close).
//! * `.fb-body{padding:0 18px 18px}` — the shell's port already carries the inset.
//! * `.fb-view,.fb-form{display:grid;gap:12px}`; `.fb-card,.fb-note-row{background:var(--card);
//!   border:1px solid var(--line);border-radius:16px;padding:14px}`.
//! * `.fb-note-row{grid-template-columns:minmax(0,1fr) auto;gap:12px;align-items:center}`;
//!   `.fb-note-main{display:grid;gap:5px}` with `strong{font-size:17px;line-height:1.35}` and
//!   `small{font-size:14px}`; `.fb-badges{gap:6px}`, `.fb-badge{min-height:22px;font-size:12px}`.
//! * `.fb-action{min-height:48px;border-radius:14px;padding:0 14px;font:800 15px/1.2}`;
//!   `.fb-action.primary{border-color:var(--accent);color:var(--accent)}`,
//!   `.fb-action.danger{border-color:var(--today);color:var(--today)}`.
//! * `.fb-empty{border:1px dashed var(--line);border-radius:16px;padding:20px;text-align:center}`.
//! * `.fb-add{width:100%;border-color:var(--accent);color:var(--accent)}`.
//!
//! Text bars: boxes <= 1 px, glyphs <= 1.5 px, gated by `tests/family_capture.rs` against the
//! `family` WebKit unit; the form/inbox/confirm shapes live in `family_form.rs`.
use std::sync::Arc;
use serde_json::Value;

use crate::data::family_api::{self as api, Board};
use crate::render::scene::Item;
use crate::render::Replay;
use crate::time::tz::Zone;

use crate::kiosk::apps::family::{FamilyApp, View};
use super::app_theme::Colors;
use super::chorewheel_kit::{font, style, run};
use super::family_narrow::{wrap_at, wrap_or_empty};
use super::hit::Hit;
use super::{Builder, Rect};


pub const TAB_H: f64 = 48.0;
pub const GAP: f64 = 12.0;
pub const PAD: f64 = 14.0;
pub const ACTION_H: f64 = 48.0;
pub const BADGE_H: f64 = 22.0;

/// Everything one body build hands back.
pub struct FamilyBody {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
    pub hits: Vec<Hit>,
    /// The form's text input box (`content` space) — the OSK host focuses it.
    pub fields: Vec<Rect>,
    /// Text runs for the capture gate: `(owner, pen x, line-box top)`.
    pub runs: Vec<(String, f64, f64)>,
    /// F25-4b: the palette this body painted from (`family-board.css` is all `var(--)`).
    pub colors: Colors,
}

/// A card/row stack cursor. `vw` is the VIEWPORT width, carried so a row can resolve its own
/// breakpoint (`family-board.css` media queries key on the viewport, never on the body width).
pub struct Cursor { pub x: f64, pub y: f64, pub w: f64, pub vw: f64 }

impl Cursor {
    pub(crate) fn row(&mut self, h: f64) -> Rect { let r = [self.x, self.y, self.w, h]; self.y += h + GAP; r }
}

/// The whole body. `body_key` is the shell's `div.fb-body#familyboard-body` owner path.
pub fn build(body_key: &str, body: Rect, app: &FamilyApp, z: &Zone, now_ms: i64, rp: &mut Replay) -> FamilyBody {
    build_themed(body_key, body, app, z, now_ms, "basic", rp)
}

/// [`build`] painting the ACTIVE theme (`family-board.css` is all `var(--)`).
pub fn build_themed(body_key: &str, body: Rect, app: &FamilyApp, z: &Zone, now_ms: i64, theme: &str, rp: &mut Replay) -> FamilyBody {
    build_themed_at(body_key, body, app, z, now_ms, theme, 1920.0, rp)
}

/// [`build_themed`] at a real viewport width — the `@media(max-width:760px)` branch of
/// `app/ui/family-board.css:16,26` needs it (`family_narrow`).
#[allow(clippy::too_many_arguments)]
pub fn build_themed_at(body_key: &str, body: Rect, app: &FamilyApp, z: &Zone, now_ms: i64, theme: &str, vw: f64, rp: &mut Replay) -> FamilyBody {
    let mut b = Builder::new(1920.0, 1080.0);
    // The shell clips the port; a body build inherits that clip through the caller's overlay. Use
    // the viewport clamp only (the port's own clip is applied by `popscroll::painted`).
    let mut out = FamilyBody { items: Vec::new(), content_h: 0.0, hits: Vec::new(), fields: Vec::new(), runs: Vec::new(), colors: Colors::of(theme) };
    let cl = out.colors.clone();
    let C = cl.strs();
    // `.fb-panel`'s grid is head / tabs / body: the HEAD also carries `#familyboard-status`
    // (15 px on a 20.25 -> 20 px line, `margin:5px 0 0`), so 1.5.26's BODY starts 25 px below this
    // port's top. The merged shell paints no status row, so the body paints the head's line itself,
    // ABOVE its port: the head is `padding:18px 18px 12px` + the 36 px title line + 5 px margin, i.e.
    // the run's line box top is `port_y - 7` and its glyph top `port_y - 6` — the capture's
    // `#familyboard-status` glyph sits at y=191 with the port at 197 (and 70/76 at 1024).
    let mut cur = Cursor { x: body[0], y: body[1] + STATUS_OFFSET, w: body[2], vw };
    let status = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 15.0, "400"));
    run(&mut b, rp, &mut out.runs, &format!("{body_key}>{}~t0", seg("p", &[], Some("familyboard-status"), 0)), &status,
        [body[0], body[1] - STATUS_HEAD_LIFT, body[2], 20.0], 20.0, &app.status, false);
    tabs(&mut b, &mut out, &mut cur, app, body_key, rp);
    let bottom = body[1] + body[3];
    if let Some(form) = app.form.as_ref() {
        super::family_form::form_view(&mut b, &mut out, &mut cur, app, form, bottom, body_key, rp);
    } else {
        match app.view {
            View::Board => active_view(&mut b, &mut out, &mut cur, app, bottom, body_key, z, now_ms, rp),
            View::Archive => archive_view(&mut b, &mut out, &mut cur, app, bottom, body_key, z, now_ms, rp),
            View::Settings => settings_view(&mut b, &mut out, &mut cur, app, bottom, body_key, rp),
            View::Inboxes => super::family_inbox::inbox_view(&mut b, &mut out, &mut cur, app, bottom, body_key, rp),
        }
    }
    if let Some((_, msg)) = app.confirm.as_ref() {
        super::family_inbox::confirm_view(&mut b, &mut out, body, app, msg, body_key, rp);
    }
    out.content_h = (cur.y - body[1] - GAP).max(0.0);
    out.items = b.into_items();
    out
}

/// The tabs start 25 px below the body port: 1.5.26's head carries the status line, the merged shell
/// does not, so the body paints it in that gap.
pub const STATUS_OFFSET: f64 = 25.0;
/// The status line's line-box top sits 7 px ABOVE the body port (`#familyboard-status` glyph top =
/// port_y - 6; `family-board.css:11` head padding 18 + h2 36 + margin 5).
pub const STATUS_HEAD_LIFT: f64 = 7.0;

/// `.fb-tab` pills: 48 px tall, `padding:0 14px`, 8 px gaps, selected = accent border + colour.
fn tabs(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let mut x = cur.x;
    for (i, v) in View::all().into_iter().enumerate() {
        let w = button_w(v.label(), rp);
        let r = [x, cur.y, w, TAB_H];
        let on = app.view == v && app.form.is_none();
        let color = if on { C.accent } else { C.fg };
        let border = if on { C.accent } else { C.line };
        let st = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
        let k = format!("{key}>{}>{}", seg("nav", &["fb-tabs"], Some("familyboard-tabs"), 0), seg("button", &["fb-tab"], None, i));
        b.push_box(r, &st, &k);
        run(b, rp, &mut out.runs, &format!("{k}~t0"), &st, r, TAB_H, v.label(), true);
        out.hits.push(Hit::new(r, format!("tab:{}", v.id())));
        x += w + 8.0;
    }
    cur.y += TAB_H + 12.0;
}

/// `.fb-tab,.fb-action,.fb-choice-button{min-height:48px;padding:0 14px;border:1px solid}` width.
pub fn button_w(label: &str, rp: &mut Replay) -> f64 {
    let m = rp.measure_cached(label, "Libre Franklin", 800, 15.0, 0.0);
    // WebKit's button inline width rounds the text run UP to the next whole px before the
    // 14+14 padding and 1+1 border are added (`min-width:48px` still floors it).
    ((m.width as f64).ceil() + 28.0 + 2.0).max(48.0)
}

/// One `.fb-action` button (48 px tall) at its natural width.
#[allow(clippy::too_many_arguments)]
pub fn action(b: &mut Builder, out: &mut FamilyBody, at: [f64; 2], label: &str, tag: &str, kind: &str, key: &str, ix: usize, rp: &mut Replay) -> f64 {
    action_sized(b, out, at, button_w(label, rp), label, tag, kind, key, ix, rp)
}

/// One `.fb-action` button at an explicit width — `.fb-row-actions .fb-action{flex:1}` below
/// 760 px makes the stretch, not the label, decide the width (`family-board.css:16`).
#[allow(clippy::too_many_arguments)]
pub fn action_sized(b: &mut Builder, out: &mut FamilyBody, at: [f64; 2], w: f64, label: &str, tag: &str, kind: &str, key: &str, ix: usize, rp: &mut Replay) -> f64 {
    let cl = out.colors.clone();
    let C = cl.strs();
    let r = [at[0], at[1], w, ACTION_H];
    let (border, color) = match kind {
        "primary" => (C.accent, C.accent),
        "danger" => (C.today, C.today),
        _ => (C.line, C.fg),
    };
    let st = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
    let classes: &[&str] = if kind.is_empty() { &["fb-action"] } else { match kind { "primary" => &["fb-action", "primary"], _ => &["fb-action", "danger"] } };
    let bkey = format!("{key}>{}", seg("button", classes, None, ix));
    b.push_box(r, &st, &bkey);
    run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, ACTION_H, label, true);
    out.hits.push(Hit::new(r, tag.to_string()));
    w
}

/// `.fb-note` line box: 14 px on 1.4 leading.
pub const NOTE_LH: f64 = 20.0;

pub(crate) fn note_line(b: &mut Builder, out: &mut FamilyBody, r: Rect, text: &str, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    run(b, rp, &mut out.runs, &format!("{key}>p~t0"), &st, r, NOTE_LH, text, false);
}

/// `renderActive` (`:141-149`): the add button, then up to 50 ordered notes, then the "Show all"
/// note when the household has more.
fn active_view(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, _bottom: f64, key: &str, z: &Zone, now_ms: i64, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let add = [cur.x, cur.y, cur.w, ACTION_H];
    let st = style(C.card, 1.0, C.accent, 14.0, C.accent, font("Libre Franklin", 15.0, "800"));
    let akey = format!("{key}>{}", seg("button", &["fb-action", "primary", "fb-add"], None, 0));
    b.push_box(add, &st, &akey);
    run(b, rp, &mut out.runs, &format!("{akey}~t0"), &st, add, ACTION_H, "Add household message", true);
    out.hits.push(Hit::new(add, "add".into()));
    cur.y += ACTION_H + GAP;

    let all = app.board.active();
    let notes: Vec<_> = if app.show_all { all.clone() } else { all.iter().take(50).cloned().collect() };
    if notes.is_empty() {
        let h = 20.0 + 2.0 * 20.0 + 2.0 * 20.0; // padding 20 + one 20 px line + room for the border
        let r = cur.row(h);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["fb-empty"], None, 0)));
        note_line(b, out, [r[0], r[1] + 20.0, r[2], NOTE_LH], "No active household messages. Add a short message everyone should see.", key, rp);
        return;
    }
    for (i, note) in notes.iter().enumerate() {
        note_row(b, out, cur, app, note, false, key, z, now_ms, i, rp);
    }
    if all.len() > 50 && !app.show_all {
        let r = cur.row(NOTE_LH);
        note_line(b, out, r, &format!("Showing 50 of {} active notes.", all.len()), key, rp);
        let more = [cur.x, cur.y, button_w("Show all active notes", rp), ACTION_H];
        out.hits.push(Hit::new(more, "more".into()));
        action(b, out, [more[0], more[1]], "Show all active notes", "more", "", key, 0, rp);
        cur.y += ACTION_H + GAP;
    }
}

fn archive_view(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, _bottom: f64, key: &str, z: &Zone, now_ms: i64, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let notes = app.board.archived();
    if notes.is_empty() {
        let r = cur.row(60.0);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["fb-empty"], None, 0)));
        note_line(b, out, [r[0], r[1] + 20.0, r[2], NOTE_LH], "No archived household messages. Archived or expired messages remain here for 90 days.", key, rp);
        return;
    }
    for (i, note) in notes.iter().enumerate() {
        note_row(b, out, cur, app, note, true, key, z, now_ms, i, rp);
    }
}

/// `noteRow` (`:126-140`): badges, `<strong>` text, `<small>` expiry/archive line, row actions.
#[allow(clippy::too_many_arguments)]
fn note_row(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, note: &Value, archived: bool, key: &str, z: &Zone, now_ms: i64, idx: usize, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let id = note.get("id").map(crate::kiosk::apps::family::js_text).unwrap_or_default();
    let urgent = note.get("priority").and_then(|v| v.as_str()) == Some("urgent");
    let pinned = note.get("pinned").map(crate::kiosk::apps::family::js_truthy).unwrap_or(false);
    let ack = note.get("householdAcknowledgedAt").map(crate::kiosk::apps::family::js_truthy).unwrap_or(false);
    let text = note.get("text").map(crate::kiosk::apps::family::js_text).unwrap_or_default();
    let small = if archived { api::archive_label(note, z, now_ms) } else { api::expiration_label(note, z, now_ms) };

    // Actions first: their widths decide the row's second column.
    let mut acts: Vec<(&str, &str)> = Vec::new();
    if archived {
        acts.push(("Restore", "restore"));
        acts.push(("Delete permanently", "delperm"));
    } else {
        if urgent && !ack { acts.push(("Acknowledge alert", "ack")); }
        acts.push(("Edit", "edit"));
        acts.push(("Archive", "archive"));
        acts.push(("Delete", "delete"));
    }
    let widths: Vec<f64> = acts.iter().map(|(l, _)| button_w(l, rp)).collect();
    let act_w: f64 = widths.iter().sum::<f64>() + 8.0 * (acts.len().saturating_sub(1)) as f64;

    // `.fb-note-row{grid-template-columns:minmax(0,1fr) auto;gap:12px;padding:14px;border:1px}`;
    // below 760 px the row is ONE column with `.fb-row-actions` (justify-content:flex-start,
    // `flex:1` buttons) on its own grid row (`family-board.css:16`).
    // The text column's width depends only on the row and action widths, so lay out once at zero
    // height to learn it, then wrap the message and the expiry line at it (`.fb-note-main
    // strong{overflow-wrap:anywhere}` — WebKit wraps both and the row grows to fit).
    let probe = super::family_narrow::note_row(cur.vw, cur.w, 0.0, &widths);
    let main_w = probe.main_w;
    let text_lines = wrap_or_empty(&text, main_w, 17.0, 400, rp);
    let small_lines = wrap_or_empty(&small, main_w, 14.0, 400, rp);
    // strong: `font-size:17px;line-height:1.35` -> 22.95 px per line (the captured first line box
    // is 22); small: `14px` -> 17 px per line.
    const STRONG_LH: f64 = 22.0;
    const STRONG_ADV: f64 = 22.95;
    let text_h = STRONG_LH + (text_lines.len() - 1) as f64 * STRONG_ADV;
    let small_h = SMALL_LH + (small_lines.len() - 1) as f64 * SMALL_LH;
    let mut inner = 0.0;
    if urgent || pinned {
        inner += BADGE_H + 5.0;
    }
    inner += text_h + 5.0 + small_h;
    let lay = super::family_narrow::note_row(cur.vw, cur.w, inner, &widths);
    let h = lay.h;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let mut badge_ix = 0usize;
    let rkey = format!("{key}>{}", seg("article", &["fb-note-row"], None, idx));
    b.push_box(r, &st, &rkey);

    let mut y = r[1] + 1.0 + PAD;
    if urgent || pinned {
        let mut x = r[0] + 1.0 + PAD;
        if urgent {
            x += badge(b, out, [x, y], "Urgent", true, &rkey, badge_ix, rp);
            badge_ix += 1;
        }
        if pinned {
            badge(b, out, [x, y], "Pinned", false, &rkey, badge_ix, rp);
        }
        y += BADGE_H + 5.0;
    }
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 17.0, "400"));
    for (i, line) in text_lines.iter().enumerate() {
        run(b, rp, &mut out.runs, &format!("{rkey}>strong[{idx}]~t{i}"), &strong,
            [r[0] + 1.0 + PAD, y + i as f64 * STRONG_ADV, main_w, STRONG_LH], STRONG_LH, line, false);
    }
    let small_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    let small_y = y + text_h + 5.0;
    for (i, line) in small_lines.iter().enumerate() {
        run(b, rp, &mut out.runs, &format!("{rkey}>small[{idx}]~t{i}"), &small_st,
            [r[0] + 1.0 + PAD, small_y + i as f64 * SMALL_LH, main_w, SMALL_LH], SMALL_LH, line, false);
    }

    // Actions: the `auto` column above 760, the stretched second row below it.
    let (ax, aw) = if lay.stacked {
        (r[0] + 1.0 + PAD, lay.act_w_each)
    } else {
        (r[0] + r[2] - 1.0 - PAD - act_w, 0.0)
    };
    let mut x = ax;
    for (i, (label, what)) in acts.iter().enumerate() {
        let kind = if *what == "delete" || *what == "delperm" { "danger" } else { "" };
        let w = if lay.stacked { aw } else { widths[i] };
        action_sized(b, out, [x, r[1] + lay.act_dy], w, label, &format!("note:{what}:{id}"), kind, &rkey, i, rp);
        x += w + 8.0;
    }
    let _ = app;
}

fn badge(b: &mut Builder, out: &mut FamilyBody, at: [f64; 2], label: &str, urgent: bool, key: &str, ix: usize, rp: &mut Replay) -> f64 {
    let cl = out.colors.clone();
    let C = cl.strs();
    let m = rp.measure_cached(label, "Libre Franklin", 800, 12.0, 0.0);
    let w = (m.width as f64 + 16.0 + 2.0).max(22.0);
    let r = [at[0], at[1], w, BADGE_H];
    let (border, color) = if urgent { (C.today, C.today) } else { (C.line, C.dim) };
    let st = style("rgba(0, 0, 0, 0)", 1.0, border, 999.0, color, font("Libre Franklin", 12.0, "800"));
    let classes: &[&str] = if urgent { &["fb-badge", "urgent"] } else { &["fb-badge"] };
    let bkey = format!("{key}>{}", seg("span", classes, None, ix));
    b.push_box(r, &st, &bkey);
    run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, BADGE_H, label, true);
    w + 6.0
}

/// `renderSettings` (`:151-154`): one card with the copy and the toggle pill.
fn settings_view(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, _bottom: f64, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let enabled = app.board.alerts_enabled();
    let r = cur.row(2.0 * PAD + 22.0 + 12.0 + 3.0 * NOTE_LH + 12.0 + ACTION_H);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card", "fb-settings"], None, 0));
    b.push_box(r, &st, &ckey);
    let title = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    run(b, rp, &mut out.runs, &format!("{ckey}>div~t0"), &title, [r[0] + PAD, r[1] + PAD, r[2] - 2.0 * PAD, 22.0], 22.0, "Dashboard urgent alerts", false);
    let copy = "Pinned urgent notes show their message. Other urgent notes show a compact alert button. Normal notes stay inside Family Message Board.";
    let mut y = r[1] + PAD + 22.0 + 12.0;
    for line in wrap(copy, r[2] - 2.0 * PAD, rp) {
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &line, &ckey, rp);
        y += NOTE_LH;
    }
    let label = if enabled { "Urgent Family Board alerts: On" } else { "Urgent Family Board alerts: Off" };
    action(b, out, [r[0] + PAD, r[1] + r[3] - PAD - ACTION_H], label, "settings:toggle", "primary", &ckey, 0, rp);
}

/// Greedy word wrap at `w` for the 14 px copy line (the capture's own line boxes).
pub fn wrap(text: &str, w: f64, rp: &mut Replay) -> Vec<String> {
    wrap_at(text, w, 14.0, 400, rp)
}

use super::keys::seg;

/// The board's own `accept` summary for a status probe (tests read it).
pub fn summary_line(board: &Board) -> String {
    let n = board.active().len();
    format!("{n} active household message{}", if n == 1 { "" } else { "s" })
}

/// The `.fb-note` line height (exposed for the form builder).
pub const SMALL_LH: f64 = 17.0;
