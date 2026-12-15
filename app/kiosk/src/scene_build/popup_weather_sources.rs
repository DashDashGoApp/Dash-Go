//! `appendWeatherSourceDetails` (`weather-icons.js:135-190`) — the WEATHER SOURCES disclosure that
//! `showWxDayPopup` appends to `.wxdetailstack` AFTER the hourly block and BEFORE the notes card
//! (`weather-icons.js:339-342`), so it is the stack's second child and its own `<details>` tag index
//! 0 (`details.wxsourcecompare.wxsources.wxsources-collapsed[0]`).
//!
//! Which providers it lists: `weatherSourceRowsForDay` (`weather-blend.js:279-303`) walks
//! `weatherProviderList()` (`weather-sources.js:74-81`) — `CONFIG.weatherProviders`, which the
//! server's aggregate overrides with `payload.selected` (`weather-sources.js:89`) and which falls
//! back to `[CONFIG.weatherProvider || "openmeteo"]` when the array is empty (`:76`), then drops
//! ids outside its supported set and de-duplicates. This module reads `wx.selected` off the
//! `/api/weather` payload (`data/model.rs::Weather::raw`); the kiosk's `Settings` carry no provider
//! list, so the empty-list default is the JS's own `openmeteo`. Labels and tiers are the JS's
//! `WEATHER_SOURCE_META` constants (`weather-sources.js:4-17`), copied verbatim — the capture's row
//! is exactly the `free · no key · non-commercial · hourly + 16-day` tier of `openmeteo`.
//!
//! What a row says: with no `WX._sources` the JS paints `Unavailable` (or the status entry's own
//! `error`, else `No response`) for every provider (`weather-icons.js:158-164`), which is the state
//! the kiosk is in — the per-source blend (`weather-blend.js:249-269`) is not ported. The tap-to-open
//! toggle (`card.open`, `weather-icons.js:142-146`) is FX110 (RB2): `layout`'s `open_pad` grows the
//! card to its grid and `wxpop::views` prebuilds the open lists. Named follow-ups: the per-source
//! `hi / lo` row form and the double-tap exclusion store (`dashGo.weatherDisabledSources`,
//! `weather-sources.js:39-51`). The committed captures pin the collapsed card (its rows are laid
//! out but clipped to the summary's box).
use serde_json::Value;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;

use super::super::keys::seg;
use super::super::paint::wrap_lines;
use super::super::popup_day::{font, four, mk_style};
use super::popup_weather_body::{paint_run_ls, paint_wk};
use super::super::Builder;
use super::{glyph_h, lb, measure, Tokens, WeatherDayFacts};
use super::popup_weather_source_rows::{fail_row, ok_row, source_entry, RowText};

/// `.wxsourcehead` (`popups-alerts-maps.css:158-159`): `padding:9px 12px`, 12 px mono, and
/// `min-height:44px` with `box-sizing:border-box` — `max(9+9+floor(12*1.55), 44) = 44`.
///
/// The box is a FLEX container (WebKit's UA sheet, confirmed by a dg-webkit:2.52.6 probe of this
/// exact markup: computed `display:flex`), so its single anonymous line box — 18.6 px of text in a
/// 26 px content box — is CENTRED, not top-aligned: the captured glyph box starts at
/// `card.y + 1 + 9 + (26 - 16)/2 = +5` (`832.297` for a card at `817.297`). A plain block would
/// have put it at `+1.3`.
const SUMMARY_H: f64 = 44.0;
/// `.wxsourcehead`'s line-height (`#popbody`'s inherited 1.55) floored: `floor(12*1.55) = 18`.
const SUMMARY_LH: f64 = 18.0;
/// `summary.wxsourcehead`'s `padding:9px 12px` (`:158`) — the captured run starts at
/// `card.x + 1 + 12 = 336`.
const HEAD_PAD: (f64, f64) = (12.0, 9.0);
/// `.wxsourcecardtop` (`popups-alerts-maps.css:305`): a baseline-aligned flex row whose tallest
/// item is `strong` at 14 px mono with the inherited 1.55 line-height: `floor(14*1.55) = 21`.
const CARDTOP_H: f64 = 21.0;
/// `.wxsourcecardmeta span` (`:307-308`): 11 px / 1.25 floored = 13, three-px grid gap.
const META_LH: f64 = 13.0;
const META_GAP: f64 = 3.0;
/// `.wxsourcerow` (`:302`): 1 px border, `padding:9px 10px`, `min-height:82px`.
const ROW_MIN_H: f64 = 82.0;

