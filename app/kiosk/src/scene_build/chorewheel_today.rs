//! F16 — the Chore Wheel's C.today view (`renderToday`, `chore-wheel.js:126-136`): the wheel card with
//! the conic wedges, the two primary actions, the `Today’s chores` assignment rows (each with its
//! `assignmentControls` cluster or the manual-assign `<select>` + `Assign`), and the Upcoming card.
//!
//! Split out of `chorewheel.rs` so the frame/builder stays under the 400-line cap; the geometry
//! citations are in that module's header.
use crate::data::chores_api::{Assignment, Chore, Person, State};
use crate::render::Replay;
use crate::scene_build::appshell::{self, Tier};
use crate::scene_build::keys::seg;

use super::chorewheel::{Props, SpinView, WheelBody};
use super::chorewheel_kit::*;
use super::{Builder, Rect};

/// `renderToday` (`:126-136`) — the today grid, the primary actions and the Upcoming card.
#[allow(clippy::too_many_arguments)]
pub(crate) fn today_body(mut b: Builder, body_key: &str, vp: (f64, f64), st: &State, today: &str, spin: Option<&SpinView>, angle: f64, props: &Props, rp: &mut Replay, wb: &mut WheelBody) -> (Builder, f64) {
    let cl = wb.colors.clone(); let C = cl.strs();
    let (vw, _vh) = vp;
    let (panel, _pad) = appshell::panel_rect(Tier::Wide, vw, vp.1);
    let narrow = vw <= 760.0;
    let pad = if narrow { 14.0 } else { 18.0 };
    let inner_x = panel[0] + 1.0 + pad;
    let inner_w = panel[2] - 2.0 - 2.0 * pad;
    let status_lh = line_box(15.0 * 1.35);
    let fs = (vw * 2.5 / 100.0).clamp(24.0, 34.0);
    let title_lh = line_box(fs * 1.08);
    let tabs_top = panel[1] + 1.0 + pad + title_lh + 5.0 + status_lh + if narrow { 14.0 } else { 12.0 };
    let body_top = tabs_top + 48.0 + if narrow { 10.0 } else { 12.0 };
    let panel_right = panel[0] + panel[2] - 1.0;
    let mut runs: Vec<(String, f64, f64)> = Vec::new();
    let mut hits: Vec<(String, Rect)> = Vec::new();

    // ---- `.cw-today-grid`
    let grid_key = format!("{body_key}>div.cw-today-grid[0]");
    let col1 = lu((inner_w - 14.0) * 0.95 / 2.15);
    let col2 = inner_w - 14.0 - col1;
    let (left_x, right_x) = (inner_x, inner_x + col1 + 14.0);
    let grid_top = body_top;

    // LEFT: the wheel card, then `.cw-primary-actions`, then the note.
    let lc = format!("{grid_key}>div[0]");
    let wheel_card = format!("{lc}>section.cw-card.cw-wheel-card[0]");
    let card_st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let title_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 18.0, "850"));
    let note_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    let cand_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    let title_lh18 = line_box(18.0 * 1.2);
    let note_lh = line_box(14.0 * 1.4);
    let cand_lh = normal_lh(rp, "Libre Franklin", 400, 14.0);
    let content_x = left_x + 1.0 + 14.0;
    let content_w = col1 - 2.0 - 28.0;

    let due = st.due_chores(today);
    // `renderToday`: the wheel shows the spinning chore while a spin is live, else `nextDue`.
    let display: Option<&Chore> = match spin {
        Some(s) => st.chores.iter().find(|c| c.name == s.chore).or_else(|| st.next_due(today)),
        None => st.next_due(today),
    };
    let display = display.or_else(|| due.first().copied());
    let cands: Vec<&Person> = display.map(|c| st.eligible_people(c)).unwrap_or_default();
    let label_text = match spin {
        Some(s) if s.phase == "saving" => "Preparing wheel…".to_string(),
        Some(s) if s.phase == "arming" || s.phase == "spinning" => "Spinning…".to_string(),
        Some(s) => format!("{}\n{}", display.map(|c| c.name.clone()).unwrap_or_default(), s.winner),
        None => display.map(|c| c.name.clone()).unwrap_or_else(|| "No due chore".into()),
    };
    let card_note = match display {
        Some(c) => format!("{} · {}", c.name, c.cadence.label()),
        None => "Add people and chores to begin.".to_string(),
    };

    // The wheel: 310 px (min(54vw,310)); its frame is `min-height:290` with `place-items:center`.
    let wheel_w = (vw * 54.0 / 100.0).min(310.0);
    let frame_h = wheel_w.max(290.0);
    let card_note_lines = wrap(rp, &card_note, "Libre Franklin", 400, 14.0, content_w);
    let wheel_card_h = 1.0 + 14.0 + title_lh18 + 12.0 + frame_h + 12.0 + cand_lh + 12.0
        + note_lh * card_note_lines.len() as f64 + 14.0 + 1.0;
    b.push_box([left_x, grid_top, col1, wheel_card_h], &card_st, &wheel_card);
    let title_y = grid_top + 1.0 + 14.0;
    let frame_y = title_y + title_lh18 + 12.0;
    let wheel_y = frame_y + (frame_h - wheel_w) / 2.0;
    let wheel_x = left_x + (col1 - wheel_w) / 2.0;
    let wheel_key = format!("{wheel_card}>div.cw-wheel-frame[1]>div.cw-wheel#cwwheel[0]");
    b.push_box([wheel_x, wheel_y, wheel_w, wheel_w], &style("transparent", 8.0, C.line, 50.0, C.fg, font("Libre Franklin", 16.0, "400")), &wheel_key);
    let inner_wheel = wheel_w - 16.0;
    let seg_key = format!("{wheel_key}>div.cw-wheel-segments#cwwheelsegments[0]");
    b.push_box([wheel_x + 8.0, wheel_y + 8.0, inner_wheel, inner_wheel], &style("rgba(0, 0, 0, 0)", 0.0, C.line, 50.0, C.fg, font("Libre Franklin", 16.0, "400")), &seg_key);
    // `segments.style.background = conic-gradient(…)` + `transform: rotate(angle)` — one sector per
    // candidate, turned by the tween's angle (`chorewheel_wheel` owns the geometry).
    if let Some(svg) = super::chorewheel_wheel::wedges(cands.len(), angle) {
        b.push_svg([wheel_x + 8.0, wheel_y + 8.0, inner_wheel, inner_wheel], &svg, &format!("{seg_key}::gradient"));
    }
    // pointer `:before` — 24x28 triangle hanging 30 px above the padding box
    let ptr = [wheel_x + wheel_w / 2.0 - 12.0, wheel_y + 8.0 - 30.0, 24.0, 28.0];
    let pointer = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 28\"><path d=\"M0 0h24L12 28z\" fill=\"{}\"/></svg>", C.fg);
    b.push_svg(ptr, &pointer, &format!("{wheel_key}::before"));
    // label disc: `inset:34%` of the padding box
    let li = lu(inner_wheel * 0.34);
    let label = [wheel_x + 8.0 + li, wheel_y + 8.0 + li, inner_wheel - 2.0 * li, inner_wheel - 2.0 * li];
    let label_key = format!("{wheel_key}>div.cw-wheel-label[1]");
    b.push_box(label, &style(C.bg, 1.0, C.line, 50.0, C.fg, font("Libre Franklin", 16.0, "850")), &label_key);
    // `white-space:pre-line` inside a 94 px disc: the label WRAPS (`Sort Recycling` paints as two
    // centred lines), and a completion label carries the winner on its own `\n` line.
    let lab_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "850"));
    let lab_avail = label[2] - 16.0;
    let mut lab_lines: Vec<String> = Vec::new();
    for part in label_text.split('\n') { lab_lines.extend(wrap(rp, part, "Libre Franklin", 850, 16.0, lab_avail)) }
    let lab_lh = normal_lh(rp, "Libre Franklin", 850, 16.0);
    let lab_top = label[1] + (label[3] - lab_lh * lab_lines.len() as f64) / 2.0;
    for (i, line) in lab_lines.iter().enumerate() {
        run(&mut b, rp, &mut runs, &format!("{label_key}~t{i}"), &lab_st, [label[0] + 8.0, lab_top + lab_lh * i as f64, lab_avail, lab_lh], lab_lh, line, true);
    }

    // `.cw-candidates`: one span per candidate, `gap:8px`, each following span prefixed `·`.
    let legend_y = frame_y + frame_h + 12.0;
    // `display:flex;justify-content:center;gap:8px`, and every span AFTER the first opens with a
    // `·` + 8 px margin INSIDE its own box (`span+span:before`), so a span's width is
    // `adv("·") + 8 + name` and the flex gap adds another 8 between boxes.
    let mut spans: Vec<(String, f64, f64)> = Vec::new(); // (name, lead inside the span, name width)
    for (i, p) in cands.iter().enumerate() {
        // The `·` is hinted to a 3 px advance in this 14 px row (measured off the capture: the four
        // spans' total is 334.7 px, i.e. 3 x (3 + 8 inside + 8 flex gap) beyond the names).
        let sep = hinted_width(rp, "·", "Libre Franklin", 400, 14.0);
        let lead = if i == 0 { 0.0 } else { sep + 8.0 };
        // A flex item's width is its text width rounded to whole px (WebKit rounds the item box).
        spans.push((p.name.clone(), lead, width(rp, &p.name, "Libre Franklin", 400, 14.0)));
    }
    let legend_w: f64 = spans.iter().map(|(_, lead, w)| lead + w).sum::<f64>() + 8.0 * spans.len().saturating_sub(1) as f64;
    let mut sx = left_x + 14.0 + (content_w - legend_w) / 2.0;
    let cand_key_prefix = format!("{wheel_card}>div.cw-candidates[2]");
    if spans.is_empty() {
        run(&mut b, rp, &mut runs, &format!("{cand_key_prefix}~t0"), &cand_st, [left_x + 14.0, legend_y, content_w, cand_lh], cand_lh, "No eligible people.", true);
    }
    for (i, (name, lead, w)) in spans.iter().enumerate() {
        let key = format!("{cand_key_prefix}>{}~t0", seg("span", &[], None, i));
        run(&mut b, rp, &mut runs, &key, &cand_st, [sx + lead, legend_y, *w, cand_lh], cand_lh, name, false);
        sx += lead + w + 8.0;
    }
    let note_y = legend_y + cand_lh + 12.0;
    for (i, line) in card_note_lines.iter().enumerate() {
        run(&mut b, rp, &mut runs, &format!("{wheel_card}>p.cw-note[0]~t{i}"), &note_st, [content_x, note_y + note_lh * i as f64, content_w, note_lh], note_lh, line, false);
    }
    run(&mut b, rp, &mut runs, &format!("{wheel_card}>div.cw-card-title[0]~t0"), &title_st, [content_x, title_y, content_w, title_lh18], title_lh18, "Next assignment", false);

    // `.cw-primary-actions{margin-top:12px}` + the note under it.
    let primary_key = format!("{lc}>div.cw-primary-actions[0]");
    let pa_y = grid_top + wheel_card_h + 12.0;
    let mut primary: Vec<(&'static str, Rect)> = Vec::new();
    let r0 = button(&mut b, &C, rp, &mut runs, &format!("{primary_key}>{}", seg("button", &[], None, 0)), left_x, pa_y, "Spin next due chore", true, None, 14.0);
    let r1 = button(&mut b, &C, rp, &mut runs, &format!("{primary_key}>{}", seg("button", &[], None, 1)), r0[0] + r0[2] + 8.0, pa_y, "Assign all remaining today", false, None, 14.0);
    primary.push(("spin-next", r0));
    primary.push(("assign-remaining", r1));
    hits.push(("spin-next".into(), r0));
    hits.push(("assign-remaining".into(), r1));
    let lnote = "Assigning remaining chores does not animate and keeps existing choices.";
    let lnote_lines = wrap(rp, lnote, "Libre Franklin", 400, 14.0, col1);
    let lnote_y = pa_y + 48.0;
    for (i, line) in lnote_lines.iter().enumerate() {
        run(&mut b, rp, &mut runs, &format!("{lc}>p.cw-note[0]~t{i}"), &note_st, [left_x, lnote_y + note_lh * i as f64, col1, note_lh], note_lh, line, false);
    }
    let left_h = wheel_card_h + 12.0 + 48.0 + note_lh * lnote_lines.len() as f64;

    // RIGHT: "Today’s chores" — the card stretches to the row height and shares the leftover
    // equally over its auto tracks (title + one track per due chore).
    let today_card = format!("{grid_key}>{}", seg("section", &["cw-card"], None, 0));
    let rows_src: Vec<(&Chore, Option<&Assignment>)> = due.iter().map(|c| (*c, st.assignment_for(&c.id, today))).collect();
    let row_natural = |c: &Chore, a: Option<&Assignment>| -> f64 {
        let copy = match a {
            Some(_) => 20.0 + 4.0 + 24.0,
            None => {
                let _ = c;
                // `assignmentRow`'s unassigned arm: ONE `<strong>` name + the status span. The JS
                // used to append a second `<strong>` name here as well (WebKit painted it twice);
                // fixed in `app/ui/chore-wheel.js` together with this port.
                20.0 + 4.0 + line_box(14.0 * 1.3)
            }
        };
        let actions = 48.0;
        10.0 + copy.max(actions) + 10.0 + 1.0
    };
    let naturals: Vec<f64> = rows_src.iter().map(|(c, a)| row_natural(c, *a)).collect();
    let tracks = naturals.len() + 1;
    let natural_total = 1.0 + 14.0 + title_lh18 + 12.0 * tracks.saturating_sub(1) as f64 + naturals.iter().sum::<f64>() + 14.0 + 1.0;
    let row_h = left_h.max(natural_total);
    let extra = (row_h - natural_total) / tracks as f64;
    let card_rows = row_h;
    b.push_box([right_x, grid_top, col2, card_rows], &card_st, &today_card);
    run(&mut b, rp, &mut runs, &format!("{today_card}>div.cw-card-title[0]~t0"), &title_st,
        [right_x + 1.0 + 14.0, grid_top + 1.0 + 14.0, col2 - 2.0 - 28.0, title_lh18 + extra], title_lh18, "Today’s chores", false);
    let mut ry = grid_top + 1.0 + 14.0 + title_lh18 + extra + 12.0;
    let mut rows: Vec<Rect> = Vec::new();
    let cw = col2 - 2.0 - 28.0;
    for (i, (c, a)) in rows_src.iter().enumerate() {
        let rh = naturals[i] + extra;
        let key = format!("{today_card}>{}", seg("article", &["cw-assignment"], None, i));
        b.push_box([right_x + 1.0 + 14.0, ry, cw, rh], &top_border(style("rgba(0, 0, 0, 0)", 0.0, C.line_soft, 0.0, C.fg, font("Libre Franklin", 16.0, "400"))), &key);
        let inner_y = ry + 10.0;
        let copy_x = right_x + 1.0 + 14.0;
        let strong_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "700"));
        let span_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        let strong_lh = line_box(16.0 * 1.25);
        let span_lh = line_box(14.0 * 1.3);
        let copy = format!("{key}>div[0]");
        run(&mut b, rp, &mut runs, &format!("{copy}>strong[0]~t0"), &strong_st, [copy_x, inner_y, cw, strong_lh], strong_lh, &c.name, false);
        match a {
            Some(item) => {
                let det_y = inner_y + strong_lh + 4.0;
                // `assignmentControls(item,false)`: Done/Skip/Reassign/More while the row is still
                // `assigned`, else the single `Remove`. The cluster is the grid's auto column.
                let act_w = crate::scene_build::chorewheel_views::controls_width(rp, &item.status);
                let text_w = cw - act_w - 10.0;
                run(&mut b, rp, &mut runs, &format!("{copy}>span[0]~t0"), &span_st, [copy_x, det_y, text_w, 24.0], 24.0, &item.person_name, false);
                let ck = format!("{copy}>span[0]>span.cw-status.cw-status-{}[0]", item.status);
                let chip_st = style("transparent", 1.0, if item.status == "completed" { C.accent } else { C.line }, 999.0, C.dim, font("Libre Franklin", 14.0, "800"));
                let chip_x = copy_x + width(rp, &item.person_name, "Libre Franklin", 400, 14.0) + 8.0;
                crate::scene_build::chorewheel_views::chip_at(&mut b, rp, &mut runs, &ck, chip_x, det_y, &item.status, &chip_st);
                crate::scene_build::chorewheel_views::row_controls(&mut b, &C, rp, &mut runs, &mut hits, &key, copy_x + cw, ry + (rh - 48.0) / 2.0, &item.id, &item.status);
            }
            None => {
                let det_y = inner_y + strong_lh + 4.0;
                run(&mut b, rp, &mut runs, &format!("{copy}>span[0]~t0"), &span_st, [copy_x, det_y, cw, span_lh], span_lh,
                    &format!("Unassigned · {}", c.cadence.label()), false);
                // `assignmentRow`'s unassigned arm: `<select data-cw-manual>` then `Assign`.
                let ra = format!("{key}>div.cw-row-actions[1]");
                let assign_w = js_round(width(rp, "Assign", "DejaVu Sans", 800, 13.0)) + 30.0;
                let assign = button(&mut b, &C, rp, &mut runs, &format!("{ra}>{}", seg("button", &[], None, 1)), copy_x + cw - assign_w, ry + (rh - 48.0) / 2.0, "Assign", false, None, 14.0);
                hits.push((format!("manual-assign:{}", c.id), assign));
                let opts: Vec<(String, String)> = st.eligible_people(c).iter().map(|p| (p.id.clone(), p.name.clone())).collect();
                let chosen = props.manual.iter().find(|(cid, _)| *cid == c.id).map(|(_, pid)| pid.clone());
                let sel = crate::scene_build::chorewheel_manage::manual_select(
                    &mut b, &C, rp, &mut runs, &format!("{ra}>{}", seg("select", &[], None, 0)), assign[0] - 8.0,
                    ry + (rh - 48.0) / 2.0, &c.id, &opts, chosen.as_deref(),
                );
                hits.push((format!("manual-select:{}", c.id), sel));
            }
        }
        rows.push([copy_x, ry, cw, rh]);
        ry += rh + 12.0;
    }

    let (up, plan_button) = super::chorewheel_upcoming::build_upcoming(
        &mut b, &C, rp, &mut runs, body_key, inner_x, inner_w, grid_top + row_h, st, today, title_lh18,
    );
    hits.push(("view-plan".into(), plan_button));
    let _ = (panel_right, pad);
    wb.runs.extend(runs);
    wb.hits.extend(hits);
    wb.primary = primary;
    wb.rows = rows;
    wb.upcoming = up;
    wb.plan_button = plan_button;
    wb.wheel = [wheel_x, wheel_y, wheel_w, wheel_w];
    (b, up[1] + up[3])
}
