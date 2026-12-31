#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! `firstDayOfWeek` drives the native calendar — the 1.5.26 Calendar preference that was parsed
//! into `Settings.first_day_of_week` (`data/model.rs:143`) but hardwired to `0` at both build
//! sites (`scene_build/calendar.rs`, `visual/feed_calendar.rs`), so the setting was silently
//! ignored.
//!
//! 1.5.26 contract: `config-defaults.js:32` ships `firstDayOfWeek: 0  // 0 = Sunday`;
//! `settings-runtime.js:11,280` accepts any finite `+s[k]`; `data-core.js:7-8` fixes the domain —
//! `const diff=(x.getDay()-CONFIG.firstDayOfWeek+7)%7; x.setDate(x.getDate()-diff)` — so the value
//! is a `Date.getDay()` weekday INDEX (0 Sunday … 6 Saturday) and the Control card offers Sunday
//! (0), Start Saturday (6) and Start Monday (1) (`control-navigation.js:34-36`). The grid, the
//! weekday header and the event window all derive from `startOfWeek()`.
//!
//! What a built `Scene` makes observable: owner keys (so each header cell's class), item colours
//! (a weekday run's ink follows its cell class) and geometry. It exposes no text accessor, so the
//! header LABEL is pinned by asserting the plan the build consumes — `cal_head::render_cal_head`,
//! the same pure function `decorate_plan_with_wx` stores under `plan["head"]` and the builder
//! reads for both the class and the `dow-full:` label of column `i`.
//!
//! Asserts:
//! (a) the DEFAULT path is unchanged — untouched settings still fold to the pinned pre-change
//!     witness per viewport (626 / 618 items), the header still starts on a `dow-sun` cell and the
//!     Today pill still sits in the `getDay()` column;
//! (b) `firstDayOfWeek: 1`: the plan's first header label is `dow-full:Monday`, the first header
//!     cell loses `dow-sun`/`dow-sat` (Monday has no weekday class), Sunday's ink and Saturday's
//!     class move to the last two columns, and the Today cell moves one column left — with the
//!     item count unchanged, so the week is ROTATED, not re-planned;
//! (c) `firstDayOfWeek: 6` (Start Saturday) puts the `dow-sat` cell first: the value really is a
//!     `Date.getDay()` index, not a boolean "Monday?" flag; 7 ≡ 0 and 8 ≡ 1 like the JS `% 7`;
//! (d) a `firstDayOfWeek`-only change through `DashboardBuilder::refresh` dirties exactly the
//!     `calendar` section, so a live settings save repaints the grid.
#[path = "geom_prefs_shared/mod.rs"]
mod shared;
use shared::*;

use dashgo_kiosk::layout::calendar::cal_dates::get_day;
use dashgo_kiosk::layout::calendar::cal_head::render_cal_head;
use dashgo_kiosk::visual::feed::pin_today;
use serde_json::json;

/// `span.dow-full` runs of the weekday header, in paint (column) order: `(cell class, run ink)`.
fn header_columns(sc: &Scene) -> Vec<(String, Option<[f32; 4]>)> {
    sc.items
        .iter()
        .filter_map(|it| {
            let o = it.owner.as_deref()?;
            let mut segs = o.rsplit('>');
            if !segs.next()?.starts_with("span.dow-full") {
                return None;
            }
            let parent = segs.next()?;
            let head = parent.trim_end_matches(|c: char| c == ']' || c == '[' || c.is_ascii_digit());
            Some((head.trim_start_matches("div").trim_start_matches('.').to_string(), it.color()))
        })
        .collect()
}

fn header_classes(sc: &Scene) -> Vec<String> {
    header_columns(sc).into_iter().map(|(c, _)| c).collect()
}

/// The seven distinct day-cell column origins, left to right.
fn columns(sc: &Scene) -> Vec<f32> {
    let mut v: Vec<f32> = leaf(sc, "div.daycell").iter().map(|b| b[0]).collect();
    v.sort_by(|a, b| a.partial_cmp(b).expect("finite column x"));
    v.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    v
}

