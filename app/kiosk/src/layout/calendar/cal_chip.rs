//! `cal_chip` — T3(C5d1) native port of the calendar event-chip BOX MODEL and SINGLE-LINE
//! heights: `.ev` (all-day, time+title, time-only), `.ev.appcalgroup` single line, `.more`,
//! and the `.spanbar` min-height floor. Gate: `tests/layout_cal_chip.rs` against four
//! sanitized WebKitGTK 2.52.6 captures (`fixtures/layout/webkit_cal_chip_*.json`,
//! `tools/capture/capture_cal_chip.sh`) at 1920x1080 base (size offsets −2/0/+2) and
//! 1024x600 compact, real fonts loaded (fontFaces assert `dm mono/500:loaded` +
//! `libre franklin/700:loaded`).
//!
//! Rules, all capture-proven (CSS file:line from `app/ui/css/dashboard/`, cascade order
//! base -> responsive -> lite -> calendar; responsive loads before calendar):
//! * Chip border-box height = `6 + Σ first-line boxes` (`.ev` `padding:3px 6px`, no vertical
//!   border, `calendar.css:99`), plus the evlist flex `gap:3px` (`calendar.css:71`) between
//!   chips. Chip x/w: `.ev` is a stretch flex item of `.daycell .evlist` (`calendar.css:68-72`)
//!   → `w = evlist_w` exactly; content box = `w − border-left 3 − 6 − 6` (`calendar.css:102`).
//! * Explicit `line-height:1.18` line box = `floor(font-size × 1.18)` whole CSS px (the C2/C3
//!   `lh//64*64` snap). Measured pitches: 19→22, 17→20, 16→18, 14→16.
//! * A line box = max(strut, every run's own box). The strut is `.ev`'s own font
//!   (`--event-title-size + --dash-calendar-event-size-offset`, `calendar.css:97`), so a 16px
//!   `.t` run (`--event-time-size`, `calendar.css:136` — NOT offset-adjusted) never grows a
//!   19px base line above 22. A BLOCK `.t` (≤1500px) is its own block: its line box uses ITS
//!   own font → `floor(14×1.18)=16` (`calendar.css:20`).
//! * `line-height:normal` (the `.more` row inherits normal, `calendar.css:138`) line box =
//!   `round(ascent)+round(descent)+round(lineGap)` of the used face — [`line_box_h`] with the
//!   T2-measured DM Mono 500 @16 → 16+5+0=21 → `.more` height `4+21=25` (`calendar.css:138`).
//! * Group rows are `display:flex` (`calendar.css:186-188`, overriding `-webkit-box` so the
//!   clamp never applies): the flex line's cross size is the tallest flex ITEM's own line box
//!   — NO parent strut — `max(floor(title_px×1.18), floor(11×1.18))` (hint is mono 11px,
//!   `calendar.css:188`). Capture: base 6+22=28, compact 6+20=26.
//! * `.spanbar` height = `max(29, 6 + max(spantime box, spantitle box))` (`calendar.css:118`
//!   `min-height:29px`, `padding:3px 6px` :120, flex row with the same two font sizes
//!   `:124,:127`). Captures prove both sides of the floor: base 6+22=28 → 29, offset +2
//!   6+24=30 → 30.
//! * CASCADE FINDING (fixes the C5d spec summary): in 1.5.26 the `@media (max-width:1500px)`
//!   −2px rules for `.ev .etitle` (`calendar.css:21`) and `.spanbar .spantitle` (`calendar.css:22`)
//!   were DEAD — `calendar.css:137`/`:124` declare the same selectors at the same specificity
//!   0-2-0 but LATER in the file, so they won. The 1.5.26 captures therefore show `.etitle` =
//!   17px in compact, never 15px. Q1 (owner D52, DELIBERATE DELTA) applies the intended −2px:
//!   [`chip_sizes`] subtracts it below 1500 px, so the narrow `.etitle`/`.spantitle` size is
//!   `--event-title-size + offset − 2px`. Only `display:block` on `.t` (`calendar.css:20`) ever
//!   survived; its `margin-right:0` was likewise dead against `calendar.css:136`
//!   `margin-right:5px` — Q2 applies it too ([`t_block_w`] = the full content width).
//! * Tokens per tier (`responsive.css`): `--event-title-size` xl `clamp(19px,1.1vw,22px)` (:25),
//!   base `clamp(18px,1.02vw,19px)` (:54 == base.css:46), compact 17 (:72), dense 16 (:103),
//!   min 15 (:134); `--event-time-size` 17/16/14/13/12 (:26,:55,:73,:104,:135);
//!   `--dash-calendar-event-size-offset` base.css:63 default `0px`, inline override
//!   `"<n>px"` from settings (−2..+2). A `vw` length truncates to the LayoutUnit grid
//!   (`w*num*64/(den*100)`, C2 rule) BEFORE the clamp.
//! * CONTENT WIDTH IS THE FRACTIONAL LAYOUTUNIT, NOT WHOLE PX: the spec summary wrote
//!   "content width 195.5625 → layout width 196". The captures say otherwise. The p_width
//!   probe is a mono long word (no break opportunities → `overflow-wrap:break-word` breaks at
//!   the last glyph that fits, `responsive.css:161`) with letter-spacing tuned so the next
//!   glyph boundary lands between the two candidate budgets. At 1920 the 18-glyph prefix is
//!   195.68..195.81px wide and did NOT fit (line 1 = 17 glyphs = 184.807px) — a whole-px 196
//!   budget would have fit it. At 1024 the 9-glyph prefix is 73.17px and DID fit — a whole-px
//!   73 budget would not. WebKit lays out against 195.5625 / 73.28125 (= evlist − 3 − 12);
//!   "196" is only the `offsetWidth` rounding of the 210.5625px border box.
use super::cal_geom::LPU;
use super::cal_wx_geom::{line_box_h, FaceAt, R};

