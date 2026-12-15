// T3(C5d3c) BIT-IDENTITY GATE: `Replay::prefix_widths` — every string-prefix width of a piece
// from ONE shaping pass (src/render/prefix_widths.rs) — must return exactly what a
// `Replay::measure` per prefix returns, compared by `to_bits()` on the f32 width, for EVERY
// prefix of EVERY string. This is the correctness half of the cold-chip-layout speedup; the
// wrap tables consume these widths through `WrapCache::with_prefix_source`, and `quantized_width`
// arithmetic on bit-identical raws is bit-identical (the separate layout_cal_wrap_equiv gate
// proves the end-to-end chip results).
//
// Coverage: all 160 generated C5d2 corpus titles, plus the adversarial classes the corpus does
// not reach (leading/double/trailing spaces, hyphens in every position, a 200-char word,
// combining marks, ZWJ, regional indicators, soft hyphen, accented Latin, and a CJK
// character that falls back out of the primary face), at both gate title sizes (17/19 px),
// weight 700, on the sans preset stack AND the `--mono` stack, with ls 0 and 0.5.
// Fallbacks (prefix widths answered by a direct measure — the documented rare classes) are
// counted and printed, never allowed to fail the gate silently.
mod cal_wrap_generator;
use cal_wrap_generator as generator;

use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{Replay, load_faces};

/// Layout stress strings (no household text; same family as the C5d3b equivalence gate).
fn extra_titles() -> Vec<String> {
    [
        "", "a", " ", "   ", "  leading", "trailing   ", "  both  ", "a  b  c",
        "-", "-a", "a-", "-a-", "a--b", "well-known-x-9", "x-\u{00ad}y", "a\u{00ad}\u{00ad}b",
        "e\u{301}x\u{301} \u{00f1}o\u{0303} cafe\u{0301}", // combining acute/tilde + precomposed Latin
        "na\u{00ef}ve Z\u{00fc}rich caf\u{e9} \u{1ef9}", // accented Latin (precomposed + combining-style)
        "a\u{200D}b \u{1f1f5}\u{1f1f9} x-\u{00ad}y", // ZWJ + regional-indicator flag pair
        "\u{6f22}\u{5b57} caf\u{e9} \u{6f22}", // CJK through the fallback face, mixed and leading
        "\u{1f1f5}\u{1f1f9}", "\u{6f22}a", "a\u{6f22}",
        "affairs officially office", // ligature-bearing Latin (liga is on in T2 shaping)
    ]
    .iter()
    .map(|s| s.to_string())
    .chain(std::iter::once("u".repeat(200)))
    .chain(std::iter::once("09:00 AM \u{2014} \u{2191}".to_string()))
    .collect()
}

#[test]
fn prefix_widths_are_bit_identical_to_per_prefix_measure() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default");
    let mono = dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK;
    let mut rp = Replay::new(faces);
    let mut pieces = 0usize;
    let mut checked = 0usize;
    let mut fb_pieces = 0usize;
    let mut fallbacks = 0u64;

    let mut titles: Vec<String> = (0..160).map(generator::title).collect();
    titles.extend(extra_titles());
    for stack in [sans, mono] {
        for px in [17.0f32, 19.0] {
            for ls in [0.0f32, 0.5] {
                for text in &titles {
                    let (widths, fb) = rp.prefix_widths(text, stack, 700, px, ls);
                    let n = text.chars().count();
                    assert_eq!(widths.len(), n + 1, "{text:?}: width count");
                    assert_eq!(widths[0].to_bits(), 0.0f32.to_bits(), "{text:?}: w[0]");
                    pieces += 1;
                    if fb > 0 {
                        fb_pieces += 1;
                    }
                    fallbacks += fb as u64;
                    let mut bo = 0usize;
                    for (j, ch) in text.chars().enumerate() {
                        bo += ch.len_utf8();
                        let want = rp.measure(&text[..bo], stack, 700, px, ls).width;
                        assert_eq!(
                            widths[j + 1].to_bits(),
                            want.to_bits(),
                            "{text:?} @{px}px ls {ls} stack{} prefix {}: {:e} vs {:e}",
                            if stack == mono { " (mono)" } else { "" },
                            j + 1,
                            widths[j + 1],
                            want
                        );
                        checked += 1;
                    }
                }
            }
        }
    }
    println!(
        "C5d3c prefix widths: {pieces} pieces, {checked} prefix widths bit-identical to measure; \
         {fallbacks} answered by a direct measure (fallback classes) across {fb_pieces} pieces"
    );
    assert!(pieces >= 170 * 8 && checked >= 40000, "coverage shrank: {pieces} pieces / {checked} widths");
}

/// The whole-piece entry must agree with `measure` too (the raw memo in the wrap cache rides on
/// it), and the mono `.t` strings the calendar emits must be covered at their real settings.
#[test]
fn prefix_widths_last_entry_is_the_full_measure() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let (sans, _) = preset_stacks("default");
    let mut rp = Replay::new(faces);
    for (text, stack, px) in [
        ("09:00 AM", dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK, 16.0f32),
        ("7:30 PM", dashgo_kiosk::layout::calendar::cal_wrap::MONO_VAR_STACK, 14.0),
        ("Dentist appointment", sans, 19.0),
        ("\u{6f22}\u{5b57} \u{2192} ok", sans, 17.0),
    ] {
        let (w, _) = rp.prefix_widths(text, stack, 700, px, 0.0);
        let full = rp.measure(text, stack, 700, px, 0.0);
        assert_eq!(w[w.len() - 1].to_bits(), full.width.to_bits(), "{text:?} full width");
    }
}
