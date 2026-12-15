//! `cal_spanbar` — T3(C5e) native port of the multi-day SPAN BAR CONTENTS and inner box
//! geometry: `spanSegmentTime`/`fillSpanBar` (`calendar-span-bars.js:3-22`) replayed exactly
//! against `fixtures/layout/cal_spanbar.json` (128-case grid: contL/contR x allDay x
//! start/end present x title present/empty x clock24, recorded through the REAL bundle JS),
//! plus the `.spanbar` flex row's CHILD BOXES (`.spancont`, `.spantime.spantime-start/-end`,
//! `.spantitle` with its 1-line clamp, and the plain-text fallback's anonymous flex item).
//! Gate: `tests/layout_cal_spanbar.rs` vs two sanitized WebKitGTK 2.52.6 captures
//! (`fixtures/layout/webkit_cal_spanbar_{1920x1080,1024x600}.json`).
//!
//! Box rules, CSS `app/ui/css/dashboard/calendar.css`:
//! * `.spanbar` (`:114-121`): `display:flex; align-items:center; gap:5px; padding:3px 6px;
//!   border-left:3px; box-sizing:border-box; min-height:29px`; the `@media(max-width:1500px)`
//!   `-2px` `.spantitle` rule (`:22`) is DEAD against the later same-specificity `:122-126`
//!   (the C5d1 `.etitle` finding; capture-probed in the C5e gate: computed `.spantitle` is the
//!   full tier size at 1024, never -2px).
//! * kid line boxes are all `line-height:1.18`: times at `--event-time-size` (mono, `:127`),
//!   title/cont at the `.spanbar` computed size (`font-size:calc(event-title+offset)`, `:115`),
//!   each = `floor(fs x 1.18)` whole px (`cal_chip::line_box`). `align-items:center` puts a kid
//!   at `bar.y + 3 + (bar_h - 6 - lh)/2` — fractional offsets (x.5) paint and report exactly
//!   (C5d1 `.spantime` precedent).
//! * FLOW (C5e capture finding, both tiers, pinned end times included): the title is sized to
//!   the EXACT flex remainder — `content − Σ others − gaps` clamped >= 0 — by BOTH sides:
//!   `flex:1 1 auto` grows a short title (`flex-grow` consumes ALL the free space before
//!   `margin-left:auto` on `.spantime-end` (`:128`) gets any, so that margin computes to 0 in
//!   every captured bar and `-end` lands flush at the right padding edge AS A CONSEQUENCE of
//!   the grown/shrunk title, never by pinning), and `min-width:0` (`:123`) shrinks a long one
//!   (the 120-char title bar proves it; so does the 1024 bar where 40px time chips leave the
//!   "Event D0" title less than its text). No auto-margin/pin branch is needed — pure DOM-order
//!   cursor flow reproduces every captured kid box; on overflow (others alone exceed the
//!   content box) the title floors at 0 and the trailing chips spill right, clipped by
//!   `overflow:hidden` (`:118`) — a shape no real scene reaches.
use serde_json::{json, Value};

use crate::time::tz::Zone;

use super::cal_chip::{line_box, ChipSizes, EV_BORDER_L, EV_PAD_H, EV_PAD_V, SPANBAR_MIN_H};
use super::cal_sig::fmt_time;
use super::cal_wx_geom::R;

/// `.spanbar` flex `gap:5px` (`calendar.css:119`).
pub const SPANGAP: f64 = 5.0;
/// The weight 1.5.26's bars actually PAINTED — kept for the capture-parity arms of the C5e gates
/// only. `calendar.css:115` sets `font-weight:var(--dash-calendar-event-weight)` (700), but the
/// same block re-declares `font-weight:inherit` at `:120`, so the whole bar computed 400
/// (capture-proven: `‹` lays out 5px at 19px — Libre Franklin 400 advances quantized, 700 lands
/// 6px). Q3 (owner D52) makes the bar follow the resolved `CalType` weight like every other
/// calendar chip, so the SHIPPED bars paint 700 and only the parity arms use this constant.
pub const SPANBAR_WEIGHT: u32 = 400;

/// Which `.spanbar` kid (or the fallback text) a slot is. `PlainText` = the `bar.textContent`
/// fallback of `fillSpanBar`'s else-branch (`calendar-span-bars.js:20`): an anonymous flex
/// item, never a real child element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KidKind {
    Cont,
    TimeStart,
    TimeEnd,
    Title,
    PlainText,
}

