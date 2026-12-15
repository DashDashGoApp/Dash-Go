//! F21 — the interactive map's OSM tile plan: Web-Mercator world pixels, the visible tile grid for
//! a stage/centre/zoom, and where a resolved place lands on screen.
//!
//! This is the native replacement for what the Google embed did inside its iframe (D17): the kiosk
//! asks the control server for the tiles of the grid this module computes (`/api/map/tile`, the
//! same proxy the radar stage uses) and blits them at 1:1 256 px. Nothing here fetches or paints.
//!
//! Geometry is deliberately plain and total:
//! * `world_px` is the standard slippy-map projection (`lon -> (lon+180)/360 * 256*2^z`,
//!   `lat -> (1 - ln(tan+sec)/pi)/2 * 256*2^z`), clamped to the Mercator limit so a bad geocode can
//!   never produce an infinite origin;
//! * the grid is every tile that INTERSECTS the stage box, with the fractional origin carried in
//!   the tile rects — so a pan is a sub-pixel move of the same tiles, and a tile boundary crossing
//!   is exactly one tile entering/leaving the set;
//! * `pan` is FINGER travel in screen px (content follows the finger, so the world origin moves the
//!   other way);
//! * x wraps around the antimeridian (`rem_euclid`), y clamps: there is nothing above the pole.

/// One OSM tile is 256 CSS px square at every zoom (the slippy-map convention).
pub const TILE: f64 = 256.0;
/// Web-Mercator's latitude limit (`atan(sinh(pi))`), the projection's own bound.
pub const MERC_LAT: f64 = 85.051_128_779_806_59;

/// The world-pixel position of a coordinate at `z` (x east, y south), origin top-left.
pub fn world_px(lat: f64, lon: f64, z: i64) -> (f64, f64) {
    let z = z.clamp(0, 19);
    let n = TILE * (1u64 << z) as f64;
    let x = (lon + 180.0) / 360.0 * n;
    let lat = lat.clamp(-MERC_LAT, MERC_LAT);
    let s = lat.to_radians().sin();
    let y = (0.5 - ((1.0 + s) / (1.0 - s)).ln() / (4.0 * std::f64::consts::PI)) * n;
    (x, y)
}

/// One tile of the visible grid: its slippy coordinates and its screen box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub z: i64,
    pub x: i64,
    pub y: i64,
    pub rect: [f64; 4],
}

/// The visible grid for `stage`, centred on `(lat, lon)` at `z`, panned by `pan` screen px.
/// Returns the slots in row-major order (top-left first) and the stage's world origin, which
/// [`screen_of`] needs for the centre marker.
pub fn view(lat: f64, lon: f64, z: i64, stage: [f64; 4], pan: (f64, f64)) -> (Vec<Slot>, (f64, f64)) {
    let z = z.clamp(0, 19);
    let (cx, cy) = world_px(lat, lon, z);
    let ox = cx - stage[2] / 2.0 - pan.0;
    let oy = cy - stage[3] / 2.0 - pan.1;
    let n = 1i64 << z;
    let mut out = Vec::new();
    if stage[2] < 1.0 || stage[3] < 1.0 {
        return (out, (ox, oy));
    }
    // Half-open on the right/bottom: a tile whose left edge is exactly the stage's right edge is
    // NOT visible (it would paint zero pixels), which keeps the set stable across a pan of exactly
    // one tile.
    let tx0 = (ox / TILE).floor() as i64;
    let ty0 = (oy / TILE).floor() as i64;
    // A sub-nanopixel inset (`f64::EPSILON` alone is absorbed by 768+512 and rounds back up).
    let tx1 = ((ox + stage[2] - 1e-6) / TILE).floor() as i64;
    let ty1 = ((oy + stage[3] - 1e-6) / TILE).floor() as i64;
    for ty in ty0..=ty1 {
        if ty < 0 || ty >= n {
            continue;
        }
        for tx in tx0..=tx1 {
            let rx = stage[0] + tx as f64 * TILE - ox;
            let ry = stage[1] + ty as f64 * TILE - oy;
            out.push(Slot { z, x: tx.rem_euclid(n), y: ty, rect: [rx, ry, TILE, TILE] });
        }
    }
    (out, (ox, oy))
}

