//! The Python values the pinned drivers return, with Python's `repr`.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::{PyInt, PyStr};

/// The time zone psycopg attaches to a loaded `timestamptz`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tz {
    /// `datetime.timezone.utc` (no connection: `get_tzinfo(None)`).
    Utc,
    /// `zoneinfo.ZoneInfo(key)` from the session's `TimeZone` parameter.
    Zone(String),
}

/// A Python value a pinned driver returns for one cell.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// `None` (SQL NULL).
    None,
    /// `bool`.
    Bool(bool),
    /// `int`.
    Int(PyInt),
    /// `float`.
    Float(f64),
    /// `str`.
    Str(PyStr),
    /// `decimal.Decimal`.
    Decimal(DecimalValue),
    /// `datetime.date`.
    Date(Date),
    /// `datetime.datetime`: naive, or converted to the zone with `tzinfo`.
    Datetime(Datetime, Option<Tz>),
    /// `uuid.UUID`.
    Uuid(u128),
    /// `bytes`.
    Bytes(Vec<u8>),
    /// `list` (an array, nested per dimension).
    List(Vec<Value>),
    /// `datetime.timedelta`, normalized as Python stores it.
    Timedelta {
        /// `days`.
        days: i64,
        /// `seconds` (0..86400).
        seconds: i64,
        /// `microseconds` (0..1000000).
        microseconds: i64,
    },
    /// A `set` of `str` (a MySQL SET column). Its Python `repr` order depends
    /// on string hashing, so `repr()` writes `SET` only.
    Set(Vec<PyStr>),
    /// A type the driver loads with a loader this crate does not port yet
    /// (PostgreSQL json, interval, ranges, ...): the oid and the text.
    Unported {
        /// The column's type oid.
        oid: u32,
        /// The cell's text.
        text: Vec<u8>,
    },
}

impl Value {
    /// `repr(value)` as Python writes it.
    #[must_use]
    pub fn repr(&self) -> String {
        match self {
            Value::None => "None".to_owned(),
            Value::Bool(true) => "True".to_owned(),
            Value::Bool(false) => "False".to_owned(),
            Value::Int(i) => i.decimal_unlimited(),
            Value::Float(f) => pyvalue::float::repr(*f),
            Value::Str(s) => pyvalue::repr::repr_str(s),
            Value::Decimal(d) => format!("Decimal('{}')", d.to_sci_string()),
            Value::Date(d) => format!("datetime.date({}, {}, {})", d.year, d.month, d.day),
            Value::Datetime(t, tz) => {
                let mut fields = format!(
                    "{}, {}, {}, {}, {}",
                    t.date.year, t.date.month, t.date.day, t.hour, t.minute
                );
                if t.second != 0 || t.microsecond != 0 {
                    fields += &format!(", {}", t.second);
                }
                if t.microsecond != 0 {
                    fields += &format!(", {}", t.microsecond);
                }
                match tz {
                    None => {}
                    Some(Tz::Utc) => fields += ", tzinfo=datetime.timezone.utc",
                    Some(Tz::Zone(key)) => {
                        fields += &format!(
                            ", tzinfo=zoneinfo.ZoneInfo(key={})",
                            pyvalue::repr::repr_str(&PyStr::from(key.as_str()))
                        );
                    }
                }
                format!("datetime.datetime({fields})")
            }
            Value::Uuid(u) => format!("UUID('{}')", pyvalue::uuid::to_text(*u)),
            Value::Bytes(b) => bytes_repr(b),
            Value::List(items) => format!(
                "[{}]",
                items.iter().map(Value::repr).collect::<Vec<_>>().join(", ")
            ),
            Value::Timedelta {
                days,
                seconds,
                microseconds,
            } => {
                let mut parts = Vec::new();
                if *days != 0 {
                    parts.push(format!("days={days}"));
                }
                if *seconds != 0 {
                    parts.push(format!("seconds={seconds}"));
                }
                if *microseconds != 0 {
                    parts.push(format!("microseconds={microseconds}"));
                }
                if parts.is_empty() {
                    parts.push("0".to_owned());
                }
                format!("datetime.timedelta({})", parts.join(", "))
            }
            Value::Set(_) => "SET".to_owned(),
            Value::Unported { oid, text } => format!("<unported oid {oid} {}>", bytes_repr(text)),
        }
    }
}

/// `repr(bytes)`.
#[must_use]
pub fn bytes_repr(b: &[u8]) -> String {
    let quote = if b.contains(&b'\'') && !b.contains(&b'"') {
        '"'
    } else {
        '\''
    };
    let mut out = format!("b{quote}");
    for &c in b {
        match c {
            b'\\' => out.push_str("\\\\"),
            b'\t' => out.push_str("\\t"),
            b'\n' => out.push_str("\\n"),
            b'\r' => out.push_str("\\r"),
            c if c == quote as u8 => {
                out.push('\\');
                out.push(quote);
            }
            0x20..=0x7e => out.push(c as char),
            c => out.push_str(&format!("\\x{c:02x}")),
        }
    }
    out.push(quote);
    out
}

impl Value {
    /// `datetime.timedelta(days, seconds, microseconds)` normalized.
    #[must_use]
    pub fn timedelta(total_microseconds: i128) -> Self {
        let days = total_microseconds.div_euclid(86_400_000_000);
        let rest = total_microseconds.rem_euclid(86_400_000_000);
        Value::Timedelta {
            days: days as i64,
            seconds: (rest / 1_000_000) as i64,
            microseconds: (rest % 1_000_000) as i64,
        }
    }
}

/// `date.fromordinal(days + 1)` (`days` counted from 0001-01-01), `None`
/// outside years 1..=9999.
#[cfg(any(feature = "postgres", feature = "duckdb"))]
pub(crate) fn from_ordinal(days: i64) -> Option<Date> {
    let mut n = days;
    let n400 = n.div_euclid(146_097);
    n = n.rem_euclid(146_097);
    let n100 = (n / 36_524).min(3);
    n -= n100 * 36_524;
    let n4 = n / 1461;
    n -= n4 * 1461;
    let n1 = (n / 365).min(3);
    n -= n1 * 365;
    let year = n400 * 400 + n100 * 100 + n4 * 4 + n1 + 1;
    if !(1..=9999).contains(&year) {
        return None;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let lengths = [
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
    let mut month = 0;
    while n >= lengths[month] {
        n -= lengths[month];
        month += 1;
    }
    Some(Date {
        year: i32::try_from(year).ok()?,
        month: month as u32 + 1,
        day: u32::try_from(n + 1).ok()?,
    })
}
