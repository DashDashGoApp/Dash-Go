//! `popups` — the popup surfaces and the private model/paint helpers they share: the day
//! popup ([`popup_day`], its view chrome [`popup_view`], timeline [`popup_timeline`], list
//! [`popup_list`] and all-day sections [`popup_allday`]), the event popup ([`popup_event`])
//! and the weather day popup ([`popup_weather`] + its body).
//!
//! Split out of `scene_build/mod.rs` for the 400-line size guard, following the crate's
//! pattern (`layout/lite_fit/mod.rs`): a group of `pub mod` + `pub use` lines moves into a
//! small submodule and the parent re-exports it (`pub use popups::*;`), so no path changes
//! — `scene_build::popup_weather::…`, `scene_build::build_popup_day` and friends still
//! resolve exactly as before.
//!
//! `#[path]` is deliberate: it keeps every popup file in `scene_build/` instead of a
//! `popups/` directory, so the `super::keys` / `super::paint` / `super::popup_*` paths
//! *inside* those files keep meaning what they always meant (see the re-imports below,
//! which make the parent's items reachable as this module's own).
use super::{day_text, icons, keys, paint, Builder, Rect};

#[path = "popup_allday.rs"]
mod popup_allday;
#[path = "popup_day.rs"]
pub mod popup_day;
// FX15 (4): the EMPTY day's popup — `div.dt-empty` "No events." + the writeback `+ Add event`
// row, the branch `day-popup.js:151-154` paints instead of a view (`popup_day.rs` is at its cap).
#[path = "popup_day_empty.rs"]
mod popup_day_empty;
#[path = "popup_list.rs"]
mod popup_list;
#[path = "popup_timeline.rs"]
mod popup_timeline;
// F25-6: the light-theme popup literals shared by every popup painter (`popups-alerts-maps.css:
// 7-9,21,31,184-191,219-224,347-372`, `day-timeline-popup.css:142-159`).
#[path = "popup_light.rs"]
pub(crate) mod popup_light;
// F6c: the calendar-colour tint every day-popup card carries (`dtApplyCardColor`).
#[path = "popup_tint.rs"]
mod popup_tint;
#[path = "popup_view.rs"]
mod popup_view;
#[path = "popup_event.rs"]
pub mod popup_event;
#[path = "popup_event_meta.rs"]
mod popup_event_meta;
#[path = "popup_event_actions.rs"]
mod popup_event_actions;
// FX8c: the built popup type + its `#pop.eventpop` scroll root (the 400-line guard).
#[path = "popup_event_surface.rs"]
mod popup_event_surface;
// F4: the EVENT MAP preview block inside `#pop.eventpop` (`loadEventMap`).
#[path = "event_map.rs"]
pub mod event_map;
#[path = "event_map_geom.rs"]
mod event_map_geom;
// F18: the two calendar-writeback popups (`#pop.calendareventform` / `#pop.calendarconfirm`).
#[path = "wbform.rs"]
pub mod wbform;
#[path = "wbform_types.rs"]
mod wbform_types;
#[path = "wbform_paint.rs"]
mod wbform_paint;
#[path = "wbform_confirm.rs"]
pub mod wbform_confirm;
// F18c: the RECURRING-EVENT MANAGE popup (`#pop.calendarrecurringmanage`).
#[path = "wbmanage.rs"]
pub mod wbmanage;
// F5: the MESSAGE OPTIONS popup (`#pop.messagepop`).
#[path = "popup_message.rs"]
pub mod popup_message;
// F6: the ONE shared small-modal `#pop` builder + its four popup families (health warnings,
// managed schedule, app-calendar groups) and the date helpers they share.
#[path = "simplepop.rs"]
pub mod simplepop;
#[path = "simplepop_blocks.rs"]
mod simplepop_blocks;
#[path = "simplepop_style.rs"]
pub(crate) mod simplepop_style;
#[path = "simplepop_dates.rs"]
pub mod simplepop_dates;
#[path = "simplepop_health.rs"]
pub mod simplepop_health;
#[path = "simplepop_managed.rs"]
pub mod simplepop_managed;
#[path = "simplepop_group.rs"]
pub mod simplepop_group;
// The row-press writes of the group popups (what a checkbox tap posts).
#[path = "simplepop_writes.rs"]
pub mod simplepop_writes;
// R7: the WEATHER ALERT popup (`#pop`, the generic shell — `showAlertPopup`).
#[path = "popup_alert.rs"]
pub mod popup_alert;
#[path = "popup_weather.rs"]
pub mod popup_weather;
// F3g-wxdone: the metric-card glyph table (`WX_METRIC_ICON_SVGS`) — `wxstaticons` is GENERATED
// by `tools/gen_weather_icons.mjs`; `popup_weather_icons` is the wrapper (`wxMetricIcon`).
#[path = "wxstaticons.rs"]
pub mod wxstaticons;
#[path = "popup_weather_icons.rs"]
pub mod popup_weather_icons;

pub use popup_day::{build_popup_day, build_popup_day_wb, DayView, PopupDay, PopupView};
pub use popup_event::{build_popup_event, build_popup_event_map, EventFacts, EventPopup};
pub use popup_event_actions::WbNote;
pub use event_map::{blocks, stage_height, MapBlocks, MapMeta, MapReady, MapState};
pub use popup_alert::{build_popup_alert, AlertFacts, AlertPopup};
pub use popup_message::{build_popup_message, MessagePopup, MsgAct};
pub use wbmanage::{build as build_wbmanage, Caps as WbManageCaps, WbManage};
