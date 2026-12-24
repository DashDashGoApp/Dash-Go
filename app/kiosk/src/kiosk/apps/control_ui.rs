//! The console's navigation: six sections, each with its pages, one page open at a time. This owns
//! which page is showing, what that page needs loaded, and the small view state that belongs to no
//! server payload (an open row, a filter, a page number).
//!
//! Tags: `tab:<section>` opens a section's first page, `nav:<section>/<page>` opens one page, and
//! `ui:*` changes view state only: nothing here ever writes to the server.
use super::control::{Act, Control, Tab};
use super::control_content_form::Form;

pub struct PageDef {
    pub slug: &'static str,
    pub title: &'static str,
}

const fn p(slug: &'static str, title: &'static str) -> PageDef {
    PageDef { slug, title }
}

const OVERVIEW: [PageDef; 1] = [p("home", "Overview")];
const DISPLAY: [PageDef; 6] = [p("theme", "Theme"), p("visual", "Icons and d\u{e9}cor"), p("type", "Text and clock"), p("wx", "Weather and alerts"), p("maps", "Event maps"), p("screen", "Screen and sleep")];
const CALENDARS: [PageDef; 5] = [p("cals", "My calendars"), p("connect", "Add and edit"), p("layout", "Calendar grid"), p("sched", "Household schedules"), p("data", "Calendar data")];
const MESSAGES: [PageDef; 4] = [p("msgs", "Messages"), p("dates", "Special dates"), p("builtins", "Built-in messages"), p("feeds", "Jokes, quotes, facts")];
const SETTINGS: [PageDef; 4] = [p("sec", "PIN and lock"), p("people", "People"), p("loc", "Location"), p("lists", "Lists")];
const SYSTEM: [PageDef; 6] = [p("update", "Updates"), p("backups", "Backups"), p("diag", "Diagnostics"), p("term", "Terminal"), p("hist", "History"), p("power", "Power")];

/// A section's pages, in list order.
pub fn pages(tab: Tab) -> &'static [PageDef] {
    match tab {
        Tab::Overview => &OVERVIEW,
        Tab::Display => &DISPLAY,
        Tab::Calendars => &CALENDARS,
        Tab::Content => &MESSAGES,
        Tab::Settings => &SETTINGS,
        Tab::System => &SYSTEM,
    }
}

/// How long a first tap waits for its second.
pub const ARM_MS: i64 = 5_000;
/// Built-in messages listed per page.
pub const BUILTINS_PER_PAGE: usize = 8;

#[derive(Clone, Debug, Default)]
pub struct Ui {
    /// The open page's index in [`pages`].
    pub page: usize,
    /// The tag waiting for its second tap, and when it stops waiting.
    pub armed: Option<(String, i64)>,
    /// The theme group shown; empty = the active theme's own.
    pub theme_group: String,
    /// The expanded calendar (its url) and person (their id).
    pub cal: String,
    pub person: String,
    /// 0 all, 1 personal, 2 temporary, 3 scheduled.
    pub filter: usize,
    pub builtins_page: usize,
    pub map: super::control_locmap::LocMap,
}

/// The open page's slug.
pub fn slug(c: &Control) -> &'static str {
    pages(c.tab).get(c.ui.page).unwrap_or(&pages(c.tab)[0]).slug
}

pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    if let Some(s) = tag.strip_prefix("tab:") {
        let tab = Tab::from_slug(s)?;
        if tab == c.tab && c.ui.page == 0 {
            return Some(Act::None);
        }
        goto(c, tab, 0);
        return Some(Act::Rebuild);
    }
    if let Some(path) = tag.strip_prefix("nav:") {
        let (t, s) = path.split_once('/')?;
        let tab = Tab::from_slug(t)?;
        let i = pages(tab).iter().position(|p| p.slug == s)?;
        if tab == c.tab && i == c.ui.page {
            return Some(Act::None);
        }
        goto(c, tab, i);
        return Some(Act::Rebuild);
    }
    let rest = tag.strip_prefix("ui:")?;
    let (kind, val) = rest.split_once(':').unwrap_or((rest, ""));
    let flip = |cur: &mut String| *cur = if cur == val { String::new() } else { val.to_string() };
    match kind {
        "group" => {
            c.ui.theme_group = val.to_string();
        }
        "cal" => flip(&mut c.ui.cal),
        "person" => {
            flip(&mut c.ui.person);
            if let Some(s) = c.settingspage.as_mut() {
                (s.confirm, s.rename, s.pin_form) = (None, None, None);
                s.osk.hide();
            }
        }
        "filter" => c.ui.filter = val.parse().unwrap_or(0),
        "builtins" => {
            c.ui.builtins_page = val.parse().unwrap_or(0);
            c.scroll = 0.0;
        }
        "kind" => retype(c, val.parse().unwrap_or(0), now_ms),
        _ => return Some(Act::None),
    }
    Some(Act::Rebuild)
}

