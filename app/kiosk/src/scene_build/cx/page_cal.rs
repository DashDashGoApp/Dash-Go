//! Calendars: the list, adding and edit permission, the grid's shape, and the data behind it.
use super::kit::Cx;
use super::rows::{btn, chip, opt, row, switch, Ctl, Lead, Row, Tone};
use crate::data::calendars_api::{Manage, Row as Cal};
use crate::data::calendarmodel::PrivateRow;
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_calparts::chip_color;

fn dot<'r>(color: &str, name: &str) -> Lead {
    Lead::Dot(chip_color(if color.is_empty() { name } else { color }))
}

fn unavailable(cx: &mut Cx<'_, '_>) {
    cx.rows(vec![row("Reading calendars\u{2026}", "If this stays, the calendar list could not be read.", vec![btn("Try again", "cal:reload")])]);
}

fn named(n: &str) -> String {
    if n.is_empty() { "Calendar".into() } else { n.into() }
}

pub(crate) fn list(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("My calendars");
    let Some(m) = s.cal else { return unavailable(cx) };
    let (n, shown) = count(m);
    cx.lead(&format!("{n} calendar{}, {shown} shown on the dashboard. The switch shows or hides a calendar here and never changes the original.", if n == 1 { "" } else { "s" }));
    let mut rows = Vec::new();
    for r in m.rows.iter().filter(|r| r.is_local()) {
        local(r, s.ui.cal == r.url, &mut rows);
    }
    for r in &m.private.selected {
        private(m, r, s.ui.cal == r.source, &mut rows);
    }
    if rows.is_empty() {
        rows.push(row("No calendars yet", "Add one under Add and edit, or open an app that makes its own calendar.", vec![]));
    }
    cx.rows(rows);
    cx.gap(12.0);
    cx.flow(&[btn("Show or hide several at once", "cal:quick").icon("eye")]);
    if m.private.legacy_broad_mirror && !m.private.selected.is_empty() {
        cx.gap(12.0);
        cx.banner(Tone::Warn, "warn", "An older all-calendars copy is still here", "It may repeat events from the calendars above. Hide it once those look right.", &[]);
    }
    if !m.trash.is_empty() {
        cx.group("Trash", &format!("Kept for {} days", if m.retention_days == 0 { 30 } else { m.retention_days }));
        cx.rows(m.trash.iter().map(|t| row(named(&t.name), t.sub(), vec![btn("Restore", format!("cal:restore:{}", t.id))]).lead(Lead::Icon("trash"))).collect());
    }
}

fn private_shown(m: &Manage, r: &PrivateRow) -> bool {
    m.rows.iter().find(|x| x.url == r.source || crate::data::calsource::same_source(&x.url, &r.source)).is_none_or(|x| x.enabled)
}

/// `(listed, shown)`: exactly the rows this page paints.
pub(crate) fn count(m: &Manage) -> (usize, usize) {
    let local: Vec<_> = m.rows.iter().filter(|r| r.is_local()).collect();
    let on = local.iter().filter(|r| r.enabled && r.output_enabled).count() + m.private.selected.iter().filter(|r| private_shown(m, r)).count();
    (local.len() + m.private.selected.len(), on)
}

fn more(open: bool, key: &str) -> Ctl {
    btn("", format!("ui:cal:{key}")).quiet().icon(if open { "up" } else { "down" })
}

fn local<'r>(r: &Cal, open: bool, out: &mut Vec<Row<'r>>) {
    let toggle = format!("cal:toggle:{}", r.url);
    let lead = dot(&r.color, &r.name);
    let health = r.health_label();
    let sub = format!("{}. {}", r.detail(), if r.kind == "app" && !r.output_enabled { "Output is off" } else { health });
    if r.kind == "app" {
        // Output on and shown are two settings: off here stops the feed, hidden only hides it.
        let mut ctl = Vec::new();
        if r.output_enabled {
            ctl.push(btn(if r.enabled { "Hide" } else { "Show" }, toggle));
            ctl.push(btn("Turn off", format!("cal:appout:{}:0", r.owner)).danger("Tap again to stop output"));
        } else {
            ctl.push(btn("Turn on", format!("cal:appout:{}:1", r.owner)).primary());
        }
        out.push(row(named(&r.name), sub, ctl).lead(lead));
        return;
    }
    let removable = r.kind == "local" || r.kind == "symlink";
    let mut ctl = vec![switch(r.enabled, toggle)];
    if removable {
        ctl.push(more(open, &r.url));
    }
    out.push(row(named(&r.name), sub, ctl).lead(lead));
    if open && removable {
        let del = format!("cal:delete:{}", r.url);
        out.push(Row::Sub(if r.kind == "symlink" {
            vec![btn("Remove link", del).danger("Tap again to remove link").icon("link"), Ctl::Text("The linked file is not touched.".into())]
        } else {
            vec![btn("Move to trash", del).danger("Tap again to move to trash").icon("trash"), Ctl::Text("Can be restored for 30 days.".into())]
        }));
    }
}

