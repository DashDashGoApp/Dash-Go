//! G7 — the ported inline clock layout (`layout::clock_inline`) against REAL WebKit captures:
//! every piece of the `#ctime` line within 1 px in all 6 cases (12 h + seconds, 24 h + seconds,
//! seconds off) at 1920x1080 lite and 1024x600 balanced. The fixtures were captured by
//! `tools/capture/capture_clock_geom.sh` (WebKitGTK 2.52.6, synthetic pinned time, geometry
//! only) and hold the `getBoundingClientRect`s of `span.hm` / `sup.ss` / `span.ap` relative to
//! the `#ctime` line box, plus the computed font sizes that drive the model.
use dashgo_kiosk::layout::clock_inline::clock_pieces;
use serde_json::Value;

fn fixture(name: &str) -> Value {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/layout");
    let p = format!("{dir}/webkit_clock_geom_{name}.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("webkit clock fixture")).expect("fixture json")
}

fn px(v: &Value, key: &str) -> f32 {
    v[key].as_str().expect("css px value").trim_end_matches("px").parse().expect("css px number")
}

#[test]
fn webkit_clock_inline_layout_matches_all_six_cases() {
    let mut checked = 0usize;
    for file in ["1920x1080_lite", "1024x600_balanced"] {
        let doc = fixture(file);
        for ph in doc["phases"].as_array().expect("phases") {
            let case = ph["phase"].as_str().unwrap_or("?");
            let st = &ph["styles"];
            let fs = px(&st["#ctime"], "font-size");
            let fs2 = px(&st[".ss"], "font-size");
            // The cap only binds where WebKit's own computed .ss size proves it (1920 lite:
            // 28 < 0.36*79.07). Derive it from the capture instead of hard-coding the viewport.
            let cap = if fs2 < 0.36 * fs - 0.01 { fs2 } else { 0.36 * fs };
            let pc = &ph["pieces"];
            let len = |k: &str| pc[k]["text"].as_str().unwrap_or("").chars().count();
            let got = clock_pieces(fs, cap, len("hm"), len("ss"), len("ap"));
            for (name, mine) in [("hm", got.hm), ("ss", got.ss), ("ap", got.ap)] {
                let wk = &pc[name]["relCtime"];
                for (i, g) in mine.iter().enumerate() {
                    let w = wk[["x", "y", "w", "h"][i]].as_f64().expect("webkit coord") as f32;
                    assert!((g - w).abs() <= 1.0, "{file} {case} {name} coord{i}: model {g} vs webkit {w}");
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 6 * 3 * 4, "six cases x three pieces x four coords");
}
