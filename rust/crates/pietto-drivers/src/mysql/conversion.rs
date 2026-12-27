//! `MySQLConverter.row_to_python` (connection charset `utf8mb4`,
//! `use_unicode=True`) for text-protocol rows.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::{PyInt, PyStr};

use super::errors::MyError;
use crate::value::Value;

/// One column of `cursor.description`: the driver's 9-tuple
/// `(name, type_code, None, None, None, None, null_ok, flags, charset)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// `name`.
    pub name: String,
    /// `type_code` (`FieldType`).
    pub type_code: u8,
    /// `null_ok`: `~flags & NOT_NULL` (0 or 1).
    pub null_ok: u16,
    /// `flags` (`FieldFlag`).
    pub flags: u16,
    /// The column's charset id (63 is `binary`).
    pub charset: u16,
    /// ColumnDefinition41 column_length in bytes, retained alongside the driver tuple.
    pub column_length: u32,
    /// ColumnDefinition41 decimals, the exact scale for NEWDECIMAL.
    pub decimals: u8,
}

const BLOB_FLAG: u16 = 16;
const BINARY_FLAG: u16 = 128;
const SET_FLAG: u16 = 2048;

fn value_error(message: &str) -> MyError {
    MyError::client("ValueError", None, message)
}

fn ascii(data: &[u8]) -> Result<&str, MyError> {
    std::str::from_utf8(data).map_err(|_| value_error("invalid literal"))
}

/// Python's `int(bytes)`.
fn int(data: &[u8]) -> Result<PyInt, MyError> {
    PyInt::parse(&PyStr::from(ascii(data)?)).map_err(|_| value_error("invalid literal for int()"))
}

fn small(data: &[u8]) -> Result<i64, MyError> {
    ascii(data)?
        .trim()
        .parse::<i64>()
        .map_err(|_| value_error("invalid literal for int()"))
}

fn decode_or_bytes(data: &[u8]) -> Value {
    match std::str::from_utf8(data) {
        Ok(s) => Value::Str(PyStr::from(s)),
        Err(_) => Value::Bytes(data.to_vec()),
    }
}

fn string(data: &[u8], field: &Field) -> Result<Value, MyError> {
    if field.type_code == 245 {
        let text = std::str::from_utf8(data)
            .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
        return Ok(Value::Str(PyStr::from(text)));
    }
    if field.flags & SET_FLAG != 0 {
        let text = std::str::from_utf8(data)
            .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
        return Ok(Value::Set(if text.is_empty() {
            Vec::new()
        } else {
            text.split(',').map(PyStr::from).collect()
        }));
    }
    if field.charset == 63 {
        return Ok(Value::Bytes(data.to_vec()));
    }
    Ok(decode_or_bytes(data))
}

fn date(data: &[u8]) -> Result<Value, MyError> {
    let parts: Vec<&[u8]> = data.split(|&c| c == b'-').collect();
    if parts.len() != 3 {
        return Err(value_error("invalid datetime format"));
    }
    let (y, m, d) = (small(parts[0])?, small(parts[1])?, small(parts[2])?);
    Ok(Date::new(y, m, d).map_or(Value::None, Value::Date))
}

fn fraction(mcs: &[u8]) -> Result<i64, MyError> {
    let mut padded = mcs.to_vec();
    while padded.len() < 6 {
        padded.push(b'0');
    }
    small(&padded)
}

fn time(data: &[u8]) -> Result<Value, MyError> {
    let dot: Vec<&[u8]> = data.split(|&c| c == b'.').collect();
    let (hms, mcs) = if dot.len() == 2 {
        (dot[0], fraction(dot[1])?)
    } else {
        (data, 0)
    };
    let fields: Vec<&[u8]> = hms.split(|&c| c == b':').collect();
    if fields.len() != 3 {
        return Err(value_error("Could not convert to datetime.timedelta"));
    }
    let (hours, mut mins, mut secs, mut mcs) =
        (small(fields[0])?, small(fields[1])?, small(fields[2])?, mcs);
    if data.first() == Some(&b'-') {
        (mins, secs, mcs) = (-mins, -secs, -mcs);
    }
    let total = ((i128::from(hours) * 3600 + i128::from(mins) * 60 + i128::from(secs)) * 1_000_000)
        + i128::from(mcs);
    Ok(Value::timedelta(total))
}

