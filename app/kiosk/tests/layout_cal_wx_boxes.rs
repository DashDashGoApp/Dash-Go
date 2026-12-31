// C5b WebKit box gate: the calendar header (`#calhead`, its cells, `.dow-full`) and every day
// cell's number chrome (`.dnum`, `.dwrap`, `.d`, `.weeknum`, `.wx`, `.wx b`) from
// `cal_wx_geom` + the replayed plan (`cal_head::decorate_plan_with_wx`), against four sanitized
// WebKitGTK 2.52.6 captures of the synthetic `capture` scene (tools/capture/capture_cal_wx.sh):
//   webkit_cal_wx_{1920x1080,1024x600}.json           — DM Mono loaded (the dev device's state: the
//       same five font files, md5-checked against the device)
//   webkit_cal_wx_fallback_{1920x1080,1024x600}.json  — DM Mono 404'd, so `'DM Mono Fallback'`
//       = DejaVu Sans Mono at size-adjust 104% (the 1.5.26 state when the font download fails)
// Text metrics come from T2 `Replay::measure` (the same seam the painter uses). Every box must
// match EXACTLY, with one documented exception: a letter-spaced `.dow-full` label's WIDTH carries
// WebKit float-summation noise that depends on the letters (MONDAY 84.92999267578125 vs SUNDAY
// 84.93000030517578 at the same 6 x (13 + 1.155) px), up to ~5e-5 px — 300x below WebKit's
// 1/64 px LayoutUnit, so it moves no box edge. Those widths compare within 1e-4 px.
use dashgo_kiosk::layout::calendar::cal_geom::{row_height, tier_tokens};
use dashgo_kiosk::layout::calendar::cal_head::decorate_plan_with_wx;
use dashgo_kiosk::layout::calendar::cal_wx::Wx;
use dashgo_kiosk::layout::calendar::cal_wx_geom::{chrome_tier, day_chrome, head_boxes, DayChromeIn, FaceAt, R};
use dashgo_kiosk::layout::calendar::{build_calendar_plan, CalEvent, PlanConfig};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::{json, Value};
use std::collections::BTreeMap;

const MONO: &str = "'DM Mono','DM Mono Fallback','DejaVu Sans Mono','Noto Sans Mono',ui-monospace,Menlo,Consolas,monospace";
const CALS: [(&str, &str, &str, &str); 5] = [
    ("Cal A", "#7fd6a8", "", ""),
    ("Cal B", "#d18a8a", "holiday", ""),
    ("Cal C", "#9a8fb0", "birthday", ""),
    ("Cal D", "#8ab4d4", "", "chore-wheel"),
    ("Cal E", "#c9b458", "", "maintenance"),
];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

fn wall(z: &Zone, tok: &str) -> i64 {
    let p: Vec<&str> = tok.strip_prefix('W').unwrap().split('-').collect();
    let num = |i: usize| p.get(i).map(|s| s.parse::<i64>().unwrap()).unwrap_or(0);
    z.utc_from_local_pick(num(0), num(1), num(2), num(3), num(4), 0, p.last() == Some(&"x"))
}

fn events(z: &Zone, rows: &Value) -> Vec<CalEvent> {
    rows.as_array().unwrap().iter().map(|e| {
        let e = e.as_array().unwrap();
        let (name, color, tag, owner) = CALS[e[4].as_u64().unwrap() as usize];
        let ap = e[5].as_str().unwrap_or("");
        let owner_raw = if ap.is_empty() { owner.to_string() } else { ap.to_string() };
        CalEvent {
            start_ms: wall(z, e[0].as_str().unwrap()), end_ms: e[1].as_str().map(|t| wall(z, t)),
            all_day: e[2].as_bool().unwrap(), title: e[3].as_str().unwrap().to_string(),
            cal_tag: tag.to_string(), cal_color: color.to_string(), uid_len: 0,
            cal_name_len: name.chars().count(), owner_for_sig: owner_raw.clone(), owner_raw,
        }
    }).collect()
}

