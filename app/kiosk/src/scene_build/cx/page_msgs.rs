//! Messages: one list and one composer, special dates, the built-in messages and the feeds.
use serde_json::Value;

use super::kit::Cx;
use super::page_sched::date_lead;
use super::rows::{btn, chip, opt, row, switch, Ctl, Lead, Opt, Row, Tone};
use crate::data::control_api::fmt_age;
use crate::kiosk::apps::control_content_form::{weight_label, Form, DAYS, DURATIONS, RECURRENCE, WEIGHTS};
use crate::kiosk::apps::control_ui::BUILTINS_PER_PAGE;
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_content::ContentModel;
use crate::time::civil::{civil_from_days, days_from_civil, days_in_month};

fn t<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn n(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(Value::as_bool).unwrap_or(false)
}

fn items<'m>(m: &'m ContentModel, sec: usize, key: &str) -> &'m [Value] {
    m.cards[sec].data.as_ref().and_then(|d| d.get(key)).and_then(Value::as_array).map_or(&[], |a| a.as_slice())
}

/// A row for each card that could not be read.
fn errors<'r>(m: &ContentModel, secs: &[usize]) -> Vec<Row<'r>> {
    secs.iter().filter_map(|s| m.cards[*s].err.as_ref()).map(|e| row(e.clone(), "", vec![chip("Unavailable", Tone::Warn)])).collect()
}

fn del(tag: String) -> Ctl {
    btn("Delete", tag).danger("Tap again to delete")
}

fn weights(cx: &mut Cx<'_, '_>, f: &Form) {
    let mut opts: Vec<Opt> = WEIGHTS.iter().map(|(l, v)| opt(l, format!("msg:weight:{v}"), f.weight == *v)).collect();
    if !opts.iter().any(|o| o.on) {
        opts.push(opt(&weight_label(f.weight), "ui:noop", true));
    }
    cx.choice("How often", opts);
}

fn save_row(cx: &mut Cx<'_, '_>, label: &str, tag: &str) {
    cx.gap(12.0);
    cx.flow(&[btn(label, tag).primary().icon("ok"), btn("Cancel", "msg:cancel").quiet()]);
}

pub(crate) fn list(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let Some(m) = s.content else { return };
    if let Some(f) = m.form.filter(|f| f.sec < 3) {
        return compose(cx, f);
    }
    cx.h2("Messages");
    cx.field_row("msg:search", m.search.value(), "Search messages", vec![btn("New message", "msg:add").primary().icon("plus")]);
    cx.gap(14.0);
    let names = ["All", "Personal", "Temporary", "Scheduled"];
    let opts = names.iter().enumerate().map(|(i, l)| opt(l, format!("ui:filter:{i}"), s.ui.filter == i)).collect();
    cx.flow(&[Ctl::Seg { opts, fill: false }]);
    cx.gap(14.0);
    let q = m.search.value().trim().to_lowercase();
    let want = |kind: usize, v: &Value| (s.ui.filter == 0 || s.ui.filter == kind) && (q.is_empty() || t(v, "text").to_lowercase().contains(&q));
    let mut rows = errors(m, &[0, 1, 2]);
    for v in items(m, 0, "messages").iter().filter(|v| t(v, "origin") == "custom" && want(1, v)) {
        let when = if t(v, "date").is_empty() { "Always".to_string() } else { format!("On {}", nice_date(t(v, "date"))) };
        let id = n(v, "id");
        rows.push(row(t(v, "text"), format!("{when}. {}", weight_label(n(v, "weight"))), vec![btn("Edit", format!("msg:edit:{id}")), del(format!("msg:del:{id}"))]).lead(Lead::Icon("msg")));
    }
    for v in items(m, 1, "items").iter().filter(|v| n(v, "expiresAt") > s.now_ms && want(2, v)) {
        let left = n(v, "expiresAt") - s.now_ms;
        let w = if n(v, "weight") == 0 { 500 } else { n(v, "weight") };
        // The bar is the share of a day left, the longest a temporary message can run.
        let bar = Ctl::Bar { pct: (left as f64 / 864_000.0).max(3.0), tone: Tone::Ok };
        rows.push(row(t(v, "text"), format!("{}. {} left", weight_label(w), fmt_age(left)), vec![bar, del(format!("msg:temp-del:{}", n(v, "id")))]).lead(Lead::Icon("clock")));
    }
    for v in items(m, 2, "items").iter().filter(|v| want(3, v)) {
        let w = if n(v, "weight") == 0 { 25 } else { n(v, "weight") };
        let id = n(v, "id");
        rows.push(row(t(v, "text"), format!("{}. {}", schedule(v), weight_label(w)), vec![btn("Edit", format!("msg:sched-edit:{id}")), del(format!("msg:sched-del:{id}"))]).lead(Lead::Icon("cal")));
    }
    if rows.is_empty() {
        let loading = m.cards[..3].iter().any(|c| c.data.is_none());
        rows.push(if loading {
            row("Reading messages\u{2026}", "", vec![])
        } else if q.is_empty() {
            row("No messages here yet", "Built-in messages keep rotating either way.", vec![])
        } else {
            row("Nothing matches", "Try a different search.", vec![])
        });
    }
    cx.rows(rows);
}

