//! F12-app-route — the LIVE-LOOP seam an OPEN APP needs, kept generic so every later app
//! (Grocery, Family Board, Chores, Routines, Control) reuses it:
//!
//! 1. **Taps go to the app.** While the overlay slot holds an app, a press inside the panel is
//!    resolved against the body's own painted boxes ([`Hit`]); the app's handler decides what the
//!    box means. Nothing here knows about tasks or lists.
//! 2. **Field taps open the keyboard.** [`OskHost::tap`] keeps the F9 precedence — keyboard caps,
//!    then a field, then a body hit, then dismiss — so a tap on the compose input focuses it and
//!    raises `#osk`, and a tap on a row while the keyboard is up still reaches the row.
//! 3. **Submit fires the app's handler.** `#osk`'s submit key returns [`TapOut::Submitted`]; the
//!    session hands that value to the app (`ListsApp::submit`) and repaints.
//! 4. **The panel and the close control come from the picture.** The dismiss box is read back off
//!    the painted shell (`button#<close-id>`), so the tap-outside/Escape semantics the slot already
//!    owns stay true to what is on screen.
//!
//! Repaint policy: the session owns the app STATE, so it also owns the rebuild. A press that
//! changed state produces a new display list and the caller re-opens the slot with
//! [`Session::overlay`] — the slot's `stamp()` moves, which is what makes the frame recompose.
use std::sync::Arc;

use crate::data::todo_api::HttpTodo;
use crate::kiosk::apps::chorewheel::ChoreWheelApp;
use crate::kiosk::apps::family::FamilyApp;
use crate::kiosk::apps::{lists::ListsApp, App};
use crate::scene_build::family::FamilyBody;
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::scene_build::chorewheel::WheelBody;
use crate::scene_build::hit::BodyPaint;
use crate::kiosk::overlay::{Overlay, OverlayKind};
use crate::kiosk::textfield::{Mode, TextField};
use crate::render::scene::Item;
use crate::render::Replay;

/// One live app: its registry entry, its state machine and the keyboard host composing its frame.
pub struct Session {
    pub app: &'static App,
    pub lists: ListsApp,
    /// The CHORE WHEEL body, when this session is that app (F14). `None` = the Lists session.
    pub wheel: Option<ChoreWheelApp>,
    /// The wheel body painted LAST — the picture a press is answered from (its hit rects).
    pub wheel_body: Option<WheelBody>,
    /// The FAMILY BOARD state machine, when this session is that app (F15).
    pub family: Option<FamilyApp>,
    /// The family body painted LAST (its hit rects answer a press).
    pub family_body: Option<FamilyBody>,
    /// The MAINTENANCE TRACKER state machine, when this session is that app (F16).
    pub maint: Option<crate::kiosk::apps::maint::MaintApp>,
    /// The maintenance body painted LAST (its hit rects answer a press).
    pub maint_body: Option<crate::scene_build::maint::MaintBody>,
    /// The ROUTINES state machine, when this session is that app (F16).
    pub routines: Option<crate::kiosk::apps::routines::RoutinesApp>,
    /// The routines body painted LAST (its hit rects answer a press).
    pub routines_body: Option<crate::scene_build::routines::RoutinesBody>,
    /// The CHALKBOARD drawing state, when this session is that app (F17).
    pub chalk: Option<crate::kiosk::apps::chalk::Chalk>,
    /// The F10 authenticated write client, for `/api/chalkboard` (a TOKEN route).
    pub auth: Option<crate::data::auth::AuthClient>,
    /// The control-server port the app's own routes live on (`/api/chore-wheel`).
    pub port: Option<u16>,
    /// F25-4: the ACTIVE dashboard theme slug — every app body and the shared shell paint from it.
    pub theme: String,
    pub host: OskHost,
    /// The last composed display list (shell + body + keyboard).
    pub items: Vec<Arc<Item>>,
    /// How many times the session recomposed — the repaint witness a test reads.
    pub builds: u32,
    /// The prompt the compose field was built for. A rebuild that leaves the prompt alone must NOT
    /// re-create the field: that would wipe what the keyboard has typed into it.
    pub(crate) field_sig: String,
    /// The app ROOT's box — `#listsapp` is `position:fixed;inset:0`, so
    /// `.lists-modal-backdrop{position:absolute;inset:0}` covers the WHOLE VIEWPORT and the modal is
    /// centred in it (the capture's backdrop is `[0,0,1920,1080]`, not the panel).
    pub(crate) panel: [f64; 4],
    /// The pointer drag in flight (F17 press→move→release; `kiosk::app_input` drives it).
    pub drag: crate::input::drag::Tracker,
    /// F22a: the Dashboard Control console's state machine, when this session is that console.
    pub control: Option<crate::kiosk::apps::control::Control>,
    /// The console frame painted LAST (its panel, page port and hits answer a press).
    pub control_build: Option<crate::scene_build::control::ControlBuild>,
}