/// Which day column holds the Today pill (`div.daycell.today`).
fn today_column(sc: &Scene) -> usize {
    let cols = columns(sc);
    assert_eq!(cols.len(), 7, "the week grid has seven day columns");
    let x = one(sc, "div.daycell.today")[0];
    cols.iter().position(|c| (c - x).abs() < 0.01).expect("the Today cell sits on a day column")
}

/// The fixture's pinned instant and its `Date.getDay()` weekday (0 = Sunday).
fn pinned_dow(c: &Ctx) -> (i64, usize) {
    let z = Zone::load_named("America/Chicago");
    let today = pin_today(&z, c.payload["pin"].as_array().expect("payload.pin"));
    (today, get_day(&z, today) as usize)
}

/// (a) The default path must not move: the same folds `geom_prefs.rs` pins, header Sunday first.
/// (FX1-A re-pinned those folds: `#comptext` is the 1.5.26 flex row's box — after `#sun`'s full
/// width and capped by `max-width` — so the two lane slot rects moved. Item counts are unchanged.)
///
/// D52 Q1 (owner-approved): at ≤1500 px the calendar chip title drops the narrow-media 2px, so the
/// 1024x600 build re-pins — D52 Q1: item count 633 -> 638 and fold d2ebffa2f8249ec1 ->
/// 42b75441c274c60a (the same witness `geom_prefs.rs` carries). 1920x1080 is unchanged; reverting
/// the −2px restores 638/42b75441c274c60a to 633/d2ebffa2f8249ec1 exactly.
#[test]
fn default_first_day_is_still_sunday_and_byte_identical() {
    if !gated() {
        return;
    }
    // D52 Q16/Q17/Q18 (FX80): the agenda day label is ONE line and the `.at` time column is the
    // fixed 24-hour width, so this witness moves with `tests/geom_prefs.rs` (re-pinned there with
    // the full old -> new note): 0xe6ff20d7be90cb49 -> 0x40b7ae45ff8e4e8b @1920 (638 items, the
    // label block's second line box is gone, one 12 h title stops being pushed right) and
    // 0xd2ebffa2f8249ec1 -> 0x6f17efe976a5d5e5 @1024 (633 -> 619 items: 14 collapsed label runs).
    // D52 FX80+FX81 COMBINED (integ-m61 merge): FX80's one-line agenda labels (633 -> 619) and FX81's
    // narrow −2px chip titles (+5 surviving chips/`+N more` rows) land together at 1024x600:
    // 624 items, fold 0xb4e5b7c37f170016 (FX80 alone 6f17efe976a5d5e5/619, FX81 alone
    // 42b75441c274c60a/638). 1920x1080 is FX80's 40b7ae45ff8e4e8b (FX81 moves nothing there).
    // FX92 (D52 Q2: the block `.t` takes one of the chip's two clamped lines) — the 7 chips that
    // painted a second title line past their 42px box paint one run each now: 617 items, fold
    // 0x76df9c52d0a9e19e. 1920x1080 does not move (the block `.t` is a <=1500px media rule).
    // OT5-1 (D52 base flip) re-pins the 1920x1080 fold: the kiosk paints the Balanced tier now —
    // the agenda/`#wx14` mask fades re-owned by their elements and the base alert banner. Item count
    // is UNCHANGED (638), so this is the paint-only flip: 0x40b7_ae45_ff8e_4e8b -> 0x9b8f_40c4_31a0_93ce
    // (`#cblaunch`'s Balanced halo IS painted and is part of it; the `#snapback` halo is NOT — see
    // the note below).
    //
    // OT5 wrote 0x94de_673f_a3cd_f6d1 for 1920 because its comment counted the `#snapback` halo in
    // the flip — but the halo was left NOT-STARTED (see `scene_build/snapback.rs`: the button's
    // second composite breaks the texture-shift gates), so the build it pinned was never the build
    // that shipped and this fold has been red since the merge. With the halo still unpainted the
    // untouched build folds to 0x9b8f_40c4_31a0_93ce at 1920 (the same witness `tests/geom_prefs.rs`
    // carries) and 0x76df_9c52_d0a9_e19e at 1024. Item counts are UNCHANGED (638 / 617): this is a
    // pin correction, not a paint change — the dashboard sources that paint this scene are
    // byte-identical between the OT5 re-pin commit and `integ-m63` (`git diff --name-only` names only
    // control/radar/tools/test files).
    // OT10: the Balanced `#snapback` halo moves that one box item's paint (and its bbox, to the blur
    // reach) — the same re-pin as `tests/geom_prefs.rs`, counts unchanged.
    // Soak fixround P1 (2026-12-08) re-pins BOTH witnesses: the hum-row selector fix
    // (scene_build/weather.rs now_text + layout/sidebar_wx hum_node) changes the TEXT of the
    // `div.meta[2]>span.sub[1]` item — from the concatenated feels+wind string (the bug) to the
    // humidity value. Delta evidence (temporary tests/zz_foldprobe.rs, deleted after the re-pin):
    // item counts UNCHANGED (638 / 617) and EXACTLY TWO item hashes move, both owned by that
    // hum-row owner key (1920: item 509, 1024: item 488); every other item in both scenes is
    // byte-identical.
    // 0x94de_673f_a3cd_f6d1 -> 0x9fda_7bfa_7701_39ea (1920x1080), 0xe8ad_a408_eb01_572c ->
    // 0xc587_e5e9_182b_cfde (1024x600).
    // 2.1.2 re-pin: clamped agenda titles, delta evidence in tests/geom_prefs.rs.
    for (wh, pin, n) in [("1920x1080", 0x2c62_1c4d_bde6_7925u64, 626usize), ("1024x600", 0x998a_ea9e_63c4_41b7u64, 608)] {
        let c = ctx(wh);
        let sc = build(&c, |_| {});
        assert_eq!(sc.items.len(), n, "{wh}: item count");
        assert_eq!(fold(&sc), pin, "{wh}: the untouched build must still fold to the pre-change witness");
        // Untouched settings ≡ an explicit `firstDayOfWeek: 0` (the shipped default).
        assert_eq!(hashes(&sc), hashes(&build(&c, |s| s.first_day_of_week = 0)), "{wh}: an explicit 0 is the default");
        assert_eq!(header_classes(&sc), ["dow-sun", "", "", "", "", "", "dow-sat"], "{wh}: the default header runs Sunday..Saturday");
        let (_today, dow) = pinned_dow(&c);
        assert_eq!(today_column(&sc), dow, "{wh}: at the default the Today cell is in its own getDay() column");
    }
}