/// Where `(lat, lon)` paints inside `stage` for a view whose world origin is `origin` — the
/// search marker. The square of side `side` centred on the point, in stage boxes.
pub fn screen_of(lat: f64, lon: f64, z: i64, origin: (f64, f64), stage: [f64; 4], side: f64) -> [f64; 4] {
    let (px, py) = world_px(lat, lon, z);
    let x = stage[0] + px - origin.0;
    let y = stage[1] + py - origin.1;
    [x - side / 2.0, y - side / 2.0, side, side]
}

/// Clamp a pan so the stage never shows past a pole: the world is `256*2^z` tall, so the origin may
/// sit in `[0, world - stage_h]`. x is unbounded (it wraps at the antimeridian).
pub fn clamp_pan(lat: f64, lon: f64, z: i64, stage: [f64; 4], pan: (f64, f64)) -> (f64, f64) {
    let (_, cy) = world_px(lat, lon, z);
    let world = TILE * (1u64 << z.clamp(0, 19)) as f64;
    let oy = (cy - stage[3] / 2.0 - pan.1).clamp(0.0, (world - stage[3]).max(0.0));
    let _ = lon;
    (pan.0, cy - stage[3] / 2.0 - oy)
}

/// `2^z` tiles per axis, the wrap modulus.
pub fn tiles_per_axis(z: i64) -> i64 {
    1i64 << z.clamp(0, 19)
}

