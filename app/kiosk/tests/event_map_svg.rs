//! F4b gate — `/api/event-map-img` answers `image/svg+xml` (an SVG COMPOSITE of raster tiles plus
//! the marker group), and the native popup must composite it exactly as WebKitGTK 2.52.6 painted it
//! for the browser build. Without this the dev device showed `"Standard map unavailable"` on
//! every event with a location.
//!
//! Fixtures are emitted by `tools/svgmap/gen_fixture.py` — Go's own templates (`%.1f` offsets,
//! `StdEncoding` base64, `markerSVG`), synthetic solid-colour tiles, no real place or coordinate.
//! The reference PNGs are `tools/svgmap/wk_render.py` in `dg-webkit:2.52.6`, i.e. the device's own
//! engine rendering the same bytes as an `<img>`.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;

use dashgo_kiosk::data::svgmap;
use dashgo_kiosk::scene_build::MapState;
use tiny_skia::Pixmap;

/// The fixture directory. `DASHGO_SVGMAP_FIXTURES` overrides it so the SAME gate can run on the
/// device (the aarch64 test binary + a copied fixture dir) and report its own decode time.
fn fix(rel: &str) -> PathBuf {
    let dir = std::env::var("DASHGO_SVGMAP_FIXTURES")
        .unwrap_or_else(|_| format!("{}/fixtures/svgmap", env!("CARGO_MANIFEST_DIR")));
    PathBuf::from(dir).join(rel)
}
fn read(rel: &str) -> Vec<u8> { std::fs::read(fix(rel)).unwrap_or_else(|e| panic!("{}: {e}", fix(rel).display())) }
fn at(p: &Pixmap, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * p.width() + x) * 4) as usize;
    let d = p.data();
    [d[i], d[i + 1], d[i + 2], d[i + 3]]
}
fn near(got: [u8; 4], want: [u8; 3], tol: i32) -> bool {
    (0..3).all(|c| (got[c] as i32 - want[c] as i32).abs() <= tol)
}

/// `(worst per-channel diff, pixels over TOL, pixels over 8)`.
fn diff(got: &Pixmap, want: &Pixmap, tol: i32) -> (i32, usize, usize) {
    assert_eq!((got.width(), got.height()), (want.width(), want.height()), "canvas size");
    let (mut worst, mut over, mut big) = (0, 0, 0);
    for (a, b) in got.data().chunks_exact(4).zip(want.data().chunks_exact(4)) {
        let d = (0..4).map(|c| (a[c] as i32 - b[c] as i32).abs()).max().unwrap_or(0);
        worst = worst.max(d);
        if d > tol { over += 1; }
        if d > 8 { big += 1; }
    }
    (worst, over, big)
}

// ---- the synthetic fixture: grammar, tiles, background, marker ----------------------------------

/// Tile A / B / background of `evmap_520x220.svg` (the generator's colours).
const TILE_A: [u8; 3] = [0x3E, 0x6B, 0x8A];
const TILE_B: [u8; 3] = [0x7A, 0x8C, 0x3E];
const BG: [u8; 3] = [0xD9, 0xD4, 0xC8];

