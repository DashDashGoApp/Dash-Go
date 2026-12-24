//! Calendars > Household schedules: paydays, pickup days and one-time changes, and the rule editor.
use super::kit::Cx;
use super::rows::{btn, opt, row, switch, Ctl, Lead, Row};
use crate::data::hsc::{override_text, Rule, Schedules};
use crate::data::hsc_edit::{adj_modes, WEEKDAYS, WEEKDAYS_SHORT};
use crate::data::hsc_next::{next_dates, parse};
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_hscedit::EditorView;
use crate::time::civil::{civil_from_days, weekday_of_epoch_day};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub(crate) fn date_lead(day: i64) -> Lead {
    let (_, m, d) = civil_from_days(day);
    Lead::Date(MONTHS[m as usize - 1].into(), d.to_string())
}

fn pretty(day: i64) -> String {
    let (_, m, d) = civil_from_days(day);
    let wd = WEEKDAYS[(weekday_of_epoch_day(day) as usize + 6) % 7].1;
    format!("{wd}, {} {d}", MONTHS[m as usize - 1])
}

pub(crate) fn schedules(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    if let Some(v) = s.hsc_edit {
        return editor(cx, v);
    }
    cx.h2("Household schedules");
    let Some(d) = s.cal_sched else {
        cx.lead("Reading schedules\u{2026}");
        return;
    };
    cx.group("Paydays", "The next date is shown first");
    let mut rows: Vec<Row> = d.paydays.iter().map(|r| rule(d, r, false)).collect();
    rows.push(Row::Sub(vec![btn("Add a payday", "hsc:add:0").icon("plus")]));
    cx.rows(rows);
    cx.group("Pickup days", "");
    let mut rows: Vec<Row> = d.pickups.iter().map(|r| rule(d, r, true)).collect();
    if d.pickups.len() < 2 {
        let which = if d.pickups.iter().any(|r| r.id == "trash") { "Add recycling pickup" } else { "Add trash pickup" };
        rows.push(Row::Sub(vec![btn(which, "hsc:add:1").icon("plus")]));
    }
    cx.rows(rows);
    cx.group("One-time changes", "Move or skip a single date from the event itself");
    if d.overrides.is_empty() {
        cx.rows(vec![row("None", "", vec![])]);
    } else {
        cx.rows(d.overrides.iter().map(|o| row(d.label_of(&o.rule_id), override_text(d, o), vec![btn("Undo", format!("hsc:restore:{}:{}", o.rule_id, o.nominal)).icon("refresh")])).collect());
    }
}

fn rule<'r>(d: &Schedules, r: &Rule, pickup: bool) -> Row<'r> {
    let next = d.preview.iter().find(|(id, _)| *id == r.id).and_then(|(_, p)| p.first());
    let k = pickup as u8;
    let mut sub = format!("{}. {}", r.summary(pickup), r.adjustment());
    if !r.enabled {
        sub = format!("Paused. {sub}");
    }
    // A next date that moved says where from.
    if let Some(n) = next.filter(|n| !n.nominal.is_empty() && n.nominal != n.date) {
        let from = parse(&n.nominal).map_or(n.nominal.clone(), pretty);
        sub += &format!(". Moved from {from}{}", if n.reason.is_empty() { String::new() } else { format!(" ({})", n.reason) });
    }
    let mut ctl = vec![switch(r.enabled, format!("hsc:toggle:{}:{k}", r.id)), btn("Edit", format!("hsc:rule:edit:{}:{k}", r.id)).icon("edit")];
    if !pickup {
        ctl.push(btn("Remove", format!("hsc:remove:{}", r.id)).danger("Tap again to remove"));
    }
    let lead = next.and_then(|n| parse(&n.date)).map_or(Lead::Icon("clock"), date_lead);
    row(if r.label.is_empty() { "Schedule".to_string() } else { r.label.clone() }, sub, ctl).lead(lead)
}

fn editor(cx: &mut Cx<'_, '_>, v: &EditorView) {
    cx.h2(&v.title);
    let next = parse(&v.draft.today).map(|t| next_dates(v.draft, t, 3)).unwrap_or_default();
    if cx.sm {
        form(cx, v);
        upcoming(cx, &next, v.draft.pickup);
        return;
    }
    let (x, w) = (cx.x, cx.w);
    let side = 330.0;
    let a = cx.col(x, w - side - 24.0, |cx| form(cx, v));
    let b = cx.col(x + w - side, side, |cx| upcoming(cx, &next, v.draft.pickup));
    cx.y = a.max(b);
}

