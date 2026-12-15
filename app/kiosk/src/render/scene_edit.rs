// Scene edits for the animation driver: swap one item of a scene for an animated variant.
//
// Two forms, because a tween driver and a one-shot caller pay different costs:
//  * `set_item` mutates in place — the frame driver's form (FX41/R13: `paint_frame` used to clone
//    the whole `Vec<Arc<Item>>` once PER TWEEN PER FRAME, i.e. N vec clones for N tweens);
//  * `replace_item` copies the scene — the form tests and one-shot callers use, kept so a caller
//    never has to reason about aliasing.
//
// Both keep paint order untouched (the index addresses the stacking position, and the animated
// variant carries the same content hash, so damage/overlay diffing is unaffected).
use std::sync::Arc;

use super::scene::{Item, Scene};

impl Scene {
    /// Replace `items[idx]` IN PLACE — the animated variant takes the source item's stacking slot.
    /// A stale index is a no-op, never a panic (FX28: the driver already skips such a tween; this is
    /// the belt to that braces).
    pub fn set_item(&mut self, idx: usize, item: Arc<Item>) {
        if let Some(slot) = self.items.get_mut(idx) { *slot = item; }
    }

    /// The same scene with `items[idx]` replaced — the way an animation swaps in an item variant
    /// (tweened opacity/colour, or the message text at a fade swap).
    pub fn replace_item(&self, idx: usize, item: Arc<Item>) -> Scene {
        let mut sc = Scene { bg_raw: self.bg_raw.clone(), bg: self.bg, items: self.items.clone(), fades: self.fades.clone() };
        sc.set_item(idx, item);
        sc
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(x: f64) -> serde_json::Value {
        serde_json::json!({"k": "b", "r": [x, 0.0, 10.0, 10.0], "bg": "rgb(255,0,0)",
            "rad": [0.0, 0.0, 0.0, 0.0], "bw": [0.0, 0.0, 0.0, 0.0],
            "bs": ["none", "none", "none", "none"], "bc": ["rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)", "rgb(0,0,0)"]})
    }

    fn scene() -> Scene {
        Scene::from_json(&serde_json::json!({"bodyBg": "rgb(1,2,3)", "items": [boxed(0.0), boxed(20.0), boxed(40.0)]}))
    }

    /// FX41 (R13): the in-place form must be exactly the copying form minus the copy — same scene,
    /// and every untouched item still the SAME `Arc` (that is the whole saving: N tweens no longer
    /// clone the vec N times).
    #[test]
    fn set_item_is_replace_item_in_place_and_shares_the_untouched_items() {
        let base = scene();
        assert_eq!(base.items.len(), 3);
        let variant = Arc::new(base.items[1].with_op(0.5));
        let copied = base.replace_item(1, variant.clone());
        let mut in_place = base.clone();
        in_place.set_item(1, variant.clone());
        assert!(copied.same_as(&in_place), "the two forms must build the same scene");
        assert_eq!(copied.items[1].opacity(), 0.5, "the variant took the slot");
        for i in [0usize, 2] {
            assert!(Arc::ptr_eq(&base.items[i], &copied.items[i]), "replace_item cloned item {i}");
            assert!(Arc::ptr_eq(&base.items[i], &in_place.items[i]), "set_item cloned item {i}");
        }
        // A stale index is a no-op, never a panic (FX28).
        in_place.set_item(99, variant);
        assert!(copied.same_as(&in_place));
    }
}
