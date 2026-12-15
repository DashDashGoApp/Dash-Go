//! S3a — the native SCENE BUILDER: layout boxes + the S2 paint-style table + T2-shaped text in,
//! a [`Scene`] display list out — the same typed items the renderer already paints
//! (`render/scene.rs`), so nothing downstream knows whether a frame came from a capture or from
//! Rust.
//!
//! Two jobs:
//! * [`Builder`] — the small paint API: `push_box(rect, style)` (background, vertical linear
//!   gradients, per-side borders, corner radii, box-shadows), `push_text(rect, text, style)`
//!   (shaped through T2 `Replay::measure`, ellipsis per `text-overflow`), a clip stack for
//!   containers, and owner keys in the V2 grammar (the path the S2 table and the V3 display list
//!   both use, so a built item resolves the same style the captured one did).
//! * [`calendar::build_calendar`] — the calendar surface (header, week rows, day cells, event
//!   chips incl. the `+N more` row) built from the C5 layout modules + S2 styles.
//!
//! Paint features the renderer does NOT implement are collected in [`Builder::unsupported`] rather
//! than silently dropped: directional/radial/conic gradients (`render/util.rs::gradient_stops`
//! only accepts a bare stop list, painted top→bottom), background layers beyond that, `outline`,
//! `filter`/`backdrop-filter`, and SVG/icon art (T5). `opacity` is applied per item, COMPOSED down a
//! group tree by `op_push`/`op_restore` (`opgroup.rs`) — the capture's own chain product.
use std::sync::Arc;

use crate::render::scene::Item;

