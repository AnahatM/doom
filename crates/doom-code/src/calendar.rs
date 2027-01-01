//! Days and times (SPEC.md section 14.9). A moment is a number of milliseconds since 1970, and everything is
//! in UTC. The years are 1 to 9999, so that a year always has four digits.

use std::fmt::Write;

/// The first and the last moment that has a date.
pub const FIRST: i64 = -62_135_596_800_000;
pub const LAST: i64 = 253_402_300_799_999;

const SECOND: i64 = 1_000;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;

/// Room for a day with its time, so that a text is not moved while it grows.
const LONGEST: usize = "2026-12-30T14:05:09Z".len();

const MONTHS: [&str; 12] =
    ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/// The parts of a moment, as the built-in struct `Time` has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    /// 1 for Monday.
    pub weekday: i64,
}

/// The days from 1970 to a date. Years begin in March here, so that a leap day is the last of its year.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year = year.rem_euclid(400);
    let since_march = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + year * 365 + year / 4 - year / 100 + since_march - 719_468
}

/// The other way round: year, month and day.
fn date(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day = days.rem_euclid(146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let since_march = day - (365 * year + year / 4 - year / 100);
    let month = (5 * since_march + 2) / 153;
    let day = since_march - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (era * 400 + year + i64::from(month <= 2), month, day)
}

fn days_in(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn dated(moment: i64) -> Option<i64> {
    (FIRST..=LAST).contains(&moment).then_some(moment)
}

/// `None` outside the years 1 to 9999.
pub fn parts(moment: i64) -> Option<Parts> {
    let moment = dated(moment)?;
    let (day, rest) = (moment.div_euclid(DAY), moment.rem_euclid(DAY));
    let (year, month, date) = date(day);
    Some(Parts {
        year,
        month,
        day: date,
        hour: rest / HOUR,
        minute: rest % HOUR / MINUTE,
        second: rest % MINUTE / SECOND,
        // 1970 began on a Thursday.
        weekday: (day + 3).rem_euclid(7) + 1,
    })
}

/// The beginning of a day, or `None` if there is no such day.
pub fn of(year: i64, month: i64, day: i64) -> Option<i64> {
    let real = (1..=9_999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && day <= days_in(year, month);
    real.then(|| days(year, month, day) * DAY)
}

/// The same time of the same day `months` later, or of the last day of that month if it is shorter.
pub fn add_months(moment: i64, months: i64) -> Option<i64> {
    let p = parts(moment)?;
    let month = (p.year * 12 + p.month - 1).checked_add(months)?;
    let (year, month) = (month.div_euclid(12), month.rem_euclid(12) + 1);
    Some(of(year, month, p.day.min(days_in(year, month)))? + moment.rem_euclid(DAY))
}

/// The next `count` digits as a number.
fn digits(rest: &mut &str, count: usize) -> Option<i64> {
    let (number, after) = rest.split_at_checked(count)?;
    *rest = after;
    number.bytes().all(|b| b.is_ascii_digit()).then(|| number.parse().ok())?
}

fn sign(rest: &mut &str, wanted: char) -> Option<()> {
    *rest = rest.strip_prefix(wanted)?;
    Some(())
}

fn clock(rest: &mut &str) -> Option<i64> {
    let hour = digits(rest, 2)?;
    sign(rest, ':')?;
    let minute = digits(rest, 2)?;
    (hour < 24 && minute < 60).then_some(hour * HOUR + minute * MINUTE)
}

/// Reads `2026-12-30`, or a moment as RFC 3339 writes it. The seconds may be missing. A moment has to say how
/// far it is from UTC, because nobody could tell otherwise when it is.
pub fn parse(text: &str) -> Option<i64> {
    let mut rest = text;
    let year = digits(&mut rest, 4)?;
    sign(&mut rest, '-')?;
    let month = digits(&mut rest, 2)?;
    sign(&mut rest, '-')?;
    let day = of(year, month, digits(&mut rest, 2)?)?;
    if rest.is_empty() {
        return Some(day);
    }
    sign(&mut rest, 'T')?;
    let mut moment = day + clock(&mut rest)?;
    if sign(&mut rest, ':').is_some() {
        let second = digits(&mut rest, 2).filter(|s| *s < 60)?;
        moment += second * SECOND;
        if sign(&mut rest, '.').is_some() {
            let end = rest.find(|c: char| !c.is_ascii_digit())?;
            let (fraction, after) = rest.split_at_checked(end).filter(|(f, _)| !f.is_empty())?;
            rest = after;
            // What is less than a millisecond is left out.
            moment += fraction.bytes().chain(*b"00").take(3).fold(0, |n, b| n * 10 + i64::from(b - b'0'));
        }
    }
    if rest == "Z" {
        return dated(moment);
    }
    let ahead = rest.starts_with('+');
    rest = rest.strip_prefix(['+', '-'])?;
    let offset = clock(&mut rest)?;
    let moment = if ahead { moment - offset } else { moment + offset };
    dated(moment).filter(|_| rest.is_empty())
}

/// `2026-12-30`.
pub fn day(moment: i64) -> Option<String> {
    let p = parts(moment)?;
    let mut out = String::with_capacity(LONGEST);
    write!(out, "{:04}-{:02}-{:02}", p.year, p.month, p.day).ok()?;
    Some(out)
}

/// `2026-12-30T14:05:09Z`.
pub fn text(moment: i64) -> Option<String> {
    let p = parts(moment)?;
    let mut out = day(moment)?;
    write!(out, "T{:02}:{:02}:{:02}Z", p.hour, p.minute, p.second).ok()?;
    Some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Piece<'a> {
    Year,
    Month,
    /// 1 to 12, without a zero in front.
    ShortMonth,
    MonthName,
    Day,
    ShortDay,
    Weekday,
    Hour,
    Minute,
    Second,
    Mark(&'a str),
}

/// How a program writes a moment, such as `DD.MM.YYYY hh:mm`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form<'a>(Vec<Piece<'a>>);

impl<'a> Form<'a> {
    /// Letters that stand for nothing are refused, because `YY` or `HH` would otherwise be shown as it is.
    pub fn new(pattern: &'a str) -> Result<Form<'a>, &'static str> {
        let mut pieces = Vec::new();
        let mut rest = pattern;
        while let Some(first) = rest.chars().next() {
            let end = rest.find(|c| c != first).unwrap_or(rest.len());
            let (run, after) = rest.split_at(end);
            rest = after;
            pieces.push(match run {
                "YYYY" => Piece::Year,
                "MM" => Piece::Month,
                "M" => Piece::ShortMonth,
                "MMM" => Piece::MonthName,
                "DD" => Piece::Day,
                "d" => Piece::ShortDay,
                "ddd" => Piece::Weekday,
                "hh" => Piece::Hour,
                "mm" => Piece::Minute,
                "ss" => Piece::Second,
                _ if first == ' ' || first.is_ascii_punctuation() => Piece::Mark(run),
                "D" => return Err("a day has two digits as DD, and none in front of a small number as d"),
                _ => {
                    return Err("a form has YYYY, MM, M, MMM, DD, d, ddd, hh, mm, ss, spaces and punctuation")
                }
            });
        }
        if pieces.iter().all(|p| matches!(p, Piece::Mark(_))) {
            return Err("a form shows at least one part of a date, such as YYYY");
        }
        Ok(Form(pieces))
    }

    /// It is as long as the pattern, with one character more for each `M` and `d` that is 10 or more.
    pub fn write(&self, moment: i64) -> Option<String> {
        let p = parts(moment)?;
        let name = |names: &[&'static str], n: i64| {
            usize::try_from(n - 1).ok().and_then(|at| names.get(at).copied())
        };
        let mut out = String::with_capacity(LONGEST);
        for piece in &self.0 {
            match piece {
                Piece::Year => write!(out, "{:04}", p.year),
                Piece::Month => write!(out, "{:02}", p.month),
                Piece::ShortMonth => write!(out, "{}", p.month),
                Piece::MonthName => out.write_str(name(&MONTHS, p.month)?),
                Piece::Day => write!(out, "{:02}", p.day),
                Piece::ShortDay => write!(out, "{}", p.day),
                Piece::Weekday => out.write_str(name(&WEEKDAYS, p.weekday)?),
                Piece::Hour => write!(out, "{:02}", p.hour),
                Piece::Minute => write!(out, "{:02}", p.minute),
                Piece::Second => write!(out, "{:02}", p.second),
                Piece::Mark(text) => out.write_str(text),
            }
            .ok()?;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Goes through every day there is, with a calendar that counts them one by one.
    #[test]
    fn every_day() {
        let (mut year, mut month, mut date, mut weekday) = (1, 1, 1, 1);
        let mut moment = FIRST;
        while moment <= LAST {
            let p = parts(moment).unwrap();
            assert_eq!((p.year, p.month, p.day, p.weekday), (year, month, date, weekday));
            assert_eq!(of(year, month, date), Some(moment));
            weekday = weekday % 7 + 1;
            date += 1;
            if date > days_in(year, month) {
                assert_eq!(of(year, month, date), None);
                (date, month) = (1, month + 1);
            }
            if month > 12 {
                (month, year) = (1, year + 1);
            }
            moment += DAY;
        }
        assert_eq!((year, month, date), (10_000, 1, 1));
    }

    #[test]
    fn ends() {
        assert_eq!(text(FIRST).unwrap(), "0001-01-01T00:00:00Z");
        assert_eq!(text(LAST).unwrap(), "9999-12-31T23:59:59Z");
        assert_eq!(text(-1).unwrap(), "1969-12-31T23:59:59Z");
        for outside in [FIRST - 1, LAST + 1, i64::MIN, i64::MAX] {
            assert_eq!((parts(outside), text(outside), day(outside)), (None, None, None));
            assert_eq!(add_months(outside, 0), None);
        }
        assert_eq!((add_months(FIRST, -1), add_months(LAST, 1)), (None, None));
        assert_eq!((add_months(0, i64::MAX), add_months(0, i64::MIN)), (None, None));
        assert_eq!(add_months(FIRST, 9_999 * 12 - 1), of(9_999, 12, 1));
        for wrong in
            [(0, 1, 1), (10_000, 1, 1), (2026, 0, 1), (2026, 13, 1), (2026, 1, 0), (i64::MIN, 1, i64::MAX)]
        {
            assert_eq!(of(wrong.0, wrong.1, wrong.2), None);
        }
    }

    #[test]
    fn months() {
        let add = |from: &str, n| day(add_months(parse(from).unwrap(), n).unwrap()).unwrap();
        assert_eq!(add("2024-01-31", 1), "2024-02-29");
        assert_eq!(add("2023-01-31", 1), "2023-02-28");
        assert_eq!(add("2024-02-29", 12), "2025-02-28");
        assert_eq!(add("2024-03-31", -1), "2024-02-29");
        assert_eq!(add("2024-01-15", -1), "2023-12-15");
        assert_eq!(add("2024-01-31", 0), "2024-01-31");
    }

    #[test]
    fn reading() {
        for (from, to) in [
            ("2026-12-30T14:05Z", "2026-12-30T14:05:00Z"),
            ("2026-12-30T14:05:09.9999Z", "2026-12-30T14:05:09Z"),
            ("2026-12-30T00:30:00+01:00", "2026-12-29T23:30:00Z"),
            ("2026-12-31T23:30-00:45", "2027-01-01T00:15:00Z"),
            ("1969-12-31T23:59:59.5Z", "1969-12-31T23:59:59Z"),
        ] {
            assert_eq!(text(parse(from).unwrap()).unwrap(), to, "{from}");
        }
        assert_eq!(parse("1970-01-01T00:00:00.12Z"), Some(120));
        for bad in [
            "",
            "2026",
            "2026-12",
            "2026-12-32",
            "2026-02-29",
            "0000-01-01",
            "2026-1-01",
            "+2026-01-01",
            "2026-12-30 14:05Z",
            "2026-12-30t14:05Z",
            "2026-12-30T14:05z",
            "2026-12-30T14:05",
            "2026-12-30T",
            "2026-12-30Z",
            "2026-12-30T24:00Z",
            "2026-12-30T14:60Z",
            "2026-12-30T23:59:60Z",
            "2026-12-30T14:05:Z",
            "2026-12-30T14:05:09.Z",
            "2026-12-30T14:05:09,5Z",
            "2026-12-30T14Z",
            "2026-12-30T14:05+1:00",
            "2026-12-30T14:05+0100",
            "2026-12-30T14:05+24:00",
            "2026-12-30T14:05+01:60",
            "2026-12-30T14:05Z ",
            " 2026-12-30",
            "2026-12-30\n",
            "20261230",
            "2026-W53-3",
            "0001-01-01T00:00+00:01",
            "9999-12-31T23:59-00:01",
            "2026-12-30T14:05+01:00Z",
            "\u{662}026-12-30",
            "2026-12-\u{661}0",
            "2026-12-30T14:05:09.\u{661}Z",
            "2026-12-30T14:05:09.5",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn forms() {
        let at = parse("2026-02-03T04:05:06Z").unwrap();
        for (form, shown) in [
            ("DD.MM.YYYY hh:mm", "03.02.2026 04:05"),
            ("ddd, DD MMM YYYY hh:mm:ss", "Tue, 03 Feb 2026 04:05:06"),
            ("YYYYMMDDhhmmss", "20260203040506"),
            ("-- (YYYY) \"", "-- (2026) \""),
        ] {
            assert_eq!(Form::new(form).unwrap().write(at).unwrap(), shown);
            assert_eq!(form.len(), shown.len());
        }
        for (day, shown) in [("2026-02-03", "3.2.2026"), ("2026-10-30", "30.10.2026")] {
            assert_eq!(Form::new("d.M.YYYY").unwrap().write(parse(day).unwrap()).unwrap(), shown);
        }
        for bad in [
            "",
            "-",
            "YY",
            "YYYYY",
            "yyyy",
            "MMMM",
            "D",
            "dd",
            "HH:mm",
            "YYYYT",
            "YYYY 1",
            "YYYY\n",
            "YYYY\u{5e74}",
        ] {
            assert!(Form::new(bad).is_err(), "{bad:?}");
        }
    }
}
