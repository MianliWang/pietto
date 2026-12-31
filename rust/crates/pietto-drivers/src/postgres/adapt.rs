//! psycopg 3.3.9's adaptation as `RawCursor` uses it: parameters dumped with
//! `PyFormat.AUTO`, results loaded from the text format.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::{PyInt, PyStr};

pub(crate) use crate::value::from_ordinal;

use super::TypeMod;
use super::errors::PgError;
use super::tables::TYPES;

/// A parameter: the Python value Pietto passes to `cursor.execute`.
#[derive(Clone, Debug, PartialEq)]
pub enum Param {
    /// `None`.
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
    /// `datetime.datetime`; `utcoffset` `Some` for an aware one (fixed offset).
    Datetime(Datetime),
    /// `uuid.UUID`.
    Uuid(u128),
    /// `bytes`.
    Bytes(Vec<u8>),
}

/// One dumped parameter: (type oid, format 0 text / 1 binary, bytes or NULL).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dumped {
    /// The oid sent in `Parse` (0: let the server infer).
    pub oid: u32,
    /// The format code sent in `Bind`.
    pub format: i16,
    /// The value bytes; `None` is SQL NULL.
    pub data: Option<Vec<u8>>,
}

const PG_EPOCH_DAYS: i64 = 730_119; // date(2000, 1, 1).toordinal() - 1

pub(crate) fn ordinal(d: &Date) -> i64 {
    // Days since 0001-01-01 (proleptic Gregorian), as `date.toordinal() - 1`.
    let y = i64::from(d.year) - 1;
    let mut days = y * 365 + y / 4 - y / 100 + y / 400;
    let leap = (d.year % 4 == 0 && d.year % 100 != 0) || d.year % 400 == 0;
    let cum = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    days += cum[d.month as usize - 1] + i64::from(d.day) - 1;
    if leap && d.month > 2 {
        days += 1;
    }
    days
}

fn int_value(i: &PyInt) -> Option<i128> {
    i.decimal_unlimited().parse().ok()
}

/// `PostgresRawQuery.convert`'s dump of one parameter with `PyFormat.AUTO`.
///
/// # Errors
/// psycopg's `DataError` for a `str` holding NUL.
pub fn dump(param: &Param) -> Result<Dumped, PgError> {
    let binary = |oid: u32, data: Vec<u8>| {
        Ok(Dumped {
            oid,
            format: 1,
            data: Some(data),
        })
    };
    match param {
        Param::None => Ok(Dumped {
            oid: 0,
            format: 0,
            data: None,
        }),
        Param::Bool(b) => binary(16, vec![u8::from(*b)]),
        Param::Int(i) => match int_value(i) {
            Some(v) if i16::try_from(v).is_ok() => binary(21, (v as i16).to_be_bytes().to_vec()),
            Some(v) if i32::try_from(v).is_ok() => binary(23, (v as i32).to_be_bytes().to_vec()),
            Some(v) if i64::try_from(v).is_ok() => binary(20, (v as i64).to_be_bytes().to_vec()),
            _ => binary(1700, numeric_binary_int(&i.decimal_unlimited())),
        },
        Param::Float(f) => binary(701, f.to_be_bytes().to_vec()),
        Param::Str(s) => {
            let bytes = s.as_surrogatepass_bytes();
            if bytes.contains(&0) {
                return Err(PgError::client(
                    "DataError",
                    "PostgreSQL text fields cannot contain NUL (0x00) bytes",
                ));
            }
            if s.has_surrogates() {
                // str.encode("utf-8") fails before psycopg sees bytes.
                return Err(PgError::client(
                    "UnicodeEncodeError",
                    "surrogates not allowed",
                ));
            }
            Ok(Dumped {
                oid: 0,
                format: 0,
                data: Some(bytes.to_vec()),
            })
        }
        Param::Decimal(d) => Ok(Dumped {
            oid: 1700,
            format: 0,
            data: Some(decimal_text(d).into_bytes()),
        }),
        Param::Date(d) => binary(
            1082,
            ((ordinal(d) - PG_EPOCH_DAYS) as i32).to_be_bytes().to_vec(),
        ),
        Param::Datetime(t) => {
            let micros = (ordinal(&t.date) - PG_EPOCH_DAYS) * 86_400_000_000
                + (i64::from(t.hour) * 3600 + i64::from(t.minute) * 60 + i64::from(t.second))
                    * 1_000_000
                + i64::from(t.microsecond)
                - t.utcoffset.unwrap_or(0) * 1_000_000;
            binary(
                if t.utcoffset.is_some() { 1184 } else { 1114 },
                micros.to_be_bytes().to_vec(),
            )
        }
        Param::Uuid(u) => binary(2950, u.to_be_bytes().to_vec()),
        Param::Bytes(b) => binary(17, b.clone()),
    }
}