/// `WEATHER_SOURCE_META` (`weather-sources.js:4-17`) — `(label, tier)` for every id
/// `weatherProviderList`'s `supported` set accepts.
fn meta_of(id: &str) -> Option<(&'static str, &'static str)> {
    let m = match id {
        "openmeteo" => ("Open-Meteo", "free · no key · non-commercial · hourly + 16-day"),
        "nws" => ("NWS / NOAA", "free · no key · US-only · NOAA/NWS · hourly + 7-day"),
        "weatherapi" => ("WeatherAPI.com", "free key · 100K/month · 3-day free forecast · hourly on free"),
        "openweather" => ("OpenWeather", "free allowance · 1,000/day then billable · 8-day + 48h hourly"),
        "googleweather" => ("Google Weather", "PAID · Google Maps Platform billing · no normal free tier · 10-day + 24h hourly per call"),
        "tomorrow" => ("Tomorrow.io", "free key · 500/day, 25/hour · core forecast ~5 days · hourly"),
        "visualcrossing" => ("Visual Crossing", "free key · 1,000 records/day · attribution · 15-day · hourly costs one forecast record"),
        "weatherbit" => ("Weatherbit", "free key · 50/day · NON-COMMERCIAL · 7-day · hourly needs a paid plan"),
        "pirateweather" => ("Pirate Weather", "free key · 10,000/month · 8-day · hourly"),
        "accuweather" => ("AccuWeather", "14-DAY TRIAL then paid · 500/day during trial · 5-day + 12h hourly"),
        "xweather" => ("Xweather", "free/trial/metered · conservative 9K/month cap · US/CA · 15-day · hourly costs one extra request"),
        "openmeteo-custom" => ("Custom Open-Meteo", "custom Open-Meteo compatible endpoint/key"),
        _ => return None,
    };
    Some(m)
}

/// `weatherProviderList`'s `supported` set (`weather-sources.js:79`).
const SUPPORTED: [&str; 12] = [
    "openmeteo", "nws", "weatherapi", "openweather", "googleweather", "tomorrow",
    "visualcrossing", "pirateweather", "accuweather", "weatherbit", "xweather", "openmeteo-custom",
];

/// One `.wxsourcerow`: what `weatherSourceRowsForDay` can say about a provider when there is no
/// per-source payload (`WX._sources`).
#[derive(Clone, Debug)]
pub struct WeatherSource {
    pub id: String,
    pub label: String,
    pub tier: String,
    /// The status entry's `error`, else the JS's `"No response"` default (`weather-blend.js:301`).
    pub error: String,
    /// FX110: what the row paints — the OK form when `/api/weather`'s `sources[]` carries this
    /// provider, else the failure form (`popup_weather_source_rows`).
    pub row: RowText,
}

/// `weatherProviderList()` (`weather-sources.js:74-81`): the configured ids, with `metno` and
/// `meteosource` replaced by `weatherbit`, unknown ids dropped and duplicates removed. An EMPTY
/// configured list becomes `[CONFIG.weatherProvider || "openmeteo"]`, and a list whose every id is
/// unsupported becomes empty — in which case the JS paints no card at all.
pub fn provider_ids(selected: Option<&Vec<Value>>) -> Vec<String> {
    let mut list: Vec<String> = selected
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    if list.is_empty() { list.push("openmeteo".into()) }
    let mut seen: Vec<String> = Vec::new();
    list.iter()
        .map(|x| match x.as_str() { "metno" | "meteosource" => "weatherbit".to_string(), _ => x.clone() })
        .filter(|x| SUPPORTED.contains(&x.as_str()) && !seen.contains(x) && { seen.push(x.clone()); true })
        .collect()
}