pub mod agenda;
// F8: the shared modal APP SHELL (scrim + panel + head + body port) every launcher app mounts in.
pub mod appshell;
pub mod app_theme; // F25-4: the app-overlay palette (one `Colors` per build).
// F14: the Chore Wheel app body (tabs + today grid + wheel + upcoming), wide tier.
pub mod chorewheel;
pub mod family;
// F23-5: the family board's <=760 row branch (`family-board.css:16,26`).
pub mod family_narrow;
pub mod family_form;
pub mod family_inbox;
pub mod chalk;
pub mod chalk_layout;
// F22a: the Dashboard Control console (shell + Overview cards + PIN gate) as one painter.
pub mod control;
// FX83: the console's OPEN page offset (WebKit scroll anchoring) as one pure rule.
pub mod control_anchor;
pub mod control_scrollthumb;
// FX96: the console's dimmer-AA rule and its type ladder, readable by the item tests
// (`tests/control_cleanup_fx96.rs`) — the same values the builders paint with.
pub use control_shell_tokens::{aa_dimmer, contrast};
pub use control_style::{TYPE_GLYPH, TYPE_OTHER, TYPE_SCALE};
// FX83: the console's `@media` grid tiers (`layout.css:264-281`) as one place.
pub mod control_tier;
pub mod control_content;
pub(crate) mod control_content_builtins;
pub(crate) mod control_content_dates;
pub(crate) mod control_content_feed;
pub(crate) mod control_content_field; pub(crate) mod control_content_list; pub(crate) mod control_content_opt; pub(crate) mod control_content_osk; pub(crate) mod control_content_ui;
pub mod control_display;
// F22g: the Calendars page (Manage calendars + its Calendar Manager groups) and its
// progress/layout/schedule cards (module declarations packed for size_guard).
pub mod control_calmanager; pub mod control_calparts; pub mod control_calprivate; pub mod control_calendars;
// F22k: the Quick-visibility `#pop.calendarconfirm` popup over the Calendars page.
pub(crate) mod control_calconfirm;
pub mod control_calcards; pub mod control_callayout; pub mod control_calsched; pub mod control_calhealth; pub mod control_hscedit;
mod control_disp_maps; mod control_disp_screen; mod control_disp_theme; pub(crate) mod control_disp_thememeta;
pub mod control_disp_type;
mod control_disp_ui; mod control_disp_util; mod control_disp_visual; mod control_disp_weather;
// FX63-1: the Display card's PRE-ANSWER body (the loading state cards cards 3-4 paint before their read answers).
mod control_disp_pending;
mod control_health;
mod control_style;
pub(crate) mod control_hits; mod control_painter; mod control_shell_tokens;
mod pageclip; pub(crate) mod reanchor; // FX26t: the page's content clip + `push_text`'s re-anchor, for the shift
pub(crate) mod control_sys_console; pub(crate) mod control_sys_diag; pub(crate) mod control_sys_misc;
pub(crate) mod control_sys_pkg; pub(crate) mod control_sys_ui; pub(crate) mod control_sys_update;
pub mod control_system;
// F22j: the Settings page (`#ctrlpage-control`).
pub mod control_set; mod control_set_loc; mod control_set_people; mod control_set_person; mod control_set_notify;
mod control_set_sec; mod control_set_todo; mod control_set_todo_grid; mod control_set_ui;
mod control_set_pending;
pub(crate) mod control_overview; mod control_pin;
pub(crate) mod control_wrap; #[cfg(test)] mod control_wrap_tests; // FX16: the console's text wrap + its pin
#[cfg(test)] mod fx47_tests; // FX47: one measure per run + the metrics-down path's equivalence.
pub mod maint; pub mod maint_form;
pub mod routines; pub mod routines_form;
mod chorewheel_kit;
mod chorewheel_upcoming;
// F16: the Plan/Manage/History views, the chore form + confirm + pickers, and the conic wedges.
mod chorewheel_manage;
mod chorewheel_views;
mod chorewheel_today;
pub mod chorewheel_wheel;
// R7-alertbar: the `#alertbar` banner + `#alerttab` docked tab (a pure painter + state machine).
pub mod alertbar;
mod caltype_paint; pub mod geowx; // FX31c: the sidebar geometry's weather projection (its memo key).
pub mod calbirthday; pub mod calcell; pub mod calchip_pay; pub mod calfinish; pub mod calmore; pub mod calprof; pub mod secwatch;
pub mod calendar;
pub mod calspan;
// F12: the To Do app body (toolbar/prompt/rows) and the neutral body↔router hit contract.
pub mod hit;
pub mod lists_body;
pub mod lists_grocery;
pub mod lists_people;
pub mod lists_prompt;
pub mod lists_row;
pub mod chrome;
mod css;
pub mod dash;
// F23-2: the `#clock` paint in both templates (sidebar column + `#app.fit-stack` strip).
pub mod clock_paint;
pub mod fades;
pub mod icons;
// G3: the five per-style icon art tables, GENERATED by tools/gen_weather_icons.mjs.
pub mod icons_bold;
pub mod icons_contrast;
pub mod day_text;
pub mod decor;
// F7: demo-mode presentation (`#demobadge` pill + the `#calwrap` inset ring).
pub mod demo_badge;
pub mod evuid;
// F3g: the 27 seasonal-decor art arrays, GENERATED by tools/gen_decor_art.mjs.
pub mod decor_art;
pub mod icons_outline;
pub mod icons_playful;
mod items; // FX47: the item pushes (split out of here for the 400-line guard) + `push_text_measured`.
pub mod inspect;
pub mod icons_soft; pub mod keys; mod daystate; mod opgroup;
// F21: the interactive map surface (`#mapfull`) painted from 1.5.26's chrome CSS.
pub mod map;
pub mod map_geom;
pub mod map_kb;
pub mod launcher;
mod launcher_icons;
pub mod radar;
// F23-5: the radar overlay's <=640 branch (`touch-radar.css:63`).
pub mod radar_compact;
// F23-3: the fit dock SHEET (`#fitdocksheet` + its dock controls) and the moved source body.
pub mod fitdocksheet;
pub mod fitdocksheet_body;
pub mod fitdocksheet_ctl;
// T5: the optional dashboard Lists dock (`#listsdock`) + its ticker text/marquee maths.
pub mod listsdock;
pub mod listsdock_ticker;
// T5-dock: the EXPANDED dock body (tabs / toolbar / task rows, `#listsdock-body`).
pub mod listsdock_body;
// F23-5: the dock's <=900/<=640 branches (`lists-dock.css:147-162`).
pub mod listsdock_bp;
pub mod moon;
pub mod lane_type;
pub mod msgbox; pub mod msgtext;
// FX68: the family-board urgent footer (`#familyboardfooter`) and its lane reflow.
pub mod famfooter;
pub mod osk; pub mod osk_paint; // F25-5: the keyboard's themed paint cascade (size_guard packing).
// F19: the `#oauthdisplay` scrim + panel painter (oauth-display.css).
pub mod oauthqr;
pub mod paint;
// F10: the people/Control PIN keypad (`openPINField`) — numeric pad, masking, notice rows.
pub mod pinpad;
mod popups;
pub mod rowkeys; mod calchip_holiday;
mod salt;
mod snapback;
pub mod sidebar; pub mod sections_wx; // P3: the weather section's painted-input projection
pub mod sections;
mod sections_dock; // F23-2/F23-3: the resolved dock classes as a fingerprint input.
// FX68: the sectioned builder's per-section fingerprint/state (split out for the 400-line guard).
mod secstate;
pub mod status; // T7: the launcher status pages (splash + safe-mode), ported from `app/ui/*.html`.
pub mod text_pens; // FX39: per-character pens for `push_text` (carets are per GRAPHEME).
pub mod weather; mod weather_pills; mod weather_pill_wrap; // FX8b: the UV/AQI `.pill` category fallback; FX13: its hinted-pen wrap.
mod weeknum;