/// The C `DecimalDumper` (text): `str(Decimal)`, except that a string
/// starting with `s` (a positive sNaN) is sent as `NaN`.
fn decimal_text(d: &DecimalValue) -> String {
    let text = d.to_sci_string();
    if text.starts_with('s') {
        "NaN".to_owned()
    } else {
        text
    }
}

/// `dump_int_to_numeric_binary`: an integer as a binary `numeric` with
/// `int(bit_length * log(2) / log(10000)) + 1` base-10000 digits (leading and
/// trailing zero digits kept), weight `ndigits - 1`, scale 0.
fn numeric_binary_int(text: &str) -> Vec<u8> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |d| (true, d));
    let bits = bit_length(digits);
    let ndigits = (bits as f64 * (2f64.ln() / 10_000f64.ln())) as usize + 1;
    let mut groups = vec![0u16; ndigits];
    // Base-10000 groups from the right of the decimal digits.
    let bytes = digits.as_bytes();
    let mut end = bytes.len();
    let mut slot = ndigits;
    while end > 0 && slot > 0 {
        let start = end.saturating_sub(4);
        slot -= 1;
        groups[slot] = std::str::from_utf8(&bytes[start..end])
            .ok()
            .and_then(|g| g.parse().ok())
            .unwrap_or(0);
        end = start;
    }
    let mut out = Vec::with_capacity(8 + 2 * ndigits);
    out.extend_from_slice(&(ndigits as u16).to_be_bytes());
    out.extend_from_slice(&((ndigits - 1) as u16).to_be_bytes());
    out.extend_from_slice(&(if negative { 0x4000u16 } else { 0 }).to_be_bytes());
    out.extend_from_slice(&0u16.to_be_bytes());
    for g in groups {
        out.extend_from_slice(&g.to_be_bytes());
    }
    out
}

/// `int.bit_length()` of a non-negative decimal string.
fn bit_length(digits: &str) -> u32 {
    // Repeated halving of the decimal digit vector: fine for parameters.
    let mut n: Vec<u8> = digits.bytes().map(|b| b - b'0').collect();
    let mut bits = 0;
    while n.iter().any(|&d| d != 0) {
        let mut carry = 0;
        for d in &mut n {
            let cur = carry * 10 + *d;
            *d = cur / 2;
            carry = cur % 2;
        }
        bits += 1;
    }
    bits
}

pub use crate::value::{Tz, Value, bytes_repr};

fn data_error(message: &str) -> PgError {
    PgError::client("DataError", message)
}

fn utf8(data: &[u8]) -> Result<&str, PgError> {
    std::str::from_utf8(data).map_err(|_| PgError::client("UnicodeDecodeError", "invalid utf-8"))
}

fn parse_date(text: &str) -> Result<Date, PgError> {
    let bad = || data_error("can't parse date");
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return Err(
            if text.starts_with(|c: char| c.is_ascii_digit()) || text.contains("infinity") {
                data_error("date too large (after year 10K) or BC")
            } else {
                bad()
            },
        );
    }
    let num = |s: &str| s.parse::<i64>().map_err(|_| bad());
    let date =
        Date::new(num(&text[..4])?, num(&text[5..7])?, num(&text[8..])?).map_err(|_| bad())?;
    Ok(date)
}

