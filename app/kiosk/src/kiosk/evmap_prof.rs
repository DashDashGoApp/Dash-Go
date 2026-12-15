//! FX24 — the event map's PHASE PROFILER (`DASHGO_KIOSK_EVMAP_PROF=1`, one line per map into the
//! session log).
//!
//! The owner's ruling (D49-2) is that a slower-to-blame number beats a guess: the map's latency is
//! spread over a press, a worker thread, a lane hand-off and one frame step, and only a per-phase
//! clock says which phase to spend RAM on. Every mark is a monotonic [`Instant`] taken on the thread
//! that owns the phase, and the line is printed when the frame that carries the finished map reaches
//! the display ([`present`], called from `Modes::present` — the one present seam every host has).
//!
//! `total` is press-on-event -> pixels presented: [`begin`] runs inside `evmap::start`, i.e. in the
//! tap handler that resolved the card, so the press is t=0 for every other field.
//!
//! Privacy: the location is never printed. `loc=A` is the only label and `chars=N` its length.
//!
//! Cost when off: one `OnceLock` bool per call site and no allocation anywhere.
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// The phases, in the order they happen. `Cache` is a whole-map hit (no worker at all); `Meta` a
/// cached geocode answer (the tile still comes off the wire).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    Cache = 0,
    Meta = 1,
    Req = 2,
    Json = 3,
    ImgReq = 4,
    Bytes = 5,
    Dec = 6,
    Deliver = 7,
    Pick = 8,
    Popup = 9,
}

const MARKS: usize = 10;

struct Rec {
    seq: u64,
    chars: usize,
    t0: Instant,
    at: [Option<Instant>; MARKS],
    printed: bool,
}

static ENABLED: OnceLock<bool> = OnceLock::new();

/// True when `DASHGO_KIOSK_EVMAP_PROF` is set to anything (the kiosk's other profiler knobs treat
/// presence as on; an empty value is still on so `FOO= dashgo-kiosk` works).
pub fn on() -> bool {
    *ENABLED.get_or_init(|| std::env::var_os("DASHGO_KIOSK_EVMAP_PROF").is_some())
}

static REC: Mutex<Option<Rec>> = Mutex::new(None);

/// Start a map's timeline at the press. A record still waiting for its present is flushed first
/// (`present=-`): a popup closed before its frame is a real outcome and must not hide the next map.
pub fn begin(seq: u64, loc: &str) {
    if !on() {
        return;
    }
    let Ok(mut g) = REC.lock() else { return };
    if let Some(mut old) = g.take() {
        old.printed = true;
        print(&old);
    }
    *g = Some(Rec { seq, chars: loc.trim().chars().count(), t0: Instant::now(), at: [None; MARKS], printed: false });
}

/// One phase mark. The FIRST mark of a phase wins (`start_reload`'s two entry points can both
/// stamp `Req`; the earlier is the truth).
pub fn mark(m: Mark) {
    if !on() {
        return;
    }
    let Ok(mut g) = REC.lock() else { return };
    let Some(r) = g.as_mut() else { return };
    let slot = &mut r.at[m as usize];
    if slot.is_none() {
        *slot = Some(Instant::now());
    }
}

/// The frame carrying this map hit the display. Prints the line and closes the record.
pub fn present() {
    if !on() {
        return;
    }
    let Ok(mut g) = REC.lock() else { return };
    let Some(r) = g.as_mut() else { return };
    // Only a map that reached its popup can be waiting for a present (`Cache` included): a record
    // that never got that far is flushed by the next `begin`, not by an unrelated clock tick.
    if r.printed || r.at[Mark::Popup as usize].is_none() {
        return;
    }
    r.at[Mark::Popup as usize] = r.at[Mark::Popup as usize].take();
    g.take().map(|r| print(&r));
}

fn print(r: &Rec) {
    let ms = |m: Mark| match r.at[m as usize] {
        Some(t) => format!("{:.1}", t.duration_since(r.t0).as_secs_f64() * 1e3),
        None => "-".to_string(),
    };
    // press->pixels: the whole budget; wait: delivery->pickup (the wake lever); net: the tile's
    // request->last byte on the wire.
    let total = r.at[Mark::Popup as usize].map(|p| p.duration_since(r.t0).as_secs_f64() * 1e3);
    let wait = match (r.at[Mark::Deliver as usize], r.at[Mark::Pick as usize]) {
        (Some(d), Some(p)) => Some(p.duration_since(d).as_secs_f64() * 1e3),
        _ => None,
    };
    let net = match (r.at[Mark::ImgReq as usize], r.at[Mark::Bytes as usize]) {
        (Some(a), Some(b)) => Some(b.duration_since(a).as_secs_f64() * 1e3),
        _ => None,
    };
    let f = |v: Option<f64>| v.map(|v| format!("{v:.1}")).unwrap_or_else(|| "-".to_string());
    println!(
        "EVMAPPROF seq={} loc=A chars={} cache={} req={} json={} imgre={} net={} bytes={} dec={} deliver={} wait={} pick={} popup={} total={}",
        r.seq,
        r.chars,
        r.at[Mark::Cache as usize].is_some(),
        ms(Mark::Req),
        ms(Mark::Json),
        ms(Mark::ImgReq),
        f(net),
        ms(Mark::Bytes),
        ms(Mark::Dec),
        ms(Mark::Deliver),
        f(wait),
        ms(Mark::Pick),
        ms(Mark::Popup),
        f(total),
    );
    let _ = std::io::Write::flush(&mut std::io::stdout());
}
