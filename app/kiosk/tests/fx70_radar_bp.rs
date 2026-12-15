//! F23-5 gate — the Weather Radar overlay's `@media(max-width:640px)` branch
//! (`touch-radar.css:63`): 8/10 bar padding, 11 px provider, one-column controls with a centred
//! button row, and a centred 14 px stamp.
//!
//! Numeric gate: `radar::build` is a pure function of `RadarPaint::vp`, so the branch edges are
//! asserted on its real output (`bar`/`stage`/`hits`), not on a parallel copy of the maths.
//!
//! Mutations run by hand (each must fail this file):
//! * `radar_compact::BREAK` 640 -> 639: the 640 px assertions fall back to the wide numbers.
//! * `Bp::controls_h`'s compact arm drops the `gap`: the readout/stage heights at 640 fail.
use std::cell::RefCell;

use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::radar::{self, RadarHit, RadarPaint};
use dashgo_kiosk::scene_build::radar_compact::{self, BREAK};

fn replay() -> RefCell<Replay> {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the dev device font dir (same posture as geom_prefs)");
    };
    RefCell::new(Replay::new(load_faces(&dir)))
}

fn paint(w: f64, h: f64) -> RadarPaint<'static> {
    RadarPaint {
        vp: (w, h),
        title: "Radar",
        provider: "Tiles",
        attribution: "Map data",
        stamp: "12:00",
        busy: false,
        error: "",
        lite: false,
        pics: Vec::new(),
        frames: 1,
        frame: 0,
        playing: false,
        can_animate: false,
        zoom_label: None,
    }
}

fn hit(build: &radar::RadarBuild, want: RadarHit) -> [f64; 4] {
    build.hits.iter().find(|(h, _)| *h == want).map(|(_, r)| *r).expect("hit present")
}

#[test]
fn branch_table_edges() {
    let wide = radar_compact::of(BREAK + 1.0);
    assert!(!wide.single_col);
    assert_eq!((wide.bar_pad_y, wide.bar_pad_x, wide.prov_fs), (10.0, 14.0, 13.0));
    assert_eq!((wide.controls_pad_y, wide.controls_pad_x, wide.controls_gap, wide.stamp_fs), (9.0, 12.0, 12.0, 16.0));

    let small = radar_compact::of(BREAK);
    assert!(small.single_col, "`max-width:640px` is inclusive");
    assert_eq!((small.bar_pad_y, small.bar_pad_x, small.prov_fs), (8.0, 10.0, 11.0));
    assert_eq!((small.controls_pad_y, small.controls_pad_x, small.controls_gap, small.stamp_fs), (8.0, 8.0, 6.0, 14.0));
}

#[test]
fn bar_shrinks_at_640() {
    let rp = replay();
    let mut rp = rp.borrow_mut();

    let wide = radar::build(&paint(641.0, 600.0), &mut rp);
    // 2*10 + max(title 20 + 3 + provider 15, close 48) = 68.
    assert_eq!(wide.bar[3], 68.0);
    assert_eq!(wide.bar[2], 641.0);
    // `#radarclose` sits `padding-right:14px` from the bar's edge.
    let close_w = wide.close[2];
    assert!((wide.close[0] - (641.0 - 14.0 - close_w)).abs() < 0.01);

    let small = radar::build(&paint(640.0, 600.0), &mut rp);
    // 2*8 + max(title 20 + 3 + provider 13, 48) = 64.
    assert_eq!(small.bar[3], 64.0);
    assert!((small.close[0] - (640.0 - 10.0 - close_w)).abs() < 0.01);
    assert_eq!(small.stage[1], small.bar[3] + 1.0, "stage starts under the bar's 1px rule");
    assert!(small.stage[1] < wide.stage[1], "the thinner bar gives the stage 4 more px");
}

#[test]
fn controls_stack_and_centre_at_640() {
    let rp = replay();
    let mut rp = rp.borrow_mut();

    let wide = radar::build(&paint(641.0, 600.0), &mut rp);
    let prev = hit(&wide, RadarHit::Prev);
    let scrub = hit(&wide, RadarHit::Scrub);
    assert!((prev[0] - 12.0).abs() < 0.01, "wide buttons are left-flushed at padding 12");
    let now = hit(&wide, RadarHit::Now);
    assert!((scrub[0] - (now[0] + now[2] + 12.0)).abs() < 0.01, "readout is the 1fr column");

    let small = radar::build(&paint(640.0, 600.0), &mut rp);
    let prev = hit(&small, RadarHit::Prev);
    let next = hit(&small, RadarHit::Next);
    let scrub = hit(&small, RadarHit::Scrub);
    let stamp = small.stamp_rect;
    // `#radarreadout` takes the whole column: x = 8, w = 640 - 16.
    assert!((scrub[0] - 8.0).abs() < 0.01, "readout starts at the 8px controls padding");
    assert!((scrub[2] - 624.0).abs() < 0.01);
    // `#radarbuttons{justify-content:center}`: equal slack on both sides of the row.
    let last = hit(&small, RadarHit::Now);
    assert!(((prev[0] - 8.0) - (640.0 - 8.0 - (last[0] + last[2]))).abs() <= 1.0, "button row is centred");
    // The readout is the SECOND row: below the 48 px buttons + the 6 px gap.
    assert!(scrub[1] >= prev[1] + 48.0 + 6.0 - 0.01, "readout stacks under the buttons");
    // `#radarstamp{text-align:center}` — the run is centred inside the readout, not right-aligned.
    let stamp_mid = stamp[0] + stamp[2] / 2.0;
    assert!((stamp_mid - 320.0).abs() < 0.01, "stamp box spans the centred readout");
    assert!(next[0] > prev[0], "button order is preserved");
}

#[test]
fn stage_matches_stage_rect() {
    let rp = replay();
    let mut rp = rp.borrow_mut();
    for w in [641.0, 640.0, 800.0, 1024.0] {
        let b = radar::build(&paint(w, 600.0), &mut rp);
        assert_eq!(b.stage, radar::stage_rect((w, 600.0)), "stage_rect mirrors build at {w}");
    }
}