fn parse_time(text: &str) -> Result<(u32, u32, u32, u32), PgError> {
    // HH:MM:SS[.ffffff]
    let bad = || data_error("can't parse time");
    let (hms, frac) = text.split_once('.').map_or((text, ""), |(a, b)| (a, b));
    let parts: Vec<&str> = hms.split(':').collect();
    if parts.len() != 3 || frac.len() > 6 || !frac.bytes().all(|c| c.is_ascii_digit()) {
        return Err(bad());
    }
    let num = |s: &str| {
        if s.len() == 2 {
            s.parse::<u32>().map_err(|_| bad())
        } else {
            Err(bad())
        }
    };
    let micro = if frac.is_empty() {
        0
    } else {
        format!("{frac:0<6}").parse::<u32>().map_err(|_| bad())?
    };
    let (h, m, s) = (num(parts[0])?, num(parts[1])?, num(parts[2])?);
    if h > 23 || m > 59 || s > 59 {
        return Err(bad());
    }
    Ok((h, m, s, micro))
}

fn parse_timestamp(text: &str) -> Result<Datetime, PgError> {
    let Some((d, t)) = text.split_once(' ') else {
        return Err(data_error(
            "timestamp too large (after year 10K) or infinity",
        ));
    };
    if t.contains(' ') {
        return Err(data_error("BC timestamp not supported"));
    }
    let date = parse_date(d)?;
    let (hour, minute, second, microsecond) = parse_time(t)?;
    Ok(Datetime {
        date,
        hour,
        minute,
        second,
        microsecond,
        utcoffset: None,
    })
}

fn parse_timestamptz(text: &str, tz: &Tz) -> Result<Value, PgError> {
    let sign_at = text.rfind(['+', '-']).filter(|&i| i > 10);
    let Some(i) = sign_at else {
        return Err(data_error(
            "timestamp too large (after year 10K) or infinity",
        ));
    };
    let naive = parse_timestamp(&text[..i])?;
    let off: Vec<&str> = text[i + 1..].split(':').collect();
    let mut seconds = 0i64;
    for (part, scale) in off.iter().zip([3600, 60, 1]) {
        seconds += part
            .parse::<i64>()
            .map_err(|_| data_error("can't parse timezone"))?
            * scale;
    }
    if text.as_bytes()[i] == b'-' {
        seconds = -seconds;
    }
    let local = (ordinal(&naive.date) * 86_400
        + i64::from(naive.hour) * 3600
        + i64::from(naive.minute) * 60
        + i64::from(naive.second))
        - seconds;
    let offset = match tz {
        Tz::Utc => 0,
        Tz::Zone(key) if utc_zone(key) => 0,
        Tz::Zone(_) => {
            return Err(PgError::client(
                "NotImplementedError",
                "only UTC session zones are ported",
            ));
        }
    };
    let utc = local + offset;
    let date =
        from_ordinal(utc.div_euclid(86_400)).ok_or_else(|| data_error("timestamp out of range"))?;
    let secs = utc.rem_euclid(86_400) as u32;
    Ok(Value::Datetime(
        Datetime {
            date,
            hour: secs / 3600,
            minute: secs / 60 % 60,
            second: secs % 60,
            microsecond: naive.microsecond,
            utcoffset: Some(offset),
        },
        Some(tz.clone()),
    ))
}

/// Zone keys whose offset is always zero (tzdata 2025).
fn utc_zone(key: &str) -> bool {
    matches!(
        key,
        "UTC"
            | "Etc/UTC"
            | "UCT"
            | "Etc/UCT"
            | "GMT"
            | "Etc/GMT"
            | "GMT0"
            | "Etc/GMT0"
            | "GMT+0"
            | "Etc/GMT+0"
            | "GMT-0"
            | "Etc/GMT-0"
            | "Greenwich"
            | "Etc/Greenwich"
            | "Universal"
            | "Etc/Universal"
            | "Zulu"
            | "Etc/Zulu"
    )
}

fn parse_bytea(data: &[u8]) -> Result<Vec<u8>, PgError> {
    let Some(hex) = data.strip_prefix(b"\\x") else {
        // bytea_output=escape doubles a backslash and writes non-printable
        // bytes as a backslash followed by exactly three octal digits.
        let mut bytes = Vec::with_capacity(data.len());
        let mut input = data;
        while let Some((&byte, rest)) = input.split_first() {
            input = rest;
            bytes.push(match byte {
                b'\\' => match rest {
                    [b'\\', tail @ ..] => {
                        input = tail;
                        b'\\'
                    }
                    [a @ b'0'..=b'3', b @ b'0'..=b'7', c @ b'0'..=b'7', tail @ ..] => {
                        input = tail;
                        (a - b'0') * 64 + (b - b'0') * 8 + (c - b'0')
                    }
                    _ => return Err(data_error("bad bytea escape")),
                },
                b' '..=b'~' => byte,
                _ => return Err(data_error("bad bytea character")),
            });
        }
        return Ok(bytes);
    };
    if hex.len() % 2 != 0 {
        return Err(data_error("odd-length bytea"));
    }
    if !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err(data_error("bad hex"));
    }
    hex.chunks(2)
        .map(|p| {
            std::str::from_utf8(p)
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
                .ok_or_else(|| data_error("bad hex"))
        })
        .collect()
}

