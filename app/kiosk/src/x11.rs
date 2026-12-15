// x11 — pure-Rust X11 client (x11rb RustConnection; never enable `allow-unsafe-code`, it pulls libxcb).
// Fullscreen override-redirect window, MIT-SHM (fd passing, SHM >= 1.2) with plain PutImage fallback, XI2 touch select.
use std::ffi::CString;
use std::os::unix::io::{FromRawFd, OwnedFd};

const SEG_PREFIX: &str = "dashgo-kiosk-";
const SHM_DIR: &str = "/dev/shm";

use tiny_skia::Pixmap;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::shm::ConnectionExt as _;
use x11rb::protocol::xproto::*;

#[path = "x11_shift.rs"]
mod shift; // FX101: the burn-in shift folded into the present swizzle
pub use shift::{has_shm, present_shifted_checked, swizzle_shifted};

pub struct X11 {
    pub conn: x11rb::rust_connection::RustConnection,
    pub win: Window,
    gc: Gcontext,
    pub root_w: u16,
    pub root_h: u16,
    shm: Option<Shm>,
    /// staging for the plain-PutImage fallback — allocated by its FIRST use (FX41/R15: eager, every
    /// kiosk paid its 8.3 MB at 1920x1080 even when MIT-SHM carried every present)
    canvas: Vec<u8>,
}

struct Shm { seg: u32, inner: ShmSeg }


pub fn open_x11(visible: bool) -> X11 { open_x11_on(None, visible) }

/// `open_x11` with an explicit display (None = $DISPLAY), e.g. Some(":47") for the Xvfb test.
pub fn open_x11_on(dpy: Option<&str>, visible: bool) -> X11 {
    let (conn, screen_num) = x11rb::connect(dpy).expect("connect (DISPLAY/XAUTHORITY?)");
    let screen = &conn.setup().roots[screen_num];
    let (root_w, root_h) = (screen.width_in_pixels, screen.height_in_pixels);
    assert_eq!(screen.root_depth, 24, "root depth must be 24 for the XRGB32 path");
    let visual = screen.allowed_depths.iter()
        .find(|d| d.depth == 24).and_then(|d| d.visuals.first().map(|v| v.visual_id))
        .expect("depth-24 visual");
    let win = conn.generate_id().unwrap();
    let values = CreateWindowAux::new()
        .background_pixmap(BackPixmap::PARENT_RELATIVE)
        .override_redirect(1)
        .event_mask(EventMask::EXPOSURE);
    conn.create_window(24, win, screen.root, 0, 0, root_w, root_h, 0,
                       WindowClass::INPUT_OUTPUT, visual, &values).unwrap();
    let gc = conn.generate_id().unwrap();
    conn.create_gc(gc, win, &CreateGCAux::new().graphics_exposures(0)).unwrap();
    if visible {
        conn.map_window(win).unwrap();
        conn.configure_window(win, &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE)).unwrap();
    }
    X11 { conn, win, gc, root_w, root_h, shm: None, canvas: Vec::new() }
}


/// Reclaim the POSIX shm segments a previous kiosk run stranded in /dev/shm.
/// Returns how many it removed. Only our own uid's files, only the exact `dashgo-kiosk-<pid>`
/// shape, and never a pid that is still alive.
pub fn sweep_stale_segments() -> usize {
    use std::os::unix::fs::MetadataExt as _;
    let mut swept = 0usize;
    let me = std::process::id();
    let Ok(rd) = std::fs::read_dir(SHM_DIR) else { return 0 };
    for entry in rd.flatten() {
        let name = entry.file_name();
        let text = name.to_string_lossy();
        let Some(rest) = text.strip_prefix(SEG_PREFIX) else { continue };
        let Ok(pid) = rest.parse::<u32>() else { continue };
        if pid == 0 || pid == me { continue; }
        let Ok(md) = entry.metadata() else { continue };
        if md.uid() != unsafe { libc::geteuid() } { continue; }
        if unsafe { libc::kill(pid as libc::pid_t, 0) } == 0 { continue; } // alive: never touch it
        if std::fs::remove_file(entry.path()).is_ok() { swept += 1; }
    }
    swept
}

