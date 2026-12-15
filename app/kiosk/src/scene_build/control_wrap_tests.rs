//! FX16 — the DIFFERENTIAL pin for [`super::control_wrap`]: the O(words) additive wrap must produce
//! the same lines as the O(words^2) loop it replaced, for every text the Control captures contain
//! and for long synthetic lines.
//!
//! The old loop is reproduced VERBATIM below ([`old_wrap`]) — this file is the record of what the
//! optimisation had to preserve, so a future change to the pen or the tolerance has to answer to it.
use crate::render::{load_faces, Replay};
use crate::scene_build::control::Painter;
use crate::scene_build::control_wrap::wrap_uncached;

fn painter<'a>(rp: &'a mut Replay) -> Painter<'a> {
    let shell = std::sync::Arc::new(crate::scene_build::control_shell_tokens::shell_tokens(&crate::visual::palette::Palette::from_theme("basic"), "basic"));
    Painter {
        t: shell,
        b: crate::scene_build::Builder::new(1920.0, 1080.0),
        rp,
        keys: Vec::new(),
        hits: Vec::new(),
        cards: Vec::new(),
        runs: Vec::new(),
        dry: false,
        inert: false,
        clip: None,
        page_hits: Default::default(),
        wrap_memo: std::collections::HashMap::new(),
        scratch: None,
    }
}

