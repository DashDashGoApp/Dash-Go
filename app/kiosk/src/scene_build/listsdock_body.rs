//! T5-dock — the EXPANDED dashboard Lists dock body (`#listsdock-body`), ported from 1.5.26
//! `app/ui/css/dashboard/lists-dock.css:80-125` + `lists-dock.js:342-380`
//! (`dashboardListsDockRender`'s expanded branch).
//!
//! Split out of `listsdock.rs` (size guard). The compact row paints the head only; a tap on the
//! ticker or on `View items` sets `#app.lists-dock-expanded`, the dock row grows to
//! `--listsdock-expanded-h` (`clamp(142px,28vh,238px)`, `:5,14-15`) and `#listsdock-body` paints:
//!
//! ```css
//! .listsdock-body{overflow-y:auto;padding:0 16px 12px;}
//! .listsdock-tabs{display:flex;gap:8px;align-items:center;padding:0 0 10px;}
//! .listsdock-tab{min-height:42px;border:1px solid var(--line);border-radius:999px;
//!   background:var(--panel);color:var(--dim);padding:0 14px;font:800 14px/1 var(--sans);}
//! .listsdock-tab.on{border-color:var(--accent);background:var(--card);color:var(--fg);}
//! .listsdock-toolbar{display:grid;grid-template-columns:minmax(0,1fr) auto;gap:10px;margin:0 0 10px;}
//! .listsdock-task-list{display:grid;gap:7px;}
//! .listsdock-task{display:grid;grid-template-columns:44px minmax(0,1fr);align-items:center;
//!   min-height:46px;border:1px solid var(--line-soft);border-radius:14px;
//!   background:var(--panel);overflow:hidden;}
//! .listsdock-check{width:44px;min-height:44px;border:0;border-right:1px solid var(--line-soft);
//!   color:var(--accent);font:900 20px/1 var(--sans);}
//! .listsdock-task-title{display:grid;gap:2px;min-height:44px;padding:7px 13px;font:700 16px/1.2;}
//! .listsdock-task-person{color:var(--accent);font:800 12px/1.2;}
//! ```
//!
//! The `#listsdock` grid is `grid-template-rows:auto minmax(0,1fr)` (`:17-18`): the head keeps its
//! `min-height:64px` and the body takes the rest, so at 1080 (row 238) the body is 173 tall and
//! scrolls — the fourth row is partly visible, exactly as the capture paints it.
//!
//! Faithful data rule: `dashboardListsDockSetSlot` only accepts a slot that exists and
//! `dashboardListsDockReconcileActiveSlot` re-picks one whenever the chosen list empties — both are
//! [`crate::data::todo_dock_ui`] (`active_slot`), so the tabs and the rows always agree.
use serde_json::Value;

use crate::data::todo_dock_ui::{active_slot, summary_slots};
use crate::render::Replay;
use crate::visual::styles::FontStyle;

use super::keys::seg;
use crate::visual::theme_ink::DockInk;

use super::listsdock::{self, font, style, bordered, SANS_STACK};
use super::listsdock_bp;
use super::paint::paint_run_style;
use super::{Builder, Rect};

/// `DASH_LIST_DOCK_MAX_ITEMS` (`lists-dock.js:23`): the body paints at most 4 open rows.
pub const MAX_ITEMS: usize = 4;
/// `.listsdock-tab{min-height:42px}` / `.listsdock-task{min-height:46px}`.
const TAB_H: f64 = 42.0;
const TABS_PAD_B: f64 = 10.0;
/// `.listsdock-tab{padding:0 14px}` (`:92-101`) — NOT changed by either media block.
const ACTION_PAD: f64 = 14.0;
const ROW_MIN_H: f64 = 46.0;
const CHECK_W: f64 = 44.0;
const CHECK_H: f64 = 44.0;
const TITLE_PAD_Y: f64 = 7.0;
const TITLE_PAD_X: f64 = 13.0;
const TITLE_LH: f64 = 19.0;   // floor(16*1.2)
const TITLE_GAP: f64 = 2.0;
const PERSON_LH: f64 = 14.0;  // floor(12*1.2)
const ROW_GAP: f64 = 7.0;
const TOOLBAR_GAP: f64 = 10.0;
const TOOLBAR_MB: f64 = 10.0;
const TAB_FS: f64 = 14.0;

/// One painted task row + the task it stands for (the tap seam reads `list`/`id`).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub article: Rect,
    pub check: Rect,
    pub label: Rect,
    pub person: Option<Rect>,
    pub id: String,
    pub title: String,
    pub assignee: String,
}

