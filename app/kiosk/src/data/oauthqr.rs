//! F19 — the OAuth display QR overlay's DATA half: the loopback long poll, the presentation
//! metadata and the countdown arithmetic of `app/ui/js/oauth-display.js` + the routes in
//! `app/cmd/dashboard-control-server/oauth_display.go`.
//!
//! # What 1.5.26 does (quoted)
//! * ONE request at a time, `fetch("/api/oauth-display?wait=30",{cache:"no-store"})`
//!   (`oauth-display.js:58`); the server holds it until a display arms or 30 s elapse
//!   (`oauthDisplayLongPollLimit`, `oauth_display.go:25`), well inside the server's 45 s
//!   `WriteTimeout`.
//! * `response.status===404` ⇒ `oauthDisplayHide()` (`:59`); any other non-ok throws ⇒ hide.
//! * The successor poll is scheduled with `oauthDisplayScheduleNext(error?5000:active?1000:100)`
//!   (`:70`): 5 s after an error, 1 s while a display is up, 100 ms while nothing is armed.
//! * Both routes are loopback-only (`requireLoopback`, `http_server.go:94-95`); the QR itself is
//!   `/api/oauth-display/qr.png?t=<expires_at>` (`oauth-display.js:47`), fetched ONLY when the
//!   url or `expires_at` changed (`:38`, `:47`).
//! * There is NO dismissal gesture: the panel goes away on a 404, on a fetch error, or when the
//!   countdown reaches zero (`Math.max(0,Math.ceil((expires_at*1000-Date.now())/1000))` → hide,
//!   `:13-14`). No tap, no Escape (`oauth-display.js` binds no such handler).
//!
//! # Shape
//! [`Driver`] is the state machine over one injectable [`Endpoint`], so the gate test runs the real
//! HTTP client against a loopback stub and asserts the request shapes, the QR de-duplication and
//! the exact re-arm cadence. [`OauthQr`] is the production wrapper: its own named thread (like
//! `kiosk::listsync`), a bounded channel to the frame loop, and the same
//! `Participant` suspend/resume contract (no polling while suspended, one poll on resume —
//! `oauth-display.js:83`).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender, TrySendError};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tiny_skia::Pixmap;

use super::http;
use crate::kiosk::hooks::{LifecycleEvent, Participant};

/// The metadata route with the JS's own long-poll hold (`oauth-display.js:58`).
pub const META_PATH: &str = "/api/oauth-display?wait=30";
/// The QR image route, tagged with `expires_at` exactly as `oauth-display.js:47` tags it.
pub fn qr_path(expires_at: i64) -> String {
    format!("/api/oauth-display/qr.png?t={expires_at}")
}
/// A metadata document is a three-field object; the cap is generous but never unbounded.
const CAP_META: usize = 8 * 1024;
/// A QR PNG at `-s 8` is tens of KiB; the same 512 KiB ceiling the map tile uses.
const CAP_QR: usize = 512 * 1024;
/// The server holds the long poll for up to 30 s (`oauthDisplayLongPollLimit`), so the socket's
/// read timeout must sit above that (not `http::READ_TIMEOUT`'s 5 s).
pub const LONG_POLL_READ: Duration = Duration::from_secs(35);
/// `oauthDisplayScheduleNext(error?5000:active?1000:100)` (`oauth-display.js:70`).
pub const NEXT_ERROR_MS: u64 = 5000;
pub const NEXT_ACTIVE_MS: u64 = 1000;
pub const NEXT_IDLE_MS: u64 = 100;
/// How long the worker sleeps between suspend-flag checks (never blocks on the network).
pub const POLL_MS: u64 = 100;
/// Finished presentations buffered for the loop (only the newest matters).
const QUEUE: usize = 4;

/// The armed presentation (`oauthDisplay`, `oauth_display.go:38-42`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Meta {
    pub connection: String,
    pub url: String,
    /// Unix SECONDS — the server writes `now.Add(oauthDisplayWaitLimit).Unix()` (`:236`).
    pub expires_at: i64,
}