/// The element oid of an array oid psycopg loads as a list of a ported kind.
fn element_of(oid: u32) -> Option<u32> {
    Some(match oid {
        1000 => 16,
        1001 => 17,
        1002 => 18,
        1003 => 19,
        1005 => 21,
        1007 => 23,
        1009 => 25,
        1014 => 1042,
        1015 => 1043,
        1016 => 20,
        1021 => 700,
        1022 => 701,
        1028 => 26,
        1115 => 1114,
        1182 => 1082,
        1185 => 1184,
        1231 => 1700,
        2951 => 2950,
        _ => return None,
    })
}

/// psycopg's text loader for `oid` applied to one non-NULL cell; `tz` is the
/// zone `timestamptz` values are converted to.
///
/// # Errors
/// The exception psycopg raises while loading (`DataError` for dates out of
/// Python's range, BC or infinite values), or `NotImplementedError` for a
/// session zone this crate does not convert to.
pub fn load(oid: u32, data: &[u8], tz: &Tz) -> Result<Value, PgError> {
    Ok(match oid {
        16 => Value::Bool(data == b"t"),
        20 | 21 | 23 | 26 => Value::Int(
            PyInt::parse(&PyStr::from(utf8(data)?)).map_err(|_| data_error("invalid int"))?,
        ),
        700 | 701 => Value::Float(
            utf8(data)?
                .parse::<f64>()
                .map_err(|_| data_error("invalid float"))?,
        ),
        1700 => Value::Decimal(
            DecimalValue::parse(&PyStr::from(utf8(data)?))
                .map_err(|_| data_error("invalid numeric"))?,
        ),
        1082 => Value::Date(parse_date(utf8(data)?)?),
        1114 => Value::Datetime(parse_timestamp(utf8(data)?)?, None),
        1184 => parse_timestamptz(utf8(data)?, tz)?,
        2950 => Value::Uuid(
            pyvalue::uuid::parse(&PyStr::from(utf8(data)?))
                .map_err(|_| data_error("invalid uuid"))?,
        ),
        17 => Value::Bytes(parse_bytea(data)?),
        // Preserve the server's text, including whitespace, object key order
        // and the JSON token null. SQL NULL is handled before this loader.
        114 | 3802 => Value::Str(PyStr::from(utf8(data)?)),
        _ if element_of(oid).is_some() => load_array(data, element_of(oid).unwrap_or(25), tz)?,
        _ if text_loaded(oid) => Value::Str(PyStr::from(utf8(data)?)),
        _ => Value::Unported {
            oid,
            text: data.to_vec(),
        },
    })
}

/// [`load`], with the server's text for a value that Python's type does not hold, such as an
/// infinite date: the check of the result refuses it and names its column.
///
/// # Errors
/// As [`load`]'s, but for such a value.
pub fn load_stored(oid: u32, data: &[u8], tz: &Tz) -> Result<Value, PgError> {
    match load(oid, data, tz) {
        Err(error) if error.class == "DataError" => {
            let text = std::str::from_utf8(data).map_err(|_| error)?;
            Ok(Value::Str(text.into()))
        }
        loaded => loaded,
    }
}

/// Oids psycopg loads with `TextLoader`: its registered text types and every
/// oid it has no loader for (the `INVALID_OID` fallback).
fn text_loaded(oid: u32) -> bool {
    matches!(oid, 0 | 18 | 19 | 25 | 1042 | 1043) || !psycopg_loads(oid)
}

