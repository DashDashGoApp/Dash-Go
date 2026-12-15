//! F22f — the Dashboard Control console's SYSTEM page (`#ctrlpage-system`): six
//! `details.ctrlsec` cards inside ONE `div.ctrlstack#ctrlstack-system`.
//!
//! DOM (`app/index.html:133-140`), in document order — the `details.ctrlsec[i]` owner index:
//! 0 Update / Restore / Backup (`.ctrlsec-maintenance`, `data-lazy="update"`), 1 System update
//! (`.ctrlsec-systemupdate`), 2 Terminal access (`.ctrlsec-terminal`), 3 Recent actions
//! (`.ctrlsec-history`), 4 Diagnostics (`.ctrlsec-diagnostics`), 5 Power & updates
//! (`.ctrlsec-power`, no `data-lazy` — it is built with the tab, `renderCtrlPowerActions`
//! `control-system-actions.js:122-136`).
//!
//! Layout: `#ctrl .ctrlstack{display:flex;flex-direction:column;gap:12px}` and
//! `.ctrlstack>.ctrlsec{margin:0}` (`layout.css:102-110`), so the cards are 12 px apart and the
//! FIRST card starts at the page's own content top (no 12 px leading margin — `control.rs` seeds the
//! cursor with `page[1]+12` for the pages whose cards carry `margin:12px 0`; this page subtracts it).
use super::control::{ControlSpec, Painter};
use super::control_overview::{body_rail, page_root, section};
use super::keys::seg;
use super::Rect;

/// The four lazy cards' live models plus the two output consoles' text. `None` keeps a card's body
/// empty, which is exactly what a `data-lazy` card that never opened paints.
pub struct SystemView<'a> {
    pub update: Option<&'a crate::data::system_api::UpdateModel>,
    pub pkg: Option<&'a crate::data::system_api::SysUpdate>,
    pub terminal: Option<&'a crate::data::system_api::Terminal>,
    pub history: Option<&'a [crate::data::system_api::Action]>,
    /// `ctrlupdatelog`'s text — only present while the console is open.
    pub update_log: Option<&'a str>,
    /// `ctrlsystemupdatelog`'s text.
    pub pkg_log: Option<&'a str>,
    /// `ctrlmemory`'s text (the Diagnostics card's own console).
    pub mem_log: Option<&'a str>,
    /// `details.ctrlbackupcard[open]`.
    pub backups_open: bool,
    /// The tag whose confirm window is open (`dashConfirmTap`, `tap.js:224`).
    pub armed: Option<&'a str>,
}

impl SystemView<'_> {
    /// True while `tag` is the armed confirm.
    pub fn armed(&self, tag: &str) -> bool {
        self.armed == Some(tag)
    }
}

/// One System card: its summary label and CSS class (`app/index.html:133-140`).
pub(crate) struct Sec {
    pub title: &'static str,
    pub class: &'static str,
    /// `data-lazy` value; `""` for the Power card, which is not lazy.
    pub lazy: &'static str,
}

pub(crate) const SECTIONS: [Sec; 6] = [
    Sec { title: "Update / Restore / Backup", class: "ctrlsec-maintenance", lazy: "update" },
    Sec { title: "System update", class: "ctrlsec-systemupdate", lazy: "systemupdate" },
    Sec { title: "Terminal access", class: "ctrlsec-terminal", lazy: "terminal" },
    Sec { title: "Recent actions", class: "ctrlsec-history", lazy: "history" },
    Sec { title: "Diagnostics", class: "ctrlsec-diagnostics", lazy: "diagnostics" },
    Sec { title: "Power & updates", class: "ctrlsec-power", lazy: "" },
];

/// The page. `cursor` is the absolute content y (`page[1] + 12 - scroll`).
pub(crate) fn system(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = page_root(root, "system");
    let stack = format!("{root}>{}", seg_own("div", &["ctrlstack"], "ctrlstack-system", 0));
    let mut y = *cursor - 12.0;
    for (i, sec) in SECTIONS.iter().enumerate() {
        let classes = ["ctrlsec", sec.class];
        let key = format!("{stack}>{}", seg("details", &classes, None, i));
        let open = spec.system_open == Some(i);
        let tag = format!("{i}");
        y = section(p, sec.title, &key, &tag, page, y, open, spec.profile, |p, top| {
            body(p, spec, i, &key, &body_rail(page), page, top)
        });
        y += 12.0;
    }
    *cursor = y - 12.0;
    *cursor
}

