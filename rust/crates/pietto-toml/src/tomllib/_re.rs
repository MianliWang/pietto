//! `tomllib._re`: `RE_NUMBER`, `RE_LOCALTIME` and `RE_DATETIME`, matched by
//! hand (every quantifier is greedy and nothing after it can force a
//! backtrack, so the greedy match is the regex's), and their converters.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use super::_parser::Error;
use super::_types::Pos;
use crate::value::{Date, Datetime, Int, Time, Value};

/// A regex character class.
type Class = fn(&char) -> bool;

fn is(src: &[char], i: Pos, class: Class) -> bool {
    src.get(i).is_some_and(class)
}

fn two_digits(src: &[char], i: Pos) -> Option<u8> {
    let tens = src.get(i)?.to_digit(10)?;
    let ones = src.get(i + 1)?.to_digit(10)?;
    u8::try_from(tens * 10 + ones).ok()
}

/// `D(?:_?D)*` from `i`, where `src[i]` is a `D`: the end of the run.
fn underscored_run(src: &[char], mut i: Pos, class: Class) -> Pos {
    i += 1;
    loop {
        if is(src, i, class) {
            i += 1;
        } else if src.get(i) == Some(&'_') && is(src, i + 1, class) {
            i += 2;
        } else {
            return i;
        }
    }
}

/// A `_TIME_RE_STR` match.
pub(super) struct TimeMatch {
    pub(super) end: Pos,
    hour: u8,
    minute: u8,
    second: u8,
    /// The `[0-9]{1,6}` group.
    micros: Option<String>,
}

/// `RE_LOCALTIME.match(src, pos)`.
pub(super) fn re_localtime(src: &[char], pos: Pos) -> Option<TimeMatch> {
    let hour = two_digits(src, pos).filter(|h| *h <= 23)?;
    let minute = two_digits(src, pos + 3).filter(|m| *m <= 59 && src[pos + 2] == ':')?;
    let second = two_digits(src, pos + 6).filter(|s| *s <= 59 && src[pos + 5] == ':')?;
    let mut end = pos + 8;
    let mut micros = None;
    if src.get(end) == Some(&'.') && is(src, end + 1, char::is_ascii_digit) {
        end += 1;
        let start = end;
        while is(src, end, char::is_ascii_digit) {
            end += 1;
        }
        micros = Some(src[start..end.min(start + 6)].iter().collect());
    }
    Some(TimeMatch {
        end,
        hour,
        minute,
        second,
        micros,
    })
}

enum Offset {
    Zulu,
    Fixed { sign: char, hour: u8, minute: u8 },
}

/// A `RE_DATETIME` match.
pub(super) struct DatetimeMatch {
    pub(super) end: Pos,
    year: u16,
    month: u8,
    day: u8,
    time: Option<(TimeMatch, Option<Offset>)>,
}

/// `RE_DATETIME.match(src, pos)`.
pub(super) fn re_datetime(src: &[char], pos: Pos) -> Option<DatetimeMatch> {
    let year = (pos..pos + 4).try_fold(0u16, |acc, i| {
        Some(acc * 10 + src.get(i)?.to_digit(10)? as u16)
    })?;
    let month = two_digits(src, pos + 5).filter(|m| (1..=12).contains(m) && src[pos + 4] == '-')?;
    let day = two_digits(src, pos + 8).filter(|d| (1..=31).contains(d) && src[pos + 7] == '-')?;
    let mut end = pos + 10;
    let mut time = None;
    if matches!(src.get(end), Some('T' | 't' | ' '))
        && let Some(clock) = re_localtime(src, end + 1)
    {
        end = clock.end;
        let offset = match src.get(end) {
            Some('Z' | 'z') => {
                end += 1;
                Some(Offset::Zulu)
            }
            Some(&sign @ ('+' | '-')) => {
                let hour = two_digits(src, end + 1).filter(|h| *h <= 23);
                let minute = two_digits(src, end + 4).filter(|m| *m <= 59 && src[end + 3] == ':');
                hour.zip(minute).map(|(hour, minute)| {
                    end += 6;
                    Offset::Fixed { sign, hour, minute }
                })
            }
            _ => None,
        };
        time = Some((clock, offset));
    }
    Some(DatetimeMatch {
        end,
        year,
        month,
        day,
        time,
    })
}

/// A `RE_NUMBER` match: `radix` 0 is the decimal alternative.
pub(super) struct NumberMatch {
    pub(super) end: Pos,
    radix: u32,
    /// `match.group("floatpart")` is not empty.
    float: bool,
}