fn upcoming(cx: &mut Cx<'_, '_>, next: &[(i64, i64)], pickup: bool) {
    cx.group(if pickup { "Next pickups" } else { "Next paydays" }, "");
    if next.is_empty() {
        cx.rows(vec![row("Shown after you save", "The dates need one more detail to work out.", vec![])]);
        return;
    }
    cx.rows(next.iter().map(|(at, named)| row(pretty(*at), if at == named { String::new() } else { format!("Moved from {}", pretty(*named)) }, vec![]).lead(date_lead(*at))).collect());
    cx.gap(8.0);
    let dim = cx.ink.dim.clone();
    cx.y += cx.para(cx.x, cx.y, cx.w, "Holiday moves are worked out when you save.", 14.0, 400, &dim);
}

fn num(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { v.to_string() }
}

fn form(cx: &mut Cx<'_, '_>, v: &EditorView) {
    let d = v.draft;
    cx.gap(8.0);
    cx.labelled("Name", "osk:hsc:label", d.label(), "Shown on the calendar");
    let pick = |list: &[(&str, &str)], cur: &str, tag: &str| list.iter().map(|(k, l)| opt(l, format!("{tag}{k}"), *k == cur)).collect::<Vec<_>>();
    let title = |cx: &mut Cx<'_, '_>, t: &str| {
        let fg = cx.ink.fg.clone();
        cx.text(cx.x, cx.y, cx.w, 22.0, t, 16.0, 800, &fg);
        cx.gap(28.0);
    };
    if d.pickup {
        title(cx, "Day");
        cx.flow(&[Ctl::Seg { opts: pick(&WEEKDAYS_SHORT, d.weekday(), "hsc:epwd:"), fill: true }]);
        cx.gap(14.0);
        cx.labelled("Weeks between (1 = every week)", "osk:hsc:pweeks", &num(d.every_weeks()), "weeks");
    } else {
        title(cx, "Repeats");
        let kind = if d.kind().is_empty() { "every-weeks" } else { d.kind() };
        cx.flow(&[Ctl::Seg { opts: pick(&[("every-weeks", "Every N weeks"), ("monthly-dates", "Monthly dates"), ("nth-weekday", "Nth weekday")], kind, "hsc:ekind:"), fill: true }]);
        cx.gap(14.0);
        match kind {
            "monthly-dates" => {
                title(cx, "Dates in the month");
                let days = d.days();
                let opts = (1..=31).map(|n| opt(&n.to_string(), format!("hsc:eday:{n}"), days.contains(&n))).collect();
                cx.flow(&[Ctl::Seg { opts, fill: true }]);
                cx.gap(14.0);
            }
            "nth-weekday" => {
                title(cx, "Which one");
                let nth = if d.nth() == 0 { "1".to_string() } else { d.nth().to_string() };
                cx.flow(&[Ctl::Seg { opts: pick(&[("1", "First"), ("2", "Second"), ("3", "Third"), ("4", "Fourth"), ("-1", "Last")], &nth, "hsc:enth:"), fill: true }]);
                cx.gap(8.0);
                let wd = if d.weekday().is_empty() { "friday" } else { d.weekday() };
                cx.flow(&[Ctl::Seg { opts: pick(&WEEKDAYS_SHORT, wd, "hsc:ewd:"), fill: true }]);
                cx.gap(14.0);
            }
            _ => {
                cx.labelled("A known payday", "osk:hsc:start", d.start(), "YYYY-MM-DD");
                cx.labelled("Weeks between", "osk:hsc:weeks", &num(d.every_weeks()), "weeks");
            }
        }
    }
    let mode = d.adj_mode();
    title(cx, if d.pickup { "In a holiday week" } else { "If it lands on a weekend or holiday" });
    cx.flow(&[Ctl::Seg { opts: pick(&adj_modes(d.pickup), &mode, "hsc:eadj:"), fill: true }]);
    cx.gap(14.0);
    if mode.starts_with("shift-") {
        cx.labelled("Days to shift (1 to 7)", "osk:hsc:adjdays", &d.adj_days().to_string(), "days");
    }
    if mode != "none" {
        let mut rows = Vec::new();
        if mode.ends_with("business-day") {
            rows.push(row("Weekends count too", "", vec![switch(d.adj_weekends(), "hsc:ewknd")]));
        }
        let on = d.adj_layers();
        rows.extend(v.layers.iter().map(|(id, label)| row(label.clone(), "Holiday calendar", vec![switch(on.contains(id), format!("hsc:ehol:{id}"))])));
        if v.layers.is_empty() {
            rows.push(row("No holiday calendars are installed", "Weekends can still be adjusted for.", vec![]));
        }
        cx.rows(rows);
        cx.gap(14.0);
    }
    cx.gap(6.0);
    cx.flow(&[btn("Save schedule", "hsc:esave").primary().icon("ok"), btn("Cancel", "hsc:ecancel").quiet()]);
}
