//! `cal_clamp` — T3(C5d3a) native port of the calendar chip LINE-CLAMPED HEIGHTS: every chip
//! kind's REAL `offsetHeight` under `-webkit-line-clamp` (`.ev` clamp 2, `.spanbar .spantitle`
//! clamp 1, `.ev.appcalgroup` `display:flex` EXEMPT — `calendar.css:104,131,186`), computed by
//! counting the C5d2 natural lines (`cal_wrap::wrap_title` on the T2 Measure seam) and keeping
//! only the first `clamp` line boxes. Gate: `tests/layout_cal_autofit_e2e.rs` against sanitized
//! WebKitGTK 2.52.6 captures of ONE synthetic full calendar rendered by the REAL app
//! (`renderCalendar` + pinned Date + generated titles, `tools/capture/capture_cal_autofit.sh`,
//! `fixtures/layout/webkit_cal_autofit_{1920x1080,1024x600}.json`), feeding these heights into
//! the C5c auto-fit (`cal_fit`) cell-by-cell.
//!
//! NO ellipsis/paint work here (out of scope, lands in the T5 renderer pixel-parity work): the
//! clamp's '…' is paint-only and does not move any layout rect — the layout tree keeps ALL
//! natural lines (C5d3 capture finding), only `offsetHeight` reflects the clamp.
//!
//! Rules (all capture-proven; C5d1 `cal_chip` single-line rules hold — this module adds the
//! multi-line part):
//! * `height = 6 + Σ(first min(natural, 2) line boxes)` for `.ev` (spec §4 table; base 28 for
//!   1 natural line, 50 for >= 2 — 6 + 22 × min(lines, 2)); line boxes are `line_box(etitle px)`
//!   for every title line, `line_box(time px)` for the compact block `.t` line (it owns its own
//!   line box, C5d1), and `max(strut, .t box)` for the wide-mode inline `.t` line (an inline run
//!   fattens ONLY line 1, the strut already covers the title lines).
//! * compact (`@media max-width:1500px`, block `.t`): the clamp counts the WHOLE box's lines,
//!   block-time line included, so a timed chip is `6 + floor(16×1.18) + one title line = 42` for
//!   any >= 1 title line — the compact TimeTitle height is line-count-insensitive.
//! * `.ev.appcalgroup` (`display:flex`, `calendar.css:186`) overrides `-webkit-box` -> the clamp
//!   NEVER applies: a wrapping group title grows the chip unclamped,
//!   `6 + max(titleLines × lt, floor(11×1.18))` (spec §4 group row), wrapped against the flex
//!   budget `content − hint width − gap 6px` (`calendar.css:186-188`).
//! * A `.spantitle` over one line is cut at clamp 1 but the `.spanbar`'s OWN height is unchanged
//!   (the flex row is the same single line box either way — the title box is one line box once
//!   clamped, same as the un-clamped single-line C5d1 formula).
use super::cal_chip::{
    chip_height as chip_height_1line, chip_sizes_at, line_box, media_narrow, media_shrink, ChipFaces, ChipKind, EV_PAD_V, GROUP_HINT_PX,
};
use super::cal_wrap::{wrap_title, wrap_title_cached, wrap_title_reference, Run, Measure, MONO_VAR_STACK};
use super::cal_wrap_cache::WrapCache;
use super::cal_wx_geom::FaceAt;
use super::wrap_tables::KeyBuilder;

/// `-webkit-line-clamp:2` on `.ev` (`calendar.css:104`).
pub const EV_CLAMP: usize = 2;
/// `.ev.appcalgroup` flex `gap:6px` (`calendar.css:186`) consumed before the hint.
pub const GROUP_GAP: f64 = 6.0;
/// `.appgroup-hint` `letter-spacing:.035em` at the 11px hint size (`calendar.css:188`).
pub const GROUP_HINT_LS: f64 = 0.035 * GROUP_HINT_PX;
/// The hint's fixed text (`calendar.css:188` / `cal_plan` renders `appgroup-hint:Open`).
pub const GROUP_HINT_TEXT: &str = "Open";

/// A candidate chip as `renderCalendar` builds it: kind + the two text runs. The group row's
/// `title` is the generated `"Chores · 3"` label (`cal_cells::group_title`).
#[derive(Clone, Copy, Debug)]
pub struct Chip<'a> {
    pub kind: ChipKind,
    pub title: &'a str,
    /// `.t` / `.spantime` text; empty for all-day / group / more.
    pub time: &'a str,
}

