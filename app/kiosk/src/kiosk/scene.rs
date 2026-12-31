//! S5b — the LIVE scene source: `build_dashboard` over the S1 `DashboardData`, once per data
//! arrival (and once at startup with an empty payload), plus the `--scene` fallback.
//!
//! The `DashScene` seam is now built from live data instead of a captured payload: `pin` is the
//! wall clock in the dashboard's zone (settings `timezone`, else the device zone), `events` is
//! the typed `events.cache.json` list re-expressed in the V3 chip-row shape the S3a calendar and
//! the agenda consume (`d`/`h`/`mi`/`dur`/`allDay`), and the weather/AQI sections come straight
//! from the S1 model. Nothing here reads a fixture.
//!
//! The app shell is still a seam (C7 owns it): `#calwrap`/`#calhead`/`#calscroll` rects are
//! derived from the sidebar width and the calendar header measured through the same layout
//! modules the capture proved, and the compliment lane height is a MEASURED per-tier constant.
use std::path::{Path, PathBuf};
use std::time::Instant;

use serde_json::{Value, json};

use crate::data::geomtype::GeomType;
use crate::data::DashboardData;
use crate::layout::calendar::cal_dates;
use crate::render::{Replay, Scene, load_faces};
use crate::scene_build::keys::CalChrome;
use crate::scene_build::sections::DashboardBuilder;
use crate::scene_build::{Clock, DashScene};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;
use crate::visual::{ThemeFixtures, ThemedStyles};

use super::host::{Refresh, SceneSource, fonts_dir};
use super::msglane;
use super::regions;
use super::summary::Summary;

/// The five 1.5.26 fit tiers with one representative viewport each (`preflight-fit.js:3-12`).
/// `base`/`compact`/`dense`/`min` are the viewports the committed style tables and WebKit
/// sidebar captures already use; `xl` has neither, so it borrows the nearest committed table.
/// A screen picks the NEAREST entry by |dw|+|dh| (first wins a tie) — `nearest_viewport`.
pub const VIEWPORTS: [(&str, u32, u32); 5] =
    [("xl", 2560, 1440), ("base", 1920, 1080), ("compact", 1024, 600), ("dense", 1000, 540), ("min", 800, 480)];

/// `fixtures/visual` (or `$DASHGO_KIOSK_FIXTURES`).
pub fn fixtures_dir() -> PathBuf {
    std::env::var("DASHGO_KIOSK_FIXTURES").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("fixtures/visual"))
}

fn vp_dist(t: (u32, u32), vp: (u32, u32)) -> i64 {
    (t.0 as i64 - vp.0 as i64).abs() + (t.1 as i64 - vp.1 as i64).abs()
}

/// The nearest tier viewport for a screen: `(tier, viewport)`. The tier label is the entry's own
/// (a consistency pin in the lib unit); the LADDER stays `layout::tier::fit_tier`, which is what
/// sizes the column (`sb_sizes`) and the lane.
pub fn nearest_viewport(vp: (u32, u32)) -> (&'static str, (u32, u32)) {
    let (t, w, h) = *VIEWPORTS.iter().min_by_key(|(_, w, h)| vp_dist((*w, *h), vp)).expect("VIEWPORTS is non-empty");
    (t, (w, h))
}

/// Nearest style table for a screen size: `(path, table viewport)`, over the entries whose table
/// is COMMITTED (only the Balanced `styles_1920x1080.json` / `styles_1024x600.json` ship), so a
/// 2560×1440 kiosk still paints from the nearest real table instead of falling to no scene at all.
/// The LITE 1920 table is a test fixture only (`styles_1920x1080_lite.json`) and is never picked.
pub fn nearest_styles(fixtures: &Path, vp: (u32, u32)) -> Option<(PathBuf, (u32, u32))> {
    let mut cands: Vec<((u32, u32), PathBuf)> = VIEWPORTS
        .iter()
        .map(|(_, w, h)| ((*w, *h), fixtures.join(format!("styles_{}x{}.json", w, h))))
        .filter(|(_, p)| p.exists())
        .collect();
    cands.sort_by_key(|(t, _)| vp_dist(*t, vp));
    cands.into_iter().next().map(|(t, p)| (p, t))
}