/// The widths of one `flex:G 1 0` row (gaps charged between items, each track to the nearest
/// 1/64 LayoutUnit) — the port `layout::osk_geom::flex_widths` already gates, returned in CSS px.
/// `#mapkeyboard .oskkey` and `#maptools .maptoolbtn` are both `flex:G 1 0`.
pub fn grow_rows(row_w: f64, grows: &[f64], gap: f64) -> Vec<f64> {
    let n = grows.len();
    if n == 0 {
        return Vec::new();
    }
    let free = (row_w - gap * (n.saturating_sub(1)) as f64).max(0.0);
    let extra = vec![0.0; n];
    let floors = vec![0.0; n];
    crate::layout::osk_geom::flex_widths(free, grows, &extra, &floors).iter().map(|lu| *lu as f64 / 64.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_equator_and_prime_meridian_land_on_the_centre_of_the_world() {
        let (x, y) = world_px(0.0, 0.0, 3);
        assert_eq!(x, 1024.0);
        assert!((y - 1024.0).abs() < 1e-9, "y={y}");
        // A 512 px stage there shows tiles 3..=4 on both axes, at 1:1 256 px slots.
        let (slots, _) = view(0.0, 0.0, 3, [0.0, 0.0, 512.0, 512.0], (0.0, 0.0));
        let coords: Vec<(i64, i64)> = slots.iter().map(|s| (s.x, s.y)).collect();
        assert_eq!(coords, vec![(3, 3), (4, 3), (3, 4), (4, 4)]);
        assert_eq!(slots[0].rect, [0.0, 0.0, 256.0, 256.0]);
        assert_eq!(slots[3].rect, [256.0, 256.0, 256.0, 256.0]);
    }

    #[test]
    fn a_full_tile_pan_replaces_the_leading_column() {
        let stage = [0.0, 0.0, 512.0, 512.0];
        let (_, before) = view(0.0, 0.0, 3, stage, (0.0, 0.0));
        let (slots, after) = view(0.0, 0.0, 3, stage, (256.0, 0.0));
        assert_eq!(after.0, before.0 - 256.0, "content moved right by one tile");
        let coords: Vec<(i64, i64)> = slots.iter().map(|s| (s.x, s.y)).collect();
        assert_eq!(coords, vec![(2, 3), (3, 3), (2, 4), (3, 4)]);
    }

    #[test]
    fn x_wraps_and_y_clamps_at_the_poles() {
        // A stage wider than the z=2 world: the origin sits two columns WEST of it (x = -2), and
        // those columns wrap to 2 and 3; the rows stay inside the world.
        let (slots, origin) = view(0.0, 0.0, 2, [0.0, 0.0, 2048.0, 256.0], (0.0, 0.0));
        assert_eq!(origin.0, -512.0);
        assert_eq!(slots[0].x, 2, "-2 rem_euclid 4");
        assert!(slots.iter().all(|s| (0..4).contains(&s.y)));
        // Every visible row repeats the wrapped column order `-2..=5` -> `2,3,0,1,2,3,0,1`.
        let per_row = slots.len() / slots.iter().map(|s| s.y).collect::<std::collections::BTreeSet<_>>().len();
        assert_eq!(per_row, 8);
        assert_eq!(slots.iter().take(8).map(|s| s.x).collect::<Vec<_>>(), vec![2, 3, 0, 1, 2, 3, 0, 1]);
        // Panning the origin above the pole leaves only the rows that exist (none is negative).
        let (slots, origin) = view(0.0, 0.0, 2, [0.0, 0.0, 256.0, 256.0], (0.0, 600.0));
        assert!(origin.1 < 0.0);
        assert!(slots.iter().all(|s| s.y == 0));
    }

    #[test]
    fn a_zoom_preset_changes_the_grid_at_the_same_centre() {
        let stage = [0.0, 0.0, 512.0, 512.0];
        let (z8, _) = view(0.0, 0.0, 8, stage, (0.0, 0.0));
        let (z11, _) = view(0.0, 0.0, 11, stage, (0.0, 0.0));
        assert!(z8.iter().all(|s| s.z == 8) && z11.iter().all(|s| s.z == 11));
        assert_eq!(z8.len(), z11.len(), "same stage, same 2x2 window");
        assert_ne!(z8[0].x, z11[0].x);
    }

    #[test]
    fn the_marker_lands_on_the_stage_centre_before_any_pan() {
        let stage = [0.0, 73.0, 512.0, 300.0];
        let (_, origin) = view(44.0, -93.0, 12, stage, (0.0, 0.0));
        let m = screen_of(44.0, -93.0, 12, origin, stage, 18.0);
        assert!((m[0] + 9.0 - (stage[0] + stage[2] / 2.0)).abs() < 1e-6);
        assert!((m[1] + 9.0 - (stage[1] + stage[3] / 2.0)).abs() < 1e-6);
    }

    #[test]
    fn the_pan_clamp_stops_at_the_poles() {
        let stage = [0.0, 0.0, 512.0, 512.0];
        // Dragging the finger UP moves the world north out of view: the origin stops at the
        // world's bottom edge (one stage above it).
        let pan = clamp_pan(0.0, 0.0, 2, stage, (0.0, -100_000.0));
        let (_, origin) = view(0.0, 0.0, 2, stage, pan);
        assert_eq!(origin.1, 1024.0 - 512.0);
        // Dragging DOWN: nothing above the north pole, so the origin stops at 0.
        let pan = clamp_pan(0.0, 0.0, 2, stage, (0.0, 100_000.0));
        let (_, origin) = view(0.0, 0.0, 2, stage, pan);
        assert_eq!(origin.1, 0.0);
    }

    #[test]
    fn grow_rows_splits_the_free_space_like_the_flexbox_loop() {
        let w = grow_rows(1000.0, &[1.0, 1.0], 8.0);
        assert_eq!(w.len(), 2);
        assert!((w[0] - 496.0).abs() < 1e-6 && (w[1] - 496.0).abs() < 1e-6, "{w:?}");
        let wide = grow_rows(1000.0, &[1.0, 1.0, 1.8], 7.0);
        assert!(wide[2] > wide[0]);
        assert!((wide.iter().sum::<f64>() + 14.0 - 1000.0).abs() < 0.05, "{wide:?}");
    }
}
