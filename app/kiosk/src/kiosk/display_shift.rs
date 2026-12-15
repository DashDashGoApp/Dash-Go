//! FX78 — the burn-in pixel shift, applied to the frame IN PLACE and then undone.
//!
//! FX73 measured the old shape (`display_modes::Modes::present`): a FRAME-SIZED mirror (8.29 MB at
//! 1920x1080) allocated on the first shifted present and kept for the life of the process, although
//! only one present's damage band is ever live. This module removes it. The region a present touches
//! is shifted in place, the host presents the canonical pixmap (so `Host::present`'s contract — pixels
//! at absolute rect coordinates — is untouched, and the bytes it reads are the very ones the mirror
//! held), and the region is then shifted back.
//!
//! A shift cannot be inverted by shifting back alone: the pixels pushed past the region's edge are
//! overwritten by the fill. Those are only `|dx|` columns and `|dy|` rows — a few KB even for a
//! whole-frame present — and they are what [`Undo`] keeps. [`apply`] saves them, [`undo`] returns the
//! frame to the byte it had, which is the invariant the pixel gates hold ("the canonical frame is NOT
//! mutated by the shift", `tests/display_modes.rs`).
//!
//! The row order is the classic 2-D memmove order (bottom-up when the content moves down, top-down
//! when it moves up) and each row moves with `copy_within`, so a shifted row can never read a byte
//! that has already been written.
use tiny_skia::Pixmap;

/// The strips one `apply` destroys, kept (and reused) so `undo` can put them back.
#[derive(Default)]
pub struct Undo {
    cols: Option<([i32; 4], Vec<u8>)>,
    rows: Option<([i32; 4], Vec<u8>)>,
}

impl Undo {
    pub fn new() -> Undo {
        Undo::default()
    }

    /// Bytes this undo holds — the number the FX78 memory gate asserts (a frame is 8.29 MB).
    pub fn bytes(&self) -> usize {
        self.cols.as_ref().map_or(0, |(_, v)| v.len()) + self.rows.as_ref().map_or(0, |(_, v)| v.len())
    }
}

/// Shift `region` (frame coordinates, already clipped to the frame) by `off`: every pixel receives the
/// pixel `off` to its upper-left, and pixels whose source lies outside `region` receive `bg`. Saves
/// what the shift destroys into `u`.
pub fn apply(pm: &mut Pixmap, region: [i32; 4], off: (i32, i32), bg: [u8; 4], u: &mut Undo) -> bool {
    if region[2] <= region[0] || region[3] <= region[1] || off == (0, 0) {
        u.cols = None;
        u.rows = None;
        return false;
    }
    u.cols = strip(pm, region, off.0, true);
    u.rows = strip(pm, region, off.1, false);
    shift(pm, region, off, bg);
    true
}

/// The inverse: shift back, then restore the strips `apply` saved. `u` stays reusable.
pub fn undo(pm: &mut Pixmap, region: [i32; 4], off: (i32, i32), bg: [u8; 4], u: &Undo) {
    shift(pm, region, (-off.0, -off.1), bg);
    if let Some((r, v)) = &u.cols {
        put(pm, *r, v);
    }
    if let Some((r, v)) = &u.rows {
        put(pm, *r, v);
    }
}

/// The `|d|`-wide strip a shift of `d` pushes past the region's edge: the trailing strip when the
/// content moves towards +x/+y, the leading one when it moves towards −x/−y.
fn strip(pm: &Pixmap, region: [i32; 4], d: i32, horizontal: bool) -> Option<([i32; 4], Vec<u8>)> {
    if d == 0 {
        return None;
    }
    let n = d.unsigned_abs();
    let r = if horizontal {
        if d > 0 { [region[2] - n as i32, region[1], region[2], region[3]] } else { [region[0], region[1], region[0] + n as i32, region[3]] }
    } else if d > 0 {
        [region[0], region[3] - n as i32, region[2], region[3]]
    } else {
        [region[0], region[1], region[2], region[1] + n as i32]
    };
    let r = [r[0].max(region[0]), r[1].max(region[1]), r[2].min(region[2]), r[3].min(region[3])];
    if r[2] <= r[0] || r[3] <= r[1] {
        return None;
    }
    let mut v = Vec::with_capacity(((r[2] - r[0]) * (r[3] - r[1]) * 4) as usize);
    take(pm, r, &mut v);
    Some((r, v))
}

/// Copy `r`'s rows out of `pm`, tightly packed (appends; the caller clears first).
fn take(pm: &Pixmap, r: [i32; 4], out: &mut Vec<u8>) {
    out.clear();
    let stride = pm.width() as usize * 4;
    let row = (r[2] - r[0]) as usize * 4;
    let src = pm.data();
    for y in r[1]..r[3] {
        let o = y as usize * stride + r[0] as usize * 4;
        out.extend_from_slice(&src[o..o + row]);
    }
}

/// Copy tightly packed rows back into `r`.
fn put(pm: &mut Pixmap, r: [i32; 4], bytes: &[u8]) {
    let stride = pm.width() as usize * 4;
    let row = (r[2] - r[0]) as usize * 4;
    let dst = pm.data_mut();
    for (i, y) in (r[1]..r[3]).enumerate() {
        let o = y as usize * stride + r[0] as usize * 4;
        dst[o..o + row].copy_from_slice(&bytes[i * row..(i + 1) * row]);
    }
}