// F23-2: the `#app` grid (lane height, the plain/stacked calendar column, the measured `#calhead`)
// moved to `kiosk::grid` — `scene.rs` sat at its 400-line cap. Re-exported so every existing
// caller keeps the same path.
pub use super::grid::chrome_for;
pub use crate::layout::app_grid::{lane_h, LANE_BOX_OFFSET};

/// T5-dock: the dock document the painter takes — the annotated summary while
/// `todo.dashboardDock` is on (the shipped default is false, `lists-dock.js:5`), else `None`.
/// One helper so the whole-page build and the sectioned refresh mount the SAME row.
fn dock_doc(data: &DashboardData) -> Option<Value> {
    let on = data.settings.raw.get("todo").and_then(|t| t.get("dashboardDock")).and_then(Value::as_bool) == Some(true);
    on.then(|| data.dock_ui.apply(&data.todo_dock.raw))
}

/// The dashboard zone: the settings' `timezone` when it loads, else the device zone.
fn zone_for(data: &DashboardData, fallback: &Zone) -> Zone {
    match data.settings.raw.get("timezone").and_then(Value::as_str) {
        Some(name) if !name.is_empty() => Zone::try_load_named(name).unwrap_or_else(|| fallback.clone()),
        _ => fallback.clone(),
    }
}

/// Whole days between two epoch-ms instants' LOCAL dates, counted on civil dates (DST-safe).
fn day_offset(z: &Zone, today_ms: i64, at_ms: i64) -> i64 {
    cal_dates::day_diff(z, today_ms, at_ms)
}

/// The typed event cache re-expressed as the V3 chip rows (`d`/`h`/`mi`/`dur`/`allDay`), plus the
/// synthetic yearly birthdays (`data-sources.js:9-28`) when `showBirthdaysOnCalendar` is on.
///
/// The browser's list is `ics events ++ birthdayEvents(...)` then `all.sort((a,b)=>a.start-b.start)`
/// (`data-refresh.js:74-85`); this mirrors that: birthdays are expanded over the SAME window
/// (`startOfWeek(today)-weeksAbove*7` .. `startOfWeek(today)+(weeksBelow+1)*7`, `:6-9`) into local
/// midnights, tagged with `BIRTHDAY_CAL.color` (`#d9c074`, `data-sources.js:10`), and the whole
/// list is stably sorted by start.
pub fn chip_events(data: &DashboardData, z: &Zone, epoch_ms: i64) -> Vec<Value> {
    let today = z.start_of_day_ms(epoch_ms);
    let mut rows: Vec<(i64, Value)> = data.events.events.iter().map(|e| {
        let l = z.local(e.start_ms);
        let mut o = json!({ "d": day_offset(z, today, e.start_ms), "title": e.title, "owner": e.app_owner, "uid": e.uid });
        // 1.5.26 keeps the colour ON the event (`ev.cal.color`) and paints the chip/span bar's
        // `borderLeftColor` from it (`calendar-grid-rows.js:62,108`); the payload row must carry it.
        if !e.cal_color.is_empty() { o["color"] = json!(e.cal_color); }
        if e.all_day {
            o["allDay"] = json!(true);
        } else {
            o["h"] = json!(l.hour);
            o["mi"] = json!(l.min);
        }
        // `dur` for EVERY event with an end, all-day included: `visual::feed::cal_events` rebuilds
        // `end_ms` from `dur`, and `cal_spans::span_range` needs the end of an all-day event. An
        // all-day row without it lands on the `end_ms == None` arm (one day), so a multi-day
        // all-day event ("Lake cabin weekend", Dec 18-21) drew only its first cell.
        if let Some(end) = e.end_ms.filter(|end| *end > e.start_ms) {
            o["dur"] = json!(((end - e.start_ms) / 60_000).max(1));
        }
        (e.start_ms, o)
    }).collect();
    if data.settings.show_birthdays_on_calendar && !data.birthdays.is_empty() {
        let (wa, wb) = data.settings.calendar_weeks();
        let sow = cal_dates::start_of_week(z, today, (data.settings.first_day_of_week % 7) as i64);
        let (ws, we) = (cal_dates::add_days(z, sow, -wa * 7), cal_dates::add_days(z, sow, (wb + 1) * 7));
        for (start, title) in crate::data::birthdays::birthday_events(z, &data.birthdays, ws, we) {
            rows.push((start, json!({
                "d": day_offset(z, today, start), "title": title, "allDay": true,
                "owner": "", "uid": "", "color": crate::data::birthdays::BIRTHDAY_COLOR,
            })));
        }
    }
    rows.sort_by_key(|(start, _)| *start); // stable: equal starts keep the browser's cache order
    rows.into_iter().map(|(_, o)| o).collect()
}


