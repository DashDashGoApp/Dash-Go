#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F3b-4c — the last two 1.5.26 GEOMETRY preferences reach the native layout: `rowHeight` and
//! `sidebarWidth`.
//!
//! 1.5.26: `settings-runtime.js:10` defaults `rowHeight: 210, sidebarWidth: 380`; `:277` accepts
//! ANY finite `+s[k]` (ints, fractions, numeric strings); `:282-283` writes
//! `--dash-rowheight-preference` / `--dash-sidebarwidth-preference` in px; `base.css` consumes each
//! through a tier clamp — `--rowheight: clamp(var(--tier-rowheight-min), var(--pref),
//! var(--tier-rowheight-max))` and the same shape for `--sidebarwidth`. So the SETTING is a raw
//! preference and the TIER clamps it.
//!
//! Natively both clamps already existed and were fed HARDCODED constants:
//! `cal_geom::row_height(tier, 210.0)` (`scene_build/calendar.rs`, `visual/feed_calendar.rs`) and
//! `agenda_geom::sidebar_width(fit, 380.0)` (`layout/sidebar_geom.rs::sb_sizes`, plus the
//! `AgendaSizes::new(.., 380.0, ..)` the sidebar pass builds). Now `data::geomtype::GeomType`
//! resolves the two raw preferences once per pass and feeds those call sites, so the preference
//! moves: (i) every calendar week row / cell / chip box (row pitch = the clamped row height),
//! (ii) the sidebar column and every box inside it — clock, agenda list and rows, weather — and
//! with it every agenda row's content x/width (the `.at` column and the `.agtitle` wrap width).
//! Tier bounds (`cal_geom::tier_tokens`, `agenda_geom::sidebar_width`): rowheight base 150..280 /
//! compact 132..168; sidebarwidth base 300..520 / compact 280..340. The 1920x1080 fixture profile
//! is the `base` tier, the 1024x600 one `compact`.
//!
//! Painted bounds vs CSS box: a `paint_box` bbox carries the element's own border (a `div.weekrow`
//! of height h paints h+2, its top-clipped first row h+1) and is intersected with the scroll clip,
//! so rows below the wrap report a negative height — the geometry is still laid out there, which is
//! exactly what the pitch assertions below read.
//!
//! Asserts:
//! (a) untouched settings ≡ explicit `{rowHeight: 210, sidebarWidth: 380}` (identical item-hash
//!     vectors) and both fold to the pinned FNV-1a witness of the pre-F3b-4c build, per viewport
//!     (626 items at 1920x1080, 618 at 1024x600);
//! (b) `rowHeight: 240`: at 1920x1080 (base 150..280) every interior `div.weekrow` paints 242
//!     (= 240 + its 2px border) with a 240 pitch (default 210/212), `#calwrap` un-moved and nothing
//!     painted outside it; at 1024x600 (compact 132..168) it CLAMPS to 168 — byte-identical to the
//!     210 default, which already clamped to 168 (the clamp, not 240);
//! (c) `sidebarWidth: 420`: at 1920x1080 `div#sidebar`/`section#agenda`/`div#agendalist` paint 421
//!     wide (min(420, 520) + the 1px column border) with their left edge 40px further left, and the
//!     first agenda day label + time column move -40 in x / +40 in w with unchanged height (all 26
//!     label boxes shift by -40); a preference below the tier min clamps to 300; at 1024x600 the
//!     same value clamps to the compact max 340, i.e. byte-identical to the 380 default;
//! (d) a `rowHeight`-only change through `DashboardBuilder::refresh` dirties exactly
//!     `["agenda", "calendar"]` and a `sidebarWidth`-only change exactly `["agenda", "clock",
//!     "side", "weather"]`; a no-change refresh dirties nothing;
//! (e) F3b-4d: the app grid's `1fr` CALENDAR column follows the same preference — through the LIVE
//!     chrome (`kiosk::scene::chrome_for`), `#calwrap` = `vw - sidebar - 3` and the two columns
//!     TILE (no overlap, no gap), at the base tier and clamped at the compact one.
// The harness (the fixture `Ctx`, the two builds, the live-chrome seam, the painted-box and hash
// helpers) lives in `geom_prefs_shared/` — F3b-4d's calendar-column test pushed this file past the
// 400-line guard, so the shared part moved rather than the assertions shrinking (size_guard.rs).
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

use serde_json::json;

