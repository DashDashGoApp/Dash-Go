// Shared deterministic 13-week autofit scene — byte-for-byte the JS generator block in
// tools/capture/wk_cal_autofit.py (which embeds the same title generator as
// cal_wrap_page.html). Used by tests/layout_cal_autofit_e2e.rs (capture gate) and
// tests/bench_cal_autofit.rs (the dev device timing binary) so they can NEVER drift apart.
#![allow(dead_code)]
use dashgo_kiosk::layout::calendar::cal_dates::add_days;
use dashgo_kiosk::layout::calendar::cal_plan::PlanConfig;
use dashgo_kiosk::layout::calendar::cal_spans::CalEvent;
use dashgo_kiosk::time::tz::Zone;

use crate::cal_wrap_generator as generator;

// Same synthetic CALS table as tests/layout_cal.rs / the capture harness.
pub const CALS: [(&str, &str, &str, &str); 5] = [
    ("Cal A", "#7fd6a8", "", ""),
    ("Cal B", "#d18a8a", "holiday", ""),
    ("Cal C", "#9a8fb0", "birthday", ""),
    ("Cal D", "#8ab4d4", "", "chore-wheel"),
    ("Cal E", "#c9b458", "", "maintenance"),
];

pub fn wall(z: &Zone, y: i64, mo: i64, d: i64, h: i64, mi: i64) -> i64 {
    z.utc_from_local_pick(y, mo, d, h, mi, 0, false)
}

/// Wall-clock ms for day index d of the window at hour/minute — identical to JS
/// `new Date(2026, 9, 4 + d, h, mi)` (window Sunday 2026-10-04 = pinned today 2026-11-19,
/// fdow Sunday, 6 weeks above; add_days + local_date re-normalize month overflow + DST).
pub fn day_at(z: &Zone, d: i64, h: i64, mi: i64) -> i64 {
    let d0 = wall(z, 2026, 10, 4, 0, 0);
    let ms = add_days(z, d0, d);
    let t = z.local(ms);
    wall(z, t.year as i64, t.month as i64, t.day as i64, h, mi)
}

pub fn today_ms(z: &Zone) -> i64 {
    wall(z, 2026, 11, 19, 0, 0)
}

/// Tier tokens the capture ran with (base 34/30, compact 30/27 — asserted against the
/// fixture's `--cell-head` / `--spanbar-lane-step` echoes by the gate).
pub fn plan_cfg(cell_head: i64, lane_step: i64) -> PlanConfig {
    PlanConfig { clock24: true, weeks_above: 6, weeks_below: 6, first_day_of_week: 0, show_iso: true, span_top: cell_head, lane_step }
}

fn cal_event(start_ms: i64, end_ms: Option<i64>, all_day: bool, title: String, ci: usize) -> CalEvent {
    let (name, color, tag, owner) = CALS[ci];
    CalEvent {
        start_ms,
        end_ms,
        all_day,
        title,
        cal_tag: tag.to_string(),
        cal_color: color.to_string(),
        uid_len: 0,
        cal_name_len: name.chars().count(),
        owner_for_sig: owner.to_string(),
        owner_raw: owner.to_string(),
    }
}

/// The deterministic scene: 91 days x (d*d)%13 events + span events (base 3-day span in
/// weeks 1,3,5,7,9,11; 2 overlaps in weeks 5 and 9; one 12-day span from week 3's Friday).
pub fn scene(z: &Zone) -> Vec<CalEvent> {
    let mut evs: Vec<CalEvent> = Vec::new();
    let mut eidx: usize = 0;
    for d in 0..91i64 {
        for _k in 0..((d * d) % 13) {
            let all_day = eidx % 3 == 0;
            let start = day_at(z, d, 7 + (eidx as i64 % 12), (eidx as i64 % 2) * 30);
            // 90-minute end is REAL ms (JS new Date(start.getTime()+90*60000)).
            let end = if all_day { None } else { Some(start + 90 * 60_000) };
            evs.push(cal_event(start, end, all_day, generator::title(eidx % 160), eidx % 5));
            eidx += 1;
        }
    }
    for w in [1i64, 3, 5, 7, 9, 11] {
        evs.push(span(z, w, 0, 9, 3, 0));
        if w == 5 || w == 9 {
            evs.push(span(z, w, 0, 10, 2, 1));
            evs.push(span(z, w, 0, 11, 2, 2));
        }
        if w == 3 {
            evs.push(span(z, w, 3, 9, 12, 3)); // week 3's Friday, 12 days: crosses rows
        }
    }
    evs
}

fn span(z: &Zone, w: i64, dj: i64, h0: i64, dur: i64, ci: usize) -> CalEvent {
    let start = day_at(z, w * 7 + 2 + dj, h0, 0);
    let end = day_at(z, w * 7 + 2 + dj + dur, 17, 0);
    cal_event(start, Some(end), false, generator::title((100 + (w * 3 + dj + ci as i64) as usize) % 160), ci)
}
