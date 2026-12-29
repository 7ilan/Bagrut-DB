//! Days of the calendar, without a time zone.

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i64,
    pub month: u32,
    pub day: u32,
}

pub const HOUR: i64 = 3600;
pub const DAY: i64 = 24 * HOUR;

/// Seconds since 1970 by the clock of the computer.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Date {
    pub const fn new(year: i64, month: u32, day: u32) -> Date {
        Date { year, month, day }
    }

    /// Of a moment in seconds since 1970, in UTC.
    pub fn of(seconds: i64) -> Date {
        // Howard Hinnant's civil_from_days: years begin in March, eras have 400 of them.
        let z = seconds.div_euclid(DAY) + 719_468;
        let era = z.div_euclid(146_097);
        let day_of_era = z.rem_euclid(146_097);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let m = (5 * day_of_year + 2) / 153;
        let month = if m < 10 { m + 3 } else { m - 9 };
        Date {
            year: year_of_era + era * 400 + i64::from(month <= 2),
            month: month as u32,
            day: (day_of_year - (153 * m + 2) / 5 + 1) as u32,
        }
    }

    /// Its first second, in seconds since 1970.
    pub fn seconds(self) -> i64 {
        let y = self.year - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let year_of_era = y.rem_euclid(400);
        let m = i64::from(self.month);
        let day_of_year = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        (era * 146_097 + day_of_era - 719_468) * DAY
    }
}

/// Whether something planned for `next` should happen now. `longest` is the longest wait that is ever planned: a longer
/// one means that the clock was wrong when it was planned.
pub fn due(next: i64, now: i64, longest: i64) -> bool {
    now >= next || next - now > longest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        assert_eq!(Date::of(0), Date::new(1970, 1, 1));
        assert_eq!(Date::of(1_798_560_920), Date::new(2026, 12, 29));
        assert_eq!(Date::new(2024, 2, 29).seconds(), 1_709_164_800);
        for day in (-1000..60_000).step_by(7) {
            assert_eq!(Date::of(day * DAY + 5).seconds(), day * DAY);
        }
    }

    #[test]
    fn a_clock_that_was_wrong() {
        assert!(!due(100, 50, 60) && due(100, 100, 60) && due(10_000, 50, 60));
    }
}
