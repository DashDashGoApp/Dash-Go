//! F21/FX109 — the interactive map's `#mapkeyboard` painter and the stage NOTICE, split out of
//! `scene_build::map` (400-line guard). The keyboard is painted only while it is up (FX109 docks it
//! when the surface opens on a query); the action row carries FX109's `Hide` key after `Search`.
use super::keys::seg;
use super::map::{edge_border, font, run_c, style, MapHit, MapPaint, ACCENT, DIM, FG, LINE, OSK_HINT, PANEL};
use super::map_geom::Geom;
use super::paint::paint_run_style;
use super::Builder;
use crate::render::Replay;

/// `#mapkeyboard` at `g.keyboard`: the letter/symbol rows, the action row and the hint line.
pub(super) fn keyboard(b: &mut Builder, rp: &mut Replay, p: &MapPaint<'_>, g: &Geom, root_key: &str, hits: &mut Vec<(MapHit, [f64; 4])>) {
    let vw = p.vp.0;
    let kb = g.keyboard;
    let kb_key = format!("{root_key}>{}", seg("div", &[], Some("mapkeyboard"), 2));
    // FX109b: opaque underlay — the tiles are painted unclipped beneath (`map::build`).
    b.push_box(kb, &style(super::map::BG, 0.0, LINE, 0.0, FG, font("Libre Franklin", 16.0, "400")), &format!("{root_key}>div.mapkeyboard-underlay"));
    b.push_box(kb, &edge_border(PANEL, true), &kb_key);
    let row_w = (vw - 2.0 * g.kb_pad_x).clamp(1.0, 1040.0);
    let mut ky = kb[1] + 1.0 + g.kb_pad_y;
    let last_i = p.rows.len().saturating_sub(1);
    for (ri, row) in p.rows.iter().enumerate() {
        let last = ri == last_i && ri > 0;
        // The action row's grows are the CSS's (`wide` 1.6, `space` 5) EXCEPT space: WebKit resolves it
        // to 4.62 in the captured layout (126.73 x 366.31 of a 1000 px free row at 1080; 123.53 x
        // 356.31 of 974 at 600 — both fit 4.62, neither fits 5). Ported as measured.
        let grows: Vec<f64> = row.iter().map(|lab| if last && lab == "space" { 4.62 } else if last { 1.6 } else { 1.0 }).collect();
        let widths = crate::layout::map_tiles::grow_rows(row_w, &grows, g.gap);
        let row_key = format!("{kb_key}>{}", seg("div", &["oskrow"], None, ri));
        let mut kx = kb[0] + (vw - row_w) / 2.0;
        for (ki, label) in row.iter().enumerate() {
            let r = [kx, ky, widths[ki], g.key_h];
            let mut st = style("rgba(255, 255, 255, 0.08)", 1.0, LINE, 9.0, FG, font("Libre Franklin", 18.0, "400"));
            let fs = if last && label != "space" {
                (vw * 1.05 / 100.0).clamp(14.0, 18.0)
            } else {
                (vw * 1.4 / 100.0).clamp(18.0, 22.0)
            };
            st.font.size = if g.compact && !last { 17.0 } else { fs };
            if last && (label == "SHIFT" || label == "CAPS") && p.shifted {
                // `if(_mapOskShift||_mapOskCapsLock) shiftKey.classList.add("on")` (:45) — and the
                // open always starts shifted (`openInteractiveMap`, `:108`).
                st.border_color = [(); 4].map(|_| ACCENT.to_string());
                st.background_color = "rgba(127, 214, 168, 0.16)".into();
            }
            let lh = 22.0;
            let key = format!("{row_key}>{}", seg("button", &["oskkey"], None, ki));
            b.push_box(r, &st, &key);
            run_c(b, rp, &st, &format!("{key}~t0"), [r[0] + 2.0, r[1], (r[2] - 4.0).max(1.0), g.key_h], lh, label);
            hits.push((MapHit::Key(ri, ki), r));
            kx += widths[ki] + g.gap;
        }
        ky += g.key_h + g.gap;
    }
    let hint_st = style("transparent", 0.0, LINE, 0.0, DIM, font("DM Mono", 12.0, "800"));
    let hk = format!("{kb_key}>{}~t0", seg("div", &["maposkhint"], None, 0));
    run_c(b, rp, &hint_st, &hk, [kb[0], ky, kb[2], 15.0], 15.0, OSK_HINT);

}

/// FX109: one centred line on a dimmed card in the middle of the stage — "Finding …" while the
/// geocode is out, "Couldn't find …" when it failed (instead of 1.5.26's world-origin ocean).
pub(super) fn notice(b: &mut Builder, rp: &mut Replay, stage: [f64; 4], text: &str, stage_key: &str) {
    let st = style("rgba(9, 9, 13, 0.82)", 1.0, "rgba(255, 255, 255, 0.16)", 12.0, FG, font("Libre Franklin", 20.0, "700"));
    let tw = super::map::measure(rp, &st, text).min((stage[2] - 64.0).max(1.0));
    let (w, h) = (tw + 48.0, 56.0);
    let r = [stage[0] + (stage[2] - w) / 2.0, stage[1] + (stage[3] - h) / 2.0, w, h];
    let key = format!("{stage_key}>{}", seg("div", &["mapnotice"], Some("mapnotice"), 0));
    b.push_box(r, &st, &key);
    paint_run_style(b, &st, &format!("{key}~t0"), [r[0] + 24.0, r[1] + (h - 24.0) / 2.0, tw.max(1.0), 24.0], 24.0, text, rp);
}
