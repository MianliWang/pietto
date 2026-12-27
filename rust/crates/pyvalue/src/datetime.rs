//! `datetime.date` and naive or fixed-offset `datetime.datetime`:
//! `isoformat` and CPython 3.13's C `fromisoformat` (extended and basic
//! forms, ISO week dates, any one-character separator, `,`/`.` fractions cut
//! at six digits, `Z` and `±HH[:MM[:SS[.ffffff]]]` offsets), with its error
//! texts.

use crate::{PyError, PyErrorKind, PyStr, repr};

fn value_error(message: impl Into<String>) -> PyError {
    PyError::new(PyErrorKind::ValueError, message)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    [31, if is_leap(year) { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(month - 1) as usize]
}

/// Days since 0000-12-31 (`date.toordinal()`).
fn ymd_to_ord(year: i64, month: i64, day: i64) -> i64 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400 + (1..month).map(|m| days_in_month(year, m)).sum::<i64>() + day
}

fn ord_to_ymd(ordinal: i64) -> (i64, i64, i64) {
    let mut n = ordinal - 1;
    let n400 = n.div_euclid(146_097);
    n = n.rem_euclid(146_097);
    let n100 = n / 36_524;
    n %= 36_524;
    let n4 = n / 1_461;
    n %= 1_461;
    let n1 = n / 365;
    n %= 365;
    let year = n400 * 400 + 1 + n100 * 100 + n4 * 4 + n1;
    if n1 == 4 || n100 == 4 {
        return (year - 1, 12, 31);
    }
    let mut month = 1;
    while n >= days_in_month(year, month) {
        n -= days_in_month(year, month);
        month += 1;
    }
    (year, month, n + 1)
}

/// A `datetime.date`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    /// 1..=9999.
    pub year: i32,
    /// 1..=12.
    pub month: u32,
    /// 1..=days in the month.
    pub day: u32,
}

impl Date {
    /// `date(year, month, day)`.
    ///
    /// # Errors
    /// `ValueError` with `check_date_args`'s text.
    pub fn new(year: i64, month: i64, day: i64) -> Result<Self, PyError> {
        if !(1..=9999).contains(&year) {
            return Err(value_error(format!("year {year} is out of range")));
        }
        if !(1..=12).contains(&month) {
            return Err(value_error("month must be in 1..12"));
        }
        if day < 1 || day > days_in_month(year, month) {
            return Err(value_error("day is out of range for month"));
        }
        Ok(Self { year: year as i32, month: month as u32, day: day as u32 })
    }

    /// `date.toordinal()`.
    #[must_use]
    pub fn to_ordinal(&self) -> i64 {
        ymd_to_ord(self.year.into(), self.month.into(), self.day.into())
    }

    /// `date.fromordinal(ordinal)`; `None` where Python raises.
    #[must_use]
    pub fn from_ordinal(ordinal: i64) -> Option<Self> {
        // `date.max.toordinal()`
        let (year, month, day) = (1..=3_652_059).contains(&ordinal).then(|| ord_to_ymd(ordinal))?;
        Self::new(year, month, day).ok()
    }

    /// `d.isoformat()`.
    #[must_use]
    pub fn isoformat(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `date.fromisoformat(text)`.
    ///
    /// ```
    /// use pyvalue::{datetime::Date, PyStr};
    /// assert_eq!(Date::fromisoformat(&PyStr::from("2020-W53-7")).unwrap().isoformat(), "2021-01-03");
    /// assert_eq!(Date::fromisoformat(&PyStr::from("20240101xx")).unwrap().isoformat(), "2024-01-01");
    /// assert_eq!(Date::fromisoformat(&PyStr::from("2024-02-30")).unwrap_err().message, "day is out of range for month");
    /// ```
    ///
    /// # Errors
    /// `ValueError`: `Invalid isoformat string: {text!r}` or a range text.
    pub fn fromisoformat(text: &PyStr) -> Result<Self, PyError> {
        let invalid = || value_error(format!("Invalid isoformat string: {}", repr::repr_str(text)));
        if text.has_surrogates() {
            return Err(invalid());
        }
        let b = text.as_surrogatepass_bytes();
        if ![7, 8, 10].contains(&b.len()) {
            return Err(invalid());
        }
        let (y, m, d) = parse_date(b, b.len()).ok_or_else(invalid)?;
        Self::new(y, m, d)
    }
}

/// A `datetime.datetime`, naive or with a fixed UTC offset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Datetime {
    /// The date.
    pub date: Date,
    /// 0..=23.
    pub hour: u32,
    /// 0..=59.
    pub minute: u32,
    /// 0..=59.
    pub second: u32,
    /// 0..=999999.
    pub microsecond: u32,
    /// `utcoffset()` in microseconds, strictly inside ±24 hours; `None` when naive.
    pub utcoffset: Option<i64>,
}

