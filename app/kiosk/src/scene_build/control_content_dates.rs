//! F22i — Messages sections 4 (Birthdays) and 5 (Celebrations): the `specialdaterow` list, the
//! single-action rows and the two-field editors.
//!
//! Quoted: `specialDateRow` (`control-special-feeds.js:10-21`) — `span.ct` (the name/label),
//! `span.cm` (the date), `Edit` + confirm-armed `Del`; `.specialdaterow{grid-template-columns:
//! minmax(0,1fr) minmax(78px,auto) minmax(78px,auto);column-gap:12px}` and
//! `.specialdaterow .cbtn{min-width:78px}` (`message-scroll-feed.css:356-364`). The editors are
//! `msgField("Name")+msgField("Birthday")` / `msgField("Label")+msgField("Date")` with the JS's own
//! details (`:44-47`, `:88-91`).
use super::control::Painter;
use super::control_content::ContentModel;
use super::control_content_ui as ui;
use super::keys::seg;

use serde_json::Value;

fn missing(p: &mut Painter, m: &ContentModel, sec: usize, hk: &str, what: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let (kind, title, detail) = match &m.cards[sec].err {
        Some(e) => ("bad", format!("{what} unavailable"), e.clone()),
        None => ("info", format!("Loading {}…", what.to_lowercase()), "Reading the saved entries.".to_string()),
    };
    ui::state_card(p, hk, 0, kind, &title, &detail, bx, bw, top) - top
}

/// The shared two-field special-date card.
#[allow(clippy::too_many_arguments)]
fn card(p: &mut Painter, m: &ContentModel, sec: usize, hk: &str, bx: f64, bw: f64, top: f64, what: &str, intro: (&str, &str), add: (&str, &str), fields: [(&str, &str, Option<&str>); 2], list: &str, kind: &str, key_field: &str) -> f64 {
    let tok = p.t.clone();
    if !m.has(sec) {
        return missing(p, m, sec, hk, what, bx, bw, top);
    }
    let Some(data) = m.cards[sec].data.as_ref() else { return 0.0 };
    let mut y = top;
    // The state card and the action grid are adjacent (no 12 px rhythm between them; measured on
    // `controlbday`: card bottom 766 = the grid's top).
    y += ui::state_card(p, hk, 0, "info", intro.0, intro.1, bx, bw, y) - y;
    let form = m.form.filter(|f| f.sec == sec);
    if form.is_none() {
        let act = [(format!("{}|{}", add.0, add.1), true, false)];
        // `.msgactiongrid{margin-bottom:8px}` (`message-scroll-feed.css:125-132`).
        y += ui::action_grid(p, hk, 1, true, &act, bx, bw, y) - y + 8.0;
    } else if let Some(f) = form {
        let fk = format!("{hk}>{}", seg("div", &["compeditor"], None, 1));
        p.boxy([bx, y, bw, 0.0], &super::control::style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0)), &fk);
        let mut fy = y;
        for (i, (label, tag, detail)) in fields.iter().enumerate() {
            fy = ui::field(p, &fk, i, label, &f.fields[i], *detail, tag, m.osk.as_ref(), bx, bw, fy) + 12.0;
        }
        let save = format!("{}|{}", if f.id.is_some() { "Save" } else { "Add" }, if f.id.is_some() { fields[0].0 } else { add.1 });
        let tag = if sec == 3 { "msg:bday-save" } else { "msg:celeb-save" };
        let items = [(save.replace("|", "|"), true, false)];
        let mut items2: Vec<(String, bool, bool)> = vec![(format!("{tag}|{}", if f.id.is_some() { if sec == 3 { "Save birthday" } else { "Save celebration" } } else { add.1 }), true, false)];
        items2.push((String::from("msg:cancel|Cancel"), false, false));
        let _ = items;
        fy = ui::action_grid(p, &fk, 2, false, &items2, bx, bw, fy);
        return fy - top;
    }
    let rows: Vec<&Value> = data.get("items").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let lk = ui::list_panel(p, hk, 2, list, bx, bw, y, list_h(rows.len()));
    let mut ry = y + 9.0;
    if rows.is_empty() {
        let (t, d) = if sec == 3 { ("No birthdays yet", "Add birthdays here or through the installer setup questions.") } else { ("No celebrations yet", "Add anniversaries, special dates, or one-time reminders here.") };
        ry = ui::state_card(p, &lk, 0, "empty", t, d, bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    let pre = if sec == 3 { "msg:bday" } else { "msg:celeb" };
    for (i, r) in rows.iter().enumerate() {
        let id = r.get("id").and_then(Value::as_i64).unwrap_or(0);
        let text = r.get(key_field).and_then(Value::as_str).unwrap_or("");
        let date = r.get("date").and_then(Value::as_str).unwrap_or("");
        ry = ui::row(p, &lk, i, "specialdaterow", "", text, date, Some((&format!("{pre}-edit:{id}"), "Edit")), Some((&format!("{pre}-del:{id}"), "Delete")), ("", false), bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    let _ = kind;
    u_done(y, list_h(rows.len()), top)
}

/// The card's body ends at the list's bottom (the rows sit inside its 1 px border + 8 px padding).
fn u_done(y: f64, lh: f64, top: f64) -> f64 {
    (y + lh) - top
}

fn list_h(n: usize) -> f64 {
    2.0 + 16.0 + (n.max(1) as f64) * 66.0 + (n.max(1) as f64 - 1.0) * 8.0 + if n == 0 { 39.0 } else { 0.0 }
}

/// `renderCtrlBirthdays` (`control-special-feeds.js:22-65`).
pub(crate) fn birthdays(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    card(
        p, m, 3, hk, bx, bw, top,
        "Birthdays",
        ("Birthday messages", "Birthdays are recorded by the installer, shown on the calendar, and create high-priority birthday messages on their date."),
        ("msg:bday-add", "Add birthday"),
        [("Name", "msg:focus:0", None), ("Birthday", "msg:focus:1", Some("Use MM-DD. Dashes are inserted automatically."))],
        "specialdatelist", "birthday", "name",
    )
}

/// `renderCtrlCelebrations` (`control-special-feeds.js:66-109`).
pub(crate) fn celebrations(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    card(
        p, m, 4, hk, bx, bw, top,
        "Celebrations",
        ("Celebrations", "Celebrations and special dates are used by the generated Celebrations calendar. Changes refresh generated calendars and the event cache."),
        ("msg:celeb-add", "Add celebration"),
        [("Label", "msg:focus:0", None), ("Date", "msg:focus:1", Some("Use MM-DD for yearly dates or YYYY-MM-DD for a one-time date."))],
        "specialdatelist", "celebration", "label",
    )
}
