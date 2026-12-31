// C5c calendar auto-fit PIPELINE replay gate: fixtures/layout/cal_fit.json (preset cal-fit,
// TZ=America/Chicago) recorded from the REAL 1.5.26 pipeline — requestCalendarLayoutFit ->
// runCalendarFitPipeline -> reset/collect/applyCalendarSpanOffsets -> finishCalendarDayEvents ->
// prepare/measure/applyDayEventListFit — driven through the fake DOM with every layout read
// stubbed from the case table (cal_fit_cases.mjs). The Rust side (layout::calendar::cal_fit)
// consumes the identical tables and must reproduce: applied --cell-span-offset per cell,
// candidate visibility, "+N more" text/state, the per-phase DOM-read counts, the rAF tick
// counts through the signature gate (should_refit), and the 13px sentinel observations that
// prove a signature-unchanged call without force never ran the pipeline.
use dashgo_kiosk::layout::calendar::cal_fit::{CellMeasure, CellPlan, RowMeasure, RowPlan, fit_calendar, should_refit};
use dashgo_kiosk::layout::calendar::cal_geom::tier_tokens;
use serde_json::{Value, json};
use std::collections::BTreeMap;

// The recorder fixture stores integers as integers; emit the same serde_json number variant.
fn jnum(f: f64) -> Value {
    if f == f.trunc() && f.abs() < 9e15 {
        json!(f as i64)
    } else {
        json!(f)
    }
}

fn plan_of(a: &Value) -> Vec<RowPlan> {
    a["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| RowPlan {
            cells: r["cells"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| CellPlan { lanes: c["lanes"].as_u64().unwrap() as usize, total: c["total"].as_u64().unwrap() as usize, cap: c["cap"].as_u64().unwrap() as usize })
                .collect(),
        })
        .collect()
}

fn measures_of(a: &Value, heights_zeroed: bool) -> Vec<RowMeasure> {
    a["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| RowMeasure {
            bars: if heights_zeroed {
                vec![] // the non-vacuity variant: pretend the JS ignored span offsets entirely
            } else {
                r["bars"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|b| dashgo_kiosk::layout::calendar::cal_fit::BarMeasure {
                        c0: b["c0"].as_i64().unwrap() as i32,
                        c1: b["c1"].as_i64().unwrap() as i32,
                        top: b["top"].as_f64().unwrap(),
                        height: b["h"].as_f64().unwrap(),
                    })
                    .collect()
            },
            cells: r["cells"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| CellMeasure { one_line: vec![],
                    evlist_h0: c["h0"].as_f64().unwrap(),
                    heights: c["evs"].as_array().unwrap().iter().map(|h| h.as_f64().unwrap()).collect(),
                    more_h: c["moreH"].as_f64().unwrap(),
                })
                .collect(),
        })
        .collect()
}

/// The exact DOM-read quantities the stubbed JS performed per pipeline run (counts keyed
/// "phase:read"), reproduced from the same inputs — the seam the Rust port must demand.
fn expect_reads(a: &Value, runs: u64, fit: &[Vec<dashgo_kiosk::layout::calendar::cal_fit::CellFit>]) -> Value {
    let mut c: BTreeMap<String, u64> = BTreeMap::new();
    let mut add = |k: &str, n: u64| {
        if n > 0 {
            *c.entry(k.to_string()).or_insert(0) += n;
        }
    };
    for _ in 0..runs {
        let mut lists = 0u64;
        for (ri, r) in a["rows"].as_array().unwrap().iter().enumerate() {
            let cells = r["cells"].as_array().unwrap();
            let bars = r["bars"].as_array().unwrap().len() as u64;
            lists += cells.len() as u64;
            add("prepare:datasetTotal", cells.len() as u64); // prepareDayEventListForMeasure reads totalEvents per evlist
            if bars > 0 && !cells.is_empty() {
                add("collect:rowRect", 1);
                add("collect:barRect", bars);
                add("collect:datasetBarRange", 2 * bars);
                for cell in cells {
                    add("collect:datasetLanes", 1);
                    if cell["lanes"].as_u64().unwrap() > 0 {
                        add("collect:evlistTop", 1);
                    }
                }
            }
            for (ci, cell) in cells.iter().enumerate() {
                let skip = cell["total"].as_u64().unwrap() == 0 || cell["evs"].as_array().unwrap().is_empty();
                if !skip {
                    add("measure:evlistClientHeight", 1);
                    let hs: Vec<f64> = cell["evs"].as_array().unwrap().iter().map(|h| h.as_f64().unwrap()).collect();
                    // A crowded list is read once more for its one-line heights.
                    let need = hs.iter().sum::<f64>() + a["gap"].as_f64().unwrap() * (hs.len() - 1) as f64;
                    let crowded = need > (cell["h0"].as_f64().unwrap() - fit[ri][ci].offset).max(0.0);
                    add("measure:evOffsetHeight", hs.len() as u64 * if crowded { 2 } else { 1 });
                    add("measure:moreOffsetHeight", 1); // non-skip implies the more row exists
                    add("apply:datasetCap", 1);
                }
            }
        }
        add("finish:getComputedStyle", if lists > 0 { 1 } else { 0 }); // calendarFlexGap(lists[0])
    }
    Value::Object(c.into_iter().map(|(k, v)| (k, json!(v))).collect())
}

