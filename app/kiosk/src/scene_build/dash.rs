//! S3b — `build_dashboard`: the whole main dashboard from typed data, one display list.
//!
//! Covers the S3a calendar surface (unchanged, called through) plus everything else the captured
//! `dash_<WxH>` scenes paint: the sidebar column (clock, agenda list, now-weather with its
//! tokens and UV/AQI pills, the 14-day strip), the compliment lane's launcher button and the
//! page/app chrome. Icons (weather SVGs, the sunrise block) are T5 and are not painted.
//!
//! Two inputs are seams, not derivations:
//! * `CalChrome` — the app grid's calendar column and scroll port (the C7 shell owns them).
//! * `DashScene` — the pinned clock day and the V3-shaped chip-event list the S3a calendar builder
//!   still consumes. `DashboardData` supplies the typed sections (weather, AQI) from S1.
use serde_json::Value;

use crate::data::caltype::CalType;
use crate::data::decortype::DecorType;
use crate::data::geomtype::GeomType;
use crate::data::typography::{ClockType, MsgType, WxType};
use crate::data::model::{Aqi, Weather};
use crate::data::DashboardData;
use crate::scene_build::icons::Style as IconStyle;
use crate::render::Replay;
use crate::render::Scene;
use crate::time::tz::Zone;
use crate::visual::feed::pin_today;
use crate::visual::styles::StyleTable;

use super::calendar::build_calendar_trimmed;
use super::chrome::build_launcher;
use super::keys::CalChrome;
use super::sidebar::SideIn;
use super::Builder;

/// The clock's rendered text. The test pins it to the payload's time; the kiosk passes the live
/// wall clock — the builder never reads the system clock itself.
#[derive(Clone, Debug, Default)]
pub struct Clock {
    pub date: String,
    pub time: String,
    /// the `sup.ss` run — empty unless seconds are shown (the kiosk fills it live)
    pub ss: String,
    /// the `span.ap` run (`AM`/`PM`) — empty in 24 h (the kiosk fills it live)
    pub ap: String,
}

/// The V3-shaped scene seam: pinned time + chip events (what `build_calendar` consumes until the
/// typed event model lands) and the raw payload they came from.
#[derive(Clone, Debug, Default)]
pub struct DashScene {
    /// `[year, month(0-based), day, hh, mm, ss]` in the dashboard's zone.
    pub pin: [i64; 6],
    pub payload: Value,
}

impl DashScene {
    /// Adapter from the V3 payload fixture (`fixtures/visual/payload/dash.json`).
    pub fn from_payload(v: &Value) -> DashScene {
        let p = v.get("pin").and_then(Value::as_array).cloned().unwrap_or_default();
        let g = |i: usize, d: i64| p.get(i).and_then(Value::as_i64).unwrap_or(d);
        DashScene { pin: [g(0, 1970), g(1, 0), g(2, 1), g(3, 0), g(4, 0), g(5, 0)], payload: v.clone() }
    }

    /// `YYYY-MM-DD` of the pinned day (the weather tree's `pinnedNowKey`).
    pub fn pinned_day(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.pin[0], self.pin[1] + 1, self.pin[2])
    }

    /// The clock text for the pinned time. `clock24` picks the kiosk's `CONFIG.clock24`.
    pub fn clock(&self, clock24: bool) -> Clock {
        const DOW: [&str; 7] = ["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"];
        const MON: [&str; 12] = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
        let [y, m0, d, hh, mm, _] = self.pin;
        let date = format!("{}, {} {}, {}", DOW[weekday(y, m0 + 1, d)], MON[(m0 as usize).min(11)], d, y);
        let time = if clock24 {
            format!("{hh:02}:{mm:02}")
        } else {
            let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };
            format!("{}:{mm:02} {}", h12, if hh < 12 { "AM" } else { "PM" })
        };
        Clock { date, time, ss: String::new(), ap: String::new() }
    }
}

