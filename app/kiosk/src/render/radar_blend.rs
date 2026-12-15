//! OT7 — the radar's FADE weights: `#radarframes`' `transition:opacity .18s ease`
//! (`app/ui/css/dashboard/touch-radar.css:25-27`, `radarSetLayerVisible` `radar-overlay.js:136-139`).
//!
//! 1.5.26 stacks two `.radar-frame-layer` divs of tiles and swaps which one carries
//! `.radar-layer-active` (`opacity:.72`) on every frame change; the CSS transition cross-fades them
//! over 180 ms with the `ease` timing function. The native kiosk never painted that fade (OT4,
//! §1) — the single layer was replaced in one paint.
//!
//! Here each frame is an OPAQUE stage picture (base map + radar ink, the module doc of
//! `render::radar_compose`), so the fade is an opacity cross-fade between two opaque pictures:
//! the outgoing one at 1.0 and the incoming one at [`incoming_opacity`]. At `p = 1` the incoming
//! picture covers the outgoing one exactly, which is what makes the settled frame byte-identical to
//! the pre-fade single picture.
//!
//! ## Why OT4's P2 is not here
//! OT4's P2 proposed caching the dimmed/tinted base tile to save ~40 % of `compose_tile`'s cost.
//! `compose_tile` blends in f32 and rounds ONCE, at the end (`render::blend`), so a cached
//! intermediate has to keep the f32 value to be byte-identical: 9 tiles × 256² × 3 × 4 B = **7.08 MB**.
//! A 4 B/px (u8) cache — the 2.3 MB P2 assumed — quantises `under` by up to 0.5/255, which moves
//! the rounded output by ±1 on roughly half of the inked pixels: not byte-identical. With the picture
//! composed off the loop (P1) the dim cost no longer reaches the frame at all, so the exact cache
//! buys nothing the Pi's RSS can pay for. Numbers in `ot7_radar_report.md`.

/// `transition:opacity .18s ease` — the CSS `ease` cubic-bezier(.25, .1, .25, 1) as a progress
/// curve. Solved by the same Newton iteration browsers use (3 fixed-point steps is exact to
/// ~1e-7 here, far below one 1/255 opacity step).
pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    // x(u) = 3(1-u)²u·x1 + 3(1-u)u²·x2 + u³ with x1 = .25, x2 = .25
    let x_at = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * u * 0.25 + 3.0 * v * u * u * 0.25 + u * u * u
    };
    let dx_at = |u: f32| {
        let v = 1.0 - u;
        3.0 * v * v * 0.25 + 6.0 * v * u * (0.25 - 0.25) + 3.0 * u * u * (1.0 - 0.25)
    };
    let mut u = t;
    for _ in 0..8 {
        let e = x_at(u) - t;
        if e.abs() < 1e-7 {
            break;
        }
        let d = dx_at(u);
        if d.abs() < 1e-6 {
            break;
        }
        u -= e / d;
        u = u.clamp(0.0, 1.0);
    }
    // y(u) = 3(1-u)²u·y1 + 3(1-u)u²·y2 + u³ with y1 = .1, y2 = 1
    let v = 1.0 - u;
    (3.0 * v * v * u * 0.1 + 3.0 * v * u * u * 1.0 + u * u * u).clamp(0.0, 1.0)
}

/// The INCOMING frame's opacity `elapsed_ms` into a `fade_ms` transition (`0` = just started,
/// `1` = settled). The outgoing picture is painted opaque underneath, so 1.0 is a full cover.
pub fn incoming_opacity(elapsed_ms: i64, fade_ms: i64) -> f32 {
    if fade_ms <= 0 {
        return 1.0;
    }
    ease(elapsed_ms as f32 / fade_ms as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The curve's ends are exact (the settled frame must be a full cover, the first step must not
    /// move a pixel) and it is monotone with CSS `ease`'s shape: fast out of 0, slow into 1.
    #[test]
    fn the_css_ease_curve_is_pinned_at_its_ends_and_its_shape() {
        assert_eq!((ease(0.0), ease(1.0)), (0.0, 1.0));
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
        let mid = ease(0.5);
        assert!(mid > 0.5, "ease is ahead of linear at the halfway point ({mid})");
        assert!(mid < 0.85, "...but not by much ({mid})");
        let mut prev = 0.0;
        for i in 0..=32 {
            let v = ease(i as f32 / 32.0);
            assert!(v >= prev, "monotone at {i}");
            prev = v;
        }
        assert_eq!(incoming_opacity(0, 180), 0.0);
        assert_eq!(incoming_opacity(180, 180), 1.0);
        assert_eq!(incoming_opacity(999, 180), 1.0);
        assert_eq!(incoming_opacity(0, 0), 1.0, "a zero-length fade is a cut");
    }
}