/// The 2-D move itself: `dst(p) = src(p - off)` inside `region`, `bg` where the source is outside it.
fn shift(pm: &mut Pixmap, region: [i32; 4], off: (i32, i32), bg: [u8; 4]) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let b = [region[0].max(0), region[1].max(0), region[2].min(w), region[3].min(h)];
    if b[2] <= b[0] || b[3] <= b[1] {
        return;
    }
    let (dx, dy) = off;
    let stride = w as usize * 4;
    let row = (b[2] - b[0]) as usize * 4;
    let data = pm.data_mut();
    let n = (b[3] - b[1]) as usize;
    for i in 0..n {
        // Bottom-up when the content moves down: the row this one reads has not been written yet.
        let y = if dy > 0 { b[3] - 1 - i as i32 } else { b[1] + i as i32 };
        let sy = y - dy;
        let d0 = y as usize * stride + b[0] as usize * 4;
        if sy < b[1] || sy >= b[3] {
            for p in data[d0..d0 + row].chunks_exact_mut(4) {
                p.copy_from_slice(&bg);
            }
            continue;
        }
        let s0 = sy as usize * stride + b[0] as usize * 4;
        if dx > 0 {
            let d = dx as usize * 4;
            data.copy_within(s0..s0 + row - d, d0 + d);
            for p in data[d0..d0 + d].chunks_exact_mut(4) {
                p.copy_from_slice(&bg);
            }
        } else if dx < 0 {
            let d = (-dx) as usize * 4;
            data.copy_within(s0 + d..s0 + row, d0);
            for p in data[d0 + row - d..d0 + row].chunks_exact_mut(4) {
                p.copy_from_slice(&bg);
            }
        } else {
            data.copy_within(s0..s0 + row, d0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame with a unique byte pattern, so a restored frame is real evidence.
    fn frame(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).expect("frame");
        let d = pm.data_mut();
        for (i, b) in d.iter_mut().enumerate() {
            *b = (i % 251) as u8;
        }
        d[3] = 255; // the alpha of the first pixel, so a zeroed copy would be visible
        pm
    }

    /// Every pixel of a shifted frame arrives from the source the offset names, and the fill lands
    /// exactly where the source does not exist.
    #[test]
    fn the_shift_moves_the_region_and_fills_what_it_vacates() {
        let (bg, w, h) = ([1u8, 2, 3, 255], 9u32, 7u32);
        let pm = frame(w, h);
        let before = pm.data().to_vec();
        for off in [(1, 0), (2, 0), (-1, 0), (0, 1), (0, -2), (2, 1), (-2, -1), (-1, 2)] {
            let mut m = pm.clone();
            let mut u = Undo::new();
            assert!(apply(&mut m, [0, 0, w as i32, h as i32], off, bg, &mut u));
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    let (sx, sy) = (x - off.0, y - off.1);
                    let i = (y as usize * w as usize + x as usize) * 4;
                    let want: [u8; 4] = if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                        bg
                    } else {
                        let o = (sy as usize * w as usize + sx as usize) * 4;
                        let d = &before[o..o + 4];
                        [d[0], d[1], d[2], d[3]]
                    };
                    assert_eq!(&m.data()[i..i + 4], &want, "off {off:?} at ({x},{y})");
                }
            }
            undo(&mut m, [0, 0, w as i32, h as i32], off, bg, &u);
            assert_eq!(m.data(), &before[..], "off {off:?}: the frame must be restored byte for byte");
        }
    }

    /// A region that does not start at the frame's origin (the partial-present case) shifts and
    /// restores the same way, and leaves every pixel OUTSIDE it untouched.
    #[test]
    fn a_partial_region_leaves_the_rest_of_the_frame_alone() {
        let (bg, w, h) = ([9u8, 9, 9, 255], 12u32, 10u32);
        let pm = frame(w, h);
        let before = pm.data().to_vec();
        for region in [[3, 2, 9, 8], [0, 4, 12, 5], [10, 0, 12, 10]] {
            for off in [(1, 1), (-1, 0), (0, -1), (2, -2)] {
                let mut m = pm.clone();
                let mut u = Undo::new();
                apply(&mut m, region, off, bg, &mut u);
                undo(&mut m, region, off, bg, &u);
                assert_eq!(m.data(), &before[..], "region {region:?} off {off:?} must round-trip");
            }
        }
    }

    /// The memory number: a whole-frame 1920x1080 shift keeps the strips (a few KB), never a frame.
    #[test]
    fn the_undo_holds_strips_not_a_frame() {
        let mut pm = frame(1920, 1080);
        let mut u = Undo::new();
        apply(&mut pm, [0, 0, 1920, 1080], (2, 2), [0, 0, 0, 255], &mut u);
        let bytes = u.bytes();
        let strip_bytes = (2 * 1080 + 2 * 1920) * 4; // |dx| columns + |dy| rows
        assert_eq!(bytes, strip_bytes, "exactly the destroyed strips");
        assert!(bytes * 100 < 1920 * 1080 * 4, "the undo must be far smaller than a frame ({bytes} vs {})", 1920 * 1080 * 4);
    }
}