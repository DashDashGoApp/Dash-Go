//! F19 — the OAuth display overlay's KIOSK half: adopt what the poller found, keep the countdown
//! honest, and hand the frame loop ONE item list to paint above everything.
//!
//! The behaviour is `app/ui/js/oauth-display.js` line for line:
//! * a 200 raises the panel (`oauthDisplayShow`, `:35-50`) with `Connect Google Calendar: <name>`,
//!   the QR, the fallback line and the one-second countdown;
//! * a 404 or a failed poll drops it (`oauthDisplayHide`, `:26-34`, called from `:59`/`:66`);
//! * the countdown `This connection expires in M:SS.` re-shapes every second and the panel hides
//!   by itself the moment `Math.max(0,Math.ceil(...))` reaches 0 (`:13-14`);
//! * nothing else dismisses it — no tap and no Escape bind in 1.5.26, and the scrim swallows
//!   input because `#oauthdisplay` is a `position:fixed;inset:0` box with no handler.
//!
//! The painting lives in [`crate::scene_build::oauthqr`]; this module only decides WHEN.
use std::sync::Arc;

use crate::data::oauthqr::{self, Display, Ev};
use crate::render::{Item, Replay};
use crate::visual::styles::StyleTable;

pub use crate::data::oauthqr::Handle;

pub struct OauthQr {
    src: Option<oauthqr::OauthQr>,
    cur: Option<Arc<Display>>,
    /// The countdown text currently painted (the JS keeps it in `#oauthdisplay-countdown`).
    label: String,
    items: Vec<Arc<Item>>,
    /// The panel border box of the last build (for the tests' non-vacuity checks).
    pub panel: [f64; 4],
}

impl Default for OauthQr {
    fn default() -> Self {
        Self::offline()
    }
}

impl OauthQr {
    /// No control port: the overlay can never arm (a `--scene` capture run).
    pub fn offline() -> OauthQr {
        OauthQr { src: None, cur: None, label: String::new(), items: Vec::new(), panel: [0.0; 4] }
    }

    /// Start the poller thread; the handle is registered on the lifecycle seam so `SUSPEND`
    /// stops polling and `RESUME` polls again (`oauth-display.js:83`).
    pub fn spawn(port: u16) -> (OauthQr, Handle) {
        let (src, handle) = oauthqr::OauthQr::spawn(port);
        (OauthQr { src: Some(src), ..OauthQr::offline() }, handle)
    }

    /// Adopt every finished poll, then re-shape the countdown for `now_ms`. True ⇒ the painted
    /// picture changed and the frame loop must repaint (a full frame: the scrim covers the page).
    pub fn refresh(&mut self, now_ms: i64, vp: (f64, f64), _profile: &str, styles: Option<&StyleTable>, rp: &mut Replay) -> bool {
        let mut changed = false;
        if let Some(q) = &self.src {
            while let Some(ev) = q.poll() {
                match ev {
                    Ev::Show(d) => {
                        // `image.src` is assigned only when url/expires_at CHANGED (`:38`,`:47`),
                        // so a poll that carries no fresh bytes keeps the image already shown.
                        let keep = if d.qr.is_none() { self.cur.as_ref().and_then(|c| c.qr.clone()) } else { None };
                        self.cur = Some(Arc::new(Display { meta: d.meta.clone(), qr: d.qr.clone().or(keep) }));
                        changed = true;
                    }
                    Ev::Hide => {
                        if self.cur.take().is_some() {
                            self.items.clear();
                            changed = true;
                        }
                    }
                }
            }
        }
        let Some(cur) = self.cur.clone() else { return changed };
        let remaining = cur.meta.remaining_s(now_ms);
        if remaining <= 0 {
            // `if(!remaining){ oauthDisplayHide(); return; }` (`:14`)
            self.cur = None;
            self.items.clear();
            return true;
        }
        let label = cur.meta.countdown(remaining);
        if changed || label != self.label {
            // A deterministic `--scene` run has no style table: the panel needs one to pick tokens
            // (`--bg`/`--fg`/`--dim`/`--line`), so it stays unpainted there (as `daypop` does).
            let Some(st) = styles else { return false };
            let b = crate::scene_build::oauthqr::build(&cur, &label, vp, st, rp);
            self.items = b.items;
            self.panel = b.panel;
            self.label = label;
            return true;
        }
        false
    }

    /// Ask the poller thread to exit (shutdown path).
    pub fn shutdown(&self) {
        if let Some(q) = &self.src {
            q.stop();
        }
    }

    /// Is the overlay raised? (The scrim owns every press while it is.)
    pub fn visible(&self) -> bool {
        self.cur.is_some()
    }

    /// The items painted above the overlay slot (empty when nothing is armed).
    pub fn items(&self) -> Vec<Arc<Item>> {
        self.items.clone()
    }

    /// The layer the slot holds: `Some` only while the panel is up, so a dismissal CLEARS it
    /// (`oauthDisplayHide` removes the `show` class and the image).
    pub fn layer(&self) -> Option<Vec<Arc<Item>>> {
        self.visible().then(|| self.items.clone())
    }
}

/// The frame loop's whole F19 step: adopt a finished poll, re-shape the countdown, and publish the
/// layer into the slot. `true` ⇒ the frame changed and must repaint (the scrim covers the page).
#[allow(clippy::too_many_arguments)]
pub fn step(q: &mut OauthQr, ov: &mut super::overlay::OverlaySlot, now_ms: i64, vp: (f64, f64), profile: &str, styles: Option<&StyleTable>, rp: &mut Replay) -> bool {
    if !q.refresh(now_ms, vp, profile, styles, rp) {
        return false;
    }
    ov.set_above(q.layer());
    true
}
