//! F12/F13-lists-body — the lists app's BODY composer, `renderTasks` (`lists-core.js:206-282`):
//! the toolbar, the grocery Quick add row, the people row, the task rows, the empty card, and the
//! two prompt shapes (`lists_prompt`).
//!
//! Order matters and is 1.5.26's own:
//! 1. a compose prompt is PREPENDED to the body (`promptText`'s `host.prepend`), and
//!    `.lists-app.compose-open .lists-toolbar{display:none}` hides only the toolbar — every other
//!    section stays painted below the card;
//! 2. `renderTasks` returns early for the grocery MANAGER view, which owns the whole body;
//! 3. `.lists-toolbar` (`Add <list> Item`, `Show completed`, `Sync now` when linked, and grocery's
//!    `Clear completed (n)`); `.lists-add` takes the `minmax(220px,1fr)` track and the rest are
//!    `auto` tracks, so a third button narrows the add button by its own width + one gap;
//! 4. grocery's Quick add section, then `renderFilters`' people row — for BOTH slots
//!    (`lists-core.js:254-256`);
//! 5. the responsibility-filtered, completion-filtered rows, or `.lists-empty`.
//!
//! Boxes are `LayoutUnit`-free doubles here: the gate compares PIXELS, and every measurement this
//! module needs (a run's advance, a line box) comes from [`Replay::measure`].
use crate::data::todo_api::{GroceryItem, Person, Task};
use crate::kiosk::textfield::TextField;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::hit::{BodyPaint, Hit};
use super::{lists_grocery, lists_people, lists_prompt, lists_row, Builder, Rect};

/// The default theme's resolved tokens (`app/ui/css/control/tokens.css`).
pub const FG: &str = "rgb(232, 232, 234)";
pub const DIM: &str = "rgb(138, 138, 147)";
pub const LINE: &str = "rgb(67, 69, 79)";
pub const CARD: &str = "rgba(255, 255, 255, 0.043)";
pub const PANEL2: &str = "rgba(255, 255, 255, 0.06)";
pub const ACCENT: &str = "rgb(143, 196, 166)";

/// `.lists-toolbar` metrics.
const TOOL_H: f64 = 54.0;
const TOOL_GAP: f64 = 10.0;
const TOOL_MB: f64 = 12.0;

/// What the body needs to know about the app state that is NOT list content.
pub struct Extra<'a> {
    /// The app ROOT's box (`#listsapp` is `position:fixed;inset:0`): the modal's backdrop covers all
    /// of it and the card is centred in it (`position:absolute;inset:0`).
    pub panel: [f64; 4],
    /// The slot is `grocery` (`LISTS_STATE.slot`).
    pub grocery: bool,
    /// `LISTS_STATE.groceryManage`.
    pub manage: bool,
    /// `LISTS_STATE.groceryMemory`.
    pub memory: &'a [GroceryItem],
    /// The roster's ACTIVE people (`activePeople`, `lists-people.js:9`).
    pub people: &'a [Person],
    /// `LISTS_STATE.personFilter`.
    pub person_filter: &'a str,
    /// `LISTS_STATE.clearInFlight` — the clear button disables itself.
    pub clear_busy: bool,
}

impl Default for Extra<'_> {
    fn default() -> Extra<'static> {
        Extra { panel: [0.0; 4], grocery: false, manage: false, memory: &[], people: &[], person_filter: "all", clear_busy: false }
    }
}

/// The body's view state.
pub struct View<'a> {
    /// The list's display title (`listTitle(active)`).
    pub title: &'a str,
    /// The list origin (`local` | `microsoft`).
    pub origin: &'a str,
    /// `status.syncActive`.
    pub sync_active: bool,
    pub tasks: &'a [Task],
    /// `showCompleted[active]`.
    pub show_completed: bool,
    /// The `#listsapp-status` line (painted by the shell's head, not here).
    pub status: &'a str,
    /// The open prompt (`LISTS_STATE.prompt`).
    pub prompt: Option<&'a Prompt>,
    pub extra: &'a Extra<'a>,
}

/// Which prompt/card is up. `Task*` come from `promptText`; `Quick*`/`Clear` from
/// `lists-grocery.js` + `confirmListsAction`; `Users` is `choosePerson`'s picker modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    TaskAdd,
    TaskEdit,
    TaskDelete,
    QuickAdd,
    QuickEdit,
    QuickHide,
    QuickDelete,
    Clear,
    Users,
}

