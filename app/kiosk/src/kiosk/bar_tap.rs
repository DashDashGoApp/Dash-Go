//! The SPAN BAR tap (`calendar-grid-rows.js:64`): a bar's own listener calls
//! `showEventPopup(it.ev)`, exactly the event object a chip hands over (`:120`), so the action is
//! the `uid` the bar was painted with — never the slot under the finger.
//!
//! A bar is a SIBLING of the day cells (`row.appendChild(bar)` before the cells, `:67` vs `:71`),
//! so the day it names cannot come from a `div.daycell` ancestor. 1.5.26 keeps it on the element
//! (`bar.dataset.c0`, `:59`); the native scene's element data lives in the owner key, where
//! `scene_build::calspan` writes the same value as a `~c<day>` token ahead of the uid mark.
use crate::render::Scene;

use super::actions::{today_cell, Action, Date};
use super::evtap;

/// The bar's action, when `owner_key` belongs to a span bar. `None` = not a bar (or a bar with no
/// event identity, e.g. a synthetic birthday — inert, exactly like an untappable `div.more`).
pub(crate) fn action(scene: &Scene, today: Date, owner_key: &str) -> Option<Action> {
    evtap::element(owner_key, "spanbar")?;
    let uid = evtap::uid_of(owner_key)?;
    // The runs hang off the bar's CLEAN key (`~c<d>`, no uid mark), so the search prefix is the
    // pressed key without its own mark — whether the press landed on the bar or on one of its runs.
    let prefix = crate::scene_build::evuid::unmark(owner_key).into_owned();
    Some(Action::EventPopup {
        date: date_for_bar(scene, today, owner_key)?,
        uid,
        title: text_under(scene, &prefix, "span.spantitle").unwrap_or_default(),
        time: text_under(scene, &prefix, "span.spantime-start"),
    })
}

/// `(weekrow index, first covered day-of-week)` from the bar's key.
fn bar_pos(key: &str) -> Option<(usize, i64)> {
    let s: Vec<&str> = key.split('>').collect();
    let bi = s.iter().position(|x| x.contains("spanbar"))?;
    let c0 = s[bi].split_once("~c")?.1.split('~').next()?.parse::<i64>().ok()?;
    let row = s[..bi].iter().rev().find(|x| x.contains("weekrow")).and_then(|x| super::actions::idx_of(x))?;
    Some((row, c0))
}

/// The bar's first visible day: the week row it sits in plus its `c0`, measured from today's own
/// cell (the same offset arithmetic `date_for_cell` uses for a day cell).
fn date_for_bar(scene: &Scene, today: Date, key: &str) -> Option<Date> {
    let (tr, tc) = today_cell(scene)?;
    let (r, c0) = bar_pos(key)?;
    Some(today.add_days((r as i64 - tr as i64) * 7 + (c0 - tc as i64)))
}

/// The first text run under `prefix` whose owner contains `needle` — the bar's own `span.*` runs.
fn text_under(scene: &Scene, prefix: &str, needle: &str) -> Option<String> {
    scene.items.iter().find_map(|it| {
        let o = it.owner.as_deref()?;
        if !o.starts_with(prefix) || !o.contains(needle) {
            return None;
        }
        match &it.kind {
            crate::render::scene::Kind::Text(t) => {
                let chars: Vec<char> = match &t.src {
                    Some(s) if !s.is_empty() => s.clone(),
                    _ => t.glyphs.iter().map(|g| g.0).collect(),
                };
                (!chars.is_empty()).then(|| chars.into_iter().collect::<String>().trim().to_string())
            }
            _ => None,
        }
    })
}
