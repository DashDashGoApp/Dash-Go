//! F22m/F22o — the Lists / optional Microsoft To Do card body (`#ctrltodo`, `renderCtrlTodo`,
//! `control-todo.js:124-265`), the LOCAL half. Microsoft linking (the device-code flow) is
//! Do-Not-Port (`D31`), so this body paints exactly the state 1.5.26 renders when the source is
//! LOCAL — the same groups, the same copy, the same local controls, wired to the same routes:
//!
//! * `ctrlStateCard("info","Local lists only", …)` (`:140-144`: `syncActive` false and
//!   `syncMode!=="microsoft"` ⇒ the local labels).
//! * `actionGroup("Bottom Lists dock", …, "displaygroup ctrl-todo-dashboard-dock")` with the
//!   `Show`/`Hide` pair (`:146-155`) — `.on` follows `st.dashboardDock===true` / `!==true`.
//! * `actionGroup("Lists shown in Bottom Lists dock", …, "…#-slots")` with the To Do / Grocery
//!   toggles (`:157-174`); `todoDashboardDockSlots` defaults BOTH slots on and refuses to hide the
//!   last one (`:21-26`, `:166-169`).
//! * `actionGroup("List source", …, "…#source")` (`:176-189`) — `Use local lists` is `.on` while
//!   `syncMode!=="microsoft"`.
//! * `actionGroup("Optional Microsoft To Do", …, "…#account")` (`:191-215`) — the UNLINKED card
//!   still SHOWS this group in 1.5.26, so it is painted exactly (the client-ID field and the three
//!   actions) but INERT: every button that would start the Microsoft device-code flow, cancel it or
//!   unlink posts nothing and carries no hit (`D31`).
//! * `actionGroup("List destinations", …, "…#map")` (`:230-232`): one `.todo-map-card` per slot whose
//!   `select` shows the MAPPED list's name + origin (`todoMapSelect`, `:307-322`).
//! * `actionGroup("Lists management", …)` (`:239-263`): the `New list name` field (the live OSK) and
//!   `Create list`; `Refresh available Microsoft lists` renders only when `syncActive` (`:242`).
//! * the migration-archive state card, only when `st.archives` is non-empty (`:234-237`).
//!
//! MEASURED (`controlsettodo`): `#ctrltodo` is ordinary block flow, so consecutive groups ABUT
//! (state 812..879, dock 879..1033, slots ..1171, source ..1292, account ..1446, map ..1694,
//! lists ..). A group is `border:1 + padding:12` in, its head 8 px above the grid
//! (`--ctrl-gap-compact`), the grid `gap:12` (`layout.css:187`), and every `cbtn.actionbtn` is
//! 70 px with a one-line `.bd`, 86 px with two (the witness's own boxes).
//!
//! NOT painted: the departure/return migration forms (`todoMigrationGroups`, `:96-122`) and a
//! PICKER for the destination `select`s — the card paints the SELECTED option, as WebKit paints the
//! closed control (a native `<select>` has no kiosk widget yet).
use serde_json::Value;

use super::control::{font, lh_explicit, style, Painter};
use super::control_disp_util::run_width;
use super::control_overview::wrap_text;
use super::control_set_ui::{detail_style, state_card_x, title_style};
use super::keys::seg;

/// `.actiongroup{padding:12px}` (`layout.css:179-183`) + its 1 px border.
const PAD: f64 = 12.0;
/// `#ctrl .actiongroup-grid{gap:12px}` (`layout.css:187`, `--ctrl-gap` = `--ctrl-space-3`).
const GAP: f64 = 12.0;
/// `.actiongroup-head{margin:0 0 8px}` (`--ctrl-gap-compact`, `layout.css:184`).
const HEAD_GAP: f64 = 8.0;
/// The witness's `actiongroup-title` line box (14px/850, `.075em`) and `actiongroup-detail` line
/// box (13px/1.32). MEASURED off the wrapping titles/details: 17 and 16 px.
const T_LH: f64 = 17.0;
const D_LH: f64 = 16.0;
/// MEASURED: the `.bt` run sits 12 px into a `cbtn.actionbtn` and the `.bd` runs 41 px in, one more
/// per 16 px `.bd` line; the button is 70 px with one `.bd` line and 86 with two.
const BT_AT: f64 = 12.0;
const BD_AT: f64 = 41.0;
const BD_LH: f64 = 16.0;
/// `.ctrlpage .cbtn.actionbtn .bt{font-size:16px}` / `.bd{font-size:13px}` (`layout.css:189-190`).
const BT_PX: f64 = 16.0;
const BD_PX: f64 = 13.0;

