// T3(C5d2) width-seam cross-check: the `quantized_width` model (WebKit per-glyph HINTED advances
// = round(raw T2 prefix-diffs) at kiosk px sizes) vs the REAL WebKitGTK 2.52.6 layout widths,
// captured per-character (Range over prefixes, fractional, in the real `.ev .etitle` chip context
// at 19px/700 — the pen positions themselves are whole CSS px at every prefix unless a pair kern
// lands; numbers recorded 2026-11-21 in dg-webkit:2.52.6, synthetic fragments only).
// This seam is what the line-breaker gate rides on: the raw T2 f32 string sum drifts up to ~2.7px
// off (e.g. "E9 (open) Item romeo": T2 196.10, WebKit 193.35) and mis-decides break lines; the
// quantized model lands within the WebKit GPOS-kern residual (the T2 seam does not shape the
// pair kerns WebKit applies: `It|em`/`ro|meo` −0.32, `ha` −0.70, `l|i` −0.59).
use dashgo_kiosk::layout::calendar::cal_wrap::quantized_width;
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{load_faces, Replay};

// (fragment, WebKit laid-out width in the real .etitle context @19px/700, kern-free?)
const FRAGS: [(&str, f64, bool); 10] = [
    ("F2031 3.14159", 141.0, true), // all 13 pen positions captured integer: 12,24,37..141
    ("electroencepha", 140.296997, false), // |ha kern −0.703125
    ("list; summit (open) 42", 194.677002, false), // 4|2 digit kern −0.323
    ("E9 (open) Item romeo", 193.354004, false), // Item/romeo −0.323s
    ("12-ounce", 82.942993, false), // ou/ce kerns
    ("antidisestablishmenta", 202.031006, false), // nt −0.9375-ish
    ("Supercalifragili", 139.410995, false), // l|i −0.589
    ("electroencephalography", 220.707993, false), // ph/hy
    ("Item", 41.677002, false), // te/em −0.323
    ("romeo", 57.677002, false), // ro/om/oe
];

#[test]
fn quantized_width_matches_webkit_layout_widths() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let mut rp = Replay::new(load_faces(&fonts));
    let (sans, _) = preset_stacks("default");
    let mut worst_model = 0.0f64;
    let mut worst_raw = 0.0f64;
    for (f, wk, kern_free) in FRAGS {
        let model = quantized_width(f, sans, 700, 19.0, 0.0, &mut |t: &str, s: &str, w: u32, p: f32, l: f32| -> f64 {
            rp.measure(t, s, w, p, l).width as f64
        });
        let raw = rp.measure(f, sans, 700, 19.0, 0.0).width as f64;
        let dm = (model - wk).abs();
        let dr = (raw - wk).abs();
        println!("frag {f:?}: webkit {wk:.3} | model {model:.3} d {:+.3} | rawT2 {raw:.3} d {:+.3}", model - wk, raw - wk);
        worst_model = worst_model.max(dm);
        worst_raw = worst_raw.max(dr);
        if kern_free {
            assert!(dm <= 0.01, "{f:?}: kern-free fragment must match the quantized model exactly (d {dm})");
        }
    }
    println!("worst |model-webkit| = {worst_model:.3}px | worst |rawT2-webkit| = {worst_raw:.3}px");
    // Seam codified: the model stays within the WebKit pair-kern residual band (< 1px) on every
    // gate fragment, where the raw T2 sum can drift to ~2.7px.
    assert!(worst_model < 1.0, "quantized-width-vs-WebKit band grew past 1px (worst {worst_model:.3})");
    assert!(worst_model <= worst_raw, "the quantized model must not be worse than the raw T2 sum");
}