/// One POSIX shm segment: mapped RW and ALREADY UNLINKED from /dev/shm.
///
/// Unlinking right after the map is the leak fix. On Linux the object lives as long as any fd
/// references it (ours, and the X server's once `attach_fd` has the fd), so a kiosk stopped by a
/// signal — which never runs `Drop` — cannot strand it. Stranded segments are what filled
/// the dev device's 232 MB `/dev/shm`: after ~28 restarts the next `ftruncate` still succeeded and the
/// first write through the mmap faulted as SIGBUS (rc=135 -> kiosk.sh falls back to web).
///
/// A size the shm tmpfs cannot back is refused HERE: `ftruncate` happily truncates past a full
/// tmpfs and the failure only appears as an uncatchable SIGBUS later, so the caller must be able
/// to fall back to plain PutImage instead of presenting a mapping that will fault.
pub fn shm_segment(seg_bytes: usize) -> Result<ShmSeg, String> {
    if seg_bytes == 0 { return Err("zero-length segment".to_string()); }
    if let Some(free) = shm_free_bytes()
        && (free as usize) < seg_bytes {
            return Err(format!("only {free} free bytes in {SHM_DIR}, need {seg_bytes}"));
        }
    let name = CString::new(format!("/{SEG_PREFIX}{}", std::process::id())).unwrap();
    unsafe { libc::shm_unlink(name.as_ptr()) };
    let fd = unsafe { libc::shm_open(name.as_ptr(), libc::O_RDWR | libc::O_CREAT | libc::O_EXCL, 0o600) };
    if fd < 0 { return Err(format!("shm_open: {}", std::io::Error::last_os_error())); }
    let owned = unsafe { OwnedFd::from_raw_fd(fd) };
    if unsafe { libc::ftruncate(fd, seg_bytes as libc::off_t) } != 0 {
        let e = std::io::Error::last_os_error();
        unsafe { libc::shm_unlink(name.as_ptr()) };
        return Err(format!("ftruncate: {e}"));
    }
    // Probe the LAST page through the fd: a write() reports a full tmpfs as ENOSPC, where the same
    // shortage through the mmap is a SIGBUS. This is what turns the device failure into a fallback.
    if unsafe { libc::pwrite(fd, b"\0".as_ptr() as *const libc::c_void, 1, (seg_bytes - 1) as libc::off_t) } != 1 {
        let e = std::io::Error::last_os_error();
        unsafe { libc::shm_unlink(name.as_ptr()) };
        return Err(format!("segment not backed ({seg_bytes} bytes): pwrite: {e}"));
    }
    let ptr = unsafe {
        libc::mmap(std::ptr::null_mut(), seg_bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, 0)
    };
    if ptr == libc::MAP_FAILED {
        let e = std::io::Error::last_os_error();
        unsafe { libc::shm_unlink(name.as_ptr()) };
        return Err(format!("mmap: {e}"));
    }
    unsafe { libc::shm_unlink(name.as_ptr()) }; // unlinked-after-attach: nothing can strand it now
    Ok(ShmSeg { _fd: owned, ptr: ptr as *mut u8, len: seg_bytes })
}

pub fn shm_free_bytes() -> Option<u64> {
    let mut st = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    let dir = CString::new(SHM_DIR).unwrap();
    if unsafe { libc::statvfs(dir.as_ptr(), st.as_mut_ptr()) } != 0 { return None; }
    let st = unsafe { st.assume_init() };
    // `f_frsize` is `c_ulong`: 32-bit on i686/armv7/armv6, where `f_bavail * f_frsize` does not
    // type-check. Widen both so every release target builds the same expression.
    #[allow(clippy::useless_conversion)]
    Some(u64::from(st.f_bavail).saturating_mul(u64::from(st.f_frsize)))
}