impl Kind {
    /// A `promptText` card: an inline `section.lists-prompt` with the shared OSK input.
    pub fn card(self) -> bool { matches!(self, Kind::TaskAdd | Kind::TaskEdit | Kind::QuickAdd | Kind::QuickEdit) }
    /// A `lists-modal-backdrop` dialog (`confirmListsAction` / `choosePerson`).
    pub fn modal(self) -> bool { !self.card() }
}

/// One open prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prompt {
    pub kind: Kind,
    pub label: String,
    /// `.lists-prompt-detail` — the confirmations and the picker's Microsoft note.
    pub detail: Option<String>,
    pub cancel_label: String,
    /// The apply button's label on a confirmation (`Delete Grocery Item`, `Clear 2 items`, …).
    pub confirm: Option<String>,
    /// The task an edit/delete/assignment acts on.
    pub task: Option<String>,
    /// The Quick add catalog key an edit/pin/hide/restore/delete acts on.
    pub key: String,
    /// The picker's currently-chosen person id (`""` = Anyone).
    pub selected: String,
    /// The clear-completed SNAPSHOT (`lists-actions.js:181`) — ids taken before the confirmation.
    pub ids: Vec<String>,
}

impl Prompt {
    /// A bare prompt; the grocery/people layers fill the rest.
    pub fn new(kind: Kind, label: String, cancel: &str) -> Prompt {
        Prompt { kind, label, detail: None, cancel_label: cancel.into(), confirm: None, task: None, key: String::new(), selected: String::new(), ids: Vec::new() }
    }
    /// `Add ${listItemLabel(active)}` (`lists-actions.js:229`).
    pub fn add(title: &str) -> Prompt { Prompt::new(Kind::TaskAdd, format!("Add {} Item", title), "Cancel") }
    /// `Edit ${listItemLabel(active)}` (`:206`).
    pub fn edit(title: &str, task: &str) -> Prompt {
        let mut p = Prompt::new(Kind::TaskEdit, format!("Edit {title} Item"), "Cancel");
        p.task = Some(task.to_string());
        p
    }
    /// `confirmDeleteTask` (`:177-186`).
    pub fn delete(title: &str, task: &str, task_title: &str) -> Prompt {
        let label = format!("Delete {title} Item");
        let mut p = Prompt::new(Kind::TaskDelete, format!("{label}?"), &format!("Keep {title} Item"));
        p.detail = Some(format!("\u{201c}{}\u{201d} will be removed from {title}.", if task_title.is_empty() { "Untitled item" } else { task_title }));
        p.confirm = Some(label);
        p.task = Some(task.to_string());
        p
    }
    pub fn is_confirm(&self) -> bool { self.confirm.is_some() }
    /// The OSK input is painted for a `promptText` card only.
    pub fn has_field(&self) -> bool { self.kind.card() }
}

/// `line-height:normal` box for a face at `px`: `round(ascent)+round(descent)`.
pub fn line_h(rp: &mut Replay, px: f64, weight: u32) -> f64 {
    let m = rp.measure_cached("Hg", "Libre Franklin", weight, px as f32, 0.0);
    (m.ascent.round() + m.descent.round()) as f64
}

/// A style with the app's token colours.
pub fn style(bg: &str, border: &str, bw: f64, rad: f64, color: &str, px: f64, weight: &str) -> PaintStyle {
    PaintStyle {
        sig: String::new(),
        tag: String::new(),
        classes: Vec::new(),
        background_color: bg.to_string(),
        background_image: String::new(),
        color: color.to_string(),
        opacity: 1.0,
        border_width: [bw; 4],
        border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.to_string()),
        border_radius: [rad; 4],
        box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: FontStyle {
            family: "Libre Franklin".into(),
            size: px,
            weight: weight.to_string(),
            style: "normal".into(),
            letter_spacing: 0.0,
            line_height: "normal".into(),
            text_transform: "none".into(),
            text_align: "start".into(),
            white_space: "normal".into(),
            text_overflow: "clip".into(),
        },
        padding: [0.0; 4],
        visibility: "visible".into(),
        display: "block".into(),
    }
}

/// Paint `text` centred in the box `r` (both axes) — a button's label.
pub fn run_center(b: &mut Builder, r: Rect, text: &str, st: &PaintStyle, rp: &mut Replay, key: &str) {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, 0.0);
    let lh = (m.ascent.round() + m.descent.round()) as f64;
    let w = m.width as f64;
    let x = r[0] + ((r[2] - w) / 2.0).max(0.0);
    let y = r[1] + ((r[3] - lh) / 2.0).max(0.0);
    b.push_text([x, y, r[2], lh], text, st, rp, key);
}

