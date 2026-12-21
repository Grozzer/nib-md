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
}

impl Now {
    /// A time for tests: `ms` milliseconds after a fixed date.
    pub fn at(ms: u64) -> Self {
        let secs = ms / 1000;
        Now {
            ms,
            local: LocalTime {
                year: 2026,
                month: 12,
                day: 21,
                hour: 17,
                minute: (44 + secs / 60 % 16) as u8,
                second: (secs % 60) as u8,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let t = Now::at(0).local;
        assert_eq!(t.date(), "2026-12-21");
        assert_eq!(t.clock(), "17:44");
        assert_eq!(t.display(), "2026-12-21 17:44");
        assert_eq!(t.file_stamp(), "2026-12-21 1744");
    }
}
