//! F23-2/F23-3 — the DOCK-CLASS resolution seam of the sectioned dashboard.
//!
//! The `#app` dock/stack classes (`fit-dock-weather` / `fit-dock-sidebar` / `fit-stack`) are the
//! sidebar geometry pass's OUTPUT (`dashboardFitState`, `dashboard-fit.js:143-156`), not a data
//! field, and F23-2 has to resolve them BEFORE the grid is laid out (`#app.fit-stack` replaces the
//! template, `responsive.css:214-218`). That makes them a late input of four section
//! fingerprints, which is why this lives beside `sections` rather than inside it (400-line guard):
//!
//! * `side` paints the `#sidebar`/`#agenda` boxes (`display:contents` under the stack) and the
//!   F23-3 dock controls (`#fitdocktabs`, the two `.fitdock-inline-toggle` buttons);
//! * `clock` becomes the full-width slim strip under the stack (`responsive.css:220-227`);
//! * `agenda` paints nothing under the stack (`#agendalist{display:none}`, `:227`);
//! * `weather` paints nothing under `fit-dock-sidebar`/`fit-stack` (`:209,227`).
//!
//! F23-3 shipped without this (its deferral #1): the four fingerprints covered the profile, the
//! viewport and their data, so a DATA ARRIVAL that flipped a dock class without a resize left the
//! controls one arrival stale — the old toggle still painted (and still tappable) while the column
//! behind it had already moved. Folding `Classes::from_state(&fit)`'s three-bit signature
//! (`dashboardFitDockClassSignature`, `dashboard-fit.js:67-71`) into those four makes a class flip
//! a repaint even though no other input moved.
//!
//! The same pass owns F23-2's deferred `dashboardFitWeatherDayLimit` (`:211-224`): the 3-day
//! `#wx14` preview is a function of the RESOLVED classes too, so it is resolved here (see
//! [`Resolved::day_limit`]) and applied by the caller to the tree before the weather fingerprint.
use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::typography::{ClockType, WxType};
use crate::layout::sidebar_geom::Classes;
use crate::render::Replay;
use crate::time::tz::Zone;

use super::dash::Clock;
use super::sections::DashboardBuilder;
use super::secstate::{cls_tag, fold, Fp};
use super::sidebar::SideIn;

/// Everything the resolution reads: the early geometry pass's inputs plus the field lists the four
/// sidebar fingerprints cover (the contract in `sections`' module header).
pub struct In<'a> {
    pub profile: &'a str,
    pub vw: f64,
    pub side_vh: f64,
    pub z: &'a Zone,
    pub today: i64,
    pub app: &'a str,
    pub tier: &'a str,
    pub side_in: &'a SideIn<'a>,
    pub clock: &'a Clock,
    pub ct: &'a ClockType,
    pub wt: &'a WxType,
    pub geom: &'a crate::data::geomtype::GeomType,
    pub caltype: &'a CalType,
    pub dock_sig: &'a str,
    pub pin: [i64; 6],
    pub events: &'a [Value],
    pub day: &'a str,
    pub icon_style: &'a str,
}

/// One pass's resolved state: the classes the grid and the sidebar runs paint from, and the `#wx14`
/// strip's day limit (`0` = the whole configured window).
pub struct Resolved {
    pub classes: Classes,
    pub day_limit: i64,
    /// Was this pass's tier dock-eligible (and not Lite)? The late sidebar pass below is only for
    /// the tiers that did NOT pay for the early one.
    pub dock_tier: bool,
}

/// Resolve the classes, fold their signature into `fps[2..=5]`, apply `#wx14`'s day limit, and take
/// the weather fingerprint from the tree the section will paint. `rp` is only used by the early
/// geometry pass. `tree` is edited in place when the dock-weather preview applies.
pub fn resolve(b: &mut DashboardBuilder, i: In<'_>, tree: &mut Value, fps: &mut [u64; 9], rp: &mut Replay) -> Resolved {
    // D52: one tier — every dock-eligible tier pays the early geometry pass (the Lite skip is gone).
    let dock_tier = crate::layout::app_grid::dock_eligible(i.tier);
    if dock_tier {
        b.geo_pass(i.profile, i.vw, i.side_vh, i.z, i.today, i.side_in, tree.clone(), i.ct, i.geom, i.dock_sig, fps[2], fps[4], i.app, rp);
    }
    // Outside a dock-eligible tier the decision can only ever be class-free (`fit_state`'s own
    // `dock_eligible` gate, `dashboard-fit.js:145`), so the tag is the constant `000` there and
    // those tiers' fingerprints are untouched by this fold.
    let classes = if dock_tier { Classes::from_state(b.fit().expect("the dock pass ran")) } else { Classes::NONE };
    let tag = cls_tag(classes);
    for slot in [2usize, 3, 4] {
        fps[slot] = fold(fps[slot], tag);
    }
    let day_limit = classes.weather_day_limit(false);
    if day_limit > 0 {
        // F23-2/F23-3: the docked strip is the 3-day PREVIEW (`#wx14` is `display:none` in exactly
        // this state, so the limit moves no box). The rows it will paint, and the rows the section
        // fingerprint folds, must be the same ones, so the tree is capped here — before the
        // fingerprint — and the weather half is re-placed on the capped rows.
        let before = tree["strip"]["kids"].as_array().map_or(0, Vec::len);
        super::sections_wx::limit_strip(tree, day_limit as usize);
        if tree["strip"]["kids"].as_array().map_or(0, Vec::len) != before {
            let wx = super::geowx::wx_boxes(i.vw, i.side_vh, i.side_in, tree, rp);
            let f = super::geowx::wx_key(&wx);
            if let Some(g) = b.geom_mut() {
                g.set_weather(wx, f, i.side_in);
                g.now_strip = tree.clone();
            }
        }
    }
    // `weather`: profile, viewport, the tree (`sections_wx::sig_tree`; FX79's
    // `weatherForecastMaxDays` rides it), the pinned day, the icon style, `WxType`, the sidebar
    // width, `weatherDetailMode`'s two pill flags (`settings-runtime.js:260-263`) and the dock.
    let mut h = Fp::new();
    h.s(i.profile); h.f(i.vw); h.f(i.side_vh);
    h.s(&super::sections_wx::sig_tree(tree, i.side_in));
    h.s(i.day); h.s(i.icon_style); h.wty(i.wt); h.gside(i.geom);
    h.b(i.side_in.show_uv); h.b(i.side_in.show_aqi); h.s(i.dock_sig);
    fps[5] = fold(h.done(), tag);
    Resolved { classes, day_limit, dock_tier }
}