impl Meta {
    /// `oauthDisplayShow`'s gate: `!meta||!meta.connection||!meta.url||!Number(meta.expires_at)`
    /// (`oauth-display.js:37`) — a zero/absent expiry never shows.
    pub fn from_json(bytes: &[u8]) -> Option<Meta> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        let connection = v["connection"].as_str()?.trim().to_string();
        let url = v["url"].as_str()?.to_string();
        let expires_at = v["expires_at"].as_i64()?;
        if connection.is_empty() || url.is_empty() || expires_at == 0 {
            return None;
        }
        Some(Meta { connection, url, expires_at })
    }

    /// `Math.ceil((Number(expires_at)*1000 - Date.now())/1000)`, floored at 0 (`:13`).
    pub fn remaining_s(&self, now_ms: i64) -> i64 {
        let ms = self.expires_at.saturating_mul(1000).saturating_sub(now_ms);
        if ms <= 0 {
            return 0;
        }
        // ceil for a positive numerator: (ms + 999) / 1000 with truncating division.
        (ms + 999) / 1000
    }

    /// `This connection expires in ${minutes}:${String(seconds).padStart(2,"0")}.` (`:15-16`).
    pub fn countdown(&self, remaining_s: i64) -> String {
        let r = remaining_s.max(0);
        format!("This connection expires in {}:{:02}.", r / 60, r % 60)
    }

    /// `new URL(url).host` — the authority with its port, or `None` when the URL does not parse
    /// (the JS's `catch(_)` branch, `:44`).
    pub fn host(&self) -> Option<String> {
        let rest = self.url.split_once("://")?.1;
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let host = &rest[..end];
        let at = host.rfind('@').map_or(0, |i| i + 1);
        let h = &host[at..];
        if h.is_empty() {
            return None;
        }
        Some(h.to_string())
    }

    /// The `#oauthdisplay-fallback` line (`:43`), or the generic copy when the URL does not parse
    /// (`:44`).
    pub fn fallback(&self) -> String {
        match self.host() {
            Some(host) => format!(
                "1. Scan this code. 2. Sign in to Google. 3. When your phone cannot open 127.0.0.1, copy the complete browser address and paste it into the setup terminal ({host})."
            ),
            None => "Scan this code, sign in to Google, then copy the complete failed browser address and paste it into the setup terminal.".to_string(),
        }
    }

    /// `Connect Google Calendar: ${meta.connection}` (`:40`).
    pub fn title_line(&self) -> String {
        format!("Connect Google Calendar: {}", self.connection)
    }
}

/// What one poll saw: an armed display, or the server's 404 (`:59`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Poll {
    Active(Meta),
    Gone,
}

/// One adopted presentation: the metadata plus the decoded QR when it CHANGED (`:38`, `:47`).
pub struct Display {
    pub meta: Meta,
    pub qr: Option<Arc<Pixmap>>,
}

/// Everything the frame loop needs to adopt after a poll.
pub enum Ev {
    Show(Arc<Display>),
    Hide,
}

/// The one request pair, separated from the socket so the state machine runs against any stub.
pub trait Endpoint {
    fn meta(&mut self) -> Result<Poll, String>;
    fn qr(&mut self, expires_at: i64) -> Option<Arc<Pixmap>>;
}

/// The state machine: one long poll, one QR fetch only when the presentation changed, then the
/// re-arm delay the JS schedules.
pub struct Driver {
    /// Long polls performed (the cadence evidence).
    pub polls: u64,
    /// QR fetches performed (the de-duplication evidence).
    pub qr_fetches: u64,
    /// The delay the JS would schedule next (`oauthDisplayScheduleNext`, `:70`).
    pub delay_ms: u64,
    /// `(url, expires_at)` of the presentation currently painted.
    shown: Option<(String, i64)>,
}

impl Driver {
    pub fn new() -> Driver {
        Driver { polls: 0, qr_fetches: 0, delay_ms: NEXT_IDLE_MS, shown: None }
    }

    /// One poll. Returns the event the loop adopts; `self.delay_ms` is the next re-arm.
    pub fn step<E: Endpoint>(&mut self, ep: &mut E) -> Ev {
        self.polls += 1;
        match ep.meta() {
            Ok(Poll::Active(meta)) => {
                let changed = self.shown.as_ref() != Some(&(meta.url.clone(), meta.expires_at));
                let qr = if changed {
                    self.qr_fetches += 1;
                    ep.qr(meta.expires_at)
                } else {
                    None
                };
                if changed {
                    self.shown = Some((meta.url.clone(), meta.expires_at));
                }
                self.delay_ms = NEXT_ACTIVE_MS;
                Ev::Show(Arc::new(Display { meta, qr }))
            }
            Ok(Poll::Gone) => {
                self.shown = None;
                self.delay_ms = NEXT_IDLE_MS;
                Ev::Hide
            }
            Err(e) => {
                // FX78-2: the poll re-arms every 100 ms-5 s, so a down server prints at poll rate.
                static SLOT: std::sync::Mutex<crate::lograte::Limiter> = std::sync::Mutex::new(crate::lograte::Limiter::new());
                crate::lograte::throttle(&SLOT, || format!("OAUTHQR poll failed: {e}"));
                self.shown = None;
                self.delay_ms = NEXT_ERROR_MS;
                Ev::Hide
            }
        }
    }
}