fn datetime(data: &[u8]) -> Result<Value, MyError> {
    let halves: Vec<&[u8]> = data.split(|&c| c == b' ').collect();
    if halves.len() != 2 {
        return Err(value_error("not enough values to unpack"));
    }
    let (date_, time_) = (halves[0], halves[1]);
    let (hms, mcs) = if time_.len() > 8 {
        let dot: Vec<&[u8]> = time_.split(|&c| c == b'.').collect();
        if dot.len() != 2 {
            return Err(value_error("not enough values to unpack"));
        }
        (dot[0], fraction(dot[1])?)
    } else {
        (time_, 0)
    };
    let mut values = Vec::new();
    for part in date_.split(|&c| c == b'-').chain(hms.split(|&c| c == b':')) {
        values.push(small(part)?);
    }
    values.push(mcs);
    if values.len() < 6 {
        return Err(value_error("invalid datetime format"));
    }
    if values.len() != 7 {
        return Err(MyError::client(
            "TypeError",
            None,
            "function takes at most 8 arguments",
        ));
    }
    let Ok(date) = Date::new(values[0], values[1], values[2]) else {
        return Ok(Value::None);
    };
    let in_range = |v: i64, hi: i64| (0..=hi).contains(&v);
    if !(in_range(values[3], 23)
        && in_range(values[4], 59)
        && in_range(values[5], 59)
        && in_range(values[6], 999_999))
    {
        return Ok(Value::None);
    }
    Ok(Value::Datetime(
        Datetime {
            date,
            hour: values[3] as u32,
            minute: values[4] as u32,
            second: values[5] as u32,
            microsecond: values[6] as u32,
            utcoffset: None,
        },
        None,
    ))
}

/// One non-NULL text-protocol cell converted as `row_to_python` does.
///
/// # Errors
/// The exception the converter raises (`ValueError`, `InvalidOperation`, ...).
pub fn to_python(data: &[u8], field: &Field) -> Result<Value, MyError> {
    match field.type_code {
        1 | 2 | 3 | 8 | 9 | 13 => Ok(Value::Int(int(data)?)),
        4 | 5 => {
            let text = ascii(data)?;
            Ok(Value::Float(text.trim().parse::<f64>().map_err(|_| {
                value_error("could not convert string to float")
            })?))
        }
        0 | 246 => Ok(Value::Decimal(
            DecimalValue::parse(&PyStr::from(std::str::from_utf8(data).map_err(|_| {
                MyError::client("UnicodeDecodeError", None, "invalid utf-8")
            })?))
            .map_err(|_| {
                MyError::client(
                    "InvalidOperation",
                    None,
                    "[<class 'decimal.ConversionSyntax'>]",
                )
            })?,
        )),
        16 => {
            let mut padded = vec![0u8; 8usize.saturating_sub(data.len())];
            padded.extend_from_slice(data);
            let raw: [u8; 8] = padded.as_slice().try_into().map_err(|_| {
                MyError::client("error", None, "unpack requires a buffer of 8 bytes")
            })?;
            Ok(Value::Int(PyInt::from(u64::from_be_bytes(raw))))
        }
        10 => date(data),
        11 => time(data),
        7 | 12 => datetime(data),
        245 | 253 | 254 => string(data, field),
        249..=252 => {
            if field.flags & BLOB_FLAG != 0 && field.flags & BINARY_FLAG != 0 && field.charset == 63
            {
                Ok(Value::Bytes(data.to_vec()))
            } else {
                string(data, field)
            }
        }
        248 => {
            let text = std::str::from_utf8(data)
                .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
            Ok(Value::Set(if text.is_empty() {
                Vec::new()
            } else {
                text.split(',').map(PyStr::from).collect()
            }))
        }
        242 => Ok(Value::Unported {
            oid: 242,
            text: data.to_vec(),
        }),
        _ => Ok(decode_or_bytes(data)),
    }
}

/// `row_to_python` over one row (`None` cells stay `None`); with `lost_dates` a date that no
/// calendar has, for which the driver gives `None`, is its text.
///
/// # Errors
/// As [`to_python`].
pub fn row_to_python(
    row: &[Option<Vec<u8>>],
    fields: &[Field],
    lost_dates: bool,
) -> Result<Vec<Value>, MyError> {
    row.iter()
        .zip(fields)
        .map(|(cell, field)| match cell {
            None => Ok(Value::None),
            Some(data) => match to_python(data, field)? {
                Value::None if lost_dates => Ok(decode_or_bytes(data)),
                value => Ok(value),
            },
        })
        .collect()
}