#[test]
fn fixture_parses_and_composites_tiles_bg_and_marker() {
    let body = read("evmap_520x220.svg");
    assert!(svgmap::is_svg(&body), "the composite is sniffed as SVG, not PNG");
    let text = std::str::from_utf8(&body).unwrap();
    let doc = svgmap::parse(text).expect("the fixture is inside the grammar");
    assert_eq!((doc.w, doc.h), (520, 220));
    assert_eq!(doc.bg, BG);
    assert_eq!(doc.tiles.len(), 2, "two tiles, one column missing (a skipped layer tile)");
    assert_eq!(doc.tiles[0].mime, "image/png");
    assert_eq!((doc.tiles[0].x, doc.tiles[0].y), (-96.0, -18.0), "offsets, not positions");
    assert_eq!(doc.marker.len(), 4, "ellipse, two path pins, circle");

    let px = svgmap::decode(&body).expect("the composite decodes");
    assert_eq!((px.width(), px.height()), (520, 220));
    // Tile A covers x 0..160 (placed at -96, 256 wide), 1:1 and clipped: exact source pixels.
    for (x, y) in [(0, 0), (159, 0), (0, 219), (159, 219)] {
        assert_eq!(at(&px, x, y), [TILE_A[0], TILE_A[1], TILE_A[2], 255], "tile A at ({x},{y})");
    }
    // The seam between A and B is at the SAME column in both tiles: 160 exactly.
    assert_eq!(at(&px, 159, 100), [TILE_A[0], TILE_A[1], TILE_A[2], 255], "left of the seam");
    assert_eq!(at(&px, 160, 100), [TILE_B[0], TILE_B[1], TILE_B[2], 255], "right of the seam");
    assert_eq!(at(&px, 415, 219), [TILE_B[0], TILE_B[1], TILE_B[2], 255], "tile B's last column");
    // The missing third column is the background `<rect>`.
    assert_eq!(at(&px, 416, 0), [BG[0], BG[1], BG[2], 255], "background right of the tiles");
    assert_eq!(at(&px, 519, 219), [BG[0], BG[1], BG[2], 255], "background in the corner");
    // Marker: white centre disc, and the ellipse shadow at 28% black over tile B (0.72 * B).
    assert_eq!(at(&px, 260, 98), [255, 255, 255, 255], "the pin's white centre");
    let shadow = [252u32, 128u32];
    let want = [0.72 * TILE_B[0] as f64, 0.72 * TILE_B[1] as f64, 0.72 * TILE_B[2] as f64];
    let got = at(&px, shadow[0], shadow[1]);
    assert!(
        near(got, [want[0].round() as u8, want[1].round() as u8, want[2].round() as u8], 2),
        "the ellipse shadow is 28% black over the tile: got {got:?}, want {want:?} +-2"
    );
}

// ---- fidelity against the WebKitGTK 2.52.6 render of the same bytes ----------------------------

/// Per-channel bar and the fraction of pixels allowed to exceed it. The marker's antialiased edges
/// (a 5 px and a 2.8 px stroke, an ellipse, a r=5.8 circle) are where the two rasterizers differ:
/// tiny-skia's stroke tessellation and WebKit's coverage AA disagree by up to a few levels on a
/// 1-px rim, so the gate is a tight per-channel bound plus a bounded fraction, exactly as a
/// raster-vs-raster comparison has to be.
const TOL: i32 = 6;
/// Measured on both fixtures: 0.159% / 0.161% of the canvas exceeds 6 levels. The bar is 0.5% so a
/// marker that went missing (its own footprint is ~1.3% of 520x220) or a body colour that moved
/// still fails, while the AA rim has room to breathe across engines.
const MAX_FRAC: f64 = 0.005;

fn gate(name: &str, tol: i32, max_frac: f64) {
    let body = read(&format!("{name}.svg"));
    let t0 = std::time::Instant::now();
    let got = svgmap::decode(&body).expect("the composite decodes");
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let want = Pixmap::decode_png(&read(&format!("{name}_ref.png"))).expect("the reference decodes");
    let (worst, over, big) = diff(&got, &want, tol);
    let total = (got.width() * got.height()) as f64;
    println!(
        "{name}: {:.0}x{:.0} worst channel diff {worst}, >{tol}: {over} ({:.4}%), >8: {big} ({:.4}%), decode {ms:.2} ms",
        got.width(), got.height(), 100.0 * over as f64 / total, 100.0 * big as f64 / total
    );
    assert!(
        over as f64 / total <= max_frac,
        "{name}: {over} of {:.0} pixels differ from the WebKit render by more than {tol} levels",
        total
    );
    // Non-vacuity in both directions: the marker's rim MUST differ a little (proving a real render
    // was compared), and it must not differ on anything like the whole pin.
    assert!(big > 20, "{name}: no antialiased rim differed at all — is the reference blank?");
    assert!(big < 600, "{name}: {big} pixels differ by more than 8 — the marker itself is wrong");
}

#[test]
fn native_composite_matches_the_webkit_reference() {
    gate("evmap_520x220", TOL, MAX_FRAC);
    gate("evmap6_520x220", TOL, MAX_FRAC);
}

