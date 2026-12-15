//! Body painters for the weather day popup (`popup_weather`): the `wxhero` block, the five
//! `wxsummarygrid` cards and the compact hourly grid — split out of `popup_weather.rs` so both
//! files stay inside the kiosk source-size guard (`tests/size_guard.rs`). The JS value
//! formatters live here too (`wxNum`/`wxDegree`/`wxPercent`/`wxPrecipTotalText`/`uvCategory`/
//! `wxTimeOnly`, `weather-icons.js:18-23,270-284`), because they are the numbers the painters
//! spell. Numbers and citations are `popup_weather.rs`'s module doc.
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::Replay;

use super::super::icons;
use super::super::keys::seg;
use super::super::popup_day::{font, four, mk_style, paint_run, quad};
use super::super::popup_weather_icons as wxmetric;
use super::super::paint::paint_run_style;
use super::super::popup_weather::{ascent, glyph_h, lb, lu, measure, Plan, Tokens, WeatherDayFacts, BODY_LH, SANS, TOGGLE_H};
use super::super::Builder;


// --- JS value formatting (`weather-icons.js:18-23,270-284`) --------------------------------

/// `wxNum(v, digits)`: `—` when not finite, an integral value prints with no decimal point, else
/// the fixed-point form with trailing zeros stripped (and a trailing `.` removed).
pub(crate) fn wx_num(v: Option<f64>, digits: usize) -> String {
    let Some(n) = v.filter(|n| n.is_finite()) else { return "\u{2014}".into() };
    let f = 10f64.powi(digits as i32);
    let r = (n * f).round() / f;
    if (r - r.round()).abs() < 0.0001 {
        format!("{}", r.round() as i64)
    } else {
        let s = format!("{r:.digits$}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

/// `wxDegree(v)`: `Math.round(v) + "°"`.
fn degree(v: Option<f64>) -> String {
    match v.filter(|n| n.is_finite()) {
        Some(n) => format!("{}\u{b0}", n.round() as i64),
        None => "\u{2014}".into(),
    }
}

/// `wxPercent(v)`: `wxNum(v, 1) + "%"`.
fn percent(v: Option<f64>) -> String {
    match v.filter(|n| n.is_finite()) {
        Some(n) => format!("{}%", wx_num(Some(n), 1)),
        // `showWxDayPopup` guards its row with `Array.isArray(...) ? wxPercent(...) : "—"`
        // (`weather-icons.js:325`), so an absent chance is a bare em dash, not `—%`.
        None => "\u{2014}".into(),
    }
}

/// `wxPrecipTotalText(v)`: mm in celsius, else inches to 2 dp, plus ` total`.
pub fn precip_total(mm: Option<f64>, celsius: bool) -> String {
    match mm.filter(|n| n.is_finite()) {
        Some(mm) if celsius => format!("{} mm total", wx_num(Some(mm), 1)),
        Some(mm) => format!("{}\" total", wx_num(Some(mm / 25.4), 2)),
        None => "\u{2014} total".into(),
    }
}

/// `uvCategory(v)` (`weather-now.js:1-8`): `(label, class, colour)` — the colour is the CSS
/// literal on that class (`popups-alerts-maps.css:258-262`), the UV scale is not themed.
fn uv_category(v: f64) -> (&'static str, &'static str, &'static str) {
    match v.round() as i64 {
        i if i <= 2 => ("Low", "uv-low", "#7fd68a"),
        i if i <= 5 => ("Moderate", "uv-mod", "#e0c84f"),
        i if i <= 7 => ("High", "uv-high", "#e8a34d"),
        i if i <= 10 => ("Very High", "uv-vhigh", "#ef715e"),
        _ => ("Extreme", "uv-ext", "#c18bf0"),
    }
}

/// `wxTimeOnly(v)`: `[time, meridiem]` — the kiosk clock is 24-hour, so the split is on a space.
fn time_only(s: &str) -> (String, String) {
    let t = s.trim();
    if t.is_empty() { return ("\u{2014}".into(), String::new()) }
    match t.split_once(' ') {
        Some((a, b)) => (a.into(), b.into()),
        None => (t.into(), String::new()),
    }
}

/// WebKit's inline-box height for a run: `round(ascent)+round(descent)+round(line_gap)` of the used
/// face (`layout/sidebar_geom.rs:56`). `paint_run` centres on `ascent+descent`, which leaves out the
/// face's line gap — 1.6 px on DM Mono at 16 px, enough to miss the capture's 1.5 px origin bar.
fn wk_box(m: &crate::render::measure::TextMetrics) -> f64 {
    m.ascent.round() as f64 + m.descent.round() as f64 + m.line_gap.round() as f64
}

/// `rp.measure` with `letter-spacing` — the hero's `-0.05em` (`popups-alerts-maps.css:246`) is not
/// decoration: it narrows the 64 px high run and therefore where the low sits.
fn measure_ls(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64, ls: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, ls as f32).width as f64
}

/// `paint_run` with a letter-spacing: the advance and the painted style both carry `ls`.
pub(super) fn paint_run_ls(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: &str,
                line_h: f64, x: f64, y: f64, ls: f64, text: &str, rp: &mut Replay) {
    let m = rp.measure_cached(text, family, weight.parse::<u32>().unwrap_or(400), size as f32, ls as f32);
    let gh = (m.ascent + m.descent) as f64;
    let mut st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, size, weight, line_h));
    st.font.letter_spacing = ls;
    // same line-gap correction as `paint_wk` (the hero high's 60 px box, 78 px content area)
    let y = y + (wk_box(&m) - gh) / 2.0;
    paint_run_style(b, &st, key, [x, y, (m.width as f64).max(1.0), gh], line_h, text, rp);
}