/// "Weekly on Tue, 18:00 to 22:00, until Dec 1".
fn schedule(v: &Value) -> String {
    let rec = t(v, "recurrence");
    let every = |k: &str, or: i64| if n(v, k) == 0 { or } else { n(v, k) };
    let mut out = match rec {
        "" | "once" => format!("On {}", nice_date(t(v, "startDate"))),
        "xweeks" => format!("Every {} weeks", every("intervalWeeks", 3)),
        "xmonths" => format!("Every {} months", every("intervalMonths", 2)),
        r => RECURRENCE.iter().find(|(k, _)| *k == r).map_or("Scheduled".into(), |(_, l)| l.to_string()),
    };
    if matches!(rec, "weekly" | "biweekly" | "xweeks") {
        let days: Vec<&str> = v.get("days").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_u64).filter_map(|d| DAYS.get(d as usize).copied()).collect()).unwrap_or_default();
        if !days.is_empty() {
            out += &format!(" on {}", days.join(", "));
        }
    }
    if !t(v, "startTime").is_empty() {
        out += &format!(", {} to {}", t(v, "startTime"), t(v, "endTime"));
    }
    if !t(v, "endDate").is_empty() {
        out += &format!(", until {}", nice_date(t(v, "endDate")));
    }
    out
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// `(year or None, month, day)` out of `MM-DD` or `YYYY-MM-DD`.
fn parts(d: &str) -> Option<(Option<i64>, i64, i64)> {
    let p: Vec<i64> = d.split('-').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    let (y, m, day) = match p[..] {
        [m, d] => (None, m, d),
        [y, m, d] => (Some(y), m, d),
        _ => return None,
    };
    ((1..=12).contains(&m) && (1..=31).contains(&day)).then_some((y, m, day))
}

fn nice_date(d: &str) -> String {
    parts(d).map_or(d.to_string(), |(_, m, day)| format!("{} {day}", MONTHS[m as usize - 1]))
}