/// `.ev` padding (`calendar.css:99`) and border-left (`calendar.css:102`); `.spanbar` shares
/// the padding and the 3px border-left (`calendar.css:120-121`).
pub const EV_PAD_V: f64 = 3.0;
pub const EV_PAD_H: f64 = 6.0;
pub const EV_BORDER_L: f64 = 3.0;
/// `.daycell .evlist` flex `gap:3px` (`calendar.css:71`).
pub const EVLIST_GAP: f64 = 3.0;
/// `.more` `padding:2px 6px` (`calendar.css:138`); its font-size is a fixed 16px in 1.5.26 —
/// Q9 (owner D52) scales it with the calendar text-size setting exactly like the chip titles:
/// `16px + --dash-calendar-event-size-offset` ([`more_font_px`]). No tier token.
pub const MORE_PAD_V: f64 = 2.0;
pub const MORE_FONT_PX: f64 = 16.0;
/// `.appgroup-hint` `font-size:11px` (`calendar.css:188`).
pub const GROUP_HINT_PX: f64 = 11.0;
/// `.spanbar` `min-height:29px` (`calendar.css:118`).
pub const SPANBAR_MIN_H: f64 = 29.0;
/// `.ev` / `.spanbar` / `.etitle` / `.spantime` `line-height:1.18` (`calendar.css:98,118,137`).
pub const LINE_HEIGHT: f64 = 1.18;
/// `.ev .t` `margin-right:5px` (`calendar.css:136`) — survives the media rule's `margin-right:0`
/// (`calendar.css:20`) because both are 0-2-0 and :136 is later, so the block `.t` is
/// `content − 5` wide (`calendar.css:20` only re-declares display/margin, loses the tie).
pub const T_MARGIN_R: f64 = 5.0;

/// `@media (max-width:1500px)` (`calendar.css:19`) matches on the viewport width.
pub fn media_narrow(viewport_w: f64) -> bool {
    viewport_w <= 1500.0
}

