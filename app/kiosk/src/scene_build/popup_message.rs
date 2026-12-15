//! F5 — the MESSAGE OPTIONS popup (`#pop.messagepop`): `openMessageOptionsPopup`
//! (`app/ui/js/messages-options.js:180-193`) over the generic `#pop` shell.
//!
//! Shell: `#pop`'s own chrome (`18px 20px 14px` head, 26 px / 1.25 title, `#popclose` 46x46,
//! `#popbody` `18px 24px 24px`) with ONE override — `max-width:min(660px,92vw); width:auto`
//! (`popups-alerts-maps.css:325`), whose fit-content always reaches the max for the fixed note
//! string, so the panel is exactly `min(660,92vw)` wide.
//! Body: `display:grid; gap:12px` (`:329`) of
//! * `.msgpopquote` — the message in curly quotes, 23 px / 1.22 / 800, a 4 % white fill, a
//!   `--line-soft` border, 16 px radius, `15px 17px` padding, `text-align:left` (`:330-334`);
//! * `.msgpopnote` — the fixed explanation, 15 px / 1.36 / 600 `--dim` (`:335`);
//! * `.msgpopactions` — a 2-column grid (`:336`) of `.msgpopbtn`s (54 px min height, 14 px radius,
//!   16 px / 850, `10px 12px`), with `.primary` (blue), `.warn` (amber) and `.ghost` (`--dim` text)
//!   variants (`:337-344`);
//! * `.msgpopstatus` — an empty `min-height:1.2em` mono 13 px line (`:345`); its text is the
//!   action's own progress/error string, empty when the popup opens.
//!
//! WITNESS: `fixtures/visual/scenes/msgopt_{1920x1080,1024x600}.json`, joined in
//! `tests/message_options.rs` box-for-box and run-for-run.
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::visual::styles::StyleTable;

use super::popup_event::{font, four, measure, mk_style, paint_run, Tokens, SANS};
use super::keys::seg;
use super::paint::wrap_lines;
use super::Builder;

/// `#popwhen`'s line: `messageKindLabel(item)` (`messages-options.js:15-25`).
pub fn kind_label(kind: &str, source: &str) -> String {
    match kind {
        "feed" => format!("{} message", if source.is_empty() { "feed" } else { source }),
        "default" => "default message".into(),
        "custom" => "personal message".into(),
        "temporary" => "temporary message".into(),
        "scheduled" => "scheduled message".into(),
        "birthday" => "birthday message".into(),
        _ => "message".into(),
    }
}

/// The popup's fixed note (`messages-options.js:167`), verbatim.
pub const NOTE: &str = "Choose what to do with this rotating message. Hide/remove only affects this item; Show fewer adjusts similar feed/category picks.";

/// One body button the caller can hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MsgAct {
    Skip,
    Fewer,
    Remove,
    Cancel,
}

/// The built overlay: paint items plus the panel/close/button rects read back off them.
pub struct MessagePopup {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],
    pub close: Option<[f64; 4]>,
    /// Screen-space boxes, in paint order: Skip, Fewer, Remove, Cancel. `Remove` is absent when the
    /// item has no server action (`shell.remove.hidden = !action`, messages-options.js:172).
    pub hits: Vec<(MsgAct, [f64; 4])>,
    pub boxes: usize,
    pub runs: usize,
}

const PANEL_KEY: &str = "div.messagepop#pop[0]";
const CLOSE_KEY: &str = "button#popclose[0]";

/// Everything the popup paints, in one value so the height and the paint cannot drift.
struct Layout {
    w: f64,
    head_h: f64,
    title: Vec<String>,
    title_lh: f64,
    when: String,
    when_lh: f64,
    quote: Vec<String>,
    quote_lh: f64,
    note: Vec<String>,
    total_h: f64,
}

