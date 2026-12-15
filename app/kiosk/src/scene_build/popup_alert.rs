//! R7 — the WEATHER ALERT popup: `showAlertPopup` (`app/ui/js/settings-alerts.js:141-160`) draws it
//! in the GENERIC `#pop` shell, the one surface in the popup family with NO mode class:
//! `setPopupMode("")` (`:142`) strips every mode class, so all of `#pop`'s own rules apply —
//! `max-width:560px; width:88%; max-height:82vh` + `18px 20px 14px` head padding + a 26 px title
//! (`dashboard/popups-alerts-maps.css:11-40`), not the event popup's compact re-statement.
//!
//! Content is three DOM pieces (`:143-159`):
//! * `#poptitle` = `a.event`;
//! * `#popwhen` holds ONE `span.wstart` whose text is `Severity + fmtUntil(a.ends)` — so the only
//!   place the severity reaches the popup is that word, and the run's OWNER is the span, not
//!   `#popwhen` (the capture joins on `span.wstart[0]~t0`);
//! * `#popbody`: an optional `div.row` (`Area` / `a.area`, the flex row with a 1 px bottom rule),
//!   then a bare `div` with `margin-top:10px; white-space:pre-wrap` carrying
//!   `headline \n\n desc \n\n instruction` trimmed, or `No details provided.`
//!
//! The pre-wrap tail is the interesting part: blank lines are LINE BOXES (27 px each at 18/1.55),
//! so a headline + description + instruction paints six boxes with four of them inked. The capture
//! is the witness (`fixtures/visual/scenes/alert{,2}_1920x1080.json`, R7).
//!
//! Pure BUILDER: no trigger. The tab/banner that reaches this popup on the device (`#alerttab`,
//! `#alertbar`) is NOT built — see [`crate::kiosk::alertpop`] for the seam and the named gap.
use std::sync::Arc;

use crate::layout::calendar::cal_head::WEEKDAY_SHORT;
use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::time::civil::{days_from_civil, weekday_of_epoch_day};
use crate::time::tz::Zone;
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};

use super::popup_event::SANS;
use super::paint::wrap_lines;
use super::keys::seg;
use super::Builder;

/// `Intl` short month names at `en-US` (`FMT.popDay`).
const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// `#popbody` 18 px / 1.55 -> a 27 px line box (27.9 FLOORED; the event chunk's whole-px rule).
const BODY_LH: f64 = 27.0;
/// `#poptitle` 26 px / 1.25 -> 32 px (32.5 FLOORED).
const TITLE_LH: f64 = 32.0;
/// `#poptop`'s close button: 46x46 with `margin:-4px -4px 0 0`, so it adds 42 px to the flex line.
const CLOSE_SIDE: f64 = 46.0;

/// One active NWS alert, the object `showAlertPopup` receives (`activeAlerts`,
/// `settings-alerts.js:12-31`; [`crate::data::alerts`] is the typed source).
#[derive(Default, Clone, Debug)]
pub struct AlertFacts {
    pub event: String,
    pub severity: String, // lower-cased rank name ("extreme".."minor"/"unknown")
    pub area: String,
    pub headline: String,
    pub desc: String,
    pub instruction: String,
    pub ends_ms: Option<i64>,
}

/// The built overlay: paint items in paint order plus the rects read back off them.
pub struct AlertPopup {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],        // `#pop` border box — the slot's tap-outside test
    pub close: Option<[f64; 4]>, // `#popclose` — the slot's dismiss control
    pub boxes: usize,
    pub runs: usize,
}

const PANEL_KEY: &str = "div#pop[0]";
const CLOSE_KEY: &str = "button#popclose[0]";