/// `todoListOriginLabel` (`:11-13`).
fn origin(list: &Value) -> &'static str {
    if list.get("origin").and_then(Value::as_str) == Some("microsoft") { "Microsoft" } else { "Local" }
}

/// The group head: `div.actiongroup-head{display:flex;gap:12px}` (`layout.css:184`) with BOTH the
/// title and the detail at the default `flex:0 1 auto`, so when their max-contents overflow the
/// 12 px-short row both shrink in proportion to their own base — which is why a long title WRAPS
/// (the witness's `BOTTOM LISTS DOCK` breaks after `LISTS`) and why the detail's `x` is not the
/// title's max-content. Returns the head's height.
fn head(p: &mut Painter, key: &str, title: &str, detail: &str, x: f64, w: f64, y: f64) -> f64 {
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    let (tst, dst) = (title_style(&p.t), detail_style(&p.t));
    let upper = title.to_uppercase();
    let tw = run_width(p, &upper, &tst);
    let dw = run_width(p, detail, &dst);
    let avail = w - GAP;
    let tbox = if tw + dw <= avail { tw } else { tw * avail / (tw + dw) };
    let dbox = (avail - tbox).max(1.0);
    // The title carries `.075em` tracking, so its wrap must measure WITH the tracking (a plain
    // `wrap_text` measure is ~24 px short on a 23-character title and would not break it).
    let tlines = wrap_spaced(p, &upper, &tst, tbox);
    for (i, line) in tlines.iter().enumerate() {
        p.run([x, y + i as f64 * T_LH, tbox, T_LH], line, &tst, &format!("{tk}~t0"));
    }
    let dl = wrap_text(p, detail, "Libre Franklin", 400, 13.0, dbox);
    for (i, line) in dl.iter().enumerate() {
        p.run([x + tbox + GAP, y + i as f64 * D_LH, dbox, D_LH], line, &dst, &format!("{dk}~t0"));
    }
    // The head is as tall as its taller column.
    (tlines.len().max(1) as f64 * T_LH).max(dl.len().max(1) as f64 * D_LH)
}

/// Greedy word wrap on a run's OWN advance (letter-spacing included) — the titles are tracked.
fn wrap_spaced(p: &mut Painter, text: &str, st: &crate::visual::styles::PaintStyle, w: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || run_width(p, &cand, st) <= w {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = word.to_string();
        }
    }
    if !cur.is_empty() { out.push(cur) }
    out
}

fn bd_lines(p: &mut Painter, bd: &str, w: f64) -> usize {
    wrap_text(p, bd, "Libre Franklin", 400, BD_PX, w - 26.0).len().max(1)
}

/// One `caction` (`control-ui.js:167`): `cbtn actionbtn` + `.bt`/`.bd`, 70/86 px (see `BT_AT`).
fn act_h(p: &mut Painter, bd: &str, w: f64) -> f64 {
    BT_AT + (BD_AT - BT_AT) + BD_LH * bd_lines(p, bd, w) as f64 + (PAD + 1.0)
}

