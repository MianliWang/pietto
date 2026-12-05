//! `format(n, spec)` / `f"{n:spec}"` for an `int`, over the spec subset
//! Pietto writes: `[0][width](d|x|X|o)` (`06d`, `08d`, `02x`, `04x`, `04X`,
//! `03o`, `02d`).

use crate::{PyError, PyErrorKind};

/// `format(value, spec)` for an `int` and a spec `[0][width](d|x|X|o)`.
///
/// ```
/// use pyvalue::format::format_int;
/// assert_eq!(format_int(-5, "04x").unwrap(), "-005");
/// assert_eq!(format_int(255, "04X").unwrap(), "00FF");
/// assert_eq!(format_int(8, "03o").unwrap(), "010");
/// assert_eq!(format_int(-7, "3d").unwrap(), " -7");
/// ```
///
/// # Errors
/// `KitUnsupported` for any other spec.
pub fn format_int(value: i128, spec: &str) -> Result<String, PyError> {
    let unsupported = || PyError::new(PyErrorKind::KitUnsupported, format!("int format spec {spec:?}"));
    let (body, kind) = spec.split_at(spec.len().checked_sub(1).ok_or_else(unsupported)?);
    let zero = body.starts_with('0');
    if !body.bytes().all(|b| b.is_ascii_digit()) {
        return Err(unsupported());
    }
    let width = if body.is_empty() { 0 } else { body.parse::<usize>().map_err(|_| unsupported())? };
    let magnitude = value.unsigned_abs();
    let digits = match kind {
        "d" => magnitude.to_string(),
        "x" => format!("{magnitude:x}"),
        "X" => format!("{magnitude:X}"),
        "o" => format!("{magnitude:o}"),
        _ => return Err(unsupported()),
    };
    let sign = if value < 0 { "-" } else { "" };
    let pad = width.saturating_sub(sign.len() + digits.len());
    Ok(if zero { format!("{sign}{}{digits}", "0".repeat(pad)) } else { format!("{}{sign}{digits}", " ".repeat(pad)) })
}
