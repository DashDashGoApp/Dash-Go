//! T5-dock — the loop's SHUTDOWN tail, moved out of `frame.rs` verbatim (that file sits at its
//! 400-line cap and the Lists dock needed the room). Behaviour is unchanged: one `SHUTDOWN_EARLY`
//! site (signal exit and `--seconds` both land here), the summary's wall/CPU stamps, the RSS/HWM
//! pair, the per-region scroll report, and `--png`'s final full repaint + save.
use crate::render::{Replay, Scene};

use super::host::Host;
use super::frame::RunOpts;
use super::lifecycle::Lifecycle;
use super::regions::Region;
use super::summary::Summary;

pub fn finish<H: Host>(host: &mut H, opts: &RunOpts, sum: &mut Summary, cur: &Scene, r: &mut Replay, life: &mut Lifecycle, regs: &[Region]) {
    // T6-C5: the single SHUTDOWN_EARLY site (signal exit and `--seconds` both land here); once.
    let _ = life.shutdown_early(host.now_ms(), host.epoch_ms());
    sum.elapsed_ms = host.now_ms();
    sum.cpu_end_ms = host.cpu_ms();
    if let Some((rss, hwm)) = host.mem_kb() { sum.rss_kb = Some(rss); sum.hwm_kb = Some(hwm); }
    for g in regs { sum.scrolls.push((g.name, g.scroller.top(), g.scroller.max())); }
    if let Some(p) = &opts.png {
        let full = [[0, 0, r.pm.width() as i32, r.pm.height() as i32]];
        r.repaint(cur, &full);
        match r.pm.save_png(p) {
            Ok(()) => println!("PNG {p}"),
            Err(e) => eprintln!("PNG {p} failed: {e}"),
        }
    }
}
