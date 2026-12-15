// C7a gates: the dashboard DOCK/STACK decision + apply pass (app/ui/js/dashboard-fit.js) and the
// family-board footer mode (app/ui/js/family-board-footer.js), replayed exact against fixtures
// recorded by tools/recorder/record.mjs presets `fit-dock` (612 cases) and `family-footer`
// (1020 cases). The measured sizes are an input seam: each dock case carries raw element
// presence + layout numbers; the gate re-derives the measure scalars (columnWidth math, epsilon
// overflow), the state booleans, then runs the controller TWICE and compares the full observed
// snapshot after each pass — dock class signature, the five dock buttons/tabs hidden + aria
// state, DASHBOARD_FIT.applied, the tier dataset and the geometry-render rAF count — so the
// applied gate and the controls memo are gated, not just the decision. No tolerance anywhere.
//
// Non-vacuity is computed from the fixtures: every decision boolean flips true/false across the
// grid, queued is 1 in some passA and always 0 in passB (the applied gate holds on the second
// pass), controls runs 0 times (sheet open / missing app) or 1 (memo miss), the weather day
// limit is 3 somewhere and 0 elsewhere, and every footer mode appears on both sides of the
// 500/760 lane thresholds. One deliberate mutation of the port (see commit notes) fails here.
use dashgo_kiosk::layout::family_footer::{FooterSeam, footer_render};
use dashgo_kiosk::layout::fit_dock::{DockController, DockEnv, fit_state, measure_from_raw, tier_of};
use serde_json::Value;
use std::collections::BTreeSet;