/// `paint_run` at a LINE-BOX top, corrected for the face's line gap: paint places the glyphs at
/// `y + (line_h - (ascent+descent))/2`, and the capture's origin is `line_top + (line_h - wk_box)/2`.
pub(super) fn paint_wk(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: &str,
            line_h: f64, x: f64, line_top: f64, text: &str, rp: &mut Replay) {
    let m = rp.measure_cached(text, family, weight.parse::<u32>().unwrap_or(400), size as f32, 0.0);
    let nat = (m.ascent + m.descent) as f64;
    paint_run(b, key, color, family, size, weight, line_h, x, line_top + (wk_box(&m) - nat) / 2.0, text, rp);
}

/// `.wxhero` (`:244-249`): the 64/25 px pair on the left, a two-line meta column (`High / low`,
/// `Feels up to X`) on the right. The hero is a 2-column grid whose FIRST track is the temps pair's
/// max-content width, so the meta column starts after `high + gap + low` plus the grid's 20 px gap.
pub(super) fn paint_hero(b: &mut Builder, p: &Plan, facts: &WeatherDayFacts, tk: &Tokens, body: &str, rp: &mut Replay) {
    let hero = format!("{body}>{}", seg("div", &["wxhero"], None, 0));
    // `.wxhero` (`:244`): light block `:188` → `var(--panel)` / `var(--line)`.
    let hero_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.04)");
    let hero_bc = tk.lt.child_border(&tk.line_soft);
    b.push_box(p.hero, &mk_style(&hero_bg, [1.0; 4], four(&hero_bc), [16.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &hero);
    let (hpx, hpy) = p.hero_pad;
    let (hx, hy) = (p.hero[0] + 1.0 + hpx, p.hero_top + 1.0 + hpy);
    let high = degree(facts.high);
    let low = format!("/ {}", degree(facts.low));
    // `.wxherohigh`: 64/.95 weight 900 with `letter-spacing:-0.05em` (`:246`) — the tracked width is
    // what the low (and the meta column) sit after.
    let high_lh = lb(p.high_fs, 0.95);
    let ls = -0.05 * p.high_fs;
    let high_w = measure_ls(rp, &high, SANS, 900, p.high_fs, ls);
    let low_lh = lb(p.low_fs, 1.0);
    let low_w = measure(rp, &low, SANS, 800, p.low_fs);
    let temps_w = high_w + 10.0 + low_w;
    let temps = format!("{hero}>{}", seg("div", &["wxherotemps"], None, 0));
    b.push_box([hx, hy, temps_w, high_lh], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &temps);
    paint_run_ls(b, &format!("{temps}>{}~t0", seg("span", &["wxherohigh"], None, 0)), &tk.fg, SANS, p.high_fs, "900", high_lh, hx, hy, ls, &high, rp);
    // `align-items:baseline` (`:245`): share the high run's baseline.
    let baseline = hy + (high_lh - glyph_h(rp, &high, SANS, 900, p.high_fs)) / 2.0 + ascent(rp, &high, SANS, 900, p.high_fs);
    let low_y = baseline - ascent(rp, &low, SANS, 800, p.low_fs) - (low_lh - glyph_h(rp, &low, SANS, 800, p.low_fs)) / 2.0;
    paint_wk(b, &format!("{temps}>{}~t0", seg("span", &["wxherolow"], None, 1)), &tk.dim, SANS, p.low_fs, "800", low_lh, hx + high_w + 10.0, low_y, &low, rp);
    // `.wxherometa`: 15/1.15 (16 wide), `gap:4px`, first span 800 (`:248-249`), vertically centred
    // in the hero's single row (align-items:center).
    let meta = format!("{hero}>{}", seg("div", &["wxherometa"], None, 1));
    let mx = hx + temps_w + 20.0;
    let meta_h = 2.0 * p.meta_lh + 4.0;
    let my = hy + (high_lh - meta_h) / 2.0;
    paint_wk(b, &format!("{meta}>{}~t0", seg("span", &[], None, 0)), &tk.dim, SANS, p.meta_fs, "800", p.meta_lh, mx, my, "High / low", rp);
    let feels = format!("Feels up to {}", degree(facts.feels));
    paint_wk(b, &format!("{meta}>{}~t0", seg("span", &[], None, 1)), &tk.dim, SANS, p.meta_fs, "400", p.meta_lh, mx, my + p.meta_lh + 4.0, &feels, rp);
}

/// The five `wxMetricCard` rows (`weather-icons.js:285-294,338-347`).
pub(super) fn paint_grid(b: &mut Builder, p: &Plan, facts: &WeatherDayFacts, tk: &Tokens, body: &str, rp: &mut Replay) {
    let grid = format!("{body}>{}", seg("div", &["wxsummarygrid"], None, 1));
    b.push_box([p.cards[0][0], p.grid_top, p.hero[2], p.grid_h], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &grid);
    let (sun_r, sun_s) = time_only(&facts.sunrise);
    let (set_r, set_s) = time_only(&facts.sunset);
    let uv = facts.uv.filter(|v| v.is_finite()).map(|v| (wx_num(Some(v), 1), uv_category(v)));
    let wind_unit = format!("{} max", facts.units.wind);
    // `showWxDayPopup`'s rows (`weather-icons.js:338-344`): the `key` is both the metric-card
    // GLYPH (`wxMetricCard` -> `wxMetricIcon(row.key)`, `:287`) and nothing else — the label,
    // value and unit ride their own fields.
    let rows: [(&str, &str, String, String, Option<(&str, &str)>); 5] = [
        ("precipTotal", "Precip", percent(facts.precip_chance), precip_total(facts.precip_total_mm, facts.units.celsius), None),
        ("wind", "Wind", wx_num(facts.wind_max, 0), wind_unit, None),
        ("uv", "UV", uv.as_ref().map(|u| u.0.clone()).unwrap_or_else(|| "\u{2014}".into()), uv.as_ref().map(|u| u.1.0.to_string()).unwrap_or_default(), uv.as_ref().map(|u| (u.1.1, u.1.2))),
        ("sunrise", "Sunrise", sun_r, sun_s, None),
        ("sunset", "Sunset", set_r, set_s, None),
    ];
    let (cpx, cpy) = p.card_pad;
    for (k, (kind, label, value, unit, tint)) in rows.iter().enumerate() {
        let card = format!("{grid}>{}", seg("div", &["row", "wxsummaryrow"], None, k));
        let c = p.cards[k];
        // `.wxsummaryrow` (`:251`): light block `:187`.
        let card_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.035)");
        let card_bc = tk.lt.child_border(&tk.line_soft);
        b.push_box(c, &mk_style(&card_bg, [1.0; 4], four(&card_bc), [12.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &card);
        // `.wxstaticon` 22x22 (24 wide) at grid column 1 / row 1, `color:var(--fg)`, `opacity:.78`
        // (`:254,288`) — the art `wxMetricIcon(kind)` inserts, at the size the CSS laid out.
        let ico_sz = if p.wide { 24.0 } else { 22.0 };
        let slot = [c[0] + 1.0 + cpx, c[1] + 1.0 + cpy, ico_sz, ico_sz];
        // `wxMetricCard` sets `r.innerHTML = wxMetricIcon(row.key)` (`weather-icons.js:287`), so the
        // SVG is the CARD's own first child (class `wxstaticon`), never wrapped in a span.
        b.push_svg_op(slot, &wxmetric::svg(kind, &tk.fg, ico_sz as f32), wxmetric::OPACITY, &format!("{card}>{}", seg("svg", &[], None, 0)));
        // `.wxsummarylabel` 13/1.12 `var(--dimmer)` in column 2 (`:255`). The three tracks are
        // STRETCHED to the card's `min-height` (`Plan::card_rows`), and every item is centred in its
        // own track (`align-items:center`) — that is why the label is 18 px down, not 13.
        let label_lb = lb(13.0, 1.12);
        let value_lb = lb(p.value_fs, 1.05);
        let unit_lb = lb(p.unit_fs, 1.12);
        let ctop = c[1] + 1.0 + cpy;
        paint_wk(b, &format!("{card}>{}~t0", seg("span", &["wxsummarylabel"], None, 0)), &tk.dimmer, SANS, 13.0, "400", label_lb, c[0] + 1.0 + cpx + ico_sz + 8.0, ctop + (p.card_rows[0] - label_lb) / 2.0, label, rp);
        // `.wxsummaryvalue` spans both columns on row 2; `.wxsummaryunit` is row 3.
        let vy = ctop + p.card_rows[0] + 2.0 + (p.card_rows[1] - value_lb) / 2.0;
        paint_wk(b, &format!("{card}>{}~t0", seg("span", &["wxsummaryvalue"], None, 1)), &tk.fg, SANS, p.value_fs, if p.wide { "900" } else { "850" }, value_lb, c[0] + 1.0 + cpx, vy, value, rp);
        let uy = ctop + p.card_rows[0] + p.card_rows[1] + 4.0 + (p.card_rows[2] - unit_lb) / 2.0;
        let ucls: &[&str] = match tint {
            Some((cls, _)) => &["wxsummaryunit", "wxuvsev", cls],
            None => &["wxsummaryunit"],
        };
        let color = tint.map(|t| t.1).unwrap_or(&tk.dim);
        paint_wk(b, &format!("{card}>{}~t0", seg("span", ucls, None, 2)), color, SANS, p.unit_fs, "400", unit_lb, c[0] + 1.0 + cpx, uy, unit, rp);
    }
}

/// `.wxdetailstack > .wxhourblock` (`weather-icons.js:231-256`): the `Hourly` head and the
/// compact two-column (down-first) row grid.
pub(super) fn paint_hours(b: &mut Builder, p: &Plan, facts: &WeatherDayFacts, tk: &Tokens, body: &str, rp: &mut Replay) {
    if p.hours.is_empty() { return }
    let stack = format!("{body}>{}", seg("div", &["wxdetailstack"], None, 2));
    b.push_box([p.hour_block[0], p.hour_block[1], p.hour_block[2], p.hour_block[3]], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &stack);
    let block = format!("{stack}>{}", seg("div", &["wxhourblock"], None, 0));
    // `.wxhourhead` is a flex row whose tallest item is the 48 px disclosure button
    // (`touch-radar.css:15`), so the head band is 48 px and its own 18/1.55 label is centred.
    let head_lb = lb(18.0, 1.55);
    let head_h = if p.toggle.is_some() { TOGGLE_H } else { head_lb };
    b.push_box([p.hour_block[0], p.hour_block[1], p.hour_block[2], head_h], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &format!("{block}>{}", seg("div", &["wxhourhead"], None, 0)));
    let hhead = format!("{block}>{}", seg("div", &["wxhourhead"], None, 0));
    paint_wk(b, &format!("{block}>{}>{}~t0", seg("div", &["wxhourhead"], None, 0), seg("div", &[], None, 0)), &tk.fg, SANS, 18.0, "700", head_lb, p.hour_block[0], p.hour_block[1] + (head_h - head_lb) / 2.0, "Hourly", rp);
    // `.wxhourtoggle` (`:142` overridden by `touch-radar.css:15`): `Show hourly` -> `render(true)` ->
    // `Show fewer` (`weather-icons.js:260-265`); the CONTROL is what the slot hit-tests
    // (`WeatherPopup::toggle`), the label is what it paints, 14 px inside the button's border.
    if let Some(t) = p.toggle {
        let btn = format!("{hhead}>{}", seg("button", &["wxhourtoggle"], None, 0));
        // `.wxhourtoggle` (`:142`): light block `:190`.
        let btn_bg = tk.lt.child_bg("rgba(255, 255, 255, 0.06)");
        let btn_bc = tk.lt.child_border(&tk.line_soft);
        b.push_box(t, &mk_style(&btn_bg, [1.0; 4], four(&btn_bc), [999.0; 4], "", font(MONO_VAR_STACK, 12.0, "400", 18.6)), &btn);
        let lh = glyph_h(rp, p.toggle_label, MONO_VAR_STACK, 400, 12.0);
        paint_wk(b, &format!("{btn}~t0"), &tk.fg, MONO_VAR_STACK, 12.0, "400", lh, t[0] + 1.0 + 14.0, t[1] + (t[3] - lh) / 2.0, p.toggle_label, rp);
    }
    let rows = format!("{block}>{}", seg("div", &["wxhourrows"], None, 1));
    // `.wxhourhead{margin-bottom:2px}` — the rows start 2 px below the head band.
    let top = p.hour_block[1] + head_h + 2.0;
    b.push_box([p.hour_block[0], top, p.hour_block[2], p.hour_block[3] - head_h - 2.0], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 18.0, "400", BODY_LH)), &rows);
    let n = p.hours.len();
    let down = n.div_ceil(2);
    let col_w = (p.hour_block[2] - 10.0) / 2.0;
    let (padx, pady) = p.hour_pad;
    // `.wxhourrow` has a 1 px border on every side on the wide tier (`:295`); 2*8 + 2*1 + 24 = 42,
    // the captured row height.
    let border = 1.0;
    let row_h = 2.0 * pady + 2.0 * border + p.hour_lh;
    let [c0, c1, _c2, _c3] = p.hour_cols;
    let gap = p.hour_gap;
    for (k, &idx) in p.hours.iter().enumerate() {
        let Some(h) = facts.hours.get(idx) else { continue };
        let (col, row) = (k / down, k % down);
        let x = p.hour_block[0] + col as f64 * (col_w + 10.0);
        let y = top + row as f64 * (row_h + 7.0);
        let key = format!("{rows}>{}", seg("div", &["row", "hourrow", "wxhourrow"], None, k));
        // `#popbody .hourrow` (`:295`): light block `:189` — the fill and sides 0/1/3 become
        // `var(--panel)`/`var(--line)` while the bottom rule keeps `var(--line-soft)`.
        let (bg, bc, rad, bw) = if p.wide {
            (tk.lt.child_bg("rgba(255, 255, 255, 0.025)"),
             if tk.lt.on {
                 quad(&tk.lt.child_border(&tk.line_soft), &tk.lt.child_border(&tk.line_soft), &tk.line_soft, &tk.lt.child_border(&tk.line_soft))
             } else {
                 quad(&tk.line_soft, &tk.line_soft, &tk.line_soft, &tk.line_soft)
             },
             10.0, [border; 4])
        } else {
            ("transparent".to_string(), std::array::from_fn(|_| String::new()), 0.0, [0.0, 0.0, 1.0, 0.0])
        };
        b.push_box([x, y, col_w, row_h], &mk_style(&bg, bw, bc, [rad; 4], "", font(MONO_VAR_STACK, p.hour_fs, "400", p.hour_lh)), &key);
        let ix = x + border + padx;
        let iy = y + border + pady;
        // `.wxhourtime` `var(--dim)` 650, `.wxhourtemp` `var(--fg)` 850, `.wxhourprecip` 650 and
        // right-aligned; `wxhourprecip-on` (chance >= 10 %) is the blue `#7ec4ff` (`:265-269`).
        // `#popbody .hourrow{font-family:var(--mono)}` (`:136`) — the cells inherit the MONO face
        // (only colour/weight are overridden), so their advances are whole-px mono slots.
        paint_wk(b, &format!("{key}>{}~t0", seg("span", &["wxhourtime"], None, 0)), &tk.dim, MONO_VAR_STACK, p.hour_fs, "650", p.hour_lh, ix, iy, &h.time, rp);
        let icon = format!("{key}>{}", seg("span", &["wxhouricon"], None, 1));
        // `#popbody .hourrow .wxsvg{width:1.24em;height:1.24em}` (`:139`) — 19.84 px at the wide
        // tier's 16 px row, centred in the 30 px icon track.
        let sz = lu(p.hour_fs * 1.24);
        let sx = ix + c0 + gap + (c1 - sz) / 2.0;
        b.push_box([ix + c0 + gap, iy, c1, p.hour_lh], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, p.hour_fs, "400", p.hour_lh)), &icon);
        let svg = icons::svg_style(h.code, sz as f32, facts.icon_style);
        b.push_svg([sx, iy + (p.hour_lh - sz) / 2.0, sz, sz], &svg, &format!("{icon}>{}", seg("svg", &[], None, 0)));
        paint_wk(b, &format!("{key}>{}~t0", seg("span", &["wxhourtemp"], None, 2)), &tk.fg, MONO_VAR_STACK, p.hour_fs, "850", p.hour_lh, ix + c0 + gap + c1 + gap, iy, &degree(h.temp), rp);
        let pp = h.precip_chance.filter(|v| v.is_finite()).map(|v| percent(Some(v))).unwrap_or_default();
        if !pp.is_empty() {
            let on = h.precip_chance.map(|v| v >= 10.0).unwrap_or(false);
            let cls: &[&str] = if on { &["wxhourprecip", "wxhourprecip-on"] } else { &["wxhourprecip"] };
            let color = if on { "#7ec4ff" } else { &tk.dimmer };
            // right-aligned in a MONO cell (the row inherits `var(--mono)`): whole-px advance slots
            let adv = (rp.measure_cached("0", MONO_VAR_STACK, 650, p.hour_fs as f32, 0.0).width as f64).round();
            let w = pp.chars().count() as f64 * adv;
            let right = x + col_w - border - padx;
            paint_wk(b, &format!("{key}>{}~t0", seg("span", cls, None, 3)), color, MONO_VAR_STACK, p.hour_fs, "650", p.hour_lh, right - w, iy, &pp, rp);
        }
    }
}