/// Whether psycopg registers a text loader of its own for `oid` (so the
/// `str` fallback does not apply).
fn psycopg_loads(oid: u32) -> bool {
    const REGISTERED: &[u32] = &[
        16, 17, 18, 19, 20, 21, 23, 25, 26, 114, 143, 199, 271, 629, 650, 651, 700, 701, 719, 775,
        791, 869, 1000, 1001, 1002, 1003, 1005, 1006, 1007, 1008, 1009, 1010, 1011, 1012, 1013,
        1014, 1015, 1016, 1017, 1018, 1019, 1020, 1021, 1022, 1027, 1028, 1034, 1040, 1041, 1042,
        1043, 1082, 1083, 1114, 1115, 1182, 1183, 1184, 1185, 1186, 1187, 1231, 1266, 1270, 1561,
        1563, 1700, 2201, 2207, 2208, 2209, 2210, 2211, 2249, 2287, 2949, 2950, 2951, 3221, 3643,
        3644, 3645, 3735, 3770, 3802, 3807, 3904, 3905, 3906, 3907, 3908, 3909, 3910, 3911, 3912,
        3913, 3926, 3927, 4073, 4090, 4097, 4192, 4451, 4532, 4533, 4534, 4535, 4536, 6150, 6151,
        6152, 6153, 6155, 6157,
    ];
    REGISTERED.binary_search(&oid).is_ok()
}

/// One slot of an array being parsed: a value, or a nested list by arena index.
enum Slot {
    Value(Value),
    List(usize),
}

fn build(arena: &mut [Vec<Slot>], at: usize) -> Value {
    let slots = std::mem::take(&mut arena[at]);
    Value::List(
        slots
            .into_iter()
            .map(|slot| match slot {
                Slot::Value(v) => v,
                Slot::List(i) => build(arena, i),
            })
            .collect(),
    )
}

/// The text between the quotes of an array's element, without its escapes.
fn unescaped(inner: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(inner.len());
    let mut k = 0;
    while k < inner.len() {
        if inner[k] == b'\\' && k + 1 < inner.len() && inner[k + 1] != b'\n' {
            k += 1;
        }
        out.push(inner[k]);
        k += 1;
    }
    out
}

/// The elements of an array of one dimension, each loaded as [`load_stored`] does when it is asked
/// for: a whole list of values takes many times the room of its text.
#[derive(Debug)]
pub struct Elements<'a> {
    /// What is left: a separator, or the brace that ends the array, comes first.
    rest: &'a [u8],
    element: u32,
    tz: &'a Tz,
}

/// The elements of the array `data` of the type `oid`.
///
/// # Errors
/// `DataError` for another type, or for a text that does not begin as an array.
pub fn elements<'a>(oid: u32, data: &'a [u8], tz: &'a Tz) -> Result<Elements<'a>, PgError> {
    let malformed = || data_error("malformed array");
    let element = element_of(oid).ok_or_else(malformed)?;
    if data.first() != Some(&b'{') || data.len() < 2 {
        return Err(malformed());
    }
    Ok(Elements {
        rest: data,
        element,
        tz,
    })
}

impl Elements<'_> {
    fn load_next(&mut self) -> Result<Option<Value>, PgError> {
        let malformed = || data_error("malformed array");
        if matches!(self.rest, b"}" | b"{}") {
            self.rest = b"";
            return Ok(None);
        }
        // Behind the opening brace or a comma stands an element.
        let text = match self.rest {
            [b'{' | b',', text @ ..] => text,
            _ => return Err(malformed()),
        };
        let quoted = text.first() == Some(&b'"');
        let end = if quoted {
            let mut end = 1;
            while *text.get(end).ok_or_else(malformed)? != b'"' {
                end += if text[end] == b'\\' { 2 } else { 1 };
            }
            end + 1
        } else {
            let end = text.iter().position(|c| b"\"{},\\".contains(c));
            end.filter(|end| *end > 0).ok_or_else(malformed)?
        };
        let (token, rest) = text.split_at(end);
        if !matches!(rest.first(), Some(b',' | b'}')) {
            return Err(malformed());
        }
        self.rest = rest;
        if !quoted {
            return Ok(Some(if token == b"NULL" {
                Value::None
            } else {
                load_stored(self.element, token, self.tz)?
            }));
        }
        let inner = &token[1..end - 1];
        if !inner.contains(&b'\\') {
            return load_stored(self.element, inner, self.tz).map(Some);
        }
        let inner = unescaped(inner);
        if text_loaded(self.element) {
            // Its own bytes, not a copy: one text can be as long as a row.
            let text = String::from_utf8(inner).map_err(|_| data_error("invalid UTF-8"))?;
            return Ok(Some(Value::Str(PyStr::from(text))));
        }
        load_stored(self.element, &inner, self.tz).map(Some)
    }
}

