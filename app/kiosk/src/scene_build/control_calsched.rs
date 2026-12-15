//! F22g-d — the Calendars page's **Household Schedules** card (`#ctrlschedules`),
//! `renderCtrlHouseholdSchedules` (`control-household-schedules.js:115-122`).
//!
//! `#ctrlschedules{display:grid;gap:14px}` (`household-schedules.css:2`) holds the info state card
//! and three `section.hsc-section` blocks (`display:grid;gap:10px;padding:13px;border:1px;
//! border-radius:14px`, `:3`): Paydays, Pickup days and — only when the document carries them —
//! One-time adjustments. A rule is an `article.hsc-rule-card` (`:6`: `padding:12px`, grid gap 10,
//! radius 12) with a `.hsc-rule-head` (copy + state pill), an optional `.hsc-preview` line and a
//! three-track `.hsc-rule-actions` row (`:9`: `repeat(3,minmax(0,1fr))`, gap 8, 48 px buttons).
//! MEASURED from `controlcalsched`: the section's head sits +14 from its frame, its `h3` line box is
//! 19 px, the paragraph 17 px per line, and a rule card's rows at +14.5 / +38.5 / +57.5 / +82.5 /
//! +126 from the card's top (the action row is 70 px when it carries a `confirmAction` button).
use crate::data::hsc::{override_text, Rule, Schedules};

use super::control::{lh_normal, style, ControlSpec, Painter};
use super::control_calparts as w;
use super::control_disp_ui::state_card;
use super::keys::seg;

const GAP: f64 = 10.0;
const SEC_GAP: f64 = 14.0;

/// The card's body. Returns its height.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, sec: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let sk = format!("{sec}>div.ctrlsecbody[0]>{}", seg("div", &[], Some("ctrlschedules"), 0));
    // F22n: `hscEditRule` replaces the card body (`root.replaceChildren()`, `:86`) — the editor IS
    // the body while it is open, and the list never paints underneath it.
    if let Some(h) = super::control_hscedit::body(p, spec, &sk, bx, bw, top) {
        // F22n: `hscedit::body` returns the editor's HEIGHT, not a bottom cursor.
        return h;
    }
    let Some(d) = spec.cal_sched else {
        // `ctrlSetError(root,"Household schedules unavailable",…)` (`:118`).
        return state_card(p, &sk, 0, "bad", "Household schedules unavailable", "The household schedules could not be read.", bx, bw, top) - top;
    };
    let mut y = top;
    y = state_card(
        p,
        &sk,
        0,
        "info",
        "Household Schedules",
        "Paydays, Trash Pickup, and Recycling Pickup stay local. Use an event\u{2019}s Manage schedule action for a one-time move or skip.",
        bx,
        bw,
        y,
    );
    if d.migrated {
        y += SEC_GAP;
        y = state_card(p, &sk, 1, "info", "Existing schedule ready", "Your installer-created payday and pickup settings are ready to edit here. Saving keeps them in the new local format.", bx, bw, y);
    }
    // --- Paydays ---------------------------------------------------------------------------
    y += SEC_GAP;
    y = section(p, &sk, 0, &[], "Paydays", "Add as many named paydays as your household needs. A rule may use multiple monthly dates, a week interval, or an nth weekday.", bx, bw, y, |p, x, w, ry, gk| {
        let mut cy = *ry;
        for (i, r) in d.paydays.iter().enumerate() {
            if i > 0 {
                cy += GAP;
            }
            cy += rule_card(p, gk, i, r, false, d, x, w, cy);
        }
        if !d.paydays.is_empty() {
            cy += GAP;
        }
        // `hscAction("Add payday rule", …,"primary")` (`:126`).
        let a = w::act_h(p, "Create another local paycheck schedule.", w);
        w::act(p, gk, 0, "hsc:add:0", w::Kind::Primary, "Add payday rule", "Create another local paycheck schedule.", [x, cy, w, a]);
        cy + a - *ry
    });
    // --- Pickup days -----------------------------------------------------------------------
    y += SEC_GAP;
    y = section(p, &sk, 1, &[], "Pickup days", "Pause, correct, or edit only Dash-Go\u{2019}s local Trash and Recycling calendars. Imported calendars are never changed here.", bx, bw, y, |p, x, w, ry, gk| {
        let mut cy = *ry;
        let mut first = true;
        for (id, slot) in [("trash", 0usize), ("recycling", 1)].iter() {
            let found = d.pickups.iter().find(|r| r.id == *id);
            if !first {
                cy += GAP;
            }
            first = false;
            match found {
                Some(r) => cy += rule_card(p, gk, *slot, r, true, d, x, w, cy),
                None => {
                    let label = if *id == "trash" { "Set up Trash Pickup" } else { "Set up Recycling Pickup" };
                    let a = w::act_h(p, "Add this local household calendar when you are ready.", w);
                    w::act(p, gk, *slot, &format!("hsc:add:1"), w::Kind::Plain, label, "Add this local household calendar when you are ready.", [x, cy, w, a]);
                    cy += a;
                }
            }
        }
        cy - *ry
    });
    // --- One-time adjustments --------------------------------------------------------------
    if !d.overrides.is_empty() {
        y += SEC_GAP;
        y = section(p, &sk, 2, &["hsc-adjusted"], "One-time adjustments", "These move or skip a single occurrence. Restoring one returns it to its recurring rule.", bx, bw, y, |p, x, w, ry, gk| {
            let mut cy = *ry;
            for (i, o) in d.overrides.iter().enumerate() {
                let key = format!("{gk}>{}", seg("div", &["hsc-override-row"], None, i));
                let text = override_text(d, o);
                let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
                let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
                let tk = w::key(&key, "div", &[], 0);
                // `padding:9px 0` + the 44 px button decide the row height; the text is centred on it.
                let rh = 62.0;
                let mut rst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
                if i > 0 {
                    rst.border_width = [1.0, 0.0, 0.0, 0.0];
                    rst.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
                    rst.border_color = [tok.line_soft.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string()];
                }
                p.boxy([x, cy, w, rh], &rst, &format!("{key}~row"));
                // MEASURED: a 13px row text sits +25.6 into its 62 px row.
                p.run([x, cy + 25.6, w - 120.0, gh], &text, &tst, &format!("{tk}~t0"));
                // `hscButton("Restore","")`: a plain `cbtn` (`min-height:44`), centred, right-aligned.
                let bk = w::key(&key, "button", &["cbtn"], 0);
                let bst = style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
                let bx = x + w - 114.0;
                p.boxy([bx, cy + 9.0, 110.0, 44.0], &bst, &bk);
                let rgh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
                // MEASURED: the label's ink starts 29.28 px into the 110 px box, 23.6 down.
                let tw = {
                    let m = p.rp.measure_cached("Restore", "Libre Franklin", 400, 17.0, 0.0);
                    m.caret.last().copied().unwrap_or(0.0) as f64
                };
                p.run([bx + 33.28, cy + 23.6, tw.max(1.0), rgh], "Restore", &bst, &format!("{bk}~t0"));
                p.hit([bx, cy + 9.0, 110.0, 44.0], &format!("hsc:restore:{}:{}", o.rule_id, o.nominal));
                cy += rh;
            }
            cy - *ry
        });
    }
    // MEASURED: the reference's card runs 4 px past this chain (the adjusted section's own trailing
    // padding, which its unboxed frame hides).
    y - top + 4.0
}

