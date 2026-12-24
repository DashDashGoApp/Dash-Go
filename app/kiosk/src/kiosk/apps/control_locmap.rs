//! The Location page's map: one picture per place, read off the UI thread. The server draws it
//! (`/api/event-map-img`), the same source the event popups use.
use std::sync::{Arc, Mutex};

use tiny_skia::Pixmap;

use super::control::Control;

const CAP: usize = 8 << 20;

#[derive(Clone, Debug, Default)]
pub struct LocMap {
    /// The place asked for, as the request spells it.
    pub key: String,
    /// `None` while it is on its way; `Some(None)` = no picture could be had.
    pub img: Option<Option<Arc<Pixmap>>>,
}

type Slot = Option<(String, Option<Arc<Pixmap>>)>;
static DONE: Mutex<Slot> = Mutex::new(None);

/// Ask for the current location's map if it is not the one held. True = the picture changed.
pub(crate) fn tick(c: &mut Control) -> bool {
    if super::control_ui::slug(c) != "loc" {
        return false;
    }
    let place = c.settingspage.as_ref().and_then(|s| s.location.as_ref()).and_then(|l| {
        let n = |k: &str| l.get(k).and_then(|v| v.as_f64()).filter(|v| v.is_finite());
        Some(format!("lat={:.6}&lon={:.6}&z=10", n("lat")?, n("lon")?))
    });
    let Some(key) = place else { return false };
    if c.ui.map.key != key {
        c.ui.map = LocMap { key: key.clone(), img: None };
        let port = c.port();
        let spawned = std::thread::Builder::new().name("loc-map".into()).spawn(move || {
            let img = crate::data::http::get(port, &format!("/api/event-map-img?{key}"), CAP)
                .ok()
                .and_then(|b| crate::data::svgmap_paint::decode(&b).ok())
                .map(Arc::new);
            if let Ok(mut d) = DONE.lock() {
                *d = Some((key, img));
            }
            crate::kiosk::evmap_wake::notify();
        });
        if spawned.is_err() {
            c.ui.map.img = Some(None);
        }
        return true;
    }
    if c.ui.map.img.is_some() {
        return false;
    }
    let mine = DONE.lock().ok().and_then(|mut d| if d.as_ref().is_some_and(|(k, _)| *k == key) { d.take() } else { None });
    match mine {
        Some((_, img)) => {
            c.ui.map.img = Some(img);
            true
        }
        None => false,
    }
}
