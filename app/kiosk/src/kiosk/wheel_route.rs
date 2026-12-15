//! F14/F16 — the CHORE WHEEL's live-loop methods (open / tap / write / 409 reload), split out of
//! `app_route.rs` (pure move) so that file stays inside the 400-line guard. The `Session` FIELDS
//! live there.
use crate::data::{chores_api, todo_api::HttpTodo};
use crate::kiosk::app_route::Session;
use crate::kiosk::apps::chorewheel::{self as chw, ChoreWheelApp, Effect};
use crate::kiosk::apps::{self, lists::ListsApp};
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::render::Replay;

impl Session {
    /// `openChoreWheel` (`chore-wheel.js:262-273`): GET `/api/chore-wheel`, normalize it, reset the
    /// view/spin and render. `today` is `todayKey()`; the live path takes it from the host zone,
    /// the tests pin it ([`Session::open_wheel_at`]).
    pub fn open_wheel(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, today: &str, rp: &mut Replay) -> Option<Session> {
        let app = apps::by_id(id)?;
        let port = port?;
        // 1.5.26 paints its own error card when the GET fails; the kiosk keeps the shell's
        // placeholder instead of mounting a body with no household.
        let payload = chores_api::http_load(port).ok()?;
        let wheel = ChoreWheelApp::open(&payload, today, vp);
        // The Lists half stays PARKED: nothing paints it and `lists.paint` is never called, so a
        // wheel session owns no todo backend state (and `ListsApp::new` does no I/O).
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session { app, lists, wheel: Some(wheel), wheel_body: None, family: None, family_body: None, chalk: None, maint: None, maint_body: None, routines: None, routines_body: None, auth: None, port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(), panel, drag: Default::default(), control: None, control_build: None, theme: String::new() };
        s.rebuild(rp);
        Some(s)
    }

    /// The wheel's press: `tap` resolves it against the LAST painted body (the picture), and every
    /// effect 1.5.26 has — `View`/`Redraw` rebuild, `Close` dismisses the shell, `Write` POSTs the
    /// exact body and then applies `saveChange`'s outcome, `Reload` re-GETs after a 409.
    pub(crate) fn tap_wheel(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        // The form's name input is the shell's field: `revealOskForInput` focuses it and the OSK's
        // own caps take every press while it is up (`:194-205`).
        if !self.host.fields.is_empty() {
            let in_field = self.wheel_body.as_ref().is_some_and(|b| {
                b.hits.iter().any(|(t, r)| t == "field:name" && x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3])
            });
            if in_field || self.host.osk.is_open() {
                let out = self.host.tap(x, y, now_ms, rp);
                if out != TapOut::None {
                    if let (Some(w), Some(f)) = (self.wheel.as_mut(), self.host.fields.first()) && let Some(fo) = w.form.as_mut() { fo.name = f.value().to_string() }
                    self.rebuild(rp);
                    return out;
                }
            }
        }
        let Session { wheel, wheel_body, .. } = self;
        let (Some(w), Some(body)) = (wheel.as_mut(), wheel_body.as_ref()) else { return TapOut::None };
        let Some(eff) = w.tap(x, y, body) else { return TapOut::None };
        match eff {
            Effect::Close => TapOut::Outside, // `closeChoreWheel`: the shell dismisses
            Effect::Open | Effect::Redraw | Effect::View(_) => { self.rebuild(rp); TapOut::Edited }
            Effect::Reload => { self.reload_wheel(rp); TapOut::Edited }
            Effect::Write(wr) => { self.run_write(wr, now_ms, rp); TapOut::Edited }
        }
    }

    /// `saveChange`'s POST + both failure arms (`chore-wheel.js:208-213`) — on the lane (FX51): the
    /// press paints `setStatus(label)` and returns, the answer is adopted per frame.
    pub(crate) fn run_write(&mut self, wr: chw::Write, _now_ms: i64, rp: &mut Replay) {
        let Some(port) = self.port else { return };
        if let Some(w) = self.wheel.as_mut() {
            w.begin_write(port, &wr);
        }
        self.rebuild(rp);
    }

    /// `reloadAfterChoreConflict`: a fresh GET, whose two arms `apply_conflict` folds (on the lane).
    pub(crate) fn reload_wheel(&mut self, rp: &mut Replay) {
        if let (Some(p), Some(w)) = (self.port, self.wheel.as_mut()) {
            w.begin_reload(p);
        }
        self.rebuild(rp);
    }
}
