//! FX43 (P14) — the `overflow-wrap:break-word` prefix cut is a BINARY SEARCH now, and it must pick
//! the same cut the linear walk did.
//!
//! `sidebar_wx::wrap_count_bw` fills a line with the longest prefix of an unbreakable word that
//! fits, then re-queues the remainder as the next word (`.wxday .desc`, `overflow-wrap:break-word`).
//! It used to grow that prefix ONE character at a time, shaping `chars[..cut+1]` at every step — an
//! `O(len)` shape count for one long word, which is the worst case a URL or a smashed-together
//! alert description hits. The width is monotone in the prefix length, so the cut is a binary
//! search: the same `cut`, `O(log len)` shapes.
//!
//! Two arms, because monotonicity is the assumption that has to hold:
//! * SYNTHETIC — adversarial words (repeated wide/narrow glyphs, digit runs, mixed case) against a
//!   per-character width table, over a sweep of budgets that lands mid-word at every offset;
//! * REAL — the shipped kiosk faces through `Replay::measure`, for the words the weather panel and
//!   the sidebar actually carry, so a face whose kerning pulls a longer prefix back under the
//!   budget would be caught here rather than on the glass. (SKIPs without `DASHGO_KIOSK_FONTS`.)
use dashgo_kiosk::layout::calendar::cal_wrap::Measure;
use dashgo_kiosk::layout::sidebar_wx::longest_fitting_prefix;
use dashgo_kiosk::render::{load_faces, Replay};

/// The function FX43 replaced, kept as the oracle: one shape per character, stop at the first
/// prefix that does not fit (never fewer than one character).
fn linear_cut(chars: &[char], width: f64, w_of: &mut dyn FnMut(&str, Measure) -> f64, m: Measure) -> usize {
    let mut cut = 1usize;
    while cut < chars.len() {
        let np: String = chars[..cut + 1].iter().collect();
        if w_of(&np, m) <= width {
            cut += 1;
        } else {
            break;
        }
    }
    cut
}

/// `Measure` is the seam itself (`&mut dyn FnMut`), so the arms that carry their own width closure
/// still need one to hand over — it is never called.
fn no_measure() -> impl FnMut(&str, &str, u32, f32, f32) -> f64 {
    |_, _, _, _, _| 0.0
}

/// A deterministic per-character pen (no fonts needed): wide caps, narrow lowercase, digits between.
fn synthetic(t: &str, _st: &str, _w: u32, _px: f32, _ls: f32) -> f64 {
    t.chars()
        .map(|c| match c {
            'W' | 'M' | '@' => 18.0,
            'i' | 'l' | 'j' | '\'' => 4.0,
            ' ' => 5.0,
            c if c.is_ascii_digit() => 10.0,
            c if c.is_ascii_uppercase() => 14.0,
            _ => 9.0,
        })
        .sum()
}

#[test]
fn the_binary_search_picks_the_linear_walk_s_cut() {
    let words = [
        "Thunderstorm", "Showers", "Overcast", "Partly", "cloudy", "iiiiiiiiiiii", "WWWWWWWWWW",
        "WWiiWWiiWWii", "0123456789", "https://example.invalid/a/very/long/path?q=1&r=2",
        "MixedCaseWordWithManyCapitals", "a", "ab", "M", "W", "e.g.", "100%", "NNW",
    ];
    for wd in words {
        let chars: Vec<char> = wd.chars().collect();
        let whole = synthetic(wd, "", 400, 18.0, 0.0);
        // Every budget from "barely one character" to "just short of the whole word", so the cut
        // lands at a different offset each time — and a few below/above the extremes.
        let mut budget = 1.0;
        while budget < whole + 20.0 {
            let mut d = no_measure();
            let want = linear_cut(&chars, budget, &mut |s, _m| synthetic(s, "", 400, 18.0, 0.0), &mut d);
            let mut d = no_measure();
            let got = longest_fitting_prefix(&chars, budget, &mut |s, _m| synthetic(s, "", 400, 18.0, 0.0), &mut d);
            assert_eq!(got, want, "{wd:?} at {budget} px");
            budget += 1.0;
        }
    }
}

/// The change is a PROBE COUNT, so it is device-true: one long unbreakable word costs one shape per
/// character on the base and one per bisection step here — the same cut.
#[test]
fn the_binary_search_shapes_once_per_step_not_once_per_character() {
    let url = "https://example.invalid/calendar/feed/0123456789abcdef/full.ics?token=deadbeef";
    let chars: Vec<char> = url.chars().collect();
    let budget = 200.5; // `.wxday .desc`'s third column at 1920x1080
    let mut probes = 0usize;
    let mut d = no_measure();
    let cut = longest_fitting_prefix(&chars, budget, &mut |s, _m| {
        probes += 1;
        synthetic(s, "", 400, 18.0, 0.0)
    }, &mut d);
    assert!(cut > 1 && cut < chars.len(), "the word must be split, got {cut}");
    // log2(76) = 6.25 -> 7 bisections at most; the linear walk needs `cut` shapes.
    assert!(probes <= 7, "binary search shaped {probes} candidates");
    assert!(cut >= 18, "a cut this short would not exercise the difference ({cut})");
}

#[test]
fn the_binary_search_picks_the_linear_walk_s_cut_on_the_shipped_faces() {
    let Some(dir) = std::env::var("DASHGO_KIOSK_FONTS").ok() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    // `.wxday .desc` measures with the readable stack at 18 px / 400; `.wxday .dd` with the display
    // stack at 600. Both are proportional, so a negative kerning pair (AV, To, Yo, LT) is exactly
    // the case that could break monotonicity.
    let sans = "\"Libre Franklin\", \"Libre Franklin Fallback\", system-ui, \"DejaVu Sans\", sans-serif";
    let stacks = [sans, sans];
    let words = [
        "Thunderstorm", "Overcast", "Showers", "cloudy", "drizzle", "AVATAR", "To", "Yo", "LT",
        "WAVE", "AV", "VA", "FAQ", "Interstate", "office", "affairs", "fluff", "WAIVE", "Type",
    ];
    for (st, stack) in stacks.iter().enumerate() {
        for (wi, wd) in words.iter().enumerate() {
            let (weight, px) = if st == 0 { (400u32, 18.0f32) } else { (600, 21.0) };
            let chars: Vec<char> = wd.chars().collect();
            let whole = rp.measure(wd, stack, weight, px, 0.0).width as f64;
            let mut budget = 1.0 + (wi as f64 % 3.0);
            while budget < whole + 4.0 {
                // The oracle and the live cut each need `&mut rp`, so they run one after the other.
                let want = {
                    let mut w = |s: &str, _m: Measure| rp.measure(s, stack, weight, px, 0.0).width as f64;
                    let mut d = no_measure();
                    linear_cut(&chars, budget, &mut w, &mut d)
                };
                let got = {
                    let mut w = |s: &str, _m: Measure| rp.measure(s, stack, weight, px, 0.0).width as f64;
                    let mut d = no_measure();
                    longest_fitting_prefix(&chars, budget, &mut w, &mut d)
                };
                assert_eq!(got, want, "{wd:?} at {budget} px on {stack}");
                budget += 1.5;
            }
        }
    }
}
