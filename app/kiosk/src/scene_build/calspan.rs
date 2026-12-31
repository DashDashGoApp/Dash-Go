//! S3-span — the SPAN BAR PAINT SITE: 1.5.26's multi-day / all-day bars are laid out by the C5
//! port (`cal_spans` lanes, `cal_spanbar` contents + kid boxes) but were never painted, so every
//! multi-day event was invisible on the kiosk (a gap no rect gate could see: the geometry was
//! right, nothing drew it). This module is the caller that was missing.
//!
//! Frozen source (`git show v1.5.26:`):
//! * `app/ui/js/calendar-grid-rows.js:52-67` — the bar element: class `spanbar <classify>` plus
//!   `other`, `style.left = calc(c0/7*100% + 4px)`, `style.width = calc((c1-c0+1)/7*100% - 8px)`,
//!   `style.top = spanTop + lane*spanLaneStep` px, `borderLeftColor = ev.cal.color || var(--accent)`,
//!   `fillSpanBar`, and the click listener `showEventPopup(it.ev)`;
//! * `app/ui/js/calendar-span-bars.js:3-22` — `spanSegmentTime` / `fillSpanBar` (already ported in
//!   `cal_spanbar`, reused here through the plan's `kids`);
//! * `app/ui/css/dashboard/calendar.css:114-133` — `.spanbar` (`position:absolute; min-height:29px;
//!   padding:3px 6px; border-radius:4px; border-left:3px solid; background:rgba(255,255,255,0.09);
//!   overflow:hidden; display:flex; align-items:center; gap:5px; font-family:inherit;
//!   font-weight:inherit`), `.spantitle` (`flex:1 1 auto; min-width:0; -webkit-line-clamp:1`),
//!   `.spantime` (`var(--mono) 600 var(--event-time-size)`, `color:var(--dimmer)`),
//!   `.spantime-end{margin-left:auto}` (dead — see `cal_spanbar`'s docs), `.spancont{color:var(--dim)}`,
//!   and the class overrides `:130-133` (`holiday` / `pay` / `birthday` / `other`);
//! * `app/ui/css/dashboard/calendar.css:166-181` — the light-theme (`paper`/`softmorning`/`daylight`)
//!   overrides. Specificity decides which of them actually win, and it is NOT uniform:
//!   `html[data-theme=…] .spanbar` is (0,1,1) so it beats the base `.spanbar` (0,1,0) but LOSES to
//!   `.spanbar.holiday`/`.pay`/`.birthday` (0,2,0) — only the base bar turns dark-ink; only `.pay`
//!   has its own light rule (0,2,1) and `.other` its opacity (0,1,1 tie, later wins).
//!
//! ## The style is SYNTHESIZED, and why
//! The committed S2 style table has no `div.spanbar` row: the capture payload carries no multi-day
//! event, so the element never rendered (the skill's "a surface missing from a capture is not a
//! surface missing from the product"). Every declaration below is therefore written from the
//! frozen CSS with the theme's own vars (`StyleTable::vars`, set by `ThemedStyles`; the literals
//! are `fixtures/themes/basic_palette.json`'s values for an un-themed table), the same rule
//! `weeknum.rs` uses. The build still prefers a table row when one exists, so a future capture
//! that pins `.spanbar` takes over with no code change, and the fallback is reported in
//! `missing_style` (it IS a missing table row) while still painting the frozen declarations.
use serde_json::Value;

use crate::data::caltype::CalType;
use crate::layout::calendar::cal_chip::{chip_sizes, line_box, ChipSizes, EV_BORDER_L, EV_PAD_H, EV_PAD_V};
use crate::layout::calendar::cal_geom::calc_offset;
use crate::layout::calendar::cal_spanbar::{spanbar_boxes, spanbar_height, KidKind, SpanBarContent, SpanKid, SPANGAP};
use crate::layout::calendar::cal_spans::{build_span_layout, CalEvent};
use crate::layout::calendar::cal_wrap::{Run, MONO_VAR_STACK};
use crate::layout::calendar::cal_wrap_cache::WrapCache;
use crate::layout::calendar::cal_wx_geom::R;
use crate::render::Replay;
use crate::time::tz::Zone;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::keys::seg;
use super::{evuid, Builder, Rect};

/// `.spanbar` `border-radius:4px` (`calendar.css:120`).
const RADIUS: f64 = 4.0;

