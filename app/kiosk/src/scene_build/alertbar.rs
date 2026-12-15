//! R7-alertbar — the `#alertbar` BANNER and `#alerttab` docked corner TAB, the two triggers the
//! merged alert popup (`scene_build::popup_alert`) was missing.
//!
//! ## What 1.5.26 paints (`app/ui/css/dashboard/weather-alerts.css`, frozen v1.5.26)
//! * Both are `position:fixed;top:0;z-index:15` children of `<body>`, mounted BEFORE `#app`
//!   (`app/index.html:19-20`: `#nightdim[0]`, `#alertbar[1]`, `#alerttab[2]`) — so they paint OVER
//!   the page background and the dashboard, which is why the bar covers the calendar header and
//!   why the tab sits in the top-right corner next to the clock's year.
//! * `#alertbar` (`:4-22`): `left:0;right:0` => the viewport width, `padding:10px 20px`,
//!   `font:var(--sans) 23px/1.16 700`, `letter-spacing:.04em`, `color:#fff`, a flex row
//!   (`align-items:flex-start;gap:14px`) of `.abtxt` (`flex:1;min-width:0`, two-line
//!   `-webkit-line-clamp` with `text-overflow:clip`) and `.abdock` (`flex:none`, `padding:5px 14px`,
//!   1 px `rgba(255,255,255,.45)` border, 7 px radius, `font 15px 700`, `letter-spacing:.05em`).
//!   The HIDE button is a BUTTON, so WebKit's UA sheet gives it `line-height:normal`, not the
//!   inherited `1.16` — that one rule is the difference between a 29 and a 30 px button, and the
//!   capture settles it (30).
//! * `#alerttab` (`:26-33`): `top:0;right:0`, `padding:3px 7px 4px 9px`, `radius 0 0 0 9px`,
//!   `font 11px/1.2 800`, `letter-spacing:.055em`, 1 px bottom+left `rgba(255,255,255,.42)`,
//!   `max-width:78px`, `nowrap` + `text-overflow:ellipsis`.
//! * Severity classes (`:35-42`) are the ONLY source of the background: extreme `#a3122a`, severe
//!   `#b3401f`, moderate `#9a6b14`, minor/unknown `#5d5a2a` with `color:#f4f0d8`. On the lite-class
//!   profiles an Extreme banner is re-painted `#b81732` with an inset 2 px white ring INSTEAD of the
//!   outer drop shadow (`dashboard/popups-alerts-maps.css:227-236`), which is also where the
//!   `alertpulse` opacity loop (`weather-alerts.css:35,39,52`) stops.
//! * The resting frame is the capture's: one SEVERE alert (no animation at all — `alertpulse` is
//!   Extreme-only), so `fixtures/visual/scenes/alertbar_1920x1080.json` is deterministic without
//!   any override; the tab unit is the same alert DOCKED.
//!
//! ## The display-mode state machine (`settings-alerts.js:72-78`) is a PURE function
//! [`display_mode`], ported line for line, with the JS quirks recorded: `alertsMutedUntil||0`,
//! `alertsDockedRank||0`, and the `_test` PREVIEW bypass that ignores BOTH the mute and the dock.
//! The native data model has no `_test` alerts (no preview button), so [`has_preview`] is an
//! explicit argument that the kiosk passes `false` — the preview bypass is still ported and tested.
//!
//! ## Not built here
//! The bar's text is `event.toUpperCase() + fmtUntil(ends) + "  (i/n)"` (`:115-117`) and its tap
//! opens the alert popup ([`crate::kiosk::alertbar`]); the 8 s rotation between alerts
//! (`armAlertRotation`, `:80-94`) is a timer the caller owns, and `overflow-wrap:anywhere` (a single
//! token longer than the line) is not implemented — the capture has no such token, the clamp still
//! clips to two lines.
use std::sync::Arc;

use crate::data::alerts::{sev_rank, Alert};
use crate::render::scene::Item;
use crate::render::Replay;
use crate::time::tz::Zone;
use std::borrow::Cow;

use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::paint::{paint_run_style, wrap_lines};
use super::popup_alert::fmt_until;
use super::Builder;

/// `var(--sans)` (`weather-alerts.css:6,29`) resolves to Libre Franklin on the device — the same
/// face `popup_event::SANS` names; spelled here so this module does not reach into the private
/// popups group.
const SANS: &str = "Libre Franklin";