/// (a) The resolved defaults are the shipped constants, untouched settings and explicitly written
/// defaults build the SAME scene, and that scene still folds to the pinned pre-F3b-4c witness — the
/// byte-identity gate for this change.
#[test]
fn default_geometry_preferences_are_byte_identical() {
    if !gated() {
        return;
    }
    let d = GeomType::from_settings(&Settings::default());
    assert_eq!((d.row_height_px, d.sidebar_width_px), (210.0, 380.0), "the resolved defaults are the shipped 210/380");
    // F3c-1 re-pins these witnesses deliberately: commit dd2e5ad ("kiosk: launcher button paints
    // its rounded border and dots (F3c-1)") changed ONLY the box-border raster (render/boxes.rs),
    // a `box_geom` test accessor and a chrome.rs comment — it moves no scene item's content hash,
    // so the re-pin is a VERIFIED NO-OP: old -> new fold per viewport is 51ca7e5f78112e61 ->
    // 51ca7e5f78112e61 (626 items) and 265161dffdd80fde -> 265161dffdd80fde (618 items), re-run
    // green on this branch. Nothing else pinned here changed. The PIXEL witness —
    // goldens/x86_64.digests (tests/oracle.rs) — legitimately moves here: the launcher chrome is
    // painted on all four golden scenes, so day/main/menu/osk digests are re-blessed to
    // 2f068c12/724e2ceb/2dd20711/030407ad; the only raster delta on every scene is the launcher
    // button's rounded border (verified: fixtures contain exactly ONE rounded multi-side
    // partial-border box, id=cblaunch, on each scene — the event-chip/divider single-side bars
    // keep the byte-identical square path). goldens/aarch64.digests is NOT re-blessed here (the
    // oracle is x86-gated; it must be re-blessed on aarch64 before that arch's oracle next runs).
    // The per-crop witness fixtures/visual/gate_digests.json (tests/visual_gate.rs) likewise
    // re-pins EXACTLY its 4 launcher-chrome crops (6a_launcher_grid + 6b_osk_keyboard, both
    // viewports) via the test's blessed DASHGO_VISUAL_GATE_UPDATE=1 path; no other crop moved.
    // F3c-2 re-pins the 1920x1080 witness DELIBERATELY: commit "kiosk: the message lane fits its
    // text (F3c-2)" stops the lane from painting a size its fit rejected and lays the two line
    // slots out at the line-height of the lines actually fitted, so the `#comptext` slots of the
    // the default (empty-message) lane move from pitch 69 (2*69 = 138px in a 98px box, so slot 2
    // sat at 1037..1080 and was clipped at the lane's bottom edge) to pitch 65, and the 1024x600
    // lane's from 25 to 23, so both slots now sit inside the lane's own box. Item counts are
    // UNCHANGED (626 / 618) — only the two `#comptext` slot rects moved. Old -> new folds:
    // 51ca7e5f78112e61 -> 3e7a7e3324af5e7f (1920x1080), 265161dffdd80fde -> 6565ac4820ebad74
    // (1024x600). Nothing else was re-pinned.
    // F3 re-pins the default scene DELIBERATELY: 1.5.26 paints `#sun > .suntimes > #sunrise/#sunset`
    // EVERY day (they are visible in the committed capture, which carried no sun times), so the
    // default build gains those two text runs: item counts 626 -> 628 / 618 -> 620, and the folds
    // 3e7a7e3324af5e7f -> 7b2651d2638719c1 (1920x1080), 6565ac4820ebad74 -> 9e082cc6fc543c3a
    // (1024x600). Nothing else moved (the stale pill stays hidden: no cache, no stale calendar).
    // FX1-A re-pins the default scene DELIBERATELY: `#comptext` is the 1.5.26 flex row's box, which
    // starts after `#sun`'s FULL width (moon slot + 14 px gap + the `.suntimes` column) instead of
    // after the moon slot alone, is capped by `max-width:min(82%,calc(100vw - 360px))` and is
    // `text-align:center` — so the two `#comptext` slot rects move (1920x1080: x 182 -> 269.5,
    // w 1285 -> 1202) and their runs centre. Item counts are UNCHANGED (628 / 620). Old -> new
    // folds: 7b2651d2638719c1 -> 98f558c6cd310400 (1920x1080), 9e082cc6fc543c3a ->
    // e3ece2bddf2857d6 (1024x600).
    // FX13 re-pins both witnesses DELIBERATELY: the sidebar's UV/AQI pill wraps its TEXT on the
    // hinted mono advance (`sidebar_wx::wxnow_box` -> `cal_wrap::quantized_width`) but the painter
    // used the shaped one, so the default payload's `AQI 55 Moderate` pill painted a SECOND line
    // box outside its own 22 px pill; that run is gone, so item counts 639 -> 638 / 634 -> 633 and
    // the folds dbca9912c8d455e7 -> e6ff20d7be90cb49 (1920x1080), 573cf748d3bb8c6d ->
    // d2ebffa2f8249ec1 (1024x600). The renderer's per-side border colour moves no item (same
    // rects/colours in the list), so nothing else is re-pinned here.
    // D52 (FX80) re-pins BOTH witnesses DELIBERATELY: quirks Q17/Q18 (the agenda day label is one
    // line, the `.at` time column is fixed at the 24-hour width) move the agenda rows the section
    // paints — at 1920x1080 label block 5's second line box is gone and one 12-hour row's title
    // stops being pushed right (item count unchanged at 638); at 1024x600 the compact tier's
    // one-line labels collapse every wrapped `.lbl` run (10 blocks x 2 lines -> 1), so the item
    // count drops 633 -> 619. Nothing outside the agenda section moves (`[agenda]` is the ONLY
    // dirty section for these quirks; Q16 is a no-op at the base tier and the compact spacing is
    // pinned per box in fixtures/layout/d52_*). Old -> new folds: e6ff20d7be90cb49 ->
    // 40b7ae45ff8e4e8b (1920x1080), d2ebffa2f8249ec1 -> 6f17efe976a5d5e5 (1024x600). Reverting the
    // agenda_geom sizes back to the static 1.5.26 block restores both old folds exactly.
    // D52 FX80+FX81 COMBINED (integ-m61 merge): FX80's one-line agenda labels (633 -> 619) and FX81's
    // narrow −2px chip titles (+5 surviving chips/`+N more` rows) land together at 1024x600:
    // 624 items, fold 0xb4e5b7c37f170016 (FX80 alone 6f17efe976a5d5e5/619, FX81 alone
    // 42b75441c274c60a/638). 1920x1080 is FX80's 40b7ae45ff8e4e8b (FX81 moves nothing there).
    // FX92 (D52 Q2: the compact block `.t` takes one of the chip's two clamped lines) — 7 chips that
    // painted a second title line 11px BELOW their own 42px box now paint one run each, so 1024x600
    // is 617 items, fold 0x76df9c52d0a9e19e (FX80+FX81 alone: 624/0xb4e5b7c37f170016). 1920x1080
    // does not move: the block `.t` is a <=1500px media rule. Proof: the WebKit capture's `.ev`
    // boxes at 1024 are 42px tall (title-only 46) = `.t` 16 + ONE 20px title line, and
    // tests/scene_calendar.rs now pins the same 213-item calendar scene.
    // OT5-1 (D52 base flip) re-pins the 1920x1080 fold (the same re-pin `tests/cal_firstday.rs`
    // carries): Balanced halos, the element-owned agenda/`#wx14` mask fades, the base alert banner.
    // Item count unchanged, so this is a paint-only move: 0x40b7_ae45_ff8e_4e8b -> 0x9b8f_40c4_31a0_93ce.
    // OT10 re-pins BOTH witnesses DELIBERATELY: the Balanced `#snapback` halo
    // (`calendar.css:146` `box-shadow:0 2px 14px rgba(0,0,0,.5)`; the Lite table's `none` override
    // is what the kiosk painted until now). It moves ONE item's paint — the button's box — so the
    // counts are unchanged (638 / 617) and every other item's hash is untouched; the fold moves
    // because that box item's bbox grows to the blur reach and carries the shadow.
    // 0x9b8f_40c4_31a0_93ce -> 0x94de_673f_a3cd_f6d1 (1920x1080), 0x76df_9c52_d0a9_e19e ->
    // 0xe8ad_a408_eb01_572c (1024x600).
    // Soak fixround P1 (2026-12-08) re-pins BOTH witnesses: the hum-row selector fix
    // (scene_build/weather.rs now_text + layout/sidebar_wx hum_node) changes the TEXT of the
    // `div.meta[2]>span.sub[1]` item — from the concatenated feels+wind string (the bug) to the
    // humidity value. Delta evidence (temporary tests/zz_foldprobe.rs, deleted after the re-pin):
    // item counts UNCHANGED (638 / 617) and EXACTLY TWO item hashes move, both owned by that
    // hum-row owner key (1920: item 509, 1024: item 488); every other item in both scenes is
    // byte-identical.
    // 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea (1920x1080), 0xe8ad_a408_eb01_572c ->
    // 0xc587_e5e9_182b_cfde (1024x600).
    // 2.1.2 re-pins BOTH witnesses: an agenda title now paints only the two lines its row holds, the
    // second ending in `…` (it used to print every line, over the rows below). Item-by-item diff:
    // only `span.agtitle` runs differ (1920: 15 gone / 3 changed, 1024: 12 / 3), counts 638 -> 626 and
    // 617 -> 608. Against WebKit's own screenshot the agenda crop improves, MAD 9.032 -> 5.954.
    for (wh, pin, n) in [("1920x1080", 0x2c62_1c4d_bde6_7925u64, 626usize), ("1024x600", 0x998a_ea9e_63c4_41b7u64, 608)] {
        let c = ctx(wh);
        let untouched = build(&c, |_| {});
        let explicit = build(&c, |s| {
            raw_set(s, "rowHeight", json!(210));
            raw_set(s, "sidebarWidth", json!(380));
        });
        assert_eq!(hashes(&untouched), hashes(&explicit), "{wh}: explicit 210/380 must be byte-identical to untouched settings");
        assert_eq!(untouched.items.len(), n, "{wh}: item count");
        assert_eq!(fold(&untouched), pin, "{wh}: the untouched build must still fold to the pinned pre-F3b-4c witness");
        println!("{wh} (a): {n} items byte-identical, fold {:016x}", fold(&untouched));
    }
}

