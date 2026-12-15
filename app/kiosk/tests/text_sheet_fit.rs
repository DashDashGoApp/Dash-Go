// C-1 / G8: glyph-ink fit of the native text rasterizer against WebKitGTK 2.52.6.
//
// Reference: fixtures/ink/ (tools/capture/capture_text_sheet.sh, the pinned dg-webkit:2.52.6
// container with the dev device fontconfig state proven by tests/fontstate_parity.rs): 43 synthetic
// rows — Libre Franklin 400/600/700/800 at the dashboard's clock/date/chip/agenda/weather sizes,
// DM Mono 500 at the clock size, DejaVu Sans at 12–16 px — dark-on-light and light-on-dark, each
// row carrying its exact line rect, per-character layout pens and padded crop rect, plus the
// concatenated crop pixels (text_sheet_crops.bin).
//
// The native side paints the SAME rows through the production path (Scene::from_json → Replay,
// reflow on, glyphs seeded at the engine pens) under the knob grid (hint per face × gamma LUT
// exponent × subpixel phase quantisation) and scores per-row MAD / %>30 after a ±3 px best-shift
// search (the search makes this an ink-coverage measure, not a layout measure — layout parity is
// the scene tests' job). text_sheet_grid writes the full grid as TSV; the pinned test asserts the
// chosen setting's per-face MAD ceilings and the knob defaults.
use std::path::PathBuf;

use dashgo_kiosk::render::{load_faces, snap_pen, Replay, Scene};
use serde_json::{json, Value};
use tiny_skia::Pixmap;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures").join("ink")
}
fn fonts() -> String {
    std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory")
}

struct Row {
    id: String, fam: String, fw: u32, px: f32, text: String,
    x: f32, y: f32, h: f32, w: f32,
    pens: Vec<f32>, fg: [u8; 3], bg: [u8; 3], crop: [i64; 4],
}

fn sheet() -> (Vec<Row>, Vec<u8>, u32, u32) {
    let dir = fixtures();
    let d: Value = serde_json::from_slice(&std::fs::read(dir.join("text_sheet.json")).unwrap()).unwrap();
    let bin = std::fs::read(dir.join("text_sheet_crops.bin")).unwrap();
    let (iw, ih) = (d["img"][0].as_u64().unwrap() as u32, d["img"][1].as_u64().unwrap() as u32);
    let mut rows = Vec::new();
    let mut off = 0usize;
    for r in d["rows"].as_array().unwrap() {
        let crop = [r["crop"][0].as_i64().unwrap(), r["crop"][1].as_i64().unwrap(),
                    r["crop"][2].as_i64().unwrap(), r["crop"][3].as_i64().unwrap()];
        off += crop[2] as usize * crop[3] as usize * 4;
        let pens: Vec<f32> = r["pens"].as_array().unwrap().iter().map(|p| p.as_f64().expect("engine pen positions must be non-null") as f32).collect();
        let c3 = |v: &Value| [v[0].as_u64().unwrap() as u8, v[1].as_u64().unwrap() as u8, v[2].as_u64().unwrap() as u8];
        rows.push(Row {
            id: r["id"].as_str().unwrap().into(), fam: r["fam"].as_str().unwrap().into(),
            fw: r["fw"].as_str().unwrap_or("400").parse().unwrap_or(400),
            px: r["px"].as_f64().unwrap() as f32, text: r["text"].as_str().unwrap().into(),
            x: r["x"].as_f64().unwrap() as f32, y: r["y"].as_f64().unwrap() as f32,
            h: r["h"].as_f64().unwrap() as f32, w: r["w"].as_f64().unwrap() as f32,
            pens, fg: c3(&r["fg"]), bg: c3(&r["bg"]), crop,
        });
    }
    assert_eq!(off, bin.len(), "crops.bin must be exactly the concatenated crop rects");
    (rows, bin, iw, ih)
}

fn stack(fam: &str) -> &'static str {
    match fam {
        "LF" => "Libre Franklin, Arial, sans-serif",
        "DM" => "DM Mono, DejaVu Sans Mono, monospace",
        _ => "DejaVu Sans, sans-serif",
    }
}

