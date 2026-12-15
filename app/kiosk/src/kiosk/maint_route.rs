//! F16 — the MAINTENANCE app's live-loop methods, split out of `app_route.rs` so that file stays
//! inside the 400-line guard. The `Session` FIELDS live there; open / rebuild / tap / effect /
//! escape live here, mirroring `family_route.rs`.
use serde_json::Value;

use crate::data::maint_api;
use crate::kiosk::apps::maint::{Act, MaintApp};
use crate::kiosk::apps::{self, lists::ListsApp};
use crate::data::todo_api::HttpTodo;
use crate::kiosk::app_route::Session;
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::kiosk::textfield::{Mode, TextField};
use crate::render::Replay;
use crate::scene_build::hit::BodyPaint;

impl Session {
    /// `openMaintenance` (`maintenance.js:157`): GET `/api/maintenance`, reset `view:"due"` and the
    /// person filter, then render. `None` when the GET fails (the shell keeps its placeholder).
    pub fn open_maint(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        let app = apps::by_id(id)?;
        let port = port?;
        let payload = maint_api::load(port)?;
        let m = MaintApp::open(maint_api::Maint::from_value(&payload));
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session {
            app, lists, wheel: None, wheel_body: None, family: None, family_body: None, chalk: None,
            maint: Some(m), maint_body: None, routines: None, routines_body: None, auth: None, port: Some(port), host, items: Vec::new(),
            builds: 0, field_sig: String::new(), panel, drag: Default::default(), control: None, control_build: None, theme: String::new(),
        };
        s.rebuild(rp);
        Some(s)
    }

    /// `rebuild`'s maintenance arm: the form's inputs become the OSK's fields, then the body.
    pub(crate) fn rebuild_maint(&mut self, rp: &mut Replay) {
        let Session { maint, maint_body, host, items, builds, field_sig, theme, .. } = self;
        let Some(m) = maint.as_ref() else { return };
        let sig = match m.form.as_ref() {
            Some(f) => format!("{}|{}", f.kind, f.task),
            None => String::new(),
        };
        let mut fields = std::mem::take(&mut host.fields);
        if sig.is_empty() {
            fields.clear();
        } else if *field_sig != sig || fields.is_empty() {
            fields = form_fields(m);
        }
        *field_sig = sig;
        *items = host.frame_with(rp, &mut |key, r, rp| {
            let b = m.build_body_themed(key, r, theme, rp);
            let paint = BodyPaint { items: b.items.clone(), content_h: b.content_h, hits: b.hits.clone(), fields: b.fields.clone() };
            *maint_body = Some(b);
            paint
        });
        host.fields = fields;
        *builds += 1;
    }