/// The six-tile fixture is the shape a real 520x220 answer has: 3 columns x 2 rows, every offset
/// negative in x or y, full canvas coverage (so nothing of the background shows through).
#[test]
fn six_tile_fixture_covers_the_canvas() {
    let body = read("evmap6_520x220.svg");
    let doc = svgmap::parse(std::str::from_utf8(&body).unwrap()).expect("inside the grammar");
    assert_eq!(doc.tiles.len(), 6);
    assert_eq!(doc.bg, [0x1C, 0x24, 0x28], "the hybrid/export background");
    let px = svgmap::decode(&body).expect("decodes");
    // Row 0 sits at -150 (covers 0..106), row 1 at 106 — the horizontal seam is exact.
    assert_eq!(at(&px, 10, 105), [0x3E, 0x6B, 0x8A, 255]);
    assert_eq!(at(&px, 10, 106), [0x2F, 0x5F, 0x55, 255]);
    assert_eq!(at(&px, 519, 219), [0x5A, 0x4B, 0x8A, 255], "the far corner is tile F");
}

// ---- the gate bites: drop the tile offsets ------------------------------------------------------

/// The fixture with every `<image>` offset dropped to 0.0 — the failure a "just blit at the origin"
/// composite makes. The gate above must reject it, so this asserts the detector is not vacuous.
#[test]
fn dropping_the_tile_offsets_is_detected() {
    let text = String::from_utf8(read("evmap_520x220.svg")).unwrap();
    let broken = text
        .replace("x=\"-96.0\" y=\"-18.0\"", "x=\"0.0\" y=\"0.0\"")
        .replace("x=\"160.0\" y=\"-18.0\"", "x=\"0.0\" y=\"0.0\"");
    assert_ne!(broken, text, "the mutation changed the document");
    let good = svgmap::decode(text.as_bytes()).expect("the fixture decodes");
    let bad = svgmap::decode(broken.as_bytes()).expect("the mutated document still decodes");
    // Tile B (painted second) now covers the origin, so tile A's area is gone.
    assert_eq!(at(&good, 100, 100), [TILE_A[0], TILE_A[1], TILE_A[2], 255]);
    assert_eq!(at(&bad, 100, 100), [TILE_B[0], TILE_B[1], TILE_B[2], 255], "offsets ignored => B at the origin");
    let (_, over, _) = diff(&bad, &good, TOL);
    assert!(over > 20_000, "an offset-less composite differs on tens of thousands of pixels, got {over}");
}

// ---- what the reader refuses (each refusal = today's "map unavailable") -------------------------

#[test]
fn the_grammar_refuses_what_the_server_never_sends() {
    let text = String::from_utf8(read("evmap_520x220.svg")).unwrap();
    let cases: [(&str, String); 6] = [
        ("an unknown element", text.replace("<circle ", "<rect width=\"100%\" height=\"100%\" fill=\"#000000\"/><circle ")),
        ("a comment", text.replacen("<rect ", "<!-- hi --><rect ", 1)),
        ("an rgb() colour", text.replacen("fill=\"#d9d4c8\"", "fill=\"rgb(1,2,3)\"", 1)),
        ("a viewBox that disagrees", text.replacen("viewBox=\"0 0 520 220\"", "viewBox=\"0 0 520 221\"", 1)),
        ("a scaled image", text.replacen("width=\"256\" height=\"256\"", "width=\"128\" height=\"128\"", 1)),
        ("a non-raster mime", text.replacen("data:image/png;base64", "data:image/gif;base64", 1)),
    ];
    for (what, body) in cases {
        assert!(svgmap::decode(body.as_bytes()).is_err(), "{what} must be refused");
    }
    // A path command outside the pin's M/C/Z is refused too.
    let curvy = text.replacen(" C 242.0 102.0", " L 242.0 102.0", 1);
    assert!(svgmap::decode(curvy.as_bytes()).is_err(), "a line command must be refused");
}

