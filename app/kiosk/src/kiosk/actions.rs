//! S5d — the dashboard TAP ACTION TABLE: owner key + gesture → [`Action`].
//!
//! The table is transcribed from the LIVE 1.5.26 dashboard JS (the source of truth), one row per
//! click/tap handler that is reachable on the main dashboard. Gestures come from the D3 recogniser
//! (`src/input/tap.rs`); this module only decides WHAT a recognised gesture means.
//!
//! | owner key (V2 path, substring match)      | gesture  | action            | 1.5.26 JS |
//! |-------------------------------------------|----------|-------------------|-----------|
//! | `button.show#snapback`                    | tap      | [`Action::SnapBackHome`]   | settings-idle-scroll.js:241 (controller `returnNow`) |
//! | `div.daycell` (+ `div.more`, bubbles)     | tap      | [`Action::DayPopup`]       | calendar-grid-rows.js:132 `showDayPopup(day,evs)` |
//! | `div.ev.appcalgroup`                      | tap      | [`Action::AppGroupPopup`]  | calendar-grid-rows.js:113 `showAppCalendarGroupPopup(day,rowData)` |
//! | `div.ev` (chip / all-day bar)             | tap      | [`Action::EventPopup`]     | calendar-grid-rows.js:120 (bars: :64) `showEventPopup(ev)` |
//! | `div.agev` (agenda row)                   | tap      | [`Action::AgendaEventPopup`] | calendar-agenda.js:9-15 `showEventPopup(ev)` |
//! | `div.wxday` (forecast cell)               | tap      | [`Action::WeatherDayPopup`] | weather-now.js:29-36 `showWxDayPopup(index)` |
//! | `div#wxnow`                               | triple   | [`Action::Radar`]          | boot.js:81 `bindTripleTap(wxPanel, openRadar, 650)` |
//! | `button.cb-launch#cblaunch`               | tap      | [`Action::AppLauncher`]    | boot.js:83 `bindTap(cbButton, openAppLauncher)` |
//! | `section.has-app-launcher#compliment`     | triple   | [`Action::MessageOptions`] | messages-options.js:208-224 `attachTaps({maxTaps:3,gap:800,moveTol:32})` → `openMessageOptionsPopup` |
//! | `span.moon` under `#sun`                  | triple   | [`Action::Control`]        | boot.js:79 `bindTripleTap(moonButton, openCtrl, 650)` |
//! | `#familyboardfooter`                      | tap      | [`Action::FamilyBoard`]    | family-board-footer.js:50 `bindTap(root, openFamilyBoard)` |
//!
//! Hidden gestures on the dashboard are the three triple-taps (moon → Control, `#wxnow` → Radar,
//! the compliment lane → message options). `/tmp`-grade rule from the JS that is NOT a table row:
//! the lane's triple tap ignores presses inside `#sun, #stale, .cb-launch, button, a, input,
//! textarea, select, [data-no-message-action], [data-no-message-longpress]` (messages-options.js:
//! 196-198) — the launcher button is checked BEFORE the lane, so a tap there stays a launcher tap.
//!
//! ## What is reachable (verified by `tests/button_census_dash.rs`)
//! The moon disc IS painted (`scene_build::chrome::build_launcher`: `#sun > span.moon > svg`) and
//! every other row paints an item — the census walks the built dashboard and fails if a target has
//! no row. ONE row is not painted yet: `#familyboardfooter` (1.5.26 renders it whenever the family
//! board carries an urgent note, `family-board-footer.js:6-38`; the data
//! (`/api/family-board/summary`), the mode/geometry (`layout::family_footer`) and this tap all
//! exist, only `scene_build`'s paint is missing). Until then the row is reachable from a `--scene`
//! capture and from any future paint.
//!
//! ## Executed vs emitted
//! [`Action::SnapBackHome`] is executed locally (the region's [`Scroller`]) and every other row now
//! OPENS its surface through `surfaces::dispatch` — the day/event/weather/message popups, the
//! launcher, the radar, Dashboard Control and the family-board footer (`app_mount::mount`). An
//! `ACTION ... (emitted)` line therefore only appears when the surface could not be built (no style
//! table, no cache row for the uid, an unknown app id): it is the fallback, not the seam.
//!
//! ## Target data
//! Owner keys carry selector paths, not data: the day date is derived from the SCENE — the
//! `.today` cell's row/column (which the pin date fixes) plus each cell's `[row]`/`[col]` index,
//! i.e. `today + (row - today_row)*7 + (col - today_col)`.
//!
//! An EVENT is never addressed by its slot or row order: 1.5.26 passes the event OBJECT, and the
//! native scene carries the same identity in the element's owner key — `div.ev[0]~e<hexUid>` /
//! `div.agev[1]~e<hexUid>` (`scene_build::evuid`). [`resolve`] reads the uid back and hands it to
//! [`Action::EventPopup`]/[`Action::AgendaEventPopup`], which `surfaces::dispatch` turns into the
//! event's detail popup. An item with no uid (a synthetic birthday chip, an `.empty` agenda row,
//! a `--scene` capture painted before marks existed) resolves to NO action — the tap is inert
//! rather than opening somebody else's event.
use crate::kiosk::regions::Region;
use crate::kiosk::evtap;
use crate::render::scene::Kind;
use crate::render::Scene;