    /// The Maintenance press: resolve the tag against the LAST painted body, read the form's inputs
    /// back into the draft, and post exactly 1.5.26's body.
    pub(crate) fn tap_maint(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        // The tab strip is painted ABOVE the scroller (`.mt-panel`'s second grid row), so its hit
        // boxes are already screen-space: resolve them before `host.tap` adds the scroll offset
        // to every body hit. 1.5.26 keeps the tabs put while `.mt-body` scrolls.
        if let Some(tag) = self.maint_body.as_ref().and_then(|b| {
            b.hits.iter().find(|h| h.tag.starts_with("tab:") && h.within(x, y)).map(|h| h.tag.clone())
        }) {
            let act = self.maint.as_mut().map(|m| m.tap(&tag)).unwrap_or(Act::None);
            self.apply_maint(act, rp);
            return TapOut::Edited;
        }
        let out = self.host.tap(x, y, now_ms, rp);
        match out {
            TapOut::Hit(i) => {
                let tag = self.host.hits.get(i).map(|h| h.tag.clone()).unwrap_or_default();
                let act = match self.maint.as_mut() {
                    None => Act::None,
                    Some(m) => {
                        if tag == "save" {
                            let vals: Vec<String> = self.host.fields.iter().map(|f| f.value().to_string()).collect();
                            if m.form.as_ref().is_some_and(|f| f.is_task()) {
                                let get = |i: usize| vals.get(i).cloned().unwrap_or_default();
                                m.set_task_text(&get(0), &get(1));
                                m.set_task_numbers(&get(2), &get(3));
                            } else if let Some(v) = vals.first() {
                                m.set_date(v);
                            }
                            match m.save_body(None) {
                                Some((path, body)) => Act::Write { path, body },
                                None => Act::None,
                            }
                        } else {
                            m.tap(&tag)
                        }
                    }
                };
                let close = matches!(act, Act::Close);
                self.apply_maint(act, rp);
                if close { return TapOut::Outside }
                TapOut::Edited
            }
            TapOut::Submitted => {
                // `#osk`'s submit = the focused input's value is already in `host.fields`; run Save.
                let mut act = Act::None;
                if let Some(m) = self.maint.as_mut()
                    && m.form.is_some() {
                        let vals: Vec<String> = self.host.fields.iter().map(|f| f.value().to_string()).collect();
                        if m.form.as_ref().is_some_and(|f| f.is_task()) {
                            let get = |i: usize| vals.get(i).cloned().unwrap_or_default();
                            m.set_task_text(&get(0), &get(1));
                            m.set_task_numbers(&get(2), &get(3));
                        } else if let Some(v) = vals.first() {
                            m.set_date(v);
                        }
                        if let Some((path, body)) = m.save_body(None) { act = Act::Write { path, body }; }
                    }
                self.apply_maint(act, rp);
                self.rebuild(rp);
                TapOut::Submitted
            }
            TapOut::Edited | TapOut::Osk => { self.rebuild(rp); out }
            other => other,
        }
    }

    /// One Maintenance effect: the PUBLIC write and the repaint.
    fn apply_maint(&mut self, act: Act, rp: &mut Replay) {
        let port = self.port;
        match act {
            Act::None => {}
            Act::Rebuild => self.rebuild(rp),
            Act::Close => {}
            // FX51: `mutate`'s POST leaves on the app's lane; the press paints `Saving…` and the
            // answer (`accept`, or the server's own line) is adopted per frame.
            Act::Write { path, body } => {
                if let (Some(p), Some(m)) = (port, self.maint.as_mut()) {
                    m.begin_write(p, &path, &body);
                }
                self.rebuild(rp);
            }
        }
    }

    /// Escape for an open Maintenance app: confirm → form → the slot's own dismiss.
    pub(crate) fn escape_maint(&mut self, rp: &mut Replay) -> bool {
        if self.host.escape(rp) {
            self.rebuild(rp);
            return true;
        }
        let consumed = self.maint.as_mut().is_some_and(|m| m.escape());
        if consumed { self.rebuild(rp); }
        consumed
    }
}

/// The form's OSK targets: title / note / every / due, or the single date.
fn form_fields(m: &MaintApp) -> Vec<TextField> {
    let Some(f) = m.form.as_ref() else { return Vec::new() };
    if f.is_task() {
        let s = |k: &str| match f.draft.get(k) {
            Some(Value::String(v)) => v.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        let every = match f.draft.get("cadence").and_then(|c| c.get("every")) {
            Some(Value::String(v)) => v.clone(),
            Some(other) => other.to_string(),
            None => String::new(),
        };
        vec![
            TextField::new("Task name", &s("title"), Mode::Text).maxlen(120).submit_label("Save"),
            TextField::new("Optional note", &s("note"), Mode::Text).maxlen(280).submit_label("Save"),
            TextField::new("Every", &every, Mode::Numbers).submit_label("Save"),
            TextField::new("Next due date", &s("nextDueOn"), Mode::Date).submit_label("Save"),
        ]
    } else {
        let label = if f.kind == "complete" { "Completed on" } else { "Next due date" };
        vec![TextField::new(label, &f.date, Mode::Date).submit_label("Save")]
    }
}
