//! FX61 — the Dashboard Control console's BUTTON CENSUS.
//!
//! The owner's 2.0.0 ask: *"all buttons need to be confirmed wired up and functional."* This file is
//! the console half of that proof: for every page the painter's hit bank is enumerated
//! PROGRAMMATICALLY (so a control added later without a census row fails the gate), every painted
//! hit is PRESSED through the console's own tap router, and the effect it produces is checked
//! against the 1.5.26 handler it stands for.
//!
//! Two gates:
//! 1. [`every_painted_control_has_a_census_row`] — bank ⊆ table (a new hit without an expectation
//!    fails here, by tag, with the page it was painted on);
//! 2. [`every_painted_control_does_what_its_1_5_26_handler_does`] — every bank tag pressed with its
//!    sub-state set up, its effect asserted (request method+path+body, page change, card toggle,
//!    keyboard focus, PIN pad, close).
//!
//! `ROW`'s `js` column cites the 1.5.26 handler each row reproduces (`app/ui/js` at tag `v1.5.26`).
//! `known` rows are legitimate gaps another lane owns; they must name the reason.
use dashgo_kiosk::data::control_api::Fresh;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::osk_host::TapOut;
use dashgo_kiosk::render::{load_faces, Replay};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

// ---- the loopback control server ---------------------------------------------------------------

#[derive(Clone, Debug)]
struct Req {
    method: String,
    path: String,
    body: String,
}

struct Stub {
    port: u16,
    log: Arc<Mutex<Vec<Req>>>,
    /// `GET /api/calendars/manage` answers 500 while this is set (the Calendar Manager's error card,
    /// whose only control is `Try again`).
    manage_down: Arc<AtomicBool>,
}

fn stub() -> Stub {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind the stub");
    let port = l.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let down = Arc::new(AtomicBool::new(false));
    let (lg, dn) = (log.clone(), down.clone());
    std::thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let mut raw = Vec::new();
            let mut buf = [0u8; 16384];
            loop {
                let Ok(n) = c.read(&mut buf) else { break };
                if n == 0 { break }
                raw.extend_from_slice(&buf[..n]);
                if let Some(p) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&raw[..p]).to_ascii_lowercase();
                    let cl = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                    if raw.len() >= p + 4 + cl { break }
                }
            }
            if raw.is_empty() { continue }
            let text = String::from_utf8_lossy(&raw).to_string();
            let (head, body) = match text.find("\r\n\r\n") {
                Some(i) => (text[..i].to_string(), text[i + 4..].to_string()),
                None => (text.clone(), String::new()),
            };
            let mut it = head.lines().next().unwrap_or("").split(' ');
            let method = it.next().unwrap_or("").to_string();
            let path = it.next().unwrap_or("").to_string();
            lg.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), body });
            let p = path.split('?').next().unwrap_or("").to_string();
            let (code, doc) = if p == "/api/calendars/manage" && dn.load(Ordering::SeqCst) {
                (500, r#"{"error":"unavailable"}"#.to_string())
            } else {
                (200, answer(&p, &method).to_string())
            };
            let r = format!("HTTP/1.1 {code} ERR\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", doc.len(), doc);
            let _ = c.write_all(r.as_bytes());
        }
    });
    Stub { port, log, manage_down: down }
}

/// The synthetic control server's documents (shapes only, no household data).
fn answer(p: &str, method: &str) -> &'static str {
    match p {
        "/api/lock/status" => r#"{"enabled":false,"available":true,"timeout":"session","options":[]}"#,
        "/api/status" => r#"{"wifi":{},"profile":"balanced","profileLabel":"Balanced"}"#,
        "/api/calendars/manage" => r##"{"calendars":[{"name":"Chores","url":"calendars/chores.ics","color":"#7fc4c4","kind":"app","owner":"chore-wheel","enabled":true,"outputEnabled":true},{"name":"Home","url":"calendars/home.aabbcc.ddeeff.ics","kind":"writeback","enabled":true}],"privateCalendars":{"available":true,"discovering":false,"candidates":[],"selected":[{"source":"calendars/Home.aabbcc.ddeeff.ics","name":"Home","provider":"caldav","writable":true,"sync":"synced","state":"synced"}]},"writeback":{"enabled":true,"requirePin":false,"calendars":[{"source":"calendars/home.aabbcc.ddeeff.ics","enabled":true}]},"trash":[{"id":"t1","name":"Old feed"}],"retentionDays":30}"##,
        "/api/calendars" => r#"[{"name":"Chores","url":"calendars/chores.ics","enabled":true,"color":"teal"},{"name":"Home","url":"calendars/home.aabbcc.ddeeff.ics","enabled":true,"color":"blue"}]"#,
        "/api/doctor/status" => r#"{"exists":true,"label":"Healthy","checkedAt":1796000000000,"fixCount":0,"failCount":0,"warnCount":0,"issues":[]}"#,
        "/api/doctor" => r#"{"ok":true,"summary":{"label":"Healthy"},"output":"ok"}"#,
        "/api/profile" => r#"{"profile":"balanced","label":"Balanced","applied":"Balanced","options":[{"id":"lite","label":"Lite","detail":"Fewer tiles"},{"id":"balanced","label":"Balanced","detail":"Default"},{"id":"full","label":"Full","detail":"Everything"}]}"#,
        "/api/location" => r#"{"label":"Home","lat":1.0,"lon":2.0,"city":"Home","search":""}"#,
        "/api/geocode" => r#"{"results":[{"label":"Springfield","city":"Springfield","lat":3.0,"lon":4.0}]}"#,
        // FX66: p1 is the ARCHIVED row (Rename/Restore/Remove) and p2 an ACTIVE one, so the census
        // paints both action rows — including FX66-1/FX66-2's Rename and inbox-PIN buttons.
        "/api/household/people" => r#"{"people":[{"id":"p1","name":"Ada","color":"teal","inboxPinConfigured":true,"notifications":{"urgentHousehold":true,"privateMessages":false,"privatePreviews":false}},{"id":"p2","name":"Bo","state":"active","inboxPinConfigured":true,"impact":{"chores":1},"notifications":{"routeConfigured":false,"deliveryEnabled":false,"urgentHousehold":false,"privateMessages":false,"privatePreviews":false}}]}"#,
        "/api/themes" => r#"{"themes":["basic","warm"],"current":"basic","base":"basic","seasonal":false}"#,
        "/config/settings.json" => r#"{"theme":"basic","weatherDetailMode":"standard","clock24":true,"calendarTextSize":0,"weatherAlerts":{"enabled":true,"refreshMinutes":5,"minSeverity":"moderate"},"radarProvider":"auto"}"#,
        "/api/weather" => r#"{"configured":true,"alerts":{"monitoring":true,"mutedUntil":0}}"#,
        "/api/maps/status" => r#"{"provider":"geo","tiles":0,"images":0,"geocodes":0}"#,
        "/api/household-schedules" => r#"{"schedules":{"paydays":[{"id":"x","label":"Payday","day":1}],"pickups":[{"id":"y","label":"Pickup","day":2}]}}"#,
        "/api/compliments" => r#"{"items":[{"id":1,"text":"Hello there.","weight":1}]}"#,
        "/api/temporary-messages" => r#"{"items":[{"id":2,"text":"Temp","expires":1797000000000}]}"#,
        "/api/scheduled-messages" => r#"{"items":[]}"#,
        "/api/birthdays" => r#"{"items":[]}"#,
        "/api/celebrations" => r#"{"items":[]}"#,
        "/api/message-sources" => r#"{"sources":[]}"#,
        "/api/todo/status" => r#"{"lists":[{"id":"l1","displayName":"Chores","origin":"local"}],"source":"local","dashboardDock":false,"dashboardDockSlots":{"todo":true,"grocery":true},"map":{"todo":"local-todo","grocery":"local-grocery"}}"#,
        "/api/update/status" => r#"{"av":{"ok":true,"status":"current"},"progress":{"active":false},"backups":[],"keep":50}"#,
        "/api/system-update/status" => r#"{"state":"idle","log":""}"#,
        "/api/terminal/status" => r#"{"open":false}"#,
        "/api/action-history" => r#"{"entries":[]}"#,
        "/api/memory/status" => r#"{"capturedAt":1796000000,"free":"","swap":"","swapio":"","vmstat":"","top":"","tree":"","cache":""}"#,
        "/api/moon/status" => r#"{"phase":"waxing","illumination":42}"#,
        "/api/cache/status" => r#"{"events":12,"lastBuild":"2026-11-27T09:00:00Z"}"#,
        _ if method == "GET" => "{}",
        _ => r#"{"ok":true}"#,
    }
}