/// `.wxdetailstack > .wxsourcecompare.wxsourcenotes` (`weather-review-notes.js:40-46`): the
/// `Source notes` card — an 11 px mono upper-case head and one full-width `.row` per note, in the
/// order the JS pushed them. `appendWeatherSourceNotes` returns early when there is nothing to
/// say (`:39`), so an empty note list paints no card at all.
pub(super) fn paint_notes(b: &mut Builder, p: &Plan, tk: &Tokens, body: &str, rp: &mut Replay) {
    if p.notes.is_empty() { return }
    let pre = if p.hours.is_empty() { 0 } else { 1 }; // same-tag sibling index inside `.wxdetailstack`
    let stack = format!("{body}>{}", seg("div", &["wxdetailstack"], None, 2));
    let card = format!("{stack}>{}", seg("div", &["wxsourcecompare", "wxsourcenotes"], None, pre));
    let [x, y, w, h] = [p.hour_block[0], p.notes_top, p.hour_block[2], p.notes_h];
    // `.wxsourcecompare` (`:157`): 1px `var(--line-soft)`, radius 14, `overflow:hidden`;
    // `.wxsourcenotes` (`:174`) drops the fill to `rgba(255,255,255,.025)`.
    b.push_box([x, y, w, h], &mk_style("rgba(255, 255, 255, 0.025)", [1.0; 4], four(&tk.line_soft), [14.0; 4], "", font(MONO_VAR_STACK, 13.0, "400", BODY_LH)), &card);
    // `.wxsourcenotes .wxsourcehead` (`:175`): 11 px, `letter-spacing:.08em`, `text-transform:
    // uppercase`, `7px 10px`, a 1px bottom rule (`:158`).
    let head_h = 14.0 + lu(11.0 * 1.55) + 1.0;
    let head = format!("{card}>{}", seg("div", &["wxsourcehead"], None, 0));
    b.push_box([x + 1.0, y + 1.0, w - 2.0, head_h], &mk_style("transparent", [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], "", font(MONO_VAR_STACK, 11.0, "400", lu(11.0 * 1.55))), &head);
    paint_wk(b, &format!("{head}~t0"), &tk.dimmer, MONO_VAR_STACK, 11.0, "400", lu(11.0 * 1.55), x + 1.0 + 10.0, y + 1.0 + 7.0, "Source notes", rp);
    let lh = lu(13.0 * 1.25);
    let mut ry = y + 1.0 + head_h;
    for (i, lines) in p.notes.iter().enumerate() {
        let row = format!("{card}>{}", seg("div", &["row", "wxnoterow"], None, i));
        let row_h = 12.0 + lines.len() as f64 * lh;
        // `.wxsourcenotes .row` (`:176`): 13/1.25, `6px 10px`, `var(--dimmer)`.
        b.push_box([x + 1.0, ry, w - 2.0, row_h], &mk_style("transparent", [0.0; 4], four(""), [0.0; 4], "", font(MONO_VAR_STACK, 13.0, "400", lh)), &row);
        for (j, line) in lines.iter().enumerate() {
            paint_wk(b, &format!("{row}~t{j}"), &tk.dimmer, MONO_VAR_STACK, 13.0, "400", lh, x + 1.0 + 10.0, ry + 6.0 + j as f64 * lh, line, rp);
        }
        ry += row_h;
    }
}