fn cells_json(rows: &[Vec<dashgo_kiosk::layout::calendar::cal_fit::CellFit>], plan: &[RowPlan]) -> Vec<Value> {
    let mut out = Vec::new();
    for (ri, row) in rows.iter().enumerate() {
        for (ci, cf) in row.iter().enumerate() {
            let total = plan[ri].cells[ci].total;
            out.push(json!({
                "r": ri, "c": ci, "off": jnum(cf.offset), "vis": cf.vis,
                "more": if total > 0 { json!({ "text": cf.more_text, "hidden": cf.more_hidden, "vis": !cf.more_hidden }) } else { Value::Null },
            }));
        }
    }
    out
}

#[test]
fn cal_fit_pipeline_replay() {
    let p = format!("{}/fixtures/layout/cal_fit.json", env!("CARGO_MANIFEST_DIR"));
    let fx: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(fx["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/record.mjs cal-fit"));
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    let mut last_sig = String::new(); // JS _calendarFitSig, shared across the whole recording run
    let mut nonvacuous: Vec<String> = Vec::new();
    let mut total_runs = 0u64;
    for (i, o) in inputs.iter().zip(output.iter()) {
        let a = &i["a"];
        let name = a["n"].as_str().unwrap();
        let plan = plan_of(a);
        let meas = measures_of(a, false);
        let got_rows = fit_calendar(&plan, &meas, a["tier"].as_str().unwrap(), Some(a["gap"].as_f64().unwrap()));
        // Tier token coupling: the JS stub fed getBoundingClientRect from this table; the Rust
        // side derives the same --cell-head from the tier name.
        assert_eq!(jnum(tier_tokens(a["tier"].as_str().unwrap()).cell_head), o["head"], "{name}: head token");
        assert_eq!(Value::Array(cells_json(&got_rows, &plan)), o["cells"], "{name}: final cell state");
        // Signature gate replay: one should_refit decision per recorded call, global sig state.
        let mut runs = 0u64;
        let mut raf_ticks = 0u64;
        let mut sentinel: Option<f64> = None;
        let cell00 = if got_rows.is_empty() || got_rows[0].is_empty() { None } else { Some(got_rows[0][0].offset) };
        let mut fired: Vec<bool> = Vec::new();
        for (k, call) in a["calls"].as_array().unwrap().iter().enumerate() {
            let w = call["w"].to_string(); // scroll.clientWidth: the per-call signature token
            let force = call["force"].as_bool().unwrap_or(false);
            if call["mark"].as_bool().unwrap_or(false) {
                sentinel = Some(13.0); // sentinel written before the call
            }
            let f = should_refit(&w, &last_sig, force);
            if f {
                last_sig = w;
                runs += 1;
                raf_ticks += 4; // runCalendarFitPipeline: schedule -> collect -> apply -> finish
                if let Some(off) = cell00 {
                    sentinel = Some(off); // reset/collect/apply overwrote the sentinel
                }
            }
            fired.push(f);
            if call["mark"].as_bool().unwrap_or(false) {
                assert_eq!(o["calls"][k]["sentinel"], jnum(sentinel.unwrap()), "{name} call {k}: sentinel");
            } else {
                assert_eq!(o["calls"][k]["sentinel"], Value::Null);
            }
        }
        total_runs += runs;
        assert_eq!(o["rafTicks"], json!(raf_ticks), "{name}: rAF ticks (pipeline runs x4)");
        for (k, oc) in o["calls"].as_array().unwrap().iter().enumerate() {
            // rafDelta is exactly 4 when the gate fired for that call, 0 when it skipped.
            assert_eq!(oc["rafDelta"], json!(if fired[k] { 4 } else { 0 }), "{name} call {k}: rafDelta");
        }
        assert_eq!(o["domReads"], expect_reads(a, runs, &got_rows), "{name}: DOM-read quantities");
        // Non-vacuity: the same measures with span offsets ignored (empty bars -> offset 0).
        let zeroed = measures_of(a, true);
        let got_no = fit_calendar(&plan, &zeroed, a["tier"].as_str().unwrap(), Some(a["gap"].as_f64().unwrap()));
        if cells_json(&got_no, &plan) != cells_json(&got_rows, &plan) {
            nonvacuous.push(name.to_string());
        }
    }
    assert!(inputs.len() >= 30, "expected >=30 pipeline cases, got {}", inputs.len());
    assert!(total_runs >= 35, "signature gate must have run the pipeline >=35 times, got {total_runs}");
    assert!(!nonvacuous.is_empty(), "no case where span offsets changed the fit outcome — gate is vacuous");
    eprintln!("cal_fit replay: {} cases deep-equal, {} pipeline runs, offsets matter in {} cases: {}",
        inputs.len(), total_runs, nonvacuous.len(), nonvacuous.join(", "));
}