/// The expanded body's resolved geometry at one viewport.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BodyGeom {
    /// `#listsdock-body`'s border box — the scroll port the painter clips to.
    pub body: Rect,
    /// `(button box, text line box)` per tab, in slot order.
    pub tabs: Vec<[Rect; 2]>,
    /// The toolbar's two actions: `Add <list> Item`, `Open full list`.
    pub add: [Rect; 2],
    pub open: [Rect; 2],
    pub rows: Vec<Row>,
    /// `.listsdock-empty` (box, line box) and its text — `None` when rows paint.
    pub empty: Option<([Rect; 2], String)>,
    /// The selected slot: `(index, slot key, listId, list title)`.
    pub active: (usize, String, String, String),
    /// Every slot key + its tab label, in painted order.
    pub slots: Vec<(String, String, String)>,
    /// `.listsdock-action{font:800 15px/1}` — 14 px at <=900 (`lists-dock.css:151`).
    pub action_fs: f64,
}

/// The label `dashboardListsDockItemLabel` builds (`lists-dock.js:64`): `Add <listTitle> Item`.
/// 1.5.26 resolves `listTitle` from `DASH_LIST_DOCK.status.lists` (a `/api/todo/status` document the
/// native dock does not fetch); the dock summary carries the SAME display name on the same list, so
/// the slot's own `title` is the equivalent seam. Fallback `Lists` matches the JS.
pub fn item_label(list_title: &str) -> String {
    let t = if list_title.is_empty() { "Lists" } else { list_title };
    format!("Add {t} Item")
}

/// The empty-state strings (`lists-dock.js:353,373`).
pub fn empty_text(has_active: bool, list_title: &str) -> String {
    if has_active {
        format!("No open {} items.", list_title.to_lowercase())
    } else {
        "No selected list is available.".to_string()
    }
}

fn text_style(_color: &str, size: f64, weight: &str, lh: &str) -> FontStyle {
    let mut f = font(size, weight, lh);
    f.text_overflow = "ellipsis".into();
    f
}

