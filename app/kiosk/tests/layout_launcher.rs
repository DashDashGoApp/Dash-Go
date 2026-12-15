// T3(C1) launcher gate: `layout::launcher` must reproduce the WebKitGTK 2.52.6 element boxes the
// R0b harness captured at 1920x1080 (fixtures/menu.json, scene `menu`, sanitized) plus live
// geometry-only captures at 2560x1440 / 1280x720 / 1024x600 / 900x540 / 800x480
// (fixtures/layout/webkit_launcher_*.json) — exact on the 1/64-px LayoutUnit grid — and the
// recorder-captured registry order (fixtures/layout/app_order.json).
//
// Display-list → geometry mapping (identified by `id`/`cls`, all box items):
//   id=applauncher  cls="app-launcher show" → scrim (#applauncher, position:fixed inset:0)
//   cls contains "app-launcher-panel"        → panel (.app-launcher-panel border box)
//   id=applauncherclose                      → close button (head col 2)
//   cls="app-launcher-tile" ×9, paint order  → tiles row-major, == availableDashboardApps() order
// The grid container and status box paint nothing (transparent) and have no display-list entry;
// they are checked structurally against the painted boxes (grid == union of tiles; tile clip ==
// panel padding box, from `overflow:hidden`).
use dashgo_kiosk::layout::launcher::{app_grid_order, layout_launcher, rect_from_display_list, LauncherGeom, RectL, LPU};
use serde_json::Value;

fn load(p: String) -> Value {
    let v: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["sanitized"], true, "fixture is not sanitized — never commit raw dumps");
    assert_eq!(v["engine"], "WebKitGTK 2.52.6");
    v
}

fn menu() -> Value {
    load(format!("{}/fixtures/menu.json", env!("CARGO_MANIFEST_DIR")))
}

fn capture(wh: &str) -> Value {
    load(format!("{}/fixtures/layout/webkit_launcher_{wh}.json", env!("CARGO_MANIFEST_DIR")))
}

fn cls_of(it: &Value) -> String { it["cls"].as_str().unwrap_or_default().to_string() }