/// Everything clamp heights need besides the chip: tier tokens, the wrap budget (the FRACTIONAL
/// content width `cal_chip::chip_content_w(evlist_w)`), the title font the widths measure under,
/// and the fixed-face set (`ChipKind::More` reuses the C5d1 single-line formula).
pub struct ClampCtx<'a> {
    pub tier: &'a str,
    pub viewport_w: f64,
    /// settings `calendarTextSize` offset in px (device 0; the 1.5.26 grid is HALF-stepped:
    /// -1, -0.5, 0, 0.5, 1 — `settings-runtime.js:61`, so this is a real f64).
    pub size_offset: f64,
    /// Line-wrap content width for THIS cell's chips (`chip_content_w(evlist_w)`).
    pub budget: f64,
    /// `--dash-calendar-event-font` (default preset `.sans`).
    pub title_stack: &'a str,
    /// `calendarTextWeight` (device 700).
    pub weight: u32,
    pub faces: &'a ChipFaces,
    /// The narrow-media title shrink already resolved for this pass (Q1): `cal_chip::media_shrink`
    /// in production, `0.0` when a gate replays a 1.5.26 capture at its own typography.
    pub title_minus: f64,
}

/// Clamp layout of one chip: border-box height (exactly what the autofit pipeline reads as
/// `chip.offsetHeight`), the natural line count, and the visible line count after the clamp.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChipClamp {
    pub height: f64,
    pub natural: usize,
    pub visible: usize,
}

/// Border-box height of one clamped chip — the single entry point the C5c auto-fit consumes.
pub fn chip_height(chip: &Chip, ctx: &ClampCtx, measure: Measure) -> f64 {
    chip_clamp(chip, ctx, measure).height
}

/// [`chip_height`] on a caller-owned line-table cache (C5d3b): the same numbers, and a calendar
/// whose titles did not change shapes nothing at all.
pub fn chip_height_cached(chip: &Chip, ctx: &ClampCtx, measure: Measure, cache: &mut WrapCache) -> f64 {
    chip_clamp_cached(chip, ctx, measure, cache).height
}

/// Clamp layout of one chip (height + line counts, the counts are gate diagnostics).
pub fn chip_clamp(chip: &Chip, ctx: &ClampCtx, measure: Measure) -> ChipClamp {
    chip_clamp_mode(chip, ctx, measure, &mut Mode::Plain)
}

/// [`chip_clamp`] with the caller's line-table cache (identical results, see [`chip_height_cached`]):
/// quantized advance tables shared across chips and lines, plus the chip-height memo — a calendar
/// whose titles and budgets did not change walks no line at all. Like `Replay::measure_cached` the
/// cache is only valid for the font state it was filled with, so it belongs next to the `Replay`
/// that measures with it.
pub fn chip_clamp_cached(chip: &Chip, ctx: &ClampCtx, measure: Measure, cache: &mut WrapCache) -> ChipClamp {
    let key = height_key(chip, ctx);
    if let Some(c) = cache.height(&key) {
        return c;
    }
    let mut mode = Mode::Cached(cache);
    let c = chip_clamp_mode(chip, ctx, measure, &mut mode);
    drop(mode);
    cache.record_height(key, c);
    c
}