/// `#alertbar` is `body`'s child #1 and `#alerttab` #2 — `#nightdim` is #0 (`app/index.html:18-20`).
/// The owner keys below must carry these indices: the capture's keys are
/// `...>body[0]>div.sev-severe.show#alertbar[1]` and `...>body[0]>div.sev-severe.show#alerttab[2]`.
const BAR_IX: usize = 1;
const TAB_IX: usize = 2;

/// `#alertbar` box model (`weather-alerts.css:4-13`).
const BAR_PAD_Y: f64 = 10.0;
const BAR_PAD_X: f64 = 20.0;
const BAR_GAP: f64 = 14.0;
const BAR_FS: f64 = 23.0;
/// `line-height:1.16` on 23 px FLOORS to 26 (LayoutUnit whole-px rule).
const BAR_LH: f64 = 26.0;
const BAR_LS: f64 = 0.92; // .04em
/// `.abdock` (`:18-22`).
const DOCK_PAD_X: f64 = 14.0;
const DOCK_PAD_Y: f64 = 5.0;
const DOCK_FS: f64 = 15.0;
const DOCK_LS: f64 = 0.75; // .05em
const DOCK_BORDER: f64 = 1.0;
/// `#alerttab` box model (`:26-33`).
const TAB_PT: f64 = 3.0;
const TAB_PR: f64 = 7.0;
const TAB_PB: f64 = 4.0;
const TAB_PL: f64 = 9.0;
const TAB_FS: f64 = 11.0;
/// `line-height:1.2` on 11 px FLOORS to 13.
const TAB_LH: f64 = 13.0;
const TAB_LS: f64 = 0.605; // .055em
const TAB_MAX_W: f64 = 78.0;
/// `html.demo-mode` top offsets (`weather-alerts.css:43-44`).
const DEMO_BAR_TOP: f64 = 44.0;
const DEMO_TAB_TOP: f64 = 36.0;
const TAB_BORDER: f64 = 1.0;

/// `alertDisplayMode`'s return (`settings-alerts.js:72-78`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// No alerts, or fully muted: neither element paints.
    Hidden,
    /// The user pressed HIDE: only the corner tab paints (`:76`).
    Docked,
    /// The full banner (`:77`).
    Bar,
}

/// The `SETTINGS` keys `alertDisplayMode` reads. `alertsDocked` is a TRUTHINESS test in the JS
/// (`settings.alertsDocked && …`), so a missing key means `false`; the other two go through `||0`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AlertDisplay {
    pub docked: bool,
    pub docked_rank: u8,
    pub muted_until_ms: i64,
}

/// `alertDisplayMode(alerts, settings, now)` (`settings-alerts.js:72-78`), ported literally.
///
/// * `!alerts.length` => hidden;
/// * fully muted (`now < alertsMutedUntil||0`) => hidden — unless an `_test` PREVIEW alert is in
///   the list (`hasPreview`, `:73`), which bypasses the mute;
/// * `alertsDocked && maxRank <= (alertsDockedRank||0)` => docked — again unless a preview is up;
/// * otherwise the bar. `Math.max(...[])` is `-Infinity`; the empty case is handled above, so the
///   `max` here is over a non-empty list.
pub fn display_mode(alerts: &[Alert], set: &AlertDisplay, has_preview: bool, now_ms: i64) -> Mode {
    if alerts.is_empty() || (!has_preview && now_ms < set.muted_until_ms.max(0)) {
        return Mode::Hidden;
    }
    let max_rank = alerts.iter().map(|a| sev_rank(&a.severity)).max().unwrap_or(0);
    if !has_preview && set.docked && max_rank <= set.docked_rank {
        return Mode::Docked;
    }
    Mode::Bar
}

/// `sevClass` (`:100`): `"sev-" + (SEV_RANK[severity]!==undefined ? severity : "unknown")` — a
/// garbage severity falls back to `sev-unknown`, NOT to the raw string.
pub fn sev_word(severity: &str) -> &'static str {
    match severity.trim().to_ascii_lowercase().as_str() {
        "extreme" => "extreme",
        "severe" => "severe",
        "moderate" => "moderate",
        "minor" => "minor",
        _ => "unknown",
    }
}