/// The scene seam for `data` at wall-clock `epoch_ms` (zone-local pin + chip events).
pub fn seam_from(data: &DashboardData, z: &Zone, epoch_ms: i64) -> DashScene {
    let t = z.local(epoch_ms);
    let pin = [t.year, t.month as i64 - 1, t.day as i64, t.hour as i64, t.min as i64, t.sec as i64];
    let payload = json!({
        "pin": pin,
        "events": chip_events(data, z, epoch_ms),
        "wx": data.weather.raw,
        "aqi": data.aqi.raw,
    });
    DashScene { pin, payload }
}

/// A live scene source: the S2 style table for the screen, the app-shell seam, the device zone
/// and one reusable T2 measurement cache.
pub struct LiveScene {
    /// F3a2: the style table is the ACTIVE theme's — `fixtures/visual/styles_*.json` colour slots
    /// substituted through `fixtures/themes/slots_*.json` for `DashboardData::theme` (read from
    /// config/config.local.js each refresh). Re-substituted ONLY on a theme change; the themed
    /// palette carries the CSS vars table-external paints need (`.weeknum`, `#snapback`).
    themed: ThemedStyles,
    vp: (f64, f64),
    profile: String,
    zone: Zone,
    chrome: CalChrome,
    /// F3b-4d: the `sidebarWidth` preference the `chrome` was last derived from — the live chrome
    /// is re-derived when the settings move it (the app grid's `1fr` calendar column).
    geom_sw: f64,
    rp: Replay,
    /// report: the last build's size and honest coverage counts
    pub info: String,
    pub last_items: usize,
    pub last_missing_keys: Vec<String>,
    pub last_unsupported: Vec<&'static str>,
    /// F3a2: set when `ThemedStyles::ensure` failed (the previous theme keeps painting).
    pub last_theme_error: Option<String>,
    /// G2: the sectioned builder behind `refresh` — the eight section runs + fingerprints.
    sec: DashboardBuilder,
}