pub struct ShmSeg {
    _fd: OwnedFd,
    pub ptr: *mut u8,
    pub len: usize,
}

impl Drop for ShmSeg {
    fn drop(&mut self) { unsafe { libc::munmap(self.ptr as *mut _, self.len); } }
}

pub fn shm_attach(x: &mut X11) {
    use x11rb::protocol::shm;
    // FX28: the mount path takes NO unwrap on the connection — a server that dies between
    // `open_x11` and here must fall back (or, later, present as a clean exit 0), never panic.
    match x.conn.extension_information(shm::X11_EXTENSION_NAME) {
        Ok(Some(_)) => {}
        Ok(None) => { eprintln!("MIT-SHM absent — plain PutImage fallback"); return; }
        Err(e) => { eprintln!("MIT-SHM extension query failed ({e}) — plain PutImage fallback"); return; }
    }
    let info = match shm::query_version(&x.conn) {
        Ok(c) => match c.reply() { Ok(r) => r, Err(e) => { eprintln!("MIT-SHM version reply failed ({e}) — plain PutImage fallback"); return; } },
        Err(e) => { eprintln!("MIT-SHM version query failed ({e}) — plain PutImage fallback"); return; }
    };
    if info.major_version < 1 || (info.major_version == 1 && info.minor_version < 2) {
        eprintln!("MIT-SHM {}.{} lacks fd passing — plain PutImage fallback", info.major_version, info.minor_version);
        return;
    }
    let swept = sweep_stale_segments();
    if swept > 0 { eprintln!("MIT-SHM: reclaimed {swept} segment(s) stranded by a killed run"); }
    let seg_bytes = (x.root_w as usize * 4) * x.root_h as usize;
    let inner = match shm_segment(seg_bytes) {
        Ok(s) => s,
        Err(why) => { eprintln!("MIT-SHM segment unavailable ({why}) — plain PutImage fallback"); return; }
    };
    let seg = match x.conn.generate_id() { Ok(id) => id, Err(e) => { eprintln!("MIT-SHM id allocation failed ({e}) — plain PutImage fallback"); return; } };
    let fd = match inner._fd.try_clone() {
        Ok(f) => f,
        Err(e) => { eprintln!("MIT-SHM fd clone failed ({e}) — plain PutImage fallback"); return; }
    };
    if let Err(e) = shm::attach_fd(&x.conn, seg, fd, false) {
        eprintln!("MIT-SHM attach_fd failed ({e}) — plain PutImage fallback");
        return;
    }
    x.shm = Some(Shm { seg, inner });
    eprintln!("MIT-SHM attached via fd: seg={seg} {seg_bytes} bytes (unlinked after attach)");
}

/// Swizzle premultiplied-RGBA rows [x0,x1) x [y0,y1) of `pm` into a BGRX32 `dst` with `dst_stride`-byte
/// rows: the exact (B, G, R, 0) bytes a depth-24 little-endian ZPixmap needs (alpha dropped: opaque page).
///
/// FX46 vectorised this by hand (a 16-byte NEON group per step) because rustc emits no SLP or
/// loop-vectorised code under the release profile's `lto = true`. FX54 tried `lto = false` on the
/// strength of that asm count; a four-round interleaved A/B on the device reversed the verdict (see
/// `swizzle_row`), so the profile kept LTO and the hand loop came back.
pub fn swizzle_rect(pm: &Pixmap, dst: &mut [u8], dst_stride: usize, x0: usize, y0: usize, x1: usize, y1: usize) {
    let pw = pm.width() as usize;
    let src = pm.data();
    for y in y0..y1 {
        let (so, do_, w) = ((y * pw + x0) * 4, y * dst_stride + x0 * 4, (x1 - x0) * 4);
        let (s, d) = (&src[so..so + w], &mut dst[do_..do_ + w]);
        swizzle_row(s, d);
    }
}