/// Lay the body out: `body_h` is the room `grid-template-rows:auto minmax(0,1fr)` leaves under the
/// head, `head_bottom` its absolute top. `dock` is the ANNOTATED summary
/// (`data::todo_dock_ui::annotate`).
pub fn geom(vw: f64, body_h: f64, head_bottom: f64, dock: &Value, rp: &mut Replay) -> BodyGeom {
    let bp = listsdock_bp::of(vw);
    // `.listsdock-body{padding:0 16px 12px}` (`:80`) / `0 10px 10px` (`:150`).
    let pad_x = bp.body_pad_x;
    let body = [0.0, head_bottom, vw, body_h.max(0.0)];
    let (cx, cw) = (pad_x, (vw - 2.0 * pad_x).max(1.0));
    let slots = summary_slots(dock);
    let want = dock.get("activeSlot").and_then(Value::as_str).unwrap_or("").to_string();
    let (slot, list_id) = active_slot(dock, &want);
    let mut g = BodyGeom { body, action_fs: bp.action_fs, ..Default::default() };

    // --- tabs (flex, gap 8, one per slot) ----------------------------------------------------
    let mut x = cx;
    let tab_y = body[1];
    for s in &slots {
        let label = s.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        let m = rp.measure_cached(&label, SANS_STACK, 800, TAB_FS as f32, 0.0);
        let w = listsdock::lu(m.width as f64 + 2.0 * ACTION_PAD + 2.0);
        let box_r = [x, tab_y, w, TAB_H];
        let line = tab_y + 1.0 + (((TAB_H - 2.0) - TAB_FS) / 2.0).max(0.0);
        g.tabs.push([box_r, [x + 1.0 + ACTION_PAD, line, m.width as f64, TAB_FS]]);
        g.slots.push((
            s.get("slot").and_then(Value::as_str).unwrap_or("").to_string(),
            s.get("listId").and_then(Value::as_str).unwrap_or("").to_string(),
            label.clone(),
        ));
        x += w + 8.0;
    }
    let idx = g.slots.iter().position(|(k, _, _)| *k == slot).unwrap_or(0);
    let list_title = g.slots.get(idx).map(|s| s.2.clone()).unwrap_or_default();
    g.active = (idx, slot.clone(), list_id.clone(), list_title.clone());

    // --- toolbar (grid 1fr auto, gap 10, margin-bottom 10; ONE column at <=640, `:161`) ------
    let tb_y = tab_y + TAB_H + TABS_PAD_B;
    let action_h = bp.action_h;
    let action_pad = bp.action_pad;
    let fs = g.action_fs;
    let mo = rp.measure_cached("Open full list", SANS_STACK, 800, fs as f32, 0.0);
    let open_w = listsdock::lu(mo.width as f64 + 2.0 * action_pad + 2.0);
    // `grid-template-columns:1fr` puts `Open full list` on its own row below `Add … Item`, both
    // stretched to the body's content width.
    let (add_w, open_w, open_x, open_y) = if bp.stack_toolbar {
        (cw, cw, cx, tb_y + action_h + TOOLBAR_GAP)
    } else {
        let open_x = cx + cw - open_w;
        ((open_x - TOOLBAR_GAP - cx).max(1.0), open_w, open_x, tb_y)
    };
    let add_line = tb_y + 1.0 + (((action_h - 2.0) - fs) / 2.0).max(0.0);
    g.add = [[cx, tb_y, add_w, action_h], [cx + 1.0 + action_pad, add_line, add_w - 2.0 - 2.0 * action_pad, fs]];
    let open_line = open_y + 1.0 + (((action_h - 2.0) - fs) / 2.0).max(0.0);
    g.open = [[open_x, open_y, open_w, action_h], [open_x + 1.0 + action_pad, open_line, mo.width as f64, fs]];

    // --- task rows (open tasks of the active slot, at most 4) --------------------------------
    let tasks: Vec<&Value> = slots
        .iter()
        .find(|s| s.get("slot").and_then(Value::as_str) == Some(slot.as_str()))
        .and_then(|s| s.get("items"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter(|t| t.get("status").and_then(Value::as_str) != Some("completed")).take(MAX_ITEMS).collect())
        .unwrap_or_default();
    let mut y = g.open[0][1] + action_h + TOOLBAR_MB;
    for (i, t) in tasks.iter().enumerate() {
        let title = t.get("title").and_then(Value::as_str).unwrap_or("").to_string();
        let title = if title.is_empty() { "Untitled item".to_string() } else { title };
        let assignee = t.get("assignee").and_then(Value::as_str).unwrap_or("").to_string();
        // `.listsdock-task-title` is a grid with `gap:2`, `min-height:44` and 7/7 padding; the row
        // is `min-height:46` and centres its items, so the article is inner+2 and its two boxes
        // are centred inside that.
        let inner = 2.0 * TITLE_PAD_Y + TITLE_LH + if assignee.is_empty() { 0.0 } else { TITLE_GAP + PERSON_LH };
        let h = ROW_MIN_H.max(inner + 2.0);
        let article = [cx, y, cw, h];
        let content_h = h - 2.0;
        let check_y = y + 1.0 + ((content_h - CHECK_H) / 2.0).max(0.0);
        let label_y = y + 1.0 + TITLE_PAD_Y;
        let label = [cx + 1.0 + CHECK_W + TITLE_PAD_X, label_y, (cw - 2.0 - CHECK_W - 2.0 * TITLE_PAD_X).max(1.0), TITLE_LH];
        let person = (!assignee.is_empty()).then(|| {
            [label[0], label_y + TITLE_LH + TITLE_GAP, (cw - 2.0 - CHECK_W - 2.0 * TITLE_PAD_X).max(1.0), PERSON_LH]
        });
        g.rows.push(Row {
            article,
            check: [cx + 1.0, check_y, CHECK_W, CHECK_H],
            label,
            person,
            id: t.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
            title,
            assignee,
        });
        y += h + if i + 1 < tasks.len() { ROW_GAP } else { 0.0 };
    }
    if g.rows.is_empty() {
        // `.listsdock-empty{min-height:64px;display:grid;place-items:center}`.
        let r = [cx, y, cw, 64.0];
        g.empty = Some(([r, [r[0] + 10.0, r[1] + 10.0, (r[2] - 20.0).max(1.0), 20.0]], empty_text(!slot.is_empty(), &list_title)));
    }
    g
}

/// The one line box height the body's `16px/1.2` title uses (exported for the tests).
pub fn title_line_h() -> f64 { TITLE_LH }
/// The empty box's fixed `min-height` (`lists-dock.css:118`).
pub fn empty_min_h() -> f64 { 64.0 }

/// Paint the expanded body under `sec` (the `#listsdock` owner key).
pub fn build_body(b: &mut Builder, sec: &str, g: &BodyGeom, ink: &DockInk, rp: &mut Replay) {
    let body = format!("{sec}>{}", seg("div", &["listsdock-body"], Some("listsdock-body"), 0));
    b.push_clip(g.body);
    let tabs_key = format!("{body}>{}", seg("nav", &["listsdock-tabs"], None, 0));
    for (i, (slot, _, label)) in g.slots.iter().enumerate() {
        let _ = slot;
        let on = i == g.active.0;
        let cls: Vec<&str> = if on { vec!["listsdock-tab", "on"] } else { vec!["listsdock-tab"] };
        // `.listsdock-tab{background:var(--panel);border:1px solid var(--line);color:var(--dim)}`,
        // `.listsdock-tab.on{background:var(--card);border-color:var(--accent);color:var(--fg)}`
        // (`lists-dock.css:92-102`).
        let st = bordered(if on { &ink.card } else { &ink.panel }, if on { &ink.fg } else { &ink.dim }, if on { &ink.accent } else { &ink.line },
            [true; 4], [1.0; 4], 999.0, text_style(if on { &ink.fg } else { &ink.dim }, TAB_FS, "800", "1"));
        let key = format!("{tabs_key}>{}", seg("button", &cls, None, i));
        b.push_box(g.tabs[i][0], &st, &key);
        paint_run_style(b, &st, &format!("{key}~t0"), g.tabs[i][1], TAB_FS, label, rp);
    }
    let tb = format!("{body}>{}", seg("div", &["listsdock-toolbar"], None, 0));
    // `.listsdock-action{background:var(--card);border:1px solid var(--line);color:var(--fg)}` and
    // `.primary{border-color:var(--accent);color:var(--accent)}` (`lists-dock.css:67-77`).
    let act = |primary: bool, fs: f64| {
        bordered(&ink.card, if primary { &ink.accent } else { &ink.fg }, if primary { &ink.accent } else { &ink.line },
            [true; 4], [1.0; 4], 14.0, text_style(if primary { &ink.accent } else { &ink.fg }, fs, "800", "1"))
    };
    let add_key = format!("{tb}>{}", seg("button", &["listsdock-action", "primary", "listsdock-add"], None, 0));
    let add_st = act(true, g.action_fs);
    b.push_box(g.add[0], &add_st, &add_key);
    paint_run_style(b, &add_st, &format!("{add_key}~t0"), g.add[1], g.action_fs, &item_label(&g.active.3), rp);
    let open_key = format!("{tb}>{}", seg("button", &["listsdock-action"], None, 1));
    let open_st = act(false, g.action_fs);
    b.push_box(g.open[0], &open_st, &open_key);
    paint_run_style(b, &open_st, &format!("{open_key}~t0"), g.open[1], g.action_fs, "Open full list", rp);

    let list_key = format!("{body}>{}", seg("div", &["listsdock-task-list"], None, 1));
    for (i, r) in g.rows.iter().enumerate() {
        let art = format!("{list_key}>{}", seg("article", &["listsdock-task"], None, i));
        // `.listsdock-task{background:var(--panel);border:1px solid var(--line-soft)}` (`:106-116`).
        let art_st = bordered(&ink.panel, &ink.fg, &ink.line_soft, [true; 4], [1.0; 4], 14.0, font(16.0, "700", "1.2"));
        b.push_box(r.article, &art_st, &art);
        // `.listsdock-check{border:0;border-right:1px}` — the right edge is the only painted side.
        // `.listsdock-check{color:var(--accent);border-right:1px solid var(--line-soft)}` (`:117-125`).
        let chk_st = bordered("rgba(0, 0, 0, 0)", &ink.accent, &ink.line_soft, [false, false, true, false], [0.0, 0.0, 1.0, 0.0], 0.0, font(20.0, "900", "1"));
        let chk = format!("{art}>{}", seg("button", &["listsdock-check"], None, 0));
        b.push_box(r.check, &chk_st, &chk);
        let ttl = format!("{art}>{}", seg("button", &["listsdock-task-title"], None, 1));
        let lab_st = style("rgba(0, 0, 0, 0)", &ink.fg, &ink.line, [0.0; 4], 0.0, text_style(&ink.fg, 16.0, "700", "1.2"));
        let lab_key = format!("{ttl}>{}~t0", seg("span", &["listsdock-task-title-label"], None, 0));
        paint_run_style(b, &lab_st, &lab_key, r.label, TITLE_LH, &r.title, rp);
        if let (Some(pr), false) = (r.person, r.assignee.is_empty()) {
            // `.listsdock-task-person{color:var(--accent)}` (`:140`).
            let per_st = style("rgba(0, 0, 0, 0)", &ink.accent, &ink.line, [0.0; 4], 0.0, text_style(&ink.accent, 12.0, "800", "1.2"));
            let per_key = format!("{ttl}>{}~t0", seg("small", &["listsdock-task-person"], None, 0));
            paint_run_style(b, &per_st, &per_key, pr, PERSON_LH, &r.assignee, rp);
        }
    }
    if let Some(([r, t], label)) = &g.empty {
        // `.listsdock-empty{border:1px dashed var(--line);color:var(--dim)}` (`:141`).
        let st = bordered("rgba(0, 0, 0, 0)", &ink.dim, &ink.line, [true; 4], [1.0; 4], 14.0, text_style(&ink.dim, 15.0, "400", "normal"));
        let key = format!("{body}>{}", seg("div", &["listsdock-empty"], None, 2));
        b.push_box(*r, &st, &key);
        paint_run_style(b, &st, &format!("{key}~t0"), *t, 20.0, label, rp);
    }
    b.pop_clip();
}