impl LiveScene {
    pub fn load(vp: (u32, u32), fixtures: &Path) -> Result<LiveScene, String> {
        let (path, tvp) = nearest_styles(fixtures, vp).ok_or_else(|| {
            format!("no styles_<W>x<H>.json under {} (set DASHGO_KIOSK_FIXTURES)", fixtures.display())
        })?;
        // F3a2: the themes fixtures live next to the style fixtures (fixtures/themes).
        let themes = fixtures.parent().unwrap_or(fixtures).join("themes");
        let fx = ThemeFixtures::load(&themes.join("basic_palette.json"))?;
        let styles_text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let slots_path = themes.join(format!("slots_{}x{}.json", tvp.0, tvp.1));
        let slots_text = std::fs::read_to_string(&slots_path).map_err(|e| format!("{}: {e}", slots_path.display()))?;
        let themed = ThemedStyles::new(styles_text, slots_text, fx)?;
        let profile = themed.table.profile.clone();
        let mut rp = Replay::new(load_faces(&fonts_dir()));
        let (vw, vh) = (vp.0 as f64, vp.1 as f64);
        // No data at load time: the shipped 380, re-resolved by `apply_geom` on the first build.
        let geom = GeomType::default();
        let chrome = chrome_for(&themed.table, &mut rp, vw, vh, &geom);
        let info = format!("{}x{} table from {}x{} ({})", vp.0, vp.1, tvp.0, tvp.1, path.display());
        Ok(LiveScene {
            profile,
            themed,
            vp: (vw, vh),
            zone: Zone::load_default(),
            chrome,
            geom_sw: geom.sidebar_width_px,
            rp,
            info,
            last_items: 0,
            last_missing_keys: Vec::new(),
            last_unsupported: Vec::new(),
            last_theme_error: None,
            sec: DashboardBuilder::new(),
        })
    }

    /// The theme currently painted (F3a2; "basic" until a config.local.js names another).
    pub fn theme(&self) -> &str { &self.themed.theme }

    /// Re-resolve the style theme against `data.theme`; on a change: swap the table, redo the
    /// chrome seam (header height reads the table), and force every section to rebuild (their
    /// colours all moved). A failed substitution keeps the previous theme painting.
    fn apply_theme(&mut self, data: &DashboardData) {
        match self.themed.ensure(&data.theme) {
            Ok(true) => {
                self.last_theme_error = None;
                let geom = GeomType::from_settings(&data.settings);
                self.geom_sw = geom.sidebar_width_px;
                self.chrome = chrome_for(&self.themed.table, &mut self.rp, self.vp.0, self.vp.1, &geom);
                self.sec.invalidate();
            }
            Ok(false) => self.last_theme_error = None,
            Err(e) => self.last_theme_error = Some(e.join("; ")),
        }
    }

    /// F3b-4d: re-derive the app-shell chrome when the settings' `sidebarWidth` moved. 1.5.26
    /// resolves the preference live (`settings-runtime.js:277` → `--sidebarwidth`), and the app
    /// grid's calendar column is the `1fr` beside it, so the calendar must LOSE the width the
    /// sidebar gains — every page/calendar/chrome/lane box then follows through `chrome.wrap`,
    /// which is already in those four fingerprints (no fingerprint change needed).
    fn apply_geom(&mut self, data: &DashboardData) {
        let geom = GeomType::from_settings(&data.settings);
        if geom.sidebar_width_px == self.geom_sw {
            return;
        }
        self.geom_sw = geom.sidebar_width_px;
        self.chrome = chrome_for(&self.themed.table, &mut self.rp, self.vp.0, self.vp.1, &geom);
    }
}

impl SceneSource for LiveScene {
    fn build(&mut self, data: &DashboardData, epoch_ms: i64) -> (Scene, f64) {
        let t0 = Instant::now();
        crate::data::clockfmt::use_clock24(data.settings.clock24);
        self.apply_theme(data);
        self.apply_geom(data);
        let z = zone_for(data, &self.zone);
        let seam = seam_from(data, &z, epoch_ms);
        let clock: Clock = seam.clock(data.settings.clock24);
        // T5-dock: the dock mount. The WHOLE-PAGE path must arm the dock too — the frame loop takes
        // this path after a dock tap (`full_paint`), so a build that skipped it would drop the row
        // (and the expanded row's reflow) until the next sectioned refresh. It goes through
        // `build_dashboard_docked` (the same entry the dock's capture gate drives), NOT the
        // sectioned builder: that one namespaces item hashes per section, which changes what the
        // following `refresh` sees and forced a full repaint mid-scroll.
        let out = crate::scene_build::build_dashboard_docked(data, &seam, self.vp, &self.profile, &clock, &z, &self.chrome, &self.themed.table, &mut self.rp, dock_doc(data).as_ref());
        self.last_items = out.scene.items.len();
        self.last_missing_keys = out.missing_style.clone();
        self.last_unsupported = out.unsupported.clone();
        let ms = t0.elapsed().as_secs_f64() * 1e3;
        (out.scene, ms)
    }

