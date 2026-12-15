//! F13-lists-grocery — the GROCERY-only surfaces on top of the shared list body, ported from
//! `app/ui/lists-grocery.js` and the grocery block of `app/ui/lists.css`:
//!
//! * `.grocery-quick-add{display:grid;gap:8px;margin:0 0 14px}` — the head
//!   (`.grocery-quick-head{display:flex;align-items:center;justify-content:space-between;gap:12px}`,
//!   title `Quick add` + the accent `Manage` pill) and a wrapping chip row
//!   (`.grocery-quick-grid button{min-height:42px;border-radius:999px;padding:0 13px;font-weight:700}`)
//!   of the first EIGHT non-hidden catalog items (`lists-grocery.js:96`), or
//!   `.grocery-quick-empty`'s `Add reusable grocery items from Manage.`.
//! * the MANAGER view (`renderManager`, `:147-180`): `grocery-memory-toolbar` with `Add item` /
//!   `Done`, one `.grocery-memory-row` per visible item (`Edit`, `Pin`/`Unpin`, `Hide`), then
//!   `Hidden suggestions (n)` and its `Restore` / `Delete` rows.
//! * the `Clear completed (n)` toolbar button (`lists-core.js:245-251`) and the snapshot
//!   confirmation it opens (`confirmClearCompleted`, `lists-actions.js:188-196`).
//!
//! 1.5.26 has NO aisle/category grouping and NO quantity field on this surface: the grocery list is
//! the SAME task list with a Quick add catalog in front of it. The categories/quantities the brief
//! expected do not exist at tag `v1.5.26` and are therefore not painted here.
use crate::data::todo_api::GroceryItem;
use crate::render::Replay;

use super::hit::Hit;
use super::lists_body::{line_h, run_center, style, ACCENT, CARD, DIM, FG, LINE, PANEL2};
use super::lists_row;
use super::Builder;

/// `.grocery-quick-manage`/`.grocery-memory-*` buttons.
const BTN_H: f64 = 46.0;
const BTN_PAD: f64 = 14.0;
/// `.grocery-quick-grid button{min-height:42px}`.
const CHIP_H: f64 = 42.0;
const CHIP_PAD: f64 = 13.0;
const ROW_GAP: f64 = 8.0;

fn btn_w(label: &str, weight: u32, rp: &mut Replay) -> f64 {
    rp.measure_cached(label, "Libre Franklin", weight, 15.0, 0.0).width as f64 + 2.0 * BTN_PAD + 2.0
}

/// The pill shared by every grocery control: `min-height:46px;border:1px solid;border-radius:14px`.
fn pill(accent: bool) -> crate::visual::styles::PaintStyle {
    if accent { style(CARD, ACCENT, 1.0, 14.0, ACCENT, 15.0, "800") } else { style(CARD, LINE, 1.0, 14.0, FG, 15.0, "800") }
}

fn button(b: &mut Builder, r: [f64; 4], label: &str, accent: bool, key: String, rp: &mut Replay) -> [f64; 4] {
    let st = pill(accent);
    b.push_box(r, &st, &key);
    run_center(b, r, label, &st, rp, &format!("{key}~t0"));
    r
}

/// `visibleItems(context)` — every non-hidden item, in catalog order (`lists-grocery.js:3`).
pub fn visible(memory: &[GroceryItem]) -> Vec<usize> {
    memory.iter().enumerate().filter(|(_, i)| !i.hidden).map(|(n, _)| n).collect()
}

/// The hidden section (`memoryItems(context).filter(item=>item.hidden)`, `:176`).
pub fn hidden(memory: &[GroceryItem]) -> Vec<usize> {
    memory.iter().enumerate().filter(|(_, i)| i.hidden).map(|(n, _)| n).collect()
}