/// The [`WrapCache`] height-memo key (C5d3b): every input the clamp reads, so a memoised entry can
/// only be served to a chip the uncached clamp would have answered identically. Destructured
/// EXHAUSTIVELY on purpose — a new `Chip`, `ClampCtx`, `ChipFaces` or `FaceAt` field, or a new
/// `ChipKind` variant, fails to compile here until it joins the key, so the memo cannot silently
/// go stale against an input it forgot to read. The `Measure`'s font state is deliberately not in
/// the key: the cache belongs to the renderer that fills it (same rule as `Replay`'s own measure
/// cache), and `chip_sizes`/`line_box` are pure functions of the fields hashed here. Public only
/// so `tests/layout_cal_wrap_equiv.rs` can prove one changed field moves the key.
pub fn height_key(chip: &Chip<'_>, ctx: &ClampCtx<'_>) -> [u64; 4] {
    let Chip { kind, title, time } = *chip;
    let ClampCtx { tier, viewport_w, size_offset, budget, title_stack, weight, faces, title_minus } = *ctx;
    let mut k = KeyBuilder::new();
    match kind {
        ChipKind::AllDay => k.byte(1),
        ChipKind::TimeTitle => k.byte(2),
        ChipKind::TimeOnly => k.byte(3),
        ChipKind::Group => k.byte(4),
        ChipKind::More => k.byte(5),
        ChipKind::Spanbar => k.byte(6),
    }
    k.bytes(title.as_bytes());
    k.sep();
    k.bytes(time.as_bytes());
    k.sep();
    k.bytes(tier.as_bytes());
    k.sep();
    k.f64(viewport_w);
    k.f64(size_offset);
    k.f64(title_minus);
    k.f64(budget);
    k.bytes(title_stack.as_bytes());
    k.sep();
    k.u32(weight);
    // The group row's hint and the mono `.t` metrics are constants of the CSS (`GROUP_HINT_*`,
    // `MONO_VAR_STACK` at `s.time`), so nothing else about the chip can move a height.
    let ChipFaces { dm16 } = faces;
    let FaceAt { adv, ascent, descent, line_gap } = *dm16;
    for v in [adv, ascent, descent, line_gap] {
        k.f32(v);
    }
    k.finish()
}

/// [`chip_clamp`] on the C5d3a reference breaker — for the C5d3b equivalence gate and the
/// before/after bench only, never production (`cal_wrap_reference`).
pub fn chip_clamp_reference(chip: &Chip, ctx: &ClampCtx, measure: Measure) -> ChipClamp {
    chip_clamp_mode(chip, ctx, measure, &mut Mode::Reference)
}

/// Which breaker a clamp runs on (C5d3b). All three return the same [`ChipClamp`].
enum Mode<'c> {
    Reference,
    Plain,
    Cached(&'c mut WrapCache),
}

fn wrap_title_mode(mode: &mut Mode<'_>, runs: &[Run], budget: f64, measure: Measure) -> Vec<usize> {
    match mode {
        Mode::Reference => wrap_title_reference(runs, budget, measure),
        Mode::Plain => wrap_title(runs, budget, measure),
        Mode::Cached(c) => wrap_title_cached(runs, budget, measure, c),
    }
}

/// The body shared by every entry point, so the modes cannot drift apart.
fn chip_clamp_mode(chip: &Chip, ctx: &ClampCtx, measure: Measure, mode: &mut Mode<'_>) -> ChipClamp {
    let s = chip_sizes_at(ctx.tier, ctx.viewport_w, ctx.size_offset, ctx.title_minus);
    // `.etitle`'s own line box (Q1 shrinks it below 1500 px) and — for the BLOCK-flow chips — the
    // line box the `.ev` strut imposes on the same line: `line-height:1.18` is a unitless number,
    // so `.ev`'s own box is `floor(1.18 × --event-title-size)` and max() wins (calendar.css:97,137).
    let lt_title = line_box(s.etitle);
    let lt = lt_title.max(line_box(s.title));
    let tb = line_box(s.time); // mono `.t` line box
    match chip.kind {
        // nowrap / fixed single-line kinds: identical to C5d1, the clamp cannot apply.
        ChipKind::More | ChipKind::TimeOnly | ChipKind::Spanbar => ChipClamp {
            height: chip_height_public(chip.kind, ctx),
            natural: 1,
            visible: 1,
        },
        // flex row -> clamp INACTIVE: unclamped height 6 + max(natural*lt, hint box).
        ChipKind::Group => {
            let hint = hint_run();
            let hw = match mode {
                Mode::Reference | Mode::Plain => hint.width(measure),
                Mode::Cached(c) => hint.width_cached(measure, c),
            };
            let gw = (ctx.budget - (hw + GROUP_GAP)).max(1.0);
            let starts = wrap_title_mode(mode, &[Run::title(chip.title, ctx.title_stack, s.etitle, ctx.weight)], gw, measure);
            let n = starts.len();
            // flex row: the cross size is the tallest flex ITEM's own box — `.etitle` at its own
            // size, no parent strut (`calendar.css:186`).
            ChipClamp { height: 2.0 * EV_PAD_V + (n as f64 * lt_title).max(line_box(GROUP_HINT_PX)), natural: n, visible: n }
        }
        ChipKind::AllDay => {
            let starts = wrap_title_mode(mode, &[Run::title(chip.title, ctx.title_stack, s.etitle, ctx.weight)], ctx.budget, measure);
            let n = starts.len();
            let vis = n.min(EV_CLAMP);
            ChipClamp { height: 2.0 * EV_PAD_V + vis as f64 * lt, natural: n, visible: vis }
        }
        ChipKind::TimeTitle => {
            let narrow = media_narrow(ctx.viewport_w);
            let t_run = Run::time(chip.time, s.time);
            let title_run = Run::title(chip.title, ctx.title_stack, s.etitle, ctx.weight);
            // wide: `.t` is an inline nowrap prefix of line 1; compact: `.t` is a BLOCK owning
            // its own line box and the title wraps at the full budget below it (C5d1).
            let starts = if narrow {
                wrap_title_mode(mode, &[title_run], ctx.budget, measure)
            } else {
                wrap_title_mode(mode, &[t_run, title_run], ctx.budget, measure)
            };
            let t_lines = usize::from(narrow);
            let natural = t_lines + starts.len();
            let vis = natural.min(EV_CLAMP);
            // per-line boxes: compact block `.t` owns line 1 (`tb`); the wide inline `.t` run
            // fattens ONLY line 1 to max(lt, tb); every other line is `lt`.
            let mut boxes: Vec<f64> = Vec::with_capacity(vis);
            if t_lines == 1 && vis >= 1 {
                boxes.push(tb);
            }
            if boxes.len() < vis {
                boxes.push(if t_lines == 0 { lt.max(tb) } else { lt });
            }
            while boxes.len() < vis {
                boxes.push(lt);
            }
            ChipClamp { height: 2.0 * EV_PAD_V + boxes.iter().sum::<f64>(), natural, visible: vis }
        }
    }
}

