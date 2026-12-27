//! `mysql.connector.protocol.MySQLProtocol`'s value parsing for the binary
//! (prepared-statement) result rows.

use pyvalue::datetime::{Date, Datetime};
use pyvalue::decimal::DecimalValue;
use pyvalue::{PyInt, PyStr};

use super::conversion::Field;
use super::errors::MyError;
use crate::value::Value;

const UNSIGNED_FLAG: u16 = 32;
const BINARY_FLAG: u16 = 128;

fn struct_error() -> MyError {
    MyError::client("error", None, "unpack requires a buffer of the right size")
}

fn take<'a>(packet: &mut &'a [u8], n: usize) -> Result<&'a [u8], MyError> {
    if packet.len() < n {
        return Err(struct_error());
    }
    let (head, tail) = packet.split_at(n);
    *packet = tail;
    Ok(head)
}

/// `utils.read_lc_string`: a length-encoded string (`None` for 0xFB); like
/// Python slicing, a short buffer yields what is there.
pub fn read_lc_string<'a>(packet: &mut &'a [u8]) -> Result<Option<&'a [u8]>, MyError> {
    let Some(&first) = packet.first() else {
        return Err(MyError::client("IndexError", None, "index out of range"));
    };
    let (size, skip) = match first {
        0..=250 => (usize::from(first), 1),
        251 => {
            *packet = &packet[1..];
            return Ok(None);
        }
        252..=254 => {
            let width = match first {
                252 => 2,
                253 => 3,
                _ => 8,
            };
            let bytes = packet.get(1..=width).ok_or_else(struct_error)?;
            let mut size = 0usize;
            for (i, b) in bytes.iter().enumerate() {
                size |= usize::from(*b) << (8 * i);
            }
            (size, 1 + width)
        }
        255 => {
            return Err(MyError::client(
                "ValueError",
                None,
                "invalid length-encoded string",
            ));
        }
    };
    let start = skip.min(packet.len());
    let end = skip.saturating_add(size).min(packet.len());
    let value = &packet[start..end];
    *packet = &packet[end..];
    Ok(Some(value))
}

fn integer(packet: &mut &[u8], field: &Field) -> Result<Value, MyError> {
    let unsigned = field.flags & UNSIGNED_FLAG != 0;
    let width = match field.type_code {
        1 => 1,
        2 | 13 => 2,
        3 | 9 => 4,
        _ => 8,
    };
    let raw = take(packet, width)?;
    let mut buf = [0u8; 8];
    buf[..width].copy_from_slice(raw);
    let unsigned_value = u64::from_le_bytes(buf);
    let value = if unsigned {
        PyInt::from(unsigned_value)
    } else {
        let shift = 64 - 8 * width as u32;
        PyInt::from(((unsigned_value << shift) as i64) >> shift)
    };
    Ok(Value::Int(value))
}

fn index_error() -> MyError {
    MyError::client("IndexError", None, "index out of range")
}

/// `packet[i]`.
fn at(packet: &[u8], i: usize) -> Result<i64, MyError> {
    packet
        .get(i)
        .copied()
        .map(i64::from)
        .ok_or_else(index_error)
}

/// `struct.unpack("<H" / "<I", packet[a:b])[0]`.
fn unpack_le(packet: &[u8], a: usize, b: usize) -> Result<i64, MyError> {
    let raw = packet
        .get(a.min(packet.len())..b.min(packet.len()))
        .unwrap_or(&[]);
    if raw.len() != b - a {
        return Err(struct_error());
    }
    Ok(raw
        .iter()
        .rev()
        .fold(0i64, |acc, &x| (acc << 8) | i64::from(x)))
}

fn value_error() -> MyError {
    MyError::client("ValueError", None, "datetime field out of range")
}

fn timestamp(packet: &mut &[u8], type_code: u8) -> Result<Value, MyError> {
    let p: &[u8] = packet;
    let length = usize::try_from(at(p, 0)?).unwrap_or(0);
    let value = if length == 4 {
        let year = unpack_le(p, 1, 3)?;
        let date = Date::new(year, at(p, 3)?, at(p, 4)?).map_err(|_| value_error())?;
        if matches!(type_code, 7 | 12) {
            Value::Datetime(
                Datetime {
                    date,
                    hour: 0,
                    minute: 0,
                    second: 0,
                    microsecond: 0,
                    utcoffset: None,
                },
                None,
            )
        } else {
            Value::Date(date)
        }
    } else if length >= 7 {
        let micro = if length == 11 {
            unpack_le(p, 8, 12)?
        } else {
            0
        };
        let year = unpack_le(p, 1, 3)?;
        let (month, day, hour, minute, second) =
            (at(p, 3)?, at(p, 4)?, at(p, 5)?, at(p, 6)?, at(p, 7)?);
        let date = Date::new(year, month, day).map_err(|_| value_error())?;
        if hour > 23 || minute > 59 || second > 59 || micro > 999_999 {
            return Err(value_error());
        }
        Value::Datetime(
            Datetime {
                date,
                hour: hour as u32,
                minute: minute as u32,
                second: second as u32,
                microsecond: micro as u32,
                utcoffset: None,
            },
            None,
        )
    } else {
        // A NULL has its bit set and never reaches this decoder. Length zero
        // is MySQL's all-zero date, outside every Pietto calendar type.
        return Err(value_error());
    };
    *packet = p.get(length + 1..).unwrap_or(&[]);
    Ok(value)
}