/// The `timespec` argument of `datetime.isoformat`, as far as Pietto passes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timespec {
    /// `"auto"`: microseconds only when nonzero.
    Auto,
    /// `"microseconds"`.
    Microseconds,
}

impl Datetime {
    /// `dt.isoformat(sep, timespec)`.
    ///
    /// ```
    /// use pyvalue::datetime::{Date, Datetime, Timespec};
    /// let dt = Datetime { date: Date::new(2024, 1, 2).unwrap(), hour: 3, minute: 4, second: 5, microsecond: 0, utcoffset: Some(-5_400_000_000) };
    /// assert_eq!(dt.isoformat('T', Timespec::Auto), "2024-01-02T03:04:05-01:30");
    /// assert_eq!(dt.isoformat(' ', Timespec::Microseconds), "2024-01-02 03:04:05.000000-01:30");
    /// ```
    #[must_use]
    pub fn isoformat(&self, sep: char, timespec: Timespec) -> String {
        let mut out = format!("{}{sep}{:02}:{:02}:{:02}", self.date.isoformat(), self.hour, self.minute, self.second);
        if self.microsecond != 0 || timespec == Timespec::Microseconds {
            out += &format!(".{:06}", self.microsecond);
        }
        if let Some(offset) = self.utcoffset {
            let sign = if offset < 0 { '-' } else { '+' };
            let (seconds, micro) = (offset.abs() / 1_000_000, offset.abs() % 1_000_000);
            let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
            out += &format!("{sign}{h:02}:{m:02}");
            if micro != 0 {
                out += &format!(":{s:02}.{micro:06}");
            } else if s != 0 {
                out += &format!(":{s:02}");
            }
        }
        out
    }

    /// `datetime.fromisoformat(text)` (CPython 3.13's C parser).
    ///
    /// ```
    /// use pyvalue::datetime::{Datetime, Timespec};
    /// use pyvalue::PyStr;
    /// let dt = Datetime::fromisoformat(&PyStr::from("2024-01-01T10:00:00.1234567Z")).unwrap();
    /// assert_eq!(dt.isoformat('T', Timespec::Auto), "2024-01-01T10:00:00.123456+00:00");
    /// assert_eq!(Datetime::fromisoformat(&PyStr::from("2024-01-01 24:00")).unwrap_err().message, "hour must be in 0..23");
    /// ```
    ///
    /// # Errors
    /// `ValueError`: `Invalid isoformat string: {text!r}`, the offset range
    /// text, or a field range text.
    pub fn fromisoformat(text: &PyStr) -> Result<Self, PyError> {
        let invalid = || value_error(format!("Invalid isoformat string: {}", repr::repr_str(text)));
        let mut cps: Vec<u32> = text.code_points().collect();
        if cps.len() < 7 {
            return Err(invalid());
        }
        // _sanitize_isoformat_str: the first non-ASCII character at 7, 8 or 10 reads as `T`.
        if let Some(&pos) =
            [7, 8, 10].iter().take_while(|&&p| p <= cps.len()).find(|&&p| cps.get(p).is_some_and(|&c| c > 127))
        {
            cps[pos] = u32::from(b'T');
        }
        let clean = PyStr::from_code_points(cps).map_err(|_| invalid())?;
        if clean.has_surrogates() {
            return Err(invalid());
        }
        let b = clean.as_surrogatepass_bytes();
        let len = b.len();
        let sep = find_separator(b).ok_or_else(invalid)?;
        let (year, month, day) = parse_date(b, sep).ok_or_else(invalid)?;
        let mut time = Time::default();
        if len > sep {
            time = parse_time(b, sep + 1).ok_or_else(invalid)?;
        }
        let utcoffset = match time.offset {
            Some(0) | None => time.offset,
            Some(offset) if offset.abs() < 86_400_000_000 => Some(offset),
            Some(offset) => return Err(value_error(offset_error(offset))),
        };
        let date = Date::new(year, month, day)?;
        let checks = [
            (time.hour, 23, "hour must be in 0..23"),
            (time.minute, 59, "minute must be in 0..59"),
            (time.second, 59, "second must be in 0..59"),
        ];
        if let Some((_, _, message)) = checks.iter().find(|(v, max, _)| v > max) {
            return Err(value_error(*message));
        }
        Ok(Self {
            date,
            hour: time.hour as u32,
            minute: time.minute as u32,
            second: time.second as u32,
            microsecond: time.microsecond as u32,
            utcoffset,
        })
    }
}