/// (b) `firstDayOfWeek: 1` → Monday leads the weekday header AND the day columns.
#[test]
fn monday_first_rotates_the_header_and_the_grid() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
        let c = ctx(wh);
        let base = build(&c, |_| {});
        let mon = build(&c, |s| s.first_day_of_week = 1);
        let (today, dow) = pinned_dow(&c);

        // The plan the build consumes: default column i is weekday i, so column 1 is Monday.
        let z = Zone::load_named("America/Chicago");
        let head0 = render_cal_head(&z, today, 0);
        let head1 = render_cal_head(&z, today, 1);
        assert_eq!(head0[0]["kids"][0], "dow-full:Sunday", "{wh}: the default header starts on Sunday");
        assert_eq!(head0[1]["kids"][0], "dow-full:Monday", "{wh}: default column 1 is Monday");
        assert_eq!(head1[0]["kids"][0], "dow-full:Monday", "{wh}: firstDayOfWeek=1 starts the header on Monday");

        // Header cells: Monday has no `dow-sun`/`dow-sat` class, so the first cell's class clears
        // and the weekend classes land on the last two columns.
        let (bc, mc) = (header_columns(&base), header_columns(&mon));
        assert_eq!(bc.len(), 7, "{wh}: seven weekday runs");
        assert_eq!(mc.len(), 7, "{wh}: seven weekday runs");
        assert_eq!(header_classes(&mon), ["", "", "", "", "", "dow-sat", "dow-sun"], "{wh}: Monday-first moves the sun/sat cells to the end");
        // ...and each run's ink follows its cell's class: Sunday's colour moves to the last column.
        let (sun_ink, sat_ink, mon_ink) = (bc[0].1, bc[6].1, bc[1].1);
        assert_ne!(sun_ink, sat_ink, "{wh}: the sun/sat classes must paint different ink, or the colour check is vacuous");
        assert_eq!((mc[6].1, mc[0].1, mc[5].1), (sun_ink, mon_ink, sat_ink), "{wh}: Sunday's ink must move to the last column, Monday's to the first");
        assert_eq!(mc[0].0, "", "{wh}: the first header cell must not be a Sunday/Saturday cell");

        // Grid: the whole week rotates, so today's column moves one place left.
        assert_eq!(today_column(&base), dow, "{wh}: default Today column is its getDay() index");
        assert_eq!(today_column(&mon), (dow + 6) % 7, "{wh}: with Monday first today sits one column further left");
        assert_eq!(mon.items.len(), base.items.len(), "{wh}: a rotation, not added/dropped cells");
        assert_ne!(hashes(&mon), hashes(&base), "{wh}: the setting must change painted content (non-vacuous)");
    }
}

