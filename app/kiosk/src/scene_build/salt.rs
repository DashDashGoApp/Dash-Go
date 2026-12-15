//! G2 content salt for built item hashes (moved out of `mod.rs` for the 400-line guard).
use std::cell::RefCell;
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};

use crate::render::scene::Kind;

thread_local! {
    /// FX53: ONE reused buffer for a box's `{:?}` bytes. `content_salt` used to run `format!` for
    /// every BoxItem of every build — a `String` allocation plus a Debug format per box, and a box
    /// is the most common item on a page (the Calendars manager is almost all boxes). The bytes
    /// written here are IDENTICAL to `format!("{b:?}")`, so every content hash keeps its exact
    /// value: `Builder::next_hash` mixes the salt into the item hash, and the damage map, the group
    /// keys, the pop-scroll memo, the backdrop keys and `kiosk::hitscene` all key on that hash.
    /// (No hash value is persisted, captured or compared across builds, so a *different* function
    /// would also have been legal — but identical bytes are provably identical and cost nothing.)
    static BOX_DEBUG: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Hash of everything an item paints (see `Builder::next_hash`). f32s hash by bit pattern.
pub(super) fn content_salt(kind: &Kind, bbox: [f32; 4], clip: [f32; 4], op: f32) -> u64 {
    let mut h = DefaultHasher::new();
    let f = |v: &[f32], h: &mut DefaultHasher| for x in v { x.to_bits().hash(h); };
    f(&bbox, &mut h);
    f(&clip, &mut h);
    op.to_bits().hash(&mut h);
    match kind {
        Kind::Box(b) => {
            0u8.hash(&mut h);
            BOX_DEBUG.with(|c| {
                let mut s = c.borrow_mut();
                s.clear();
                // Writing into a `String` never fails (the `Result` only carries `fmt::Error`).
                let _ = write!(s, "{b:?}");
                s.hash(&mut h);
            });
        }
        Kind::Svg(s) => { 1u8.hash(&mut h); f(&s.r, &mut h); s.svg_hash.hash(&mut h); }
        Kind::Text(t) => {
            2u8.hash(&mut h);
            t.stack.hash(&mut h);
            t.weight.hash(&mut h);
            f(&[t.px, t.ls], &mut h);
            f(&t.c, &mut h);
            t.has_idx.hash(&mut h);
            t.ell.map(f32::to_bits).hash(&mut h);
            for &(ch, x, y, w, gh) in &t.glyphs { ch.hash(&mut h); f(&[x, y, w, gh], &mut h); }
            t.idx.hash(&mut h);
            t.src.hash(&mut h);
        }
        _ => { 3u8.hash(&mut h); }
    }
    h.finish()
}

/// FX53 proof standard: the pre-FX53 body, byte for byte (`format!` per box). Kept only for the
/// equivalence test — `salt_tests` asserts the two agree for every box of every captured scene and
/// for the adversarial BoxItems below, i.e. the optimisation changed allocations and nothing else.
#[cfg(test)]
pub(super) fn content_salt_reference(kind: &Kind, bbox: [f32; 4], clip: [f32; 4], op: f32) -> u64 {
    let mut h = DefaultHasher::new();
    let f = |v: &[f32], h: &mut DefaultHasher| for x in v { x.to_bits().hash(h); };
    f(&bbox, &mut h);
    f(&clip, &mut h);
    op.to_bits().hash(&mut h);
    match kind {
        Kind::Box(b) => { 0u8.hash(&mut h); format!("{b:?}").hash(&mut h); }
        Kind::Svg(s) => { 1u8.hash(&mut h); f(&s.r, &mut h); s.svg_hash.hash(&mut h); }
        Kind::Text(t) => {
            2u8.hash(&mut h);
            t.stack.hash(&mut h);
            t.weight.hash(&mut h);
            f(&[t.px, t.ls], &mut h);
            f(&t.c, &mut h);
            t.has_idx.hash(&mut h);
            t.ell.map(f32::to_bits).hash(&mut h);
            for &(ch, x, y, w, gh) in &t.glyphs { ch.hash(&mut h); f(&[x, y, w, gh], &mut h); }
            t.idx.hash(&mut h);
            t.src.hash(&mut h);
        }
        _ => { 3u8.hash(&mut h); }
    }
    h.finish()
}

#[cfg(test)]
#[path = "salt_tests.rs"]
mod tests;
