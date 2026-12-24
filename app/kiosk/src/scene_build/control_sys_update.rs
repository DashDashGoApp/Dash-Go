//! F22f — the System page's UPDATE / RESTORE / BACKUP card (`ctrlBuildUpdateCard`,
//! `control-updates.js:212-281`, plus `ctrlBuildBackupRestoreSection`, `control-backups.js:54-92`).
//!
//! `#ctrlupdate{display:flex;flex-direction:column;gap:12px}` (`control-status-maintenance.css:29`),
//! so its children are the metric grid, the (hidden) progress detail, the action row, the backup
//! sub-card and the catalogue note, 12 px apart.
//!
//! The backup disclosure is CLOSED by default and, exactly like every other `details` in 1.5.26, its
//! body is still LAID OUT (WebKit lays the content out and the card's `overflow:hidden` clips it —
//! the same rule `control_overview::more_card` reproduces for `details.ctrlstatus-more`). Measured on
//! `controlsyslog`: `details.ctrlbackupcard[0]` is 50 px tall while its `div.backupcardbody` sits at
//! +59 and its two 72 px rows run from y=826.38 — so the rows are painted, clipped and hit-INERT.

/// `fmtDateTime(ms)` (`control-status-health.js:61-65`): `FMT.popDay` + `FMT.time` at the kiosk's
/// 24-hour clock, i.e. `Mon, Nov 25 08:23`.
pub(crate) fn fmt_dt(ms: i64) -> String {
    const DOW: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let z = crate::time::tz::Zone::load_default();
    let l = z.local(ms);
    let dow = crate::time::civil::weekday_of_epoch_day(crate::time::civil::days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
    format!("{}, {} {} {:02}:{:02}", DOW[dow], MON[l.month as usize - 1], l.day, l.hour, l.min)
}
