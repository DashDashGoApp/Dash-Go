// C3b TZif-vs-V8 dense sweep: for every zone in fixtures/layout/tz_sweep.json, replay Node's
// exhaustive hourly wall-clock sweep over [2026-01-01, 2028-01-01) (17,520 hours) with the
// TZif reader loaded from /usr/share/zoneinfo by name, and compare the SHA-256 of the identical
// "YYYY-MM-DD HH:mm <offMin>" row stream — a single digest pins every hour's local fields AND
// offset (year/month/day/hour/minute, JS getTimezoneOffset sign) against the platform tz database
// as V8 saw it. Transition rows (the hours around every offset change, incl. 30-min Lord Howe
// and :45 Chatham edges) are also compared verbatim to localize any digest failure.
// Recorded by app/kiosk/tools/recorder/tz_sweep.mjs (one node child per zone).
use dashgo_kiosk::time::tz::Zone;
use serde_json::Value;
use sha2::{Digest, Sha256};

fn rows(zone: &Zone, t0_ms: i64, t1_ms: i64, step_ms: i64) -> (String, Vec<(String, String)>) {
    let mut h = Sha256::new();
    let mut transitions = vec![];
    let mut prev: Option<(i64, String)> = None;
    for i in 0.. {
        let t = t0_ms + i * step_ms;
        if t >= t1_ms { break; }
        let l = zone.local(t);
        let row = format!("{}-{:02}-{:02} {:02}:{:02} {}", l.year, l.month, l.day, l.hour, l.min, l.offset / 60);
        h.update(row.as_bytes());
        h.update(b"\n");
        if let Some((po, pr)) = &prev {
            if *po != l.offset { transitions.push((pr.clone(), row.clone())); }
        }
        prev = Some((l.offset, row));
    }
    (format!("{:x}", h.finalize()), transitions)
}

#[test]
fn tz_sweep_matches_node_hourly() {
    let p = format!("{}/fixtures/layout/tz_sweep.json", env!("CARGO_MANIFEST_DIR"));
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert!(v["generatedBy"].as_str().unwrap().starts_with("app/kiosk/tools/recorder/tz_sweep.mjs"), "not recorder-generated");
    let step = v["stepMs"].as_i64().unwrap();
    let t0 = chrono_millis(v["range"][0].as_str().unwrap());
    let t1 = chrono_millis(v["range"][1].as_str().unwrap());
    let mut total_hours = 0usize;
    for z in v["zones"].as_array().unwrap() {
        let name = z["zone"].as_str().unwrap();
        let zone = Zone::load_named(name);
        assert_eq!(zone.name(), name, "zone name");
        let (digest, transitions) = rows(&zone, t0, t1, step);
        assert_eq!(digest, z["sha256"].as_str().unwrap(), "{name}: sweep digest mismatch (fields/offsets differ from V8)");
        assert_eq!(transitions.len(), z["transitions"].as_array().unwrap().len(), "{name}: transition count");
        for (tr, got) in z["transitions"].as_array().unwrap().iter().zip(&transitions) {
            assert_eq!(tr["prev"].as_str().unwrap(), got.0, "{name}: transition prev row");
            assert_eq!(tr["row"].as_str().unwrap(), got.1, "{name}: transition row");
        }
        total_hours += transitions.len();
        println!("tz_sweep {name}: {} hours digest exact", 17520);
    }
    assert!(total_hours > 20, "expected many DST transitions across the zone set, got {total_hours}");
}

// Tiny ISO-UTC parser ("2026-01-01T00:00:00Z") — enough for the fixture's range endpoints.
fn chrono_millis(s: &str) -> i64 {
    let (d, t) = s.split_once('T').unwrap();
    let mut it = d.split('-').map(|x| x.parse::<i64>().unwrap());
    let (y, m, day) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
    let mut it = t.trim_end_matches('Z').split(':').map(|x| x.parse::<i64>().unwrap());
    let days = {
        let (mut y2, m2) = (y, m);
        if m2 <= 2 { y2 -= 1; }
        let era = if y2 >= 0 { y2 / 400 } else { (y2 - 399) / 400 };
        let yoe = y2 - era * 400;
        let doy = (153 * (if m2 > 2 { m2 - 3 } else { m2 + 9 }) + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146097 + doe - 719468
    };
    (days * 86400 + it.next().unwrap() * 3600 + it.next().unwrap() * 60 + it.next().unwrap()) * 1000
}