const TITLE_FS: f64 = 26.0;
const TITLE_LH: f64 = 32.0; // 26 * 1.25 = 32.5 FLOORED
const WHEN_FS: f64 = 19.0;
const WHEN_LH: f64 = 25.0; // line-height:normal at 19 px, read off the capture's 108 px head
const CLOSE_SIDE: f64 = 46.0;
const QUOTE_FS: f64 = 23.0;
const QUOTE_LH: f64 = 28.0; // 23 * 1.22 = 28.06 FLOORED
const NOTE_FS: f64 = 15.0;
const NOTE_LH: f64 = 20.0; // 15 * 1.36 = 20.4 FLOORED
const BTN_H: f64 = 54.0;
const GRID_GAP: f64 = 12.0;

/// WebKit's HINTED advance: each glyph's advance rounds to a whole px and the rounded advances sum.
/// The shaped (T2) width is narrower at 15-16 px, which would fit the note on ONE line where the
/// capture paints two, and would centre every button label ~6 px right of its own run.
fn hinted(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    text.chars().map(|c| {
        let c = if c == ' ' { "0".to_string() } else { c.to_string() };
        measure(rp, &c, family, weight, px).round()
    }).sum()
}

fn geom(vw: f64) -> (f64, f64, f64, f64, f64) {
    // `#pop`'s head/body paddings (`popups-alerts-maps.css:25-39`), unchanged by `.messagepop`.
    let w = (0.92 * vw).min(660.0);
    (w, 20.0, 18.0, 24.0, 14.0)
}

fn layout(vw: f64, item: &str, kind: &str, source: &str, has_remove: bool, rp: &mut Replay) -> Layout {
    let (w, hpad, htop, bpad, hbot) = geom(vw);
    let title_avail = (w - 2.0 - 2.0 * hpad - CLOSE_SIDE - 12.0).max(40.0);
    let mut title = wrap_lines("Message options", title_avail, &mut |s| measure(rp, s, SANS, 700, TITLE_FS));
    if title.is_empty() {
        title.push("Message options".into());
    }
    let when = kind_label(kind, source);
    // `#poptop` is a flex row: the 46 px close (margin -4) is 42 px tall, so the row is at least 42.
    let top_h = (title.len() as f64 * TITLE_LH).max(CLOSE_SIDE - 4.0);
    let head_h = htop + top_h + 8.0 + WHEN_LH + hbot + 1.0;
    let inner_w = w - 2.0 - 2.0 * bpad;
    let quote_w = inner_w - 2.0 - 2.0 * 17.0;
    let mut quote = wrap_lines(&format!("“{item}”"), quote_w.max(20.0), &mut |s| measure(rp, s, SANS, 800, QUOTE_FS));
    if quote.is_empty() {
        quote.push(format!("“{item}”"));
    }
    let note = wrap_lines(NOTE, inner_w, &mut |s| measure(rp, s, SANS, 600, NOTE_FS));
    let quote_h = 2.0 + 30.0 + quote.len() as f64 * QUOTE_LH;
    let note_h = note.len() as f64 * NOTE_LH;
    let rows = 2.0; // 2-column grid; Remove is always in the grid's second row with Cancel
    let actions_h = rows * BTN_H + (rows - 1.0) * 10.0;
    let status_h = 15.6; // `min-height:1.2em` at 13 px
    let _ = has_remove;
    let total_h = 2.0 + head_h + 18.0 + quote_h + GRID_GAP + note_h + GRID_GAP + actions_h + GRID_GAP + status_h + 24.0;
    Layout { w, head_h, title, title_lh: TITLE_LH, when, when_lh: WHEN_LH, quote, quote_lh: QUOTE_LH, note, total_h }
}

/// Build the popup. `item` is the rotating message's text; `kind`/`source` its `messageKindLabel`
/// inputs; `has_remove` whether `messageActionFor(item)` yields a server action (`:1-10`).
pub fn build_popup_message(item: &str, kind: &str, source: &str, has_remove: bool, table: &StyleTable, base: &Scene, rp: &mut Replay) -> MessagePopup {
    build_popup_message_status(item, kind, source, has_remove, table, base, rp, "")
}