/// A `vw` length in CSS px, truncated to the LayoutUnit grid first (C2 skill rule
/// `w*num*64/(den*100)`); the clamp then compares grid-truncated values.
pub fn vw_trunc(viewport_w: f64, num: f64) -> f64 {
    (viewport_w * num * LPU / 100.0).trunc() / LPU
}

/// `clamp(lo, v, hi)` = `max(lo, min(v, hi))` (CSS clamp semantics).
fn clamp_px(lo: f64, v: f64, hi: f64) -> f64 {
    lo.max(v.min(hi))
}

/// Resolved chip font sizes: `title` = `--event-title-size + offset` (the `.ev` strut and the
/// `.spanbar`/`.spancont` own size), `time` = `--event-time-size` (never offset), `etitle` = the
/// `.ev .etitle` / `.spanbar .spantitle` computed size. `responsive.css:25-26,54-55,
/// 72-73,103-104,134-135`; `base.css:46-47` root default == the base tier.
#[derive(Clone, Copy, Debug)]
pub struct ChipSizes {
    pub title: f64,
    pub time: f64,
    pub etitle: f64,
}

/// Q1 (owner D52): the narrow-media −2px applied to `.ev .etitle` / `.spanbar .spantitle`
/// (`calendar.css:21-22`), which 1.5.26's later same-specificity re-declaration shadowed.
pub const NARROW_TITLE_SHRINK: f64 = 2.0;

/// The narrow-media title shrink for a viewport (Q1, `calendar.css:21-22`): 2 px at ≤1500 px.
pub fn media_shrink(viewport_w: f64) -> f64 {
    if media_narrow(viewport_w) { NARROW_TITLE_SHRINK } else { 0.0 }
}

/// [`chip_sizes`] with the narrow-media shrink supplied instead of derived from `viewport_w` —
/// the seam the capture gates use to replay 1.5.26's own typography (`title_minus = 0.0`).
pub fn chip_sizes_at(tier: &str, viewport_w: f64, size_offset: f64, title_minus: f64) -> ChipSizes {
    let off = size_offset;
    let (title, time) = match tier {
        "xl" => (clamp_px(19.0, vw_trunc(viewport_w, 1.1), 22.0), 17.0),
        "compact" => (17.0, 14.0),
        "dense" => (16.0, 13.0),
        "min" => (15.0, 12.0),
        // "base" == the :root default (base.css:46-47), also the fallback for unset data-fit.
        _ => (clamp_px(18.0, vw_trunc(viewport_w, 1.02), 19.0), 16.0),
    };
    // Q1 (owner D52): the `@media (max-width:1500px)` −2px was meant to apply (`calendar.css:21`
    // `.ev .etitle`, `:22` `.spanbar .spantitle`); the tier tokens themselves do not move, only
    // the title runs a chip draws.
    let etitle = title + off - title_minus;
    ChipSizes { title: title + off, time, etitle }
}

/// The shipped sizes for a viewport: [`chip_sizes_at`] with the media-derived shrink (Q1).
pub fn chip_sizes(tier: &str, viewport_w: f64, size_offset: f64) -> ChipSizes {
    chip_sizes_at(tier, viewport_w, size_offset, media_shrink(viewport_w))
}

/// The explicit-1.18 line box: `floor(font-size × 1.18)` whole CSS px.
pub fn line_box(fs: f64) -> f64 {
    (fs * LINE_HEIGHT).floor()
}

/// `line-height:normal` line box of a T2-measured face (`.more`; = `cal_wx_geom::line_box_h`).
pub fn normal_box(face: &FaceAt) -> f64 {
    line_box_h(face)
}

/// The faces the box model needs beyond size arithmetic: DM Mono 500 at the fixed 16px
/// `.more` size (from T2 `Replay::measure`, same seam as the painter).
pub struct ChipFaces {
    pub dm16: FaceAt,
}

