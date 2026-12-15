//! FX45 — memo for [`super::painted`]: the shifted scrolled subtree is a PURE function of the
//! built items, the port and `scrollTop`, but one presented frame asks for it up to three times
//! (`overlay::compose_over`, `overpaint::repaint_over`, the frame step's shift plan), and each ask
//! cloned every shifted item's `Kind` (a text run's glyph vectors) into a fresh `Arc`. The memo is
//! keyed by CONTENT — the fold of every item hash, the port, the owner prefix and the `dy` bits —
//! so a hit can only ever return the vector the slow path would have built.
use std::cell::RefCell;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::render::scene::Item;
use super::ScrollBox;

thread_local! {
    static MEMO: RefCell<Option<(u64, Vec<Arc<Item>>)>> = const { RefCell::new(None) };
}

fn key(items: &[Arc<Item>], s: &ScrollBox, dy: f32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    items.len().hash(&mut h);
    for it in items { it.hash.hash(&mut h); }
    s.key.hash(&mut h);
    for v in s.body { v.to_bits().hash(&mut h); }
    dy.to_bits().hash(&mut h);
    h.finish()
}

pub(super) fn painted_shifted(items: &[Arc<Item>], s: &ScrollBox, dy: f32, shift: impl Fn(&Item) -> Item) -> Vec<Arc<Item>> {
    let k = key(items, s, dy);
    if let Some(v) = MEMO.with(|m| m.borrow().as_ref().filter(|(mk, _)| *mk == k).map(|(_, v)| v.clone())) {
        return v;
    }
    let prefix = format!("{}>", s.key);
    let out: Vec<Arc<Item>> = items
        .iter()
        .map(|it| match it.owner.as_deref() {
            Some(o) if o.starts_with(&prefix) => Arc::new(shift(it)),
            _ => it.clone(),
        })
        .collect();
    MEMO.with(|m| *m.borrow_mut() = Some((k, out.clone())));
    out
}
