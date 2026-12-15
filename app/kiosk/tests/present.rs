// Present-path correctness (T1 chunk 2): the bytes put to X for a damage rect must be exactly
// (B, G, R, 0) of the premultiplied-RGBA pixmap, and survive a real server round trip:
// put -> GetImage on Xvfb must return the same BGRX bytes.
use std::path::Path;
use std::process::{Child, Command, Stdio};

use dashgo_kiosk::x11;
use tiny_skia::Pixmap;
use x11rb::protocol::xproto::{get_image, ImageFormat};

fn pm_fill(pm: &mut Pixmap) {
    let (w, h) = (pm.width() as usize, pm.height() as usize);
    let d = pm.data_mut();
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) * 4;
            // premultiplied with alpha != 255 in parts: swizzle must drop alpha, never premultiply again
            d[i] = (x * 7 + y * 13) as u8;
            d[i + 1] = (x * 31 + y * 5) as u8;
            d[i + 2] = (x * 11 + y * 17) as u8;
            d[i + 3] = (x * 23 + y * 101) as u8;
        }
    }
}

#[test]
fn swizzle_rect_is_exact_bgrx() {
    let (w, h) = (37usize, 21); // odd width/height: exercise unaligned row starts
    let mut pm = Pixmap::new(w as u32, h as u32).unwrap();
    pm_fill(&mut pm);
    let (x0, y0, x1, y1) = (3, 2, 30, 19);
    let stride = (w + 9) * 4; // dst rows wider than src: stride handling
    let mut dst = vec![0xA5u8; stride * h];
    x11::swizzle_rect(&pm, &mut dst, stride, x0, y0, x1, y1);
    for y in 0..h {
        for x in 0..w {
            let (si, di) = ((y * w + x) * 4, y * stride + x * 4);
            if x0 <= x && x < x1 && y0 <= y && y < y1 {
                assert_eq!(&dst[di..di + 4], &[pm.data()[si + 2], pm.data()[si + 1], pm.data()[si], 0],
                    "pixel ({x},{y}) must be exactly B,G,R,0 of the premultiplied RGBA source");
            } else {
                assert!(dst[di..di + 4].iter().all(|&b| b == 0xA5), "pixel ({x},{y}) outside the rect must be untouched");
            }
        }
    }
}

/// Spawn a private Xvfb, put a damage rect of a pixmap, GetImage it back: byte-exact round trip.
/// Skips (not fails) when Xvfb is unavailable.
#[test]
fn putimage_roundtrip_on_xvfb() {
    let mut port = 47u16;
    while port > 40 && Path::new(&format!("/tmp/.X11-unix/X{port}")).exists() { port -= 1; }
    if Path::new(&format!("/tmp/.X11-unix/X{port}")).exists() {
        eprintln!("SKIP: no free Xvfb display in :40..:47");
        return;
    }
    let mut xvfb: Child = match Command::new("Xvfb")
        .args([format!(":{port}"), "-screen".into(), "0".into(), "800x600x24".into(), "-nolisten".into(), "tcp".into()])
        .stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => { eprintln!("SKIP: Xvfb unavailable ({e})"); return }
    };
    let sock = format!("/tmp/.X11-unix/X{port}");
    let start = std::time::Instant::now();
    while !Path::new(&sock).exists() {
        if start.elapsed().as_secs() > 10 {
            let _ = xvfb.kill();
            panic!("Xvfb :{port} did not come up");
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }

    run_roundtrip(&format!(":{port}"));

    let _ = xvfb.kill();
    let _ = xvfb.wait();
}

fn run_roundtrip(dpy: &str) {
    let mut x = x11::open_x11_on(Some(dpy), true); // mapped: this private Xvfb has no kiosk to disturb
    // FX41 (R15): the PutImage staging canvas is LAZY. Opening the connection (and attaching SHM when
    // the server has it) must not allocate it — the base allocated the whole screen's worth eagerly.
    assert_eq!(x11::staging_bytes(&x), 0, "opening the X connection must not allocate the PutImage staging canvas");
    x11::shm_attach(&mut x); // exercises the SHM path when the server has MIT-SHM, else PutImage
    assert_eq!(x11::staging_bytes(&x), 0, "attaching MIT-SHM must not allocate the PutImage staging canvas");
    // present()'s contract: pm covers the screen (source coords == window coords); present one
    // damage rect of it. Odd offsets: unaligned ZPixmap rows both directions.
    let mut pm = Pixmap::new(x.root_w as u32, x.root_h as u32).unwrap();
    pm_fill(&mut pm);
    let (rx, ry, rw, rh) = (5i16, 7i16, 64u16, 32u16);
    x11::present(&mut x, &pm, rx as i32, ry as i32, (rx as i32) + rw as i32, (ry as i32) + rh as i32);
    // Only a fallback present may have allocated staging, and then only the screen's worth.
    let staged = x11::staging_bytes(&x);
    assert!(staged == 0 || staged >= x.root_w as usize * x.root_h as usize * 4, "staging canvas is {staged} bytes");
    let img = get_image(&x.conn, ImageFormat::Z_PIXMAP, x.win, rx, ry, rw, rh, u32::MAX).unwrap().reply().unwrap();
    assert_eq!(img.depth, 24);
    // ZPixmap depth 24 on a little-endian server: 4 bytes per pixel, rows padded to 32-bit
    // (width 64: 256 B/row, exactly the 24/32 bpp stride; the wire reply carries no stride field)
    let stride = rw as usize * 4;
    assert_eq!(img.data.len(), (rw as usize * rh as usize) * 4);
    let src = pm.data();
    let pw = x.root_w as usize;
    for y in 0..rh as usize {
        for xx in 0..rw as usize {
            let (si, di) = (((ry as usize + y) * pw + rx as usize + xx) * 4, y * stride + xx * 4);
            let want = [src[si + 2], src[si + 1], src[si]];
            assert_eq!(&img.data[di..di + 3], &want[..], "GetImage pixel ({xx},{y}) must read back the BGR the swizzle put");
            assert_eq!(img.data[di + 3], 0, "padding byte of pixel ({xx},{y}) must be 0");
        }
    }
}
