//! F22j — the People card body (`#ctrlpeople`, `renderPeopleControlPayload`, `control-people.js:306-330`).
//!
//! CSS, quoted (`control/people.css`):
//! `.people-editor,.people-group,.people-row,.people-confirm{display:grid;gap:10px}` (`:3`),
//! `.people-editor{padding:15px;border:1px solid var(--line);border-radius:16px;background:var(--card)}`
//! (`:4`), `.people-editor-title{18px;850;1.22}` (`:5`), `.people-editor-note{margin-top:-4px;
//! 14px;1.4;dim}` (`:6`), `.people-field{display:grid;gap:7px}`, `.people-field-label{13px;800;.04em;
//! uppercase;dim}` (`:7-9`), `.people-add-controls{grid-template-columns:minmax(0,1fr) auto;gap:10px;
//! align-items:end}` (`:10`), `.people-add-actions .cbtn{min-height:52px}` (`:11-12`),
//! `.people-group{margin-top:14px}` (`:13`), `.people-row{padding:12px;border:1px solid var(--line);
//! border-radius:12px;background:var(--panel)}` (`:14`), `.people-row-title{display:flex;
//! align-items:center;justify-content:space-between;gap:10px}` (`:15`),
//! `.people-state{padding:3px 8px;border:1px solid var(--line);border-radius:999px;font-size:.78em;
//! font-weight:700}` with `.active{background:color-mix(in srgb,var(--good) 18%,var(--panel))}` (`:17-19`),
//! `.people-impact{font-size:.84em;color:var(--muted)}` (`:20`), `.people-inbox-state{font-size:.86em;
//! font-weight:700;dim}` (`:35`), `.people-notifications{display:grid;gap:9px;padding:11px;border:1px
//! solid var(--line);border-radius:12px;background:var(--card)}` (`:38`),
//! `.people-notification-status{font-size:.84em;line-height:1.35;muted}` (`:40`).
//!
//! The card's own root is `div#ctrlpeople[data-people-control-root]`; `.ctrlsec-people .ctrlsecbody`
//! keeps `min-height:0` (`:2`).
use serde_json::Value;

use super::control::Painter;
use super::control_set_ui::{state_card, copy};
use super::keys::seg;
use super::control::{font, lh_explicit, style};

fn people(d: &Value) -> Vec<Value> {
    d.get("people").and_then(|p| p.as_array()).cloned().unwrap_or_default()
}

fn name_of(person: &Value) -> String {
    let n = person.get("name").and_then(|n| n.as_str()).unwrap_or("Former household member").trim();
    if n.is_empty() { "Former household member".into() } else { n.to_string() }
}

/// `peopleImpactText` (`control-people.js:19-29`): `N routine(s) · N chore(s) · …`, else the empty
/// phrase.
fn impact_text(person: &Value) -> String {
    let labels = [("routines", "routine"), ("chores", "chore"), ("maintenance", "maintenance task"),
        ("todo", "To Do item"), ("grocery", "Grocery item"), ("messages", "private message")];
    let impact = person.get("impact");
    let parts: Vec<String> = labels.iter().filter_map(|(k, l)| {
        let n = impact.and_then(|i| i.get(*k)).and_then(|x| x.as_f64()).unwrap_or(0.0);
        (n > 0.0).then(|| format!("{} {}{}", n as i64, l, if n == 1.0 { "" } else { "s" }))
    }).collect();
    if parts.is_empty() { "No current assignments".into() } else { parts.join(" · ") }
}

