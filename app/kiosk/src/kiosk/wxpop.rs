//! F3g-wxtrig — the WEATHER DAY POPUP trigger: a tap on a forecast cell (`div.wxday`) opens the
//! weather day popup in the overlay slot.
//!
//! ## Where it opens from
//! The BASE frame. `#wx14`'s fourteen `div.wxday` cells are painted on the dashboard itself
//! (`scene_build/weather.rs:302`, the sidebar strip), and `weather-now.js:24-35`
//! (`weatherBindDelegatedOpen`) binds ONE delegated tap on that strip. So the honest native path is
//! the dashboard action table: a press on the cell resolves to `Action::WeatherDayPopup { index }`
//! (`actions.rs:345`) from the BASE scene, and [`surfaces::dispatch`] hands it to [`open`] here. The
//! popup never opens from inside another overlay — 1.5.26's `#scrim` covers the strip while any
//! popup is up, so the strip cannot receive a tap then, and this slot's own `surfaces::tap` only
//! ever consumes inside-taps of the open surface.
//!
//! ## Stacks vs replaces
//! REPLACES. `showWxDayPopup` (`weather-icons.js:311-355`) is a `popupOpenTransaction`
//! (`popup-overlays.js:156-181`): `setPopupMode("weatherpop")` re-classes the ONE `#pop` panel and
//! the builder `replaceChildren`s `#popbody`, then `openScrim()` shows the one `#scrim`. There is no
//! back-stack, so dismissing returns to the DASHBOARD, not to whatever the slot held before — and
//! [`OverlaySlot::open`] does exactly that ("opening replaces whatever it held").
//!
//! ## The facts
//! [`facts`] reads the SAME object `showWxDayPopup` reads: `WX.daily[i]` (`wx.daily`, reached
//! through [`Weather::raw`] because the day popup needs seven arrays the typed [`WxDaily`] does not
//! carry — apparent max, precip chance/sum, wind max, sunrise, sunset) plus `WX.hourly` filtered to
//! the day `startsWith`-style (`weather-icons.js:224`). The condition is `wmo(code)[0]`, the day
//! label is `FMT.dayLong` (`DayText::title`), and the units are the device's own config
//! (`CONFIG.tempUnit`/`windUnit`), so the strings the popup paints are the strings the dashboard
//! was built from. Nothing is defaulted to a plausible value: a missing array paints "—" through
//! `popup_weather`'s own formatters, exactly as the JS's `wxNum`/`wxDegree` do.
//!
//! Named gaps: `appendWeatherSourceDetails` is built from the aggregate's `selected`/`status`
//! (`popup_weather_sources`), so it paints the JS's `Unavailable` row form — the blended per-source
//! `WX._sources` payload and the double-tap exclusion store are the follow-ups named there. The
//! notes card is (`wxnotes`). Both disclosures — `Show hourly` and (FX110, RB2) the `Weather
//! sources` card — are the slot's `ViewSet`: four prebuilt display lists, so a tap is an `Arc`
//! clone, never a rebuild.
use serde_json::Value;

use crate::data::geomtype::GeomType;
use crate::data::DashboardData;
use crate::layout::calendar::cal_wx::Slot;
use crate::layout::weather_now_bits::wmo;
use crate::render::{Replay, Scene};
use crate::scene_build::popup_weather::{build_popup_weather_view, sources_from, Units, WeatherDayFacts, WeatherHour, WeatherPopup};
use crate::scene_build::{icons, DayText};
use crate::time::tz::Zone;
use crate::visual::styles::StyleTable;

use super::overlay::{Overlay, OverlayKind, OverlaySlot, OverlayView, ViewSet};
use super::popscroll::ScrollBox;
use super::wxnotes;

fn arr<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// `wxDegree`/`wxNum`'s input: a finite number, else `None` (JS `!Number.isFinite(+v)`).
fn num(a: &[Value], i: usize) -> Option<f64> {
    a.get(i).and_then(Value::as_f64).filter(|v| v.is_finite())
}

fn iso(a: &[Value], i: usize) -> Option<String> {
    a.get(i).and_then(Value::as_str).map(str::to_string)
}

/// `FMT.dayLong.format(new Date(day + "T00:00"))` — "Saturday, November 28". The day string is
/// parsed as a LOCAL date (`utc_from_local_pick`), which is what a zone-less `T00:00` Date is. An
/// unparsable string keeps its own text rather than inventing a date.
fn day_label(day: &str, z: &Zone) -> String {
    let parts: Vec<i64> = day.split('-').filter_map(|p| p.parse().ok()).collect();
    let Some([y, m, d]) = parts.get(..3).and_then(|p| <[i64; 3]>::try_from(p).ok()) else {
        return day.to_string();
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return day.to_string();
    }
    let day_ms = z.utc_from_local_pick(y, m, d, 0, 0, 0, false);
    DayText { events: &[], day_ms, zone: z }.title()
}

