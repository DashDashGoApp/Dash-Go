//! `layout` — T3 native layout ports (T3a inventory, plan D23 record/replay gate).
//! `tier`: the five display-tier chooser (`js/preflight-fit.js:3`, `js/dashboard-fit.js:25`),
//! replayed byte-equal against fixtures recorded by `tools/recorder/record.mjs`.
//! `launcher`: app-launcher overlay geometry recomputed the way WebKitGTK 2.52.6 lays it out
//! (CSS min/clamp/vw + 3x3 fr grid), integer-validated against the R0b display list in
//! `fixtures/menu.json`.
pub mod calendar;
// F23-2: the dashboard `#app` grid (`base.css:116-125` + `responsive.css:214-218`).
pub mod app_grid;
pub mod chromepill;
pub mod clock_inline;
pub mod control_scroll;
pub mod day_boxes;
// F23-5: the day popup's LIST-view breakpoint table (`day-timeline-popup.css:161-180`).
pub mod day_list_bp;
pub mod day_timeline;
pub mod family_board;
pub mod family_footer;
pub mod fit_dock;
pub mod launcher;
pub mod map_state;
// F21: the OSM tile grid, Web-Mercator projection and the search marker's placement.
pub mod map_tiles;
pub mod js_string;
pub mod list_overscan;
pub mod lists_ticker;
pub mod osk_flex;
pub mod osk_geom;
pub mod osk_rows;
pub mod lite_fit;
pub mod radar;
pub mod radar_lite;
pub mod radar_provider;
pub mod scroll_anchor;
pub mod scroll_geo;
pub mod scroll_idle;
pub mod scroll_policy;
pub mod sidebar_geom;
pub mod sidebar_layout_split;
pub mod sidebar_wx;
pub mod tier;
pub mod weather_now;
pub mod weather_now_bits;