    /// G2: rebuild only the sections whose fingerprint moved (see `scene_build::sections`).
    /// The first refresh after a `build` rebuilds every section (fingerprints unset); from then
    /// on a weather-only arrival rebuilds just the `weather` run.
    fn refresh(&mut self, data: &DashboardData, epoch_ms: i64) -> Option<Refresh> {
        let t0 = Instant::now();
        crate::data::clockfmt::use_clock24(data.settings.clock24);
        self.apply_theme(data);
        self.apply_geom(data);
        let z = zone_for(data, &self.zone);
        let seam = seam_from(data, &z, epoch_ms);
        let clock: Clock = seam.clock(data.settings.clock24);
        self.sec.set_dock(dock_doc(data));
        let (out, dirty) = self.sec.refresh(data, &seam, self.vp, &self.profile, &clock, &z, &self.chrome, &self.themed.table, &mut self.rp);
        self.last_items = out.scene.items.len();
        self.last_missing_keys = out.missing_style.clone();
        self.last_unsupported = out.unsupported.clone();
        Some(Refresh { scene: out.scene, ms: t0.elapsed().as_secs_f64() * 1e3, dirty })
    }

    fn styles(&self) -> Option<&StyleTable> { Some(&self.themed.table) }
}

/// `--scene FILE`: a captured display list, painted unchanged (the S5a behaviour, an override).
pub struct StaticScene {
    scene: Scene,
    pub info: String,
}

impl StaticScene {
    pub fn load(path: &str) -> Result<StaticScene, String> {
        let raw: Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| format!("{path}: {e}"))?)
            .map_err(|e| format!("{path}: {e}"))?;
        Ok(StaticScene { scene: Scene::from_json(&raw), info: format!("static {path}") })
    }

    /// An empty dark frame (the last-resort fallback when nothing else loads).
    pub fn empty() -> StaticScene {
        StaticScene { scene: Scene::from_json(&json!({ "items": [] })), info: "empty frame".into() }
    }
}

impl SceneSource for StaticScene {
    fn build(&mut self, _data: &DashboardData, _epoch_ms: i64) -> (Scene, f64) {
        (self.scene.clone(), 0.0)
    }
}

/// `(hm, ss, ap)` for the clock at `epoch` — see `regions::clock_runs`. (F3d-b moved this and the
/// build helper out of `frame.rs`, which is at its line budget; the loop and the partial-refresh
/// path both call them.)
pub(crate) fn clock_text(zone: &Zone, epoch: i64, h24: bool, show_secs: bool) -> (String, String, String) {
    regions::clock_runs(zone, epoch, h24, show_secs)
}

/// One build + the interaction geometry re-derived from it (scroll offsets carried over).
pub(crate) struct Built {
    pub(crate) scene: Scene,
    pub(crate) regs: Vec<regions::Region>,
    pub(crate) clock: Option<regions::Clock>,
    /// the compliment lane's `#comptext` items (None until messages are loaded)
    pub(crate) lane: Option<msglane::Lane>,
    pub(crate) ms: f64,
}

pub(crate) fn build(src: &mut dyn SceneSource, data: &DashboardData, epoch: i64, prev: &[regions::Region], vp: (f64, f64), sum: &mut Summary) -> Built {
    let (scene, ms) = src.build(data, epoch);
    sum.builds.push(ms);
    let regs = regions::detect_scene(&scene, prev);
    let clock = regions::Clock::detect_scene(&scene);
    let tier = crate::visual::feed_calendar::sb_fit(vp.0, vp.1);
    let lane = msglane::Lane::detect_scene(&scene, &tier);
    Built { scene, regs, clock, lane, ms }
}

#[cfg(test)]
#[path = "scene_tier_tests.rs"]
mod scene_tier_tests;