pub use alertbar::{build_alert_banner, display_mode, AlertBanner, AlertDisplay};
pub use css::{parse_color, parse_color_reference};
pub use dash::{build_dashboard, build_dashboard_docked, data_from_payload, Clock, DashBuild, DashScene};
pub use fitdocksheet::{Kind as FitDockKind, Tokens as FitDockTokens};
pub use day_text::DayText;
pub use launcher::{apps_from_payload, build_launcher_geom, build_launcher_geom_themed, build_launcher_overlay, build_launcher_overlay_themed, App, LauncherBuild};
pub use osk::{build_osk, build_osk_panel, build_osk_panel_themed, build_osk_themed, key_at, OskBuild};
pub use pinpad::{build as build_pinpad, build_themed as build_pinpad_themed, PadKind, PinPadBuild, PinPadSpec};
pub use popups::*;
pub(crate) use css::{grad_stops, parse_shadows, split_top};

/// Build the exact 4-side value CSS serialises as `[top, right, bottom, left]`.
type Quad = [f32; 4];

/// A paint rect in CSS px `[x, y, w, h]` (the layout modules' `R`/`Rect` shape).
pub type Rect = [f64; 4];

/// Debug/inspection helpers (moved to `inspect.rs` for the 400-line guard): text runs, items, boxes.
pub use inspect::{box_bgs, box_edges, box_items, box_paint_full, box_paints, box_rings, img_items, text_run_boxes, item_clips, item_census, item_shape, svg_full, svg_items, text_clipped, text_fonts, text_glyph_n, text_items, text_ops, text_runs, value_fonts, BoxPaint};

/// The display-list builder. Items accumulate in paint order; every pushed item captures the
/// current clip and owner key, so a container can `push_clip` / `pop_clip` around its children.
pub struct Builder {
    /// `[0, 0, w, h]` — the screen clamp every bbox goes through (the painters clamp to it).
    pub vp: [f32; 4],
    items: Vec<Arc<Item>>,
    /// FX26t: the clip in force in both forms — painted (port included) and, inside a console page, the CONTENT one the shift moves (`pageclip.rs`).
    clip: pageclip::PageClip,
    seq: u64,
    /// G2: a per-section offset added to `seq` in item hashes. Sectioned builds run one Builder
    /// per section; without a namespace their `seq` counters collide (e.g. a weather icon and a
    /// calendar chip icon both landing on seq=1), and the painter's raster/run caches — keyed by
    /// item hash — would then serve one section's pixels under the other's key.
    seq_base: u64,
    /// FX26s: the COMPOSED group opacity in force — every item pushed under it multiplies its own
    /// `opacity` by this product (`op_push`/`op_restore`, `opgroup.rs`), which is why a nested CSS
    /// group (`.72` inside `.86`) lands on the leaf at .6192 by COMPOSITION, never a constant.
    gop: f32,
    /// Paint features this build hit that the renderer cannot paint (deduplicated, stable order).
    pub unsupported: Vec<&'static str>,
}

impl Builder {
    pub fn new(vw: f64, vh: f64) -> Builder {
        let vp = [0.0, 0.0, vw as f32, vh as f32];
        Builder { vp, items: Vec::new(), clip: pageclip::PageClip::new(vp), seq: 0, seq_base: 0, gop: 1.0, unsupported: Vec::new() }
    }

    /// G2: namespace this Builder's item-hash `seq` space (nonzero for sectioned builds; the
    /// whole-page build keeps the default 0 so captured-scene hashes are unchanged).
    pub fn with_seq_base(mut self, base: u64) -> Builder { self.seq_base = base; self }

    /// Note a paint feature the renderer does not implement (once).
    pub fn note(&mut self, what: &'static str) {
        if !self.unsupported.contains(&what) { self.unsupported.push(what); }
    }

    /// The clipping container currently in force: `[x0, y0, x1, y1]`.
    pub fn clip(&self) -> [f32; 4] { self.clip.paint }

    /// Enter a clipping container (intersected with the enclosing clip).
    pub fn push_clip(&mut self, r: Rect) { self.clip.push(r); }

    /// FX26t: enter a console page's SCROLL PORT — the one clip the shift does NOT move. The content clip (`Item::clip_c`) starts here, and every later `push_clip` (a card's `overflow:hidden` box) is content that moves with the page.
    pub fn push_clip_port(&mut self, r: Rect) { self.clip.push_port(r); }

    /// FX26t: the page's `scrollTop`, in force for the items pushed after it (`Item::cy`).
    pub fn set_scroll(&mut self, s: f64) { self.clip.set_scroll(s); }

    /// Leave the innermost clipping container.
    pub fn pop_clip(&mut self) { self.clip.pop(); }

    pub fn len(&self) -> usize { self.items.len() } pub fn is_empty(&self) -> bool { self.items.is_empty() }
    pub(crate) fn items_ref(&self) -> &[Arc<Item>] { &self.items } pub(crate) fn push_raw(&mut self, it: Arc<Item>) { self.items.push(it); }
}
