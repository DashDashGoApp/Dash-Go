//! FX68 — 1.5.26's family-board urgent footer (`#familyboardfooter`), painted.
//!
//! 1.5.26 mounts a dormant `<button id="familyboardfooter">` as the THIRD child of the message
//! lane (`app/index.html:53`, between `#comptext` and `#stale`) and fills it from
//! `/api/family-board/summary` (`js/family-board-footer.js:23-38`): a 52x52 `!` badge when the
//! summary says `alert`, or a two-row grid card with the urgent note when it says `message`. The
//! card is a flex item of the lane, so showing it REFLOWS `#comptext`
//! (`css/dashboard/family-board-footer.css:19-22`): `margin:0` in `alert`, and
//! `flex:0 1 clamp(130px,25vw,360px)` + `padding-inline:14px` in `message`.
//!
//! This module owns the plan (mode → the lane's two boxes, [`Plan`]) and the paint
//! ([`paint`]); the mode decision itself is `layout::family_footer` (replayed against
//! `fixtures/layout/family_footer.json`) and the arithmetic constants live there too.
//!
//! Capture evidence: `fixtures/visual/scenes/family_1920x1080.json` and `family_1024x600.json`
//! (WebKitGTK 2.52.6 display lists, both committed) paint the `message` card — box
//! `[535, 986.5, 620, 64]` / `[289, 517.5, 356, 54]`, the label run `! URGENT` at 14 px/850 with
//! `.035em` tracking, the note run at `clamp(18px,1.9vh,26px)`/750. `alert` mode appears in no
//! capture (no committed scene has an `alert` summary), so it is built from the CSS alone.
use std::sync::Arc;

use serde_json::{Value, json};

use crate::layout::family_footer as spec;
use crate::render::{Item, Replay};
use crate::visual::styles::{FontStyle, Outline, PaintStyle, StyleTable};
use crate::visual::theme_ink::{Ink, CARD};

use super::keys::seg;
use super::{Builder, Rect};

/// `#compliment`'s inline padding (`sidebar-weather-messages.css:88`) — the lane's content edge.
const LANE_PAD_X: f64 = super::msgbox::LANE_PAD_X;

/// The lane's family-board state, resolved once per build (mode + the boxes it moves).
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub mode: spec::Mode,
    pub g: spec::Geom,
    /// `#comptext`'s left edge under a family mode (`margin:0` drops the `auto` margins, so the
    /// run starts flush after `#sun`).
    pub comptext_x: f64,
    pub comptext_w: f64,
    /// `padding-inline` the reflow applies (`message` only — 14 px / 8 px); `None` keeps CSS 34.
    pub comptext_pad_x: Option<f64>,
    pub footer_x: f64,
    pub footer_w: f64,
}

