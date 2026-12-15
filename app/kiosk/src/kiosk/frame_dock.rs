//! FX28: the dock marquee's frame step, moved out of `frame.rs` verbatim (that file sits at its
//! 400-line cap and the panic-containment hook needed the room). Behaviour is unchanged: while the
//! ticker moves, ONE band repaint + present per frame — never the page (T5-dock).
use std::time::Instant;

use crate::data::DashboardData;
use crate::render::Replay;

use super::display_modes::Modes;
use super::dock::Dock;
use super::host::Host;
use super::summary::Summary;

/// Paint + present the marquee band when `dk` says it moved; account the frame in `sum`.
pub fn marquee<H: Host>(dk: &mut Dock, data: &DashboardData, vpf: (f64, f64), now: u64,
                        r: &mut Replay, host: &mut H, dm: &mut Modes, sum: &mut Summary, bg: [u8; 4]) {
    let Some((sc, dmg)) = dk.frame(data, vpf, now, r) else { return };
    let w0 = Instant::now();
    r.repaint(&sc, &[dmg]);
    dm.present(host, &mut r.pm, &[dmg], bg);
    sum.frame_ms.push(w0.elapsed().as_secs_f64() * 1e3);
    sum.frames += 1;
}
