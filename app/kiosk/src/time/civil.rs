//! `civil` — proleptic Gregorian civil-date <-> epoch-day math (Howard Hinnant's algorithms),
//! the same arithmetic the day-timeline port needs for its local-day math.
//! Epoch days are days since 1970-01-01 (negative before it; exact for the whole Date range).

/// Days since 1970-01-01 for a civil date; accepts out-of-range `m`/`d` after normalizing `m`.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let (mut yy, mut mm) = (y, m);
    if mm <= 0 || mm > 12 {
        let era_adj = (mm - 1).div_euclid(12);
        yy += era_adj;
        mm -= era_adj * 12;
    }
    let y = if mm <= 2 { yy - 1 } else { yy };
    let era = y.div_euclid(400);
    let yoe = y - era * 400; // [0, 399]
    let mp = if mm > 2 { mm - 3 } else { mm + 9 }; // [0, 11]
    let doy = (153 * mp + 2) / 5 + d - 1; // may be out of [0,365]; era math still exact
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Civil (y, m, d) from days since 1970-01-01 (inverse of `days_from_civil`).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d)
}

/// Weekday as JS `getDay()` (0 = Sunday) of an epoch day.
pub fn weekday_of_epoch_day(z: i64) -> i64 {
    (z + 4).rem_euclid(7) // 1970-01-01 was a Thursday
}

/// Days-in-month; `y` needed only for February.
pub fn days_in_month(y: i64, m: u32) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        for z in [-300_000i64, -719_468, -1, 0, 365, 700_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m as i64, d as i64), z, "z={z}");
        }
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(days_from_civil(2000, 3, 1) - days_from_civil(2000, 2, 1), 29);
        assert_eq!(weekday_of_epoch_day(0), 4); // Thursday
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
    }
}