/// `new_timezone`'s error for an offset of `micros` microseconds, with the
/// normalized `timedelta` repr.
fn offset_error(micros: i64) -> String {
    let (days, rest) = (micros.div_euclid(86_400_000_000), micros.rem_euclid(86_400_000_000));
    let (seconds, us) = (rest / 1_000_000, rest % 1_000_000);
    let fields: Vec<String> = [("days", days), ("seconds", seconds), ("microseconds", us)]
        .iter()
        .filter(|(_, v)| *v != 0)
        .map(|(k, v)| format!("{k}={v}"))
        .collect();
    format!(
        "offset must be a timedelta strictly between -timedelta(hours=24) and timedelta(hours=24), not \
         datetime.timedelta({}).",
        if fields.is_empty() { "0".to_owned() } else { fields.join(", ") }
    )
}

/// The byte at `k` of a NUL-terminated C string.
fn at(b: &[u8], k: usize) -> u8 {
    b.get(k).copied().unwrap_or(0)
}

/// `parse_digits`: `n` ASCII digits at `*p`, advancing `*p`.
fn digits(b: &[u8], p: &mut usize, n: usize) -> Option<i64> {
    let mut v = 0;
    for _ in 0..n {
        let d = at(b, *p).wrapping_sub(b'0');
        *p += 1;
        if d > 9 {
            return None;
        }
        v = v * 10 + i64::from(d);
    }
    Some(v)
}

/// `_find_isoformat_datetime_separator` (`None` for its -1).
fn find_separator(b: &[u8]) -> Option<usize> {
    let len = b.len();
    if len == 7 {
        return Some(7);
    }
    if at(b, 4) == b'-' {
        if at(b, 5) != b'W' {
            return Some(10);
        }
        if len < 8 {
            return None;
        }
        if len > 8 && at(b, 8) == b'-' {
            if len == 9 {
                return None;
            }
            return Some(if len > 10 && at(b, 10).is_ascii_digit() { 8 } else { 10 });
        }
        return Some(8);
    }
    if at(b, 4) != b'W' {
        return Some(8);
    }
    let idx = (7..len).find(|&k| !at(b, k).is_ascii_digit()).unwrap_or(len);
    Some(if idx < 9 {
        idx
    } else if idx % 2 == 0 {
        7
    } else {
        8
    })
}

