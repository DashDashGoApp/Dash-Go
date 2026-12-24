//! The schedule editor's "next dates": the server's own rules
//! (`internal/calendar/household_schedules_generate.go`) run on the unsaved draft. Holidays are the
//! one thing the console does not hold, so holiday moves appear only once the server has saved.
use super::hsc_edit::{is_iso_date, Draft, WEEKDAYS};
use crate::time::civil::{civil_from_days, days_from_civil, days_in_month, weekday_of_epoch_day};

/// `(epoch day it lands on, epoch day the rule names)`.
pub type Next = (i64, i64);

pub fn parse(iso: &str) -> Option<i64> {
    if !is_iso_date(iso) {
        return None;
    }
    let mut p = iso.split('-').map(|x| x.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    ((1..=12).contains(&m) && (1..=days_in_month(y, m as u32)).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// Sunday = 0, as `weekday_of_epoch_day` counts.
fn weekday(name: &str) -> Option<i64> {
    WEEKDAYS.iter().position(|(k, _)| *k == name).map(|i| (i as i64 + 1) % 7)
}

pub fn next_dates(d: &Draft, today: i64, n: usize) -> Vec<Next> {
    let every = d.every_weeks() as i64 * 7;
    let mut out: Vec<i64> = Vec::new();
    let from = |anchor: i64| {
        let first = if anchor >= today { anchor } else { anchor + (today - anchor + every - 1) / every * every };
        (0..n as i64).map(|i| first + i * every).collect::<Vec<_>>()
    };
    if d.pickup {
        let (Some(wd), true) = (weekday(d.weekday()), every > 0) else { return Vec::new() };
        match parse(d.start()) {
            Some(a) => out = from(a),
            None if every == 7 => out = from(today + (wd - weekday_of_epoch_day(today)).rem_euclid(7)),
            // Every other week with no known date: only the server knows which week is on.
            None => {}
        }
    } else if d.kind() == "every-weeks" {
        if let (Some(a), true) = (parse(d.start()), every > 0) {
            out = from(a);
        }
    } else {
        let (y, m, _) = civil_from_days(today);
        for k in 0..14i64 {
            let (y, m) = (y + (m as i64 - 1 + k) / 12, (m as i64 - 1 + k) % 12 + 1);
            let last = days_in_month(y, m as u32);
            let first = days_from_civil(y, m, 1);
            if d.kind() == "monthly-dates" {
                out.extend(d.days().iter().map(|x| first + (*x).clamp(1, last) - 1));
            } else if let Some(wd) = weekday(d.weekday()) {
                let day = if d.nth() == -1 {
                    let end = first + last - 1;
                    end - (weekday_of_epoch_day(end) - wd).rem_euclid(7)
                } else {
                    first + (wd - weekday_of_epoch_day(first)).rem_euclid(7) + 7 * (d.nth().max(1) - 1)
                };
                if day < first + last {
                    out.push(day);
                }
            }
        }
        out.retain(|x| *x >= today);
        out.sort_unstable();
        out.dedup();
        out.truncate(n);
    }
    out.into_iter().map(|x| (adjust(d, x), x)).collect()
}

fn adjust(d: &Draft, day: i64) -> i64 {
    let step = match d.adj_mode().as_str() {
        "previous-business-day" => -1,
        "next-business-day" => 1,
        _ => return day,
    };
    let weekend = |x: i64| matches!(weekday_of_epoch_day(x), 0 | 6);
    let mut at = day;
    while d.adj_weekends() && weekend(at) {
        at += step;
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn iso(x: i64) -> String {
        let (y, m, d) = civil_from_days(x);
        format!("{y}-{m:02}-{d:02}")
    }
    fn run(pickup: bool, rule: serde_json::Value, today: &str) -> Vec<String> {
        let d = Draft { pickup, rule, today: today.into() };
        next_dates(&d, parse(today).unwrap(), 3).into_iter().map(|(a, _)| iso(a)).collect()
    }

    #[test]
    fn every_kind_follows_the_servers_rules() {
        let p = |r| run(false, r, "2026-12-23");
        assert_eq!(p(json!({"kind":"every-weeks","start":"2026-11-19","everyWeeks":2})), ["2026-12-31", "2027-01-14", "2027-01-28"]);
        assert_eq!(p(json!({"kind":"every-weeks","start":"2026-12-23","everyWeeks":1})), ["2026-12-23", "2026-12-30", "2027-01-06"]);
        // The 31st falls back to a short month's last day.
        assert_eq!(p(json!({"kind":"monthly-dates","days":[15,31]})), ["2026-12-31", "2027-01-15", "2027-01-31"]);
        assert_eq!(run(false, json!({"kind":"monthly-dates","days":[31]}), "2027-02-01"), ["2027-02-28", "2027-03-31", "2027-04-30"]);
        assert_eq!(p(json!({"kind":"nth-weekday","nth":-1,"weekday":"friday"})), ["2026-12-25", "2027-01-29", "2027-02-26"]);
        assert_eq!(p(json!({"kind":"nth-weekday","nth":1,"weekday":"friday"})), ["2027-01-01", "2027-02-05", "2027-03-05"]);
        assert_eq!(run(true, json!({"weekday":"monday","everyWeeks":1,"start":""}), "2026-12-23"), ["2026-12-28", "2027-01-04", "2027-01-11"]);
        assert!(run(true, json!({"weekday":"monday","everyWeeks":2,"start":""}), "2026-12-23").is_empty());
    }

    #[test]
    fn weekends_move_only_when_asked() {
        let r = |mode: &str, wk: bool| run(false, json!({"kind":"monthly-dates","days":[2],"adjustment":{"mode":mode,"weekends":wk}}), "2027-01-01")[0].clone();
        assert_eq!(r("none", true), "2027-01-02"); // a Saturday
        assert_eq!(r("previous-business-day", true), "2027-01-01");
        assert_eq!(r("next-business-day", true), "2027-01-04");
        assert_eq!(r("next-business-day", false), "2027-01-02");
    }
}