impl Session {
    /// Open `id` as a live app. `None` when the app has no native body yet (the F8 placeholder
    /// shell stays open instead) or when there is no control server to read a list from.
    pub fn open(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, theme: &str, rp: &mut Replay) -> Option<Session> {
        let mut s = match id {
            "todo" | "grocery" => Session::open_lists(id, port, vp, profile, rp),
            "chore-wheel" => Session::open_wheel(id, port, vp, profile, &today_key(), rp),
            "family-board" => Session::open_family(id, port, vp, profile, rp),
            "chalkboard" => Session::open_chalk(id, port, vp, profile, rp),
            "maintenance" => Session::open_maint(id, port, vp, profile, rp),
            "routines" => Session::open_routines(id, port, vp, profile, rp),
            "dashboard-control" => Session::open_control(id, port, vp, profile, rp),
            _ => None,
        }?;
        // The constructors paint once before the theme is known; repaint so the FIRST frame is themed.
        s.set_theme(theme, rp);
        Some(s)
    }

    /// F25-4/F25-5: the ONE place the session's theme is written — the app body reads `self.theme`,
    /// the keyboard reads `host.theme`, and both repaint from it, so the two can never disagree.
    pub fn set_theme(&mut self, theme: &str, rp: &mut Replay) {
        self.theme = theme.to_string();
        self.host.theme = theme.to_string();
        self.rebuild(rp);
    }

    /// `openListsApp(slot)` — the same live app opened on an explicit SLOT (`todo`/`grocery`).
    /// The dock's task row and toolbar actions launch through here (`lists-dock.js:217-222`).
    pub fn open_slot(slot: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        Session::open_lists(slot, port, vp, profile, rp)
    }

    fn open_lists(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        let port = port?;
        let lists = ListsApp::new(id, Box::new(HttpTodo::new(port)))?;
        let app = lists.app;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session { app, lists, wheel: None, wheel_body: None, family: None, family_body: None, chalk: None, maint: None, maint_body: None, routines: None, routines_body: None, auth: None, port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(), panel, drag: Default::default(), control: None, control_build: None, theme: String::new() };
        s.lists.opened();
        s.rebuild(rp);
        Some(s)
    }

    /// Recompose the whole frame: shell + body through the host (which also appends the keyboard).
    pub fn rebuild(&mut self, rp: &mut Replay) {
        if self.control.is_some() { self.rebuild_control(rp); return; }
        if self.chalk.is_some() {
            self.rebuild_chalk(rp);
            return;
        }
        if self.maint.is_some() {
            self.rebuild_maint(rp);
            return;
        }
        if self.routines.is_some() {
            self.rebuild_routines(rp);
            return;
        }
        if self.family.is_some() {
            self.rebuild_family(rp);
            return;
        }
        if self.wheel.is_some() {
            self.rebuild_wheel(rp);
            return;
        }
        let Session { lists, host, items, builds, field_sig, panel, .. } = self;
        let mut fields = std::mem::take(&mut host.fields);
        // Re-create the compose input only when the PROMPT changed (a new add/edit/confirm); a
        // rebuild for any other reason keeps the value the keyboard has typed.
        let (label, value, sig) = match lists.prompt_field() {
            Some((label, value)) => (label.clone(), value,
                format!("{label}|{:?}", lists.st.prompt.as_ref().and_then(|p| p.task.clone()))),
            None => (String::new(), String::new(), String::new()),
        };
        if sig.is_empty() {
            fields.clear();
        } else if *field_sig != sig || fields.is_empty() {
            fields.clear();
            fields.push(TextField::new(&label, &value, Mode::Text).maxlen(120).submit_label("Save"));
        }
        *field_sig = sig;
        *items = host.frame_with(rp, &mut |key, rect, rp| lists.paint(key, rect, *panel, fields.first(), rp));
        host.fields = fields;
        *builds += 1;
    }