/// One laid-out kid slot: kind, its (sorted) DOM class for the recorder-shape compare, and text.
#[derive(Clone, Debug)]
pub struct SpanKid {
    pub kind: KidKind,
    pub cls: &'static str,
    pub text: String,
}

/// What `fillSpanBar` leaves in the bar: element children, or the plain-text fallback.
#[derive(Clone, Debug)]
pub enum SpanBarContent {
    Kids(Vec<SpanKid>),
    Plain(String),
}

/// The `fillSpanBar(bar, it)` inputs that decide contents (fields read: `it.contL/contR`,
/// `ev.allDay`, `ev.start`, `ev.end`, `ev.title`). `None` = the JS-falsy missing `ev.start` /
/// `ev.end` (`undefined`; a present `Date` is always truthy, so Option models it exactly).
#[derive(Clone, Debug)]
pub struct SpanBarItem<'a> {
    pub all_day: bool,
    pub start_ms: Option<i64>,
    pub end_ms: Option<i64>,
    pub title: &'a str,
    pub cont_l: bool,
    pub cont_r: bool,
}

/// `spanSegmentTime(ev,which)` (`calendar-span-bars.js:3-8`): empty for all-day/missing;
/// otherwise `FMT.time.format` (clock24 dispatch lives in `cal_sig::fmt_time`).
pub fn span_segment_time(z: &Zone, clock24: bool, which: &str, all_day: bool, ms: Option<i64>) -> String {
    if all_day {
        return String::new();
    }
    match (which, ms) {
        ("start", Some(s)) => fmt_time(z, clock24, s),
        ("end", Some(e)) => fmt_time(z, clock24, e),
        _ => String::new(),
    }
}

/// `fillSpanBar` (`calendar-span-bars.js:9-22`), decision-for-decision. Title fallback
/// `(no title)` for a falsy title in BOTH branches (`ev.title||"(no title)"`, :16/:20).
pub fn fill_span_bar(z: &Zone, clock24: bool, it: &SpanBarItem) -> SpanBarContent {
    let left_time = if it.cont_l { String::new() } else { span_segment_time(z, clock24, "start", it.all_day, it.start_ms) };
    let right_time = if it.cont_r { String::new() } else { span_segment_time(z, clock24, "end", it.all_day, it.end_ms) };
    if !left_time.is_empty() || !right_time.is_empty() || it.cont_l || it.cont_r {
        let mut kids: Vec<SpanKid> = Vec::new();
        if it.cont_l {
            kids.push(SpanKid { kind: KidKind::Cont, cls: "spancont", text: "\u{2039}".into() });
        }
        if !left_time.is_empty() {
            kids.push(SpanKid { kind: KidKind::TimeStart, cls: "spantime spantime-start", text: left_time });
        }
        kids.push(SpanKid { kind: KidKind::Title, cls: "spantitle", text: if it.title.is_empty() { "(no title)".into() } else { it.title.to_string() } });
        if !right_time.is_empty() {
            kids.push(SpanKid { kind: KidKind::TimeEnd, cls: "spantime spantime-end", text: right_time });
        }
        if it.cont_r {
            kids.push(SpanKid { kind: KidKind::Cont, cls: "spancont", text: "\u{203A}".into() });
        }
        SpanBarContent::Kids(kids)
    } else {
        SpanBarContent::Plain(if it.title.is_empty() { "(no title)".into() } else { it.title.to_string() })
    }
}

/// The recorder fixture shape: `{{kids:[{{cls,text}}..],txt:null}}` or
/// `{{kids:[],txt:"<fallback>"}}` — deep-equal against `cal_spanbar.json`'s output rows.
pub fn content_json(c: &SpanBarContent) -> Value {
    match c {
        SpanBarContent::Kids(kids) => json!({"kids": kids.iter().map(|k| json!({"cls": k.cls, "text": k.text})).collect::<Vec<_>>(), "txt": Value::Null}),
        SpanBarContent::Plain(t) => json!({"kids": [], "txt": t}),
    }
}

/// The C5a `build_calendar_plan` "kids" string shape ("cls:text" per DOM child; `txt:` for the
/// fallback) — cal_plan renders through this so the two ports cannot drift.
pub fn content_kids_strings(c: &SpanBarContent) -> Vec<String> {
    match c {
        SpanBarContent::Kids(kids) => kids.iter().map(|k| format!("{}:{}", k.cls, k.text)).collect(),
        SpanBarContent::Plain(t) => vec![format!("txt:{t}")],
    }
}

