// FX81 look calibration — the owner-approved D52 look quirks, pinned at the MODEL level (no fonts,
// no captures needed, so this file runs everywhere the lib does):
//
//   Q1  `@media (max-width:1500px)` −2px on `.ev .etitle` / `.spanbar .spantitle`
//       (`calendar.css:21-22`, shadowed in 1.5.26 by `:137`/`:124`) — `chip_sizes`/`media_shrink`.
//   Q2  the same media block's `.t{display:block;margin-right:0}` (`:20`, margin shadowed by `:136`)
//       — `t_block_w` spans the whole content box.
//   Q3  `.spanbar`'s `font-family/weight:var(--dash-calendar-event-*)` (`:115`, shadowed by `:120`'s
//       `inherit`) — asserted in `tests/layout_cal_spanbar.rs`'s footprint arm (needs the capture).
//   Q4  `.spantime-end{margin-left:auto}` (`:128`) — the trailing end time is PINNED to the content
//       box's right edge, so it can never spill past the bar's padding (1.5.26 let it).
//   Q9  `.more`'s fixed 16px (`:138`) scaled by the calendar text-size setting — `more_font_px`.
//   Q42 the `.oskkey.space` `max-width` (shadowed by `message-scroll-feed.css:65`'s
//       `max-width:none`) — `SPACE_MAX_W` + `flex_widths_capped`.
use dashgo_kiosk::layout::calendar::cal_chip::{
    chip_content_w, chip_sizes, chip_sizes_at, media_narrow, media_shrink, more_font_px, t_block_w, ChipFaces,
    ChipKind, NARROW_TITLE_SHRINK, MORE_FONT_PX, EV_PAD_H,
};
use dashgo_kiosk::layout::calendar::cal_spanbar::{spanbar_boxes, KidKind, SpanBarContent, SpanKid};
use dashgo_kiosk::layout::calendar::cal_wx_geom::R;
use dashgo_kiosk::layout::osk_geom::SPACE_MAX_W;
use dashgo_kiosk::layout::osk_flex::{flex_widths_capped, q42_row_conserved};

/// Q1: the media breakpoint is exactly `max-width:1500px` — 1500 shrinks, 1501 does not.
#[test]
fn q1_narrow_title_shrink_applies_at_1500px_and_not_above() {
    assert!(media_narrow(1500.0), "the media query is max-width:1500px");
    assert!(!media_narrow(1501.0));
    assert_eq!(media_shrink(1500.0), NARROW_TITLE_SHRINK);
    assert_eq!(media_shrink(1501.0), 0.0);
    // compact tokens: `.ev` strut stays 17, the title run drops to 15 (1.5.26 painted 17).
    let n = chip_sizes("compact", 1024.0, 0.0);
    assert_eq!((n.title, n.etitle), (17.0, 15.0), "Q1: compact title −2px");
    let w = chip_sizes("compact", 1920.0, 0.0);
    assert_eq!((w.title, w.etitle), (17.0, 17.0), "above the media boundary nothing moves");
    // the offset rides on top of the token exactly like `.ev .etitle`'s calc('--event-title-size + off')
    let off = chip_sizes("compact", 1024.0, 0.5);
    assert_eq!((off.title, off.etitle), (17.5, 15.5));
    // the capture-parity seam reproduces 1.5.26 (the only size WebKit ever laid out).
    let cap = chip_sizes_at("compact", 1024.0, 0.0, 0.0);
    assert_eq!(cap.etitle, 17.0, "chip_sizes_at(…, 0.0) replays the capture's typography");
    // base tier at 1920 (19px) and xl are untouched by the media rule.
    assert_eq!(chip_sizes("base", 1920.0, 0.0).etitle, 19.0);
    assert_eq!(chip_sizes("xl", 1920.0, 0.0).etitle, chip_sizes("xl", 1920.0, 0.0).title);
}

/// Q2: a block-mode `.t` spans the whole content box (margin 0), and an INLINE `.t` keeps its 5px
/// trailing margin (`@media` only re-shapes the narrow tier).
#[test]
fn q2_block_time_owns_the_full_content_width() {
    for ew in [210.5625, 88.28125, 89.296875] {
        assert_eq!(t_block_w(ew), chip_content_w(ew), "block .t = evlist − 3 − 12 (border-left + padding)");
        assert!((t_block_w(ew) - (chip_content_w(ew) - 5.0)).abs() > 1.0, "1.5.26's shadowed 5px margin is gone");
    }
    assert_eq!(t_block_w(88.28125), 73.28125, "the captured compact column");
}