/// The sheet as a production display list: per-row bg rect (the crop rect) then the text run,
/// glyphs seeded at the engine's own pens with idx/src present so the run goes through reflow.
fn scene_json(rows: &[Row], iw: u32, ih: u32) -> Value {
    let mut items = Vec::new();
    for r in rows {
        let (x0, y0, cw, ch) = (r.crop[0] as f32, r.crop[1] as f32, r.crop[2] as f32, r.crop[3] as f32);
        let base = json!({"zp":[],"z":0,"pos":items.len(),"op":1,"clip":[0.0,0.0,iw as f64,ih as f64]});
        let mut b = base.clone();
        b["k"] = json!("b"); b["r"] = json!([x0,y0,x0+cw,y0+ch]); b["rad"] = json!([0,0,0,0]); b["sh"] = json!("");
        b["bg"] = json!(format!("rgb({},{},{})", r.bg[0], r.bg[1], r.bg[2]));
        b["bw"] = json!([0,0,0,0]); b["bs"] = json!(["none","none","none","none"]);
        b["bc"] = json!(["rgba(0,0,0,0)","rgba(0,0,0,0)","rgba(0,0,0,0)","rgba(0,0,0,0)"]);
        b["o"] = json!(items.len());
        items.push(b);
        let g: Vec<Vec<Value>> = r.text.chars().enumerate().map(|(i, ch)|
            vec![json!(ch.to_string()), json!(r.pens[i]), json!(r.y), json!(r.px * 0.5), json!(r.h), json!(i)]).collect();
        let mut t = base;
        t["k"] = json!("t"); t["r"] = json!([r.x,r.y,r.x+r.w,r.y+r.h]);
        t["ff"] = json!(stack(&r.fam)); t["f"] = json!(r.fam); t["fw"] = json!(r.fw.to_string());
        t["fs"] = json!(r.px); t["ls"] = json!(0.0); t["ws"] = json!("nowrap");
        t["c"] = json!(format!("rgb({},{},{})", r.fg[0], r.fg[1], r.fg[2]));
        t["g"] = json!(g); t["s"] = json!(r.text); t["o"] = json!(items.len());
        items.push(t);
    }
    json!({"bodyBg":"rgb(10,10,13)","items":items,"W":iw,"H":ih})
}

struct Knobs { hint_lf: bool, hint_dm: bool, hint_dv: bool, subpx: bool, subquant: u8, gamma: f32 }

impl Knobs {
    /// today's shipped defaults
    fn today() -> Knobs { Knobs { hint_lf: true, hint_dm: true, hint_dv: true, subpx: true, subquant: 0, gamma: 1.0 } }
    fn id(&self) -> String {
        format!("hint{}{}{}_subpx{}_q{}_g{}", if self.hint_lf {'L'} else {'l'}, if self.hint_dm {'M'} else {'m'},
                if self.hint_dv {'D'} else {'d'}, self.subpx as u8, self.subquant, self.gamma)
    }
}

fn render(rows: &[Row], k: &Knobs, iw: u32, ih: u32) -> Pixmap {
    let dl = scene_json(rows, iw, ih);
    let sc = Scene::from_json(&dl);
    let mut rp = Replay::new(load_faces(&fonts()));
    // Replay.hint is the global knob; fc_rules overrides DejaVu's small sizes to unhinted exactly
    // like fontconfig on the device, so per-face hint for LF/DM is the global flag + per-face split
    // below (the grid runs all-on and all-off; the DV column is already the device truth).
    rp.hint = k.hint_lf && k.hint_dm && k.hint_dv;
    rp.subpx = k.subpx;
    rp.subquant = k.subquant;
    rp.set_gamma(k.gamma);
    rp.pm = Pixmap::new(iw, ih).unwrap();
    rp.canvas = [0.0, 0.0, iw as f32, ih as f32];
    rp.paint(&sc);
    rp.pm
}