/// The single-line chip kinds this chunk models (line breaking is C5d2/C5e-b).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ChipKind {
    /// `.ev` with only `.etitle` (all-day).
    AllDay,
    /// `.ev` with `.t` + `.etitle` on one line (>1500px) / block `.t` + one title line (≤1500).
    TimeTitle,
    /// `.ev` with only `.t`.
    TimeOnly,
    /// `.ev.appcalgroup` whose flex row fits one line.
    Group,
    /// `.more` "+N more" row (single line).
    More,
    /// `.spanbar` with a one-line title (the 29px floor lane).
    Spanbar,
}

/// Border-box height of a single-line chip: the formula the autofit pipeline consumes
/// (`chip.offsetHeight`, `calendar-layout-finish.js:37-40`).
pub fn chip_height(kind: ChipKind, tier: &str, viewport_w: f64, size_offset: f64, faces: &ChipFaces) -> f64 {
    chip_height_with(kind, tier, viewport_w, size_offset, faces, &line_box)
}

/// Same, with the sans line-box rule injected — production passes [`line_box`]; the gate's
/// mutation test passes the Libre Franklin INK box to prove the floor rule is load-bearing.
/// The mono `.t` box always keeps the floor rule (only the sans-driven boxes mutate).
pub fn chip_height_with(kind: ChipKind, tier: &str, viewport_w: f64, size_offset: f64, faces: &ChipFaces, sans: &dyn Fn(f64) -> f64) -> f64 {
    let s = chip_sizes(tier, viewport_w, size_offset);
    let strut = sans(s.title); // `.ev`'s own font-size x 1.18 (`calendar.css:97-98`)
    let et = sans(s.etitle); // `.etitle`'s own box (`calendar.css:137`)
    let tb = line_box(s.time); // `.t` run/box, mono, never offset (`calendar.css:136`)
    match kind {
        // inline flow: one line = max(strut, run boxes)
        ChipKind::AllDay => 2.0 * EV_PAD_V + strut.max(et),
        ChipKind::TimeTitle if !media_narrow(viewport_w) => 2.0 * EV_PAD_V + strut.max(et).max(tb),
        // block `.t` owns its line box: its OWN font's strut, not `.ev`'s (`calendar.css:20`)
        ChipKind::TimeTitle => 2.0 * EV_PAD_V + tb + strut.max(et),
        ChipKind::TimeOnly if !media_narrow(viewport_w) => 2.0 * EV_PAD_V + strut.max(tb),
        ChipKind::TimeOnly => 2.0 * EV_PAD_V + tb,
        // flex row (`calendar.css:186`): cross size = tallest flex ITEM's own line box, no
        // parent strut; hint mono 11px (`calendar.css:188`) is always the shorter one.
        ChipKind::Group => 2.0 * EV_PAD_V + et.max(line_box(GROUP_HINT_PX)),
        ChipKind::More => 2.0 * MORE_PAD_V + normal_box(&faces.dm16),
        ChipKind::Spanbar => SPANBAR_MIN_H.max(2.0 * EV_PAD_V + tb.max(et)),
    }
}

/// Chip border-box width inside an evlist: stretch flex item / `left:0;right:0` absolute
/// (`.spanbar`, `.more`) -> exactly the evlist width (the fractional LU width, not a round).
pub fn chip_w(evlist_w: f64) -> f64 {
    evlist_w
}

/// Line-wrap content width = `evl_w − border-left 3 − padding-left 6 − padding-right 6`
/// (the chip has NO right/top/bottom borders: `border-left:3px` only, `padding:3px 6px` —
/// calendar.css:96-103) = 195.5625 at the dev device state, kept FRACTIONAL, never a whole-px
/// rounding. C5d2 per-character geometry (probe6) confirms pen-edge breaks decide against this
/// width within ~1px once line-start attribution is rect-fixed (the wk_cal_wrap.py line-start
/// bug — Range.getClientRects()[0] is an empty ghost at the previous line's end for the first
/// char after a mid-word/hyphen break — made WebKit look 1 char greedy and the width 3px off).
pub fn chip_content_w(evlist_w: f64) -> f64 {
    evlist_w - EV_BORDER_L - 2.0 * EV_PAD_H
}

