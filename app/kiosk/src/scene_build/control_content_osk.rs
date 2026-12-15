//! The Messages page's row-meta helper (split out of `control_content_ui` for the 400-line guard;
//! the page's live `#osk` panel is the console's own keyboard — `kiosk::control_route_osk` appends
//! it and `kiosk::apps::control_content_osk` drives it — so the dead in-panel keyboard painter this
//! module used to carry is gone, FX67-1).

/// `compMeta(c)` (`control-content-osk.js:201-210`): the row's dim meta line.
pub(crate) fn comp_meta(c: &serde_json::Value) -> String {
    let s = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let mut parts: Vec<String> = Vec::new();
    if !s("date").is_empty() {
        parts.push(format!("on {}", s("date")));
    }
    let w = c.get("weight").and_then(|v| v.as_i64()).unwrap_or(1);
    if w != 1 {
        parts.push(crate::kiosk::apps::control_content_form::weight_label(w));
    }
    if let Some(a) = c.get("when").and_then(|v| v.as_array()) {
        let v: Vec<String> = a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect();
        if !v.is_empty() {
            parts.push(v.join("/"));
        }
    }
    if c.get("holiday").and_then(|v| v.as_bool()).unwrap_or(false) {
        parts.push("holiday".into());
    }
    if let Some(sh) = c.get("share").and_then(|v| v.as_f64()) {
        parts.push(format!("share {}%", (sh * 100.0).round() as i64));
    }
    parts.join(" · ")
}