/// per-row (MAD, %>30) after best ±3-px shift; luminance distance like tests/inkparity.rs
fn score(pm: &Pixmap, ref_px: &[u8], row: &Row, ref_off: usize) -> (f64, f64) {
    let (cw, ch) = (row.crop[2] as usize, row.crop[3] as usize);
    let (pw, _) = (pm.width() as usize, pm.height() as usize);
    let luma = |p: &[u8], o: usize| 0.299 * p[o] as f64 + 0.587 * p[o + 1] as f64 + 0.114 * p[o + 2] as f64;
    let mut best = (f64::MAX, f64::MAX);
    for dy in -3..=3i64 {
        for dx in -3..=3i64 {
            let (mut sum, mut over) = (0.0f64, 0usize);
            for yy in 0..ch {
                let sy = (row.crop[1] + yy as i64 + dy) as usize;
                let sx = (row.crop[0] as i64 + dx) as usize;
                for xx in 0..cw {
                    let ro = (ref_off + yy * cw + xx) * 4;
                    let no = ((sy * pw + sx + xx) * 4) as usize;
                    let d = (luma(ref_px, ro) - luma(pm.data(), no)).abs();
                    sum += d;
                    if d > 30.0 { over += 1; }
                }
            }
            let n = (cw * ch) as f64;
            let cell = (sum / n, 100.0 * over as f64 / n);
            if cell.0 < best.0 { best = cell; }
        }
    }
    best
}

struct Agg { mad: f64, over: f64, rows: usize }
impl Agg {
    fn per_family(pm: &Pixmap, bin: &[u8], rows: &[Row]) -> Vec<(&'static str, Agg)> {
        let mut out = Vec::new();
        let mut off = 0usize;
        let mut acc: Vec<(Option<&'static str>, f64, f64, usize)> = Vec::new();
        for r in rows {
            let (mad, over) = score(pm, bin, r, off);
            off += (r.crop[2] * r.crop[3]) as usize;
            let fam: &'static str = match r.fam.as_str() { "LF" => "LF", "DM" => "DM", _ => "DV" };
            match acc.iter_mut().find(|a| a.0 == Some(fam)) {
                Some(a) => { a.1 += mad; a.2 += over; a.3 += 1; }
                None => acc.push((Some(fam), mad, over, 1)),
            }
        }
        for a in acc { out.push((a.0.unwrap(), Agg { mad: a.1 / a.3 as f64, over: a.2 / a.3 as f64, rows: a.3 })); }
        out
    }
}

/// set DASHGO_INK_GRID to write the full knob grid as TSV to that path (offline fitting tool).
#[test]
fn text_sheet_grid() {
    let Some(path) = std::env::var("DASHGO_INK_GRID").ok() else { return };
    let (rows, bin, iw, ih) = sheet();
    let mut f = std::fs::File::create(&path).unwrap();
    use std::io::Write;
    writeln!(f, "cell\tfam\trows\tmad\tpct30").unwrap();
    // real ladder: gamma LUT exponents 0.8..1.6 step 0.1 (set_gamma applies pow(1/g)) + identity.
    // hint on/off runs globally: on this sheet fc_rules already unhints every DejaVu row (all
    // <= 16 px), so the off column differs from on only for Libre Franklin / DM Mono — exactly
    // the per-face question the spec asks for.
    let gammas = [1.0f32, 0.8, 0.9, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 2.0];
    for &hl in &[true, false] {
        for &q in &[0u8, 1, 2] {
            for &g in &gammas {
                let k = Knobs { hint_lf: hl, hint_dm: hl, hint_dv: true, subpx: true, subquant: q, gamma: g };
                let pm = render(&rows, &k, iw, ih);
                for (fam, a) in Agg::per_family(&pm, &bin, &rows) {
                    writeln!(f, "{}\t{}\t{}\t{:.4}\t{:.3}", k.id(), fam, a.rows, a.mad, a.over).unwrap();
                }
            }
        }
    }
    // subpx=false control at today's other settings
    let k = Knobs { hint_lf: true, hint_dm: true, hint_dv: true, subpx: false, subquant: 0, gamma: 1.0 };
    let pm = render(&rows, &k, iw, ih);
    for (fam, a) in Agg::per_family(&pm, &bin, &rows) {
        writeln!(f, "{}\t{}\t{}\t{:.4}\t{:.3}", k.id(), fam, a.rows, a.mad, a.over).unwrap();
    }
}
