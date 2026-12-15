//! F22i — the Dashboard Control MESSAGES page (`#ctrlpage-content`), sections 1-3 and 6 in this
//! module and 4, 5, 7, 8 in `control_content_dates.rs` / `control_content_feed.rs`.
//!
//! Eight `details.ctrlsec[data-lazy]` cards in `app/index.html:114-121` order. The page is
//! `data-accordion` + `data-lazy`, so 1.5.26 opens ONE card at a time and each body is rendered on
//! its first `toggle` only (`control-lazy-loader.js`), which is why a card that has never been
//! opened paints no body rows at all. The frame is `control_overview::section` (the shared card).
//!
//! Bodies are quoted per section in `kiosk/apps/control_content.rs`; a card's children sit in its
//! `div#<host>` and are 12 px apart (`message-forms.css:202`).
use serde_json::Value;

use super::control::{ControlSpec, Painter};
use super::control_content_ui as ui;
use super::control_overview::{body_rail, page_root, section};
use super::keys::seg;
use super::Rect;

use crate::kiosk::apps::control_content::{Card, SECTIONS};
use crate::kiosk::apps::control_content_form::{Form, DURATIONS, RECURRENCE, WEIGHTS};
/// One card's payloads + editor state, borrowed for the paint.
pub struct ContentModel<'a> {
    pub cards: &'a [Card; 8],
    pub search: &'a crate::kiosk::textfield::TextField,
    pub form: Option<&'a Form>,
    pub builtins: &'a [Value],
    pub drawer: bool,
    pub providers_open: bool,
    pub removed: &'a [String],
    pub cleared: bool,
    /// FX67-1: the focus test's live hold on the keyboard, if any.
    pub osk: Option<crate::scene_build::control_set::OskField>,
}

impl ContentModel<'_> {
    pub(crate) fn has(&self, sec: usize) -> bool {
        self.cards[sec].data.is_some()
    }
}

/// The page. `cursor` is the ABSOLUTE content y (`page[1] + 12 - scroll`).
pub(crate) fn content(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = page_root(root, "content");
    let (bx, bw) = body_rail(page);
    let mut y = *cursor;
    for (i, (title, _slug)) in SECTIONS.iter().enumerate() {
        let key = format!("{root}>{}", seg("details", &["ctrlsec"], None, i));
        let open = spec.content_open == Some(i);
        y = section(p, title, &key, &format!("content:{i}"), page, y, open, spec.profile, |p, top| {
            body(p, spec, i, &key, bx, bw, top)
        }) + 12.0;
    }
    *cursor = y;
    y
}

/// The card's `div.ctrlsecbody[0] > div#<host>[0]` owner key.
fn host(key: &str, id: &str) -> String {
    format!("{key}>div.ctrlsecbody[0]>{}", seg("div", &[], Some(id), 0))
}

/// One card's body height. A card that never opened has NO body (`data-lazy`).
fn body(p: &mut Painter, spec: &ControlSpec, idx: usize, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    if spec.content_open != Some(idx) {
        return 0.0;
    }
    let Some(m) = spec.content else { return 0.0 };
    match idx {
        0 => personal(p, m, &host(key, "ctrlcomp"), bx, bw, top),
        1 => temporary(p, m, &host(key, "ctrltempmsg"), bx, bw, top),
        2 => scheduled(p, m, &host(key, "ctrlschedmsg"), bx, bw, top),
        3 => super::control_content_dates::birthdays(p, m, &host(key, "ctrlbirthdays"), bx, bw, top),
        4 => super::control_content_dates::celebrations(p, m, &host(key, "ctrlcelebrations"), bx, bw, top),
        5 => super::control_content_builtins::card(p, m, &host(key, "ctrlbuiltins"), bx, bw, top),
        6 => super::control_content_feed::feeds(p, m, &host(key, "ctrlfeeds"), bx, bw, top),
        7 => super::control_content_feed::sources(p, m, &host(key, "ctrlsources"), bx, bw, top),
        _ => 0.0,
    }
}