impl Iterator for Elements<'_> {
    type Item = Result<Value, PgError>;

    /// After an error the array has ended.
    fn next(&mut self) -> Option<Self::Item> {
        if self.rest.is_empty() {
            return None;
        }
        let next = self.load_next().transpose();
        if matches!(next, Some(Err(_))) {
            self.rest = b"";
        }
        next
    }
}

/// `psycopg.types.array._load_text` with `,` as the delimiter: the lists are
/// shared exactly as the Python code shares them (an arena stands for the
/// references), tokens come from its regexp under `finditer`.
fn load_array(data: &[u8], element: u32, tz: &Tz) -> Result<Value, PgError> {
    let mut data = data;
    if data.first() == Some(&b'[') {
        let idx = data
            .iter()
            .position(|&c| c == b'=')
            .ok_or_else(|| data_error("malformed array: no '=' after dimension information"))?;
        data = &data[idx + 1..];
    }
    let mut arena: Vec<Vec<Slot>> = vec![Vec::new()];
    let (mut a, mut rv) = (0usize, 0usize);
    let mut stack: Vec<usize> = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let c = data[i];
        let token: &[u8];
        if c == b'{' || c == b'}' {
            token = &data[i..=i];
            i += 1;
        } else if c == b'"' {
            // " (?: [^"\\] | \\. )* "   ('.' never matches a newline)
            let mut j = i + 1;
            let mut closed = false;
            while j < data.len() {
                match data[j] {
                    b'\\' if j + 1 < data.len() && data[j + 1] != b'\n' => j += 2,
                    b'\\' => break,
                    b'"' => {
                        closed = true;
                        break;
                    }
                    _ => j += 1,
                }
            }
            if !closed {
                i += 1;
                continue;
            }
            token = &data[i..=j];
            i = j + 1;
        } else if c == b',' || c == b'\\' {
            i += 1;
            continue;
        } else {
            let mut j = i;
            while j < data.len() && !matches!(data[j], b'"' | b'{' | b'}' | b',' | b'\\') {
                j += 1;
            }
            token = &data[i..j];
            i = j;
        }
        if data.get(i) == Some(&b',') {
            i += 1;
        }
        match token {
            b"{" => {
                if let Some(&top) = stack.last() {
                    arena[top].push(Slot::List(a));
                }
                stack.push(a);
                arena.push(Vec::new());
                a = arena.len() - 1;
            }
            b"}" => {
                rv = stack
                    .pop()
                    .ok_or_else(|| data_error("malformed array: unexpected '}'"))?;
            }
            t => {
                let Some(&top) = stack.last() else {
                    return Err(data_error("malformed array: unexpected token"));
                };
                let v = if t == b"NULL" {
                    Value::None
                } else if t.first() == Some(&b'"') {
                    load(element, &unescaped(&t[1..t.len() - 1]), tz)?
                } else {
                    load(element, t, tz)?
                };
                arena[top].push(Slot::Value(v));
            }
        }
    }
    Ok(build(&mut arena, rv))
}

/// A result column's `TypeInfo` modifiers (`psycopg._typemod`).
fn typemod(oid: u32) -> Option<TypeMod> {
    TYPES
        .binary_search_by_key(&oid, |t| t.0)
        .ok()
        .map(|i| TYPES[i].3)
}

/// `Column.display_size`.
#[must_use]
pub fn display_size(oid: u32, fmod: i32) -> Option<i32> {
    match typemod(oid)? {
        TypeMod::Char => (fmod >= 0).then_some(fmod - 4),
        TypeMod::Bit => (fmod >= 0).then_some(fmod),
        _ => None,
    }
}

/// `Column.precision`.
#[must_use]
pub fn precision(oid: u32, fmod: i32) -> Option<i32> {
    match typemod(oid)? {
        TypeMod::Numeric => (fmod >= 0).then_some(fmod >> 16),
        TypeMod::Time => (fmod >= 0).then_some(fmod & 0xFFFF),
        TypeMod::Interval => (fmod >= 0 && fmod & 0xFFFF != 0xFFFF).then_some(fmod & 0xFFFF),
        _ => None,
    }
}