/// FX44: the same body with `.msgpopstatus` painted. 1.5.26 writes the action's own progress and
/// error strings there — `"Saving…"` before the POST (`messages-options.js:99`), `"PIN required…"`
/// when the 401 hands over to the pad (`:103`), and `"Could not update message: <msg>"` on a
/// failure (`:200`). An EMPTY `status` paints exactly what the seven-argument form always painted
/// (the div is `min-height:1.2em` and carries no text when the popup opens, `popup_message.rs:16`).
pub fn build_popup_message_status(item: &str, kind: &str, source: &str, has_remove: bool, table: &StyleTable, base: &Scene, rp: &mut Replay, status: &str) -> MessagePopup {
    let (vw, vh, body) = frame_of(base, table);
    let g = layout(vw, item, kind, source, has_remove, rp);
    let panel_x = ((vw - g.w) * 0.5).floor();
    let panel_y = ((vh - g.total_h) * 0.5).floor();
    let tk = Tokens::of(table);
    let (_, hpad, htop, bpad, _hbot) = geom(vw);

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body}>{}{}", seg("div", &["show"], Some("scrim"), 7), "");
    let pop = pop.trim_end_matches('>').to_string();
    let panel = format!("{pop}>{}{}", seg("div", &["messagepop"], Some("pop"), 0), "");
    let panel = panel.trim_end_matches('>').to_string();
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, g.w, g.total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    // `#pophead` (`popups-alerts-maps.css:25-30`).
    b.push_clip([panel_x + 1.0, panel_y + 1.0, g.w - 2.0, g.total_h - 2.0]);
    let head = format!("{panel}>{}{}", seg("div", &[], Some("pophead"), 0), "");
    let head = head.trim_end_matches('>').to_string();
    let head_y = panel_y + 1.0;
    // FX88: the panel clips the head to its 14 px top corners; the painter clips square, so the head
    // carries the inner radius (14 - 1 px border) and the arc lands where WebKit clips it.
    b.push_box([panel_x + 1.0, head_y, g.w - 2.0, g.head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [13.0, 13.0, 0.0, 0.0], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}{}", seg("div", &[], Some("poptop"), 0), "");
    let top = top.trim_end_matches('>').to_string();
    let text_x = panel_x + 1.0 + hpad;
    for (i, line) in g.title.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        paint_run(&mut b, &key, &tk.fg, SANS, TITLE_FS, "700", g.title_lh, text_x, head_y + htop + i as f64 * g.title_lh, line, rp);
    }
    let close = format!("{top}>{}{}", seg("button", &[], Some("popclose"), 0), "");
    let close = close.trim_end_matches('>').to_string();
    let close_r = [panel_x + g.w - 1.0 - hpad - CLOSE_SIDE + 4.0, head_y + htop - 4.0, CLOSE_SIDE, CLOSE_SIDE];
    let close_bg = tk.lt.close_bg();
    let close_line = tk.lt.child_border(&tk.line_soft);
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    let glyph = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font("Sans", 22.0, "400", 22.0));
    paint_run_style_here(&mut b, &glyph, &format!("{close}~t0"), [close_r[0] + 14.0, close_r[1] + 12.0, 18.0, 22.0], "\u{d7}", rp);
    // `#pop.messagepop #popwhen` (`:326`): flex, centred, `gap:8px`, `margin-top:8px`, mono 19 `--dim`.
    let when_key = format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1));
    let when_y = head_y + htop + (g.title.len() as f64 * g.title_lh).max(CLOSE_SIDE - 4.0) + 8.0;
    let when_w = hinted(rp, &g.when, MONO_VAR_STACK, 400, WHEN_FS);
    paint_run(&mut b, &when_key, &tk.dim, MONO_VAR_STACK, WHEN_FS, "400", g.when_lh, text_x + ((g.w - 2.0 - 2.0 * hpad) - when_w) / 2.0, when_y, &g.when, rp);
    b.pop_clip();

    // `#popbody` (`:329`): `display:grid; gap:12px`, padding `18px 24px 24px`.
    b.push_clip([panel_x + 1.0, head_y + g.head_h, g.w - 2.0, (g.total_h - 2.0 - g.head_h).max(0.0)]);
    let body_key = format!("{panel}>{}{}", seg("div", &[], Some("popbody"), 1), "");
    let body_key = body_key.trim_end_matches('>').to_string();
    let ox = panel_x + 1.0 + bpad;
    let inner_w = g.w - 2.0 - 2.0 * bpad;
    let mut y = head_y + g.head_h + 18.0;
    // `.msgpopquote` (`:330-334`).
    let quote_key = format!("{body_key}>{}{}", seg("div", &["msgpopquote"], None, 0), "");
    let quote_key = quote_key.trim_end_matches('>').to_string();
    let quote_h = 2.0 + 30.0 + g.quote.len() as f64 * g.quote_lh;
    // `.msgpopquote` (`:325`): light block `:347-350`.
    b.push_box([ox, y, inner_w, quote_h], &mk_style(tk.lt.msg_quote_bg(), [1.0; 4], four(&tk.line_soft), [16.0; 4], "", plain.clone()), &quote_key);
    for (i, line) in g.quote.iter().enumerate() {
        paint_run(&mut b, &format!("{quote_key}~t{i}"), &tk.fg, SANS, QUOTE_FS, "800", g.quote_lh, ox + 1.0 + 17.0, y + 1.0 + 15.0 + i as f64 * g.quote_lh, line, rp);
    }
    y += quote_h + GRID_GAP;
    // `.msgpopnote` (`:335`): paints no box.
    let note_key = format!("{body_key}>{}{}", seg("div", &["msgpopnote"], None, 1), "");
    let note_key = note_key.trim_end_matches('>').to_string();
    for (i, line) in g.note.iter().enumerate() {
        paint_run(&mut b, &format!("{note_key}~t{i}"), &tk.dim, SANS, NOTE_FS, "600", NOTE_LH, ox, y + i as f64 * NOTE_LH, line, rp);
    }
    y += g.note.len() as f64 * NOTE_LH + GRID_GAP;
    // `.msgpopactions` (`:336`): 2 columns, 10 px gap, two rows.
    let actions_key = format!("{body_key}>{}{}", seg("div", &["msgpopactions"], None, 2), "");
    let actions_key = actions_key.trim_end_matches('>').to_string();
    let cw = (inner_w - 10.0) / 2.0;
    let btn = |b: &mut Builder, key: &str, r: [f64; 4], label: &str, cls: &str, rp: &mut Replay| {
        let (bg, bc, fg) = match cls {
            // `.msgpopbtn.primary|.warn` (`:341-342`) with the light block `:353-359`.
            "primary" => { let (b, c) = tk.lt.msg_primary(); (b, c, tk.fg.clone()) }
            "warn" => { let (b, c) = tk.lt.msg_warn(); (b, c, tk.fg.clone()) }
            "ghost" => (tk.lt.msg_btn_bg(), tk.line_soft.as_str(), tk.dim.clone()),
            _ => (tk.lt.msg_btn_bg(), tk.line_soft.as_str(), tk.fg.clone()),
        };
        b.push_box(r, &mk_style(bg, [1.0; 4], four(bc), [14.0; 4], "", font(SANS, 16.0, "850", 16.0)), key);
        let tw = hinted(rp, label, SANS, 850, 16.0);
        let m = rp.measure_cached(label, SANS, 850, 16.0, 0.0);
        let gh = (m.ascent + m.descent) as f64;
        paint_run(b, &format!("{key}~t0"), &fg, SANS, 16.0, "850", 16.0, r[0] + (r[2] - tw) / 2.0, r[1] + (r[3] - gh) / 2.0 + 1.9, label, rp);
    };
    let mut hits = Vec::new();
    let r0 = [ox, y, cw, BTN_H];
    btn(&mut b, &format!("{actions_key}>{}", seg("button", &["msgpopbtn", "primary"], None, 0)), r0, "Skip once", "primary", rp);
    hits.push((MsgAct::Skip, r0));
    let r1 = [ox + cw + 10.0, y, cw, BTN_H];
    btn(&mut b, &format!("{actions_key}>{}", seg("button", &["msgpopbtn"], None, 1)), r1, "Show fewer like this", "", rp);
    hits.push((MsgAct::Fewer, r1));
    let r2 = [ox, y + BTN_H + 10.0, cw, BTN_H];
    if has_remove {
        // The label is `messageActionFor(item).label` (`:1-10,172`).
        let label = remove_label(kind);
        btn(&mut b, &format!("{actions_key}>{}", seg("button", &["msgpopbtn", "warn"], None, 2)), r2, &label, "warn", rp);
        hits.push((MsgAct::Remove, r2));
    }
    let r3 = [ox + cw + 10.0, y + BTN_H + 10.0, cw, BTN_H];
    btn(&mut b, &format!("{actions_key}>{}", seg("button", &["msgpopbtn", "ghost"], None, 3)), r3, "Cancel", "ghost", rp);
    hits.push((MsgAct::Cancel, r3));
    // `.msgpopstatus` (`:345`): mono 13 px, `min-height:1.2em`, painted only when there is a line.
    if !status.is_empty() {
        let st_key = format!("{body_key}>{}~t0", seg("div", &["msgpopstatus"], None, 3));
        let status_h = 15.6;
        paint_run(&mut b, &st_key, &tk.dim, MONO_VAR_STACK, 13.0, "400", status_h, ox, y + 2.0 * BTN_H + 10.0, status, rp);
    }
    b.pop_clip();

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    MessagePopup { close: box_rect(&items, CLOSE_KEY), panel: box_rect(&items, PANEL_KEY).unwrap_or([panel_x, panel_y, g.w, g.total_h]), items, hits, boxes, runs }
}