/// The loading/error state a card paints while its first read is in flight (the capture always has
/// the accepted payload, so the gate sees the rows).
pub(super) fn loading(p: &mut Painter, m: &ContentModel, sec: usize, hostkey: &str, what: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let (kind, title, detail) = match &m.cards[sec].err {
        Some(e) => ("bad", format!("{what} unavailable"), e.clone()),
        None => ("info", format!("Loading {what}…"), "Preparing the card's data.".to_string()),
    };
    ui::state_card(p, hostkey, 0, kind, &title, &detail, bx, bw, top) - top
}

/// `c.msgField(...)`/`msgWeightPicker` stack: each child is 12 px below the previous one.
pub(super) fn row_add(y: f64, h: f64) -> f64 {
    y + h + 12.0
}

// ---------------------------------------------------------------- 1. Personal messages
fn personal(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(0) {
        return loading(p, m, 0, hk, "Messages", bx, bw, top);
    }
    let Some(data) = m.cards[0].data.as_ref() else { return 0.0 };
    let mut y = top;
    match m.form.filter(|f| f.sec == 0) {
        // `editor(c)` (`control-content-osk.js:153-178`): the search bar is hidden (`top.hidden`),
        // the list is replaced by `div.compeditor` with its own 12 px child rhythm.
        Some(f) => {
            let ek = format!("{hk}>{}", seg("div", &["compeditor"], None, 0));
            p.boxy([bx, y, bw, 0.0], &style_transparent(&tok), &ek);
            let half = (bw - 8.0) / 2.0;
            let fh = ui::field(p, &ek, 0, "Message", &f.fields[0], None, "msg:focus:0", m.osk.as_ref(), bx, bw, y);
            y = row_add(y, fh - y);
            let fh = ui::field(p, &ek, 1, "Optional date", &f.fields[1], Some("Use MM-DD when a message should only show on one date each year."), "msg:focus:1", m.osk.as_ref(), bx, bw, y);
            y = row_add(y, fh - y);
            let _ = half;
            let opts: Vec<(String, String, bool)> = WEIGHTS.iter().map(|(l, v)| (format!("msg:weight:{v}"), l.to_string(), f.weight == *v)).collect();
            let ph = ui::picker(p, &ek, 0, "msgweight", "Message priority", None, &opts, 3, bx, bw, y);
            y = row_add(y, ph - y);
            let save = if f.id.is_some() { "Save" } else { "Add" };
            let items = [(format!("msg:save|{save}"), true, false), ("msg:cancel|Cancel".to_string(), false, false)];
            ui::action_grid(p, &ek, 3, false, &items, bx, bw, y);
            y - top
        }
        None => {
            // `div.crow.msgsearchbar` (`:134-138`): `minmax(0,1fr) minmax(132px,auto)`, the input
            // 52 px tall and the 132 px `Add new` button 48 px centred on it (measured on
            // `controlmsg_1920x1080.json`: input y=368 h=52, button y=370 h=48).
            let sk = format!("{hk}>{}", seg("div", &["crow", "msgsearchbar"], None, 0));
            p.boxy([bx, y, bw, 52.0], &style_transparent(&tok), &sk);
            let bw2 = 132.0;
            let ik = format!("{sk}>{}", seg("input", &["oskfield"], None, 0));
            // FX67-1: the search input is an `oskInput` field too — `.oskfocus` while the keyboard
            // is on it (`control-content-osk.js:135`, `consistency.css:69-73`).
            let foc = m.osk.as_ref().filter(|o| o.tag == "msg:search");
            let bc = super::control_set_ui::field_border(&tok, foc.is_some());
            p.boxy([bx, y, bw - bw2 - 8.0, 52.0], &super::control::style("rgba(0, 0, 0, 0.22)", "", 1.0, bc, 9.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0)), &ik);
            let (shown, col, caret) = match foc {
                Some(o) if !o.text.is_empty() => (o.text.as_str(), tok.fg.as_str(), Some(o.caret)),
                Some(o) => (m.search.placeholder.as_str(), tok.dimmer.as_str(), Some(o.caret)),
                None => {
                    let (shown, inked) = m.search.placeholder_or_value();
                    (shown, if inked { tok.dimmer.as_str() } else { tok.fg.as_str() }, None)
                }
            };
            p.run([bx + 11.0, y + 16.0, bw - bw2 - 30.0, 20.0], shown, &style_text(&tok, col), &format!("{ik}~t0"));
            if let Some(n) = caret {
                let prefix: String = shown.chars().take(n).collect();
                let mm = p.rp.measure_cached(&prefix, "Libre Franklin", 400, 17.0, 0.0);
                let cx = bx + 11.0 + mm.caret.last().copied().unwrap_or(0.0) as f64;
                p.boxy([cx, y + 16.0, 2.0, 20.0], &style_text(&tok, tok.fg.as_str()), &format!("{ik}~caret"));
            }
            p.hit([bx, y, bw - bw2 - 8.0, 52.0], "msg:search");
            // FX96 item 8: ONE control height for the card's action row — the `Add new` pill is 52,
            // flush with the search field it sits beside (1050x52 / 132x48 at y 368/370 before).
            ui::button_fs(p, &sk, 0, "Add new", false, false, "msg:add", [bx + bw - bw2, y, bw2, 52.0], 13.0);
            // `.crow{margin-bottom:8px}` wins over the card's generic 12 px rhythm (measured: 420 ->
            // 428), and the note's INLINE `margin-top:6px` (`:141`) beats it again.
            y += 52.0 + 8.0;
            let q = m.search.value().to_lowercase();
            let rows: Vec<&Value> = data
                .get("messages")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter(|c| c.get("origin").and_then(Value::as_str) == Some("custom"))
                        .filter(|c| q.is_empty() || c.get("text").and_then(Value::as_str).unwrap_or("").to_lowercase().contains(&q))
                        .collect()
                })
                .unwrap_or_default();
            let lh = if rows.is_empty() { 2.0 + 16.0 + 39.0 } else { 2.0 + 16.0 + rows.len() as f64 * 66.0 + (rows.len() as f64 - 1.0) * 8.0 };
            let lk = ui::list_panel(p, hk, 1, "complist", bx, bw, y, lh);
            let mut ry = y + 9.0;
            if rows.is_empty() {
                let (t, d) = if q.is_empty() { ("No personal messages yet", "Add your own with Add new.") } else { ("No matching personal messages", "Try a different search.") };
                ry = ui::state_card(p, &lk, 0, "empty", t, d, bx + 9.0, bw - 18.0, ry) + 8.0;
            }
            for (i, c) in rows.iter().enumerate() {
                let id = c.get("id").and_then(Value::as_i64).unwrap_or(0);
                let text = c.get("text").and_then(Value::as_str).unwrap_or("");
                let meta = ui::comp_meta(c);
                ry = ui::row(p, &lk, i, "", "", text, &meta, Some((&format!("msg:edit:{id}"), "Edit")), Some((&format!("msg:del:{id}"), "Delete")), ("", false), bx + 9.0, bw - 18.0, ry) + 8.0;
            }
            y += lh;
            // The card's own note (`:140-142`): 13 px, dimmer, `margin-top:6px`.
            let nk = format!("{hk}>{}", seg("div", &[], None, 2));
            let note = "Personal messages are custom notes only. Birthday messages stay in the installer birthday list; defaults are managed in Default messages.";
            let ny = y + 6.0;
            p.boxy([bx, ny, bw, 16.0], &style_transparent(&tok), &nk);
            p.run([bx, ny, bw, 16.0], note, &style_text(&tok, tok.dimmer.as_str()), &format!("{nk}~t0"));
            ny + 16.0 - top
        }
    }
}