fn seg_own(tag: &str, classes: &[&str], id: &str, idx: usize) -> String {
    seg(tag, classes, Some(id), idx)
}

/// One card's body: its `div.ctrlsecbody` (padding `0 16px 16px`) then the card's own host.
///
/// An OPEN output console adds `hasoutputconsole` to the card's own `.ctrlsecbody`
/// (`ctrlShowOutputConsole` → `wrap.parentElement.classList.add`, `control-core.js:99`) and that
/// class re-declares `padding-bottom:18px` (`console-shell-tabs.css:16-18`), i.e. +2 on the card's
/// tail; the console wrap then lives at the body's own content box, full body width.
fn body(p: &mut Painter, spec: &ControlSpec, idx: usize, key: &str, rail: &(f64, f64), page: Rect, top: f64) -> f64 {
    let (bx, bw) = *rail;
    let sv = spec.system;
    let out = match idx {
        0 => sv.and_then(|s| s.update_log).is_some(),
        1 => sv.and_then(|s| s.pkg_log).is_some(),
        4 => sv.and_then(|s| s.mem_log).is_some(),
        _ => false,
    };
    let body_classes: Vec<&str> = if out { vec!["ctrlsecbody", "hasoutputconsole"] } else { vec!["ctrlsecbody"] };
    let body = format!("{key}>{}", seg("div", &body_classes, None, 0));
    let body_box = (page[0] + 29.0, page[2] - 58.0);
    let tail = if out { 2.0 } else { 0.0 };
    // `data-lazy`: a card's body exists only after its first toggle (`control-lazy-loader.js`), so
    // a card that has never opened paints an empty host. The Power card is NOT lazy.
    //
    // FX26d (`control_overview::section`): a CLOSED card never runs its body closure at all, so
    // this guard can only be reached by the OPEN card — where it is true (the open card is the one
    // whose `data-lazy` payload was fetched). It stays as the lazy contract's own witness: the day
    // something builds a body for a card that never opened, a card must still paint an empty host.
    let loaded = spec.system_open == Some(idx) || SECTIONS[idx].lazy.is_empty();
    if !loaded {
        return 0.0;
    }
    match idx {
        0 => super::control_sys_update::body(p, spec, &body, bx, bw, body_box, top) + tail,
        1 => match sv.and_then(|s| s.pkg.as_ref()) {
            Some(st) => super::control_sys_pkg::body(p, spec, st, &host(&body, "ctrlsystemupdate"), bx, bw, body_box, top) + tail,
            None => 0.0,
        },
        2 => match spec.system.as_ref().and_then(|s| s.terminal.as_ref()) {
            Some(st) => super::control_sys_misc::terminal_body(p, st, &host(&body, "ctrlterminal"), bx, bw, top),
            None => 0.0,
        },
        3 => super::control_sys_misc::history_body(p, sv.and_then(|s| s.history.as_deref()).unwrap_or(&[]), &host(&body, "ctrlhistory"), bx, bw, top),
        4 => super::control_sys_diag::body(p, spec, &host(&body, "ctrldiag"), bx, bw, top) + tail,
        // FX108: `power_body` returns an ABSOLUTE bottom (`top + h`) while every other arm returns
        // a RELATIVE height — `section()` sized the card to `SEC_BODY_TOP + (top + h) + SEC_TAIL`,
        // a several-hundred-px blank below the buttons. Power is closed in every System capture,
        // so the open geometry was never gated.
        _ => super::control_sys_pkg::power_body(p, sv.and_then(|s| s.armed), &host(&body, "ctrlpoweractions"), bx, bw, top) - top,
    }
}

/// The card's `div#<id>` host: `#ctrl .ctrlsecbody>div` is capped at `min(100%,1190px)` and centred.
fn host(body: &str, id: &str) -> String {
    format!("{body}>{}", seg("div", &[], Some(id), 0))
}