/// Everything the bar pass needs that the caller already owns. `roww` is the `.weekrow` content
/// width (the absolute bars' containing block), `px0` the port's x origin and `row0_top` the first
/// row's y, exactly as the cell pass uses them.
pub struct BarCtx<'a> {
    pub roww: f64,
    pub px0: f64,
    pub row0_top: f64,
    pub rh: f64,
    pub span_top: f64,
    pub lane_step: f64,
    pub tier: &'a str,
    pub vw: f64,
    pub size_offset: f64,
    /// Q3 (owner D52): the resolved calendar typography (`calendarTextFont`/`Weight`/`Size`) the
    /// bar's title and continuation slots take, exactly like every other calendar chip.
    pub cal: &'a CalType,
}

#[allow(clippy::too_many_arguments)]
pub fn paint_bars(
    b: &mut Builder,
    rows: &[Value],
    ctx: &BarCtx,
    z: &Zone,
    week0: i64,
    events: &[CalEvent],
    payload_events: &[Value],
    table: &StyleTable,
    rp: &mut Replay,
    missing: &mut Vec<String>,
    scroll_key: &str,
) {
    let sizes = chip_sizes(ctx.tier, ctx.vw, ctx.size_offset);
    let layout = build_span_layout(z, week0, rows.len(), events);
    let mut cache = WrapCache::new();
    for (ri, row) in rows.iter().enumerate() {
        let row_y = ctx.row0_top + (ri as f64) * ctx.rh;
        let mut row_cls: Vec<&str> = vec!["weekrow"];
        if row["cls"].as_str().unwrap_or("").split(' ').any(|c| c == "alt") { row_cls.push("alt"); }
        let row_key = format!("{scroll_key}>{}", seg("div", &row_cls, Some(row["id"].as_str().unwrap_or("")), ri));
        let bars = row["bars"].as_array().cloned().unwrap_or_default();
        for (j, bar) in bars.iter().enumerate() {
            // 1.5.26 draws `showEventPopup(it.ev)` from the element's own listener, so the bar's
            // event identity is the C5a span item at the same position (`calendar-grid-rows.js:52`
            // walks `wk.items` in plan order — the same walk the C5e gate anchors on).
            let uid = layout.weeks.get(ri).and_then(|wk| wk.items.get(j)).and_then(|it| {
                let c0 = bar["c0"].as_str()?.parse::<i32>().ok()?;
                (it.c0 == c0).then(|| payload_events.get(it.ev).and_then(|e| e["uid"].as_str()).unwrap_or(""))
            }).filter(|u| !u.is_empty());
            let mut cls: Vec<&str> = bar["cls"].as_str().unwrap_or("spanbar").split(' ').filter(|c| !c.is_empty()).collect();
            if cls.is_empty() { cls.push("spanbar"); }
            let bar_key = format!("{row_key}>{}", seg("div", &cls, None, j));
            // `bar.dataset.c0` (`calendar-grid-rows.js:59`) in the native key: the tap needs the
            // bar's first covered day to name the date, and the uid mark must stay LAST (its hex
            // runs to the segment end). `~c0` before `~e…`.
            let c0 = bar["c0"].as_str().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            let bar_clean = format!("{bar_key}~c{c0}");
            let bar_own = evuid::mark(&bar_clean, uid);
            let content = parse_content(bar["kids"].as_array().map(Vec::as_slice).unwrap_or(&[]));
            let rect = bar_rect(bar, row_y, ctx.roww, ctx.px0, ctx.span_top, ctx.lane_step, &sizes);
            let st = bar_style(table, &bar_key, &cls, bar["blc"].as_str().unwrap_or(""), ctx.cal, &sizes, missing);
            b.push_box(rect, &st, &bar_own);
            // `.spanbar{overflow:hidden}` clips every kid at the bar's PADDING box.
            // (The padding is INSIDE it: a narrower clip cut the last character of a trailing end time.)
            let pad = [rect[0] + EV_BORDER_L, rect[1], (rect[2] - EV_BORDER_L).max(0.0), rect[3]];
            b.push_clip(pad);
            let r = R { x: rect[0], y: rect[1], w: rect[2], h: rect[3] };
            let mut natural = |text: &str, kind: KidKind| -> f64 { natural_w(text, kind, &sizes, ctx.cal, rp, &mut cache) };
            let boxes = spanbar_boxes(r, &content, &sizes, &mut natural);
            let kids: &[SpanKid] = match &content { SpanBarContent::Kids(k) => k.as_slice(), SpanBarContent::Plain(_) => &[] };
            // The plain-text fallback is an ANONYMOUS flex item: no element child, so no kid key.
            if kids.is_empty() {
                if let SpanBarContent::Plain(text) = &content {
                    let (_, br) = boxes[0];
                    let tst = text_style(&st, KidKind::Title, &sizes, ctx.cal, table);
                    b.push_text([br.x, br.y, br.w.max(1.0), br.h], text, &tst, rp, &bar_own);
                }
                b.pop_clip();
                continue;
            }
            for (ki, (k, (_, kr))) in kids.iter().zip(boxes.iter()).enumerate() {
                let kid_cls: Vec<&str> = k.cls.split(' ').collect();
                let kid_key = format!("{bar_clean}>{}", seg("span", &kid_cls, None, ki));
                let kid_own = evuid::mark(&kid_key, uid);
                let tst = text_style(&st, k.kind, &sizes, ctx.cal, table);
                // `.spantitle{overflow:hidden}` (plus its clamp-1): the run is cut at its own box,
                // never spilling into the trailing time chip.
                if k.kind == KidKind::Title {
                    b.push_clip([kr.x, kr.y, kr.w.max(0.0), kr.h]);
                    b.push_text([kr.x, kr.y, kr.w.max(1.0), kr.h], &k.text, &tst, rp, &kid_own);
                    b.pop_clip();
                } else {
                    b.push_text([kr.x, kr.y, kr.w.max(1.0), kr.h], &k.text, &tst, rp, &kid_own);
                }
            }
            b.pop_clip();
        }
    }
}