/// Bytes + zeros of one row: `d.len() == s.len()`, both multiples of 4.
///
/// The aarch64 arm is a hand-written NEON group loop: under `lto = true` this rustc's pass pipeline
/// has no SLP and no loop vectoriser, so the plain word body stays scalar (~4 instructions a pixel,
/// with one `ldr`/`rev`/`ushr`/`str` and a byte-copy per pixel). The group loop is 8 instructions
/// per 16 bytes.
///
/// FX54 measured the other way — `lto = false` lets the compiler vectorise the word body to
/// `ldp q0,q1 / rev32 ×2 / ushr ×2 / stp q0,q1` (10 per 32 bytes) and costs 1.6% of binary size —
/// and switched the profile. A four-round interleaved A/B on the dev device then showed it is
/// 1-3% SLOWER with LTO off on every surface (full paint 61.9 -> 61.2 ms, 8-band repaint 14.84 ->
/// 14.64 ms, chalkboard full paint 330.6 -> 319.9 ms; LTO ON wins each): fat LTO's cross-crate
/// inlining is worth more to the Pi than the auto-vectorisation it suppresses. The profile keeps
/// `lto = true` and this kernel keeps its intrinsics.
/// `swizzle_matches_the_byte_definition_at_every_width` pins the (B, G, R, 0) bytes either way.
#[inline(always)]
fn swizzle_row(s: &[u8], d: &mut [u8]) {
    debug_assert_eq!(s.len(), d.len());
    debug_assert!(s.len().is_multiple_of(4));
    #[cfg(target_arch = "aarch64")]
    {
        // SAFETY: `i + 16 <= n == s.len() == d.len()`, so both 16-byte accesses stay in their slice.
        unsafe {
            use core::arch::aarch64::*;
            let n = s.len();
            let (sp, dp) = (s.as_ptr(), d.as_mut_ptr());
            let mut i = 0;
            while i + 16 <= n {
                let v = vld1q_u8(sp.add(i));
                // per 32-bit lane RGBA -> ABGR (byte reverse) -> >>8 -> 00RRGGBB -> bytes B,G,R,0
                let sh = vshrq_n_u32(vreinterpretq_u32_u8(vrev32q_u8(v)), 8);
                vst1q_u8(dp.add(i), vreinterpretq_u8_u32(sh));
                i += 16;
            }
            while i + 4 <= n {
                let px = u32::from_ne_bytes([s[i], s[i + 1], s[i + 2], s[i + 3]]);
                d[i..i + 4].copy_from_slice(&(px.swap_bytes() >> 8).to_ne_bytes());
                i += 4;
            }
        }
        return;
    }
    #[cfg(not(target_arch = "aarch64"))]
    for (s, d) in s.chunks_exact(4).zip(d.chunks_exact_mut(4)) {
        let px = u32::from_ne_bytes([s[0], s[1], s[2], s[3]]);
        d.copy_from_slice(&(px.swap_bytes() >> 8).to_ne_bytes());
    }
}