/// Paint `text` at the box's content origin, vertically centred — the 14 px padding is the left
/// inset (`.task-actions button` starts its label there).
pub fn run_left(b: &mut Builder, r: Rect, text: &str, st: &PaintStyle, rp: &mut Replay, key: &str) {
    let weight = st.font.weight.parse::<u32>().unwrap_or(400);
    let m = rp.measure_cached(text, &st.font.family, weight, st.font.size as f32, 0.0);
    let lh = (m.ascent.round() + m.descent.round()) as f64;
    let y = r[1] + ((r[3] - lh) / 2.0).max(0.0);
    b.push_text([r[0] + 15.0, y, (r[2] - 30.0).max(0.0), lh], text, st, rp, key);
}

/// `listItemLabel(id)` (`lists-core.js:39-41`).
pub fn item_label(title: &str) -> String { format!("{title} Item") }
/// `listItemLowerLabel(id)` (`:42-44`).
pub fn item_lower(title: &str) -> String { format!("{title} item") }

/// Width of a toolbar button: `max(0, text + padding*2 + border*2)`.
fn text_w(label: &str, px: f64, weight: u32, pad: f64, border: f64, rp: &mut Replay) -> f64 {
    rp.measure_cached(label, "Libre Franklin", weight, px as f32, 0.0).width as f64 + 2.0 * pad + 2.0 * border
}

/// Paint the whole body under `key` (the shell's body owner key).
pub fn build(key: &str, r: Rect, view: &View<'_>, field: Option<&TextField>, rp: &mut Replay) -> BodyPaint {
    let mut b = Builder::new(r[0] + r[2], r[1] + r[3]);
    b.push_clip(r);
    let mut hits: Vec<Hit> = Vec::new();
    let mut fields: Vec<[f64; 4]> = Vec::new();
    let mut y = r[1];
    let x = view.extra;
    let compose = view.prompt.is_some();
    if let Some(p) = view.prompt.filter(|p| p.kind.card()) {
        if let Some(f) = field {
            y = lists_prompt::card(&mut b, [r[0], y, r[2], 0.0], p, Some(f), key, rp, &mut hits, &mut fields);
        } else {
            y = lists_prompt::card(&mut b, [r[0], y, r[2], 0.0], p, None, key, rp, &mut hits, &mut fields);
        }
    }
    if x.grocery && x.manage {
        y = lists_grocery::manager(&mut b, [r[0], y, r[2], 0.0], x.memory, compose, key, rp, &mut hits);
    } else {
        if !compose {
            y = toolbar(&mut b, [r[0], y, r[2], TOOL_H], view, key, rp, &mut hits);
        }
        if x.grocery {
            y = lists_grocery::quick_add(&mut b, [r[0], y, r[2], 0.0], x.memory, key, rp, &mut hits);
        }
        let has_ui = !x.people.is_empty() || view.tasks.iter().any(|t| !t.person_id.is_empty());
        y = if has_ui {
            lists_people::filters(&mut b, [r[0], y, r[2], 0.0], x.people, x.person_filter, key, rp, &mut hits)
        } else {
            let label = "Manage people";
            let w = text_w(label, 16.0, 700, 11.0, 1.0, rp);
            let btn = [r[0], y, w, lists_people::MANAGE_H];
            let st = style(PANEL2, LINE, 1.0, 999.0, FG, 16.0, "700");
            let btn_key = format!("{key}>div.lists-people-tools[1]>button.lists-manage-people[0]");
            b.push_box(btn, &st, &btn_key);
            run_center(&mut b, btn, label, &st, rp, &format!("{btn_key}~t0"));
            hits.push(Hit::new(btn, "manage".into()));
            y + lists_people::MANAGE_H + 10.0
        };
        let show = view.show_completed;
        let visible: Vec<(usize, &Task)> = view
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| lists_people::matches(t, x.person_filter) && (show || !t.done()))
            .collect();
        if visible.is_empty() {
            let text = format!("No {}s to show.", item_lower(view.title));
            let lh = line_h(rp, 16.0, 400);
            let h = 20.0 * 2.0 + 2.0 + lh;
            lists_row::empty(&mut b, [r[0], y, r[2], h], &text, &format!("{key}>div.lists-empty[2]"), rp);
            y += h;
        } else {
            let list_key = format!("{key}>div.task-list[2]");
            for (pos, (i, t)) in visible.iter().enumerate() {
                let meta = lists_row::meta_line(t, view.sync_active, view.origin);
                let who = if has_ui {
                    let label = lists_people::person_label(t, x.people);
                    Some((label, !t.person_id.is_empty()))
                } else {
                    None
                };
                let who_label = who.as_ref().map(|(l, _)| l.as_str());
                let n_title_lines = lists_row::title_lines(rp, r[2], t.label(), who_label).len();
                let h = lists_row::row_h(rp, who.is_some(), n_title_lines);
                let row = [r[0], y, r[2], h];
                hits.extend(lists_row::row(&mut b, row, t, pos, *i, &meta, who.as_ref().map(|(l, a)| (l.as_str(), *a)), &list_key, rp));
                y += h + lists_row::ROW_GAP;
            }
            y -= lists_row::ROW_GAP;
        }
    }
    if let Some(p) = view.prompt.filter(|p| p.kind.modal()) {
        lists_prompt::modal(&mut b, x.panel, p, x.people, key, rp, &mut hits);
    }
    let _ = view.status;
    b.pop_clip();
    BodyPaint { items: b.into_items(), content_h: (y - r[1]).max(0.0), hits, fields }
}

