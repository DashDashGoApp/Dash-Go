//! F3g-wxpop — the WEATHER DAY POPUP surface (`#pop.weatherpop`): the panel that opens from a
//! forecast cell (`kiosk/actions.rs:14` -> `WeatherDayPopup { index }`, `weather-now.js:29-36`).
//!
//! The spec is `showWxDayPopup` (`weather-icons.js:311-355`) and the body it builds: the generic
//! popup chrome (`#scrim`, `#pop.weatherpop`, `#pophead`/`#poptitle`/`#popwhen`/`#popclose`,
//! `#popbody`) plus `wxhero` -> `wxsummarygrid` (five `wxMetricCard` rows) -> `wxdetailstack`
//! (the hourly block). The numbers are `dashboard/popups-alerts-maps.css:2-45,140-152,241-296`,
//! cited where they are used; the colours come from the table's resolved theme custom properties
//! (the `popup_event.rs` / `weeknum.rs` seam) with basic-palette literals as the fallback.
//!
//! NO committed WebKit capture of this popup exists — the S2 style table is captured with every
//! popup CLOSED, so it carries no `#scrim`/`#pop`/`.wxhero`/`.wxsummaryrow` owner rows. The gate
//! this module honestly carries is therefore STRUCTURE and TEXT (`tests/popup_weather.rs`): paint
//! order, owner paths, the painted strings, wrap behaviour, containment and the read-back
//! `#pop`/`#popclose` rects — never a pixel MAD.
//!
//! Pure BUILDER: it never opens anything. It returns the painted items plus the panel/close rects
//! READ BACK off them (the same `box_rect` shape `daypop.rs`/`surfaces.rs` use), so a future trigger
//! can hit-test without guessing geometry.
//!
//! Named gaps (deliberate, no fake pixels):
//! * AQI has no place in this surface: `showWxDayPopup` never reads it. Air quality arrives from
//!   its own endpoint (`GET /api/weather/aqi`, `weather.js:29-44` -> `data/model.rs::Aqi`) and
//!   the only thing that paints it is `#wxnow`'s pill (`weather-now.js:52`). Painting a row here
//!   would be inventing UI the JS does not have, so the gap is pinned by a test instead;
//! * the source DETAILS card (`appendWeatherSourceDetails`) IS built, but only in the form the
//!   kiosk's data supports: `popup_weather_sources` lists the providers `/api/weather`'s
//!   `selected` names (default `openmeteo`, the JS's own `CONFIG.weatherProvider` fallback) with
//!   their `WEATHER_SOURCE_META` labels and tiers, and — having no blended `WX._sources` — paints
//!   the JS's `Unavailable` row form. The per-source `hi / lo` form, the tap-to-open toggle and the
//!   double-tap exclusion store are named follow-ups there;
//! * F3g-wxscroll closed the scroll gap: the expanded hourly view paints every row of the day,
//!   the panel stops at `#pop`'s clamp and the body travels under the sticky head
//!   (`popup_weather_scroll` + `kiosk::popscroll`), as the JS's own `#pop` scroller does.
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::visual::styles::StyleTable;

/// The body painters and JS value formatters, split out for the source-size guard.
#[path = "popup_weather_body.rs"]
mod popup_weather_body;
/// F27: the precipitation label's unit branch, re-exported for its gate (`tests/temp_unit.rs`).
pub use popup_weather_body::precip_total;

/// The `WEATHER SOURCES` disclosure (`appendWeatherSourceDetails`), split out for the same guard.
#[path = "popup_weather_sources.rs"]
pub mod popup_weather_sources;
/// FX110: each source row's text (`weatherSourceRowsForDay` over `/api/weather`'s `sources[]`).
#[path = "popup_weather_source_rows.rs"]
pub mod popup_weather_source_rows;

use super::icons;
use super::keys::seg;
use super::paint::paint_run_style;
use popup_weather_body::{paint_grid, paint_hero, paint_hours, paint_notes};
use popup_weather_sources::paint_sources;
use super::popup_day::{font, four, mk_style, paint_run, quad};
use super::Builder;

