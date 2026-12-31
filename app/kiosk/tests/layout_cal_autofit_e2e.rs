// C5d3a end-to-end autofit gate: EVERY calendar chip's clamped offsetHeight from `cal_clamp`
// (line counts via cal_wrap on the T2 Measure seam) plus the composed C5c pipeline (span
// offsets -> available -> autofit) against two sanitized WebKitGTK 2.52.6 captures of ONE
// synthetic 13-week full calendar rendered by the REAL app (renderCalendar + pinned Date +
// generated titles — tools/capture/capture_cal_autofit.sh; fixtures carry geometry + case ids
// only, titles are regenerated here from tests/cal_wrap_generator.rs).
//
// Per viewport (1920x1080 base, 1024x600 compact):
//   (a) chip heights: captured offsetHeight (hidden chips measured with .autofit-hidden
//       temporarily lifted) vs cal_clamp — exact, reported as a %.
//   (b) per cell: cal_fit with the Rust heights — applied --cell-span-offset, per-candidate
//       visible flags, the "+N more" text and hidden state. Target >= 99% of cells exact;
//       EVERY miss must trace to a chip whose line count is a documented C5d2 boundary case:
//       a deciding piece width within 2px of the fractional-LU budget (advance quantization),
//       printed with the deciding width. Any unexplained miss fails.
// Non-vacuity: >= 10 cells per viewport must show a visible "+N more" row (captures: 54/71).
mod cal_wrap_generator;
use cal_wrap_generator as generator;
#[path = "cal_autofit_shared/mod.rs"]
mod shared;

use dashgo_kiosk::layout::calendar::cal_chip::{ChipFaces, ChipKind, chip_content_w, chip_sizes};
use dashgo_kiosk::layout::calendar::cal_clamp::{Chip as ClampChip, ClampCtx, chip_clamp};
use dashgo_kiosk::layout::calendar::cal_fit::{BarMeasure, CellMeasure, CellPlan, RowMeasure, RowPlan, fit_calendar};
use dashgo_kiosk::layout::calendar::cal_geom::tier_tokens;
use dashgo_kiosk::layout::calendar::cal_plan::build_calendar_plan;
use dashgo_kiosk::layout::calendar::cal_wx_geom::FaceAt;
use dashgo_kiosk::layout::calendar::{cal_chip, cal_wrap};
use dashgo_kiosk::render::fontpresets::preset_stacks;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;
use std::collections::HashMap;

const VIEWPORTS: [&str; 2] = ["1920x1080", "1024x600"];