/// `.lists-toolbar`: `Add <title> Item`, `Show completed`, grocery's `Clear completed (n)`.
fn toolbar(b: &mut Builder, r: Rect, view: &View<'_>, key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    let bar_key = format!("{key}>div.lists-toolbar[0]");
    let add_label = format!("Add {}", item_label(view.title));
    let toggle_label = if view.show_completed { "Hide completed" } else { "Show completed" };
    let toggle_w = text_w(toggle_label, 15.0, 800, 14.0, 1.0, rp);
    let completed = view.tasks.iter().filter(|t| t.done()).count();
    let clear_w = if view.extra.grocery && completed > 0 {
        let label = if view.extra.clear_busy { "Finishing selected changes…".to_string() } else { format!("Clear completed ({completed})") };
        text_w(&label, 15.0, 800, 14.0, 1.0, rp)
    } else {
        0.0
    };
    // Four tracks (`minmax(220px,1fr) repeat(3,auto)`) always cost three gaps, even when the third
    // and fourth are empty — the captured To Do toolbar is 3 gaps wide, not 1.
    let add_w = (r[2] - 3.0 * TOOL_GAP - toggle_w - clear_w).max(220.0f64.min(r[2]));
    let add = [r[0], r[1], add_w, TOOL_H];
    let add_st = style(CARD, LINE, 1.0, 16.0, FG, 18.0, "400");
    let add_key = format!("{bar_key}>button.lists-add[0]");
    b.push_box(add, &add_st, &add_key);
    let lh = line_h(rp, 18.0, 400);
    b.push_text([add[0] + 16.0, add[1] + (TOOL_H - lh) / 2.0, (add[2] - 32.0).max(0.0), lh], &add_label, &add_st, rp, &format!("{add_key}~t0"));
    hits.push(Hit::new(add, "add".into()));

    let toggle = [r[0] + add_w + TOOL_GAP, r[1], toggle_w, TOOL_H];
    let toggle_st = style(CARD, LINE, 1.0, 16.0, FG, 15.0, "800");
    let toggle_key = format!("{bar_key}>button.lists-toggle[1]");
    b.push_box(toggle, &toggle_st, &toggle_key);
    let tlh = line_h(rp, 15.0, 800);
    b.push_text([toggle[0] + 14.0, toggle[1] + (TOOL_H - tlh) / 2.0 + 1.0, (toggle[2] - 28.0).max(0.0), tlh], toggle_label, &toggle_st, rp, &format!("{toggle_key}~t0"));
    hits.push(Hit::new(toggle, "toggle".into()));

    if clear_w > 0.0 {
        let label = if view.extra.clear_busy { "Finishing selected changes…".to_string() } else { format!("Clear completed ({completed})") };
        let clear = [toggle[0] + toggle_w + TOOL_GAP, r[1], clear_w, TOOL_H];
        let mut st = style(PANEL2, LINE, 1.0, 16.0, FG, 15.0, "800");
        if view.extra.clear_busy {
            st.color = DIM.into();
            st.opacity = 0.62; // `.task-row button:disabled{opacity:.62}`
        }
        let clear_key = format!("{bar_key}>button.lists-clear-completed[2]");
        b.push_box(clear, &st, &clear_key);
        run_center(b, clear, &label, &st, rp, &format!("{clear_key}~t0"));
        if !view.extra.clear_busy {
            hits.push(Hit::new(clear, "clear".into()));
        }
    }
    r[1] + TOOL_H + TOOL_MB
}
