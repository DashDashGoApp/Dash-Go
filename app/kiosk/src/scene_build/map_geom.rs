//! F21 — the interactive map's two fixed chrome STRIPS and the `.maptoolhint` wrap, split out of
//! `scene_build::map` so both files stay under the 400-line guard. The painter and the live route
//! read the SAME numbers: a pan's damage rect is `geom(vp).stage`.
/// The two fixed strips of the chrome (no font measurement): the bar is `padding*2 + the 52 px
/// field + its 1 px border`, the keyboard is `border + pad + 4 rows + 3 gaps + hint line + pad`, and
/// the stage takes the rest. The painter and the route share these numbers by construction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geom {
    pub bar_h: f64,
    pub stage: [f64; 4],
    pub keyboard: [f64; 4],
    pub compact: bool,
    pub key_h: f64,
    pub gap: f64,
    pub pad_x: f64,
    pub pad_y: f64,
    /// `#mapkeyboard`'s own padding (`12px 16px max(12px,…)`, `8px 10px` compact) — not the bar's.
    pub kb_pad_x: f64,
    pub kb_pad_y: f64,
    /// The `#maptools` column width: the `.maptoolhint`'s 340 px cap sets the desktop column,
    /// while the compact tier (hint `display:none`) falls back to the rows' 300 px max-content.
    pub tools_w: f64,
}

pub fn geom(vp: (f64, f64)) -> Geom {
    let (vw, vh) = vp;
    let compact = vh <= 700.0;
    let (pad_y, pad_x) = if compact { (8.0, 10.0) } else { (10.0, 12.0) };
    let bar_h = 2.0 * pad_y + 52.0 + 1.0;
    let key_h = if compact { 44.0 } else { (vh * 6.0 / 100.0).clamp(50.0, 64.0) };
    let gap = if compact { 6.0 } else { 8.0 };
    // FIVE `.oskrow`s: the four letter/symbol rows + the action row. Each carries the 8 px (6 px
    // compact) bottom margin, including the action row, whose own margin then collapses against the
    // 6 px `margin-top` of `.maposkhint`; that trailing block plus the 1 px top border measures a
    // constant 17 px at BOTH captured viewports (401 = 5*64 + 5*8 + 17 + 24 at 1080,
    // 283 = 5*44 + 5*6 + 17 + 16 at 600 — `map_1920x1080.json` / `map_1024x600.json`).
    let (kb_pad_x, kb_pad_y) = if compact { (10.0, 8.0) } else { (16.0, 12.0) };
    let kb_h = 5.0 * key_h + 5.0 * gap + 17.0 + 2.0 * kb_pad_y;
    Geom {
        bar_h,
        tools_w: if compact { 300.0 } else { 340.0 },
        stage: [0.0, bar_h, vw, (vh - bar_h - kb_h).max(0.0)],
        keyboard: [0.0, (vh - kb_h).max(0.0), vw, kb_h],
        compact,
        key_h,
        gap,
        pad_x,
        pad_y,
        kb_pad_x,
        kb_pad_y,
    }
}

/// FX109: [`geom`] with the keyboard DOCKED when `kb` is false — no `#mapkeyboard` strip, and the
/// stage runs to the bottom of the viewport.
pub fn geom_kb(vp: (f64, f64), kb: bool) -> Geom {
    let mut g = geom(vp);
    if !kb {
        g.stage[3] = (vp.1 - g.bar_h).max(0.0);
        g.keyboard = [0.0, vp.1, vp.0, 0.0];
    }
    g
}

/// Greedy word wrap at `max_w` (the `.maptoolhint`'s 11 px DM Mono prose; 1.5.26 lets the browser
/// break on spaces only, and the strings have no unbreakable token longer than the box).
pub fn wrap_lines(text: &str, max_w: f64, measure: &mut dyn FnMut(&str) -> f64) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ') {
        let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && measure(&cand) > max_w {
            out.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = cand;
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene_build::map::TOOLS_HINT;

    #[test]
    fn the_two_strips_leave_the_stage_everything_else() {
        for vp in [(1920.0, 1080.0), (1024.0, 600.0)] {
            let g = geom(vp);
            assert!((g.stage[3] + g.bar_h + g.keyboard[3] - vp.1).abs() < 1e-9, "{vp:?}");
            assert!(g.stage[3] > 1.0);
            assert_eq!(g.keyboard[1], g.stage[1] + g.stage[3]);
        }
        assert!(!geom((1920.0, 1080.0)).compact);
        assert!(geom((1024.0, 600.0)).compact, "@media (max-height:700px)");
        let d = geom_kb((1920.0, 1080.0), false);
        assert_eq!(d.stage, [0.0, 73.0, 1920.0, 1007.0], "a docked keyboard gives the stage its strip");
        assert_eq!(geom_kb((1920.0, 1080.0), true), geom((1920.0, 1080.0)));
    }

    #[test]
    fn the_wrap_splits_on_spaces_only() {
        let lines = wrap_lines("Choose a zoom level. Center is available after the local lookup resolves the searched location.", 200.0, &mut |s| s.len() as f64 * 6.6);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| !l.starts_with(' ') && !l.ends_with(' ')));
        assert_eq!(lines.join(" "), TOOLS_HINT);
    }
}
