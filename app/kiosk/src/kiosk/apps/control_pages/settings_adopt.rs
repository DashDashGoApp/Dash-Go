//! FX57 — the Settings page's ADOPT TABLE: what each card read and each write answer MEANS.
//!
//! Split out of `control_pages/control.rs` for the 400-line guard. Every arm writes exactly the
//! state the old blocking body wrote; a Security-card write's own re-read is SUBMITTED from here on
//! [`ctl_lane::SET_REREAD`], which is a different site from the console's `OPEN_LOCK` gate so the
//! two lock reads can never refuse each other.
use serde_json::{json, Value};

use crate::data::auth::AuthError;
use crate::data::control_api::LockStatus;
use crate::data::control_pin::PinMode;

use crate::kiosk::apps::control::Control;
use crate::kiosk::apps::control_pages::ctl_lane::{self, Out, Site};
use crate::kiosk::apps::control_pages::control::{After, put};

use super::reread_lock;

/// Apply one Settings answer. `true` = the page moved.
pub(crate) fn adopt(c: &mut Control, site: Site, out: Out) -> bool {
    let Out::Auth(r) = out else { return false };
    // FX59: this answer IS the body the card was owed — the pre-answer paint (`control_set_pending`)
    // ends here, whether the read succeeded or failed (1.5.26 replaces the loading card with the
    // real body or the error card in the same `.then`).
    if let Some(i) = card_of(site) {
        put(c, |s| s.owe(i, false));
    }
    match site {
        // The card's OWN lock read, and its re-read after a write: the same document feeds both the
        // card and the pad's `LockStatus` (`renderCtrlSecurity` + `controlLockStatus`).
        ctl_lane::SET_SECURITY | ctl_lane::SET_REREAD => match r {
            Ok(v) => {
                c.lock = LockStatus::from_value(&v);
                put(c, |s| {
                    if site == ctl_lane::SET_REREAD {
                        s.pin = None;
                    }
                    s.security = Some(v);
                });
                true
            }
            Err(AuthError::Locked) => {
                c.relock();
                true
            }
            // `read_lock`'s own fallback: a failed read is `{enabled:false}` (`:84-88`).
            Err(_) => {
                put(c, |s| s.security = Some(json!({ "enabled": false })));
                true
            }
        },
        ctl_lane::SET_LOCATION => match r {
            Ok(v) => {
                put(c, |s| s.location = Some(v));
                true
            }
            Err(e) => fail(c, e, "Location unavailable"),
        },
        ctl_lane::SET_PEOPLE => match r {
            Ok(v) => {
                put(c, |s| s.people = Some(v));
                true
            }
            Err(e) => fail(c, e, "People unavailable"),
        },
        ctl_lane::SET_TODO => match r {
            Ok(v) => {
                put(c, |s| s.todo = Some(v));
                true
            }
            Err(e) => fail(c, e, "Lists unavailable"),
        },
        ctl_lane::SET_GEO => match r {
            Ok(v) => {
                let empty = v.get("results").and_then(|r| r.as_array()).is_none_or(|a| a.is_empty());
                c.msg = if empty { "No matches \u{2014} try just the city name, no state/ZIP.".into() } else { "Pick the matching location.".into() };
                put(c, |s| s.geo = Some(v));
                true
            }
            Err(e) => fail(c, e, "Search failed"),
        },
        ctl_lane::SET_LOCKCFG => timing(c, r),
        ctl_lane::SET_PEOPLE_W => people(c, site, r),
        ctl_lane::SET_LOC_W => location(c, site, r),
        ctl_lane::SET_PIN => pin(c, site, r),
        _ => false,
    }
}

/// `applyTiming` (`control-location-lock.js:266-270`): merge the answer into the card, keep the pad's
/// status fresh (`CTRL_LOCK_STATUS`), then `PIN timing updated.`
fn timing(c: &mut Control, r: Result<Value, AuthError>) -> bool {
    c.settingspage.as_mut().map(|s| s.take(ctl_lane::SET_LOCKCFG));
    match r {
        Ok(v) => {
            let mut sec = c.settingspage.as_ref().and_then(|s| s.security.clone()).unwrap_or_else(|| json!({}));
            if let (Some(m), Some(o)) = (sec.as_object_mut(), v.as_object()) {
                for (k, val) in o {
                    m.insert(k.clone(), val.clone());
                }
            }
            c.lock = LockStatus::from_value(&sec);
            put(c, |s| s.security = Some(sec));
            c.msg = "PIN timing updated.".into();
            // `await renderCtrlSecurity()` (`:270`): the card re-reads the lock status.
            reread_lock(c);
            true
        }
        Err(e) => fail(c, e, "PIN timing update failed"),
    }
}