/// The card body; returns its height. `parent` IS `div#ctrlpeople` (the card host).
///
/// MEASURED (capture `controlsetpeople`): the roster's vertical chain, all glyph tops relative to
/// the row's own top — name 15, state pill 13 (25 px tall, right-aligned), description 48, impact
/// 79, inbox state 108, the notifications block 138 (its title 149, notes 176 / 200), the action
/// row 261 (48 px buttons) and a 321 px row; an ARCHIVED row has no notifications block, so its
/// actions sit at 124 and the row is 184. The sizes are the CSS's em chain over the console's 18 px
/// base: `.people-state` .78em = 14.0, `.people-impact` .84em = 15.0, `.people-inbox-state`
/// .86em = 15.0 (the port's 0.78 x 16 reading put the pill 7 px narrow).
pub(crate) fn body(
    p: &mut Painter,
    d: Option<&Value>,
    confirm: Option<(&str, &str)>,
    rename: Option<&crate::kiosk::apps::control_pages::control_people_acts::RenameForm>,
    pin_form: Option<&crate::kiosk::apps::control_pages::control_people_acts::PinForm>,
    osk: Option<&super::control_set::OskField>,
    parent: &str,
    x: f64,
    w: f64,
    y: f64,
) -> f64 {
    let tok = p.t.clone();
    let Some(d) = d else { return 0.0 };
    let root = parent.to_string();
    let note = d.get("note").and_then(|n| n.as_str()).unwrap_or("People are shared by household apps. Manage them here once.");
    let mut yy = state_card(p, &root, 0, "info", "Shared household roster", note, x, w, y);

    // ---- peopleAddForm (`control-people.js:181-209`) -----------------------
    // MEASURED: the editor sits FLUSH under the state card (no gap), the group label 14 below it.
    let form = format!("{root}>{}", seg("section", &["people-editor", "people-add-editor"], None, 0));
    let x2 = x + 16.0;
    let w2 = w - 32.0;
    // MEASURED: title 16, note 28 below it, the field's label 56, the 52 px input 79, then the
    // editor's 16 px bottom padding -> 163.
    let inner = 163.0;
    p.boxy([x, yy, w, inner], &style("rgba(255, 255, 255, 0.045)", "", 1.0, tok.line.as_str(), 16.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &form);
    let tk = format!("{form}>{}", seg("div", &["people-editor-title"], None, 0));
    super::control_set_ui::run_at(p, x2, yy + 16.0, w2, "Add household member",
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &format!("{tk}~t0"));
    let nk = format!("{form}>{}", seg("div", &["people-editor-note"], None, 1));
    super::control_set_ui::run_at(p, x2, yy + 44.0, w2, "Add people once, then assign household work wherever it belongs.",
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{nk}~t0"));
    // `.people-add-controls{grid-template-columns:minmax(0,1fr) auto;gap:10px;align-items:end}`
    let add_w = super::control_set_ui::pill_w(p, "Add person", 15.0, 800);
    let field_w = w2 - 10.0 - add_w;
    let fk = format!("{form}>{}", seg("div", &["people-add-controls"], None, 2));
    let lab = format!("{fk}>{}", seg("label", &["people-field"], None, 0));
    let lk = format!("{lab}>{}", seg("span", &["people-field-label"], None, 0));
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    lst.font.text_transform = "uppercase".into();
    super::control_set_ui::run_at(p, x2, yy + 72.0, field_w, "Name", &lst, &format!("{lk}~t0"));
    let ik = format!("{lab}>{}", seg("input", &["oskfield"], None, 0));
    // F22m: the add field's LIVE state — the seam's typed name replaces the placeholder and the
    // caret rides the value (`consistency.css:50-68`, the same rule the Location editor uses).
    let focused = osk.is_some_and(|o| o.tag == "osk:people:add");
    let bc = super::control_set_ui::field_border(&p.t, focused);
    p.boxy([x2, yy + 95.0, field_w, 52.0],
        &style(tok.panel.as_str(), "", 1.0, bc, 10.0, "rgba(255, 255, 255, 0.035) 0px 1px 0px 0px inset", tok.fg.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &ik);
    p.hit([x2, yy + 95.0, field_w, 52.0], "osk:people:add");
    if let Some(o) = osk.filter(|o| o.tag == "osk:people:add") {
        super::control_set_ui::osk_value(p, &ik, [x2, yy + 95.0, field_w, 52.0], "Person name", &o.text, o.caret, 17.0, 700);
    } else {
        super::control_set_ui::run_at(p, x2 + 15.0, yy + 95.0 + (52.0 - lh_explicit(17.0, 1.2)) / 2.0 + 1.0, field_w - 30.0,
            "Person name", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 17.0, "700", 0.0)), &format!("{ik}~t0"));
    }
    let ar = format!("{fk}>{}", seg("div", &["ctrlrow", "compact", "people-add-actions"], None, 0));
    super::control_set_ui::pill(p, &ar, 0, "set:people:add", "Add person", &["on"], x2 + field_w + 10.0, yy + 99.0, add_w, 48.0);
    yy += inner;

    // ---- Active people -----------------------------------------------------
    yy += 14.0;
    let active: Vec<Value> = people(d).into_iter().filter(|p| p.get("state").and_then(|s| s.as_str()) == Some("active")).collect();
    let archived: Vec<Value> = people(d).into_iter().filter(|p| p.get("state").and_then(|s| s.as_str()) != Some("active")).collect();
    let group = format!("{root}>{}", seg("section", &["people-group"], None, 1));
    let glk = format!("{group}>{}", seg("div", &["settinglabel"], None, 0));
    // `.settinglabel`'s only colour rule is `#ctrluisettings .settinglabel{color:var(--dim)}`
    // (`display-profile.css:18`); OUTSIDE `#ctrluisettings` (this card) nothing matches, so the run
    // inherits the card's `--fg` — which is what the capture records.
    let mut gst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    gst.font.text_transform = "uppercase".into();
    super::control_set_ui::run_at(p, x, yy, w, "Active people", &gst, &format!("{glk}~t0"));
    yy += 31.0;
    if active.is_empty() {
        let dk = format!("{group}>{}", seg("div", &["settingdesc"], None, 1));
        yy = copy(p, &dk, "Add the people who share household work. Grocery, To Do, Maintenance, Routines, Chore Wheel, and Family Message Board remain usable without assignments.", 16.0, 1.35, tok.fg.as_str(), 400, x, w, yy);
    }
    for (i, person) in active.iter().enumerate() {
        yy = row(p, person, i, confirm, rename, pin_form, osk, &group, x, w, yy) + 10.0;
    }
    if !archived.is_empty() {
        yy += 4.0;
        let ag = format!("{root}>{}", seg("section", &["people-group", "people-archived-group"], None, 2));
        // `.people-archived-group{opacity:.86}` (`people.css:25`): ONE group over the whole archived
        // block — its label run and every row's runs — entered once here and composed into each item
        // (FX26s). The `.people-state.archived` pill inside it pushes its own `.72`, so the leaf
        // lands on .6192 because two independent CSS rules multiply, never because a port restated a
        // product: `people.css:19`.
        let prev = p.op_enter(0.86);
        let alk = format!("{ag}>{}", seg("div", &["settinglabel"], None, 0));
        super::control_set_ui::run_at(p, x, yy, w, "Archived people", &gst, &format!("{alk}~t0"));
        yy += 31.0;
        for (i, person) in archived.iter().enumerate() {
            yy = row(p, person, i, confirm, rename, pin_form, osk, &ag, x, w, yy) + 10.0;
        }
        p.op_restore(prev);
    }
    (yy - y - 10.0).max(0.0)
}

/// One `section.people-row`. FX66-1/FX66-2: a row whose person owns the rename or inbox-PIN form
/// paints THAT form in place of its action row (`peopleRow`'s early returns, `control-people.js:296-304`).
#[allow(clippy::too_many_arguments)]
fn row(
    p: &mut Painter,
    person: &Value,
    idx: usize,
    confirm: Option<(&str, &str)>,
    rename: Option<&crate::kiosk::apps::control_pages::control_people_acts::RenameForm>,
    pin_form: Option<&crate::kiosk::apps::control_pages::control_people_acts::PinForm>,
    osk: Option<&super::control_set::OskField>,
    group: &str,
    x: f64,
    w: f64,
    y: f64,
) -> f64 {
    let tok = p.t.clone();
    let rk = format!("{group}>{}", seg("section", &["people-row"], None, idx));
    let x2 = x + 13.0;
    let w2 = w - 26.0;
    let active = person.get("state").and_then(|s| s.as_str()) == Some("active");
    let id = person.get("id").and_then(|i| i.as_str()).unwrap_or("");
    let name = name_of(person);
    let desc = if active {
        "Available for new household assignments and a private Message Board inbox."
    } else {
        "Not available for new work; existing responsibility remains visible."
    };
    let impact = impact_text(person);
    let showing_confirm = confirm.is_some_and(|(_, pid)| pid == id);
    // F22m: an ACTIVE row's notification card grows with its branch (the ready branch adds the
    // toggle row + the last-delivery status), so the action row and the row's height follow it.
    // MEASURED (base witness `controlsetpeople_1920x1080_base`, the no-route branch): notif block
    // 137..249 (112 px), actions at 260, row 321 — the 11 px between the block and the action row is
    // the grid's own gap. The block is content-sized in the base frame (the lite tier's
    // `contain:layout paint` truncated it), so the action row and the row's height FOLLOW it.
    let notif_h = if active { super::control_set_notify::notif_height(p, person, w2) } else { 0.0 };
    let act_off = if active { 137.0 + notif_h + 11.0 } else { 112.0 };
    // FX66-1/FX66-2: the editor REPLACES the action row, one grid gap under the notifications block
    // (or under the impact line on an archived row). Its own height decides the row's.
    let editor = rename.filter(|r| r.id == id).map(|_| (true, super::control_set_person::rename_h(p)));
    let editor = editor.or_else(|| pin_form.filter(|f| f.id == id).map(|_| (false, super::control_set_person::pin_h(p, w2))));
    let form_top = if active { 137.0 + notif_h + 10.0 } else { act_off };
    let h = if let Some((_, eh)) = editor {
        form_top + eh + 12.0
    } else if showing_confirm {
        254.0
    } else if active {
        // 260 + 48 px of actions + 13 px of row padding below them.
        act_off + 61.0
    } else {
        170.0
    };
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.025)", "", 1.0, tok.line.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "400", 0.0)), &rk);

    // `.people-row-title{display:flex;align-items:center;justify-content:space-between;gap:10px}`
    let tk = format!("{rk}>{}", seg("div", &["people-row-title"], None, 0));
    let label = if active { "Active" } else { "Archived" };
    let pill_lh = lh_explicit(14.0, 1.35);
    let pill_h = 25.0;
    let pill_w = super::control_disp_util::run_width(p, label,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "700", 0.0))) + 18.0;
    let state_cls = if active { "active" } else { "archived" };
    let sk = format!("{tk}>{}", seg("span", &["people-state", state_cls], None, 0));
    // `.people-state.archived{opacity:.72}` (`people.css:19`) — the pill is its own group over its
    // fill and its label run; nested in the archived block's `.86` it composes to .6192 (FX26s).
    let sprev = if active { 1.0 } else { p.op_enter(0.72) };
    let sx = x2 + w2 - pill_w;
    // `.people-state.active{background:color-mix(in srgb,var(--good,#5ebd75) 18%,var(--panel))}`
    // (`people.css:18`) — `--good` is undefined and the fallback `#5ebd75` applies. `color-mix`
    // resolves to a float `color(srgb … / .2005)` (18 % of good over the panel's .025), which is
    // the capture's `110.46, 195.75, 131.11 @ .2005`.
    let panel = crate::visual::varcolor::parse(tok.panel.as_str()).unwrap_or_else(|| crate::visual::varcolor::Rgba::srgb(1.0, 1.0, 1.0, 0.025));
    let good = crate::visual::varcolor::parse("#5ebd75").unwrap_or_else(|| crate::visual::varcolor::Rgba::srgb(94.0 / 255.0, 189.0 / 255.0, 117.0 / 255.0, 1.0));
    let active_bg = crate::visual::varcolor::mix(good, 18.0, panel).css();
    p.boxy([sx, y + 13.0, pill_w, pill_h],
        &style(if active { active_bg.as_str() } else { "rgba(255, 255, 255, 0.033)" }, "", 1.0, tok.line.as_str(), 999.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "700", 0.0)), &sk);
    p.centred(sx + 9.0, pill_w - 18.0, y + 13.0 + (pill_h - pill_lh) / 2.0, label,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "700", 0.0)), &format!("{sk}~t0"), pill_lh);
    p.op_restore(sprev);
    let nk = format!("{tk}>{}", seg("strong", &[], None, 0));
    super::control_set_ui::run_at(p, x2, y + 15.0, w2 - pill_w - 10.0, &name,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0)), &format!("{nk}~t0"));
    let dk = format!("{rk}>{}", seg("div", &["settingdesc"], None, 1));
    super::control_set_ui::run_at(p, x2, y + 48.0, w2, desc,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "400", 0.0)), &format!("{dk}~t0"));
    let ik = format!("{rk}>{}", seg("div", &["people-impact"], None, 2));
    // `.people-impact{…color:var(--muted)}` (`people.css:20`) but `--muted` is UNDEFINED in
    // `dashboard/base.css:30-40` → the declaration is invalid at computed-value time and the run
    // inherits `--fg`; the capture records `rgb(232, 232, 234)`.
    super::control_set_ui::run_at(p, x2, y + 79.0, w2, &impact,
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "400", 0.0)), &format!("{ik}~t0"));
    if active {
        let sk2 = format!("{rk}>{}", seg("div", &["people-inbox-state"], None, 3));
        let configured = person.get("inboxPinConfigured").and_then(|b| b.as_bool()) == Some(true);
        super::control_set_ui::run_at(p, x2, y + 108.0, w2, if configured { "Personal inbox PIN: Set" } else { "Personal inbox PIN: Not set" },
            &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 15.0, "700", 0.0)), &format!("{sk2}~t0"));
        super::control_set_notify::notifications(p, person, &rk, x2, w2, y + 137.0);
    }
    if let Some((is_rename, _)) = editor {
        // `peopleRenameForm(person)` / `peopleInboxPINForm(person)` — the row's last grid child.
        let fy = y + form_top;
        if is_rename {
            if let Some(f) = rename {
                super::control_set_person::rename_form(p, f, osk, &rk, x2, w2, fy);
            }
        } else if let Some(f) = pin_form {
            super::control_set_person::pin_form(p, person, f, &rk, x2, w2, fy);
        }
        return y + h;
    }
    let act_top = y + act_off;
    let ar = format!("{rk}>{}", seg("div", &["ctrlrow", "compact", "people-row-actions"], None, if active { 4 } else { 3 }));
    let mut bx = x2;
    let mut i = 0usize;
    let mut items: Vec<(String, String, Vec<&'static str>)> = Vec::new();
    if showing_confirm {
        let kind = confirm.map(|(k, _)| k).unwrap_or("");
        if kind == "remove-pin" {
            items.push((format!("set:people:confirm-pin-remove:{id}"), "Remove inbox PIN".into(), vec!["danger"]));
            items.push((format!("set:people:cancel:{id}"), "Keep PIN".into(), vec![]));
        } else {
            items.push((format!("set:people:confirm-archive:{id}"), "Archive person".into(), vec!["danger"]));
            items.push((format!("set:people:cancel:{id}"), "Cancel".into(), vec![]));
        }
    } else if active {
        let configured = person.get("inboxPinConfigured").and_then(|b| b.as_bool()) == Some(true);
        items.push((format!("set:people:rename:{id}"), "Rename".into(), vec![]));
        items.push((format!("set:people:pin:{id}"), if configured { "Change inbox PIN".into() } else { "Set inbox PIN".into() }, vec![]));
        if configured {
            items.push((format!("set:people:pin-remove:{id}"), "Remove inbox PIN".into(), vec![]));
        }
        items.push((format!("set:people:archive:{id}"), "Archive".into(), vec![]));
        items.push((format!("set:people:remove:{id}"), "Remove".into(), vec!["danger"]));
    } else {
        // `peopleRow` keeps `Rename` for archived rows too (`control-people.js:316,325-326`).
        items.push((format!("set:people:rename:{id}"), "Rename".into(), vec![]));
        items.push((format!("set:people:restore:{id}"), "Restore".into(), vec!["on"]));
        items.push((format!("set:people:remove:{id}"), "Remove".into(), vec!["danger"]));
    }
    for (tag, label, extra) in &items {
        let bw = super::control_set_ui::pill_w(p, label, 15.0, 800);
        super::control_set_ui::pill(p, &ar, i, tag, label, extra, bx, act_top, bw, 48.0);
        bx += bw + 12.0;
        i += 1;
    }
    y + h
}