/// Present the damage rect [x0,y0,x1,y1) of a premultiplied-RGBA pixmap (opaque page => straight RGB) as XRGB32.
///
/// FX28: returns `false` when the X connection went AWAY during the present (the server exited
/// between the input pump and this call, or the socket died). That is a NORMAL end — FX7 made a
/// lost X exit 0 through `Host::alive()` — so the reply is reported, never `unwrap()`ed into a
/// panic that would kill the kiosk on every session teardown.
pub fn present_checked(x: &mut X11, pm: &Pixmap, x0: i32, y0: i32, x1: i32, y1: i32) -> bool {
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let (x1, y1) = (x1.min(pw).min(x.root_w as i32), y1.min(ph).min(x.root_h as i32));
    let (x0, y0) = (x0.max(0), y0.max(0));
    if x1 <= x0 || y1 <= y0 { return true; }
    let (x0, y0) = (x0 as usize, y0 as usize);
    let (sx1, sy1) = (x1 as usize, y1 as usize);
    let stride = x.root_w as usize * 4;
    let (w, h) = ((x1 - x0 as i32) as u16, (y1 - y0 as i32) as u16);
    match &x.shm {
        Some(s) => {
            swizzle_rect(pm, unsafe { std::slice::from_raw_parts_mut(s.inner.ptr, s.inner.len) }, stride, x0, y0, sx1, sy1);
            let fmt: u8 = ImageFormat::Z_PIXMAP.into();
            x.conn.shm_put_image(x.win, x.gc, x.root_w, x.root_h, x0 as u16, y0 as u16, w, h,
                x0 as i16, y0 as i16, 24, fmt, false, s.seg, 0).is_ok()
        }
        None => {
            let mut c = std::mem::take(&mut x.canvas);
            stage_rows(&mut c, pm, stride, x0, y0, sx1, sy1);
            let mut tight = Vec::with_capacity(w as usize * h as usize * 4);
            for y in y0..sy1 { let o = y * stride + x0 * 4; tight.extend_from_slice(&c[o..o + w as usize * 4]); }
            let ok = put_image(&x.conn, ImageFormat::Z_PIXMAP, x.win, x.gc, w, h, x0 as i16, y0 as i16, 0, 24, &tight).is_ok();
            x.canvas = c;
            ok
        }
    }
}

/// The one-shot presenters (`bench`, the status page, still-capture evidence) have no loop to
/// leave: a lost connection is theirs to ignore, so the report is dropped here.
pub fn present(x: &mut X11, pm: &Pixmap, x0: i32, y0: i32, x1: i32, y1: i32) {
    let _ = present_checked(x, pm, x0, y0, x1, y1);
}


/// Grow `canvas` to a screen's worth of BGRX rows and swizzle rows [y0,y1) x [x0,x1) of `pm` into it.
/// FX41 (R15): the buffer is allocated HERE, by the first PutImage present — a fresh `vec![0; n]` and
/// a reused one are both zero-filled where the swizzle has not written (the readback copies only the
/// presented rows), so the bytes presented are identical; a machine where MIT-SHM attaches — the
/// kiosk's normal case — never pays the ~8.3 MB at 1920x1080.
fn stage_rows(canvas: &mut Vec<u8>, pm: &Pixmap, stride: usize, x0: usize, y0: usize, x1: usize, y1: usize) {
    let need = stride * pm.height() as usize;
    if canvas.len() < need { *canvas = vec![0u8; need]; }
    swizzle_rect(pm, canvas, stride, x0, y0, x1, y1);
}

/// Bytes the PutImage fallback's staging canvas currently holds (0 until the first fallback present).
pub fn staging_bytes(x: &X11) -> usize { x.canvas.len() }