/// The week-row geometry contract for one viewport: `rh` is what the tier makes of `pref`, rows
/// pitch by exactly `rh`, an unclipped row paints `rh` + 2px of border, the wrap never moves and
/// nothing calendar-sized escapes it.
fn row_geometry(wh: &str, pref: f64, rh: f32, wrap_bottom: f32) -> Vec<[f32; 4]> {
    let c = ctx(wh);
    let sc = build(&c, |s| raw_set(s, "rowHeight", json!(pref)));
    let rows = leaf(&sc, "div.weekrow");
    assert_eq!(rows.len(), 13, "{wh}: the fixture lays out 13 week rows (the wrap clips them)");
    // Pitch: every row after the top-clipped first sits exactly `rh` below its predecessor —
    // including rows laid out below the clip, whose painted height is negative.
    for i in 2..rows.len() {
        assert_eq!(rows[i][1], rows[i - 1][1] + rh, "{wh}: week row {i} must sit exactly {rh}px below row {}: {:?} vs {:?}", i - 1, rows[i], rows[i - 1]);
    }
    // `p` = the scroll port's top: the first row's box starts exactly there, so its own top border
    // is clipped and it paints rh+1, not rh+2. Only rows fully inside the port count as interior.
    let p = c.chrome.port[1] as f32;
    let mut interior = 0;
    for r in &rows {
        if r[1] > p + 1.0 && r[1] + r[3] < wrap_bottom {
            assert_eq!(r[3], rh + 2.0, "{wh}: an interior week row must paint {rh} + its 2px border: {r:?}");
            interior += 1;
        }
    }
    assert!(interior >= 1, "{wh}: the interior-row check needs at least one unclipped row");
    // The preference never moves the wrap (it is viewport-derived), and no calendar box escapes it.
    // `CalChrome::wrap` is the CSS-precision f64 rect; painted bboxes are f32.
    let r = c.chrome.wrap;
    let w: [f32; 4] = [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
    assert_eq!(one(&sc, "section#calwrap"), [w[0], w[1], w[2] + 1.0, w[3] + 1.0], "{wh}: #calwrap is viewport-derived and must not move with the preference");
    // The row-height contract against the wrap: every box in the week-row subtree stays inside it
    // (rows below the port are clipped away, never painted past the bottom). The `#calhead` weekday
    // labels are NOT included: the compact tier already paints its last label past the wrap's right
    // edge in the untouched build (a WebKit-faithful overflow this change does not touch).
    let mut clipped = 0;
    for it in &sc.items {
        if it.owner.as_deref().unwrap_or("").contains("div.weekrow") {
            assert!(it.bbox[3] <= w[1] + w[3] + 1.0 && it.bbox[1] >= w[1] - 1.0 && it.bbox[0] >= w[0] - 1.0 && it.bbox[2] <= w[0] + w[2] + 1.0, "{wh}: a week-row box paints outside #calwrap {w:?}: {:?} {:?}", it.owner, it.bbox);
            clipped += 1;
        }
    }
    assert!(clipped >= 20, "{wh}: the wrap-containment check needs real row content, got {clipped} boxes");
    leaf(&sc, "div.daycell")
}

/// (b) `rowHeight: 240` reaches the week-row geometry at the base tier (150..280 → 240) and CLAMPS
/// to the compact max (168) at 1024x600, where the 210 default already clamped to 168.
#[test]
fn row_height_preference_clamps_per_tier() {
    if !gated() {
        return;
    }
    // The preference is stored raw; the layout function clamps it (that is `cal_geom::row_height`).
    let g = GeomType::from_settings(&{
        let mut s = Settings::default();
        raw_set(&mut s, "rowHeight", json!(240));
        s
    });
    assert_eq!(g.row_height_px, 240.0, "GeomType stores the raw preference — clamping is the layout's job");

    // 1920x1080 = base tier (150..280): 240 fits, so rows grow by exactly 30.
    let cells210 = row_geometry("1920x1080", 210.0, 210.0, 950.0);
    let cells240 = row_geometry("1920x1080", 240.0, 240.0, 950.0);
    assert_eq!(cells210.len(), cells240.len(), "the same cell count in both builds");
    let grew = cells210.iter().zip(&cells240).filter(|(a, b)| (b[3] - a[3]).abs() > 0.5).count();
    assert!(grew >= 5, "the row-height preference must move real cell boxes, not just the row frame ({grew} of {} cells moved)", cells210.len());
    assert_ne!(hashes(&build(&ctx("1920x1080"), |_| {})), hashes(&build(&ctx("1920x1080"), |s| raw_set(s, "rowHeight", json!(240)))));
    println!("1920x1080 (b): row pitch/height 210 -> 240, {grew} cell boxes moved");

    // 1024x600 = compact tier (132..168): 240 CLAMPS to 168 — and the 210 default already clamped
    // to 168, so both builds are byte-identical. That is the clamp, asserted; not the value 240.
    let cells_a = row_geometry("1024x600", 210.0, 168.0, 482.0);
    let cells_b = row_geometry("1024x600", 240.0, 168.0, 482.0);
    assert_eq!(cells_a, cells_b, "compact: 210 and 240 both clamp to the tier max 168, so the cells must match exactly");
    println!("1024x600 (b): rowHeight 240 clamped to 168 == the 210 default's clamp ({} cell boxes identical)", cells_a.len());
}

/// (c) `sidebarWidth: 420` reaches the sidebar column and every agenda box inside it; a preference
/// below the tier min clamps up; at the compact tier the same value clamps down to 340.
#[test]
fn sidebar_width_preference_moves_the_column_and_the_agenda_rows() {
    if !gated() {
        return;
    }
    let w420 = |s: &mut Settings| raw_set(s, "sidebarWidth", json!(420));
    // Base tier 300..520, so 420 is honoured. Each box paints 1px wider than its CSS width (the
    // column's border) and is anchored to the viewport's right edge, so the left edge moves too.
    let c = ctx("1920x1080");
    let base = build(&c, |_| {});
    let wide = build(&c, w420);
    assert_eq!(one(&base, "div#sidebar"), [1539.0, 0.0, 381.0, 1080.0], "the default 380 preference: 380 + the 1px column border, right-anchored at 1920");
    assert_eq!(one(&wide, "div#sidebar"), [1499.0, 0.0, 421.0, 1080.0], "420 must be min(420, 520) = 420 (+1 border) and 40px wider on BOTH edges");
    assert_eq!(one(&wide, "section#agenda"), [1499.0, 0.0, 421.0, 595.0], "the agenda section follows the column width");
    let al = one(&wide, "div#agendalist");
    assert_eq!([al[0], al[2]], [1499.0, 421.0], "the agenda list follows the column width");
    assert_eq!(al[1] + al[3], 595.0, "the list's bottom stays pinned by the agenda section ({} + {})", al[1], al[3]);
    assert_eq!(al[1], 169.0, "a wider column scales the clock digits, so the agenda head is 3px taller (166 -> 169) and the list top follows");
    // One concrete agenda row: the day label content box (x = col_x + 20 pad, w = sw - 40 content).
    let l0 = one(&base, "div.lbl");
    assert_eq!(l0, [1559.0, 180.0, 342.0, 26.0], "default first day label: x = (1920-380)+20 painted 1px out, content width 380-40, height from its line box");
    let l1 = one(&wide, "div.lbl");
    assert_eq!([l1[0], l1[2], l1[3]], [1519.0, 382.0, 26.0], "420: the same label moves -40 in x and +40 in width, height unchanged");
    assert_eq!(l1[1], l0[1] + 3.0, "its y follows the 3px taller agenda head (the clock digits scale with the column), never the row geometry");
    // ...and that row's mono time column shifts by the same -40, with a height that never follows width.
    let a0 = one(&base, "span.at.allday");
    let a1 = one(&wide, "span.at.allday");
    assert_eq!([a0[0], a0[2], a0[3]], [1544.0, 82.0, 52.832], "default first time column box");
    assert_eq!(a1[0], a0[0] - 40.0, "the row's time column must follow the column: {} -> {}", a0[0], a1[0]);
    assert_eq!(a1[3], a0[3], "the time column's height must not follow the width");
    // Every agenda ROW's content shifts by the same -40 in x and +40 in width. Scoped to the list,
    // because the weather cards reuse `.lbl` and are NOT width-driven (they only slide with the
    // column), which the assertion below states as its own fact.
    let b_l = boxes_under(&base, "div#agendalist", "div.lbl");
    let w_l = boxes_under(&wide, "div#agendalist", "div.lbl");
    assert!(b_l.len() >= 10, "need real row content to compare, got {}", b_l.len());
    let slid_x = b_l.iter().zip(&w_l).filter(|(a, b)| (b[0] - (a[0] - 40.0)).abs() < 0.01).count();
    assert_eq!(slid_x, b_l.len(), "every agenda row's content must slide -40 in x with the column: {slid_x}/{}", b_l.len());
    let grown = b_l.iter().zip(&w_l).filter(|(a, b)| (b[2] - (a[2] + 40.0)).abs() < 0.01).count();
    // The container-sized labels gain the full 40px; a shrink-to-fit text label keeps the painted
    // width of its glyphs, so only the former count grows.
    assert!(grown >= b_l.len() / 2, "the container-sized labels must gain +40 width: {grown}/{}", b_l.len());
    // The weather cards live in the same column, so they slide and widen with it.
    let x0 = one(&base, "div#wxnow");
    let x1 = one(&wide, "div#wxnow");
    assert_eq!([x1[0], x1[2]], [x0[0] - 40.0, x0[2] + 40.0], "the weather card follows the column: {:?} -> {:?}", x0, x1);
    // Below the tier min: clamp UP to 300. A junk value keeps the 380 default (Number.isFinite(+s[k])).
    let narrow = build(&c, |s| raw_set(s, "sidebarWidth", json!(100)));
    assert_eq!(one(&narrow, "div#sidebar"), [1619.0, 0.0, 301.0, 1080.0], "100 must clamp to the base min 300 (+1 border)");
    assert_eq!(hashes(&narrow), hashes(&build(&c, |s| raw_set(s, "sidebarWidth", json!(300)))), "clamped-to-min and exactly-min must build identically");
    let junk = build(&c, |s| raw_set(s, "sidebarWidth", json!("380px")));
    assert_eq!(hashes(&junk), hashes(&base), "a non-numeric value keeps the 380 default");
    println!("1920x1080 (c): #sidebar 381 -> 421 wide (x 1539 -> 1499), {slid_x}/{} row labels slid -40 x ({grown} grew +40 w), 100 clamps to 300", b_l.len());

    // Compact tier 280..340: the 380 default ALREADY clamps to 340, so 420 lands on the same boxes.
    let c = ctx("1024x600");
    let base = build(&c, |_| {});
    let wide = build(&c, w420);
    assert_eq!(one(&base, "div#sidebar")[2], 341.0, "compact: the 380 default clamps to 340 (+1 border)");
    assert_eq!(one(&wide, "div#sidebar")[2], 341.0, "compact: 420 must clamp to the tier max 340, not paint 421");
    assert_eq!(hashes(&base), hashes(&wide), "compact: both clamp to 340, so the scene must be identical");
    println!("1024x600 (c): sidebarWidth 420 clamped to the compact max 340 == the 380 default's clamp");
}

/// (d) The fingerprint contract: `rowHeight` dirties `agenda` + `calendar` and nothing else;
/// `sidebarWidth` dirties the sidebar column's four runs (its width moves the clock, the agenda
/// rows and the weather boxes as well), and NOT the calendar, whose wrap the chrome seam pins to the
/// viewport; no change dirties nothing.
#[test]
fn geometry_preferences_dirty_exactly_their_sections() {
    if !gated() {
        return;
    }
    let c = ctx("1920x1080");
    let z = Zone::load_named("America/Chicago");
    let seam = DashScene::from_payload(&c.payload);
    let clock = seam.clock(true);
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
    let mut rp = Replay::new(load_faces(&fonts));
    let mut b = DashboardBuilder::new();
    let mut data = data_from_payload(&c.payload);
    let refresh = |b: &mut DashboardBuilder, rp: &mut Replay, d: &DashboardData| -> Vec<&'static str> {
        let (_, dirty) = b.refresh(d, &seam, c.vp, &c.profile, &clock, &z, &c.chrome, &c.table, rp);
        let mut v: Vec<&'static str> = dirty.iter().map(|(n, _)| *n).collect();
        v.sort_unstable();
        v
    };
    assert!(refresh(&mut b, &mut rp, &data).len() >= 6, "the first refresh after boot dirties (nearly) every section");
    assert_eq!(refresh(&mut b, &mut rp, &data), Vec::<&str>::new(), "a no-change refresh must dirty nothing");
    raw_set(&mut data.settings, "rowHeight", json!(240));
    assert_eq!(refresh(&mut b, &mut rp, &data), ["agenda", "calendar"], "a rowHeight change moves the calendar rows and every agenda row's slot, and nothing else");
    assert_eq!(refresh(&mut b, &mut rp, &data), Vec::<&str>::new(), "the same rowHeight must dirty nothing twice");
    raw_set(&mut data.settings, "rowHeight", json!(210));
    assert_eq!(refresh(&mut b, &mut rp, &data), ["agenda", "calendar"], "back to the default row height dirties the same two runs");
    raw_set(&mut data.settings, "sidebarWidth", json!(420));
    assert_eq!(refresh(&mut b, &mut rp, &data), ["agenda", "clock", "side", "weather"], "a sidebarWidth change moves the column and every run inside it; the calendar's wrap is viewport-derived, so it stays clean");
    assert_eq!(refresh(&mut b, &mut rp, &data), Vec::<&str>::new(), "and the same sidebarWidth must dirty nothing twice");
}