impl Default for Driver {
    fn default() -> Self {
        Driver::new()
    }
}

// ---------------------------------------------------------------- production wiring

/// The real endpoint: `data::http` against the configured loopback port, nothing else.
pub struct HttpEndpoint {
    port: u16,
}

impl HttpEndpoint {
    pub fn new(port: u16) -> Self {
        HttpEndpoint { port }
    }
}

impl Endpoint for HttpEndpoint {
    fn meta(&mut self) -> Result<Poll, String> {
        let r = http::get_status(self.port, META_PATH, CAP_META, LONG_POLL_READ).map_err(|e| e.to_string())?;
        match r.status {
            200 => Meta::from_json(&r.body).map(Poll::Active).ok_or_else(|| "unparsable presentation".to_string()),
            404 => Ok(Poll::Gone),
            s => Err(format!("HTTP {s} for {META_PATH}")),
        }
    }

    fn qr(&mut self, expires_at: i64) -> Option<Arc<Pixmap>> {
        let bytes = http::get(self.port, &qr_path(expires_at), CAP_QR).ok()?;
        Pixmap::decode_png(&bytes).ok().map(Arc::new)
    }
}

#[derive(Default)]
struct Flags {
    suspend: AtomicBool,
    stop: AtomicBool,
}

pub struct Handle {
    flags: Arc<Flags>,
}

impl Handle {
    pub fn stop(&self) {
        self.flags.stop.store(true, Ordering::SeqCst);
    }
}

impl Participant for Handle {
    fn name(&self) -> &'static str {
        "oauthqr"
    }
    fn on(&mut self, ev: LifecycleEvent, _now_ms: u64) {
        match ev {
            LifecycleEvent::Suspend => self.flags.suspend.store(true, Ordering::SeqCst),
            LifecycleEvent::Resume => self.flags.suspend.store(false, Ordering::SeqCst),
            LifecycleEvent::ShutdownEarly => self.flags.stop.store(true, Ordering::SeqCst),
        }
    }
}

/// The frame loop's end of the worker.
pub struct OauthQr {
    rx: Receiver<Ev>,
    flags: Arc<Flags>,
}

impl OauthQr {
    /// Start the poller on its own named thread against the local control server.
    pub fn spawn(port: u16) -> (OauthQr, Handle) {
        let (tx, rx) = sync_channel::<Ev>(QUEUE);
        let flags = Arc::new(Flags::default());
        let wf = flags.clone();
        std::thread::Builder::new()
            .name("oauthqr".into())
            .spawn(move || worker(port, tx, wf))
            .expect("spawn oauthqr thread");
        (OauthQr { rx, flags: flags.clone() }, Handle { flags })
    }

    /// The newest event, if the worker finished one since the last call. Never blocks.
    pub fn poll(&self) -> Option<Ev> {
        self.rx.try_recv().ok()
    }

    pub fn stop(&self) {
        self.flags.stop.store(true, Ordering::SeqCst);
    }
}

fn worker(port: u16, tx: SyncSender<Ev>, flags: Arc<Flags>) {
    let mut drv = Driver::new();
    let mut ep = HttpEndpoint::new(port);
    loop {
        if flags.stop.load(Ordering::SeqCst) {
            return;
        }
        if flags.suspend.load(Ordering::SeqCst) {
            sleep_flagged(POLL_MS, &flags);
            continue; // no polling while suspended (`oauth-display.js:83` resumes it)
        }
        let ev = drv.step(&mut ep);
        match tx.try_send(ev) {
            Ok(()) | Err(TrySendError::Full(_)) => {} // a full queue keeps the newest state only
            Err(TrySendError::Disconnected(_)) => return,
        }
        sleep_flagged(drv.delay_ms, &flags);
    }
}

/// Sleep in [`POLL_MS`] slices so a stop/suspend lands promptly.
fn sleep_flagged(ms: u64, flags: &Flags) {
    let mut left = ms;
    while left > 0 {
        if flags.stop.load(Ordering::SeqCst) || flags.suspend.load(Ordering::SeqCst) {
            return;
        }
        let d = left.min(POLL_MS);
        std::thread::sleep(Duration::from_millis(d));
        left -= d;
    }
}