/// Block-mode `.t` width: the full content width — Q2 (owner D52) applies the media rule's
/// `margin-right:0` (`calendar.css:20`), which 1.5.26's later `margin-right:5px` (`:136`) had
/// shadowed (`T_MARGIN_R` now survives only on an INLINE `.t`, where it really is a prefix gap).
pub fn t_block_w(evlist_w: f64) -> f64 {
    chip_content_w(evlist_w)
}

/// Q9 (owner D52): the `.more` row's font size — 1.5.26's fixed 16px scaled by the calendar
/// text-size setting the same way the chip titles are (`+ --dash-calendar-event-size-offset`).
pub fn more_font_px(size_offset: f64) -> f64 {
    MORE_FONT_PX + size_offset
}

/// Title lines a chip of border-box height `h` can paint BELOW its time run: the content box
/// (`h − 2·padding`) minus whatever the `.t` run already took above the title (`title_top − top`
/// is 0 while `.t` is an inline prefix, the `.t` line box when `@media (max-width:1500px)` makes
/// it a BLOCK, `calendar.css:20`). [`ChipClamp::visible`] counts the `.t` line as one of the
/// chip's two lines, so this is the title share of that budget: painting title lines past it
/// (the FX81 Q2 regression) puts runs outside the chip's own background box.
pub fn title_lines(h: f64, top: f64, title_top: f64, lh: f64) -> usize {
    ((h - 2.0 * EV_PAD_V - (title_top - top)) / lh).floor().max(1.0) as usize
}

/// Border rects of an evlist's chip column, top-down, as the autofit pipeline sees them:
/// `y` accumulates chip height + the 3px evlist gap; `x` is the evlist x (stretch).
pub fn chip_flow(evlist: R, kinds: &[ChipKind], tier: &str, viewport_w: f64, size_offset: f64, faces: &ChipFaces) -> Vec<R> {
    chip_flow_with(evlist, kinds, tier, viewport_w, size_offset, faces, &line_box)
}

