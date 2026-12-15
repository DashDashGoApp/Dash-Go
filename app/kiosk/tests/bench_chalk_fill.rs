//! OT8-2 — the chalkboard Fill budget: the mask cells a fill may raster, and the cost of one fill
//! at the LARGEST shipped board.
//!
//! 1.5.26 refused the fill when `floodFillSpans`' mask exceeded 480,000 cells
//! (`chalkboard.js:105-106`). At the largest shipped viewport the kiosk's own board is 1882x907
//! (`scene_build::chalk_layout::geom(1920, 1080)`), and the Balanced `fillScale()` 0.56 rasterises a
//! 1054x508 = 535,432-cell mask — over that cap, so Fill only ever worked on the Lite tier (whose
//! 0.28 scale made a 134k-cell mask). D51: 1.5.26 quirks are FIXED and no functionality is lost, so
//! `FILL_MAX_CELLS` covers the largest board.
//!
//! The gate below is arithmetic (it runs everywhere, fonts or not); the `#[ignore]` bench measures
//! one fill on the device in the same binary:
//!
//! ```text
//! cargo test --release --target aarch64-unknown-linux-musl --test bench_chalk_fill --no-run
//! scp target/aarch64-unknown-linux-musl/release/deps/bench_chalk_fill-* dev:/tmp/ot8/bench
//! ssh dev /tmp/ot8/bench --ignored --nocapture
//! ```
use dashgo_kiosk::kiosk::apps::chalk::Stroke;
use dashgo_kiosk::kiosk::apps::chalk::tools::{flood_spans, FILL_MAX_CELLS, FILL_MAX_SPANS};

/// The mask grid `flood_spans` would allocate for `(w, h)` at `scale` — the number the old 480,000
/// cap was compared against.
fn cells(w: f64, h: f64, scale: f64) -> usize {
    ((w * scale).round() as usize).max(1) * ((h * scale).round() as usize).max(1)
}

/// The two shipped boards, with the `fillScale()` each one resolves: `area > 1,800,000` -> 0.46
/// else 0.56 (`chalk_tools::fill_scale`, `chalkboard.js:102`). At 1920x1080 the chalk panel's board
/// is 1882x907; at 1024x600 it is 1002x470 (`chalk_layout::geom`, `#chalkboard{inset:0;padding:18px}`
/// + head + foot, `:2-9`).
const BOARDS: [(&str, f64, f64, f64); 2] = [("1920x1080", 1882.0, 907.0, 0.56), ("1024x600", 1002.0, 470.0, 0.56)];

#[test]
fn the_fill_budget_covers_every_shipped_board() {
    for (vp, w, h, scale) in BOARDS {
        let n = cells(w, h, scale);
        assert!(n <= FILL_MAX_CELLS, "{vp}: a {w}x{h} board at scale {scale} needs {n} mask cells, cap {}", FILL_MAX_CELLS);
        println!("{vp}: board {w}x{h} scale {scale} -> {n} mask cells (cap {}, headroom {})", FILL_MAX_CELLS, FILL_MAX_CELLS - n);
    }
    // 1920x1080 is the LARGEST shipped board and it is the one 1.5.26's 480,000-cell cap refused:
    // the budget must cover it with headroom, or nothing changed.
    let largest = cells(1882.0, 907.0, 0.56);
    assert_eq!(largest, 1054 * 508, "the measured mask is 1054x508");
    assert!(largest > 480_000, "and it is over the retired cap ({largest})");
    assert!(largest < FILL_MAX_CELLS, "which the new budget funds");
}

/// A drawn square of side `s`, as the loop records a marker stroke: the mask's blocking geometry.
fn square(board: [f64; 4], s: f64) -> Stroke {
    let (x0, y0) = (board[0] + 300.0, board[1] + 200.0);
    Stroke {
        id: 1, tool: "marker".into(), color: "#e8e8ea".into(), w: 3.0,
        pts: vec![[x0, y0], [x0 + s, y0], [x0 + s, y0 + s], [x0, y0 + s], [x0, y0]],
        persistent: false, created_at: 0, expires_at: 0, spans: Vec::new(), opacity: None,
    }
}

/// One fill of a 240 px square inside a `w x h` board, at `scale`. Returns `(ms, cells, bytes)`:
/// `bytes` is the transient the mask costs — the RGBA pixmap (4 B/cell) plus the `seen` map (1 B/cell),
/// and the BFS queue holds at most one `usize` per visited cell (8 B), i.e. 13 B/cell at worst.
fn one_fill(w: f64, h: f64, scale: f64) -> (f64, usize, usize) {
    let board = [0.0, 0.0, w, h];
    let st = [square(board, 240.0)];
    let seed = [board[0] + 420.0, board[1] + 320.0]; // inside the square, off the ink
    let t = std::time::Instant::now();
    let spans = flood_spans(&st, seed, w, h, scale, false).expect("the largest board fills");
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let n = cells(w, h, scale);
    (ms, n, n * 13)
}

#[test]
#[ignore = "OT8-2 device bench: run the cross-built binary on the dev device"]
fn fill_bench_largest_board() {
    let rounds: usize = std::env::var("DASHGO_BENCH_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(5);
    for (vp, w, h, scale) in BOARDS {
        let mut v = Vec::new();
        for _ in 0..rounds {
            v.push(one_fill(w, h, scale).0);
        }
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let (p50, p95) = (v[v.len() / 2], v[(v.len() * 95 / 100).min(v.len() - 1)]);
        let (_, n, bytes) = one_fill(w, h, scale);
        println!("FILL {vp} board {w}x{h} scale {scale}: {} mask cells, ~{} KiB transient | p50 {p50:.1} ms p95 {p95:.1} ms over {rounds} rounds",
            n, bytes / 1024);
        assert!(n <= FILL_MAX_CELLS);
        assert!(FILL_MAX_SPANS >= 980, "the span reducer still caps at 980");
    }
}