fn compose(cx: &mut Cx<'_, '_>, f: &Form) {
    let new = f.id.is_none();
    cx.h2(if new { "New message" } else { "Edit message" });
    cx.gap(4.0);
    cx.field([cx.x, cx.y, cx.w, 64.0], "msg:focus:0", &f.value(0), "What should it say?");
    cx.gap(80.0);
    if new {
        let kinds = ["Always", "For a while", "On a schedule"];
        cx.choice("Show it", kinds.iter().enumerate().map(|(i, l)| opt(l, format!("ui:kind:{i}"), f.sec == i)).collect());
    }
    match f.sec {
        0 => {
            weights(cx, f);
            cx.gap(6.0);
            cx.labelled("Only on one date each year (optional)", "msg:focus:1", &f.value(1), "MM-DD");
            save_row(cx, if new { "Add message" } else { "Save message" }, "msg:save");
        }
        1 => {
            cx.choice("For", DURATIONS.iter().map(|(m, l)| opt(l, format!("msg:dur:{m}"), f.dur == *m)).collect());
            weights(cx, f);
            save_row(cx, "Add message", "msg:temp-add");
        }
        _ => {
            cx.choice("Repeats", RECURRENCE.iter().map(|(k, l)| opt(l, format!("msg:rec:{k}"), f.rec == *k)).collect());
            if matches!(f.rec.as_str(), "weekly" | "biweekly" | "xweeks") {
                cx.choice("On", DAYS.iter().enumerate().map(|(i, l)| opt(l, format!("msg:day:{i}"), f.days[i])).collect());
            }
            if f.rec == "xweeks" {
                cx.choice("Every", [3, 4].iter().map(|n| opt(&format!("{n} weeks"), format!("msg:wk:{n}"), f.iw == *n)).collect());
            }
            if f.rec == "xmonths" {
                cx.choice("Every", (2..=11).map(|n| opt(&format!("{n} mo"), format!("msg:mo:{n}"), f.im == n)).collect());
            }
            weights(cx, f);
            cx.gap(6.0);
            pair(cx, f, [("First day", 1, "YYYY-MM-DD"), ("Last day (optional)", 4, "YYYY-MM-DD")]);
            pair(cx, f, [("From", 2, "HH:MM"), ("To", 3, "HH:MM")]);
            save_row(cx, if new { "Add message" } else { "Save message" }, "msg:sched-save");
        }
    }
}

/// Two labelled fields side by side.
fn pair(cx: &mut Cx<'_, '_>, f: &Form, two: [(&str, usize, &str); 2]) {
    let (x, w) = (cx.x, (cx.w - 16.0) / 2.0);
    let mut end = cx.y;
    for (k, (label, i, ph)) in two.into_iter().enumerate() {
        end = cx.col(x + k as f64 * (w + 16.0), w, |cx| cx.labelled(label, &format!("msg:focus:{i}"), &f.value(i), ph));
    }
    cx.y = end;
}

/// The next time a yearly or one-time date comes round. A one-time date already past sorts last.
fn next(d: &str, today: i64) -> Option<i64> {
    let (y, m, day) = parts(d)?;
    let at = |y: i64| days_from_civil(y, m, day.min(days_in_month(y, m as u32)));
    if let Some(y) = y {
        return Some(at(y));
    }
    let this = at(civil_from_days(today).0);
    Some(if this >= today { this } else { at(civil_from_days(today).0 + 1) })
}