#[allow(clippy::too_many_arguments)]
fn act(p: &mut Painter, parent: &str, idx: usize, tag: Option<&str>, bt: &str, bd: &str, extra: &[&'static str], r: [f64; 4]) {
    let tok = p.t.clone();
    // `confirmAction` (`control-ui.js:200-210`) inserts its classes as `cbtn danger actionbtn
    // requiresconfirm` — the owner key keeps the DOMTokenList's insertion order.
    let mut classes = vec!["cbtn"];
    if extra.contains(&"danger") { classes.push("danger"); }
    classes.push("actionbtn");
    classes.extend(extra.iter().copied().filter(|c| *c != "danger"));
    let key = format!("{parent}>{}", seg("button", &classes, None, idx));
    let (bg, bc) = if extra.contains(&"danger") {
        ("rgba(96, 84, 74, 0.18)", "rgba(255, 138, 138, 0.42)")
    } else if extra.contains(&"on") {
        ("rgba(143, 196, 166, 0.15)", "rgba(143, 196, 166, 0.32)")
    } else {
        (tok.fill_quiet.as_str(), tok.line_soft.as_str())
    };
    p.boxy(r, &style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", BT_PX, "850", 0.0)), &key);
    let bk = format!("{key}>{}", seg("span", &["bt"], None, 0));
    p.run([r[0] + 13.0, r[1] + BT_AT, r[2] - 26.0, lh_explicit(BT_PX, 1.15)], bt,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", BT_PX, "850", 0.0)), &format!("{bk}~t0"));
    if !bd.is_empty() {
        let dk = format!("{key}>{}", seg("span", &["bd"], None, 1));
        let dst = detail_style(&p.t);
        for (i, line) in wrap_text(p, bd, "Libre Franklin", 400, BD_PX, r[2] - 26.0).iter().enumerate() {
            p.run([r[0] + 13.0, r[1] + BD_AT + i as f64 * BD_LH, r[2] - 26.0, BD_LH], line, &dst, &format!("{dk}~t0"));
        }
    }
    if let Some(t) = tag {
        p.hit(r, t);
    }
}

use super::control_set_todo_grid::{option_tracks, tracks_floor};

/// One `actionGroup(title, detail, "displaygroup <cls>")` over a single row of `caction`s.
/// Returns the group's height.
#[allow(clippy::too_many_arguments)]
fn group(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str,
         acts: &[(String, &str, &str, bool)], x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "displaygroup", cls], None, idx));
    let (x2, w2) = (x + PAD + 1.0, w - 2.0 * (PAD + 1.0));
    let hh = head(p, &key, title, detail, x2, w2, y + PAD + 1.0).max(1.0);
    let tr = option_tracks(w2, acts.len(), p.vw());
    let rows: Vec<f64> = acts.chunks(tr.len()).map(|row| {
        row.iter().zip(tr.iter()).map(|((_, _, bd, _), tw)| act_h(p, bd, *tw)).fold(0.0f64, f64::max)
    }).collect();
    let grid_h = rows.iter().sum::<f64>() + GAP * rows.len().saturating_sub(1) as f64;
    let h = 2.0 + 2.0 * PAD + hh + HEAD_GAP + grid_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let mut ry = y + PAD + 1.0 + hh + HEAD_GAP;
    for (ri, rh) in rows.iter().enumerate() {
        for (ci, tw) in tr.iter().enumerate() {
            let i = ri * tr.len() + ci;
            let Some((tag, bt, bd, on)) = acts.get(i) else { continue };
            let bx = x2 + tr[..ci].iter().sum::<f64>() + GAP * ci as f64;
            let extra: &[&'static str] = if *on { &["on"] } else { &[] };
            act(p, &gk, i, Some(tag), bt, bd, extra, [bx, ry, *tw, *rh]);
        }
        ry += rh + GAP;
    }
    y + h
}

/// A borderless `oskInput` row (`.oskfield.todo-client-id{min-height:56px;font-size:18px}`,
/// `todo.css:1`): painted in a grid track, its placeholder dim.
fn field(p: &mut Painter, parent: &str, idx: usize, label: &str, r: [f64; 4], focused: bool) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("input", &["oskfield", "todo-client-id"], None, idx));
    // `.oskfield.todo-client-id{box-shadow:inset 0 1px 0 rgba(255,255,255,0.035)}` — the base
    // witness records the inset line; it is a RESTING ring, not a focus one (both states carry it).
    p.boxy(r, &style("rgba(255, 255, 255, 0.025)", "", 1.0, super::control_set_ui::field_border(&p.t, focused), 16.0, "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset", tok.fg.as_str(), font("Libre Franklin", 18.0, "700", 0.0)), &key);
    super::control_set_ui::run_at(p, r[0] + 15.0, r[1] + (r[3] - lh_explicit(18.0, 1.2)) / 2.0 + 1.0, r[2] - 30.0, label,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 18.0, "700", 0.0)), &format!("{key}~t0"));
}