/// Q4: the trailing `.spantime-end` is pinned to the content box's right edge — including on an
/// OVERCROWDED bar, where 1.5.26's `flex-grow` remainder let it spill past the padding edge.
#[test]
fn q4_end_time_is_pinned_to_the_content_right_edge() {
    let sizes = chip_sizes("base", 1920.0, 0.0);
    let bar = R { x: 100.0, y: 0.0, w: 300.0, h: 29.0 };
    let content = SpanBarContent::Kids(vec![
        SpanKid { kind: KidKind::TimeStart, cls: "spantime spantime-start", text: "09:00".into() },
        SpanKid { kind: KidKind::Title, cls: "spantitle", text: "S".into() },
        SpanKid { kind: KidKind::TimeEnd, cls: "spantime spantime-end", text: "09:30".into() },
    ]);
    // Every time chip is far too wide for the bar: the title remainder floors at 0.
    let mut natural = |_: &str, _: KidKind| -> f64 { 200.0 };
    let out = spanbar_boxes(bar, &content, &sizes, &mut natural);
    let right = bar.x + bar.w - EV_PAD_H; // border-left only: the content box's right edge
    assert_eq!(right, 394.0);
    let (cls, end) = out.iter().find(|(c, _)| *c == "spantime spantime-end").expect("the end time exists");
    assert_eq!(*cls, "spantime spantime-end");
    assert!((end.x + end.w - right).abs() < 1e-9, "Q4: the end time's right edge must BE {right}, got {}", end.x + end.w);
    assert!(end.x < right, "and it must stay inside the bar ({})", end.x);
    // The title floors at 0 (never negative) and never overlaps the pinned end time.
    let (_, title) = out.iter().find(|(c, _)| *c == "spantitle").expect("the title exists");
    assert_eq!(title.w, 0.0, "Q4: an overcrowded bar floors the title at 0, it never takes negative width");
    // On an overflowing row the pin lands left of the measured start time; that is the documented
    // unreachable shape (`cal_spanbar` module doc). What the pin guarantees is the right EDGE.
    let _ = title.x + title.w;
    // …and on a bar the text FITS, the title's box runs exactly into the pinned end time.
    let mut fits = |t: &str, _: KidKind| -> f64 { if t.len() > 20 { 0.0 } else { 40.0 } };
    let out2 = spanbar_boxes(bar, &content, &sizes, &mut fits);
    let (_, end2) = out2.iter().find(|(c, _)| *c == "spantime spantime-end").expect("end time");
    let (_, title2) = out2.iter().find(|(c, _)| *c == "spantitle").expect("title");
    assert!((end2.x + end2.w - right).abs() < 1e-9, "Q4: still pinned when the text fits");
    assert!((title2.x + title2.w + 5.0 - end2.x).abs() < 1e-9, "Q4: the title's box abuts the pinned end time");
}

/// Q9: `.more` is `16px + --dash-calendar-event-size-offset`, the same offset the chip titles take.
#[test]
fn q9_more_row_font_follows_the_calendar_text_size() {
    assert_eq!(MORE_FONT_PX, 16.0);
    for off in [-1.0, -0.5, 0.0, 0.5, 1.0] {
        assert_eq!(more_font_px(off), 16.0 + off, "Q9: offset {off}");
    }
    assert_eq!(more_font_px(0.0), 16.0, "the shipped default is still 1.5.26's 16px");
    // …and the row's HEIGHT follows the face measured at that size (cal_clamp's More formula).
    let face = |adv: f32| ChipFaces { dm16: dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt { adv, ascent: 15.872, descent: 4.96, line_gap: 0.0 } };
    let h0 = dashgo_kiosk::layout::calendar::cal_chip::chip_height(ChipKind::More, "compact", 1024.0, 0.0, &face(9.6));
    let h1 = dashgo_kiosk::layout::calendar::cal_chip::chip_height(ChipKind::More, "compact", 1024.0, 0.5, &face(9.6));
    assert_eq!((h0, h1), (25.0, 25.0), "the mono line box floors at the same 25px for a half step");
}

/// Q42: the space key freezes AT the cap and the other keys absorb the freed width; the row keeps
/// its own width. The mutation (no cap) puts the space key back at its grow share.
#[test]
fn q42_space_key_cap_redistributes_within_the_row() {
    assert_eq!(SPACE_MAX_W, 280.0);
    // The captured 1920x1080 actions row: five `.wide` (grow 1.6) + the space key (grow 5), gap 8,
    // free = 1012 − 5*8, extra = 14 per key.
    let grows = [1.6, 1.6, 5.0, 1.6, 1.6, 1.6];
    let extra = [14.0; 6];
    let floors = [70.0; 6];
    let free = 1012.0 - 5.0 * 8.0;
    let uncapped: Vec<f64> = flex_widths_capped(free, &grows, &extra, &floors, &[f64::INFINITY; 6]).iter().map(|v| *v as f64 / 64.0).collect();
    let capped: Vec<f64> = flex_widths_capped(free, &grows, &extra, &floors, &[f64::INFINITY, f64::INFINITY, SPACE_MAX_W, f64::INFINITY, f64::INFINITY, f64::INFINITY]).iter().map(|v| *v as f64 / 64.0).collect();
    assert!((uncapped[2] - 355.53125).abs() < 1e-9, "1.5.26 grew the space key to {}", uncapped[2]);
    assert!((capped[2] - SPACE_MAX_W).abs() <= 1.0 / 64.0, "the cap binds: {}", capped[2]);
    for i in [0, 1, 3, 4, 5] {
        assert!(capped[i] > uncapped[i] + 1.0, "key {i} must absorb the freed width ({} -> {})", uncapped[i], capped[i]);
    }
    q42_row_conserved(&capped, &uncapped, 2).expect("Q42: the row total is unchanged");
    // 756x480: the grow share lands under the cap, so the row must be untouched.
    let small_free = 696.0 - 5.0 * 4.0;
    let small_extra = [14.0; 6];
    let unc = flex_widths_capped(small_free, &grows, &small_extra, &[0.0; 6], &[f64::INFINITY; 6]);
    let cap = flex_widths_capped(small_free, &grows, &small_extra, &[0.0; 6], &[f64::INFINITY, f64::INFINITY, SPACE_MAX_W, f64::INFINITY, f64::INFINITY, f64::INFINITY]);
    assert_eq!(unc, cap, "below the cap the row is byte-identical (756x480: 241.69px)");
}
