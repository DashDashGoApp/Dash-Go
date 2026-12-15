//! F12-apphit — the neutral contract between an APP BODY BUILDER and the live tap router: the
//! tappable boxes the body painted (content coordinates) and the painted body itself.
//!
//! `kiosk::app_route` routes a press inside an open app by asking the painter what it drew, so a
//! hit rect can never drift from the picture (the same read-back rule `overlay::card_at` and
//! `surfaces::box_rect` follow). Keeping the type in `scene_build` lets a body builder declare its
//! own hit tags without depending on the kiosk loop.
use std::sync::Arc;

use crate::render::scene::Item;

/// One tappable box of a painted body (`[x, y, w, h]`, content space: the body port's top-left
/// before its scroll offset).
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub rect: [f64; 4],
    /// What the box does. The body builder owns the vocabulary; `kiosk::apps::lists` speaks
    /// `add`, `toggle`, `manage`, `save`, `cancel`, `check:<i>`, `main:<i>`, `edit:<i>`,
    /// `remove:<i>`.
    pub tag: String,
}

impl Hit {
    pub fn new(rect: [f64; 4], tag: String) -> Hit { Hit { rect, tag } }

    pub fn is(&self, what: &str) -> bool { self.tag == what }

    /// `check:3` → `Some(("check", 3))`.
    pub fn split(&self) -> Option<(&str, usize)> {
        let (a, b) = self.tag.split_once(':')?;
        Some((a, b.parse().ok()?))
    }

    pub fn within(&self, x: f64, y: f64) -> bool {
        let [rx, ry, rw, rh] = self.rect;
        x >= rx && x < rx + rw && y >= ry && y < ry + rh
    }
}

/// What one app body build hands back: the items to paint inside the shell's body port, the content
/// height the port scrolls over (`scrollHeight`), every tappable box, and the content box of each
/// text field the body paints, in tap order (the OSK host focuses, scrolls and reveals those).
pub struct BodyPaint {
    pub items: Vec<Arc<Item>>,
    pub content_h: f64,
    pub hits: Vec<Hit>,
    pub fields: Vec<[f64; 4]>,
}

impl BodyPaint {
    pub fn empty() -> BodyPaint { BodyPaint { items: Vec::new(), content_h: 0.0, hits: Vec::new(), fields: Vec::new() } }
}