pub use super::calhome::calendar_home_top;

pub use super::tap_route::TapRouter;

/// The gesture a table row binds (the D3 recogniser's `Fired` count, 1..=3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapGesture {
    Tap,
    DoubleTap,
    TripleTap,
}

impl TapGesture {
    /// `count` from [`TapGestureEvent::Fired`]; anything above 3 has no table row.
    pub fn from_count(n: i64) -> Option<TapGesture> {
        match n {
            1 => Some(TapGesture::Tap),
            2 => Some(TapGesture::DoubleTap),
            3 => Some(TapGesture::TripleTap),
            _ => None,
        }
    }
}

pub use super::caldate::Date;

/// One dashboard action. The data-carrying variants name the popup 1.5.26 opens.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// `#snapback` → `controller.returnNow()`: scroll the calendar to its home offset.
    SnapBackHome { home: f64 },
    DayPopup { date: Date },
    AppGroupPopup { date: Date, group: String },
    /// F6: the footer `#stale` pill's triple tap — opens the health-warning silence controls
    /// (`health-warning-actions.js:119-134`).
    HealthWarning,
    /// A chip or an all-day bar: the event the chip was painted from
    /// (`calendar-grid-rows.js:120`, `:64`).
    EventPopup { date: Date, uid: String, title: String, time: Option<String> },
    /// An agenda row: the event the row was painted from (`calendar-agenda.js:9-15`).
    AgendaEventPopup { uid: String, title: String, time: Option<String> },
    WeatherDayPopup { index: usize },
    Radar,
    AppLauncher,
    MessageOptions,
    /// The message-options popup's own buttons (`messages-options.js:159-171`): they only exist
    /// while that popup is up, resolved from its owner keys.
    MessagePopupSkip,
    MessagePopupFewer,
    MessagePopupRemove,
    MessagePopupCancel,
    Control,
    FamilyBoard,
    /// F23-3: one of the four dock controls opened the FIT DOCK SHEET on that source
    /// (`openDashboardFitSheet(kind)`, `dashboard-fit.js:231`, bound at `:289-292`).
    FitDockSheet { kind: crate::scene_build::fitdocksheet::Kind },
    /// F23-3: `#fitdockclose` (`:293` `bindTap(close, () => closeDashboardFitSheet())`).
    FitDockSheetClose,
}