/// The paint the severity class resolves to: background, text colour, and the box-shadow (D52: the
/// Lite override — `#b81732` with a 2 px inset ring, `popups-alerts-maps.css:233-236` — is gone).
pub struct SevPaint {
    pub bg: &'static str,
    pub fg: &'static str,
    pub shadow: &'static str,
}

/// `#alertbar.sev-*` / `#alerttab.sev-*` (`weather-alerts.css:35-42`) + the lite override.
pub fn sev_paint(severity: &str) -> SevPaint {
    let outer = "0 2px 16px rgba(0, 0, 0, 0.55)";
    match sev_word(severity) {
        "extreme" => SevPaint { bg: "#a3122a", fg: "#fff", shadow: outer },
        "severe" => SevPaint { bg: "#b3401f", fg: "#fff", shadow: outer },
        "moderate" => SevPaint { bg: "#9a6b14", fg: "#fff", shadow: outer },
        _ => SevPaint { bg: "#5d5a2a", fg: "#f4f0d8", shadow: outer },
    }
}

/// `tab.textContent = ALERTS.length>1 ? ALERTS.length+" ALERTS" : "ALERT"` (`:105`).
pub fn tab_label(n: usize) -> String {
    if n > 1 {
        format!("{n} ALERTS")
    } else {
        "ALERT".to_string()
    }
}

/// The banner's text node (`:115-117`): `event.toUpperCase() + fmtUntil(ends) + count`, where
/// `count = "  (i/n)"` only when there is more than one alert.
pub fn bar_text(a: &Alert, idx: usize, n: usize, now_ms: i64, z: &Zone) -> String {
    let event = if a.event.is_empty() { "Weather Alert" } else { &a.event };
    let mut s = event.to_uppercase();
    s.push_str(&fmt_until(a.ends_ms, now_ms, z));
    if n > 1 {
        s.push_str(&format!("  ({}/{n})", idx % n + 1));
    }
    s
}

/// The built banner: paint items in paint order plus the boxes the tap seam hit-tests.
pub struct AlertBanner {
    pub mode: Mode,
    pub items: Vec<Arc<Item>>,
    /// The visible surface's own boxes. `bar`/`dock` are `Some` in [`Mode::Bar`], `tab` in
    /// [`Mode::Docked`]; [`Mode::Hidden`] paints nothing and every rect is `None`.
    pub bar: Option<[f64; 4]>,
    pub dock: Option<[f64; 4]>,
    pub tab: Option<[f64; 4]>,
    /// The text run's box (the bar's `.abtxt` or the tab's own label) — the popup trigger.
    pub text: Option<[f64; 4]>,
}