/// (c) The value is a `Date.getDay()` index, not a "Monday?" flag: 6 = Start Saturday goes first.
#[test]
fn saturday_first_uses_the_same_index_domain() {
    if !gated() {
        return;
    }
    for wh in ["1920x1080", "1024x600"] {
    let c = ctx(wh);
    let (_today, dow) = pinned_dow(&c);
    let base = build(&c, |_| {});
    let sat = build(&c, |s| s.first_day_of_week = 6);
    assert_eq!(header_classes(&sat), ["dow-sat", "dow-sun", "", "", "", "", ""], "{wh}: Start Saturday puts the dow-sat cell first, Sunday second");
    assert_eq!(today_column(&sat), (dow + 1) % 7, "{wh}: today sits two columns right of a Saturday start");
    // The grid has NO leading blanks: its first cell is the configured start weekday, so today's
    // column is exactly `(dow - firstDay + 7) % 7` — the whole week shifts, not just the header.
    assert_ne!(hashes(&sat), hashes(&base), "{wh}: the setting changes painted content");
    // mod 7, exactly like `startOfWeek()`'s `(getDay()-f+7)%7`: 7 ≡ 0 and 8 ≡ 1.
    assert_eq!(hashes(&build(&c, |s| s.first_day_of_week = 7)), hashes(&base), "{wh}: 7 ≡ Sunday");
    assert_eq!(hashes(&build(&c, |s| s.first_day_of_week = 8)), hashes(&build(&c, |s| s.first_day_of_week = 1)), "{wh}: 8 ≡ Monday");
    }
}

/// (d) The section fingerprint: a `firstDayOfWeek`-only change dirties the calendar and nothing else.
#[test]
fn first_day_change_dirties_only_the_calendar_section() {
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
    data.settings.first_day_of_week = 1;
    assert_eq!(refresh(&mut b, &mut rp, &data), ["calendar"], "firstDayOfWeek moves the header and the day columns, and nothing else");
    assert_eq!(refresh(&mut b, &mut rp, &data), Vec::<&str>::new(), "the same value must dirty nothing twice");
    data.settings.first_day_of_week = 0;
    assert_eq!(refresh(&mut b, &mut rp, &data), ["calendar"], "back to Sunday dirties the calendar again");
    // The settings JSON path (`/api/settings` -> `Settings::from_value`) reaches the same field.
    let mut s = Settings::default();
    raw_set(&mut s, "firstDayOfWeek", json!(1));
    assert_eq!(Settings::from_value(&s.raw).first_day_of_week, 1, "the saved key parses into the field the build reads");
}
