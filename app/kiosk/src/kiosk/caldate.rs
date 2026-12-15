//! The dashboard's local calendar date (moved out of `actions.rs`, pure move).

/// A local calendar date (`pin` is the dashboard's wall clock).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Date {
    pub y: i32,
    pub m: u8,
    pub d: u8,
}

fn leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u8) -> u8 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap(y) => 29,
        2 => 28,
        _ => 30,
    }
}

impl Date {
    pub fn new(y: i32, m: u8, d: u8) -> Date {
        Date { y, m, d }
    }

    /// Calendar-day arithmetic (`cal_dates::add_days` is instant-based; a cell offset is a date).
    pub fn add_days(self, n: i64) -> Date {
        let mut out = self;
        for _ in 0..n.abs() {
            if n > 0 {
                if out.d < days_in_month(out.y, out.m) {
                    out.d += 1;
                } else if out.m == 12 {
                    out = Date { y: out.y + 1, m: 1, d: 1 };
                } else {
                    out = Date { y: out.y, m: out.m + 1, d: 1 };
                }
            } else if out.d > 1 {
                out.d -= 1;
            } else if out.m == 1 {
                out = Date { y: out.y - 1, m: 12, d: 31 };
            } else {
                let m = out.m - 1;
                out = Date { y: out.y, m, d: days_in_month(out.y, m) };
            }
        }
        out
    }

    pub fn label(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}