pub(crate) fn dates(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let Some(m) = s.content else { return };
    if let Some(f) = m.form.filter(|f| f.sec == 3 || f.sec == 4) {
        let bday = f.sec == 3;
        cx.h2(match (bday, f.id.is_some()) {
            (true, false) => "New birthday",
            (true, true) => "Edit birthday",
            (false, false) => "New celebration",
            _ => "Edit celebration",
        });
        cx.gap(4.0);
        cx.labelled(if bday { "Name" } else { "What is it?" }, "msg:focus:0", &f.value(0), if bday { "Name" } else { "Label" });
        cx.labelled(if bday { "Birthday" } else { "Date (add the year for a one-time date)" }, "msg:focus:1", &f.value(1), if bday { "MM-DD" } else { "MM-DD or YYYY-MM-DD" });
        save_row(cx, if f.id.is_some() { "Save" } else { "Add" }, if bday { "msg:bday-save" } else { "msg:celeb-save" });
        return;
    }
    cx.h2("Special dates");
    cx.flow(&[btn("Add birthday", "msg:bday-add").primary().icon("plus"), btn("Add celebration", "msg:celeb-add").icon("plus")]);
    cx.group("Coming up", "Each one is on the calendar and shows a message that day");
    let l = crate::time::tz::Zone::load_default().local(s.now_ms);
    let today = days_from_civil(l.year, l.month as i64, l.day as i64);
    let mut all: Vec<(bool, i64, Row)> = Vec::new();
    for (sec, key, pre, kind) in [(3, "name", "bday", "Birthday"), (4, "label", "celeb", "Celebration")] {
        for v in items(m, sec, "items") {
            let (id, date) = (n(v, "id"), t(v, "date"));
            let at = next(date, today);
            let sub = match parts(date) {
                Some((Some(y), ..)) => format!("{kind}, {y} only"),
                Some(_) if sec == 4 => format!("{kind}, every year"),
                Some(_) => kind.to_string(),
                None => format!("{kind}. {date}"),
            };
            let r = row(t(v, key), sub, vec![btn("Edit", format!("msg:{pre}-edit:{id}")), del(format!("msg:{pre}-del:{id}"))]);
            all.push((at.is_none_or(|a| a < today), at.unwrap_or(0), r.lead(at.map_or(Lead::Icon("cal"), date_lead))));
        }
    }
    all.sort_by_key(|(past, at, _)| (*past, *at));
    let mut rows = errors(m, &[3, 4]);
    rows.extend(all.into_iter().map(|(_, _, r)| r));
    if rows.is_empty() {
        rows.push(row("No special dates yet", "Add a birthday or a celebration above.", vec![]));
    }
    cx.rows(rows);
}

pub(crate) fn builtins(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Built-in messages");
    let Some(m) = s.content else { return };
    let norm = |v: &Value| t(v, "text").split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let hidden = |v: &Value| m.cleared || m.removed.contains(&norm(v));
    let off = m.builtins.iter().filter(|v| hidden(v)).count();
    let state = match off {
        0 => "All shown".to_string(),
        _ if off == m.builtins.len() => "All hidden".into(),
        _ => format!("{} shown, {off} hidden", m.builtins.len() - off),
    };
    let mut rows = errors(m, &[5]);
    rows.push(row(format!("{} built-in messages", m.builtins.len()), state, vec![btn("Restore all", "msg:restore-all"), btn("Hide all", "msg:hide-all").danger("Tap again to hide all")]));
    cx.rows(rows);
    cx.gap(10.0);
    cx.flow(&[btn("Choose individual messages", "msg:drawer").quiet().icon(if m.drawer { "up" } else { "down" })]);
    if !m.drawer || m.builtins.is_empty() {
        return;
    }
    cx.gap(8.0);
    let last = (m.builtins.len() - 1) / BUILTINS_PER_PAGE;
    let page = s.ui.builtins_page.min(last);
    let rows = m.builtins.iter().enumerate().skip(page * BUILTINS_PER_PAGE).take(BUILTINS_PER_PAGE).map(|(i, v)| {
        let join = |k: &str| v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
        let bits = [if flag(v, "holiday") { "Holiday".to_string() } else { String::new() }, join("holidayLayers"), join("when"), t(v, "date").to_string(), if n(v, "weight") > 1 { weight_label(n(v, "weight")) } else { String::new() }];
        row(t(v, "text"), bits.into_iter().filter(|b| !b.is_empty()).collect::<Vec<_>>().join(" \u{b7} "), vec![switch(!hidden(v), format!("msg:toggle:{i}"))])
    });
    cx.rows(rows.collect());
    cx.gap(12.0);
    cx.flow(&[
        btn("Previous", format!("ui:builtins:{}", page.saturating_sub(1))).icon("prev").off(page == 0),
        Ctl::Text(format!("{} of {}", page + 1, last + 1)),
        btn("Next", format!("ui:builtins:{}", page + 1)).icon("next").off(page == last),
    ]);
}