impl Action {
    pub fn variant(&self) -> &'static str {
        match self {
            Action::SnapBackHome { .. } => "SnapBackHome",
            Action::DayPopup { .. } => "DayPopup",
            Action::AppGroupPopup { .. } => "AppGroupPopup",
            Action::HealthWarning => "HealthWarning",
            Action::EventPopup { .. } => "EventPopup",
            Action::AgendaEventPopup { .. } => "AgendaEventPopup",
            Action::WeatherDayPopup { .. } => "WeatherDayPopup",
            Action::Radar => "Radar",
            Action::AppLauncher => "AppLauncher",
            Action::MessageOptions => "MessageOptions",
            Action::MessagePopupSkip => "MessagePopupSkip",
            Action::MessagePopupFewer => "MessagePopupFewer",
            Action::MessagePopupRemove => "MessagePopupRemove",
            Action::MessagePopupCancel => "MessagePopupCancel",
            Action::Control => "Control",
            Action::FamilyBoard => "FamilyBoard",
            Action::FitDockSheet { .. } => "FitDockSheet",
            Action::FitDockSheetClose => "FitDockSheetClose",
        }
    }

    /// `ACTION <variant> <args>` — the run-summary line.
    pub fn args(&self) -> String {
        match self {
            Action::SnapBackHome { home } => format!("home={home:.1}"),
            Action::DayPopup { date } => format!("date={}", date.label()),
            Action::AppGroupPopup { date, group } => format!("date={} group={group:?}", date.label()),
            Action::EventPopup { date, uid, title, time } => {
                format!("date={} uid={uid:?} title={title:?} time={}", date.label(), time.as_deref().unwrap_or("-"))
            }
            Action::AgendaEventPopup { uid, title, time } => {
                format!("uid={uid:?} title={title:?} time={}", time.as_deref().unwrap_or("-"))
            }
            Action::WeatherDayPopup { index } => format!("index={index}"),
            Action::FitDockSheet { kind } => format!("kind={:?}", kind).to_lowercase(),
            _ => String::new(),
        }
        .trim_end()
        .to_string()
    }

    pub fn line(&self, executed: bool) -> String {
        let args = self.args();
        let tail = if args.is_empty() { String::new() } else { format!(" {args}") };
        format!("ACTION {}{tail} ({})", self.variant(), if executed { "executed" } else { "emitted" })
    }
}

// ---- owner-key helpers -------------------------------------------------------------

fn segs(key: &str) -> Vec<&str> {
    key.split('>').collect()
}

/// The trailing `[i]` of one V2 segment.
pub(crate) fn idx_of(seg: &str) -> Option<usize> {
    let (_, tail) = seg.rsplit_once('[')?;
    tail.strip_suffix(']')?.parse().ok()
}

/// Index of the first segment containing `needle`.
fn seg_pos(key: &str, needle: &str) -> Option<usize> {
    segs(key).iter().position(|s| s.contains(needle))
}

/// `(row, col)` of the day cell in the owner key: `…>div.weekrow#r0[0]>div.daycell.today[2]…`.
fn cell_pos(key: &str) -> Option<(usize, usize)> {
    let ci = seg_pos(key, "daycell")?;
    let s = segs(key);
    let col = idx_of(s[ci])?;
    let row = s[..ci].iter().rev().find(|x| x.contains("weekrow")).and_then(|x| idx_of(x))?;
    Some((row, col))
}

/// The first text run under `prefix` whose owner contains `needle` (`span.etitle` etc.).
fn text_under(scene: &Scene, prefix: &str, needle: &str) -> Option<String> {
    scene.items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.starts_with(prefix) || !o.contains(needle) {
            return None;
        }
        match &it.kind {
            Kind::Text(t) => {
                let chars: Vec<char> = match &t.src {
                    Some(s) if !s.is_empty() => s.clone(),
                    _ => t.glyphs.iter().map(|g| g.0).collect(),
                };
                (!chars.is_empty()).then(|| chars.into_iter().collect::<String>().trim().to_string())
            }
            Kind::Value(v) => Some(v.text.iter().collect::<String>().trim().to_string()),
            _ => None,
        }
    })
}

/// The scene's `.today` cell position (the pin date fixes which cell it is).
pub(crate) fn today_cell(scene: &Scene) -> Option<(usize, usize)> {
    scene.items.iter().find_map(|it| today_pos(it))
}