/// `chip_flow` with the sans line-box rule injected (mutation-testing seam, see
/// [`chip_height_with`]).
pub fn chip_flow_with(evlist: R, kinds: &[ChipKind], tier: &str, viewport_w: f64, size_offset: f64, faces: &ChipFaces, sans: &dyn Fn(f64) -> f64) -> Vec<R> {
    let mut y = evlist.y;
    kinds
        .iter()
        .map(|k| {
            let h = chip_height_with(*k, tier, viewport_w, size_offset, faces, sans);
            let r = R { x: evlist.x, y, w: chip_w(evlist.w), h };
            y += h + EVLIST_GAP;
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const DM16: FaceAt = FaceAt { adv: 9.6, ascent: 15.872, descent: 4.96, line_gap: 0.0 };
    const F: ChipFaces = ChipFaces { dm16: DM16 };

    #[test]
    fn vw_token_truncates_before_clamp() {
        // 1.02vw at 1920 = 19.584 -> grid 1253/64 = 19.578125, still above the 19 cap.
        assert_eq!(vw_trunc(1920.0, 1.02), 1253.0 / 64.0);
        assert_eq!(chip_sizes("base", 1920.0, 0.0).title, 19.0);
        // xl at 1920: 1.1vw grid-truncates to 21.109375 inside clamp(19,_,22) -> fractional.
        assert_eq!(chip_sizes("xl", 1920.0, 0.0).title, 1351.0 / 64.0);
    }

    #[test]
    fn single_line_heights_dev_device_and_compact() {
        // base 1920 (offset 0): pitch 22 chips; .more fixed 25.
        for k in [ChipKind::AllDay, ChipKind::TimeTitle, ChipKind::TimeOnly, ChipKind::Group] {
            assert_eq!(chip_height(k, "base", 1920.0, 0.0, &F), 28.0, "{k:?}");
        }
        assert_eq!(chip_height(ChipKind::More, "base", 1920.0, 0.0, &F), 25.0);
        assert_eq!(chip_height(ChipKind::Spanbar, "base", 1920.0, 0.0, &F), 29.0); // floor wins
        assert_eq!(chip_height(ChipKind::Spanbar, "base", 1920.0, 2.0, &F), 30.0); // content wins
        // compact 1024: block .t 16 + the `.ev` strut line 20 -> 42; time-only 22; all-day 26.
        // D52 Q1 (owner-approved, narrow-media −2px): only the GROUP moves 26 -> 23, because a flex
        // row's cross size is the `.etitle` item's OWN box (floor(15*1.18) = 17) — the block-flow
        // chips keep max(strut 20, 17) = 20. Reverting `NARROW_TITLE_SHRINK` restores 23 -> 26.
        assert_eq!(chip_height(ChipKind::TimeTitle, "compact", 1024.0, 0.0, &F), 42.0);
        assert_eq!(chip_height(ChipKind::TimeOnly, "compact", 1024.0, 0.0, &F), 22.0);
        assert_eq!(chip_height(ChipKind::AllDay, "compact", 1024.0, 0.0, &F), 26.0);
        assert_eq!(chip_height(ChipKind::Group, "compact", 1024.0, 0.0, &F), 23.0);
        assert_eq!(chip_height(ChipKind::More, "compact", 1024.0, 0.0, &F), 25.0);
        assert_eq!(chip_height(ChipKind::Spanbar, "compact", 1024.0, 0.0, &F), 29.0);
    }

    #[test]
    fn title_lines_share_the_chip_budget_with_the_block_time() {
        // compact TimeTitle: 42 border box, 3px padding each side, `.t` block 16, title box 17.
        assert_eq!(title_lines(42.0, 100.0, 116.0, 17.0), 1, "narrow: the `.t` line took the budget");
        // inline `.t` (wide): the title starts on line 1, so two title lines still fit.
        assert_eq!(title_lines(48.0, 100.0, 100.0, 21.0), 2);
        // title-only chip (all-day) keeps both clamp lines; the floor is always one line.
        assert_eq!(title_lines(46.0, 0.0, 0.0, 20.0), 2);
        assert_eq!(title_lines(10.0, 0.0, 0.0, 20.0), 1);
    }

    #[test]
    fn size_offsets_shift_title_not_time_or_more() {
        // calendar.css:136 uses --event-time-size raw; .more is 16px + the offset (Q9, D52) — the
        // height here uses the gate's FIXED face, so only the size rule is under test.
        assert_eq!(chip_sizes("base", 1920.0, 2.0).time, 16.0);
        assert_eq!(chip_sizes("base", 1920.0, -2.0).title, 17.0);
        assert_eq!(chip_height(ChipKind::AllDay, "base", 1920.0, -2.0, &F), 26.0);
        assert_eq!(chip_height(ChipKind::AllDay, "base", 1920.0, 2.0, &F), 30.0);
        assert_eq!(chip_height(ChipKind::More, "base", 1920.0, 2.0, &F), 25.0);
        assert_eq!(more_font_px(2.0), 18.0, "D52 Q9: `.more` follows the size offset");
    }

    #[test]
    fn content_width_stays_fractional() {
        assert_eq!(chip_content_w(210.5625), 195.5625); // the dev device base state (border-left only)
        // D52 Q2 (owner-approved): the block `.t` keeps the media rule's `margin-right:0`
        // (1.5.26's later `:136` `margin-right:5px` shadowed it): 68.28125 -> 73.28125.
        assert_eq!(t_block_w(88.28125), 73.28125); // compact block .t = the whole content box
    }
}
