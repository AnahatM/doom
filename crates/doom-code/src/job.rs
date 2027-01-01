//! Work that a server does by itself at certain times (SPEC.md section 14.3). The compiler, the judge and the
//! runtime read the times with the same code.

use std::fmt;

/// When a job runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum When {
    /// Seconds from one run to the next, counted from the start of the server.
    Every(u32),
    /// Minutes after midnight in UTC.
    Daily(u16),
}

/// A function that a server runs by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub when: When,
    /// The position of a function without parameters.
    pub handler: usize,
}

/// Jobs that one program may have.
pub const MOST: usize = 100;

const MINUTE: u32 = 60;
const HOUR: u32 = 60 * MINUTE;
const DAY: u32 = 24 * HOUR;
/// Each with its letter, the longest first.
const UNITS: [(char, u32); 4] = [('d', DAY), ('h', HOUR), ('m', MINUTE), ('s', 1)];
const LEAST: u32 = 10;
/// The longest time between two runs.
const LONGEST: u32 = 365 * DAY;

fn number(digits: &str) -> Option<u32> {
    let plain = !digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|b| b.is_ascii_digit());
    digits.parse().ok().filter(|_| plain)
}

/// How many seconds a text such as `10m` stands for. `None` if there are too many to count.
pub(crate) fn seconds(text: &str) -> Result<Option<u32>, &'static str> {
    const FORM: &str = "write the time as a number and one of s, m, h and d, such as \"10m\"";
    let (letter, unit) = UNITS.into_iter().find(|(letter, _)| text.ends_with(*letter)).ok_or(FORM)?;
    let digits = text.strip_suffix(letter).filter(|d| !d.starts_with('0')).ok_or(FORM)?;
    Ok(number(digits).ok_or(FORM)?.checked_mul(unit))
}

/// The one way to write a number of seconds, with the largest unit that fits.
pub fn written(seconds: u32) -> String {
    let whole = |(_, unit): &(char, u32)| seconds.is_multiple_of(*unit);
    let (letter, unit) = UNITS.into_iter().find(whole).unwrap_or(('s', 1));
    format!("{}{letter}", seconds / unit)
}

impl When {
    /// The time between two runs, such as `10m`.
    pub fn every(text: &str) -> Result<When, &'static str> {
        match seconds(text)?.filter(|n| *n <= LONGEST) {
            Some(n) if n >= LEAST => Ok(When::Every(n)),
            Some(_) => Err("a job runs at most every 10 seconds"),
            None => Err("a job runs at least once in 365 days"),
        }
    }

    /// A time of the day, such as `03:00`.
    pub fn daily(text: &str) -> Result<When, &'static str> {
        const FORM: &str = "write the time as hours and minutes in UTC, from \"00:00\" to \"23:59\"";
        let (hours, minutes) = text.split_once(':').filter(|_| text.len() == 5).ok_or(FORM)?;
        let part = |digits: &str, below: u32| number(digits).filter(|n| digits.len() == 2 && *n < below);
        let (Some(hours), Some(minutes)) = (part(hours, 24), part(minutes, 60)) else { return Err(FORM) };
        u16::try_from(hours * 60 + minutes).map(When::Daily).map_err(|_| FORM)
    }

    /// The word that begins such a job.
    pub fn word(self) -> &'static str {
        match self {
            When::Every(_) => "every",
            When::Daily(_) => "daily",
        }
    }

    /// The time in the one form that an artifact has.
    pub fn time(self) -> String {
        match self {
            When::Every(seconds) => written(seconds),
            When::Daily(minutes) => format!("{:02}:{:02}", minutes / 60, minutes % 60),
        }
    }
}

impl fmt::Display for When {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} {}", self.word(), self.time())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_between_runs() {
        for (text, seconds, shown) in [
            ("10s", 10, "10s"),
            ("60s", 60, "1m"),
            ("90s", 90, "90s"),
            ("1m", 60, "1m"),
            ("90m", 5_400, "90m"),
            ("24h", 86_400, "1d"),
            ("365d", 31_536_000, "365d"),
        ] {
            let when = When::every(text).unwrap();
            assert_eq!((when, when.time().as_str()), (When::Every(seconds), shown), "{text}");
            assert_eq!(When::every(shown), Ok(when));
        }
        for bad in [
            "",
            "s",
            "10",
            "9s",
            "0s",
            "0d",
            "010s",
            "+10s",
            "-10s",
            "1.5h",
            "10 s",
            " 10s",
            "10S",
            "10ms",
            "1h30m",
            "366d",
            "999999999d",
            "4294967296s",
            "99999999999999999999s",
            "1w",
            "\u{661}\u{660}s",
            "10s\n",
            "1_0s",
        ] {
            assert!(When::every(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn times_of_the_day() {
        for (text, minutes) in [("00:00", 0), ("03:05", 185), ("23:59", 1_439)] {
            let when = When::daily(text).unwrap();
            assert_eq!((when, when.time().as_str()), (When::Daily(minutes), text));
        }
        for bad in [
            "",
            ":",
            "3:00",
            "03:0",
            "24:00",
            "03:60",
            "0300",
            "03-00",
            "03:00:00",
            "+3:00",
            "-1:00",
            "ab:cd",
            "03:00Z",
            " 3:00",
            "03 00",
            "\u{661}:00",
            "3:000",
        ] {
            assert!(When::daily(bad).is_err(), "{bad:?}");
        }
    }
}
