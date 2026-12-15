//! F27c — the Display page's **Theme** card writes (`control-theme.js:83-122`).
//!
//! The card is PAINTED from the live catalogue (`GET /api/themes`, gated by
//! `tests/control_display_live_a.rs`); its taps used to land in `control_display::patch_for`,
//! which only knows `vis:`/`typ:` and silently dropped `theme:*`. This module is the three real
//! writes — `POST /api/theme`, `/api/seasonal`, `/api/theme/base` — plus the state each one
//! moves. Every action re-reads `GET /api/themes` afterwards: that is the native form of
//! `delete CTRL_CACHE["/api/themes"]` + `checkTheme(true)` (`:89,92,104,106`), so a cached
//! catalogue is never repainted stale.
//!
//! The label table is `scene_build::control_disp_thememeta` (the generated `THEME_META` port of
//! `config-theme-meta.js`) — one source, shared with the painter, and
//! `tests/control_theme_writes.rs` pins the labels against the JS table.
use crate::scene_build::control_disp_thememeta as thememeta;

use serde_json::json;

use crate::kiosk::apps::control::{Act, Control};
use crate::kiosk::apps::control_display::After;
use crate::kiosk::apps::control_pages::ctl_lane;

impl Control {
    /// `theme:pick:SLUG` (`:48-54`): a LOCAL preview — `chosen=name`, the card's `sel` and the
    /// `Apply …` label move; NOTHING is sent.
    pub(crate) fn theme_pick(&mut self, slug: &str) {
        if let Some(st) = self.display.as_mut() {
            st.chosen = slug.to_string();
        }
    }

    /// `theme:act:0|1|2` — Apply, the seasonal rotation toggle, and the seasonal base.
    pub(crate) fn theme_act(&mut self, tag: &str) -> Act {
        match tag.strip_prefix("theme:act:").and_then(|i| i.parse::<usize>().ok()) {
            Some(0) => self.theme_apply(),
            Some(1) => self.theme_seasonal(),
            Some(2) => self.theme_base(),
            _ => Act::None,
        }
    }

    /// `Apply` (`:84-100`): the guard FIRST, then `POST /api/theme {name:chosen}`.
    fn theme_apply(&mut self) -> Act {
        let Some(st) = self.display.as_ref() else { return Act::None };
        let chosen = st.chosen.clone();
        // `if(chosen===t.current && chosen===CURRENT_THEME){ctrlMsg("That's already …");return;}`
        if chosen == st.current && chosen == st.applied {
            self.msg = "That's already the active theme.".into();
            return Act::Rebuild;
        }
        let label = thememeta::theme_info(&chosen).0;
        self.msg = format!("Applying {label}…");
        let (port, token) = (self.port(), self.token().unwrap_or_default());
        if ctl_lane::post_auth(port, &token, ctl_lane::DISP_THEME_W, "/api/theme", &json!({ "name": chosen }))
            && let Some(st) = self.display.as_mut() {
                st.park(ctl_lane::DISP_THEME_W, After::ThemeApply { label });
            }
        Act::Rebuild
    }

    /// The seasonal toggle (`:102-111`): the RESPONSE's `enabled` picks the message, not the request.
    /// Also the one action that RE-RENDERS (`renderCtrlTheme()`, `:109`), so `chosen=t.current`.
    fn theme_seasonal(&mut self) -> Act {
        let Some(st) = self.display.as_ref() else { return Act::None };
        let want = !st.seasonal;
        let (port, token) = (self.port(), self.token().unwrap_or_default());
        if ctl_lane::post_auth(port, &token, ctl_lane::DISP_SEASONAL, "/api/seasonal", &json!({ "enabled": want }))
            && let Some(st) = self.display.as_mut() {
                st.park(ctl_lane::DISP_SEASONAL, After::Seasonal { want });
            }
        Act::Rebuild
    }

    /// `Use selected theme as seasonal base` (`:112-122`): `r.applied` applies it now, and the
    /// sentence carries `r.base`'s label in both branches.
    fn theme_base(&mut self) -> Act {
        let Some(st) = self.display.as_ref() else { return Act::None };
        let chosen = st.chosen.clone();
        let (port, token) = (self.port(), self.token().unwrap_or_default());
        if ctl_lane::post_auth(port, &token, ctl_lane::DISP_BASE, "/api/theme/base", &json!({ "name": chosen }))
            && let Some(st) = self.display.as_mut() {
                st.park(ctl_lane::DISP_BASE, After::Base { chosen });
            }
        Act::Rebuild
    }
}