/// The card body; `parent` IS `div#ctrltodo`. Returns its height.
pub(crate) fn body(p: &mut Painter, d: Option<&Value>, osk: Option<&super::control_set::OskField>, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let Some(d) = d else { return 0.0 };
    let root = parent.to_string();
    let sync_active = d.get("syncActive").and_then(Value::as_bool).unwrap_or(false);
    let sync_mode = d.get("syncMode").and_then(Value::as_str).unwrap_or("local");
    let (label, detail) = if sync_active {
        ("Microsoft sync linked", "Microsoft is linked. Existing local mappings remain local until you deliberately move a list below; only Microsoft-origin lists mirror to Graph.")
    } else if sync_mode == "microsoft" {
        ("Microsoft sync needs linking", "Tasks stay on this dashboard. No Microsoft account or network connection is required.")
    } else {
        ("Local lists only", "Tasks stay on this dashboard. No Microsoft account or network connection is required.")
    };
    let mut yy = state_card_x(p, &root, 0, &["ctrlstate", "info"], label, detail, x, w, y);

    // `Bottom Lists dock` (`:146-155`).
    let dock_on = d.get("dashboardDock").and_then(Value::as_bool) == Some(true);
    let acts = vec![
        ("set:todo:dock:on".to_string(), "Show bottom Lists dock", "Arm the compact dashboard ticker. It appears automatically when a selected list has an open item.", dock_on),
        ("set:todo:dock:off".to_string(), "Hide bottom Lists dock", "Remove the ticker and restore the dashboard\u{2019}s full available height.", !dock_on),
    ];
    yy = group(p, &root, 1, "ctrl-todo-dashboard-dock", "Bottom Lists dock",
        "Optional dashboard ticker. When armed, it appears only while one selected list has an open item. It uses a bounded in-flow bottom row, so the calendar and sidebar shrink in place instead of being pushed off-screen.",
        &acts, x, w, yy);

    // `Lists shown in Bottom Lists dock` (`:157-174`).
    let (t_on, g_on) = crate::data::settings_page::dock_slots(d);
    let acts = vec![
        ("set:todo:slot:todo".to_string(), "To Do", if t_on { "Shown in the Bottom Lists ticker." } else { "Hidden from the Bottom Lists ticker." }, t_on),
        ("set:todo:slot:grocery".to_string(), "Grocery", if g_on { "Shown in the Bottom Lists ticker." } else { "Hidden from the Bottom Lists ticker." }, g_on),
    ];
    yy = group(p, &root, 2, "ctrl-todo-dashboard-dock-slots", "Lists shown in Bottom Lists dock",
        "Choose which permanent list destinations contribute to the dashboard ticker. This does not change the Apps launcher, list destinations, or any tasks. Choose at least one list.",
        &acts, x, w, yy);

    // `List source` (`:176-189`).
    let acts = vec![
        ("set:todo:src:local".to_string(), "Use local lists", "Keep To Do and Grocery local only.", sync_mode != "microsoft"),
        ("set:todo:src:microsoft".to_string(), "Use Microsoft sync", "Prepare optional Microsoft To Do mirroring.", sync_mode == "microsoft"),
    ];
    yy = group(p, &root, 3, "ctrl-todo-source", "List source",
        "Use local lists as the default household source of truth. Microsoft To Do remains an opt-in mirror and can be paused without deleting local tasks.",
        &acts, x, w, yy);

    // `Optional Microsoft To Do` (`:191-215`) — painted, INERT (D31).
    yy = account_group(p, &root, d, x, w, yy);

    // `List destinations` (`:230-232`).
    yy = map_group(p, &root, d, x, w, yy);

    // `Lists management` (`:239-263`) — the field + `Create list`.
    yy = lists_group(p, &root, osk, sync_active, x, w, yy);

    // The migration-archive card, only when archives exist (`:234-237`).
    if let Some(a) = d.get("archives").and_then(|a| a.as_array()).filter(|a| !a.is_empty()) {
        let n = a.len();
        let label = format!("{n} migration archive{}", if n == 1 { "" } else { "s" });
        yy = state_card_x(p, &root, 7, &["ctrlstate", "info"], &label,
            "Previous-list snapshots are read-only, local to this dashboard, and purge automatically 90 days after migration. Active destination lists are not auto-deleted.",
            x, w, yy);
    }
    yy - y
}