// ---- the harness --------------------------------------------------------------------------------

const TABS: [(&str, Tab); 6] = [
    ("overview", Tab::Overview),
    ("display", Tab::Display),
    ("calendars", Tab::Calendars),
    ("content", Tab::Content),
    ("control", Tab::Settings),
    ("system", Tab::System),
];

fn centre(r: [f64; 4]) -> (f64, f64) { (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) }

/// What one press produced.
struct Pressed {
    tap: TapOut,
    reqs: Vec<Req>,
    tab: Tab,
    msg: String,
    closed: bool,
    hits: Vec<String>,
    osk: Option<String>,
    locked: bool,
}

struct Cen {
    s: Session,
    rp: Replay,
    stub: Stub,
}

impl Cen {
    fn on(stub: Stub, tab: &str) -> Cen {
        let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS");
        let mut rp = Replay::new(load_faces(&dir));
        let mut s = Session::open_control_at("dashboard-control", Some(stub.port), (1920.0, 1080.0), "full", Fresh::default(), 1_797_000_000_000, &mut rp)
            .expect("the console mounts");
        let t = s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == format!("tab:{tab}")).expect("the rail paints every tab").rect;
        let (x, y) = centre(t);
        s.tap_control(x, y, 1_797_000_000_100, &mut rp);
        s.settle_ctl(2_000, &mut rp);
        stub.log.lock().unwrap().clear();
        Cen { s, rp, stub }
    }

    fn hits(&self) -> Vec<String> { self.s.control_build.as_ref().unwrap().hits.iter().map(|h| h.tag.clone()).collect() }

    /// Every hit the page painted, clipped or not (the bank the scroll moves).
    fn bank_full(&self) -> Vec<String> { self.s.control_build.as_ref().unwrap().page_hits.full.iter().map(|h| h.tag.clone()).collect() }

    fn visible(&self, tag: &str) -> Option<[f64; 4]> {
        self.s.control_build.as_ref().unwrap().hits.iter().find(|h| h.tag == tag).map(|h| h.rect)
    }

    /// Scroll the page until `tag`'s box is inside the port (a header below the fold is not
    /// pressable, exactly as WebKit's `overflow-y:auto` port says).
    fn reveal(&mut self, tag: &str) -> Option<[f64; 4]> {
        let mut r = self.visible(tag);
        for _ in 0..400 {
            if r.is_some() { break }
            self.s.wheel_control(false, &mut self.rp);
            r = self.visible(tag);
        }
        // A tag ABOVE the current offset needs the other direction.
        for _ in 0..400 {
            if r.is_some() { break }
            self.s.wheel_control(true, &mut self.rp);
            r = self.visible(tag);
        }
        r
    }

    /// Is `card` currently expanded? Read from the console's own accordion state, which is what the
    /// painter decides the body from.
    fn is_open(&self, card: &str) -> bool {
        let Some(c) = self.s.control.as_ref() else { return false };
        let idx = |prefix: &str| card.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok());
        if let Some(i) = idx("sec:display:") { return c.display_open == Some(i) }
        if let Some(i) = idx("sec:calendars:") { return c.cal_open == Some(i) }
        if let Some(i) = idx("sec:content:") { return c.content_open == Some(i) }
        match card {
            "sec:status" => c.status_open,
            "sec:more" => c.more_open,
            "sec:health" => c.health_open,
            "sec:qa" => c.qa_open,
            _ => match idx("sec:") {
                Some(i) if c.tab == Tab::Settings => c.settingspage.as_ref().and_then(|s| s.open) == Some(i),
                Some(i) => c.system_open == Some(i),
                None => false,
            },
        }
    }

    /// Open `card` (its header's disclosure) and settle the card's own read.
    fn open_card(&mut self, card: &str) -> bool {
        if self.is_open(card) {
            return true;
        }
        let Some(r) = self.reveal(card) else { return false };
        let (x, y) = centre(r);
        self.s.tap_control(x, y, 1_797_000_000_900, &mut self.rp);
        self.s.settle_ctl(3_000, &mut self.rp);
        true
    }

    /// Press `tag`, settling the console's request lane, and report what happened.
    fn press(&mut self, tag: &str) -> Pressed {
        let Some(r) = self.reveal(tag) else {
            let c = self.s.control.as_ref().unwrap();
            panic!("`{tag}` is not pressable: open={:?} drawer={:?} scroll={} hits={:?}",
                c.content_open, c.content.as_ref().map(|m| m.drawer), c.scroll, self.hits())
        };
        self.stub.log.lock().unwrap().clear();
        let before_msg = self.s.control.as_ref().map(|c| c.msg.clone()).unwrap_or_default();
        let (x, y) = centre(r);
        let tap = self.s.tap_control(x, y, 1_797_000_002_000, &mut self.rp);
        self.s.settle_ctl(3_000, &mut self.rp);
        std::thread::sleep(std::time::Duration::from_millis(4));
        let reqs = self.stub.log.lock().unwrap().clone();
        let c = self.s.control.as_ref().expect("the console stays mounted");
        let msg = if c.msg != before_msg { c.msg.clone() } else { String::new() };
        // FX67-1: the live keyboard belongs to whichever surface opened it — the Settings page's
        // seam, or (new) the Messages page's (`control_content_osk`).
        let osk = c
            .settingspage
            .as_ref()
            .and_then(|p| p.osk.target.as_ref().map(|t| t.hit_tag().to_string()))
            .or_else(|| c.content.as_ref().and_then(|m| m.osk.target.map(|t| t.hit_tag())));
        Pressed { tap, reqs, tab: c.tab, msg, closed: c.closed, hits: self.hits(), osk, locked: c.locked }
    }

    /// Every tag the page paints across all of its cards' open states, with the card that paints it.
    fn bank(&mut self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let collect = |s: &Session, out: &mut Vec<(String, String)>, card: &str| {
            for h in &s.control_build.as_ref().unwrap().page_hits.full {
                if !out.iter().any(|(t, _)| *t == h.tag) { out.push((h.tag.clone(), card.to_string())); }
            }
        };
        collect(&self.s, &mut out, "-");
        let cards: Vec<String> = self.s.control_build.as_ref().unwrap().cards.iter().map(|(t, _)| t.clone()).collect();
        for card in cards {
            if !self.open_card(&card) { continue }
            collect(&self.s, &mut out, &card);
        }
        out
    }
}