/// The row's span bars as `fit_calendar` measures them — the same geometry [`bar_rect`] paints:
/// the plan's row-relative `top` string snapped to its lane, and the tier's span-bar height.
pub fn bar_measures(row: &Value, span_top: f64, lane_step: f64, tier: &str, vw: f64, size_offset: f64) -> Vec<crate::layout::calendar::cal_fit::BarMeasure> {
    let height = spanbar_height(&chip_sizes(tier, vw, size_offset));
    row["bars"].as_array().map(|bs| bs.iter().filter_map(|b| {
        let c0 = b["c0"].as_str()?.parse().ok()?;
        let c1 = b["c1"].as_str()?.parse().ok()?;
        let top_px: f64 = b["top"].as_str()?.strip_suffix("px")?.parse().ok()?;
        let lane = ((top_px - span_top) / lane_step).round();
        Some(crate::layout::calendar::cal_fit::BarMeasure { c0, c1, top: span_top + lane * lane_step, height })
    }).collect()).unwrap_or_default()
}

/// The bar's border box: `left = calc(c0/7*100% + 4px)`, `width = calc((c1-c0+1)/7*100% - 8px)`,
/// `top = spanTop + lane*laneStep` (the plan's own `top` string), height from `cal_spanbar`.
fn bar_rect(bar: &Value, row_y: f64, roww: f64, px0: f64, span_top: f64, lane_step: f64, sizes: &ChipSizes) -> Rect {
    let c0 = bar["c0"].as_str().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let c1 = bar["c1"].as_str().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
    let lane = bar["top"].as_str().and_then(|s| s.strip_suffix("px")).and_then(|s| s.parse::<f64>().ok())
        .map(|t| ((t - span_top) / lane_step).round()).unwrap_or(0.0);
    let x = px0 + calc_offset(c0 as f64 / 7.0 * 100.0, roww, 4.0);
    let w = calc_offset((c1 - c0 + 1) as f64 / 7.0 * 100.0, roww, -8.0);
    [x, row_y + span_top + lane * lane_step, w, spanbar_height(sizes)]
}