/// `Optional Microsoft To Do` (`:191-215`): the client-ID `oskInput` in the first of four
/// auto-fit tracks, then `Link Microsoft account` / `Cancel link` / `Unlink Microsoft`. D31: the
/// three buttons are painted exactly as the unlinked card shows them and register NO hit.
fn account_group(p: &mut Painter, root: &str, d: &Value, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{root}>{}", seg("div", &["actiongroup", "displaygroup", "ctrl-todo-account"], None, 4));
    let (x2, w2) = (x + PAD + 1.0, w - 2.0 * (PAD + 1.0));
    let title = "Optional Microsoft To Do";
    let detail = "A private public-client application ID is required. The dashboard stores refresh tokens only in its owner-only home-directory file; no token is sent to the browser.";
    let hh = head(p, &key, title, detail, x2, w2, y + PAD + 1.0).max(1.0);
    let tr = tracks_floor(w2, 4, p.vw(), 4);
    let acts: [(&str, &str, &'static str); 3] = [
        ("Link Microsoft account", "Start device-code sign-in after you enter the private client ID.", "on"),
        ("Cancel link", "Stop pending device-code sign-in.", ""),
        ("Unlink Microsoft", "All current App destinations are local. Remove the saved Microsoft token.", "danger requiresconfirm"),
    ];
    let grid_h = acts.iter().map(|(_, bd, _)| act_h(p, bd, tr[1])).fold(0.0f64, f64::max);
    let h = 2.0 + 2.0 * PAD + hh + HEAD_GAP + grid_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let gy = y + PAD + 1.0 + hh + HEAD_GAP;
    // `String(st.clientId||"")` is empty in the unlinked capture: the field shows its placeholder.
    let _ = d;
    field(p, &gk, 0, "Microsoft client ID", [x2, gy, tr[0], grid_h], false);
    for (i, (bt, bd, cls)) in acts.iter().enumerate() {
        let extra: Vec<&'static str> = cls.split(' ').filter(|c| !c.is_empty()).collect();
        let bx = x2 + tr[..i + 1].iter().sum::<f64>() + GAP * (i + 1) as f64;
        act(p, &gk, i, None, bt, bd, &extra, [bx, gy, tr[i + 1], grid_h]);
    }
    y + h
}

/// `List destinations`: the group frame + one `.todo-map-card` per slot (label, the closed select's
/// selected option, `Save mapping`). MEASURED: the card is 180 px — `label` +15, the 54 px
/// `select` and `Save mapping` at +118, `padding:14`/`gap:10` (`todo.css:1`).
fn map_group(p: &mut Painter, root: &str, d: &Value, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{root}>{}", seg("div", &["actiongroup", "displaygroup", "ctrl-todo-map"], None, 5));
    let (x2, w2) = (x + PAD + 1.0, w - 2.0 * (PAD + 1.0));
    let title = "List destinations";
    let detail = "To Do and Grocery are permanent Apps destinations. They start mapped to built-in local lists; each option identifies its Local or Microsoft origin. Changing a destination does not move existing items; use the deliberate migration actions below when you want a copy or fresh start.";
    let hh = head(p, &key, title, detail, x2, w2, y + PAD + 1.0).max(1.0);
    // MEASURED: the card is 167 px — `label` 17 at +15, the 54 px select at +42 and a 46 px
    // `Save mapping` row at +106, `padding:14`/`gap:10`/1 px border (`todo.css:1`).
    let card_h = 167.0;
    let h = 2.0 + 2.0 * PAD + hh + HEAD_GAP + card_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let tr = tracks_floor(w2, 2, p.vw(), 2);
    let lists = d.get("lists").and_then(|l| l.as_array()).cloned().unwrap_or_default();
    let map = d.get("map");
    let cy = y + PAD + 1.0 + hh + HEAD_GAP;
    for (i, slot) in ["todo", "grocery"].iter().enumerate() {
        let cx = x2 + tr[..i].iter().sum::<f64>() + GAP * i as f64;
        let card = format!("{gk}>{}", seg("div", &["todo-map-card"], None, i));
        // `.todo-map-card{background:rgba(255,255,255,0.043)}` — the base witness's own fill.
        p.boxy([cx, cy, tr[i], card_h], &style("rgba(255, 255, 255, 0.043)", "", 1.0, tok.line.as_str(), 16.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &card);
        let lk = format!("{card}>{}", seg("div", &["settinglabel"], None, 0));
        let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
        let name_label = if *slot == "todo" { "To Do destination" } else { "Grocery destination" };
        // MEASURED: the label's run sits 15 px into the card (14 padding + border).
        p.run([cx + 15.0, cy + 15.0, tr[i] - 30.0, 17.0], name_label, &lst, &format!("{lk}~t0"));
        let want = map.and_then(|m| m.get(slot)).and_then(Value::as_str).map(str::to_string)
            .unwrap_or_else(|| if *slot == "todo" { "local-todo".into() } else { "local-grocery".into() });
        let list = lists.iter().find(|l| l.get("id").and_then(|i| i.as_str()) == Some(want.as_str())).cloned().unwrap_or(Value::Null);
        let name = list.get("displayName").or_else(|| list.get("id")).and_then(|n| n.as_str()).unwrap_or("(no list)");
        let sel = format!("{card}>{}", seg("select", &["todo-map-select"], None, 1));
        p.boxy([cx + 15.0, cy + 42.0, tr[i] - 30.0, 54.0], &style("rgba(0, 0, 0, 0.16)", "", 1.0, tok.line.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0)), &sel);
        super::control_set_ui::run_at(p, cx + 27.0, cy + 42.0 + (54.0 - lh_explicit(16.0, 1.2)) / 2.0, tr[i] - 54.0,
            &format!("{name} \u{b7} {}", origin(&list)),
            &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0)), &format!("{sel}~t0"));
        // `Save mapping`: a `cbtn.on` filling the card's last row; its run sits +118 in the card.
        let save = format!("{card}>{}", seg("button", &["cbtn", "on"], None, 0));
        let by = cy + 106.0;
        let bh = 46.0;
        p.boxy([cx + 15.0, by, tr[i] - 30.0, bh], &style("rgba(143, 196, 166, 0.18)", "", 1.0, "rgba(143, 196, 166, 0.68)", 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &save);
        let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0));
        let tw = run_width(p, "Save mapping", &st);
        let sx = cx + 15.0 + ((tr[i] - 30.0) - tw) / 2.0;
        // MEASURED: the `.cbtn.on` label's first glyph records at +118 in the card (the 17 px
        // run's line box sits 1.8 px above its glyph in this face, hence the +119.8).
        p.run([sx, cy + 119.8, tw.max(1.0), 17.0], "Save mapping", &st, &format!("{save}~t0"));
        p.hit([cx + 15.0, by, tr[i] - 30.0, bh], &format!("set:todo:save:{slot}"));
    }
    y + h
}

