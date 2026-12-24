//! The Dashboard Control console's pages and the kit they are laid out with.
pub(crate) mod ctls;
pub(crate) mod icons;
pub(crate) mod ink;
pub(crate) mod kit;
pub(crate) mod page_cal;
pub(crate) mod page_display;
pub(crate) mod page_msgs;
pub(crate) mod page_overview;
pub(crate) mod page_people;
pub(crate) mod page_sched;
pub(crate) mod page_set;
pub(crate) mod page_system;
pub(crate) mod page_theme;
pub(crate) mod page_wx;
pub(crate) mod parts;
pub(crate) mod rows;
pub(crate) mod shell;
pub(crate) mod status;

use crate::kiosk::apps::control_ui::pages;
use crate::scene_build::control::ControlSpec;

/// Paint the open page at the cursor.
pub(crate) fn page(cx: &mut kit::Cx<'_, '_>, s: &ControlSpec) {
    let list = pages(s.tab);
    match list.get(s.ui.page).unwrap_or(&list[0]).slug {
        "home" => page_overview::home(cx, s),
        "theme" => page_theme::theme(cx, s),
        "visual" => page_display::visual(cx, s),
        "type" => page_display::text(cx, s),
        "screen" => page_display::screen(cx, s),
        "wx" => page_wx::weather(cx, s),
        "maps" => page_wx::maps(cx, s),
        "update" => page_system::update(cx, s),
        "backups" => page_system::backups(cx, s),
        "diag" => page_system::diagnostics(cx, s),
        "term" => page_system::terminal(cx, s),
        "hist" => page_system::history(cx, s),
        "power" => page_system::power(cx, s),
        "cals" => page_cal::list(cx, s),
        "connect" => page_cal::connect(cx, s),
        "layout" => page_cal::grid(cx, s),
        "sched" => page_sched::schedules(cx, s),
        "data" => page_cal::data(cx, s),
        "msgs" => page_msgs::list(cx, s),
        "dates" => page_msgs::dates(cx, s),
        "builtins" => page_msgs::builtins(cx, s),
        "feeds" => page_msgs::feeds(cx, s),
        "sec" => page_set::security(cx, s),
        "people" => page_people::people(cx, s),
        "loc" => page_set::location(cx, s),
        "lists" => page_set::lists(cx, s),
        _ => {}
    }
}