// ---------------------------------------------------------------- 2. Temporary messages
fn temporary(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(1) {
        return loading(p, m, 1, hk, "Temporary messages", bx, bw, top);
    }
    let Some(data) = m.cards[1].data.as_ref() else { return 0.0 };
    let mut y = top;
    // The state card and the form are 10 px apart (`#ctrltempmsg`'s own stack; measured: the card
    // ends at 538 and the form's first `.msgfield-label` ink is at 548).
    let sh = ui::state_card(p, hk, 0, "info", "Temporary high-priority message", "Shows often until it expires. Choose a preset duration; only the message text uses the on-screen keyboard.", bx, bw, y) - y;
    y += sh + 10.0;
    match m.form.filter(|f| f.sec == 1) {
        Some(f) => {
            let fk = format!("{hk}>{}", seg("div", &["tempmsgform", "messageform"], None, 1));
            p.boxy([bx, y, bw, 0.0], &style_transparent(&tok), &fk);
            let mut fy = y;
            let fh = ui::field(p, &fk, 0, "Message", &f.fields[0], None, "msg:focus:0", m.osk.as_ref(), bx, bw, fy);
            // `.messageform{gap:10px}` (`message-forms.css:2-9`) plus `.msgweight{margin-top:12px}`
            // (`:205`) — a picker box is 22 px below the field, and 22 px below the previous box.
            fy = fh + 22.0;
            let opts: Vec<(String, String, bool)> = DURATIONS.iter().map(|(min, l)| (format!("msg:dur:{min}"), l.to_string(), f.dur == *min)).collect();
            let dh = ui::picker(p, &fk, 0, "msgpreset", "Duration", Some("Temporary messages use fixed presets."), &opts, 3, bx, bw, fy);
            fy = dh + 22.0;
            let wopts: Vec<(String, String, bool)> = WEIGHTS.iter().map(|(l, v)| (format!("msg:weight:{v}"), l.to_string(), f.weight == *v)).collect();
            let wh = ui::picker(p, &fk, 1, "msgweight", "Temporary priority", Some("Temporary messages usually need Spotlight or Dominant."), &wopts, 3, bx, bw, fy);
            fy = wh + 10.0;
            let act = [(String::from("msg:temp-add|Add temporary message"), true, false)];
            // The action row is the form's THIRD child (`msgfield[0]`, `msgweight[0]`, `crow[2]`).
            let ah = ui::action_grid_cls(p, &fk, 2, &["crow", "msgactiongrid", "singleaction"], &act, bx, bw, fy);
            // `.msgactiongrid{margin-bottom:8px}` (`message-scroll-feed.css:125-132`) plus the
            // stack's 10 px gap to the list (measured: crow 1066+48 → list 1132).
            y = ah + 18.0;
        }
        None => {
            let act = [(String::from("msg:temp-add|Add temporary message"), true, false)];
            let ah = ui::action_grid(p, hk, 1, true, &act, bx, bw, y);
            y = row_add(y, ah - y);
        }
    }
    // `.templist`: only rows whose `expiresAt` is still in the future (`:30`).
    let now = 0i64;
    let rows: Vec<&Value> = data.get("items").and_then(Value::as_array).map(|a| a.iter().filter(|x| x.get("expiresAt").and_then(Value::as_i64).unwrap_or(0) > now).collect()).unwrap_or_default();
    let lk = ui::list_panel(p, hk, 2, "templist", bx, bw, y, ui::list_h(rows.len()));
    let mut ry = y + 9.0;
    if rows.is_empty() {
        ry = ui::state_card(p, &lk, 0, "empty", "No active temporary messages", "Add one above when something should dominate rotation for a while.", bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    for (i, r) in rows.iter().enumerate() {
        let id = r.get("id").and_then(Value::as_i64).unwrap_or(0);
        let text = r.get("text").and_then(Value::as_str).unwrap_or("");
        let w = r.get("weight").and_then(Value::as_i64).unwrap_or(500);
        let meta = format!("expires {} · {}", fmt_expiry(r.get("expiresAt").and_then(Value::as_i64).unwrap_or(0)), crate::kiosk::apps::control_content_form::weight_label(w));
        ry = ui::row(p, &lk, i, "tempmsgrow", "Temporary", text, &meta, None, Some((&format!("msg:temp-del:{id}"), "Delete")), ("", false), bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    let _ = ry;
    (y + ui::list_h(rows.len())).max(y + 18.0) - top
}

/// `fmtExpiry(ms)` (`control-content-osk.js:196-200`): `Jan 1, 12:00` in the kiosk's zone.
fn fmt_expiry(ms: i64) -> String {
    if ms == 0 {
        return "unknown".into();
    }
    let l = crate::time::tz::Zone::load_default().local(ms);
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {}, {}:{:02}", MON[(l.month as usize).clamp(1, 12) - 1], l.day, l.hour, l.min)
}

// ---------------------------------------------------------------- 3. Scheduled messages
fn scheduled(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(2) {
        return loading(p, m, 2, hk, "Scheduled messages", bx, bw, top);
    }
    let Some(data) = m.cards[2].data.as_ref() else { return 0.0 };
    let mut y = top;
    // The state card is immediately followed by the action grid (measured on `controlsched`: the
    // card's bottom is the grid's top — the 12 px card rhythm does not apply between them).
    y += ui::state_card(p, hk, 0, "info", "Scheduled messages", "Show a message only during a time window, optionally recurring daily, weekly, bi-weekly, every X weeks, monthly, every X months, or yearly.", bx, bw, y) - y;
    match m.form.filter(|f| f.sec == 2) {
        Some(f) => {
            let fk = format!("{hk}>{}", seg("div", &["schededitor", "messageform"], None, 1));
            p.boxy([bx, y, bw, 0.0], &style_transparent(&tok), &fk);
            let mut fy = ui::field(p, &fk, 0, "Message", &f.fields[0], None, "msg:focus:0", m.osk.as_ref(), bx, bw, y) + 10.0;
            // `div.msgfieldgrid`: four tracks, gap 10 (`message-forms.css:31-35`).
            let gk = format!("{fk}>{}", seg("div", &["msgfieldgrid"], None, 1));
            let cw = (bw - 3.0 * 10.0) / 4.0;
            let labels = [("Start date", "msg:focus:1"), ("Start time", "msg:focus:2"), ("End time", "msg:focus:3"), ("End date", "msg:focus:4")];
            let mut tallest = 0.0f64;
            for (i, (label, tag)) in labels.iter().enumerate() {
                let detail = if i == 3 { Some("For one-time messages this is the stop date; for recurring messages it is optional.") } else { None };
                let h = ui::field(p, &gk, i, label, &f.fields[i + 1], detail, tag, m.osk.as_ref(), bx + i as f64 * (cw + 10.0), cw, fy);
                tallest = tallest.max(h - fy);
            }
            fy += tallest + 10.0;
            // `div.recurrencebox`: label + 4-track grid (`message-forms.css:57-68`), plus the day /
            // weeks / months grids the chosen recurrence adds (`control-message-schedules.js:99-125`).
            let opts: Vec<(String, String, bool)> = RECURRENCE.iter().map(|(k, l)| (format!("msg:rec:{k}"), l.to_string(), f.rec == *k)).collect();
            let mut rh = ui::picker(p, &fk, 0, "msgweight", "Repeat", None, &opts, 4, bx, bw, fy);
            if matches!(f.rec.as_str(), "weekly" | "biweekly" | "xweeks") {
                let dopts: Vec<(String, String, bool)> = (0..7).map(|i| (format!("msg:day:{i}"), crate::kiosk::apps::control_content_form::DAYS[i].to_string(), f.days[i])).collect();
                rh = ui::picker(p, &fk, 1, "msgweight", "Days", Some("Choose which days of the week are active."), &dopts, 7, bx, bw, rh + 10.0);
            }
            fy = rh + 10.0;
            let wopts: Vec<(String, String, bool)> = WEIGHTS.iter().map(|(l, v)| (format!("msg:weight:{v}"), l.to_string(), f.weight == *v)).collect();
            fy = ui::picker(p, &fk, 2, "msgweight", "Scheduled message priority", Some("Priority is the usual starting point for scheduled messages."), &wopts, 3, bx, bw, fy) + 10.0;
            let save = if f.id.is_some() { "Save scheduled message" } else { "Add scheduled message" };
            let act = [(format!("msg:sched-save|{save}"), true, false), ("msg:cancel|Cancel".to_string(), false, false)];
            y = row_add(y, ui::action_grid(p, &fk, 5, false, &act, bx, bw, fy) - y);
        }
        None => {
            let act = [(String::from("msg:sched-add|Add scheduled message"), true, false)];
            let ah = ui::action_grid_cls(p, hk, 1, &["crow", "msgactiongrid", "singleaction"], &act, bx, bw, y);
            // `.msgactiongrid{margin-bottom:8px}` to the list.
            y = ah + 8.0;
        }
    }
    let rows: Vec<&Value> = data.get("items").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let lk = ui::list_panel(p, hk, 2, "schedlist", bx, bw, y, ui::list_h(rows.len()));
    let mut ry = y + 9.0;
    if rows.is_empty() {
        ry = ui::state_card(p, &lk, 0, "empty", "No scheduled messages", "Add a message that only appears during a chosen window.", bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    for (i, r) in rows.iter().enumerate() {
        let id = r.get("id").and_then(Value::as_i64).unwrap_or(0);
        let text = r.get("text").and_then(Value::as_str).unwrap_or("");
        let w = r.get("weight").and_then(Value::as_i64).unwrap_or(25);
        let meta = format!("{} · {}", sched_summary(r), crate::kiosk::apps::control_content_form::weight_label(w));
        ry = ui::row(p, &lk, i, "schedmsgrow", "Scheduled", text, &meta, Some((&format!("msg:sched-edit:{id}"), "Edit")), Some((&format!("msg:sched-del:{id}"), "Delete")), ("", false), bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    let _ = ry;
    (y + ui::list_h(rows.len())).max(y + 18.0) - top
}

/// `schedSummary(m)` (`control-content-osk.js:69-74`).
fn sched_summary(m: &Value) -> String {
    let s = |k: &str| m.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let rec = match s("recurrence").as_str() {
        "once" => "One time".to_string(),
        "daily" => "Daily".to_string(),
        "weekly" => "Weekly".to_string(),
        "biweekly" => "Bi-weekly".to_string(),
        "xweeks" => format!("Every {} weeks", m.get("intervalWeeks").and_then(Value::as_i64).unwrap_or(3)),
        "monthly" => "Monthly".to_string(),
        "xmonths" => format!("Every {} months", m.get("intervalMonths").and_then(Value::as_i64).unwrap_or(2)),
        "yearly" => "Yearly".to_string(),
        _ => "Scheduled".to_string(),
    };
    let days: Vec<String> = m
        .get("days")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|d| d.as_i64()).filter(|d| (0..7).contains(d)).map(|d| crate::kiosk::apps::control_content_form::DAYS[d as usize].to_string()).collect())
        .unwrap_or_default();
    let dates = if s("recurrence") == "once" {
        format!("{} → {}", s("startDate"), if s("endDate").is_empty() { s("startDate") } else { s("endDate") })
    } else {
        format!("{}{}", s("startDate"), if s("endDate").is_empty() { String::new() } else { format!(" until {}", s("endDate")) })
    };
    [rec, days.join(", "), dates, format!("{}–{}", s("startTime"), s("endTime"))].into_iter().filter(|p| !p.is_empty() && p != "–").collect::<Vec<_>>().join(" · ")
}

fn style_transparent(tok: &super::control_shell_tokens::ShellTokens) -> crate::visual::styles::PaintStyle {
    super::control::style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0))
}

fn style_text(tok: &super::control_shell_tokens::ShellTokens, col: &str) -> crate::visual::styles::PaintStyle {
    super::control::style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", col, super::control::font("Libre Franklin", 13.0, "400", 0.0))
}