/// `familyBoardFooterMode` over the lane the frame actually has: `lane[2]` is
/// `getBoundingClientRect().width` of `#compliment`, and a showing `#stale` pill is the health
/// pill the 760 px threshold is about (`family-board-footer.js:12-16`).
pub fn plan(lane: Rect, vw: f64, vh: f64, tier: &str, sun_w: f64, pill_w: f64, family: &Value) -> Plan {
    let g = spec::geom(vw, vh);
    // FX75 (Q24): a negative `urgentCount` is clamped to 0 before the mode decision, so it hides
    // the footer like a 0 count instead of showing 1.5.26's "1 urgent note" for a nonsense value.
    let urgent = json!(crate::data::famcount::urgent_count(&family["urgentCount"]));
    let mode = spec::mode(&spec::FooterSeam {
        // `familyBoardFooterRender(next||{})` — a MISSING summary (`null`) and an empty object both
        // end as mode none, but they take different branches, so pass the object-ness through.
        present: family.is_object(),
        display_mode: &family["displayMode"],
        urgent: &urgent,
        show: &family["showUrgentAlertsOnDashboard"],
        lane_present: true,
        lane_width: lane[2],
        health_visible: pill_w > 0.0,
    });
    let sun_x2 = lane[0] + sun_w;
    let content_r = lane[0] + lane[2] - LANE_PAD_X;
    let mut p = Plan { mode, g, comptext_x: sun_x2, comptext_w: 0.0, comptext_pad_x: None, footer_x: 0.0, footer_w: 0.0 };
    match mode {
        spec::Mode::None => {}
        spec::Mode::Alert => {
            // `#comptext` keeps `flex:1 1 0` + `max-width` (only `margin:0` changed), so it grows
            // into the row minus the badge and its margin.
            let reserve = g.alert_side + g.margin_l + pill_w;
            p.comptext_w = super::msgbox::max_width(lane[2], vw, tier).min((content_r - sun_x2 - reserve).max(1.0));
            p.footer_x = sun_x2 + p.comptext_w + g.margin_l;
            p.footer_w = g.alert_side;
        }
        spec::Mode::Message => {
            // `flex:0 1 clamp(130px,25vw,360px);max-width:360px` (compact: `flex-basis:120px;
            // max-width:190px`). It never grows, so the card takes the rest up to its own cap.
            p.comptext_w = g.comptext_msg_w;
            p.comptext_pad_x = Some(g.comptext_pad_x);
            p.footer_x = sun_x2 + p.comptext_w + g.margin_l;
            p.footer_w = g.msg_max_w.min((content_r - p.footer_x - pill_w).max(1.0));
        }
    }
    p
}

impl Plan {
    /// `#comptext`'s border box and its inline padding (`None` = the lane's own CSS padding) —
    /// `None` for the box means "not reflowed" (`Mode::None` or no footer).
    pub fn comptext(&self, lane: Rect) -> Option<(Rect, f64)> {
        // `#comptext{padding:13px 34px}` (`sidebar-weather-messages.css:147-149`) is the CSS the
        // `alert` reflow keeps (only its `margin:0` changed); `message` overrides the inline half.
        self.mode.shows().then(|| ([self.comptext_x, lane[1], self.comptext_w, lane[3]], self.comptext_pad_x.unwrap_or(34.0)))
    }

    /// The card's border box for `lines` wrapped note lines.
    pub fn footer_box(&self, lane: Rect, lines: usize) -> Rect {
        let h = match self.mode {
            spec::Mode::Alert => self.g.alert_side,
            _ => self.g.card_h(lines, lane[3]),
        };
        // `align-self:center`: the same LU centring remainder `#cblaunch`/`#stale` paint with.
        [self.footer_x, lane[1] + ((lane[3] - h) / 2.0).floor() + 0.5, self.footer_w, h]
    }
}

/// The build inputs the paint needs beyond the plan (`plan` is resolved first: the card's width is
/// `#comptext`'s too).
pub struct Ctx<'a> {
    pub app: &'a str,
    /// The resolved `--sans` stack (`settings-runtime.js:26` via `fontPreset`).
    pub sans: &'a str,
    pub table: &'a StyleTable,
    pub family: &'a Value,
    pub vw: f64,
    pub vh: f64,
    /// `Builder::with_seq_base` — the section's item-hash namespace.
    pub seq: u64,
}