pub(super) const SANS: &str = "Libre Franklin";
/// `#popbody`'s inherited 18 px / 1.55 (`popups-alerts-maps.css:39`).
pub(super) const BODY_LH: f64 = 27.9;

/// Units the JS reads from `CONFIG` (`wxPrecipTotalText`, the wind card's `unit`).
#[derive(Clone, Debug)]
pub struct Units {
    /// `CONFIG.tempUnit === "celsius"` — also switches precipitation from inches to mm.
    pub celsius: bool,
    /// `CONFIG.windUnit` ("mph"), the wind card's unit suffix.
    pub wind: String,
}

impl Default for Units {
    fn default() -> Self { Units { celsius: false, wind: "mph".into() } }
}

/// One forecast day's facts — exactly what `showWxDayPopup` reads off `WX.daily[i]`.
#[derive(Clone, Debug)]
pub struct WeatherDayFacts {
    /// `FMT.dayLong.format(day)` -> `#poptitle`.
    pub day_label: String,
    /// `wmo(code)[0]` -> `#popwhen`.
    pub condition: String,
    /// `d.weather_code[i]` — the `#popwhen` icon and each hourly icon.
    pub code: u16,
    pub high: Option<f64>,
    pub low: Option<f64>,
    pub feels: Option<f64>,
    pub precip_chance: Option<f64>,
    pub precip_total_mm: Option<f64>,
    pub wind_max: Option<f64>,
    pub uv: Option<f64>,
    /// `wxTimeOnly(d.sunrise[i])` — `"07:05"`; the JS splits time and meridiem, and the kiosk's
    /// clock is 24-hour, so the meridiem part is normally empty.
    pub sunrise: String,
    pub sunset: String,
    /// `WX.hourly` for this day, in time order (the builder takes the compact set, or all of them
    /// once the `Show hourly` disclosure is open).
    pub hours: Vec<WeatherHour>,
    /// `appendWeatherSourceNotes`' texts (`weather-review-notes.js:6-46`), one row each. The card
    /// itself only exists when this is non-empty — the JS returns early without notes
    /// (`:39`), so an empty list paints no card, never an empty one.
    pub notes: Vec<String>,
    /// The providers `appendWeatherSourceDetails` lists (`weather-blend.js:279-303`), read off
    /// `/api/weather`'s `selected`/`status`/`sources` arrays by [`sources_from`]. Empty ⇒ the JS paints no card
    /// at all (`weather-icons.js:139`), so neither does this builder.
    pub sources: Vec<WeatherSource>,
    pub icon_style: icons::Style,
    pub units: Units,
}

impl Default for WeatherDayFacts {
    fn default() -> Self { WeatherDayFacts::from_style(icons::Style::Soft) }
}

impl WeatherDayFacts {
    fn from_style(s: icons::Style) -> WeatherDayFacts {
        WeatherDayFacts {
            day_label: String::new(), condition: String::new(), code: 0,
            high: None, low: None, feels: None, precip_chance: None, precip_total_mm: None,
            wind_max: None, uv: None, sunrise: String::new(), sunset: String::new(),
            hours: Vec::new(), notes: Vec::new(), sources: Vec::new(), icon_style: s, units: Units::default(),
        }
    }
}

/// One `.hourrow.wxhourrow` (`weather-icons.js:246-254`).
#[derive(Clone, Debug, Default)]
pub struct WeatherHour {
    /// `FMT.hour.format(...)` — `"13:00"`.
    pub time: String,
    pub code: u16,
    pub temp: Option<f64>,
    pub precip_chance: Option<f64>,
}