    /// `rebuild`'s chore-wheel arm (FX78: extracted from `rebuild` so the arm is reachable from a
    /// test — the arm's state guard used to be an `expect("wheel")`).
    pub(crate) fn rebuild_wheel(&mut self, rp: &mut Replay) {
        let Session { wheel, wheel_body, host, items, builds, field_sig, theme, .. } = self;
        // FX78: an arm whose state slot is empty (a close raced the rebuild) leaves the last composed
        // frame alone instead of panicking the frame step — FX28 counts three panics in 60 s as a storm.
        let Some(w) = wheel.as_ref() else { return };
        // The chore form's name input is the shell's ONE text field: 1.5.26 binds an
        // `<input class="oskfield">` and `revealOskForInput` raises the keyboard (`:194-196`).
        let (sig, value) = match w.form.as_ref() {
            Some(f) => (format!("chore|{}", f.id), f.name.clone()),
            None => (String::new(), String::new()),
        };
        if sig.is_empty() {
            host.fields.clear();
        } else if *field_sig != sig || host.fields.is_empty() {
            host.fields = vec![TextField::new("Chore name", &value, Mode::Text).maxlen(96).submit_label("Save")];
        }
        *field_sig = sig;
        *items = host.frame_with(rp, &mut |key, _r, rp| {
            let b = w.scene_themed(key, theme, rp);
            let fields: Vec<[f64; 4]> = b.hits.iter().filter(|(t, _)| t == "field:name").map(|(_, r)| *r).collect();
            let paint = BodyPaint { items: b.items.clone(), content_h: b.content_h, hits: Vec::new(), fields };
            *wheel_body = Some(b);
            paint
        });
        *builds += 1;
    }

    /// The clock THIS session's own timers speak, for the frame loop's seams (`surfaces::tap_app`,
    /// `app_route_seam::tick_open`). The Control console's idle window is WALL-clock — `open_control`
    /// pins `control_route::now_ms()` into `last_input_ms` (`POPUP_IDLE_MS`,
    /// `popup-overlays.js:2,33-40`) — while every other app counts the loop's MONOTONIC
    /// `host.now_ms()`. Handing the console the loop's value made its very first frame look 56 years
    /// idle: `tick` closed it, `tick_open` re-opened the closed surface, and every press (the
    /// device's Display tab, its close control) answered `Act::None`.
    pub fn clock(&self, loop_now: i64) -> i64 {
        if self.control.is_some() { crate::kiosk::control_route::now_ms() } else { loop_now }
    }

    /// The slot overlay for the current frame: panel + close box read back off the painted shell.
    pub fn overlay(&self) -> Overlay {
        let dismiss = close_box(&self.items, self.app.close_id);
        Overlay::new(OverlayKind::App, self.items.clone(), self.host.panel).with_dismiss(dismiss).with_idle_close(self.chalk.is_none() && self.control.is_none())
    }