fn people(c: &mut Control, site: Site, r: Result<Value, AuthError>) -> bool {
    let (msg, intro) = match c.settingspage.as_mut().and_then(|s| s.take(site)) {
        Some(After::People { msg, fail }) => (msg, fail),
        _ => (String::from("People updated."), "People could not be updated."),
    };
    match r {
        Ok(v) => {
            c.msg = msg;
            put(c, |s| {
                s.people = Some(v);
                s.confirm = None;
                // `peopleControlMutate`'s success arm clears `editing`/`pinEditing` too (`:47-52`),
                // and `peopleInboxPinMutate` clears `pinEditing` (`:63-69`).
                s.rename = None;
                s.pin_form = None;
            });
            true
        }
        Err(e) => fail(c, e, intro),
    }
}

/// `setLocation` (`control-location-lock.js:158-166`): `r.moon.ok` decides the tail of the line.
fn location(c: &mut Control, site: Site, r: Result<Value, AuthError>) -> bool {
    let (lat, lon, city, label) = match c.settingspage.as_mut().and_then(|s| s.take(site)) {
        Some(After::Loc { lat, lon, city, label }) => (lat, lon, city, label),
        _ => (0.0, 0.0, String::new(), "this location".to_string()),
    };
    match r {
        Ok(v) => {
            let moon = v.get("moon").and_then(|x| x.get("ok")).and_then(|x| x.as_bool()) == Some(true);
            c.msg = format!("Location set to {label} \u{2014} updating weather.{}", if moon { " Moon calendar refreshed." } else { "" });
            put(c, |s| {
                s.location = Some(json!({ "lat": lat, "lon": lon, "locationName": city, "city": city }));
                s.geo = None;
            });
            true
        }
        Err(e) => fail(c, e, "Location update failed"),
    }
}

/// `submitPinForm` (`control-location-lock.js:161-167`): adopt the token, merge the answer into the
/// cached status, `PIN saved.`/`PIN removed.`, then the card's own re-read (which drops the form).
fn pin(c: &mut Control, site: Site, r: Result<Value, AuthError>) -> bool {
    let mode = match c.settingspage.as_mut().and_then(|s| s.take(site)) {
        Some(After::Pin { mode }) => mode,
        _ => PinMode::Set,
    };
    match r {
        Ok(v) => {
            if let Some(t) = v.get("token").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                crate::data::control_pin::adopt_token(&mut c.auth, t);
            }
            if mode == PinMode::Remove {
                // `if(mode==="remove"){ CTRL_TOKEN=""; SAFE_SESSION.remove(…) }` (`:162`).
                c.auth.clear_token();
            }
            let merged = merge(c.settingspage.as_ref().and_then(|s| s.security.clone()), &v);
            put(c, |s| {
                s.security = Some(merged);
                s.pin = None;
            });
            c.msg = if mode == PinMode::Remove { "PIN removed." } else { "PIN saved." }.into();
            reread_lock(c);
            true
        }
        Err(AuthError::Locked) => {
            put(c, |s| s.pin = None);
            c.relock();
            true
        }
        Err(e) => {
            // `catch(e){ drawNotice(e.message||String(e),"warn") }` (`:166`): digits kept.
            let notice = e.message();
            put(c, |s| {
                if let Some(f) = s.pin.as_mut() {
                    f.notice = notice;
                }
            });
            true
        }
    }
}

/// `{...old,...new}` — the shallow merge of a write's answer into the cached card model.
fn merge(old: Option<Value>, new: &Value) -> Value {
    let mut base = match old {
        Some(Value::Object(m)) => m,
        _ => serde_json::Map::new(),
    };
    if let Value::Object(m) = new {
        for (k, v) in m {
            base.insert(k.clone(), v.clone());
        }
    }
    Value::Object(base)
}

/// `locked` re-shows the pad; anything else is the page's intro plus the server's line.
fn fail(c: &mut Control, e: AuthError, intro: &str) -> bool {
    if e == AuthError::Locked {
        c.relock();
    } else {
        c.msg = format!("{intro}: {}", e.message());
    }
    true
}

/// Which `details.ctrlsec` a card READ belongs to (`control_set.rs::TITLES`' index): the site that
/// carries its body.
fn card_of(site: Site) -> Option<usize> {
    match site {
        // The card's own lock read and its re-read after a write both feed the Security card.
        ctl_lane::SET_SECURITY | ctl_lane::SET_REREAD => Some(0),
        ctl_lane::SET_LOCATION => Some(1),
        ctl_lane::SET_PEOPLE => Some(2),
        ctl_lane::SET_TODO => Some(3),
        _ => None,
    }
}