/// `RE_NUMBER.match(src, pos)`.
pub(super) fn re_number(src: &[char], pos: Pos) -> Option<NumberMatch> {
    if src.get(pos) == Some(&'0') {
        let prefixed: [(char, u32, Class); 3] = [
            ('x', 16, char::is_ascii_hexdigit),
            ('b', 2, |c| matches!(c, '0' | '1')),
            ('o', 8, |c| matches!(c, '0'..='7')),
        ];
        for (prefix, radix, class) in prefixed {
            if src.get(pos + 1) == Some(&prefix) && is(src, pos + 2, class) {
                return Some(NumberMatch {
                    end: underscored_run(src, pos + 2, class),
                    radix,
                    float: false,
                });
            }
        }
    }
    let digit: Class = char::is_ascii_digit;
    let mut i = pos + usize::from(matches!(src.get(pos), Some('+' | '-')));
    match src.get(i) {
        Some('0') => i += 1,
        Some('1'..='9') => i = underscored_run(src, i, digit),
        _ => return None,
    }
    let integer_end = i;
    if src.get(i) == Some(&'.') && is(src, i + 1, digit) {
        i = underscored_run(src, i + 1, digit);
    }
    if matches!(src.get(i), Some('e' | 'E')) {
        let mantissa_end = i + 1 + usize::from(matches!(src.get(i + 1), Some('+' | '-')));
        if is(src, mantissa_end, digit) {
            i = underscored_run(src, mantissa_end, digit);
        }
    }
    Some(NumberMatch {
        end: i,
        radix: 0,
        float: i != integer_end,
    })
}

/// `cached_tz`'s `lru_cache`: the `(sign, hour, minute)` it has seen.
static CACHED_TZ: Mutex<BTreeSet<(char, u8, u8)>> = Mutex::new(BTreeSet::new());

/// `tomllib._re.cached_tz.cache_clear()`.
pub fn cached_tz_cache_clear() {
    CACHED_TZ
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

fn check_date(date: Date) -> Result<Date, Error> {
    let leap = date.year.is_multiple_of(4)
        && (!date.year.is_multiple_of(100) || date.year.is_multiple_of(400));
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if date.year == 0 {
        return Err(Error::Value("year 0 is out of range".into()));
    }
    if date.day > days[usize::from(date.month) - 1] {
        return Err(Error::Value("day is out of range for month".into()));
    }
    Ok(date)
}

/// `match_to_datetime(match)`, called with `frames` left: the
/// `ValueError` of `date()`/`datetime()` is [`Error::Value`].
pub(super) fn match_to_datetime(m: &DatetimeMatch, frames: u32) -> Result<Value, Error> {
    if frames < 1 {
        return Err(Error::Recursion);
    }
    let date = Date {
        year: m.year,
        month: m.month,
        day: m.day,
    };
    let Some((clock, offset)) = &m.time else {
        return Ok(Value::Date(check_date(date)?));
    };
    let offset_minutes = match offset {
        None => None,
        Some(Offset::Zulu) => Some(0),
        Some(Offset::Fixed { sign, hour, minute }) => {
            let mut cache = CACHED_TZ.lock().unwrap_or_else(PoisonError::into_inner);
            if !cache.contains(&(*sign, *hour, *minute)) {
                if frames < 2 {
                    return Err(Error::Recursion);
                }
                cache.insert((*sign, *hour, *minute));
            }
            let minutes = i16::from(*hour) * 60 + i16::from(*minute);
            Some(if *sign == '+' { minutes } else { -minutes })
        }
    };
    Ok(Value::Datetime(Datetime {
        date: check_date(date)?,
        time: to_time(clock),
        offset_minutes,
    }))
}

fn to_time(m: &TimeMatch) -> Time {
    let microsecond = m.micros.as_ref().map_or(0, |digits| {
        format!("{digits:0<6}").parse().expect("six digits")
    });
    Time {
        hour: m.hour,
        minute: m.minute,
        second: m.second,
        microsecond,
    }
}

/// `match_to_localtime(match)` (its frame is the caller's to check).
pub(super) fn match_to_localtime(m: &TimeMatch) -> Value {
    Value::Time(to_time(m))
}

/// The builtin `float(text)` on a `RE_NUMBER` float or a special float.
pub(super) fn float(text: &str) -> f64 {
    let magnitude = match text.trim_start_matches(['+', '-']) {
        "inf" => f64::INFINITY,
        "nan" => f64::from_bits(0x7ff8_0000_0000_0000),
        _ => {
            return text
                .replace('_', "")
                .parse()
                .expect("RE_NUMBER float syntax");
        }
    };
    if text.starts_with('-') {
        -magnitude
    } else {
        magnitude
    }
}

/// `match_to_number(match, float)`, called with `frames` left: an `int`
/// over 4300 decimal digits is [`Error::Value`].
pub(super) fn match_to_number(
    src: &[char],
    pos: Pos,
    m: &NumberMatch,
    frames: u32,
) -> Result<Value, Error> {
    if frames < 1 {
        return Err(Error::Recursion);
    }
    let text: String = src[pos..m.end].iter().filter(|c| **c != '_').collect();
    if m.float {
        return Ok(Value::Float(float(&text)));
    }
    if m.radix != 0 {
        return Ok(Value::Int(Int::from_power_of_two(
            &text[2..],
            m.radix.trailing_zeros(),
        )));
    }
    let digits = text.trim_start_matches(['+', '-']);
    if digits.len() > 4300 {
        return Err(Error::Value(format!(
            "Exceeds the limit (4300 digits) for integer string conversion: value has {} digits; \
             use sys.set_int_max_str_digits() to increase the limit",
            digits.len()
        )));
    }
    Ok(Value::Int(Int::from_decimal(text.starts_with('-'), digits)))
}