/// `parse_isoformat_date` over the first `len` bytes (it reads no further
/// than the week-date day): `(year, month, day)`, unvalidated.
fn parse_date(b: &[u8], len: usize) -> Option<(i64, i64, i64)> {
    let mut p = 0;
    let year = digits(b, &mut p, 4)?;
    let uses_separator = at(b, p) == b'-';
    if uses_separator {
        p += 1;
    }
    if at(b, p) == b'W' {
        p += 1;
        let week = digits(b, &mut p, 2)?;
        let mut weekday = 1;
        if p < len {
            if uses_separator {
                p += 1;
                if at(b, p - 1) != b'-' {
                    return None;
                }
            }
            weekday = digits(b, &mut p, 1)?;
        }
        return iso_to_ymd(year, week, weekday);
    }
    let month = digits(b, &mut p, 2)?;
    if uses_separator {
        p += 1;
        if at(b, p - 1) != b'-' {
            return None;
        }
    }
    let day = digits(b, &mut p, 2)?;
    Some((year, month, day))
}

fn iso_to_ymd(year: i64, week: i64, weekday: i64) -> Option<(i64, i64, i64)> {
    if !(1..=9999).contains(&year) {
        return None;
    }
    let first = ymd_to_ord(year, 1, 1);
    let first_weekday = (first + 6) % 7;
    if !(1..53).contains(&week) && !(week == 53 && (first_weekday == 3 || (first_weekday == 2 && is_leap(year)))) {
        return None;
    }
    if !(1..8).contains(&weekday) {
        return None;
    }
    let monday = first - first_weekday + if first_weekday > 3 { 7 } else { 0 };
    Some(ord_to_ymd(monday + (week - 1) * 7 + weekday - 1))
}

#[derive(Default)]
struct Time {
    hour: i64,
    minute: i64,
    second: i64,
    microsecond: i64,
    offset: Option<i64>,
}

/// `parse_hh_mm_ss_ff` from `start` to `end`: its return code (0 at the end
/// of the string, 1 when more follows, `None` for an error) and the fields.
fn hh_mm_ss_ff(b: &[u8], start: usize, end: usize) -> Option<(bool, [i64; 4])> {
    let mut vals = [0i64; 4];
    let mut p = start;
    let mut has_separator = true;
    for i in 0..3 {
        vals[i] = digits(b, &mut p, 2)?;
        let c = at(b, p);
        p += 1;
        if i == 0 {
            has_separator = c == b':';
        }
        if p >= end {
            return Some((c != 0, vals));
        } else if has_separator && c == b':' {
            continue;
        } else if c == b'.' || c == b',' {
            break;
        } else if !has_separator {
            p -= 1;
        } else {
            return None;
        }
    }
    let to_parse = (end - p).min(6);
    let fraction = digits(b, &mut p, to_parse)?;
    vals[3] = fraction * 10i64.pow((6 - to_parse) as u32);
    while at(b, p).is_ascii_digit() {
        p += 1;
    }
    Some((at(b, p) != 0, vals))
}

/// `parse_isoformat_time` from `start` to the end of `b`.
fn parse_time(b: &[u8], start: usize) -> Option<Time> {
    let end = b.len();
    let mut tz = start;
    loop {
        if matches!(at(b, tz), b'Z' | b'+' | b'-') {
            break;
        }
        tz += 1;
        if tz >= end {
            break;
        }
    }
    let (more, [hour, minute, second, microsecond]) = hh_mm_ss_ff(b, start, tz)?;
    let mut time = Time { hour, minute, second, microsecond, offset: None };
    if tz == end {
        return (!more).then_some(time);
    }
    if at(b, tz) == b'Z' {
        time.offset = Some(0);
        return (at(b, tz + 1) == 0).then_some(time);
    }
    let sign = if at(b, tz) == b'-' { -1 } else { 1 };
    let (more, [h, m, s, us]) = hh_mm_ss_ff(b, tz + 1, end)?;
    if more {
        return None;
    }
    // tzinfo_from_isoformat_results: zero whole seconds is UTC, whatever the fraction.
    let seconds = h * 3600 + m * 60 + s;
    time.offset = Some(if seconds == 0 { 0 } else { sign * (seconds * 1_000_000 + us) });
    Some(time)
}