/// The chip's height with its title cut to ONE line (`.ev.autofit-oneline`), for a crowded day.
/// Unchanged for a row that has no second line to give up: a group row (flex, never clamped) and a
/// timed row at 1500 px and below, whose second line is the title itself.
pub fn one_line_height(c: &ChipClamp, kind: ChipKind, ctx: &ClampCtx) -> f64 {
    let s = chip_sizes_at(ctx.tier, ctx.viewport_w, ctx.size_offset, ctx.title_minus);
    let lt = line_box(s.etitle).max(line_box(s.title));
    match kind {
        ChipKind::AllDay if c.visible > 1 => 2.0 * EV_PAD_V + lt,
        ChipKind::TimeTitle if c.visible > 1 && !media_narrow(ctx.viewport_w) => 2.0 * EV_PAD_V + lt.max(line_box(s.time)),
        _ => c.height,
    }
}

/// The `.appgroup-hint` mono run (11px, weight 700, `letter-spacing:.035em`, nowrap).
pub fn hint_run<'a>() -> Run<'a> {
    Run {
        text: GROUP_HINT_TEXT,
        stack: MONO_VAR_STACK,
        weight: 700,
        px: GROUP_HINT_PX as f32,
        ls: GROUP_HINT_LS as f32,
        nowrap: true,
        margin_right: 0.0,
    }
}