/// The decorated plan for the recorded `capture` case (same inputs the WebKit page rendered).
fn capture_plan(z: &Zone, fit: &str) -> Value {
    let fx = load("cal_wx.json");
    let a = fx["inputs"].as_array().unwrap().iter().find(|i| i["kind"] == "planwx" && i["a"]["n"] == "capture").unwrap()["a"].clone();
    let tt = tier_tokens(fit);
    let cfg = PlanConfig { clock24: true,
        weeks_above: a["wa"].as_i64().unwrap(), weeks_below: a["wb"].as_i64().unwrap(),
        first_day_of_week: a["fdow"].as_i64().unwrap(), show_iso: a["iso"].as_bool().unwrap(),
        span_top: tt.cell_head as i64, lane_step: tt.lane_step as i64,
    };
    let today = wall(z, a["today"].as_str().unwrap());
    let plan = build_calendar_plan(z, today, &cfg, &events(z, &a["rows"]));
    decorate_plan_with_wx(plan, z, today, &cfg, &Wx::from_json(&json!({ "daily": a["wxDaily"] })))
}

fn face(rp: &mut Replay, stack: &str, weight: u32, px: f64) -> FaceAt {
    let m = rp.measure("0", stack, weight, px as f32, 0.0);
    FaceAt { adv: m.width, ascent: m.ascent, descent: m.descent, line_gap: m.line_gap }
}

#[derive(Default)]
struct Tally {
    per: BTreeMap<String, (usize, usize, usize)>, // exact, <=1px, worse
    bad: Vec<String>,
}

impl Tally {
    fn check(&mut self, sel: &str, idx: usize, want: &Value, got: R) {
        let w: Vec<f64> = want.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let g = [got.x, got.y, got.w, got.h];
        let mut d = (0..4).map(|k| (w[k] - g[k]).abs()).fold(0.0, f64::max);
        if sel == ".dow-full" && (0..4).all(|k| k == 2 || w[k] == g[k]) && (w[2] - g[2]).abs() <= 1e-4 {
            d = 0.0; // float-summation noise on the label width only (see the header)
        }
        let e = self.per.entry(sel.to_string()).or_default();
        if d == 0.0 { e.0 += 1 } else if d <= 1.0 { e.1 += 1 } else { e.2 += 1 }
        if d != 0.0 && self.bad.len() < 12 {
            self.bad.push(format!("{sel}[{idx}] want {w:?} got {g:?}"));
        }
    }
}