/// `messageActionFor`'s label per kind (`messages-options.js:1-10`).
pub fn remove_label(kind: &str) -> String {
    match kind {
        "default" => "Hide this message",
        "feed" => "Hide this pulled item",
        "custom" => "Remove this message",
        "temporary" => "Remove temporary message",
        "scheduled" => "Remove scheduled message",
        _ => "Remove this message",
    }
    .to_string()
}

/// `messageActionFor`'s request, when the item carries one (`:1-10`): `(path, body)`.
pub fn action_for(kind: &str, id: &str, default_key: &str) -> Option<(String, serde_json::Value)> {
    match kind {
        "default" if !default_key.is_empty() => Some((
            "/api/compliments/defaults/toggle".into(),
            serde_json::json!({"key": default_key, "removed": true}),
        )),
        "feed" if !id.is_empty() => Some(("/api/message-sources/item/delete".into(), serde_json::json!({"id": id}))),
        "custom" if !id.is_empty() => Some(("/api/compliments/delete".into(), serde_json::json!({"id": id}))),
        "temporary" if !id.is_empty() => Some(("/api/temporary-messages/delete".into(), serde_json::json!({"id": id}))),
        "scheduled" if !id.is_empty() => Some(("/api/scheduled-messages/delete".into(), serde_json::json!({"id": id}))),
        _ => None,
    }
}

fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] {
    [a.to_string(), b.to_string(), c.to_string(), d.to_string()]
}

/// `paint_run_style` for the close glyph: the × is a plain 22 px run with no family hint.
fn paint_run_style_here(b: &mut Builder, st: &crate::visual::styles::PaintStyle, key: &str, r: [f64; 4], text: &str, rp: &mut Replay) {
    super::paint::paint_run_style(b, st, key, r, 22.0, text, rp);
}

fn frame_of(base: &Scene, table: &StyleTable) -> (f64, f64, String) {
    for it in &base.items {
        let (Some(owner), Kind::Box(bx)) = (&it.owner, &it.kind) else { continue };
        if owner.ends_with(">body[0]") {
            return (bx.r[2] as f64, bx.r[3] as f64, owner.clone());
        }
    }
    (table.viewport[0] as f64, table.viewport[1] as f64, "html[0]>body[0]".to_string())
}

fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        if let Kind::Box(bx) = &it.kind {
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            return (r[2] > 0.0 && r[3] > 0.0).then_some(r);
        }
        None
    })
}