/// Build the alert-popup overlay into `base`'s viewport. `zone` formats `ends` for the `#popwhen`
/// line exactly as `fmtUntil` does, including the `FMT.popDay` prefix for a later day.
pub fn build_popup_alert(f: &AlertFacts, now_ms: i64, zone: &Zone, table: &StyleTable, base: &Scene, rp: &mut Replay) -> AlertPopup {
    let (vw, vh, body) = frame_of(base, table);
    let p = geometry(vw);
    let g = layout(&p, vh, f, now_ms, zone, rp);
    let panel_x = (vw - p.w) * 0.5;
    let panel_y = (vh - g.total_h) * 0.5;
    let tk = Tokens::of(table);

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body}>{}", seg("div", &["show"], Some("scrim"), 7));
    let panel = format!("{pop}>{}", seg("div", &[], Some("pop"), 0));
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    // `#scrim` rgba(0,0,0,.7) (`popups-alerts-maps.css:3-7`); `#pop` paints the panel over `--bg`
    // with a 1 px `--line` border, 14 px radius, `0 16px 60px rgba(0,0,0,.48)` (`:11-20`).
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, p.w, g.total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    // `#pophead`: `18px 20px 14px`, 1 px bottom `--line-soft`, `0 8px 18px rgba(0,0,0,.14)` (`:25-30`).
    b.push_clip([panel_x + 1.0, panel_y + 1.0, p.w - 2.0, g.total_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    // FX88: the panel clips the head to its 14 px top corners; the painter clips square, so the head
    // carries the inner radius (14 - 1 px border) and the arc lands where WebKit clips it.
    b.push_box([panel_x + 1.0, head_y, p.w - 2.0, g.head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [13.0, 13.0, 0.0, 0.0], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let text_x = panel_x + 1.0 + p.hpad;
    // `#poptitle` 26 px / 1.25 / 700 (`:35`), wrapped with `overflow-wrap:anywhere`.
    for (i, line) in g.title.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        run(&mut b, &key, &tk.fg, SANS, 26.0, 700, TITLE_LH, text_x, head_y + p.htop + i as f64 * TITLE_LH, line, rp);
    }
    // `#popclose`: 46x46, `margin:-4px -4px 0 0`, `border-radius:999px`, 22 px glyph (`:145-152`).
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [panel_x + p.w - 1.0 - p.hpad - CLOSE_SIDE + 4.0, head_y + p.htop - 4.0, CLOSE_SIDE, CLOSE_SIDE];
    let close_bg = tk.lt.close_bg();
    let close_line = tk.lt.child_border(&tk.line_soft);
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    paint_close_glyph(&mut b, &close, close_r, &tk, rp);
    // `#popwhen`: mono 19 px, `margin-top:8px`, column flex `gap:3px`; `.wstart` is `--accent`
    // (`:36-37`). One line here, owned by the SPAN (`:143-145`).
    let when_y = head_y + p.htop + g.top_h + 8.0;
    let when = format!("{head}>{}>{}~t0", seg("div", &[], Some("popwhen"), 1), seg("span", &["wstart"], None, 0));
    run(&mut b, &when, &tk.accent, MONO_VAR_STACK, 19.0, 400, g.when_lh, text_x, when_y, &g.when_text, rp);
    b.pop_clip();

    // `#popbody`: `18px 24px 24px`, 18 px / 1.55, `--dim`, `white-space:pre-wrap` (`:39`); it paints
    // no box of its own.
    b.push_clip([panel_x + 1.0, head_y + g.head_h, p.w - 2.0, (g.total_h - 2.0 - g.head_h).max(0.0)]);
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    let ox = panel_x + 1.0 + p.bpad;
    let inner_w = p.w - 2.0 - 2.0 * p.bpad;
    let mut y = head_y + g.head_h + p.btop;
    let mut div_i = 0usize;
    if let Some((left, right)) = &g.row {
        // `#popbody .row`: flex `space-between`, `padding:7px 0`, 1 px bottom `--line-soft`; the
        // first span is `--dim`, the value keeps the row's `--fg` (`:40,46`).
        let row_key = format!("{body_key}>{}", seg("div", &["row"], None, div_i));
        div_i += 1;
        b.push_box([ox, y, inner_w, g.row_h], &mk_style("rgba(0, 0, 0, 0)", [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], "", plain.clone()), &row_key);
        let line_y = y + 7.0;
        run(&mut b, &format!("{row_key}>{}~t0", seg("span", &[], None, 0)), &tk.dim, SANS, 18.0, 400, BODY_LH, ox, line_y, left, rp);
        let w = measure(rp, right, SANS, 400, 18.0);
        run(&mut b, &format!("{row_key}>{}~t0", seg("span", &[], None, 1)), &tk.fg, SANS, 18.0, 400, BODY_LH, ox + inner_w - w, line_y, right, rp);
        y += g.row_h;
    }
    // The injected detail div: `marginTop:10px`, `whiteSpace:pre-wrap` (`:151-155`).
    let tail_key = format!("{body_key}>{}", seg("div", &[], None, div_i));
    for (i, line) in g.lines.iter().enumerate() {
        if let Some(text) = line {
            run(&mut b, &format!("{tail_key}~t{i}"), &tk.dim, SANS, 18.0, 400, BODY_LH, ox, y + 10.0 + i as f64 * BODY_LH, text, rp);
        }
    }
    b.pop_clip();

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    let panel = box_rect(&items, PANEL_KEY).unwrap_or([panel_x, panel_y, p.w, g.total_h]);
    AlertPopup { close: box_rect(&items, CLOSE_KEY), items, panel, boxes, runs }
}

/// `#pop`'s width is `min(88vw,560px)` and — unlike the event/weather popups — NO tier re-declares
/// its paddings, so the 1920 and 1024 captures share one box model (`popups-alerts-maps.css:11-40`).
struct Geom { w: f64, hpad: f64, htop: f64, hbot: f64, bpad: f64, btop: f64, bbot: f64 }

fn geometry(vw: f64) -> Geom {
    Geom { w: (0.88 * vw).min(560.0), hpad: 20.0, htop: 18.0, hbot: 14.0, bpad: 24.0, btop: 18.0, bbot: 24.0 }
}

/// The painted layout, computed before any item exists so the height and the paint cannot drift.
struct Layout {
    title: Vec<String>, when_text: String, when_lh: f64, top_h: f64, head_h: f64,
    row: Option<(String, String)>, row_h: f64, lines: Vec<Option<String>>, total_h: f64,
}

fn layout(p: &Geom, vh: f64, f: &AlertFacts, now_ms: i64, zone: &Zone, rp: &mut Replay) -> Layout {
    let title_avail = (p.w - 2.0 - 2.0 * p.hpad - CLOSE_SIDE - 16.0).max(40.0);
    let mut title = wrap_lines(&title_text(f), title_avail, &mut |s| measure(rp, s, SANS, 700, 26.0));
    if title.is_empty() {
        title.push(title_text(f));
    }
    // `#poptop` is `align-items:flex-start`, so its height is the taller of the title block and the
    // close button's own contribution (46 - the 4 px negative top margin = 42).
    let top_h = (title.len() as f64 * TITLE_LH).max(CLOSE_SIDE - 4.0);
    // `#popwhen` has no `line-height`, so its box is WebKit's `line-height:normal` for DM Mono at
    // 19 px: round(ascent)+round(descent)+round(line_gap) (`layout/sidebar_geom.rs:56`).
    let when_lh = normal_box(mono_metrics(rp, 19.0));
    let head_h = p.htop + top_h + 8.0 + when_lh + p.hbot + 1.0;

    let row = (!f.area.is_empty()).then(|| ("Area".to_string(), f.area.clone()));
    // `.row` = 7 + line box + 7 + the 1 px bottom rule (`:40`).
    let row_h = 2.0 * 7.0 + BODY_LH + 1.0;
    let inner_w = p.w - 2.0 - 2.0 * p.bpad;
    let lines = tail_lines(f, inner_w, rp);
    let mut body_h = p.btop + lines.len() as f64 * BODY_LH + p.bbot;
    if row.is_some() {
        body_h += row_h;
    }
    body_h += 10.0; // the detail div's own `margin-top` (blocked from collapsing by the padding)
    let total_h = (2.0 + head_h + body_h).min(0.82 * vh);
    Layout { title, when_text: when_text(f, now_ms, zone), when_lh, top_h, head_h, row, row_h, lines, total_h }
}

/// `#poptitle` text: `a.event`, with the JS's own fallback for an empty event.
fn title_text(f: &AlertFacts) -> String {
    if f.event.is_empty() { "Weather Alert".to_string() } else { f.event.clone() }
}

/// `Severity.charAt(0).toUpperCase()+slice(1) + fmtUntil(a.ends)` (`:143-145`), where
/// `fmtUntil` = `" · until " + (sameDay(ends, now) ? "" : FMT.popDay + " ") + FMT.time`
/// (`settings-alerts.js:56-60`).
fn when_text(f: &AlertFacts, now_ms: i64, z: &Zone) -> String {
    let sev = &f.severity;
    let mut label = String::new();
    if let Some(c) = sev.chars().next() {
        label.extend(c.to_uppercase());
        label.push_str(&sev[c.len_utf8()..]);
    }
    format!("{label}{}", fmt_until(f.ends_ms, now_ms, z))
}

/// `fmtUntil(ends)` (`settings-alerts.js:56-60`): `" \u{b7} until "` + the `FMT.popDay` day prefix
/// (only when `ends` is not the same local day as `now`) + `FMT.time`. Shared with the banner/tab
/// painter (`scene_build::alertbar`), which appends the same suffix to an upper-cased event name
/// (`:117`) — one implementation, so the bar and the popup can never disagree about the time.
pub(crate) fn fmt_until(ends_ms: Option<i64>, now_ms: i64, z: &Zone) -> String {
    let Some(ends) = ends_ms else { return String::new() };
    let day = if same_day(z, ends, now_ms) { String::new() } else { format!("{} ", pop_day(z, ends)) };
    format!(" \u{b7} until {day}{}", clock(z, ends))
}

/// `(a.headline ? a.headline+"\n\n" : "") + (a.desc||"") + (a.instruction ? "\n\n"+instr : "")`,
/// trimmed, or the JS's `No details provided.` (`:147-154`). Each paragraph wraps at the body
/// width; a blank `\n` paragraph is a LINE BOX with no ink (pre-wrap).
fn tail_lines(f: &AlertFacts, width: f64, rp: &mut Replay) -> Vec<Option<String>> {
    let mut raw = String::new();
    if !f.headline.is_empty() {
        raw.push_str(&f.headline);
        raw.push_str("\n\n");
    }
    raw.push_str(&f.desc);
    if !f.instruction.is_empty() {
        raw.push_str("\n\n");
        raw.push_str(&f.instruction);
    }
    let txt = raw.trim();
    if txt.is_empty() {
        return vec![Some("No details provided.".to_string())];
    }
    let mut out = Vec::new();
    for para in txt.split('\n') {
        if para.trim().is_empty() {
            out.push(None);
        } else {
            for line in wrap_lines(para, width, &mut |s| measure(rp, s, SANS, 400, 18.0)) {
                out.push(Some(line));
            }
        }
    }
    out
}

fn pop_day(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    let dow = weekday_of_epoch_day(days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
    format!("{}, {} {}", WEEKDAY_SHORT[dow], MONTHS_SHORT[l.month as usize - 1], l.day)
}
fn clock(z: &Zone, ms: i64) -> String {
    let l = z.local(ms);
    format!("{:02}:{:02}", l.hour, l.min)
}
fn same_day(z: &Zone, a: i64, b: i64) -> bool {
    let (x, y) = (z.local(a), z.local(b));
    (x.year, x.month, x.day) == (y.year, y.month, y.day)
}

/// One text run on a `line_h` line box at `line_top`: `paint_run_style`'s half-leading rule, which
/// reproduces WebKit's baseline for a run whose box is the face's own metrics.
#[allow(clippy::too_many_arguments)]
fn run(b: &mut Builder, key: &str, color: &str, family: &str, size: f64, weight: u32, line_h: f64, x: f64, line_top: f64, text: &str, rp: &mut Replay) {
    let st = mk_style(color, [0.0; 4], four(""), [0.0; 4], "", font(family, size, &weight.to_string(), line_h));
    let m = rp.measure_cached(text, family, weight, size as f32, 0.0);
    let gh = (m.ascent + m.descent) as f64;
    let y = line_top + (line_h - gh) / 2.0;
    b.push_text([x, y, (m.width as f64).max(1.0), gh.max(1.0)], text, &st, rp, key);
}

/// `#popclose`'s `×`: `inline-flex` centred in the 46 px box (1 px border each side), 22 px glyph.
fn paint_close_glyph(b: &mut Builder, key: &str, r: [f64; 4], tk: &Tokens, rp: &mut Replay) {
    let m = rp.measure_cached("\u{d7}", "Sans", 400, 22.0, 0.0);
    let (gw, gh) = (m.width as f64, (m.ascent + m.descent) as f64);
    let x = r[0] + 1.0 + (r[2] - 2.0 - gw) / 2.0;
    let y = r[1] + 1.0 + (r[3] - 2.0 - gh) / 2.0;
    let st = mk_style(&tk.dim, [0.0; 4], four(""), [0.0; 4], "", font("Sans", 22.0, "400", 22.0));
    b.push_text([x, y, gw.max(1.0), gh.max(1.0)], "\u{d7}", &st, rp, &format!("{key}~t0"));
}

fn measure(rp: &mut Replay, text: &str, family: &str, weight: u32, px: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, 0.0).width as f64
}

fn mono_metrics(rp: &mut Replay, px: f64) -> (f32, f32, f32) {
    let m = rp.measure_cached("0", MONO_VAR_STACK, 400, px as f32, 0.0);
    (m.ascent, m.descent, m.line_gap)
}
/// `line-height:normal` box: `round(ascent)+round(descent)+round(line_gap)` (`sidebar_geom.rs:56`).
fn normal_box(m: (f32, f32, f32)) -> f64 {
    m.0.round() as f64 + m.1.round() as f64 + m.2.round() as f64
}

pub(crate) fn frame_of(base: &Scene, table: &StyleTable) -> (f64, f64, String) {
    for it in &base.items {
        let (Some(owner), Kind::Box(bx)) = (&it.owner, &it.kind) else { continue };
        if owner.ends_with(">body[0]") {
            return (bx.r[2] as f64, bx.r[3] as f64, owner.clone());
        }
    }
    (table.viewport[0] as f64, table.viewport[1] as f64, "html[0]>body[0]".to_string())
}

fn box_rect(items: &[Arc<Item>], suffix: &str) -> Option<[f64; 4]> {
    let want = format!(">{suffix}");
    items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.ends_with(&want) {
            return None;
        }
        if let Kind::Box(bx) = &it.kind {
            let r = [bx.r[0] as f64, bx.r[1] as f64, bx.r[2] as f64, bx.r[3] as f64];
            return (r[2] > 0.0 && r[3] > 0.0).then_some(r);
        }
        None
    })
}

