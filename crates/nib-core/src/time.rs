//! Time as the core sees it. The desktop crate reads the clock and passes it
//! in, so timers (recovery copies, autosave) can be tested.

/// Local wall-clock time, for display and file names.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl LocalTime {
    /// `2026-12-21`
    pub fn date(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `17:44`
    pub fn clock(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    /// `2026-12-21 17:44`
    pub fn display(&self) -> String {
        format!("{} {}", self.date(), self.clock())
    }

    /// `2026-12-21 1744`, safe in file names.
    pub fn file_stamp(&self) -> String {
        format!("{} {:02}{:02}", self.date(), self.hour, self.minute)
    }
}

/// The moment an input happened.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Now {
    /// Milliseconds on a clock that only moves forward (from app start).
    pub ms: u64,
    pub local: LocalTime,
    /// Seconds since 1970 (UTC), to turn file times into local dates.
    pub unix: i64,
}

/// 2026-12-21 17:44:00 UTC, the moment tests start at.
const TEST_EPOCH: i64 = 1_797_875_040;

impl Now {
    /// A time for tests: `ms` milliseconds after 2026-12-21 17:44 (UTC, and
    /// local time is UTC).
    pub fn at(ms: u64) -> Self {
        let unix = TEST_EPOCH + (ms / 1000) as i64;
        Now {
            ms,
            local: local_from_unix(unix),
            unix,
        }
    }

    /// Local minus UTC, in seconds, from the two clocks.
    fn offset(&self) -> i64 {
        let l = self.local;
        let local_secs = days_from_civil(l.year, l.month, l.day) * 86_400
            + l.hour as i64 * 3_600
            + l.minute as i64 * 60
            + l.second as i64;
        // Round to the minute: the two readings may straddle a second.
        ((local_secs - self.unix) as f64 / 60.0).round() as i64 * 60
    }

    /// The local date of a moment given in seconds since 1970.
    pub fn local_date(&self, unix: i64) -> (i32, u8, u8) {
        civil_from_days((unix + self.offset()).div_euclid(86_400))
    }

    /// How a file list shows when something changed: `today`, `yesterday`,
    /// `12 Dec`, or `12 Dec 2025` in another year.
    pub fn age_label(&self, modified: Option<std::time::SystemTime>) -> String {
        let Some(t) = modified else {
            return String::new();
        };
        let unix = match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_secs() as i64,
            Err(e) => -(e.duration().as_secs() as i64),
        };
        let (y, m, d) = self.local_date(unix);
        let today = days_from_civil(self.local.year, self.local.month, self.local.day);
        let day = days_from_civil(y, m, d);
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let month = MONTHS[(m as usize).clamp(1, 12) - 1];
        match today - day {
            0 => "today".into(),
            1 => "yesterday".into(),
            _ if y == self.local.year => format!("{d} {month}"),
            _ => format!("{d} {month} {y}"),
        }
    }
}

fn local_from_unix(unix: i64) -> LocalTime {
    let (year, month, day) = civil_from_days(unix.div_euclid(86_400));
    let secs = unix.rem_euclid(86_400);
    LocalTime {
        year,
        month,
        day,
        hour: (secs / 3_600) as u8,
        minute: (secs / 60 % 60) as u8,
        second: (secs % 60) as u8,
    }
}

/// Days since 1970-01-01 for a date (Howard Hinnant's algorithm).
pub fn days_from_civil(y: i32, m: u8, d: u8) -> i64 {
    let y = if m <= 2 { y as i64 - 1 } else { y as i64 };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The date for a count of days since 1970-01-01.
pub fn civil_from_days(z: i64) -> (i32, u8, u8) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    ((if m <= 2 { y + 1 } else { y }) as i32, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_round_trip() {
        for (y, m, d) in [
            (1970, 1, 1),
            (2000, 2, 29),
            (2026, 12, 21),
            (2027, 1, 1),
            (1969, 12, 31),
        ] {
            assert_eq!(civil_from_days(days_from_civil(y, m, d)), (y, m, d));
        }
        assert_eq!(days_from_civil(1970, 1, 2), 1);
        assert_eq!(
            Now::at(0).unix,
            days_from_civil(2026, 12, 21) * 86_400 + 17 * 3_600 + 44 * 60
        );
    }

    #[test]
    fn age_labels() {
        use std::time::{Duration, UNIX_EPOCH};
        let now = Now::at(0);
        let at = |unix: i64| Some(UNIX_EPOCH + Duration::from_secs(unix as u64));
        assert_eq!(now.age_label(at(now.unix - 3_600)), "today");
        assert_eq!(now.age_label(at(now.unix - 86_400)), "yesterday");
        assert_eq!(
            now.age_label(at(days_from_civil(2026, 12, 12) * 86_400)),
            "12 Dec"
        );
        assert_eq!(
            now.age_label(at(days_from_civil(2025, 3, 4) * 86_400)),
            "4 Mar 2025"
        );
        assert_eq!(now.age_label(None), "");
    }

    #[test]
    fn formats() {
        let t = Now::at(0).local;
        assert_eq!(t.date(), "2026-12-21");
        assert_eq!(t.clock(), "17:44");
        assert_eq!(t.display(), "2026-12-21 17:44");
        assert_eq!(t.file_stamp(), "2026-12-21 1744");
    }
}