/// One `section.hsc-section`: measured frame, then the `h3`, the paragraph and the closure's rows.
#[allow(clippy::too_many_arguments)]
fn section<F>(p: &mut Painter, parent: &str, idx: usize, cls: &[&str], title: &str, detail: &str, x: f64, w: f64, y: f64, rows: F) -> f64
where
    F: FnOnce(&mut Painter, f64, f64, &mut f64, &str) -> f64,
{
    let tok = p.t.clone();
    let mut classes = vec!["hsc-section"];
    classes.extend_from_slice(cls);
    let key = format!("{parent}>{}", seg("section", &classes, None, idx));
    let (cx, cw) = (x + 14.0, w - 28.0);
    // h3 (16px/700 uppercase) then the paragraph (13px/1.35) at `gap:10`.
    let h3_lh = lh_normal(p.rp, "Libre Franklin", 700, 16.0, 0.0);
    let dl = w::lines_of(p, detail, 13.0, 400, cw).len().max(1) as f64 * 17.0;
    let mut ry = y + 14.0 + h3_lh + GAP + dl + GAP;
    let bh = rows(p, cx, cw, &mut ry, &key);
    let h = 14.0 + h3_lh + GAP + dl + GAP + bh + 14.0;
    // `#ctrlschedules .hsc-section{…background:rgba(255,255,255,.025)}` (`household-schedules.css:3`)
    // — `--ctrl-fill`, the capture's `.024`, not this page's old `.04`.
    let st = style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 16.0, "700", 0.0));
    p.boxy([x, y, w, h], &st, &key);
    let mut hst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 16.0, "700", 0.0));
    hst.font.text_transform = "uppercase".into();
    let hgh = w::glyph_h(p, "Libre Franklin", 700, 16.0);
    let hk = w::key(&key, "h3", &[], 0);
    p.run([cx, y + 14.0, cw, hgh], title, &hst, &format!("{hk}~t0"));
    let pk = w::key(&key, "p", &[], 0);
    let pst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
    let pgh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
    let mut ly = y + 14.0 + h3_lh + GAP;
    for line in w::lines_of(p, detail, 13.0, 400, cw) {
        p.run([cx, ly, cw, pgh], &line, &pst, &format!("{pk}~t0"));
        ly += 17.0;
    }
    y + h
}

