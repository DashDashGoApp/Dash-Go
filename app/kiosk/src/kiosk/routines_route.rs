//! F16 — the ROUTINES app's live-loop methods, split out of `app_route.rs` (400-line guard).
use crate::data::routines_api;
use crate::kiosk::apps::routines::{Act, RoutinesApp};
use crate::kiosk::apps::{self, lists::ListsApp};
use crate::data::todo_api::HttpTodo;
use crate::kiosk::app_route::Session;
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::kiosk::textfield::{Mode, TextField};
use crate::render::Replay;
use crate::scene_build::hit::BodyPaint;

impl Session {
    /// `openRoutines` (`routines.js:68`): GET `/api/routines`, then the day for `date`, reset
    /// `view:"today"` / the form / the confirm / the expansion set.
    pub fn open_routines(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        let app = apps::by_id(id)?;
        let port = port?;
        let payload = routines_api::load(port)?;
        let mut data = routines_api::RData::default();
        data.apply(&payload);
        let date = routines_api::today_key();
        if let Some(day) = routines_api::load_day(port, &date) { data.day = day; }
        let r = RoutinesApp::open(data, &date);
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session {
            app, lists, wheel: None, wheel_body: None, family: None, family_body: None, chalk: None,
            maint: None, maint_body: None, routines: Some(r), routines_body: None, auth: None,
            port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(), panel,
            drag: Default::default(), control: None, control_build: None, theme: String::new(),
        };
        s.rebuild(rp);
        Some(s)
    }

    pub(crate) fn rebuild_routines(&mut self, rp: &mut Replay) {
        let Session { routines, routines_body, host, items, builds, field_sig, theme, .. } = self;
        let Some(r) = routines.as_ref() else { return };
        let sig = match r.form.as_ref() {
            Some(f) => format!("{}|{}", f.kind, f.id),
            None => String::new(),
        };
        let mut fields = std::mem::take(&mut host.fields);
        if sig.is_empty() {
            fields.clear();
        } else if *field_sig != sig || fields.is_empty() {
            // FX78: `sig` is non-empty exactly when the form exists, so the `None` arm is unreachable —
            // but the binding stays a guard, not an `expect`, so a future sig rule cannot panic a frame.
            if let Some(f) = r.form.as_ref() {
                fields = vec![
                    TextField::new("Routine name", &f.title, Mode::Text).maxlen(120).submit_label("Save"),
                    TextField::new("Optional note", &f.note, Mode::Text).maxlen(280).submit_label("Save"),
                    TextField::new("Checklist steps", &f.steps, Mode::Text).submit_label("Save"),
                ];
            }
        }
        *field_sig = sig;
        *items = host.frame_with(rp, &mut |key, rect, rp| {
            let b = r.build_body_themed(key, rect, theme, rp);
            let paint = BodyPaint { items: b.items.clone(), content_h: b.content_h, hits: b.hits.clone(), fields: b.fields.clone() };
            *routines_body = Some(b);
            paint
        });
        host.fields = fields;
        *builds += 1;
    }

    pub(crate) fn tap_routines(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        // The tab strip lives outside the scroller (`.rt-panel` row 2): screen-space hits first.
        if let Some(tag) = self.routines_body.as_ref().and_then(|b| {
            b.hits.iter().find(|h| h.tag.starts_with("tab:") && h.within(x, y)).map(|h| h.tag.clone())
        }) {
            let act = self.routines.as_mut().map(|r| r.tap(&tag)).unwrap_or(Act::None);
            self.apply_routines(act, rp);
            return TapOut::Edited;
        }
        let out = self.host.tap(x, y, now_ms, rp);
        match out {
            TapOut::Hit(i) => {
                let tag = self.host.hits.get(i).map(|h| h.tag.clone()).unwrap_or_default();
                let act = match self.routines.as_mut() {
                    None => Act::None,
                    Some(r) => {
                        if tag == "save" {
                            let vals: Vec<String> = self.host.fields.iter().map(|f| f.value().to_string()).collect();
                            let get = |i: usize| vals.get(i).cloned().unwrap_or_default();
                            let body = r.save_body(&get(0), &get(1), &get(2));
                            Act::Write { path: "/api/routines/items".into(), body }
                        } else {
                            r.tap(&tag)
                        }
                    }
                };
                let close = matches!(act, Act::Close);
                self.apply_routines(act, rp);
                if close { return TapOut::Outside }
                TapOut::Edited
            }
            TapOut::Submitted => {
                let mut act = Act::None;
                if let Some(r) = self.routines.as_mut()
                    && r.form.is_some() {
                        let vals: Vec<String> = self.host.fields.iter().map(|f| f.value().to_string()).collect();
                        let get = |i: usize| vals.get(i).cloned().unwrap_or_default();
                        act = Act::Write { path: "/api/routines/items".into(), body: r.save_body(&get(0), &get(1), &get(2)) };
                    }
                self.apply_routines(act, rp);
                self.rebuild(rp);
                TapOut::Submitted
            }
            TapOut::Edited | TapOut::Osk => { self.rebuild(rp); out }
            other => other,
        }
    }

    fn apply_routines(&mut self, act: Act, rp: &mut Replay) {
        let port = self.port;
        match act {
            Act::None => {}
            Act::Rebuild => self.rebuild(rp),
            Act::Close => {}
            // FX51: the day read leaves on the app's lane (`routines.js:24`), adopted per frame.
            Act::Day(date) => {
                if let Some(r) = self.routines.as_mut() {
                    r.date = date.clone();
                    r.initial_expansion = true;
                    if let Some(p) = port {
                        r.begin_day(p, &date);
                    }
                }
                self.rebuild(rp);
            }
            // FX51: `mutate`'s POST leaves on the lane; the press paints `Saving…`.
            Act::Write { path, body } => {
                if let (Some(p), Some(r)) = (port, self.routines.as_mut()) {
                    r.begin_write(p, &path, &body);
                }
                self.rebuild(rp);
            }
        }
    }

    pub(crate) fn escape_routines(&mut self, rp: &mut Replay) -> bool {
        if self.host.escape(rp) {
            self.rebuild(rp);
            return true;
        }
        let consumed = self.routines.as_mut().is_some_and(|r| r.escape());
        if consumed { self.rebuild(rp); }
        consumed
    }
}