fn time(packet: &mut &[u8]) -> Result<Value, MyError> {
    let p: &[u8] = packet;
    let length = usize::try_from(at(p, 0)?).unwrap_or(0);
    if length == 0 {
        *packet = &p[1..];
        return Ok(Value::timedelta(0));
    }
    let data = p.get(1..(length + 1).min(p.len())).unwrap_or(&[]);
    let micro = if length > 8 {
        i128::from(unpack_le(data, 8, data.len().max(8))?)
    } else {
        0
    };
    if length > 8 && data.len() != 12 {
        return Err(struct_error());
    }
    let mut days = i128::from(unpack_le(data, 1, 5)?);
    if at(data, 0)? == 1 {
        days = -days;
    }
    let (seconds, minutes, hours) = (at(data, 7)?, at(data, 6)?, at(data, 5)?);
    let total = ((days * 86_400
        + i128::from(hours) * 3600
        + i128::from(minutes) * 60
        + i128::from(seconds))
        * 1_000_000)
        + micro;
    *packet = p.get(length + 1..).unwrap_or(&[]);
    Ok(Value::timedelta(total))
}

/// `_parse_binary_values(fields, payload, "utf8")`: the NULL bitmap (offset 2)
/// then one value per non-NULL field.
///
/// # Errors
/// The exception the Python parser raises on a malformed payload, or a
/// value error for a non-NULL date outside the calendar.
pub fn parse_binary_values(fields: &[Field], payload: &[u8]) -> Result<Vec<Value>, MyError> {
    let bitmap_len = (fields.len() + 7 + 2) / 8;
    let bitmap = payload.get(..bitmap_len).unwrap_or(payload);
    let mut packet = payload.get(bitmap_len..).unwrap_or(&[]);
    let mut values = Vec::with_capacity(fields.len());
    for (pos, field) in fields.iter().enumerate() {
        let byte = *bitmap
            .get((pos + 2) / 8)
            .ok_or_else(|| MyError::client("IndexError", None, "list index out of range"))?;
        if byte & (1 << ((pos + 2) % 8)) != 0 {
            values.push(Value::None);
            continue;
        }
        let value = match field.type_code {
            1 | 2 | 3 | 8 | 9 | 13 => integer(&mut packet, field)?,
            5 => Value::Float(f64::from_le_bytes(
                take(&mut packet, 8)?
                    .try_into()
                    .map_err(|_| struct_error())?,
            )),
            4 => Value::Float(f64::from(f32::from_le_bytes(
                take(&mut packet, 4)?
                    .try_into()
                    .map_err(|_| struct_error())?,
            ))),
            0 | 246 => {
                let raw = read_lc_string(&mut packet)?.ok_or_else(|| {
                    MyError::client(
                        "AttributeError",
                        None,
                        "'NoneType' object has no attribute 'decode'",
                    )
                })?;
                let text = std::str::from_utf8(raw)
                    .map_err(|_| MyError::client("UnicodeDecodeError", None, "invalid utf-8"))?;
                Value::Decimal(DecimalValue::parse(&PyStr::from(text)).map_err(|_| {
                    MyError::client(
                        "InvalidOperation",
                        None,
                        "[<class 'decimal.ConversionSyntax'>]",
                    )
                })?)
            }
            7 | 10 | 12 => timestamp(&mut packet, field.type_code)?,
            11 => time(&mut packet)?,
            242 => Value::Unported {
                oid: 242,
                text: read_lc_string(&mut packet)?.unwrap_or(&[]).to_vec(),
            },
            _ => match read_lc_string(&mut packet)? {
                None => Value::None,
                Some(raw) if field.flags == BINARY_FLAG || field.charset == 63 => {
                    Value::Bytes(raw.to_vec())
                }
                Some(raw) => match std::str::from_utf8(raw) {
                    Ok(s) => Value::Str(PyStr::from(s)),
                    Err(_) => Value::Bytes(raw.to_vec()),
                },
            },
        };
        values.push(value);
    }
    Ok(values)
}