/// `renderQuickAdd` (`lists-grocery.js:88-113`). Returns the y below the section.
pub fn quick_add(b: &mut Builder, r: [f64; 4], memory: &[GroceryItem], key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    let sec_key = format!("{key}>section.grocery-quick-add[0]");
    b.push_box([r[0], r[1], r[2], 0.0], &style("transparent", LINE, 0.0, 0.0, FG, 13.0, "400"), &sec_key);
    // `.grocery-quick-head` — the title (15 px, weight 800) and the accent `Manage` pill, 12 apart.
    let head_key = format!("{sec_key}>div.grocery-quick-head[0]");
    let title_lh = line_h(rp, 15.0, 800);
    let mw = btn_w("Manage", 800, rp);
    let manage = [r[0] + r[2] - mw, r[1], mw, BTN_H];
    let title_st = style("transparent", LINE, 0.0, 0.0, FG, 15.0, "800");
    b.push_text([r[0], r[1] + (BTN_H - title_lh) / 2.0, (r[2] - mw - 12.0).max(0.0), title_lh], "Quick add", &title_st, rp, &format!("{head_key}>div.grocery-quick-title[0]~t0"));
    button(b, manage, "Manage", true, format!("{head_key}>button.grocery-quick-manage[0]"), rp);
    hits.push(Hit::new(manage, "gmanage".into()));

    let mut y = r[1] + BTN_H + ROW_GAP;
    let items: Vec<usize> = visible(memory).into_iter().take(8).collect();
    if items.is_empty() {
        let lh = line_h(rp, 14.0, 400);
        let st = style("transparent", LINE, 0.0, 0.0, DIM, 14.0, "400");
        b.push_text([r[0], y, r[2], lh], "Add reusable grocery items from Manage.", &st, rp, &format!("{sec_key}>div.grocery-quick-empty[1]~t0"));
        y += lh;
    } else {
        let grid_key = format!("{sec_key}>div.grocery-quick-grid[1]");
        let mut x = r[0];
        for i in items {
            let label = memory[i].label();
            let w = (rp.measure_cached(label, "Libre Franklin", 700, 15.0, 0.0).width as f64 + 2.0 * CHIP_PAD + 2.0).max(0.0);
            if x + w > r[0] + r[2] && x > r[0] {
                x = r[0];
                y += CHIP_H + ROW_GAP;
            }
            let st = style(CARD, LINE, 1.0, 999.0, FG, 15.0, "700");
            let chip = [x, y, w, CHIP_H];
            let k = format!("{grid_key}>button[{i}]");
            b.push_box(chip, &st, &k);
            run_center(b, chip, label, &st, rp, &format!("{k}~t0"));
            hits.push(Hit::new(chip, format!("quick:{i}")));
            x += w + ROW_GAP;
        }
        y += CHIP_H;
    }
    y + 14.0 // `.grocery-quick-add{margin:0 0 14px}`
}

/// `renderManager` (`lists-grocery.js:147-180`). Returns the y below it.
pub fn manager(b: &mut Builder, r: [f64; 4], memory: &[GroceryItem], hide_toolbar: bool, key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    // `.grocery-memory-toolbar{display:flex;justify-content:space-between;gap:10px;margin-bottom:12px}`
    // (hidden while a compose prompt is up: `.compose-open .grocery-memory-toolbar{display:none}`).
    let mut y = r[1];
    if !hide_toolbar {
        let bar_key = format!("{key}>div.grocery-memory-toolbar[0]");
        let aw = btn_w("Add item", 800, rp);
        let dw = btn_w("Done", 800, rp);
        let add = [r[0], y, aw, BTN_H];
        let done = [r[0] + r[2] - dw, y, dw, BTN_H];
        button(b, add, "Add item", true, format!("{bar_key}>button.grocery-memory-add[0]"), rp);
        button(b, done, "Done", true, format!("{bar_key}>button.grocery-memory-done[1]"), rp);
        hits.push(Hit::new(add, "gadd".into()));
        hits.push(Hit::new(done, "gdone".into()));
        y += BTN_H + 12.0;
    }

    let vis = visible(memory);
    if vis.is_empty() {
        let lh = line_h(rp, 16.0, 400);
        let h = 20.0 * 2.0 + 2.0 + lh;
        lists_row::empty(b, [r[0], y, r[2], h], "Add reusable items for one-tap grocery entry.", &format!("{key}>div.grocery-memory-empty[1]"), rp);
        y += h;
    } else {
        let list_key = format!("{key}>div.grocery-memory-list[1]");
        for i in vis {
            y = memory_row(b, [r[0], y, r[2], 0.0], memory, i, false, &list_key, rp, hits);
            y += ROW_GAP;
        }
        y -= ROW_GAP;
    }

    let hid = hidden(memory);
    if !hid.is_empty() {
        let sec_key = format!("{key}>section.grocery-memory-hidden-list[2]");
        y += 18.0; // `.grocery-memory-hidden-list{margin-top:18px}`
        let lh = line_h(rp, 15.0, 850);
        let st = style("transparent", LINE, 0.0, 0.0, DIM, 15.0, "850");
        let title = format!("Hidden suggestions ({})", hid.len());
        b.push_text([r[0], y, r[2], lh], &title, &st, rp, &format!("{sec_key}>div.grocery-memory-hidden-title[0]~t0"));
        y += lh + ROW_GAP;
        for i in hid {
            y = memory_row(b, [r[0], y, r[2], 0.0], memory, i, true, &sec_key, rp, hits);
            y += ROW_GAP;
        }
        y -= ROW_GAP;
    }
    y
}