/// The function FX16 replaced, kept as the oracle (same face, same avail, same greedy rule).
fn old_wrap(p: &mut Painter, text: &str, family: &str, weight: u32, px: f64, avail: f64) -> Vec<String> {
    let mut out = Vec::new();
    if avail <= 1.0 {
        out.push(text.to_string());
        return out;
    }
    let mut line = String::new();
    for word in text.split(' ') {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        let m = p.rp.measure(&candidate, family, weight, px as f32, 0.0);
        let w = m.caret.last().copied().unwrap_or(0.0) as f64;
        if w > avail && !line.is_empty() {
            out.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        out.push(line);
    }
    if out.is_empty() {
        out.push(String::new());
    }
    out
}

/// Every string the fixture carries under one of the display list's text-bearing keys.
#[cfg(dashgo_scenes)] // reads fixtures/visual/scenes (not published; see build.rs)
fn capture_strings() -> Vec<String> {
    let dir = format!("{}/fixtures/visual/scenes", env!("CARGO_MANIFEST_DIR"));
    let mut out: Vec<String> = Vec::new();
    let Ok(rd) = std::fs::read_dir(&dir) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.starts_with("control") || name.starts_with("ctrl")) || !name.ends_with(".json") {
            continue;
        }
        let Ok(bytes) = std::fs::read(e.path()) else { continue };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
        for it in v.get("items").and_then(|i| i.as_array()).cloned().unwrap_or_default() {
            for k in ["s", "text", "content"] {
                if let Some(s) = it.get(k).and_then(|s| s.as_str()) {
                    if !s.trim().is_empty() {
                        out.push(s.to_string());
                    }
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Long synthetic lines from a fixed LCG: unbreakable words, double spaces, punctuation and a few
/// non-Latin scripts (the wrap must treat them as plain space-separated words, exactly as the old
/// loop did).
fn synthetic_lines() -> Vec<String> {
    let words = [
        "a", "the", "calendar", "read-only", "two-way", "sync", "Dash-Go", "iCloud/CalDAV",
        "Authorization", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "x", "e", "…",
        "wi-fi", "2026-11-28", "Shown", "hidden", "Ünïcode", "日本語", "тест", "--", "·", "",
    ];
    let mut seed = 0x2f6b_1d3c_9e11_7a5du64;
    let mut next = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    let mut out = Vec::new();
    for n in 0..60 {
        let len = 3 + n % 40;
        let mut s = String::new();
        for i in 0..len {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(words[next() % words.len()]);
        }
        out.push(s);
    }
    out
}

fn faces() -> Vec<(&'static str, u32, f64)> {
    vec![
        ("Libre Franklin", 400, 13.0),
        ("Libre Franklin", 400, 14.0),
        ("Libre Franklin", 400, 15.0),
        ("Libre Franklin", 800, 15.0),
        ("Libre Franklin", 850, 16.0),
        ("DM Mono", 500, 16.0),
    ]
}

#[test]
#[cfg(dashgo_scenes)]
fn the_additive_wrap_breaks_every_line_exactly_where_the_old_loop_did() {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let mut texts = capture_strings();
    assert!(texts.len() > 20, "the control captures carry text ({})", texts.len());
    texts.extend(synthetic_lines());
    let mut p = painter(&mut rp);
    let mut checked = 0usize;
    for text in &texts {
        for (family, weight, px) in faces() {
            for step in 0..24 {
                let avail = 60.0 + step as f64 * 53.0;
                let got = wrap_uncached(&mut p, text, family, weight, px, avail);
                let want = old_wrap(&mut p, text, family, weight, px, avail);
                assert_eq!(got, want, "wrap mismatch: {family} {weight} {px}px avail={avail} text={text:?}");
                checked += 1;
            }
        }
    }
    assert!(checked > 5_000, "the differential ran {checked} cases");
}

/// The RIG CASE that froze the device: the Calendars page's own two top-action descriptions and the
/// longest private-row descriptions, at the exact widths the page hands them (a 2-track grid inside
/// the 1190 px rail). These are the strings the freeze's backtraces sat in.
#[test]
fn the_pages_own_action_descriptions_wrap_like_the_old_loop() {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let mut p = painter(&mut rp);
    let texts = [
        "Show or hide calendars quickly. This does not change read-only or two-way sync.",
        "Regenerate the manifest, remove stale registrations, and rebuild the event cache.",
        "Stop queued Dash-Go writes now, save an owner-only local snapshot, and keep this provider calendar visible. Future provider changes still appear here.",
        "Rebuild this exact calendar’s writeback registration and verify a targeted provider sync before edits are available.",
        "Each calendar keeps its own shown/hidden setting, source, health, and access mode.",
    ];
    // Every column width the page can produce: the 2-track top-actions grid at the rail (528.05) and
    // a half/quarter/full of the 1160 px row body, each minus the button's 26 px padding.
    for text in texts {
        for w in [227.6972, 236.9255, 250.0, 302.0, 480.0, 528.05, 553.0, 1102.0, 1128.68, 1132.0] {
            for (family, weight, px) in [("Libre Franklin", 400, 13.0), ("Libre Franklin", 400, 14.0)] {
                assert_eq!(
                    wrap_uncached(&mut p, text, family, weight, px, w * 0.973),
                    old_wrap(&mut p, text, family, weight, px, w * 0.973),
                    "{text:?} at {w}"
                );
            }
        }
    }
}

/// WHY the wrap still shapes every candidate: a naive additive pen (each word's own advance plus a
/// constant space advance) does NOT reproduce the run's widths, so it would move real breaks. The
/// witness is the Control page's `Display → Dashboard display.` sentence, whose wrapped second line
/// STARTS with the out-of-face arrow: a run that begins with a fallback glyph shapes the following
/// space as 9.88 px at 15 px instead of 3.22 px, so that line is 6.7 px wider than the pen thinks
/// and the pen hands it one word too many. This test is the oracle for the negative result.
#[test]
fn a_naive_additive_pen_would_move_real_breaks() {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let mut rp = Replay::new(load_faces(&dir));
    let mut p = painter(&mut rp);
    // The line as the wrap hands it over: the arrow is the RUN'S FIRST glyph.
    let text = "\u{2192} Dashboard display.";
    let (family, weight, px) = ("Libre Franklin", 400, 15.0);
    let space = {
        let a = p.rp.measure_cached("a a", family, weight, px as f32, 0.0).width as f64;
        let one = p.rp.measure_cached("a", family, weight, px as f32, 0.0).width as f64;
        a - 2.0 * one
    };
    let mut pen = 0.0;
    let mut line = String::new();
    let mut worst: f64 = 0.0;
    for word in text.split(' ') {
        let ww = p.rp.measure_cached(word, family, weight, px as f32, 0.0).width as f64;
        if line.is_empty() {
            line.push_str(word);
            pen = ww;
        } else {
            line.push(' ');
            line.push_str(word);
            pen += space + ww;
        }
        let exact = p.rp.measure_cached(&line, family, weight, px as f32, 0.0).width as f64;
        worst = worst.max((exact - pen).abs());
    }
    assert!(worst > 5.0, "the additive pen is expected to drift ~6.7 px on this line, got {worst}");
    // ...and the drift is enough to hand the wrap a line the reference splits.
    let avail = 153.0;
    let pen_wrap = {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut cur_w = 0.0f64;
        for word in text.split(' ') {
            let ww = p.rp.measure_cached(word, family, weight, px as f32, 0.0).width as f64;
            let cand = if cur.is_empty() { ww } else { cur_w + space + ww };
            if cand > avail && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
                cur.push_str(word);
                cur_w = ww;
            } else {
                if !cur.is_empty() {
                    cur.push(' ');
                }
                cur.push_str(word);
                cur_w = cand;
            }
        }
        out.push(cur);
        out
    };
    let exact_wrap = wrap_uncached(&mut p, text, family, weight, px, avail);
    assert_ne!(pen_wrap, exact_wrap, "the additive pen must NOT be indistinguishable from the exact wrap");
}