/// Collect the launcher boxes in display-list order.
fn oracle(dl: &Value) -> (Vec<[f64; 4]>, Vec<[f64; 4]>, Vec<[f64; 4]>, Vec<[f64; 4]>, Option<[f64; 4]>) {
    let (mut scrim, mut panel, mut close, mut tiles, mut clip) = (vec![], vec![], vec![], vec![], None);
    for it in dl["items"].as_array().unwrap() {
        // R0b display lists mark boxes with k=="b"; the geometry-only captures contain boxes only.
        if it["k"].as_str().is_some_and(|k| k != "b") {
            continue;
        }
        let r: Vec<f64> = it["r"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
        let r = [r[0], r[1], r[2], r[3]];
        match it["id"].as_str().unwrap_or("") {
            "applauncher" => { scrim.push(r); continue; }
            "applauncherclose" => { close.push(r); continue; }
            _ => {}
        }
        let cls = cls_of(it);
        if cls.split_whitespace().eq(["app-launcher-panel"]) {
            panel.push(r);
        } else if cls.split_whitespace().eq(["app-launcher-tile"]) {
            tiles.push(r);
            if clip.is_none() {
                let c = it["clip"].as_array().unwrap();
                clip = Some([c[0].as_f64().unwrap(), c[1].as_f64().unwrap(), c[2].as_f64().unwrap(), c[3].as_f64().unwrap()]);
            }
        }
    }
    (scrim, panel, close, tiles, clip)
}

fn rarr(r: &[f64; 4]) -> Value {
    Value::Array(r.iter().map(|v| Value::from(*v)).collect())
}

fn want(r: &[f64; 4]) -> RectL {
    rect_from_display_list(&rarr(r))
}

/// One capture → full integer (1/64 LayoutUnit) equality for every painted launcher box.
fn replay(wh: &str, w: i64, h: i64) -> LauncherGeom {
    let dl = capture(wh);
    assert_eq!((dl["viewport"]["w"].as_i64().unwrap(), dl["viewport"]["h"].as_i64().unwrap()), (w, h));
    let (scrim, panel, close, tiles, clip) = oracle(&dl);
    assert_eq!((scrim.len(), panel.len(), close.len(), tiles.len()), (1, 1, 1, 9), "{wh}: box counts");
    let g = layout_launcher(w, h);

    let mut report = vec![];
    let mut check = |name: &str, mine: RectL, theirs: &[f64; 4]| {
        let got = [mine.x, mine.y, mine.w, mine.h];
        report.push(format!("{name:18} webkit={theirs:?}  rust(64ths)={got:?}"));
        assert_eq!(got, [want(theirs).x, want(theirs).y, want(theirs).w, want(theirs).h],
            "{wh} {name}: rust vs WebKit (LayoutUnit 1/64 px)");
    };
    check("#applauncher", g.scrim, &scrim[0]);
    check("panel", g.panel, &panel[0]);
    check("close", g.close, &close[0]);
    for (i, t) in tiles.iter().enumerate() {
        check(&format!("tile[{}]", i + 1), g.tiles[i], t);
    }
    // Structural: grid == union of painted tiles — except the documented WebKit behavior that a
    // flex-track loop can leave ≤1/64 of slack at the far edge (observed at 800x480 rows).
    assert_eq!([g.grid.x, g.grid.y], [want(&tiles[0]).x, want(&tiles[0]).y], "{wh}: grid origin");
    assert!(matches!(g.grid.right() - want(&tiles[2]).right(), 0 | 1), "{wh}: grid right");
    assert!(matches!(g.grid.bottom() - want(&tiles[8]).bottom(), 0 | 1), "{wh}: grid bottom");
    // WebKit's tile clip == panel padding box (overflow:hidden), intersected with the on-screen
    // surface at capture time: after a programmatic window resize the GTK surface can lag (at
    // 2560x1440 the clip bottom stayed at the pre-resize 1080), so the bottom edge is asserted
    // only as an upper bound. The rect equality above is unaffected.
    let c = clip.expect("{wh}: tile clip");
    let pad_box = [g.panel.x + LPU, g.panel.y + LPU, g.panel.right() - LPU, g.panel.bottom() - LPU];
    let c = c.map(|v| (v * LPU as f64).round() as i64);
    assert_eq!([c[0], c[1], c[2]], [pad_box[0], pad_box[1], pad_box[2]], "{wh}: WebKit tile clip == panel padding box (x/top/right)");
    assert!(c[3] <= pad_box[3] && c[3] >= g.grid.y, "{wh}: clip bottom {}/{} out of bounds", c[3], pad_box[3]);
    eprintln!("launcher capture @{wh}:\n{}", report.join("\n"));
    g
}

#[test]
fn launcher_geometry_matches_webkit_boxes_at_1920x1080() {
    let dl = menu();
    let (scrim, panel, close, tiles, _clip) = oracle(&dl);
    assert_eq!((scrim.len(), panel.len(), close.len(), tiles.len()), (1, 1, 1, 9));
    let g = layout_launcher(1920, 1080);

    let mut report = vec![];
    let mut check = |name: &str, mine: RectL, theirs: &[f64; 4]| {
        let got = [mine.x, mine.y, mine.w, mine.h];
        report.push(format!("{name:18} webkit={theirs:?}  rust(64ths)={got:?}  snapped={:?}",
            [mine.x, mine.y, mine.w, mine.h].map(|v| v / LPU)));
        assert_eq!(got, [want(theirs).x, want(theirs).y, want(theirs).w, want(theirs).h],
            "{name}: rust vs WebKit (LayoutUnit 1/64 px)");
    };

    check("#applauncher", g.scrim, &scrim[0]);
    check("panel", g.panel, &panel[0]);
    check("close", g.close, &close[0]);
    for (i, t) in tiles.iter().enumerate() {
        check(&format!("tile[{}]", i + 1), g.tiles[i], t);
    }

    // Integer (snapped) equality: the scrim, panel and close button are integer rects in the
    // display list AND in the model; assert that (the whole-pixel contract of the gate).
    for (name, r) in [("#applauncher", g.scrim), ("panel", g.panel), ("close", g.close)] {
        assert!(!r.has_frac(), "{name}: expected an integer snapped WebKit rect");
    }
    // Tiles are fractional in the *raw* WebKit rects (1fr tracks on a non-multiple-of-64 span:
    // 251.328125 px etc.). Their sub-pixel deltas are reported, never snapped away.
    let subpix: Vec<String> = g.tiles.iter().enumerate()
        .filter(|(_, t)| t.has_frac())
        .map(|(i, t)| format!("tile{} {:?}", i + 1, [t.x, t.y, t.w, t.h].map(|v| v % LPU)))
        .collect();
    eprintln!("launcher boxes @1920x1080:\n{}\nsub-pixel (raw, non-integer LayoutUnit): {:?}", report.join("\n"), subpix);

    assert!(g.pad == 18 * LPU && g.outer_pad == 18 * LPU && g.gap == 14 * LPU,
        "padding/gap tokens at 1920: pad={}/64 outer={}/64 gap={}/64", g.pad, g.outer_pad, g.gap);
}

#[test]
fn launcher_geometry_matches_webkit_captures_at_all_captured_viewports() {
    // The other tiers' viewports. 1280x720 also pins the oversized-panel case (704px panel in a
    // 684px scrim content box → centering offset clamps to 0, panel safe-overflows to the start).
    let mut summary = vec![];
    for (wh, w, h) in [("2560x1440", 2560i64, 1440), ("1280x720", 1280, 720),
                       ("1024x600", 1024, 600), ("900x540", 900, 540), ("800x480", 800, 480)] {
        let g = replay(wh, w, h);
        summary.push(format!("{wh}: 12/12 boxes exact (pad={} gap={} outer={})", g.pad / LPU, g.gap / LPU, g.outer_pad / LPU));
    }
    eprintln!("launcher multi-viewport replay:\n{}", summary.join("\n"));
}

#[test]
fn launcher_registry_order_replays_recorder() {
    let p = format!("{}/fixtures/layout/app_order.json", env!("CARGO_MANIFEST_DIR"));
    let f: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(f["fn"], "availableDashboardApps");
    let want = f["output"][0].as_array().unwrap();
    let mine: Vec<(&str, i32)> = app_grid_order().into_iter().collect();
    assert_eq!(mine.len(), want.len());
    for (i, w) in want.iter().enumerate() {
        assert_eq!((mine[i].0, mine[i].1), (w["id"].as_str().unwrap(), w["order"].as_i64().unwrap() as i32),
            "tile {} grid order", i + 1);
    }
}

#[test]
fn launcher_geometry_model_only_viewports_is_sane() {
    // Viewports with no committed WebKit capture: internal consistency of the layout algebra —
    // grid = union of tiles, no negative or degenerate boxes.
    for (w, h) in [(1023i64, 1366), (640, 480), (1032, 700)] {
        let g = layout_launcher(w, h);
        assert!(g.panel.w > 0 && g.panel.h > 0, "{w}x{h}: panel degenerate");
        assert!(g.grid.h > 0, "{w}x{h}: grid degenerate");
        let u = [g.tiles[0], g.tiles[2], g.tiles[6], g.tiles[8]];
        assert_eq!(g.grid.x, u[0].x);
        assert!(matches!(g.grid.right() - u[1].right(), 0 | 1), "{w}x{h}: grid right slack");
        assert!(matches!(g.grid.bottom() - u[3].bottom(), 0 | 1), "{w}x{h}: grid bottom slack");
        assert!(g.head.h >= (if h <= 660 { 46 } else { 48 }) * LPU);
        let expected_head_bottom = g.head.bottom() + if h <= 660 { 8 * LPU } else { 12 * LPU };
        assert_eq!(g.grid.y, expected_head_bottom, "{w}x{h}: head margin");
        assert!(g.tiles.iter().all(|t| t.w > 0 && t.h > 0));
        assert!(g.status.y + g.status.h <= g.panel.bottom() + LPU / 64, "{w}x{h}: status below panel");
    }
}