/// One item's answer for [`today_cell`]: its `(row, col)` when it is today's day cell (FX100: the
/// per-item predicate `scene_index` memoises).
pub(crate) fn today_pos(it: &crate::render::Item) -> Option<(usize, usize)> {
    let o = it.owner.as_deref()?;
    let is_today = o.split('>').any(|s| s.contains("daycell") && s.contains("today"));
    is_today.then(|| cell_pos(o)).flatten()
}

fn date_for_cell(scene: &Scene, today: Date, key: &str) -> Option<Date> {
    let (tr, tc) = today_cell(scene)?;
    let (r, c) = cell_pos(key)?;
    let delta = (r as i64 - tr as i64) * 7 + (c as i64 - tc as i64);
    Some(today.add_days(delta))
}

// ---- the table ---------------------------------------------------------------------

pub use super::actions_gesture::{resolve_gesture_only, triple_gap_ms};

/// Resolve one recognised gesture on `owner_key` to its 1.5.26 dashboard action.
pub fn resolve(scene: &Scene, today: Date, owner_key: &str, g: TapGesture) -> Option<Action> {
    // The message-options popup's buttons (`#pop.messagepop .msgpopbtn`): the popup is modal, so a
    // press on one of its four buttons is that button and nothing else. Order matches
    // `shell.actions`' DOM order (`messages-options.js:159-171`): primary=Skip, plain=Show fewer,
    // warn=Remove, ghost=Cancel.
    if owner_key.contains("div.msgpopactions[") {
        if owner_key.contains("button.msgpopbtn.primary") {
            return Some(Action::MessagePopupSkip);
        }
        if owner_key.contains("button.msgpopbtn.warn") {
            return Some(Action::MessagePopupRemove);
        }
        if owner_key.contains("button.msgpopbtn.ghost") {
            return Some(Action::MessagePopupCancel);
        }
        if owner_key.contains("button.msgpopbtn[") {
            return Some(Action::MessagePopupFewer);
        }
        return None;
    }
    if let Some(a) = resolve_gesture_only(owner_key, g) {
        // `#snapback`'s home is the current week's row top in THIS scene.
        return Some(match a {
            Action::SnapBackHome { .. } => Action::SnapBackHome { home: calendar_home_top(scene) },
            other => other,
        });
    }
    if g != TapGesture::Tap {
        return None;
    }
    // F23-3: the fit dock's five controls. Their VISIBILITY is the dock state's (`dashboardFitControls`,
    // `dashboard-fit.js:115-126`): a hidden one paints no box and carries no owner key, so a control
    // that is not on screen cannot resolve to anything.
    if let Some(a) = fitdock_action(owner_key) {
        return Some(a);
    }
    if owner_key.contains("div.wxday") {
        let i = seg_pos(owner_key, "div.wxday").and_then(|p| idx_of(segs(owner_key)[p]))?;
        return Some(Action::WeatherDayPopup { index: i });
    }
    if let Some(row_key) = evtap::element(owner_key, "agev") {
        // 1.5.26: the row's `data-agenda-evid` indexes `_agendaEvents` and that event is handed to
        // `showEventPopup(ev)` (`calendar-agenda.js:9-15`). The uid the row was painted with IS
        // that event; an `.empty` row (no uid) is not an event and the tap is inert. The mark sits
        // on the row's box AND on each of its runs, so the press's own key carries it either way.
        let uid = evtap::uid_of(owner_key)?;
        return Some(Action::AgendaEventPopup {
            uid,
            title: text_under(scene, &row_key, "span.agtitle").unwrap_or_default(),
            time: text_under(scene, &row_key, "span.start"),
        });
    }
    if let Some(chip) = evtap::element(owner_key, "ev") {
        let date = date_for_cell(scene, today, owner_key)?;
        let title = text_under(scene, &chip, "span.etitle").unwrap_or_default();
        if chip.split('>').any(|s| s.contains("appcalgroup")) {
            // `showAppCalendarGroupPopup(day,rowData)` routes on `rowData.owner`
            // (`calendar-grid-rows.js:106-116`), which the chip carries as `~g<owner>` (the painted
            // title is clamped). A `--scene` capture predates the mark, so the title's own label
            // prefix is the fallback.
            let group = group_label(owner_key, &title);
            return Some(Action::AppGroupPopup { date, group });
        }
        // A chip / all-day bar is `showEventPopup(ev)` (`calendar-grid-rows.js:120`, `:64`): the
        // uid the chip was painted with, never its slot in the cell.
        let uid = evtap::uid_of(owner_key)?;
        return Some(Action::EventPopup { date, uid, title, time: text_under(scene, &chip, "span.t") });
    }
    // A multi-day / all-day BAR is `showEventPopup(it.ev)` off its own listener
    // (`calendar-grid-rows.js:64`) — the same event-object tap a chip makes.
    if let Some(a) = super::bar_tap::action(scene, today, owner_key) {
        return Some(a);
    }
    if owner_key.contains("daycell") || owner_key.contains("div.more") {
        let date = date_for_cell(scene, today, owner_key)?;
        return Some(Action::DayPopup { date });
    }
    None
}