/// Switch the new message between always / for a while / on a schedule, keeping what was typed.
fn retype(c: &mut Control, sec: usize, now_ms: i64) {
    let Some(st) = c.content.as_mut() else { return };
    let Some(old) = st.form.as_ref().filter(|f| f.id.is_none() && f.sec != sec && sec < 3) else { return };
    let (text, weight) = (old.value(0), old.weight);
    let from = Form::build(old.sec, &serde_json::Value::Null, now_ms).weight;
    let mut f = Form::build(sec, &serde_json::json!({ "text": text }), now_ms);
    if sec == 1 {
        f.fields[0].select_all();
        f.fields[0].insert(&text);
    }
    // A priority the user picked follows them; an untouched default takes the new kind's own.
    if weight != from {
        f.weight = weight;
    }
    st.osk.hide();
    st.form = Some(f);
}

/// Show page `i` of `tab`: drop whatever the last page was in the middle of, then load this one.
pub(crate) fn goto(c: &mut Control, tab: Tab, i: usize) {
    c.tab = tab;
    c.ui.page = i.min(pages(tab).len() - 1);
    c.ui.armed = None;
    (c.ui.cal, c.ui.person) = (String::new(), String::new());
    c.ui.builtins_page = 0;
    c.scroll = 0.0;
    c.msg.clear();
    c.hsc_edit = None;
    if let Some(st) = c.content.as_mut() {
        st.osk.hide();
        st.form = None;
    }
    if let Some(s) = c.settingspage.as_mut() {
        s.osk.hide();
        (s.confirm, s.rename, s.pin_form, s.pin) = (None, None, None, None);
        s.loc_editing = false;
    }
    if let Some(s) = c.system.as_mut() {
        (s.update_log, s.pkg_log, s.mem_log) = (None, None, None);
    }
    load(c);
}

/// Read what the open page shows. Reads ride the request lane, so a page paints at once and fills in.
pub(crate) fn load(c: &mut Control) {
    use super::control_pages::{calendars, control as settings, system};
    // Every section's status lines read the settings.
    if c.settings.raw.as_object().is_none_or(|m| m.is_empty()) {
        super::control_display::load(c, 1);
    }
    match slug(c) {
        "home" => {
            c.load_overview();
            c.load_doctor();
        }
        "theme" => {
            super::control_display::load(c, 0);
            super::control_display::load(c, 1);
        }
        "visual" | "type" | "screen" => super::control_display::load(c, 1),
        "wx" => {
            super::control_display::load(c, 1);
            c.load_display_card(3);
        }
        "maps" => {
            super::control_display::load(c, 1);
            c.load_display_card(4);
        }
        "cals" | "connect" => calendars::load(c, 0),
        "layout" => super::control_display::load(c, 1),
        "sched" => calendars::load(c, 5),
        "data" => [2, 3, 4].into_iter().for_each(|i| calendars::load(c, i)),
        "msgs" => load_messages(c, &[0, 1, 2]),
        "dates" => load_messages(c, &[3, 4]),
        "builtins" => load_messages(c, &[5]),
        "feeds" => load_messages(c, &[6, 7]),
        "sec" => settings::load(c, 0),
        "loc" => settings::load(c, 1),
        "people" => settings::load(c, 2),
        "lists" => settings::load(c, 3),
        "update" => {
            system::load(c, 0);
            system::load(c, 1);
        }
        "backups" => system::load(c, 0),
        "term" => system::load(c, 2),
        "hist" => system::load(c, 3),
        "diag" => c.load_doctor(),
        _ => {}
    }
}

fn load_messages(c: &mut Control, secs: &[usize]) {
    let mut st = c.content.take().unwrap_or_default();
    for s in secs {
        st.load(c, *s);
    }
    c.content = Some(st);
}