/// Single-line kinds delegate to the C5d1 box model unchanged.
fn chip_height_public(kind: ChipKind, ctx: &ClampCtx) -> f64 {
    chip_height_1line(kind, ctx.tier, ctx.viewport_w, ctx.size_offset, ctx.faces)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::calendar::cal_wx_geom::FaceAt;
    const DM16: FaceAt = FaceAt { adv: 9.6, ascent: 15.872, descent: 4.96, line_gap: 0.0 };
    const F: ChipFaces = ChipFaces { dm16: DM16 };

    /// Synthetic measure like cal_wrap's: title chars 10px, spaces 5px, mono chars 8px.
    fn m(text: &str, stack: &str, _w: u32, _px: f32, _ls: f32) -> f64 {
        if stack == MONO_VAR_STACK {
            return text.chars().count() as f64 * 8.0;
        }
        text.chars().map(|c| if c == ' ' { 5.0 } else { 10.0 }).sum()
    }

    fn ctx<'a>(tier: &'a str, vw: f64, budget: f64) -> ClampCtx<'a> {
        ClampCtx { tier, viewport_w: vw, size_offset: 0.0, budget, title_stack: "sans-test", weight: 700, faces: &F, title_minus: media_shrink(vw) }
    }

    fn chip<'a>(kind: ChipKind, title: &'a str, time: &'a str) -> Chip<'a> {
        Chip { kind, title, time }
    }

    #[test]
    fn clamped_heights_match_the_spec_table() {
        // base 1920 (lt=22, tb=18): 1-char budget 195.5625 model -> ~19 chars/line.
        let c = chip(ChipKind::AllDay, "short", "");
        let l = chip_clamp(&c, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (28.0, 1, 1));
        // 3 natural lines -> clamp 2: 6 + 22*2 = 50 (capture-proven base clamp height).
        let long = "a".repeat(45);
        let c = chip(ChipKind::AllDay, &long, "");
        let l = chip_clamp(&c, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (50.0, 3, 2));
        // wide timed chip: inline .t fattens line 1 only (max(22,18)=22): same heights.
        let c = chip(ChipKind::TimeTitle, &long, "09:00");
        let l = chip_clamp(&c, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (50.0, 3, 2));
        // compact block .t owns line 1 (16): 45 chars at 7/line = 7 title lines + the block-time
        // line = 8 natural -> clamp 2: 6 + 16 + 20 = 42. D52 Q1 does NOT move this: the title's
        // 15px box sits inside the `.ev` strut's 20px line (`line-height:1.18` is unitless, so the
        // block's line box is max(20, 17)); only the glyphs and the wrap change.
        let c = chip(ChipKind::TimeTitle, &long, "09:00");
        let l = chip_clamp(&c, &ctx("compact", 1024.0, 73.28125), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (42.0, 8, 2));
        // compact all-day 45 chars at 7/line = 7 natural lines -> clamp 2: 6 + 20*2 = 46 (strut).
        let c = chip(ChipKind::AllDay, &long, "");
        let l = chip_clamp(&c, &ctx("compact", 1024.0, 73.28125), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (46.0, 7, 2));
    }

    #[test]
    fn group_rows_escape_the_clamp() {
        // 3 title lines at compact (D52 Q1: the `.etitle` FLEX ITEM's own box is floor(15*1.18) =
        // 17, no parent strut in a flex row): 6 + 3*17, NO clamp (flex display overrides
        // -webkit-box, calendar.css:186); short group keeps the single-line C5d1 height 28 at base.
        let short = chip(ChipKind::Group, "Chores · 3", "");
        let l = chip_clamp(&short, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!((l.height, l.natural), (28.0, 1));
        let long = "a".repeat(220);
        let c = chip(ChipKind::Group, &long, "");
        let l = chip_clamp(&c, &ctx("compact", 1024.0, 73.28125), &mut m);
        assert!(l.natural >= 3);
        assert_eq!(l.height, 6.0 + 17.0 * l.natural as f64); // Q1: the flex item's own 15px box
        assert_eq!(l.natural, l.visible, "group is never clamped");
    }

    #[test]
    fn hint_box_floor_and_empty_title() {
        // 11px hint box floor floor(11*1.18)=12 never beats a title line (>= 16/18/20), and an
        // empty title is one line by CSS (line box paints) -> single-line heights.
        let c = chip(ChipKind::Group, "Chores · 1", "");
        let l = chip_clamp(&c, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!(l.height, 28.0);
        let c = chip(ChipKind::AllDay, "", "");
        let l = chip_clamp(&c, &ctx("base", 1920.0, 195.5625), &mut m);
        assert_eq!((l.height, l.natural, l.visible), (28.0, 1, 1));
    }

    #[test]
    fn single_line_kinds_delegate_to_c5d1() {
        let c = chip(ChipKind::More, "", "");
        assert_eq!(chip_height(&c, &ctx("base", 1920.0, 195.5625), &mut m), 25.0);
        let c = chip(ChipKind::TimeOnly, "", "09:00");
        assert_eq!(chip_height(&c, &ctx("compact", 1024.0, 73.28125), &mut m), 22.0);
        let t400 = "a".repeat(400);
        let c = chip(ChipKind::Spanbar, &t400, "09:00");
        // clamp 1 keeps the flex row at its single-line height; 400 chars change nothing.
        assert_eq!(chip_height(&c, &ctx("base", 1920.0, 195.5625), &mut m), 29.0);
    }
}
