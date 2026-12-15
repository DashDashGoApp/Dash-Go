// fc_rules — the native mirror of fontconfig's device drop-ins that WebKitGTK on the dev device
// applies before a glyph ever reaches cairo (chunk C-2).
//
// Device truth: /etc/fonts/conf.d/20-unhint-small-dejavu-{sans,serif,sans-mono,lgc-sans,
// lgc-serif,lgc-sans-mono}.conf, all six the same rule for one family:
//   <match target="font">
//     <test name="family"><string>DejaVu X</string></test>
//     <test name="pixelsize" compare="less"><double>7.5</double></test>
//     <edit name="hinting" mode="assign"><bool>false</bool></edit>
//   </match>
// i.e. DejaVu rasterizes UNHINTED below 7.5 PIXELS. The threshold is pixelsize, not size in
// points, and the comparison is strict `less` — both proven on the device by fc-match and
// recorded verbatim in fixtures/fontstate/dev_device.txt (regenerate with
// tools/capture/capture_fontstate.sh; tests/fontstate_parity.rs asserts this module against
// every recorded row):
//   'DejaVu Sans:pixelsize=7.6' -> size 7.296 pt, still hinting: True   (not a point rule)
//   'DejaVu Sans:pixelsize=7.5' -> hinting: True                        (strict less)
//   'DejaVu Sans:pixelsize=7.4' -> size 7.104 pt, hinting: False(w)     (the "(w)" edit fired)
// Our raster path receives device px directly, so `px` below IS the conf's pixelsize.

/// Families the six device drop-ins name (case-insensitive family match, as fontconfig does).
pub const UNHINT_DEJAVU_FAMILIES: [&str; 6] = [
    "DejaVu Sans", "DejaVu Serif", "DejaVu Sans Mono",
    "DejaVu LGC Sans", "DejaVu LGC Serif", "DejaVu LGC Sans Mono",
];
/// The conf's pixelsize threshold, in device px; exclusive (`compare="less"`).
pub const UNHINT_SMALL_PX: f32 = 7.5;

/// The `hinting` fontconfig reports for this face/size AFTER the device drop-ins — i.e. the
/// hint flag WebKitGTK's raster path sees. Same as `base` (the 10-hinting-slight state, see
/// fixtures/fontstate/) except DejaVu below the threshold, which gets hinting switched off.
pub fn fontconfig_hinting(base: bool, family: &str, px: f32) -> bool {
    base && !(px < UNHINT_SMALL_PX
        && UNHINT_DEJAVU_FAMILIES.iter().any(|f| family.eq_ignore_ascii_case(f)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{fontreg, Face, GlyphImg, Replay};
    use swash::scale::{Render, ScaleContext, Source};
    use swash::zeno::{Format, Vector};
    use swash::FontRef;

    fn fonts_dir() -> String {
        std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory")
    }
    fn faces() -> Vec<Face> { fontreg::load_faces_in(&fonts_dir(), &[]) }
    fn find(faces: &[Face], name: &str) -> usize {
        faces.iter().position(|f| f.name.eq_ignore_ascii_case(name)).unwrap_or_else(|| panic!("no face {name} in fonts dir: {:?}", faces.iter().map(|f| format!("{}:{}", f.name, f.weight)).collect::<Vec<_>>()))
    }
    /// the glyph() rasterization path verbatim (sub=0, not bold) with an EXPLICIT hint flag —
    /// the swash ground truth the rule must match
    fn raster(font: FontRef, px: f32, gid: u16, hint: bool) -> GlyphImg {
        let mut sc = ScaleContext::new();
        let mut sh = sc.builder(font).size(px).hint(hint).build();
        let mut r = Render::new(&[Source::Outline]);
        r.format(Format::Alpha).offset(Vector::new(0.0, 0.0));
        match r.render(&mut sh, gid) {
            Some(img) => (img.placement.left, img.placement.top, img.placement.width as i32, img.placement.height as i32, img.data),
            None => (0, 0, 0, 0, Vec::new()),
        }
    }
    /// raster a char through Replay.glyph() and return the cached coverage
    fn painted(r: &mut Replay, fi: usize, px: f32, ch: char) -> GlyphImg {
        let gid = r.faces[fi].font.charmap().map(ch);
        let key = r.glyph(fi, px, gid, 0, false);
        r.gc.map[&key].v.clone()
    }

    #[test]
    fn dejavu_below_threshold_rasterizes_unhinted() {
        let fs = faces();
        let dv = find(&fs, "DejaVu Sans");
        let mut r = Replay::new(fs);
        r.hint = true; // the kiosk default = fontconfig hintslight on the device
        for ch in ['A', 'g', '3'] {
            let gid = r.faces[dv].font.charmap().map(ch);
            let g = painted(&mut r, dv, 6.0, ch);
            let unh = raster(r.faces[dv].font, 6.0, gid, false);
            let hnt = raster(r.faces[dv].font, 6.0, gid, true);
            assert_eq!(g, unh, "DejaVu '{ch}' at 6px must equal the UNHINTED swash raster (conf fired)");
            assert_ne!(hnt, unh, "inconclusive: hinting changes nothing for '{ch}' at 6px");
        }
        // at/over the threshold the conf does not fire: still hinted (fc-match: 7.5 hinted)
        for px in [7.5f32, 8.0, 12.0] {
            let gid = r.faces[dv].font.charmap().map('g');
            assert_eq!(painted(&mut r, dv, px, 'g'), raster(r.faces[dv].font, px, gid, true), "{px}px must stay hinted (strict less)");
        }
        // just below the threshold: unhinted (fc-match: 7.4 -> hinting False(w))
        let gid = r.faces[dv].font.charmap().map('g');
        assert_eq!(painted(&mut r, dv, 7.4, 'g'), raster(r.faces[dv].font, 7.4, gid, false));
    }

    #[test]
    fn other_families_unaffected() {
        let fs = faces();
        let lf = find(&fs, "Libre Franklin");
        let dm = find(&fs, "DM Mono");
        let mut r = Replay::new(fs);
        r.hint = true;
        for fi in [lf, dm] {
            let name = r.faces[fi].name;
            for px in [6.0f32, 7.0, 7.4] {
                let gid = r.faces[fi].font.charmap().map('A');
                assert_eq!(painted(&mut r, fi, px, 'A'), raster(r.faces[fi].font, px, gid, true),
                    "{name} at {px}px must stay hinted (family is not DejaVu)");
            }
        }
        // the rule only ever switches hinting OFF: base=false stays false everywhere
        assert!(!fontconfig_hinting(false, "DejaVu Sans", 6.0));
        assert!(fontconfig_hinting(true, "Noto Sans", 6.0));
    }
}
