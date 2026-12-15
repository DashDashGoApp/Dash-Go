// Q15 (D52, FX80) — the radar overlay's `#radarstamp` time format follows the app's `clock24`
// setting, the same one the sidebar clock reads (`kiosk::scene` -> `DashScene::clock(clock24)`).
//
// 1.5.26 formatted the stamp with `Intl.DateTimeFormat(undefined, …)` (`radar-overlay.js:24-28`),
// i.e. the DEVICE locale — 24 h on the owner's panel whatever the app's clock setting said. The
// owner ruling is to follow the setting instead, so the stamp dispatches on `clock24` through
// `cal_sig::fmt_time` (the app's one `FMT.time` implementation).
//
// RED on the base commit 3a8de3da: `radar_snapshot::stamp`/`lite_stamp` took no `clock24` and
// always printed `h:mm AM/PM`, so the 24-hour expectations below cannot hold there.
use dashgo_kiosk::data::radar::Frame;
use dashgo_kiosk::kiosk::radar_snapshot;
use dashgo_kiosk::layout::calendar::cal_sig::fmt_time;
use dashgo_kiosk::time::tz::Zone;

/// A frame `age_min` minutes before `now_ms` (the stamp's "N min ago" arithmetic).
fn frame_at(now_ms: i64, age_min: i64) -> Frame {
    let mut f = Frame::latest();
    f.time = now_ms / 1000 - age_min * 60;
    f
}

#[test]
fn radar_stamp_follows_the_clock24_setting() {
    let z = Zone::load_default();
    // 2026-11-25 19:05:00 UTC — a PM wall time in the rig's zone (America/Chicago: 13:05).
    let now_ms = 1_795_643_100_000i64;
    let frames = vec![frame_at(now_ms, 4)];
    let want24 = format!("{} \u{00b7} 4 min ago", fmt_time(&z, true, frames[0].time * 1000));
    let want12 = format!("{} \u{00b7} 4 min ago", fmt_time(&z, false, frames[0].time * 1000));
    assert_eq!(radar_snapshot::stamp(&frames, 0, now_ms, true), want24, "clock24 on -> 24-hour HH:MM");
    assert_eq!(radar_snapshot::stamp(&frames, 0, now_ms, false), want12, "clock24 off -> h:mm AM/PM");
    assert_ne!(want24, want12, "the two settings must print different times for a PM stamp");
    assert!(!want24.contains(" AM") && !want24.contains(" PM"), "24-hour stamp carries no day period: {want24}");
    assert!(want12.contains(" PM") || want12.contains(" AM"), "12-hour stamp carries its day period: {want12}");
    // The Lite stamp (frame label + scope word [+ counter]) uses the same setting.
    let lite24 = radar_snapshot::lite_stamp(&frames, 0, 1, 1, 7, now_ms, true);
    let lite12 = radar_snapshot::lite_stamp(&frames, 0, 1, 1, 7, now_ms, false);
    assert_eq!(lite24, format!("{want24} \u{00b7} local snapshot"), "lite 24 h");
    assert_eq!(lite12, format!("{want12} \u{00b7} local snapshot"), "lite 12 h");
    // A LATEST frame is label-free either way.
    assert_eq!(radar_snapshot::stamp(&[Frame::latest()], 0, now_ms, true), "Latest available");
    assert_eq!(radar_snapshot::stamp(&[Frame::latest()], 0, now_ms, false), "Latest available");
}

/// Non-vacuity: the two settings differ for BOTH a morning and an evening frame (a clock24 branch
/// that ignores its argument cannot pass [the previous test], and one that always prints 24 h or
/// always 12 h fails one of these).
#[test]
fn radar_stamp_settings_are_observably_different() {
    let z = Zone::load_default();
    for now_ms in [1_795_643_100_000i64, 1_795_621_260_000] {
        let f = vec![frame_at(now_ms, 0)];
        let a = radar_snapshot::stamp(&f, 0, now_ms, true);
        let b = radar_snapshot::stamp(&f, 0, now_ms, false);
        assert_ne!(a, b, "clock24 must change the stamp: {a} vs {b}");
        assert_eq!(a, format!("{} \u{00b7} just now", fmt_time(&z, true, f[0].time * 1000)));
        assert_eq!(b, format!("{} \u{00b7} just now", fmt_time(&z, false, f[0].time * 1000)));
    }
}