/// Theme custom properties (`StyleTable::vars`) with the basic-palette literals as fallback.
struct Tokens { panel: String, fg: String, dim: String, line: String, line_soft: String, accent: String, lt: super::popup_light::Light }

impl Tokens {
    fn of(t: &StyleTable) -> Tokens {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Tokens {
            // `#pop`/`#pophead`: `linear-gradient(var(--panel),var(--panel)),var(--bg)`
            // (`popups-alerts-maps.css:11-13,26-29`) — OPAQUE by construction, so the raw wash the
            // theme table carries is flattened over `--bg` (`popup_tint::flat_panel`).
            panel: super::popup_tint::flat_panel(&g("--bg", "rgb(10, 10, 13)"), &g("--panel", "rgb(10, 10, 13)")),
            fg: g("--fg", "rgb(232, 232, 234)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
            line: g("--line", "rgb(67, 69, 79)"),
            line_soft: g("--line-soft", "rgb(48, 50, 57)"),
            accent: g("--accent", "rgb(127, 214, 168)"),
            lt: super::popup_light::Light::of(t),
        }
    }
}

fn four(s: &str) -> [String; 4] { std::array::from_fn(|_| s.to_string()) }
fn quad(a: &str, b: &str, c: &str, d: &str) -> [String; 4] { [a.into(), b.into(), c.into(), d.into()] }

fn font(family: &str, size: f64, weight: &str, line_h: f64) -> FontStyle {
    FontStyle {
        family: family.into(), size, weight: weight.into(), style: "normal".into(), letter_spacing: 0.0,
        line_height: format!("{line_h}").into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: "nowrap".into(), text_overflow: "clip".into(),
    }
}

fn mk_style(bg: &str, bw: [f64; 4], bc: [String; 4], rad: [f64; 4], shadow: &str, f: FontStyle) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: bg.into(), opacity: 1.0,
        border_width: bw, border_color: bc, border_radius: rad, box_shadow: shadow.into(),
        border_style: bw.map(|w| if w > 0.0 { "solid".into() } else { "none".into() }),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