/// `FMT.hour.format(new Date(iso))` — the HOUR ONLY (`data-core.js:83`): `00`..`23`, never `00:00`
/// (the WebKit capture's `span.wxhourtime` runs), or `7 AM` on the 12-hour clock. This is the `appendWeatherHourlySection`
/// time cell (`weather-icons.js:249`).
fn hour_only(iso: &str) -> String {
    let t = iso.split_once('T').map(|(_, t)| t).unwrap_or(iso);
    match t.get(..2).and_then(|h| h.parse::<u32>().ok()) {
        Some(h) if h < 24 => crate::data::clockfmt::hour(h),
        _ => hhmm(iso),
    }
}

/// `FMT.time.format(new Date(iso))`: `2026-11-28T07:05` reads `07:05` or `7:05 AM`.
fn hhmm(iso: &str) -> String {
    let t = iso.split_once('T').map(|(_, t)| t).unwrap_or(iso);
    let hhmm = t.get(..5).unwrap_or(t);
    match hhmm.split_once(':').map(|(h, m)| (h.parse(), m.parse())) {
        Some((Ok(h), Ok(m))) if hhmm.len() == 5 && h < 24 => crate::data::clockfmt::hm(h, m),
        _ => t.trim().to_string(),
    }
}

/// `WX.hourly` rows whose `time` starts with the day (`weather-icons.js:224`). No hourly block in
/// the payload ⇒ no hours, and the popup paints its daily summary alone — the JS's own behaviour
/// when `idxs` is empty (`:225-229`, whose note div `popup_weather` does not build).
fn hours(raw: &Value, day: &str) -> Vec<WeatherHour> {
    let hourly = raw.get("hourly").unwrap_or(&Value::Null);
    let times = arr(hourly, "time");
    let codes = arr(hourly, "weather_code");
    let temps = arr(hourly, "temperature_2m");
    let chance = arr(hourly, "precipitation_probability");
    times
        .iter()
        .enumerate()
        .filter(|(_, t)| t.as_str().is_some_and(|s| s.starts_with(day)))
        .map(|(j, _)| WeatherHour {
            time: times[j].as_str().map(hour_only).unwrap_or_default(),
            code: num(codes, j).map(|c| c as u16).unwrap_or(u16::MAX),
            temp: num(temps, j),
            precip_chance: num(chance, j),
        })
        .collect()
}

/// One forecast day's facts, exactly as `showWxDayPopup` reads them. `None` ⇒ the payload cannot
/// place the day (no `wx.daily.time[index]`, or the day is past the daily WINDOW), so nothing is
/// opened and the action stays emitted.
///
/// FX82 (FX79's residual): `showWxDayPopup` reads `WX.daily` (`weather-icons.js:311-315`), and
/// `WX.daily` is the BLENDED, windowed list — `weather-blend.js:257` builds it from
/// `Object.keys(byDate).sort().slice(0, max(1, CONFIG.weatherForecastMaxDays))`. The native payload
/// is the server's own merge, which can be longer than that setting, so reading `raw.daily[index]`
/// would place a day 1.5.26 does not have (a tap past the window would open a popup for a day the
/// strip and the sheet never paint). The window is the same `GeomType::wx_forecast_days` the
/// `#wx14` strip (`weather-now.js:64`) and the calendar chips (`calendar-grid.js:38`) apply.
pub fn facts(data: &DashboardData, index: usize, z: &Zone) -> Option<WeatherDayFacts> {
    let raw = &data.weather.raw;
    let daily = raw.get("daily")?;
    let days = arr(daily, "time").len().min(GeomType::from_settings(&data.settings).wx_forecast_days.max(1) as usize);
    if index >= days {
        return None;
    }
    let day = iso(arr(daily, "time"), index)?;
    let code = num(arr(daily, "weather_code"), index);
    let units = Units { celsius: data.settings.temp_unit == "celsius", wind: data.settings.wind_unit.clone() };
    Some(WeatherDayFacts {
        day_label: day_label(&day, z),
        condition: wmo(&code.map(Slot::Num).unwrap_or(Slot::Missing)).0.to_string(),
        code: code.map(|c| c as u16).unwrap_or(u16::MAX),
        high: num(arr(daily, "temperature_2m_max"), index),
        low: num(arr(daily, "temperature_2m_min"), index),
        feels: num(arr(daily, "apparent_temperature_max"), index),
        precip_chance: num(arr(daily, "precipitation_probability_max"), index),
        precip_total_mm: num(arr(daily, "precipitation_sum"), index),
        wind_max: num(arr(daily, "wind_speed_10m_max"), index),
        uv: num(arr(daily, "uv_index_max"), index),
        sunrise: iso(arr(daily, "sunrise"), index).map(|s| hhmm(&s)).unwrap_or_default(),
        sunset: iso(arr(daily, "sunset"), index).map(|s| hhmm(&s)).unwrap_or_default(),
        hours: hours(raw, &day),
        notes: wxnotes::notes(raw, &day),
        // `appendWeatherSourceDetails`' provider list (`weather-blend.js:279-303`): the aggregate's
        // own `selected` ids (with `openmeteo` when it names none, `weather-sources.js:76`) plus the
        // per-provider `status` text.
        sources: sources_from(raw, &day, &units),
        icon_style: icons::Style::parse(data.settings.weather_icon_style()),
        units,
    })
}

