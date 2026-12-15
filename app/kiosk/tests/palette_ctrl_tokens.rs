//! F25-1 gate — the native `--ctrl-*` derivation must equal what pinned WebKitGTK 2.52.6
//! computes for the 1.5.26 Control vocabulary.
//!
//! Vectors: `fixtures/themes/ctrl_mix_vectors.json`, captured by
//! `tools/capture/capture_ctrl_mix.sh` (page `tools/capture/ctrl_mix_page.html`): the vendored
//! v1.5.26 `tokens.css` + theme registry loaded in `dg-webkit:2.52.6`, each theme applied the way
//! `applyTheme` does it, every `--ctrl-*` token read back through a probe element
//! (`color: var(--ctrl-x)` -> `getComputedStyle(probe).color`, the only way to get a resolved
//! colour out of a `color-mix()` custom property).
//!
//! Comparison is the serialised computed value, channel-for-channel: 8-bit `rgb()/rgba()` for
//! the tokens that are plain variables, `color(srgb …)` (6 decimal places, trailing zeros
//! trimmed) for the `color-mix()` ones — see `visual::varcolor::Rgba::css`.
//!
//! Mutation this gate is built to catch: blend in linear-light instead of sRGB. That variant is
//! implemented in the test itself and asserted to *disagree* with the capture, so a production
//! change to a different interpolation space cannot pass silently.
use dashgo_kiosk::visual::{palette::Palette, themepaint, varcolor};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

fn kiosk(p: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(p)
}