/// F23-3: the fit dock's controls and the sheet's close, by owner token. `#fitdocktabs`' two
/// buttons open `Agenda`/`Weather`; the two inline toggles open the `forecast` (`#wx14`) and
/// `weather` (`#weather`) sources (`dashboard-fit.js:283-293`).
fn fitdock_action(key: &str) -> Option<Action> {
    use crate::scene_build::fitdocksheet::Kind;
    if key.contains("fitdock-weather-toggle") {
        return Some(Action::FitDockSheet { kind: Kind::Forecast });
    }
    if key.contains("fitdock-weather-compact") {
        return Some(Action::FitDockSheet { kind: Kind::Weather });
    }
    if key.contains("fitdock-agenda-tab") {
        return Some(Action::FitDockSheet { kind: Kind::Agenda });
    }
    if key.contains("fitdock-weather-tab") {
        return Some(Action::FitDockSheet { kind: Kind::Weather });
    }
    if key.contains("fitdockclose") {
        return Some(Action::FitDockSheetClose);
    }
    None
}

/// F23-3: one resolved press INSIDE the open fit dock sheet. The sheet holds the MOVED source only —
/// no day cell, no calendar chip, no span bar — so `resolve`'s date derivation cannot run and the
/// `today` argument is inert; the row families it can carry (`div.wxday`, `div.agev`) resolve from
/// the owner key alone. That is what "the SAME live section" buys: a row in the sheet dispatches the
/// event/day popup its docked twin dispatches.
pub fn resolve_in_sheet(scene: &Scene, owner_key: &str) -> Option<Action> {
    resolve(scene, Date::new(1970, 1, 1), owner_key, TapGesture::Tap)
}

/// The app-calendar group a chip stands for: its `~g<owner>` mark, else (a `--scene` capture, which
/// has no marks) the group LABEL the painted title starts with — `"Chores · 1"` -> `"Chores"`
/// (`group_title`, `cal_cells.rs:85`). A title the fit clamped before the label ends cannot be
/// recovered, which is exactly why the mark exists.
fn group_label(owner_key: &str, title: &str) -> String {
    if let Some(owner) = crate::scene_build::evuid::group_of(owner_key) {
        if let Some((label, _)) = crate::scene_build::simplepop_group::info(&owner) {
            return label.to_string();
        }
        return owner;
    }
    crate::scene_build::simplepop_group::GROUPS
        .iter()
        .find(|(_, label, _)| title.starts_with(label))
        .map(|(_, label, _)| label.to_string())
        .unwrap_or_else(|| title.to_string())
}

/// Execute an action that needs no new screen. Returns true when it changed the display.
pub fn apply(a: &Action, scene: &Scene, regs: &mut [Region]) -> bool {
    match a {
        Action::SnapBackHome { home } => {
            // The table row's own home is `#snapback`'s: the current week's top.
            let target = if *home > 0.0 { *home } else { calendar_home_top(scene) };
            match regs.iter_mut().find(|r| r.name == "calendar") {
                Some(r) => {
                    r.scroller.scroll_to(target, true);
                    true
                }
                None => false,
            }
        }
        _ => false,
    }
}