/// The built overlay: paint items in paint order plus the rects read back off them.
pub struct WeatherPopup {
    pub items: Vec<Arc<Item>>,
    /// `#pop` border box — a future slot's tap-outside test.
    pub panel: [f64; 4],
    /// `#popclose` box — the dismiss control.
    pub close: Option<[f64; 4]>,
    /// `.wxhourtoggle` box — the `Show hourly` / `Show fewer` disclosure button. `None` when the
    /// day has six hours or fewer, exactly as the JS only appends the button `if(idxs.length>6)`
    /// (`weather-icons.js:237`).
    pub toggle: Option<[f64; 4]>,
    /// FX110: `summary.wxsourcehead` — the `Weather sources` disclosure's tap target (`None` when
    /// the day lists no provider, i.e. no card).
    pub sources_toggle: Option<[f64; 4]>,
    /// The `#popbody` scroll port and extent (`kiosk::wxpop` fits it to a `popscroll::ScrollBox`).
    pub scroll: Option<popup_weather_scroll::ScrollGeom>,
    pub boxes: usize,
    pub runs: usize,
}

const PANEL_KEY: &str = "div.weatherpop#pop[0]";
const CLOSE_KEY: &str = "button#popclose[0]";
const TOGGLE_KEY: &str = "button.wxhourtoggle[0]";


// --- layout (computed before any item exists, in `popup_weather_plan`) --------------------

#[path = "popup_weather_plan.rs"]
mod popup_weather_plan;

pub(crate) use popup_weather_plan::{frame_of, Plan};

/// Build the weather day popup for `facts` with the hourly disclosure CLOSED — `render(false)`
/// (`weather-icons.js:259`): the compact set the JS paints first.
pub fn build_popup_weather(facts: &WeatherDayFacts, table: &StyleTable, base: &Scene, rp: &mut Replay) -> WeatherPopup {
    build(facts, table, base, rp, false, false)
}

/// The same popup with `Show hourly` pressed — `render(true)` (`:243`): EVERY hour the day
/// publishes, with the button reading `Show fewer` (`:262`). The two builds are the slot's
/// `ViewSet`, so a tap is a display-list swap, never a rebuild.
pub fn build_popup_weather_expanded(facts: &WeatherDayFacts, table: &StyleTable, base: &Scene, rp: &mut Replay) -> WeatherPopup {
    build(facts, table, base, rp, true, false)
}

/// FX110: any of the popup's four disclosure states — `Show hourly` (`expanded`) × the `Weather
/// sources` card (`sources_open`, `weather-icons.js:142-146`). The slot prebuilds all four.
pub fn build_popup_weather_view(facts: &WeatherDayFacts, table: &StyleTable, base: &Scene, rp: &mut Replay, expanded: bool, sources_open: bool) -> WeatherPopup {
    build(facts, table, base, rp, expanded, sources_open)
}

