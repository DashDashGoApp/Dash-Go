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
