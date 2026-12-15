//! F3f-launcher — the nine launcher tile ICONS, split out of `launcher.rs` for line headroom
//! (F25-4 added the themed colour arguments; the art is unchanged).
//!
//! Ported from `app/ui/js/app-launcher.js:20-99` (`appIconChalkboard` … `appIconControl`) and
//! `household-app-loader.js:4-32` (`appIconFamilyBoard`/`appIconMaintenance`/`appIconChoreWheel`).
//! `appIconFrame` (`app-launcher.js:15-19`) is the shared 64-unit frame with
//! `fill:none;stroke:var(--accent);stroke-width:4;linecap/linejoin:round`; the radar widens its
//! viewBox to 72 (`:32-33`). The frame carries no width/height: the painter scales the viewBox into
//! the icon box (`render/media.rs::paint_svg`), so the art stays resolution-free.
//!
//! `accent` is the active theme's `--accent` (the frame stroke); `panel` is its `--panel`, which the
//! dashboard-control knobs use as a FILL (`fill="var(--panel)"` in the source art).
pub(super) fn icon_svg(id: &str, accent: &str, panel: &str) -> Option<String> {
    let (view, sw, body) = match id {
        "chalkboard" => (64, 4.0, "<rect x=\"10\" y=\"13\" width=\"44\" height=\"36\" rx=\"4\"/><path d=\"M18 38c5-10 10 5 16-7 4-8 8-4 12-10\"/><path d=\"M46 21v6\"/><path d=\"M43 24h6\"/><path d=\"M44 22l4 4\"/><path d=\"M48 22l-4 4\"/>".to_string()),
        "radar" => (72, 4.5, "<path d=\"M18 58A28 28 0 1 1 54 58\"/><path d=\"M23 54A21 21 0 1 1 49 54\"/><path d=\"M28 50A14 14 0 1 1 44 50\"/><path d=\"M36 24c-6.1 0-11 4.8-11 10.9 0 8.2 11 21.1 11 21.1s11-12.9 11-21.1C47 28.8 42.1 24 36 24z\"/><circle cx=\"36\" cy=\"34.5\" r=\"3.5\" fill=\"currentColor\" stroke=\"none\"/>".to_string()),
        "todo" => (64, 4.0, "<rect x=\"11\" y=\"10\" width=\"42\" height=\"44\" rx=\"8\"/><rect x=\"18\" y=\"18\" width=\"7\" height=\"7\" rx=\"1.6\"/><path d=\"M19.4 21.5l1.7 1.8 3.2-3.6\"/><path d=\"M31 21.5h14\"/><rect x=\"18\" y=\"30\" width=\"7\" height=\"7\" rx=\"1.6\"/><path d=\"M19.4 33.5l1.7 1.8 3.2-3.6\"/><path d=\"M31 33.5h14\"/><rect x=\"18\" y=\"42\" width=\"7\" height=\"7\" rx=\"1.6\"/><path d=\"M31 45.5h10\"/>".to_string()),
        "grocery" => (64, 4.0, "<path d=\"M14 17h6l4 25h23l5-17H24\"/><path d=\"M27 30h20\"/><circle cx=\"30\" cy=\"50\" r=\"3\" fill=\"currentColor\" stroke=\"none\"/><circle cx=\"45\" cy=\"50\" r=\"3\" fill=\"currentColor\" stroke=\"none\"/><path d=\"M31 16l4 5 8-10\"/>".to_string()),
        "family-board" => (64, 4.0, "<rect x=\"12\" y=\"13\" width=\"40\" height=\"36\" rx=\"5\"/><path d=\"M20 23h24M20 32h24M20 41h15\"/><path d=\"M17 18v8M47 18v8\"/><circle cx=\"48\" cy=\"15\" r=\"4\" fill=\"currentColor\" stroke=\"none\"/>".to_string()),
        "chore-wheel" => (64, 4.0, "<circle cx=\"32\" cy=\"32\" r=\"22\"/><path d=\"M32 10v44M10 32h44M16.5 16.5l31 31M47.5 16.5l-31 31\"/><path d=\"M32 5l-4 8h8z\" fill=\"currentColor\" stroke=\"none\"/>".to_string()),
        "maintenance" => (64, 4.0, "<rect x=\"11\" y=\"16\" width=\"38\" height=\"34\" rx=\"4\"/><path d=\"M11 26h38\"/><path d=\"M21 12v8\"/><path d=\"M39 12v8\"/><g transform=\"translate(15 16) scale(0.55)\"><path d=\"M43.10 35.39 L43.50 30.20 L48.50 30.20 L48.90 35.39 L51.45 36.45 L55.40 33.06 L58.94 36.60 L55.55 40.55 L56.61 43.10 L61.80 43.50 L61.80 48.50 L56.61 48.90 L55.55 51.45 L58.94 55.40 L55.40 58.94 L51.45 55.55 L48.90 56.61 L48.50 61.80 L43.50 61.80 L43.10 56.61 L40.55 55.55 L36.60 58.94 L33.06 55.40 L36.45 51.45 L35.39 48.90 L30.20 48.50 L30.20 43.50 L35.39 43.10 L36.45 40.55 L33.06 36.60 L36.60 33.06 L40.55 36.45 Z\"/><circle cx=\"46\" cy=\"46\" r=\"4\"/></g>".to_string()),
        "routines" => (64, 4.0, "<path d=\"M20 21a17 17 0 0 1 26 2\"/><path d=\"M46 15v8h-8\"/><path d=\"M44 43a17 17 0 0 1-26-2\"/><path d=\"M18 49v-8h8\"/><circle cx=\"32\" cy=\"32\" r=\"10\"/><path d=\"M27.5 32l3.1 3.2 6.4-7\"/>".to_string()),
        "dashboard-control" => (64, 4.0, "<path d=\"M14 18h36M14 32h36M14 46h36\"/><circle cx=\"25\" cy=\"18\" r=\"5\" fill=\"var(--panel)\"/><circle cx=\"40\" cy=\"32\" r=\"5\" fill=\"var(--panel)\"/><circle cx=\"30\" cy=\"46\" r=\"5\" fill=\"var(--panel)\"/>".to_string()),
        _ => return None,
    };
    // `var(--panel)` inside the dashboard-control knobs resolves to the ACTIVE theme's panel fill the
    // capture carries (`fill:rgba(255,255,255,0.024)` under `basic`), so usvg never sees an
    // unresolved custom property.
    let panel_attr = format!("fill=\"{panel}\"");
    let body = body.replace("fill=\"var(--panel)\"", &panel_attr);
    Some(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {view} {view}\" fill=\"none\" stroke=\"{accent}\" stroke-width=\"{sw}\" stroke-linecap=\"round\" stroke-linejoin=\"round\">{body}</svg>"))
}
