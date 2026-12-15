//! Control page: CONTENT — the Messages tab (`#ctrlpage-content`), eight `data-lazy` cards.
//!
//! This module is the page's ONLY entry point: `tap` routes every `sec:content:*` / `msg:*` /
//! `osk:*` tag into `apps::control_content`, and `paint` forwards to the page painter
//! (`scene_build/control_content.rs`). The shell (`apps/control.rs`) and the shared painter
//! (`scene_build/control.rs`) are untouched by this chunk.
use super::super::control::{Act, Control};
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

/// One press on the Messages page. `None` = not this page's tag.
pub(crate) fn tap(c: &mut Control, tag: &str, now_ms: i64) -> Option<Act> {
    let done = crate::kiosk::apps::control_content::tap(c, tag, now_ms)?;
    if !done.msg.is_empty() {
        c.msg = done.msg;
    }
    Some(done.act)
}

/// The page body (`#ctrlpage-content`), painted by `scene_build/control_content.rs`.
pub(crate) fn paint(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    crate::scene_build::control_content::content(p, spec, page, cursor, root)
}