fn private<'r>(m: &Manage, r: &PrivateRow, open: bool, out: &mut Vec<Row<'r>>) {
    let shown = private_shown(m, r);
    let reg = m.writeback.registered(&r.source);
    let (kind, _, detail) = r.presentation(m.writeback.enabled, reg.is_some(), reg.unwrap_or(false));
    let attention = matches!(kind, "conflict" | "attention");
    let mut ctl = Vec::new();
    if attention {
        ctl.push(chip(if kind == "conflict" { "Conflict" } else { "Needs attention" }, Tone::Warn));
    }
    ctl.push(switch(shown, format!("cal:ptoggle:{}", r.source)));
    ctl.push(more(open, &r.source));
    out.push(row(named(&r.name), detail, ctl).lead(dot(&r.color, &r.name)));
    if !open && kind != "conflict" {
        return;
    }
    if kind == "conflict" {
        out.push(row("Both copies changed", "Choose which version to keep for every conflict in this calendar. A snapshot is saved first.", vec![]));
        out.push(if r.delete_allowed {
            Row::Sub(vec![
                btn(&format!("Keep {}\u{2019}s", r.provider_label()), format!("cal:presolve:{}:remote", r.source)).confirm("Tap again: use remote version"),
                btn("Keep this dashboard\u{2019}s", format!("cal:presolve:{}:dashboard", r.source)).confirm("Tap again: use this version"),
            ])
        } else {
            row("A Control PIN is needed first", "Set one under Settings, then choose. Nothing changes until then.", vec![btn("Set a PIN", "nav:control/sec")])
        });
    }
    if !r.auth_help().is_empty() {
        out.push(row("Sign in again", r.auth_help(), vec![]));
    }
    if !open {
        return;
    }
    let edit = |on: bool| format!("cal:pedit:{}:{}", r.source, on as u8);
    let mut acts = Vec::new();
    if kind != "conflict" {
        if r.sync == "attention-undiscovered" {
            acts.push(btn("Repair connection", format!("cal:prepair:{}", r.source)).primary());
        } else {
            acts.push(btn("Sync now", format!("cal:psync:{}", r.source)).icon("sync"));
            acts.push(if !r.writable {
                btn("Turn on two-way sync", edit(true)).confirm("Tap again: enable two-way sync")
            } else if reg.is_none() {
                btn("Repair two-way sync", edit(true)).confirm("Tap again: repair two-way sync")
            } else if !m.writeback.enabled {
                btn("Turn on Dashboard edits", "cal:wb:enabled").primary()
            } else {
                btn("Switch to view-only", edit(false)).confirm("Tap again: switch to view-only")
            });
        }
    }
    acts.push(btn("Stop syncing", format!("cal:pdeact:{}", r.source)).danger("Tap again to stop sync"));
    acts.push(Ctl::Text("Stopping leaves the original and the copy here as they are.".into()));
    out.push(Row::Sub(acts));
}

pub(crate) fn connect(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Add and edit");
    let Some(m) = s.cal else { return unavailable(cx) };
    let st = &m.private;
    cx.group("Add a calendar", "");
    let mut rows = vec![if st.discovering {
        row("Looking for calendars\u{2026}", "Reading your connected accounts. Nothing changes.", vec![])
    } else if st.available {
        row("Look for calendars", "Checks your connected Google, iCloud and CalDAV accounts. Nothing is added until you choose it.", vec![btn("Look now", "cal:pdiscover").primary().icon("search")])
    } else {
        row("No account is connected", "Set up a private Google, iCloud or CalDAV connection in the installer first.", vec![])
    }];
    rows.extend(st.notices.iter().map(|n| row(n.clone(), "", vec![chip("Note", Tone::Quiet)])));
    for r in st.candidates.iter().filter(|r| !r.selected) {
        let add = |two: u8| format!("cal:pact:{}:{two}", r.source);
        rows.push(row(named(&r.name), r.provider_label(), vec![btn("Add, view only", add(0)), btn("Add, two-way", add(1)).primary()]).lead(dot(&r.color, &r.name)));
    }
    cx.rows(rows);
    let wb = &m.writeback;
    cx.group("Editing from the dashboard", "");
    if wb.calendars.is_empty() {
        cx.rows(vec![row("No calendar can be edited yet", "Add one with two-way sync first. Links and app calendars are always view-only.", vec![])]);
        return;
    }
    let mut rows = vec![
        row("Allow editing", "Only for calendars set to two-way sync", vec![switch(wb.enabled, "cal:wb:enabled")]),
        row("Ask for the PIN to edit", "Deleting always asks for the PIN", vec![switch(wb.require_pin, "cal:wb:pin")]),
    ];
    if !wb.last_detail.is_empty() {
        rows.push(row("Last change sent", wb.last_detail.clone(), vec![]));
    }
    cx.rows(rows);
}

