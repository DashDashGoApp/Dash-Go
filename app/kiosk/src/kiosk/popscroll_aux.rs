//! FX27e: `popscroll` auxiliaries that keep it inside the 400-line source guard — the port's
//! content column (used by `shift_plan`) and the two `FX27_DEBUG` reporters (pure reads, run by
//! the frame loop and the `fx22_profile` bench, never on a scroll step).
use std::sync::Arc;

use super::{box_ring, fixed_damage, port_rect};
use crate::render::scene::{Item, Kind};

/// FX27: why [`shift_plan`] answered as it did — one line per surface, for the profiler and the
/// pixel gate (which cannot see the crate-private item kinds). No cost when unused.
pub fn plan_debug(o: &crate::kiosk::overlay::Overlay, vp: [i32; 2]) -> String {
    let Some(sb) = o.scroll() else { return "no scroll box".into() };
    let port = port_rect(sb, vp);
    let off = o.paint_rec().off();
    let d = off - sb.offset;
    let mut s = format!("port={port:?} rec_off={off} offset={} d={d} same_build={} ", sb.offset, o.paint_rec().same(o.items()));
    let fixed = fixed_damage(o.items(), &sb.key, port);
    match fixed {
        None => s.push_str("fixed_damage=REJECT"),
        Some(v) => {
            let mut reason = String::new();
            let prefix = format!("{}>", sb.key);
            for it in o.items() {
                if it.owner.as_deref().is_some_and(|x| x.starts_with(&prefix)) { continue }
                let meets = it.bbox[2] > port[0] as f32 && it.bbox[0] < port[2] as f32 && it.bbox[3] > port[1] as f32 && it.bbox[1] < port[3] as f32;
                if !meets { continue }
                match &it.kind {
                    Kind::Box(b) => reason.push_str(&format!("[box bgi={} bg={:?} rad={:?} bw={:?} shadows={} ring={}] ", b.bgi.len(), b.bg, b.rad, b.bw, b.shadows.len(), box_ring(b, port).map_or(-1, |v| v.len() as i32))),
                    _ => reason.push_str("[raster] "),
                }
            }
            s.push_str(&format!("fixed_rects={} {reason}", v.len()));
        }
    }
    s
}


/// FX27: the distinct clips the scrolled subtree paints through, by area (which of them are not the
/// port — a fixed `overflow:hidden` edge whose pixels a shift cannot carry).
pub fn clip_debug(o: &crate::kiosk::overlay::Overlay, vp: [i32; 2]) -> String {
    let Some(sb) = o.scroll() else { return "no scroll box".into() };
    let port = port_rect(sb, vp);
    let prefix = format!("{}>", sb.key);
    let mut m: std::collections::HashMap<[i32; 4], usize> = std::collections::HashMap::new();
    for it in o.items() {
        if !it.owner.as_deref().is_some_and(|x| x.starts_with(&prefix)) { continue }
        *m.entry([it.clip[0].floor() as i32, it.clip[1].floor() as i32, it.clip[2].ceil() as i32, it.clip[3].ceil() as i32]).or_default() += 1;
    }
    let mut v: Vec<([i32; 4], usize)> = m.into_iter().collect();
    v.sort_by_key(|(r, _)| -((r[2] - r[0]) as i64 * (r[3] - r[1]) as i64));
    format!("port={port:?} clips={:?}", &v[..v.len().min(6)])
}

/// FX27e (Q53): the COLUMNS of the port the scrolled subtree actually paints — the port
/// intersected with the content clip its items carry.
///
/// `#popbody{padding:18px 24px 24px}` makes that clip NARROWER than the scroll port
/// (`popup_weather_scroll::geom`), and nothing of the subtree paints in the padding columns: they
/// hold the panel, and in the lite layout the panel does not cover the whole port (measured: the
/// calendar's `.weekrow.alt` strip is visible in them). A step carried the port's full width, so
/// it carried columns that do not move with the content — they are damage, never moved.
pub(super) fn content_cols(items: &[Arc<Item>], key: &str, port: [i32; 4]) -> [i32; 4] {
    let prefix = format!("{key}>");
    let mut best = port;
    let mut best_area = -1i64;
    for it in items {
        if !it.owner.as_deref().is_some_and(|o| o.starts_with(&prefix)) { continue }
        let c = [it.clip[0].floor() as i32, it.clip[1].floor() as i32, it.clip[2].ceil() as i32, it.clip[3].ceil() as i32];
        let r = [c[0].max(port[0]), c[1].max(port[1]), c[2].min(port[2]), c[3].min(port[3])];
        if r[2] <= r[0] || r[3] <= r[1] { continue }
        let a = (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64;
        if a > best_area { best_area = a; best = r; }
    }
    best
}
