//! The two-tap gate. Every action that destroys something, interrupts the device or changes who may
//! write to a calendar is listed HERE and nowhere else: the first tap arms the button, a second tap
//! inside [`ARM_MS`] acts, and any other tap disarms it.
use super::control::Control;
use super::control_ui::ARM_MS;

const EXACT: [&str; 13] = [
    "sys:update-run", "sys:pkg-run", "sys:pkg-reboot", "sys:power-update", "sys:power-reboot", "sys:power-off",
    "sys:diag-repair", "sys:backup-prune", "map:clear-images", "map:clear-tiles", "map:clear-all",
    "cal:cache:clear", "msg:hide-all",
];
const PREFIX: [&str; 13] = [
    "sys:backup-restore:", "sys:backup-delete:", "cal:delete:", "cal:pedit:", "cal:pdeact:", "cal:presolve:",
    "hsc:remove:", "msg:del:", "msg:temp-del:", "msg:sched-del:", "msg:bday-del:", "msg:celeb-del:", "msg:feed-del:",
];

pub fn needs(tag: &str) -> bool {
    EXACT.contains(&tag) || PREFIX.iter().any(|p| tag.starts_with(p)) || (tag.starts_with("cal:appout:") && tag.ends_with(":0"))
}

/// True = hold this tap back: it only armed the button.
pub(crate) fn hold(c: &mut Control, tag: &str, now_ms: i64) -> bool {
    let was = c.ui.armed.take();
    if !needs(tag) {
        return false;
    }
    if was.is_some_and(|(t, until)| t == tag && now_ms < until) {
        return false;
    }
    c.ui.armed = Some((tag.to_string(), now_ms + ARM_MS));
    true
}

/// Put an armed button back once its time is up. True = the picture changed.
pub(crate) fn expire(c: &mut Control, now_ms: i64) -> bool {
    let due = c.ui.armed.as_ref().is_some_and(|(_, until)| now_ms >= *until);
    if due {
        c.ui.armed = None;
    }
    due
}