/// The plan's `kids` strings back to the C5e content model: `"<cls>:<text>"` per element child, or
/// the single `"txt:<fallback>"` row `content_kids_strings` writes for the textContent branch.
fn parse_content(kids: &[Value]) -> SpanBarContent {
    let strs: Vec<&str> = kids.iter().filter_map(Value::as_str).collect();
    if let Some(rest) = strs.first().and_then(|s| s.strip_prefix("txt:")) {
        return SpanBarContent::Plain(rest.to_string());
    }
    let mut out = Vec::with_capacity(strs.len());
    for s in strs {
        let (cls, text) = s.split_once(':').unwrap_or((s, ""));
        let kind = if cls.contains("spantime-start") {
            KidKind::TimeStart
        } else if cls.contains("spantime-end") {
            KidKind::TimeEnd
        } else if cls == "spantitle" {
            KidKind::Title
        } else {
            KidKind::Cont
        };
        let cls: &'static str = match cls {
            "spancont" => "spancont",
            "spantime spantime-start" => "spantime spantime-start",
            "spantime spantime-end" => "spantime spantime-end",
            _ => "spantitle",
        };
        out.push(SpanKid { kind, cls, text: text.to_string() });
    }
    SpanBarContent::Kids(out)
}

/// The WebKit-visible natural width of one text slot — the SAME two models the C5e gate proves:
/// mono times on whole-px hinted advances (`Run::time`), sans title/continuation on the per-glyph
/// quantized pen (`WrapCache::pen`, `references/text-width-and-collation.md`).
///
/// Q3 (owner D52): the title and continuation slots take the resolved calendar typography
/// (`calendarTextFont` stack, `calendarTextWeight`, and — for `.spantitle` only — the Q1-shrunk
/// title size). `.spancont` inherits the bar's own size, which the media query never touches.
fn natural_w(text: &str, kind: KidKind, sizes: &ChipSizes, cal: &CalType, rp: &mut Replay, cache: &mut WrapCache) -> f64 {
    let mut m = |s: &str, st: &str, w: u32, p: f32, l: f32| rp.measure_cached(s, st, w, p, l).width as f64;
    match kind {
        KidKind::TimeStart | KidKind::TimeEnd => Run::time(text, sizes.time).width_cached(&mut m, cache),
        KidKind::Title => cache.pen(text, cal.stack, cal.weight, sizes.etitle as f32, 0.0, text.chars().count(), &mut m),
        _ => cache.pen(text, cal.stack, cal.weight, sizes.title as f32, 0.0, text.chars().count(), &mut m),
    }
}

/// F25-6: the ONE light-theme predicate (`visual::theme_ink::light_theme`, the same list
/// `calchip_pay`/`calbirthday`/`weeknum`/the popup painters use).
use crate::visual::theme_ink::light_theme as light;

fn tok(table: &StyleTable, var: &str, basic: &str) -> String {
    table.vars.get(var).cloned().unwrap_or_else(|| basic.to_string())
}