pub(crate) fn grid(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Calendar grid");
    let num = |k: &str, min: f64, max: f64| s.settings.and_then(|v| v.raw.get(k)).and_then(|v| v.as_f64()).filter(|v| *v != 0.0).unwrap_or(min).clamp(min, max);
    let (ahead, back) = (num("weeksBelow", 2.0, 16.0), num("weeksAbove", 0.0, 6.0));
    let (rowh, side) = (num("rowHeight", 150.0, 280.0), num("sidebarWidth", 300.0, 520.0));
    let start = s.settings.and_then(|v| v.raw.get("firstDayOfWeek")).and_then(|v| v.as_i64()).unwrap_or(0);
    let weeks = s.settings.and_then(|v| v.raw.get("showIsoWeekNumbers")).and_then(|v| v.as_bool()).unwrap_or(false);
    preview(cx, ahead as usize, back as usize, rowh, side, start, weeks);
    cx.group("Range and size", "The dashboard updates when Control closes");
    let step = |k: &str, v: f64, min: f64, max: f64, by: i64, unit: &str| Ctl::Step {
        value: format!("{} {unit}", v as i64),
        less: (v > min).then(|| format!("lay:{k}:-{by}")),
        more: (v < max).then(|| format!("lay:{k}:{by}")),
        edit: None,
    };
    cx.rows(vec![
        row("Weeks ahead", "The agenda follows this", vec![step("weeksBelow", ahead, 2.0, 16.0, 1, "wk")]),
        row("Weeks back", "", vec![step("weeksAbove", back, 0.0, 6.0, 1, "wk")]),
        row("Row height", "", vec![step("rowHeight", rowh, 150.0, 280.0, 5, "px")]),
        row("Sidebar width", "", vec![step("sidebarWidth", side, 300.0, 520.0, 10, "px")]),
    ]);
    cx.group("Grid", "");
    let days = [(6, "Saturday"), (0, "Sunday"), (1, "Monday")].iter().map(|(v, l)| opt(l, format!("lay:start:{v}"), *v == start)).collect();
    cx.rows(vec![
        row("Week starts on", "", vec![Ctl::Seg { opts: days, fill: false }]),
        row("Week numbers", "", vec![switch(weeks, format!("lay:week:{}", !weeks as u8))]),
        row("Event text", "Size, weight and font", vec![btn("Change in Text and clock", "lay:typography").quiet().icon("next")]),
    ]);
}