impl AlertBanner {
    /// Nothing painted: the scene must be left byte-identical.
    pub fn empty() -> AlertBanner {
        AlertBanner { mode: Mode::Hidden, items: Vec::new(), bar: None, dock: None, tab: None, text: None }
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// The bar's own layout, resolved before any item exists so the height and the paint cannot drift.
struct BarGeom {
    text_lines: Vec<String>,
    text_w: f64,
    dock_w: f64,
    dock_h: f64,
    dock_lh: f64,
    h: f64,
}

fn bar_geom(text: &str, vw: f64, rp: &mut Replay) -> BarGeom {
    // `#alertbar .abdock` line box: `line-height:normal` from WebKit's UA button rules.
    let m = rp.measure_cached("HIDE", "Sans", 700, DOCK_FS as f32, DOCK_LS as f32);
    let dock_lh = (m.ascent.round() + m.descent.round() + m.line_gap.round()) as f64;
    let dock_h = dock_lh + 2.0 * DOCK_PAD_Y + 2.0 * DOCK_BORDER;
    let dock_w = (m.width as f64) + 2.0 * DOCK_PAD_X + 2.0 * DOCK_BORDER;
    let text_w = (vw - 2.0 * BAR_PAD_X - BAR_GAP - dock_w).max(1.0);
    // `-webkit-line-clamp:2` with `text-overflow:clip`: at most two wrapped lines, no ellipsis.
    let mut text_lines = wrap_lines(text, text_w, &mut |s| rp.measure_cached(s, SANS, 700, BAR_FS as f32, BAR_LS as f32).width as f64);
    text_lines.truncate(2);
    let h = 2.0 * BAR_PAD_Y + ((text_lines.len() as f64) * BAR_LH).max(dock_h);
    BarGeom { text_lines, text_w, dock_w, dock_h, dock_lh, h }
}

/// Build the banner/tab for `mode`. `body` is the `html…>body[0]` owner prefix the dashboard build
/// already painted (the same seam `build_popup_alert` reads); `idx` is `ALERT_IDX` (the rotated
/// alert the bar shows). Hidden => [`AlertBanner::empty`]. The tier is no longer an input (D52);
/// `profile` stays in the signature as a labelled no-op so every caller keeps its shape.
pub fn build_alert_banner(
    alerts: &[Alert],
    idx: usize,
    mode: Mode,
    _profile: &str,
    vw: f64,
    body: &str,
    now_ms: i64,
    z: &Zone,
    rp: &mut Replay,
    demo: bool,
) -> AlertBanner {
    if mode == Mode::Hidden || alerts.is_empty() {
        return AlertBanner::empty();
    }
    let top = &alerts[0]; // the list is sorted most-severe first; the TAB shows this one's colour
    if mode == Mode::Docked {
        return tab(top, alerts, vw, body, demo, rp);
    }
    let a = &alerts[idx % alerts.len()];
    bar(a, idx, alerts.len(), vw, body, now_ms, z, rp, demo)
}

fn tab(top: &Alert, alerts: &[Alert], vw: f64, body: &str, demo: bool, rp: &mut Replay) -> AlertBanner {
    // `html.demo-mode #alerttab{top:36px;}` (weather-alerts.css:44) — fixed top, everything below
    // moves with it.
    let y0 = if demo { DEMO_TAB_TOP } else { 0.0 };
    let paint = sev_paint(&top.severity);
    let label = tab_label(alerts.len());
    let tw = rp.measure_cached(&label, SANS, 800, TAB_FS as f32, TAB_LS as f32).width as f64;
    let w = (TAB_PL + TAB_BORDER + tw + TAB_PR).min(TAB_MAX_W);
    let h = TAB_PT + TAB_PB + TAB_BORDER + TAB_LH;
    let x = vw - w;
    let key = format!("{body}>div.sev-{}.show#alerttab[{TAB_IX}]", sev_word(&top.severity));
    let mut b = Builder::new(vw, h.max(0.0));
    b.push_box([x, y0, w, h], &box_style(paint.bg, [0.0, 0.0, TAB_BORDER, TAB_BORDER], ["", "", BORDER_C, BORDER_C], [0.0, 0.0, 0.0, 9.0], paint.shadow), &key);
    // `overflow:hidden` + `text-overflow:ellipsis`: the label ellipsizes inside `max-width:78px`.
    let avail = w - TAB_PL - TAB_BORDER - TAB_PR;
    run(&mut b, &format!("{key}~t0"), paint.fg, SANS, 800, TAB_FS, TAB_LS, "ellipsis", TAB_LH, x + TAB_PL + TAB_BORDER, y0 + TAB_PT, &label, avail, rp);
    AlertBanner {
        mode: Mode::Docked,
        items: b.into_items(),
        bar: None,
        dock: None,
        tab: Some([x, y0, w, h]),
        text: Some([x + TAB_PL + TAB_BORDER, y0 + TAB_PT, avail, TAB_LH]),
    }
}

#[allow(clippy::too_many_arguments)]
fn bar(a: &Alert, idx: usize, n: usize, vw: f64, body: &str, now_ms: i64, z: &Zone, rp: &mut Replay, demo: bool) -> AlertBanner {
    // `html.demo-mode #alertbar{top:44px;}` (weather-alerts.css:43).
    let y0 = if demo { DEMO_BAR_TOP } else { 0.0 };
    let paint = sev_paint(&a.severity);
    let text = bar_text(a, idx, n, now_ms, z);
    let g = bar_geom(&text, vw, rp);
    let key = format!("{body}>div.sev-{}.show#alertbar[{BAR_IX}]", sev_word(&a.severity));
    let mut b = Builder::new(vw, g.h);
    b.push_box([0.0, y0, vw, g.h], &box_style(paint.bg, [0.0; 4], ["", "", "", ""], [0.0; 4], paint.shadow), &key);
    let dock_x = vw - BAR_PAD_X - g.dock_w;
    let dock_y = y0 + BAR_PAD_Y;
    // `.abtxt`: `flex:1;min-width:0`, clipped to its own content box (the clamp's second line is
    // cut at the box, never at the bar's padding).
    let text_box = [BAR_PAD_X, y0 + BAR_PAD_Y, g.text_w, (g.text_lines.len() as f64) * BAR_LH];
    b.push_clip(text_box);
    let tk = format!("{key}>span.abtxt[0]");
    for (i, line) in g.text_lines.iter().enumerate() {
        run(&mut b, &format!("{tk}~t{i}"), paint.fg, SANS, 700, BAR_FS, BAR_LS, "clip", BAR_LH, BAR_PAD_X, y0 + BAR_PAD_Y + i as f64 * BAR_LH, line, g.text_w, rp);
    }
    b.pop_clip();
    // `.abdock`: `color:inherit` (the bar's colour), 1 px white border, 7 px radius.
    let dk = format!("{key}>button.abdock[0]");
    b.push_box([dock_x, dock_y, g.dock_w, g.dock_h], &box_style("rgba(0, 0, 0, 0.28)", [1.0; 4], [BORDER_C; 4], [7.0; 4], ""), &dk);
    let tx = dock_x + DOCK_BORDER + DOCK_PAD_X;
    run(&mut b, &format!("{dk}~t0"), paint.fg, "Sans", 700, DOCK_FS, DOCK_LS, "clip", g.dock_lh, tx, dock_y + DOCK_BORDER + DOCK_PAD_Y, "HIDE", g.dock_w - 2.0 * (DOCK_BORDER + DOCK_PAD_X), rp);
    AlertBanner {
        mode: Mode::Bar,
        items: b.into_items(),
        bar: Some([0.0, y0, vw, g.h]),
        dock: Some([dock_x, dock_y, g.dock_w, g.dock_h]),
        text: Some(text_box),
        tab: None,
    }
}

/// `.abdock`'s and `#alerttab`'s border colour (`rgba(255,255,255,.45)` / `(.42)`).
const BORDER_C: &str = "rgba(255, 255, 255, 0.42)";

/// One text run on a `line_h` line box at `line_top` — `paint_run_style`'s half-leading rule, with
/// `width` as the clipping/ellipsis width.
#[allow(clippy::too_many_arguments)]
fn run(b: &mut Builder, key: &str, color: &str, family: &str, weight: u32, size: f64, ls: f64, overflow: &str, line_h: f64, x: f64, line_top: f64, text: &str, width: f64, rp: &mut Replay) {
    let st = text_style(color, family, weight, size, ls, line_h, overflow);
    paint_run_style(b, &st, key, [x, line_top, width.max(1.0), line_h], line_h, text, rp);
}

fn text_style(color: &str, family: &str, weight: u32, size: f64, ls: f64, line_h: f64, overflow: &str) -> PaintStyle {
    let mut st = box_style("rgba(0, 0, 0, 0)", [0.0; 4], ["", "", "", ""], [0.0; 4], "");
    st.color = color.into();
    st.font = FontStyle {
        family: family.into(), size, weight: weight.to_string(), style: "normal".into(), letter_spacing: ls,
        line_height: format!("{line_h}").into(), text_transform: "none".into(), text_align: "start".into(),
        white_space: if overflow == "ellipsis" { "nowrap".into() } else { "normal".into() },
        text_overflow: Cow::Owned(overflow.to_string()),
    };
    st
}

fn box_style(bg: &str, bw: [f64; 4], bc: [&str; 4], rad: [f64; 4], shadow: &str) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.into(), background_image: String::new(), color: bg.into(), opacity: 1.0,
        border_width: bw, border_color: bc.map(str::to_string), border_radius: rad, box_shadow: shadow.into(),
        border_style: bw.map(|w| if w > 0.0 { "solid".into() } else { "none".into() }),
        outline: Outline { width: 0.0, style: "none".into(), color: "rgb(0, 0, 0)".into(), offset: 0.0 },
        font: FontStyle {
            family: SANS.into(), size: BAR_FS, weight: "400".into(), style: "normal".into(), letter_spacing: 0.0,
            line_height: format!("{BAR_LH}").into(), text_transform: "none".into(), text_align: "start".into(),
            white_space: "normal".into(), text_overflow: "clip".into(),
        },
        padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    }
}
