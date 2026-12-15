//! FX101 — present a burn-in-SHIFTED rect straight from the canonical frame.
//!
//! The pixel shift (`kiosk::display_modes`) used to move the presented region of the frame in place
//! (`display_shift::apply`), present it, and move it back (`display_shift::undo`): two memmoves of the
//! whole region plus the strip save/restore on EVERY present while the offset is non-zero — which is
//! all day, since the offset only returns to (0,0) one minute in nine. On the dev device that was most
//! of a message-fade step's present (a 1134x98 band, ~450 KB moved twice) and the bulk of the
//! once-a-minute whole-frame present (8.3 MB moved twice).
//!
//! The shift is a pure re-addressing: a destination pixel `p` shows the frame's pixel `p - off`, or
//! the page background where `p - off` lies outside the frame. So the swizzle into the MIT-SHM segment
//! can read the source rows at `-off` directly and write the background into the vacated strip —
//! the segment receives byte for byte what the in-place path made it receive, and the frame is never
//! touched. Gate: `tests` below compare against `display_shift::apply` + `swizzle_rect` + `undo` for
//! every sign of offset, partial and whole rects, and rects touching every edge.
use tiny_skia::Pixmap;
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::ImageFormat;

use super::{swizzle_row, X11};

/// The BGRX bytes of one RGBA background pixel, exactly as `swizzle_row` produces them.
fn bgx(bg: [u8; 4]) -> [u8; 4] {
    let mut d = [0u8; 4];
    swizzle_row(&bg, &mut d);
    d
}

/// Swizzle the destination rect `d` (frame coordinates, `x0,y0,x1,y1`, already clipped to the frame)
/// of the SHIFTED frame into `dst`: `dst(p) = swizzle(pm(p - off))`, or `bg` where `p - off` is off
/// the frame.
pub fn swizzle_shifted(pm: &Pixmap, dst: &mut [u8], dst_stride: usize, d: [i32; 4], off: (i32, i32), bg: [u8; 4]) {
    let (w, h) = (pm.width() as i32, pm.height() as i32);
    let fill = bgx(bg);
    let src = pm.data();
    let pw = w as usize * 4;
    // the destination columns whose source column is on the frame
    let (xa, xb) = ((d[0]).max(off.0).min(d[2]), (d[2]).min(w + off.0).max(d[0]));
    let (xa, xb) = (xa, xb.max(xa));
    for y in d[1]..d[3] {
        let row = &mut dst[y as usize * dst_stride + d[0] as usize * 4..y as usize * dst_stride + d[2] as usize * 4];
        let sy = y - off.1;
        if sy < 0 || sy >= h {
            row.as_chunks_mut::<4>().0.fill(fill);
            continue;
        }
        let (a, b) = ((xa - d[0]) as usize * 4, (xb - d[0]) as usize * 4);
        row[..a].as_chunks_mut::<4>().0.fill(fill);
        row[b..].as_chunks_mut::<4>().0.fill(fill);
        if b > a {
            let s0 = sy as usize * pw + (xa - off.0) as usize * 4;
            swizzle_row(&src[s0..s0 + (b - a)], &mut row[a..b]);
        }
    }
}

/// Present the shifted rect `d` through MIT-SHM. `None` = no SHM segment (the caller keeps the
/// in-place path, which the PutImage fallback serves); `Some(false)` = the connection is gone.
pub fn present_shifted_checked(x: &mut X11, pm: &Pixmap, d: [i32; 4], off: (i32, i32), bg: [u8; 4]) -> Option<bool> {
    let s = x.shm.as_ref()?;
    let (rw, rh) = (x.root_w as i32, x.root_h as i32);
    let d = [d[0].max(0), d[1].max(0), d[2].min(rw).min(pm.width() as i32), d[3].min(rh).min(pm.height() as i32)];
    if d[2] <= d[0] || d[3] <= d[1] { return Some(true); }
    let stride = x.root_w as usize * 4;
    // SAFETY: the segment is `root_w * root_h * 4` bytes, mapped for the connection's lifetime.
    let seg = unsafe { std::slice::from_raw_parts_mut(s.inner.ptr, s.inner.len) };
    swizzle_shifted(pm, seg, stride, d, off, bg);
    let fmt: u8 = ImageFormat::Z_PIXMAP.into();
    let (w, h) = ((d[2] - d[0]) as u16, (d[3] - d[1]) as u16);
    Some(x.conn.shm_put_image(x.win, x.gc, x.root_w, x.root_h, d[0] as u16, d[1] as u16, w, h,
        d[0] as i16, d[1] as i16, 24, fmt, false, s.seg, 0).is_ok())
}

