//! FX57 — the Display page's ADOPT TABLE: what each answer MEANS.
//!
//! Split out of `control_display.rs` for the 400-line guard. Every arm writes exactly the state the
//! old blocking body wrote, in the old order; the settings patch is the one arm that can UNDO
//! something — a refused `POST /api/settings` restores the snapshot taken before `applySettings`
//! ran, which is the revert the optimistic paint owes (`control-navigation.js:31`).
use crate::data::auth::AuthError;
use crate::data::display_api;
use crate::data::model::Settings;

use crate::kiosk::apps::control::Control;
use crate::kiosk::apps::control_pages::ctl_lane::{self, Out, Site};

use super::{After, themes_of};

/// Apply one Display answer. `true` = the page's state moved.
pub(crate) fn adopt(c: &mut Control, site: Site, out: Out) -> bool {
    // FX63-1: this answer IS the body a card was owed — the pre-answer paint (`control_disp_pending`)
    // ends here, whether the read succeeded or failed (1.5.26 replaces the loading card with the real
    // body or its own error card in the same `.then`). Only the answer that PAINTS a card clears its
    // bit: the settings document feeds cards 1/2/5 (their bodies are built from it), the weather and
    // maps reads feed 3 and 4, the catalogue feeds 0.
    let mask = owed_mask(site);
    if mask != 0
        && let Some(d) = c.display.as_mut() {
            d.owed &= !mask;
        }
    match site {
        ctl_lane::DISP_THEMES => themes(c, out),
        ctl_lane::DISP_CONFIG => match out {
            Out::Plain(Ok(v)) => {
                c.settings = Settings::from_value(&v);
                true
            }
            // A failed settings read leaves the boot document in place (1.5.26's `catch` paints the
            // card from whatever `CONFIG`/`SETTINGS` already hold).
            _ => false,
        },
        ctl_lane::DISP_PATCH => patch(c, out),
        ctl_lane::DISP_WEATHER => match out {
            Out::Auth(Ok(v)) => {
                c.weather = Some(display_api::WeatherAlerts::from_value(&v));
                true
            }
            Out::Auth(Err(e)) => {
                c.write_error = e.message();
                true
            }
            _ => false,
        },
        ctl_lane::DISP_MAPS => match out {
            Out::Auth(Ok(v)) => {
                c.maps = Some(display_api::MapCache::from_value(&v));
                true
            }
            Out::Auth(Err(e)) => {
                c.write_error = e.message();
                true
            }
            _ => false,
        },
        ctl_lane::DISP_MAPSW => {
            c.display.as_mut().map(|d| d.take(site));
            match out {
                Out::Auth(Ok(_)) => {
                    // `renderCtrlCache()` after every maps write (`control-cache.js:74-82`).
                    let (port, token) = (c.port(), c.token().unwrap_or_default());
                    ctl_lane::get_auth(port, &token, ctl_lane::DISP_MAPS, display_api::MAPS_STATUS_PATH);
                    true
                }
                Out::Auth(Err(e)) => {
                    c.write_error = e.message();
                    true
                }
                _ => false,
            }
        }
        ctl_lane::DISP_OFF | ctl_lane::DISP_ON => off_on(c, site, out),
        ctl_lane::DISP_THEME_W => theme_w(c, site, out),
        ctl_lane::DISP_SEASONAL => seasonal(c, site, out),
        ctl_lane::DISP_BASE => base(c, site, out),
        _ => false,
    }
}

/// `GET /api/themes`: the catalogue, plus the line a theme write owes.
fn themes(c: &mut Control, out: Out) -> bool {
    let Out::Auth(Ok(v)) = out else {
        return match out {
            Out::Auth(Err(AuthError::Locked)) => {
                c.relock();
                true
            }
            _ => false,
        };
    };
    let Some((list, current, base, seasonal)) = themes_of(&v) else { return false };
    let after = c.display.as_mut().and_then(|d| d.take(ctl_lane::DISP_THEMES));
    let (reset, keep) = match after {
        Some(After::Themes { reset_chosen, keep }) => (reset_chosen, keep),
        _ => (false, None),
    };
    if let Some(st) = c.display.as_mut() {
        st.themes = list;
        st.current = current.clone();
        st.base = base;
        st.seasonal = seasonal;
        if reset {
            st.chosen = current;
        }
        // The write's own local swap wins: `t.current=chosen` (`:96`) / `r.base` (`:115`).
        if let Some((cur, base)) = keep {
            if let Some(cur) = cur {
                st.current = cur;
            }
            if let Some(b) = base {
                st.base = b;
            }
        }
    }
    true
}

/// `POST /api/settings` — the applied patch stays on success; a refusal reverts it.
fn patch(c: &mut Control, out: Out) -> bool {
    let (before, weather) = match c.display.as_mut().and_then(|d| d.take(ctl_lane::DISP_PATCH)) {
        Some(After::Patch { before, weather }) => (*before, weather),
        _ => return false,
    };
    match out {
        Out::Unit(Ok(())) => {
            // The dashboard behind Control reads the saved document (`refresh::Pickup`).
            c.reload_calendars = true;
            if weather {
                // `loadWeather()` after the save (`control-display-weather.js:52`).
                let (port, token) = (c.port(), c.token().unwrap_or_default());
                ctl_lane::get_auth(port, &token, ctl_lane::DISP_WEATHER, display_api::WEATHER_PATH);
            }
            true
        }
        Out::Unit(Err(e)) if e == "locked" => {
            c.settings = before;
            c.relock();
            true
        }
        Out::Unit(Err(e)) => {
            // 1.5.26's `catch` re-renders from the last persisted document.
            c.settings = before;
            c.msg = e;
            true
        }
        _ => false,
    }
}

