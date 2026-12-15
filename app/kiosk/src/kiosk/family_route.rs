//! F15 — the FAMILY BOARD's live-loop methods, split out of `app_route.rs` so that file stays
//! inside the 400-line guard. The `Session` FIELDS live there; the family app's open / rebuild /
//! tap / effect / escape seams live here.
use crate::data::family_api;
use crate::kiosk::apps::family::{Act as FAct, FamilyApp};
use crate::kiosk::apps::{self, lists::ListsApp};
use crate::data::todo_api::HttpTodo;
use crate::kiosk::app_route::Session;
use crate::kiosk::osk_host::{OskHost, TapOut};
use crate::kiosk::textfield::{Mode, TextField};
use crate::render::Replay;
use crate::scene_build::hit::BodyPaint;
use crate::time::tz::Zone;

/// The host wall clock in epoch ms (the board's label zone is the default local zone).
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}


impl Session {
    /// `openFamilyBoard` (`family-board.js:169-171`): GET `/api/family-board`, reset the view, the
    /// form, the confirm panel and every inbox field, then render. `None` when the GET fails — the
    /// kiosk keeps the shell's placeholder rather than mounting a board with no household.
    pub fn open_family(id: &str, port: Option<u16>, vp: (f64, f64), profile: &str, rp: &mut Replay) -> Option<Session> {
        let app = apps::by_id(id)?;
        let port = port?;
        let payload = family_api::load(port)?;
        let fam = FamilyApp::open(family_api::Board::from_value(&payload));
        let lists = ListsApp::new("todo", Box::new(HttpTodo::new(port)))?;
        let host = OskHost::over(app, Vec::new(), vp, profile);
        let panel = [0.0, 0.0, vp.0, vp.1];
        let mut s = Session { app, lists, wheel: None, wheel_body: None, family: Some(fam), family_body: None, chalk: None, maint: None, maint_body: None, routines: None, routines_body: None, auth: None, port: Some(port), host, items: Vec::new(), builds: 0, field_sig: String::new(), panel, drag: Default::default(), control: None, control_build: None, theme: String::new() };
        s.rebuild(rp);
        Some(s)
    }


    /// `rebuild`'s family arm: the field the OSK types into, then the body through the host.
    pub(crate) fn rebuild_family(&mut self, rp: &mut Replay) {
        let Session { family, family_body, host, items, builds, field_sig, theme, .. } = self;
        // FX78: a session whose family state was cleared (a close raced the rebuild) leaves the last
        // composed frame alone instead of panicking the frame step (FX28 counts three in 60 s).
        let Some(f) = family.as_ref() else { return };
        let sig = match (f.form.as_ref(), f.draft.as_ref()) {
            (Some(form), _) => format!("form|{}|{}", form.mode, form.id),
            (None, Some(_)) => "draft".to_string(),
            _ => String::new(),
        };
        let mut fields = std::mem::take(&mut host.fields);
        if sig.is_empty() {
            fields.clear();
        } else if *field_sig != sig || fields.is_empty() {
            fields.clear();
            let value = f.form.as_ref().map(|x| x.text.clone()).or_else(|| f.draft.as_ref().map(|d| d.text.clone())).unwrap_or_default();
            fields.push(TextField::new("Household message", &value, Mode::Text).maxlen(320).submit_label("Save"));
        }
        *field_sig = sig;
        let (z, now) = (Zone::load_default(), now_ms());
        // The app root's box is `position:fixed;inset:0`, so its width IS the viewport width —
        // the body's `@media(max-width:760px)` row branch keys on it.
        let vw = self.panel[2];
        *items = host.frame_with(rp, &mut |key, r, rp| {
            let b = f.build_body_themed_at(key, r, &z, now, theme, vw, rp);
            let paint = BodyPaint { items: b.items.clone(), content_h: b.content_h, hits: b.hits.clone(), fields: b.fields.clone() };
            *family_body = Some(b);
            paint
        });
        host.fields = fields;
        *builds += 1;
    }

    /// The Family Board's press: `tap` resolves it against the LAST painted body, the app's own
    /// state machine decides the effect, and the loop posts exactly 1.5.26's body before repainting.
    pub(crate) fn tap_family(&mut self, x: f64, y: f64, now_ms: i64, rp: &mut Replay) -> TapOut {
        let out = self.host.tap(x, y, now_ms, rp);
        match out {
            TapOut::Hit(i) => {
                let tag = self.host.hits.get(i).map(|h| h.tag.clone()).unwrap_or_default();
                let field = self.host.fields.first().map(|f| f.value().to_string());
                let act = match self.family.as_mut() {
                    None => FAct::None,
                    Some(f) if tag == "save" => {
                        if let Some(v) = field.as_deref() { f.set_text(v); }
                        FAct::Write { path: f.save_endpoint().to_string(), body: f.save_body(field.as_deref()) }
                    }
                    Some(f) => f.tap(&tag),
                };
                let close = matches!(act, FAct::Close);
                self.apply_family(act, rp);
                if close { return TapOut::Outside }
                TapOut::Edited
            }
            TapOut::Submitted => {
                let mut act = FAct::None;
                if let Some((_, value)) = self.host.submits.pop()
                    && let Some(f) = self.family.as_mut()
                        && f.form.is_some() {
                            f.set_text(&value);
                            act = FAct::Write { path: f.save_endpoint().to_string(), body: f.save_body(Some(&value)) };
                        }
                self.apply_family(act, rp);
                self.rebuild(rp);
                TapOut::Submitted
            }
            TapOut::Edited | TapOut::Osk => {
                self.rebuild(rp);
                out
            }
            other => other,
        }
    }

    /// One Family Board effect: the request leaves on the board's OWN lane (FX51) and the answer is
    /// adopted per frame by [`FamilyApp::poll_lane`]. 1.5.26 paints `Saving…`/`Unlocking inbox…` and
    /// keeps the form (or the PIN card) up; `state.busy` refuses a second press while one is out.
    fn apply_family(&mut self, act: FAct, rp: &mut Replay) {
        let port = self.port;
        match act {
            FAct::None => {}
            FAct::Rebuild => self.rebuild(rp),
            FAct::Close => {}
            FAct::Write { path, body } => {
                if let (Some(p), Some(f)) = (port, self.family.as_mut()) {
                    f.begin_write(p, &path, &body);
                }
                self.rebuild(rp);
            }
            FAct::Inbox { path, body, token } => {
                if let (Some(p), Some(f)) = (port, self.family.as_mut()) {
                    f.begin_inbox(p, &path, &body, &token);
                }
                self.rebuild(rp);
            }
            FAct::Unlock { person_id, pin } => {
                if let (Some(p), Some(f)) = (port, self.family.as_mut()) {
                    f.begin_unlock(p, &person_id, &pin);
                }
                self.rebuild(rp);
            }
        }
    }


    /// Escape for an open Family Board.
    pub(crate) fn escape_family(&mut self, rp: &mut Replay) -> bool {
        if self.host.escape(rp) {
            self.rebuild(rp);
            return true;
        }
        let consumed = self.family.as_mut().is_some_and(|f| f.escape());
        if consumed { self.rebuild(rp); }
        consumed
    }
}