fn build(facts: &WeatherDayFacts, table: &StyleTable, base: &Scene, rp: &mut Replay, expanded: bool, sources_open: bool) -> WeatherPopup {
    let f = frame_of(base, table);
    let p = Plan::new(&f, facts, expanded, sources_open, rp);
    let tk = Tokens::of(table);
    let plain = font(MONO_VAR_STACK, 18.0, "400", BODY_LH);
    let mut b = Builder::new(f.vw, f.vh);

    let pop = format!("{}>{}", f.body, seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &["weatherpop"], Some("pop"), 0));
    // `#scrim` rgba(0,0,0,.7) (`:3-9`); `#pop` panel gradient + 1px `var(--line)` + 14 radius
    // + `0 16px 60px rgba(0,0,0,.48)` (`:11-20`).
    b.push_box([0.0, 0.0, f.vw, f.vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    let [px, py, pw, ph] = p.panel;
    b.push_box(p.panel, &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);
    b.push_clip([px + 1.0, py + 1.0, pw - 2.0, ph - 2.0]);

    // #pophead — padding 18/20/14 with a 1px bottom rule and `0 8px 18px rgba(0,0,0,.14)`.
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    b.push_box([px + 1.0, p.head_top, pw - 2.0, p.head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let hx = px + 1.0 + 20.0;
    let ty = p.head_top + 18.0;
    for (i, line) in p.title.iter().enumerate() {
        paint_run(&mut b, &format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0)), &tk.fg, SANS, 26.0, "700", 32.0, hx, ty + i as f64 * 32.0, line, rp);
    }
    // `#popwhen`: mono 19 `var(--dim)`, `margin-top:8px`, an inline-flex row (`span` wrapper,
    // `weather-icons.js:318-320`) holding the 30 px icon — an SVG at `1.22em` = 36.594 px, which is
    // what sets the row height — then the condition text 8 px after it. The TEXT RUN is owned by
    // the wrapper span: the capture has no run owner below it.
    let wy = p.head_top + 18.0 + p.title_h + 8.0;
    let when = format!("{head}>{}", seg("div", &[], Some("popwhen"), 1));
    let row = format!("{when}>{}", seg("span", &[], None, 0));
    let ico = format!("{row}>{}", seg("span", &[], None, 0));
    let when_ico = popup_weather_plan::WHEN_ICON;
    b.push_box([hx, wy, when_ico, when_ico], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &ico);
    let svg = icons::svg_style(facts.code, when_ico as f32, facts.icon_style);
    b.push_svg([hx, wy, when_ico, when_ico], &svg, &format!("{ico}>{}", seg("svg", &[], None, 0)));
    let when_lb = popup_weather_plan::lb(19.0, 1.55);
    let when_text_y = wy + (p.when_h - when_lb) / 2.0;
    for (i, line) in p.when.iter().enumerate() {
        paint_run(&mut b, &format!("{row}~t{i}"), &tk.dim, MONO_VAR_STACK, 19.0, "400", when_lb,
            hx + when_ico + 8.0, when_text_y + i as f64 * when_lb, line, rp);
    }
    // `#popclose`: 46x46 with `margin:-4px -4px 0 0` (`:145-152`) — the negative margins pull the
    // control 4 px past the head's 20 px padding on both axes (capture: x = 1557, y = 90.594).
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [px + pw - 1.0 - 20.0 + 4.0 - 46.0, p.head_top + 18.0 - 4.0, 46.0, 46.0];
    let close_bg = tk.lt.close_bg();
    let close_line = tk.lt.child_border(&tk.line_soft);
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    let glyph = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font("Sans", 22.0, "400", 22.0));
    paint_run_style(&mut b, &glyph, &format!("{close}~t0"), [close_r[0] + 14.0, close_r[1] + 12.0, 18.0, 22.0], 22.0, "\u{d7}", rp);
    b.pop_clip(); // #pophead

    // #popbody paints nothing (`:39`); its clip is what `#pop`'s scroll port shows.
    let body = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let [bx0, by0, bw0, bh0] = p.content;
    b.push_clip([bx0, by0, bw0, bh0]);
    paint_hero(&mut b, &p, facts, &tk, &body, rp);
    paint_grid(&mut b, &p, facts, &tk, &body, rp);
    paint_hours(&mut b, &p, facts, &tk, &body, rp);
    paint_sources(&mut b, &p, facts, &tk, &body, rp);
    paint_notes(&mut b, &p, &tk, &body, rp);
    b.pop_clip(); // #popbody

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    let panel_rect = box_rect(&items, PANEL_KEY).unwrap_or(p.panel);
    WeatherPopup {
        close: box_rect(&items, CLOSE_KEY),
        toggle: box_rect(&items, TOGGLE_KEY),
        sources_toggle: p.source_card.map(popup_weather_sources::summary_rect),
        scroll: Some(popup_weather_scroll::geom(&p, body)),
        items, panel: panel_rect, boxes, runs,
    }
}

// --- shared helpers (split out for the 400-line guard) ------------------------------------

#[path = "popup_weather_scroll.rs"]
pub mod popup_weather_scroll;

#[path = "popup_weather_tokens.rs"]
mod popup_weather_tokens;

pub(crate) use popup_weather_tokens::{ascent, box_rect, cond, glyph_h, label, lu, measure, Tokens};
pub use popup_weather_sources::{provider_ids, sources_from, WeatherSource};
pub(crate) use popup_weather_plan::{lb, TOGGLE_H};