fn load(name: &str) -> Value {
    serde_json::from_slice(&std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap()
}

/// One candidate chip: the plan-tree identity + captured vs Rust height.
struct ChipRec {
    kind: ChipKind,
    title: String,
    time: String,
    wk_oh: f64,
    rust_h: f64,
    natural: usize,
}

struct Agree {
    chips: usize,
    h_exact: usize,
    cells: usize,
    cells_exact: usize,
    more_visible: usize,
    offs_exact: usize,
    vis_exact: usize,
    misses: Vec<String>,
    /// Q1 delta arm: chips the shipped narrow −2px moves, and the largest drop.
    q1_moved: usize,
    q1_max_drop: f64,
}

fn gate(vp: &str, faces_lib: &[dashgo_kiosk::render::Face]) -> Agree {
    let fx = load(&format!("webkit_cal_autofit_{vp}.json"));
    assert_eq!(fx["sanitized"], Value::Bool(true), "{vp}: sanitized");
    assert_eq!(fx["engine"].as_str().unwrap(), "WebKitGTK 2.52.6", "{vp}: engine pin");
    for need in ["dm mono/500:loaded", "libre franklin/700:loaded"] {
        assert!(fx["fontFaces"].as_array().unwrap().iter().any(|f| f.as_str().unwrap() == need), "{vp}: {need} missing — silent fallback state");
    }
    let w = fx["innerW"].as_f64().unwrap();
    let tier = fx["fit"].as_str().unwrap().to_string();
    assert_eq!(fx["viewport"]["w"].as_f64().unwrap(), w, "{vp}: innerW == viewport");
    let z = Zone::load_named("America/Chicago"); // captures ran with TZ=America/Chicago
    let events = shared::scene(&z);
    let tok = tier_tokens(&tier);
    assert_eq!(fx["tokens"]["--cell-head"].as_str().unwrap(), format!("{}px", tok.cell_head), "{vp}: --cell-head echo");
    assert_eq!(fx["tokens"]["--spanbar-lane-step"].as_str().unwrap(), format!("{}px", tok.lane_step), "{vp}: --spanbar-lane-step echo");
    let today = shared::today_ms(&z);
    let plan = build_calendar_plan(&z, today, &shared::plan_cfg(tok.cell_head as i64, tok.lane_step as i64), &events);

    let rp = std::cell::RefCell::new(Replay::new(faces_lib.to_vec()));
    let m16 = rp.borrow_mut().measure("0", cal_wrap::MONO_VAR_STACK, 500, 16.0, 0.0);
    let (sans, _) = preset_stacks("default");
    let mut measure = |text: &str, stack: &str, weight: u32, px: f32, ls: f32| -> f64 { rp.borrow_mut().measure(text, stack, weight, px, ls).width as f64 };
    let dm16 = ChipFaces { dm16: FaceAt { adv: m16.width, ascent: m16.ascent, descent: m16.descent, line_gap: m16.line_gap } };
    let more_h = cal_chip::chip_height(ChipKind::More, &tier, w, 0.0, &dm16);
    assert_eq!(more_h, 25.0, "{vp}: .more single-line height");
    let span_h = cal_chip::chip_height(ChipKind::Spanbar, &tier, w, 0.0, &dm16);
    // captured .more offsetHeights must equal the model (25 at every tier/offset, C5d1).
    for c in fx["cells"].as_array().unwrap() {
        if !c["more"].is_null() {
            assert_eq!(c["more"]["oh"].as_f64().unwrap(), 25.0, "{vp}: captured .more offsetHeight");
        }
    }

    let mut cell_by: HashMap<(usize, usize), &Value> = HashMap::new();
    for c in fx["cells"].as_array().unwrap() {
        cell_by.insert((c["w"].as_u64().unwrap() as usize, c["c"].as_u64().unwrap() as usize), c);
    }
    let rows = plan["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 13, "{vp}: 13 week rows");
    let gap: f64 = fx["rowGap"].as_str().unwrap().trim_end_matches("px").parse().unwrap();
    assert_eq!(gap, 3.0, "{vp}: evlist rowGap");

    let mut ag = Agree { chips: 0, h_exact: 0, cells: 0, cells_exact: 0, more_visible: 0, offs_exact: 0, vis_exact: 0, misses: vec![], q1_moved: 0, q1_max_drop: 0.0 };
    let mut plan_rows: Vec<RowPlan> = Vec::new();
    let mut meas_rows: Vec<RowMeasure> = Vec::new();
    let mut recs: Vec<Vec<Vec<ChipRec>>> = Vec::new();

    for (wi, row) in rows.iter().enumerate() {
        let cells = row["cells"].as_array().unwrap();
        let mut row_recs: Vec<Vec<ChipRec>> = Vec::new();
        let mut cell_ms: Vec<CellMeasure> = Vec::new();
        let mut cplan: Vec<CellPlan> = Vec::new();
        for (ci, cell) in cells.iter().enumerate() {
            let cap = *cell_by.get(&(wi, ci)).expect("cell in capture");
            let budget = chip_content_w(cap["ew"].as_f64().unwrap());
            // PARITY ARM (1.5.26 typography): `title_minus: 0.0` replays the capture's own
            // `.etitle` size, so the autofit pipeline is still gated against WebKit exactly.
            let ctx = ClampCtx { tier: &tier, viewport_w: w, size_offset: 0.0, budget, title_stack: sans, weight: 700, faces: &dm16, title_minus: 0.0 };
            let ctx_q1 = ClampCtx { tier: &tier, viewport_w: w, size_offset: 0.0, budget, title_stack: sans, weight: 700, faces: &dm16, title_minus: cal_chip::media_shrink(w) };
            let wk_chips = cap["chips"].as_array().unwrap();
            let mut heights: Vec<f64> = Vec::new();
            let mut crow: Vec<ChipRec> = Vec::new();
            for (idx, ev) in cell["evs"].as_array().unwrap().iter().enumerate() {
                let kids: Vec<&str> = ev["kids"].as_array().unwrap().iter().map(|k| k.as_str().unwrap()).collect();
                let title = kids.iter().find(|k| k.starts_with("etitle:")).map(|k| k[7..].to_string()).unwrap();
                let time = kids.iter().find(|k| k.starts_with("t:")).map(|k| k[2..].to_string()).unwrap_or_default();
                let kind = if ev["cls"].as_str().unwrap().contains("appcalgroup") { ChipKind::Group } else if time.is_empty() { ChipKind::AllDay } else { ChipKind::TimeTitle };
                let chip = ClampChip { kind, title: title.as_str(), time: time.as_str() };
                let lay = chip_clamp(&chip, &ctx, &mut measure);
                // Q1 (owner D52) DELTA ARM: the shipped narrow −2px may only make a chip shorter
                // (smaller titles never wrap onto more lines), and only below 1500 px.
                let shipped = chip_clamp(&chip, &ctx_q1, &mut measure).height;
                let drop = lay.height - shipped;
                assert!(drop >= 0.0, "{vp} w{wi}c{ci}x{idx}: Q1 made a chip TALLER ({drop})");
                // The drop can be large where the smaller title needs FEWER lines; what it can never
                // do is fall below one 15px line box in the `.ev` padding (6 + 17).
                assert!(shipped >= 23.0 - 1e-9, "{vp} w{wi}c{ci}x{idx}: Q1 shrank a chip below one line ({shipped}px)");
                if drop > 0.0 {
                    ag.q1_moved += 1;
                    ag.q1_max_drop = ag.q1_max_drop.max(drop);
                }
                let wk = &wk_chips[idx];
                assert_eq!(wk["i"].as_u64().unwrap() as usize, idx, "{vp} w{wi}c{ci}: chip order");
                let oh = wk["oh"].as_f64().unwrap();
                ag.chips += 1;
                if oh == lay.height {
                    ag.h_exact += 1;
                } else {
                    ag.misses.push(format!("{vp} w{wi}c{ci}x{idx} HEIGHT kind {} len {} budget {budget:.4} webkit {oh} ours {} natural {} :: {}", kind_desc(kind), title.chars().count(), lay.height, lay.natural, deciding(&rp, sans, &tier, w, budget, &title, &time, kind)));
                }
                heights.push(lay.height);
                crow.push(ChipRec { kind, title, time, wk_oh: oh, rust_h: lay.height, natural: lay.natural });
            }
            assert_eq!(wk_chips.len(), heights.len(), "{vp} w{wi}c{ci}: candidate count");
            row_recs.push(crow);
            cplan.push(CellPlan { lanes: cell["cl"].as_str().unwrap_or("").parse().unwrap_or(0), total: cell["tot"].as_str().unwrap().parse().unwrap(), cap: cell["cap"].as_str().unwrap().parse().unwrap() });
            let off_px: f64 = cap["off"].as_str().unwrap().trim_end_matches("px").parse().unwrap();
            cell_ms.push(CellMeasure { one_line: vec![], evlist_h0: cap["ch"].as_f64().unwrap() + off_px, heights, more_h });
        }
        recs.push(row_recs);
        let bars = row["bars"].as_array().unwrap().iter().map(|b| BarMeasure { c0: b["c0"].as_str().unwrap().parse().unwrap(), c1: b["c1"].as_str().unwrap().parse().unwrap(), top: b["top"].as_str().unwrap().trim_end_matches("px").parse().unwrap(), height: span_h }).collect();
        meas_rows.push(RowMeasure { bars, cells: cell_ms });
        plan_rows.push(RowPlan { cells: cplan });
    }

    // The composed pipeline (offsets -> available -> autofit) vs the capture, per cell.
    let out = fit_calendar(&plan_rows, &meas_rows, &tier, Some(gap));
    for (wi, row) in rows.iter().enumerate() {
        for (ci, _cell) in row["cells"].as_array().unwrap().iter().enumerate() {
            let cap = *cell_by.get(&(wi, ci)).unwrap();
            let cf = &out[wi][ci];
            ag.cells += 1;
            let off_px: f64 = cap["off"].as_str().unwrap().trim_end_matches("px").parse().unwrap();
            let off_ok = (cf.offset - off_px).abs() < 1e-9;
            ag.offs_exact += usize::from(off_ok);
            let wk_chips = cap["chips"].as_array().unwrap();
            let wk_vis: Vec<bool> = wk_chips.iter().map(|c| !c["hidden"].as_bool().unwrap()).collect();
            let vis_ok = wk_vis == cf.vis;
            ag.vis_exact += usize::from(vis_ok);
            let wk_more = &cap["more"];
            let (wk_text, wk_hidden) = if wk_more.is_null() { (String::new(), true) } else { (wk_more["text"].as_str().unwrap().to_string(), wk_more["hidden"].as_bool().unwrap()) };
            if !wk_hidden {
                ag.more_visible += 1;
            }
            let more_ok = wk_more.is_null() == cf.more_text.is_empty() && (wk_more.is_null() || (cf.more_text == wk_text && cf.more_hidden == wk_hidden));
            if off_ok && vis_ok && more_ok {
                ag.cells_exact += 1;
                continue;
            }
            // Trace the miss: a chip whose Rust height differs is the only admissible cause
            // (a documented C5d2 line-count boundary); a pure-pipeline diff is unexplained.
            let budget = chip_content_w(cap["ew"].as_f64().unwrap());
            let mut trace = String::new();
            for (idx, r) in recs[wi][ci].iter().enumerate() {
                if (r.wk_oh - r.rust_h).abs() > 1e-9 {
                    trace = format!("chip x{idx} {} len {} webkit {} ours {} natural {} budget {budget:.4} :: {}", kind_desc(r.kind), r.title.chars().count(), r.wk_oh, r.rust_h, r.natural, deciding(&rp, sans, &tier, w, budget, &r.title, &r.time, r.kind));
                    break;
                }
            }
            if trace.is_empty() {
                trace = format!("PIPELINE offset ours {} webkit {off_px}", cf.offset);
            }
            ag.misses.push(format!("{vp} w{wi}c{ci} CELL more ours {:?}/h{} webkit {wk_text:?}/h{} vis_ok {vis_ok} off_ok {off_ok} | {trace}", cf.more_text, cf.more_hidden, wk_hidden));
        }
    }
    ag
}

fn kind_desc(k: ChipKind) -> &'static str {
    match k {
        ChipKind::AllDay => "allday",
        ChipKind::TimeTitle => "timed",
        ChipKind::TimeOnly => "timeonly",
        ChipKind::Group => "group",
        ChipKind::More => "more",
        ChipKind::Spanbar => "spanbar",
    }
}

/// Deciding-width analysis (C5d2 discipline): walk the greedy line starts and report the first
/// candidate piece (up to the next break opportunity) that overflows — its quantized width vs
/// the fractional-LU budget. A miss is admissible iff that width lands within 2px of budget.
fn deciding(rp: &std::cell::RefCell<Replay>, sans: &str, tier: &str, w: f64, budget: f64, title: &str, time: &str, kind: ChipKind) -> String {
    // The capture's own typography (1.5.26): Q1's shrink is the DELTA arm, not the parity arm.
    let sizes = cal_chip::chip_sizes_at(tier, w, 0.0, 0.0);
    let mut budget1 = budget;
    if kind == ChipKind::TimeTitle && !cal_chip::media_narrow(w) {
        budget1 -= cal_wrap::Run::time(time, sizes.time).width(&mut |t, s, wt, p, l| rp.borrow_mut().measure(t, s, wt, p, l).width as f64) + cal_wrap::T_MARGIN_R;
    }
    let chars: Vec<char> = title.chars().collect();
    let mut s = 0usize;
    let mut line = 0usize;
    loop {
        let op = (s..chars.len()).find(|&i| cal_wrap::break_after(&chars, i)).map_or(chars.len(), |i| i + 1);
        if op >= chars.len() {
            return format!("deciding: no overflowing piece (greedy walk fits in {} lines)", line + 1);
        }
        let piece: String = chars[s..op].iter().collect();
        let wd = cal_wrap::quantized_width(&piece, sans, 700, sizes.etitle as f32, 0.0, &mut |t, st, wt, p, l| rp.borrow_mut().measure(t, st, wt, p, l).width as f64);
        if wd > budget1 {
            let over = wd - budget1;
            let tag = if over <= 2.0 { "WITHIN 2px band (documented C5d2 boundary)" } else { "NOT in the 2px band" };
            return format!("deciding: line{} piece {piece:?} width {wd:.4} vs budget {budget1:.4} (over {over:.4}) {tag}", line + 1);
        }
        s = op;
        line += 1;
        if line > 40 {
            return "deciding: runaway walk".to_string();
        }
    }
}

#[test]
fn cal_autofit_e2e_vs_webkit() {
    let fonts = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    let faces = load_faces(&fonts);
    let mut bad: Vec<String> = vec![];
    for vp in VIEWPORTS {
        let a = gate(vp, &faces);
        println!("{vp}: chips {} | chip heights exact {:.2}% ({}/{}) | cells {} | cells exact {:.2}% ({}) | span offsets exact {} | vis vectors exact {} | '+N more' visible cells {} | Q1 moved {} (max drop {:.1}px)", a.chips, 100.0 * a.h_exact as f64 / a.chips as f64, a.h_exact, a.chips, a.cells, 100.0 * a.cells_exact as f64 / a.cells as f64, a.cells_exact, a.offs_exact, a.vis_exact, a.more_visible, a.q1_moved, a.q1_max_drop);
        // Q1 scope: above 1500 px nothing may move; at 1024 the narrow shrink must actually bite.
        if vp == "1920x1080" {
            assert_eq!(a.q1_moved, 0, "{vp}: Q1 must not move any chip above 1500 px");
        } else {
            // Only the chips whose WRAP changes move: the block-flow chips' line box is the `.ev`
            // strut's (max(20, 17) = 20), so a shorter title changes their line COUNT, not their
            // line height — 129 of 460 at 15px. A revert moves 0 and fails here.
            assert!(a.q1_moved >= 50, "{vp}: Q1 moved only {} of {} chips — is the narrow shrink wired?", a.q1_moved, a.chips);
        }
        for m in a.misses.iter().take(60) {
            println!("  miss: {m}");
        }
        if (a.cells_exact as f64) / (a.cells as f64) < 0.99 {
            bad.push(format!("{vp}: cells exact {:.2}% < 99%", 100.0 * a.cells_exact as f64 / a.cells as f64));
        }
        assert!(a.more_visible >= 10, "{vp}: only {} cells show '+N more' — non-vacuity", a.more_visible);
        for m in a.misses.iter().filter(|m| m.contains("CELL")) {
            if m.contains("deciding:") && m.contains("NOT in the 2px band") {
                bad.push(format!("{vp}: miss outside the documented boundary band: {m}"));
            }
            if m.contains("PIPELINE") {
                bad.push(format!("{vp}: unexplained pipeline miss: {m}"));
            }
        }
    }
    assert!(bad.is_empty(), "gate failures: {}", bad.join("\n"));
}
