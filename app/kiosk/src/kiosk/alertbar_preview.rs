//! `previewAlertBanner()` (`settings-alerts.js:130-140`) as its own module: the fake alert, its 15 s
//! self-removal and the wake it owes the loop. Split out of `alertbar.rs` for the 400-line guard; the
//! only state it uses is `AlertBar::preview_until`.

use crate::data::alerts::Alert;

use super::alertbar::AlertBar;

/// `previewAlertBanner()`'s test alert is identified by its own `event` string (`:131`).
pub const PREVIEW_EVENT: &str = "Test Alert \u{2014} Preview";

impl AlertBar {
    /// `previewAlertBanner()` (`settings-alerts.js:130-140`): the test alert is PREPENDED
    /// (`ALERTS=[fake,...ALERTS.filter(a=>!a._test)]`) and removes itself after 15 s. The strings are
    /// the JS literal's (`:131-136`), the `ends` its `Date.now()+15*60000`.
    pub fn preview(&mut self, epoch_ms: i64) {
        self.alerts.retain(|a| a.event != PREVIEW_EVENT);
        self.alerts.insert(0, Alert {
            event: PREVIEW_EVENT.into(),
            headline: "This is only a preview.".into(),
            desc: "The banner shows live National Weather Service watches and warnings for your location. This preview removes itself in 15 seconds.".into(),
            instruction: String::new(),
            area: "This dashboard".into(),
            severity: "extreme".into(),
            ends_ms: Some(epoch_ms + 15 * 60_000),
        });
        self.idx = 0;
        self.preview_until = Some(epoch_ms + 15_000);
    }

    /// The 15 s timer: drop the test alert (`setTimeout(…,15000)`, `:139`). True = one was removed,
    /// so the caller recomposes.
    pub fn expire_preview(&mut self, epoch_ms: i64) -> bool {
        if !self.preview_until.is_some_and(|t| epoch_ms >= t) {
            return false;
        }
        self.preview_until = None;
        let n = self.alerts.len();
        self.alerts.retain(|a| a.event != PREVIEW_EVENT);
        self.idx = 0;
        self.alerts.len() != n
    }
}