/// `familyBoardFooterRender`'s DOM as items: the card (or badge), then its child runs. Returns `[]`
/// for `mode none` (the root keeps `hidden`; `:27` clears its children), so the default dashboard is
/// untouched.
pub fn paint(p: &Plan, lane: Rect, c: &Ctx, rp: &mut Replay) -> Vec<Arc<Item>> {
    if !p.mode.shows() {
        return Vec::new();
    }
    let ink = Ink::from_table(c.table);
    let pal = ink.palette();
    let (today, dim, fg) = (pal.today().css(), pal.dim().css(), pal.fg().css());
    let g = &p.g;
    let lane_key = format!("{}{}", c.app, seg("section", &["has-app-launcher"], Some("compliment"), 1));
    let mode_cls = format!("mode-{}", p.mode.key());
    let fk = format!("{lane_key}>{}", seg("button", &["family-board-footer", &mode_cls], Some("familyboardfooter"), 1));
    let note = c.family["note"]["text"].as_str().unwrap_or("");
    let lines = if p.mode == spec::Mode::Alert { Vec::new() } else { wrap(rp, note, c.sans, g.text_fs, spec::TEXT_WEIGHT, content_w(g, p.footer_w)) };
    let r = p.footer_box(lane, lines.len());
    let mut b = Builder::new(c.vw, c.vh).with_seq_base(c.seq);
    b.push_box(r, &box_style(g, &today), &fk);
    if p.mode == spec::Mode::Alert {
        // `.family-board-footer-mark` — `align-items/justify-content:center` in a `padding:0` box.
        let w = measure(rp, "!", c.sans, spec::MARK_FS, 900, 0.0);
        let cx = r[0] + spec::BORDER + ((r[2] - 2.0 * spec::BORDER) - w) / 2.0;
        let st = run_style(c.sans, spec::MARK_FS, 900, 0.0, &today, "center");
        let key = format!("{}>{}~t0", fk, seg("span", &["family-board-footer-mark"], None, 0));
        b.push_text([cx, r[1] + spec::BORDER + ((r[3] - 2.0 * spec::BORDER - spec::MARK_LH) / 2.0), w, spec::MARK_LH], "!", &st, rp, &key);
        return b.into_items();
    }
    let x = r[0] + spec::BORDER + g.pad_x;
    let cw = content_w(g, r[2]);
    let top = r[1] + g.pad_y;
    // `.family-board-footer-label` (row 1, col 1) + `.family-board-footer-extra` (row 1, col 2,
    // `justify-self:end`, `white-space:nowrap`).
    // FX75 (Q24): `Math.max(1, Number(summary.urgentCount)||1)` (`family-board-footer.js:28`) on the
    // CLAMPED count — a mode that shows always carries at least one urgent note.
    let urgent = crate::data::famcount::urgent_count(&c.family["urgentCount"]).max(1.0);
    let extra = if urgent > 1.0 { format!("+{} urgent", fmt_num(urgent - 1.0)) } else { String::new() };
    let ew = if extra.is_empty() { 0.0 } else { measure(rp, &extra, c.sans, spec::EXTRA_FS, 800, 0.0) };
    let lw = (cw - if ew > 0.0 { ew + g.gap_x } else { 0.0 }).max(1.0);
    let label = run_style(c.sans, spec::LABEL_FS, 850, spec::LABEL_FS * spec::LABEL_LS_EM, &today, "left");
    b.push_text([x, top, lw, spec::LABEL_LH], "! URGENT", &label, rp, &format!("{}>{}~t0", fk, seg("span", &["family-board-footer-label"], None, 0)));
    if !extra.is_empty() {
        let st = run_style(c.sans, spec::EXTRA_FS, 800, 0.0, &dim, "right");
        b.push_text([x + cw - ew, top, ew, spec::LABEL_LH], &extra, &st, rp, &format!("{}>{}~t0", fk, seg("span", &["family-board-footer-extra"], None, 1)));
    }
    // `.family-board-footer-text` — row 2, spanning both columns (`grid-column:1 / -1`), clamped to
    // three lines; the top is the label row's pitch, measured off the captures (`ROW2_PITCH`).
    let tk = format!("{}>{}", fk, seg("span", &["family-board-footer-text"], None, 2));
    let st = run_style(c.sans, g.text_fs, spec::TEXT_WEIGHT, 0.0, &fg, "left");
    for (i, line) in lines.iter().enumerate() {
        b.push_text([x, top + spec::ROW2_PITCH + i as f64 * g.text_fs * g.text_lh_mul, cw, g.text_fs * g.text_lh_mul], line, &st, rp, &format!("{tk}~t{i}"));
    }
    b.into_items()
}