/// True when presents go through MIT-SHM (the only path [`present_shifted_checked`] serves).
pub fn has_shm(x: &X11) -> bool { x.shm.is_some() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kiosk::display_shift::{apply, undo, Undo};

    fn frame(w: u32, h: u32) -> Pixmap {
        let mut pm = Pixmap::new(w, h).unwrap();
        for (i, b) in pm.data_mut().iter_mut().enumerate() { *b = (i * 7 + i / 13) as u8; }
        pm
    }

    /// The pre-FX101 bytes: shift the region in place, swizzle the destination rect, shift back.
    fn reference(pm: &mut Pixmap, region: [i32; 4], d: [i32; 4], off: (i32, i32), bg: [u8; 4], stride: usize) -> Vec<u8> {
        let mut out = vec![0x5a; stride * pm.height() as usize];
        let before = pm.data().to_vec();
        let mut u = Undo::new();
        apply(pm, region, off, bg, &mut u);
        super::super::swizzle_rect(pm, &mut out, stride, d[0] as usize, d[1] as usize, d[2] as usize, d[3] as usize);
        undo(pm, region, off, bg, &u);
        assert_eq!(pm.data(), &before[..], "reference must restore the frame");
        out
    }

    fn shifted(rc: [i32; 4], off: (i32, i32), w: i32, h: i32) -> Option<[i32; 4]> {
        let d = [(rc[0] + off.0).max(0), (rc[1] + off.1).max(0), (rc[2] + off.0).min(w), (rc[3] + off.1).min(h)];
        (d[2] > d[0] && d[3] > d[1]).then_some(d)
    }

    #[test]
    fn a_shifted_present_is_byte_identical_to_the_in_place_shift() {
        let (w, h) = (61, 37);
        let stride = w as usize * 4;
        let bg = [11, 22, 33, 255];
        let full = [0, 0, w, h];
        let rects = [[0, 0, w, h], [3, 4, 20, 9], [0, 0, 7, 5], [50, 30, 61, 37], [0, 20, 61, 23], [40, 0, 41, 37]];
        let mut n = 0;
        for dx in -3..=3 {
            for dy in -3..=3 {
                if (dx, dy) == (0, 0) { continue; }
                for rc in rects {
                    let mut pm = frame(w as u32, h as u32);
                    let whole = rc == full;
                    let Some(d) = (if whole { Some(full) } else { shifted(rc, (dx, dy), w, h) }) else { continue };
                    // `Modes::present`'s region: the rect's source AND destination (whole = the frame)
                    let region = if whole { full } else {
                        [rc[0].min(d[0]), rc[1].min(d[1]), rc[2].max(d[2]), rc[3].max(d[3])]
                    };
                    let want = reference(&mut pm, region, d, (dx, dy), bg, stride);
                    let mut got = vec![0x5a; stride * h as usize];
                    let before = pm.data().to_vec();
                    swizzle_shifted(&pm, &mut got, stride, d, (dx, dy), bg);
                    assert_eq!(pm.data(), &before[..], "the frame is never touched");
                    assert!(got == want, "off ({dx},{dy}) rect {rc:?} dest {d:?}");
                    n += 1;
                }
            }
        }
        assert!(n > 200, "vacuous: {n}");
    }
}