fn gate(file: &str, fallback: bool) -> Tally {
    let cap = load(file);
    assert_eq!(cap["engine"], "WebKitGTK 2.52.6");
    let faces_loaded: Vec<&str> = cap["fontFaces"].as_array().map(|a| a.iter().map(|v| v.as_str().unwrap()).collect()).unwrap_or_default();
    if !fallback {
        assert!(faces_loaded.contains(&"dm mono/500:loaded"), "{file}: DM Mono must be loaded: {faces_loaded:?}");
    }
    let fit = cap["fit"].as_str().unwrap();
    let z = Zone::load_named("America/Chicago");
    let plan = capture_plan(&z, fit);
    let ct = chrome_tier(fit);
    let mut rp = Replay::new(load_faces(&std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS")));
    // The fallback face is DejaVu Sans Mono with size-adjust:104% = the same face at 1.04 x px.
    let (stack, k) = if fallback { ("'DejaVu Sans Mono'", 1.04) } else { (MONO, 1.0) };
    let dow = face(&mut rp, stack, 600, ct.dow_px * k);
    let day = face(&mut rp, stack, 700, ct.day_px * k);
    let wn = face(&mut rp, stack, 700, 12.5 * k);
    let wx = face(&mut rp, stack, 600, ct.wx_px.unwrap() * k);

    let items = cap["items"].as_array().unwrap();
    let of = |sel: &str| -> Vec<&Value> { items.iter().filter(|i| i["sel"] == sel).map(|i| &i["r"]).collect() };
    let mut t = Tally::default();
    let row_w = cap["scroll"]["clientW"].as_f64().unwrap();

    let labels: Vec<String> = plan["head"].as_array().unwrap().iter()
        .map(|c| c["kids"][0].as_str().unwrap().trim_start_matches("dow-full:").to_uppercase()).collect();
    let hb = head_boxes(row_w, &dow, ct.dow_px, &labels);
    t.check("#calhead", 0, of("#calhead")[0], hb.head);
    for (c, r) in of("#calhead > div").iter().enumerate() { t.check("#calhead > div", c, r, hb.cells[c]); }
    for (c, r) in of(".dow-full").iter().enumerate() { t.check(".dow-full", c, r, hb.labels[c]); }
    for (c, r) in of(".dow-abbr").iter().enumerate() { t.check(".dow-abbr", c, r, R { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }); }

    let rh = row_height(&tier_tokens(fit), 210.0);
    let scroll_top = cap["scroll"]["scrollTop"].as_f64().unwrap();
    assert_eq!(scroll_top, 2.0 * rh, "home scroll = current week at the top");
    let tracks = dashgo_kiosk::layout::calendar::cal_geom::fr_tracks(row_w, 7);
    let edges = dashgo_kiosk::layout::calendar::cal_geom::fr_edges(0.0, &tracks);
    let (dnum, dwrap, d, wkn, wxs, wxb) = (of(".dnum"), of(".dwrap"), of(".d"), of(".weeknum"), of(".wx"), of(".wx b"));
    let (mut ci, mut wi, mut xi) = (0usize, 0usize, 0usize);
    for (ri, row) in plan["rows"].as_array().unwrap().iter().enumerate() {
        let y = hb.head.h + ri as f64 * rh - scroll_top;
        for (col, cell) in row["cells"].as_array().unwrap().iter().enumerate() {
            let chip = &cell["dnum"]["chip"];
            let (hi, all);
            let chip_in = if chip.is_null() { None } else {
                let k = chip["kids"].as_array().unwrap();
                hi = k[0].as_str().unwrap().trim_start_matches(':').to_string();
                all = hi.clone() + k[1].as_str().unwrap().trim_start_matches(':');
                Some((hi.as_str(), all.as_str()))
            };
            let c = day_chrome(&DayChromeIn {
                cell: R { x: edges[col], y, w: tracks[col], h: rh - 1.0 },
                last_col: col == 6,
                today: cell["cls"].as_str().unwrap().split(' ').any(|s| s == "today"),
                d_text: cell["d"].as_str().unwrap(),
                weeknum_text: cell["wn"].as_str(),
                chip: chip_in,
            }, &day, &wn, &wx);
            t.check(".dnum", ci, dnum[ci], c.dnum);
            t.check(".dwrap", ci, dwrap[ci], c.dwrap);
            t.check(".d", ci, d[ci], c.d);
            if let Some(b) = c.weeknum { t.check(".weeknum", wi, wkn[wi], b); wi += 1; }
            if let (Some(a), Some(b)) = (c.wx, c.wx_b) { t.check(".wx", xi, wxs[xi], a); t.check(".wx b", xi, wxb[xi], b); xi += 1; }
            ci += 1;
        }
    }
    assert_eq!((ci, wi, xi), (dnum.len(), wkn.len(), wxs.len()), "{file}: every captured box was modelled");
    eprintln!("{file}: {:?}", t.per);
    for b in &t.bad { eprintln!("  {b}"); }
    t
}

fn all_exact(t: &Tally, file: &str) {
    let off: usize = t.per.values().map(|v| v.1 + v.2).sum();
    let n: usize = t.per.values().map(|v| v.0 + v.1 + v.2).sum();
    assert!(n > 250, "{file}: too few boxes ({n})");
    assert_eq!(off, 0, "{file}: {off}/{n} boxes differ: {:?}", t.bad);
}

#[test]
fn wx_boxes_1920x1080_dm_mono() { all_exact(&gate("webkit_cal_wx_1920x1080.json", false), "1920 dm"); }
#[test]
fn wx_boxes_1024x600_dm_mono() { all_exact(&gate("webkit_cal_wx_1024x600.json", false), "1024 dm"); }
#[test]
fn wx_boxes_1920x1080_font_fallback() { all_exact(&gate("webkit_cal_wx_fallback_1920x1080.json", true), "1920 fb"); }
#[test]
fn wx_boxes_1024x600_font_fallback() { all_exact(&gate("webkit_cal_wx_fallback_1024x600.json", true), "1024 fb"); }