/// `hscRuleCard` (`:41-80`): copy + state pill, preview, action row. Returns the card's height.
fn rule_card(p: &mut Painter, parent: &str, idx: usize, r: &Rule, pickup: bool, d: &Schedules, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let classes: &[&str] = if r.enabled { &["hsc-rule-card"] } else { &["hsc-rule-card", "off"] };
    let key = format!("{parent}>{}", seg("article", classes, None, idx));
    // `#ctrlschedules .hsc-rule-card.off{opacity:.74}` (`household-schedules.css:7`): the PAUSED card
    // composites its WHOLE subtree at .74 — copy, state pill, preview line and its action buttons —
    // and the capture records all seven of its runs there (`controlcalsched`). No box of the card is
    // in the capture (its own fill is transparent, `:6`), so the rule, not a primitive list, is what
    // this enters: every item the card pushes composes it (FX26s).
    let prev = if r.enabled { 1.0 } else { p.op_enter(0.74) };
    let (cx, cw) = (x + 13.0, w - 26.0);
    let _ = lh_normal;
    let strong_lh = 24.0; // MEASURED: strong -> span is 24 px inside the copy grid
    let span_lh = 19.0; // span -> adjustment line is 19 px
    let _adj_lh = 0.0; // the adjustment line ends the copy block
    let preview = d.preview_text(&r.id);
    let preview_l = if preview.is_empty() { 0.0 } else { w::lines_of(p, &format!("Next: {preview}"), 12.0, 400, cw).len().max(1) as f64 * 16.0 };
    let acts = rule_actions(r, pickup);
    // `.hsc-rule-actions{grid-template-columns:repeat(3,minmax(0,1fr));gap:8px}` (`:9`) is FIXED at
    // three tracks whatever the button count (2 for a pickup, 3 for a payday).
    let tracks = vec![(cw - 16.0) / 3.0; 3];
    let ah = acts.iter().enumerate().map(|(i, a)| action_h(p, a, tracks[i])).fold(48.0f64, f64::max);
    // MEASURED (controlcalsched): head +13, preview +81, actions +107, bottom 136 - the action row.
    let mut h = 107.0 + ah + 13.0;
    // `.hsc-rule-card{background:rgba(255,255,255,0.035)}` — witnessed by every rule-card box in
    // `controlcalsched_1920x1080_base`. (It is NOT the `--ctrl-fill-quiet` pair: the lite frame never
    // laid the card out, so the port used to guess it.)
    let st = style("rgba(255, 255, 255, 0.035)", "", 1.0, tok.line_soft.as_str(), 12.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 18.0, "700", 0.0));
    p.boxy([x, y, w, h], &st, &key);
    let hk = w::key(&key, "div", &["hsc-rule-head"], 0);
    let ck = w::key(&hk, "div", &["hsc-rule-copy"], 0);
    let sk = w::key(&ck, "strong", &[], 0);
    let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 18.0, "700", 0.0));
    let sgh = w::glyph_h(p, "Libre Franklin", 700, 18.0);
    p.run([cx, y + 13.0, cw - 120.0, sgh], &r.label, &sst, &format!("{sk}~t0"));
    let mst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
    let mgh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
    let mk = w::key(&ck, "span", &[], 0);
    p.run([cx, y + 13.0 + strong_lh, cw - 120.0, mgh], &r.summary(pickup), &mst, &format!("{mk}~t0"));
    let ak = w::key(&ck, "span", &["hsc-rule-adjust"], 1);
    let agh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
    p.run([cx, y + 13.0 + strong_lh + span_lh, cw - 120.0, agh], &r.adjustment(), &mst, &format!("{ak}~t0"));
    // `span.hsc-rule-state.on|off` (`:7`, `:8`): 11px/800 pill, `padding:4px 8px`.
    let label = if r.enabled { "Active" } else { "Paused" };
    let kind = if r.enabled { "on" } else { "off" };
    let pk = w::key(&hk, "span", &["hsc-rule-state", kind], 0);
    let pw = label.chars().count() as f64 * 7.0 + 18.0;
    let pst = style("transparent", "", 1.0, tok.line_soft.as_str(), 999.0, "", if r.enabled { tok.accent.as_str() } else { tok.dimmer.as_str() }, super::control::font("Libre Franklin", 11.0, "800", 0.0));
    p.boxy([cx + cw - pw, y + 13.0, pw, 21.0], &pst, &pk);
    p.run([cx + cw - pw + 9.0, y + 18.0, pw - 18.0, agh], label, &pst, &format!("{pk}~t0"));
    let mut by = y + 81.0;
    if preview_l > 0.0 {
        let kv = w::key(&key, "div", &["hsc-preview"], 1);
        let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
        let vgh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
        let text = format!("Next: {preview}");
        let mut ly = by;
        for line in w::lines_of(p, &text, 12.0, 400, cw) {
            p.run([cx, ly, cw, vgh], &line, &vst, &format!("{kv}~t0"));
            ly += 16.0;
        }
        by += preview_l + GAP;
    }
    let rowk = w::key(&key, "div", &["hsc-rule-actions"], 2);
    let mut bx = cx;
    for (i, a) in acts.iter().enumerate() {
        match a {
            A::Plain(tag, label, on) => {
                let classes: &[&str] = if *on { &["cbtn", "on"] } else { &["cbtn"] };
                let bk = format!("{rowk}>{}", seg("button", classes, None, i));
                let bst = style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
                p.boxy([bx, by, tracks[i], ah], &bst, &bk);
                let gh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
                p.centred(bx + 12.0, tracks[i] - 24.0, by + (ah - gh) / 2.0, label, &bst, &format!("{bk}~t0"), gh);
                p.hit([bx, by, tracks[i], ah], tag);
            }
            A::Danger(tag, bt, bd, _) => {
                // `remove.classList.add("hsc-remove")` (`:79`).
                let bk = format!("{rowk}>{}", seg("button", &["cbtn", "danger", "actionbtn", "requiresconfirm", "hsc-remove"], None, i));
                let bst = style(tok.danger_bg.as_str(), "", 1.0, tok.danger_border.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
                p.boxy([bx, by, tracks[i], ah], &bst, &bk);
                let tgh = w::glyph_h(p, "Libre Franklin", 850, 16.0);
                let tk = w::key(&bk, "span", &["bt"], 0);
                p.run([bx + 13.0, by + 12.0, tracks[i] - 26.0, tgh], bt, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 16.0, "850", 0.0)), &format!("{tk}~t0"));
                let dgh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
                let dk = w::key(&bk, "span", &["bd"], 1);
                let mut ly = by + 41.0;
                for line in w::lines_of(p, bd, 13.0, 400, tracks[i] - 26.0) {
                    p.run([bx + 13.0, ly, tracks[i] - 26.0, dgh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
                    ly += 16.0;
                }
                p.hit([bx, by, tracks[i], ah], tag);
            }
        }
        bx += tracks[i] + 8.0;
    }
    p.op_restore(prev);
    h += 0.0;
    h
}