pub(crate) fn feeds(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    let Some(m) = s.content else { return };
    if let Some(f) = m.form.filter(|f| f.sec == 6) {
        cx.h2("Edit loaded item");
        cx.lead("Your wording stays after the next refresh.");
        cx.field([cx.x, cx.y, cx.w, 64.0], "msg:focus:0", &f.value(0), "Text");
        cx.gap(80.0);
        weights(cx, f);
        return save_row(cx, "Save", "msg:feed-save");
    }
    cx.h2("Jokes, quotes, facts");
    cx.group("Categories", "");
    let defs = items(m, 7, "defs");
    let enabled: Vec<&str> = m.cards[7].data.as_ref().and_then(|d| d.pointer("/prefs/enabled")).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    let status: &[Value] = m.cards[7].data.as_ref().and_then(|d| d.pointer("/cache/sourceStatus")).and_then(Value::as_array).map_or(&[], |a| a.as_slice());
    let of = |d: &Value| status.iter().find(|x| t(x, "id") == t(d, "id"));
    let mut rows = errors(m, &[7]);
    if rows.is_empty() && defs.is_empty() {
        rows.push(row(if m.cards[7].data.is_none() { "Reading categories\u{2026}" } else { "No categories are defined" }, "", vec![]));
    }
    for d in defs {
        let on = enabled.contains(&t(d, "id"));
        let (sub, late) = match of(d) {
            None => ("Not loaded yet".to_string(), false),
            Some(x) if flag(x, "ok") => (format!("From {}", if t(x, "servedByLabel").is_empty() { "online" } else { t(x, "servedByLabel") }), false),
            Some(_) => ("Using built-in text. The online source did not answer".into(), true),
        };
        let adult = if flag(d, "nsfw") { "Adult content. " } else { "" };
        let mut ctl = Vec::new();
        if on && late {
            ctl.push(chip("Offline text", Tone::Warn));
        }
        ctl.push(switch(on, format!("msg:src:{}", t(d, "id"))));
        rows.push(row(t(d, "label"), format!("{adult}{sub}"), ctl));
    }
    rows.push(Row::Sub(vec![
        btn("Save choices", "msg:save-sel").primary().icon("ok"),
        btn("Refresh now", "msg:refresh").icon("refresh"),
        btn("Providers and API keys", "msg:providers").quiet().icon(if m.providers_open { "up" } else { "down" }),
    ]));
    if m.providers_open {
        for d in defs {
            let names = |k: &str| d.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
            let len = |k: &str| of(d).and_then(|x| x.get(k)).and_then(Value::as_array).map_or(0, |a| a.len());
            let mut bits = vec![if names("providerLabels").is_empty() { "Built-in text only".to_string() } else { names("providerLabels") }];
            bits.extend((!names("keyEnv").is_empty()).then(|| format!("Keys: {}. They are added in the installer", names("keyEnv"))));
            bits.extend((len("skipped") > 0).then(|| format!("{} skipped, no key set", len("skipped"))));
            bits.extend((len("errors") > 0).then(|| format!("{} did not answer", len("errors"))));
            rows.push(row(t(d, "label"), bits.join(". "), vec![]));
        }
    }
    cx.rows(rows);
    cx.group("Loaded now", "");
    let loaded: &[Value] = m.cards[6].data.as_ref().and_then(|d| d.pointer("/cache/items")).and_then(Value::as_array).map_or(&[], |a| a.as_slice());
    if loaded.is_empty() {
        cx.rows(vec![row("Nothing loaded yet", "Turn on a category, save, then refresh.", vec![])]);
        return;
    }
    cx.rows(
        loaded
            .iter()
            .map(|v| {
                let id = n(v, "id");
                let from = if t(v, "source").is_empty() { "Source" } else { t(v, "source") };
                let sub = format!("{from}{}. {}", if flag(v, "edited") { ", edited" } else { "" }, weight_label(n(v, "weight")));
                row(t(v, "text"), sub, vec![btn("Edit", format!("msg:feed-edit:{id}")), del(format!("msg:feed-del:{id}"))])
            })
            .collect(),
    );
}
