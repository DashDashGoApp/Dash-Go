// width_oracle — T3-C4a width seam: answers `Measure(text, stack, px)` width queries for the JS
// recorder (app/kiosk/tools/recorder/record_lite.mjs) so the recorded `complimentLiteFit` run and
// the Rust port in `layout/lite_fit/` consume the *same* width source (T2 Measure). The gate
// then proves the ALGORITHM is ported exactly; the width source itself is pinned separately by the
// fixture's `widthProbe` (recorded T2 widths replayed bit-exactly in tests/layout_lite_fit.rs).
//
// Protocol: stdin, one JSON request per line {"i":<seq>,"t":<text>,"s":<normalized stack>,"p":<px>};
// stdout, one JSON response per line {"i":<seq>,"w":"<8-hex-digit big-endian IEEE-754 f32 bits>"}.
// The width travels as f32 bits (not decimal) so the JS side multiplies exactly the T2 value.
// letter-spacing is intentionally absent: the fit algorithm adds it itself (messages-lite-fit.js:121),
// so the oracle returns the pure advance sum (measure with ls=0) on both sides.
//
// Fonts come from DASHGO_KIOSK_FONTS (same directory the gate tests use). Blank input lines are
// ignored. The process exits when stdin closes.
use std::collections::HashMap;
use std::io::{BufRead, Write};

use dashgo_kiosk::render::measure::TextMetrics;
use dashgo_kiosk::render::{Replay, load_faces};

/// Offline lane for the C4b capture harness (`tools/capture/wk_litefit.py`): `--pieces` mode
/// reads one JSON line {i,text,s,p,target,cw} per line and answers {i,p:[strings]} with every
/// string the port's line walk queries at px, so the WebKit harness can measure the identical
/// query set (a disagreement's deciding candidate can be engine-specific). Default mode is
/// unchanged (width answers). serde-derive is not a dependency: fields parse from Value.
fn pieces_mode(dir: String) {
    use dashgo_kiosk::layout::lite_fit::{self as lf, LiteMetrics, MeasureCtx};
    let mut rp = Replay::new(load_faces(&dir));
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut line = String::new();
    loop {
        line.clear();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let v: serde_json::Value = match serde_json::from_str(line.trim()) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let (Some(text), Some(stack), Some(px)) = (
            v.get("text").and_then(|x| x.as_str()),
            v.get("s").and_then(|x| x.as_str()),
            v.get("p").and_then(|x| x.as_f64()),
        ) else {
            continue;
        };
        let cw = v.get("cw").and_then(|x| x.as_f64()).unwrap_or(0.0);
        let i = v.get("i").and_then(|x| x.as_i64()).unwrap_or(-1);
        let m = LiteMetrics {
            tier: String::new(),
            outer_width: 0.0,
            outer_height: 0.0,
            content_width: cw,
            content_height: 0.0,
            el_pad_v: 0.0,
            el_pad_h: 0.0,
            family: stack.to_string(),
            weight: "800".into(),
            style: "normal".into(),
            letter_spacing: 0.0,
            fonts_ready: true,
            layout_lines: None,
        };
        // The harness needs the candidate STRINGS only (widths are measured on the WebKit
        // side), but the greedy walk's queries depend on the wrap width, so cw travels with
        // the request.
        let mut ctx = MeasureCtx::new(&mut rp);
        let pieces = lf::walk_candidates(&mut ctx, text, px, &m);
        let json = serde_json::json!({"i": i, "p": pieces}).to_string();
        writeln!(out, "{json}").unwrap();
        out.flush().unwrap();
    }
}

/// Query key: normalized stack + px bits + text (the ls=0 measurement identity).
fn main() {
    let dir = std::env::var("DASHGO_KIOSK_FONTS")
        .expect("width_oracle: DASHGO_KIOSK_FONTS must name the kiosk font directory");
    if std::env::args().any(|a| a == "--pieces") {
        pieces_mode(dir);
        return;
    }
    let mut rp = Replay::new(load_faces(&dir));
    let mut cache: HashMap<(String, u32, String), u32> = HashMap::new();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let mut line = String::new();
    loop {
        line.clear();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let v: serde_json::Value = match serde_json::from_str(line.trim()) {
            Ok(v) => v,
            Err(_) => continue, // ignore non-JSON keep-alive/blank lines
        };
        let Some(t) = v.get("t").and_then(|x| x.as_str()) else {
            continue;
        };
        let Some(s) = v.get("s").and_then(|x| x.as_str()) else {
            continue;
        };
        let Some(p) = v.get("p").and_then(|x| x.as_f64()) else {
            continue;
        };
        let px = p as f32;
        let key = (s.to_string(), px.to_bits(), t.to_string());
        let bits = *cache.entry(key).or_insert_with(|| {
            let m: &TextMetrics = &rp.measure(t, s, 800, px, 0.0);
            m.width.to_bits()
        });
        let i = v.get("i").and_then(|x| x.as_i64()).unwrap_or(-1);
        writeln!(out, "{{\"i\":{i},\"w\":\"{bits:08x}\"}}").unwrap();
        out.flush().unwrap();
    }
}