/// A JPEG/WebP tile cannot be decoded with the crates the kiosk links (only PNG, via `tiny-skia`),
/// so it is skipped and the background shows where it would have been — documented, not silent.
#[test]
fn a_jpeg_tile_leaves_the_background() {
    let text = String::from_utf8(read("evmap_520x220.svg")).unwrap();
    let jpeg = text.replacen("data:image/png;base64", "data:image/jpeg;base64", 1);
    let px = svgmap::decode(jpeg.as_bytes()).expect("a jpeg tile is tolerated, not fatal");
    assert_eq!(at(&px, 10, 10), [BG[0], BG[1], BG[2], 255], "tile A's area is now background");
    assert_eq!(at(&px, 200, 10), [TILE_B[0], TILE_B[1], TILE_B[2], 255], "tile B still paints");
}

/// A PNG answer (the `staticmap.openstreetmap.de` provider still sends one) keeps the old path.
#[test]
fn a_png_answer_still_decodes() {
    let doc = svgmap::parse(std::str::from_utf8(&read("evmap_520x220.svg")).unwrap()).unwrap();
    let png = Pixmap::decode_png(&doc.tiles[0].data).unwrap().encode_png().unwrap();
    let px = svgmap::decode(&png).expect("a PNG body is passed through");
    assert_eq!((px.width(), px.height()), (256, 256));
}

// ---- the live half: `evmap::fetch` against a loopback stub serving `image/svg+xml` -------------

/// Answers the metadata read, then the tile read with `(content type, body)`, recording each
/// request line verbatim.
fn stub(meta: &str, tile: Option<(&'static str, Vec<u8>)>) -> (u16, std::sync::mpsc::Receiver<String>) {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind loopback stub");
    let port = l.local_addr().unwrap().port();
    let (tx, rx) = std::sync::mpsc::channel();
    let meta = meta.to_string();
    std::thread::spawn(move || {
        for n in 0..2 {
            let Ok((mut s, _)) = l.accept() else { return };
            let mut buf = [0u8; 2048];
            let k = s.read(&mut buf).unwrap_or(0);
            let head = String::from_utf8_lossy(&buf[..k]).to_string();
            let _ = tx.send(head.lines().next().unwrap_or("").to_string());
            if n == 0 {
                let body = meta.as_bytes();
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
                let _ = s.write_all(body);
            } else if let Some((ct, t)) = &tile {
                let _ = s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: {ct}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", t.len()).as_bytes());
                let _ = s.write_all(t);
            } else {
                let _ = s.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        }
    });
    (port, rx)
}

/// `evmap::use_port` is process-global; the two stub tests in this file serialize on this lock.
static PORT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn fetch_renders_the_svg_composite_into_a_ready_map() {
    let _serial = PORT_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let meta = r#"{"ok":true,"label":"Sample Hall","lat":44.977752,"lon":-93.265014,"defaultZoom":15,"defaultStyle":"standard"}"#;
    let (port, rx) = stub(meta, Some(("image/svg+xml", read("evmap_520x220.svg"))));
    dashgo_kiosk::kiosk::evmap::use_port(Some(port));
    let state = dashgo_kiosk::kiosk::evmap::fetch("Sample Hall");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map?q=Sample%20Hall HTTP/1.1");
    assert_eq!(rx.recv().unwrap(), "GET /api/event-map-img?lat=44.977752&lon=-93.265014&z=15&style=standard HTTP/1.1");
    match state {
        MapState::Ready(r) => {
            let px = r.img.expect("the SVG composite decodes into a paintable pixmap");
            assert_eq!((px.width(), px.height()), (520, 220), "the server's own stage size");
            assert_eq!(at(&px, 260, 98), [255, 255, 255, 255], "the marker painted");
        }
        _ => panic!("expected a ready map"),
    }
    dashgo_kiosk::kiosk::evmap::use_port(None);

    // A composite the reader refuses is `img.onerror`: the map block still paints, with its message.
    let (port, _rx) = stub(meta, Some(("image/svg+xml", b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>".to_vec())));
    dashgo_kiosk::kiosk::evmap::use_port(Some(port));
    match dashgo_kiosk::kiosk::evmap::fetch("Sample Hall") {
        MapState::Ready(r) => {
            assert!(r.img.is_none());
            assert_eq!(r.msg, "Standard map unavailable");
        }
        _ => panic!("expected a ready (failed-image) map"),
    }
    dashgo_kiosk::kiosk::evmap::use_port(None);
}