/// The card's inner width (`box-sizing:border-box`, 1 px border + `padding-inline`).
fn content_w(g: &spec::Geom, box_w: f64) -> f64 { (box_w - 2.0 * spec::BORDER - 2.0 * g.pad_x).max(1.0) }


/// `String(n)` for a small computed number (V8 prints integral doubles without a fraction).
fn fmt_num(n: f64) -> String { format!("{n}") }

fn measure(rp: &mut Replay, text: &str, family: &str, px: f64, weight: u32, ls: f64) -> f64 {
    rp.measure_cached(text, family, weight, px as f32, ls as f32).width as f64
}

/// Greedy wrap of the note at the card's content width, at most `TEXT_CLAMP` lines
/// (`overflow-wrap:anywhere` also breaks a single over-long word).
fn wrap(rp: &mut Replay, text: &str, family: &str, px: f64, weight: u32, w: f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if cur.is_empty() || measure(rp, &cand, family, px, weight, 0.0) <= w {
            cur = cand;
        } else {
            out.push(std::mem::take(&mut cur));
            cur = word.to_string();
            if out.len() == spec::TEXT_CLAMP { return out }
        }
    }
    if !cur.is_empty() { out.push(cur); }
    out.truncate(spec::TEXT_CLAMP);
    out
}

/// `#familyboardfooter{background:var(--card);border:1px solid var(--today);border-radius:14px}`
/// (`:3,5,7`) — `--card` is the one token 1.5.26 declares outside the theme table (see
/// `theme_ink::CARD`), so it is a constant for every theme.
fn box_style(g: &spec::Geom, today: &str) -> PaintStyle {
    let _ = g;
    PaintStyle {
        sig: String::new(), tag: "button".into(), classes: vec!["family-board-footer".into()],
        background_color: CARD.into(), background_image: String::new(),
        color: today.to_string(), opacity: 1.0,
        border_width: [spec::BORDER; 4],
        border_style: ["solid".into(), "solid".into(), "solid".into(), "solid".into()],
        border_color: [today.to_string(), today.to_string(), today.to_string(), today.to_string()],
        border_radius: [spec::RADIUS; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: today.to_string(), offset: 0.0 },
        font: FontStyle {
            family: String::new(), size: 0.0, weight: "400".into(), style: "normal".into(),
            letter_spacing: 0.0, line_height: "normal".into(), text_transform: "none".into(),
            text_align: "left".into(), white_space: "normal".into(), text_overflow: "".into(),
        },
        padding: [g.pad_y, g.pad_x, g.pad_y, g.pad_x],
        visibility: "visible".into(), display: "inline-flex".into(),
    }
}

/// One child run's style (`font-family:var(--sans)` inherited from the card).
fn run_style(family: &str, px: f64, weight: u32, ls: f64, color: &str, align: &'static str) -> PaintStyle {
    PaintStyle {
        sig: String::new(), tag: "span".into(), classes: Vec::new(),
        background_color: "rgba(0, 0, 0, 0)".into(), background_image: String::new(),
        color: color.to_string(), opacity: 1.0,
        border_width: [0.0; 4],
        border_style: ["none".into(), "none".into(), "none".into(), "none".into()],
        border_color: [color.to_string(), color.to_string(), color.to_string(), color.to_string()],
        border_radius: [0.0; 4], box_shadow: String::new(),
        outline: Outline { width: 0.0, style: "none".into(), color: color.to_string(), offset: 0.0 },
        font: FontStyle {
            family: family.to_string(), size: px, weight: weight.to_string(), style: "normal".into(),
            letter_spacing: ls, line_height: "normal".into(), text_transform: "none".into(),
            text_align: align.into(), white_space: "normal".into(), text_overflow: "".into(),
        },
        padding: [0.0; 4],
        visibility: "visible".into(), display: "inline".into(),
    }
}