fn no_fonts() -> bool { std::env::var("DASHGO_KIOSK_FONTS").is_err() }

// ---- the census table ---------------------------------------------------------------------------

/// What a press must produce.
#[derive(Clone, Copy, Debug)]
enum Exp {
    /// A request with this method and path (query stripped) left the console.
    Req(&'static str, &'static str),
    /// A request whose body contains this text.
    Body(&'static str, &'static str, &'static str),
    /// The press sends NOTHING (a disclosure, a radio that is already active, a local repaint).
    NoReq,
    /// The press is genuinely inert (`Act::None`): the JS returns early for it.
    Inert,
    /// The console closes (`closeCtrl`).
    Close,
    /// The tab rail moves to this page.
    Tab(&'static str),
    /// This hit tag is painted after the press (a popup appeared).
    Shows(&'static str),
    /// The `#osk` panel is open on this field tag.
    Osk(&'static str),
    /// The console shows its PIN pad (`#ctrlpin`).
    Pin,
    /// `#ctrlmsg` carries this text.
    Msg(&'static str),
    /// The page repaints (`Act::Rebuild`).
    Rebuild,
}

struct Row {
    page: &'static str,
    card: &'static str,
    /// An exact tag, or a PREFIX when it ends with ':' (a family: `msg:toggle:0..243`).
    tag: &'static str,
    /// Tags pressed before `tag` (a sub-state: the PIN form, a typed search).
    setup: &'static [&'static str],
    /// How many times `tag` itself is pressed. 2 = 1.5.26's `requiresconfirm` arm, then the write;
    /// 6 = the update Track tile's §taps-to-confirm gesture (`control-updates.js:47`).
    taps: u8,
    exp: Exp,
    /// `app/ui/js/<file>:<line>` at tag v1.5.26 — the handler this row reproduces.
    js: &'static str,
    /// A legitimate gap another lane owns (it must name the owner).
    known: Option<&'static str>,
}

const fn r(page: &'static str, card: &'static str, tag: &'static str, exp: Exp, js: &'static str) -> Row {
    Row { page, card, tag, setup: &[], taps: 1, exp, js, known: None }
}

/// A row whose control arms on the first press (`requiresconfirm`).
const fn r2(page: &'static str, card: &'static str, tag: &'static str, exp: Exp, js: &'static str) -> Row {
    Row { page, card, tag, setup: &[], taps: 2, exp, js, known: None }
}

/// The table. Every painted hit on every page is here; the bank gate fails on anything missing.
const ROWS: &[Row] = &[
    // ===== Overview =====================================================================
    r("overview", "-", "sec:status", Exp::Rebuild, "control-navigation.js:250"),
    r("overview", "-", "sec:more", Exp::Rebuild, "control-navigation.js:250"),
    r("overview", "-", "sec:health", Exp::Req("GET", "/api/doctor/status"), "control-status-health.js:143"),
    r("overview", "-", "sec:qa", Exp::Rebuild, "index.html:95"),
    r("overview", "sec:health", "act:doctor", Exp::Body("POST", "/api/doctor", "\"fix\":false"), "control-status-health.js:118"),
    r("overview", "sec:health", "act:diagnostics", Exp::Tab("system"), "control-status-health.js:157"),
    r("overview", "sec:qa", "act:sync", Exp::Req("POST", "/api/calendars/sync"), "control-system-actions.js:113"),
    r("overview", "sec:qa", "act:visibility", Exp::Req("GET", "/api/calendars"), "control-calendars.js:307"),
    r("overview", "sec:qa", "act:refresh", Exp::Req("GET", "/api/status"), "control-system-actions.js:113"),
    r("overview", "sec:qa", "act:restart", Exp::Req("POST", "/api/browser/restart"), "control-system-actions.js:120"),
    r("overview", "sec:qa", "act:screenoff", Exp::Close, "control-system-actions.js:123"),
    // ===== Display ======================================================================
    r("display", "-", "sec:display:0", Exp::Req("GET", "/api/themes"), "control-theme.js:4"),
    r("display", "-", "sec:display:1", Exp::Req("GET", "/config/settings.json"), "control-visual-style.js:13"),
    r("display", "-", "sec:display:2", Exp::Req("GET", "/config/settings.json"), "control-display-weather.js:12"),
    r("display", "-", "sec:display:3", Exp::Req("GET", "/api/weather"), "control-display-weather.js:12"),
    r("display", "-", "sec:display:4", Exp::Req("GET", "/api/maps/status"), "control-display-weather.js:13"),
    r("display", "-", "sec:display:5", Exp::Req("GET", "/config/settings.json"), "control-visual-style.js:35"),
    r("display", "sec:display:0", "theme:act:0", Exp::Msg("already the active theme"), "control-theme.js:85"),
    r("display", "sec:display:0", "theme:act:1", Exp::Req("POST", "/api/seasonal"), "control-theme.js:105"),
    r("display", "sec:display:0", "theme:act:2", Exp::Req("POST", "/api/theme/base"), "control-theme.js:114"),
    r("display", "sec:display:0", "theme:pick:", Exp::NoReq, "control-theme.js:48"),
    r("display", "sec:display:1", "vis:icon:", Exp::Body("POST", "/api/settings", "weatherIconStyle"), "control-visual-style.js:8"),
    r("display", "sec:display:1", "vis:decor:", Exp::Body("POST", "/api/settings", "seasonalDecor"), "control-visual-style.js:20"),
    r("display", "sec:display:2", "typ:clock:", Exp::Body("POST", "/api/settings", "clock24"), "control-display-weather.js:17"),
    r("display", "sec:display:2", "typ:size:", Exp::Body("POST", "/api/settings", "TextSize"), "control-dashboard-typography.js:30"),
    r("display", "sec:display:2", "typ:weight:", Exp::Body("POST", "/api/settings", "TextWeight"), "control-dashboard-typography.js:30"),
    r("display", "sec:display:2", "typ:font:", Exp::Body("POST", "/api/settings", "TextFont"), "control-dashboard-typography.js:30"),
    // FX66-3: pressing the ALREADY-selected target returns early (`if(id===…) return;`); the switch
    // itself is asserted by `the_typography_picker_edits_the_selected_target`.
    r("display", "sec:display:2", "typ:target:", Exp::Inert, "control-dashboard-typography.js:70"),
    r("display", "sec:display:3", "wx:refresh", Exp::Req("GET", "/api/weather"), "control-display-weather.js:12"),
    // FX66-4: the toggle's write must CARRY the nested object (the serializer used to drop it).
    r("display", "sec:display:3", "wx:monitor", Exp::Body("POST", "/api/settings", "\"weatherAlerts\":{\"enabled\":false"), "control-display-weather.js:44"),
    r("display", "sec:display:3", "wx:mute", Exp::Body("POST", "/api/settings", "alertsMutedUntil"), "control-display-weather.js:46"),
    r("display", "sec:display:3", "wx:preview", Exp::Close, "settings-alerts.js:130"),
    r("display", "sec:display:3", "wx:standard", Exp::Inert, "control-display-weather.js:49"),
    r("display", "sec:display:3", "wx:expanded", Exp::Body("POST", "/api/settings", "weatherDetailMode"), "control-display-weather.js:49"),
    r("display", "sec:display:3", "wx:private", Exp::Body("POST", "/api/settings", "allowPrivateWxApi"), "control-display-weather.js:52"),
    r("display", "sec:display:4", "map:interactive", Exp::Body("POST", "/api/settings", "showInteractiveMaps"), "control-display-weather.js:13"),
    r("display", "sec:display:4", "map:prewarm", Exp::Req("POST", "/api/maps/prewarm"), "control-display-weather.js:13"),
    r("display", "sec:display:4", "map:details", Exp::Rebuild, "control-cache.js:110"),
    r("display", "sec:display:4", "map:cleanup", Exp::Req("POST", "/api/maps/cleanup"), "control-cache.js:74"),
    r("display", "sec:display:4", "map:clear-images", Exp::Body("POST", "/api/maps/clear", "{}"), "control-cache.js:74"),
    r("display", "sec:display:4", "map:clear-tiles", Exp::Body("POST", "/api/maps/clear", "clearTiles"), "control-cache.js:74"),
    r("display", "sec:display:4", "map:clear-all", Exp::Body("POST", "/api/maps/clear", "clearGeocodes"), "control-cache.js:74"),
    r("display", "sec:display:5", "scr:off", Exp::Req("POST", "/api/display/off"), "control-system-actions.js:123"),
    r("display", "sec:display:5", "scr:on", Exp::Req("POST", "/api/display/on"), "control-system-actions.js:126"),
    r("display", "sec:display:5", "scr:night", Exp::Body("POST", "/api/settings", "nightDim"), "control-visual-style.js:35"),
    r("display", "sec:display:5", "scr:sched", Exp::Body("POST", "/api/settings", "displaySleepEnabled"), "control-visual-style.js:35"),
    r("display", "sec:display:5", "scr:off-time", Exp::NoReq, "control-visual-style.js:41"),
    r("display", "sec:display:5", "scr:on-time", Exp::NoReq, "control-visual-style.js:41"),
    // ===== Calendars ====================================================================
    r("calendars", "-", "sec:calendars:0", Exp::NoReq, "index.html:106"),
    r("calendars", "-", "sec:calendars:1", Exp::NoReq, "control-navigation.js:250"),
    r("calendars", "-", "sec:calendars:2", Exp::Req("GET", "/api/moon/status"), "control-location-lock.js:36"),
    r("calendars", "-", "sec:calendars:3", Exp::Req("GET", "/api/cache/status"), "control-cache.js:53"),
    r("calendars", "-", "sec:calendars:4", Exp::Req("GET", "/api/cache/status"), "control-cache.js:53"),
    r("calendars", "-", "sec:calendars:5", Exp::Req("GET", "/api/household-schedules"), "control-household-schedules.js:30"),
    r("calendars", "-", "cal:quick", Exp::Req("GET", "/api/calendars"), "control-calendars.js:307"),
    r("calendars", "-", "cal:repair", Exp::Req("POST", "/api/calendars/manage/repair"), "control-calendars.js:60"),
    r("calendars", "-", "cal:pdiscover", Exp::Req("POST", "/api/calendars/private/discover"), "control-private-calendars.js"),
    r("calendars", "-", "cal:toggle:", Exp::Req("POST", "/api/calendars/toggle"), "control-calendars.js:120"),
    r("calendars", "-", "cal:appout:", Exp::Req("POST", "/api/calendars/manage/app-output"), "control-calendars.js:140"),
    r("calendars", "-", "cal:ptoggle:", Exp::Req("POST", "/api/calendars/toggle"), "control-private-calendars.js"),
    r("calendars", "-", "cal:pedit:", Exp::Req("POST", "/api/calendars/private/editable"), "control-private-calendars.js"),
    r("calendars", "-", "cal:psync:", Exp::Req("POST", "/api/calendars/private/sync"), "control-private-calendars.js"),
    r("calendars", "-", "cal:pdeact:", Exp::Req("POST", "/api/calendars/private/deactivate"), "control-private-calendars.js"),
    r("calendars", "-", "cal:restore:", Exp::Req("POST", "/api/calendars/manage/restore"), "control-calendars.js:257"),
    r("calendars", "-", "cal:wb:enabled", Exp::Body("POST", "/api/calendar/writeback/config", "\"enabled\""), "control-calendar-writeback.js"),
    r("calendars", "-", "cal:wb:pin", Exp::Body("POST", "/api/calendar/writeback/config", "requirePin"), "control-calendar-writeback.js"),
    r("calendars", "sec:calendars:1", "lay:start:", Exp::Body("POST", "/api/settings", "firstDayOfWeek"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:week:", Exp::Body("POST", "/api/settings", "showIsoWeekNumbers"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:weeksBelow:", Exp::Body("POST", "/api/settings", "weeksBelow"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:weeksAbove:", Exp::Body("POST", "/api/settings", "weeksAbove"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:rowHeight:", Exp::Body("POST", "/api/settings", "rowHeight"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:sidebarWidth:", Exp::Body("POST", "/api/settings", "sidebarWidth"), "control-navigation.js:31"),
    r("calendars", "sec:calendars:1", "lay:typography", Exp::Tab("display"), "control-calendars.js:40"),
    r("calendars", "sec:calendars:2", "cal:moon:update", Exp::Req("POST", "/api/moon/update"), "control-location-lock.js:33"),
    r("calendars", "sec:calendars:3", "calh:refresh", Exp::Req("GET", "/api/cache/status"), "control-cache.js:90"),
    r("calendars", "sec:calendars:3", "calh:sync", Exp::Req("POST", "/api/calendars/sync"), "control-calendars-logs.js:57"),
    r("calendars", "sec:calendars:3", "calh:rebuild", Exp::Body("POST", "/api/cache/rebuild", "\"force\":true"), "control-cache.js:60"),
    r("calendars", "sec:calendars:4", "cal:cache:rebuild", Exp::Body("POST", "/api/cache/rebuild", "\"force\":true"), "control-cache.js:60"),
    r("calendars", "sec:calendars:4", "cal:cache:clear", Exp::Body("POST", "/api/cache/rebuild", "\"clear\":true"), "control-cache.js:66"),
    r("calendars", "sec:calendars:5", "hsc:add:0", Exp::NoReq, "control-household-schedules.js:86"),
    r("calendars", "sec:calendars:5", "hsc:add:1", Exp::NoReq, "control-household-schedules.js:86"),
    r("calendars", "sec:calendars:5", "hsc:rule:edit:", Exp::NoReq, "control-household-schedules.js:86"),
    r("calendars", "sec:calendars:5", "hsc:toggle:", Exp::Req("POST", "/api/household-schedules"), "control-household-schedules.js:102"),
    r("calendars", "sec:calendars:5", "hsc:remove:", Exp::Req("POST", "/api/household-schedules"), "control-household-schedules.js:102"),
    // ===== Messages =====================================================================
    r("content", "-", "sec:content:0", Exp::Req("GET", "/api/compliments"), "control-lazy-loader.js"),
    r("content", "-", "sec:content:1", Exp::Req("GET", "/api/temporary-messages"), "control-message-schedules.js"),
    r("content", "-", "sec:content:2", Exp::Req("GET", "/api/scheduled-messages"), "control-message-schedules.js"),
    r("content", "-", "sec:content:3", Exp::Req("GET", "/api/birthdays"), "control-special-feeds.js"),
    r("content", "-", "sec:content:4", Exp::Req("GET", "/api/celebrations"), "control-special-feeds.js"),
    r("content", "-", "sec:content:5", Exp::Req("GET", "/api/compliments"), "control-content-osk.js:202"),
    r("content", "-", "sec:content:6", Exp::Req("GET", "/api/message-sources"), "control-special-feeds.js"),
    r("content", "-", "sec:content:7", Exp::Req("GET", "/api/message-sources"), "control-special-feeds.js"),
    // FX67-1: both of these are `oskInput` fields, so the press must raise the live `#osk` on that
    // field (`showOSKFor`, `control-content-osk.js:90-100`) — before FX67 the page painted no
    // keyboard at all.
    r("content", "sec:content:0", "msg:search", Exp::Osk("msg:search"), "control-content-osk.js:97"),
    r("content", "sec:content:0", "msg:add", Exp::NoReq, "control-todo.js:249"),
    r("content", "sec:content:1", "msg:focus:", Exp::Osk("msg:focus:0"), "control-content-osk.js:97"),
    r("content", "sec:content:1", "msg:dur:", Exp::NoReq, "control-message-schedules.js"),
    r("content", "sec:content:1", "msg:weight:", Exp::NoReq, "control-todo.js:281"),
    r("content", "sec:content:1", "msg:temp-add", Exp::Req("POST", "/api/temporary-messages/add"), "control-message-schedules.js"),
    r("content", "sec:content:2", "msg:sched-add", Exp::NoReq, "control-message-schedules.js"),
    r("content", "sec:content:3", "msg:bday-add", Exp::NoReq, "control-special-feeds.js"),
    r("content", "sec:content:4", "msg:celeb-add", Exp::NoReq, "control-special-feeds.js"),
    r("content", "sec:content:5", "msg:drawer", Exp::NoReq, "control-content-osk.js"),
    r2("content", "sec:content:5", "msg:hide-all", Exp::Req("POST", "/api/compliments/defaults/remove-all"), "control-open-defaults.js"),
    r("content", "sec:content:5", "msg:restore-all", Exp::Req("POST", "/api/compliments/defaults/add-all"), "control-open-defaults.js"),
    // FX67-2: an OPEN drawer grows the card so the page's scroll extent holds every row (1.5.26
    // `#ctrlbuiltins .builtinlist{max-height:none;overflow:visible}`, `message-forms.css:147`), so a
    // row past the first screenful is reachable and its toggle posts. Before FX67 the body stopped
    // at the 48 px summary and `msg:toggle:<n>` only existed for the rows already on screen.
    Row { page: "content", card: "sec:content:5", tag: "msg:toggle:", setup: &["msg:drawer"], taps: 1, exp: Exp::Req("POST", "/api/compliments/defaults/toggle"), js: "control-content-osk.js:252", known: None },
    r("content", "sec:content:6", "msg:refresh", Exp::Req("GET", "/api/message-sources"), "control-special-feeds.js"),
    r("content", "sec:content:6", "msg:providers", Exp::NoReq, "control-special-feeds.js"),
    r("content", "sec:content:7", "msg:save-sel", Exp::Req("POST", "/api/message-sources"), "control-special-feeds.js"),
    // ===== Settings =====================================================================
    r("control", "-", "sec:0", Exp::Req("GET", "/api/lock/status"), "control-location-lock.js:224"),
    r("control", "-", "sec:1", Exp::Req("GET", "/api/location"), "control-location-lock.js"),
    r("control", "-", "sec:2", Exp::Req("GET", "/api/household/people"), "control-people.js"),
    r("control", "-", "sec:3", Exp::Req("GET", "/api/todo/status"), "control-todo.js:124"),
    r("control", "sec:0", "set:sec:set-pin", Exp::NoReq, "control-location-lock.js:119"),
    r("control", "sec:0", "set:sec:change-pin", Exp::NoReq, "control-location-lock.js:119"),
    r("control", "sec:0", "set:sec:remove-pin", Exp::NoReq, "control-location-lock.js:119"),
    r("control", "sec:0", "set:sec:lock-now", Exp::Close, "control-location-lock.js:224"),
    r("control", "sec:0", "set:sec:timing:", Exp::Body("POST", "/api/lock/config", "timeout"), "control-location-lock.js:236"),
    r("control", "sec:1", "set:loc:edit", Exp::NoReq, "control-location-lock.js"),
    r("control", "sec:1", "set:loc:cancel", Exp::NoReq, "control-location-lock.js"),
    r("control", "sec:2", "set:people:add", Exp::NoReq, "control-people.js"),
    // FX66-1: Rename opens `peopleRenameForm` in place of the action row (the form's field and Save/
    // Cancel are asserted by `the_people_rename_button_opens_the_prefilled_form_and_saves_the_name`).
    r("control", "sec:2", "set:people:rename:", Exp::Rebuild, "control-people.js:316"),
    // FX66-2: the inactive-PIN / archive rows, now painted (the census roster has an ACTIVE person).
    // `Set inbox PIN` opens `peopleInboxPINForm` (`:317`); its keypad flow is asserted by
    // `the_people_inbox_pin_button_opens_the_keypad_and_posts_the_set_route`.
    r("control", "sec:2", "set:people:pin:p2", Exp::Rebuild, "control-people.js:317"),
    r("control", "sec:2", "set:people:pin-remove:p2", Exp::Rebuild, "control-people.js:318"),
    r("control", "sec:2", "set:people:archive:p2", Exp::Rebuild, "control-people.js:320"),
    Row { page: "control", card: "sec:2", tag: "set:people:confirm-archive:p2", setup: &["set:people:archive:p2"], taps: 1, exp: Exp::Req("POST", "/api/household/people"), js: "control-people.js:259", known: None },
    Row { page: "control", card: "sec:2", tag: "set:people:confirm-pin-remove:p2", setup: &["set:people:pin-remove:p2"], taps: 1, exp: Exp::Req("POST", "/api/household/people/inbox-pin/remove"), js: "control-people.js:252", known: None },
    Row { page: "control", card: "sec:2", tag: "set:people:cancel:p2", setup: &["set:people:archive:p2"], taps: 1, exp: Exp::Rebuild, js: "control-people.js:264", known: None },
    r("control", "sec:2", "set:people:restore:", Exp::Req("POST", "/api/household/people"), "control-people.js"),
    r("control", "sec:2", "set:people:remove:", Exp::NoReq, "control-people.js"),
    r("control", "sec:2", "osk:people:add", Exp::Osk("osk:people:add"), "control-people.js"),
    r("control", "sec:3", "set:todo:src:local", Exp::Req("POST", "/api/todo/source"), "control-todo.js:179"),
    Row { page: "control", card: "sec:3", tag: "set:todo:src:microsoft", setup: &[], taps: 1, exp: Exp::Req("POST", "/api/todo/source"), js: "control-todo.js:184", known: Some("D31: the source switch itself is wired; the Microsoft linking panel below it is painted INERT on purpose") },
    r("control", "sec:3", "set:todo:dock:on", Exp::Req("POST", "/api/todo/dock"), "control-todo.js:266"),
    r("control", "sec:3", "set:todo:dock:off", Exp::Req("POST", "/api/todo/dock"), "control-todo.js:266"),
    r("control", "sec:3", "set:todo:slot:", Exp::Req("POST", "/api/todo/dock/slots"), "control-todo.js:277"),
    r("control", "sec:3", "set:todo:save:", Exp::Req("POST", "/api/todo/map"), "control-todo.js:314"),
    r("control", "sec:3", "set:todo:create", Exp::Msg("Enter a list name first."), "control-todo.js:249"),
    r("control", "sec:3", "osk:todo:new", Exp::Osk("osk:todo:new"), "control-content-osk.js:97"),
    // ===== System ======================================================================
    r("system", "-", "sec:0", Exp::Req("GET", "/api/update/status"), "control-updates.js"),
    r("system", "-", "sec:1", Exp::Req("GET", "/api/system-update/status"), "control-system-actions.js"),
    r("system", "-", "sec:2", Exp::Req("GET", "/api/terminal/status"), "control-terminal-profile.js"),
    r("system", "-", "sec:3", Exp::Req("GET", "/api/action-history"), "control-calendars-logs.js:151"),
    r("system", "-", "sec:4", Exp::Req("GET", "/api/doctor/status"), "control-status-health.js"),
    r("system", "-", "sec:5", Exp::NoReq, "control-system-actions.js"),
    r("system", "sec:0", "sys:update-check", Exp::Req("GET", "/api/update/status"), "control-updates.js:87"),
    r2("system", "sec:0", "sys:update-run", Exp::Req("POST", "/api/update"), "control-updates.js:253"),
    r("system", "sec:0", "sys:update-log", Exp::Req("GET", "/api/update/log"), "control-updates.js:271"),
    r("system", "sec:0", "sys:backup-create", Exp::Req("POST", "/api/backup"), "control-backups.js:108"),
    r("system", "sec:0", "sys:backups", Exp::NoReq, "control-backups.js:112"),
    Row { page: "system", card: "sec:0", tag: "sys:track", setup: &[], taps: 6, exp: Exp::Req("POST", "/api/update/track/toggle"), js: "control-updates.js:47", known: None },
    r("system", "sec:1", "sys:pkg-refresh", Exp::Req("GET", "/api/system-update/status"), "control-system-actions.js"),
    r("system", "sec:1", "sys:pkg-log", Exp::Req("GET", "/api/logs"), "control-calendars-logs.js:151"),
    r2("system", "sec:1", "sys:pkg-run", Exp::Req("POST", "/api/system-update"), "control-system-actions.js:21"),
    r("system", "sec:2", "sys:term-open", Exp::Req("POST", "/api/terminal/open"), "control-terminal-profile.js:64"),
    r("system", "sec:2", "sys:term-refresh", Exp::Req("GET", "/api/terminal/status"), "control-terminal-profile.js"),
    r("system", "sec:3", "sys:history-refresh", Exp::Req("GET", "/api/action-history"), "control-calendars-logs.js:151"),
    r("system", "sec:4", "sys:diag-check", Exp::Body("POST", "/api/doctor", "\"plan\":false"), "control-status-health.js:118"),
    r("system", "sec:4", "sys:diag-plan", Exp::Body("POST", "/api/doctor", "\"plan\":true"), "control-status-health.js:118"),
    r2("system", "sec:4", "sys:diag-repair", Exp::Body("POST", "/api/doctor", "\"fix\":true"), "control-status-health.js:118"),
    r("system", "sec:4", "sys:diag-memory", Exp::Req("GET", "/api/memory/status"), "control-calendars-logs.js:120"),
    r("system", "sec:4", "sys:diag-export", Exp::Req("POST", "/api/diagnostics"), "control-status-health.js:145"),
    r2("system", "sec:5", "sys:power-off", Exp::Req("POST", "/api/poweroff"), "control-system-actions.js:132"),
    r2("system", "sec:5", "sys:power-reboot", Exp::Req("POST", "/api/reboot"), "control-system-actions.js:132"),
    r2("system", "sec:5", "sys:power-update", Exp::Req("POST", "/api/system-update"), "control-system-actions.js:21"),
];

fn row_for(page: &str, tag: &str) -> Option<&'static Row> {
    ROWS.iter().find(|row| {
        row.page == page && if row.tag.ends_with(':') { tag.starts_with(row.tag) } else { tag == row.tag }
    })
}

// ---- gate 1: the bank ---------------------------------------------------------------------------

#[test]
fn every_painted_control_has_a_census_row() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mut missing: Vec<String> = Vec::new();
    let mut total = 0;
    for (page, _) in TABS {
        let mut c = Cen::on(stub(), page);
        for (tag, card) in c.bank() {
            total += 1;
            if row_for(page, &tag).is_none() {
                missing.push(format!("{page} / {card} / {tag}"));
            }
        }
    }
    assert!(total > 100, "the bank enumeration must be non-vacuous, saw {total} tags");
    assert!(missing.is_empty(), "controls painted with no census row:\n{}", missing.join("\n"));
}

// ---- gate 2: every painted hit pressed ----------------------------------------------------------

/// Press one row's tag (with its sub-state set up) and check the effect.
fn check(c: &mut Cen, tag: &str, row: &Row) -> Result<(), String> {
    if row.card != "-" {
        c.open_card(row.card);
    }
    for step in row.setup {
        c.press(step);
    }
    let mut p = c.press(tag);
    for _ in 1..row.taps {
        p = c.press(tag);
    }
    let has = |m: &str, path: &str| p.reqs.iter().any(|q| q.method == m && q.path.split('?').next().unwrap_or("") == path);
    match row.exp {
        Exp::Req(m, path) => {
            if !has(m, path) {
                return Err(format!("`{tag}` sent no {m} {path}; saw {:?}", p.reqs.iter().map(|q| format!("{} {}", q.method, q.path)).collect::<Vec<_>>()));
            }
        }
        Exp::Body(m, path, text) => {
            if !p.reqs.iter().any(|q| q.method == m && q.path.split('?').next().unwrap_or("") == path && q.body.contains(text)) {
                return Err(format!("`{tag}` sent no {m} {path} with `{text}`; saw {:?}", p.reqs.iter().map(|q| format!("{} {} {}", q.method, q.path, q.body)).collect::<Vec<_>>()));
            }
        }
        Exp::NoReq => {
            if !p.reqs.is_empty() {
                return Err(format!("`{tag}` must not send a request; saw {:?}", p.reqs.iter().map(|q| format!("{} {}", q.method, q.path)).collect::<Vec<_>>()));
            }
        }
        Exp::Inert => {
            if p.tap != TapOut::Hit(0) || !p.reqs.is_empty() {
                return Err(format!("`{tag}` must be inert (the JS returns early); got {:?} and {} requests", p.tap, p.reqs.len()));
            }
        }
        Exp::Close => {
            if p.tap != TapOut::Outside || !p.closed {
                return Err(format!("`{tag}` must close the console; got {:?} closed={}", p.tap, p.closed));
            }
        }
        Exp::Tab(t) => {
            let want = TABS.iter().find(|(s, _)| s == &t).map(|(_, tb)| *tb).expect("a census page");
            if p.tab != want { return Err(format!("`{tag}` must switch to {t}; landed on {:?}", p.tab)); }
        }
        Exp::Shows(t) => {
            if !p.hits.iter().any(|h| h == t) { return Err(format!("`{tag}` must paint `{t}`; hits {:?}", p.hits)); }
        }
        Exp::Osk(t) => {
            if p.osk.as_deref() != Some(t) { return Err(format!("`{tag}` must open the keyboard on `{t}`; got {:?}", p.osk)); }
        }
        Exp::Pin => {
            if !p.locked { return Err(format!("`{tag}` must show the PIN pad")); }
        }
        Exp::Msg(t) => {
            if !p.msg.contains(t) { return Err(format!("`{tag}` must paint a line containing `{t}`; got `{}`", p.msg)); }
        }
        Exp::Rebuild => {
            if p.tap != TapOut::Edited { return Err(format!("`{tag}` must repaint the page; got {:?}", p.tap)); }
        }
    }
    Ok(())
}

#[test]
fn every_painted_control_does_what_its_1_5_26_handler_does() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mut failures: Vec<String> = Vec::new();
    let mut pressed = 0;
    for (page, _) in TABS {
        let tags: Vec<String> = {
            let mut c = Cen::on(stub(), page);
            c.bank().into_iter().map(|(t, _)| t).collect()
        };
        let mut done: Vec<usize> = Vec::new();
        for tag in tags {
            let Some(row) = row_for(page, &tag) else { continue }; // gate 1 names it
            let row_id = ROWS.iter().position(|x| std::ptr::eq(x, row)).expect("the row lives in ROWS");
            // A generated family (`msg:toggle:0..243`) shares ONE handler: its first painted member
            // is pressed, and the bank gate still demands a row for every member.
            if row.tag.ends_with(':') && done.contains(&row_id) {
                continue;
            }
            done.push(row_id);
            if let Some(why) = row.known {
                eprintln!("KNOWN {page} `{tag}`: {why}");
                continue;
            }
            let mut c = Cen::on(stub(), page);
            if let Err(e) = check(&mut c, &tag, row) {
                failures.push(format!("{page} `{tag}` ({}): {e}", row.js));
            }
            pressed += 1;
        }
    }
    assert!(pressed >= 100, "the press sweep must be non-vacuous, pressed {pressed}");
    assert!(failures.is_empty(), "controls that did not do what 1.5.26 does:\n{}", failures.join("\n"));
}

// ---- the fixed controls' own gates --------------------------------------------------------------

/// FX61 FIX 1 — `cal:reload`, the Calendar Manager error card's only control.
///
/// 1.5.26: `ctrlSetError(wrap,"Calendar Manager unavailable",error,[cbtn("Try again","",()=>renderCtrlCalendarManager(wrap))])`
/// (`control-calendars.js:279`). The painter emitted `cal:reload` but no router claimed it, so the
/// button did nothing: the card could never be retried without closing the console.
#[test]
fn the_calendar_manager_error_card_retries_its_read() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let st = stub();
    st.manage_down.store(true, Ordering::SeqCst);
    let mut c = Cen::on(st, "calendars");
    c.open_card("sec:calendars:0");
    assert!(c.visible("cal:reload").is_some(), "the error card paints its `Try again` button");
    c.stub.log.lock().unwrap().clear();
    c.stub.manage_down.store(false, Ordering::SeqCst); // the server is back
    let p = c.press("cal:reload");
    assert!(p.reqs.iter().any(|q| q.method == "GET" && q.path == "/api/calendars/manage"),
        "`Try again` must re-read the manager document; saw {:?}", p.reqs.iter().map(|q| format!("{} {}", q.method, q.path)).collect::<Vec<_>>());
    assert!(c.visible("cal:reload").is_none(), "the answered card replaces the error state");
}

/// FX61 FIX 2 — the Overview Health-check card's `Run health check` left on the blocking
/// `control_api::run_doctor` call, freezing the frame thread for the whole check and skipping
/// 1.5.26's intro line (`ctrlMsg("Running health check…")`, `control-status-health.js:116`).
#[test]
fn run_health_check_leaves_on_the_request_lane_with_its_intro_line() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mut c = Cen::on(stub(), "overview");
    c.open_card("sec:health");
    // 1.5.26 paints the intro BEFORE the await (`:116`), so read the line before the lane answers.
    let r = c.reveal("act:doctor").expect("the button is pressable");
    let (x, y) = centre(r);
    c.stub.log.lock().unwrap().clear();
    c.s.tap_control(x, y, 1_797_000_002_000, &mut c.rp);
    let intro = c.s.control.as_ref().unwrap().msg.clone();
    assert!(intro.contains("Running health check"), "the intro line is painted before the answer; got `{intro}`");
    c.s.settle_ctl(3_000, &mut c.rp);
    std::thread::sleep(std::time::Duration::from_millis(4));
    let p = Pressed {
        tap: TapOut::Edited,
        reqs: c.stub.log.lock().unwrap().clone(),
        tab: c.s.control.as_ref().unwrap().tab,
        msg: c.s.control.as_ref().unwrap().msg.clone(),
        closed: false,
        hits: Vec::new(),
        osk: None,
        locked: false,
    };
    assert!(p.msg.contains("Healthy"), "the answer's summary label replaces the intro; got `{}`", p.msg);
    assert!(p.reqs.iter().any(|q| q.method == "POST" && q.path == "/api/doctor" && q.body.contains("\"fix\":false")),
        "the check is posted with both flags false; saw {:?}", p.reqs.iter().map(|q| format!("{} {} {}", q.method, q.path, q.body)).collect::<Vec<_>>());
    assert!(p.reqs.iter().any(|q| q.method == "GET" && q.path == "/api/doctor/status"),
        "the summary is re-read after the check (`:121-123`)");
}

/// FX66-3 — the Dashboard-typography TARGET picker. 1.5.26 keeps the selected target in
/// `CTRL_DASHBOARD_TYPOGRAPHY_TARGET` and re-renders the whole card against it
/// (`control-dashboard-typography.js:66-90`): the picker's `.on` moves, the editor's `Current:` line,
/// its size/weight/font selection and its note all read THAT target's keys
/// (`DASHBOARD_TYPOGRAPHY_TARGETS.clock.keys` = `clockTextSize/Weight/Font`). Before FX66-3 the picker
/// painted `TARGETS[0]` forever and every row wrote the Calendar keys.
#[test]
fn the_typography_picker_edits_the_selected_target() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mut c = Cen::on(stub(), "display");
    c.open_card("sec:display:2");
    // The default is `calendar` (`:12`), so target 0 paints `.on`.
    let k0 = c.s.control_build.as_ref().unwrap().keys.clone();
    assert!(k0.iter().any(|k| k.contains("dashboard-typography-target.on") && k.ends_with("[0]")), "calendar is the initial target");
    // Switch to `clock` (`:5`): a repaint, no request.
    let p = c.press("typ:target:1");
    assert!(p.reqs.is_empty(), "the picker is local state; saw {:?}", p.reqs.iter().map(|q| q.path.clone()).collect::<Vec<_>>());
    assert_eq!(c.s.control.as_ref().unwrap().display.as_ref().unwrap().typo_target, 1, "the selection is console state");
    let k = c.s.control_build.as_ref().unwrap().keys.clone();
    assert!(k.iter().any(|s| s.contains("dashboard-typography-target.on") && s.ends_with("[1]")), "the picker highlights Clock & date: {k:?}");
    assert!(!k.iter().any(|s| s.contains("dashboard-typography-target.on") && s.ends_with("[0]")), "and only that one");
    // Re-pressing the selected target is inert (`if(id===…) return;`).
    let again = c.press("typ:target:1");
    assert_eq!(again.tap, TapOut::Hit(0), "the active target does nothing");
    // Its rows now write the CLOCK keys: size index 4 is +2 (`:5` `sizes:[[-2,…],[2,"Extra large"]]`).
    let p = c.press("typ:size:4");
    let body = p.reqs.iter().find(|q| q.method == "POST" && q.path == "/api/settings").map(|q| q.body.clone()).unwrap_or_default();
    let sent: serde_json::Value = serde_json::from_str(&body).unwrap_or_default();
    assert_eq!(sent["clockTextSize"], serde_json::json!(2), "the size row writes clockTextSize:\n{body}");
    assert_eq!(sent["calendarTextSize"], serde_json::json!(0), "and leaves the Calendar size alone:\n{body}");
    let p = c.press("typ:weight:0");
    let sent: serde_json::Value = serde_json::from_str(&p.reqs.iter().find(|q| q.method == "POST").map(|q| q.body.clone()).unwrap_or_default()).unwrap_or_default();
    assert_eq!(sent["clockTextWeight"], serde_json::json!(400), "clock weights start at 400 (`:5`)");
    let p = c.press("typ:font:4");
    let sent: serde_json::Value = serde_json::from_str(&p.reqs.iter().find(|q| q.method == "POST").map(|q| q.body.clone()).unwrap_or_default()).unwrap_or_default();
    assert_eq!(sent["clockTextFont"], serde_json::json!("mono"), "the font row writes clockTextFont");
    assert_eq!(sent["calendarTextFont"], serde_json::json!("default"), "the Calendar font is untouched");
}

/// FX66-4 — the Weather & alerts monitor toggle now PERSISTS. 1.5.26 patches the whole
/// `weatherAlerts` object (`ctrlSaveProfileOwned("weatherAlerts",{...alerts,enabled:!on},…)`,
/// `control-display-weather.js:44`); the shared settings serializer used to rebuild only its 35-key
/// literal, so the nested object left the console as nothing and the toggle snapped back on the next
/// read. The wire body must carry the flip WITH the object's sibling keys, the untouched keys of the
/// document must survive, and a second press must flip straight back.
#[test]
fn the_alert_monitoring_toggle_persists_with_its_sibling_keys() {
    if no_fonts() { eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set"); return; }
    let mut c = Cen::on(stub(), "display");
    c.open_card("sec:display:3");
    let body_of = |p: &Pressed| p.reqs.iter().find(|q| q.method == "POST" && q.path == "/api/settings").map(|q| q.body.clone());
    let p = c.press("wx:monitor");
    let body = body_of(&p).unwrap_or_else(|| panic!("the toggle posts /api/settings; saw {:?}", p.reqs.iter().map(|q| format!("{} {}", q.method, q.path)).collect::<Vec<_>>()));
    let sent: serde_json::Value = serde_json::from_str(&body).expect("the settings body is JSON");
    assert_eq!(sent["weatherAlerts"]["enabled"], serde_json::json!(false), "the flip rides the body:\n{body}");
    assert_eq!(sent["weatherAlerts"]["minSeverity"], serde_json::json!("moderate"), "the object is patched WHOLE, siblings included:\n{body}");
    let doc = c.s.control.as_ref().expect("state").settings.raw.clone();
    assert_eq!(doc["radarProvider"], serde_json::json!("auto"), "a key neither modelled nor patched survives the save");
    let p = c.press("wx:monitor");
    let body = body_of(&p).unwrap_or_default();
    let back: serde_json::Value = serde_json::from_str(&body).expect("the settings body is JSON");
    assert_eq!(back["weatherAlerts"]["enabled"], serde_json::json!(true), "the second press flips it back — the first one stuck:\n{body}");
    assert_eq!(back["weatherAlerts"]["minSeverity"], serde_json::json!("moderate"), "{body}");
}