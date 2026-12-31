//! G2 — the SECTIONED dashboard: build/refresh the dashboard as eight independent item runs.
//!
//! `build_dashboard` (dash.rs) builds the whole page in one pass; every data refresh paid the
//! full cost even when one weather field changed. This module keeps the SAME builders, but per
//! SECTION, and remembers each section's item run plus a fingerprint of exactly the inputs that
//! run reads. On refresh, only sections whose fingerprint moved are rebuilt; the others keep
//! their items byte-for-byte (same `Arc`s), and the scene is spliced back together in the same
//! z-order the whole-page build produces. `DashboardBuilder::build` (full) and `::refresh`
//! (incremental) go through the identical code path, so a spliced scene is item-identical to a
//! full rebuild — the byte-identity gate (`tests/refresh_sections.rs`) proves it by pixel hash.
//!
//! Sections, in scene order, and the inputs each fingerprint covers (the fingerprint is the
//! contract: an input outside the list CANNOT change the section's items):
//! * `page`     — body/app/`#calwrap` boxes: profile, viewport, `chrome.wrap`.
//! * `calendar` — `build_calendar`: profile, viewport, `chrome` (all five seam fields),
//!                `calendar_weeks()` + `showIsoWeekNumbers`, the pinned local day (`pin[0..3]`),
//!                `events`, `wx.daily.{time,temperature_2m_max,temperature_2m_min}`, `CalType`
//!                (F3b-4a) and FX79's `GeomType::wx_forecast_days` (`calendar-grid.js:38`'s cap).
//!                A `settings.timezone` change moves the pin itself.
//! * `side`     — `#sidebar`/`#agenda` boxes: profile, viewport (flex fractions of `vh`).
//! * `clock`    — the clock run: profile, viewport, the clock TEXT and `ClockType` (F3b-1).
//! * `agenda`   — `#agendalist` box + rows: profile, viewport, the pinned local day, `events`,
//!                FX79's horizon `GeomType::agenda_weeks_below` (`calendar-agenda.js:62`),
//!                `ClockType` (the list sits under `#clock`) and `CalType` (F3b-4b).
//! * `weather`  — `#weather`/`#wxnow`/`#wx14`: profile, viewport, the weather TREE
//!                (`sections_wx::sig`; FX79's `weatherForecastMaxDays` rides it as
//!                `cfg.weatherForecastMaxDays`), the pinned day, `weather_icon_style()` and
//!                `WxType` (F3b-2). `#weather` is a flex fraction of `vh`, so no other section
//!                depends on the weather type.
//! * `chrome`   — launcher button: profile, viewport, `chrome.wrap` (the lane rect), the moon DISC document `build_launcher` paints (`moon::sig` of the pinned instant's phase).
//! * `lane`     — `#comptext` run: viewport, `chrome.wrap` (the lane rect), the tier, the
//!                compliment pool (the run loop rotates through all of it) and `MsgType` (F3b-3:
//!                weight/stack move every lane item's paint style).
//!
//! The four sidebar sections share ONE geometry pass, run only when one of them is dirty and
//! MEMOISED (FX31) on a key that excludes the clock TEXT (a minute tick reuses it); FX31d splits it
//! into a weather-free half (memoised) + a weather half re-placed on an IN projection.
use std::sync::Arc;

use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::decortype::DecorType;
use crate::data::geomtype::GeomType;
use crate::data::typography::{ClockType, MsgType, WxType};
use crate::data::DashboardData;
use crate::render::scene::Kind;
use crate::render::{Item, Replay, Scene};
use crate::time::tz::Zone;
use crate::visual::feed::pin_today;
use crate::visual::styles::StyleTable;

use super::calendar::build_calendar_trimmed;
use super::chrome::build_launcher;
use super::dash::{Clock, DashBuild, DashScene};
use super::secstate::{Fp, Section};
use super::icons::Style as IconStyle;
use super::keys::{CalChrome, seg};
use super::sidebar::{SideGeom, SideIn, build_side_agenda, build_side_boxes, build_side_clock, build_side_weather, sidebar_above};
use super::Builder;

/// Section names in scene (splice) order. `kiosk::refresh` maps a dirty name to the scroll layer
/// of the same region (calendar → the calendar scroller, agenda → the agenda scroller). T5 appends
/// `dock` (the optional Lists dock, `lists-dock.css`): it owns the app grid's THIRD row and nothing
/// else, so it is spliced last and its damage rect is the dock row alone.
pub const SECTIONS: [&str; 9] = ["page", "calendar", "side", "clock", "agenda", "weather", "chrome", "lane", "dock"];