/// `.spanbar` border-box height (`calendar.css:118` min-height 29 + `padding:3px 6px`, flex row
/// cross size = tallest kid's line box): `max(29, 6 + max(time line, title line, cont line))`.
/// The `.spantitle` box is the Q1-shrunk `etitle` size at ≤1500 px; `.spancont` inherits the bar's
/// own size (`--event-title-size + offset`, no media rule), so it is usually the taller one there.
pub fn spanbar_height(sizes: &ChipSizes) -> f64 {
    SPANBAR_MIN_H.max(2.0 * EV_PAD_V + line_box(sizes.time).max(line_box(sizes.etitle)).max(line_box(sizes.title)))
}

/// Border rects of the bar's kids in DOM order. `natural(text, kind)` is each text slot's
/// WebKit-visible single-line width (`cal_wrap::Run::width`/`width_cached` — mono whole-px
/// advance for the times, quantized per-glyph advances for the sans title/cont). The title
/// slot's natural width only matters when `spantime-end` pins the trailing block: otherwise
/// the title is sized to the exact flex remainder (grow when short, `min-width:0` shrink when
/// long — and clamped >= 0 on the rare crowded-out bar).
///
/// Q4 (owner D52): a trailing `.spantime-end` is PINNED to the content box's right edge — that is
/// what `.spantime-end{margin-left:auto}` (`calendar.css:128`) means. 1.5.26 reached the same x
/// only as a by-product of the grown title (`margin-left:auto` computes to 0 once `flex-grow:1 1
/// auto` has eaten the free space), so any slip in a measured sibling width moved it; the pin
/// makes the bar's end time sit at the right edge by construction.
pub fn spanbar_boxes(bar: R, content: &SpanBarContent, sizes: &ChipSizes, natural: &mut dyn FnMut(&str, KidKind) -> f64) -> Vec<(&'static str, R)> {
    let h = spanbar_height(sizes);
    let left = bar.x + EV_BORDER_L + EV_PAD_H;
    // `padding:3px 6px` + `border-left:3px` only: the content box's right edge is `bar.right − 6`.
    let right = bar.x + bar.w - EV_PAD_H;
    let content_w = right - left;
    let box_y = |lh: f64| bar.y + EV_PAD_V + (h - 2.0 * EV_PAD_V - lh) / 2.0;
    let SpanBarContent::Kids(kids) = content else {
        // Plain fallback: one anonymous flex item (`flex:0 1 auto` default), no grow, shrinkable.
        let text = match content {
            SpanBarContent::Plain(t) => t,
            _ => unreachable!(),
        };
        let lh = line_box(sizes.title);
        let w = natural(text, KidKind::PlainText).min(content_w).max(0.0);
        return vec![("", R { x: left, y: box_y(lh), w, h: lh })];
    };
    let lh_of = |k: &SpanKid| match k.kind {
        KidKind::TimeStart | KidKind::TimeEnd => line_box(sizes.time),
        KidKind::Title => line_box(sizes.etitle),
        _ => line_box(sizes.title),
    };
    let n = kids.len();
    let gaps = SPANGAP * (n as f64 - 1.0);
    let width: Vec<f64> = kids.iter().map(|k| natural(&k.text, k.kind)).collect();
    let title_i = kids.iter().position(|k| k.kind == KidKind::Title).expect("fillSpanBar always appends the title");
    let others: f64 = width.iter().enumerate().filter(|(i, _)| *i != title_i).map(|(_, w)| *w).sum();
    // Where the title starts if every kid before it keeps its natural width.
    let title_x = left + width[..title_i].iter().map(|w| w + SPANGAP).sum::<f64>();
    // Q4: the end time is the LAST flex item -> pin it; the title takes exactly what is left.
    let end_i = kids.iter().rposition(|k| k.kind == KidKind::TimeEnd).filter(|i| *i + 1 == n);
    // flex remainder: grow fills it, min-width:0 shrink floors into it, both clamp >= 0.
    let title_w = match end_i {
        Some(e) => (right - width[e] - SPANGAP - title_x).max(0.0),
        None => (content_w - gaps - others).max(0.0),
    };
    let mut out: Vec<(&'static str, R)> = Vec::with_capacity(n);
    let mut cursor = left;
    for (i, k) in kids.iter().enumerate() {
        let w = if i == title_i { title_w } else { width[i] };
        let lh = lh_of(k);
        let x = if end_i == Some(i) { right - w } else { cursor };
        out.push((k.cls, R { x, y: box_y(lh), w, h: lh }));
        cursor += w + SPANGAP;
    }
    out
}