pub fn xi2_probe(x: &X11) {
    use x11rb::protocol::xinput;
    if x.conn.extension_information(xinput::X11_EXTENSION_NAME).unwrap().is_none() {
        println!("XI2\tabsent");
        return;
    }
    // touch mask on the window (all master devices); bits per XI2 wire spec
    const M: u32 = (1 << 18) | (1 << 19) | (1 << 20) | (1 << 21); // TouchBegin|Update|End|Ownership
    let em = xinput::EventMask { deviceid: 0x100 /* XIAllMasterDevices */, mask: vec![xinput::XIEventMask::from(M)] };
    match xinput::xi_select_events(&x.conn, x.win, &[em]) {
        Ok(_) => println!("XI2\tselect_sent\tXIAllMasterDevices\tmask={M:#x}"),
        Err(e) => println!("XI2\tsend_err\t{e}"),
    }
    // touch-capable master devices (query ids 1..4 — master pointers/keyboards)
    let mut masters = 0;
    for id in 1u16..5 {
        let q = match xinput::xi_query_device(&x.conn, id) { Ok(c) => c.reply(), Err(e) => Err(e.into()) };
        match q {
            Ok(r) => for d in &r.infos {
                if u16::from(d.type_) == 1 {
                    masters += 1;
                    let touch = d.classes.iter().any(|c| matches!(c.data,
                        xinput::DeviceClassData::Touch(_) | xinput::DeviceClassData::Gesture(_)));
                    let name = String::from_utf8_lossy(&d.name).to_string();
                    println!("XI2\tmaster\tid={}\t{name}\ttouch={}", d.deviceid, touch);
                }
            },
            Err(_) => break,
        }
    }
    println!("XI2\tmasters={masters}");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FX41 (R15): the PutImage staging buffer is allocated by its first use (opening the connection
    /// allocates nothing — the base allocated a screen's worth eagerly), it is exactly one screen,
    /// and the bytes it stages are the eager buffer's bytes, pixel for pixel.
    #[test]
    fn putimage_staging_is_lazy_and_byte_identical() {
        let (w, h) = (40u32, 20u32);
        let mut pm = Pixmap::new(w, h).expect("tiny pixmap");
        for (i, b) in pm.data_mut().iter_mut().enumerate() { *b = (i * 37 + 11) as u8; }
        let stride = w as usize * 4;
        let mut canvas: Vec<u8> = Vec::new();
        assert_eq!(canvas.len(), 0, "nothing allocated before the first fallback present");
        stage_rows(&mut canvas, &pm, stride, 3, 2, 21, 17);
        assert_eq!(canvas.len(), stride * h as usize, "the staging canvas is exactly one screen");
        let mut eager = vec![0u8; stride * h as usize];
        swizzle_rect(&pm, &mut eager, stride, 3, 2, 21, 17);
        assert_eq!(canvas, eager, "lazy staging must be byte-identical to a fresh eager buffer");
        // A second present reuses the buffer: same bytes, no shrink.
        let cap = canvas.capacity();
        stage_rows(&mut canvas, &pm, stride, 0, 0, 5, 5);
        assert_eq!(canvas.len(), stride * h as usize);
        assert!(canvas.capacity() >= cap);
    }

    /// FX46: the NEON group loop (aarch64) and the word loop (everywhere) against the byte-wise
    /// definition — RGBA (R,G,B,A) -> BGRX (B,G,R,0) — for every row width 0..=67 px, an unaligned
    /// x0 and a dst stride wider than the row (what the device's root window gives a damage rect).
    #[test]
    fn swizzle_matches_the_byte_definition_at_every_width() {
        let (pw, ph) = (80u32, 5u32);
        let mut pm = Pixmap::new(pw, ph).expect("tiny pixmap");
        for (i, b) in pm.data_mut().iter_mut().enumerate() { *b = (i * 131 + 7) as u8 }
        let stride = 96usize * 4;
        let dst = vec![0xAAu8; stride * ph as usize];
        for x1 in 0..=67usize {
            for x0 in [0usize, 1, 3] {
                let x1 = x0 + x1;
                let mut d = dst.clone();
                swizzle_rect(&pm, &mut d, stride, x0, 1, x1, 4);
                for y in 0..ph as usize {
                    for x in 0..pw as usize {
                        let o = y * stride + x * 4;
                        let inside = (1..4).contains(&y) && (x0..x1).contains(&x);
                        if inside {
                            let so = (y * pw as usize + x) * 4;
                            let p = &pm.data()[so..so + 4];
                            assert_eq!(&d[o..o + 4], &[p[2], p[1], p[0], 0], "y {y} x {x} (x0 {x0}, x1 {x1})");
                        } else {
                            assert_eq!(&d[o..o + 4], &[0xAA; 4], "untouched y {y} x {x} (x0 {x0}, x1 {x1})");
                        }
                    }
                }
            }
        }
    }
}
