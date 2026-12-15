//! FX63-0 — the Settings page's per-card OWED mask and the lines its writes owe, split out of
//! `control_pages/control.rs` for the 400-line guard (that file sat exactly on the cap, and the
//! console-gap round needed room in it). A pure MOVE: no behaviour changes, no call sites move.
//!
//! `After` is what a Settings/Security request owes once ITS OWN answer lands; `owe`/`is_owed` is
//! the FX59 mask that makes a `data-lazy` card paint 1.5.26's PRE-ANSWER body between the press
//! that opens it and the answer to its read (`scene_build/control_set_pending.rs`).
use super::SettingsState;
use super::super::ctl_lane::Site;

/// What a Settings/Security request owes once ITS OWN answer lands.
#[derive(Clone, Debug)]
pub enum After {
    /// `applyTiming`'s answer merges into the card (`control-location-lock.js:266-270`).
    Timing,
    /// A people write: its success line (`control-people.js:47,135,66`) and the intro a failure
    /// prefixes the server's message with.
    People { msg: String, fail: &'static str },
    /// `setLocation`'s line — `r.moon.ok` decides its tail (`:158-166`).
    Loc { lat: f64, lon: f64, city: String, label: String },
    /// `submitPinForm` (`:161-165`).
    Pin { mode: crate::data::control_pin::PinMode },
}

impl SettingsState {
    /// Park the line `site`'s answer owes (one slot per site).
    pub fn park(&mut self, site: Site, after: After) {
        self.pending.retain(|(s, _)| *s != site);
        if self.pending.len() >= 12 {
            self.pending.remove(0);
        }
        self.pending.push((site, after));
    }

    pub fn take(&mut self, site: Site) -> Option<After> {
        let i = self.pending.iter().position(|(s, _)| *s == site)?;
        Some(self.pending.remove(i).1)
    }
}

impl SettingsState {
    pub fn is_armed(&self, tag: &str, now: i64) -> bool {
        self.armed.as_ref().is_some_and(|(t, until)| t == tag && now < *until)
    }

    /// FX59: card `idx`'s first read went out (`owed`) / its answer landed.
    pub fn owe(&mut self, idx: usize, out: bool) {
        // `sec:<n>` is a shared tag name: only the page's own five cards carry a body bit.
        if idx >= 5 {
            return;
        }
        if out { self.owed |= 1 << idx } else { self.owed &= !(1 << idx) }
    }

    /// True while card `idx`'s body is still owed to a request in flight.
    pub fn is_owed(&self, idx: usize) -> bool {
        self.owed & (1 << idx) != 0
    }
}