/// The sectioned dashboard state: the nine sections + the page background (the calendar build's `bodyBg`).
pub struct DashboardBuilder {
    secs: Vec<Section>,
    bg_raw: Option<String>,
    bg: [f32; 4],
    /// G2: bumped every pass and mixed into the seq bases (a rebuilt section must not reuse an item
    /// hash: the painter's text-run cache is keyed by it), so the OLD glyphs can never be served.
    epoch: u64,
    /// T5: the raw `/api/todo/dock` summary when `todo.dashboardDock` is on (`None` = the default,
    /// `lists-dock.js:5`, which keeps every fingerprint and item exactly as before).
    dock: Option<Value>,
    /// FX31: the memoised sidebar geometry pass (`geo_fp`, pass) — blind to the clock TEXT, so a
    /// `clock`/`chrome` minute tick reuses it.
    geom: Option<(u64, SideGeom)>,
    /// FX31b/FX43: the calendar's per-cell item-run cache + the clamp's wrap cache (both `invalidate`d).
    cal: super::calcell::CellCache,
    cal_wraps: crate::layout::calendar::cal_wrap_cache::WrapCache,
}

impl Default for DashboardBuilder { fn default() -> Self { Self::new() } }

impl DashboardBuilder {
    pub fn new() -> DashboardBuilder {
        DashboardBuilder { secs: SECTIONS.iter().map(|n| Section::new(n)).collect(), bg_raw: None, bg: [0.0; 4], epoch: 0, dock: None, geom: None, cal: super::calcell::CellCache::new(), cal_wraps: Default::default() }
    }

    /// G2: each section builds on its own `Builder`; the per-section base keeps their item-hash
    /// `seq` spaces disjoint (see `Builder::with_seq_base`) so the painter's hash-keyed caches
    /// never serve one section's raster under another section's key.
    fn base(&self, i: usize) -> u64 { 0x1_0000_0000_0000 * (i as u64 + 1) + (self.epoch << 32) }

    /// F3a2: force every section to rebuild on the next `refresh` (the theme changed: every
    /// section paints from the substituted table, but their data fingerprints did not move).
    /// The geometry memo survives: `sidebar_geom` never reads the table.
    pub fn invalidate(&mut self) { for s in &mut self.secs { s.fp = u64::MIN; } self.cal.clear(); self.cal_wraps = Default::default(); }