    /// A press at `(x, y)` inside the open app — the precedence lives in [`OskHost::tap`].
    pub fn tap(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        if self.control.is_some() { return self.tap_control(x, y, now_ms, rp); }
        // The shell's CLOSE control. Every household app paints it (`button#<close-id>`, the head
        // belongs to the SHELL) and `host.hits` carries only the BODY's boxes, so no app route can
        // ever see the press: `closeLists`/`closeFamilyBoard`/… were dead on the device (the
        // Grocery, Family and Routines X answered nothing). Read the box back off the picture —
        // the same rect the slot uses as its dismiss box (`overlay()`) — and hand it to the slot.
        if let Some(r) = close_box(&self.items, self.app.close_id)
            && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3] {
                return TapOut::Outside;
            }
        if self.chalk.is_some() {
            return self.tap_chalk(x, y, now_ms, rp);
        }
        if self.maint.is_some() {
            let p = self.host.panel;
            if x < p[0] || x >= (p[0] + p[2]) || y < p[1] || y >= (p[1] + p[3]) {
                return TapOut::Outside;
            }
            return self.tap_maint(x, y, now_ms, rp);
        }
        if self.routines.is_some() {
            let p = self.host.panel;
            if x < p[0] || x >= (p[0] + p[2]) || y < p[1] || y >= (p[1] + p[3]) {
                return TapOut::Outside;
            }
            return self.tap_routines(x, y, now_ms, rp);
        }
        if self.family.is_some() {
            let p = self.host.panel;
            if x < p[0] || x >= (p[0] + p[2]) || y < p[1] || y >= (p[1] + p[3]) {
                return TapOut::Outside;
            }
            return self.tap_family(x, y, now_ms, rp);
        }
        if self.wheel.is_some() {
            let p = self.host.panel;
            if x < p[0] || x >= (p[0] + p[2]) || y < p[1] || y >= (p[1] + p[3]) {
                return TapOut::Outside;
            }
            return self.tap_wheel(x, y, now_ms, rp);
        }
        let out = self.host.tap(x, y, now_ms, rp);
        match out {
            TapOut::Hit(i) => {
                let tag = self.host.hits.get(i).map(|h| h.tag.clone()).unwrap_or_default();
                // `Save` commits the compose field's value (`lists-actions.js:118-121`); the
                // confirmation card has no field, so its value is empty and `commit` deletes.
                let act = if tag == "save" {
                    let v = self.host.fields.first().map(|f| f.value().to_string()).unwrap_or_default();
                    self.lists.commit(Some(&v))
                } else {
                    self.lists.tap(&tag)
                };
                self.apply(act, now_ms, rp);
                // `listsSchedulePatchBatch()` — `if(timer)return`, so only the FIRST queued tap arms it.
                self.lists.arm_batch(now_ms.max(0) as u64);
                TapOut::Edited
            }
            TapOut::Submitted => {
                if let Some((field, value)) = self.host.submits.pop() {
                    let act = self.lists.submit(field, &value);
                    self.apply(act, now_ms, rp);
                } else {
                    self.rebuild(rp);
                }
                TapOut::Submitted
            }
            TapOut::Edited | TapOut::Osk => {
                self.rebuild(rp);
                out
            }
            other => other,
        }
    }

}

pub use super::app_route_seam::{close_box, on_input, refresh_open, tick_open, today_key};

/// The registry answer for "this app has a native body": the app's id when a live session can be
/// mounted for it, else `None` (the shell keeps its beta placeholder).
pub fn has_body(id: &str) -> bool { matches!(id, "todo" | "grocery" | "chore-wheel" | "family-board" | "chalkboard" | "maintenance" | "routines" | "dashboard-control") }

#[cfg(test)]
mod tests {
    use super::*;

    /// FX78: every route arm's `expect("<app state>")` (family/app) is now a `let Some(..) else { return }`.
    /// A session whose state slot is empty — a close control that raced the rebuild, which FX72's audit
    /// listed as "safe today, one refactor away from a frame-path panic" — must leave the last composed
    /// frame alone instead of panicking: FX28 contains one panic, but the guard counts three in 60 s as a
    /// storm and exits. RED on the base commit: every call below panicked there.
    #[test]
    fn every_route_returns_when_its_app_state_is_missing() {
        let app = crate::kiosk::apps::by_id("chore-wheel").expect("the wheel app is in the registry");
        let port = 9u16; // nothing dials: every arm returns before its first request
        let (vp, profile) = ((1920.0, 1080.0), "lite");
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port))).expect("a lists app");
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let mut s = Session {
            app, lists, wheel: None, wheel_body: None, family: None, family_body: None, chalk: None,
            maint: None, maint_body: None, routines: None, routines_body: None, auth: None,
            port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(),
            panel: [0.0, 0.0, vp.0, vp.1], drag: Default::default(), control: None,
            control_build: None, theme: String::new(),
        };
        let mut rp = Replay::new(Vec::new()); // no arm reaches a glyph: every one returns first
        s.rebuild_wheel(&mut rp);
        s.rebuild_family(&mut rp);
        s.rebuild_routines(&mut rp);
        s.rebuild_maint(&mut rp);
        s.rebuild_chalk(&mut rp);
        assert!(s.items.is_empty(), "an arm with no state must not compose a frame");
        assert_eq!(s.builds, 0, "an arm with no state must not claim a build");
    }
}