/// `Lists management`: the group frame, the `New list name` field and `Create list`.
fn lists_group(p: &mut Painter, root: &str, osk: Option<&super::control_set::OskField>, sync_active: bool, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{root}>{}", seg("div", &["actiongroup", "displaygroup", "ctrl-todo-lists"], None, 6));
    let (x2, w2) = (x + PAD + 1.0, w - 2.0 * (PAD + 1.0));
    let title = "Lists management";
    let detail = if sync_active {
        "Create a Microsoft list, then map an icon to it. Local lists remain the write-first source."
    } else {
        "Create another local list for this dashboard. Microsoft sync is optional."
    };
    let hh = head(p, &key, title, detail, x2, w2, y + PAD + 1.0).max(1.0);
    let bd = if sync_active { "Create a list in Microsoft To Do." } else { "Create a local list on this dashboard." };
    let tr = tracks_floor(w2, 2, p.vw(), 2);
    let grid_h = act_h(p, bd, tr[1]);
    let h = 2.0 + 2.0 * PAD + hh + HEAD_GAP + grid_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let gy = y + PAD + 1.0 + hh + HEAD_GAP;
    // `oskInput("New list name")` (`:240`) — the live keyboard's fourth Settings field.
    let focused = osk.is_some_and(|o| o.tag == "osk:todo:new");
    let ik = format!("{gk}>{}", seg("input", &["oskfield", "todo-new-list"], None, 0));
    p.boxy([x2, gy, tr[0], grid_h], &style("rgba(255, 255, 255, 0.025)", "", 1.0, super::control_set_ui::field_border(&p.t, focused), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &ik);
    p.hit([x2, gy, tr[0], grid_h], "osk:todo:new");
    match osk.filter(|o| o.tag == "osk:todo:new") {
        Some(o) => super::control_set_ui::osk_value(p, &ik, [x2, gy, tr[0], grid_h], "New list name", &o.text, o.caret, 17.0, 700),
        None => super::control_set_ui::run_at(p, x2 + 15.0, gy + (grid_h - lh_explicit(17.0, 1.2)) / 2.0 + 1.0, tr[0] - 30.0,
            "New list name", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &format!("{ik}~t0")),
    }
    act(p, &gk, 0, Some("set:todo:create"), "Create list", bd, &[], [x2 + tr[0] + GAP, gy, tr[1], grid_h]);
    y + h
}