/// `Column.scale`.
#[must_use]
pub fn scale(oid: u32, fmod: i32) -> Option<i32> {
    match typemod(oid)? {
        TypeMod::Numeric if fmod >= 0 => {
            let s = (fmod - 4) & 0xFFFF;
            Some(if s >= 0x400 { s - 0x800 } else { s })
        }
        _ => None,
    }
}

/// `Column.internal_size`.
#[must_use]
pub fn internal_size(fsize: i16) -> Option<i16> {
    (fsize >= 0).then_some(fsize)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// The elements come one by one as the whole array's list holds them, and a text that is no
    /// array of one dimension ends with an error, never with fewer elements.
    #[test]
    fn elements_are_those_of_the_loaded_array() {
        for (oid, text) in [
            (1016, "{}"),
            (1016, "{1}"),
            (1016, "{1,-2,NULL,9223372036854775807}"),
            (1009, r#"{a,"b,c","","NULL",NULL,"{}","q\"\\","é\\n",null}"#),
            (1009, "{\"two\nlines\",\"back\\\\\nslash\"}"),
            (1000, "{t,f,NULL}"),
            (1022, "{1.5,-0,1e+300}"),
            (1231, "{1.50,NaN,-0.10}"),
            (1182, "{2024-02-29,NULL}"),
            (1115, r#"{"2024-02-29 23:59:59.5"}"#),
            (2951, "{00000000-0000-0000-0000-000000000001}"),
        ] {
            let Value::List(list) = load(oid, text.as_bytes(), &Tz::Utc).unwrap() else {
                panic!("{text}")
            };
            let elements = elements(oid, text.as_bytes(), &Tz::Utc).unwrap();
            let elements: Vec<_> = elements.map(Result::unwrap).collect();
            // A NaN is not itself.
            assert_eq!(format!("{elements:?}"), format!("{list:?}"), "{text}");
        }
        for text in [
            "",
            "{",
            "}",
            "1",
            "{1",
            "{1,",
            "{1,}",
            "{,1}",
            "{1}2",
            "{1}}",
            "{1,,2}",
            "{{1},{2}}",
            "[0:1]={1,2}",
            "{\"1}",
            "{\"1\"2}",
            "{\"1\\\"}",
            "{1\"}",
            "{1\\}",
            "{}{}",
        ] {
            let failed = elements(1016, text.as_bytes(), &Tz::Utc)
                .map_or(true, |elements| elements.into_iter().any(|e| e.is_err()));
            assert!(failed, "{text}");
        }
        assert!(elements(20, b"{1}", &Tz::Utc).is_err());
    }

    /// A value that Python's type does not hold keeps the server's text, alone and in a list; one
    /// that it holds is the value.
    #[test]
    fn a_date_outside_pythons_range_keeps_its_text() {
        let text = |text: &str| Value::Str(PyStr::from(text));
        for (oid, list, stored) in [
            (1082, 1182, "infinity"),
            (1082, 1182, "-infinity"),
            (1082, 1182, "0044-03-15 BC"),
            (1082, 1182, "10000-01-01"),
            (1114, 1115, "infinity"),
            (1114, 1115, "10000-01-01 00:00:00"),
            (1184, 1185, "-infinity"),
            (1184, 1185, "10000-01-01 00:00:00+00"),
        ] {
            assert!(load(oid, stored.as_bytes(), &Tz::Utc).is_err(), "{stored}");
            let found = load_stored(oid, stored.as_bytes(), &Tz::Utc).unwrap();
            assert_eq!(found, text(stored));
            let array = format!("{{\"{stored}\"}}");
            let found: Vec<_> = elements(list, array.as_bytes(), &Tz::Utc)
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert_eq!(found, [text(stored)]);
        }
        let last = load(1082, b"9999-12-31", &Tz::Utc);
        assert!(matches!(last, Ok(Value::Date(_))));
        assert_eq!(load_stored(1082, b"9999-12-31", &Tz::Utc), last);
        assert!(load_stored(25, b"\xff", &Tz::Utc).is_err());
    }
}