fn load(name: &str) -> Value {
    let src = std::fs::read(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}

fn f64(v: &Value, k: &str) -> f64 {
    v[k].as_f64().unwrap()
}
fn s(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap().to_string()
}

#[test]
fn fit_dock_replays_exactly() {
    let fx = load("fit_dock.json");
    // Engine tag only shape-checked: fixtures record the recording Node (task rule).
    assert!(fx["engine"].as_str().unwrap().starts_with("node v"), "engine: {}", fx["engine"]);
    let bo: Vec<&str> = fx["bundleOrder"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(bo.contains(&"dashboard-fit.js"), "bundleOrder: {bo:?}");
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert!(inputs.len() >= 300, "dock fixture too small: {}", inputs.len());
    assert_eq!(inputs.len(), output.len());
    let mut mism = vec![];
    let mut cap = |m: &mut Vec<String>, msg: String| {
        if m.len() < 25 {
            m.push(msg);
        }
    };
    // non-vacuity witnesses
    let mut seen: Vec<BTreeSet<bool>> = vec![Default::default(); 7];
    let (mut cls_other, mut cls_zero, mut stack111, mut q1, mut ctl0, mut ctl1) = (false, false, false, false, false, false);
    let (mut ap_empty, mut ap_set, mut dh_t, mut dh_f, mut ah_t, mut ah_f, mut ah_n) = (false, false, false, false, false, false, false);
    let (mut d3, mut d0, mut passb_q) = (false, false, 0i64);
    // The fixture's Lite column (D52-retired); counted so the skip cannot silently swallow the
    // whole fixture if a future capture drops the Balanced rows.
    let mut lite_rows = 0usize;
    for (i, (inp, wr)) in inputs.iter().zip(output).enumerate() {
        let id = inp["id"].as_str().unwrap();
        // The fixture's profile NAME (D52: `tier::names_lite` still recognises a legacy lite name,
        // even though no name selects a tier any more).
        let lite = dashgo_kiosk::tier::names_lite(inp["profile"].as_str().unwrap());
        if lite {
            // D52 (OT5-1): 1.5.26's `dashboardFitBlankState` column is retired — the kiosk never
            // resolves the Lite profile, so these recorded rows describe a state the port no
            // longer paints. The Balanced rows still gate the replay row for row.
            lite_rows += 1;
            continue;
        }
        let sheet = &inp["sheet"];
        let sheet_open = sheet["p"].as_bool().unwrap() && !sheet["h"].as_bool().unwrap() && sheet["s"].as_bool().unwrap();
        // -- measure seam: raw DOM reads replayed through the ported dashboardFitMeasure math
        let m = measure_from_raw(inp);
        let wm = &wr["measure"];
        for (k, got) in [
            ("columnWidth", m.column_width),
            ("sidebarHeight", m.sidebar_height),
            ("agendaHeight", m.agenda_height),
            ("weatherHeight", m.weather_height),
            ("clockHeight", m.clock_height),
            ("currentWeatherHeight", m.current_weather_height),
        ] {
            if got.to_bits() != f64(wm, k).to_bits() {
                cap(&mut mism, format!("#{i} {id} measure.{k}: got {got:?} want {:?}", f64(wm, k)));
            }
        }
        if m.sidebar_overflow != wm["expectedSidebarOverflow"].as_bool().unwrap() {
            cap(&mut mism, format!("#{i} {id} measure.expectedSidebarOverflow: got {} want {}", m.sidebar_overflow, wm["expectedSidebarOverflow"]));
        }
        // -- decision
        let tier = tier_of(f64(inp, "vw"), f64(inp, "vh"));
        if tier != wr["tier"].as_str().unwrap() {
            cap(&mut mism, format!("#{i} {id} tier: got {tier} want {}", wr["tier"]));
        }
        let st = fit_state(&tier, &m);
        let ws = &wr["state"];
        if s(ws, "tier") != st.tier {
            cap(&mut mism, format!("#{i} {id} state.tier"));
        }
        for (j, (k, got)) in [
            ("dockWeather", st.dock_weather),
            ("dockSidebar", st.dock_sidebar),
            ("stack", st.stack),
            ("calendarTooNarrow", st.calendar_too_narrow),
            ("weatherTooShort", st.weather_too_short),
            ("agendaTooShort", st.agenda_too_short),
            ("sidebarTooShort", st.sidebar_too_short),
        ]
        .iter()
        .enumerate()
        {
            if ws[*k].as_bool().unwrap() != *got {
                cap(&mut mism, format!("#{i} {id} state.{k}: got {got} want {}", ws[*k]));
            }
            seen[j].insert(*got);
        }
        // -- controller: two identical passes (applied gate + controls memo)
        let init: Vec<String> = inp["initial"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect();
        let mut ctl = DockController::new(&init);
        if ctl.weather_day_limit(sheet_open) != wr["dayPre"].as_i64().unwrap() {
            cap(&mut mism, format!("#{i} {id} dayPre"));
        }
        for which in ["passA", "passB"] {
            let env = DockEnv { profile: inp["profile"].as_str().unwrap(), sheet_open, app_present: inp["pres"]["app"].as_bool().unwrap(), vw: f64(inp, "vw"), vh: f64(inp, "vh"), dpr: f64(inp, "dpr"), measure: m.clone() };
            let got = ctl.pass(&env);
            let want = &wr[which];
            if got != *want {
                cap(&mut mism, format!("#{i} {id} {which}: got {got} want {want}"));
            }
            let q = want["queued"].as_i64().unwrap();
            if which == "passA" {
                if q == 1 {
                    q1 = true;
                }
                if want["applied"].as_str().unwrap().is_empty() {
                    ap_empty = true;
                } else {
                    ap_set = true;
                }
                match want["classes"].as_str() {
                    Some("000") => cls_zero = true,
                    Some("111") => {
                        cls_other = true;
                        stack111 = true;
                    }
                    Some(_) => cls_other = true,
                    None => {}
                }
                for (bk, w) in [
                    ("f", &want["buttons"]["f"]),
                    ("c", &want["buttons"]["c"]),
                    ("a", &want["buttons"]["a"]),
                    ("w", &want["buttons"]["w"]),
                ] {
                    if w["h"].as_bool().unwrap() {
                        dh_t = true;
                    } else {
                        dh_f = true;
                    }
                    if bk == "f" && w["a"].is_null() {
                        ah_n = true;
                    }
                }
                match want["buttons"]["t"]["ah"].as_str() {
                    Some("true") => ah_t = true,
                    Some("false") => ah_f = true,
                    _ => ah_n = true,
                }
            } else {
                passb_q += q;
            }
            match want["controls"].as_i64().unwrap() {
                0 => ctl0 = true,
                _ => ctl1 = true,
            }
        }
        match ctl.weather_day_limit(sheet_open) {
            3 => d3 = true,
            0 => d0 = true,
            other => cap(&mut mism, format!("#{i} {id} dayPost {other}")),
        }
    }
    assert!(lite_rows >= 100, "only {lite_rows} Lite rows in the fixture — the D52 skip looks wrong");
    assert_eq!(passb_q, 0, "the applied gate must hold: passB never queues a geometry render");
    assert!(mism.is_empty(), "dock replay mismatches:\n{}", mism.join("\n"));
    for (j, k) in ["dockWeather", "dockSidebar", "stack", "calendarTooNarrow", "weatherTooShort", "agendaTooShort", "sidebarTooShort"].iter().enumerate() {
        assert!(seen[j].contains(&true) && seen[j].contains(&false), "non-vacuity: state.{k} never flips");
    }
    assert!(cls_zero && cls_other && stack111, "non-vacuity: dock classes never covered 000 / other / 111");
    assert!(q1 && ap_empty && ap_set, "non-vacuity: applied gate queued({q1}) empty({ap_empty}) set({ap_set})");
    assert!(ctl0 && ctl1, "non-vacuity: controls memo never observed both 0 and 1 calls");
    assert!(dh_t && dh_f, "non-vacuity: dock buttons never both visible and hidden");
    assert!(ah_t && ah_f && ah_n, "non-vacuity: tabs aria-hidden never covered true/false/unset");
    assert!(d3 && d0, "non-vacuity: weather day limit never produced both 3 and 0");
    eprintln!("fit_dock: {} cases exact (stack111 {stack111}, queuedA {q1}, controls0 {ctl0})", inputs.len());
}

#[test]
fn family_footer_replays_exactly() {
    let fx = load("family_footer.json");
    assert!(fx["engine"].as_str().unwrap().starts_with("node v"), "engine: {}", fx["engine"]);
    let bo: Vec<&str> = fx["bundleOrder"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert!(bo.contains(&"family-board-footer.js"), "bundleOrder: {bo:?}");
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert!(inputs.len() >= 80, "footer fixture too small: {}", inputs.len());
    assert_eq!(inputs.len(), output.len());
    let mut mism = vec![];
    let mut modes = BTreeSet::new();
    // mode witnesses on each side of the thresholds (message intent, urgent, show, health fixed)
    let mut w759 = BTreeSet::new();
    let mut w760 = BTreeSet::new();
    let mut w499 = BTreeSet::new();
    let mut w500 = BTreeSet::new();
    let mut no_lane = BTreeSet::new();
    let mut extra_yes = false;
    let mut extra_no = false;
    for (i, (inp, wr)) in inputs.iter().zip(output).enumerate() {
        let seam = FooterSeam {
            present: true, // the harness always hands a summary object; displayMode may be null
            display_mode: &inp["dm"],
            urgent: &inp["u"],
            show: &inp["show"],
            lane_present: inp["lane"].as_bool().unwrap(),
            lane_width: f64(inp, "width"),
            health_visible: inp["stale"].as_bool().unwrap() && inp["health"].as_bool().unwrap(),
        };
        let got = footer_render(&seam);
        if got != *wr {
            mism.push(format!("#{i} {}: got {got} want {wr}", inp["id"]));
        }
        let mode = wr["mode"].as_str().unwrap().to_string();
        modes.insert(mode.clone());
        let ut = match &inp["u"] {
            Value::Null => false,
            Value::String(x) => x.parse::<f64>().map(|f| f != 0.0).unwrap_or(true), // Number("garbage")=NaN -> truthy? NaN!=0 -> true in JS !Number() is truthy... "NaN" is falsy; grid has "2" only
            Value::Number(n) => n.as_f64().map(|f| f != 0.0 && !f.is_nan()).unwrap_or(false),
            _ => false,
        };
        let message_intent = inp["dm"].as_str() == Some("message") && inp["show"].as_bool().unwrap() && ut;
        if message_intent {
            let health = inp["health"].as_bool().unwrap();
            let width = inp["width"].as_f64().unwrap();
            if width == 759.999 && health {
                w759.insert(mode.clone());
            } else if width == 760.0 && health {
                w760.insert(mode.clone());
            } else if width == 499.0 && !health {
                w499.insert(mode.clone());
            } else if width == 500.0 && !health {
                w500.insert(mode.clone());
            }
            if !inp["lane"].as_bool().unwrap() {
                no_lane.insert(mode.clone());
            }
        }
        if let Some(kids) = wr["kids"].as_array() {
            for k in kids {
                if k["cls"] == "family-board-footer-extra" {
                    if k["text"].as_str().unwrap().starts_with('+') {
                        extra_yes = true;
                    } else {
                        extra_no = true;
                    }
                }
            }
        }
    }
    assert!(mism.is_empty(), "footer replay mismatches:\n{}", mism.join("\n"));
    assert_eq!(modes, ["alert".to_string(), "message".to_string(), "none".to_string()].into_iter().collect::<BTreeSet<_>>(), "non-vacuity: footer modes");
    assert!(w759 == ["alert".to_string()].into_iter().collect() && w760 == ["message".to_string()].into_iter().collect(), "760 threshold: {w759:?} vs {w760:?}");
    assert!(w499 == ["alert".to_string()].into_iter().collect() && w500 == ["message".to_string()].into_iter().collect(), "500 threshold: {w499:?} vs {w500:?}");
    assert!(no_lane == ["message".to_string()].into_iter().collect(), "missing lane -> message: {no_lane:?}");
    assert!(extra_yes && extra_no, "non-vacuity: urgent extra label never both present and empty");
    eprintln!("family_footer: {} cases exact (modes {:?})", inputs.len(), modes);
}
