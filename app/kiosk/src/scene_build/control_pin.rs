//! F22a — the Dashboard Control console's in-panel PIN gate (`#ctrlpin`), split out of
//! `control_overview.rs` for the 400-line guard. Geometry: `#ctrlpin` is centred by
//! `#ctrlpanel.pinlocked{justify-content:center}` (`console-shell-tabs.css:76-80`) with
//! `padding:18px 10px` (`:81`); `.pintitle{22px;margin-bottom:8px}` (`:82`), `.dots{mono 30px;
//! letter-spacing:8px;min-height:42px;margin:12px 0}` (`control-overlay.css:108-109`),
//! `.pinstatus{min-height:28px;margin:8px auto 10px;max-width:520px;15px/1.3}` (`:83-84`),
//! `.pingrid{grid 3x72px;gap:12px;margin-top:8px}` (`:110-111`), `.pinbtn{72x58;mono 24px}` (`:112-113`)
//! with `.small` (Clear/OK) at 15px. RADIUS: `control-overlay.css:114` declares `.pinbtn{border-radius:14px}`,
//! but `layout.css:178` (`#ctrl :is(.cbtn,.themebtn,.pinbtn,…){border-radius:var(--ctrl-radius-sm)}`)
//! out-specifies it (id + `:is()` class beats the bare class) and `tokens.css:18` is 10 px — the
//! capture paints 10 on all 12 keys.
use super::control::{font, lh_explicit, lh_normal, style, ControlSpec, Painter, DIM, FG, LINE};
use super::keys::seg;
use super::Rect;

/// The PIN gate (`#ctrlpin`, `console-shell-tabs.css:76-95` + `control-overlay.css:86-113`).
pub(crate) fn pin_pad(p: &mut Painter, spec: &ControlSpec, panel: Rect, panel_key: &str) -> f64 {
    let title_lh = lh_normal(p.rp, "Libre Franklin", 400, 22.0, 0.0);
    let dots_lh = (30.0f64 * 1.2).max(42.0);
    let notice_lh = 28.0;
    let grid_h = 4.0 * 57.0 + 3.0 * 12.0;
    // `#ctrlpin{padding:18px 10px}`; the sibling margins COLLAPSE the way 1.5.26's block flow does
    // (`.pintitle{margin-bottom:8px}` against `.dots{margin:12px 0}` -> 12, `.dots` against
    // `.pinstatus{margin:8px auto 10px}` -> 12, `.pinstatus` against `.pingrid{margin-top:8px}` -> 10),
    // so the chain below the padding is 130 px and the panel centres a 430 px box: measured, the
    // key grid lands at y=472 in `controlpin_1920x1080.json`.
    let h = 18.0 + title_lh + 12.0 + dots_lh + 12.0 + notice_lh + 10.0 + grid_h + 18.0;
    let top = panel[1] + (panel[3] - h) / 2.0;
    let cx = panel[0] + 10.0;
    let cw = panel[2] - 20.0;
    // `showPinLock` adds `.show` to `#ctrlpin` (`control-location-lock.js:283`), and `#ctrlpin` is
    // `#ctrlpanel`'s 4th child (`app/index.html:106-112`: head, msg, main, pin).
    let key = format!("{panel_key}>{}", seg("div", &["show"], Some("ctrlpin"), 3));
    p.boxy([panel[0], top, panel[2], h], &style("transparent", "", 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 22.0, "400", 0.0)), &key);
    let mut y = top + 18.0;
    p.centred(cx, cw, y, "Enter dashboard passcode", &style("transparent", "", 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 22.0, "400", 0.0)), &format!("{key}>{}~t0", seg("div", &["pintitle"], None, 0)), title_lh);
    y += title_lh + 12.0;
    let dots_lh_real = (30.0f64 * 1.2).max(42.0);
    p.centred(cx, cw, y, spec.pad_display, &style("transparent", "", 0.0, LINE, 0.0, "", FG, font("DM Mono", 30.0, "500", 8.0)), &format!("{key}>{}~t0", seg("div", &["dots"], None, 1)), dots_lh_real);
    y += dots_lh + 12.0;
    p.centred(cx, cw, y + 4.0, spec.pin_notice, &style("transparent", "", 0.0, LINE, 0.0, "", DIM, font("Libre Franklin", 15.0, "400", 0.0)), &format!("{key}>{}~t0", seg("div", &["pinstatus"], None, 2)), lh_explicit(15.0, 1.3));
    y += notice_lh + 10.0;
    let grid_key = format!("{key}>{}", seg("div", &["pingrid"], None, 3));
    let gx = panel[0] + (panel[2] - (72.0 * 3.0 + 24.0)) / 2.0;
    for (i, label) in crate::scene_build::pinpad::PadKind::Control.keys().iter().enumerate() {
        let (r, c) = (i / 3, i % 3);
        let kx = gx + c as f64 * 84.0;
        let ky = y + r as f64 * 69.0;
        let px = if label.len() > 1 { 15.0 } else { 24.0 };
        let st = style("rgba(255, 255, 255, 0.07)", "", 1.0, LINE, 10.0, "", FG, font("DM Mono", px, "500", 0.0));
        // `cbtn("Clear","pinbtn small")` and `cbtn("OK","pinbtn small on")` (`:325-328`) — the class
        // list is the last two keys' own, and it is what the capture's owner keys carry.
        let classes: &[&str] = match i {
            9 => &["cbtn", "pinbtn", "small"],
            11 => &["cbtn", "pinbtn", "small", "on"],
            _ => &["cbtn", "pinbtn"],
        };
        let bk = format!("{grid_key}>{}", seg("button", classes, None, i));
        p.boxy([kx, ky, 72.0, 57.0], &st, &bk);
        let lh = lh_normal(p.rp, "DM Mono", 500, px, 0.0);
        p.centred(kx + 1.0, 70.0, ky + (57.0 - lh) / 2.0, label, &st, &format!("{bk}~t0"), lh);
        let tag = match *label {
            "Clear" => "pin:clear".to_string(),
            "OK" => "pin:ok".to_string(),
            d => format!("pin:{d}"),
        };
        p.hit([kx, ky, 72.0, 57.0], &tag);
    }
    h
}
