//! F12-frame-clock — the frame loop's CLOCK TICK, moved out of `frame.rs` verbatim (that file sits
//! at its 400-line cap and this block is a pure edit of loop locals).
//!
//! Semantics, unchanged from the loop it came from:
//! * one pass per whole second (`next_tick`, 1 s or 1 min with `showSeconds` off) — a slow frame
//!   cannot drift the grid because every deadline is absolute;
//! * a minute flip re-shapes the clock text; local midnight forces the FULL rebuild path;
//! * F27b-3: while the CHALKBOARD is focus-active the whole pass is parked and catches up ONCE on
//!   the closing frame (`boot.js:124`, `map-interactive.js:21-40`) — see [`Tick::defer`];
//! * damage is ONLY the clock boxes whose text moved (`Clock::tick_damage_runs`): the seconds box
//!   on a seconds-only tick, the digit box too when the minute rolls over — so a tick never
//!   repaints the dashboard, and (FX91) a tick inside a minute never repaints the digit box's
//!   background region either.
use crate::kiosk::display_modes::Modes;
use crate::kiosk::fgeom::next_tick;
use crate::kiosk::regions;
use crate::kiosk::summary::Summary;
use crate::time::tz::Zone;

/// Everything one clock pass reads and writes: the loop's own locals, bundled.
pub struct Tick<'a> {
    pub now: u64,
    pub next_clock: &'a mut u64,
    pub sum: &'a mut Summary,
    pub zone: &'a Zone,
    pub epoch_ms: i64,
    pub dm: &'a mut Modes,
    /// The local day the loop believes it is on; midnight moves it.
    pub day: &'a mut (i64, u32, u32),
    pub show_secs: bool,
    /// F27b-2 `pauseWhileOpen`: a surface is up, so the clock TEXT is held (`clock.js:25-26`).
    /// The once-a-minute pass below (`dm.clock`, the local-day rollover) is NOT held: 1.5.26 runs
    /// it on its own 60 s interval under every surface except the chalkboard (`boot.js:105-125`).
    pub text_held: bool,
    /// F27b-3: the chalkboard latch. While it holds, the once-a-minute pass is PARKED
    /// (`deferDashboardWork("minute-visuals", …)`, `boot.js:124` → `map-interactive.js:24-28`) and
    /// the day change is not consumed (`lastDay` is only written inside `visualMinute`); on the
    /// closing frame the parked kinds flush ONCE (`flushDeferredDashboardWork`, `:33-40`).
    pub defer: &'a mut super::chalk_defer::Latch,
    pub h24: bool,
    pub vp: [i32; 2],
    pub clock: Option<&'a regions::Clock>,
    pub text: &'a mut String,
    pub secs: &'a mut String,
    pub ap: &'a mut String,
}

/// What the pass decided for the frame.
#[derive(Default)]
pub struct Out {
    pub recompose: bool,
    pub full_paint: bool,
    pub damage: Vec<[i32; 4]>,
    /// The minute pass moved the pixel shift only: everything in `pm` is still what the screen
    /// must show, so the frame is due a full PRESENT and no repaint at all.
    pub present_full: bool,
    /// How many whole-second ticks ran (diagnostics/non-vacuity).
    pub ticks: u32,
}

pub fn tick(mut t: Tick<'_>) -> Out {
    let mut out = Out::default();
    let mut next_clock = *t.next_clock;
    let holding = t.defer.holding();
    let mut visual = false;
    while t.now >= next_clock {
        next_clock = next_tick(t.now, t.show_secs);
        t.sum.clock_ticks += 1;
        out.ticks += 1;
        if holding {
            // `boot.js:124` — `deferDashboardWork("minute-visuals", visualMinute)`: the WHOLE pass
            // is parked, day detection included (`lastDay` is written inside `visualMinute` alone),
            // so `*t.day` is NOT advanced here: the catch-up below sees the missed midnight.
            t.defer.park(super::chalk_defer::MINUTE);
            continue;
        }
        visual = true;
        minute_pass(&mut t, &mut out);
    }
    // `flushDeferredDashboardWork` (`map-interactive.js:33-40`) — ONE catch-up pass on the closing
    // frame, however many minutes were parked: the Map holds one task per key, not one per miss.
    // Note the close is also the pause RELEASE, and that resets the clock deadline to `now`
    // ([`crate::kiosk::pause::step`], 1.5.26's `clockResyncTimer`), so the loop above usually
    // already ran this frame's pass: `!visual` is what keeps it to exactly one (1.5.26 runs ONE
    // `visualMinute` per flush, whatever the resync did), and the branch below covers the frame
    // where no tick lands (a close between grid points).
    let flush = !holding && t.defer.take(super::chalk_defer::MINUTE);
    if flush && !visual {
        minute_pass(&mut t, &mut out);
    }
    *t.next_clock = next_clock;
    out
}

/// 1.5.26's `visualMinute` body (`boot.js:110-123`): the night-dim/burn-in pass and the local-day
/// rollover, exactly as the tick loop above ran them before F27b-3.
fn minute_pass(t: &mut Tick<'_>, out: &mut Out) {
    t.sum.minute_passes += 1; // F27b-3 witness: how many times this pass actually RAN
    let d = t.zone.local(t.epoch_ms);
    if t.dm.clock(&d) {
        // F3g-display: the once-a-minute dim/shift pass. The pixel shift translates the FINISHED
        // page at present time (`Modes::present`), so nothing in `pm` moved: only a present is
        // due. Night dim instead paints INTO `pm` (a source-over fill), so under it the frame
        // has to be repainted before the overlay goes on again.
        if t.dm.dim() > 0.0 { out.damage.push([0, 0, t.vp[0], t.vp[1]]); } else { out.present_full = true; }
    }
    if (d.year, d.month, d.day) != *t.day {
        *t.day = (d.year, d.month, d.day);
        out.full_paint = true;
    } else if let Some(c) = t.clock.filter(|_| !t.text_held) {
        let (text, secs, ap) = crate::kiosk::scene::clock_text(t.zone, t.epoch_ms, t.h24, t.show_secs);
        // FX91: damage only the runs whose TEXT moved. A run's item is a pure function of its text
        // (the tick rebuilds it from the same template), so within a minute the `HH:MM` run and
        // the AM/PM run are byte-identical second after second — only the seconds box changes —
        // and repainting the digit box (a whole background region, not just two glyphs) was the
        // tick's largest single cost. The boxes are the same ones `Clock::tick_damage` names; the
        // supersets-over-ink contract is unchanged, so the presented pixels are identical.
        let (hm_moved, ss_moved, ap_moved) = (text != *t.text, secs != *t.secs, ap != *t.ap);
        if hm_moved || ss_moved || ap_moved {
            *t.text = text;
            *t.secs = secs;
            *t.ap = ap;
            out.recompose = true;
        }
        out.damage.extend(c.tick_damage_runs(hm_moved, ss_moved, ap_moved, t.vp));
    }
}