/// The dashboard in miniature: weeks behind are dimmed, today is ringed.
fn preview(cx: &mut Cx<'_, '_>, ahead: usize, back: usize, rowh: f64, side: f64, start: i64, weeks: bool) {
    let ink = cx.ink.clone();
    let r = [cx.x, cx.y, cx.w, 232.0];
    cx.bx(r, &ink.bg, &ink.soft, 1.0, 12.0);
    let sw = (r[2] - 34.0) * side / 1920.0;
    let nw = if weeks { 30.0 } else { 0.0 };
    let (gx, gw) = (r[0] + 12.0 + nw, r[2] - 34.0 - sw - nw);
    let cw = (gw - 24.0) / 7.0;
    let names = ["S", "M", "T", "W", "T", "F", "S"];
    for i in 0..7 {
        cx.mid(super::kit::SANS, [gx + i as f64 * (cw + 4.0), r[1] + 10.0, cw, 18.0], names[(start as usize + i) % 7], 13.0, 400, &ink.dim);
    }
    // The same share of the screen a row takes on the 1080-line dashboard.
    let rh = (rowh * 190.0 / 1000.0).max(10.0);
    cx.p.b.push_clip([r[0] + 1.0, r[1] + 1.0, r[2] - 2.0, r[3] - 7.0]);
    for w in 0..back + ahead + 1 {
        let y = r[1] + 32.0 + w as f64 * (rh + 4.0);
        if y > r[1] + r[3] {
            break;
        }
        if weeks {
            cx.text_in(super::kit::MONO, r[0] + 10.0, y, 30.0, rh, &format!("{}", 50 + w), 11.0, 500, &ink.dim);
        }
        for d in 0..7 {
            let today = w == back && d == 3;
            let fill = if w < back { &ink.bg } else { &ink.card };
            cx.bx([gx + d as f64 * (cw + 4.0), y, cw, rh], fill, if today { &ink.today } else { &ink.soft }, if today { 2.0 } else { 1.0 }, 4.0);
        }
    }
    cx.p.b.pop_clip();
    cx.bx([r[0] + r[2] - 12.0 - sw, r[1] + 12.0, sw, r[3] - 24.0], &ink.raise, &ink.soft, 1.0, 6.0);
    cx.mid(super::kit::SANS, [r[0] + r[2] - 12.0 - sw, r[1] + 12.0, sw, r[3] - 24.0], "Sidebar", 13.0, 400, &ink.dim);
    cx.gap(r[3]);
}

pub(crate) fn data(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Calendar data");
    let sync = [btn("Sync calendars", "calh:sync").primary().icon("sync"), btn("Check again", "calh:refresh").quiet().icon("refresh")];
    match (s.cal_health, s.cal_cache) {
        (Some(h), c) => {
            let (tone, icon) = match h.summary.class() {
                "bad" => (Tone::Bad, "bad"),
                "warn" => (Tone::Warn, "warn"),
                "ok" => (Tone::Ok, "ok"),
                _ => (Tone::Quiet, "search"),
            };
            let title = if tone == Tone::Ok { "Calendar data is healthy".to_string() } else { h.summary.state() };
            let mut sub = h.summary.detail();
            if let Some(c) = c.filter(|c| c.exists || c.valid) {
                sub += &format!(". Saved {}, covering {}", c.generated_label(), c.coverage_label());
            }
            cx.banner(tone, icon, &title, &sub, &sync);
        }
        _ => cx.banner(Tone::Quiet, "clock", "Reading calendar data\u{2026}", "", &sync),
    }
    cx.group("Sources", "");
    let mut rows: Vec<Row> = Vec::new();
    for r in s.cal_health.map(|h| h.rows.as_slice()).unwrap_or(&[]) {
        let tone = match r.class() { "bad" => Tone::Bad, "warn" => Tone::Warn, "ok" => Tone::Ok, _ => Tone::Quiet };
        let mut sub = format!("{} events. {}", r.events, r.issue(s.now_ms));
        if !r.source_meta().is_empty() {
            sub += &format!(" \u{b7} {}", r.source_meta());
        }
        rows.push(row(named(&r.name), sub, vec![chip(r.health(), tone)]).lead(dot(&r.color, &r.name)));
    }
    if let Some(m) = s.cal_moon {
        let tone = match m.state() { "ok" => Tone::Ok, "warn" => Tone::Warn, _ => Tone::Quiet };
        let label = if m.stale { "Needs update" } else if m.enabled { "Current" } else { "Off" };
        rows.push(row("Moon phases", m.detail(), vec![chip(label, tone), btn("Update", "cal:moon:update")]).lead(Lead::Icon("moon")));
    }
    if rows.is_empty() {
        rows.push(row("Reading sources\u{2026}", "", vec![]));
    }
    cx.rows(rows);
    cx.group("Repair", "Try these in order");
    let mut rows = vec![
        row("Rebuild saved events", "Reads every calendar again", vec![btn("Rebuild", "cal:cache:rebuild")]),
        row("Repair calendar list", "Removes stale entries, then rebuilds saved events", vec![btn("Repair", "cal:repair")]),
        row("Start over", "Clears saved events first. Events disappear until it finishes.", vec![btn("Clear and rebuild", "cal:cache:clear").danger("Tap again to rebuild")]),
    ];
    if let Some(c) = s.cal_cache.filter(|c| !c.issues.is_empty()) {
        rows.insert(0, row("Saved events have a problem", c.issues_label(), vec![chip(c.state(), Tone::Warn)]));
    }
    cx.rows(rows);
}