/// `requestDisplaySleep()` / `requestDisplayWake({override:true})` (`settings-display-sleep.js:49-75`).
fn off_on(c: &mut Control, site: Site, out: Out) -> bool {
    let announce = match c.display.as_mut().and_then(|d| d.take(site)) {
        Some(After::Off { announce }) => announce,
        _ => true,
    };
    let off = site == ctl_lane::DISP_OFF;
    match out {
        Out::Plain(Ok(_)) => {
            if announce {
                c.msg = if off { "Screen off requested. Touch should wake it." } else { "Screen wake requested." }.into();
            }
            true
        }
        Out::Plain(Err(e)) => {
            if announce {
                c.msg = if off { format!("Screen off failed: {e}") } else { format!("Screen wake failed: {e}") };
            }
            true
        }
        _ => false,
    }
}

/// `Apply` (`control-theme.js:84-100`): `applyTheme(chosen); t.current=chosen`, the catalogue
/// re-read (`delete CTRL_CACHE["/api/themes"]`, `:89`), then `Theme applied: <label>`.
fn theme_w(c: &mut Control, site: Site, out: Out) -> bool {
    let label = match c.display.as_mut().and_then(|d| d.take(site)) {
        Some(After::ThemeApply { label }) => label,
        _ => String::new(),
    };
    match out {
        Out::Auth(Ok(_)) => {
            if let Some(st) = c.display.as_mut() {
                st.current = st.chosen.clone();
                st.applied = st.chosen.clone();
                let cur = Some(st.chosen.clone());
                st.park(ctl_lane::DISP_THEMES, After::Themes { reset_chosen: false, keep: Some((cur, None)) });
            }
            c.msg = format!("Theme applied: {label}");
            reload_themes(c);
            true
        }
        Out::Auth(Err(e)) => {
            c.msg = e.message();
            true
        }
        _ => false,
    }
}

/// The seasonal toggle (`:102-111`): the RESPONSE's `enabled` picks the line, and the card RE-RENDERS
/// (`:109`), so `chosen=t.current`.
fn seasonal(c: &mut Control, site: Site, out: Out) -> bool {
    let want = match c.display.as_mut().and_then(|d| d.take(site)) {
        Some(After::Seasonal { want }) => want,
        _ => false,
    };
    match out {
        Out::Auth(Ok(v)) => {
            let on = v.get("enabled").and_then(serde_json::Value::as_bool).unwrap_or(want);
            if let Some(st) = c.display.as_mut() {
                st.seasonal = on;
                st.park(ctl_lane::DISP_THEMES, After::Themes { reset_chosen: true, keep: None });
            }
            c.msg = if on {
                "Seasonal auto-theming ON \u{2014} holiday themes apply automatically.".into()
            } else {
                "Seasonal auto-theming OFF \u{2014} the theme stays as set.".into()
            };
            reload_themes(c);
            true
        }
        Out::Auth(Err(e)) => {
            c.msg = e.message();
            true
        }
        _ => false,
    }
}

/// `Use selected theme as seasonal base` (`:112-122`): `r.applied` applies it now, `r.base` names
/// the between-holidays theme in both branches.
fn base(c: &mut Control, site: Site, out: Out) -> bool {
    let chosen = match c.display.as_mut().and_then(|d| d.take(site)) {
        Some(After::Base { chosen }) => chosen,
        _ => String::new(),
    };
    match out {
        Out::Auth(Ok(v)) => {
            let applied = v.get("applied").and_then(serde_json::Value::as_bool).unwrap_or(false);
            let base = v.get("base").and_then(serde_json::Value::as_str).unwrap_or(&chosen).to_string();
            if let Some(st) = c.display.as_mut() {
                st.base = base.clone();
                if applied {
                    st.current = chosen.clone();
                    st.applied = chosen.clone();
                }
                let keep = if applied { Some((Some(chosen), Some(base.clone()))) } else { Some((None, Some(base.clone()))) };
                st.park(ctl_lane::DISP_THEMES, After::Themes { reset_chosen: false, keep });
            }
            let label = crate::scene_build::control_disp_thememeta::theme_info(&base).0;
            c.msg = format!(
                "Between-holidays base set to {label}{}",
                if applied { " \u{2014} applied now." } else { " \u{2014} a holiday theme is active today; it returns to this afterward." }
            );
            reload_themes(c);
            true
        }
        Out::Auth(Err(e)) => {
            c.msg = e.message();
            true
        }
        _ => false,
    }
}

/// Which `details.ctrlsec` bits an answer clears (`DisplayState::owed`): the card whose body that
/// read paints. `DISP_CONFIG` is the settings document every card except Theme renders from, but
/// cards 3 and 4 wait for their OWN read (their pre-answer body is the loading card), so its bit is
/// theirs only.
fn owed_mask(site: Site) -> u8 {
    match site {
        ctl_lane::DISP_THEMES => 1 << 0,
        ctl_lane::DISP_CONFIG => (1 << 1) | (1 << 2) | (1 << 5),
        ctl_lane::DISP_WEATHER => 1 << 3,
        ctl_lane::DISP_MAPS => 1 << 4,
        _ => 0,
    }
}

/// `GET /api/themes` again after a write (`delete CTRL_CACHE["/api/themes"]`, `:89,104`).
fn reload_themes(c: &mut Control) {
    let (port, token) = (c.port(), c.token().unwrap_or_default());
    ctl_lane::get_auth(port, &token, ctl_lane::DISP_THEMES, "/api/themes");
}