/// Sakamoto's day-of-week: 0 = Sunday.
fn weekday(y: i64, m: i64, d: i64) -> usize {
    const T: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d).rem_euclid(7);
    w as usize
}

/// The dashboard build: the display list plus the honest feature/coverage report.
pub struct DashBuild {
    pub scene: Scene,
    pub unsupported: Vec<&'static str>,
    /// F23-2: the dock/stack state this build laid out under (`dashboardFitState`, or the lite
    /// blank state) — the classes the `#app` grid template was chosen from.
    pub fit: crate::layout::fit_dock::FitState,
    /// Owner keys the S2 table has no entry for (empty for a full build).
    pub missing_style: Vec<String>,
    pub boxes: usize,
    pub runs: usize,
}

/// Build the whole main dashboard. `data` is S1's typed dashboard load; `seam` carries the pinned
/// time and the chip events; `chrome` is the measured app-shell seam.
#[allow(clippy::too_many_arguments)]
pub fn build_dashboard(data: &DashboardData, seam: &DashScene, viewport: (f64, f64), profile: &str, clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay) -> DashBuild {
    build_dashboard_docked(data, seam, viewport, profile, clock, z, chrome, table, rp, None)
}

/// T5: the whole dashboard with the optional Lists dock. `dock` is the raw `/api/todo/dock`
/// summary (`data::model::TodoDock::raw`); `None` — the shipped default (`todo.dashboardDock`
/// is `false`, `lists-dock.js:5`) — builds the byte-identical scene `build_dashboard` always did.
/// A summary with no open items paints nothing either (`dashboardListsDockHasOpenItems`,
/// `lists-dock.js:41-46`: the dock is `hidden` until a selected list has an open item).
#[allow(clippy::too_many_arguments)]
pub fn build_dashboard_docked(data: &DashboardData, seam: &DashScene, viewport: (f64, f64), profile: &str, clock: &Clock, z: &Zone, chrome: &CalChrome, table: &StyleTable, rp: &mut Replay, dock: Option<&Value>) -> DashBuild {
    let (vw, vh) = viewport;
    // The dock is a real grid row (`lists-dock.css:7-13`): the calendar column loses one row plus
    // a grid gap, the sidebar column loses the same. Everything below reads the trimmed chrome /
    // height, so no other builder needs to know the dock exists.
    let fr = dock.filter(|d| super::listsdock::has_open_items(d)).map(|d| super::listsdock::frame(vh, super::listsdock::row_h_at(d, vw, vh)));
    let chrome_trim = |r: super::Rect| -> super::Rect { [r[0], r[1], r[2], (r[3] - fr.map(|f| f.cal_trim).unwrap_or(0.0)).max(1.0)] };
    let chrome = &CalChrome {
        wrap: chrome_trim(chrome.wrap),
        port: chrome_trim(chrome.port),
        head_h: chrome.head_h,
        snapback: chrome.snapback,
        row0_top: chrome.row0_top,
    };
    let side_vh = fr.map(|f| f.side_vh).unwrap_or(vh);
    let payload = &seam.payload;
    // F3b-4c: one GeomType per pass (settings-runtime.js:277) feeds the row-height and sidebar-width clamps.
    let geom = GeomType::from_settings(&data.settings);
    let today = pin_today(z, payload["pin"].as_array().map(|v| v.as_slice()).unwrap_or(&[]));
    let events: Vec<Value> = payload["events"].as_array().cloned().unwrap_or_default();
    let empty = Value::Null;
    let wx = if data.weather.raw.is_null() { payload.get("wx").unwrap_or(&empty) } else { &data.weather.raw };
    let aqi = if data.aqi.raw.is_null() { payload.get("aqi").unwrap_or(&empty) } else { &data.aqi.raw };
    let day = seam.pinned_day();
    let root = crate::tier::root_class(profile);
    let app = format!("{root}>body[0]>div#app[4]");
    let inp = SideIn { pinned_day: &day, events: &events, wx, aqi, clock, ct: ClockType::from_settings(&data.settings), wt: WxType::from_settings(&data.settings), cal: CalType::from_settings(&data.settings), geom, icon_style: IconStyle::parse(data.settings.weather_icon_style()), show_uv: data.settings.show_uv, show_aqi: data.settings.show_aqi, profile };

    // F23-2: the dock/stack classes are resolved BEFORE the calendar. `#app.fit-stack` replaces
    // the grid template (`responsive.css:214-218`), so `#calwrap` becomes the full-width row under
    // the clock strip — the calendar column cannot be laid out before the classes are known. The
    // pass is the same one `build_sidebar` would run; the paint below reuses it.
    let side = super::sidebar::sidebar_geom(vw, side_vh, z, today, &inp, super::sections_wx::weathered(&inp), &app, rp);
    let chrome = if side.fit.stack {
        crate::kiosk::grid::stack_chrome(table, rp, vw, vh, crate::layout::app_grid::lane_token(&side.ab.sz.fit, vh), side.ab.clock_strip_ch, &side.ab.sz.fit)
    } else {
        chrome.clone()
    };
    let chrome = &chrome;
    // F3g: the `seasonalDecor` setting (one DecorType per pass), resolved with the rest.
    let cal = build_calendar_trimmed(payload, viewport, profile, z, chrome, table, rp, data.settings.calendar_weeks(), data.settings.first_day_of_week, data.settings.show_iso_week_numbers, &CalType::from_settings(&data.settings), &geom, &DecorType::from_settings(&data.settings), 0, fr.map(|f| f.cal_trim).unwrap_or(0.0), &mut super::calcell::CellCache::new(), &mut crate::layout::calendar::cal_wrap_cache::WrapCache::new());

    let mut b = Builder::new(vw, vh);
    let mut missing: Vec<String> = Vec::new();
    let mut side_fades: Vec<std::sync::Arc<crate::render::scene::Item>> = Vec::new();
    super::sidebar::build_sidebar_geom(&side, &inp, &mut b, table, rp, &mut missing, &mut side_fades);

    // The compliment lane sits under the calendar column (the lane box itself is the calendar
    // builder's app-shell seam); the launcher button lives in it.
    let lane = [chrome.wrap[0], chrome.wrap[1] + chrome.wrap[3] + 3.0, chrome.wrap[2], (vh - (chrome.wrap[1] + chrome.wrap[3] + 3.0) - fr.map(|f| f.cal_trim).unwrap_or(0.0)).max(0.0)];
    // The moon's phase is `moonPhaseAt(Date.now())` (`weather-moon.js:4-6`): the SCENE's instant —
    // the pinned wall time through the dashboard zone — never the host clock. A capture painted
    // whatever `Date.now()` was at capture time, which is why its disc stays a named mask.
    let phase = {
        let [y, m0, d, hh, mi, ss] = seam.pin;
        super::moon::phase_at(z.utc_from_local(y, m0 + 1, d, hh, mi, ss) as f64)
    };
    build_launcher(&mut b, table, &mut missing, lane, &app, phase, rp);
    // F3: `#sun > .suntimes` (`weather-now.js:91-105`) + the `#stale` "Check soon" pill
    // (`data-refresh.js:66-74`, `display-health.js:100-105`) — one shared run pair, so the
    // incremental section refresh paints the same items. `now` is the SCENE's instant.
    let now_ms = {
        let [y, m0, d, hh, mi, ss] = seam.pin;
        z.utc_from_local(y, m0 + 1, d, hh, mi, ss)
    };
    super::chrome::build_runs(&mut b, table, &mut missing, lane, vw, &app, rp, wx, data.settings.clock24, z, now_ms, &data.events.raw, data.settings.stale_cal_hours);
    // The compliment lane's `#comptext` run: `showInitialCompliment` paints one message at boot
    // (app/ui/js/messages-rotation.js:7-17); the run loop rotates the rest.
    let tier = crate::visual::feed_calendar::sb_fit(vw, vh);
    let first = data.messages.compliment_texts.first().cloned().unwrap_or_default();
    // FX1-A: `#comptext`'s box is the flex row's — after `#sun`'s full width, before `#stale`.
    let fl = super::msgbox::flanks_for(lane, vw, &tier, table, &app, rp, wx, data.settings.clock24, z, now_ms, &data.events.raw, data.settings.stale_cal_hours);
    // FX68: `#familyboardfooter` (`family-board-footer.js:23-38`) — the mode it resolves also moves
    // `#comptext`, so the plan is taken before the message run is fitted.
    let fam = super::famfooter::plan(lane, vw, vh, &tier, fl.0, fl.1, &data.family_board.raw);
    let lane_text = super::msgtext::build_in(lane, fam.comptext(lane), vw, fl, &app, &tier, table, &mut missing, &first, &MsgType::from_settings(&data.settings), rp);
    let footer = super::famfooter::paint(&fam, lane, &famctx(data, &app, table, vw, vh), rp);
    // T5: the Lists dock paints LAST — it is the app grid's third row, below every other region.
    if let (Some(_), Some(dock)) = (fr, dock.filter(|d| super::listsdock::has_open_items(d))) {
        let text = super::listsdock_ticker::text(dock);
        let row_h = super::listsdock::row_h_at(dock, vw, vh);
        let g = super::listsdock::geom(vw, vh, row_h, dock, &text, rp);
        // F25-5: the dock paints the ACTIVE THEME's tokens (the table's resolved slug).
        let ink = crate::visual::theme_ink::Ink::from_table(table).dock();
        super::listsdock::build_dock(&mut b, &g, &app, dock, &text, &ink, rp);
    }

    let unsupported = {
        let mut u = cal.unsupported.clone();
        for x in &b.unsupported {
            if !u.contains(x) {
                u.push(*x);
            }
        }
        u
    };
    let mut scene = cal.scene;
    scene.items.extend(b.into_items());
    scene.items.extend(lane_text);
    scene.items.extend(footer); // FX68: `#familyboardfooter` paints after `#comptext` (`index.html:52-53`)
    scene.fades.extend(side_fades); // B-2 compositor fades (see scene_build::fades)
    // F7-demo: the `#demobadge` pill + the `#calwrap` demo ring, appended LAST (z 1200). `demo`
    // false is a no-op, so the default dashboard frame stays byte-identical.
    if data.demo {
        super::demo_badge::mount(&mut scene, true, vw, &format!("{root}>body[0]"), rp);
    }
    let boxes = scene.items.iter().filter(|i| matches!(i.kind, crate::render::scene::Kind::Box(_))).count();
    let runs = scene.items.iter().filter(|i| matches!(i.kind, crate::render::scene::Kind::Text(_))).count();
    for m in &cal.missing_style {
        if !missing.contains(m) {
            missing.push(m.clone());
        }
    }
    DashBuild { scene, unsupported, fit: side.fit.clone(), missing_style: missing, boxes, runs }
}

/// FX68: the family-footer paint's inputs. `--sans` is the global `fontPreset`'s sans slot
/// (`settings-runtime.js:26`, which is the stack the V3 capture computed for
/// `#familyboardfooter{font-family:var(--sans)}`), not the message area's font.
fn famctx<'a>(data: &'a DashboardData, app: &'a str, table: &'a StyleTable, vw: f64, vh: f64) -> super::famfooter::Ctx<'a> {
    super::famfooter::Ctx { app, sans: crate::render::fontpresets::preset_stacks(&data.settings.font_preset).0, table, family: &data.family_board.raw, vw, vh, seq: 0 }
}

/// Typed sections from the same JSON the layouts read — S1's adapter for a payload fixture.
pub fn data_from_payload(v: &Value) -> DashboardData {
    DashboardData {
        weather: Weather::from_value(v.get("wx").unwrap_or(&Value::Null)),
        aqi: Aqi::from_value(v.get("aqi").unwrap_or(&Value::Null)),
        demo: v.get("demo").and_then(Value::as_bool).unwrap_or(false),
        ..Default::default()
    }
}