/// The slot's FOUR views of this popup: the two independent disclosures, prebuilt so every tap is a
/// display-list swap. View index bit 0 = `Show hourly` pressed (`render(true)`, every hour, label
/// `Show fewer` — `weather-icons.js:241-265`); bit 1 = the `Weather sources` card OPEN (FX110,
/// `card.open`, `:142-146`). `OverlayView::toggles` points each control at the view with ITS bit
/// flipped (the hourly button first, so `toggles[0]` stays the hourly disclosure); `overlay::on_tap`
/// switches and bumps the generation, which is what makes the frame recompose.
pub fn views(f: &WeatherDayFacts, table: &StyleTable, base: &Scene, rp: &mut Replay) -> ViewSet {
    let view = |p: WeatherPopup, toggles: Vec<(usize, [f64; 4])>| OverlayView {
        toggles,
        items: p.items,
        panel: p.panel,
        dismiss: p.close,
        cards: Vec::new(),
        // `#pop.weatherpop` scrolls the PANEL (`popups-alerts-maps.css:11-21`, the sticky head
        // `:24-25` stays put), which is the same picture as `#popbody` translating under it: the
        // body port is the panel's inner box from the first row down. There is NO initial anchor
        // in `showWxDayPopup` — the popup opens at scrollTop 0 (`base`) and nothing jumps it.
        scroll: p.scroll.map(|g| ScrollBox {
            body: [g.body[0] as f32, g.body[1] as f32, g.body[2] as f32, g.body[3] as f32],
            content_h: g.content_h as f32,
            base: 0.0,
            offset: 0.0,
            key: g.key,
        }),
    };
    // Every view is `seen` from the start: `#pop` is ONE scroll element for the whole popup, so a
    // disclosure keeps its scrollTop across the toggle (the JS's `render(expanded)` only
    // `replaceChildren`s the rows, `weather-icons.js:257-266`, and a `<details>` toggle never
    // touches `scrollTop`) — there is no first-mount anchor jump to make, so the offset carries.
    let mut views = Vec::with_capacity(4);
    for i in 0..4usize {
        let p = build_popup_weather_view(f, table, base, rp, i & 1 == 1, i & 2 == 2);
        let mut toggles = Vec::new();
        if let Some(r) = p.toggle { toggles.push((i ^ 1, r)); }
        if let Some(r) = p.sources_toggle { toggles.push((i ^ 2, r)); }
        views.push(view(p, toggles));
    }
    ViewSet { views, active: 0, seen: vec![true; 4] }
}

/// Build the popup for forecast day `index` and open it in `slot`. False = nothing was opened (no
/// style table, or no such day in the payload); the caller then keeps its `ACTION ... (emitted)`
/// line, the same posture `daypop::dispatch` takes for a popup it cannot build.
pub fn open(
    slot: &mut OverlaySlot,
    data: &DashboardData,
    index: usize,
    z: &Zone,
    table: Option<&StyleTable>,
    base: &Scene,
    rp: &mut Replay,
) -> bool {
    let (Some(table), Some(f)) = (table, facts(data, index, z)) else { return false };
    let set = views(&f, table, base, rp);
    slot.open(
        Overlay::new(OverlayKind::WeatherPopup, Vec::new(), set.views[set.active].panel)
            .with_views(set)
            .with_scrolling_toggles(),
    );
    true
}