/// The bar's box style: the S2 row when the table has one, else the frozen CSS declarations.
fn bar_style(table: &StyleTable, key: &str, cls: &[&str], blc: &str, cal: &CalType, sizes: &ChipSizes, missing: &mut Vec<String>) -> PaintStyle {
    if let Ok(s) = table.for_owner(key) {
        let mut s = s.clone();
        if !blc.is_empty() && !blc.contains("var(") { s.border_color[3] = blc.to_string(); }
        // Q3: `.spanbar` declares `font-family/weight: var(--dash-calendar-event-*)` (`:115`);
        // 1.5.26's later `font-family/weight:inherit` (`:120`) shadowed them.
        s.font.family = cal.stack.to_string();
        s.font.weight = cal.weight.to_string();
        return s;
    }
    // Report the missing table row by its SIGNATURE, once: the class order differs per bar
    // (`div.holiday.spanbar` vs `div.spanbar`), so owner keys would pile up 12 near-duplicates.
    if !missing.iter().any(|m| m == "div.spanbar") { missing.push("div.spanbar".to_string()); }
    let lt = light(&table.theme);
    let holiday = cls.contains(&"holiday");
    let pay = cls.contains(&"pay");
    let birthday = cls.contains(&"birthday");
    let other = cls.contains(&"other");
    let accent = tok(table, "--accent", "rgb(143, 196, 166)");
    let today = tok(table, "--today", "rgb(217, 192, 116)");
    let pay_c = tok(table, "--pay", "rgb(205, 167, 106)");
    let fg = tok(table, "--fg", "rgb(232, 232, 234)");
    let (bg, color, border) = if pay {
        // `.spanbar.pay` (:131 dark, :178-181 light — the light rule is (0,2,1) and wins).
        if lt { ("rgba(147, 102, 20, 0.165)".into(), "rgb(77, 53, 16)".into(), pay_c) } else { ("rgba(154, 143, 176, 0.2)".into(), "rgb(215, 201, 235)".into(), pay_c) }
    } else if birthday {
        // `.spanbar.birthday` (:133; light :181). Dark keeps `color:inherit` → body fg.
        if lt { ("rgba(166, 106, 18, 0.125)".into(), "rgb(73, 54, 19)".into(), today) } else { ("rgba(217, 192, 116, 0.16)".into(), fg, today) }
    } else if holiday {
        // `.spanbar.holiday` (:130) — (0,2,0), so the light base rule does NOT reach it.
        ("rgba(139, 180, 212, 0.18)".into(), fg, tok(table, "--sat", "rgb(139, 180, 212)"))
    } else if lt {
        ("rgba(20, 28, 34, 0.088)".into(), fg, accent)
    } else {
        ("rgba(255, 255, 255, 0.09)".into(), fg, accent)
    };
    // `style.borderLeftColor = ev.cal.color || "var(--accent)"` — the inline declaration beats
    // every class rule, so the event's own colour wins whenever it is a real one.
    let left = if !blc.is_empty() && !blc.contains("var(") { blc.to_string() } else { border };
    PaintStyle {
        sig: String::new(), tag: "div".into(), classes: cls.iter().map(|c| c.to_string()).collect(),
        background_color: bg, background_image: String::new(), color, opacity: if other { if lt { 0.58 } else { 0.4 } } else { 1.0 },
        border_width: [0.0, 0.0, 0.0, EV_BORDER_L], border_style: std::array::from_fn(|_| "solid".into()), border_color: std::array::from_fn(|_| left.clone()),
        border_radius: [RADIUS; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: FontStyle { family: cal.stack.to_string(), size: sizes.title, weight: cal.weight.to_string(), style: "normal".into(), letter_spacing: 0.0, line_height: "1.18".into(), text_transform: "none".into(), text_align: "start".into(), white_space: "normal".into(), text_overflow: "clip".into() },
        padding: [EV_PAD_V, EV_PAD_H, EV_PAD_V, EV_PAD_H], visibility: "visible".into(), display: "flex".into(),
    }
}

/// One kid's text run: `.spantitle`/`.spancont` take the resolved calendar typography (family,
/// weight — Q3, owner D52 — and `.spantitle`'s Q1-shrunk size), the times are `var(--mono) 600` at
/// `--event-time-size` in `color:var(--dimmer)`, `.spancont` is `color:var(--dim)`
/// (`calendar.css:126-128`).
fn text_style(bar: &PaintStyle, kind: KidKind, sizes: &ChipSizes, cal: &CalType, table: &StyleTable) -> PaintStyle {
    let refine = match kind {
        KidKind::TimeStart | KidKind::TimeEnd => (MONO_VAR_STACK.to_string(), sizes.time, 600u32, tok(table, "--dimmer", "rgb(90, 90, 98)")),
        KidKind::Cont => (cal.stack.to_string(), sizes.title, cal.weight, tok(table, "--dim", "rgb(138, 138, 147)")),
        KidKind::Title => (cal.stack.to_string(), sizes.etitle, cal.weight, bar.color.clone()),
        _ => (cal.stack.to_string(), sizes.title, cal.weight, bar.color.clone()),
    };
    let (family, size, weight, color) = refine;
    PaintStyle {
        sig: String::new(), tag: "span".into(), classes: Vec::new(),
        background_color: "rgba(0, 0, 0, 0)".into(), background_image: String::new(),
        color, opacity: bar.opacity,
        border_width: [0.0; 4], border_style: std::array::from_fn(|_| "none".into()), border_color: std::array::from_fn(|_| String::new()),
        border_radius: [0.0; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: FontStyle {
            family, size, weight: weight.to_string(), style: "normal".into(), letter_spacing: 0.0,
            line_height: "1.18".into(), text_transform: "none".into(), text_align: "start".into(),
            white_space: "normal".into(), text_overflow: "clip".into(),
        },
        padding: [0.0; 4], visibility: "visible".into(), display: "inline".into(),
    }
}

/// The `.spanbar` flex `gap` re-exported for the gate (`calendar.css:119`).
pub const GAP: f64 = SPANGAP;
/// `.spantitle`'s one-line box height (`line_height:1.18`, `calendar.css:124`); Q1 shrinks it at
/// ≤1500 px exactly like `.ev .etitle`.
pub fn title_line(sizes: &ChipSizes) -> f64 { line_box(sizes.etitle) }