/// One `.grocery-memory-row`: `grid-template-columns:minmax(0,1fr) auto;gap:12px;align-items:center;
/// padding:12px;border:1px solid var(--line);border-radius:16px`. Returns the y below the row.
#[allow(clippy::too_many_arguments)]
fn memory_row(b: &mut Builder, r: [f64; 4], memory: &[GroceryItem], i: usize, is_hidden: bool, key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    let item = &memory[i];
    let title_lh = (18.0f64 * 1.2).floor();
    let meta_lh = line_h(rp, 13.0, 400);
    let body_h = title_lh + 4.0 + meta_lh;
    let h = 12.0 * 2.0 + body_h.max(BTN_H);
    let cls = if is_hidden { "article.grocery-memory-row.grocery-memory-hidden" } else { "article.grocery-memory-row" };
    let row_key = format!("{key}>{cls}[{i}]");
    b.push_box([r[0], r[1], r[2], h], &style(CARD, LINE, 1.0, 16.0, FG, 16.0, "400"), &row_key);
    let (labels, tags): (Vec<&str>, Vec<String>) = if is_hidden {
        (vec!["Restore", "Delete"], vec![format!("grestore:{i}"), format!("gdel:{i}")])
    } else {
        (vec!["Edit", if item.pinned { "Unpin" } else { "Pin" }, "Hide"], vec![format!("gedit:{i}"), format!("gpin:{i}"), format!("ghide:{i}")])
    };
    let widths: Vec<f64> = labels.iter().map(|l| btn_w(l, 800, rp)).collect();
    let act_w: f64 = widths.iter().sum::<f64>() + ROW_GAP * (labels.len() as f64 - 1.0);
    let main_w = (r[2] - 24.0 - 12.0 - act_w).max(0.0);
    let detail_key = format!("{row_key}>div.grocery-memory-detail[0]");
    let title_st = style("transparent", LINE, 0.0, 0.0, FG, 18.0, "850");
    b.push_text([r[0] + 12.0, r[1] + 12.0, main_w, title_lh], item.label(), &title_st, rp, &format!("{detail_key}>div.grocery-memory-title[0]~t0"));
    let meta = if is_hidden { "Hidden from Quick add".to_string() } else { item.use_text() };
    let meta_st = style("transparent", LINE, 0.0, 0.0, DIM, 13.0, "400");
    b.push_text([r[0] + 12.0, r[1] + 12.0 + title_lh + 4.0, main_w, meta_lh], &meta, &meta_st, rp, &format!("{detail_key}>div.grocery-memory-meta[0]~t0"));

    let acts_key = format!("{row_key}>div.grocery-memory-actions[1]");
    let mut x = r[0] + r[2] - 12.0 - act_w;
    let y = r[1] + (h - BTN_H) / 2.0;
    for (n, (label, w)) in labels.iter().zip(widths.iter()).enumerate() {
        // `.grocery-memory-hide`/`.grocery-memory-delete` carry the destructive accent.
        let danger = *label == "Hide" || *label == "Delete";
        let mut st = pill(false);
        if danger {
            st.border_color = [(); 4].map(|_| "rgba(255, 170, 138, 0.58)".to_string());
            st.background_color = "rgba(255, 170, 138, 0.10)".into();
        }
        let k = format!("{acts_key}>button[{n}]");
        b.push_box([x, y, *w, BTN_H], &st, &k);
        run_center(b, [x, y, *w, BTN_H], label, &st, rp, &format!("{k}~t0"));
        hits.push(Hit::new([x, y, *w, BTN_H], tags[n].clone()));
        x += w + ROW_GAP;
    }
    r[1] + h
}

/// `.lists-clear-completed{min-height:54px;border-radius:16px;background:var(--panel);font-weight:800;
/// padding:0 14px}` — painted in the toolbar only while a completed item exists.
pub fn clear_button(b: &mut Builder, r: [f64; 4], count: usize, busy: bool, key: &str, rp: &mut Replay, hits: &mut Vec<Hit>) -> f64 {
    let label = if busy { "Finishing selected changes…".to_string() } else { format!("Clear completed ({count})") };
    let w = rp.measure_cached(&label, "Libre Franklin", 800, 13.0, 0.0).width as f64 + 2.0 * BTN_PAD + 2.0;
    let box_ = [r[0] - w, r[1], w, 54.0];
    let mut st = style(PANEL2, LINE, 1.0, 16.0, FG, 13.0, "800");
    if busy {
        st.color = DIM.into();
    }
    let k = format!("{key}>button.lists-clear-completed[3]");
    b.push_box(box_, &st, &k);
    run_center(b, box_, &label, &st, rp, &format!("{k}~t0"));
    if !busy {
        hits.push(Hit::new(box_, "clear".into()));
    }
    w
}