/// `weatherSourceRowsForDay` (`weather-blend.js:279-303`) over `GET /api/weather`'s own payload for
/// the forecast `day` (`YYYY-MM-DD`): `selected` names the providers (`:89`), `status[]` carries each
/// one's label/tier/error (`:284-301`), and `sources[]` (matched by `_source`) supplies the OK form.
pub fn sources_from(raw: &Value, day: &str, units: &super::Units) -> Vec<WeatherSource> {
    let ids = provider_ids(raw.get("selected").and_then(Value::as_array));
    let status = raw.get("status").and_then(Value::as_array);
    let field = |st: Option<&Value>, k: &str| st.and_then(|v| v.get(k)).and_then(Value::as_str)
        .map(str::to_string).filter(|s| !s.trim().is_empty());
    ids.iter().map(|id| {
        let st = status.and_then(|a| a.iter().find(|s| {
            s.get("id").and_then(Value::as_str).map(|v| v.trim().to_lowercase()) == Some(id.clone())
        }));
        let meta = meta_of(id);
        let src = source_entry(raw, id);
        // OK rows take the entry's `_sourceLabel` and the META tier; failure rows the status entry's
        // own label/tier first (`weather-blend.js:296-301`).
        let label = match src {
            Some(s) => s.get("_sourceLabel").and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_string)
                .or_else(|| meta.map(|m| m.0.to_string())).unwrap_or_else(|| id.clone()),
            None => field(st, "label").or_else(|| meta.map(|m| m.0.to_string())).unwrap_or_else(|| id.clone()),
        };
        let tier = match src {
            Some(_) => meta.map(|m| m.1.to_string()).unwrap_or_default(),
            None => field(st, "tier").or_else(|| meta.map(|m| m.1.to_string())).unwrap_or_default(),
        };
        let error = field(st, "error").unwrap_or_else(|| "No response".into());
        let row = match src {
            Some(s) => ok_row(s, day, &tier, st, units.celsius, &units.wind),
            None => fail_row(&tier, &error, st),
        };
        WeatherSource { id: id.clone(), label, tier, error, row }
    }).collect()
}

/// The closed card's own border-box height (`popup_weather_plan` needs it before the panel's height
/// — and therefore the card's position — is known).
pub(crate) fn card_h() -> f64 { 2.0 + SUMMARY_H }

/// One laid-out `.wxsourcerow`: the tier line wrapped to its track (`weatherSourceHealthText` is
/// empty without a status entry, so `tier` is the whole meta line) and the detail line wrapped
/// the same way (a long summary like `rain 76% · total 0.19" · wind 18.2 mph · UV 1.9` overflows
/// a 307 px track if painted on one line).
pub(crate) struct SourceRow { pub rect: [f64; 4], pub tier: Vec<String>, pub detail: Vec<String> }

/// `.wxsourcerow`'s border-box height: `2 + 18 + cardtop + 4 + meta`, floored at `min-height:82`.
fn row_h(tier_lines: usize, detail_lines: usize) -> f64 {
    (2.0 + 18.0 + CARDTOP_H + 4.0 + tier_lines as f64 * META_LH + META_GAP + detail_lines as f64 * META_LH).max(ROW_MIN_H)
}

/// `summary.wxsourcehead`'s box inside a card at `card` — the disclosure's tap target (FX110).
pub(crate) fn summary_rect(card: [f64; 4]) -> [f64; 4] { [card[0] + 1.0, card[1] + 1.0, card[2] - 2.0, SUMMARY_H] }

/// The card's rect and one rect per row. CLOSED (`open_pad == None`): the card's OWN height is the
/// summary alone — a closed `<details>` does not include its grid, which overflows and is clipped
/// (`:157 overflow:hidden`) — but the grid still LAYS OUT below it, which is why the capture carries
/// the rows with a clip that excludes them. OPEN (FX110, `card.open`, `weather-icons.js:142-146`):
/// `#pop.weatherpop .wxsources[open]{padding:0 10px 10px}` (`:297`, wide tier; `Some(0.0)` below
/// it) insets the grid and the card grows to summary + grid + bottom padding.
pub(crate) fn layout(sources: &[WeatherSource], x: f64, top: f64, w: f64, xwide: bool, open_pad: Option<f64>, rp: &mut Replay)
    -> (Option<[f64; 4]>, Vec<SourceRow>) {
    if sources.is_empty() { return (None, Vec::new()) }
    let pad = open_pad.unwrap_or(0.0);
    let mut card = [x, top, w, card_h()];
    let grid_w = w - 2.0 - 2.0 * pad;
    // `#pop.weatherpop .wxsourcesgrid` (`:301`) `repeat(auto-fill,minmax(230px,1fr))`, 245 px at
    // the `min-width:1600px and min-height:900px` tier (`:318`), `gap:8px`.
    let minmax = if xwide { 245.0 } else { 230.0 };
    let cols = (((grid_w + 8.0) / (minmax + 8.0)).floor() as usize).max(1);
    let track = (grid_w - (cols as f64 - 1.0) * 8.0) / cols as f64;
    let wrap_w = (track - 2.0 - 20.0).max(40.0);
    let mut rows: Vec<SourceRow> = Vec::new();
    let mut line_h: Vec<f64> = Vec::new();
    for (i, s) in sources.iter().enumerate() {
        // Wrap on WebKit's HINTED mono advances (`chorewheel_kit::width`: per-glyph rounded), the
        // same advances the painter re-anchors a mono run to — the shaped measure under-reads a
        // 11 px DM Mono line by ~6 %, which would let a "fitting" line paint past the track.
        let mut tier = wrap_lines(&s.row.meta, wrap_w, &mut |t| crate::scene_build::chorewheel_kit::width(rp, t, MONO_VAR_STACK, 400, 11.0));
        if tier.is_empty() { tier.push(s.row.meta.clone()) }
        let mut detail = wrap_lines(&s.row.detail, wrap_w, &mut |t| crate::scene_build::chorewheel_kit::width(rp, t, MONO_VAR_STACK, 400, 11.0));
        if detail.is_empty() { detail.push(s.row.detail.clone()) }
        let h = row_h(tier.len(), detail.len());
        let line = i / cols;
        while line_h.len() <= line { line_h.push(0.0) }
        line_h[line] = line_h[line].max(h);
        rows.push(SourceRow { rect: [0.0; 4], tier, detail });
    }
    let mut offsets = Vec::new();
    let mut y = top + 1.0 + SUMMARY_H;
    for h in &line_h {
        offsets.push(y);
        y += h + 8.0; // `gap:8px` between grid tracks
    }
    for (i, r) in rows.iter_mut().enumerate() {
        let (col, line) = (i % cols, i / cols);
        r.rect = [x + 1.0 + pad + col as f64 * (track + 8.0), offsets[line], track, line_h[line]];
    }
    if open_pad.is_some() {
        let grid_h = line_h.iter().sum::<f64>() + (line_h.len().max(1) - 1) as f64 * 8.0;
        card[3] = 2.0 + SUMMARY_H + grid_h + pad;
    }
    (Some(card), rows)
}