    /// Diagnostic (`bench_refresh`): per-section item counts of the last spliced scene, in scene
    /// order — what a refresh actually rebuilt, section by section.
    pub fn section_counts(&self) -> Vec<(&'static str, usize)> { self.secs.iter().map(|s| (s.name, s.items.len())).collect() }
    /// FX31b: the live per-cell item-run cache size, and the process-wide `(lookups, hits)` the
    /// gate's non-vacuity assertions read.
    pub fn cell_cache_len(&self) -> usize { self.cal.len() } pub fn cell_cache_stats() -> (u64, u64) { super::calcell::stats() }
    /// T5: hand the builder the dock summary (`None` = `todo.dashboardDock` off, the default).
    /// The dock changes the app grid, so a change here dirties the same seven regions a viewport
    /// change does (their geometry is a function of the trimmed column heights) plus the dock.
    pub fn set_dock(&mut self, summary: Option<Value>) { self.dock = summary; }

    /// Whole-dashboard build (item-identical to `build_dashboard`).
    #[allow(clippy::too_many_arguments)]
    pub fn build(&mut self, data: &DashboardData, seam: &DashScene, viewport: (f64, f64), profile: &str, clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay) -> DashBuild {
        let (out, _) = self.run(data, seam, viewport, profile, clock, z, chrome, table, rp, true);
        out
    }

    /// Incremental refresh: rebuild only the sections whose fingerprint moved; report each dirty
    /// section with its damage rect (its item bounds, old run ∪ new run, unclamped). A no-change
    /// refresh returns `dirty = []` and rebuilds nothing.
    #[allow(clippy::too_many_arguments)]
    pub fn refresh(&mut self, data: &DashboardData, seam: &DashScene, viewport: (f64, f64), profile: &str, clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay) -> (DashBuild, Vec<(&'static str, [f32; 4])>) {
        self.run(data, seam, viewport, profile, clock, z, chrome, table, rp, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn run(&mut self, data: &DashboardData, seam: &DashScene, viewport: (f64, f64), profile: &str, clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay, full: bool) -> (DashBuild, Vec<(&'static str, [f32; 4])>) {
        self.epoch += 1; super::secwatch::reset();
        let (vw, vh) = viewport;
        // T5: the optional Lists dock (`lists-dock.css:7-13`) adds a THIRD app grid row, so the
        // calendar column loses one row plus a grid gap and the sidebar column loses the same;
        // everything else (lane height, sidebar width, calendar header) is unchanged. Owned local
        // so the section stores below can still take `&mut self`.
        let dock_doc: Option<Value> = self.dock.clone().filter(super::listsdock::has_open_items);
        let fr = dock_doc.as_ref().map(|d| super::listsdock::frame(vh, super::listsdock::row_h_at(d, vw, vh)));
        let trim = fr.map(|f| f.cal_trim).unwrap_or(0.0);
        let dock_sig = match &dock_doc {
            Some(d) => format!("{}/{}", fr.map(|f| f.row_h).unwrap_or(0.0), serde_json::to_string(d).unwrap_or_default()),
            None => String::new(),
        };
        let side_vh = fr.map(|f| f.side_vh).unwrap_or(vh);
        let payload = &seam.payload;
        let events: Vec<Value> = payload["events"].as_array().cloned().unwrap_or_default();
        let empty = Value::Null;
        let wx = if data.weather.raw.is_null() { payload.get("wx").unwrap_or(&empty) } else { &data.weather.raw };
        let aqi = if data.aqi.raw.is_null() { payload.get("aqi").unwrap_or(&empty) } else { &data.aqi.raw };
        let day = seam.pinned_day();
        let root = crate::tier::root_class(profile);
        let app = format!("{root}>body[0]>div#app[4]");
        let today = pin_today(z, payload["pin"].as_array().map(|v| v.as_slice()).unwrap_or(&[]));
        // The moon's phase is the SCENE's instant (`weather-moon.js:4-6`), never the host clock.
        let phase = {
            let [y, m0, d, hh, mi, ss] = seam.pin;
            super::moon::phase_at(z.utc_from_local(y, m0 + 1, d, hh, mi, ss) as f64)
        };
        let tier = crate::visual::feed_calendar::sb_fit(vw, vh);
        // F3b-1: the clock's settings-resolved typography (one ClockType per pass).
        let ct = ClockType::from_settings(&data.settings);
        // One resolved typography/geometry/decor value per pass: weather (F3b-2), message lane
        // (F3b-3), event chips (F3b-4a), geometry preferences (F3b-4c, feeds BOTH clamps) and the
        // `seasonalDecor` mode (F3g, the calendar's only reader).
        let (wt, mt, evt, geom, decor) = (WxType::from_settings(&data.settings), MsgType::from_settings(&data.settings),
            CalType::from_settings(&data.settings), GeomType::from_settings(&data.settings), DecorType::from_settings(&data.settings));
        let side_in = SideIn { pinned_day: &day, events: &events, wx, aqi, clock, ct, wt, cal: evt, geom, icon_style: IconStyle::parse(data.settings.weather_icon_style()), show_uv: data.settings.show_uv, show_aqi: data.settings.show_aqi, profile };
        // FX26g: ONE weather render per pass — the fingerprint below and `sidebar_geom` both read
        // this tree, instead of the fingerprint rendering it and the geometry rendering it again.
        let mut wx_tree = super::sections_wx::weathered(&side_in);

        // --- fingerprints, part 1: the three sidebar sections the geo pass is keyed on ----------
        // (`side` and `agenda` are `geowx::geo_key`'s inputs — see `geo_pass`; all three are
        // computed BEFORE the class fold below, so the memo key never depends on its own output.)
        let mut fps = [0u64; 9];
        {
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh); h.gside(&geom); h.s(&dock_sig); fps[2] = h.done(); // side
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh); h.s(&clock.date); h.s(&clock.time); h.s(&clock.ss); h.s(&clock.ap); h.cty(&ct); h.gside(&geom); h.s(&dock_sig); fps[3] = h.done(); // clock
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh); for i in 0..3 { h.i(seam.pin[i]); } h.list(&events); h.cty(&ct); h.calty(&evt); h.grow(&tier, &geom); h.gside(&geom);
            // FX79: `weeksBelow` sets the agenda's horizon (the day blocks it emits), so a change
            // must rebuild the run — and the memoised sidebar geometry with it (geo_key folds this).
            h.i(geom.agenda_weeks_below); h.b(geom.clock24); h.s(&dock_sig); fps[4] = h.done(); // agenda (F3b-4b: + the resolved event typography — row heights, wrap decisions and every `.agtitle` run follow it; F3b-4c: + the geometry preferences — the row height moves the calendar and the sidebar width moves every agenda row)
        }
        // --- F23-2: resolve the dock/stack classes BEFORE the grid, and fold them -------------
        // The classes are the geometry pass's OUTPUT, so they land in the four sidebar
        // fingerprints (and the `#wx14` day limit with them) through `sections_dock::resolve` —
        // see that module for why F23-2's early pass and F23-3's stale-controls deferral are one
        // concern. Outside a dock-eligible tier it returns the constant class-free state.
        let dock = super::sections_dock::resolve(self, super::sections_dock::In {
            profile, vw, side_vh, z, today, app: &app, tier: &tier, side_in: &side_in,
            clock, ct: &ct, wt: &wt, geom: &geom, caltype: &evt,
            dock_sig: &dock_sig, pin: seam.pin, events: &events, day: &day,
            icon_style: data.settings.weather_icon_style(),
        }, &mut wx_tree, &mut fps, rp);
        let chrome_t = match self.geom.as_ref().map(|c| &c.1) {
            Some(g) if g.fit.stack => crate::kiosk::grid::stack_chrome(table, rp, vw, vh, crate::layout::app_grid::lane_token(&g.ab.sz.fit, vh), g.ab.clock_strip_ch, &g.ab.sz.fit),
            _ => CalChrome {
                wrap: [chrome.wrap[0], chrome.wrap[1], chrome.wrap[2], (chrome.wrap[3] - trim).max(1.0)],
                port: [chrome.port[0], chrome.port[1], chrome.port[2], (chrome.port[3] - trim).max(1.0)],
                head_h: chrome.head_h,
                snapback: chrome.snapback,
                row0_top: chrome.row0_top,
            },
        };
        let chrome = &chrome_t;
        let lane = [chrome.wrap[0], chrome.wrap[1] + chrome.wrap[3] + 3.0, chrome.wrap[2], (vh - (chrome.wrap[1] + chrome.wrap[3] + 3.0) - fr.map(|f| f.cal_trim).unwrap_or(0.0)).max(0.0)];

        // --- fingerprints, part 2: every section that reads the resolved grid -----------------
        {
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh); h.r(&chrome.wrap); h.s(&dock_sig); fps[0] = h.done(); // page
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh);
            h.r(&chrome.wrap); h.r(&chrome.port); h.f(chrome.head_h); h.f(chrome.row0_top); h.b(chrome.snapback);
            let (wa, wb) = data.settings.calendar_weeks(); h.i(wa); h.i(wb); h.b(data.settings.show_iso_week_numbers);
            // `firstDayOfWeek` (config-defaults.js:32) rotates the weekday header and every week row's
            // day columns; the raw value is folded so even a mod-7 no-op only over-invalidates.
            h.i(data.settings.first_day_of_week as i64);
            // F3b-4a: chip typography. F3b-4c: the row height, as the tier SIZES it (Q61).
            h.calty(&evt); h.grow(&tier, &geom);
            // FX79: the daily window the cells' weather chips read (`GeomType::wx_forecast_days`;
            // `calendar-grid.js:38`'s cap). `weeksBelow` is already folded above (h.i(wb)) — the
            // chips follow both the payload and this ceiling.
            h.i(geom.wx_forecast_days); h.b(geom.clock24);
            // F3g: the resolved decor MODE — `subtle`/`standard` change which decals the calendar
            // paints (the kind follows the table's theme, which `invalidate()` already covers).
            h.s(decor.mode.key());
            for i in 0..3 { h.i(seam.pin[i]); }
            h.list(&events);
            let d = &payload["wx"]["daily"];
            for k in ["time", "temperature_2m_max", "temperature_2m_min"] { h.v(&d[k]); }
            h.s(&dock_sig); fps[1] = h.done(); // calendar
            let mut h = Fp::new(); h.s(profile); h.f(vw); h.f(vh); h.r(&chrome.wrap); h.s(&super::moon::sig(phase, super::chrome::MOON as f32)); h.s(&dock_sig);
            // F3: sun texts + the stale issue list (`chrome::runs_sig`).
            let now_fp = { let [y, m0, d, hh, mi, ss] = seam.pin; z.utc_from_local(y, m0 + 1, d, hh, mi, ss) };
            h.s(&super::chrome::runs_sig(wx, data.settings.clock24, z, now_fp, &data.events.raw, data.settings.stale_cal_hours));
            fps[6] = h.done(); // chrome
            let mut h = Fp::new(); h.f(vw); h.f(vh); h.r(&chrome.wrap); h.s(&tier); h.s(&data.messages.compliment_texts.join("\u{1}")); h.i(mt.weight as i64); h.s(mt.stack);
            // FX68: `#familyboardfooter` paints in this section, and its mode reads the summary; the
            // lane reflow also reads the two flanks `#comptext`'s box is measured between (`#sun`'s
            // texts and the `#stale` pill), which is `chrome::runs_sig`'s material.
            h.v(&data.family_board.raw);
            h.s(&super::chrome::runs_sig(wx, data.settings.clock24, z, { let [y, m0, d, hh, mi, ss] = seam.pin; z.utc_from_local(y, m0 + 1, d, hh, mi, ss) }, &data.events.raw, data.settings.stale_cal_hours));
            h.s(&dock_sig); fps[7] = h.done(); // lane (F3b-3: + the resolved message weight/stack)
            let mut h = Fp::new(); h.f(vw); h.f(vh); h.s(&dock_sig); fps[8] = h.done(); // dock (T5)
        }
        let old_rect: Vec<[f32; 4]> = self.secs.iter().map(|s| s.rect).collect();
        let mut dirt = [full; 9];
        if !full { for i in 0..9 { dirt[i] = self.secs[i].fp != fps[i]; } }
        // --- section rebuilds (only what moved) ---------------------------------------------
        // page + calendar come from ONE build_calendar call (its run leads the page boxes).
        if dirt[0] || dirt[1] {
            let seq = self.base(1);
            let mut cal = build_calendar_trimmed(payload, viewport, profile, z, chrome, table, rp, data.settings.calendar_weeks(), data.settings.first_day_of_week, data.settings.show_iso_week_numbers, &evt, &geom, &decor, seq, trim, &mut self.cal, &mut self.cal_wraps);
            self.bg_raw = cal.scene.bg_raw.clone();
            self.bg = cal.scene.bg;
            let body_key = format!("{root}>body[0]");
            let wrap_key = format!("{app}>{}", seg("section", &[], Some("calwrap"), 0));
            let mut page: Vec<Arc<Item>> = Vec::new();
            let mut calendar: Vec<Arc<Item>> = Vec::new();
            for it in cal.scene.items {
                let owner = it.owner.as_deref().unwrap_or("");
                if owner == body_key || owner == app || owner == wrap_key { page.push(it); } else { calendar.push(it); }
            }
            let (unsup, miss) = (cal.unsupported, cal.missing_style);
            self.store(0, fps[0], page, unsup.clone(), Vec::new(), Vec::new());
            let cal_fades = std::mem::take(&mut cal.scene.fades);
            self.store(1, fps[1], calendar, unsup, miss, cal_fades);
        }
        // The four sidebar sections share ONE geometry pass. F23-2 already ran it above on a
        // dock-eligible tier (the grid depends on it); everywhere else it runs here, when a sidebar
        // section is dirty, memoised on `geo_fp` (blind to the clock text and every weather input).
        if dirt[2] || dirt[3] || dirt[4] || dirt[5] {
            if !dock.dock_tier {
                self.geo_pass(profile, vw, side_vh, z, today, &side_in, wx_tree, &ct, &geom, &dock_sig, fps[2], fps[4], &app, rp);
            }
            let cache = self.geom.take();
            {
                let g = &cache.as_ref().expect("geometry cache").1;
                for (idx, which) in [(2usize, 0usize), (3, 1), (4, 2), (5, 3)] {
                    if !dirt[idx] { continue; }
                    let mut b = Builder::new(vw, vh).with_seq_base(self.base(idx));
                    let (mut missing, mut fades) = (Vec::new(), Vec::new());
                    match which {
                        0 => build_side_boxes(g, &side_in, &mut b, table, rp, &mut missing),
                        1 => build_side_clock(g, &side_in, &mut b, table, rp, &mut missing),
                        2 => build_side_agenda(g, &mut b, table, rp, &mut missing, &mut fades),
                        _ => build_side_weather(g, &side_in, &mut b, table, rp, &mut missing, &mut fades),
                    }
                    let unsup = std::mem::take(&mut b.unsupported);
                    self.store(idx, fps[idx], b.into_items(), unsup, missing, fades);
                }
            }
            self.geom = cache;
        }

        if dirt[6] {
            let mut b = Builder::new(vw, vh).with_seq_base(self.base(6)); let mut missing = Vec::new();
            build_launcher(&mut b, table, &mut missing, lane, &app, phase, rp);
            // F3: the same two chrome runs `build_dashboard` adds (sun times, stale pill).
            let now_ms = { let [y, m0, d, hh, mi, ss] = seam.pin; z.utc_from_local(y, m0 + 1, d, hh, mi, ss) };
            super::chrome::build_runs(&mut b, table, &mut missing, lane, vw, &app, rp, wx, data.settings.clock24, z, now_ms, &data.events.raw, data.settings.stale_cal_hours);
            let unsup = std::mem::take(&mut b.unsupported);
            self.store(6, fps[6], b.into_items(), unsup, missing, Vec::new());
        }
        if dirt[7] {
            let mut missing = Vec::new(); let first = data.messages.compliment_texts.first().cloned().unwrap_or_default();
            // FX1-A: the same flex-row box the whole-page build uses (sun + `#stale` flanks).
            let now_ms = { let [y, m0, d, hh, mi, ss] = seam.pin; z.utc_from_local(y, m0 + 1, d, hh, mi, ss) };
            let fl = super::msgbox::flanks_for(lane, vw, &tier, table, &app, rp, wx, data.settings.clock24, z, now_ms, &data.events.raw, data.settings.stale_cal_hours);
            // FX68: `#familyboardfooter` (`family-board-footer.js:23-38`) — the mode it resolves
            // also moves `#comptext`, so the plan is taken before the message run is fitted.
            let fam = super::famfooter::plan(lane, vw, vh, &tier, fl.0, fl.1, &data.family_board.raw);
            let mut items = super::msgtext::build_in(lane, fam.comptext(lane), vw, fl, &app, &tier, table, &mut missing, &first, &mt, rp);
            let ctx = super::famfooter::Ctx { app: &app, sans: crate::render::fontpresets::preset_stacks(&data.settings.font_preset).0, table, family: &data.family_board.raw, vw, vh, seq: self.base(7) };
            items.extend(super::famfooter::paint(&fam, lane, &ctx, rp));
            self.store(7, fps[7], items, Vec::new(), missing, Vec::new());
        }
        if dirt[8] {
            // T5: the dock's own item run (section box, head, title/count, ticker + copies, toggle).
            let mut b = Builder::new(vw, vh).with_seq_base(self.base(8));
            if let (Some(f), Some(d)) = (fr, dock_doc.as_ref()) {
                let text = super::listsdock_ticker::text(d);
                let g = super::listsdock::geom(vw, vh, f.row_h, d, &text, rp);
                // F25-5: the dock paints the ACTIVE THEME's tokens (the table's resolved slug).
                super::listsdock::build_dock(&mut b, &g, &app, d, &text, &crate::visual::theme_ink::Ink::from_table(table).dock(), rp);
            }
            let unsup = std::mem::take(&mut b.unsupported);
            self.store(8, fps[8], b.into_items(), unsup, Vec::new(), Vec::new());
        }

        // --- splice (the whole-page build's exact order) + report + damage -------------------
        let mut items: Vec<Arc<Item>> = Vec::new();
        for s in &self.secs { items.extend(s.items.iter().cloned()); }
        // Report merge order = the whole-page build's: sidebar sections, launcher, lane text, then the calendar's (last).
        let mut unsupported: Vec<&'static str> = Vec::new();
        let mut missing: Vec<String> = Vec::new();
        for i in [1, 2, 3, 4, 5, 6, 7, 8, 0] {
            for x in &self.secs[i].unsupported { if !unsupported.contains(x) { unsupported.push(*x); } }
            for m in &self.secs[i].missing { if !missing.contains(m) { missing.push(m.clone()); } }
        }
        let scene = Scene { bg_raw: self.bg_raw.clone(), bg: self.bg, items, fades: self.secs.iter().flat_map(|s| s.fades.iter().cloned()).collect() };
        let boxes = scene.items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
        let runs = scene.items.iter().filter(|i| matches!(i.kind, Kind::Text(_))).count();
        let mut dirty: Vec<(&'static str, [f32; 4])> = Vec::new();
        if !full {
            for (i, s) in self.secs.iter().enumerate() {
                if !dirt[i] { continue; }
                let o = old_rect[i];
                let n = s.rect;
                let u = if n[2] <= n[0] || n[3] <= n[1] { o } else if o[2] <= o[0] || o[3] <= o[1] { n } else { [o[0].min(n[0]), o[1].min(n[1]), o[2].max(n[2]), o[3].max(n[3])] };
                if u[2] > u[0] && u[3] > u[1] { dirty.push((s.name, u)); }
            }
        }
        let fit = self.geom.as_ref().map(|c| c.1.fit.clone()).unwrap_or_else(|| crate::layout::fit_dock::FitState::blank(&tier));
        (DashBuild { scene, unsupported, fit, missing_style: missing, boxes, runs }, dirty)
    }

    /// F23-2 (`sections_dock`): the geometry pass's resolved fit, and the pass itself.
    pub(super) fn fit(&self) -> Option<&crate::layout::fit_dock::FitState> { self.geom.as_ref().map(|c| &c.1.fit) }
    pub(super) fn geom_mut(&mut self) -> Option<&mut SideGeom> { self.geom.as_mut().map(|c| &mut c.1) }

    /// FX31/FX31d: the ONE sidebar geometry pass, memoised on `geo_fp`. F23-2 calls it BEFORE the
    /// grid is laid out (the resolved classes pick the `#app` template) and the sidebar paint
    /// sections then read it; both reach the same memo, so a pass is never measured twice.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn geo_pass(&mut self, profile: &str, vw: f64, side_vh: f64, z: &Zone, today: i64, side_in: &SideIn, wx_tree: Value, ct: &ClockType, geom: &GeomType, dock_sig: &str, side_fp: u64, agenda_fp: u64, app: &str, rp: &mut Replay) {
        // FX31d: ONE measurement of the weather boxes (FX31c made 3-5) serves the projection,
        // the box model and the paints; the key carries no weather input (see `geowx`).
        let wx_boxes = super::geowx::wx_boxes(vw, side_vh, side_in, &wx_tree, rp);
        let wx_fp = super::geowx::wx_key(&wx_boxes);
        let geo_fp = super::geowx::geo_key(profile, vw, side_vh, side_fp, agenda_fp, ct, geom, dock_sig, side_in);
        let mut cache = self.geom.take().filter(|c| c.0 == geo_fp);
        if cache.is_none() {
            super::geowx::note_run();
            let ab = sidebar_above(vw, side_vh, z, today, side_in, app, rp);
            cache = Some((geo_fp, SideGeom::new(ab, wx_boxes, wx_fp, wx_tree, side_in)));
        } else {
            // A HIT proves the ABOVE boxes hold; FX31d re-places the weather half only on a moved
            // projection (FX26g: move the ONE render in, never a second `weathered()`).
            let g = &mut cache.as_mut().expect("geometry cache").1;
            if g.wx_fp != wx_fp { super::geowx::note_wx_run(); g.set_weather(wx_boxes, wx_fp, side_in); }
            g.now_strip = wx_tree;
        }
        self.geom = cache;
    }

    /// Record a rebuilt run: new fingerprint, items, their painted bounds, report parts, fades.
    fn store(&mut self, idx: usize, fp: u64, items: Vec<Arc<Item>>, unsupported: Vec<&'static str>, missing: Vec<String>, fades: Vec<Arc<Item>>) {
        let mut rect = [f32::MAX, f32::MAX, f32::MIN, f32::MIN]; super::secwatch::note(idx, items.len());
        for it in &items { let r = &it.bbox; rect[0] = rect[0].min(r[0]); rect[1] = rect[1].min(r[1]); rect[2] = rect[2].max(r[2]); rect[3] = rect[3].max(r[3]); }
        let rect = if rect[2] <= rect[0] || rect[3] <= rect[1] { [0.0; 4] } else { rect };
        let s = &mut self.secs[idx];
        s.fp = fp;
        s.items = items;
        s.rect = rect;
        s.unsupported = unsupported;
        s.missing = missing;
        s.fades = fades;
    }
}