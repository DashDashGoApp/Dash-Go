//! FX50 — the console's ADOPT TABLE: one switch that turns a lane answer into console state.
//!
//! `tick_control` drains [`ctl_lane`](super::ctl_lane) once per frame and calls [`adopt`] for each
//! answer; so does the `Control::settle` test door. Nothing here paints — each arm writes the state
//! the old blocking body wrote, and returns whether the picture moved (the caller then pays exactly
//! one console rebuild for everything that landed in that frame).
//!
//! The shell's arms live in `apps::control::gate` (`Control::adopt_*`); the pages own theirs.
use super::super::control::Control;
use super::ctl_lane::{self, Answer, Out};

/// Apply one answer. `true` = the console's state changed (repaint).
pub(crate) fn adopt(c: &mut Control, a: Answer) -> bool {
    match a.site {
        ctl_lane::OPEN_LOCK => c.adopt_lock(a.out),
        ctl_lane::STATUS => c.adopt_status(a.out),
        ctl_lane::DOCTOR => c.adopt_doctor(a.out),
        ctl_lane::DOCTOR_RUN => c.adopt_doctor_run(a.out),
        ctl_lane::UNLOCK => c.adopt_unlock(a.out),
        ctl_lane::RUN_WRITE => c.adopt_run_write(a.out),
        // `catch(_){}` (`control-lifecycle.js:17`): a failed beat changes nothing, and the answer's
        // only effect is `{...CTRL_LOCK_STATUS,...r,unlocked:true}` on success.
        ctl_lane::HEARTBEAT => match a.out {
            Out::Auth(Ok(v)) => {
                crate::kiosk::heartbeat::adopt(c, &v);
                true
            }
            _ => false,
        },
        // `closeCtrl`'s revoke is fire-and-forget (`:86-90`): its answer paints nothing.
        ctl_lane::REVOKE => false,
        s if is_calendars(s) => super::calendars::adopt(c, s, a.out),
        // FX57: the System page's card reads and its per-action writes.
        s if is_system(s) => super::system::adopt::adopt(c, s, a.out),
        // FX57: the Settings page's five card reads, its writes and the Security card's re-read.
        s if is_settings(s) => super::control::adopt::adopt(c, s, a.out),
        // FX57: the Display page's theme/settings reads, its patches and its screens/maps writes.
        s if is_display(s) => crate::kiosk::apps::control_display::adopt::adopt(c, s, a.out),
        _ => false,
    }
}

/// The System page's sites: one id per card read and per action (`ctl_lane::SYS_UPDATE..=SYS_W_DIAG`).
fn is_system(site: ctl_lane::Site) -> bool {
    (ctl_lane::SYS_UPDATE..=ctl_lane::SYS_W_DIAG).contains(&site)
}

/// The Settings page's sites (`ctl_lane::SET_SECURITY..=SET_REREAD`; `0x70` — the retired
/// Performance-profile read — is inside that range and answers nothing).
fn is_settings(site: ctl_lane::Site) -> bool {
    (ctl_lane::SET_SECURITY..=ctl_lane::SET_REREAD).contains(&site)
}

/// The Display page's sites (`ctl_lane::DISP_THEMES..=DISP_BASE`).
fn is_display(site: ctl_lane::Site) -> bool {
    (ctl_lane::DISP_THEMES..=ctl_lane::DISP_BASE).contains(&site)
}

/// The Calendars page's sites: its card reads, its write families (`CAL_CARD_WRITE..+8` is the
/// "write, then re-read THAT card" family) and the Quick-visibility popup's own list + chip write.
fn is_calendars(site: ctl_lane::Site) -> bool {
    (ctl_lane::CAL_MANAGE..=ctl_lane::CAL_LAYOUT).contains(&site)
        || (ctl_lane::CAL_LIST..=ctl_lane::CV_WRITE).contains(&site)
        || site == ctl_lane::CV_ALL_READ || site == ctl_lane::CV_ALL_WRITE
        || (ctl_lane::CAL_CARD_WRITE..ctl_lane::CAL_CARD_WRITE + 8).contains(&site)
}