/// Paint the card: `details` + `summary.wxsourcehead` + `div.wxsourcesgrid`'s rows. The rows sit
/// inside a clip equal to the details' padding box, so a closed card paints the summary and
/// nothing else — exactly the capture's geometry.
pub(super) fn paint_sources(b: &mut Builder, p: &super::Plan, facts: &WeatherDayFacts, tk: &Tokens, body: &str, rp: &mut Replay) {
    let Some([x, y, w, h]) = p.source_card else { return };
    let stack = format!("{body}>{}", seg("div", &["wxdetailstack"], None, 2));
    let card = format!("{stack}>{}", seg("details", &["wxsourcecompare", "wxsources", "wxsources-collapsed"], None, 0));
    // `.wxsourcecompare` (`:157`): `margin-top:14px`, 1px `var(--line-soft)`, radius 14, the
    // `rgba(255,255,255,.035)` fill, `overflow:hidden`.
    // Light block `:185` (`.wxsourcecompare`) → `var(--panel)` / `var(--line)`.
    let card_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.035)");
    let card_bc = tk.lt.child_border(&tk.line_soft);
    b.push_box([x, y, w, h], &mk_style(&card_bg, [1.0; 4], four(&card_bc), [14.0; 4], "", font(MONO_VAR_STACK, 12.0, "400", SUMMARY_LH)), &card);
    // `summary.wxsourcehead` (`:158`): 12 px mono, `letter-spacing:.10em`, uppercase, `var(--dimmer)`.
    // `updateSummary` (`weather-icons.js:142-146`) flips the verb with `card.open`.
    let n = facts.sources.len();
    let verb = if p.sources_open { "hide" } else { "show" };
    let text = format!("Weather sources \u{b7} {} source{} \u{b7} tap to {verb}", n, if n == 1 { "" } else { "s" }).to_uppercase();
    let head = format!("{card}>{}", seg("summary", &["wxsourcehead"], None, 0));
    if p.sources_open {
        // `.wxsources:not([open])>summary.wxsourcehead{border-bottom:0}` (`:161`) — OPEN keeps the
        // head's 1px `var(--line-soft)` rule (`:158`). CLOSED paints no head box (unchanged paint).
        let rule = tk.lt.child_border(&tk.line_soft);
        b.push_box(summary_rect([x, y, w, h]), &mk_style("transparent", [0.0, 0.0, 1.0, 0.0], four(&rule), [0.0; 4], "", font(MONO_VAR_STACK, 12.0, "400", SUMMARY_LH)), &head);
    }
    let gh = glyph_h(rp, &text, MONO_VAR_STACK, 400, 12.0);
    let inner = SUMMARY_H - 2.0 * HEAD_PAD.1;
    let head_col = tk.lt.source_head(&tk.dimmer);
    paint_glyph_top(b, &format!("{head}~t0"), &head_col, 12.0, "400", SUMMARY_LH,
        x + 1.0 + HEAD_PAD.0, y + 1.0 + HEAD_PAD.1 + (inner - gh) / 2.0, 1.2, &text, rp);
    let grid = format!("{card}>{}", seg("div", &["wxsourcesgrid"], None, 0));
    b.push_clip([x + 1.0, y + 1.0, w - 2.0, h - 2.0]);
    for (i, src) in facts.sources.iter().enumerate() {
        let Some(row) = p.source_rows.get(i) else { continue };
        let [rx, ry, rw, rh] = row.rect;
        let cls: &[&str] = if src.row.ok { &["wxsourcerow"] } else { &["wxsourcerow", "wxsourcefail"] };
        let key = format!("{grid}>{}", seg("div", cls, None, i));
        // `#pop.weatherpop .wxsourcerow` (`:302`): block, 1px `rgba(255,255,255,.075)`, radius 10,
        // `rgba(255,255,255,.025)`, `padding:9px 10px`, `min-height:82px`.
        // Light block `:186` (`.wxsourcerow`) → `var(--panel)` / `var(--line)` on every side.
        let row_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.025)");
        let row_bc = tk.lt.child_border("rgba(255, 255, 255, 0.075)");
        b.push_box([rx, ry, rw, rh], &mk_style(&row_bg, [1.0; 4], four(&row_bc), [10.0; 4], "", font(MONO_VAR_STACK, 11.0, "400", META_LH)), &key);
        let top = format!("{key}>{}", seg("div", &["wxsourcecardtop"], None, 0));
        let (cx, cy) = (rx + 1.0 + 10.0, ry + 1.0 + 9.0);
        // `.wxsourcecardtop b` (`:306`): 14 px sans (`.wxsourcerow b` `:165`), `var(--fg)`,
        // `line-height:1.2`; `strong` (`:271`) is 14 px MONO 700, nowrap, baseline-aligned and
        // pushed to the row's right edge by `justify-content:space-between` (`:305`).
        paint_wk(b, &format!("{top}>{}~t0", seg("b", &[], None, 0)), &tk.fg, "Libre Franklin", 14.0, "700", lb(14.0, 1.2), cx, cy, &src.label, rp);
        let adv = (rp.measure_cached("0", MONO_VAR_STACK, 700, 14.0, 0.0).width as f64).round();
        let sw = src.row.state.chars().count() as f64 * adv;
        paint_wk(b, &format!("{top}>{}~t0", seg("strong", &[], None, 0)), &tk.fg, MONO_VAR_STACK, 14.0, "700", CARDTOP_H, rx + rw - 1.0 - 10.0 - sw, cy, &src.row.state, rp);
        let meta = format!("{key}>{}", seg("div", &["wxsourcecardmeta"], None, 1));
        let my = cy + CARDTOP_H + 4.0;
        // Tier lines: each wrapped line is its own run (`span[0]`), so every line stays inside the
        // row's 307 px track. Painting the whole `meta` string on one line made the gray row card
        // end while the text kept going to the right.
        for (li, line) in row.tier.iter().enumerate() {
            paint_wk(b, &format!("{meta}>{}~t{li}", seg("span", &[], None, 0)), &tk.dimmer, MONO_VAR_STACK, 11.0, "400", META_LH, cx, my + li as f64 * META_LH, line, rp);
        }
        let dy = my + row.tier.len() as f64 * META_LH + META_GAP;
        for (li, line) in row.detail.iter().enumerate() {
            paint_wk(b, &format!("{meta}>{}~t{li}", seg("span", &[], None, 1)), &tk.dimmer, MONO_VAR_STACK, 11.0, "400", META_LH, cx, dy + li as f64 * META_LH, line, rp);
        }
    }
    b.pop_clip(); // the card's own padding box
}

/// A run anchored by its GLYPH-BOX TOP (not by a line-box top): `paint_run_ls` centres the glyphs in
/// `line_h`, so the line-box top it wants is `target - (line_h - (ascent+descent))/2`. The summary's
/// flex-centred line (see `SUMMARY_H`) is only known in those terms.
fn paint_glyph_top(b: &mut Builder, key: &str, color: &str, size: f64, weight: &str, line_h: f64,
                   x: f64, target: f64, ls: f64, text: &str, rp: &mut Replay) {
    let m = rp.measure_cached(text, MONO_VAR_STACK, weight.parse::<u32>().unwrap_or(400), size as f32, ls as f32);
    let nat = (m.ascent + m.descent) as f64;
    paint_run_ls(b, key, color, MONO_VAR_STACK, size, weight, line_h, x, target - (line_h - nat) / 2.0, ls, text, rp);
}