fn vectors() -> Value {
    let p = "fixtures/themes/ctrl_mix_vectors.json";
    let text = std::fs::read_to_string(kiosk(p)).unwrap_or_else(|e| panic!("read {p}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("parse {p}: {e}"))
}

fn themes(doc: &Value) -> Vec<String> {
    doc["themes"].as_object().expect("themes object").keys().cloned().collect()
}

/// Every captured theme, every captured token: native == WebKit, byte for byte.
#[test]
fn ctrl_tokens_match_webkit_channel_for_channel() {
    let doc = vectors();
    let names = themes(&doc);
    assert!(names.len() >= 8, "need the 8-theme vector set, got {names:?}");
    assert!(names.iter().any(|t| t == "basic") && names.iter().any(|t| t == "paper"));

    let mut checked = 0usize;
    let mut failures: Vec<String> = Vec::new();
    for theme in &names {
        let palette = Palette::from_theme(theme);
        // the palette itself must be the captured one (theme table over the base :root)
        let captured = &doc["themes"][theme]["palette"];
        for (name, raw) in captured.as_object().expect("palette object") {
            let want = varcolor::parse(raw.as_str().expect("palette string")).expect("parse captured var");
            let got = palette.var(name).unwrap_or_else(|| panic!("{theme}: palette var {name} missing"));
            if got.quantised() != want.quantised() {
                failures.push(format!("{theme} {name}: palette {:?} != captured {:?}", got.quantised(), want.quantised()));
            }
        }
        let tokens = varcolor::ctrl_tokens(&palette);
        let rows = doc["themes"][theme]["ctrl"].as_object().expect("ctrl object");
        for (token, cells) in rows {
            let want = cells["color"].as_str().expect("captured colour");
            let got = tokens.get(token).unwrap_or_else(|| panic!("{theme}: token {token} not modelled"));
            checked += 1;
            if got.css() != want {
                failures.push(format!("{theme} {token}: native {:?} != webkit {:?}", got.css(), want));
            }
        }
        // no token may be missing from the model
        assert_eq!(tokens.all().len(), rows.len(), "{theme}: token count");
    }
    assert!(checked >= 200, "expected the full 8-theme x 25-token matrix, checked {checked}");
    assert!(failures.is_empty(), "{} of {checked} vectors differ:\n{}", failures.len(), failures.join("\n"));
}

/// The RAW palette map (`ThemedStyles::palette` / `effective_palette`, the specified v1.5.26
/// values) must produce exactly the generated-theme-table tokens.
#[test]
fn palette_from_raw_palette_equals_theme_table() {
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
    for theme in themes(&vectors()) {
        let raw = themepaint::effective_palette(&theme, &fx);
        let from_raw = varcolor::ctrl_tokens(&Palette::from_vars(&raw)).all();
        let from_table = varcolor::ctrl_tokens(&Palette::from_theme(&theme)).all();
        let a: Vec<String> = from_raw.iter().map(|(n, c)| format!("{n}={}", c.css())).collect();
        let b: Vec<String> = from_table.iter().map(|(n, c)| format!("{n}={}", c.css())).collect();
        assert_eq!(a, b, "{theme}: raw palette path diverged from the generated table");
    }
}

/// `StyleTable::vars` is the same palette after `themepaint::normalize`, i.e. 8-bit `rgba()`
/// strings. Channel values survive exactly (they are 8-bit in the source too); only a declared
/// alpha with sub-byte precision moves — `rgba(255,255,255,0.025)` normalises to `0.024` — so
/// the derived alpha can differ by at most one byte. Documented here so a later chunk picks the
/// raw map when it needs WebKit's exact float alpha.
#[test]
fn palette_from_normalised_vars_is_within_one_byte() {
    let fx = themepaint::ThemeFixtures::load(&kiosk("fixtures/themes/basic_palette.json")).expect("palette fixtures");
    for theme in themes(&vectors()) {
        let raw = themepaint::effective_palette(&theme, &fx);
        let vars: BTreeMap<String, String> = raw.iter().map(|(k, v)| (k.clone(), themepaint::normalize(v))).collect();
        let norm = varcolor::ctrl_tokens(&Palette::from_vars(&vars)).all();
        let exact = varcolor::ctrl_tokens(&Palette::from_theme(&theme)).all();
        for ((name, a), (_, b)) in norm.iter().zip(exact.iter()) {
            let (qa, qb) = (a.a * 255.0, b.a * 255.0);
            assert!((qa - qb).abs() <= 1.01, "{theme} {name}: alpha moved by more than one byte ({qa} vs {qb})");
            // The channel difference is the alpha rounding divided back out, so compare what a
            // painter actually lays down: the premultiplied channel. One byte is the bound.
            for (ca, cb) in [(a.r, b.r), (a.g, b.g), (a.b, b.b)] {
                let delta = (ca * a.a - cb * b.a).abs() * 255.0;
                assert!(delta <= 1.01, "{theme} {name}: premultiplied channel moved {delta} bytes");
            }
        }
    }
}

/// An unknown slug is `basic` (the `:root` fallback `applyTheme` gives) and emits the captured
/// `basic` vectors.
#[test]
fn unknown_theme_paints_basic() {
    let doc = vectors();
    let basic = varcolor::ctrl_tokens(&Palette::from_theme("no-such-theme")).all();
    let rows = doc["themes"]["basic"]["ctrl"].as_object().expect("basic ctrl");
    for (token, cell) in rows {
        let got = basic.iter().find(|(n, _)| n == token).expect("token").1.css();
        assert_eq!(&got, cell["color"].as_str().expect("colour"), "basic {token}");
    }
}

/// Linear-light sRGB helpers, used only to prove the gate discriminates.
mod linear {
    fn to_linear(c: f32) -> f64 {
        let c = c as f64;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }
    fn from_linear(c: f64) -> f32 {
        let v = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        v as f32
    }
    /// `color-mix(in linear-srgb, a pct%, b)` with the same premultiplied-alpha structure, so the
    /// only difference from `varcolor::mix` is the interpolation space.
    pub fn mix(a: super::varcolor::Rgba, pct: f64, b: super::varcolor::Rgba) -> super::varcolor::Rgba {
        let m1 = pct / 100.0;
        let m2 = 1.0 - m1;
        let alpha = ((a.a as f64) * m1 + (b.a as f64) * m2) as f32;
        let ch = |x: f32, y: f32| -> f32 {
            let premul = (to_linear(x) * a.a as f64 * m1) + (to_linear(y) * b.a as f64 * m2);
            let v = premul as f32 / alpha;
            from_linear(v as f64)
        };
        super::varcolor::Rgba::srgb(ch(a.r, b.r), ch(a.g, b.g), ch(a.b, b.b), alpha)
    }
}

/// The mutation the chunk's gate demands: a linear-light blend must NOT reproduce the capture.
#[test]
fn linear_light_blend_does_not_reproduce_webkit() {
    let doc = vectors();
    let palette = Palette::from_theme("lunar");
    let rows = doc["themes"]["lunar"]["ctrl"].as_object().expect("lunar ctrl");
    let mut differed = 0usize;
    let mut compared = 0usize;
    for (token, cell) in rows {
        let Some(spec) = mix_spec(token) else { continue };
        let native = linear::mix(spec.0(&palette), spec.1, spec.2(&palette)).css();
        compared += 1;
        if native != cell["color"].as_str().expect("colour") {
            differed += 1;
        }
    }
    assert!(compared >= 15, "expected the mixed tokens, compared {compared}");
    assert!(differed >= compared - 1, "linear-light matched {} of {compared} WebKit vectors — the gate is blind", compared - differed);
}

/// `tokens.css:22-46` mix operands: (colour A, A's percentage, colour B).
fn mix_spec(token: &str) -> Option<(fn(&Palette) -> varcolor::Rgba, f64, fn(&Palette) -> varcolor::Rgba)> {
    let a: fn(&Palette) -> varcolor::Rgba = |p| p.accent();
    let bgv: fn(&Palette) -> varcolor::Rgba = |p| p.bg();
    let l: fn(&Palette) -> varcolor::Rgba = |p| p.line();
    let p: fn(&Palette) -> varcolor::Rgba = |p| p.panel();
    let s: fn(&Palette) -> varcolor::Rgba = |p| p.sun();
    let t: fn(&Palette) -> varcolor::Rgba = |p| p.today();
    let spec = match token {
        "--ctrl-fill-quiet" => (p, 88.0, bgv),
        "--ctrl-accent-bg" => (a, 18.0, p),
        "--ctrl-accent-bg-strong" => (a, 30.0, p),
        "--ctrl-accent-border" => (a, 68.0, l),
        "--ctrl-danger-bg" => (s, 12.0, p),
        "--ctrl-danger-border" => (s, 48.0, l),
        "--ctrl-danger-armed-bg" => (s, 34.0, bgv),
        "--ctrl-safe-repair-bg" => (t, 10.0, p),
        "--ctrl-safe-repair-border" => (t, 48.0, l),
        "--ctrl-safe-repair-armed-bg" => (t, 24.0, bgv),
        "--ctrl-safe-repair-armed-border" => (t, 72.0, l),
        "--ctrl-warn-bg" => (t, 16.0, p),
        "--ctrl-warn-border" => (t, 48.0, l),
        "--ctrl-state-ok-border" => (a, 42.0, l),
        "--ctrl-state-ok-bg" => (a, 10.0, p),
        "--ctrl-state-warn-border" => (t, 48.0, l),
        "--ctrl-state-warn-bg" => (t, 11.0, p),
        "--ctrl-state-bad-border" => (s, 48.0, l),
        "--ctrl-state-bad-bg" => (s, 11.0, p),
        _ => return None,
    };
    Some(spec)
}
