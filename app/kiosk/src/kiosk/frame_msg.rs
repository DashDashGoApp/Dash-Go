//! G6b's message-rotation block, moved out of `frame.rs` (which sits at its 400-line cap) with no
//! logic change: the loop calls [`rotate`] once per frame, exactly where the block used to sit
//! (after the clock tick, before the scroll physics).
use std::sync::Arc;

use crate::anim::clock::AnimDriver;
use crate::anim::clock::ManualClock;
use crate::anim::message::MessageFade;
use crate::data::DashboardData;
use crate::render::{Item, Replay, Scene};

use super::display_modes::Modes;
use super::host::Host;
use super::frame_compose::TickCache;
use super::msgfade;
use super::msgfade_layer;
use super::msgopts;
use super::overlay;
use super::overlay::OverlaySlot;
use super::regions::Region;
use super::regions::Clock;
use super::msglane::Lane;
use super::rotator::{Rotator, Step};
use super::summary::Summary;

/// One rotation attempt at the dwell deadline: the picker chooses the next message — every
/// candidate gated by the lane's lite-fit planner — and the A09 fade starts towards the planner's
/// fitted lines. Fade damage rides the lane's own item indices, so a swap never touches the rest of
/// the frame. No lane (a capture with no compliment strip) just retries in 5 s.
#[allow(clippy::too_many_arguments)]
pub fn rotate(
    lane: Option<&Lane>,
    rot: &mut Rotator,
    data: &DashboardData,
    now: u64,
    show_secs: bool,
    epoch_ms: i64,
    r: &mut Replay,
    cur: &Scene,
    anim: &mut AnimDriver,
    sum: &mut Summary,
    pending: &mut Option<Vec<Arc<Item>>>,
    msg_due: &mut u64,
) {
    let Some(l) = lane else { *msg_due = now + 5_000; return };
    match rot.rotate(r, l, data, now as i64, show_secs, epoch_ms) {
        Step::Swap { items, dwell_ms, text } => {
            let cfg = msgfade::fade_config(&data.settings); // F24 liteMessageFade (profile-gated, per rotation)
            MessageFade::new(cfg, l.idxs.clone(), items.clone()).begin(anim, cur, now as i64);
            sum.msg_swaps += 1;
            if sum.msg_texts.len() < 400 { sum.msg_texts.push(text); }
            println!("MSG swap #{} at {now}ms fade={}ms mode={:?}", sum.msg_swaps, cfg.fade_ms, cfg.mode);
            *pending = Some(items);
            *msg_due = now + dwell_ms;
        }
        // nothing renderable in the pool right now: keep showing the current
        // message and retry in 5 s (messages-rotation.js:31)
        Step::Retry { wait_ms } => *msg_due = now + wait_ms,
    }
    // F5: the message-options popup describes the message the lane is SHOWING
    // (`_lastCompItem`, messages-options.js:181), so every pick publishes it.
    if let Some(c) = rot.current.as_ref() {
        msgopts::remember(c);
    }
}

/// A09 message fade frame (the block `frame.rs` used to hold inline): the animated variant paints
/// only the lane rect, and when the in leg lands its items become the base lane and the driver is
/// reaped (P2.1: a Forwards tween used to outlive every rotation, so each fade frame re-ran the
/// whole history). FX11: the landing compose re-seeds the clock-tick cache — `cur` is composed
/// from scratch there, so the fast path must not believe the pre-fade edit.
pub struct Fade<'a, H: Host> {
    pub fadepaint: &'a mut msgfade_layer::FadePainter,
    pub anim: &'a mut AnimDriver,
    pub mclock: &'a ManualClock,
    pub pending: &'a mut Option<Vec<Arc<Item>>>,
    pub msg: &'a mut Vec<Arc<Item>>,
    pub r: &'a mut Replay,
    pub cur: &'a mut Scene,
    pub base: &'a Scene,
    pub regs: &'a [Region],
    pub clock: Option<&'a Clock>,
    pub text: &'a str,
    pub secs: &'a str,
    pub ap: &'a str,
    pub lane: Option<&'a Lane>,
    pub ov: &'a OverlaySlot,
    pub dm: &'a mut Modes,
    pub host: &'a mut H,
    pub sum: &'a mut Summary,
    pub tc: &'a mut TickCache,
}

pub fn fade_frame<H: Host>(f: Fade<'_, H>) {
    use std::time::Instant;
    if !(f.anim.active() || f.pending.is_some()) { return; }
    if let Some(dmg) = f.fadepaint.paint(f.r, f.anim, f.cur, f.lane) {
        let w0 = Instant::now();
        f.dm.present(f.host, &mut f.r.pm, &dmg, f.cur.bg_bytes());
        f.fadepaint.note_present(w0.elapsed().as_secs_f64() * 1e3);
        f.sum.frame_ms.push(w0.elapsed().as_secs_f64() * 1e3);
        f.sum.frames += 1;
    }
    if f.anim.all_ended(f.mclock.now()) {
        f.fadepaint.forget();
        f.anim.clear();
        if let Some(n) = f.pending.take() { *f.msg = n; }
        *f.cur = overlay::compose_over(&overlay::compose(f.base, f.regs, f.clock, f.text, f.secs, f.ap, f.msg, f.lane), f.ov); // F3g: a held surface paints over the base
        f.tc.note_compose(f.cur, f.base, f.ov);
    }
}
