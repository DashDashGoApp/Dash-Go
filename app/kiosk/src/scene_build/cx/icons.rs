//! The console's line icons: one 24-unit grid, one stroke weight. An icon is markup plus a colour,
//! so the raster cache keys on both and a theme change repaints it.
pub(crate) fn paths(name: &str) -> &'static str {
    match name {
        "home" => r#"<path d="M4 11l8-7 8 7v9h-5v-6H9v6H4z"/>"#,
        "display" => r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#,
        "cal" => r#"<rect x="4" y="5" width="16" height="15" rx="2"/><path d="M4 10h16M8 3v4M16 3v4"/>"#,
        "msg" => r#"<path d="M4 5h16v11H11l-4 4v-4H4z"/>"#,
        "gear" => r#"<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2.2"/><circle cx="9" cy="17" r="2.2"/>"#,
        "sys" => r#"<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.1M7 16.5h.1M12 7.5h5M12 16.5h5"/>"#,
        "x" => r#"<path d="M6 6l12 12M18 6L6 18"/>"#,
        "ok" => r#"<path d="M5 12.500l4.500 4.500L19 7"/>"#,
        "warn" => r#"<path d="M12 4l9 16H3zM12 10v4M12 17v.1"/>"#,
        "bad" => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v6M12 16v.1"/>"#,
        "wifi" => r#"<path d="M3 9a13 13 0 0 1 18 0M6.500 13a8 8 0 0 1 11 0M10 16.700a3 3 0 0 1 4 0M12 20v.1"/>"#,
        "temp" => r#"<path d="M10 14V5a2 2 0 0 1 4 0v9a4 4 0 1 1-4 0z"/>"#,
        "ram" => r#"<rect x="3" y="7" width="18" height="9" rx="1.500"/><path d="M7 16v3M12 16v3M17 16v3M7 10v3M12 10v3M17 10v3"/>"#,
        "disk" => r#"<ellipse cx="12" cy="6" rx="8" ry="3"/><path d="M4 6v12c0 1.700 3.600 3 8 3s8-1.300 8-3V6M4 12c0 1.700 3.600 3 8 3s8-1.300 8-3"/>"#,
        "sync" => r#"<path d="M7 18a4.500 4.500 0 0 1-.6-8.900 6 6 0 0 1 11.500 1.400A3.800 3.800 0 0 1 17.500 18M12 11v9M8.800 17l3.200 3.200 3.200-3.200"/>"#,
        "eye" => r#"<path d="M2 12s3.600-6.500 10-6.500S22 12 22 12s-3.600 6.500-10 6.500S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#,
        "moon" => r#"<path d="M19 14.500A8 8 0 0 1 9.500 5 8 8 0 1 0 19 14.500z"/>"#,
        "power" => r#"<path d="M12 3v9M7 6.500a8 8 0 1 0 10 0"/>"#,
        "refresh" => r#"<path d="M20 12a8 8 0 1 1-2.300-5.600M20 3v5h-5"/>"#,
        "minus" => r#"<path d="M5 12h14"/>"#,
        "plus" => r#"<path d="M5 12h14M12 5v14"/>"#,
        "edit" => r#"<path d="M4 20h4L19 9l-4-4L4 16z"/>"#,
        "trash" => r#"<path d="M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13"/>"#,
        "search" => r#"<circle cx="11" cy="11" r="6"/><path d="M16 16l4 4"/>"#,
        "next" => r#"<path d="M9 5l7 7-7 7"/>"#,
        "prev" => r#"<path d="M15 5l-7 7 7 7"/>"#,
        "down" => r#"<path d="M5 9l7 7 7-7"/>"#,
        "up" => r#"<path d="M5 15l7-7 7 7"/>"#,
        "term" => r#"<path d="M5 7l5 5-5 5M12 18h7"/>"#,
        "log" => r#"<path d="M6 3h9l4 4v14H6zM9 12h6M9 16h6"/>"#,
        "lock" => r#"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#,
        "pin" => r#"<path d="M12 21s7-6.500 7-11a7 7 0 1 0-14 0c0 4.500 7 11 7 11z"/><circle cx="12" cy="10" r="2.500"/>"#,
        "box" => r#"<path d="M4 8l8-4 8 4v8l-8 4-8-4zM4 8l8 4 8-4M12 12v8"/>"#,
        "tree" => r#"<path d="M12 3l5 7h-3l4 6H6l4-6H7zM12 16v5"/>"#,
        "link" => r#"<path d="M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1M14 10a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1"/>"#,
        "clock" => r#"<circle cx="12" cy="12" r="8.500"/><path d="M12 7v5l3.500 2"/>"#,
        _ => "",
    }
}

pub(crate) fn svg(name: &str, color: &str) -> String {
    let body = paths(name);
    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="{color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">{body}</svg>"#)
}