/// One rule-row action.
enum A {
    /// `hscButton(label, cls, fn)` — a plain `cbtn` (the label is a text node).
    Plain(String, &'static str, bool),
    /// `confirmAction(...)` — `cbtn danger actionbtn requiresconfirm` with `.bt`/`.bd`.
    Danger(String, &'static str, &'static str, ()),
}

/// `hscRuleCard`'s action row (`:60-79`).
fn rule_actions(r: &Rule, pickup: bool) -> Vec<A> {
    let kind = if pickup { 1 } else { 0 };
    let mut out = vec![A::Plain(format!("hsc:rule:edit:{}:{kind}", r.id), "Edit", false)];
    out.push(A::Plain(format!("hsc:toggle:{}:{kind}", r.id), if r.enabled { "Pause" } else { "Resume" }, !r.enabled));
    if !pickup {
        out.push(A::Danger(
            format!("hsc:remove:{}", r.id),
            "Remove",
            "Remove this payday rule and its future generated events.",
            (),
        ));
    }
    out
}

/// An action's height: a plain `cbtn` is 48; a `confirmAction` carries `.bt` + `.bd` (70 for one line).
fn action_h(p: &mut Painter, a: &A, w: f64) -> f64 {
    match a {
        A::Plain(..) => 48.0,
        A::Danger(_, _, bd, _) => w::act_h(p, bd, w),
    }
}