/// (e) F3b-4d: the calendar column is the app grid's `1fr`, so it follows `sidebarWidth`. Driven
/// through the LIVE chrome (`chrome_for` + `build_dashboard`), not the captured chrome:
/// (a) at the shipped defaults the live chrome still reproduces the pinned scenes byte-for-byte;
/// (b) `sidebarWidth:420` at 1920x1080 (base clamp 300..520, so 420 is honoured) makes `#calwrap`
///     `vw - 420 - APP_GRID_GAP` = 1497 and the columns TILE (calwrap's right edge + the 3px grid
///     gap = the sidebar's left edge); the 7 `repeat(7,1fr)` day tracks re-fit to the new column;
/// (c) the same preference at 1024x600 clamps to the compact max 340, so `#calwrap` = 681;
/// (d) the default-settings folds above are what prove the refactor changed no untouched build.
#[test]
fn widened_sidebar_takes_width_from_the_calendar() {
    if !gated() {
        return;
    }
    // (a) At the shipped defaults `chrome_for` yields the SAME calendar column as the capture, and
    //     with the capture's header seam the scene folds to the pinned witness byte-for-byte. (The
    //     live header-height model measures 41px where the capture measured 45 — a pre-existing gap
    //     in `chrome_for`'s head model, untouched by F3b-4d — so `head_h`/`port`/`row0_top` come
    //     from the capture and only the COLUMN comes from the live grid formula.)
    // F3c-2 / FX1-A: the same re-pin as in test (a) — both viewports, counts unchanged (628/620).
    // D52 (FX80) + FX81 + FX92: the same re-pin as test (a) — 40b7ae45ff8e4e8b / 76df9c52d0a9e19e,
    // counts 638 (unchanged) / 617 (633 - 14 collapsed label runs - 7 chip title lines that painted
    // past their box).
    // OT5-1 (D52 base flip) re-pins the 1920x1080 fold (the same re-pin `tests/cal_firstday.rs`
    // carries): Balanced halos, the element-owned agenda/`#wx14` mask fades, the base alert banner.
    // Item count unchanged, so this is a paint-only move: 0x40b7_ae45_ff8e_4e8b -> 0x9b8f_40c4_31a0_93ce.
    // OT10 re-pins BOTH witnesses DELIBERATELY: the Balanced `#snapback` halo
    // (`calendar.css:146` `box-shadow:0 2px 14px rgba(0,0,0,.5)`; the Lite table's `none` override
    // is what the kiosk painted until now). It moves ONE item's paint — the button's box — so the
    // counts are unchanged (638 / 617) and every other item's hash is untouched; the fold moves
    // because that box item's bbox grows to the blur reach and carries the shadow.
    // 0x9b8f_40c4_31a0_93ce -> 0x94de_673f_a3cd_f6d1 (1920x1080), 0x76df_9c52_d0a9_e19e ->
    // 0xe8ad_a408_eb01_572c (1024x600).
    // Soak fixround P1 (2026-12-08) re-pins BOTH witnesses — same hum-row text change as the
    // captured-chrome loop above (delta evidence: counts unchanged 638/617, exactly the two
    // `div.meta[2]>span.sub[1]` item hashes move; the live-chrome fold equals the captured one
    // at the defaults, as the wrap assertion below pins).
    // 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea (1920x1080), 0xe8ad_a408_eb01_572c ->
    // 0xc587_e5e9_182b_cfde (1024x600).
    for (wh, pin, n) in [("1920x1080", 0x2c62_1c4d_bde6_7925u64, 626usize), ("1024x600", 0x998a_ea9e_63c4_41b7u64, 608)] {
        let c = ctx(wh);
        let live = live_chrome(&c, &GeomType::default());
        assert_eq!(live.wrap, c.chrome.wrap, "{wh}: the live `1fr` column at the defaults is the captured #calwrap");
        let seam = CalChrome { head_h: c.chrome.head_h, port: c.chrome.port, row0_top: c.chrome.row0_top, ..live };
        let sc = build_with(&c, &seam, |_| {});
        assert_eq!(sc.items.len(), n, "{wh}: the live default column builds {n} items");
        assert_eq!(fold(&sc), pin, "{wh}: the live chrome at the defaults must still fold to the pinned witness");
    }
    // (b)+(c) The widened sidebar takes its width from the calendar column, per tier: the same 420
    //     the (c) block above sends, honoured by the base tier and clamped by the compact one.
    let wide = GeomType { sidebar_width_px: 420.0, ..GeomType::default() };
    for (wh, sw, wrap_w, cw) in [
        ("1920x1080", 420.0f64, 1497.0f64, [0.0f32, 0.0, 1498.0, 954.0]),
        ("1024x600", 340.0, 681.0, [0.0f32, 0.0, 682.0, 486.0]),
    ] {
        let c = ctx(wh);
        let vw = c.vp.0;
        let ch = live_chrome(&c, &wide);
        assert_eq!(ch.wrap[2], wrap_w, "{wh}: the calendar column is vw - {sw} - the 3px grid gap (the compact tier clamps the 420 preference to 340)");
        assert_eq!(ch.wrap[0] + ch.wrap[2] + APP_GRID_GAP, vw - sw, "{wh}: the `1fr` column plus the gap plus the sidebar must tile the viewport exactly");
        let base = build_with(&c, &live_chrome(&c, &GeomType::default()), |_| {});
        let sc = build_with(&c, &ch, |s| raw_set(s, "sidebarWidth", json!(420)));
        // At the raster: `#calwrap` is the shrunk column and `#sidebar` starts exactly one grid gap
        // after it. Both painted boxes are the CSS border box expanded 1px (the `#app` gap shows
        // through as the `--line` background), so `calwrap.x1 + gap == sidebar.x0 + 1` is the
        // no-overlap, no-gap tiling of the two columns.
        let pcw = one(&sc, "section#calwrap");
        let psb = one(&sc, "div#sidebar");
        assert_eq!(pcw, cw, "{wh}: painted #calwrap takes the width the sidebar gained");
        assert_eq!(psb[2], sw as f32 + 1.0, "{wh}: painted #sidebar is the resolved {sw}px (plus the 1px raster expansion) — the compact tier clamps the 420 preference to 340");
        assert_eq!(psb[0] + psb[2], vw as f32, "{wh}: #sidebar stays flush with the right viewport edge");
        // Undo the 1px outward expansion the rasteriser applies to each box and the two CSS grid
        // lines appear: #calwrap's right edge and #sidebar's left edge exactly one `gap: 3px`
        // apart — the columns tile, with no overlap and no slack.
        assert_eq!(psb[0] + 1.0 - (pcw[0] + pcw[2] - 1.0), APP_GRID_GAP as f32, "{wh}: the two columns TILE — exactly the 3px grid gap between them");
        // The week grid re-lays out with the column: 7 columns, and the last one now ends on the
        // shrunk column's edge (painted = CSS + the 1px raster expansion).
        let cols = |sc: &Scene| -> Vec<f32> { let mut v: Vec<i64> = leaf(sc, "div.daycell").iter().map(|b| (b[0] * 64.0).round() as i64).collect(); v.sort_unstable(); v.dedup(); v.into_iter().map(|q| q as f32 / 64.0).collect() };
        let ws = |sc: &Scene| -> Vec<f32> { let mut v: Vec<i64> = leaf(sc, "div.daycell").iter().map(|b| (b[2] * 64.0).round() as i64).collect(); v.sort_unstable(); v.dedup(); v.into_iter().map(|q| q as f32 / 64.0).collect() };
        let (bx, x) = (cols(&base), cols(&sc));
        assert_eq!((bx.len(), x.len()), (7, 7), "{wh}: the week grid keeps 7 columns");
        let last = leaf(&sc, "div.daycell").into_iter().filter(|b| (b[0] - x[6]).abs() < 0.01).map(|b| b[0] + b[2]).fold(0.0f32, f32::max);
        assert_eq!(last, wrap_w as f32, "{wh}: the last day column ends flush with the shrunk column's right edge");
        if wh == "1920x1080" {
            // The exact column geometry: pitch 218.5625 -> 212.84375 and cell width 220.5625 ->
            // 214.84375 — both drop by 366/64 = 5.71875, the 1/64px layout-unit rounding of 40/7.
            assert_eq!((bx[1] - bx[0], x[1] - x[0]), (218.5625, 212.84375), "{wh}: the day-column pitch follows the calendar column");
            assert_eq!((ws(&base)[0], ws(&sc)[0]), (220.5625, 214.84375), "{wh}: the day-column width follows the calendar column");
            assert_eq!((bx[1] - bx[0]) - (x[1] - x[0]), 5.71875, "{wh}: 40px taken by the sidebar is 40/7 per day column, rounded to the 1/64px layout unit");
        }
    }
}
